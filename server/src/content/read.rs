//! The reading half of the API.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::media::small_avatar;
use super::model::*;
use super::query::{self, Address, Scope};
use super::{number, write};
use crate::app::{AppState, Shared, answer};
use crate::context::{Context, Role};
use crate::error::ApiError;
use crate::safety;

/// The first value of a name in the address, at most 100 characters.
pub fn parameter(context: &Context, name: &str) -> Option<String> {
    form_urlencoded::parse(context.query.as_deref()?.as_bytes())
        .take(20)
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.chars().take(100).collect())
}

/// GET /api/categories
pub async fn categories(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let mut tx = state.db.begin(&context).await?;
        let categories = query::categories(&mut tx, &state, &context).await?;
        Ok(Json(categories.tree))
    }
    .await;
    answer(&state, &context, result)
}

/// GET /api/topics: the lists of the pages. `bookmarked=1` for the member's own bookmarks.
pub async fn topics(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let filters = query::filters(context.query.as_deref(), "home");
        let mut tx = state.db.begin(&context).await?;
        let scope = if parameter(&context, "bookmarked").as_deref() == Some("1") {
            Scope::Bookmarks(context.require_member()?.id)
        } else if let Some(slug) = parameter(&context, "category") {
            let categories = query::categories(&mut tx, &state, &context).await?;
            let (_, ids) = categories.find(&slug).ok_or_else(ApiError::not_found)?;
            Scope::Categories(ids)
        } else {
            Scope::All
        };
        let (topics, page) = query::topics(&mut tx, &state, &context, &scope, &filters).await?;
        Ok(Json(json!({ "topics": topics, "page": page })))
    }
    .await;
    answer(&state, &context, result)
}

/// GET /api/topics/{id}. A merged topic answers 404 with the number of the other one in `topic`.
pub async fn topic(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
) -> Response {
    let result = async {
        let id = number(&id)?;
        let page = query::filters(context.query.as_deref(), "topic").page;
        let mut tx = state.db.begin(&context).await?;
        match query::address(&mut tx, id).await? {
            Address::Here { .. } => {}
            Address::Moved { id, .. } => return Err(ApiError::not_found().with("topic", id)),
            Address::Gone => return Err(ApiError::new(StatusCode::GONE, "not_found")),
            Address::Unknown => return Err(ApiError::not_found()),
        }
        let found = query::topic(&mut tx, &state, &context, id, page).await?;
        Ok(Json(found.ok_or_else(ApiError::not_found)?.topic))
    }
    .await;
    answer(&state, &context, result)
}

