//! Sign-in with the KmerHosting account, sessions, the member's own profile and settings.

use axum::Router;
use axum::http::HeaderMap;

use crate::app::{AppState, Shared};
use crate::context::Session;
use crate::error::ApiError;

pub fn routes() -> Router<Shared> {
    Router::new()
}

pub fn spawn(_state: &Shared) {}

/// The session of the request's cookie. An unknown or ended session is `Ok(None)`.
pub async fn read_session(
    _state: &AppState,
    _headers: &HeaderMap,
) -> Result<Option<Session>, ApiError> {
    Ok(None)
}
