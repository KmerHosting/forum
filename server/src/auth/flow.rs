//! Sign-in with the dashboard: `/auth/start` sends the visitor to dash.kmerhosting.com with a
//! state and a PKCE challenge, `/auth/callback` checks the sealed code and opens the session.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::header::{CACHE_CONTROL, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use maud::html;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{code, cookies};
use crate::app::{AppState, Shared, cookie, redirect};
use crate::context::{Context, localized};
use crate::error::ApiError;
use crate::page::{self, Page};
use crate::{locale, safety};

const MAX_RETURN: usize = 500;

/// The page to come back to: an address of this site, or the home page.
pub fn return_to(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "/".into();
    };
    let ok = value.len() <= MAX_RETURN
        && value.starts_with('/')
        // "//host" and "/\host" are other sites for a browser.
        && !value[1..].starts_with(['/', '\\'])
        && !value.contains('\\')
        && value.is_ascii()
        && !value.chars().any(char::is_control)
        && !value.split(['?', '#']).next().is_some_and(|path| path.contains("//"))
        // Never back into the sign-in itself.
        && !value.starts_with("/auth/");
    if ok { value.into() } else { "/".into() }
}

/// Kept in the browser between the two steps.
#[derive(Serialize, Deserialize)]
struct Flow {
    state: String,
    verifier: String,
    return_to: String,
}

