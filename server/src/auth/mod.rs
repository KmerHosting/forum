//! Sign-in with the KmerHosting account, sessions, the member's own settings and the e-mail
//! summary. The account id and the dashboard session never leave this module.

pub mod account;
pub mod code;
pub mod cookies;
pub mod digest;
pub mod flow;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::{HeaderMap, Method};
use axum::routing::{get, post};

use crate::app::{AppState, Shared, cookie};
use crate::context::{Member, Role, Session};
use crate::error::ApiError;

pub const UNSUBSCRIBE_PATH: &str = "/unsubscribe";

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/auth/start", get(flow::start))
        .route("/auth/callback", get(flow::callback))
        .route("/auth/dev", post(flow::dev))
        .route("/api/auth/sign-out", post(account::sign_out))
        .route("/api/auth/handle", get(account::handle))
        .route("/api/auth/welcome", post(account::welcome))
        .route("/api/me/rules", post(account::accept_rules))
        .route(
            "/api/me/settings",
            get(account::settings).put(account::save_settings),
        )
        .route(
            UNSUBSCRIBE_PATH,
            get(digest::unsubscribe_page).post(digest::unsubscribe),
        )
}

pub fn spawn(state: &Shared) {
    digest::spawn(state);
}

/// How long the KmerHosting account and the dashboard session behind a forum session are taken as
/// checked, for requests that only read. A write always checks them.
const CHECK_LIFE: Duration = Duration::from_secs(60);
const MOST_CHECKS: usize = 20_000;

/// When each session's account was last checked, and whether its e-mail address was verified.
#[derive(Default)]
pub struct AccountChecks {
    seen: Mutex<HashMap<[u8; 32], (Instant, bool)>>,
}

impl AccountChecks {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<[u8; 32], (Instant, bool)>> {
        self.seen.lock().unwrap_or_else(|error| error.into_inner())
    }
    fn get(&self, hash: &[u8; 32]) -> Option<bool> {
        let seen = self.lock();
        let (at, verified) = seen.get(hash)?;
        (at.elapsed() < CHECK_LIFE).then_some(*verified)
    }
    fn put(&self, hash: [u8; 32], verified: bool) {
        let mut seen = self.lock();
        if seen.len() >= MOST_CHECKS {
            seen.retain(|_, (at, _)| at.elapsed() < CHECK_LIFE);
            if seen.len() >= MOST_CHECKS {
                // Checking again is always right, only slower.
                seen.clear();
            }
        }
        seen.insert(hash, (Instant::now(), verified));
    }
    pub fn forget(&self, hash: &[u8; 32]) {
        self.lock().remove(hash);
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    csrf_token: String,
    aal: String,
    member_id: Option<i64>,
    handle: Option<String>,
    avatar_path: Option<String>,
    role: Option<String>,
    trust_level: Option<i16>,
    suspended: Option<bool>,
    rules_accepted: bool,
    unread: i64,
    email_verified: Option<bool>,
}

/// The session of the request's cookie. An unknown or ended session is `Ok(None)`; a visitor
/// without the cookie costs no query.
pub async fn read_session(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
) -> Result<Option<Session>, ApiError> {
    let Some(hash) =
        cookie(headers, cookies::session_name(&state.config)).and_then(cookies::session_hash)
    else {
        return Ok(None);
    };
    let reads = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
    let checked = reads.then(|| state.sessions.get(&hash)).flatten();
    let row: Option<Row> = sqlx::query_as("select * from forum.server_read_session($1, $2)")
        .bind(hash.as_slice())
        .bind(checked.is_none())
        .fetch_optional(state.db.pool())
        .await?;
    let Some(row) = row else {
        state.sessions.forget(&hash);
        return Ok(None);
    };
    let email_verified = row.email_verified.or(checked).unwrap_or(false);
    if checked.is_none() {
        state.sessions.put(hash, email_verified);
    }
    let member = match (row.member_id, row.handle) {
        (Some(id), Some(handle)) => Some(Member {
            id,
            handle,
            avatar_path: row.avatar_path,
            role: Role::parse(row.role.as_deref().unwrap_or_default()),
            trust_level: row.trust_level.unwrap_or(0),
            suspended: row.suspended.unwrap_or(false),
            email_verified,
            rules_accepted: row.rules_accepted,
            unread: row.unread,
        }),
        _ => None,
    };
    Ok(Some(Session {
        member,
        csrf_token: row.csrf_token,
        aal2: row.aal == "aal2",
        token_hash: hash.to_vec(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_are_forgotten_and_bounded() {
        let checks = AccountChecks::default();
        assert_eq!(checks.get(&[1; 32]), None);
        checks.put([1; 32], true);
        assert_eq!(checks.get(&[1; 32]), Some(true));
        checks.forget(&[1; 32]);
        assert_eq!(checks.get(&[1; 32]), None);
        for index in 0..MOST_CHECKS as u64 + 5 {
            let mut hash = [0; 32];
            hash[..8].copy_from_slice(&index.to_le_bytes());
            checks.put(hash, true);
        }
        assert!(checks.lock().len() <= MOST_CHECKS);
    }
}
