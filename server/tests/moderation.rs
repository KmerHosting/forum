//! The staff requests, with a real database. The rules of each SQL function are tested one by one
//! in db/test/moderation_test.sql; here is what the server adds: who may ask, the shapes and the pages.

mod staff_support;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use staff_support::*;

const CATEGORY: &str = "mod-tests";

async fn ready() -> Option<Lab> {
    let lab = lab().await?;
    lab.people(
        CATEGORY,
        &[
            ("mt-ann", "member", 1),
            ("mt-bob", "member", 1),
            ("mt-mod", "moderator", 4),
            ("mt-boss", "admin", 4),
        ],
    )
    .await;
    Some(lab)
}

fn topic<'a>(title: &'a str, state: &'a str, replies: &'a [&'a str]) -> NewTopic<'a> {
    NewTopic {
        category: CATEGORY,
        author: "mt-ann",
        kind: "question",
        title,
        language: "en",
        state,
        text: "The first text",
        replies,
    }
}

fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or("")
}

/// Every request of the staff area, refused in the same way to those who are not staff.
#[tokio::test]
async fn only_staff_with_the_second_step() {
    let Some(lab) = ready().await else { return };
    let requests = [
        (Method::GET, "/api/staff/overview", "moderator"),
        (Method::GET, "/api/staff/reviews", "moderator"),
        (Method::POST, "/api/staff/reviews/1", "moderator"),
        (Method::GET, "/api/staff/reports", "moderator"),
        (Method::POST, "/api/staff/reports/1", "moderator"),
        (Method::GET, "/api/staff/members", "moderator"),
        (Method::GET, "/api/staff/members/mt-ann", "moderator"),
        (
            Method::POST,
            "/api/staff/members/mt-ann/sanctions",
            "moderator",
        ),
        (Method::PUT, "/api/staff/members/mt-ann/role", "admin"),
        (Method::POST, "/api/staff/sanctions/1/lift", "moderator"),
        (Method::GET, "/api/staff/topics/1", "moderator"),
        (Method::PATCH, "/api/staff/topics/1", "moderator"),
        (Method::POST, "/api/staff/topics/1/move", "moderator"),
        (Method::POST, "/api/staff/topics/1/merge", "moderator"),
        (Method::POST, "/api/staff/topics/1/split", "moderator"),
        (Method::GET, "/api/staff/categories", "moderator"),
        (Method::POST, "/api/staff/categories", "admin"),
        (Method::PUT, "/api/staff/categories/order", "admin"),
        (Method::PUT, "/api/staff/categories/1", "admin"),
        (Method::PUT, "/api/staff/categories/1/archived", "admin"),
        (Method::GET, "/api/staff/tags", "moderator"),
        (Method::PUT, "/api/staff/tags/x/name", "moderator"),
        (Method::PUT, "/api/staff/tags/x/blocked", "moderator"),
        (Method::GET, "/api/staff/words", "moderator"),
        (Method::POST, "/api/staff/words", "moderator"),
        (Method::DELETE, "/api/staff/words/1", "moderator"),
        (Method::GET, "/api/staff/settings", "admin"),
        (Method::PUT, "/api/staff/settings/trust", "admin"),
        (Method::GET, "/api/staff/audit", "moderator"),
        (Method::GET, "/api/staff/addresses", "moderator"),
        (Method::POST, "/api/staff/addresses/x/lift", "moderator"),
        (Method::GET, "/api/staff/posts/1/address", "moderator"),
        (Method::POST, "/api/staff/posts/1/address", "moderator"),
    ];
    for (method, path, needs) in requests {
        // An empty body: a refusal must come before the request is even read.
        let ask = async |who| {
            let (status, body) = lab.send(who, method.clone(), path, None).await;
            let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            (status, code(&body).to_string())
        };
        let what = format!("{method} {path}");
        assert_eq!(ask(VISITOR).await.1, "sign_in_required", "{what}");
        assert_eq!(ask(staff("mt-ann")).await.1, "not_allowed", "{what}");
        let expected = if needs == "admin" {
            "not_allowed"
        } else {
            "mfa_required"
        };
        assert_eq!(ask(member("mt-mod")).await.1, expected, "{what}");
        assert_eq!(ask(member("mt-boss")).await.1, "mfa_required", "{what}");
        let (_, moderator) = ask(staff("mt-mod")).await;
        assert_eq!(
            moderator == "not_allowed",
            needs == "admin",
            "{what}: {moderator}"
        );
        let (status, boss) = ask(staff("mt-boss")).await;
        assert_ne!(boss, "not_allowed", "{what}");
        assert_ne!(status, StatusCode::SERVICE_UNAVAILABLE, "{what}");
    }
}

