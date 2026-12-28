//! Word search, similar topics and, when the model is installed, search by meaning.

use axum::Router;

use crate::app::Shared;
use crate::config::Config;
use crate::content::model::{Filters, Paging, SearchHit};
use crate::context::Context;
use crate::error::ApiError;

pub struct Engine {}

impl Engine {
    pub fn load(_config: &Config) -> Self {
        Self {}
    }
}

pub fn routes() -> Router<Shared> {
    Router::new()
}

pub fn spawn(_state: &Shared) {}

/// The topic's title or text changed, or it became public.
pub fn changed(_state: &Shared, _topic_id: i64) {}

/// The results of the search page and of `GET /api/search`.
pub async fn find(
    _state: &Shared,
    _context: &Context,
    _query: &str,
    _filters: &Filters,
) -> Result<(Vec<SearchHit>, Paging), ApiError> {
    Err(ApiError::unavailable())
}
