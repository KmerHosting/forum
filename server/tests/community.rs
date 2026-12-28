//! The community API over the real routes and a real database, with the visitor given to each
//! request instead of a cookie. Needs FORUM_TEST_DB (docs/CONTRACTS.md, section 9).

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use forum::app::{AppState, Shared};
use forum::community;
use forum::config::Config;
use forum::context::{Context, Member, Role, Session};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

/// A forum and a superuser's connection to write what a test starts from.
struct Forum {
    state: Shared,
    owner: PgPool,
}

async fn forum() -> Option<Forum> {
    let Ok(name) = std::env::var("FORUM_TEST_DB") else {
        eprintln!("skipped: FORUM_TEST_DB is not set");
        return None;
    };
    let host = std::env::var("FORUM_TEST_PG").unwrap_or_else(|_| "127.0.0.1:55432".into());
    let url = format!("postgres://forum_app:forum_app@{host}/{name}");
    let config = Config::from_lookup(|key| match key {
        "DATABASE_URL" => Some(url.clone()),
        "FORUM_ORIGIN" => Some("http://127.0.0.1:1".into()),
        "FORUM_INSECURE_LOCAL" => Some("1".into()),
        "DATABASE_MAX_CONNECTIONS" => Some("2".into()),
        _ => None,
    })
    .unwrap();
    let state = AppState::new(config).unwrap();
    community::spawn(&state);
    let owner = PgPool::connect(&format!("postgres://postgres:postgres@{host}/{name}"))
        .await
        .unwrap();
    Some(Forum { state, owner })
}

impl Forum {
    /// A new member with a session, the rules accepted and every badge, so that none comes between.
    async fn member(&self, role: Role) -> Context {
        let handle = format!("t{}", &uuid::Uuid::new_v4().simple().to_string()[..20]);
        let name = match role {
            Role::Member => "member",
            Role::Moderator => "moderator",
            Role::Admin => "admin",
        };
        let id: i64 = sqlx::query_scalar(
            "with m as (insert into forum.members (account_id, handle, role, avatar_path) values (gen_random_uuid(), $1, $2, 'k/96.webp') returning id), \
             r as (insert into forum.rules_acceptances (member_id, version) select id, 1 from m), \
             b as (insert into forum.member_badges (member_id, badge_slug) select m.id, b.slug from m, forum.badges b) select id from m",
        )
        .bind(&handle)
        .bind(name)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        let token = uuid::Uuid::new_v4().as_bytes().to_vec();
        sqlx::query(
            "insert into forum.sessions (token_hash, member_id, account_id, auth_session_id, aal, csrf_token, expires_at) \
             values ($1, $2, gen_random_uuid(), gen_random_uuid(), 'aal2', 'x', now() + interval '1 hour')",
        )
        .bind(&token)
        .bind(id)
        .execute(&self.owner)
        .await
        .unwrap();
        let mut context = visitor();
        context.session = Some(Session {
            member: Some(Member {
                id,
                handle,
                avatar_path: None,
                role,
                trust_level: 0,
                suspended: false,
                email_verified: true,
                rules_accepted: true,
                unread: 0,
            }),
            csrf_token: "x".into(),
            aal2: role != Role::Member,
            token_hash: token,
        });
        context
    }

    /// A published topic with a first post, and a reply of someone else: (topic, first post, reply).
    async fn topic(&self, author: &Context, kind: &str, replier: &Context) -> (i64, i64, i64) {
        let topic: i64 = sqlx::query_scalar(
            "insert into forum.topics (category_id, author_id, kind, title, slug, idea_status) \
             select id, $1, $2, 'A test topic', 'a-test-topic', case when $2 = 'idea' then 'open' end from forum.categories where slug = 'vps' returning id",
        )
        .bind(id(author))
        .bind(kind)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        let first = self.post(topic, author, 1).await;
        sqlx::query("update forum.topics set first_post_id = $2 where id = $1")
            .bind(topic)
            .bind(first)
            .execute(&self.owner)
            .await
            .unwrap();
        (topic, first, self.post(topic, replier, 2).await)
    }

    async fn post(&self, topic: i64, author: &Context, position: i32) -> i64 {
        sqlx::query_scalar(
            "insert into forum.posts (topic_id, author_id, position, body_md, body_html) values ($1, $2, $3, 'x', 'x') returning id",
        )
        .bind(topic)
        .bind(id(author))
        .bind(position)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }

