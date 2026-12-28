//! The sign-in and the sessions, over HTTP, with the local test database.

mod common;

use axum::http::StatusCode;
use common::*;
use forum::auth::code::{self, Claims};
use reqwest::Method;
use serde_json::json;
use sha2::{Digest, Sha256};

#[tokio::test]
async fn signs_in_then_chooses_a_name() {
    let Some(site) = site(&[]).await else { return };
    let account = site.account().await;
    let response = site
        .request(Method::GET, "/auth/start?return_to=/fr/c/vps?page=2")
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    let cookie = &set_cookies(&response)[0];
    assert!(cookie.starts_with("__Host-kf_flow="));
    for part in ["; Path=/;", "; HttpOnly", "; Secure", "; SameSite=Lax"] {
        assert!(cookie.contains(part), "{cookie}");
    }
    assert!(!cookie.contains("Domain"));
    // Nothing secret goes to the dashboard: the challenge, not the verifier.
    let flow = site.start("/fr/c/vps?page=2").await;
    assert_eq!(flow.challenge.len(), 43);

    let sealed = code::seal(&KEY, &site.claims(account, &flow));
    let response = site.callback(&sealed, &flow.state, &flow.cookie).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        location(&response),
        "/fr/welcome?return_to=%2Ffr%2Fc%2Fvps%3Fpage%3D2"
    );
    let cookies = set_cookies(&response);
    let session = cookies
        .iter()
        .find(|cookie| cookie.starts_with("__Host-kf_session="))
        .unwrap();
    for part in ["; Path=/;", "; HttpOnly", "; Secure", "; SameSite=Lax"] {
        assert!(session.contains(part), "{session}");
    }
    assert!(!session.contains("Domain"));
    // The state cannot be used again.
    assert!(
        cookies
            .iter()
            .any(|cookie| cookie.starts_with("__Host-kf_flow=; Path=/; Max-Age=0"))
    );

    // The database has the hash of the cookie only.
    let cookie = session_cookie(&response).unwrap();
    let secret = {
        use base64::Engine;
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(cookie.split_once('=').unwrap().1)
            .unwrap()
    };
    let (stored, days): (Vec<u8>, f64) = sqlx::query_as(
        "select token_hash, extract(epoch from expires_at - now())::float8 / 86400 from forum.sessions where account_id = $1",
    )
    .bind(account.id)
    .fetch_one(&site.admin)
    .await
    .unwrap();
    assert_eq!(stored, Sha256::digest(&secret).to_vec());
    assert!(days > 6.9 && days <= 7.0);

    let viewer = site.viewer(&cookie).await;
    assert_eq!(
        (&viewer["signedIn"], &viewer["member"]),
        (&json!(true), &json!(null))
    );
    let browser = Browser {
        csrf: viewer["csrf"].as_str().unwrap().into(),
        cookie,
    };
    let name = format!("Anna-{}", &account.id.simple().to_string()[..8]);
    let (_, answer) = site
        .api(
            &browser,
            Method::GET,
            &format!("/auth/handle?name={name}"),
            None,
        )
        .await;
    assert_eq!(answer, json!({"available": true, "code": null}));
    let welcome = |handle: &str, accept: bool| {
        Some(json!({"handle": handle, "acceptRules": accept, "returnTo": "/fr/c/vps?page=2"}))
    };
    let (status, _) = site
        .api(
            &browser,
            Method::POST,
            "/auth/welcome",
            welcome(&name, false),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, answer) = site
        .api(
            &browser,
            Method::POST,
            "/auth/welcome",
            welcome(&name, true),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer, json!({"handle": name, "next": "/fr/c/vps?page=2"}));
    let (status, _) = site
        .api(
            &browser,
            Method::POST,
            "/auth/welcome",
            welcome("another-name", true),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let member = &site.viewer(&browser.cookie).await["member"];
    assert_eq!(member["handle"], json!(name));
    assert_eq!(member["rulesAccepted"], json!(true));

    // The next sign-in goes straight to the page.
    let flow = site.start("/topics/1/a").await;
    let sealed = code::seal(&KEY, &site.claims(account, &flow));
    let response = site.callback(&sealed, &flow.state, &flow.cookie).await;
    assert_eq!(location(&response), "/topics/1/a");
}

