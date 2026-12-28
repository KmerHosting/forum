//! Topics and replies: the API, the public pages, images, feeds and search engine files.
//!
//! `write` changes, `read` answers the API, `pages` the HTML, `feeds` the files for search engines
//! and readers. They all read through `query`.

pub mod cache;
pub mod feeds;
pub mod highlight;
pub mod legacy;
pub mod markdown;
pub mod media;
pub mod model;
pub mod og;
pub mod pages;
pub mod query;
pub mod read;
pub mod seo;
pub mod text;
pub mod views;
pub mod write;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, patch, post};
use tokio::sync::Semaphore;

use crate::app::Shared;
use crate::config::Config;
use crate::error::ApiError;

/// What the content keeps in memory.
pub struct Engine {
    pub pages: cache::Pages,
    pub views: cache::Views,
    pub media: media::MediaStore,
    pub cards: og::Cards,
    /// One image at a time: a large one takes several hundred megabytes for a second.
    pub uploads: Arc<Semaphore>,
    /// Texts being rendered at the same time: colouring code takes a processor for a while.
    pub rendering: Arc<Semaphore>,
}

impl Engine {
    pub fn new(config: &Config) -> Self {
        Self {
            pages: cache::Pages::default(),
            views: cache::Views::default(),
            media: media::MediaStore::new(config),
            cards: og::Cards::default(),
            uploads: Arc::new(Semaphore::new(1)),
            rendering: Arc::new(Semaphore::new(2)),
        }
    }
}

pub fn routes() -> Router<Shared> {
    let uploads = Router::new()
        .route("/api/uploads", post(media::upload))
        .route(
            "/api/me/avatar",
            post(media::upload_avatar).delete(media::remove_avatar),
        )
        // The file and the few lines of the form around it.
        .layer(DefaultBodyLimit::max(media::MAX_BYTES + 16 * 1024));
    Router::new()
        .route("/api/categories", get(read::categories))
        .route("/api/topics", get(read::topics).post(write::create_topic))
        .route("/api/topics/{id}", get(read::topic))
        .route("/api/topics/{id}/posts", post(write::create_post))
        .route("/api/posts/{id}/source", get(read::source))
        .route("/api/posts/{id}/history", get(read::history))
        .route(
            "/api/posts/{id}",
            patch(write::edit_post).delete(write::delete_post),
        )
        .route("/api/posts/{id}/restore", post(write::restore_post))
        .route("/api/preview", post(write::preview))
        .route("/api/drafts", get(read::drafts))
        .route(
            "/api/drafts/{key}",
            get(read::draft)
                .put(write::save_draft)
                .merge(delete(write::remove_draft)),
        )
        .route("/api/tags", get(read::tags))
        .route("/api/mentions", get(read::mentions))
        .merge(uploads)
        .merge(pages::routes())
        .merge(feeds::routes())
        .merge(og::routes())
        .merge(legacy::routes())
}

pub fn spawn(state: &Shared) {
    media::spawn(state);
    let state = Arc::clone(state);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            if state.content.views.flush(&state).await.is_err() {
                tracing::warn!("views were not written; they wait for the next minute");
            }
        }
    });
}

/// A number in an address. Anything else is a page that does not exist.
fn number(text: &str) -> Result<i64, ApiError> {
    let digits = !text.is_empty() && text.len() <= 15 && text.bytes().all(|b| b.is_ascii_digit());
    match text.parse() {
        Ok(number) if digits && number > 0 => Ok(number),
        _ => Err(ApiError::not_found()),
    }
}

/// Plain text of the previous forum as (Markdown, HTML): it reads as it was typed. Only what Markdown
/// would take for a mark is escaped, so that the author can still edit the text.
pub fn render_plain(text: &str) -> (String, String) {
    let line = |line: &str| {
        let mut out = String::new();
        for (index, word) in line.split_whitespace().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            if word.starts_with("https://") || word.starts_with("http://") {
                out.push_str(&word.replace('<', "%3C").replace('>', "%3E"));
                continue;
            }
            // "1." and "-" at the start of a line would begin a list.
            let list = index == 0
                && (word.trim_matches(['-', '+', '=']).is_empty()
                    || word
                        .trim_start_matches(|c: char| c.is_ascii_digit())
                        .trim_matches(['.', ')'])
                        .is_empty());
            for c in word.chars() {
                if matches!(
                    c,
                    '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '&' | '$'
                ) || (list && c.is_ascii_punctuation())
                {
                    out.push('\\');
                }
                out.push(c);
            }
        }
        out
    };
    // Two spaces at the end keep a line break inside a paragraph.
    let markdown = text
        .lines()
        .map(line)
        .collect::<Vec<_>>()
        .join("  \n")
        .trim_end()
        .to_string();
    let html = text
        .split("\n\n")
        .filter(|paragraph| !paragraph.trim().is_empty())
        .map(|paragraph| {
            let lines: Vec<String> = paragraph
                .lines()
                .map(|line| text::escape(line.trim()))
                .collect();
            format!("<p>{}</p>\n", lines.join("<br>\n"))
        })
        .collect();
    (markdown, html)
}
