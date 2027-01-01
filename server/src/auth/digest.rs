//! The optional e-mail summary: once a day at 07:30 UTC, unread notifications only, off until the
//! member turns it on. The database books each summary before it is sent, so running the job twice,
//! or in two processes, sends nothing twice. The same daily run removes what is no longer needed.

use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use maud::html;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, Time};
use uuid::Uuid;

use super::UNSUBSCRIBE_PATH;
use crate::app::{AppState, Shared};
use crate::context::{Context, localized};
use crate::error::ApiError;
use crate::page::{self, Notice, Page};
use crate::safety::signed::{self, MailItem, MailOutcome, MailRequest};

const AT: Time = time::macros::time!(07:30);
const BATCH: i32 = 100;

pub fn spawn(state: &Shared) {
    let state = state.clone();
    tokio::spawn(async move {
        // A restart after 07:30 catches up: what was already sent today is not due again.
        let now = OffsetDateTime::now_utc();
        let mut wait = if now.time() >= AT {
            Duration::from_secs(60)
        } else {
            until_next(now)
        };
        loop {
            tokio::time::sleep(wait).await;
            if let Err(error) = sqlx::query("select forum.server_purge()")
                .execute(state.db.pool())
                .await
            {
                tracing::error!(%error, "old sessions and counters were not removed");
            }
            match run(&state).await {
                Ok(0) => {}
                Ok(sent) => tracing::info!(sent, "e-mail summaries sent"),
                Err(error) => tracing::error!(code = error.code, "the e-mail summaries stopped"),
            }
            wait = until_next(OffsetDateTime::now_utc());
        }
    });
}

/// Time left until the next 07:30 UTC, never zero.
fn until_next(now: OffsetDateTime) -> Duration {
    let today = now.replace_time(AT);
    let next = if today > now {
        today
    } else {
        today + time::Duration::days(1)
    };
    (next - now)
        .try_into()
        .unwrap_or(Duration::from_secs(86_400))
}