#[tokio::test]
async fn refuses_every_wrong_code() {
    let Some(site) = site(&[]).await else { return };
    let account = site.account().await;
    let flow = site.start("/").await;
    let other = site.start("/").await;
    let good = site.claims(account, &flow);
    let now = good.iat;
    let sealed = |claims: &Claims| code::seal(&KEY, claims);
    let mut tampered = sealed(&good);
    let last = tampered.pop().unwrap();
    tampered.push(if last == 'A' { 'B' } else { 'A' });
    let mut half = sealed(&good);
    half.replace_range(20..21, if &half[20..21] == "x" { "y" } else { "x" });
    let expired = Claims {
        iat: now - 120,
        exp: now - 60,
        ..good.clone()
    };
    let long = Claims {
        exp: now + 3600,
        ..good.clone()
    };
    for (what, code, state, cookie) in [
        ("another state", sealed(&good), &other.state, &flow.cookie),
        ("no cookie", sealed(&good), &flow.state, &String::new()),
        ("no state", sealed(&good), &String::new(), &flow.cookie),
        // The code of one browser given to another one: right state, wrong verifier.
        (
            "another verifier",
            sealed(&good),
            &other.state,
            &other.cookie,
        ),
        ("expired", sealed(&expired), &flow.state, &flow.cookie),
        ("too long a life", sealed(&long), &flow.state, &flow.cookie),
        ("changed", half, &flow.state, &flow.cookie),
        (
            "another key",
            code::seal(&[1; 32], &good),
            &flow.state,
            &flow.cookie,
        ),
        ("not a code", "abc".into(), &flow.state, &flow.cookie),
    ] {
        let response = site.callback(&code, state, cookie).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{what}");
        assert_eq!(session_cookie(&response), None, "{what}");
    }
    let sessions: i64 =
        sqlx::query_scalar("select count(*) from forum.sessions where account_id = $1")
            .bind(account.id)
            .fetch_one(&site.admin)
            .await
            .unwrap();
    assert_eq!(sessions, 0);

    // Used once, then refused, even by the same browser.
    let code = sealed(&good);
    let first = site.callback(&code, &flow.state, &flow.cookie).await;
    assert!(session_cookie(&first).is_some());
    let again = site.callback(&code, &flow.state, &flow.cookie).await;
    assert_eq!(again.status(), StatusCode::BAD_REQUEST);
    assert_eq!(session_cookie(&again), None);
}

