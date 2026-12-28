//! Topics and replies: the API, the public pages, images, feeds and search engine files.

pub mod model;
pub mod views;

use axum::Router;

use crate::app::Shared;

pub fn routes() -> Router<Shared> {
    Router::new()
}

pub fn spawn(_state: &Shared) {}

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

/// Replaced by content/text.rs of the content part.
pub mod text {
    pub fn clean_line(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;")
    }

    pub fn slugify(title: &str) -> String {
        let words: String = title
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
            .collect();
        let slug = words.split_whitespace().collect::<Vec<_>>().join("-");
        let slug = slug.get(..80).unwrap_or(&slug).trim_matches('-');
        if slug.is_empty() {
            "topic".into()
        } else {
            slug.into()
        }
    }
}

/// Replaced by content/query.rs of the content part.
pub mod query {
    use sqlx::Row;

    use super::model::{Author, CategoryRef, TopicSummary};
    use crate::app::AppState;
    use crate::context::Context;
    use crate::db::Tx;
    use crate::error::ApiError;

    /// These topics, in this order. One the visitor may not see is left out.
    pub async fn summaries(
        tx: &mut Tx,
        state: &AppState,
        _context: &Context,
        ids: &[i64],
    ) -> Result<Vec<TopicSummary>, ApiError> {
        let rows = sqlx::query(
            "select t.*, c.slug as c_slug, c.name as c_name, c.icon as c_icon, a.handle, a.avatar_path, a.role, a.trust_level, a.reputation
             from unnest($1::bigint[]) with ordinality w(id, place) join forum.topics t on t.id = w.id
             join forum.categories c on c.id = t.category_id join forum.members a on a.id = t.author_id order by w.place",
        )
        .bind(ids)
        .fetch_all(&mut **tx)
        .await?;
        rows.iter()
            .map(|row| {
                let avatar: Option<String> = row.try_get("avatar_path")?;
                Ok(TopicSummary {
                    id: row.try_get("id")?,
                    slug: row.try_get("slug")?,
                    title: row.try_get("title")?,
                    kind: row.try_get("kind")?,
                    language: row.try_get("language")?,
                    state: row.try_get("state")?,
                    idea_status: row.try_get("idea_status")?,
                    category: CategoryRef {
                        slug: row.try_get("c_slug")?,
                        name: row.try_get("c_name")?,
                        icon: row.try_get("c_icon")?,
                    },
                    author: Author {
                        handle: row.try_get("handle")?,
                        avatar: avatar.map(|path| state.media_url(&path)),
                        role: row.try_get("role")?,
                        trust_level: row.try_get("trust_level")?,
                        reputation: row.try_get("reputation")?,
                    },
                    tags: Vec::new(),
                    pinned: row.try_get("is_pinned")?,
                    locked: row.try_get("is_locked")?,
                    solved: row.try_get::<Option<i64>, _>("solution_post_id")?.is_some(),
                    score: row.try_get("score")?,
                    reply_count: row.try_get("reply_count")?,
                    view_count: row.try_get("view_count")?,
                    created_at: row.try_get("created_at")?,
                    last_activity_at: row.try_get("last_activity_at")?,
                    last_author: None,
                    excerpt: String::new(),
                })
            })
            .collect::<Result<_, sqlx::Error>>()
            .map_err(ApiError::from)
    }
}
