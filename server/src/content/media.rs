//! Images: read, checked, turned upright, written again without their metadata in a few widths,
//! then stored. Nothing of the received file is kept.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::Response;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::app::{AppState, Shared, answer};
use crate::config::Config;
use crate::context::{Context, Role};
use crate::error::ApiError;
use crate::safety;
use crate::safety::signed::{Media, call_media};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_PIXELS: u64 = 40_000_000;
const MAX_SIDE: u32 = 12_000;
/// Of one image in memory: every pixel with four bytes. A picture of 16 bits per colour is refused
/// from half the pixels on, where it would take twice that.
const MAX_DECODED: u64 = 4 * MAX_PIXELS;
const WIDTHS: [u32; 3] = [640, 1280, 1920];
const AVATAR_WIDTHS: [u32; 2] = [96, 256];
const JPEG_QUALITY: u8 = 82;

/// Where the files go: `<key>/<width>.<extension>`.
pub enum MediaStore {
    /// On this computer only: the files are in the web build and served with it, at `/media/…`.
    Local(PathBuf),
    /// The forum-media bucket, through its Edge Function.
    Remote,
    None,
}

impl MediaStore {
    pub fn new(config: &Config) -> Self {
        if config.functions_url.is_some() {
            Self::Remote
        } else if config.insecure_local {
            Self::Local(config.web_dist.join("media"))
        } else {
            Self::None
        }
    }

    async fn put(
        &self,
        state: &AppState,
        name: &str,
        content_type: &'static str,
        bytes: Vec<u8>,
    ) -> Result<(), ApiError> {
        match self {
            Self::Local(folder) => {
                let file = folder.join(name);
                let parent = file.parent().unwrap_or(folder);
                let written = async {
                    tokio::fs::create_dir_all(parent).await?;
                    tokio::fs::write(&file, bytes).await
                };
                written.await.map_err(|error| {
                    tracing::error!(%error, "an image could not be written");
                    ApiError::unavailable()
                })
            }
            Self::Remote => remote(state, name, Some((content_type, bytes))).await,
            Self::None => Err(ApiError::unavailable()),
        }
    }

    /// Removing a file that is not there is fine.
    async fn remove(&self, state: &AppState, name: &str) -> Result<(), ApiError> {
        match self {
            Self::Local(folder) => match tokio::fs::remove_file(folder.join(name)).await {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    tracing::error!(%error, "an image could not be removed");
                    Err(ApiError::unavailable())
                }
                _ => Ok(()),
            },
            Self::Remote => remote(state, name, None).await,
            Self::None => Err(ApiError::unavailable()),
        }
    }
}

