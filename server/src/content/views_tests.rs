//! Every page with sample data, for a visitor, a member and the staff: one h1, nothing unescaped,
//! a label on every control, no text missing from web/messages/en.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::*;
use crate::app::Shared;
use crate::config::Config;
use crate::context::{Member, Role, Session};

const NASTY: &str = "<img src=x onerror=alert(1)> \"quoted\" & <b>bold</b>";

/// The English texts as the web build merges them, without needing a build.
fn state() -> (Shared, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../web");
    let mut texts = serde_json::Map::new();
    for file in std::fs::read_dir(root.join("messages/en")).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        texts.extend(serde_json::from_slice::<serde_json::Map<_, _>>(&bytes).unwrap());
    }
    std::fs::create_dir(dir.path().join("_messages")).unwrap();
    std::fs::write(
        dir.path().join("_messages/en.json"),
        serde_json::to_vec(&texts).unwrap(),
    )
    .unwrap();
    let config = Config::from_lookup(|name| match name {
        "DATABASE_URL" => Some("postgres://nobody@127.0.0.1:1/none".into()),
        "WEB_DIST" => Some(dir.path().to_string_lossy().into_owned()),
        _ => None,
    })
    .unwrap();
    (AppState::new(config).unwrap(), dir)
}

fn context(role: Option<Role>, path: &str) -> Context {
    Context {
        locale: "en",
        prefixed: false,
        path: path.into(),
        query: Some("category=vps&q=ssh".into()),
        theme: "white",
        nonce: "n".into(),
        ip: None,
        ip_hash: Vec::new(),
        session: role.map(|role| Session {
            member: Some(Member {
                id: 7,
                handle: "ada".into(),
                avatar_path: None,
                role,
                trust_level: 1,
                suspended: false,
                email_verified: true,
                rules_accepted: true,
                unread: 0,
            }),
            csrf_token: "t".into(),
            aal2: true,
            token_hash: Vec::new(),
        }),
    }
}

fn author(handle: &str, role: &str) -> Author {
    Author {
        handle: handle.into(),
        avatar: (role == "admin").then(|| "/media/a/64.webp".to_string()),
        role: role.into(),
        trust_level: 2,
        reputation: 120,
    }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_798_439_700).unwrap()
}

fn summary(id: i64, title: &str) -> TopicSummary {
    TopicSummary {
        id,
        slug: "a-topic".into(),
        title: title.into(),
        kind: if id % 3 == 0 { "idea" } else { "question" }.into(),
        language: if id % 4 == 0 { "ar" } else { "en" }.into(),
        state: if id == 5 { "held" } else { "published" }.into(),
        idea_status: (id % 3 == 0).then(|| "in_progress".to_string()),
        category: CategoryRef {
            slug: "vps".into(),
            name: "VPS Hosting".into(),
            icon: "VirtualMachine".into(),
        },
        author: author("grace-hopper", "member"),
        tags: vec!["ssh".into(), "ubuntu".into()],
        pinned: id == 1,
        locked: id == 2,
        solved: id == 1,
        score: 12,
        reply_count: 4,
        view_count: 15_300,
        created_at: now(),
        last_activity_at: now() + Duration::hours(3),
        last_author: Some(author("linus", "moderator")),
        excerpt: format!("I cannot connect after the reboot. {NASTY}"),
    }
}

fn category(slug: &str, children: Vec<Category>) -> Category {
    Category {
        slug: slug.into(),
        name: format!("Category {slug}"),
        description: format!("About {slug}. {NASTY}"),
        icon: "VirtualMachine".into(),
        parent: None,
        topic_kinds: vec!["question".into()],
        can_post: true,
        prefers_support: true,
        docs_url: Some("https://kmerhosting.com/docs/services/vps".into()),
        topic_count: 1200,
        following: false,
        children,
    }
}

fn filters() -> Filters {
    Filters {
        sort: "active".into(),
        kind: None,
        language: None,
        status: None,
        tag: None,
        page: 1,
    }
}

