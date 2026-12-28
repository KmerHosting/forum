//! The writing half of the API. Each write: who asks, what was typed, `safety::check`, the text
//! rendered, one transaction through the functions of db/050_content.sql (which check everything
//! about rights again), then the notifications and the search.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::Json;
use axum::body::to_bytes;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::markdown::{self, Known, MAX_BODY, Rendered, Settings};
use super::text::{clean, clean_line, slugify};
use super::{number, query, views};
use crate::app::{AppState, Shared, answer};
use crate::context::{Context, Role};
use crate::db::Tx;
use crate::error::ApiError;
use crate::safety::{self, Submission};
use crate::{community, search};

/// 40,000 characters of any script, escaped as JSON, and the fields around them.
const MAX_REQUEST: usize = 512 * 1024;

async fn read_json<T: DeserializeOwned>(request: Request) -> Result<T, ApiError> {
    let is_json = request
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("application/json"));
    if !is_json {
        return Err(ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "invalid"));
    }
    let bytes = to_bytes(request.into_body(), MAX_REQUEST)
        .await
        .map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "text_too_long"))?;
    serde_json::from_slice(&bytes).map_err(|_| ApiError::bad_request("invalid"))
}

// What was typed -------------------------------------------------------------------------------

fn checked_body(typed: &str) -> Result<String, ApiError> {
    let body = clean(typed).trim_end().trim_start_matches('\n').to_string();
    if body.trim().is_empty() {
        return Err(ApiError::bad_request("text_missing"));
    }
    if body.chars().count() > MAX_BODY {
        return Err(ApiError::bad_request("text_too_long").with("max", MAX_BODY));
    }
    Ok(body)
}

fn checked_title(typed: &str) -> Result<String, ApiError> {
    let title = clean_line(typed);
    if !(5..=160).contains(&title.chars().count()) {
        return Err(ApiError::bad_request("title_length"));
    }
    Ok(title)
}

fn checked_language(typed: &str) -> Result<&'static str, ApiError> {
    crate::locale::SUPPORTED
        .into_iter()
        .find(|code| *code == typed)
        .ok_or_else(|| ApiError::bad_request("invalid"))
}

/// Lower case, spaces as dashes, at most five.
fn checked_tags(typed: &[String]) -> Result<Vec<String>, ApiError> {
    let mut tags: Vec<String> = Vec::new();
    for tag in typed.iter().take(20) {
        let tag = clean_line(tag).to_lowercase().replace([' ', '_'], "-");
        if tag.is_empty() || tags.contains(&tag) {
            continue;
        }
        if !query::is_tag(&tag) {
            return Err(ApiError::bad_request("tag_invalid"));
        }
        tags.push(tag);
    }
    if tags.len() > 5 {
        return Err(ApiError::bad_request("too_many_tags"));
    }
    Ok(tags)
}

// Rendering ------------------------------------------------------------------------------------

/// Looks up what the text refers to and renders it, away from the threads that answer requests.
pub async fn render(
    state: &AppState,
    context: &Context,
    body: String,
    topic: Option<i64>,
    trusted: bool,
) -> Result<Rendered, ApiError> {
    let references = markdown::references(&body);
    let mut known = Known::default();
    let mut tx = state.db.begin(context).await?;
    if !references.handles.is_empty() {
        let names: Vec<String> = references
            .handles
            .iter()
            .map(|h| h.to_lowercase())
            .collect();
        let members: Vec<String> = sqlx::query_scalar(
            "select handle from forum.members where lower(handle) = any ($1) and state <> 'banned'",
        )
        .bind(&names)
        .fetch_all(&mut *tx)
        .await?;
        known.members = members
            .into_iter()
            .map(|handle| (handle.to_lowercase(), handle))
            .collect::<HashMap<_, _>>();
    }
    if !references.topics.is_empty() {
        let topics: Vec<i64> = sqlx::query_scalar(
            "select id from forum.topics where id = any ($1) and state = 'published'",
        )
        .bind(&references.topics)
        .fetch_all(&mut *tx)
        .await?;
        known.topics = topics.into_iter().collect::<HashSet<_>>();
    }
    // The connection goes back before the wait for a processor.
    drop(tx);
    let origin = state.config.origin.clone();
    let media = state.config.media_base().to_string();
    let permit = tokio::time::timeout(
        Duration::from_secs(10),
        state.content.rendering.clone().acquire_owned(),
    )
    .await
    .map_err(|_| ApiError::unavailable())?
    .map_err(|_| ApiError::unavailable())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let settings = Settings {
            origin: &origin,
            media: &media,
            topic,
            trusted,
        };
        markdown::render(&body, &known, &settings)
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "a text could not be rendered");
        ApiError::bad_request("invalid")
    })
}

