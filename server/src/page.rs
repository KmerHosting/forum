//! HTML pages: the shell prerendered by Solid for each language (dist/_pages/<locale>.html) with
//! its slots filled by the server.

use std::collections::HashMap;
use std::path::Path;

use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use maud::{Html, html};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::macros::format_description;

use crate::app::AppState;
use crate::content::views::icon;
use crate::context::Context;

/// Everything a page sends besides the shell.
#[derive(Clone)]
pub struct Page {
    /// Without the site name, which is added.
    pub title: String,
    pub description: String,
    /// Path of the canonical address, without a language prefix. `None`: the page is noindex.
    pub canonical: Option<String>,
    /// The page exists in every language of the interface (lists, rules), so it lists its
    /// alternates. False for a topic: one address, whatever the interface language.
    pub alternates: bool,
    pub og_image: Option<String>,
    pub og_type: &'static str,
    pub json_ld: Vec<Value>,
    /// Extra `<link>` and `<meta>` tags.
    pub head: Option<Html>,
    /// (label, path without language prefix); the last one is the current page.
    pub breadcrumbs: Vec<(String, String)>,
    pub status: StatusCode,
    pub main: Html,
}

impl Page {
    pub fn new(title: impl Into<String>, description: impl Into<String>, main: Html) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
            canonical: None,
            alternates: false,
            og_image: None,
            og_type: "website",
            json_ld: Vec::new(),
            head: None,
            breadcrumbs: Vec::new(),
            status: StatusCode::OK,
            main,
        }
    }
    /// An indexable page with one version per interface language.
    pub fn indexed(mut self, path: impl Into<String>) -> Self {
        self.canonical = Some(path.into());
        self.alternates = true;
        self
    }
}

pub struct Shells {
    locales: HashMap<&'static str, String>,
}

/// Used by tests and before the first web build.
const BARE_SHELL: &str = r#"<!DOCTYPE html><html lang="en" dir="ltr" data-carbon-theme="white"><head><kh-slot data-slot="head"></kh-slot></head><body><kh-slot data-slot="viewer"></kh-slot><main id="main-content"><kh-slot data-slot="breadcrumbs"></kh-slot><kh-slot data-slot="main"></kh-slot></main></body></html>"#;

impl Shells {
    pub fn load(web_dist: &Path) -> Self {
        let mut locales = HashMap::new();
        for locale in crate::locale::SUPPORTED {
            match std::fs::read_to_string(web_dist.join("_pages").join(format!("{locale}.html"))) {
                Ok(html) => {
                    locales.insert(locale, html);
                }
                Err(error) => tracing::warn!(locale, %error, "no page shell"),
            }
        }
        Self { locales }
    }
    fn get(&self, locale: &str) -> &str {
        self.locales
            .get(locale)
            .or_else(|| self.locales.get("en"))
            .map_or(BARE_SHELL, String::as_str)
    }
}

/// Fills `<kh-slot data-slot="name"></kh-slot>`; the slot tag itself is removed.
fn fill(html: &mut String, name: &str, content: &str) {
    let slot = format!("<kh-slot data-slot=\"{name}\"></kh-slot>");
    if let Some(start) = html.find(&slot) {
        html.replace_range(start..start + slot.len(), content);
    }
}

