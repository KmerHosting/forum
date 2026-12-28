//! The image other sites show with a link to a topic: its title and category on the brand colour.
//! Drawn from an SVG with the Latin letters of Google Sans Flex (assets/fonts, SIL Open Font
//! License). A title in another script gets the same image without its title, never empty boxes.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use image::{ImageFormat, RgbaImage, imageops};
use resvg::usvg::{self, Font, FontData, FontKey, FontResolver, Resolvers};
use resvg::{render, tiny_skia};
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

use super::text::escape_xml;
use super::{number, query};
use crate::app::{Shared, fail};
use crate::context::Context;
use crate::error::ApiError;

const WIDTH: u32 = 1200;
const HEIGHT: u32 = 630;
const MARGIN: f32 = 80.0;

/// Weight and content. Each file holds one part of the Latin letters.
static FACES: [(u16, &[u8]); 6] = [
    (
        500,
        include_bytes!("../../assets/fonts/google-sans-flex-latin-500.ttf"),
    ),
    (
        500,
        include_bytes!("../../assets/fonts/google-sans-flex-latin-ext-500.ttf"),
    ),
    (
        500,
        include_bytes!("../../assets/fonts/google-sans-flex-vietnamese-500.ttf"),
    ),
    (
        700,
        include_bytes!("../../assets/fonts/google-sans-flex-latin-700.ttf"),
    ),
    (
        700,
        include_bytes!("../../assets/fonts/google-sans-flex-latin-ext-700.ttf"),
    ),
    (
        700,
        include_bytes!("../../assets/fonts/google-sans-flex-vietnamese-700.ttf"),
    ),
];

static LOGO: LazyLock<Option<RgbaImage>> = LazyLock::new(|| {
    let file = include_bytes!("../../../web/public/brand/logo-white-transparent.png");
    let logo = image::load_from_memory_with_format(file, ImageFormat::Png).ok()?;
    let logo = logo.resize(150, 150, imageops::FilterType::Lanczos3);
    Some(logo.to_rgba8())
});

struct Fonts;

fn covers(face: usize, c: char) -> bool {
    FACES
        .get(face)
        .and_then(|(_, data)| FontRef::new(data).ok())
        .is_some_and(|font| font.charmap().map(c).is_some())
}

/// The face that draws a character in this weight.
fn face_of(weight: u16, c: char) -> Option<usize> {
    (0..FACES.len()).find(|face| FACES[*face].0 == weight && covers(*face, c))
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        let weight = if font.weight() >= 600 { 700 } else { 500 };
        let face = FACES.iter().position(|(known, _)| *known == weight)?;
        Some(FontKey(face as u64))
    }

    fn select_fallback(&self, c: char, font: &Font, used: &[FontKey]) -> Option<FontKey> {
        let weight = if font.weight() >= 600 { 700 } else { 500 };
        let key = FontKey(face_of(weight, c)? as u64);
        (!used.contains(&key)).then_some(key)
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        let (_, data) = FACES.get(usize::try_from(key.0).ok()?)?;
        Some(FontData {
            data: Arc::new(*data),
            index: 0,
        })
    }
}

/// The text these fonts can draw: signs they do not have are left out. `None` when a letter is
/// missing, because the rest would not be readable.
fn drawable(text: &str) -> Option<String> {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            out.push(' ');
        } else if face_of(700, c).is_some() && face_of(500, c).is_some() {
            out.push(c);
        } else if c.is_alphanumeric() {
            return None;
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    out.contains(char::is_alphanumeric).then_some(out)
}

fn width_of(text: &str, weight: u16, size: f32) -> f32 {
    text.chars()
        .filter_map(|c| {
            let font = FontRef::new(FACES[face_of(weight, c)?].1).ok()?;
            let glyph = font.charmap().map(c)?;
            font.glyph_metrics(Size::new(size), LocationRef::default())
                .advance_width(glyph)
        })
        .sum()
}

/// Lines no wider than `room`, or `None` when it takes more than `most` of them.
fn wrap(text: &str, size: f32, room: f32, most: usize) -> Option<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        if width_of(word, 700, size) > room {
            return None;
        }
        match lines.last_mut() {
            Some(line) if width_of(&format!("{line} {word}"), 700, size) <= room => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
        if lines.len() > most {
            return None;
        }
    }
    Some(lines)
}

