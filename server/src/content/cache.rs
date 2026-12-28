//! Pages of anonymous visitors, kept a few seconds, and the count of views. Only what a page says
//! is kept: the nonce, the visitor and the language of the shell are added by `page::render` to
//! every answer.

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

use crate::app::Shared;
use crate::context::Context;
use crate::error::ApiError;
use crate::page::{self, Page};

const LIFE: Duration = Duration::from_secs(20);
const MOST_PAGES: usize = 500;
const MOST_BYTES: usize = 32 * 1024 * 1024;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Kept {
    at: Instant,
    bytes: usize,
    page: Page,
}

#[derive(Default)]
struct Entries {
    pages: HashMap<String, Kept>,
    bytes: usize,
    /// Grows at each `clear`: a page read before is not kept after.
    round: u64,
}

#[derive(Default)]
pub struct Pages {
    entries: Mutex<Entries>,
}

impl Pages {
    /// The page kept under this key, or the one `build` makes. Someone signed in always gets a
    /// fresh one. `key` holds only values that were checked, so nobody can fill the memory with
    /// addresses that mean the same page.
    pub async fn get(
        &self,
        context: &Context,
        key: &str,
        build: impl Future<Output = Result<Page, ApiError>>,
    ) -> Result<Page, ApiError> {
        if context.session.is_some() {
            return build.await;
        }
        let key = format!("{} {} {key}", context.locale, context.theme);
        let round = {
            let entries = lock(&self.entries);
            if let Some(kept) = entries.pages.get(&key)
                && kept.at.elapsed() < LIFE
            {
                return Ok(kept.page.clone());
            }
            entries.round
        };
        let mut page = build.await?;
        let main = page.main.into_string();
        let bytes = main.len() + key.len() + 2_000;
        let personal = main.contains(&context.nonce);
        page.main = page::raw(main);
        // Something written for this one answer must not go to the next visitor.
        if !personal && bytes < MOST_BYTES / 16 {
            let mut entries = lock(&self.entries);
            if entries.round == round {
                if entries.pages.len() >= MOST_PAGES || entries.bytes + bytes > MOST_BYTES {
                    entries.pages.retain(|_, kept| kept.at.elapsed() < LIFE);
                    if entries.pages.len() >= MOST_PAGES || entries.bytes + bytes > MOST_BYTES {
                        entries.pages.clear();
                    }
                    entries.bytes = entries.pages.values().map(|kept| kept.bytes).sum();
                }
                let kept = Kept {
                    at: Instant::now(),
                    bytes,
                    page: page.clone(),
                };
                entries.bytes += bytes;
                if let Some(old) = entries.pages.insert(key, kept) {
                    entries.bytes -= old.bytes;
                }
            }
        }
        Ok(page)
    }

    /// After any change of what everyone can read.
    pub fn clear(&self) {
        let mut entries = lock(&self.entries);
        entries.pages.clear();
        entries.bytes = 0;
        entries.round += 1;
    }
}

// Views ----------------------------------------------------------------------------------------

const SAME_VISIT: Duration = Duration::from_secs(6 * 3600);
const MOST_VISITS: usize = 200_000;

struct Visits {
    since: Instant,
    /// Hash of a topic with its reader, by a key that changes with each start.
    seen: HashSet<u64>,
    counts: HashMap<i64, u32>,
}

pub struct Views {
    keys: RandomState,
    visits: Mutex<Visits>,
}

impl Default for Views {
    fn default() -> Self {
        Self {
            keys: RandomState::new(),
            visits: Mutex::new(Visits {
                since: Instant::now(),
                seen: HashSet::new(),
                counts: HashMap::new(),
            }),
        }
    }
}

/// A program rather than a person, by what it says of itself.
fn is_program(agent: &str) -> bool {
    let agent = agent.to_ascii_lowercase();
    agent.len() < 20
        || !agent.starts_with("mozilla/")
        || [
            "bot",
            "crawl",
            "spider",
            "slurp",
            "preview",
            "headless",
            "lighthouse",
            "+http",
            "monitor",
            "facebookexternalhit",
            "bytespider",
            "chatgpt",
            "claude",
            "perplexity",
        ]
        .iter()
        .any(|word| agent.contains(word))
}

impl Views {
    /// One view per reader and topic every six hours. Programs do not count, nor pages the
    /// browser fetches in advance.
    pub fn add(&self, context: &Context, headers: &HeaderMap, topic: i64) {
        let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        let early = header("sec-purpose")
            .or_else(|| header("purpose"))
            .is_some();
        if early || is_program(header("user-agent").unwrap_or_default()) {
            return;
        }
        let reader = match context.member_id() {
            Some(id) => format!("member {id}").into_bytes(),
            None if context.ip_hash.is_empty() => return,
            None => context.ip_hash.clone(),
        };
        let visit = self.keys.hash_one((topic, reader));
        let mut visits = lock(&self.visits);
        if visits.since.elapsed() > SAME_VISIT || visits.seen.len() >= MOST_VISITS {
            visits.seen.clear();
            visits.since = Instant::now();
        }
        if visits.seen.insert(visit) {
            *visits.counts.entry(topic).or_default() += 1;
        }
    }