fn list_page(view: &'static str, topics: Vec<TopicSummary>) -> ListPage {
    let categories = vec![
        category("developers", vec![category("api", Vec::new())]),
        category("vps", Vec::new()),
    ];
    ListPage {
        view,
        title: "KmerHosting Community".into(),
        description: "Ask, answer and share.".into(),
        category: (view == "category").then(|| categories[0].clone()),
        categories,
        topics,
        filters: filters(),
        page: Paging {
            page: 4,
            pages: 9,
            total: 260,
        },
        popular_tags: vec![("ssh".into(), 12), ("dns".into(), 3)],
    }
}

fn one_post(position: i32, body: &str) -> Post {
    Post {
        id: 100 + i64::from(position),
        position,
        author: match position {
            2 => author("linus", "admin"),
            3 => author("mod", "moderator"),
            _ => author("grace-hopper", "member"),
        },
        body_html: body.into(),
        state: match position {
            4 => "held",
            5 => "deleted",
            _ => "published",
        }
        .into(),
        reply_to: (position == 3).then_some(2),
        score: 3,
        my_vote: 0,
        reactions: vec![Reaction {
            kind: "like".into(),
            count: 2,
            mine: false,
        }],
        is_solution: position == 2,
        edit_count: 1,
        edited_at: (position == 1).then(now),
        created_at: now(),
        can: PostRights {
            vote: true,
            react: true,
            report: true,
            ..Default::default()
        },
    }
}

fn topic_page(can: TopicRights) -> Topic {
    Topic {
        summary: summary(1, &format!("My server refuses SSH {NASTY}")),
        posts: (1..=5)
            .map(|position| {
                let body = if position == 5 {
                    ""
                } else {
                    "<p>Try <code>ssh -v</code> first.</p>"
                };
                one_post(position, body)
            })
            .collect(),
        page: Paging {
            page: 1,
            pages: 2,
            total: 34,
        },
        solution_position: Some(2),
        bookmarked: false,
        following: false,
        can,
        related: vec![summary(8, "Another topic")],
        docs_url: Some("https://kmerhosting.com/docs/services/vps".into()),
    }
}

fn profile_page(tab: &'static str, is_me: bool) -> ProfilePage {
    ProfilePage {
        profile: Profile {
            author: author("grace-hopper", "moderator"),
            bio: format!("I run mail servers. {NASTY}"),
            topic_count: 4,
            post_count: 40,
            solution_count: 6,
            badges: vec![Badge {
                slug: "custom-badge".into(),
                icon: "No such icon".into(),
                tier: "gold".into(),
                awarded_at: now(),
            }],
            following: false,
            is_me,
            joined_at: now(),
        },
        tab,
        topics: vec![summary(1, NASTY)],
        replies: vec![(summary(2, NASTY), 45, NASTY.into(), now())],
        page: Paging {
            page: 1,
            pages: 1,
            total: 1,
        },
    }
}

fn search_page(query: &str) -> SearchPage {
    SearchPage {
        query: query.into(),
        filters: filters(),
        results: vec![SearchHit {
            topic: summary(1, NASTY),
            snippet_html: "use <mark>ssh</mark> &lt;b&gt;".into(),
            position: Some(45),
        }],
        page: Paging {
            page: 1,
            pages: 3,
            total: 61,
        },
        categories: vec![category("vps", Vec::new())],
    }
}