    async fn notify(&self, member: &Context, count: i64) {
        sqlx::query(
            "insert into forum.notifications (member_id, kind) select $1, 'staff' from generate_series(1, $2)",
        )
        .bind(id(member))
        .bind(count)
        .execute(&self.owner)
        .await
        .unwrap();
        community::wake(&self.state, &[id(member)]);
    }

    fn router(&self, context: &Context) -> Router {
        community::routes()
            .with_state(self.state.clone())
            .layer(axum::Extension(context.clone()))
    }

    async fn call(
        &self,
        context: &Context,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let body = body.map_or(Body::empty(), |json| Body::from(json.to_string()));
        let mut context = context.clone();
        context.path = path.into();
        let response = self
            .router(&context)
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn refused(
        &self,
        context: &Context,
        method: &str,
        path: &str,
        body: Value,
        status: u16,
        code: &str,
    ) {
        let (got, answer) = self.call(context, method, path, Some(body)).await;
        assert_eq!(
            (got.as_u16(), answer["error"]["code"].as_str()),
            (status, Some(code)),
            "{method} {path}: {answer}"
        );
    }

    async fn stream(&self, context: &Context, last: Option<i64>) -> Tab {
        let mut request = Request::builder().uri("/api/events");
        if let Some(last) = last {
            request = request.header("last-event-id", last.to_string());
        }
        let response = self
            .router(context)
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        Tab {
            status: response.status(),
            headers: response.headers().clone(),
            body: response.into_body(),
            read: String::new(),
        }
    }
}

struct Tab {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Body,
    read: String,
}

impl Tab {
    /// The next `(id, data)`; None when nothing comes, or the stream ends.
    async fn next(&mut self) -> Option<(i64, Value)> {
        loop {
            while let Some((block, rest)) = self.read.split_once("\n\n") {
                let field = |name: &str| {
                    block
                        .lines()
                        .find_map(|line| line.strip_prefix(name))
                        .map(str::trim)
                };
                let found = (field("event:") == Some("notification")).then(|| {
                    (
                        field("id:").unwrap().parse().unwrap(),
                        serde_json::from_str(field("data:").unwrap()).unwrap(),
                    )
                });
                self.read = rest.to_string();
                if found.is_some() {
                    return found;
                }
            }
            let frame = tokio::time::timeout(Duration::from_millis(700), self.body.frame()).await;
            let data = frame.ok()??.unwrap().into_data().unwrap();
            self.read.push_str(std::str::from_utf8(&data).unwrap());
        }
    }

