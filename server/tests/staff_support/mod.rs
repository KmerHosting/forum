//! A server on the database of `FORUM_TEST_DB` (db/test/reset.sh), with requests made as a chosen
//! member. Each test file builds its own members and topics with names of its own.
#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use forum::app::{AppState, Shared};
use forum::config::Config;
use forum::context::{Context, Member, Role, Session};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

pub struct Lab {
    pub state: Shared,
    pub routes: Router,
    /// The owner of the tables: prepares data and reads what no visitor may.
    pub owner: PgPool,
}

/// None, with a message, when the tests have no database.
pub async fn lab() -> Option<Lab> {
    let Ok(name) = std::env::var("FORUM_TEST_DB") else {
        eprintln!("skipped: FORUM_TEST_DB is not set");
        return None;
    };
    assert!(name.starts_with("forum_"));
    let host = std::env::var("FORUM_TEST_PG").unwrap_or_else(|_| "127.0.0.1:55432".into());
    let config = Config::from_lookup(|key| match key {
        "DATABASE_URL" => Some(format!("postgres://forum_app:forum_app@{host}/{name}")),
        "DATABASE_MAX_CONNECTIONS" => Some("2".into()),
        "FORUM_IP_HASH_KEY" => Some("test".into()),
        "WEB_DIST" => Some("/nonexistent".into()),
        _ => None,
    })
    .unwrap();
    let state = AppState::new(config).unwrap();
    let owner = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&format!("postgres://supabase_admin:postgres@{host}/{name}"))
        .await
        .unwrap();
    let routes = Router::new()
        .merge(forum::moderation::routes())
        .merge(forum::search::routes())
        .with_state(Arc::clone(&state));
    Some(Lab {
        state,
        routes,
        owner,
    })
}

/// Who asks. `aal2`: signed in with the second step.
#[derive(Clone, Copy)]
pub struct As<'a> {
    pub member: Option<&'a str>,
    pub aal2: bool,
}

pub const VISITOR: As = As {
    member: None,
    aal2: false,
};

pub fn member(handle: &str) -> As<'_> {
    As {
        member: Some(handle),
        aal2: false,
    }
}

pub fn staff(handle: &str) -> As<'_> {
    As {
        member: Some(handle),
        aal2: true,
    }
}

impl Lab {
    pub async fn context(&self, who: As<'_>, path: &str) -> Context {
        let session = match who.member {
            None => None,
            Some(handle) => {
                let (id, role, trust_level, state): (i64, String, i16, String) = sqlx::query_as(
                    "select id, role, trust_level, state from forum.members where handle = $1",
                )
                .bind(handle)
                .fetch_one(&self.owner)
                .await
                .unwrap();
                Some(Session {
                    member: Some(Member {
                        id,
                        handle: handle.into(),
                        avatar_path: None,
                        role: Role::parse(&role),
                        trust_level,
                        suspended: state == "suspended",
                        email_verified: true,
                        rules_accepted: true,
                        unread: 0,
                    }),
                    csrf_token: "token".into(),
                    aal2: who.aal2,
                    token_hash: vec![1],
                })
            }
        };
        let (path, query) = match path.split_once('?') {
            Some((path, query)) => (path, Some(query.to_string())),
            None => (path, None),
        };
        Context {
            locale: "en",
            prefixed: false,
            path: path.into(),
            query,
            theme: "white",
            nonce: "n".into(),
            ip: None,
            ip_hash: Vec::new(),
            session,
        }
    }

    pub async fn send(
        &self,
        who: As<'_>,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, String) {
        let mut request = Request::builder().method(method).uri(path);
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let mut request = request
            .body(body.map_or(Body::empty(), |body| Body::from(body.to_string())))
            .unwrap();
        request
            .extensions_mut()
            .insert(self.context(who, path).await);
        let response = self.routes.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    pub async fn get(&self, who: As<'_>, path: &str) -> (StatusCode, Value) {
        let (status, body) = self.send(who, Method::GET, path, None).await;
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    pub async fn post(&self, who: As<'_>, path: &str, body: Value) -> (StatusCode, Value) {
        let (status, body) = self.send(who, Method::POST, path, Some(body)).await;
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    pub async fn sql(&self, sql: &'static str) {
        sqlx::raw_sql(sql).execute(&self.owner).await.unwrap();
    }

    pub async fn one<T>(&self, sql: &'static str) -> T
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
    {
        sqlx::query_scalar(sql)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }

    /// The category, the members (role, trust level) and their acceptance of the rules.
    pub async fn people(&self, category: &str, people: &[(&str, &str, i16)]) {
        sqlx::query("insert into forum.categories (slug, name, topic_kinds) values ($1, $1, '{question,discussion,tutorial}') on conflict do nothing")
            .bind(category).execute(&self.owner).await.unwrap();
        for (handle, role, trust) in people {
            sqlx::query("insert into forum.members (handle, account_id, role, created_at) values ($1, gen_random_uuid(), $2, now() - interval '90 days') on conflict do nothing")
                .bind(handle).bind(role).execute(&self.owner).await.unwrap();
            sqlx::query("update forum.members set trust_level = $2, role = $3, state = 'active', shadow_banned = false where handle = $1")
                .bind(handle).bind(trust).bind(role).execute(&self.owner).await.unwrap();
            sqlx::query("insert into forum.rules_acceptances (member_id, version) select id, 1 from forum.members where handle = $1 on conflict do nothing")
                .bind(handle).execute(&self.owner).await.unwrap();
        }
    }

    /// A topic with its text and replies, written as the owner. Returns its number.
    pub async fn topic(&self, topic: NewTopic<'_>) -> i64 {
        let mut tx = self.owner.begin().await.unwrap();
        let id: i64 = sqlx::query_scalar(
            "insert into forum.topics (category_id, author_id, kind, title, slug, language, state)
             select c.id, m.id, $3, $4, 'test', $5, $6 from forum.categories c, forum.members m where c.slug = $1 and m.handle = $2 returning id")
            .bind(topic.category).bind(topic.author).bind(topic.kind).bind(topic.title).bind(topic.language).bind(topic.state)
            .fetch_one(&mut *tx).await.unwrap();
        for (index, text) in std::iter::once(&topic.text)
            .chain(topic.replies)
            .enumerate()
        {
            let post: i64 = sqlx::query_scalar(
                "insert into forum.posts (topic_id, author_id, position, body_md, body_html, state)
                 select $1, m.id, $3, $4, '<p>' || $4 || '</p>', $5 from forum.members m where m.handle = $2 returning id")
                .bind(id).bind(topic.author).bind(index as i32 + 1).bind(*text)
                .bind(if index == 0 { topic.state } else { "published" })
                .fetch_one(&mut *tx).await.unwrap();
            if index == 0 {
                sqlx::query("update forum.topics set first_post_id = $2 where id = $1")
                    .bind(id)
                    .bind(post)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                if topic.state == "held" {
                    sqlx::query(
                        "insert into forum.review_queue (post_id, reasons) values ($1, '{first_posts}')",
                    )
                    .bind(post)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                }
            }
        }
        tx.commit().await.unwrap();
        id
    }

    pub async fn post_id(&self, topic: i64, position: i32) -> i64 {
        sqlx::query_scalar("select id from forum.posts where topic_id = $1 and position = $2")
            .bind(topic)
            .bind(position)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }
}

pub struct NewTopic<'a> {
    pub category: &'a str,
    pub author: &'a str,
    pub kind: &'a str,
    pub title: &'a str,
    pub language: &'a str,
    pub state: &'a str,
    pub text: &'a str,
    pub replies: &'a [&'a str],
}
