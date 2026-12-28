//! How often things may be done. Limits per minute are counted in memory, limits per hour and per
//! day in the database (forum.rate_events), so a restart does not reset them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use super::words::WordRule;
use crate::app::AppState;
use crate::error::ApiError;

/// One number for each trust level, 0 to 4.
type Levels = [u32; 5];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub minute: Levels,
    pub hour: Option<Levels>,
    pub day: Option<Levels>,
    /// For one address, whoever uses it. Wide: a school or a phone network shares one.
    pub ip_hour: Option<u32>,
    pub ip_day: Option<u32>,
}

const fn quick(minute: Levels) -> Limit {
    Limit {
        minute,
        hour: None,
        day: None,
        ip_hour: None,
        ip_day: None,
    }
}

/// Used when the setting `limits` says nothing else (its own first values, in db/020_security.sql,
/// are the same). The setting has the same names:
/// `{"topic": {"minute": [..5], "hour": [..5], "day": [..5], "ipHour": n, "ipDay": n},
/// "reply": [..5 per day], "links": [..5 per post]}`. An action that is not listed here: `OTHER`.
const DEFAULTS: &[(&str, Limit)] = &[
    (
        "topic",
        Limit {
            minute: [2, 2, 3, 5, 20],
            hour: Some([2, 4, 10, 15, 100]),
            day: Some([3, 10, 30, 50, 500]),
            ip_hour: Some(20),
            ip_day: Some(60),
        },
    ),
    (
        "reply",
        Limit {
            minute: [3, 5, 10, 15, 30],
            hour: Some([5, 15, 40, 60, 200]),
            day: Some([10, 60, 200, 300, 1000]),
            ip_hour: Some(100),
            ip_day: Some(400),
        },
    ),
    (
        "edit",
        Limit {
            minute: [5, 10, 15, 20, 40],
            hour: Some([20, 40, 80, 150, 600]),
            day: Some([40, 100, 300, 500, 3000]),
            ip_hour: None,
            ip_day: None,
        },
    ),
    (
        "vote",
        Limit {
            minute: [10, 20, 30, 30, 60],
            hour: None,
            day: Some([30, 150, 300, 500, 2000]),
            ip_hour: None,
            ip_day: Some(1000),
        },
    ),
    (
        "reaction",
        Limit {
            minute: [10, 20, 30, 30, 60],
            hour: None,
            day: Some([30, 150, 300, 500, 2000]),
            ip_hour: None,
            ip_day: Some(1000),
        },
    ),
    (
        "follow",
        Limit {
            minute: [10, 20, 30, 30, 60],
            hour: None,
            day: Some([60, 200, 500, 800, 2000]),
            ip_hour: None,
            ip_day: None,
        },
    ),
    (
        "bookmark",
        Limit {
            minute: [20, 30, 40, 40, 60],
            hour: None,
            day: Some([200, 500, 800, 1000, 2000]),
            ip_hour: None,
            ip_day: None,
        },
    ),
    (
        "report",
        Limit {
            minute: [3, 5, 5, 10, 30],
            hour: None,
            day: Some([5, 20, 40, 60, 500]),
            ip_hour: None,
            ip_day: Some(200),
        },
    ),
    (
        "upload",
        Limit {
            minute: [3, 10, 15, 20, 30],
            hour: Some([5, 30, 60, 100, 300]),
            day: Some([5, 40, 100, 200, 1000]),
            ip_hour: None,
            ip_day: Some(400),
        },
    ),
    (
        "settings",
        Limit {
            minute: [10, 10, 10, 10, 20],
            hour: None,
            day: Some([50, 100, 100, 100, 500]),
            ip_hour: None,
            ip_day: None,
        },
    ),
    (
        "welcome",
        Limit {
            minute: [20; 5],
            hour: None,
            day: None,
            ip_hour: Some(100),
            ip_day: Some(300),
        },
    ),
    ("sign_in", quick([60; 5])),
    ("handle", quick([40; 5])),
    ("search", quick([20, 40, 60, 60, 120])),
    ("similar", quick([20, 30, 40, 40, 60])),
    ("preview", quick([30, 40, 60, 60, 120])),
];
const OTHER: Limit = quick([60, 60, 90, 120, 240]);
pub const DEFAULT_LINKS: Levels = [1, 3, 10, 50, 100];
const DEFAULT_FIRST_POSTS: i32 = 2;

pub struct Rules {
    limits: HashMap<&'static str, Limit>,
    pub links: Levels,
    pub first_posts: i32,
    pub words: Vec<WordRule>,
}

impl Rules {
    pub fn limit(&self, action: &str) -> Limit {
        self.limits.get(action).copied().unwrap_or(OTHER)
    }

