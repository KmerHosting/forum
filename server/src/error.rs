//! Errors: `Error` stops the server from starting, `ApiError` answers a request.

use std::fmt;

use axum::http::StatusCode;

#[derive(Debug)]
pub enum Error {
    Config(String),
    Io(std::io::Error),
    Http(reqwest::Error),
    Db(sqlx::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Config(message) => write!(f, "configuration: {message}"),
            Error::Io(error) => write!(f, "{error}"),
            Error::Http(error) => write!(f, "http client: {error}"),
            Error::Db(error) => write!(f, "database: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error)
    }
}
impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Error::Http(error)
    }
}
impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Error::Db(error)
    }
}

/// An answer other than success. `code` is stable and public; its text is the message
/// `error.<code>` of web/messages in the visitor's language. Never carries an internal detail.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    /// Values of the message placeholders, and data for the interface.
    pub data: serde_json::Map<String, serde_json::Value>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str) -> Self {
        Self {
            status,
            code,
            data: Default::default(),
        }
    }
    pub fn with(mut self, name: &str, value: impl Into<serde_json::Value>) -> Self {
        self.data.insert(name.into(), value.into());
        self
    }
    pub fn bad_request(code: &'static str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code)
    }
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found")
    }
    pub fn sign_in_required() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "sign_in_required")
    }
    pub fn forbidden(code: &'static str) -> Self {
        Self::new(StatusCode::FORBIDDEN, code)
    }
    pub fn unavailable() -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    }
}

/// SQL functions refuse with `raise exception '<code>' using errcode = 'FR400'` (FR401, FR403,
/// FR404, FR409, FR429): the message is a public code of `KNOWN_CODES`. Anything else is logged
/// and answered as `unavailable`.
impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        if matches!(error, sqlx::Error::RowNotFound) {
            return ApiError::not_found();
        }
        if let sqlx::Error::Database(database) = &error {
            let state = database.code().unwrap_or_default().to_string();
            if let Some(status) = state
                .strip_prefix("FR")
                .and_then(|digits| digits.parse::<u16>().ok())
                .and_then(|digits| StatusCode::from_u16(digits).ok())
                && let Some(code) = known_code(database.message())
            {
                return ApiError::new(status, code);
            }
            // Row level security refused the write.
            if state == "42501" {
                tracing::warn!(error = %database.message(), "refused by the database");
                return ApiError::forbidden("not_allowed");
            }
        }
        tracing::error!(%error, "database error");
        ApiError::unavailable()
    }
}

/// Codes the SQL functions may raise. Add yours here, with its `error.<code>` message.
const KNOWN_CODES: &[&str] = &[
    "not_found",
    "not_allowed",
    "sign_in_required",
    "account_unavailable",
    "email_not_verified",
    "rules_not_accepted",
    "suspended",
    "banned",
    "topic_locked",
    "category_closed",
    "kind_not_allowed",
    "handle_taken",
    "handle_invalid",
    "already_member",
    "own_content",
    "trust_too_low",
    "rate_limited",
    "mfa_required",
    "invalid",
    "conflict",
    "too_many",
    "sign_in_expired",
    "handle_reserved",
    "registration_closed",
    "edit_closed",
    "has_replies",
    "reason_required",
    "address_unknown",
];

fn known_code(message: &str) -> Option<&'static str> {
    KNOWN_CODES.iter().copied().find(|code| *code == message)
}
