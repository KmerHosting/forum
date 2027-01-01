//! The HTTP side: every request goes through `prepare` (language prefix, cookies, session, origin
//! check), then the routes of each module, then the files of the web build.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_TYPE, HOST, HeaderName, HeaderValue, LOCATION, ORIGIN,
};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::json;
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::services::ServeFile;

use crate::config::Config;
use crate::context::Context;
use crate::db::Db;
use crate::error::{ApiError, Error};
use crate::messages::Messages;
use crate::page::{self, Shells};
use crate::{auth, community, content, locale, moderation, safety, search};

pub struct AppState {
    pub config: Config,
    pub db: Db,
    pub http: reqwest::Client,
    pub messages: Messages,
    pub shells: Shells,
    /// Notifications sent to the open tabs of a member.
    pub hub: community::Hub,
    pub limits: safety::Limits,
    pub sessions: auth::AccountChecks,
    pub content: content::Engine,
    pub search: search::Engine,
}

pub type Shared = Arc<AppState>;

impl AppState {
    pub fn new(config: Config) -> Result<Shared, Error> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("kmerhosting-forum/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(15))
            .build()?;
        Ok(Arc::new(Self {
            db: Db::connect(&config)?,
            http,
            messages: Messages::load(&config.web_dist),
            shells: Shells::load(&config.web_dist),
            hub: community::Hub::default(),
            limits: safety::Limits::default(),
            sessions: auth::AccountChecks::default(),
            content: content::Engine::new(&config),
            search: search::Engine::load(&config),
            config,
        }))
    }

    /// Public address of a stored image: `path` is `<key>/<file>` in the forum-media bucket.
    pub fn media_url(&self, path: &str) -> String {
        match &self.config.media_public_url {
            Some(base) => format!("{base}/{path}"),
            None => format!("/media/{path}"),
        }
    }

    pub fn text(&self, context: &Context, key: &'static str) -> String {
        self.messages.get(context.locale, key).to_string()
    }
}

/// `{"error":{"code","message",...data}}` for the interface, a page for a browser.
pub fn fail(state: &AppState, context: &Context, error: ApiError) -> Response {
    if !context.path.starts_with("/api/") {
        return page::error_page(state, context, &error);
    }
    let key = format!("error.{}", error.code);
    let mut message = state
        .messages
        .find(context.locale, &key)
        .unwrap_or_else(|| state.messages.get(context.locale, "error.unavailable"))
        .to_string();
    for (name, value) in &error.data {
        let value = value.as_str().map_or(value.to_string(), str::to_string);
        message = message.replace(&format!("{{{name}}}"), &value);
    }
    let mut body = serde_json::Map::from_iter(error.data.clone());
    body.insert("code".into(), error.code.into());
    body.insert("message".into(), message.into());
    let mut response = (error.status, axum::Json(json!({ "error": body }))).into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Handlers return `Result<impl IntoResponse, ApiError>` inside `answer`:
/// `answer(&state, &context, handler_body().await)`.
pub fn answer<T: IntoResponse>(
    state: &AppState,
    context: &Context,
    result: Result<T, ApiError>,
) -> Response {
    match result {
        Ok(value) => value.into_response(),
        Err(error) => fail(state, context, error),
    }
}

pub fn router(state: Shared) -> Router {
    let routes = Router::new()
        .route("/api/health", get(health))
        .merge(auth::routes())
        .merge(safety::routes())
        .merge(content::routes())
        .merge(community::routes())
        .merge(moderation::routes())
        .merge(search::routes())
        .fallback(files)
        .with_state(state.clone());
    // `prepare` changes the path, so it has to run before the routes are matched.
    let compress = CompressionLayer::new().compress_when(
        DefaultPredicate::new().and(NotForContentType::const_new("text/event-stream")),
    );
    Router::new()
        .fallback_service(routes)
        .layer(middleware::from_fn_with_state(state, prepare))
        .layer(compress)
}

/// Never asks the database: a release is healthy as soon as it answers.
async fn health() -> Response {
    axum::Json(json!({
        "status": "ok",
        "service": "kmerhosting-forum",
        "monitor_keyword": "kmerhosting-forum",
        "version": env!("CARGO_PKG_VERSION"),
    }))
    .into_response()
}

pub const THEME_COOKIE: &str = "kh_forum_theme";

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all("cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| {
            let (key, value) = pair.trim().split_once('=')?;
            (key == name).then_some(value)
        })
}

