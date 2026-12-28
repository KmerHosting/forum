//! The checks of a text with real authors, and the limits counted in the database.

mod common;

use common::*;
use forum::context::{Context, Member, Role, Session};
use forum::error::ApiError;
use forum::safety::{self, Submission, Verdict};
use serde_json::json;

async fn context(site: &Site, trust_level: i16, posts: i32) -> Context {
    let (account, _, handle) = site.member().await;
    let id: i64 = sqlx::query_scalar(
        "update forum.members set trust_level = $2 where account_id = $1 returning id",
    )
    .bind(account.id)
    .bind(trust_level)
    .fetch_one(&site.admin)
    .await
    .unwrap();
    for index in 0..posts {
        post(
            site,
            id,
            &format!("An earlier post number {index}"),
            "published",
            30,
        )
        .await;
    }
    Context {
        locale: "en",
        prefixed: false,
        path: "/api/topics".into(),
        query: None,
        theme: "white",
        nonce: String::new(),
        ip: None,
        ip_hash: rand::random::<[u8; 32]>().to_vec(),
        session: Some(Session {
            member: Some(Member {
                id,
                handle,
                avatar_path: None,
                role: Role::Member,
                trust_level,
                suspended: false,
                email_verified: true,
                rules_accepted: true,
                unread: 0,
            }),
            csrf_token: String::new(),
            aal2: false,
            token_hash: Vec::new(),
        }),
    }
}

/// A topic of one post, `days` old, with the hash the server gives its text.
async fn post(site: &Site, author: i64, body: &str, state: &str, days: i32) -> i64 {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(safety::text::letters(body).as_bytes()).to_vec();
    sqlx::query(
        "insert into forum.categories (slug, name) values ('test', 'Test') on conflict do nothing",
    )
    .execute(&site.admin)
    .await
    .unwrap();
    let topic: i64 = sqlx::query_scalar(
        "insert into forum.topics (category_id, author_id, title, slug, state) select id, $1, 'A title', 'a-title', $2 from forum.categories where slug = 'test' returning id",
    )
    .bind(author)
    .bind(state)
    .fetch_one(&site.admin)
    .await
    .unwrap();
    sqlx::query(
        "insert into forum.posts (topic_id, author_id, position, body_md, body_html, state, content_hash, created_at) values ($1, $2, 1, $3, '', $4, $5, now() - make_interval(days => $6))",
    )
    .bind(topic)
    .bind(author)
    .bind(body)
    .bind(state)
    .bind(hash)
    .bind(days)
    .execute(&site.admin)
    .await
    .unwrap();
    topic
}

fn reply(body: &str) -> Submission<'_> {
    Submission {
        action: "reply",
        title: None,
        tags: &[],
        body_md: body,
        captcha: None,
        honeypot: None,
        confirmed_private_data: false,
    }
}

fn code(result: Result<Verdict, ApiError>) -> &'static str {
    result.err().map_or("published", |error| error.code)
}

/// Unlike any other text of the tests.
fn words() -> String {
    (0..12)
        .map(|_| format!("w{:x} ", rand::random::<u32>()))
        .collect()
}

#[tokio::test]
async fn first_posts_wait_and_trusted_members_do_not() {
    let Some(site) = site(&[]).await else { return };
    let new = context(&site, 1, 1).await;
    let verdict = safety::check(&site.state, &new, reply("Hello there"))
        .await
        .unwrap();
    assert_eq!(verdict.hold, ["first_posts"]);
    let edit = |body| Submission {
        action: "edit",
        ..reply(body)
    };
    let verdict = safety::check(&site.state, &new, edit("Hello all"))
        .await
        .unwrap();
    assert!(verdict.hold.is_empty());
    let verdict = safety::check(&site.state, &new, edit("See https://a.example"))
        .await
        .unwrap();
    assert_eq!(verdict.hold, ["first_posts"]);
    let known = context(&site, 1, 2).await;
    let verdict = safety::check(&site.state, &known, reply("Hello there"))
        .await
        .unwrap();
    assert!(verdict.hold.is_empty());
    let trusted = context(&site, 3, 0).await;
    let verdict = safety::check(&site.state, &trusted, reply("Hello there"))
        .await
        .unwrap();
    assert!(verdict.hold.is_empty());
}