#[tokio::test]
async fn the_pages_do_not_exist_for_others() {
    let Some(lab) = ready().await else { return };
    let page = async |who, path| lab.send(who, Method::GET, path, None).await;
    for who in [VISITOR, staff("mt-ann")] {
        for path in ["/staff", "/staff/reviews", "/staff/settings"] {
            assert_eq!(page(who, path).await.0, StatusCode::NOT_FOUND, "{path}");
        }
    }
    let (status, html) = page(staff("mt-mod"), "/staff/reviews").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("data-name=\"StaffArea\"") && html.contains("reviews"),
        "{html}"
    );
    assert!(html.contains("noindex"));
    assert_eq!(
        page(staff("mt-mod"), "/staff/settings").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        page(staff("mt-boss"), "/staff/settings").await.0,
        StatusCode::OK
    );
    assert_eq!(
        page(staff("mt-boss"), "/staff/nothing").await.0,
        StatusCode::NOT_FOUND
    );
    // Without the second step: an explanation, and no island that would only show errors.
    let (status, html) = page(member("mt-mod"), "/staff").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!html.contains("StaffArea"));
    assert!(html.contains("https://dash.kmerhosting.com/?view=account-security"));
    assert!(html.contains("kf-notice") && html.contains("/auth/start?return_to=%2Fstaff"));
    // A page that does not exist: the same block, with two ways out.
    let (_, html) = page(VISITOR, "/staff").await;
    assert!(html.contains("kf-notice") && html.contains("href=\"/search\""));
}

