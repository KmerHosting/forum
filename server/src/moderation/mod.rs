//! Reports, review queue, sanctions, audit log and the administration area. The rules are in the
//! functions of db/070_moderation.sql; docs/STAFF-API.md describes the requests and the answers.

pub mod api;
mod jobs;
mod page;

use axum::Router;
use axum::routing::{delete, get, post, put};

use crate::app::Shared;

pub use jobs::close_day;

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/staff", get(page::overview))
        .route("/staff/{section}", get(page::section))
        .route("/api/reports", post(api::report))
        .route("/api/staff/overview", get(api::overview))
        .route("/api/staff/reviews", get(api::reviews))
        .route("/api/staff/reviews/{post}", post(api::review))
        .route("/api/staff/reports", get(api::reports))
        .route("/api/staff/reports/{post}", post(api::handle_reports))
        .route("/api/staff/members", get(api::members))
        .route("/api/staff/members/{handle}", get(api::member))
        .route("/api/staff/members/{handle}/sanctions", post(api::sanction))
        .route("/api/staff/members/{handle}/role", put(api::set_role))
        .route("/api/staff/sanctions/{id}/lift", post(api::lift_sanction))
        .route(
            "/api/staff/topics/{id}",
            get(api::topic).patch(api::set_topic),
        )
        .route("/api/staff/topics/{id}/move", post(api::move_topic))
        .route("/api/staff/topics/{id}/merge", post(api::merge_topic))
        .route("/api/staff/topics/{id}/split", post(api::split_topic))
        .route(
            "/api/staff/categories",
            get(api::categories).post(api::create_category),
        )
        .route("/api/staff/categories/order", put(api::order_categories))
        .route("/api/staff/categories/{id}", put(api::update_category))
        .route(
            "/api/staff/categories/{id}/archived",
            put(api::archive_category),
        )
        .route("/api/staff/tags", get(api::tags))
        .route("/api/staff/tags/{slug}/name", put(api::rename_tag))
        .route("/api/staff/tags/{slug}/blocked", put(api::block_tag))
        .route("/api/staff/words", get(api::words).post(api::add_word))
        .route("/api/staff/words/{id}", delete(api::remove_word))
        .route("/api/staff/settings", get(api::settings))
        .route("/api/staff/settings/{key}", put(api::save_setting))
        .route("/api/staff/audit", get(api::audit))
        .route("/api/staff/addresses", get(api::addresses))
        .route("/api/staff/addresses/{name}/lift", post(api::lift_address))
        .route(
            "/api/staff/posts/{post}/address",
            get(api::post_address).post(api::ban_address),
        )
}

pub fn spawn(state: &Shared) {
    jobs::spawn(state);
}