#[tokio::test]
async fn new_members_need_the_captcha() {
    let Some(site) = site(&[("TURNSTILE_SECRET_KEY", "test")]).await else {
        return;
    };
    let new = context(&site, 0, 2).await;
    assert_eq!(
        code(safety::check(&site.state, &new, reply("Hello")).await),
        "captcha_required"
    );
    // Level 0 comes from the member, not from what the browser sends.
    let member = context(&site, 1, 2).await;
    assert_eq!(
        code(safety::check(&site.state, &member, reply("Hello")).await),
        "published"
    );
    // Not configured: closed, except on a developer's computer.
    let closed = common::site(&[]).await.unwrap();
    assert_eq!(
        code(safety::check(&closed.state, &new, reply("Hello")).await),
        "unavailable"
    );
    let local = common::site(&[
        ("FORUM_ORIGIN", "http://127.0.0.1:3000"),
        ("FORUM_INSECURE_LOCAL", "1"),
    ])
    .await
    .unwrap();
    assert_eq!(
        code(safety::check(&local.state, &new, reply("Hello")).await),
        "published"
    );
}

#[tokio::test]
async fn refuses_with_a_reason() {
    let Some(site) = site(&[]).await else { return };
    let member = context(&site, 1, 2).await;
    let check = |submission| safety::check(&site.state, &member, submission);
    let trap = Submission {
        honeypot: Some("http://x"),
        ..reply("Hello")
    };
    assert_eq!(code(check(trap).await), "not_allowed");
    let blank = Submission {
        honeypot: Some(""),
        ..reply("Hello")
    };
    assert_eq!(code(check(blank).await), "published");
    let private = check(reply("My password is hunter2024"))
        .await
        .err()
        .unwrap();
    assert_eq!(
        (private.code, &private.data["kinds"]),
        ("private_data", &json!(["password"]))
    );
    let confirm = |body| Submission {
        confirmed_private_data: true,
        ..reply(body)
    };
    assert_eq!(
        code(check(confirm("My password is hunter2024")).await),
        "published"
    );
    assert_eq!(
        code(check(confirm("4111 1111 1111 1111")).await),
        "private_data"
    );
    let titled = Submission {
        action: "topic",
        title: Some("My password is hunter2024"),
        ..reply("Hello")
    };
    assert_eq!(code(check(titled).await), "private_data");
    let links = "https://a.example https://b.example https://c.example https://d.example";
    let links = check(reply(links)).await.err().unwrap();
    assert_eq!(
        (links.code, &links.data["max"]),
        ("too_many_links", &json!(3))
    );
}

