//! The member's notifications: the list, marking them read, and the event stream of open tabs.

use std::convert::Infallible;
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::http::header::CACHE_CONTROL;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;

use crate::app::{AppState, Shared, answer};
use crate::content::model::Author;
use crate::context::Context;
use crate::db::Tx;
use crate::error::ApiError;

/// The same shape as `Notification` in web/src/lib/types.ts.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: i64,
    pub kind: String,
    pub actor: Option<Author>,
    /// None when the topic is gone, or is not public any more.
    pub topic: Option<TopicRef>,
    pub position: Option<i32>,
    pub data: serde_json::Value,
    pub read: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Clone, Debug, Serialize)]
pub struct TopicRef {
    pub id: i64,
    pub slug: String,
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct List {
    pub items: Vec<Notification>,
    pub unread: i64,
}

const PAGE: i64 = 30;
/// Most notifications marked at once by number.
const IDS: usize = 100;

fn read_row(state: &AppState, row: &PgRow) -> Result<Notification, sqlx::Error> {
    let actor = match row.try_get::<Option<String>, _>("handle")? {
        None => None,
        Some(handle) => Some(Author {
            handle,
            avatar: row
                .try_get::<Option<String>, _>("avatar_path")?
                .map(|path| state.media_url(&path)),
            role: row.try_get("role")?,
            trust_level: row.try_get("trust_level")?,
            reputation: row.try_get("reputation")?,
        }),
    };
    let topic = match row.try_get::<Option<i64>, _>("topic_id")? {
        None => None,
        Some(id) => Some(TopicRef {
            id,
            slug: row.try_get("slug")?,
            title: row.try_get("title")?,
        }),
    };
    Ok(Notification {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        actor,
        position: row
            .try_get::<Option<i32>, _>("position")?
            .filter(|_| topic.is_some()),
        topic,
        data: row.try_get("data")?,
        read: row.try_get("read")?,
        created_at: row.try_get("created_at")?,
    })
}

/// Newest first, with a number under `before` and over `after`. Row level security leaves only the
/// member's own, and hides the topics they cannot see any more.
pub(super) async fn load(
    state: &AppState,
    tx: &mut Tx,
    member: i64,
    after: i64,
    before: i64,
    limit: i64,
) -> Result<Vec<Notification>, ApiError> {
    let rows = sqlx::query(
        "select n.id, n.kind, n.data, n.read_at is not null as read, n.created_at, p.position, \
           t.id as topic_id, t.slug, t.title, \
           a.handle, a.avatar_path, a.role, a.trust_level, a.reputation \
         from forum.notifications n \
         left join forum.members a on a.id = n.actor_id \
         left join forum.topics t on t.id = n.topic_id \
         left join forum.posts p on p.id = n.post_id \
         where n.member_id = $1 and n.id > $2 and n.id < $3 order by n.id desc limit $4",
    )
    .bind(member)
    .bind(after)
    .bind(before)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .iter()
        .map(|row| read_row(state, row))
        .collect::<Result<_, _>>()?)
}

/// Up to 100: the bell shows "99+".
pub(super) async fn unread(tx: &mut Tx, member: i64) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "select count(*) from (select 1 from forum.notifications \
         where member_id = $1 and read_at is null limit 100) u",
    )
    .bind(member)
    .fetch_one(&mut **tx)
    .await?)
}

pub async fn list(
    state: &AppState,
    context: &Context,
    before: Option<i64>,
) -> Result<List, ApiError> {
    let me = context.require_member()?.id;
    let mut tx = state.db.begin(context).await?;
    Ok(List {
        items: load(state, &mut tx, me, 0, before.unwrap_or(i64::MAX), PAGE).await?,
        unread: unread(&mut tx, me).await?,
    })
}

#[derive(Deserialize)]
pub(super) struct ListQuery {
    before: Option<String>,
}

