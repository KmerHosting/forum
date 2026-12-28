//! The e-mail summary, with a local stand-in for the forum-mail function, and its unsubscribe link.

mod common;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use common::*;
use forum::auth::digest;
use hmac::Mac;
use reqwest::Method;
use serde_json::{Value, json};
use sha2::Digest;

const SECRET: &str = "a-secret-of-at-least-thirty-two-characters";

#[derive(Default)]
struct Mailbox {
    mails: Vec<Value>,
    answer: Option<StatusCode>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Checks the signature as the function does.
fn signed(headers: &HeaderMap, body: &[u8]) -> bool {
    let header = |name: &str| headers[name].to_str().unwrap().to_string();
    let text = format!(
        "{}.{}.POST./forum-mail.application/json.{}",
        header("x-forum-timestamp"),
        header("x-forum-request-id"),
        hex(&sha2::Sha256::digest(body))
    );
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(SECRET.as_bytes()).unwrap();
    mac.update(text.as_bytes());
    hex(&mac.finalize().into_bytes()) == header("x-forum-signature")
}

async fn mail_function() -> (String, Arc<Mutex<Mailbox>>) {
    let mailbox = Arc::new(Mutex::new(Mailbox::default()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let inbox = mailbox.clone();
    let app = Router::new().route(
        "/forum-mail",
        post(move |headers: HeaderMap, body: Bytes| async move {
            assert!(signed(&headers, &body));
            let mut inbox = inbox.lock().unwrap();
            inbox.mails.push(serde_json::from_slice(&body).unwrap());
            inbox.answer.unwrap_or(StatusCode::OK)
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, mailbox)
}

// One test: the job works on the whole database, so two of them would send each other's mails.
#[tokio::test]
async fn summaries_go_once_and_can_be_stopped() {
    let (url, mailbox) = mail_function().await;
    let Some(site) = site(&[("FUNCTIONS_URL", &url), ("FORUM_FUNCTION_SECRET", SECRET)]).await
    else {
        return;
    };
    sqlx::query("update forum.member_preferences set digest = 'off'")
        .execute(&site.admin)
        .await
        .unwrap();
    let (account, browser, handle) = site.member().await;
    let id: i64 = sqlx::query_scalar("select id from forum.members where account_id = $1")
        .bind(account.id)
        .fetch_one(&site.admin)
        .await
        .unwrap();
    sqlx::raw_sql(
        "insert into forum.categories (slug, name) values ('test', 'Test') on conflict do nothing",
    )
    .execute(&site.admin)
    .await
    .unwrap();
    let topic: i64 = sqlx::query_scalar(
        "insert into forum.topics (category_id, author_id, title, slug) select id, $1, 'My server <b>', 'my-server' from forum.categories where slug = 'test' returning id",
    )
    .bind(id)
    .fetch_one(&site.admin)
    .await
    .unwrap();
    let notify = |kind: &'static str, read: bool, topic: i64| {
        let admin = site.admin.clone();
        async move {
            sqlx::query("insert into forum.notifications (member_id, actor_id, kind, topic_id, read_at) values ($1, $1, $2, $3, case when $4 then now() end)")
                .bind(id)
                .bind(kind)
                .bind(topic)
                .bind(read)
                .execute(&admin)
                .await
                .unwrap();
        }
    };
    notify("reply", false, topic).await;
    let digest_on = |digest: &str, muted: &[&str]| {
        Some(json!({"bio": "", "digest": digest, "mutedKinds": muted, "topicLanguages": []}))
    };
    let count = || mailbox.lock().unwrap().mails.len();

    // Off until the member asks for it.
    assert_eq!(digest::run(&site.state).await.unwrap(), 0);
    let (status, _) = site
        .api(
            &browser,
            Method::PUT,
            "/me/settings",
            digest_on("daily", &["vote"]),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // Turned on today: the first one goes tomorrow.
    assert_eq!(digest::run(&site.state).await.unwrap(), 0);
    let yesterday = || async {
        sqlx::query("update forum.member_preferences set last_digest_at = now() - interval '1 day' where member_id = $1")
            .bind(id)
            .execute(&site.admin)
            .await
            .unwrap();
    };
    yesterday().await;
    notify("reply", true, topic).await;
    notify("vote", false, topic).await;
    assert_eq!(digest::run(&site.state).await.unwrap(), 1);
    let mail = mailbox.lock().unwrap().mails[0].clone();
    assert_eq!(mail["accountId"], json!(account.id));
    assert_eq!(
        mail["items"],
        json!([{ "kind": "reply", "actor": handle, "title": "My server <b>", "url": format!("{ORIGIN}/topics/{topic}/my-server") }])
    );
    assert!(!mail.to_string().contains("@example.test"));
    // The same day again: nothing.
    assert_eq!(digest::run(&site.state).await.unwrap(), 0);
    assert_eq!(count(), 1);

    // Refused by the function: kept for the next day.
    yesterday().await;
    mailbox.lock().unwrap().answer = Some(StatusCode::BAD_GATEWAY);
    assert_eq!(digest::run(&site.state).await.unwrap(), 0);
    mailbox.lock().unwrap().answer = None;
    assert_eq!(digest::run(&site.state).await.unwrap(), 1);
    assert_eq!(count(), 3);

    // Two servers at the same time send one.
    yesterday().await;
    let (a, b) = tokio::join!(digest::run(&site.state), digest::run(&site.state));
    assert_eq!(a.unwrap() + b.unwrap(), 1);

    // A held topic or a suspended account is not announced.
    yesterday().await;
    sqlx::query("update forum.topics set state = 'held' where id = $1")
        .bind(topic)
        .execute(&site.admin)
        .await
        .unwrap();
    assert_eq!(digest::run(&site.state).await.unwrap(), 0);
    sqlx::query("update forum.topics set state = 'published' where id = $1")
        .bind(topic)
        .execute(&site.admin)
        .await
        .unwrap();
    site.sql(
        "update public.dashboard_users set status = 'suspended' where id = $1",
        account.id,
    )
    .await;
    assert_eq!(digest::run(&site.state).await.unwrap(), 0);

    // The link of the first e-mail: looking at it changes nothing, posting to it does, without a
    // session, a token of a page or an origin.
    let link = mail["unsubscribeUrl"].as_str().unwrap();
    let path = link.strip_prefix(ORIGIN).unwrap();
    let current = || async {
        sqlx::query_scalar::<_, String>(
            "select digest from forum.member_preferences where member_id = $1",
        )
        .bind(id)
        .fetch_one(&site.admin)
        .await
        .unwrap()
    };
    let page = site.request(Method::GET, path).send().await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert!(page.text().await.unwrap().contains("method=\"post\""));
    assert_eq!(current().await, "daily");
    let wrong = format!("/unsubscribe?token={}", "A".repeat(43));
    let response = site.request(Method::POST, &wrong).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // With somebody's cookie, the token still decides alone.
    let response = site
        .request(Method::POST, &wrong)
        .header("cookie", &browser.cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(current().await, "daily");
    let response = site
        .request(Method::POST, path)
        .header("content-type", "application/x-www-form-urlencoded")
        .body("List-Unsubscribe=One-Click")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(current().await, "off");
}