pub fn redirect(status: StatusCode, location: &str) -> Response {
    let mut response = status.into_response();
    if let Ok(value) = HeaderValue::from_str(location) {
        response.headers_mut().insert(LOCATION, value);
    }
    response
}

fn with_query(path: &str, query: Option<&str>) -> String {
    match query {
        Some(query) => format!("{path}?{query}"),
        None => path.to_string(),
    }
}

fn is_file_path(path: &str) -> bool {
    path.starts_with("/_assets/")
        || path.starts_with("/_messages/")
        || path.starts_with("/brand/")
        || path.starts_with("/favicon")
        || path == "/api/health"
}

async fn prepare(State(state): State<Shared>, mut request: Request, next: Next) -> Response {
    let full = request.uri().path().to_string();
    let query = request.uri().query().map(str::to_string);
    if full.len() > 1 && (full.ends_with('/') || full.contains("//")) {
        // One slash at a time: "//host", alone or after "/en", would leave the site.
        let parts: Vec<&str> = full.split('/').filter(|part| !part.is_empty()).collect();
        let target = format!("/{}", parts.join("/"));
        return redirect(
            StatusCode::PERMANENT_REDIRECT,
            &with_query(&target, query.as_deref()),
        );
    }
    let headers = request.headers();
    let prefix = locale::exact_prefix(&full);
    // Short Chinese codes, another letter case, and /en go to the one address of a page.
    if prefix.is_none_or(|p| p == locale::DEFAULT)
        && let Some(first) = full.split('/').nth(1)
        && let Some(code) = alias(first)
    {
        let rest = &full[1 + first.len()..];
        let target = crate::context::localized(code, if rest.is_empty() { "/" } else { rest });
        return redirect(
            StatusCode::PERMANENT_REDIRECT,
            &with_query(&target, query.as_deref()),
        );
    }
    let path = match prefix {
        Some(_) => locale::strip_prefix(&full).unwrap_or("/").to_string(),
        None => full.clone(),
    };
    let language = headers.get("accept-language").and_then(|v| v.to_str().ok());
    // Pages without a prefix are the English ones. Only the home page follows the visitor.
    if full == "/" && matches!(*request.method(), Method::GET | Method::HEAD) {
        let wanted = locale::resolve(cookie(headers, locale::LOCALE_COOKIE), language);
        if wanted != locale::DEFAULT {
            let mut response = redirect(
                StatusCode::TEMPORARY_REDIRECT,
                &with_query(&format!("/{wanted}"), query.as_deref()),
            );
            response
                .headers_mut()
                .insert("vary", HeaderValue::from_static("Accept-Language, Cookie"));
            return response;
        }
    }
    // The API answers in the language of the page that calls it.
    let locale = prefix.unwrap_or_else(|| {
        path.starts_with("/api/")
            .then(|| headers.get("x-kh-locale")?.to_str().ok())
            .flatten()
            .and_then(locale::normalize)
            .unwrap_or(locale::DEFAULT)
    });
    let ip = crate::ip::client_ip(headers);
    let mut context = Context {
        locale,
        prefixed: prefix.is_some(),
        path: path.clone(),
        query: query.clone(),
        theme: if cookie(headers, THEME_COOKIE) == Some("g100") {
            "g100"
        } else {
            "white"
        },
        nonce: uuid::Uuid::new_v4().simple().to_string(),
        ip,
        ip_hash: safety::ip_hash(&state.config, ip),
        session: None,
    };
    // The unsubscribe link of an e-mail works without a session, and never reads one: its token is
    // all it goes by, so it needs no origin check either (RFC 8058, the mail service posts to it).
    let by_token = path == auth::UNSUBSCRIBE_PATH;
    if !is_file_path(&path) && !by_token {
        match auth::read_session(&state, request.method(), headers).await {
            Ok(session) => context.session = session,
            Err(error) => return finish(&state, &context, fail(&state, &context, error)),
        }
    }
    if !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) && !by_token
        && let Err(error) = check_origin(&state, &context, headers)
    {
        return finish(&state, &context, fail(&state, &context, error));
    }
    let target = with_query(&path, query.as_deref());
    match target.parse::<Uri>() {
        Ok(uri) => *request.uri_mut() = uri,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    }
    request.extensions_mut().insert(context.clone());
    let staff_change = context.path.starts_with("/api/staff/") && !request.method().is_safe();
    let response = next.run(request).await;
    if staff_change && response.status().is_success() {
        // Visitors see what the staff changed at once, not when the kept pages expire.
        state.content.pages.clear();
        state.limits.refresh();
    }
    finish(&state, &context, response)
}

