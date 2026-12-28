//! The sign-in code that the forum-auth function hands to the dashboard: JSON sealed with
//! AES-256-GCM, `base64url(nonce || ciphertext || tag)`. functions/forum-auth/index.ts writes it.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

/// Bound to the ciphertext: a code of another purpose or version does not open.
const PURPOSE: &[u8] = b"kmerhosting-forum-sign-in:v1";
const VERSION: u8 = 1;
/// Longest life accepted, whatever the code says.
const MAX_LIFE: i64 = 60;
/// Difference allowed between the clocks of the function and of this server.
const CLOCK_SKEW: i64 = 10;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Claims {
    pub v: u8,
    /// Single use.
    pub jti: Uuid,
    /// The KmerHosting account and its dashboard session.
    pub sub: Uuid,
    pub sid: Uuid,
    pub aal: String,
    /// base64url(sha256(verifier)), PKCE S256.
    pub challenge: String,
    pub iat: i64,
    pub exp: i64,
}

pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Used by the tests; in production the function seals.
pub fn seal(key: &[u8; 32], claims: &Claims) -> String {
    let nonce: [u8; 12] = rand::random();
    let text = serde_json::to_vec(claims).expect("claims are plain JSON");
    let sealed = Aes256Gcm::new(key.into())
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &text,
                aad: PURPOSE,
            },
        )
        .expect("a short text can be sealed");
    URL_SAFE_NO_PAD.encode([nonce.as_slice(), &sealed].concat())
}

/// The claims of a code that is authentic, in date, and made for this browser's verifier.
pub fn open(key: &[u8; 32], code: &str, verifier: &str, now: i64) -> Option<Claims> {
    if code.len() > 2048 {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(code).ok()?;
    let (nonce, sealed) = bytes.split_at_checked(12)?;
    let text = Aes256Gcm::new(key.into())
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: sealed,
                aad: PURPOSE,
            },
        )
        .ok()?;
    let claims: Claims = serde_json::from_slice(&text).ok()?;
    let in_date = claims.exp > now
        && claims.iat <= now + CLOCK_SKEW
        && claims.exp > claims.iat
        && claims.exp - claims.iat <= MAX_LIFE;
    let same_browser: bool = challenge(verifier)
        .as_bytes()
        .ct_eq(claims.challenge.as_bytes())
        .into();
    (claims.v == VERSION
        && in_date
        && same_browser
        && matches!(claims.aal.as_str(), "aal1" | "aal2"))
    .then_some(claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];
    const NOW: i64 = 1_800_000_000;

    fn claims() -> Claims {
        Claims {
            v: 1,
            jti: Uuid::new_v4(),
            sub: Uuid::new_v4(),
            sid: Uuid::new_v4(),
            aal: "aal1".into(),
            challenge: challenge("verifier"),
            iat: NOW,
            exp: NOW + 60,
        }
    }

    #[test]
    fn opens_only_what_was_sealed_for_this_browser() {
        let claims = claims();
        let code = seal(&KEY, &claims);
        assert_eq!(open(&KEY, &code, "verifier", NOW + 5), Some(claims));
        assert_eq!(open(&KEY, &code, "another", NOW + 5), None);
        assert_eq!(open(&[8; 32], &code, "verifier", NOW + 5), None);
        assert_eq!(open(&KEY, &code, "verifier", NOW + 60), None);
        let mut bytes = URL_SAFE_NO_PAD.decode(&code).unwrap();
        for index in 0..bytes.len() {
            bytes[index] ^= 1;
            let changed = URL_SAFE_NO_PAD.encode(&bytes);
            assert_eq!(
                open(&KEY, &changed, "verifier", NOW + 5),
                None,
                "byte {index}"
            );
            bytes[index] ^= 1;
        }
        for text in ["", "a", "%%%", &"A".repeat(5000)] {
            assert_eq!(open(&KEY, text, "verifier", NOW), None);
        }
    }

    /// Written by functions/forum-auth/issue.ts with this key at this time: both halves agree.
    #[test]
    fn opens_a_code_of_the_function() {
        let code = "1Itdyp_dDTeSDOcvPF3s4K-fTkIiognd44qPktKQEo5uHc9zHp3f64wpzTslb-7KMqOfKELFnDMdtb064RZYZ0tARnnxGLKkqMbAGdlyROAmMTEn6iM9PSQlE-1RnF_MBK5aV7tNGaYcxthbpHg2CoZkBnv5iYNHzeqs-oQtH1KLA_R0uP-il6ZSM9eV9YtcTA3JkGcYrpCR36kXcv6mikV79wEm5jY30qfiSMPe_V31ac0EEjihC4qfIrNAD406SVl9VkvzuIYIQhVPtbqnPUiCCIOFs3HCjdgKIgVpueGb6PxKJ-x67uwBOib9F1VEymjxhgS82Y7SOQxFb8zB6WPNaIONElCEHqzHjFCsCAWpjiE";
        let claims = open(&KEY, code, "verifier", NOW + 5).expect("the same format");
        assert_eq!(
            claims.sub.to_string(),
            "33333333-3333-4333-8333-333333333333"
        );
        assert_eq!(
            claims.sid.to_string(),
            "44444444-4444-4444-8444-444444444444"
        );
        assert_eq!((claims.aal.as_str(), claims.exp), ("aal2", NOW + 60));
    }

    #[test]
    fn refuses_a_code_with_a_wrong_claim() {
        for change in [
            |c: &mut Claims| c.v = 2,
            |c: &mut Claims| c.exp = NOW + 3600,
            |c: &mut Claims| c.iat = NOW + 30,
            |c: &mut Claims| c.aal = "aal3".into(),
        ] {
            let mut claims = claims();
            change(&mut claims);
            assert_eq!(open(&KEY, &seal(&KEY, &claims), "verifier", NOW), None);
        }
    }

    #[test]
    fn another_purpose_does_not_open() {
        let nonce = [1u8; 12];
        let sealed = Aes256Gcm::new((&KEY).into())
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &serde_json::to_vec(&claims()).unwrap(),
                    aad: b"something-else",
                },
            )
            .unwrap();
        let code = URL_SAFE_NO_PAD.encode([nonce.as_slice(), &sealed].concat());
        assert_eq!(open(&KEY, &code, "verifier", NOW), None);
    }
}
