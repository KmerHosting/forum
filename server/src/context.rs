//! What is known about a request before its handler runs: language, theme, address, session.
//! `app::prepare` builds it once per request; handlers take it as an argument.

use std::net::IpAddr;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use serde::Serialize;

use crate::error::ApiError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Member,
    Moderator,
    Admin,
}

impl Role {
    pub fn parse(text: &str) -> Self {
        match text {
            "admin" => Role::Admin,
            "moderator" => Role::Moderator,
            _ => Role::Member,
        }
    }
}

/// The signed-in member. `id` is the forum's own number; the KmerHosting account id never leaves
/// the auth module.
#[derive(Clone, Debug)]
pub struct Member {
    pub id: i64,
    pub handle: String,
    pub avatar_path: Option<String>,
    pub role: Role,
    pub trust_level: i16,
    pub suspended: bool,
    pub email_verified: bool,
    pub rules_accepted: bool,
    pub unread: i64,
}

#[derive(Clone, Debug)]
pub struct Session {
    /// None: signed in, but the forum name is not chosen yet (/welcome).
    pub member: Option<Member>,
    pub csrf_token: String,
    /// The dashboard sign-in passed the second step. Needed for staff work.
    pub aal2: bool,
    /// sha256 of the cookie: identifies the session to the auth module.
    pub token_hash: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Context {
    pub locale: &'static str,
    /// The address had a language prefix.
    pub prefixed: bool,
    /// Path without the language prefix, as the router sees it.
    pub path: String,
    pub query: Option<String>,
    /// `white` or `g100`.
    pub theme: &'static str,
    /// For the Content-Security-Policy and inline scripts of this answer.
    pub nonce: String,
    pub ip: Option<IpAddr>,
    /// Keyed hash of the address; the only form that is stored.
    pub ip_hash: Vec<u8>,
    pub session: Option<Session>,
}

impl Context {
    pub fn member(&self) -> Option<&Member> {
        self.session.as_ref()?.member.as_ref()
    }
    pub fn member_id(&self) -> Option<i64> {
        self.member().map(|member| member.id)
    }
    pub fn is_staff(&self) -> bool {
        self.member().is_some_and(|m| m.role >= Role::Moderator)
    }
    /// The member, for anything that needs one.
    pub fn require_member(&self) -> Result<&Member, ApiError> {
        match &self.session {
            None => Err(ApiError::sign_in_required()),
            Some(session) => session
                .member
                .as_ref()
                .ok_or_else(|| ApiError::forbidden("handle_required")),
        }
    }
    /// The member, when they may write: verified e-mail, not suspended, rules accepted.
    pub fn require_writer(&self) -> Result<&Member, ApiError> {
        let member = self.require_member()?;
        if member.suspended {
            return Err(ApiError::forbidden("suspended"));
        }
        if !member.email_verified {
            return Err(ApiError::forbidden("email_not_verified"));
        }
        if !member.rules_accepted {
            return Err(ApiError::forbidden("rules_not_accepted"));
        }
        Ok(member)
    }
    /// A staff member of at least this role, signed in with the second step.
    pub fn require_staff(&self, role: Role) -> Result<&Member, ApiError> {
        let member = self.require_member()?;
        if member.role < role || member.role == Role::Member || member.suspended {
            return Err(ApiError::forbidden("not_allowed"));
        }
        if !self.session.as_ref().is_some_and(|s| s.aal2) {
            return Err(ApiError::forbidden("mfa_required"));
        }
        Ok(member)
    }
    /// A link of the forum in the visitor's language: `href("/tags")` is `/fr/tags` in French.
    pub fn href(&self, path: &str) -> String {
        localized(self.locale, path)
    }
}

pub fn localized(locale: &str, path: &str) -> String {
    if locale == crate::locale::DEFAULT {
        path.to_string()
    } else if path == "/" {
        format!("/{locale}")
    } else {
        format!("/{locale}{path}")
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Context {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(parts
            .extensions
            .get::<Context>()
            .cloned()
            .expect("app::prepare runs before every handler"))
    }
}
