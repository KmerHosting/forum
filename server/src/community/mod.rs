//! Votes, reactions, solutions, follows, bookmarks, badges and live notifications. The rules are in
//! db/060_community.sql: the functions there check who asks and what they may do.

mod hub;
mod notifications;

use std::time::Duration;

use axum::Router;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Json, response::IntoResponse};
use serde::{Deserialize, Serialize};
use sqlx::Row;

pub use hub::Hub;
pub use notifications::{List, Notification, list, mark_read, open_stream};

use crate::app::{AppState, Shared, answer};
use crate::content::model::Reaction;
use crate::context::{Context, Role};
use crate::error::ApiError;
use crate::safety;

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/posts/{id}/vote", put(vote_route))
        .route("/api/posts/{id}/reactions/{kind}", put(reaction_route))
        .route("/api/topics/{id}/solution", put(solution_route))
        .route("/api/topics/{id}/bookmark", put(bookmark_route))
        .route("/api/topics/{id}/idea-status", put(idea_status_route))
        .route("/api/follows/{type}/{target}", put(follow_route))
        .route("/api/notifications", get(notifications::list_route))
        .route("/api/notifications/read", post(notifications::read_route))
        .route("/api/events", get(notifications::events_route))
        .layer(DefaultBodyLimit::max(16 * 1024))
}

/// Trust levels also grow with the days: looked at this often, for the members seen lately.
const TRUST_EVERY: Duration = Duration::from_secs(3600);

pub fn spawn(state: &Shared) {
    tokio::spawn(hub::deliver(state.clone()));
    // Open streams would keep the server from stopping.
    let shared = state.clone();
    tokio::spawn(async move {
        crate::shutdown().await;
        shared.hub.close_all();
    });
    let shared = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(TRUST_EVERY).await;
            if let Err(error) = refresh_trust(&shared).await {
                tracing::error!(code = error.code, "trust levels were not refreshed");
            }
        }
    });
}

