//! Calls to the two Edge Functions that only this server may use: forum-media (images) and
//! forum-mail (summaries). Each call is signed with FORUM_FUNCTION_SECRET:
//!
//!   X-Forum-Timestamp   unix seconds
//!   X-Forum-Request-Id  a new UUID, accepted once
//!   X-Forum-Signature   HMAC-SHA256 hex of
//!                       timestamp.requestId.METHOD./function/path.contentType.sha256hex(body)
//!
//! functions/_shared/forum-signature.ts checks them.

use hmac::{Hmac, Mac};
use reqwest::{Method, Response};
use serde::Serialize;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::ApiError;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn signature(
    secret: &str,
    timestamp: i64,
    request_id: Uuid,
    method: &str,
    path: &str,
    content_type: &str,
    body: &[u8],
) -> String {
    let text = format!(
        "{timestamp}.{request_id}.{method}.{path}.{content_type}.{}",
        hex(&Sha256::digest(body))
    );
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length is accepted");
    mac.update(text.as_bytes());
    hex(&mac.finalize().into_bytes())
}

/// `None`: the functions are not configured, or the call had no answer.
async fn call(
    state: &AppState,
    method: Method,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
) -> Option<Response> {
    let (Some(url), Some(secret)) = (&state.config.functions_url, &state.config.function_secret)
    else {
        tracing::error!("FUNCTIONS_URL or FORUM_FUNCTION_SECRET is missing");
        return None;
    };
    let timestamp = OffsetDateTime::now_utc().unix_timestamp();
    let request_id = Uuid::new_v4();
    let signature = signature(
        secret,
        timestamp,
        request_id,
        method.as_str(),
        path,
        content_type,
        &body,
    );
    let result = state
        .http
        .request(method, format!("{url}{path}"))
        .timeout(std::time::Duration::from_secs(60))
        .header("content-type", content_type)
        .header("x-forum-timestamp", timestamp.to_string())
        .header("x-forum-request-id", request_id.to_string())
        .header("x-forum-signature", signature)
        .body(body)
        .send()
        .await;
    match result {
        Ok(response) => Some(response),
        Err(error) => {
            tracing::error!(error = %error.without_url(), path, "an Edge Function did not answer");
            None
        }
    }
}

pub enum Media {
    /// `image/webp`, `image/jpeg` or `image/png`, at most 5 MB.
    Put {
        content_type: &'static str,
        bytes: Vec<u8>,
    },
    Delete,
}

/// Writes or removes one file of the forum-media bucket. `name` is `<uuid>/<file>`, where the file
/// is lower case letters, digits and dashes with `.webp`, `.jpg` or `.png`. A file that exists
/// already is replaced, and removing one that does not exist is fine, so both can be tried again.
pub async fn call_media(state: &AppState, name: &str, media: Media) -> Result<(), ApiError> {
    let path = format!("/forum-media/{name}");
    let (method, content_type, bytes) = match media {
        Media::Put {
            content_type,
            bytes,
        } => (Method::PUT, content_type, bytes),
        Media::Delete => (Method::DELETE, "application/octet-stream", Vec::new()),
    };
    // A second try after a lost connection or a function that was starting.
    for last in [false, true] {
        let response = call(state, method.clone(), &path, content_type, bytes.clone()).await;
        match response {
            Some(response) if response.status().is_success() => return Ok(()),
            Some(response) if last || response.status().is_client_error() => {
                tracing::error!(status = %response.status(), name, "forum-media refused a file");
                return Err(ApiError::unavailable());
            }
            None if last => return Err(ApiError::unavailable()),
            _ => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
        }
    }
    Err(ApiError::unavailable())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailItem {
    pub kind: String,
    pub actor: Option<String>,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailRequest {
    pub account_id: Uuid,
    pub language: String,
    /// daily or weekly
    pub period: String,
    pub items: Vec<MailItem>,
    pub unsubscribe_url: String,
}

#[derive(Debug, PartialEq)]
pub enum MailOutcome {
    Sent,
    /// The account has no address that can receive it.
    Skipped,
    /// Not sent, for certain: it can be tried another day.
    Refused,
    /// No answer: it may have been sent, so it is not tried again.
    Unknown,
}

pub async fn call_mail(state: &AppState, mail: &MailRequest) -> MailOutcome {
    let Ok(body) = serde_json::to_vec(mail) else {
        return MailOutcome::Refused;
    };
    let Some(response) = call(state, Method::POST, "/forum-mail", "application/json", body).await
    else {
        return MailOutcome::Unknown;
    };
    match response.status().as_u16() {
        204 => MailOutcome::Skipped,
        200..=299 => MailOutcome::Sent,
        504 => MailOutcome::Unknown,
        status => {
            tracing::error!(status, "forum-mail refused a summary");
            MailOutcome::Refused
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same values are in functions/_shared/forum-signature.test.ts: both halves agree.
    #[test]
    fn signature_of_reference() {
        assert_eq!(
            signature(
                "a-secret-of-at-least-thirty-two-characters",
                1_800_000_000,
                "11111111-1111-4111-8111-111111111111".parse().unwrap(),
                "PUT",
                "/forum-media/22222222-2222-4222-8222-222222222222/640.webp",
                "image/webp",
                b"image",
            ),
            "5d213919e321ea5dbb9436b725e2ea1734fb0827353e77a34f6a96b26e6ee08e"
        );
    }
}
