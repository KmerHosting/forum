//! Reports, review queue, sanctions, audit log and the administration area.

use axum::Router;

use crate::app::Shared;

pub fn routes() -> Router<Shared> {
    Router::new()
}

pub fn spawn(_state: &Shared) {}