/// The largest size at which the title fits; a very long one is cut.
fn title_lines(title: &str) -> (f32, Vec<String>) {
    let room = WIDTH as f32 - 2.0 * MARGIN;
    for (size, most) in [(76.0, 3), (64.0, 4), (54.0, 5)] {
        if let Some(lines) = wrap(title, size, room, most) {
            return (size, lines);
        }
    }
    // One endless word, or 160 wide capitals.
    let mut short = title.to_string();
    while width_of(&short, 700, 54.0) > room - 60.0 && short.pop().is_some() {}
    (54.0, vec![format!("{}...", short.trim_end())])
}

fn svg(title: Option<&str>, label: Option<&str>) -> String {
    let mut text = String::new();
    if let Some(title) = title {
        let (size, lines) = title_lines(title);
        let height = size * 1.18;
        let top = 338.0 - height * (lines.len() as f32 - 1.0) / 2.0 + size * 0.35;
        for (index, line) in lines.iter().enumerate() {
            text.push_str(&format!(
                r#"<text x="{MARGIN}" y="{}" font-size="{size}" font-weight="700">{}</text>"#,
                top + index as f32 * height,
                escape_xml(line)
            ));
        }
    } else {
        text.push_str(&format!(
            r#"<text x="{MARGIN}" y="330" font-size="76" font-weight="700">Questions, answers</text><text x="{MARGIN}" y="420" font-size="76" font-weight="700">and tutorials</text>"#
        ));
    }
    if let Some(label) = label {
        let width = width_of(label, 500, 30.0) + 56.0;
        text.push_str(&format!(
            r##"<rect x="{MARGIN}" y="520" width="{width}" height="60" rx="30" fill="#ffffff" fill-opacity="0.18"/><text x="{}" y="560" font-size="30" font-weight="500">{}</text>"##,
            MARGIN + 28.0,
            escape_xml(label)
        ));
    }
    let site = "forum.kmerhosting.com";
    let site_x = WIDTH as f32 - MARGIN - width_of(site, 500, 28.0);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" fill="#ffffff" font-family="Google Sans Flex"><rect width="{WIDTH}" height="{HEIGHT}" fill="#1a73e8"/><circle cx="1130" cy="40" r="300" fill="#1765cc"/><circle cx="1130" cy="40" r="180" fill="#185abc"/><text x="176" y="126" font-size="36" font-weight="700">KmerHosting Community</text>{text}<text x="{site_x}" y="560" font-size="28" font-weight="500" fill="#d2e3fc">{site}</text></svg>"##
    )
}

/// A PNG of 1200 by 630.
fn draw(title: Option<&str>, category: Option<&str>) -> Option<Vec<u8>> {
    let title = title.and_then(drawable);
    let category = category.and_then(drawable);
    let resolvers = Resolvers {
        font: &Fonts,
        ..Resolvers::default()
    };
    let svg = svg(title.as_deref(), category.as_deref());
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &resolvers).ok()?;
    let mut pixels = tiny_skia::Pixmap::new(WIDTH, HEIGHT)?;
    render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixels.as_mut(),
    );
    // Opaque everywhere, so premultiplied and plain colours are the same.
    let mut card = RgbaImage::from_raw(WIDTH, HEIGHT, pixels.take())?;
    if let Some(logo) = &*LOGO {
        // The file has wide empty borders: its sign starts at the margin.
        imageops::overlay(&mut card, logo, 40, 38);
    }
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(card)
        .to_rgb8()
        .write_to(&mut out, ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

const MOST_CARDS: usize = 200;

/// The images drawn lately, by what is written on them.
#[derive(Default)]
pub struct Cards {
    drawn: Mutex<HashMap<(String, String), Bytes>>,
}

async fn card(state: &Shared, title: String, category: String) -> Result<Bytes, ApiError> {
    let key = (title, category);
    let cards = &state.content.cards.drawn;
    if let Some(card) = cards
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        return Ok(card.clone());
    }
    let permit = state
        .content
        .rendering
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| ApiError::unavailable())?;
    let (title, category) = key.clone();
    let card = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let some = |text: &str| (!text.is_empty()).then(|| text.to_string());
        draw(some(&title).as_deref(), some(&category).as_deref())
    })
    .await
    .ok()
    .flatten()
    .map(Bytes::from)
    .ok_or_else(|| {
        tracing::error!("a link image could not be drawn");
        ApiError::unavailable()
    })?;
    let mut cards = cards.lock().unwrap_or_else(PoisonError::into_inner);
    if cards.len() >= MOST_CARDS {
        cards.clear();
    }
    cards.insert(key, card.clone());
    Ok(card)
}