/// JSON inside a `<script>`: no way to close the element or open a comment.
pub fn script_json(value: &Value) -> String {
    value
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

/// HTML this server wrote itself or sanitised (`posts.body_html`), put in a page as is.
pub fn raw(html: String) -> Html {
    Html::from_already_escaped(html)
}

/// An interactive part: `name` is a key of web/src/islands/registry.ts. The browser replaces
/// `fallback` (what readers without JavaScript and search engines see) by the component.
pub fn island(name: &str, props: &Value, fallback: Html) -> Html {
    html! { kh-island data-name=(name) data-props=(props.to_string()) { (fallback) } }
}

/// A date in UTC with AM and PM: `2026-12-28 6:35 AM UTC`, the same in every language. The browser
/// may rewrite it in the visitor's language, still in UTC.
pub fn time_tag(at: OffsetDateTime) -> Html {
    let at = at.to_offset(time::UtcOffset::UTC);
    let machine = at
        .format(format_description!(
            "[year]-[month]-[day]T[hour]:[minute]:[second]Z"
        ))
        .unwrap_or_default();
    let text = at
        .format(format_description!(
            "[year]-[month]-[day] [hour repr:12 padding:none]:[minute] [period] UTC"
        ))
        .unwrap_or_default();
    html! { time datetime=(machine) data-kh-time { (text) } }
}

/// What the header and the islands know about the visitor.
fn viewer_json(state: &AppState, context: &Context) -> Value {
    json!({
        "locale": context.locale,
        "path": context.path,
        "theme": context.theme,
        "signedIn": context.session.is_some(),
        "csrf": context.session.as_ref().map(|s| s.csrf_token.as_str()),
        "mfa": context.session.as_ref().is_some_and(|s| s.aal2),
        "turnstileSiteKey": state.config.turnstile_site_key,
        "dashOrigin": state.config.dash_origin,
        "member": context.member().map(|m| json!({
            "handle": m.handle,
            "avatar": m.avatar_path.as_deref().map(|path| state.media_url(path)),
            "role": m.role,
            "trustLevel": m.trust_level,
            "suspended": m.suspended,
            "emailVerified": m.email_verified,
            "rulesAccepted": m.rules_accepted,
            "unread": m.unread,
        })),
    })
}

pub fn render(state: &AppState, context: &Context, page: Page) -> Response {
    let t = |key: &'static str| state.messages.get(context.locale, key).to_string();
    let site = t("site.name");
    let title = if page.title.is_empty() {
        site.clone()
    } else {
        format!("{} | {site}", page.title)
    };
    let origin = &state.config.origin;
    // A topic keeps one address; a list has one per language.
    let canonical = page.canonical.as_deref().map(|path| {
        if page.alternates {
            format!("{origin}{}", context.href(path))
        } else {
            format!("{origin}{path}")
        }
    });
    let image = page
        .og_image
        .clone()
        .unwrap_or_else(|| format!("{origin}/og/default.png"));
    let head = html! {
        title { (title) }
        meta name="description" content=(page.description);
        @if let Some(url) = &canonical {
            link rel="canonical" href=(url);
            meta property="og:url" content=(url);
            @if page.alternates {
                @let path = page.canonical.as_deref().unwrap_or("/");
                @for locale in crate::locale::SUPPORTED {
                    link rel="alternate" hreflang=(locale) href=(format!("{origin}{}", crate::context::localized(locale, path)));
                }
                link rel="alternate" hreflang="x-default" href=(format!("{origin}{path}"));
            }
            meta name="robots" content="index, follow, max-image-preview:large, max-snippet:-1";
        } @else {
            meta name="robots" content="noindex, follow";
        }
        meta property="og:type" content=(page.og_type);
        meta property="og:site_name" content=(site);
        meta property="og:title" content=(page.title);
        meta property="og:description" content=(page.description);
        meta property="og:image" content=(image);
        meta name="twitter:card" content="summary_large_image";
        @if let Some(extra) = &page.head { (extra) }
        @for data in &page.json_ld {
            script type="application/ld+json" nonce=(context.nonce) { (raw(script_json(data))) }
        }
        @if page.breadcrumbs.len() > 1 {
            script type="application/ld+json" nonce=(context.nonce) {
                (raw(script_json(&json!({
                    "@context": "https://schema.org",
                    "@type": "BreadcrumbList",
                    "itemListElement": page.breadcrumbs.iter().enumerate().map(|(index, (label, path))| json!({
                        "@type": "ListItem", "position": index + 1, "name": label,
                        "item": format!("{origin}{path}"),
                    })).collect::<Vec<_>>(),
                }))))
            }
        }
    };
    let breadcrumbs = html! {
        @if page.breadcrumbs.len() > 1 {
            nav.kf-breadcrumb aria-label=(t("shell.breadcrumb")) {
                ol {
                    @for (index, (label, path)) in page.breadcrumbs.iter().enumerate() {
                        li {
                            @if index + 1 == page.breadcrumbs.len() {
                                span aria-current="page" { (label) }
                            } @else {
                                a data-kh-track="breadcrumb.open" href=(context.href(path)) { (label) }
                            }
                        }
                    }
                }
            }
        }
    };
    let viewer = html! {
        script type="application/json" id="kh-viewer" nonce=(context.nonce) {
            (raw(script_json(&viewer_json(state, context))))
        }
    };
    let mut out = state.shells.get(context.locale).to_string();
    // The visitor's text goes in last, so nothing in it is ever taken for a slot.
    if context.theme != "white" {
        out = out.replacen(
            "data-carbon-theme=\"white\"",
            "data-carbon-theme=\"g100\"",
            1,
        );
    }
    out = out.replace("%NONCE%", &context.nonce);
    fill(&mut out, "head", &head.into_string());
    fill(&mut out, "viewer", &viewer.into_string());
    let breadcrumbs = breadcrumbs.into_string();
    let main = page.main.into_string();
    if let Some(at) = out.find("<kh-slot data-slot=\"main\"></kh-slot>") {
        let (before, after) = out.split_at(at);
        let after = &after["<kh-slot data-slot=\"main\"></kh-slot>".len()..];
        let mut before = before.to_string();
        // rfind: the last slot of this name before main is the shell's own.
        if let Some(start) = before.rfind("<kh-slot data-slot=\"breadcrumbs\"></kh-slot>") {
            before.replace_range(
                start..start + "<kh-slot data-slot=\"breadcrumbs\"></kh-slot>".len(),
                &breadcrumbs,
            );
        }
        out = format!("{before}{main}{after}");
    }
    let mut response = (page.status, out).into_response();
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, max-age=0"),
    );
    response
}

