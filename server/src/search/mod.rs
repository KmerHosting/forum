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