    /// The stream was closed by the server.
    async fn ended(&mut self) -> bool {
        let end = async {
            while let Some(frame) = self.body.frame().await {
                frame.unwrap();
            }
        };
        tokio::time::timeout(Duration::from_secs(2), end)
            .await
            .is_ok()
    }
}

fn visitor() -> Context {
    Context {
        locale: "en",
        prefixed: false,
        path: "/api/".into(),
        query: None,
        theme: "white",
        nonce: String::new(),
        ip: None,
        ip_hash: Vec::new(),
        session: None,
    }
}

fn id(context: &Context) -> i64 {
    context.member_id().unwrap()
}

#[tokio::test]
async fn visitors_are_asked_to_sign_in() {
    let Some(forum) = forum().await else { return };
    let nobody = visitor();
    for (method, path, body) in [
        ("PUT", "/api/posts/1/vote", json!({"value": 1})),
        ("PUT", "/api/posts/1/reactions/like", json!({"on": true})),
        ("PUT", "/api/topics/1/solution", json!({"position": 2})),
        ("PUT", "/api/topics/1/bookmark", json!({"on": true})),
        ("PUT", "/api/follows/category/vps", json!({"on": true})),
        (
            "PUT",
            "/api/topics/1/idea-status",
            json!({"status": "done"}),
        ),
        ("GET", "/api/notifications", json!(null)),
        ("POST", "/api/notifications/read", json!({})),
        ("GET", "/api/events", json!(null)),
    ] {
        forum
            .refused(&nobody, method, path, body, 401, "sign_in_required")
            .await;
    }
}

#[tokio::test]
async fn votes() {
    let Some(forum) = forum().await else { return };
    let author = forum.member(Role::Member).await;
    let reader = forum.member(Role::Member).await;
    let (_, first, _) = forum.topic(&author, "question", &reader).await;
    let path = format!("/api/posts/{first}/vote");
    let vote = |value: Value| Some(json!({ "value": value }));

    let answer = forum.call(&reader, "PUT", &path, vote(json!(1))).await;
    assert_eq!(answer, (StatusCode::OK, json!({"score": 1, "myVote": 1})));
    let answer = forum.call(&reader, "PUT", &path, vote(json!(0))).await;
    assert_eq!(answer, (StatusCode::OK, json!({"score": 0, "myVote": 0})));

    let one = json!({"value": 1});
    forum
        .refused(&author, "PUT", &path, one.clone(), 403, "own_content")
        .await;
    forum
        .refused(
            &reader,
            "PUT",
            &path,
            json!({"value": -1}),
            403,
            "trust_too_low",
        )
        .await;
    for wrong in [
        json!({"value": 2}),
        json!({"value": "1"}),
        json!({"value": 9e15}),
        json!({}),
        json!([]),
    ] {
        forum
            .refused(&reader, "PUT", &path, wrong, 400, "invalid")
            .await;
    }
    for wrong in ["999999999", "abc", "99999999999999999999999", "-1"] {
        let path = format!("/api/posts/{wrong}/vote");
        forum
            .refused(&reader, "PUT", &path, one.clone(), 404, "not_found")
            .await;
    }

    // What the session says, before the database is asked.
    let change = |edit: fn(&mut Member)| {
        let mut context = reader.clone();
        edit(context.session.as_mut().unwrap().member.as_mut().unwrap());
        context
    };
    for (context, code) in [
        (change(|m| m.suspended = true), "suspended"),
        (change(|m| m.email_verified = false), "email_not_verified"),
        (change(|m| m.rules_accepted = false), "rules_not_accepted"),
    ] {
        forum
            .refused(&context, "PUT", &path, one.clone(), 403, code)
            .await;
    }
    // And what the database says, when the session is a minute behind.
    sqlx::query(
        "insert into forum.sanctions (member_id, kind, reason) values ($1, 'suspension', 'Test')",
    )
    .bind(id(&reader))
    .execute(&forum.owner)
    .await
    .unwrap();
    forum
        .refused(&reader, "PUT", &path, one, 403, "suspended")
        .await;
}

#[tokio::test]
async fn reactions() {
    let Some(forum) = forum().await else { return };
    let author = forum.member(Role::Member).await;
    let (one, two) = (
        forum.member(Role::Member).await,
        forum.member(Role::Member).await,
    );
    let (_, first, _) = forum.topic(&author, "discussion", &one).await;
    let path = |kind: &str| format!("/api/posts/{first}/reactions/{kind}");
    let on = Some(json!({"on": true}));
    forum.call(&one, "PUT", &path("thanks"), on.clone()).await;
    forum.call(&one, "PUT", &path("like"), on.clone()).await;
    let answer = forum.call(&two, "PUT", &path("like"), on).await;
    assert_eq!(
        answer,
        (
            StatusCode::OK,
            json!({"reactions": [{"kind": "like", "count": 2, "mine": true}, {"kind": "thanks", "count": 1, "mine": false}]})
        )
    );
    let (_, answer) = forum
        .call(&two, "PUT", &path("like"), Some(json!({"on": false})))
        .await;
    assert_eq!(
        answer["reactions"][0],
        json!({"kind": "like", "count": 1, "mine": false})
    );
    forum
        .refused(
            &two,
            "PUT",
            &path("love"),
            json!({"on": true}),
            400,
            "invalid",
        )
        .await;
}

#[tokio::test]
async fn a_solution_and_its_notification() {
    let Some(forum) = forum().await else { return };
    let author = forum.member(Role::Member).await;
    let helper = forum.member(Role::Member).await;
    let (topic, _, _) = forum.topic(&author, "question", &helper).await;
    let path = format!("/api/topics/{topic}/solution");
    forum
        .refused(
            &helper,
            "PUT",
            &path,
            json!({"position": 2}),
            403,
            "not_allowed",
        )
        .await;
    forum
        .refused(&author, "PUT", &path, json!({}), 400, "invalid")
        .await;
    let (status, _) = forum
        .call(&author, "PUT", &path, Some(json!({"position": 2})))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    forum.notify(&helper, 1).await;
    let (_, list) = forum.call(&helper, "GET", "/api/notifications", None).await;
    assert_eq!(list["unread"], 2, "{list}");
    assert_eq!(list["items"][0]["kind"], "staff");
    let item = &list["items"][1];
    let mut keys: Vec<&String> = item.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "actor",
            "createdAt",
            "data",
            "id",
            "kind",
            "position",
            "read",
            "topic"
        ]
    );
    assert_eq!(item["kind"], "solution");
    assert_eq!(
        item["topic"],
        json!({"id": topic, "slug": "a-test-topic", "title": "A test topic"})
    );
    assert_eq!(item["position"], 2);
    assert_eq!(item["read"], false);
    let handle = &author.member().unwrap().handle;
    assert_eq!(
        item["actor"],
        json!({"handle": handle, "avatar": "/media/k/96.webp", "role": "member", "trustLevel": 0, "reputation": 0})
    );
    assert!(item["createdAt"].as_str().unwrap().contains('T'));

    // Page by page.
    let before = format!("/api/notifications?before={}", list["items"][0]["id"]);
    let (_, rest) = forum.call(&helper, "GET", &before, None).await;
    assert_eq!(rest["items"].as_array().unwrap().len(), 1);
    let (status, _) = forum
        .call(&helper, "GET", "/api/notifications?before=x", None)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Read: one, someone else's, all.
    let read = "/api/notifications/read";
    let ids = Some(json!({"ids": [item["id"]]}));
    let (_, answer) = forum.call(&author, "POST", read, ids.clone()).await;
    assert_eq!(answer["unread"], 0);
    let (_, answer) = forum.call(&helper, "POST", read, ids).await;
    assert_eq!(answer["unread"], 1);
    let too_many = json!({"ids": vec![1; 101]});
    forum
        .refused(&helper, "POST", read, too_many, 400, "invalid")
        .await;
    let (_, answer) = forum.call(&helper, "POST", read, None).await;
    assert_eq!(answer["unread"], 0);

    // The topic is removed: the line stays, without its title.
    sqlx::query("update forum.topics set state = 'deleted' where id = $1")
        .bind(topic)
        .execute(&forum.owner)
        .await
        .unwrap();
    let (_, list) = forum.call(&helper, "GET", "/api/notifications", None).await;
    assert_eq!(list["items"][1]["topic"], Value::Null);
    assert_eq!(list["items"][1]["position"], Value::Null);
}

