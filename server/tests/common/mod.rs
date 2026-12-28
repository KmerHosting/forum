//! A forum on a free port with the local test database (db/test/reset.sh), and accounts for it.
#![allow(dead_code)]

use std::sync::atomic::{AtomicU32, Ordering};

use axum::http::StatusCode;
use forum::app::{AppState, Shared, router};
use forum::auth::code::{self, Claims};
use forum::config::Config;
use reqwest::{Method, Response};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub const ORIGIN: &str = "https://forum.test";
pub const DASH: &str = "https://dash.test";
pub const KEY: [u8; 32] = [9; 32];

pub struct Site {
    pub base: String,
    pub admin: PgPool,
    pub state: Shared,
    pub http: reqwest::Client,
    /// Each test has its own address, so their limits do not mix.
    pub ip: String,
}

/// `None`, with a message, when FORUM_TEST_DB is missing.
pub async fn site(extra: &[(&str, &str)]) -> Option<Site> {
    let Ok(database) = std::env::var("FORUM_TEST_DB") else {
        eprintln!("skipped: set FORUM_TEST_DB to a database made by db/test/reset.sh");
        return None;
    };
    let server = format!("127.0.0.1:55432/{database}");
    let key = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(KEY)
    };
    let url = format!("postgres://forum_app:forum_app@{server}");
    let config = Config::from_lookup(|name| {
        if let Some((_, value)) = extra.iter().find(|(key, _)| *key == name) {
            return Some(value.to_string());
        }
        match name {
            "DATABASE_URL" => Some(url.clone()),
            "DATABASE_MAX_CONNECTIONS" => Some("4".into()),
            "FORUM_ORIGIN" => Some(ORIGIN.into()),
            "DASH_ORIGIN" => Some(DASH.into()),
            "FORUM_AUTH_KEY" => Some(key.clone()),
            "WEB_DIST" => Some("/nonexistent".into()),
            _ => None,
        }
    })
    .unwrap();
    let state = AppState::new(config).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let random: u16 = rand::random();
    let ip = format!(
        "10.{}.{}.{}",
        random >> 8,
        random & 255,
        NEXT.fetch_add(1, Ordering::Relaxed) % 250
    );
    Some(Site {
        base,
        admin: PgPool::connect(&format!("postgres://postgres:postgres@{server}"))
            .await
            .unwrap(),
        state,
        http: reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap(),
        ip,
    })
}

#[derive(Clone, Copy)]
pub struct Account {
    pub id: Uuid,
    pub session: Uuid,
}

/// What the browser keeps after `/auth/start`.
pub struct Flow {
    pub cookie: String,
    pub state: String,
    pub challenge: String,
}

pub struct Browser {
    /// `name=value`
    pub cookie: String,
    pub csrf: String,
}

pub fn set_cookies(response: &Response) -> Vec<String> {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|value| value.to_str().unwrap().to_string())
        .collect()
}

/// `name=value` of the session cookie an answer sets.
pub fn session_cookie(response: &Response) -> Option<String> {
    set_cookies(response)
        .iter()
        .find(|cookie| {
            cookie.starts_with("__Host-kf_session=") || cookie.starts_with("kf_session=")
        })
        .map(|cookie| cookie.split(';').next().unwrap().to_string())
}

pub fn location(response: &Response) -> &str {
    response.headers()["location"].to_str().unwrap()
}

impl Site {
    pub async fn sql(&self, sql: &'static str, id: Uuid) {
        sqlx::query(sql)
            .bind(id)
            .execute(&self.admin)
            .await
            .unwrap();
    }

    pub async fn account(&self) -> Account {
        let account = Account {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
        };
        self.sql(
            "insert into public.dashboard_users (id, email, full_name, email_verified_at) values ($1, $1 || '@example.test', 'Test', now())",
            account.id,
        )
        .await;
        sqlx::query("insert into auth.sessions (id, user_id, aal) values ($1, $2, 'aal1')")
            .bind(account.session)
            .bind(account.id)
            .execute(&self.admin)
            .await
            .unwrap();
        account
    }

    pub fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.base))
            .header("x-forwarded-for", &self.ip)
    }

    pub async fn start(&self, return_to: &str) -> Flow {
        let query: String = form_urlencoded::byte_serialize(return_to.as_bytes()).collect();
        let response = self
            .request(Method::GET, &format!("/auth/start?return_to={query}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let target = location(&response);
        let query = target
            .strip_prefix("https://dash.test/forum/sign-in/?")
            .expect("the dashboard's page");
        let value = |name: &str| {
            form_urlencoded::parse(query.as_bytes())
                .find(|(key, _)| key == name)
                .unwrap()
                .1
                .to_string()
        };
        Flow {
            cookie: set_cookies(&response)[0].split(';').next().unwrap().into(),
            state: value("state"),
            challenge: value("code_challenge"),
        }
    }

    pub fn claims(&self, account: Account, flow: &Flow) -> Claims {
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        Claims {
            v: 1,
            jti: Uuid::new_v4(),
            sub: account.id,
            sid: account.session,
            aal: "aal1".into(),
            challenge: flow.challenge.clone(),
            iat: now,
            exp: now + 60,
        }
    }

    /// The return from the dashboard, with the cookies given.
    pub async fn callback(&self, code: &str, state: &str, cookies: &str) -> Response {
        self.request(
            Method::GET,
            &format!("/auth/callback?code={code}&state={state}"),
        )
        .header("cookie", cookies)
        .send()
        .await
        .unwrap()
    }

    pub async fn sign_in(&self, account: Account) -> Browser {
        self.sign_in_with(account, "aal1").await
    }

    pub async fn sign_in_with(&self, account: Account, aal: &str) -> Browser {
        let flow = self.start("/").await;
        let claims = Claims {
            aal: aal.into(),
            ..self.claims(account, &flow)
        };
        let response = self
            .callback(&code::seal(&KEY, &claims), &flow.state, &flow.cookie)
            .await;
        let cookie = session_cookie(&response)
            .unwrap_or_else(|| panic!("no session: {}", response.status()));
        let csrf = self.viewer(&cookie).await["csrf"]
            .as_str()
            .unwrap()
            .to_string();
        Browser { cookie, csrf }
    }

    /// The visitor as a page sees them.
    pub async fn viewer(&self, cookie: &str) -> Value {
        let html = self
            .request(Method::GET, "/no-such-page")
            .header("cookie", cookie)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let start = html.find("id=\"kh-viewer\"").expect("the visitor");
        let json = html[start..].split_once('>').unwrap().1;
        serde_json::from_str(json.split("</script>").next().unwrap()).unwrap()
    }

    /// A call of the interface, with everything it sends.
    pub async fn api(
        &self,
        browser: &Browser,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = self
            .request(method, &format!("/api{path}"))
            .header("cookie", &browser.cookie)
            .header("origin", ORIGIN)
            .header("x-csrf-token", &browser.csrf);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        let text = response.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// A signed-in member with a new name.
    pub async fn member(&self) -> (Account, Browser, String) {
        let account = self.account().await;
        let browser = self.sign_in(account).await;
        let handle = format!("m{}", &account.id.simple().to_string()[..12]);
        let (status, answer) = self
            .api(
                &browser,
                Method::POST,
                "/auth/welcome",
                Some(serde_json::json!({ "handle": handle, "acceptRules": true })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        (account, browser, handle)
    }
}
