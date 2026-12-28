//! Word search, similar topics and, when the model is installed, search by meaning.

use axum::Router;

use crate::app::Shared;
use crate::config::Config;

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

/// A topic was written, changed or removed: what the search keeps about it is made again.
pub fn changed(_state: &Shared, _topic: i64) {}

/// One page of results for /search.
pub async fn find(
    _state: &crate::app::AppState,
    _context: &crate::context::Context,
    _query: &str,
    _filters: &crate::content::model::Filters,
) -> Result<
    (
        Vec<crate::content::model::SearchHit>,
        crate::content::model::Paging,
    ),
    crate::error::ApiError,
> {
    let page = crate::content::model::Paging {
        page: 1,
        pages: 1,
        total: 0,
    };
    Ok((Vec::new(), page))
}