/// The whole content of a page that only says something: an icon, a title, one or two sentences and
/// the next step. Every such page uses it, so they all look the same.
pub struct Notice<'a> {
    /// Name of a Carbon icon of content/icons.rs.
    pub icon: &'a str,
    pub title: &'a str,
    pub text: Option<&'a str>,
    /// `action` and `quiet_action`, or a form.
    pub actions: Html,
}

pub fn notice(notice: Notice) -> Html {
    html! {
        section.kf-status {
            div.kf-notice {
                span.kf-notice__icon { (icon(notice.icon, 24)) }
                h1 { (notice.title) }
                @if let Some(text) = notice.text { p { (text) } }
                div.kf-notice__actions { (notice.actions) }
            }
        }
    }
}

/// The main step of a notice. One at most.
pub fn action(href: &str, text: &str) -> Html {
    html! { a.kf-button data-kh-track="page.action" href=(href) { (text) } }
}

/// Another way out of a notice.
pub fn quiet_action(href: &str, text: &str) -> Html {
    html! { a.kf-button.kf-button--ghost data-kh-track="page.second_action" href=(href) { (text) } }
}

/// The page for an error, in the site's design.
pub fn error_page(state: &AppState, context: &Context, error: &crate::error::ApiError) -> Response {
    let key = format!("error.{}", error.code);
    let text = state
        .messages
        .find(context.locale, &key)
        .unwrap_or_else(|| state.messages.get(context.locale, "error.unavailable"))
        .to_string();
    let t = |key: &'static str| state.text(context, key);
    let home = context.href("/");
    let mut here = context.href(&context.path);
    if let Some(query) = &context.query {
        here = format!("{here}?{query}");
    }
    // `//host` would lead to another site.
    if here.starts_with("//") {
        here = home.clone();
    }
    let sign_in = || {
        let back: String = form_urlencoded::byte_serialize(here.as_bytes()).collect();
        action(
            &format!("/auth/start?return_to={back}"),
            &t("shell.sign_in"),
        )
    };
    let (icon, actions) = match error.code {
        "not_found" => (
            "Search",
            html! {
                (action(&home, &t("shell.home")))
                (quiet_action(&context.href("/search"), &t("content.search.title")))
            },
        ),
        "sign_in_required" | "mfa_required" => (
            "Locked",
            html! { (sign_in()) (quiet_action(&home, &t("shell.home"))) },
        ),
        "account_unavailable" | "suspended" | "banned" | "address_blocked" => (
            "Locked",
            html! {
                (action(&home, &t("shell.home")))
                (quiet_action(
                    &format!("{}/?view=support-requests&new=1", state.config.dash_origin),
                    &t("ui.support.action"),
                ))
            },
        ),
        "not_allowed" => ("Locked", action(&home, &t("shell.home"))),
        _ => (
            "Information",
            html! {
                (action(&here, &t("moderation.try_again")))
                (quiet_action(&home, &t("shell.home")))
            },
        ),
    };
    let main = notice(Notice {
        icon,
        title: &text,
        text: None,
        actions,
    });
    let mut page = Page::new(text.clone(), text, main);
    page.status = error.status;
    render(state, context, page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_cannot_leave_its_script() {
        let text = script_json(&json!({"a": "</script><!--&"}));
        assert!(!text.contains('<') && !text.contains('>') && !text.contains('&'));
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap()["a"],
            "</script><!--&"
        );
    }

    #[test]
    fn times_are_utc_with_am_pm() {
        let at = OffsetDateTime::from_unix_timestamp(1_798_439_700).unwrap();
        let html = time_tag(at).into_string();
        assert!(html.contains("AM UTC") || html.contains("PM UTC"), "{html}");
    }
}
