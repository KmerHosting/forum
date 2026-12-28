//! Limits, captcha and the checks a text goes through before it is published.

pub mod captcha;
pub mod limits;
pub mod links;
pub mod private_data;
pub mod signed;
pub mod text;
pub mod words;

use std::net::IpAddr;

use axum::Router;
use serde_json::json;
use sha2::Digest;

use crate::app::{AppState, Shared};
use crate::config::Config;
use crate::content::markdown;
use crate::context::{Context, Role};
use crate::error::ApiError;

pub use limits::Limits;
use limits::{Limit, Who};
use words::Action;

pub fn routes() -> Router<Shared> {
    Router::new()
}

/// Keyed hash of an address (IPv6 by /64). Empty when the address is unknown.
pub fn ip_hash(config: &Config, ip: Option<IpAddr>) -> Vec<u8> {
    use hmac::Mac;
    let Some(ip) = ip else { return Vec::new() };
    let text = match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => ip.segments()[..4]
            .iter()
            .map(|part| format!("{part:x}"))
            .collect::<Vec<_>>()
            .join(":"),
    };
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(&config.ip_hash_key)
        .expect("any key length is accepted");
    mac.update(text.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// What a member is about to publish.
pub struct Submission<'a> {
    /// `topic`, `reply` or `edit`.
    pub action: &'static str,
    pub title: Option<&'a str>,
    pub tags: &'a [String],
    pub body_md: &'a str,
    /// Turnstile answer, asked from new members.
    pub captcha: Option<&'a str>,
    /// Hidden form field; people leave it empty.
    pub honeypot: Option<&'a str>,
    /// The author saw the warning about a password, key or address and publishes anyway.
    pub confirmed_private_data: bool,
}

pub struct Verdict {
    /// Reasons to wait for a review; empty: publish now.
    pub hold: Vec<&'static str>,
    pub content_hash: Vec<u8>,
}

/// The trust level whose limits apply. Staff count as staff only after the second step.
fn level(context: &Context) -> usize {
    let Some(member) = context.member() else {
        return 0;
    };
    if member.role >= Role::Moderator && context.session.as_ref().is_some_and(|s| s.aal2) {
        return 4;
    }
    usize::try_from(member.trust_level.clamp(0, 3)).unwrap_or(0)
}

/// sha256 of the letters of a text: the same whatever its case, spaces and punctuation.
fn content_hash(body: &str) -> Vec<u8> {
    let letters = text::letters(body);
    let compared = if letters.is_empty() { body } else { &letters };
    sha2::Sha256::digest(compared.as_bytes()).to_vec()
}

/// Same short answers ("Thank you, that solved it") are normal; the same long text, or the same
/// text with a link, is not.
fn counts_as_duplicate(body: &str, links: usize) -> bool {
    links > 0 || text::letters(body).chars().count() >= 40
}

fn refuse_private_data(found: private_data::Found, confirmed: bool) -> Result<(), ApiError> {
    if found.kinds.is_empty() || (confirmed && !found.refused) {
        return Ok(());
    }
    Err(ApiError::bad_request("private_data")
        .with("kinds", json!(found.kinds))
        // False: a card number or a private key is never published.
        .with("canConfirm", !found.refused))
}

/// Every check before a write: limits, captcha, honeypot, private data, words, links, duplicates,
/// first posts. `Err` refuses it with a public code.
pub async fn check(
    state: &AppState,
    context: &Context,
    submission: Submission<'_>,
) -> Result<Verdict, ApiError> {
    let member = context.require_writer()?;
    let level = level(context);
    let is_edit = submission.action == "edit";
    if submission
        .honeypot
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Err(ApiError::forbidden("not_allowed"));
    }
    // A program that looks for the words of the staff by trying them is stopped here.
    per_minute(state, context, "check", 30)?;
    refuse_banned_address(state, context).await?;

    // Also as it will be read: "4111 **1111**" or "&shy;" inside a word hides nothing.
    let shown = markdown::shown(
        submission.body_md,
        &markdown::Settings {
            origin: &state.config.origin,
            media: state.config.media_base(),
            topic: None,
            trusted: false,
        },
    );
    let title = submission.title.unwrap_or_default();
    let all = [
        title,
        &submission.tags.join("\n"),
        submission.body_md,
        &shown.text,
        &shown.links.join("\n"),
    ]
    .join("\n");
    refuse_private_data(private_data::find(&all), submission.confirmed_private_data)?;

    let rules = state.limits.rules(state).await?;
    let mut hold = Vec::new();
    match words::check(&rules.words, &all) {
        Some(Action::Block) => return Err(ApiError::bad_request("word_blocked")),
        Some(Action::Hold) => hold.push("words"),
        None => {}
    }
    // Those a reader can follow: what only looks like code to a simpler reading counts too.
    let links = links::count(title) + shown.links.iter().filter(|a| links::count(a) > 0).count();
    let most = rules.links[level] as usize;
    if links > most {
        return Err(ApiError::bad_request("too_many_links").with("max", most));
    }

    let content_hash = content_hash(submission.body_md);
    let (approved, topic, slug, position, by_others, recent): (
        i32,
        Option<i64>,
        Option<String>,
        Option<i32>,
        bool,
        Vec<String>,
    ) = sqlx::query_as("select * from forum.server_author_facts($1, $2)")
        .bind(member.id)
        .bind(&content_hash)
        .fetch_one(state.db.pool())
        .await?;
    if counts_as_duplicate(submission.body_md, links) {
        // An edit is compared with the texts of others only: its own previous text is one of the
        // member's.
        if !is_edit && let (Some(topic), Some(slug), Some(position)) = (topic, slug, position) {
            let url = context.href(&format!("/topics/{topic}/{slug}"));
            return Err(ApiError::new(axum::http::StatusCode::CONFLICT, "duplicate")
                .with("url", format!("{url}#post-{position}")));
        }
        let near = !is_edit
            && recent
                .iter()
                .any(|other| text::nearly_same(submission.body_md, other));
        if by_others || near {
            hold.push("duplicate");
        }
    }
    // An edit of an early post waits only when it brings a link: the usual way to pass a review
    // with a harmless text and change it afterwards.
    if approved < rules.first_posts && (!is_edit || links > 0) {
        hold.push("first_posts");
    }
    if level >= 3 {
        hold.clear();
    }

    // Last, because an answer of the captcha can be checked once and a use is counted.
    if level == 0 && !is_edit {
        captcha::verify(state, context, submission.captcha).await?;
    }
    limit(state, context, submission.action).await?;
    Ok(Verdict { hold, content_hash })
}