/// Every page of this file for one visitor.
fn pages(state: &AppState, role: Option<Role>) -> Vec<(String, String)> {
    let rights = TopicRights {
        reply: role.is_some(),
        reply_refusal: role.is_none().then_some("sign_in_required"),
        edit: role.is_some(),
        moderate: role >= Some(Role::Moderator),
    };
    let topics: Vec<_> = (1..=6)
        .map(|id| summary(id, &format!("Topic {id} {NASTY}")))
        .collect();
    let mut out = Vec::new();
    for view in ["home", "category", "tag", "ideas"] {
        let context = context(role, "/");
        let page = list_page(view, topics.clone());
        out.push((view.to_string(), list(state, &context, &page)));
        let mut page = list_page(view, Vec::new());
        page.filters.language = Some("fr".into());
        out.push((format!("{view}-empty"), list(state, &context, &page)));
    }
    let at = context(role, "/topics/1/a-topic");
    out.push(("topic".into(), topic(state, &at, &topic_page(rights))));
    let refused = TopicRights {
        reply_refusal: Some("topic_locked"),
        ..Default::default()
    };
    out.push((
        "topic-closed".into(),
        topic(state, &at, &topic_page(refused)),
    ));
    let at = context(role, "/u/grace-hopper");
    for (tab, me) in [("topics", false), ("replies", true)] {
        out.push((
            format!("profile-{tab}"),
            profile(state, &at, &profile_page(tab, me)),
        ));
    }
    let at = context(role, "/search");
    out.push(("search".into(), search(state, &at, &search_page(NASTY))));
    out.push(("search-start".into(), search(state, &at, &search_page(""))));
    out.push((
        "tags".into(),
        tags(state, &at, &[("ssh".into(), 4), ("dns".into(), 1)]),
    ));
    out.push(("tags-empty".into(), tags(state, &at, &[])));
    out.push(("rules".into(), rules(state, &at)));
    out.push((
        "application".into(),
        application(NASTY, "NewTopic", &json!({ "a": NASTY })),
    ));
    out.into_iter()
        .map(|(name, html)| (name, html.into_string()))
        .collect()
}

/// The start tags of a page: (name, attributes as written).
fn tags_of(html: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        // A `>` inside a quoted value does not end the tag.
        let mut quoted = false;
        let end = rest
            .char_indices()
            .find(|(_, c)| {
                if *c == '"' {
                    quoted = !quoted;
                }
                *c == '>' && !quoted
            })
            .map_or(rest.len(), |(index, _)| index);
        let tag = &rest[..end];
        if !tag.starts_with(['/', '!']) {
            let (name, attributes) = tag.split_once(' ').unwrap_or((tag, ""));
            out.push((name, attributes));
        }
        rest = &rest[end..];
    }
    out
}

fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let start = format!(" {attributes}").find(&format!(" {name}=\""))? + name.len() + 2;
    attributes.get(start..)?.split('"').next()
}