/// Links without `nofollow`: trust level 3, or staff.
fn is_trusted(trust_level: i16, role: &str) -> bool {
    trust_level >= 3 || role != "member"
}

fn member_is_trusted(context: &Context) -> bool {
    context
        .member()
        .is_some_and(|member| member.trust_level >= 3 || member.role > Role::Member)
}

/// After the last write of a transaction: who to tell, then the draft that is no longer needed.
async fn publish(
    tx: &mut Tx,
    context: &Context,
    post: i64,
    state: &str,
    draft: &str,
) -> Result<Vec<i64>, ApiError> {
    sqlx::query("delete from forum.drafts where member_id = $1 and key = $2")
        .bind(context.member_id())
        .bind(draft)
        .execute(&mut **tx)
        .await?;
    if state != "published" {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar("select forum.notify_post($1)")
        .bind(post)
        .fetch_one(&mut **tx)
        .await?)
}

/// Once committed.
fn changed(state: &Shared, topic: i64, wake: &[i64]) {
    state.content.pages.clear();
    if !wake.is_empty() {
        community::wake(state, wake);
    }
    search::changed(state, topic);
}

// Topics and replies ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewTopic {
    category: String,
    kind: String,
    title: String,
    language: String,
    body: String,
    #[serde(default)]
    tags: Vec<String>,
    captcha: Option<String>,
    website: Option<String>,
    #[serde(default)]
    confirm_private_data: bool,
}

