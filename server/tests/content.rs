//! The content over HTTP with a real database:
//! `db/test/reset.sh forum_x && FORUM_TEST_DB=forum_x cargo test --test content`.
//! Visitors go through the whole server; members through the routes of the content with the
//! context the sign-in would have built.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use forum::app::{self, AppState, Shared};
use forum::config::Config;
use forum::context::{Context, Member, Role, Session};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{Mutex, MutexGuard};
use tower::ServiceExt;

const ORIGIN: &str = "http://127.0.0.1:28792";
const FIREFOX: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";

/// One test at a time: the role of the server may open eight connections in all.
static TURN: Mutex<()> = Mutex::const_new(());
static NUMBER: AtomicU32 = AtomicU32::new(0);

struct World {
    state: Shared,
    /// The owner of the tables, to prepare and to look behind the rules.
    owner: PgPool,
    site: Router,
    content: Router,
    dist: tempfile::TempDir,
    _turn: MutexGuard<'static, ()>,
}

#[derive(Clone)]
struct Person {
    id: i64,
    handle: String,
    context: Context,
}

struct Answer {
    status: StatusCode,
    location: String,
    kind: String,
    text: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("not JSON: {}", self.text))
    }
    fn code(&self) -> String {
        self.json()["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
    /// The structured data of a page, each part checked to be JSON.
    fn json_ld(&self) -> Vec<Value> {
        self.text
            .split("<script type=\"application/ld+json\"")
            .skip(1)
            .map(|part| {
                let start = part.find('>').unwrap() + 1;
                serde_json::from_str(&part[start..part.find("</script>").unwrap()]).unwrap()
            })
            .collect()
    }
    fn json_ld_types(&self) -> Vec<String> {
        self.json_ld()
            .iter()
            .map(|data| data["@type"].as_str().unwrap().to_string())
            .collect()
    }
    fn canonical(&self) -> Option<&str> {
        let rest = self.text.split("<link rel=\"canonical\" href=\"").nth(1)?;
        rest.split('"').next()
    }
}

/// A word no other text has, so that nothing here depends on what the database already holds.
fn word() -> String {
    let letters = uuid::Uuid::new_v4().simple().to_string();
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    format!("w{}{number}", &letters[..12])
}

async fn world() -> Option<World> {
    let Ok(name) = std::env::var("FORUM_TEST_DB") else {
        eprintln!("skipped: FORUM_TEST_DB is not set");
        return None;
    };
    let turn = TURN.lock().await;
    let dist = tempfile::tempdir().unwrap();
    // The texts of the interface, as the web build writes them.
    let mut texts = serde_json::Map::new();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/messages/en");
    for file in std::fs::read_dir(folder).unwrap() {
        let file = std::fs::read(file.unwrap().path()).unwrap();
        texts.extend(serde_json::from_slice::<serde_json::Map<String, Value>>(&file).unwrap());
    }
    std::fs::create_dir(dist.path().join("_messages")).unwrap();
    std::fs::write(
        dist.path().join("_messages/en.json"),
        Value::Object(texts).to_string(),
    )
    .unwrap();
    let host = "127.0.0.1:55432";
    let settings = [
        (
            "DATABASE_URL",
            format!("postgres://forum_app:forum_app@{host}/{name}"),
        ),
        ("DATABASE_MAX_CONNECTIONS", "2".into()),
        ("FORUM_ORIGIN", ORIGIN.into()),
        ("FORUM_INSECURE_LOCAL", "1".into()),
        ("WEB_DIST", dist.path().to_str().unwrap().into()),
    ];
    let config = Config::from_lookup(|wanted| {
        let found = settings.iter().find(|(name, _)| *name == wanted)?;
        Some(found.1.clone())
    })
    .unwrap();
    let state = AppState::new(config).unwrap();
    let owner = PgPool::connect(&format!("postgres://postgres:postgres@{host}/{name}"))
        .await
        .unwrap();
    // Here the first posts of a member are published at once and nobody writes too fast: the tests
    // hold what they need held, and the limits have their own tests.
    let many = [1000; 5];
    let often = json!({ "minute": many, "hour": many, "day": many });
    let limits =
        json!({ "topic": often, "reply": often, "edit": often, "upload": often, "links": many });
    for (key, value) in [("first_posts_to_review", json!(0)), ("limits", limits)] {
        sqlx::query("insert into forum.settings (key, value) values ($1, $2) on conflict (key) do update set value = excluded.value")
            .bind(key)
            .bind(value)
            .execute(&owner)
            .await
            .unwrap();
    }
    Some(World {
        site: app::router(state.clone()),
        content: forum::content::routes().with_state(state.clone()),
        state,
        owner,
        dist,
        _turn: turn,
    })
}

impl World {
    async fn sql(&self, sql: &'static str, id: i64) {
        sqlx::query(sql)
            .bind(id)
            .execute(&self.owner)
            .await
            .unwrap();
    }

    async fn person(&self, role: &'static str, trust: i16) -> Person {
        let handle = format!("M{}", &word()[1..]);
        let id: i64 = sqlx::query_scalar(
            "insert into forum.members (account_id, handle, role, created_at) values (gen_random_uuid(), $1, $2, now() - interval '200 days') returning id",
        )
        .bind(&handle)
        .bind(role)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        self.sql(
            "insert into forum.rules_acceptances (member_id, version) values ($1, 1000)",
            id,
        )
        .await;
        let person = Person {
            id,
            context: Context {
                locale: "en",
                prefixed: false,
                path: String::new(),
                query: None,
                theme: "white",
                nonce: "test-nonce".into(),
                ip: None,
                ip_hash: handle.as_bytes().to_vec(),
                session: Some(Session {
                    member: Some(Member {
                        id,
                        handle: handle.clone(),
                        avatar_path: None,
                        role: Role::parse(role),
                        trust_level: trust,
                        suspended: false,
                        email_verified: true,
                        rules_accepted: true,
                        unread: 0,
                    }),
                    csrf_token: "secret-csrf-token".into(),
                    aal2: role != "member",
                    token_hash: Vec::new(),
                }),
            },
            handle,
        };
        self.trust(&person, trust).await;
        person
    }

    /// The level is counted again at each post; the tests put it back.
    async fn trust(&self, person: &Person, level: i16) {
        sqlx::query("update forum.members set trust_level = $2 where id = $1")
            .bind(person.id)
            .bind(level)
            .execute(&self.owner)
            .await
            .unwrap();
    }

    async fn request(&self, who: Option<&Person>, mut request: Request<Body>) -> Answer {
        let response = match who {
            None => self.site.clone().oneshot(request).await.unwrap(),
            Some(person) => {
                let mut context = person.context.clone();
                context.path = request.uri().path().to_string();
                context.query = request.uri().query().map(str::to_string);
                request.extensions_mut().insert(context);
                self.content.clone().oneshot(request).await.unwrap()
            }
        };
        let header = |name: &str| {
            let value = response.headers().get(name);
            value
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        let (status, location, kind) = (
            response.status(),
            header("location"),
            header("content-type"),
        );
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        Answer {
            status,
            location,
            kind,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    async fn get(&self, who: Option<&Person>, path: &str) -> Answer {
        let request = Request::get(path)
            .header("user-agent", FIREFOX)
            .body(Body::empty())
            .unwrap();
        self.request(who, request).await
    }

    async fn send(&self, who: Option<&Person>, method: &str, path: &str, body: Value) -> Answer {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        self.request(who, request).await
    }

    /// Publishes a topic and gives its number and its page.
    async fn topic(&self, who: &Person, change: Value) -> (i64, String) {
        let word = word();
        let mut body = json!({
            "category": "vps", "kind": "question", "title": format!("Question {word}"),
            "language": "en", "body": format!("Text of {word}, long enough to be a real question."),
        });
        body.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        let answer = self.send(Some(who), "POST", "/api/topics", body).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text);
        let answer = answer.json();
        assert_eq!(answer["state"], "published");
        (
            answer["id"].as_i64().unwrap(),
            answer["url"].as_str().unwrap().to_string(),
        )
    }

    async fn reply(&self, who: &Person, topic: i64, body: &str) -> (i64, i64) {
        let path = format!("/api/topics/{topic}/posts");
        let answer = self
            .send(Some(who), "POST", &path, json!({ "body": body }))
            .await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text);
        let answer = answer.json();
        (
            answer["id"].as_i64().unwrap(),
            answer["position"].as_i64().unwrap(),
        )
    }

    async fn first_post(&self, topic: i64) -> i64 {
        sqlx::query_scalar("select first_post_id from forum.topics where id = $1")
            .bind(topic)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }

    async fn state_of(&self, post: i64) -> String {
        sqlx::query_scalar("select state from forum.posts where id = $1")
            .bind(post)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }

    /// Someone outside: pages of a visitor are kept a few seconds.
    fn forget_pages(&self) {
        self.state.content.pages.clear();
    }
}

// Pages ----------------------------------------------------------------------------------------

#[tokio::test]
async fn every_public_page() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let tag = word();
    let (id, url) = w.topic(&author, json!({ "tags": [tag] })).await;
    for (path, canonical) in [
        ("/".to_string(), Some("/".to_string())),
        ("/?sort=new&language=en".into(), Some("/".into())),
        ("/c/vps".into(), Some("/c/vps".into())),
        ("/c/developers".into(), Some("/c/developers".into())),
        ("/c/api".into(), Some("/c/api".into())),
        ("/tags".into(), Some("/tags".into())),
        (format!("/tags/{tag}"), Some(format!("/tags/{tag}"))),
        ("/ideas".into(), Some("/ideas".into())),
        ("/rules".into(), Some("/rules".into())),
        (url.clone(), Some(url.clone())),
        (format!("/u/{}", author.handle), None),
        ("/search".into(), None),
        ("/search?q=vps".into(), None),
    ] {
        let page = w.get(None, &path).await;
        assert_eq!(page.status, StatusCode::OK, "{path}");
        assert!(page.kind.starts_with("text/html"), "{path}");
        assert_eq!(page.text.matches("<h1").count(), 1, "{path}");
        assert_eq!(page.text.matches("<title>").count(), 1, "{path}");
        // Every text of the page exists.
        assert!(
            !page.text.contains("content.") && !page.text.contains("<title> |"),
            "{path}"
        );
        let description = page
            .text
            .split("<meta name=\"description\" content=\"")
            .nth(1)
            .unwrap();
        assert!(!description.starts_with('"'), "{path}");
        assert_eq!(
            page.canonical().map(str::to_string),
            canonical.clone().map(|c| format!("{ORIGIN}{c}")),
            "{path}"
        );
        let robots = if canonical.is_some() {
            "content=\"index, follow"
        } else {
            "content=\"noindex"
        };
        assert!(page.text.contains(robots), "{path}");
        page.json_ld();
    }
    // The same page in French: the lists have one address per language, a topic has one in all.
    let french = w.get(None, "/fr/c/vps").await;
    assert_eq!(
        french.canonical(),
        Some(format!("{ORIGIN}/fr/c/vps").as_str())
    );
    assert!(
        french
            .text
            .contains(&format!("hreflang=\"x-default\" href=\"{ORIGIN}/c/vps\""))
    );
    let french = w.get(None, &format!("/fr{url}")).await;
    assert_eq!(french.canonical(), Some(format!("{ORIGIN}{url}").as_str()));
    assert!(!french.text.contains("hreflang"));
    // The profile is worth finding once its member has a level.
    w.trust(&author, 1).await;
    w.forget_pages();
    let page = w.get(None, &format!("/u/{}", author.handle)).await;
    assert!(page.canonical().is_some());
    assert_eq!(page.json_ld_types(), ["ProfilePage", "BreadcrumbList"]);
    let replies = w
        .get(None, &format!("/u/{}?tab=replies", author.handle))
        .await;
    assert_eq!(replies.status, StatusCode::OK);
    // Nothing there.
    for path in [
        "/c/nothing",
        "/tags/nothing-here",
        "/tags/BAD",
        "/u/nobody-here",
        "/u/x",
        "/topics/999999999",
        "/topics/abc",
        "/topics/0",
        "/topics/-1",
        "/topics/99999999999999999999",
        "/?page=99",
        "/c/vps?page=99",
        "/og/999999999.png",
        "/og/x.png",
        "/sitemaps/999.xml",
        "/sitemaps/x.xml",
        "/c/nothing/feed.xml",
    ] {
        assert_eq!(
            w.get(None, path).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    assert_eq!(
        w.get(None, &format!("{url}?page=2")).await.status,
        StatusCode::NOT_FOUND
    );
    assert!(id > 0);
}

#[tokio::test]
async fn addresses_that_moved() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let (id, url) = w.topic(&author, json!({})).await;
    let lower = author.handle.to_lowercase();
    for (from, to) in [
        (format!("/topics/{id}"), url.clone()),
        (format!("/topics/{id}/another-name"), url.clone()),
        (format!("/fr/topics/{id}"), format!("/fr{url}")),
        (format!("/u/{lower}"), format!("/u/{}", author.handle)),
        ("/?category=annonces".into(), "/c/announcements".into()),
        ("/?category=hebergement".into(), "/c/shared-hosting".into()),
        ("/?category=entraide".into(), "/c/off-topic".into()),
        ("/?category=".into(), "/".into()),
        (
            "/?category=//evil.example".into(),
            "/c/%2F%2Fevil.example".into(),
        ),
        ("/?q=mon+vps%26a".into(), "/search?q=mon+vps%26a".into()),
        ("/topics/new".into(), "/new".into()),
        ("/login".into(), "/auth/start?return_to=%2F".into()),
        ("/register".into(), "/auth/start?return_to=%2F".into()),
        ("/moderation".into(), "/staff".into()),
        ("/c/ideas".into(), "/ideas".into()),
    ] {
        let answer = w.get(None, &from).await;
        assert_eq!(
            (answer.status, answer.location),
            (StatusCode::MOVED_PERMANENTLY, to),
            "{from}"
        );
    }
    // Pages of a member ask a visitor to sign in, then bring them back.
    for path in [
        "/new",
        "/welcome",
        "/bookmarks",
        "/notifications",
        "/settings",
    ] {
        let answer = w.get(None, path).await;
        assert_eq!(answer.status, StatusCode::FOUND, "{path}");
        assert_eq!(
            answer.location,
            format!("/auth/start?return_to=%2F{}", &path[1..])
        );
        if path != "/welcome" {
            let page = w.get(Some(&author), path).await;
            assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.text);
            assert_eq!(page.text.matches("<h1").count(), 1, "{path}");
            assert!(
                page.text.contains("content=\"noindex") && page.text.contains("<kh-island"),
                "{path}"
            );
        }
    }
    let done = w.get(Some(&author), "/welcome?return_to=%2Ftags").await;
    assert_eq!(done.location, "/tags");
    for elsewhere in [
        "%2F%2Fevil.example",
        "https%3A%2F%2Fevil.example",
        "%2F%5Cevil.example",
    ] {
        let done = w
            .get(Some(&author), &format!("/welcome?return_to={elsewhere}"))
            .await;
        assert_eq!(done.location, "/", "{elsewhere}");
    }
    let mut unnamed = author.clone();
    unnamed.context.session.as_mut().unwrap().member = None;
    let answer = w.get(Some(&unnamed), "/new").await;
    assert_eq!(answer.location, "/welcome?return_to=%2Fnew");
    assert_eq!(
        w.get(Some(&unnamed), "/welcome").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn structured_data_by_kind() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let main = |page: &Answer| {
        let kinds = page.json_ld_types();
        assert_eq!(kinds.len(), 2, "{kinds:?}");
        assert_eq!(kinds[1], "BreadcrumbList");
        page.json_ld()[0].clone()
    };
    let (id, url) = w
        .topic(
            &member,
            json!({ "body": "How </script><b>do</b> \"I\" do it? Please tell me more." }),
        )
        .await;
    let posting = main(&w.get(None, &url).await);
    assert_eq!(posting["@type"], "DiscussionForumPosting");
    assert_eq!(posting["url"], format!("{ORIGIN}{url}"));
    assert_eq!(posting["author"]["name"], member.handle.as_str());
    assert_eq!(
        posting["text"],
        "How </script><b>do</b> \"I\" do it? Please tell me more."
    );
    // An answer makes it a page of questions and answers; an accepted one is marked.
    w.reply(
        &staff,
        id,
        &format!("Restart it, then wait a minute {}", word()),
    )
    .await;
    let (solution, position) = w
        .reply(
            &staff,
            id,
            &format!("Or reinstall the system from the dashboard {}", word()),
        )
        .await;
    let page = main(&w.get(None, &url).await);
    assert_eq!(page["@type"], "QAPage");
    assert_eq!(page["mainEntity"]["answerCount"], 2);
    assert_eq!(
        page["mainEntity"]["suggestedAnswer"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(page["mainEntity"].get("acceptedAnswer").is_none());
    sqlx::query("update forum.topics set solution_post_id = $2 where id = $1")
        .bind(id)
        .bind(solution)
        .execute(&w.owner)
        .await
        .unwrap();
    w.forget_pages();
    let page = main(&w.get(None, &url).await);
    assert_eq!(
        page["mainEntity"]["acceptedAnswer"]["url"],
        format!("{ORIGIN}{url}#post-{position}")
    );
    assert_eq!(
        page["mainEntity"]["suggestedAnswer"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for (who, category, kind, expected) in [
        (&member, "vps", "discussion", "DiscussionForumPosting"),
        (&member, "ideas", "idea", "DiscussionForumPosting"),
        (&member, "tutorials", "tutorial", "DiscussionForumPosting"),
        (&staff, "tutorials", "tutorial", "Article"),
        (&staff, "announcements", "announcement", "Article"),
    ] {
        let (_, url) = w
            .topic(who, json!({ "category": category, "kind": kind }))
            .await;
        assert_eq!(main(&w.get(None, &url).await)["@type"], expected, "{kind}");
    }
}

#[tokio::test]
async fn long_topics_have_pages() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let (id, url) = w.topic(&author, json!({ "kind": "discussion" })).await;
    sqlx::query("insert into forum.posts (topic_id, author_id, position, body_md, body_html) select $1, $2, n, 'Reply ' || n, '<p>Reply number ' || n || '</p>' from generate_series(2, 65) n")
        .bind(id).bind(author.id).execute(&w.owner).await.unwrap();
    w.forget_pages();
    let first = w.get(None, &url).await;
    assert!(first.text.contains("Reply number 30") && !first.text.contains("Reply number 31<"));
    let third = w.get(None, &format!("{url}?page=3")).await;
    assert_eq!(third.status, StatusCode::OK);
    assert!(third.text.contains("id=\"post-65\"") && !third.text.contains("id=\"post-60\""));
    assert_eq!(
        third.canonical(),
        Some(format!("{ORIGIN}{url}?page=3").as_str())
    );
    assert!(third.text.contains(", page 3"));
    assert_eq!(third.json_ld_types(), ["BreadcrumbList"]);
    // A position leads to its page, also after others were removed.
    for (position, page) in [
        (1, ""),
        (30, ""),
        (31, "?page=2"),
        (65, "?page=3"),
        (900, "?page=3"),
    ] {
        let answer = w.get(None, &format!("/topics/{id}?post={position}")).await;
        assert_eq!(answer.status, StatusCode::FOUND);
        assert_eq!(answer.location, format!("{url}{page}#post-{position}"));
    }
    sqlx::query(
        "update forum.posts set state = 'deleted' where topic_id = $1 and position between 2 and 6",
    )
    .bind(id)
    .execute(&w.owner)
    .await
    .unwrap();
    assert_eq!(
        w.get(None, &format!("{url}?post=31")).await.location,
        format!("{url}#post-31")
    );
    let api = w
        .get(None, &format!("/api/topics/{id}?page=2"))
        .await
        .json();
    assert_eq!(api["page"], json!({ "page": 2, "pages": 2, "total": 60 }));
    assert_eq!(api["posts"].as_array().unwrap().len(), 30);
}

#[tokio::test]
async fn lists_filter_and_sort() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let tag = word();
    let (french, _) = w
        .topic(&author, json!({ "language": "fr", "tags": [tag] }))
        .await;
    let (solved, _) = w.topic(&author, json!({ "tags": [tag] })).await;
    let (idea, _) = w
        .topic(
            &author,
            json!({ "category": "ideas", "kind": "idea", "tags": [tag] }),
        )
        .await;
    let (child, _) = w
        .topic(&author, json!({ "category": "api", "tags": [tag] }))
        .await;
    let (answer, _) = w
        .reply(&author, solved, &format!("The answer is {}", word()))
        .await;
    sqlx::query("update forum.topics set solution_post_id = $2 where id = $1")
        .bind(solved)
        .bind(answer)
        .execute(&w.owner)
        .await
        .unwrap();
    w.sql(
        "update forum.topics set idea_status = 'planned' where id = $1",
        idea,
    )
    .await;
    w.sql("update forum.topics set score = 9 where id = $1", child)
        .await;
    let list = async |query: String| -> Vec<i64> {
        let answer = w.get(None, &format!("/api/topics?tag={tag}{query}")).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        let topics = answer.json()["topics"].as_array().unwrap().clone();
        topics
            .iter()
            .map(|topic| topic["id"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(list("".into()).await, [solved, child, idea, french]);
    assert_eq!(
        list("&sort=new".into()).await,
        [child, idea, solved, french]
    );
    assert_eq!(list("&sort=top".into()).await[0], child);
    assert_eq!(list("&sort=unanswered".into()).await, [child, french]);
    assert_eq!(list("&language=fr".into()).await, [french]);
    assert_eq!(list("&status=solved".into()).await, [solved]);
    assert_eq!(list("&status=unsolved".into()).await, [child, french]);
    assert_eq!(list("&status=planned".into()).await, [idea]);
    assert_eq!(list("&kind=idea".into()).await, [idea]);
    // A category shows the topics of those under it.
    assert_eq!(list("&category=developers".into()).await, [child]);
    assert_eq!(list("&category=vps".into()).await, [solved, french]);
    assert_eq!(list("&page=2".into()).await, Vec::<i64>::new());
    assert_eq!(
        w.get(None, "/api/topics?category=nothing").await.status,
        StatusCode::NOT_FOUND
    );
    // Pinned topics come first in the list by activity.
    w.sql(
        "update forum.topics set is_pinned = true where id = $1",
        french,
    )
    .await;
    assert_eq!(list("".into()).await[0], french);
    // The languages a member chose, unless they ask for one.
    sqlx::query(
        "insert into forum.member_preferences (member_id, topic_languages) values ($1, '{fr}')",
    )
    .bind(author.id)
    .execute(&w.owner)
    .await
    .unwrap();
    let own = w
        .get(Some(&author), &format!("/api/topics?tag={tag}"))
        .await
        .json();
    assert_eq!(own["page"]["total"], 1);
    let own = w
        .get(Some(&author), &format!("/api/topics?tag={tag}&language=en"))
        .await
        .json();
    assert_eq!(own["page"]["total"], 3);
    // Bookmarks are one's own.
    sqlx::query("insert into forum.bookmarks (member_id, topic_id) values ($1, $2)")
        .bind(author.id)
        .bind(solved)
        .execute(&w.owner)
        .await
        .unwrap();
    let own = w
        .get(Some(&author), "/api/topics?bookmarked=1")
        .await
        .json();
    assert_eq!(own["topics"][0]["id"], solved);
    assert_eq!(
        w.get(None, "/api/topics?bookmarked=1").await.status,
        StatusCode::UNAUTHORIZED
    );
    // What a row says.
    let row = &w
        .get(None, &format!("/api/topics?tag={tag}&status=solved"))
        .await
        .json()["topics"][0];
    assert_eq!(row["solved"], true);
    assert_eq!(row["replyCount"], 1);
    assert_eq!(row["lastAuthor"]["handle"], author.handle.as_str());
    assert_eq!(
        row["category"],
        json!({ "slug": "vps", "name": "VPS Hosting", "icon": "VirtualMachine" })
    );
    assert!(row["excerpt"].as_str().unwrap().starts_with("Text of"));
}

// Hidden content ---------------------------------------------------------------------------------

/// A held, a removed and a shadow banned topic, with a word to look for everywhere.
#[tokio::test]
async fn hidden_content_is_nowhere() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let other = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let shadow = w.person("member", 1).await;
    let (public, public_url) = w.topic(&author, json!({})).await;
    let mut hidden = Vec::new();
    for (who, change) in [
        (
            &author,
            "update forum.topics set state = 'held' where id = $1",
        ),
        (
            &author,
            "update forum.topics set state = 'deleted' where id = $1",
        ),
        (&shadow, "select $1"),
    ] {
        let secret = word();
        let tag = word();
        let (id, url) = w.topic(who, json!({ "title": format!("Topic {secret}"), "body": format!("Hidden text {secret} and a few more words"), "tags": [tag] })).await;
        w.sql(change, id).await;
        if change.contains("state") {
            sqlx::query("update forum.posts p set state = t.state from forum.topics t where t.id = p.topic_id and t.id = $1").bind(id).execute(&w.owner).await.unwrap();
        }
        hidden.push((id, url, secret, tag, who));
    }
    let reply_secret = word();
    let (reply, _) = w
        .reply(
            &other,
            public,
            &format!("Hidden reply {reply_secret} with more words"),
        )
        .await;
    w.sql("update forum.posts set state = 'held' where id = $1", reply)
        .await;
    let shadow_secret = word();
    let (shadow_reply, _) = w
        .reply(
            &shadow,
            public,
            &format!("Shadow reply {shadow_secret} with more words"),
        )
        .await;
    sqlx::query(
        "insert into forum.sanctions (member_id, kind, reason) values ($1, 'shadow_ban', 'test')",
    )
    .bind(shadow.id)
    .execute(&w.owner)
    .await
    .unwrap();
    w.forget_pages();

    let author_page = format!("/u/{}", author.handle);
    let shadow_page = format!("/u/{}", shadow.handle);
    let mut places: Vec<String> = [
        "/",
        "/?sort=new",
        "/c/vps",
        "/tags",
        "/feed.xml",
        "/c/vps/feed.xml",
        "/llms.txt",
        "/sitemaps/0.xml",
        "/sitemaps/1.xml",
        "/api/topics?sort=new",
        "/api/topics?category=vps",
        "/api/tags",
    ]
    .map(String::from)
    .to_vec();
    places.extend([
        public_url.clone(),
        author_page.clone(),
        format!("{author_page}?tab=replies"),
        shadow_page.clone(),
        format!("{shadow_page}?tab=replies"),
        format!("/api/topics/{public}"),
    ]);
    for who in [None, Some(&other)] {
        for place in &places {
            let answer = w.get(who, place).await;
            assert_eq!(answer.status, StatusCode::OK, "{place}");
            for (id, _, secret, tag, _) in &hidden {
                assert!(
                    !answer.text.contains(secret.as_str()),
                    "{place} shows {secret}"
                );
                assert!(
                    !answer.text.contains(tag.as_str()),
                    "{place} shows the tag {tag}"
                );
                assert!(
                    !answer.text.contains(&format!("/topics/{id}/")),
                    "{place} links {id}"
                );
            }
            assert!(!answer.text.contains(&shadow_secret), "{place}");
            if who.is_none() || !place.contains(&public.to_string()) {
                assert!(!answer.text.contains(&reply_secret), "{place}");
            }
        }
        for (index, (id, _, secret, tag, _)) in hidden.iter().enumerate() {
            let expected = if index == 1 {
                StatusCode::GONE
            } else {
                StatusCode::NOT_FOUND
            };
            for place in [
                format!("/topics/{id}/any-name"),
                format!("/topics/{id}"),
                format!("/api/topics/{id}"),
            ] {
                let answer = w.get(who, &place).await;
                assert_eq!(answer.status, expected, "{place}");
                assert!(
                    !answer.text.contains(secret.as_str()) && answer.location.is_empty(),
                    "{place}"
                );
                assert!(answer.canonical().is_none());
            }
            assert_eq!(
                w.get(who, &format!("/og/{id}.png")).await.status,
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                w.get(who, &format!("/tags/{tag}")).await.status,
                StatusCode::NOT_FOUND
            );
        }
    }
    // Nor does another member get the text or the history, or answer there.
    let held = w.first_post(hidden[0].0).await;
    for post in [held, shadow_reply] {
        for part in ["source", "history"] {
            let answer = w
                .get(Some(&other), &format!("/api/posts/{post}/{part}"))
                .await;
            assert_eq!(answer.status, StatusCode::NOT_FOUND, "{part}");
        }
        assert_eq!(
            w.send(
                Some(&other),
                "PATCH",
                &format!("/api/posts/{post}"),
                json!({ "body": "Mine now, with enough words" })
            )
            .await
            .status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            w.send(
                Some(&other),
                "DELETE",
                &format!("/api/posts/{post}"),
                json!({})
            )
            .await
            .status,
            StatusCode::NOT_FOUND
        );
    }
    let answer = w
        .send(
            Some(&other),
            "POST",
            &format!("/api/topics/{}/posts", hidden[0].0),
            json!({ "body": "Hello there" }),
        )
        .await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    // The author sees what waits, a shadow banned member sees no difference, the staff see all.
    let own = w.get(Some(&author), &hidden[0].1).await;
    assert_eq!(own.status, StatusCode::OK);
    assert!(
        own.text.contains(&hidden[0].2)
            && own.canonical().is_none()
            && own.text.contains("content=\"noindex")
    );
    assert!(
        w.get(Some(&author), &author_page)
            .await
            .text
            .contains(&hidden[0].2)
    );
    assert_eq!(
        w.get(Some(&shadow), &hidden[2].1).await.status,
        StatusCode::OK
    );
    assert!(
        w.get(Some(&shadow), &public_url)
            .await
            .text
            .contains(&shadow_secret)
    );
    for (_, url, secret, _, _) in &hidden {
        let page = w.get(Some(&staff), url).await;
        assert_eq!(page.status, StatusCode::OK);
        assert!(page.text.contains(secret.as_str()));
    }
    // The feeds and the images stay those of everyone, also for the staff.
    let feed = w.get(Some(&staff), "/feed.xml").await;
    assert!(feed.text.contains(&format!("/topics/{public}/")));
    for (id, _, secret, _, _) in &hidden {
        assert!(!feed.text.contains(secret.as_str()));
        assert_eq!(
            w.get(Some(&staff), &format!("/og/{id}.png")).await.status,
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn merged_topics_lead_to_the_other() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let staff = w.person("admin", 4).await;
    let (first, _) = w.topic(&author, json!({})).await;
    let (second, _) = w.topic(&author, json!({})).await;
    let (third, target) = w.topic(&author, json!({})).await;
    for (from, into) in [(first, second), (second, third)] {
        sqlx::query("update forum.topics set state = 'merged', merged_into = $2 where id = $1")
            .bind(from)
            .bind(into)
            .execute(&w.owner)
            .await
            .unwrap();
    }
    for who in [None, Some(&author), Some(&staff)] {
        let answer = w.get(who, &format!("/topics/{first}/old-name")).await;
        assert_eq!(
            (answer.status, answer.location.as_str()),
            (StatusCode::MOVED_PERMANENTLY, target.as_str())
        );
        let api = w.get(who, &format!("/api/topics/{first}")).await;
        assert_eq!(
            (api.status, api.json()["error"]["topic"].clone()),
            (StatusCode::NOT_FOUND, json!(third))
        );
    }
    let map = w.get(None, "/sitemaps/1.xml").await.text;
    assert!(map.contains(&target) && !map.contains(&format!("/topics/{first}/")));
    // Merged into something that is not public any more: no address, no hint.
    w.sql(
        "update forum.topics set state = 'held' where id = $1",
        third,
    )
    .await;
    assert_eq!(
        w.get(None, &format!("/topics/{first}")).await.status,
        StatusCode::NOT_FOUND
    );
    w.sql(
        "update forum.topics set state = 'deleted' where id = $1",
        third,
    )
    .await;
    assert_eq!(
        w.get(None, &format!("/topics/{first}")).await.status,
        StatusCode::GONE
    );
}

// Writing ----------------------------------------------------------------------------------------

#[tokio::test]
async fn starting_a_topic() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let good = json!({ "category": "vps", "kind": "question", "title": "How do I point a domain?", "language": "en", "body": "It does not work yet" });
    let with = |change: Value| {
        let mut body = good.clone();
        body.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        body
    };
    let refused = async |who: Option<&Person>, change: Value| {
        let answer = w.send(who, "POST", "/api/topics", with(change)).await;
        (answer.status.as_u16(), answer.code())
    };
    let is = |status: u16, code: &str| (status, code.to_string());
    assert_eq!(refused(None, json!({})).await, is(401, "sign_in_required"));
    let me = Some(&member);
    assert_eq!(
        refused(me, json!({ "title": "Hey" })).await,
        is(400, "title_length")
    );
    assert_eq!(
        refused(me, json!({ "title": "x".repeat(161) })).await,
        is(400, "title_length")
    );
    assert_eq!(
        refused(me, json!({ "body": " \n " })).await,
        is(400, "text_missing")
    );
    assert_eq!(
        refused(me, json!({ "body": "x".repeat(40_001) })).await,
        is(400, "text_too_long")
    );
    assert_eq!(
        refused(me, json!({ "language": "xx" })).await,
        is(400, "invalid")
    );
    assert_eq!(
        refused(me, json!({ "kind": "poll" })).await,
        is(400, "invalid")
    );
    assert_eq!(
        refused(me, json!({ "tags": ["a", "b", "c", "d", "e", "f"] })).await,
        is(400, "too_many_tags")
    );
    assert_eq!(
        refused(me, json!({ "tags": ["<b>"] })).await,
        is(400, "tag_invalid")
    );
    assert_eq!(
        refused(me, json!({ "category": "nothing" })).await,
        is(404, "not_found")
    );
    assert_eq!(
        refused(me, json!({ "kind": "idea" })).await,
        is(403, "kind_not_allowed")
    );
    assert_eq!(
        refused(
            me,
            json!({ "category": "announcements", "kind": "announcement" })
        )
        .await,
        is(403, "category_closed")
    );
    // Only the staff announce, also where members write.
    sqlx::query("insert into forum.categories (slug, name, topic_kinds) values ('test-mixed', 'Mixed', '{announcement,discussion}') on conflict do nothing").execute(&w.owner).await.unwrap();
    assert_eq!(
        refused(
            me,
            json!({ "category": "test-mixed", "kind": "announcement" })
        )
        .await,
        is(403, "kind_not_allowed")
    );
    let mut without_second_step = staff.clone();
    without_second_step.context.session.as_mut().unwrap().aal2 = false;
    assert_eq!(
        refused(
            Some(&without_second_step),
            json!({ "category": "announcements", "kind": "announcement" })
        )
        .await,
        is(403, "category_closed")
    );
    sqlx::query("insert into forum.categories (slug, name, is_archived) values ('test-closed', 'Closed', true) on conflict do nothing").execute(&w.owner).await.unwrap();
    assert_eq!(
        refused(me, json!({ "category": "test-closed" })).await,
        is(403, "category_closed")
    );
    assert_eq!(w.get(None, "/c/test-closed").await.status, StatusCode::OK);
    assert!(
        !w.get(None, "/api/categories")
            .await
            .text
            .contains("test-closed")
    );
    // The rights are checked by the database too, whatever the server believes.
    w.sql(
        "update forum.members set state = 'suspended' where id = $1",
        member.id,
    )
    .await;
    assert_eq!(refused(me, json!({})).await, is(403, "suspended"));
    w.sql(
        "update forum.members set state = 'active' where id = $1",
        member.id,
    )
    .await;
    w.sql(
        "delete from forum.rules_acceptances where member_id = $1",
        member.id,
    )
    .await;
    assert_eq!(refused(me, json!({})).await, is(403, "rules_not_accepted"));
    w.sql(
        "insert into forum.rules_acceptances (member_id, version) values ($1, 1000)",
        member.id,
    )
    .await;
    // Not JSON, too large, a wrong type.
    let form = Request::post("/api/topics")
        .header("content-type", "text/plain")
        .body(Body::from(good.to_string()))
        .unwrap();
    assert_eq!(
        w.request(me, form).await.status,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        refused(me, json!({ "body": "x".repeat(600_000) })).await,
        is(413, "text_too_long")
    );
    assert_eq!(refused(me, json!({ "title": 5 })).await, is(400, "invalid"));

    let first = word();
    let answer = w.send(me, "POST", "/api/topics", with(json!({
        "title": format!("  Où est\n mon VPS {first}? "), "tags": ["Free VPS", first], "body": format!("Hello @{} and @nobody-{first}", staff.handle),
    }))).await;
    assert_eq!(answer.status, StatusCode::CREATED);
    let made = answer.json();
    assert_eq!(made["slug"], format!("ou-est-mon-vps-{first}"));
    assert_eq!(
        made["url"],
        format!("/topics/{}/ou-est-mon-vps-{first}", made["id"])
    );
    let topic = w
        .get(None, &format!("/api/topics/{}", made["id"]))
        .await
        .json();
    assert_eq!(topic["title"], format!("Où est mon VPS {first}?"));
    assert_eq!(topic["tags"], json!(["free-vps", first]));
    let html = topic["posts"][0]["bodyHtml"].as_str().unwrap();
    assert!(
        html.contains(&format!("href=\"/u/{}\"", staff.handle))
            && html.contains(&format!("@nobody-{first}")),
        "{html}"
    );
    let mentioned: Vec<i64> = sqlx::query_scalar("select m.member_id from forum.mentions m join forum.posts p on p.id = m.post_id where p.topic_id = $1").bind(made["id"].as_i64()).fetch_all(&w.owner).await.unwrap();
    assert_eq!(mentioned, [staff.id]);
    // The mentioned member hears of it.
    let told: i64 = sqlx::query_scalar(
        "select count(*) from forum.notifications where member_id = $1 and kind = 'mention'",
    )
    .bind(staff.id)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(told, 1);
    // An idea starts open; a blocked tag is left out.
    let blocked = word();
    sqlx::query("insert into forum.tags (slug, is_blocked) values ($1, true)")
        .bind(&blocked)
        .execute(&w.owner)
        .await
        .unwrap();
    let (idea, _) = w
        .topic(
            &member,
            json!({ "category": "ideas", "kind": "idea", "tags": [blocked] }),
        )
        .await;
    let idea = w.get(None, &format!("/api/topics/{idea}")).await.json();
    assert_eq!(
        (&idea["ideaStatus"], &idea["tags"]),
        (&json!("open"), &json!([]))
    );
}

#[tokio::test]
async fn answering() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let other = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let (id, url) = w.topic(&author, json!({})).await;
    let path = format!("/api/topics/{id}/posts");
    let visitor = w
        .send(None, "POST", &path, json!({ "body": "Hello" }))
        .await;
    assert_eq!(
        (visitor.status, visitor.code().as_str()),
        (StatusCode::UNAUTHORIZED, "sign_in_required")
    );
    let text = word();
    let answer = w.send(Some(&other), "POST", &path, json!({ "body": format!("> [quote={}:1]\n> Your text\n\nAnswer {text}", author.handle), "replyTo": 1 })).await;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text);
    let made = answer.json();
    assert_eq!(
        (&made["position"], &made["state"]),
        (&json!(2), &json!("published"))
    );
    let html = made["html"].as_str().unwrap();
    assert!(
        html.contains("post-2")
            && html.contains(&format!("/topics/{id}?post=1"))
            && html.contains(&text),
        "{html}"
    );
    let topic = w.get(None, &format!("/api/topics/{id}")).await.json();
    assert_eq!(topic["posts"][1]["replyTo"], 1);
    assert_eq!(topic["replyCount"], 1);
    // An unknown position is left out, not refused.
    let answer = w
        .send(
            Some(&other),
            "POST",
            &path,
            json!({ "body": format!("Again, differently {}", word()), "replyTo": 77 }),
        )
        .await;
    assert_eq!(answer.status, StatusCode::CREATED);
    // Visitors see the new reply at once.
    assert!(w.get(None, &url).await.text.contains(&text));
    // Closed: members no, staff yes.
    w.sql("update forum.topics set is_locked = true where id = $1", id)
        .await;
    let refused = w
        .send(
            Some(&other),
            "POST",
            &path,
            json!({ "body": "One more word" }),
        )
        .await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (StatusCode::FORBIDDEN, "topic_locked")
    );
    let page = w
        .get(Some(&other), &format!("/api/topics/{id}"))
        .await
        .json();
    assert_eq!(
        page["can"],
        json!({ "reply": false, "replyRefusal": "topic_locked", "edit": false, "moderate": false })
    );
    w.reply(&staff, id, &format!("Closed because {}", word()))
        .await;
    // The same through the database, for a server that would forget to ask.
    let mut tx = w.state.db.begin(&other.context).await.unwrap();
    let refused =
        sqlx::query("select * from forum.create_post($1, null, 'x', 'x', '{}', null, '{}')")
            .bind(id)
            .execute(&mut *tx)
            .await;
    assert!(refused.unwrap_err().to_string().contains("topic_locked"));
}

#[tokio::test]
async fn posts_that_wait_for_a_review() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let other = w.person("member", 1).await;
    let (id, _) = w.topic(&author, json!({})).await;
    let mut tx = w.state.db.begin(&other.context).await.unwrap();
    let (post, state): (i64, String) = sqlx::query_as("select post_id, state from forum.create_post($1, null, 'Buy now', '<p>Buy now</p>', '{}', null, '{links,words}')").bind(id).fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "held");
    let (reasons, open): (Vec<String>, String) =
        sqlx::query_as("select reasons, state from forum.review_queue where post_id = $1")
            .bind(post)
            .fetch_one(&w.owner)
            .await
            .unwrap();
    assert_eq!(
        (reasons, open.as_str()),
        (vec!["links".to_string(), "words".into()], "open")
    );
    let replies =
        async || w.get(None, &format!("/api/topics/{id}")).await.json()["replyCount"].clone();
    assert_eq!(replies().await, 0);
    // Removing it and putting it back does not go round the review.
    let path = format!("/api/posts/{post}");
    assert_eq!(
        w.send(Some(&other), "DELETE", &path, json!({}))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.send(Some(&other), "POST", &format!("{path}/restore"), json!({}))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.state_of(post).await, "held");
    let open: i64 = sqlx::query_scalar(
        "select count(*) from forum.review_queue where post_id = $1 and state = 'open'",
    )
    .bind(post)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(open, 1);
    // An edit can send a published post to the review.
    let (reply, _) = w
        .reply(&other, id, &format!("A fine reply {}", word()))
        .await;
    let mut tx = w.state.db.begin(&other.context).await.unwrap();
    let state: String = sqlx::query_scalar("select forum.edit_post($1, null, null, null, 'Spam', '<p>Spam</p>', '{}', null, '{links}')").bind(reply).fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "held");
    assert_eq!(replies().await, 0);
    // The functions the other parts use are not for the server to call directly.
    for call in [
        "select forum.set_post_state($1, 'published')",
        "select forum.hold_post($1, '{x}')",
    ] {
        let mut tx = w.state.db.begin(&other.context).await.unwrap();
        let refused = sqlx::query(call)
            .bind(reply)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert!(
            refused.to_string().contains("permission denied"),
            "{refused}"
        );
    }
}

#[tokio::test]
async fn editing() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let other = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let (id, url) = w.topic(&author, json!({})).await;
    let post = w.first_post(id).await;
    let path = format!("/api/posts/{post}");
    let edit = async |who: Option<&Person>, body: Value| w.send(who, "PATCH", &path, body).await;
    assert_eq!(
        edit(None, json!({ "body": "x" })).await.status,
        StatusCode::UNAUTHORIZED
    );
    let refused = edit(Some(&other), json!({ "body": "Mine now" })).await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (StatusCode::FORBIDDEN, "not_allowed")
    );

    let source = w.get(Some(&author), &format!("{path}/source")).await.json();
    let (old_title, old_body) = (source["title"].clone(), source["body"].clone());
    assert_eq!(source["language"], "en");
    let fresh = word();
    let answer = edit(Some(&author), json!({ "body": format!("New *text* {fresh}"), "title": format!("New title {fresh}"), "language": "fr", "tags": ["dns"] })).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let changed = answer.json();
    assert_eq!(
        changed["bodyHtml"],
        format!("<p>New <em>text</em> {fresh}</p>\n")
    );
    assert!(changed["editedAt"].as_str().unwrap().ends_with('Z'));
    // The old address leads to the new one.
    let moved = w.get(None, &url).await;
    assert_eq!(
        (moved.status, moved.location),
        (
            StatusCode::MOVED_PERMANENTLY,
            format!("/topics/{id}/new-title-{fresh}")
        )
    );
    let topic = w.get(None, &format!("/api/topics/{id}")).await.json();
    assert_eq!(
        (&topic["language"], &topic["tags"]),
        (&json!("fr"), &json!(["dns"]))
    );
    // Its history: the text before, for the author and the staff.
    for who in [&author, &staff] {
        let history = w.get(Some(who), &format!("{path}/history")).await.json();
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(
            (&history[0]["title"], &history[0]["body"]),
            (&old_title, &old_body)
        );
        assert_eq!(history[0]["editor"]["handle"], author.handle.as_str());
    }
    assert_eq!(
        w.get(Some(&other), &format!("{path}/history")).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.get(None, &format!("{path}/history")).await.status,
        StatusCode::UNAUTHORIZED
    );
    // The same text again is not an edit.
    edit(
        Some(&author),
        json!({ "body": format!("New *text* {fresh}") }),
    )
    .await;
    assert_eq!(
        w.get(Some(&author), &format!("{path}/history"))
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Staff edit anything, and it is written in the journal.
    let done = edit(
        Some(&staff),
        json!({ "body": format!("Corrected {fresh}") }),
    )
    .await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text);
    let logged: i64 = sqlx::query_scalar("select count(*) from forum.staff_audit_log where action = 'post.edit' and target_id = $1 and actor_id = $2").bind(post.to_string()).bind(staff.id).fetch_one(&w.owner).await.unwrap();
    assert_eq!(logged, 1);
    // Regular members keep the tags of any topic in order, and nothing else.
    let tags = json!({ "tags": ["dns", "domain"] });
    w.trust(&other, 1).await;
    assert_eq!(edit(Some(&other), tags.clone()).await.code(), "not_allowed");
    w.trust(&other, 2).await;
    assert_eq!(edit(Some(&other), tags).await.status, StatusCode::OK);
    assert_eq!(
        edit(
            Some(&other),
            json!({ "tags": ["dns"], "title": "Another title" })
        )
        .await
        .code(),
        "not_allowed"
    );
    // A reply has no title.
    let (reply, _) = w.reply(&author, id, &format!("A reply {}", word())).await;
    let answer = w
        .send(
            Some(&author),
            "PATCH",
            &format!("/api/posts/{reply}"),
            json!({ "title": "A title for a reply" }),
        )
        .await;
    assert_eq!(answer.code(), "invalid");
    // The time to edit ends by level.
    w.sql(
        "update forum.posts set created_at = now() - interval '2 days' where id = $1",
        post,
    )
    .await;
    w.trust(&author, 0).await;
    let late = edit(
        Some(&author),
        json!({ "body": format!("Too late {fresh}") }),
    )
    .await;
    assert_eq!(
        (late.status, late.code().as_str()),
        (StatusCode::FORBIDDEN, "edit_closed")
    );
    w.trust(&author, 1).await;
    assert_eq!(
        edit(Some(&author), json!({ "body": format!("In time {fresh}") }))
            .await
            .status,
        StatusCode::OK
    );
    w.sql("update forum.topics set is_locked = true where id = $1", id)
        .await;
    assert_eq!(
        edit(Some(&author), json!({ "body": format!("Closed {fresh}") }))
            .await
            .code(),
        "topic_locked"
    );
}