/// `None` removes the file.
async fn remote(
    state: &AppState,
    name: &str,
    file: Option<(&'static str, Vec<u8>)>,
) -> Result<(), ApiError> {
    let media = match file {
        Some((content_type, bytes)) => Media::Put {
            content_type,
            bytes,
        },
        None => Media::Delete,
    };
    call_media(state, name, media).await
}

/// (width, content), the largest last.
type Files = Vec<(u32, Vec<u8>)>;

pub struct Prepared {
    /// Of the largest file.
    pub width: u32,
    pub height: u32,
    pub content_type: &'static str,
    pub extension: &'static str,
    pub files: Files,
}

fn unreadable(error: image::ImageError) -> ApiError {
    tracing::debug!(%error, "an image could not be read");
    match error {
        image::ImageError::Limits(_) => ApiError::bad_request("image_too_large"),
        _ => ApiError::bad_request("image_not_supported"),
    }
}

/// The type comes from the content, never from the name or what the browser says. The size is read
/// from the header and refused before anything is decoded. Of an animation, the first picture.
fn decode(bytes: &[u8]) -> Result<(DynamicImage, ImageFormat), ApiError> {
    let format = image::guess_format(bytes).map_err(unreadable)?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif
    ) {
        return Err(ApiError::bad_request("image_not_supported"));
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(400 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(unreadable)?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > MAX_PIXELS
        || decoder.total_bytes() > MAX_DECODED
    {
        return Err(ApiError::bad_request("image_too_large"));
    }
    let orientation = decoder.orientation().map_err(unreadable)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    image.apply_orientation(orientation);
    Ok((image, format))
}

fn jpeg(image: &DynamicImage) -> Result<Vec<u8>, ApiError> {
    let mut out = Vec::new();
    image
        .to_rgb8()
        .write_with_encoder(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY))
        .map_err(unreadable)?;
    Ok(out)
}

fn webp(image: &DynamicImage, transparent: bool) -> Result<Vec<u8>, ApiError> {
    let mut out = Vec::new();
    let encoder = WebPEncoder::new_lossless(&mut out);
    if transparent {
        image.to_rgba8().write_with_encoder(encoder)
    } else {
        image.to_rgb8().write_with_encoder(encoder)
    }
    .map_err(unreadable)?;
    Ok(out)
}

/// A photo becomes a JPEG. A drawing or a screenshot stays exact, as WebP, when that is smaller,
/// and so does anything transparent. One type for all the widths.
fn encode(
    images: Vec<(u32, DynamicImage)>,
    was_jpeg: bool,
) -> Result<(&'static str, &'static str, Files), ApiError> {
    let Some((_, largest)) = images.last() else {
        return Err(ApiError::bad_request("image_not_supported"));
    };
    let transparent =
        largest.color().has_alpha() && largest.to_rgba8().pixels().any(|pixel| pixel.0[3] < 255);
    let lossless =
        transparent || (!was_jpeg && webp(largest, false)?.len() <= jpeg(largest)?.len());
    let files = images
        .iter()
        .map(|(width, image)| {
            let bytes = if lossless {
                webp(image, transparent)?
            } else {
                jpeg(image)?
            };
            Ok((*width, bytes))
        })
        .collect::<Result<_, ApiError>>()?;
    Ok(if lossless {
        ("image/webp", "webp", files)
    } else {
        ("image/jpeg", "jpg", files)
    })
}

pub fn prepare(bytes: &[u8]) -> Result<Prepared, ApiError> {
    let (image, format) = decode(bytes)?;
    let full = image.width().min(1920);
    let images: Vec<(u32, DynamicImage)> = WIDTHS
        .into_iter()
        .filter(|width| *width < full)
        .chain([full])
        .map(|width| {
            let height = u64::from(image.height()) * u64::from(width) / u64::from(image.width());
            let height = u32::try_from(height).unwrap_or(MAX_SIDE).max(1);
            let resized = if width == image.width() {
                image.clone()
            } else {
                image.resize_exact(width, height, FilterType::CatmullRom)
            };
            (width, resized)
        })
        .collect();
    let height = images.last().map_or(0, |(_, image)| image.height());
    let (content_type, extension, files) = encode(images, format == ImageFormat::Jpeg)?;
    Ok(Prepared {
        width: full,
        height,
        content_type,
        extension,
        files,
    })
}

/// The middle square of an image, in the sizes the interface shows.
pub fn prepare_avatar(bytes: &[u8]) -> Result<Prepared, ApiError> {
    let (image, format) = decode(bytes)?;
    let images = AVATAR_WIDTHS
        .into_iter()
        .map(|side| {
            (
                side,
                image.resize_to_fill(side, side, FilterType::CatmullRom),
            )
        })
        .collect();
    let (content_type, extension, files) = encode(images, format == ImageFormat::Jpeg)?;
    Ok(Prepared {
        width: AVATAR_WIDTHS[1],
        height: AVATAR_WIDTHS[1],
        content_type,
        extension,
        files,
    })
}

/// The `file` field of a form.
async fn read_file(mut form: Multipart) -> Result<Vec<u8>, ApiError> {
    let failed = |error: axum::extract::multipart::MultipartError| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large")
        } else {
            ApiError::bad_request("invalid")
        }
    };
    while let Some(field) = form.next_field().await.map_err(failed)? {
        if field.name() == Some("file") {
            let bytes = field.bytes().await.map_err(failed)?;
            if bytes.len() > MAX_BYTES {
                return Err(ApiError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "file_too_large",
                ));
            }
            return Ok(bytes.to_vec());
        }
    }
    Err(ApiError::bad_request("invalid"))
}