/// The link of the e-mails, the same one for a member in every e-mail, so an old one still works.
/// The database keeps its hash only.
fn unsubscribe_token(secret: &str, member: i64) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length is accepted");
    mac.update(format!("forum-unsubscribe:v1:{member}").as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

#[derive(sqlx::FromRow)]
struct Due {
    member_id: i64,
    account_id: Uuid,
    language: String,
    digest: String,
    last_digest_at: Option<OffsetDateTime>,
    items: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DueItem {
    kind: String,
    actor: Option<String>,
    title: String,
    topic_id: i64,
    slug: String,
    position: Option<i32>,
}

/// Sends every summary that is due; returns how many went out.
pub async fn run(state: &AppState) -> Result<usize, ApiError> {
    let (Some(secret), Some(_)) = (&state.config.function_secret, &state.config.functions_url)
    else {
        return Ok(0);
    };
    let mut sent = 0;
    let mut after = 0;
    loop {
        let due: Vec<Due> = sqlx::query_as("select * from forum.server_digest_due($1, $2)")
            .bind(after)
            .bind(BATCH)
            .fetch_all(state.db.pool())
            .await?;
        let Some(last) = due.last() else {
            return Ok(sent);
        };
        after = last.member_id;
        for summary in due {
            let token = unsubscribe_token(secret, summary.member_id);
            let booked: bool = sqlx::query_scalar("select forum.server_digest_claim($1, $2, $3)")
                .bind(summary.member_id)
                .bind(summary.last_digest_at)
                .bind(token_hash(&token))
                .fetch_one(state.db.pool())
                .await?;
            if !booked {
                continue;
            }
            match signed::call_mail(state, &request(state, &summary, &token)?).await {
                MailOutcome::Sent => sent += 1,
                MailOutcome::Skipped | MailOutcome::Unknown => {}
                MailOutcome::Refused => {
                    sqlx::query("select forum.server_digest_release($1, $2)")
                        .bind(summary.member_id)
                        .bind(summary.last_digest_at)
                        .execute(state.db.pool())
                        .await?;
                }
            }
        }
    }
}

fn request(state: &AppState, due: &Due, token: &str) -> Result<MailRequest, ApiError> {
    let items: Vec<DueItem> =
        serde_json::from_value(due.items.clone()).map_err(|_| ApiError::unavailable())?;
    let locale = crate::locale::normalize(&due.language).unwrap_or(crate::locale::DEFAULT);
    let origin = &state.config.origin;
    Ok(MailRequest {
        account_id: due.account_id,
        language: locale.into(),
        period: due.digest.clone(),
        items: items
            .into_iter()
            .map(|item| {
                let path = localized(locale, &format!("/topics/{}/{}", item.topic_id, item.slug));
                let anchor = match item.position {
                    Some(position) if position > 1 => format!("#post-{position}"),
                    _ => String::new(),
                };
                MailItem {
                    kind: item.kind,
                    actor: item.actor,
                    title: item.title,
                    url: format!("{origin}{path}{anchor}"),
                }
            })
            .collect(),
        unsubscribe_url: format!(
            "{origin}{}?token={token}",
            localized(locale, UNSUBSCRIBE_PATH)
        ),
    })
}

#[derive(Deserialize)]
pub struct Token {
    #[serde(default)]
    token: String,
}

/// GET shows a button and changes nothing: mail scanners open every link.
pub async fn unsubscribe_page(
    State(state): State<Shared>,
    context: Context,
    Query(query): Query<Token>,
) -> Response {
    let t = |key: &'static str| state.text(&context, key);
    show(
        &state,
        &context,
        StatusCode::OK,
        &t("auth.unsubscribe.question"),
        html! {
            form method="post" action=(format!("{}?token={}", context.href(UNSUBSCRIBE_PATH), form_urlencoded::byte_serialize(query.token.as_bytes()).collect::<String>())) {
                button.kf-button data-kh-notrack="" type="submit" { (t("auth.unsubscribe.button")) }
            }
        },
    )
}

/// POST from that button, or straight from the mail service (RFC 8058, one click). It goes by the
/// token alone and can only turn the summary off.
pub async fn unsubscribe(
    State(state): State<Shared>,
    context: Context,
    Query(query): Query<Token>,
) -> Response {
    let known = if query.token.len() == 43 {
        sqlx::query_scalar::<_, bool>("select forum.server_unsubscribe($1)")
            .bind(token_hash(&query.token))
            .fetch_one(state.db.pool())
            .await
            .map_err(ApiError::from)
    } else {
        Ok(false)
    };
    let (status, key) = match known {
        Ok(true) => (StatusCode::OK, "auth.unsubscribe.done"),
        Ok(false) => (StatusCode::NOT_FOUND, "auth.unsubscribe.unknown"),
        Err(error) => (error.status, "error.unavailable"),
    };
    let text = state.text(&context, key);
    show(&state, &context, status, &text, html! {})
}

fn show(
    state: &AppState,
    context: &Context,
    status: StatusCode,
    text: &str,
    action: maud::Html,
) -> Response {
    let title = state.text(context, "auth.unsubscribe.title");
    let mut page = Page::new(
        title.clone(),
        text,
        page::notice(Notice {
            icon: "Email",
            title: &title,
            text: Some(text),
            actions: html! {
                (action)
                (page::quiet_action(&context.href("/settings"), &state.text(context, "auth.unsubscribe.settings")))
            },
        }),
    );
    page.status = status;
    let mut response = page::render(state, context, page);
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn next_run() {
        let hour = |hours: u64| Duration::from_secs(hours * 3600);
        assert_eq!(until_next(datetime!(2026-12-28 06:30 UTC)), hour(1));
        assert_eq!(until_next(datetime!(2026-12-28 07:30 UTC)), hour(24));
        assert_eq!(until_next(datetime!(2026-12-28 08:30 UTC)), hour(23));
    }

    #[test]
    fn the_unsubscribe_token_is_stable_and_personal() {
        let token = unsubscribe_token("secret", 7);
        assert_eq!(token.len(), 43);
        assert_eq!(token, unsubscribe_token("secret", 7));
        assert_ne!(token, unsubscribe_token("secret", 8));
        assert_ne!(token, unsubscribe_token("other", 7));
    }
}
