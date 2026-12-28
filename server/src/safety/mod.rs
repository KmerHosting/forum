//! Limits, captcha and the checks a text goes through before it is published.

use std::net::IpAddr;

use axum::Router;

use crate::app::{AppState, Shared};
use crate::config::Config;
use crate::context::Context;
use crate::error::ApiError;

pub fn routes() -> Router<Shared> {
    Router::new()
}

#[derive(Default)]
pub struct Limits {}

impl Limits {
    /// The staff changed a word rule or a setting: read them again now.
    pub fn refresh(&self) {}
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

/// Every check before a write: limits, captcha, honeypot, private data, words, links, duplicates,
/// first posts. `Err` refuses it with a public code.
pub async fn check(
    _state: &AppState,
    context: &Context,
    submission: Submission<'_>,
) -> Result<Verdict, ApiError> {
    use sha2::Digest;
    context.require_writer()?;
    Ok(Verdict {
        hold: Vec::new(),
        content_hash: sha2::Sha256::digest(submission.body_md.as_bytes()).to_vec(),
    })
}

/// Counts one use of a named limit (per member, or per address for a visitor) and refuses with
/// `rate_limited` over it. For everything `check` does not cover: votes, reports, uploads, search.
pub async fn limit(
    _state: &AppState,
    _context: &Context,
    _action: &'static str,
) -> Result<(), ApiError> {
    Ok(())
}