async fn refresh_trust(state: &AppState) -> Result<(), ApiError> {
    let mut tx = state.db.begin_server().await?;
    sqlx::query("select forum.server_refresh_trust_levels()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Called after a transaction that may have written notifications is committed: wakes the open
/// tabs of these members. Reading the new rows is the hub's own work.
pub fn wake(state: &Shared, members: &[i64]) {
    state.hub.wake(members);
}

/// Called when a session ends: closes its open streams at once.
pub fn close_session(state: &AppState, token_hash: &[u8]) {
    state.hub.close_session(token_hash);
}

/// The JSON body of a request, or `invalid`.
fn body<T>(json: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    json.map(|Json(value)| value)
        .map_err(|_| ApiError::bad_request("invalid"))
}

/// A number in an address. Anything else names nothing.
fn number(text: &str) -> Result<i64, ApiError> {
    text.parse().map_err(|_| ApiError::not_found())
}

#[derive(Deserialize)]
pub struct Vote {
    pub value: i32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Voted {
    pub score: i32,
    pub my_vote: i32,
}

pub async fn set_vote(
    state: &Shared,
    context: &Context,
    post: i64,
    vote: Vote,
) -> Result<Voted, ApiError> {
    context.require_writer()?;
    safety::limit(state, context, "vote").await?;
    let mut tx = state.db.begin(context).await?;
    let row = sqlx::query("select score, my_vote, wake from forum.set_vote($1, $2)")
        .bind(post)
        .bind(vote.value)
        .fetch_one(&mut *tx)
        .await?;
    let voted = Voted {
        score: row.try_get("score")?,
        my_vote: row.try_get("my_vote")?,
    };
    let members: Vec<i64> = row.try_get("wake")?;
    tx.commit().await?;
    wake(state, &members);
    Ok(voted)
}

async fn vote_route(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
    json: Result<Json<Vote>, JsonRejection>,
) -> Response {
    let result = async { set_vote(&state, &context, number(&id)?, body(json)?).await };
    answer(&state, &context, result.await.map(Json))
}

#[derive(Deserialize)]
pub struct Switch {
    pub on: bool,
}

#[derive(Debug, Serialize)]
pub struct Reactions {
    pub reactions: Vec<Reaction>,
}

pub async fn set_reaction(
    state: &Shared,
    context: &Context,
    post: i64,
    kind: &str,
    on: bool,
) -> Result<Reactions, ApiError> {
    let me = context.require_writer()?.id;
    safety::limit(state, context, "reaction").await?;
    let mut tx = state.db.begin(context).await?;
    let members: Vec<i64> = sqlx::query_scalar("select forum.set_reaction($1, $2, $3)")
        .bind(post)
        .bind(kind)
        .bind(on)
        .fetch_one(&mut *tx)
        .await?;
    let reactions = sqlx::query(
        "select kind, count(*) as count, bool_or(member_id = $2) as mine from forum.reactions \
         where post_id = $1 group by kind order by count(*) desc, kind",
    )
    .bind(post)
    .bind(me)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(|row| {
        Ok(Reaction {
            kind: row.try_get("kind")?,
            count: row.try_get("count")?,
            mine: row.try_get("mine")?,
        })
    })
    .collect::<Result<_, sqlx::Error>>()?;
    tx.commit().await?;
    wake(state, &members);
    Ok(Reactions { reactions })
}

async fn reaction_route(
    State(state): State<Shared>,
    context: Context,
    Path((id, kind)): Path<(String, String)>,
    json: Result<Json<Switch>, JsonRejection>,
) -> Response {
    let result =
        async { set_reaction(&state, &context, number(&id)?, &kind, body(json)?.on).await };
    answer(&state, &context, result.await.map(Json))
}

#[derive(Deserialize)]
pub struct Solution {
    /// Null takes the solution back. The field itself is required.
    #[serde(deserialize_with = "Option::deserialize")]
    pub position: Option<i32>,
}

pub async fn set_solution(
    state: &Shared,
    context: &Context,
    topic: i64,
    solution: Solution,
) -> Result<StatusCode, ApiError> {
    context.require_writer()?;
    let mut tx = state.db.begin(context).await?;
    let members: Vec<i64> = sqlx::query_scalar("select forum.set_solution($1, $2)")
        .bind(topic)
        .bind(solution.position)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    wake(state, &members);
    Ok(StatusCode::NO_CONTENT)
}

async fn solution_route(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
    json: Result<Json<Solution>, JsonRejection>,
) -> Response {
    let result = async { set_solution(&state, &context, number(&id)?, body(json)?).await };
    answer(&state, &context, result.await)
}

pub async fn set_bookmark(
    state: &Shared,
    context: &Context,
    topic: i64,
    on: bool,
) -> Result<StatusCode, ApiError> {
    context.require_member()?;
    safety::limit(state, context, "bookmark").await?;
    let mut tx = state.db.begin(context).await?;
    sqlx::query("select forum.set_bookmark($1, $2)")
        .bind(topic)
        .bind(on)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn bookmark_route(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
    json: Result<Json<Switch>, JsonRejection>,
) -> Response {
    let result = async { set_bookmark(&state, &context, number(&id)?, body(json)?.on).await };
    answer(&state, &context, result.await)
}

/// `target`: the number of a topic, the slug of a category or the name of a member.
pub async fn set_follow(
    state: &Shared,
    context: &Context,
    kind: &str,
    target: &str,
    on: bool,
) -> Result<StatusCode, ApiError> {
    context.require_member()?;
    if !matches!(kind, "topic" | "category" | "member") || target.len() > 100 {
        return Err(ApiError::not_found());
    }
    safety::limit(state, context, "follow").await?;
    let mut tx = state.db.begin(context).await?;
    sqlx::query("select forum.set_follow($1, $2, $3)")
        .bind(kind)
        .bind(target)
        .bind(on)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn follow_route(
    State(state): State<Shared>,
    context: Context,
    Path((kind, target)): Path<(String, String)>,
    json: Result<Json<Switch>, JsonRejection>,
) -> Response {
    let result = async { set_follow(&state, &context, &kind, &target, body(json)?.on).await };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
pub struct IdeaStatus {
    pub status: String,
    pub note: Option<String>,
}

pub async fn set_idea_status(
    state: &Shared,
    context: &Context,
    topic: i64,
    idea: IdeaStatus,
) -> Result<StatusCode, ApiError> {
    context.require_staff(Role::Moderator)?;
    let mut tx = state.db.begin(context).await?;
    let members: Vec<i64> = sqlx::query_scalar("select forum.set_idea_status($1, $2, $3)")
        .bind(topic)
        .bind(&idea.status)
        .bind(&idea.note)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    wake(state, &members);
    Ok(StatusCode::NO_CONTENT)
}

async fn idea_status_route(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
    json: Result<Json<IdeaStatus>, JsonRejection>,
) -> Response {
    let result = async { set_idea_status(&state, &context, number(&id)?, body(json)?).await };
    answer(&state, &context, result.await.map(|s| s.into_response()))
}