/// POST /api/topics
pub async fn create_topic(
    State(state): State<Shared>,
    context: Context,
    request: Request,
) -> Response {
    let result = async {
        context.require_writer()?;
        let typed: NewTopic = read_json(request).await?;
        let title = checked_title(&typed.title)?;
        let body = checked_body(&typed.body)?;
        let language = checked_language(&typed.language)?;
        let tags = checked_tags(&typed.tags)?;
        if !query::KINDS.contains(&typed.kind.as_str()) {
            return Err(ApiError::bad_request("invalid"));
        }
        let verdict = safety::check(
            &state,
            &context,
            Submission {
                action: "topic",
                title: Some(&title),
                tags: &tags,
                body_md: &body,
                captcha: typed.captcha.as_deref(),
                honeypot: typed.website.as_deref(),
                confirmed_private_data: typed.confirm_private_data,
            },
        )
        .await?;
        let trusted = member_is_trusted(&context);
        let rendered = render(&state, &context, body.clone(), None, trusted).await?;
        let mut tx = state.db.begin(&context).await?;
        let slug = slugify(&title);
        let (topic, post, status): (i64, i64, String) = sqlx::query_as(
            "select topic_id, post_id, state from forum.create_topic($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(&typed.category)
        .bind(&typed.kind)
        .bind(&title)
        .bind(&slug)
        .bind(language)
        .bind(&body)
        .bind(&rendered.html)
        .bind(&tags)
        .bind(&rendered.mentions)
        .bind(&verdict.content_hash)
        .bind(&verdict.hold)
        .fetch_one(&mut *tx)
        .await?;
        let wake = publish(&mut tx, &context, post, &status, "new-topic").await?;
        tx.commit().await?;
        changed(&state, topic, &wake);
        let url = context.href(&format!("/topics/{topic}/{slug}"));
        Ok((
            StatusCode::CREATED,
            Json(json!({ "id": topic, "slug": slug, "state": status, "url": url })),
        ))
    }
    .await;
    answer(&state, &context, result)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewPost {
    body: String,
    reply_to: Option<i32>,
    captcha: Option<String>,
    website: Option<String>,
    #[serde(default)]
    confirm_private_data: bool,
}

/// POST /api/topics/{id}/posts
pub async fn create_post(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        context.require_writer()?;
        let topic = number(&id)?;
        let typed: NewPost = read_json(request).await?;
        let body = checked_body(&typed.body)?;
        // Before the checks, which count a use and spend the captcha: a topic that is closed or
        // was removed refuses at once.
        let mut tx = state.db.begin(&context).await?;
        let locked: bool = sqlx::query_scalar(
            "select is_locked or state <> 'published' from forum.topics where id = $1",
        )
        .bind(topic)
        .fetch_one(&mut *tx)
        .await?;
        if locked && context.require_staff(Role::Moderator).is_err() {
            return Err(ApiError::forbidden("topic_locked"));
        }
        drop(tx);
        let verdict = safety::check(
            &state,
            &context,
            Submission {
                action: "reply",
                title: None,
                tags: &[],
                body_md: &body,
                captcha: typed.captcha.as_deref(),
                honeypot: typed.website.as_deref(),
                confirmed_private_data: typed.confirm_private_data,
            },
        )
        .await?;
        let trusted = member_is_trusted(&context);
        let rendered = render(&state, &context, body.clone(), Some(topic), trusted).await?;
        let mut tx = state.db.begin(&context).await?;
        let (post, position, status): (i64, i32, String) = sqlx::query_as(
            "select post_id, post_position, state from forum.create_post($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(topic)
        .bind(typed.reply_to)
        .bind(&body)
        .bind(&rendered.html)
        .bind(&rendered.mentions)
        .bind(&verdict.content_hash)
        .bind(&verdict.hold)
        .fetch_one(&mut *tx)
        .await?;
        let draft = format!("topic:{topic}");
        let wake = publish(&mut tx, &context, post, &status, &draft).await?;
        let (summary, shown) = query::one_post(&mut tx, &state, &context, post).await?;
        tx.commit().await?;
        changed(&state, topic, &wake);
        let html = views::post(&state, &context, &summary, &shown).into_string();
        Ok((
            StatusCode::CREATED,
            Json(json!({ "id": post, "position": position, "state": status, "html": html })),
        ))
    }
    .await;
    answer(&state, &context, result)
}

/// A post as its author typed it.
#[derive(sqlx::FromRow)]
pub struct Source {
    pub topic: i64,
    pub author: i64,
    pub position: i32,
    pub state: String,
    pub body: String,
    pub title: String,
    pub language: String,
    pub tags: Vec<String>,
    pub author_trust: i16,
    pub author_role: String,
}

pub async fn post_source(
    state: &AppState,
    context: &Context,
    post: i64,
) -> Result<Source, ApiError> {
    let mut tx = state.db.begin(context).await?;
    Ok(sqlx::query_as(
        "select t.id as topic, p.author_id as author, p.position, p.state, p.body_md as body, t.title, t.language,
           a.trust_level as author_trust, a.role as author_role,
           coalesce((select array_agg(g.slug order by g.slug) from forum.topic_tags x join forum.tags g on g.id = x.tag_id where x.topic_id = t.id), '{}') as tags
         from forum.posts p join forum.topics t on t.id = p.topic_id join forum.members a on a.id = p.author_id where p.id = $1",
    )
    .bind(post)
    .fetch_one(&mut *tx)
    .await?)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PostEdit {
    body: Option<String>,
    title: Option<String>,
    tags: Option<Vec<String>>,
    language: Option<String>,
    #[serde(default)]
    confirm_private_data: bool,
}

/// PATCH /api/posts/{id}. A field that is missing stays as it is.
pub async fn edit_post(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        context.require_writer()?;
        let post = number(&id)?;
        let typed: PostEdit = read_json(request).await?;
        let title = typed.title.as_deref().map(checked_title).transpose()?;
        let body = typed.body.as_deref().map(checked_body).transpose()?;
        let language = typed
            .language
            .as_deref()
            .map(checked_language)
            .transpose()?;
        let tags = typed.tags.as_deref().map(checked_tags).transpose()?;
        let before = post_source(&state, &context, post).await?;
        let (mut hold, mut hash) = (Vec::new(), None);
        if title.is_some() || body.is_some() {
            let verdict = safety::check(
                &state,
                &context,
                Submission {
                    action: "edit",
                    title: title.as_deref(),
                    tags: tags.as_deref().unwrap_or_default(),
                    body_md: body.as_deref().unwrap_or(&before.body),
                    captcha: None,
                    honeypot: None,
                    confirmed_private_data: typed.confirm_private_data,
                },
            )
            .await?;
            hold = verdict.hold;
            hash = Some(verdict.content_hash);
        } else {
            safety::limit(&state, &context, "edit").await?;
            if let Some(tags) = &tags {
                safety::check_text(&state, &context, &tags.join("\n")).await?;
            }
        }
        let rendered = match &body {
            // The links count as the author's, whoever corrects the text.
            Some(body) => {
                let trusted = is_trusted(before.author_trust, &before.author_role);
                let topic = Some(before.topic);
                Some(render(&state, &context, body.clone(), topic, trusted).await?)
            }
            None => None,
        };
        let mut tx = state.db.begin(&context).await?;
        let status: String =
            sqlx::query_scalar("select forum.edit_post($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)")
                .bind(post)
                .bind(&title)
                .bind(&tags)
                .bind(language)
                .bind(&body)
                .bind(rendered.as_ref().map(|rendered| &rendered.html))
                .bind(rendered.as_ref().map(|rendered| &rendered.mentions))
                .bind(&hash)
                .bind(&hold)
                .bind(title.as_deref().map(slugify))
                .fetch_one(&mut *tx)
                .await?;
        let draft = format!("post:{post}");
        // Only the members newly mentioned hear of it. Nobody does when it is not the author's edit.
        let own = context.member_id() == Some(before.author);
        let told = if own && body.is_some() { &status } else { "" };
        let wake = publish(&mut tx, &context, post, told, &draft).await?;
        let (_, shown) = query::one_post(&mut tx, &state, &context, post).await?;
        tx.commit().await?;
        changed(&state, before.topic, &wake);
        let edited_at = shown
            .edited_at
            .and_then(|at: OffsetDateTime| at.format(&Rfc3339).ok());
        Ok(Json(json!({
            "state": status,
            "bodyHtml": shown.body_html,
            "editedAt": edited_at,
        })))
    }
    .await;
    answer(&state, &context, result)
}

#[derive(Default, Deserialize)]
struct Removal {
    reason: Option<String>,
}

/// DELETE /api/posts/{id}: the reason is optional, and so is the body.
pub async fn delete_post(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        context.require_writer()?;
        let post = number(&id)?;
        let removal: Removal = if request.headers().contains_key("content-type") {
            read_json(request).await?
        } else {
            Removal::default()
        };
        let reason: String = clean_line(&removal.reason.unwrap_or_default())
            .chars()
            .take(1000)
            .collect();
        let topic = post_source(&state, &context, post).await?.topic;
        safety::limit(&state, &context, "delete").await?;
        let mut tx = state.db.begin(&context).await?;
        sqlx::query("select forum.delete_post($1, $2)")
            .bind(post)
            .bind(reason)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        changed(&state, topic, &[]);
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    answer(&state, &context, result)
}

/// POST /api/posts/{id}/restore
pub async fn restore_post(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
) -> Response {
    let result = async {
        context.require_writer()?;
        let post = number(&id)?;
        let topic = post_source(&state, &context, post).await?.topic;
        safety::limit(&state, &context, "delete").await?;
        let mut tx = state.db.begin(&context).await?;
        sqlx::query("select forum.restore_post($1)")
            .bind(post)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        changed(&state, topic, &[]);
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    answer(&state, &context, result)
}

#[derive(Deserialize)]
struct Preview {
    body: String,
}

/// POST /api/preview: the text as it would be published. Nothing is kept.
pub async fn preview(State(state): State<Shared>, context: Context, request: Request) -> Response {
    let result = async {
        context.require_member()?;
        let typed: Preview = read_json(request).await?;
        safety::limit(&state, &context, "preview").await?;
        if typed.body.trim().is_empty() {
            return Ok(Json(json!({ "html": "" })));
        }
        let body = checked_body(&typed.body)?;
        let trusted = member_is_trusted(&context);
        let rendered = render(&state, &context, body, None, trusted).await?;
        Ok(Json(json!({
            "html": markdown::localize(&rendered.html, context.locale),
        })))
    }
    .await;
    answer(&state, &context, result)
}

// Drafts ---------------------------------------------------------------------------------------

/// `new-topic`, `topic:<number>` or `post:<number>`.
fn is_draft_key(key: &str) -> bool {
    key == "new-topic"
        || key
            .strip_prefix("topic:")
            .or_else(|| key.strip_prefix("post:"))
            .is_some_and(|id| number(id).is_ok())
}

#[derive(Deserialize)]
struct NewDraft {
    payload: serde_json::Map<String, Value>,
}

/// PUT /api/drafts/{key}. The database keeps the 50 latest of each member.
pub async fn save_draft(
    State(state): State<Shared>,
    context: Context,
    Path(key): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let member = context.require_member()?.id;
        if !is_draft_key(&key) {
            return Err(ApiError::not_found());
        }
        let typed: NewDraft = read_json(request).await?;
        safety::limit(&state, &context, "draft").await?;
        let payload = Value::Object(typed.payload);
        // The database refuses 100,000 bytes and more, and U+0000 in any text.
        let text = payload.to_string();
        if text.len() > 95_000 {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "text_too_long",
            ));
        }
        if text.contains("\\u0000") {
            return Err(ApiError::bad_request("invalid"));
        }
        let mut tx = state.db.begin(&context).await?;
        let draft: super::read::Draft = sqlx::query_as(
            "insert into forum.drafts (member_id, key, payload) values ($1, $2, $3)
             on conflict (member_id, key) do update set payload = excluded.payload, updated_at = now()
             returning key, payload, updated_at",
        )
        .bind(member)
        .bind(&key)
        .bind(&payload)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Json(draft))
    }
    .await;
    answer(&state, &context, result)
}