#[tokio::test]
async fn follows_and_bookmarks() {
    let Some(forum) = forum().await else { return };
    let author = forum.member(Role::Member).await;
    let reader = forum.member(Role::Member).await;
    let (topic, _, _) = forum.topic(&author, "question", &reader).await;
    let handle = author.member().unwrap().handle.to_uppercase();
    let paths = [
        format!("/api/topics/{topic}/bookmark"),
        format!("/api/follows/topic/{topic}"),
        "/api/follows/category/vps".to_string(),
        format!("/api/follows/member/{handle}"),
    ];
    let count = async || -> i64 {
        sqlx::query_scalar("select (select count(*) from forum.follows where member_id = $1) + (select count(*) from forum.bookmarks where member_id = $1)")
            .bind(id(&reader)).fetch_one(&forum.owner).await.unwrap()
    };
    for path in &paths {
        let (status, _) = forum
            .call(&reader, "PUT", path, Some(json!({"on": true})))
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{path}");
    }
    assert_eq!(count().await, 4);
    for path in &paths {
        forum
            .call(&reader, "PUT", path, Some(json!({"on": false})))
            .await;
    }
    assert_eq!(count().await, 0);
    for wrong in [
        "/api/follows/tag/ssh",
        "/api/follows/member/nobody-here",
        "/api/follows/topic/abc",
    ] {
        forum
            .refused(&reader, "PUT", wrong, json!({"on": true}), 404, "not_found")
            .await;
    }
}

