//! What a signed-in person does with their own forum account.

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::header::{CACHE_CONTROL, SET_COOKIE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{cookies, flow};
use crate::app::{AppState, Shared, answer};
use crate::context::{Context, Session};
use crate::error::ApiError;
use crate::{locale, safety};

/// A body of the wrong shape is `invalid`, not a framework message.
pub fn body<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    body.map(|Json(value)| value)
        .map_err(|_| ApiError::bad_request("invalid"))
}

fn private(value: impl Serialize) -> Response {
    let mut response = Json(json!(value)).into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn session(context: &Context) -> Result<&Session, ApiError> {
    context
        .session
        .as_ref()
        .ok_or_else(ApiError::sign_in_required)
}

pub async fn sign_out(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        if let Some(session) = &context.session {
            sqlx::query("select forum.server_close_session($1)")
                .bind(&session.token_hash)
                .execute(state.db.pool())
                .await?;
            if let Ok(hash) = session.token_hash.as_slice().try_into() {
                state.sessions.forget(hash);
            }
            crate::community::close_session(&state, &session.token_hash);
        }
        let name = cookies::session_name(&state.config);
        Ok((
            [(SET_COOKIE, cookies::set(&state.config, name, "", 0))],
            StatusCode::NO_CONTENT,
        ))
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
pub struct Name {
    name: String,
}

/// Whether a forum name can be taken, while it is typed.
pub async fn handle(
    State(state): State<Shared>,
    context: Context,
    query: Result<Query<Name>, QueryRejection>,
) -> Response {
    let result = async {
        let session = session(&context)?;
        let Query(query) = query.map_err(|_| ApiError::bad_request("invalid"))?;
        safety::limit(&state, &context, "handle").await?;
        let refusal: Option<String> =
            sqlx::query_scalar("select forum.server_handle_refusal($1, $2)")
                .bind(&session.token_hash)
                .bind(query.name.trim())
                .fetch_one(state.db.pool())
                .await?;
        Ok(private(
            json!({ "available": refusal.is_none(), "code": refusal }),
        ))
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Welcome {
    handle: String,
    accept_rules: bool,
    /// The `return_to` of /welcome; the answer's `next` is the same address once checked.
    return_to: Option<String>,
}

pub async fn welcome(
    State(state): State<Shared>,
    context: Context,
    input: Result<Json<Welcome>, JsonRejection>,
) -> Response {
    let result = async {
        let session = session(&context)?;
        let input = body(input)?;
        if session.member.is_some() {
            return Err(ApiError::new(StatusCode::CONFLICT, "already_member"));
        }
        if !input.accept_rules {
            return Err(ApiError::bad_request("rules_not_accepted"));
        }
        safety::limit(&state, &context, "welcome").await?;
        let handle = input.handle.trim();
        // The name is public everywhere: the word rules apply to it too.
        safety::check_text(&state, &context, handle).await?;
        let handle: String = sqlx::query_scalar("select forum.server_register_member($1, $2)")
            .bind(&session.token_hash)
            .bind(handle)
            .fetch_one(state.db.pool())
            .await?;
        let next = match flow::return_to(input.return_to.as_deref()) {
            home if home == "/" => context.href("/"),
            page => page,
        };
        Ok(private(json!({ "handle": handle, "next": next })))
    };
    answer(&state, &context, result.await)
}

pub async fn accept_rules(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        context.require_member()?;
        let mut tx = state.db.begin(&context).await?;
        sqlx::query("select forum.accept_rules()")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(StatusCode::NO_CONTENT)
    };
    answer(&state, &context, result.await)
}

/// The kinds a member may turn off. A sanction or a message of the staff is always shown.
const MUTABLE_KINDS: [&str; 12] = [
    "reply",
    "mention",
    "quote",
    "solution",
    "reaction",
    "vote",
    "new_topic",
    "badge",
    "idea_status",
    "post_approved",
    "post_rejected",
    "report_handled",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    bio: String,
    digest: String,
    muted_kinds: Vec<String>,
    topic_languages: Vec<String>,
}

async fn read_settings(state: &AppState, context: &Context) -> Result<Response, ApiError> {
    context.require_member()?;
    let mut tx = state.db.begin(context).await?;
    let (bio, avatar, digest, muted, languages): (
        String,
        Option<String>,
        String,
        Vec<String>,
        Vec<String>,
    ) = sqlx::query_as("select * from forum.my_settings()")
        .fetch_one(&mut *tx)
        .await?;
    Ok(private(json!({
        "bio": bio,
        "avatar": avatar.map(|path| state.media_url(&path)),
        "digest": digest,
        "mutedKinds": muted,
        "topicLanguages": languages,
    })))
}

pub async fn settings(State(state): State<Shared>, context: Context) -> Response {
    let result = read_settings(&state, &context).await;
    answer(&state, &context, result)
}

pub async fn save_settings(
    State(state): State<Shared>,
    context: Context,
    input: Result<Json<Settings>, JsonRejection>,
) -> Response {
    let result = async {
        context.require_member()?;
        let mut input = body(input)?;
        safety::limit(&state, &context, "settings").await?;
        let bio = input.bio.trim().replace("\r\n", "\n");
        let invalid = || ApiError::bad_request("invalid");
        if bio.chars().count() > 500
            || bio
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
            || !matches!(input.digest.as_str(), "off" | "daily" | "weekly")
            || input
                .muted_kinds
                .iter()
                .any(|kind| !MUTABLE_KINDS.contains(&kind.as_str()))
            || input
                .topic_languages
                .iter()
                .any(|language| !locale::SUPPORTED.contains(&language.as_str()))
        {
            return Err(invalid());
        }
        for list in [&mut input.muted_kinds, &mut input.topic_languages] {
            list.sort();
            list.dedup();
        }
        let mut tx = state.db.begin(&context).await?;
        let current: Option<String> = sqlx::query_scalar("select bio from forum.my_settings()")
            .fetch_optional(&mut *tx)
            .await?;
        if current.as_deref() != Some(bio.as_str()) {
            context.require_writer()?;
            safety::check_text(&state, &context, &bio).await?;
        }
        sqlx::query("select forum.save_my_settings($1, $2, $3, $4)")
            .bind(&bio)
            .bind(&input.digest)
            .bind(&input.muted_kinds)
            .bind(&input.topic_languages)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        read_settings(&state, &context).await
    };
    answer(&state, &context, result.await)
}