/// A first path segment that names a language without being its exact code.
fn alias(segment: &str) -> Option<&'static str> {
    if segment == locale::DEFAULT {
        return Some(locale::DEFAULT);
    }
    let known = locale::SUPPORTED
        .iter()
        .any(|code| code.eq_ignore_ascii_case(segment))
        || matches!(
            segment.to_ascii_lowercase().as_str(),
            "zh" | "zh-cn" | "zh-sg" | "zh-tw" | "zh-hk" | "zh-mo"
        );
    if !known {
        return None;
    }
    locale::normalize(segment).filter(|code| *code != segment)
}

/// Writes come from the forum's own pages only. Other kmerhosting.com subdomains are "same site"
/// for the browser, so the cookie attribute alone is not enough: the Origin must be the forum and
/// a signed-in request carries the session's token.
fn check_origin(state: &AppState, context: &Context, headers: &HeaderMap) -> Result<(), ApiError> {
    let origin = headers.get(ORIGIN).and_then(|v| v.to_str().ok());
    if origin != Some(state.config.origin.as_str()) {
        return Err(ApiError::forbidden("bad_origin"));
    }
    if let Some(session) = &context.session {
        use subtle::ConstantTimeEq;
        let token = headers
            .get("x-csrf-token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if !bool::from(token.as_bytes().ct_eq(session.csrf_token.as_bytes())) {
            return Err(ApiError::forbidden("page_expired"));
        }
    }
    Ok(())
}

/// Security headers of every answer.
fn finish(state: &AppState, context: &Context, mut response: Response) -> Response {
    let media = state
        .config
        .media_public_url
        .as_deref()
        .and_then(|url| url.split('/').nth(2))
        .map(|host| format!(" https://{host}"))
        .unwrap_or_default();
    let csp = format!(
        "default-src 'none'; script-src 'self' 'nonce-{nonce}' https://challenges.cloudflare.com; \
         style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:{media}; font-src 'self'; \
         connect-src 'self' https://kmerhosting.com; frame-src https://challenges.cloudflare.com; manifest-src 'self'; \
         form-action 'self' {dash}; base-uri 'none'; frame-ancestors 'none'",
        nonce = context.nonce,
        dash = state.config.dash_origin,
    );
    let headers = response.headers_mut();
    // An answer of the API may be personal: nobody keeps it unless it says so itself.
    if context.path.starts_with("/api/") && !headers.contains_key(CACHE_CONTROL) {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    let mut set = |name: &'static str, value: &str| {
        if let Ok(value) = HeaderValue::from_str(value) {
            headers.insert(HeaderName::from_static(name), value);
        }
    };
    set("content-security-policy", &csp);
    set("x-content-type-options", "nosniff");
    set("referrer-policy", "strict-origin-when-cross-origin");
    set("cross-origin-opener-policy", "same-origin");
    set(
        "permissions-policy",
        "camera=(), microphone=(), geolocation=(), payment=(), usb=()",
    );
    if !state.config.insecure_local {
        set("strict-transport-security", "max-age=31536000");
    }
    response
}

