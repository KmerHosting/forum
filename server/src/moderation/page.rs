//! `/staff` and `/staff/{section}`: one island. For anyone else the pages do not exist.

use axum::extract::{Path, State};
use axum::response::Response;
use maud::html;
use serde_json::json;

use crate::app::{Shared, fail};
use crate::context::{Context, Role};
use crate::error::ApiError;
use crate::page::{self, Page};

/// (section, lowest role)
const SECTIONS: [(&str, Role); 9] = [
    ("reviews", Role::Moderator),
    ("reports", Role::Moderator),
    ("members", Role::Moderator),
    ("tags", Role::Moderator),
    ("words", Role::Moderator),
    ("addresses", Role::Moderator),
    ("audit", Role::Moderator),
    ("categories", Role::Admin),
    ("settings", Role::Admin),
];

pub async fn overview(State(state): State<Shared>, context: Context) -> Response {
    show(&state, &context, "overview", Role::Moderator)
}

pub async fn section(
    State(state): State<Shared>,
    context: Context,
    Path(section): Path<String>,
) -> Response {
    match SECTIONS.iter().find(|(name, _)| *name == section) {
        Some((name, role)) => show(&state, &context, name, *role),
        None => fail(&state, &context, ApiError::not_found()),
    }
}

fn show(state: &Shared, context: &Context, section: &'static str, role: Role) -> Response {
    let allowed = context
        .member()
        .is_some_and(|member| member.role >= role && !member.suspended);
    if !allowed {
        return fail(state, context, ApiError::not_found());
    }
    let t = |key: &'static str| state.text(context, key);
    let title = t("moderation.area");
    let second_step = context.session.as_ref().is_some_and(|s| s.aal2);
    let main = if second_step {
        page::island(
            "StaffArea",
            &json!({ "section": section }),
            html! { h1 { (title) } p { (t("moderation.needs_script")) } },
        )
    } else {
        html! {
            section.kf-staff-gate {
                h1 { (title) }
                p { (t("moderation.mfa_text")) }
                p { (t("moderation.mfa_again")) }
                p {
                    a.cds--btn.cds--btn--primary
                        href=(format!("{}/?view=account-security", state.config.dash_origin)) { (t("moderation.mfa_open")) }
                }
                p {
                    a.kf-link href="/auth/start?return_to=%2Fstaff" { (t("moderation.mfa_sign_in")) }
                }
            }
        }
    };
    let mut page = Page::new(title.clone(), String::new(), main);
    page.breadcrumbs = vec![(t("shell.home"), "/".into()), (title, "/staff".into())];
    page::render(state, context, page)
}