/// What the interface shows counts, not how it was typed.
#[tokio::test]
async fn nothing_is_hidden_by_its_markup() {
    let Some(site) = site(&[("MEDIA_PUBLIC_URL", "https://media.test/forum-media")]).await else {
        return;
    };
    let member = context(&site, 1, 2).await;
    async fn check(site: &Site, member: &Context, submission: Submission<'_>) -> &'static str {
        code(safety::check(&site.state, member, submission).await)
    }
    let links = "https://a.example https://b.example https://c.example https://d.example";
    for text in [format!("\\`{links}\\`"), format!("- a\n  ```\n{links}")] {
        assert_eq!(
            check(&site, &member, reply(&text)).await,
            "too_many_links",
            "{text}"
        );
    }
    let titled = Submission {
        action: "topic",
        title: Some("```title"),
        ..reply(links)
    };
    assert_eq!(check(&site, &member, titled).await, "too_many_links");
    // The usual way to pass a review: the first text was harmless.
    let new = context(&site, 1, 1).await;
    let edit = Submission {
        action: "edit",
        ..reply("\\`https://a.example\\`")
    };
    let verdict = safety::check(&site.state, &new, edit).await.unwrap();
    assert_eq!(verdict.hold, ["first_posts"]);
    // The member's own images are not links.
    let image = "![](https://media.test/forum-media/0b0e7a52-6a0e-4a57-9a0e-2f6f6f0a1b2c/640.webp#640x480)\n\n";
    assert_eq!(
        check(&site, &member, reply(&image.repeat(5))).await,
        "published"
    );

    let word: String = (0..12)
        .map(|_| char::from(b'g' + rand::random::<u8>() % 14))
        .collect();
    sqlx::query(
        "insert into forum.word_rules (pattern, match, action) values ($1, 'word', 'block')",
    )
    .bind(&word)
    .execute(&site.admin)
    .await
    .unwrap();
    site.state.limits.refresh();
    let (a, b) = word.split_at(5);
    for text in [format!("{a}**{b}** x"), format!("{a}&ZeroWidthSpace;{b}")] {
        assert_eq!(
            check(&site, &member, reply(&text)).await,
            "word_blocked",
            "{text}"
        );
    }
    let tags = [word];
    let tagged = Submission {
        action: "topic",
        title: Some("A harmless title"),
        tags: &tags,
        ..reply("A harmless text")
    };
    assert_eq!(check(&site, &member, tagged).await, "word_blocked");
    assert_eq!(
        check(&site, &member, reply("4111 1111 **1111** 1111")).await,
        "private_data"
    );
}

#[tokio::test]
async fn finds_duplicates() {
    let Some(site) = site(&[]).await else { return };
    let member = context(&site, 1, 2).await;
    let id = member.member_id().unwrap();
    let text = words();
    let topic = post(&site, id, &text, "published", 0).await;
    let same = safety::check(&site.state, &member, reply(&text.to_uppercase()))
        .await
        .err()
        .unwrap();
    assert_eq!(same.code, "duplicate");
    assert_eq!(
        same.data["url"],
        json!(format!("/topics/{topic}/a-title#post-1"))
    );
    // Correcting one's own post is not a duplicate.
    let edit = Submission {
        action: "edit",
        ..reply(&text)
    };
    assert_eq!(
        code(safety::check(&site.state, &member, edit).await),
        "published"
    );
    let near = format!("{text} again");
    let verdict = safety::check(&site.state, &member, reply(&near))
        .await
        .unwrap();
    assert_eq!(verdict.hold, ["duplicate"]);
    // The same text from another account waits, even when the first one was removed.
    let other = context(&site, 1, 2).await;
    sqlx::query("update forum.posts set state = 'deleted' where topic_id = $1")
        .bind(topic)
        .execute(&site.admin)
        .await
        .unwrap();
    let verdict = safety::check(&site.state, &other, reply(&text))
        .await
        .unwrap();
    assert_eq!(verdict.hold, ["duplicate"]);
    // Ordinary short answers repeat.
    post(&site, id, "Thank you, it works", "published", 0).await;
    assert_eq!(
        code(safety::check(&site.state, &member, reply("Thank you, it works")).await),
        "published"
    );
}

#[tokio::test]
async fn follows_the_rules_of_the_staff() {
    let Some(site) = site(&[]).await else { return };
    let member = context(&site, 1, 2).await;
    let word = format!("zz{:x}q", rand::random::<u32>());
    let add = |pattern: String, kind: &'static str, action: &'static str| {
        sqlx::query("insert into forum.word_rules (pattern, match, action) values ($1, $2, $3)")
            .bind(pattern)
            .bind(kind)
            .bind(action)
            .execute(&site.admin)
    };
    add(word.clone(), "word", "hold").await.unwrap();
    add(format!("{word}.example"), "domain", "block")
        .await
        .unwrap();
    site.state.limits.refresh();
    let verdict = safety::check(&site.state, &member, reply(&format!("a {word} here")))
        .await
        .unwrap();
    assert_eq!(verdict.hold, ["words"]);
    let link = format!("see {word}[.]example");
    assert_eq!(
        code(safety::check(&site.state, &member, reply(&link)).await),
        "word_blocked"
    );
    assert_eq!(
        safety::check_text(&site.state, &member, &word)
            .await
            .err()
            .unwrap()
            .code,
        "word_blocked"
    );
}

#[tokio::test]
async fn limits_by_day_by_address_and_together() {
    let Some(site) = site(&[]).await else { return };
    // 5 reports a day for a new member, 3 a minute: the day is counted in the database.
    let member = context(&site, 0, 0).await;
    let id = member.member_id().unwrap();
    for _ in 0..4 {
        sqlx::query("insert into forum.rate_events (member_id, action, created_at) values ($1, 'report', now() - interval '20 hours')")
            .bind(id)
            .execute(&site.admin)
            .await
            .unwrap();
    }
    safety::limit(&site.state, &member, "report").await.unwrap();
    let refused = safety::limit(&site.state, &member, "report")
        .await
        .unwrap_err();
    assert_eq!(refused.code, "rate_limited");
    let wait = refused.data["retryAfter"].as_i64().unwrap();
    assert!((14_300..=14_400).contains(&wait), "{wait}");
    // Another member is not concerned, a refused use is not counted.
    let other = context(&site, 0, 0).await;
    safety::limit(&site.state, &other, "report").await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "select count(*) from forum.rate_events where member_id = $1 and action = 'report'",
    )
    .bind(id)
    .fetch_one(&site.admin)
    .await
    .unwrap();
    assert_eq!(count, 5);

    // Several accounts behind one address.
    let ip = rand::random::<[u8; 32]>().to_vec();
    sqlx::query("insert into forum.rate_events (ip_hash, action) select $1, 'topic' from generate_series(1, 20)")
        .bind(&ip)
        .execute(&site.admin)
        .await
        .unwrap();
    let mut behind = context(&site, 1, 0).await;
    safety::limit(&site.state, &behind, "topic").await.unwrap();
    behind.ip_hash = ip.clone();
    assert_eq!(
        safety::limit(&site.state, &behind, "topic")
            .await
            .unwrap_err()
            .code,
        "rate_limited"
    );

    // Parallel requests do not pass together: 4 topics an hour at level 1, 3 used.
    let quick = context(&site, 1, 0).await;
    sqlx::query("insert into forum.rate_events (member_id, action) select $1, 'topic' from generate_series(1, 3)")
        .bind(quick.member_id())
        .execute(&site.admin)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        safety::limit(&site.state, &quick, "topic"),
        safety::limit(&site.state, &quick, "topic"),
    );
    assert_eq!([a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(), 1);
}

#[tokio::test]
async fn blocked_addresses_do_not_write() {
    let Some(site) = site(&[]).await else { return };
    let member = context(&site, 1, 2).await;
    sqlx::query("insert into forum.ip_bans (ip_hash, reason) values ($1, 'test')")
        .bind(&member.ip_hash)
        .execute(&site.admin)
        .await
        .unwrap();
    assert_eq!(
        code(safety::check(&site.state, &member, reply("Hello")).await),
        "address_blocked"
    );
    assert_eq!(
        safety::limit(&site.state, &member, "vote")
            .await
            .unwrap_err()
            .code,
        "address_blocked"
    );
    safety::limit(&site.state, &member, "search").await.unwrap();
    sqlx::query("update forum.ip_bans set until = now() - interval '1 second' where ip_hash = $1")
        .bind(&member.ip_hash)
        .execute(&site.admin)
        .await
        .unwrap();
    assert_eq!(
        code(safety::check(&site.state, &member, reply("Hello")).await),
        "published"
    );
}