/// DELETE /api/drafts/{key}
pub async fn remove_draft(
    State(state): State<Shared>,
    context: Context,
    Path(key): Path<String>,
) -> Response {
    let result = async {
        let member = context.require_member()?.id;
        let mut tx = state.db.begin(&context).await?;
        sqlx::query("delete from forum.drafts where member_id = $1 and key = $2")
            .bind(member)
            .bind(&key)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    answer(&state, &context, result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_checked() {
        assert_eq!(
            checked_title("  A \n good\u{0}  title ").unwrap(),
            "A good title"
        );
        assert_eq!(checked_title("abcd").unwrap_err().code, "title_length");
        assert!(checked_title(&"é".repeat(160)).is_ok());
        assert!(checked_title(&"é".repeat(161)).is_err());
        assert_eq!(
            checked_body(" \n\t\u{0} ").unwrap_err().code,
            "text_missing"
        );
        assert!(checked_body(&"好".repeat(MAX_BODY)).is_ok());
        assert_eq!(
            checked_body(&"a".repeat(MAX_BODY + 1)).unwrap_err().code,
            "text_too_long"
        );
        // Four spaces at the start are code.
        assert_eq!(checked_body("\n    code\n").unwrap(), "    code");
        assert!(checked_language("fr").is_ok() && checked_language("fr-CA").is_err());
        let tags =
            |typed: &[&str]| checked_tags(&typed.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert_eq!(
            tags(&["Free VPS", "free-vps", " ", "Node.js"]).unwrap(),
            ["free-vps", "node.js"]
        );
        assert_eq!(tags(&["a/b"]).unwrap_err().code, "tag_invalid");
        assert_eq!(
            tags(&["a", "b", "c", "d", "e", "f"]).unwrap_err().code,
            "too_many_tags"
        );
    }

    #[test]
    fn draft_keys() {
        for good in ["new-topic", "topic:12", "post:3"] {
            assert!(is_draft_key(good));
        }
        for bad in ["", "topic:", "topic:a", "topic:-1", "other", "post:1:2"] {
            assert!(!is_draft_key(bad), "{bad}");
        }
    }
}