/// GET /api/posts/{id}/source: the text as it was typed, to edit or quote it.
pub async fn source(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
) -> Response {
    let result = async {
        context.require_member()?;
        let source = write::post_source(&state, &context, number(&id)?).await?;
        // Their own removed post is no longer theirs to read again.
        if source.state == "deleted" && context.require_staff(Role::Moderator).is_err() {
            return Err(ApiError::not_found());
        }
        let mut body = json!({ "body": source.body });
        if source.position == 1 {
            body["title"] = source.title.into();
            body["tags"] = source.tags.into();
            body["language"] = source.language.into();
        }
        Ok(Json(body))
    }
    .await;
    answer(&state, &context, result)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Revision {
    /// Null when the account is gone.
    editor: Option<Author>,
    /// When this text was replaced.
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    title: Option<String>,
    body: String,
}

#[derive(sqlx::FromRow)]
struct RevisionRow {
    created_at: OffsetDateTime,
    title: Option<String>,
    body_md: String,
    handle: Option<String>,
    avatar_path: Option<String>,
    role: Option<String>,
    trust_level: Option<i16>,
    reputation: Option<i32>,
}

/// GET /api/posts/{id}/history: the texts before each edit, for the author and the staff.
pub async fn history(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
) -> Response {
    let result = async {
        context.require_member()?;
        let id = number(&id)?;
        let mut tx = state.db.begin(&context).await?;
        let author: i64 = sqlx::query_scalar("select author_id from forum.posts where id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        if context.member_id() != Some(author) && context.require_staff(Role::Moderator).is_err() {
            return Err(ApiError::forbidden("not_allowed"));
        }
        let rows: Vec<RevisionRow> = sqlx::query_as(
            "select r.created_at, r.title, r.body_md, a.handle, a.avatar_path, a.role, a.trust_level, a.reputation
             from forum.post_revisions r left join forum.members a on a.id = r.editor_id
             where r.post_id = $1 order by r.id desc limit 50",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        let revisions: Vec<Revision> = rows
            .into_iter()
            .map(|row| Revision {
                editor: match (row.handle, row.role, row.trust_level, row.reputation) {
                    (Some(handle), Some(role), Some(trust_level), Some(reputation)) => {
                        Some(Author {
                            handle,
                            avatar: avatar(&state, row.avatar_path),
                            role,
                            trust_level,
                            reputation,
                        })
                    }
                    _ => None,
                },
                created_at: row.created_at,
                title: row.title,
                body: row.body_md,
            })
            .collect();
        Ok(Json(revisions))
    }
    .await;
    answer(&state, &context, result)
}

fn avatar(state: &AppState, path: Option<String>) -> Option<String> {
    path.map(|path| state.media_url(&small_avatar(&path)))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub key: String,
    pub payload: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// GET /api/drafts
pub async fn drafts(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let member = context.require_member()?.id;
        let mut tx = state.db.begin(&context).await?;
        let drafts: Vec<Draft> = sqlx::query_as(
            "select key, payload, updated_at from forum.drafts where member_id = $1 order by updated_at desc limit 50",
        )
        .bind(member)
        .fetch_all(&mut *tx)
        .await?;
        Ok(Json(drafts))
    }
    .await;
    answer(&state, &context, result)
}

/// GET /api/drafts/{key}: `null` when nothing is kept under this key.
pub async fn draft(
    State(state): State<Shared>,
    context: Context,
    Path(key): Path<String>,
) -> Response {
    let result = async {
        let member = context.require_member()?.id;
        let mut tx = state.db.begin(&context).await?;
        let draft: Option<Draft> = sqlx::query_as(
            "select key, payload, updated_at from forum.drafts where member_id = $1 and key = $2",
        )
        .bind(member)
        .bind(&key)
        .fetch_optional(&mut *tx)
        .await?;
        Ok(Json(draft))
    }
    .await;
    answer(&state, &context, result)
}

/// GET /api/tags?q=: tags that begin with these letters, the most used first.
pub async fn tags(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let typed = parameter(&context, "q").unwrap_or_default();
        let typed = typed.trim().to_lowercase();
        let mut tx = state.db.begin(&context).await?;
        let tags: Vec<(String, i32)> = if typed.is_empty() {
            query::tags(&mut tx, 20).await?
        } else {
            sqlx::query_as(
                "select slug, topic_count from forum.tags where starts_with(slug, $1) and not is_blocked and topic_count > 0
                 order by topic_count desc, slug limit 20",
            )
            .bind(&typed)
            .fetch_all(&mut *tx)
            .await?
        };
        let tags: Vec<Value> = tags
            .into_iter()
            .map(|(slug, count)| json!({ "slug": slug, "topicCount": count }))
            .collect();
        Ok(Json(tags))
    }
    .await;
    answer(&state, &context, result)
}

/// GET /api/mentions?q=: members whose name begins with these letters, for the editor.
pub async fn mentions(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        context.require_member()?;
        safety::limit(&state, &context, "mentions").await?;
        let typed = parameter(&context, "q").unwrap_or_default().to_lowercase();
        let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
        if typed.is_empty() || typed.len() > 30 || !typed.bytes().all(known) {
            return Ok(Json(Vec::new()));
        }
        let mut tx = state.db.begin(&context).await?;
        let rows: Vec<(String, Option<String>, String, i16, i32)> = sqlx::query_as(
            "select handle, avatar_path, role, trust_level, reputation from forum.members
             where starts_with(lower(handle), $1) and state <> 'banned'
             order by lower(handle) <> $1, last_seen_at desc, id limit 8",
        )
        .bind(&typed)
        .fetch_all(&mut *tx)
        .await?;
        let members: Vec<Author> = rows
            .into_iter()
            .map(|(handle, path, role, trust_level, reputation)| Author {
                handle,
                avatar: avatar(&state, path),
                role,
                trust_level,
                reputation,
            })
            .collect();
        Ok(Json(members))
    }
    .await;
    answer(&state, &context, result)
}
