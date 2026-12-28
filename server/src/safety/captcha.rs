//! Cloudflare Turnstile, checked by the server. New members answer it before each post.

use serde::Deserialize;
use serde_json::json;

use crate::app::AppState;
use crate::context::Context;
use crate::error::ApiError;

const VERIFY: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
/// The `action` the forum's widget is created with (web/src/islands). An answer solved for another
/// form of KmerHosting does not count here.
pub const ACTION: &str = "forum-post";

#[derive(Debug, Deserialize)]
struct Answer {
    success: bool,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    action: String,
}

fn accepted(answer: &Answer, host: &str) -> bool {
    answer.success && answer.hostname.eq_ignore_ascii_case(host) && answer.action == ACTION
}

/// `https://forum.kmerhosting.com` is `forum.kmerhosting.com`.
fn host(origin: &str) -> &str {
    let host = origin.split("://").nth(1).unwrap_or_default();
    host.split(':').next().unwrap_or_default()
}

pub async fn verify(
    state: &AppState,
    context: &Context,
    answer: Option<&str>,
) -> Result<(), ApiError> {
    if state.config.insecure_local && state.config.turnstile_secret.is_none() {
        return Ok(());
    }
    // Without its keys nobody could tell a person from a program: new members wait.
    let Some(secret) = &state.config.turnstile_secret else {
        tracing::error!("TURNSTILE_SECRET_KEY is missing: new members cannot post");
        return Err(ApiError::unavailable());
    };
    let answer = answer.map(str::trim).filter(|text| !text.is_empty());
    let Some(token) = answer else {
        return Err(ApiError::forbidden("captcha_required"));
    };
    let failed = || ApiError::forbidden("captcha_failed");
    if token.len() > 2048 {
        return Err(failed());
    }
    let result = async {
        state
            .http
            .post(VERIFY)
            .timeout(std::time::Duration::from_secs(8))
            .json(&json!({
                "secret": secret,
                "response": token,
                "remoteip": context.ip.map(|ip| ip.to_string()),
            }))
            .send()
            .await?
            .json::<Answer>()
            .await
    }
    .await;
    match result {
        Ok(answer) if accepted(&answer, host(&state.config.origin)) => Ok(()),
        Ok(_) => Err(failed()),
        Err(error) => {
            // `without_url`: nothing of the request in the log.
            tracing::error!(error = %error.without_url(), "the captcha could not be checked");
            Err(failed())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_counts_for_this_form_only() {
        let answer = |success, hostname: &str, action: &str| Answer {
            success,
            hostname: hostname.into(),
            action: action.into(),
        };
        let host = host("https://forum.kmerhosting.com");
        assert_eq!(host, "forum.kmerhosting.com");
        assert!(accepted(&answer(true, host, ACTION), host));
        assert!(!accepted(&answer(false, host, ACTION), host));
        assert!(!accepted(
            &answer(true, "dash.kmerhosting.com", ACTION),
            host
        ));
        assert!(!accepted(&answer(true, host, "sign-in"), host));
        assert!(!accepted(
            &serde_json::from_str(r#"{"success":true}"#).unwrap(),
            host
        ));
    }
}