    /// From `forum.server_safety_rules()`. A part that is missing or wrong keeps its default: a
    /// typing mistake in the settings must not open or close the forum.
    pub fn read(value: &Value) -> Self {
        // Five numbers; null is "no limit".
        let levels = |value: &Value| -> Option<Levels> {
            let list = value.as_array()?;
            let mut out = [u32::MAX; 5];
            for (slot, value) in out.iter_mut().zip(list) {
                if !value.is_null() {
                    *slot = value
                        .as_u64()
                        .and_then(|number| u32::try_from(number).ok())?;
                }
            }
            (list.len() == 5).then_some(out)
        };
        let number = |value: &Value| value.as_u64().and_then(|number| u32::try_from(number).ok());
        let set = &value["limits"];
        let limits = DEFAULTS
            .iter()
            .map(|(action, default)| {
                let set = &set[*action];
                let mut limit = *default;
                if let Some(day) = levels(set) {
                    limit.day = Some(day);
                }
                limit.minute = levels(&set["minute"]).unwrap_or(limit.minute);
                limit.hour = levels(&set["hour"]).or(limit.hour);
                limit.day = levels(&set["day"]).or(limit.day);
                limit.ip_hour = number(&set["ipHour"]).or(limit.ip_hour);
                limit.ip_day = number(&set["ipDay"]).or(limit.ip_day);
                (*action, limit)
            })
            .collect();
        Self {
            limits,
            links: levels(&set["links"]).unwrap_or(DEFAULT_LINKS),
            first_posts: value["firstPosts"]
                .as_i64()
                .and_then(|number| i32::try_from(number).ok())
                .filter(|number| (0..=50).contains(number))
                .unwrap_or(DEFAULT_FIRST_POSTS),
            words: value["words"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|rule| WordRule::deserialize(rule).ok())
                .collect(),
        }
    }
}

const RULES_LIFE: Duration = Duration::from_secs(60);
const MINUTE: Duration = Duration::from_secs(60);
const MOST_COUNTERS: usize = 50_000;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    Member(i64),
    /// Signed in, without a forum name yet: the hash of the session.
    Session(Vec<u8>),
    Address(Vec<u8>),
}

/// Since when, and how many times.
type Counters = HashMap<(Who, &'static str), (Instant, u32)>;

#[derive(Default)]
pub struct Limits {
    rules: Mutex<Option<(Instant, Arc<Rules>)>>,
    counters: Mutex<Counters>,
}

impl Limits {
    /// The staff changed a word rule or a setting: read them again now.
    pub fn refresh(&self) {
        *self.rules.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// The rules, read from the database at most once a minute.
    pub async fn rules(&self, state: &AppState) -> Result<Arc<Rules>, ApiError> {
        if let Some((at, rules)) = &*self.rules.lock().unwrap_or_else(|e| e.into_inner())
            && at.elapsed() < RULES_LIFE
        {
            return Ok(rules.clone());
        }
        let value: Value = sqlx::query_scalar("select forum.server_safety_rules()")
            .fetch_one(state.db.pool())
            .await?;
        let rules = Arc::new(Rules::read(&value));
        *self.rules.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), rules.clone()));
        Ok(rules)
    }

    /// Counts one use in the current minute. `Err`: seconds to wait.
    pub fn minute(&self, who: Who, action: &'static str, most: u32) -> Result<(), u64> {
        let mut counters = self.counters.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if counters.len() >= MOST_COUNTERS {
            counters.retain(|_, (start, _)| now.duration_since(*start) < MINUTE);
            if counters.len() >= MOST_COUNTERS {
                // Many addresses at once: forget the lightest users, keep the heavy ones counted.
                counters.retain(|_, (_, used)| *used > 2);
            }
            if counters.len() >= MOST_COUNTERS {
                counters.clear();
            }
        }
        let (start, used) = counters.entry((who, action)).or_insert((now, 0));
        if now.duration_since(*start) >= MINUTE {
            (*start, *used) = (now, 0);
        }
        if *used >= most {
            return Err((MINUTE - now.duration_since(*start)).as_secs().max(1));
        }
        *used += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_change_only_what_they_name() {
        let plain = Rules::read(&json!({"limits": null, "firstPosts": null, "words": []}));
        assert_eq!(plain.limit("topic").day, Some([3, 10, 30, 50, 500]));
        assert_eq!(plain.links, DEFAULT_LINKS);
        assert_eq!(plain.first_posts, 2);
        assert_eq!(plain.limit("unknown"), OTHER);
        let set = Rules::read(&json!({
            "limits": {
                "topic": {"day": [1, 2, 3, 4, 5], "minute": "many", "ipDay": 7},
                "reply": [9, 9, 9, 9, 9],
                "vote": {"day": [1, 2]},
                "links": [0, 0, 0, 0, 0],
            },
            "firstPosts": 0,
            "words": [{"pattern": "x1", "match": "word", "action": "block"}, {"pattern": 3}],
        }));
        assert_eq!(set.limit("topic").day, Some([1, 2, 3, 4, 5]));
        assert_eq!(set.limit("topic").minute, plain.limit("topic").minute);
        assert_eq!(set.limit("topic").ip_day, Some(7));
        assert_eq!(set.limit("reply").day, Some([9; 5]));
        assert_eq!(set.limit("vote"), plain.limit("vote"));
        assert_eq!(
            (set.links, set.first_posts, set.words.len()),
            ([0; 5], 0, 1)
        );
    }

    #[test]
    fn counts_by_minute_and_stays_bounded() {
        let limits = Limits::default();
        let who = || Who::Member(1);
        assert!(limits.minute(who(), "vote", 2).is_ok());
        assert!(limits.minute(who(), "vote", 2).is_ok());
        assert!(
            limits
                .minute(who(), "vote", 2)
                .is_err_and(|wait| (1..=60).contains(&wait))
        );
        assert!(limits.minute(who(), "reply", 2).is_ok());
        assert!(limits.minute(Who::Member(2), "vote", 2).is_ok());
        for index in 0..MOST_COUNTERS as u64 + 10 {
            let address = index.to_le_bytes().to_vec();
            let _ = limits.minute(Who::Address(address), "search", 5);
        }
        assert!(limits.counters.lock().unwrap().len() <= MOST_COUNTERS);
        assert!(limits.minute(Who::Member(3), "vote", 0).is_err());
    }
}
