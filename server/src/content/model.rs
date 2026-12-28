//! What the content module reads and what the views and the API send. The same shapes are written
//! in TypeScript in web/src/lib/types.ts: change both together. Nothing here holds an e-mail
//! address, an account id or an IP address.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub handle: String,
    /// Full address, or null.
    pub avatar: Option<String>,
    /// member, moderator, admin. "Staff" is shown for the last two.
    pub role: String,
    pub trust_level: i16,
    pub reputation: i32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryRef {
    pub slug: String,
    /// Already in the visitor's language.
    pub name: String,
    pub icon: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub parent: Option<String>,
    pub topic_kinds: Vec<String>,
    /// The visitor may start a topic here.
    pub can_post: bool,
    pub prefers_support: bool,
    pub docs_url: Option<String>,
    pub topic_count: i32,
    /// The visitor follows this category. Only looked up for the category being read.
    pub following: bool,
    pub children: Vec<Category>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicSummary {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub kind: String,
    pub language: String,
    pub state: String,
    pub idea_status: Option<String>,
    pub category: CategoryRef,
    pub author: Author,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub locked: bool,
    pub solved: bool,
    pub score: i32,
    pub reply_count: i32,
    pub view_count: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub last_activity_at: OffsetDateTime,
    pub last_author: Option<Author>,
    /// First words of the topic, plain text.
    pub excerpt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    /// like, helpful, thanks, insightful
    pub kind: String,
    pub count: i64,
    pub mine: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Post {
    pub id: i64,
    /// 1 is the topic's own text.
    pub position: i32,
    pub author: Author,
    /// Sanitised HTML. Empty for a deleted post, except for staff.
    pub body_html: String,
    /// published, held, deleted
    pub state: String,
    pub reply_to: Option<i32>,
    pub score: i32,
    /// -1, 0 or 1
    pub my_vote: i16,
    pub reactions: Vec<Reaction>,
    pub is_solution: bool,
    pub edit_count: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub edited_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub can: PostRights,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostRights {
    pub edit: bool,
    pub delete: bool,
    pub restore: bool,
    pub vote: bool,
    pub react: bool,
    pub report: bool,
    pub accept: bool,
    pub history: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicRights {
    pub reply: bool,
    /// Why not: an error code (`sign_in_required`, `topic_locked`, `suspended`...).
    pub reply_refusal: Option<&'static str>,
    pub edit: bool,
    /// Pin, lock, move, merge, split, idea status.
    pub moderate: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Topic {
    #[serde(flatten)]
    pub summary: TopicSummary,
    pub posts: Vec<Post>,
    pub page: Paging,
    /// Position of the accepted solution.
    pub solution_position: Option<i32>,
    pub bookmarked: bool,
    pub following: bool,
    pub can: TopicRights,
    pub related: Vec<TopicSummary>,
    pub docs_url: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paging {
    pub page: i64,
    pub pages: i64,
    pub total: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    pub slug: String,
    pub icon: String,
    pub tier: String,
    #[serde(with = "time::serde::rfc3339")]
    pub awarded_at: OffsetDateTime,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    #[serde(flatten)]
    pub author: Author,
    pub bio: String,
    pub topic_count: i32,
    pub post_count: i32,
    pub solution_count: i32,
    pub badges: Vec<Badge>,
    pub following: bool,
    pub is_me: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub joined_at: OffsetDateTime,
}

/// The query of a topic list: `?sort=&kind=&language=&status=&tag=&page=`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filters {
    /// active (default), new, top, unanswered
    pub sort: String,
    pub kind: Option<String>,
    pub language: Option<String>,
    /// solved, unsolved, or an idea status
    pub status: Option<String>,
    pub tag: Option<String>,
    pub page: i64,
}

pub struct ListPage {
    /// home, category, tag, ideas, bookmarks
    pub view: &'static str,
    pub title: String,
    pub description: String,
    pub category: Option<Category>,
    pub categories: Vec<Category>,
    pub topics: Vec<TopicSummary>,
    pub filters: Filters,
    pub page: Paging,
    pub popular_tags: Vec<(String, i32)>,
}

pub struct ProfilePage {
    pub profile: Profile,
    /// topics or replies
    pub tab: &'static str,
    pub topics: Vec<TopicSummary>,
    /// (topic, position, excerpt, date)
    pub replies: Vec<(TopicSummary, i32, String, OffsetDateTime)>,
    pub page: Paging,
}

pub struct SearchPage {
    pub query: String,
    pub filters: Filters,
    pub results: Vec<SearchHit>,
    pub page: Paging,
    pub categories: Vec<Category>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub topic: TopicSummary,
    /// Escaped text with the words found in `<mark>`.
    pub snippet_html: String,
    /// The reply that matched, or null for the topic itself.
    pub position: Option<i32>,
}