/// GET /og/default.png and /og/{id}.png: what everyone can see, whoever asks.
async fn image(
    State(state): State<Shared>,
    context: Context,
    Path(file): Path<String>,
) -> Response {
    let result: Result<Bytes, ApiError> = async {
        let name = file.strip_suffix(".png").ok_or_else(ApiError::not_found)?;
        if name == "default" {
            return card(&state, String::new(), String::new()).await;
        }
        let id = number(name)?;
        let visitor = Context {
            session: None,
            locale: crate::locale::DEFAULT,
            ..context.clone()
        };
        let mut tx = state.db.begin(&visitor).await?;
        let topic = query::summaries(&mut tx, &state, &visitor, &[id])
            .await?
            .pop()
            .ok_or_else(ApiError::not_found)?;
        drop(tx);
        card(&state, topic.title, topic.category.name).await
    }
    .await;
    match result {
        Ok(card) => (
            [
                (CONTENT_TYPE, "image/png"),
                (CACHE_CONTROL, "public, max-age=86400"),
            ],
            card,
        )
            .into_response(),
        Err(error) => fail(&state, &context, error),
    }
}

pub fn routes() -> Router<Shared> {
    Router::new().route("/og/{file}", get(image))
}

/// The address of a topic's image. It changes with the title, so that sites ask for the new one.
pub fn address(origin: &str, id: i64, title: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(title.as_bytes());
    format!(
        "{origin}/og/{id}.png?v={:02x}{:02x}{:02x}",
        hash[0], hash[1], hash[2]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_the_fonts_have() {
        assert_eq!(
            drawable("Où est mon VPS ?").as_deref(),
            Some("Où est mon VPS ?")
        );
        assert_eq!(
            drawable("Máy chủ ảo, Łódź, İstanbul").as_deref(),
            Some("Máy chủ ảo, Łódź, İstanbul")
        );
        assert_eq!(drawable("Done 😀 now").as_deref(), Some("Done now"));
        for other in [
            "如何设置域名",
            "كيف أغير",
            "Как настроить",
            "VPS を使う",
            "😀",
            "",
        ] {
            assert_eq!(drawable(other), None, "{other}");
        }
    }

    /// Every size of title stays inside the image.
    #[test]
    fn titles_fit() {
        for title in [
            "Hi all".to_string(),
            "How do I point my domain to a VPS with DirectAdmin and a free certificate?".into(),
            "word ".repeat(32).trim().into(),
            "W".repeat(160),
            "WWWWWWWW ".repeat(17).trim().into(),
        ] {
            let (size, lines) = title_lines(&title);
            assert!(
                lines.len() <= 5 && lines.len() as f32 * size * 1.18 <= 340.0,
                "{title}"
            );
            for line in &lines {
                assert!(
                    width_of(line, 700, size) <= WIDTH as f32 - 2.0 * MARGIN,
                    "{line}"
                );
            }
        }
    }

    #[test]
    fn draws_a_png() {
        // KEEP_CARDS=<folder> keeps the images to look at them.
        let folder = std::env::var("KEEP_CARDS").ok();
        for (name, title, category) in [
            ("default", None, None),
            (
                "short",
                Some("How to reset the root password of a VPS?"),
                Some("VPS Hosting"),
            ),
            (
                "accents",
                Some("Où trouver l'adresse de mon serveur ? Máy chủ ảo, Łódź & <b>"),
                Some("Domains and DNS"),
            ),
            (
                "long",
                Some(
                    "I moved my WordPress website from another company to Shared Hosting and now every page except the home page answers 404, what should I look at first today?",
                ),
                Some("Shared Hosting"),
            ),
            ("chinese", Some("如何设置域名"), Some("Domains and DNS")),
        ] {
            let png = draw(title, category).unwrap();
            let image = image::load_from_memory_with_format(&png, ImageFormat::Png)
                .unwrap()
                .to_rgb8();
            assert_eq!(image.dimensions(), (WIDTH, HEIGHT));
            // Something is written: white where the site's name is.
            let white = image
                .enumerate_pixels()
                .filter(|(x, y, pixel)| {
                    *x > 170 && *x < 620 && *y > 90 && *y < 140 && pixel.0 == [255, 255, 255]
                })
                .count();
            assert!(white > 500, "{name}: {white}");
            if let Some(folder) = &folder {
                std::fs::write(format!("{folder}/{name}.png"), png).unwrap();
            }
        }
    }
}