#[tokio::test]
async fn refuses_accounts_that_may_not_come_in() {
    let Some(site) = site(&[]).await else { return };
    for (change, status) in [
        (
            "update public.dashboard_users set status = 'suspended' where id = $1",
            403,
        ),
        (
            "update public.dashboard_users set email_verified_at = null where id = $1",
            403,
        ),
        ("delete from public.dashboard_users where id = $1", 403),
        ("delete from auth.sessions where user_id = $1", 401),
        (
            "update auth.sessions set not_after = now() - interval '1 second' where user_id = $1",
            401,
        ),
        (
            "update auth.sessions set created_at = now() - interval '8 days' where user_id = $1",
            401,
        ),
        (
            "insert into forum.members (account_id, handle, state) values ($1, 'x' || left(replace($1::text, '-', ''), 20), 'banned')",
            403,
        ),
    ] {
        let account = site.account().await;
        site.sql(change, account.id).await;
        let flow = site.start("/").await;
        let sealed = code::seal(&KEY, &site.claims(account, &flow));
        let response = site.callback(&sealed, &flow.state, &flow.cookie).await;
        assert_eq!(response.status().as_u16(), status, "{change}");
        assert_eq!(session_cookie(&response), None, "{change}");
    }
    // The session of somebody else does not vouch for this account.
    let (one, two) = (site.account().await, site.account().await);
    let flow = site.start("/").await;
    let claims = Claims {
        sid: two.session,
        ..site.claims(one, &flow)
    };
    let response = site
        .callback(&code::seal(&KEY, &claims), &flow.state, &flow.cookie)
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_forum_session_never_outlives_the_account() {
    let Some(site) = site(&[]).await else { return };
    for change in [
        "update public.dashboard_users set status = 'suspended' where id = $1",
        "delete from auth.sessions where user_id = $1",
    ] {
        let (account, browser, _) = site.member().await;
        let (status, _) = site.api(&browser, Method::POST, "/me/rules", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        site.sql(change, account.id).await;
        // A page may still be shown for a minute, but nothing can be written.
        assert_eq!(site.viewer(&browser.cookie).await["signedIn"], json!(true));
        let (status, answer) = site.api(&browser, Method::POST, "/me/rules", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{change}");
        assert_eq!(answer["error"]["code"], "sign_in_required");
        assert_eq!(site.viewer(&browser.cookie).await["signedIn"], json!(false));
    }
    // Changes made in the forum count at once, for reading too.
    for change in [
        "update forum.members set state = 'banned' where account_id = $1",
        "update forum.sessions set expires_at = now() where account_id = $1",
        "update forum.sessions set last_seen_at = now() - interval '25 hours' where account_id = $1",
    ] {
        let (account, browser, _) = site.member().await;
        site.sql(change, account.id).await;
        assert_eq!(
            site.viewer(&browser.cookie).await["signedIn"],
            json!(false),
            "{change}"
        );
    }
    let (account, browser, _) = site.member().await;
    site.sql(
        "update forum.members set state = 'suspended' where account_id = $1",
        account.id,
    )
    .await;
    assert_eq!(
        site.viewer(&browser.cookie).await["member"]["suspended"],
        json!(true)
    );
}

#[tokio::test]
async fn a_forum_session_ends_with_the_dashboard_session() {
    let Some(site) = site(&[]).await else { return };
    let account = site.account().await;
    site.sql(
        "update auth.sessions set created_at = now() - interval '6 days' where user_id = $1",
        account.id,
    )
    .await;
    site.sign_in(account).await;
    let hours: f64 = sqlx::query_scalar(
        "select extract(epoch from expires_at - now())::float8 / 3600 from forum.sessions where account_id = $1",
    )
    .bind(account.id)
    .fetch_one(&site.admin)
    .await
    .unwrap();
    assert!((23.9..=24.0).contains(&hours), "{hours}");
}

#[tokio::test]
async fn a_new_session_at_every_sign_in() {
    let Some(site) = site(&[]).await else { return };
    let account = site.account().await;
    // A cookie put in the browser by somebody else.
    let planted = format!("__Host-kf_session={}", "A".repeat(43));
    let flow = site.start("/").await;
    let sealed = code::seal(&KEY, &site.claims(account, &flow));
    let response = site
        .callback(&sealed, &flow.state, &format!("{}; {planted}", flow.cookie))
        .await;
    let first = session_cookie(&response).unwrap();
    assert_ne!(first, planted);
    assert_eq!(site.viewer(&planted).await["signedIn"], json!(false));
    assert_eq!(site.viewer(&first).await["signedIn"], json!(true));
    // Signing in again from this browser replaces its session.
    let flow = site.start("/").await;
    let sealed = code::seal(&KEY, &site.claims(account, &flow));
    let response = site
        .callback(&sealed, &flow.state, &format!("{}; {first}", flow.cookie))
        .await;
    let second = session_cookie(&response).unwrap();
    assert_ne!(first, second);
    assert_eq!(site.viewer(&first).await["signedIn"], json!(false));

    let csrf = site.viewer(&second).await["csrf"]
        .as_str()
        .unwrap()
        .to_string();
    let browser = Browser {
        cookie: second,
        csrf,
    };
    let (status, _) = site
        .api(&browser, Method::POST, "/auth/sign-out", None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(site.viewer(&browser.cookie).await["signedIn"], json!(false));
}

#[tokio::test]
async fn writes_need_the_origin_and_the_token() {
    let Some(site) = site(&[]).await else { return };
    let (_, browser, _) = site.member().await;
    for (origin, token, code) in [
        (None, Some(browser.csrf.as_str()), "bad_origin"),
        (
            Some("https://dash.test"),
            Some(browser.csrf.as_str()),
            "bad_origin",
        ),
        (
            Some("https://evil.example"),
            Some(browser.csrf.as_str()),
            "bad_origin",
        ),
        (Some("null"), Some(browser.csrf.as_str()), "bad_origin"),
        (Some(ORIGIN), None, "page_expired"),
        (Some(ORIGIN), Some("wrong"), "page_expired"),
    ] {
        for (method, path) in [
            (Method::POST, "/api/me/rules"),
            (Method::PUT, "/api/me/settings"),
            (Method::POST, "/api/auth/sign-out"),
        ] {
            let mut request = site.request(method, path).header("cookie", &browser.cookie);
            if let Some(origin) = origin {
                request = request.header("origin", origin);
            }
            if let Some(token) = token {
                request = request.header("x-csrf-token", token);
            }
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            let body: serde_json::Value = response.json().await.unwrap();
            assert_eq!(body["error"]["code"], code, "{origin:?} {token:?} {path}");
        }
    }
    assert_eq!(site.viewer(&browser.cookie).await["signedIn"], json!(true));
}

#[tokio::test]
async fn never_leaves_the_site() {
    let Some(site) = site(&[]).await else { return };
    let (account, _, _) = site.member().await;
    for bad in [
        "https://evil.example/",
        "//evil.example",
        "/\\evil.example",
        "/\t/evil.example",
        "/%0d%0aLocation: https://evil.example\r\nX: y",
        "javascript:alert(1)",
        "/a//evil.example",
    ] {
        let flow = site.start(bad).await;
        let sealed = code::seal(&KEY, &site.claims(account, &flow));
        let response = site.callback(&sealed, &flow.state, &flow.cookie).await;
        assert_eq!(location(&response), "/", "{bad:?}");
    }
    // The cookie is not believed either.
    let flow = site.start("/").await;
    let changed = {
        use base64::Engine;
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let (name, value) = flow.cookie.split_once('=').unwrap();
        let mut value: serde_json::Value =
            serde_json::from_slice(&engine.decode(value).unwrap()).unwrap();
        value["return_to"] = json!("//evil.example");
        format!("{name}={}", engine.encode(value.to_string()))
    };
    let sealed = code::seal(&KEY, &site.claims(account, &flow));
    let response = site.callback(&sealed, &flow.state, &changed).await;
    assert_eq!(location(&response), "/");
}

#[tokio::test]
async fn names_are_unique_and_not_the_company() {
    let Some(site) = site(&[]).await else { return };
    let (_, _, taken) = site.member().await;
    let account = site.account().await;
    let browser = site.sign_in(account).await;
    let welcome = |handle: &str| Some(json!({"handle": handle, "acceptRules": true}));
    for (handle, code) in [
        (taken.to_uppercase().as_str(), "handle_taken"),
        ("Admin", "handle_reserved"),
        ("KmerH0sting_Help", "handle_reserved"),
        ("joe-moderator", "handle_reserved"),
        ("OfficiaI", "handle_reserved"),
        ("ab", "handle_invalid"),
        ("-abc", "handle_invalid"),
        ("a b c", "handle_invalid"),
        ("аdmin", "handle_invalid"), // Cyrillic a
    ] {
        let (_, answer) = site
            .api(&browser, Method::POST, "/auth/welcome", welcome(handle))
            .await;
        assert_eq!(answer["error"]["code"], code, "{handle}");
        let name: String = form_urlencoded::byte_serialize(handle.as_bytes()).collect();
        let (_, answer) = site
            .api(
                &browser,
                Method::GET,
                &format!("/auth/handle?name={name}"),
                None,
            )
            .await;
        assert_eq!(
            answer,
            json!({"available": false, "code": code}),
            "{handle}"
        );
    }
    // Two people, one name, at the same moment.
    let other = site.sign_in(site.account().await).await;
    let name = format!("race{}", &account.id.simple().to_string()[..10]);
    let (one, two) = tokio::join!(
        site.api(&browser, Method::POST, "/auth/welcome", welcome(&name)),
        site.api(&other, Method::POST, "/auth/welcome", welcome(&name)),
    );
    let mut statuses = [one.0.as_u16(), two.0.as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    // A visitor cannot ask.
    let nobody = Browser {
        cookie: String::new(),
        csrf: String::new(),
    };
    let (status, _) = site
        .api(&nobody, Method::GET, "/auth/handle?name=anna", None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn administrators_are_those_of_the_dashboard() {
    let Some(site) = site(&[]).await else { return };
    let role = |browser: Browser| {
        let site = &site;
        async move { site.viewer(&browser.cookie).await["member"]["role"].clone() }
    };
    let (account, _, _) = site.member().await;
    site.sql(
        "update public.dashboard_users set role = 'admin' where id = $1",
        account.id,
    )
    .await;
    assert_eq!(role(site.sign_in(account).await).await, "admin");
    site.sql(
        "update public.dashboard_users set role = 'customer' where id = $1",
        account.id,
    )
    .await;
    assert_eq!(role(site.sign_in(account).await).await, "member");
    // A moderator is named in the forum and stays one.
    site.sql(
        "update forum.members set role = 'moderator' where account_id = $1",
        account.id,
    )
    .await;
    assert_eq!(role(site.sign_in(account).await).await, "moderator");
}

#[tokio::test]
async fn settings_are_the_members_own() {
    let Some(site) = site(&[]).await else { return };
    let (account, browser, _) = site.member().await;
    let settings = |bio: &str, digest: &str, kinds: &[&str], languages: &[&str]| {
        Some(
            json!({"bio": bio, "avatar": "ignored", "digest": digest, "mutedKinds": kinds, "topicLanguages": languages}),
        )
    };
    let (_, answer) = site.api(&browser, Method::GET, "/me/settings", None).await;
    assert_eq!(
        answer,
        json!({"bio": "", "avatar": null, "digest": "off", "mutedKinds": [], "topicLanguages": []})
    );
    let (status, answer) = site
        .api(
            &browser,
            Method::PUT,
            "/me/settings",
            settings(
                " I run a small shop. ",
                "weekly",
                &["vote", "vote"],
                &["fr", "en"],
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        answer,
        json!({"bio": "I run a small shop.", "avatar": null, "digest": "weekly", "mutedKinds": ["vote"], "topicLanguages": ["en", "fr"]})
    );
    for (body, code) in [
        (settings(&"a".repeat(501), "off", &[], &[]), "invalid"),
        (settings("", "hourly", &[], &[]), "invalid"),
        (settings("", "off", &["sanction"], &[]), "invalid"),
        (settings("", "off", &[], &["xx"]), "invalid"),
        (Some(json!({"bio": 1})), "invalid"),
        (
            settings("See https://shop.example", "off", &[], &[]),
            "too_many_links",
        ),
        (
            settings("Write to jane@gmail.com", "off", &[], &[]),
            "private_data",
        ),
    ] {
        let (status, answer) = site.api(&browser, Method::PUT, "/me/settings", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(answer["error"]["code"], code);
    }
    // A suspended member keeps their settings, not the public text.
    site.sql(
        "update forum.members set state = 'suspended' where account_id = $1",
        account.id,
    )
    .await;
    let (status, _) = site
        .api(
            &browser,
            Method::PUT,
            "/me/settings",
            settings("I run a small shop.", "off", &[], &[]),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, answer) = site
        .api(
            &browser,
            Method::PUT,
            "/me/settings",
            settings("New text", "off", &[], &[]),
        )
        .await;
    assert_eq!(answer["error"]["code"], "suspended");
}

#[tokio::test]
async fn too_many_attempts_from_one_address() {
    let Some(site) = site(&[]).await else { return };
    let mut last = StatusCode::OK;
    for _ in 0..61 {
        last = site
            .request(Method::GET, "/auth/start")
            .send()
            .await
            .unwrap()
            .status();
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn local_sessions_exist_only_locally() {
    let id = json!({"accountId": uuid::Uuid::new_v4(), "aal2": true});
    let Some(real) = site(&[]).await else { return };
    let response = real
        .request(Method::POST, "/auth/dev")
        .header("origin", ORIGIN)
        .json(&id)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(session_cookie(&response), None);

    let origin = "http://127.0.0.1:3000";
    let local = site(&[("FORUM_ORIGIN", origin), ("FORUM_INSECURE_LOCAL", "1")])
        .await
        .unwrap();
    let response = local
        .request(Method::POST, "/auth/dev")
        .header("origin", origin)
        .json(&id)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let viewer = local.viewer(&session_cookie(&response).unwrap()).await;
    assert_eq!(
        (&viewer["signedIn"], &viewer["mfa"]),
        (&json!(true), &json!(true))
    );
}