#[tokio::test]
async fn pages_are_sound_for_everyone() {
    let (state, _dir) = state();
    for role in [None, Some(Role::Member), Some(Role::Admin)] {
        for (name, html) in pages(&state, role) {
            let at = format!("{name} for {role:?}");
            let tags = tags_of(&html);
            let count = |tag: &str| tags.iter().filter(|(name, _)| *name == tag).count();
            assert_eq!(count("h1"), 1, "{at}");
            assert!(!html.contains("<img src=x"), "unescaped text: {at}");
            assert!(!html.contains("<b>bold"), "unescaped text: {at}");
            for prefix in ["ui.", "shell.", "error."] {
                assert!(
                    !html.contains(&format!(">{prefix}")),
                    "missing text {prefix} in {at}"
                );
            }
            let labels: BTreeSet<_> = tags
                .iter()
                .filter(|(name, _)| *name == "label")
                .filter_map(|(_, attributes)| attribute(attributes, "for"))
                .collect();
            for (tag, attributes) in &tags {
                if !matches!(*tag, "input" | "select" | "textarea")
                    || attribute(attributes, "type") == Some("hidden")
                {
                    continue;
                }
                let id = attribute(attributes, "id").unwrap_or_default();
                assert!(labels.contains(id), "no label for {tag} {attributes}: {at}");
            }
            let ids: Vec<_> = tags
                .iter()
                .filter_map(|(_, attributes)| attribute(attributes, "id"))
                .collect();
            assert_eq!(
                ids.len(),
                ids.iter().collect::<BTreeSet<_>>().len(),
                "an id is used twice: {at}"
            );
            for (_, attributes) in &tags {
                for reference in ["aria-labelledby", "for"] {
                    if let Some(id) = attribute(attributes, reference) {
                        assert!(ids.contains(&id), "{reference} to nothing ({id}): {at}");
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn each_visitor_gets_their_own_controls() {
    let (state, _dir) = state();
    let find = |role, name: &str| {
        pages(&state, role)
            .into_iter()
            .find(|(page, _)| page == name)
            .unwrap()
            .1
    };
    let visitor = find(None, "topic");
    assert!(visitor.contains("/auth/start?return_to=%2Ftopics%2F1%2Fa-topic"));
    assert!(!visitor.contains("data-name=\"ReplyComposer\""));
    assert!(!visitor.contains("TopicModeration"));
    let member = find(Some(Role::Member), "topic");
    assert!(member.contains("data-name=\"ReplyComposer\""));
    assert!(!member.contains("TopicModeration"));
    assert!(find(Some(Role::Admin), "topic").contains("TopicModeration"));
    // A closed topic says why nobody can answer.
    assert!(find(Some(Role::Member), "topic-closed").contains("closed to new replies"));
    assert!(!find(None, "category").contains("data-name=\"FollowButton\""));
    assert!(find(Some(Role::Member), "category").contains("data-name=\"FollowButton\""));
}

#[tokio::test]
async fn a_topic_shows_its_solution_and_its_team() {
    let (state, _dir) = state();
    let context = context(None, "/topics/1/a-topic");
    let page = topic_page(TopicRights::default());
    let html = topic(&state, &context, &page).into_string();
    assert!(html.contains("href=\"#post-2\""));
    assert!(html.contains("kf-post kf-post--solution"));
    assert_eq!(html.matches("KmerHosting staff").count(), 1);
    assert_eq!(html.matches(">Moderator").count(), 1);
    assert!(html.contains("support-requests&amp;new=1&amp;subject=My+server"));
    // The texts are in the page once, never again in the data of an island.
    assert_eq!(html.matches("ssh -v").count(), 4);
    let mut elsewhere = topic_page(TopicRights::default());
    elsewhere.solution_position = Some(64);
    let html = topic(&state, &context, &elsewhere).into_string();
    assert!(html.contains("href=\"/topics/1/a-topic?post=64#post-64\""));
}

#[tokio::test]
async fn lists_keep_their_filters() {
    let (state, _dir) = state();
    let context = context(None, "/");
    let mut page = list_page("home", vec![summary(1, "One")]);
    page.filters.kind = Some("question".into());
    page.filters.sort = "new".into();
    let html = list(&state, &context, &page).into_string();
    assert!(html.contains("href=\"/?sort=new&amp;kind=question&amp;page=5\""));
    assert!(html.contains("href=\"/?sort=top&amp;kind=question\""));
    assert!(html.contains("href=\"/?kind=question\""));
    assert!(html.contains("option value=\"question\" selected"));
    assert!(html.contains("name=\"sort\" value=\"new\""));
    // Pages 1, 3 to 5 and 9 of 9.
    assert_eq!(html.matches("kf-pages__gap").count(), 2);
}

#[test]
fn numbers_are_short() {
    let short: Vec<_> = [0, 999, 1000, 1250, 15_300, 99_950, 1_000_000, 2_450_000]
        .into_iter()
        .map(compact)
        .collect();
    assert_eq!(
        short,
        ["0", "999", "1K", "1.2K", "15K", "99K", "1M", "2.4M"]
    );
}

#[test]
fn every_language_has_a_name() {
    let codes: Vec<_> = LANGUAGES.iter().map(|(code, _)| *code).collect();
    assert_eq!(codes, crate::locale::SUPPORTED);
    assert_eq!(language_name("fr"), "Français");
    assert_eq!(language_name("xx"), "xx");
}

#[test]
fn icons_are_sorted_and_unknown_ones_have_a_fallback() {
    assert!(icons::ICONS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    assert_eq!(
        icon("<script>", 16).into_string(),
        icon("Forum", 16).into_string()
    );
}
