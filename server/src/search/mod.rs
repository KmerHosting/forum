//! Word search, similar topics and, when the model is installed, search by meaning.
//!
//! `find` ranks topics in up to three ways: the words (full-text vectors), nearly the same words
//! (trigrams, for typing mistakes and for languages written without spaces) and the meaning
//! (embeddings). The lists are joined by reciprocal rank fusion. Every query runs as the visitor,
//! so row level security decides what can be found.

mod engine;
mod highlight;
#[cfg(feature = "semantic")]
mod model;
mod rank;
mod words;

use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

use crate::app::{Shared, answer};
use crate::content::model::{Filters, Paging, SearchHit, TopicSummary};
use crate::content::query;
use crate::context::Context;
use crate::error::ApiError;
use crate::{locale, safety};

pub use engine::{DIMENSIONS, Embedder, Engine, Text, refresh_all};
use rank::Hit;
use words::Scope;

const PER_PAGE: usize = 20;
/// Topics looked at for one search. More pages would only show weaker and weaker matches.
const MOST_RESULTS: usize = 200;
const MOST_CHARACTERS: usize = 200;
const SIMILAR: usize = 5;

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/search", get(search))
        .route("/api/similar", get(similar))
}

pub fn spawn(state: &Shared) {
    engine::spawn(state);
}

/// The topic's title or text changed, or it became public. Called after the commit.
pub fn changed(state: &Shared, topic_id: i64) {
    state.search.note_change(topic_id);
}

/// One line, at most `MOST_CHARACTERS`. None: too short to search for.
fn clean(query: &str) -> Option<String> {
    let query: String = query
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MOST_CHARACTERS * 2)
        .collect();
    let query: String = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MOST_CHARACTERS)
        .collect();
    (query.chars().filter(|c| c.is_alphanumeric()).count() >= 2).then_some(query)
}

/// The results of the search page and of `GET /api/search`. The category is read from the address,
/// as the page's form sends it: `Filters` has no field for it. `sort=new` lists the newest first.
pub async fn find(
    state: &Shared,
    context: &Context,
    text: &str,
    filters: &Filters,
) -> Result<(Vec<SearchHit>, Paging), ApiError> {
    let page = filters.page.max(1);
    let nothing = Paging {
        page,
        pages: 1,
        total: 0,
    };
    let Some(text) = clean(text) else {
        return Ok((Vec::new(), nothing));
    };
    safety::limit(state, context, "search").await?;
    let newest = filters.sort == "new";
    let scope = Scope::new(filters, parameter(context, "category"));
    // Before the transaction, so that no connection waits for the model.
    let vector = if newest {
        None
    } else {
        state.search.embed_query(&text).await
    };
    let mut tx = words::begin(state, context).await?;
    let mut lists = vec![words::strict(&mut tx, context.locale, &text, &scope).await?];
    if lists[0].len() < words::ENOUGH || words::has_no_spaces(&text) {
        lists.push(words::loose(&mut tx, context.locale, &text, &scope).await?);
    }
    if let Some(vector) = vector {
        lists.push(words::nearest(&mut tx, vector, &scope).await?);
    }
    let mut hits = rank::fuse(lists);
    hits.truncate(MOST_RESULTS);
    if newest {
        // Topic numbers grow with time.
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.topic));
    }
    let total = hits.len();
    let first = usize::try_from(page - 1).unwrap_or(usize::MAX);
    let wanted: Vec<Hit> = hits
        .into_iter()
        .skip(first.saturating_mul(PER_PAGE))
        .take(PER_PAGE)
        .collect();
    let ids: Vec<i64> = wanted.iter().map(|hit| hit.topic).collect();
    let topics = query::summaries(&mut tx, state, context, &ids).await?;
    let snippets = words::snippets(&mut tx, context.locale, &text, &wanted).await?;
    let results = topics
        .into_iter()
        .map(|topic| {
            let position = wanted
                .iter()
                .find(|hit| hit.topic == topic.id)
                .and_then(|hit| hit.position)
                .filter(|position| *position > 1);
            let snippet_html = snippets
                .get(&topic.id)
                .map(|raw| highlight::html(raw, &text))
                .unwrap_or_default();
            SearchHit {
                topic,
                snippet_html,
                position,
            }
        })
        .collect();
    let paging = Paging {
        page,
        pages: total.div_ceil(PER_PAGE).max(1) as i64,
        total: total as i64,
    };
    Ok((results, paging))
}

/// Open topics close to a title being typed, at most `SIMILAR`.
async fn find_similar(
    state: &Shared,
    context: &Context,
    title: &str,
    language: Option<&str>,
) -> Result<Vec<TopicSummary>, ApiError> {
    let Some(title) = clean(title).filter(|title| title.chars().count() >= 5) else {
        return Ok(Vec::new());
    };
    safety::limit(state, context, "similar").await?;
    let language = language
        .and_then(locale::normalize)
        .unwrap_or(context.locale);
    let vector = state.search.embed_query(&title).await;
    let scope = Scope::default();
    let mut tx = words::begin(state, context).await?;
    let mut lists = vec![words::loose(&mut tx, language, &title, &scope).await?];
    if let Some(vector) = vector {
        lists.push(words::nearest(&mut tx, vector, &scope).await?);
    }
    let ids: Vec<i64> = rank::fuse(lists)
        .iter()
        .map(|hit| hit.topic)
        .take(SIMILAR)
        .collect();
    query::summaries(&mut tx, state, context, &ids).await
}

/// A value of the address, unless it is empty.
fn parameter(context: &Context, name: &str) -> Option<String> {
    let query = context.query.as_deref()?;
    form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty() && value.len() <= 1000)
}

async fn search(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let value = |name| parameter(&context, name);
        let filters = Filters {
            sort: value("sort").unwrap_or_default(),
            kind: value("kind"),
            language: value("language"),
            status: value("status"),
            tag: None,
            page: value("page")
                .and_then(|page| page.parse().ok())
                .unwrap_or(1),
        };
        let text = value("q").unwrap_or_default();
        let (results, page) = find(&state, &context, &text, &filters).await?;
        Ok(Json(json!({ "results": results, "page": page })))
    };
    answer(&state, &context, result.await)
}

async fn similar(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let title = parameter(&context, "title").unwrap_or_default();
        let language = parameter(&context, "language");
        find_similar(&state, &context, &title, language.as_deref())
            .await
            .map(Json)
    };
    answer(&state, &context, result.await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_bounded() {
        assert_eq!(clean("  how \n to\t ssh "), Some("how to ssh".into()));
        assert_eq!(clean("a"), None);
        assert_eq!(clean("  !! ?"), None);
        assert_eq!(clean("域名"), Some("域名".into()));
        assert_eq!(clean(&"word ".repeat(500)).unwrap().chars().count(), 200);
    }
}