#[tokio::test]
async fn a_review_from_the_queue_to_the_author() {
    let Some(lab) = ready().await else { return };
    let moderator = staff("mt-mod");
    let first = lab
        .topic(topic("A held question to approve", "held", &[]))
        .await;
    let second = lab
        .topic(topic("A held question to reject", "held", &[]))
        .await;
    let (good, bad) = (lab.post_id(first, 1).await, lab.post_id(second, 1).await);
    sqlx::query("update forum.members set avatar_path = 'key/96.webp' where handle = 'mt-ann'")
        .execute(&lab.owner)
        .await
        .unwrap();

    let (status, queue) = lab.get(moderator, "/api/staff/reviews").await;
    assert_eq!(status, StatusCode::OK);
    let item = queue["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["post"]["id"] == good)
        .expect("the post waits")
        .clone();
    assert_eq!(item["reasons"], json!(["first_posts"]));
    assert_eq!(item["author"]["avatar"], "/media/key/96.webp");
    assert!(item["author"].get("avatarPath").is_none());
    assert_eq!(item["post"]["topic"]["title"], "A held question to approve");
    assert!(queue["total"].as_i64().unwrap() >= 2);

    let review = |post: i64| format!("/api/staff/reviews/{post}");
    let (status, _) = lab
        .post(moderator, &review(good), json!({ "decision": "approve" }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = lab
        .post(moderator, &review(good), json!({ "decision": "approve" }))
        .await;
    assert_eq!((status, code(&body)), (StatusCode::CONFLICT, "conflict"));
    let (status, body) = lab
        .post(moderator, &review(bad), json!({ "decision": "reject" }))
        .await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::BAD_REQUEST, "reason_required")
    );
    let (status, _) = lab
        .post(
            moderator,
            &review(bad),
            json!({ "decision": "reject", "reason": "Advertising" }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = lab
        .post(moderator, &review(bad), json!({ "decision": "burn" }))
        .await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, "invalid"));
    let (status, _) = lab
        .post(
            moderator,
            "/api/staff/reviews/abc",
            json!({ "decision": "approve" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let states: Vec<String> =
        sqlx::query_scalar("select state from forum.topics where id = any ($1) order by id")
            .bind([first, second])
            .fetch_all(&lab.owner)
            .await
            .unwrap();
    assert_eq!(states, ["published", "held"]);
    let told: Vec<(String, Value)> = sqlx::query_as(
        "select kind, data from forum.notifications where post_id = any ($1) order by post_id",
    )
    .bind([good, bad])
    .fetch_all(&lab.owner)
    .await
    .unwrap();
    assert_eq!(told[0].0, "post_approved");
    assert_eq!(
        told[1],
        ("post_rejected".into(), json!({ "reason": "Advertising" }))
    );
}

#[tokio::test]
async fn reports_and_the_audit_log() {
    let Some(lab) = ready().await else { return };
    let id = lab
        .topic(topic(
            "A question with a bad reply",
            "published",
            &["Buy followers"],
        ))
        .await;
    let post = lab.post_id(id, 2).await;
    let report = json!({ "postId": post, "reason": "spam", "note": "An advert" });
    assert_eq!(
        code(&lab.post(VISITOR, "/api/reports", report.clone()).await.1),
        "sign_in_required"
    );
    assert_eq!(
        code(
            &lab.post(member("mt-ann"), "/api/reports", report.clone())
                .await
                .1
        ),
        "own_content"
    );
    assert_eq!(
        lab.post(member("mt-bob"), "/api/reports", report).await.0,
        StatusCode::NO_CONTENT
    );

    let (_, list) = lab.get(staff("mt-mod"), "/api/staff/reports").await;
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["post"]["id"] == post)
        .unwrap();
    assert_eq!(item["reports"][0]["reporter"], "mt-bob");
    assert_eq!(item["reports"][0]["note"], "An advert");
    let (status, _) = lab
        .post(
            staff("mt-mod"),
            &format!("/api/staff/reports/{post}"),
            json!({ "decision": "resolve", "remove": true, "reason": "Advertising" }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let state: String = sqlx::query_scalar("select state from forum.posts where id = $1")
        .bind(post)
        .fetch_one(&lab.owner)
        .await
        .unwrap();
    assert_eq!(state, "deleted");

    let (_, log) = lab
        .get(
            staff("mt-mod"),
            &format!("/api/staff/audit?targetType=post&targetId={post}"),
        )
        .await;
    assert_eq!(log[0]["action"], "report.resolve");
    assert_eq!(log[0]["actor"], "mt-mod");
    assert_eq!(log[0]["reason"], "Advertising");
    assert_eq!(log[0]["post"], json!({ "topicId": id, "position": 2 }));
    let (_, log) = lab
        .get(staff("mt-mod"), "/api/staff/audit?actor=nobody-here")
        .await;
    assert_eq!(log, json!([]));
}

#[tokio::test]
async fn members_and_sanctions() {
    let Some(lab) = ready().await else { return };
    lab.people(
        CATEGORY,
        &[("mt-sanction", "member", 1), ("mt-mod2", "moderator", 4)],
    )
    .await;
    let (_, found) = lab
        .get(staff("mt-mod"), "/api/staff/members?q=MT-SANC")
        .await;
    assert_eq!(found["items"][0]["handle"], "mt-sanction");
    // "%" and "_" are letters, not wildcards.
    let (_, found) = lab.get(staff("mt-mod"), "/api/staff/members?q=mt%25").await;
    assert_eq!(found["total"], 0);

    let path = "/api/staff/members/mt-sanction/sanctions";
    let (status, body) = lab
        .post(
            staff("mt-mod"),
            path,
            json!({ "kind": "suspension", "days": 0, "reason": "Insults" }),
        )
        .await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, "invalid"));
    let (status, _) = lab
        .post(
            staff("mt-mod"),
            path,
            json!({ "kind": "suspension", "days": 7, "reason": "Insults" }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = lab
        .post(
            staff("mt-mod"),
            "/api/staff/members/mt-mod2/sanctions",
            json!({ "kind": "ban", "reason": "No" }),
        )
        .await;
    assert_eq!(code(&body), "reason_required");
    let (_, body) = lab
        .post(
            staff("mt-mod"),
            "/api/staff/members/mt-mod2/sanctions",
            json!({ "kind": "ban", "reason": "Because" }),
        )
        .await;
    assert_eq!(code(&body), "not_allowed");

    let (_, profile) = lab
        .get(staff("mt-mod"), "/api/staff/members/mt-sanction")
        .await;
    assert_eq!(profile["state"], "suspended");
    assert_eq!(profile["sanctions"][0]["reason"], "Insults");
    assert_eq!(profile["canSanction"], true);
    assert_eq!(profile["canSetRole"], false);
    // Nothing that names the KmerHosting account.
    let account: String = sqlx::query_scalar(
        "select account_id::text from forum.members where handle = 'mt-sanction'",
    )
    .fetch_one(&lab.owner)
    .await
    .unwrap();
    let text = profile.to_string();
    assert!(
        !text.contains(&account) && !text.contains("account") && !text.contains('@'),
        "{text}"
    );

    let sanction = profile["sanctions"][0]["id"].as_i64().unwrap();
    let (status, _) = lab
        .post(
            staff("mt-mod"),
            &format!("/api/staff/sanctions/{sanction}/lift"),
            json!({ "reason": "Apologised" }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = lab
        .send(
            staff("mt-boss"),
            Method::PUT,
            "/api/staff/members/mt-sanction/role",
            Some(json!({ "role": "moderator" })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, profile) = lab
        .get(staff("mt-boss"), "/api/staff/members/mt-sanction")
        .await;
    assert_eq!(
        (&profile["state"], &profile["role"]),
        (&json!("active"), &json!("moderator"))
    );
}

#[tokio::test]
async fn topic_tools() {
    let Some(lab) = ready().await else { return };
    let from = lab
        .topic(topic(
            "The same question twice",
            "published",
            &["One", "Two", "Three"],
        ))
        .await;
    let into = lab
        .topic(topic("The first of the questions", "published", &["Zero"]))
        .await;
    let moderator = staff("mt-mod");
    let (status, split) = lab
        .post(moderator, &format!("/api/staff/topics/{from}/split"), json!({ "positions": [3, 4], "title": "  Another   subject ", "category": CATEGORY, "kind": "discussion" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{split}");
    let new = split["id"].as_i64().unwrap();
    assert_eq!(split["url"], format!("/topics/{new}/another-subject"));
    let (_, topic) = lab
        .get(moderator, &format!("/api/staff/topics/{new}"))
        .await;
    assert_eq!(topic["title"], "Another subject");
    assert_eq!(topic["posts"].as_array().unwrap().len(), 2);
    assert_eq!(topic["posts"][0]["excerpt"], "Two");

    let (status, merged) = lab
        .post(
            moderator,
            &format!("/api/staff/topics/{from}/merge"),
            json!({ "into": into }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(merged["url"], format!("/topics/{into}/test"));
    let (_, topic) = lab
        .get(moderator, &format!("/api/staff/topics/{into}"))
        .await;
    let positions: Vec<i64> = topic["posts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|post| post["position"].as_i64().unwrap())
        .collect();
    assert_eq!(positions, [1, 2, 3, 4]);

    let (status, _) = lab
        .send(
            moderator,
            Method::PATCH,
            &format!("/api/staff/topics/{into}"),
            Some(json!({ "pinned": true })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, topic) = lab
        .get(moderator, &format!("/api/staff/topics/{into}"))
        .await;
    assert_eq!(
        (&topic["pinned"], &topic["locked"]),
        (&json!(true), &json!(false))
    );
    let (status, _) = lab.get(moderator, "/api/staff/topics/999999999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn administration() {
    let Some(lab) = ready().await else { return };
    let boss = staff("mt-boss");
    lab.sql("delete from forum.categories where slug = 'mt-new'; delete from forum.word_rules where pattern = 'mt casino'; insert into forum.tags (slug) values ('mt-tag') on conflict do nothing").await;
    let category = json!({ "slug": "mt-new", "name": "New", "description": "", "icon": "Forum", "parent": CATEGORY, "topicKinds": ["question"], "postRole": "member", "docsUrl": null, "prefersSupport": false });
    let (status, created) = lab
        .post(boss, "/api/staff/categories", category.clone())
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["parent"], CATEGORY);
    let (status, _) = lab.post(boss, "/api/staff/categories", category).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let id = created["id"].as_i64().unwrap();
    let (status, _) = lab
        .send(
            boss,
            Method::PUT,
            &format!("/api/staff/categories/{id}/archived"),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, word) = lab
        .post(
            staff("mt-mod"),
            "/api/staff/words",
            json!({ "pattern": "MT Casino", "match": "contains", "action": "hold" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = lab
        .send(
            staff("mt-mod"),
            Method::DELETE,
            &format!("/api/staff/words/{}", word["id"]),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = lab
        .send(
            boss,
            Method::PUT,
            "/api/staff/settings/first_posts_to_review",
            Some(json!({ "value": 3 })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, settings) = lab.get(boss, "/api/staff/settings").await;
    assert_eq!(settings["first_posts_to_review"], 3);
    let (status, _) = lab
        .send(
            boss,
            Method::PUT,
            "/api/staff/settings/first_posts_to_review",
            Some(json!({ "value": "many" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    lab.sql("update forum.settings set value = '2' where key = 'first_posts_to_review'")
        .await;

    let (status, _) = lab
        .send(
            staff("mt-mod"),
            Method::PUT,
            "/api/staff/tags/mt-tag/blocked",
            Some(json!({ "blocked": true })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, tags) = lab.get(staff("mt-mod"), "/api/staff/tags?q=mt-tag").await;
    assert_eq!(tags["items"][0]["blocked"], true);
    let (_, overview) = lab.get(staff("mt-mod"), "/api/staff/overview").await;
    assert_eq!(overview["days"].as_array().unwrap().len(), 30);
    forum::moderation::close_day(&lab.state).await.unwrap();
}
