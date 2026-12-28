//! What search engines read: descriptions and structured data. A page has one main kind of data,
//! because Google does not combine a question page and a forum post.

use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::model::*;
use super::og;
use super::query::FullTopic;
use super::text::excerpt;
use crate::app::AppState;

/// Comments given with a post, and the length of a text; search engines read the page for the rest.
const COMMENTS: usize = 20;
const TEXT: usize = 5_000;
const REPLY: usize = 1_500;

pub fn date(at: OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    let at = at.replace_nanosecond(0).unwrap_or(at);
    at.format(&Rfc3339).unwrap_or_default()
}

pub fn topic_path(topic: &TopicSummary) -> String {
    format!("/topics/{}/{}", topic.id, topic.slug)
}

fn person(state: &AppState, author: &Author) -> Value {
    json!({
        "@type": "Person",
        "name": author.handle,
        "url": format!("{}/u/{}", state.config.origin, author.handle),
    })
}

fn organization(state: &AppState) -> Value {
    json!({
        "@type": "Organization",
        "name": "KmerHosting",
        "url": "https://kmerhosting.com",
        "logo": format!("{}/brand/logo-blue-transparent.png", state.config.origin),
    })
}

fn likes(count: i32) -> Value {
    json!({
        "@type": "InteractionCounter",
        "interactionType": "https://schema.org/LikeAction",
        "userInteractionCount": count.max(0),
    })
}

/// The main data of a topic: `QAPage` for a question someone answered, `Article` for what the team
/// publishes, `DiscussionForumPosting` for the rest. Only the first page has it, where the text of
/// the topic is.
pub fn topic(state: &AppState, full: &FullTopic) -> Option<Value> {
    let topic = &full.topic;
    let summary = &topic.summary;
    let first = topic.posts.first().filter(|post| post.position == 1)?;
    let url = format!("{}{}", state.config.origin, topic_path(summary));
    let text = excerpt(&first.body_html, TEXT);
    let replies: Vec<&Post> = topic
        .posts
        .iter()
        .filter(|post| post.position > 1 && post.state == "published")
        .collect();
    if summary.kind == "question" && !replies.is_empty() {
        let answer = |post: &&Post| {
            json!({
                "@type": "Answer",
                "text": excerpt(&post.body_html, REPLY),
                "url": format!("{url}#post-{}", post.position),
                "upvoteCount": post.score,
                "dateCreated": date(post.created_at),
                "author": person(state, &post.author),
            })
        };
        let mut question = json!({
            "@type": "Question",
            "name": summary.title,
            "text": text,
            "url": url,
            "answerCount": summary.reply_count.max(replies.len() as i32),
            "upvoteCount": summary.score,
            "dateCreated": date(summary.created_at),
            "inLanguage": summary.language,
            "author": person(state, &summary.author),
            "suggestedAnswer": replies.iter().filter(|post| !post.is_solution).map(answer).collect::<Vec<_>>(),
        });
        if let Some(solution) = replies.iter().find(|post| post.is_solution) {
            question["acceptedAnswer"] = answer(solution);
        }
        return Some(json!({
            "@context": "https://schema.org",
            "@type": "QAPage",
            "mainEntity": question,
        }));
    }
    let by_team = summary.author.role != "member"
        && matches!(summary.kind.as_str(), "announcement" | "tutorial");
    if by_team {
        return Some(json!({
            "@context": "https://schema.org",
            "@type": "Article",
            "headline": summary.title,
            "description": excerpt(&first.body_html, 160),
            "image": og::address(&state.config.origin, summary.id, &summary.title),
            "datePublished": date(summary.created_at),
            "dateModified": date(first.edited_at.unwrap_or(summary.created_at)),
            "inLanguage": summary.language,
            "mainEntityOfPage": url,
            "author": person(state, &summary.author),
            "publisher": organization(state),
        }));
    }
    let mut posting = json!({
        "@context": "https://schema.org",
        "@type": "DiscussionForumPosting",
        "headline": summary.title,
        "text": text,
        "url": url,
        "mainEntityOfPage": url,
        "datePublished": date(summary.created_at),
        "inLanguage": summary.language,
        "author": person(state, &summary.author),
        "commentCount": summary.reply_count,
        "interactionStatistic": likes(summary.score),
        "comment": replies.iter().take(COMMENTS).map(|post| json!({
            "@type": "Comment",
            "text": excerpt(&post.body_html, REPLY),
            "url": format!("{url}#post-{}", post.position),
            "datePublished": date(post.created_at),
            "author": person(state, &post.author),
            "interactionStatistic": likes(post.score),
        })).collect::<Vec<_>>(),
    });
    if let Some(edited) = first.edited_at {
        posting["dateModified"] = date(edited).into();
    }
    Some(posting)
}

pub fn profile(state: &AppState, profile: &Profile) -> Value {
    let mut someone = json!({
        "@type": "Person",
        "name": profile.author.handle,
        "url": format!("{}/u/{}", state.config.origin, profile.author.handle),
        "agentInteractionStatistic": {
            "@type": "InteractionCounter",
            "interactionType": "https://schema.org/WriteAction",
            "userInteractionCount": profile.topic_count + profile.post_count,
        },
    });
    if !profile.bio.is_empty() {
        someone["description"] = profile.bio.clone().into();
    }
    if let Some(avatar) = &profile.author.avatar {
        let absolute = if avatar.starts_with('/') {
            format!("{}{avatar}", state.config.origin)
        } else {
            avatar.clone()
        };
        someone["image"] = absolute.into();
    }
    json!({
        "@context": "https://schema.org",
        "@type": "ProfilePage",
        "dateCreated": date(profile.joined_at),
        "mainEntity": someone,
    })
}

/// The forum itself, on its home page.
pub fn website(state: &AppState, name: &str) -> Value {
    json!({
        "@context": "https://schema.org",
        "@type": "WebSite",
        "name": name,
        "url": format!("{}/", state.config.origin),
        "publisher": organization(state),
    })
}
