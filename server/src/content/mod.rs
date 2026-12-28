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