/// For the other public texts of a member (name, bio, tags), which no one reviews: a word rule of any
/// kind, private data or a link too many refuses them. New members put no link.
pub async fn check_text(state: &AppState, context: &Context, text: &str) -> Result<(), ApiError> {
    refuse_private_data(private_data::find(text), false)?;
    let rules = state.limits.rules(state).await?;
    if words::check(&rules.words, text).is_some() {
        return Err(ApiError::bad_request("word_blocked"));
    }
    let level = level(context);
    let most = if level == 0 {
        0
    } else {
        rules.links[level] as usize
    };
    if links::count(text) > most {
        return Err(ApiError::bad_request("too_many_links").with("max", most));
    }
    Ok(())
}

fn too_often(seconds: u64) -> ApiError {
    ApiError::new(axum::http::StatusCode::TOO_MANY_REQUESTS, "rate_limited")
        .with("retryAfter", seconds)
}

fn per_minute(
    state: &AppState,
    context: &Context,
    action: &'static str,
    most: u32,
) -> Result<(), ApiError> {
    let (who, most) = match (context.member_id(), &context.session) {
        (Some(id), _) => (Who::Member(id), most),
        (None, Some(session)) => (Who::Session(session.token_hash.clone()), most),
        // Every visitor whose address is unknown shares one counter.
        (None, None) if context.ip_hash.is_empty() => {
            (Who::Address(Vec::new()), most.saturating_mul(20))
        }
        (None, None) => (Who::Address(context.ip_hash.clone()), most),
    };
    state.limits.minute(who, action, most).map_err(too_often)
}

async fn refuse_banned_address(state: &AppState, context: &Context) -> Result<(), ApiError> {
    if context.ip_hash.is_empty() {
        return Ok(());
    }
    let banned: bool = sqlx::query_scalar("select forum.server_ip_banned($1)")
        .bind(&context.ip_hash)
        .fetch_one(state.db.pool())
        .await?;
    if banned {
        return Err(ApiError::forbidden("address_blocked"));
    }
    Ok(())
}

/// Actions that a blocked address may not do. Reading, searching and signing out stay possible.
const WRITES: [&str; 8] = [
    "sign_in", "welcome", "topic", "reply", "edit", "vote", "report", "upload",
];

/// Counts one use of a named limit (per member, or per address for a visitor) and refuses with
/// `rate_limited` over it. For everything `check` does not cover: votes, reports, uploads, search.
pub async fn limit(
    state: &AppState,
    context: &Context,
    action: &'static str,
) -> Result<(), ApiError> {
    let rules = state.limits.rules(state).await?;
    let level = level(context);
    let Limit {
        minute,
        hour,
        day,
        ip_hour,
        ip_day,
    } = rules.limit(action);
    per_minute(state, context, action, minute[level])?;
    if WRITES.contains(&action) {
        refuse_banned_address(state, context).await?;
    }
    if hour.is_none() && day.is_none() && ip_hour.is_none() && ip_day.is_none() {
        return Ok(());
    }
    let number = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
    let ip = (!context.ip_hash.is_empty()).then_some(&context.ip_hash);
    let member = context.member_id();
    let mut tx = state.db.begin_server().await?;
    let wait: i32 = sqlx::query_scalar("select forum.server_count_use($1, $2, $3, $4, $5, $6, $7)")
        .bind(member)
        .bind(ip)
        .bind(action)
        .bind(member.and(hour).map(|levels| number(levels[level])))
        .bind(member.and(day).map(|levels| number(levels[level])))
        .bind(ip.and(ip_hour).map(number))
        .bind(ip.and(ip_day).map(number))
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    match u64::try_from(wait) {
        Ok(0) | Err(_) => Ok(()),
        Ok(seconds) => Err(too_often(seconds)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_hash_for_the_same_text() {
        assert_eq!(content_hash("Hello,  World!"), content_hash("hello world"));
        assert_ne!(content_hash("hello world"), content_hash("hello word"));
        assert_ne!(content_hash("!!"), content_hash("??"));
        assert!(!counts_as_duplicate("Thank you, that solved it", 0));
        assert!(counts_as_duplicate("see", 1));
    }

    #[test]
    fn private_data_can_be_confirmed_except_cards() {
        let refuse =
            |text: &str, confirmed| refuse_private_data(private_data::find(text), confirmed).err();
        assert_eq!(refuse("hello", false), None);
        let email = refuse("jane@gmail.com", false).unwrap();
        assert_eq!(email.data["kinds"], json!(["email"]));
        assert_eq!(email.data["canConfirm"], json!(true));
        assert_eq!(refuse("jane@gmail.com", true), None);
        let card = refuse("4111 1111 1111 1111", true).unwrap();
        assert_eq!(card.data["canConfirm"], json!(false));
    }
}