fn check_right(context: &Context) -> Result<(), ApiError> {
    let member = context.require_writer()?;
    if member.trust_level < 1 && context.require_staff(Role::Moderator).is_err() {
        return Err(ApiError::forbidden("trust_too_low"));
    }
    Ok(())
}

/// Checks, prepares, records and stores one image.
async fn receive(
    state: &AppState,
    context: &Context,
    form: Multipart,
    purpose: &'static str,
) -> Result<(Uuid, Prepared), ApiError> {
    check_right(context)?;
    safety::limit(state, context, "upload").await?;
    let bytes = read_file(form).await?;
    // Decoding takes memory: a few at a time, the others wait their turn.
    let waiting = state.content.uploads.clone().acquire_owned();
    let permit = tokio::time::timeout(Duration::from_secs(20), waiting)
        .await
        .map_err(|_| ApiError::unavailable())?
        .map_err(|_| ApiError::unavailable())?;
    let prepared = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        if purpose == "avatar" {
            prepare_avatar(&bytes)
        } else {
            prepare(&bytes)
        }
    })
    .await
    .map_err(|_| ApiError::bad_request("image_not_supported"))??;

    let key = Uuid::new_v4();
    let widths: Vec<i32> = prepared.files.iter().map(|(w, _)| *w as i32).collect();
    let total: usize = prepared.files.iter().map(|(_, bytes)| bytes.len()).sum();
    // Recorded first: if storing fails half way, the cleaning finds what was written.
    let mut tx = state.db.begin(context).await?;
    sqlx::query("select forum.add_attachment($1, $2, $3, $4, $5, $6, $7)")
        .bind(key)
        .bind(purpose)
        .bind(prepared.content_type)
        .bind(prepared.width as i32)
        .bind(prepared.height as i32)
        .bind(i32::try_from(total).unwrap_or(i32::MAX))
        .bind(&widths)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    for (width, bytes) in &prepared.files {
        let name = format!("{key}/{width}.{}", prepared.extension);
        state
            .content
            .media
            .put(state, &name, prepared.content_type, bytes.clone())
            .await?;
    }
    Ok((key, prepared))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Upload {
    key: String,
    url: String,
    width: u32,
    height: u32,
    markdown: String,
}

/// POST /api/uploads
pub async fn upload(State(state): State<Shared>, context: Context, form: Multipart) -> Response {
    let result = async {
        let (key, image) = receive(&state, &context, form, "post").await?;
        let Prepared {
            width,
            height,
            extension,
            ..
        } = image;
        let url = state.media_url(&format!("{key}/{width}.{extension}"));
        // The size after "#" lets the page keep the place of the image before it is loaded.
        Ok((
            StatusCode::CREATED,
            Json(Upload {
                key: key.to_string(),
                markdown: format!("![]({url}#{width}x{height})"),
                url,
                width,
                height,
            }),
        ))
    }
    .await;
    answer(&state, &context, result)
}

async fn set_avatar(
    state: &AppState,
    context: &Context,
    path: Option<&str>,
) -> Result<(), ApiError> {
    let mut tx = state.db.begin(context).await?;
    sqlx::query("select forum.set_avatar($1)")
        .bind(path)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state.content.pages.clear();
    Ok(())
}

/// POST /api/me/avatar
pub async fn upload_avatar(
    State(state): State<Shared>,
    context: Context,
    form: Multipart,
) -> Response {
    let result = async {
        let (key, image) = receive(&state, &context, form, "avatar").await?;
        let path = format!("{key}/{}.{}", image.width, image.extension);
        set_avatar(&state, &context, Some(&path)).await?;
        Ok(Json(json!({ "avatar": state.media_url(&path) })))
    }
    .await;
    answer(&state, &context, result)
}