pub(super) async fn list_route(
    State(state): State<Shared>,
    context: Context,
    Query(query): Query<ListQuery>,
) -> Response {
    let before = query.before.map(|text| text.parse::<i64>()).transpose();
    let result = match before {
        Ok(before) => list(&state, &context, before).await,
        Err(_) => Err(ApiError::bad_request("invalid")),
    };
    let result = result.map(|list| ([(CACHE_CONTROL, "no-store")], Json(list)));
    answer(&state, &context, result)
}

/// Marks these, or all of them, as read. Returns how many are left.
pub async fn mark_read(
    state: &AppState,
    context: &Context,
    ids: Option<Vec<i64>>,
) -> Result<i64, ApiError> {
    let me = context.require_member()?.id;
    if ids.as_ref().is_some_and(|ids| ids.len() > IDS) {
        return Err(ApiError::bad_request("invalid"));
    }
    let mut tx = state.db.begin(context).await?;
    sqlx::query(
        "update forum.notifications set read_at = now() \
         where member_id = $1 and read_at is null and ($2::bigint[] is null or id = any ($2))",
    )
    .bind(me)
    .bind(ids)
    .execute(&mut *tx)
    .await?;
    let left = unread(&mut tx, me).await?;
    tx.commit().await?;
    Ok(left)
}

#[derive(Default, Deserialize)]
struct Ids {
    ids: Option<Vec<i64>>,
}

pub(super) async fn read_route(
    State(state): State<Shared>,
    context: Context,
    body: Bytes,
) -> Response {
    let result = async {
        // No body at all: every notification.
        let ids: Ids = if body.is_empty() {
            Ids::default()
        } else {
            serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("invalid"))?
        };
        mark_read(&state, &context, ids.ids).await
    };
    let result = result.await;
    answer(
        &state,
        &context,
        result.map(|unread| Json(serde_json::json!({ "unread": unread }))),
    )
}

/// How long a stream stays open. The browser opens a new one, which reads the session again.
const LIFETIME: Duration = Duration::from_secs(3600);
/// How long a browser waits before it opens a new one.
const RETRY: Duration = Duration::from_secs(5);
/// Most notifications sent at once to a tab. The list and the number of unread ones show the rest.
pub(super) const BURST: i64 = 10;

/// `{unread, item}`, under the number a browser sends back when it opens the stream again.
pub(super) fn event(item: &Notification, unread: i64) -> Event {
    Event::default()
        .event("notification")
        .id(item.id.to_string())
        .data(serde_json::json!({ "unread": unread, "item": item }).to_string())
}

/// The stream of one tab. `last_seen`: the last notification this tab got, when it opens again.
pub async fn open_stream(
    state: &Shared,
    context: &Context,
    last_seen: Option<i64>,
) -> Result<impl Stream<Item = Result<Event, Infallible>> + use<>, ApiError> {
    let me = context.require_member()?.id;
    let session = context
        .session
        .as_ref()
        .map(|session| session.token_hash.clone())
        .unwrap_or_default();
    let last = match last_seen {
        Some(id) if id >= 0 => id,
        _ => {
            let mut tx = state.db.begin(context).await?;
            sqlx::query_scalar(
                "select coalesce(max(id), 0) from forum.notifications where member_id = $1",
            )
            .bind(me)
            .fetch_one(&mut *tx)
            .await?
        }
    };
    let events = state.hub.open(state, me, session, last)?;
    // What came since `last`, also what was written while this stream was being opened.
    state.hub.wake(&[me]);
    let first = Event::default().comment("open").retry(RETRY);
    Ok(futures_util::stream::iter([first])
        .chain(events)
        .map(Ok)
        .take_until(tokio::time::sleep(LIFETIME)))
}

pub(super) async fn events_route(
    State(state): State<Shared>,
    context: Context,
    headers: HeaderMap,
) -> Response {
    let last_seen = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok());
    let result = open_stream(&state, &context, last_seen)
        .await
        .map(|stream| {
            let keep_alive = KeepAlive::new().interval(Duration::from_secs(25));
            (
                // nginx must pass each event on at once.
                [("cache-control", "no-store"), ("x-accel-buffering", "no")],
                Sse::new(stream).keep_alive(keep_alive),
            )
                .into_response()
        });
    answer(&state, &context, result)
}