/// A page opened before an update still asks for the files of its own version: a missing script
/// reloads the page once instead of breaking it.
const STALE_SCRIPT: &str = r#"const key = "kh-stale-reload";
let last = 0;
try { last = Number(sessionStorage.getItem(key)) || 0; } catch {}
if (Date.now() - last < 20000) throw new Error("This file is not part of the current version.");
let saved = false;
try { sessionStorage.setItem(key, String(Date.now())); saved = true; } catch {}
if (!saved) throw new Error("This file is not part of the current version.");
location.reload();
await new Promise(() => {});
export {};
"#;

/// Files of the web build, then the "not found" page.
async fn files(State(state): State<Shared>, context: Context, request: Request) -> Response {
    let path = context.path.clone();
    if !matches!(*request.method(), Method::GET | Method::HEAD) || path.starts_with("/api/") {
        return fail(&state, &context, ApiError::not_found());
    }
    if !context.prefixed
        && let Some(file) = static_file(&state.config.web_dist, &path)
    {
        let cache = if path.starts_with("/_assets/") || path.starts_with("/_messages/") {
            "public, max-age=31536000, immutable"
        } else if path.starts_with("/brand/") {
            "public, max-age=2592000"
        } else {
            "public, max-age=3600"
        };
        let mut response = match ServeFile::new(file).oneshot(request).await {
            Ok(response) => response.map(Body::new),
            Err(never) => match never {},
        };
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
        return response;
    }
    if path.starts_with("/_assets/") {
        let (kind, body) = if path.ends_with(".js") {
            ("text/javascript; charset=utf-8", STALE_SCRIPT)
        } else if path.ends_with(".css") {
            ("text/css; charset=utf-8", "")
        } else {
            return StatusCode::NOT_FOUND.into_response();
        };
        return (
            [(CONTENT_TYPE, kind), (CACHE_CONTROL, "no-store")],
            body.to_string(),
        )
            .into_response();
    }
    fail(&state, &context, ApiError::not_found())
}

/// A file of the build. Never a dot file, a page shell or a build manifest.
fn static_file(root: &std::path::Path, path: &str) -> Option<std::path::PathBuf> {
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?;
    let mut file = root.to_path_buf();
    for (index, segment) in decoded.split('/').skip(1).enumerate() {
        let allowed = !segment.is_empty()
            && !segment.starts_with('.')
            && !segment.contains(['\\', '\0'])
            && !(index == 0 && segment.starts_with("_pages"));
        if !allowed {
            return None;
        }
        file.push(segment);
    }
    file.is_file().then_some(file)
}

/// The host nginx passed on; only for logs and tests.
pub fn host(headers: &HeaderMap) -> Option<&str> {
    headers.get(HOST)?.to_str().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_aliases() {
        assert_eq!(alias("en"), Some("en"));
        assert_eq!(alias("zh"), Some("zh-Hans"));
        assert_eq!(alias("zh-TW"), Some("zh-Hant"));
        assert_eq!(alias("FR"), Some("fr"));
        assert_eq!(alias("fr"), None);
        assert_eq!(alias("topics"), None);
        assert_eq!(alias("free-vps"), None);
    }

    #[test]
    fn files_stay_in_the_build() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("_pages")).unwrap();
        std::fs::write(dir.path().join("_pages/en.html"), "x").unwrap();
        std::fs::write(dir.path().join("robots.txt"), "x").unwrap();
        assert!(static_file(dir.path(), "/robots.txt").is_some());
        assert!(static_file(dir.path(), "/_pages/en.html").is_none());
        assert!(static_file(dir.path(), "/../etc/passwd").is_none());
        assert!(static_file(dir.path(), "/%2e%2e/etc/passwd").is_none());
    }
}
