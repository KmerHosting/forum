//! Addresses of the previous forum. /topics/<number> needs nothing here: the numbers are kept, and
//! the page of a topic sends its visitors to the full address.

use axum::Router;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;

use super::read::parameter;
use crate::app::{Shared, redirect};
use crate::context::Context;

/// The previous categories, in French.
fn category(slug: &str) -> &str {
    match slug {
        "annonces" => "announcements",
        // General questions between members: the place for anything without its own category.
        "entraide" => "off-topic",
        "hebergement" => "shared-hosting",
        other => other,
    }
}

/// `/?q=` and `/?category=`, the lists of the previous home page.
pub fn home(context: &Context) -> Option<Response> {
    let moved = |path: &str| redirect(StatusCode::MOVED_PERMANENTLY, &context.href(path));
    let encode =
        |text: &str| -> String { form_urlencoded::byte_serialize(text.as_bytes()).collect() };
    if let Some(words) = parameter(context, "q") {
        return Some(moved(&match words.trim() {
            "" => "/search".to_string(),
            words => format!("/search?q={}", encode(words)),
        }));
    }
    let slug = parameter(context, "category")?;
    Some(moved(&match slug.trim() {
        "" => "/".to_string(),
        slug => format!("/c/{}", encode(category(slug))),
    }))
}

pub fn routes() -> Router<Shared> {
    let to = |path: &'static str| {
        get(async move |context: Context| {
            redirect(StatusCode::MOVED_PERMANENTLY, &context.href(path))
        })
    };
    // Signing in has one address, without a language.
    let sign_in =
        || get(async || redirect(StatusCode::MOVED_PERMANENTLY, "/auth/start?return_to=%2F"));
    Router::new()
        .route("/topics/new", to("/new"))
        .route("/topics", to("/"))
        .route("/moderation", to("/staff"))
        .route("/login", sign_in())
        .route("/register", sign_in())
}