    /// Writes what was counted since the last time.
    pub async fn flush(&self, state: &Shared) -> Result<(), ApiError> {
        let counts = std::mem::take(&mut lock(&self.visits).counts);
        if counts.is_empty() {
            return Ok(());
        }
        let object: serde_json::Map<String, serde_json::Value> = counts
            .iter()
            .map(|(topic, views)| (topic.to_string(), (*views).into()))
            .collect();
        let written: Result<(), ApiError> = async {
            let mut tx = state.db.begin_server().await?;
            sqlx::query("select forum.server_add_views($1)")
                .bind(serde_json::Value::Object(object))
                .execute(&mut *tx)
                .await?;
            Ok(tx.commit().await?)
        }
        .await;
        if written.is_err() {
            let mut visits = lock(&self.visits);
            for (topic, views) in counts {
                *visits.counts.entry(topic).or_default() += views;
            }
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maud::html;

    fn context() -> Context {
        Context {
            locale: "en",
            prefixed: false,
            path: "/".into(),
            query: None,
            theme: "white",
            nonce: "0123456789abcdef".into(),
            ip: None,
            ip_hash: vec![1, 2, 3],
            session: None,
        }
    }

    async fn page(pages: &Pages, context: &Context, key: &str, text: &str) -> String {
        let build = async { Ok(Page::new("t", "d", html! { (text) })) };
        pages
            .get(context, key, build)
            .await
            .unwrap()
            .main
            .into_string()
    }

    #[tokio::test]
    async fn visitors_share_a_page_and_members_do_not() {
        let pages = Pages::default();
        let visitor = context();
        assert_eq!(page(&pages, &visitor, "/", "one").await, "one");
        assert_eq!(page(&pages, &visitor, "/", "two").await, "one");
        let mut french = context();
        french.locale = "fr";
        assert_eq!(page(&pages, &french, "/", "three").await, "three");
        let mut member = context();
        member.session = Some(crate::context::Session {
            member: None,
            csrf_token: "secret".into(),
            aal2: false,
            token_hash: Vec::new(),
        });
        assert_eq!(page(&pages, &member, "/", "mine").await, "mine");
        assert_eq!(page(&pages, &visitor, "/", "four").await, "one");
        pages.clear();
        assert_eq!(page(&pages, &visitor, "/", "five").await, "five");
    }

    #[tokio::test]
    async fn a_page_read_before_a_change_is_not_kept() {
        let pages = Pages::default();
        let visitor = context();
        let build = async {
            pages.clear();
            Ok(Page::new("t", "d", html! { "old" }))
        };
        pages.get(&visitor, "/", build).await.unwrap();
        assert_eq!(page(&pages, &visitor, "/", "new").await, "new");
    }

    #[tokio::test]
    async fn a_nonce_is_never_kept_and_memory_is_bounded() {
        let pages = Pages::default();
        let visitor = context();
        page(&pages, &visitor, "/", "x 0123456789abcdef").await;
        assert!(lock(&pages.entries).pages.is_empty());
        for number in 0..MOST_PAGES * 2 {
            page(&pages, &visitor, &format!("/{number}"), "x").await;
        }
        let entries = lock(&pages.entries);
        assert!(entries.pages.len() <= MOST_PAGES);
        let sum: usize = entries.pages.values().map(|kept| kept.bytes).sum();
        assert_eq!(sum, entries.bytes);
    }

    #[test]
    fn views_count_people_once() {
        let views = Views::default();
        let browser = |agent: &str| {
            let mut headers = HeaderMap::new();
            headers.insert("user-agent", agent.parse().unwrap());
            headers
        };
        let firefox =
            browser("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0");
        let mut other = context();
        other.ip_hash = vec![9];
        views.add(&context(), &firefox, 5);
        views.add(&context(), &firefox, 5);
        views.add(&other, &firefox, 5);
        views.add(&context(), &firefox, 6);
        for agent in [
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
            "curl/8.5.0",
            "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; GPTBot/1.1",
        ] {
            other.ip_hash.push(1);
            views.add(&other, &browser(agent), 5);
        }
        let mut early = firefox.clone();
        early.insert("sec-purpose", "prefetch".parse().unwrap());
        other.ip_hash.push(1);
        views.add(&other, &early, 5);
        let counts = &lock(&views.visits).counts;
        assert_eq!((counts[&5], counts[&6]), (2, 1));
    }
}
