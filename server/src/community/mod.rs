//! Votes, reactions, solutions, follows, bookmarks, badges and live notifications.

use axum::Router;

use crate::app::Shared;

/// Open event streams, by member.
#[derive(Default)]
pub struct Hub {}

pub fn routes() -> Router<Shared> {
    Router::new()
}

pub fn spawn(_state: &Shared) {}

/// Called after a transaction that may have written notifications is committed: wakes the open
/// tabs of these members. Reading the new rows is the stream's own work.
pub fn wake(_state: &Shared, _members: &[i64]) {}
