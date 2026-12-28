//! The search with a real database: words, typing mistakes, languages without spaces, filters,
//! what a visitor may not find, and the ranking with a fake model.

mod staff_support;

use std::sync::Arc;

use axum::http::StatusCode;
use forum::search::{DIMENSIONS, Embedder, Text};
use serde_json::Value;
use staff_support::*;
use tokio::sync::OnceCell;

const CATEGORY: &str = "search-tests";

/// The topics of this file, made once.
static READY: OnceCell<()> = OnceCell::const_new();

async fn ready() -> Option<Lab> {
    let lab = lab().await?;
    READY
        .get_or_init(|| async {
            lab.people(
                CATEGORY,
                &[
                    ("st-ann", "member", 1),
                    ("st-ghost", "member", 1),
                    ("st-mod", "moderator", 4),
                ],
            )
            .await;
            lab.people("search-other", &[]).await;
            lab.people("search-ghost", &[]).await;
            lab.sql("delete from forum.topics where category_id in (select id from forum.categories where slug in ('search-tests', 'search-other', 'search-ghost'))").await;
            for (title, text, language, kind, state, replies) in TOPICS {
                lab.topic(NewTopic {
                    category: if title.contains("elsewhere") {
                        "search-other"
                    } else if title.contains("ghost") {
                        "search-ghost"
                    } else {
                        CATEGORY
                    },
                    author: if title.contains("ghost") { "st-ghost" } else { "st-ann" },
                    kind,
                    title,
                    language,
                    state,
                    text,
                    replies,
                })
                .await;
            }
            lab.sql("update forum.members set shadow_banned = true where handle = 'st-ghost'").await;
        })
        .await;
    Some(lab)
}

type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

const TOPICS: &[Row] = &[
    (
        "Zorglub refuses my SSH connection",
        "The server answers <b>Permission denied</b> & closes.",
        "en",
        "question",
        "published",
        &["Check the owner of the authorized_keys file, zorglub needs it."],
    ),
    (
        "Another subject entirely",
        "Nothing here about it.",
        "en",
        "discussion",
        "published",
        &["Well, zorglub is mentioned only in this reply."],
    ),
    (
        "Zorglub elsewhere",
        "The same word in another category.",
        "en",
        "question",
        "published",
        &[],
    ),
    (
        "Zorglub en français",
        "Les connexions refusées par zorglub.",
        "fr",
        "question",
        "published",
        &[],
    ),
    (
        "Zorglub is waiting for a review",
        "Held text.",
        "en",
        "question",
        "held",
        &[],
    ),
    (
        "Zorglub from a ghost",
        "Written by a member nobody sees.",
        "en",
        "question",
        "published",
        &[],
    ),
    (
        "Configuring frobnication quickly",
        "A title to misspell.",
        "en",
        "tutorial",
        "published",
        &[],
    ),
    (
        "如何设置自定义域名解析",
        "我想把域名指向服务器。",
        "zh-Hans",
        "question",
        "published",
        &[],
    ),
    (
        "วิธีตั้งค่าโดเมน",
        "ฉันต้องการชี้โดเมนไปยังเซิร์ฟเวอร์",
        "th",
        "question",
        "published",
        &[],
    ),
    (
        "도메인을 서버에 연결하는 방법",
        "네임서버를 바꿨어요.",
        "ko",
        "question",
        "published",
        &[],
    ),
    (
        "My wordpress quixotry is slow",
        "It takes ten seconds.",
        "en",
        "question",
        "published",
        &[],
    ),
];

async fn find(lab: &Lab, who: As<'_>, query: &str) -> Vec<String> {
    let (status, body) = lab.get(who, &format!("/api/search?{query}")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    titles(&body["results"], |hit| &hit["topic"])
}

fn titles(list: &Value, topic: impl Fn(&Value) -> &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|hit| topic(hit)["title"].as_str().unwrap().to_string())
        .collect()
}

fn q(text: &str) -> String {
    form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

#[tokio::test]
async fn words_titles_first_and_replies() {
    let Some(lab) = ready().await else { return };
    let found = find(&lab, VISITOR, "q=zorglub&category=search-tests").await;
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found[0].starts_with("Zorglub") && found[1].starts_with("Zorglub"),
        "{found:?}"
    );
    assert_eq!(found[2], "Another subject entirely");
    let (_, body) = lab
        .get(VISITOR, "/api/search?q=zorglub&category=search-tests")
        .await;
    let reply = &body["results"][2];
    assert_eq!(reply["position"], 2);
    assert!(
        reply["snippetHtml"]
            .as_str()
            .unwrap()
            .contains("<mark>zorglub</mark>"),
        "{reply}"
    );
    assert_eq!(body["page"]["total"], 3);
    // Two words, one of the title and stemmed.
    assert_eq!(
        find(&lab, VISITOR, "q=zorglub+connections+ssh").await[0],
        "Zorglub refuses my SSH connection"
    );
}

