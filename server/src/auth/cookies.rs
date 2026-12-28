//! The two cookies of the sign-in. `__Host-` makes the browser refuse them from another subdomain
//! or without HTTPS; the plain names are for local work only.

use axum::http::HeaderValue;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use crate::config::Config;

pub const FLOW_SECONDS: i64 = 900;

pub fn session_name(config: &Config) -> &'static str {
    if config.insecure_local {
        "kf_session"
    } else {
        "__Host-kf_session"
    }
}

pub fn flow_name(config: &Config) -> &'static str {
    if config.insecure_local {
        "kf_flow"
    } else {
        "__Host-kf_flow"
    }
}

/// `value` is base64url text. A negative or zero age removes the cookie.
pub fn set(config: &Config, name: &str, value: &str, max_age: i64) -> HeaderValue {
    let secure = if config.insecure_local {
        ""
    } else {
        "; Secure"
    };
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{secure}",
        max_age.max(0)
    ))
    .expect("cookie values are base64url")
}

/// 32 random bytes in base64url.
pub fn secret() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// What the database keeps of a session cookie. `None`: not one of ours, no need to ask.
pub fn session_hash(value: &str) -> Option<[u8; 32]> {
    let bytes: [u8; 32] = URL_SAFE_NO_PAD.decode(value).ok()?.try_into().ok()?;
    Some(Sha256::digest(bytes).into())
}
