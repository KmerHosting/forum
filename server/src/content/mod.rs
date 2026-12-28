//! Topics and replies: the API, the public pages, images, feeds and search engine files.

pub mod highlight;
pub mod markdown;
pub mod model;
pub mod text;
pub mod views;

use axum::Router;

use crate::app::Shared;

pub fn routes() -> Router<Shared> {
    Router::new()
}

pub fn spawn(_state: &Shared) {}