#[tokio::test]
async fn extracts_are_escaped() {
    let Some(lab) = ready().await else { return };
    let (_, body) = lab.get(VISITOR, "/api/search?q=permission+denied").await;
    let html = body["results"][0]["snippetHtml"].as_str().unwrap();
    assert!(!html.contains("<b"), "{html}");
    assert!(
        html.contains("<mark>Permission</mark>") && html.contains("&amp;"),
        "{html}"
    );
    let (_, body) = lab
        .get(
            VISITOR,
            &format!(
                "/api/search?q={}",
                q("<img src=x onerror=alert(1)> zorglub")
            ),
        )
        .await;
    assert!(!body.to_string().contains("<img"), "{body}");
}

#[tokio::test]
async fn filters() {
    let Some(lab) = ready().await else { return };
    assert_eq!(
        find(&lab, VISITOR, "q=zorglub&language=fr").await,
        ["Zorglub en français"]
    );
    assert_eq!(
        find(&lab, VISITOR, "q=zorglub&category=search-other").await,
        ["Zorglub elsewhere"]
    );
    assert_eq!(
        find(&lab, VISITOR, "q=zorglub&kind=discussion").await,
        ["Another subject entirely"]
    );
    assert_eq!(
        find(&lab, VISITOR, "q=zorglub&status=solved").await,
        [""; 0]
    );
    assert_eq!(
        find(
            &lab,
            VISITOR,
            "q=zorglub&status=unsolved&category=search-tests"
        )
        .await
        .len(),
        2
    );
    let newest = find(&lab, VISITOR, "q=zorglub&sort=new&category=search-tests").await;
    assert_eq!(
        newest,
        [
            "Zorglub en français",
            "Another subject entirely",
            "Zorglub refuses my SSH connection"
        ]
    );
}

#[tokio::test]
async fn nobody_finds_what_they_may_not_read() {
    let Some(lab) = ready().await else { return };
    for who in [VISITOR, member("st-mod")] {
        let all = find(&lab, who, "q=zorglub").await;
        assert!(!all.iter().any(|title| title.contains("review")), "{all:?}");
    }
    // Held topics are not results for anyone: the author and the staff have their own lists.
    let all = find(&lab, staff("st-mod"), "q=zorglub").await;
    assert!(!all.iter().any(|title| title.contains("review")), "{all:?}");
    // The complete database hides shadow banned authors; the development one has no such rule.
    let hides: bool = lab
        .one("select to_regprocedure('forum.hidden_authors()') is not null")
        .await;
    if hides {
        for who in [VISITOR, member("st-ann")] {
            assert!(
                !find(&lab, who, "q=zorglub")
                    .await
                    .iter()
                    .any(|title| title.contains("ghost"))
            );
        }
        assert!(
            find(&lab, member("st-ghost"), "q=zorglub")
                .await
                .iter()
                .any(|title| title.contains("ghost"))
        );
    }
}

#[tokio::test]
async fn typing_mistakes() {
    let Some(lab) = ready().await else { return };
    assert_eq!(
        find(&lab, VISITOR, "q=frobnicaton").await[0],
        "Configuring frobnication quickly"
    );
    assert_eq!(find(&lab, VISITOR, "q=xyzzyplugh").await, [""; 0]);
}

#[tokio::test]
async fn languages_without_spaces() {
    let Some(lab) = ready().await else { return };
    for (query, title) in [
        ("域名", "如何设置自定义域名解析"),
        ("服务器", "如何设置自定义域名解析"),
        ("โดเมน", "วิธีตั้งค่าโดเมน"),
        ("เซิร์ฟเวอร์", "วิธีตั้งค่าโดเมน"),
        ("도메인", "도메인을 서버에 연결하는 방법"),
    ] {
        let found = find(&lab, VISITOR, &format!("q={}", q(query))).await;
        assert!(
            found.iter().any(|found| found == title),
            "{query}: {found:?}"
        );
    }
    let (_, body) = lab
        .get(VISITOR, &format!("/api/search?q={}", q("เซิร์ฟเวอร์")))
        .await;
    assert!(
        body["results"][0]["snippetHtml"]
            .as_str()
            .unwrap()
            .contains("<mark>เซิร์ฟเวอร์</mark>")
    );
}

