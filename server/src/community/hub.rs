//! The open tabs of the members. `wake` only notes who has something new; one task then reads the
//! new notifications, member after member, so a post with a thousand followers asks one connection
//! of the pool, not all of them.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use axum::response::sse::Event;
use futures_util::Stream;
use tokio::sync::{Notify, mpsc};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

use super::notifications::{self, BURST};
use crate::app::{AppState, Shared};
use crate::error::ApiError;

/// Tabs of one member that get events; a sixth one is refused and works without.
const STREAMS_PER_MEMBER: usize = 5;
/// Streams of the whole server.
const STREAMS: usize = 5000;
/// Events that wait for a slow tab. A tab that lags more is closed and comes back.
const QUEUE: usize = 32;

struct Tab {
    number: u64,
    session: Vec<u8>,
    /// The last notification sent to it.
    last: i64,
    events: mpsc::Sender<Event>,
}

#[derive(Default)]
struct Tabs {
    by_member: HashMap<i64, Vec<Tab>>,
    count: usize,
    next_number: u64,
    waiting: BTreeSet<i64>,
    closed: bool,
}

impl Tabs {
    fn keep(&mut self, member: i64, keep: impl FnMut(&mut Tab) -> bool) {
        if let Some(tabs) = self.by_member.get_mut(&member) {
            let before = tabs.len();
            tabs.retain_mut(keep);
            self.count -= before - tabs.len();
            if tabs.is_empty() {
                self.by_member.remove(&member);
                self.waiting.remove(&member);
            }
        }
    }
}

/// Open event streams, by member.
#[derive(Default)]
pub struct Hub {
    tabs: Mutex<Tabs>,
    work: Notify,
}

/// Forgets the tab when its stream is dropped, which is how a closed connection shows.
struct Forget {
    state: Shared,
    member: i64,
    number: u64,
}

impl Drop for Forget {
    fn drop(&mut self) {
        self.state
            .hub
            .tabs()
            .keep(self.member, |tab| tab.number != self.number);
    }
}

impl Hub {
    fn tabs(&self) -> std::sync::MutexGuard<'_, Tabs> {
        self.tabs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn wake(&self, members: &[i64]) {
        let mut tabs = self.tabs();
        let tabs = &mut *tabs;
        let before = tabs.waiting.len();
        tabs.waiting.extend(
            members
                .iter()
                .filter(|member| tabs.by_member.contains_key(member)),
        );
        if tabs.waiting.len() > before {
            self.work.notify_one();
        }
    }

    pub(super) fn open(
        &self,
        state: &Shared,
        member: i64,
        session: Vec<u8>,
        last: i64,
    ) -> Result<impl Stream<Item = Event> + use<>, ApiError> {
        let mut tabs = self.tabs();
        if tabs.closed || tabs.count >= STREAMS {
            return Err(ApiError::unavailable());
        }
        if tabs
            .by_member
            .get(&member)
            .is_some_and(|open| open.len() >= STREAMS_PER_MEMBER)
        {
            return Err(ApiError::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
            ));
        }
        let (events, receiver) = mpsc::channel(QUEUE);
        tabs.next_number += 1;
        tabs.count += 1;
        let number = tabs.next_number;
        tabs.by_member.entry(member).or_default().push(Tab {
            number,
            session,
            last,
            events,
        });
        drop(tabs);
        let forget = Forget {
            state: state.clone(),
            member,
            number,
        };
        Ok(ReceiverStream::new(receiver).map(move |event| {
            let _ = &forget;
            event
        }))
    }

    pub(super) fn close_session(&self, session: &[u8]) {
        let mut tabs = self.tabs();
        let members: Vec<i64> = tabs
            .by_member
            .iter()
            .filter(|(_, open)| open.iter().any(|tab| tab.session == session))
            .map(|(member, _)| *member)
            .collect();
        for member in members {
            tabs.keep(member, |tab| tab.session != session);
        }
    }

    pub(super) fn close_all(&self) {
        let mut tabs = self.tabs();
        *tabs = Tabs {
            closed: true,
            next_number: tabs.next_number,
            ..Tabs::default()
        };
    }

    /// Open streams of a member.
    pub fn open_tabs(&self, member: i64) -> usize {
        self.tabs().by_member.get(&member).map_or(0, Vec::len)
    }
}

/// Runs as long as the server.
pub(super) async fn deliver(state: Shared) {
    loop {
        let next = state.hub.tabs().waiting.pop_first();
        match next {
            None => state.hub.work.notified().await,
            Some(member) => {
                if let Err(error) = deliver_to(&state, member).await {
                    // They come with the next one: `last` has not moved.
                    tracing::warn!(code = error.code, "notifications were not sent");
                }
            }
        }
    }
}

async fn deliver_to(state: &AppState, member: i64) -> Result<(), ApiError> {
    let (sessions, oldest) = {
        let tabs = state.hub.tabs();
        let Some(open) = tabs.by_member.get(&member) else {
            return Ok(());
        };
        let sessions: Vec<Vec<u8>> = open.iter().map(|tab| tab.session.clone()).collect();
        (sessions, open.iter().map(|tab| tab.last).min().unwrap_or(0))
    };
    let mut tx = state.db.begin_as(Some(member), false).await?;
    let mut items = notifications::load(state, &mut tx, member, oldest, i64::MAX, BURST).await?;
    let unread = notifications::unread(&mut tx, member).await?;
    // A stream outlives the request that opened it. Its session is asked again, and last: nothing
    // written after the end of a session is sent on its stream.
    let live: Vec<Vec<u8>> = sqlx::query_scalar("select forum.server_live_sessions($1)")
        .bind(&sessions)
        .fetch_all(&mut *tx)
        .await?;
    drop(tx);
    items.reverse();
    state.hub.tabs().keep(member, |tab| {
        // Opened since: its own turn comes.
        if !sessions.contains(&tab.session) {
            return true;
        }
        live.contains(&tab.session)
            && items.iter().all(|item| {
                if item.id <= tab.last {
                    return true;
                }
                tab.last = item.id;
                tab.events
                    .try_send(notifications::event(item, unread))
                    .is_ok()
            })
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stopping_the_server_ends_every_stream() {
        let config = crate::config::Config::from_lookup(|name| {
            (name == "DATABASE_URL").then(|| "postgres://nobody@127.0.0.1:1/none".to_string())
        })
        .unwrap();
        let state = AppState::new(config).unwrap();
        let first = state.hub.open(&state, 1, vec![1], 0).unwrap();
        let second = state.hub.open(&state, 2, vec![2], 0).unwrap();
        state.hub.close_all();
        assert_eq!(
            first.collect::<Vec<_>>().await.len() + second.collect::<Vec<_>>().await.len(),
            0
        );
        assert!(state.hub.open(&state, 1, vec![1], 0).is_err());
        assert_eq!(state.hub.tabs().count, 0);
    }

    #[test]
    fn only_open_tabs_are_worth_waking() {
        let hub = Hub::default();
        hub.wake(&[1, 2, 3]);
        assert!(hub.tabs().waiting.is_empty());
    }
}