#[tokio::test]
async fn idea_status_is_for_the_staff() {
    let Some(forum) = forum().await else { return };
    let author = forum.member(Role::Member).await;
    let moderator = forum.member(Role::Moderator).await;
    let (topic, _, _) = forum.topic(&author, "idea", &moderator).await;
    let path = format!("/api/topics/{topic}/idea-status");
    let planned = json!({"status": "planned", "note": "Next month"});
    forum
        .refused(&author, "PUT", &path, planned.clone(), 403, "not_allowed")
        .await;
    let mut one_step = moderator.clone();
    one_step.session.as_mut().unwrap().aal2 = false;
    forum
        .refused(
            &one_step,
            "PUT",
            &path,
            planned.clone(),
            403,
            "mfa_required",
        )
        .await;
    let (status, _) = forum.call(&moderator, "PUT", &path, Some(planned)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = forum.call(&author, "GET", "/api/notifications", None).await;
    assert_eq!(list["items"][0]["kind"], "idea_status");
    assert_eq!(list["items"][0]["actor"], Value::Null);
    assert_eq!(
        list["items"][0]["data"],
        json!({"status": "planned", "note": "Next month"})
    );
}

#[tokio::test]
async fn a_notification_reaches_the_open_tabs_of_its_member() {
    let Some(forum) = forum().await else { return };
    let author = forum.member(Role::Member).await;
    let reader = forum.member(Role::Member).await;
    let (_, first, _) = forum.topic(&author, "question", &reader).await;
    // Written before the tab was opened: not sent again.
    forum.notify(&author, 1).await;
    let mut tab = forum.stream(&author, None).await;
    let mut second = forum.stream(&author, None).await;
    let mut other = forum.stream(&reader, None).await;
    assert_eq!(tab.status, StatusCode::OK);
    assert_eq!(tab.headers["content-type"], "text/event-stream");
    assert_eq!(tab.headers["x-accel-buffering"], "no");
    assert_eq!(tab.headers["cache-control"], "no-store");

    let path = format!("/api/posts/{first}/vote");
    forum
        .call(&reader, "PUT", &path, Some(json!({"value": 1})))
        .await;
    let (number, data) = tab.next().await.expect("an event");
    assert_eq!(data["unread"], 2);
    assert_eq!(data["item"]["id"], number);
    assert_eq!(data["item"]["kind"], "vote");
    assert_eq!(data["item"]["data"], json!({"count": 1}));
    assert_eq!(second.next().await.unwrap().0, number);
    assert!(other.next().await.is_none(), "nothing for the voter");
    assert!(tab.next().await.is_none(), "sent once");

    // The tab lost its connection, then says what it saw last.
    drop(tab);
    forum.notify(&author, 2).await;
    let mut again = forum.stream(&author, Some(number)).await;
    let (a, b) = (again.next().await.unwrap().0, again.next().await.unwrap().0);
    assert!(number < a && a < b);
    assert!(again.next().await.is_none());
}

#[tokio::test]
async fn at_most_five_tabs_and_closed_ones_make_room() {
    let Some(forum) = forum().await else { return };
    let member = forum.member(Role::Member).await;
    let mut tabs = Vec::new();
    for _ in 0..5 {
        tabs.push(forum.stream(&member, None).await);
    }
    assert!(tabs.iter().all(|tab| tab.status == StatusCode::OK));
    let sixth = forum.stream(&member, None).await;
    assert_eq!(sixth.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(forum.state.hub.open_tabs(id(&member)), 5);
    tabs.pop();
    assert_eq!(forum.state.hub.open_tabs(id(&member)), 4);
    assert_eq!(forum.stream(&member, None).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_tab_that_does_not_read_is_closed() {
    let Some(forum) = forum().await else { return };
    let member = forum.member(Role::Member).await;
    let _tab = forum.stream(&member, None).await;
    for _ in 0..6 {
        forum.notify(&member, 10).await;
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    assert_eq!(forum.state.hub.open_tabs(id(&member)), 0);
}

#[tokio::test]
async fn nothing_is_sent_after_the_session() {
    let Some(forum) = forum().await else { return };
    // Signed out here: at once.
    let member = forum.member(Role::Member).await;
    let mut tab = forum.stream(&member, None).await;
    community::close_session(&forum.state, &member.session.as_ref().unwrap().token_hash);
    assert!(tab.ended().await);

    // Ended in the database, by a ban or from the dashboard: before the next thing is sent.
    for end in [
        "delete from forum.sessions where member_id = $1",
        "update forum.sessions set expires_at = now() where member_id = $1",
        "insert into forum.sanctions (member_id, kind, reason) values ($1, 'ban', 'Test')",
    ] {
        let member = forum.member(Role::Member).await;
        let mut tab = forum.stream(&member, None).await;
        sqlx::query(end)
            .bind(id(&member))
            .execute(&forum.owner)
            .await
            .unwrap();
        forum.notify(&member, 1).await;
        assert!(tab.next().await.is_none(), "{end}");
        assert_eq!(forum.state.hub.open_tabs(id(&member)), 0, "{end}");
    }
}