#[tokio::test]
async fn odd_queries_are_no_error() {
    let Some(lab) = ready().await else { return };
    for query in [
        "",
        "a",
        "!!!",
        "'",
        "\"",
        "a:* & | !",
        "%",
        "__",
        "\\",
        "<->",
        "-zorglub",
        "or or or",
        "the of and",
        "\0\0zorglub",
    ] {
        find(&lab, VISITOR, &format!("q={}", q(query))).await;
    }
    find(&lab, VISITOR, &format!("q={}", q(&"long ".repeat(400)))).await;
    let (_, body) = lab.get(VISITOR, "/api/search?q=zorglub&page=999999").await;
    assert_eq!(body["results"], serde_json::json!([]));
    find(&lab, VISITOR, "q=zorglub&page=-4").await;
    find(&lab, VISITOR, "q=zorglub&page=x&kind=nothing").await;
}

#[tokio::test]
async fn similar_topics() {
    let Some(lab) = ready().await else { return };
    let (_, list) = lab
        .get(
            VISITOR,
            &format!(
                "/api/similar?language=en&title={}",
                q("SSH connection refused by zorglub")
            ),
        )
        .await;
    let found = titles(&list, |topic| topic);
    assert!(!found.is_empty() && found.len() <= 5);
    assert_eq!(found[0], "Zorglub refuses my SSH connection", "{found:?}");
    let (_, list) = lab.get(VISITOR, "/api/similar?title=VPS").await;
    assert_eq!(list, serde_json::json!([]));
}

/// Knows two subjects only: a slow site, and everything else.
struct Fake;

impl Embedder for Fake {
    fn name(&self) -> &str {
        "fake"
    }
    fn embed(&self, _: Text, text: &str) -> Result<Vec<f32>, String> {
        let mut vector = vec![0.0; DIMENSIONS];
        let slow = ["slow", "sluggish", "performance"]
            .iter()
            .any(|word| text.contains(word));
        vector[usize::from(slow)] = 1.0;
        Ok(vector)
    }
}

#[tokio::test]
async fn meaning_finds_other_words() {
    let Some(lab) = ready().await else { return };
    // Words only: this topic has none of these.
    let question = format!("q={}", q("sluggish performance"));
    assert!(
        !find(&lab, VISITOR, &question)
            .await
            .iter()
            .any(|title| title.contains("quixotry"))
    );

    lab.state.search.install(Arc::new(Fake));
    forum::search::refresh_all(&lab.state).await.unwrap();
    assert_eq!(
        forum::search::refresh_all(&lab.state).await.unwrap(),
        0,
        "nothing left to do"
    );
    let (held, published): (i64, i64) = sqlx::query_as("select count(*) filter (where t.state = 'held'), count(*) filter (where t.state = 'published') from forum.embeddings e join forum.topics t on t.id = e.topic_id where e.model = 'fake'")
        .fetch_one(&lab.owner)
        .await
        .unwrap();
    assert!(held == 0 && published >= 10, "{held} {published}");
    let found = find(&lab, VISITOR, &question).await;
    assert_eq!(found, ["My wordpress quixotry is slow"]);
    // The filters hold for the meaning too.
    assert_eq!(
        find(&lab, VISITOR, &format!("{question}&language=fr")).await,
        [""; 0]
    );
    // Found by its words and by its meaning: before what only one of them finds.
    assert_eq!(
        find(&lab, VISITOR, "q=quixotry+slow").await[0],
        "My wordpress quixotry is slow"
    );

    // A new title makes the embedding again; a new date alone does not.
    lab.sql("update forum.topics set updated_at = now() + interval '1 second' where title like '%quixotry%'").await;
    assert_eq!(forum::search::refresh_all(&lab.state).await.unwrap(), 0);
    lab.sql("update forum.topics set title = 'My wordpress quixotry is sluggish', updated_at = now() + interval '2 seconds' where title like '%quixotry%'").await;
    assert_eq!(forum::search::refresh_all(&lab.state).await.unwrap(), 1);
    lab.sql("update forum.topics set title = 'My wordpress quixotry is slow', updated_at = now() + interval '3 seconds' where title like '%quixotry%'").await;

    lab.state.search.set_enabled(false);
    assert!(
        !find(&lab, VISITOR, &question)
            .await
            .iter()
            .any(|title| title.contains("quixotry")),
        "turned off"
    );
}