impl Flow {
    fn cookie(&self) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).expect("three texts"))
    }
    fn read(value: &str) -> Option<Self> {
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(value).ok()?).ok()
    }
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The address escaped for one query value.
fn query_value(text: &str) -> String {
    form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

#[derive(Deserialize)]
pub struct Start {
    return_to: Option<String>,
}

pub async fn start(
    State(state): State<Shared>,
    context: Context,
    Query(query): Query<Start>,
) -> Response {
    let return_to = return_to(query.return_to.as_deref());
    if let Err(error) = safety::limit(&state, &context, "sign_in").await {
        return problem(&state, &context, &error, &return_to);
    }
    if state.config.auth_key.is_none() && !state.config.insecure_local {
        tracing::error!("FORUM_AUTH_KEY is missing: nobody can sign in");
        return problem(&state, &context, &ApiError::unavailable(), &return_to);
    }
    let flow = Flow {
        state: cookies::secret(),
        verifier: cookies::secret(),
        return_to,
    };
    let target = format!(
        "{}/forum/sign-in/?state={}&code_challenge={}",
        state.config.dash_origin,
        flow.state,
        code::challenge(&flow.verifier)
    );
    let mut response = redirect(StatusCode::SEE_OTHER, &target);
    response.headers_mut().append(
        SET_COOKIE,
        cookies::set(
            &state.config,
            cookies::flow_name(&state.config),
            &flow.cookie(),
            cookies::FLOW_SECONDS,
        ),
    );
    no_store(response)
}

#[derive(Deserialize)]
pub struct Callback {
    code: Option<String>,
    state: Option<String>,
}

pub async fn callback(
    State(state): State<Shared>,
    context: Context,
    headers: HeaderMap,
    Query(query): Query<Callback>,
) -> Response {
    let flow = cookie(&headers, cookies::flow_name(&state.config)).and_then(Flow::read);
    let back = return_to(flow.as_ref().map(|flow| flow.return_to.as_str()));
    // The callback has one address; the visitor's language is the one of the page they left.
    let context = Context {
        locale: locale::exact_prefix(&back).unwrap_or(context.locale),
        ..context
    };
    let mut response = match finish(&state, &context, &headers, flow, query).await {
        Ok((cookie, member)) => {
            let target = if member {
                back
            } else {
                welcome(context.locale, &back)
            };
            let mut response = redirect(StatusCode::SEE_OTHER, &target);
            response.headers_mut().append(SET_COOKIE, cookie);
            response
        }
        Err(error) => problem(&state, &context, &error, &back),
    };
    // A state is used once, whatever happened.
    response.headers_mut().append(
        SET_COOKIE,
        cookies::set(&state.config, cookies::flow_name(&state.config), "", 0),
    );
    no_store(response)
}

/// Where a person without a forum name goes first.
fn welcome(locale: &str, back: &str) -> String {
    let page = localized(locale, "/welcome");
    if back == "/" || back == page {
        page
    } else {
        format!("{page}?return_to={}", query_value(back))
    }
}

async fn finish(
    state: &AppState,
    context: &Context,
    headers: &HeaderMap,
    flow: Option<Flow>,
    query: Callback,
) -> Result<(HeaderValue, bool), ApiError> {
    let expired = || ApiError::bad_request("sign_in_expired");
    safety::limit(state, context, "sign_in").await?;
    let key = state.config.auth_key.ok_or_else(ApiError::unavailable)?;
    let (Some(flow), Some(sealed), Some(given)) = (flow, query.code, query.state) else {
        return Err(expired());
    };
    if !bool::from(flow.state.as_bytes().ct_eq(given.as_bytes())) {
        return Err(expired());
    }
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let claims = code::open(&key, &sealed, &flow.verifier, now).ok_or_else(expired)?;
    let first: bool = sqlx::query_scalar("select forum.server_use_code($1, to_timestamp($2))")
        .bind(claims.jti)
        .bind(claims.exp as f64)
        .fetch_one(state.db.pool())
        .await?;
    if !first {
        return Err(expired());
    }
    open_session(state, headers, claims.sub, claims.sid, &claims.aal).await
}

/// A new session, with a new secret, in place of the browser's previous one. Returns the cookie
/// and whether the person already has a forum name.
async fn open_session(
    state: &AppState,
    headers: &HeaderMap,
    account: Uuid,
    dashboard_session: Uuid,
    aal: &str,
) -> Result<(HeaderValue, bool), ApiError> {
    let name = cookies::session_name(&state.config);
    let secret = cookies::secret();
    let hash = cookies::session_hash(&secret).expect("made of 32 bytes");
    let previous = cookie(headers, name).and_then(cookies::session_hash);
    let (member, expires): (Option<i64>, OffsetDateTime) =
        sqlx::query_as("select * from forum.server_open_session($1, $2, $3, $4, $5, $6)")
            .bind(hash.as_slice())
            .bind(previous.as_ref().map(<[u8; 32]>::as_slice))
            .bind(account)
            .bind(dashboard_session)
            .bind(aal)
            .bind(cookies::secret())
            .fetch_one(state.db.pool())
            .await?;
    if let Some(previous) = previous {
        state.sessions.forget(&previous);
    }
    let left = (expires - OffsetDateTime::now_utc()).whole_seconds();
    Ok((
        cookies::set(&state.config, name, &secret, left),
        member.is_some(),
    ))
}

/// The sign-in failed: what happened, and a way to try again.
fn problem(state: &AppState, context: &Context, error: &ApiError, back: &str) -> Response {
    let t = |key: &'static str| state.text(context, key);
    let key = format!("error.{}", error.code);
    let text = state
        .messages
        .find(context.locale, &key)
        .unwrap_or_else(|| state.messages.get(context.locale, "error.unavailable"))
        .to_string();
    let again = format!("/auth/start?return_to={}", query_value(back));
    let mut page = Page::new(
        t("auth.failed.title"),
        text.clone(),
        html! {
            section.kf-status {
                h1 { (t("auth.failed.title")) }
                p { (text) }
                p {
                    a.kf-link href=(again) { (t("auth.failed.again")) }
                    " "
                    a.kf-link href=(context.href("/")) { (t("shell.home")) }
                }
            }
        },
    );
    page.status = error.status;
    no_store(page::render(state, context, page))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dev {
    account_id: Uuid,
    #[serde(default)]
    aal2: bool,
}

/// POST /auth/dev: a session for an account of the local test database. The SQL function it calls
/// exists only there (db/test/dev.sql).
pub async fn dev(
    State(state): State<Shared>,
    context: Context,
    headers: HeaderMap,
    Json(body): Json<Dev>,
) -> Response {
    if !state.config.insecure_local {
        return crate::app::fail(&state, &context, ApiError::not_found());
    }
    let result = async {
        let aal = if body.aal2 { "aal2" } else { "aal1" };
        let session: Uuid = sqlx::query_scalar("select forum.dev_dashboard_session($1, $2)")
            .bind(body.account_id)
            .bind(aal)
            .fetch_one(state.db.pool())
            .await?;
        let (cookie, _) = open_session(&state, &headers, body.account_id, session, aal).await?;
        Ok(([(SET_COOKIE, cookie)], StatusCode::NO_CONTENT))
    };
    crate::app::answer(&state, &context, result.await).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_to_this_site_only() {
        for ok in [
            "/",
            "/fr/topics/12/a-b?page=2",
            "/search?q=https://a.example",
        ] {
            assert_eq!(return_to(Some(ok)), ok);
        }
        for bad in [
            "",
            "https://evil.example",
            "//evil.example",
            "/\\evil.example",
            "/a\\b",
            "\\\\evil.example",
            "/a\nSet-Cookie: x",
            "/\t/evil.example",
            "/a//evil.example",
            "javascript:alert(1)",
            "evil",
            " /x",
            "/auth/start",
            &format!("/{}", "a".repeat(500)),
        ] {
            assert_eq!(return_to(Some(bad)), "/", "{bad:?}");
        }
        assert_eq!(return_to(None), "/");
    }

    #[test]
    fn welcome_keeps_the_page() {
        assert_eq!(welcome("en", "/"), "/welcome");
        assert_eq!(
            welcome("fr", "/fr/c/vps?page=2"),
            "/fr/welcome?return_to=%2Ffr%2Fc%2Fvps%3Fpage%3D2"
        );
    }
}