#[tokio::test]
async fn removing_and_restoring() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let other = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let (id, url) = w.topic(&author, json!({})).await;
    let first = w.first_post(id).await;
    let secret = word();
    let (reply, _) = w
        .reply(&other, id, &format!("Reply {secret} to remove"))
        .await;
    let remove = async |who: Option<&Person>, post: i64| {
        w.send(
            who,
            "DELETE",
            &format!("/api/posts/{post}"),
            json!({ "reason": "Off topic" }),
        )
        .await
    };
    let restore = async |who: Option<&Person>, post: i64| {
        w.send(
            who,
            "POST",
            &format!("/api/posts/{post}/restore"),
            json!({}),
        )
        .await
    };
    assert_eq!(remove(None, reply).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(remove(Some(&author), reply).await.code(), "not_allowed");
    // Someone answered: the topic is not only its author's any more.
    let kept = remove(Some(&author), first).await;
    assert_eq!(
        (kept.status, kept.code().as_str()),
        (StatusCode::CONFLICT, "has_replies")
    );
    // The author's own removal, seen by them without its text, by others not at all.
    assert_eq!(
        remove(Some(&other), reply).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(!w.get(None, &url).await.text.contains(&secret));
    let own = w
        .get(Some(&other), &format!("/api/topics/{id}"))
        .await
        .json();
    assert_eq!(
        (&own["posts"][1]["state"], &own["posts"][1]["bodyHtml"]),
        (&json!("deleted"), &json!(""))
    );
    assert_eq!(own["posts"][1]["can"]["restore"], true);
    assert_eq!(
        w.get(Some(&other), &format!("/api/posts/{reply}/source"))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.get(Some(&author), &format!("/api/topics/{id}"))
            .await
            .json()["posts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        restore(Some(&author), reply).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        restore(Some(&other), reply).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.state_of(reply).await, "published");
    // What the staff remove, only the staff restore. The accepted answer goes away with its post.
    sqlx::query("update forum.topics set solution_post_id = $2 where id = $1")
        .bind(id)
        .bind(reply)
        .execute(&w.owner)
        .await
        .unwrap();
    assert_eq!(
        remove(Some(&staff), reply).await.status,
        StatusCode::NO_CONTENT
    );
    let solved: Option<i64> =
        sqlx::query_scalar("select solution_post_id from forum.topics where id = $1")
            .bind(id)
            .fetch_one(&w.owner)
            .await
            .unwrap();
    assert_eq!(solved, None);
    assert_eq!(restore(Some(&other), reply).await.code(), "not_allowed");
    // Without its reply the topic is its author's again.
    assert_eq!(
        remove(Some(&author), first).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.get(None, &url).await.status, StatusCode::GONE);
    assert_eq!(w.get(Some(&author), &url).await.status, StatusCode::OK);
    assert_eq!(
        restore(Some(&author), first).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.get(None, &url).await.status, StatusCode::OK);
    assert_eq!(
        restore(Some(&staff), reply).await.status,
        StatusCode::NO_CONTENT
    );
    let log: Vec<(String, String)> = sqlx::query_as("select action, reason from forum.staff_audit_log where target_id = $1 and actor_id = $2 order by id").bind(reply.to_string()).bind(staff.id).fetch_all(&w.owner).await.unwrap();
    assert_eq!(
        log,
        [
            ("post.delete".to_string(), "Off topic".to_string()),
            ("post.restore".into(), "".into())
        ]
    );
    assert_eq!(
        remove(Some(&staff), 999_999_999).await.status,
        StatusCode::NOT_FOUND
    );
}

/// What the page offers is what the database accepts.
#[tokio::test]
async fn rights_of_each_one() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let other = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let (id, _) = w.topic(&author, json!({})).await;
    w.reply(&other, id, &format!("A reply {}", word())).await;
    let rights = async |who: Option<&Person>| {
        let topic = w.get(who, &format!("/api/topics/{id}")).await.json();
        let names = |post: &Value| -> String {
            let can = post["can"].as_object().unwrap();
            can.iter()
                .filter(|(_, yes)| **yes == json!(true))
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let sorted = |names: String| {
            let mut names: Vec<_> = names.split(' ').map(str::to_string).collect();
            names.sort();
            names.join(" ")
        };
        (
            topic["can"]["replyRefusal"].clone(),
            sorted(names(&topic["posts"][0])),
            sorted(names(&topic["posts"][1])),
        )
    };
    let row = |refusal: Value, first: &str, second: &str| {
        (refusal, first.to_string(), second.to_string())
    };
    assert_eq!(rights(None).await, row(json!("sign_in_required"), "", ""));
    assert_eq!(
        rights(Some(&author)).await,
        row(Value::Null, "delete edit", "accept react report vote")
    );
    assert_eq!(
        rights(Some(&other)).await,
        row(Value::Null, "react report vote", "delete edit")
    );
    assert_eq!(
        rights(Some(&staff)).await,
        row(
            Value::Null,
            "delete edit react report vote",
            "accept delete edit react report vote"
        )
    );
    let mut suspended = author.clone();
    suspended
        .context
        .session
        .as_mut()
        .unwrap()
        .member
        .as_mut()
        .unwrap()
        .suspended = true;
    assert_eq!(
        rights(Some(&suspended)).await,
        row(json!("suspended"), "", "")
    );
    let mut without_second_step = staff.clone();
    without_second_step.context.session.as_mut().unwrap().aal2 = false;
    assert_eq!(
        rights(Some(&without_second_step)).await,
        row(Value::Null, "react report vote", "react report vote")
    );
}

// The rest of the API ------------------------------------------------------------------------------

#[tokio::test]
async fn drafts_are_private() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let other = w.person("member", 1).await;
    let saved = w
        .send(
            Some(&member),
            "PUT",
            "/api/drafts/new-topic",
            json!({ "payload": { "title": "Half", "body": "Not yet" } }),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let again = w
        .send(
            Some(&member),
            "PUT",
            "/api/drafts/new-topic",
            json!({ "payload": { "title": "Whole" } }),
        )
        .await
        .json();
    assert_eq!(
        (&again["key"], &again["payload"]["title"]),
        (&json!("new-topic"), &json!("Whole"))
    );
    assert_eq!(
        w.get(Some(&member), "/api/drafts")
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        w.get(Some(&other), "/api/drafts/new-topic").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(w.get(Some(&other), "/api/drafts").await.json(), json!([]));
    assert_eq!(
        w.get(None, "/api/drafts").await.status,
        StatusCode::UNAUTHORIZED
    );
    for (key, payload, status) in [
        ("other", json!({ "payload": {} }), StatusCode::NOT_FOUND),
        (
            "topic:1",
            json!({ "payload": "text" }),
            StatusCode::BAD_REQUEST,
        ),
        (
            "topic:1",
            json!({ "payload": { "body": "x".repeat(99_000) } }),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            "topic:1",
            json!({ "payload": { "body": "\u{0}" } }),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(
            w.send(Some(&member), "PUT", &format!("/api/drafts/{key}"), payload)
                .await
                .status,
            status,
            "{key}"
        );
    }
    // Publishing uses it up.
    w.topic(&member, json!({})).await;
    assert_eq!(
        w.get(Some(&member), "/api/drafts/new-topic").await.status,
        StatusCode::NOT_FOUND
    );
    w.send(
        Some(&member),
        "PUT",
        "/api/drafts/topic:5",
        json!({ "payload": {} }),
    )
    .await;
    assert_eq!(
        w.send(Some(&member), "DELETE", "/api/drafts/topic:5", json!({}))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.get(Some(&member), "/api/drafts").await.json(), json!([]));
}

#[tokio::test]
async fn help_while_writing() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let tag = word();
    w.topic(&member, json!({ "tags": [tag] })).await;
    let html = w
        .send(
            Some(&member),
            "POST",
            "/api/preview",
            json!({ "body": format!("**Hi** @{} <script>", member.handle) }),
        )
        .await
        .json();
    assert!(
        html["html"]
            .as_str()
            .unwrap()
            .contains("<strong>Hi</strong> <a class=\"kf-mention\"")
            && html["html"].as_str().unwrap().contains("&lt;script&gt;")
    );
    assert_eq!(
        w.send(None, "POST", "/api/preview", json!({ "body": "x" }))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        w.get(None, &format!("/api/tags?q={}", &tag[..9]))
            .await
            .json(),
        json!([{ "slug": tag, "topicCount": 1 }])
    );
    assert_eq!(w.get(None, "/api/tags?q=%25").await.json(), json!([]));
    let start = member.handle[..9].to_lowercase();
    let found = w
        .get(Some(&member), &format!("/api/mentions?q={start}"))
        .await
        .json();
    assert_eq!(found[0]["handle"], member.handle.as_str());
    assert_eq!(
        found[0].as_object().unwrap().len(),
        5,
        "nothing private: {found}"
    );
    assert_eq!(
        w.get(Some(&member), "/api/mentions?q=%25").await.json(),
        json!([])
    );
    assert_eq!(
        w.get(None, "/api/mentions?q=a").await.status,
        StatusCode::UNAUTHORIZED
    );
    let tree = w.get(None, "/api/categories").await.json();
    let vps = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["slug"] == "vps")
        .unwrap();
    assert_eq!(vps["canPost"], false);
    let tree = w.get(Some(&member), "/api/categories").await.json();
    let find = |slug: &str| {
        tree.as_array()
            .unwrap()
            .iter()
            .find(|c| c["slug"] == slug)
            .unwrap()
            .clone()
    };
    assert_eq!(
        (&find("vps")["canPost"], &find("announcements")["canPost"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(find("developers")["children"].as_array().unwrap().len(), 4);
}

fn upload(path: &str, name: &str, bytes: &[u8]) -> Request<Body> {
    let mut body = format!("--cut\r\ncontent-disposition: form-data; name=\"{name}\"; filename=\"../../x.php\"\r\ncontent-type: text/html\r\n\r\n").into_bytes();
    body.extend(bytes);
    body.extend(b"\r\n--cut--\r\n");
    Request::post(path)
        .header("origin", ORIGIN)
        .header("content-type", "multipart/form-data; boundary=cut")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn images() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let new = w.person("member", 0).await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(900, 300, |x, y| {
        image::Rgb([x as u8, y as u8, 9])
    }))
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    let png = png.into_inner();
    assert_eq!(
        w.request(None, upload("/api/uploads", "file", &png))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    let refused = w
        .request(Some(&new), upload("/api/uploads", "file", &png))
        .await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (StatusCode::FORBIDDEN, "trust_too_low")
    );
    assert_eq!(
        w.request(Some(&member), upload("/api/uploads", "file", b"<svg/>"))
            .await
            .code(),
        "image_not_supported"
    );
    assert_eq!(
        w.request(Some(&member), upload("/api/uploads", "other", &png))
            .await
            .code(),
        "invalid"
    );
    let large = w
        .request(
            Some(&member),
            upload("/api/uploads", "file", &vec![0; 9 * 1024 * 1024]),
        )
        .await;
    assert_eq!(
        (large.status, large.code().as_str()),
        (StatusCode::PAYLOAD_TOO_LARGE, "file_too_large")
    );

    let answer = w
        .request(Some(&member), upload("/api/uploads", "file", &png))
        .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text);
    let made = answer.json();
    assert_eq!(
        (&made["width"], &made["height"]),
        (&json!(900), &json!(300))
    );
    let url = made["url"].as_str().unwrap().to_string();
    assert_eq!(made["markdown"], format!("![]({url}#900x300)"));
    let shown = w.get(None, &url).await;
    assert_eq!(shown.status, StatusCode::OK);
    assert!(shown.kind.starts_with("image/"));
    // Shown in a post, it is kept; one that nobody used goes away after a day.
    let (id, _) = w.topic(&member, json!({ "body": format!("Look at this {}\n\n{}", word(), made["markdown"].as_str().unwrap()) })).await;
    let html = w.get(None, &format!("/api/topics/{id}")).await.json()["posts"][0]["bodyHtml"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        html.contains(&format!("src=\"{url}\""))
            && html.contains("640w")
            && html.contains("width=\"900\""),
        "{html}"
    );
    w.trust(&member, 1).await;
    let unused = w
        .request(Some(&member), upload("/api/uploads", "file", &png))
        .await
        .json()["url"]
        .as_str()
        .unwrap()
        .to_string();
    let in_draft = w
        .request(Some(&member), upload("/api/uploads", "file", &png))
        .await
        .json()["url"]
        .as_str()
        .unwrap()
        .to_string();
    w.send(
        Some(&member),
        "PUT",
        "/api/drafts/new-topic",
        json!({ "payload": { "body": format!("![]({in_draft})") } }),
    )
    .await;
    let avatar = w
        .request(Some(&member), upload("/api/me/avatar", "file", &png))
        .await;
    assert_eq!(avatar.status, StatusCode::OK, "{}", avatar.text);
    let avatar = avatar.json()["avatar"].as_str().unwrap().to_string();
    forum::content::media::clean(&w.state).await.unwrap();
    assert_eq!(
        w.get(None, &unused).await.status,
        StatusCode::OK,
        "not a day old"
    );
    w.sql(
        "update forum.attachments set created_at = now() - interval '2 days' where member_id = $1",
        member.id,
    )
    .await;
    forum::content::media::clean(&w.state).await.unwrap();
    assert_eq!(w.get(None, &unused).await.status, StatusCode::NOT_FOUND);
    for kept in [&url, &in_draft, &avatar] {
        assert_eq!(w.get(None, kept).await.status, StatusCode::OK, "{kept}");
    }
    // Lists show the small file, the profile the large one.
    let small = avatar.replace("/256.", "/96.");
    assert_eq!(w.get(None, &small).await.status, StatusCode::OK);
    let author = w.get(None, &format!("/api/topics/{id}")).await.json()["author"].clone();
    assert_eq!(author["avatar"], small);
    assert_eq!(
        w.send(Some(&member), "DELETE", "/api/me/avatar", json!({}))
            .await
            .json(),
        json!({ "avatar": null })
    );
    forum::content::media::clean(&w.state).await.unwrap();
    assert_eq!(w.get(None, &avatar).await.status, StatusCode::NOT_FOUND);
    // An image taken out of its post is no longer kept.
    let post = w.first_post(id).await;
    w.trust(&member, 1).await;
    let edited = w
        .send(
            Some(&member),
            "PATCH",
            &format!("/api/posts/{post}"),
            json!({ "body": format!("No image {}", word()) }),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.text);
    forum::content::media::clean(&w.state).await.unwrap();
    assert_eq!(w.get(None, &url).await.status, StatusCode::NOT_FOUND);
    // Someone else's upload cannot become one's avatar.
    let mut tx = w.state.db.begin(&new.context).await.unwrap();
    let key = in_draft.split('/').nth(2).unwrap();
    assert!(
        sqlx::query("select forum.set_avatar($1)")
            .bind(format!("{key}/256.jpg"))
            .execute(&mut *tx)
            .await
            .is_err()
    );
    assert!(w.dist.path().join("media").exists());
}

// Files for programs -------------------------------------------------------------------------------

#[tokio::test]
async fn feeds_maps_and_images() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let word = word();
    let (id, url) = w
        .topic(
            &member,
            json!({ "title": format!("A <b> & \"c\" {word}"), "category": "api" }),
        )
        .await;
    let at: time::OffsetDateTime =
        sqlx::query_scalar("select updated_at from forum.topics where id = $1")
            .bind(id)
            .fetch_one(&w.owner)
            .await
            .unwrap();
    for path in ["/feed.xml", "/c/api/feed.xml", "/c/developers/feed.xml"] {
        let feed = w.get(None, path).await;
        assert!(feed.kind.starts_with("application/rss+xml"), "{path}");
        assert!(
            feed.text.contains(&format!(
                "<title>A &lt;b&gt; &amp; &quot;c&quot; {word}</title><link>{ORIGIN}{url}</link>"
            )),
            "{path}"
        );
    }
    assert!(!w.get(None, "/c/email/feed.xml").await.text.contains(&word));
    let map = w.get(None, "/sitemap.xml").await;
    assert!(
        map.text.contains(&format!("{ORIGIN}/sitemaps/0.xml"))
            && map.text.contains(&format!("{ORIGIN}/sitemaps/1.xml"))
    );
    let topics = w.get(None, "/sitemaps/1.xml").await.text;
    let date = forum::content::seo::date(at);
    assert!(
        topics.contains(&format!(
            "<loc>{ORIGIN}{url}</loc><lastmod>{date}</lastmod>"
        )),
        "{date}"
    );
    let lists = w.get(None, "/sitemaps/0.xml").await.text;
    for path in [
        "/",
        "/fr",
        "/ideas",
        "/zh-Hans/rules",
        "/c/api",
        "/fr/c/developers",
    ] {
        assert!(
            lists.contains(&format!("<loc>{ORIGIN}{path}</loc>")),
            "{path}"
        );
    }
    let robots = w.get(None, "/robots.txt").await.text;
    assert!(robots.contains(&format!("Sitemap: {ORIGIN}/sitemap.xml")) && !robots.contains('%'));
    let llms = w.get(None, "/llms.txt").await.text;
    assert!(
        llms.starts_with("# KmerHosting Community\n")
            && llms.contains(&url)
            && llms.contains("/c/shared-hosting")
    );
    for path in ["/og/default.png".to_string(), format!("/og/{id}.png")] {
        let image = w.get(None, &path).await;
        assert_eq!(
            (image.status, image.kind.as_str()),
            (StatusCode::OK, "image/png"),
            "{path}"
        );
    }
    let page = w.get(None, &url).await.text;
    assert!(page.contains(&format!(
        "<meta property=\"og:image\" content=\"{ORIGIN}/og/{id}.png?v="
    )));
    assert!(page.contains(&format!(
        "type=\"application/rss+xml\" title=\"REST API\" href=\"{ORIGIN}/c/api/feed.xml\""
    )));
}

#[tokio::test]
async fn markdown_for_assistants() {
    let Some(w) = world().await else { return };
    let author = w.person("member", 1).await;
    let staff = w.person("moderator", 4).await;
    let (id, url) = w
        .topic(
            &author,
            json!({ "body": "How do I **restart** it from the dashboard?" }),
        )
        .await;
    let (hidden, _) = w.reply(&author, id, &format!("Secret {}", word())).await;
    w.sql(
        "update forum.posts set state = 'held' where id = $1",
        hidden,
    )
    .await;
    w.reply(&staff, id, "Press Restart in the dashboard, then wait.")
        .await;
    let ask = Request::get(&url)
        .header("accept", "text/markdown")
        .body(Body::empty())
        .unwrap();
    let answer = w.request(None, ask).await;
    assert_eq!(answer.kind, "text/markdown; charset=utf-8");
    assert!(
        answer.text.starts_with("# Question ") && answer.text.contains("How do I **restart** it")
    );
    assert!(
        answer
            .text
            .contains(&format!("**{}** (#3, KmerHosting staff, ", staff.handle))
    );
    assert!(!answer.text.contains("Secret"));
}

#[tokio::test]
async fn views_are_counted_once() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let reader = w.person("member", 1).await;
    let (id, url) = w.topic(&member, json!({})).await;
    for _ in 0..3 {
        w.get(Some(&reader), &url).await;
    }
    w.get(Some(&member), &url).await;
    let bot = Request::get(&url)
        .header(
            "user-agent",
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
        )
        .body(Body::empty())
        .unwrap();
    w.request(Some(&reader), bot).await;
    w.state.content.views.flush(&w.state).await.unwrap();
    w.state.content.views.flush(&w.state).await.unwrap();
    assert_eq!(
        w.get(None, &format!("/api/topics/{id}")).await.json()["viewCount"],
        2
    );
}

/// What is kept for visitors never holds anything of one of them.
#[tokio::test]
async fn kept_pages_hold_nothing_personal() {
    let Some(w) = world().await else { return };
    let member = w.person("member", 1).await;
    let (_, url) = w.topic(&member, json!({})).await;
    let mine = w.get(Some(&member), &url).await.text;
    assert!(
        mine.contains("secret-csrf-token")
            && mine.contains(&format!("\"handle\":\"{}\"", member.handle))
    );
    let nonce = |page: &Answer| {
        page.text
            .split("nonce=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_string()
    };
    let first = w.get(None, &url).await;
    let second = w.get(None, &url).await;
    assert_ne!(nonce(&first), nonce(&second));
    for page in [&first, &second] {
        assert!(
            !page.text.contains("secret-csrf-token") && page.text.contains("\"signedIn\":false")
        );
    }
    // Nor what was in the address the first visitor came with.
    for place in [
        "/",
        "/c/vps",
        "/ideas",
        "/tags",
        &url,
        &format!("/u/{}", member.handle),
    ] {
        w.forget_pages();
        for query in ["?token=private-word", "?sort=private-word&page=1", ""] {
            let page = w.get(None, &format!("{place}{query}")).await;
            assert_eq!(page.status, StatusCode::OK);
            assert!(!page.text.contains("private-word"), "{place}{query}");
        }
    }
    w.get(None, &url).await;
    // Kept indeed: a change made behind the server is not seen yet, one made through it is.
    let topic: i64 = url.split('/').nth(2).unwrap().parse().unwrap();
    w.sql(
        "update forum.posts set body_html = '<p>Changed behind</p>' where topic_id = $1",
        topic,
    )
    .await;
    assert!(!w.get(None, &url).await.text.contains("Changed behind"));
    w.reply(&member, topic, &format!("News {}", word())).await;
    assert!(w.get(None, &url).await.text.contains("Changed behind"));
}
