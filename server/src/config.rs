//! Settings, all from the environment. deploy/forum.env.example lists every name.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use crate::error::Error;

#[derive(Clone)]
pub struct Config {
    /// `HOST` (127.0.0.1) and `PORT` (28792).
    pub addr: SocketAddr,
    /// `WEB_DIST` (web/dist): the build of web/.
    pub web_dist: PathBuf,
    /// `FORUM_ORIGIN` (https://forum.kmerhosting.com): canonical addresses, Origin check, cookies.
    pub origin: String,
    /// `DASH_ORIGIN` (https://dash.kmerhosting.com).
    pub dash_origin: String,
    /// `DATABASE_URL`: the forum_app role. Required.
    pub database_url: String,
    /// `DATABASE_MAX_CONNECTIONS` (5).
    pub database_connections: u32,
    /// `FUNCTIONS_URL`: https://<project>.supabase.co/functions/v1, for forum-media and forum-mail.
    pub functions_url: Option<String>,
    /// `MEDIA_PUBLIC_URL`: https://<project>.supabase.co/storage/v1/object/public/forum-media.
    pub media_public_url: Option<String>,
    /// `FORUM_AUTH_KEY`: 32 bytes, base64. Seals the sign-in codes (shared with forum-auth).
    pub auth_key: Option<[u8; 32]>,
    /// `FORUM_FUNCTION_SECRET`: signs calls to forum-media and forum-mail.
    pub function_secret: Option<String>,
    /// `FORUM_IP_HASH_KEY`: keyed hash of visitor addresses. Random at each start when missing.
    pub ip_hash_key: Vec<u8>,
    /// `TURNSTILE_SITE_KEY` and `TURNSTILE_SECRET_KEY`. Without them new accounts cannot post.
    pub turnstile_site_key: Option<String>,
    pub turnstile_secret: Option<String>,
    /// `FORUM_EMBEDDINGS_DIR`: directory of the multilingual model. Missing: word search only.
    pub embeddings_dir: Option<PathBuf>,
    /// `FORUM_INSECURE_LOCAL=1`: plain HTTP on this computer (cookies without Secure, a captcha
    /// that always passes, POST /auth/dev). Refused unless FORUM_ORIGIN is a local address.
    pub insecure_local: bool,
}

impl Config {
    /// Where the forum's images are served, without the last slash.
    pub fn media_base(&self) -> &str {
        self.media_public_url.as_deref().unwrap_or("/media")
    }

    pub fn from_env() -> Result<Self, Error> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let value = |name: &str| {
            lookup(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let bad = |message: &str| Error::Config(message.to_string());
        let host: IpAddr = value("HOST")
            .unwrap_or_else(|| "127.0.0.1".into())
            .parse()
            .map_err(|_| bad("HOST must be an IP address"))?;
        let port: u16 = value("PORT")
            .unwrap_or_else(|| "28792".into())
            .parse()
            .map_err(|_| bad("PORT must be a port number"))?;
        let origin = |name: &str, default: &str| -> Result<String, Error> {
            let origin = value(name).unwrap_or_else(|| default.into());
            let rest = origin
                .strip_prefix("https://")
                .or_else(|| origin.strip_prefix("http://"));
            match rest {
                Some(host) if !host.is_empty() && !host.contains('/') => Ok(origin),
                _ => Err(Error::Config(format!(
                    "{name} must be an origin such as {default}"
                ))),
            }
        };
        let forum_origin = origin("FORUM_ORIGIN", "https://forum.kmerhosting.com")?;
        let local = forum_origin.starts_with("http://127.0.0.1")
            || forum_origin.starts_with("http://localhost");
        let insecure_local = value("FORUM_INSECURE_LOCAL").as_deref() == Some("1");
        if insecure_local && !local {
            return Err(bad("FORUM_INSECURE_LOCAL is only for a local FORUM_ORIGIN"));
        }
        if !insecure_local && !forum_origin.starts_with("https://") {
            return Err(bad("FORUM_ORIGIN must use https"));
        }
        let auth_key = match value("FORUM_AUTH_KEY") {
            None => None,
            Some(text) => {
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(text)
                    .ok()
                    .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
                    .ok_or_else(|| bad("FORUM_AUTH_KEY must be 32 bytes in base64"))?;
                Some(bytes)
            }
        };
        let ip_hash_key = value("FORUM_IP_HASH_KEY")
            .map(String::into_bytes)
            .unwrap_or_else(|| rand::random::<[u8; 32]>().to_vec());
        Ok(Self {
            addr: SocketAddr::new(host, port),
            web_dist: PathBuf::from(value("WEB_DIST").unwrap_or_else(|| "web/dist".into())),
            origin: forum_origin,
            dash_origin: origin("DASH_ORIGIN", "https://dash.kmerhosting.com")?,
            database_url: value("DATABASE_URL").ok_or_else(|| bad("DATABASE_URL is missing"))?,
            database_connections: value("DATABASE_MAX_CONNECTIONS")
                .map(|v| v.parse())
                .transpose()
                .map_err(|_| bad("DATABASE_MAX_CONNECTIONS must be a number"))?
                .unwrap_or(5),
            functions_url: value("FUNCTIONS_URL").map(|v| v.trim_end_matches('/').to_string()),
            media_public_url: value("MEDIA_PUBLIC_URL")
                .map(|v| v.trim_end_matches('/').to_string()),
            auth_key,
            function_secret: value("FORUM_FUNCTION_SECRET"),
            ip_hash_key,
            turnstile_site_key: value("TURNSTILE_SITE_KEY"),
            turnstile_secret: value("TURNSTILE_SECRET_KEY"),
            embeddings_dir: value("FORUM_EMBEDDINGS_DIR").map(PathBuf::from),
            insecure_local,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(pairs: &[(&str, &str)]) -> Result<Config, Error> {
        Config::from_lookup(|name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        })
    }

    #[test]
    fn defaults_and_refusals() {
        let ok = config(&[("DATABASE_URL", "postgres://x")]).unwrap();
        assert_eq!(ok.addr.to_string(), "127.0.0.1:28792");
        assert_eq!(ok.origin, "https://forum.kmerhosting.com");
        assert!(!ok.insecure_local);
        assert!(config(&[]).is_err());
        assert!(
            config(&[
                ("DATABASE_URL", "x"),
                ("FORUM_ORIGIN", "http://forum.kmerhosting.com")
            ])
            .is_err()
        );
        assert!(config(&[("DATABASE_URL", "x"), ("FORUM_INSECURE_LOCAL", "1")]).is_err());
        assert!(config(&[("DATABASE_URL", "x"), ("FORUM_AUTH_KEY", "c2hvcnQ=")]).is_err());
    }
}
