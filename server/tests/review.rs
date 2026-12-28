//! What crosses the parts: addresses, kept answers, and what stays of a banned member.
//! `db/test/reset.sh forum_x && FORUM_TEST_DB=forum_x cargo test --test review`.

mod common;

use common::{location, site};
use reqwest::Method;
use serde_json::json;

#[tokio::test]
async fn no_address_leads_to_another_site() {
    let Some(site) = site(&[]).await else { return };
    for (path, expected) in [
        ("/en//evil.example", "/en/evil.example"),
        ("/zh//evil.example/x?a=//b", "/zh/evil.example/x?a=//b"),
        ("/fr//evil.example", "/fr/evil.example"),
        ("//evil.example//", "/evil.example"),
        ("//", "/"),
        ("/en/evil.example", "/evil.example"),
    ] {
        let url = format!("{}{path}", site.base);
        let response = site.http.get(url).send().await.unwrap();
        assert_eq!(response.status(), 308, "{path}");
        assert_eq!(location(&response), expected, "{path}");
    }
}

#[tokio::test]
async fn answers_of_the_api_are_not_kept() {
    let Some(site) = site(&[]).await else { return };
    let (_, browser, _) = site.member().await;
    for path in [
        "/api/drafts",
        "/api/topics?bookmarked=1",
        "/api/mentions?q=a",
    ] {
        let response = site
            .request(Method::GET, path)
            .header("cookie", &browser.cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "{path}");
        assert_eq!(response.headers()["cache-control"], "no-store", "{path}");
    }
}

#[tokio::test]
async fn staff_and_banned_members() {
    let Some(site) = site(&[]).await else { return };
    let (boss, boss_browser, boss_handle) = site.member().await;
    let (moderator, _, _) = site.member().await;
    let (_, bad_browser, bad) = site.member().await;
    site.sql(
        "update public.dashboard_users set role = 'admin' where id = $1",
        boss.id,
    )
    .await;
    site.sql(
        "update forum.members set role = 'moderator' where account_id = $1",
        moderator.id,
    )
    .await;
    // The role follows at the next write.
    let (status, _) = site
        .api(&boss_browser, Method::POST, "/me/rules", None)
        .await;
    assert_eq!(status, 204);
    let staff = site.sign_in_with(moderator, "aal2").await;

    let settings =
        json!({"bio": "Cheap pills here", "digest": "off", "mutedKinds": [], "topicLanguages": []});
    let (status, answer) = site
        .api(&bad_browser, Method::PUT, "/me/settings", Some(settings))
        .await;
    assert_eq!(status, 200, "{answer}");
    let bio_is_public = || async {
        // Signed in, so that no kept page answers.
        let page = site
            .request(Method::GET, &format!("/u/{bad}"))
            .header("cookie", &boss_browser.cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(page.status(), 200);
        page.text().await.unwrap().contains("Cheap pills")
    };
    assert!(bio_is_public().await);
    let ban = json!({"kind": "ban", "reason": "Advertising"});
    let (status, answer) = site
        .api(
            &staff,
            Method::POST,
            &format!("/staff/members/{bad}/sanctions"),
            Some(ban),
        )
        .await;
    assert_eq!(status, 204, "{answer}");
    // The administrator signed in without the second step: a member like the others.
    assert!(!bio_is_public().await);
    let (_, member) = site
        .api(&staff, Method::GET, &format!("/staff/members/{bad}"), None)
        .await;
    assert_eq!(member["bio"], "Cheap pills here");

    // The text of an administrator is not a moderator's to change.
    let topic: i64 = sqlx::query_scalar(
        "with t as (insert into forum.topics (category_id, author_id, title, slug) select c.id, m.id, 'A title', 'a-title'
           from forum.categories c, forum.members m where c.slug = 'vps' and m.handle = $1 returning id, author_id)
         insert into forum.posts (topic_id, author_id, position, body_md, body_html) select id, author_id, 1, 'x', '<p>x</p>' from t returning topic_id",
    )
    .bind(&boss_handle)
    .fetch_one(&site.admin)
    .await
    .unwrap();
    let (_, seen) = site
        .api(&staff, Method::GET, &format!("/topics/{topic}"), None)
        .await;
    let post = &seen["posts"][0];
    assert_eq!(
        (&post["can"]["edit"], &post["can"]["delete"]),
        (&json!(false), &json!(true))
    );
    let (status, answer) = site
        .api(
            &staff,
            Method::PATCH,
            &format!("/posts/{}", post["id"]),
            Some(json!({"body": "Something else"})),
        )
        .await;
    assert_eq!(
        (status.as_u16(), &answer["error"]["code"]),
        (403, &json!("not_allowed"))
    );
}