/// DELETE /api/me/avatar
pub async fn remove_avatar(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        context.require_writer()?;
        set_avatar(&state, &context, None).await?;
        Ok(Json(json!({ "avatar": null })))
    }
    .await;
    answer(&state, &context, result)
}

/// The small file of an avatar, for lists.
pub fn small_avatar(path: &str) -> String {
    path.replacen("/256.", "/96.", 1)
}

/// Removes the images nobody shows a day after they were sent, 100 at a time.
pub async fn clean(state: &Shared) -> Result<usize, ApiError> {
    let mut tx = state.db.begin_server().await?;
    let unused: Vec<(Uuid, String, Vec<i32>)> =
        sqlx::query_as("select key, mime, widths from forum.server_unused_attachments(100)")
            .fetch_all(&mut *tx)
            .await?;
    drop(tx);
    let mut removed = Vec::new();
    for (key, mime, widths) in unused {
        let extension = match mime.as_str() {
            "image/webp" => "webp",
            "image/png" => "png",
            _ => "jpg",
        };
        let mut done = true;
        for width in widths {
            let name = format!("{key}/{width}.{extension}");
            done &= state.content.media.remove(state, &name).await.is_ok();
        }
        if done {
            removed.push(key);
        }
    }
    if !removed.is_empty() {
        let mut tx = state.db.begin_server().await?;
        sqlx::query("select forum.server_forget_attachments($1)")
            .bind(&removed)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(removed.len())
}

pub fn spawn(state: &Shared) {
    if matches!(state.content.media, MediaStore::None) {
        return;
    }
    let state = Arc::clone(state);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3600)).await;
            match clean(&state).await {
                Ok(0) => {}
                Ok(count) => tracing::info!(count, "unused images removed"),
                Err(_) => tracing::warn!("unused images were not removed"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn encoded(image: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.into().write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    /// Something like a photo: no two neighbours alike.
    fn photo(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, y| {
            let mixed = (x ^ (y << 16)).wrapping_mul(2_654_435_761);
            let noise = (mixed ^ (mixed >> 15)).wrapping_mul(2_246_822_519) >> 24;
            Rgb([
                (x / 8 + noise / 16) as u8,
                (y / 8 + noise / 12) as u8,
                noise as u8,
            ])
        })
    }

    /// The same JPEG with an Exif block: turned right, and a text that must not survive.
    fn with_exif(jpeg: &[u8], orientation: u8) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        tiff.push(orientation);
        tiff.extend(b"\0\0\0\0\0\0GPS-SECRET-PLACE");
        let mut block = b"Exif\0\0".to_vec();
        block.extend(tiff);
        let mut out = jpeg[..2].to_vec();
        out.extend([0xff, 0xe1]);
        out.extend(((block.len() + 2) as u16).to_be_bytes());
        out.extend(block);
        out.extend(&jpeg[2..]);
        out
    }

    #[test]
    fn photos_become_jpeg_in_several_widths() {
        let done = prepare(&encoded(photo(2400, 1200), ImageFormat::Jpeg)).unwrap();
        assert_eq!(
            (done.width, done.height, done.extension),
            (1920, 960, "jpg")
        );
        let widths: Vec<u32> = done.files.iter().map(|(w, _)| *w).collect();
        assert_eq!(widths, [640, 1280, 1920]);
        for (width, bytes) in &done.files {
            let image = image::load_from_memory_with_format(bytes, ImageFormat::Jpeg).unwrap();
            assert_eq!((image.width(), image.height()), (*width, *width / 2));
        }
        let small = prepare(&encoded(photo(300, 200), ImageFormat::Jpeg)).unwrap();
        assert_eq!(small.files.len(), 1);
        assert_eq!(small.files[0].0, 300);
    }

    #[test]
    fn metadata_is_gone_and_the_image_upright() {
        let file = with_exif(&encoded(photo(80, 40), ImageFormat::Jpeg), 6);
        assert!(file.windows(10).any(|part| part == b"GPS-SECRET"));
        let done = prepare(&file).unwrap();
        // Orientation 6: turned a quarter, so the sides swap.
        assert_eq!((done.width, done.height), (40, 80));
        assert!(
            !done.files[0]
                .1
                .windows(4)
                .any(|part| part == b"Exif" || part == b"GPS-")
        );
    }

    #[test]
    fn transparent_and_flat_images_stay_exact() {
        let glass = RgbaImage::from_fn(50, 50, |x, _| Rgba([200, 10, 10, (x * 5) as u8]));
        let done = prepare(&encoded(glass, ImageFormat::Png)).unwrap();
        assert_eq!(done.content_type, "image/webp");
        let back = image::load_from_memory(&done.files[0].1)
            .unwrap()
            .to_rgba8();
        assert_eq!(back.get_pixel(10, 0).0[3], 50);
        let flat = RgbImage::from_pixel(700, 400, Rgb([250, 250, 250]));
        let done = prepare(&encoded(flat, ImageFormat::Png)).unwrap();
        assert_eq!(done.extension, "webp");
        // A photo saved as PNG is much smaller as JPEG.
        let done = prepare(&encoded(photo(700, 400), ImageFormat::Png)).unwrap();
        assert_eq!(done.extension, "jpg");
    }

    #[test]
    fn other_files_are_refused() {
        let refused = |bytes: &[u8]| prepare(bytes).err().map(|error| error.code);
        for bytes in [
            &b""[..],
            b"hello",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
            b"%PDF-1.7",
            b"BM\0\0\0\0",
            b"\x89PNG\r\n\x1a\n",
            b"GIF89a",
            b"\xff\xd8\xff\xe0\0\x10JFIF\0",
        ] {
            assert_eq!(refused(bytes), Some("image_not_supported"), "{bytes:?}");
        }
        let mut cut = encoded(photo(200, 200), ImageFormat::Png);
        cut.truncate(200);
        assert_eq!(refused(&cut), Some("image_not_supported"));
    }

    /// Writes another size in the header of a PNG.
    fn announce(png: &mut [u8], width: u32, height: u32) {
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        let mut crc = !0u32;
        for byte in &png[12..29] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
            }
        }
        png[29..33].copy_from_slice(&(!crc).to_be_bytes());
    }

    /// A few bytes that announce a huge image: refused from the header alone.
    #[test]
    fn huge_images_are_refused_before_decoding() {
        let mut png = encoded(photo(10, 10), ImageFormat::Png);
        for (width, height) in [(11_000u32, 11_000u32), (60_000, 10), (10, 60_000)] {
            announce(&mut png, width, height);
            assert_eq!(
                prepare(&png).err().map(|error| error.code),
                Some("image_too_large"),
                "{width}x{height}"
            );
        }
    }

    /// Eight bytes for a pixel: a file of a few hundred kilobytes would take the memory of the server.
    #[test]
    fn deep_colours_count_twice() {
        let small = image::ImageBuffer::<Rgba<u16>, _>::new(10, 10);
        let mut png = encoded(small, ImageFormat::Png);
        for (side, expected) in [
            (4_400u32, "image_not_supported"),
            (4_500, "image_too_large"),
        ] {
            announce(&mut png, side, side);
            assert_eq!(prepare(&png).err().map(|error| error.code), Some(expected));
        }
    }

    #[test]
    fn avatars_are_square() {
        let done = prepare_avatar(&encoded(photo(400, 100), ImageFormat::Png)).unwrap();
        let sizes: Vec<_> = done
            .files
            .iter()
            .map(|(_, bytes)| {
                let image = image::load_from_memory(bytes).unwrap();
                (image.width(), image.height())
            })
            .collect();
        assert_eq!(sizes, [(96, 96), (256, 256)]);
        assert_eq!(small_avatar("k/256.jpg"), "k/96.jpg");
    }
}
