//! What the server does by itself: the numbers of the finished days with the daily cleaning, and
//! the end of timed sanctions. No timer asks the database unless there is something to do.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use time::{OffsetDateTime, Time};

use crate::app::Shared;
use crate::error::ApiError;

/// 07:00 UTC: the project's other nightly work is over by then.
const CLOSE_AT: Time = time::macros::time!(7:00);
const SANCTIONS_EVERY: Duration = Duration::from_secs(600);

/// When the next timed sanction ends (Unix seconds). There is one server, so it knows them all.
static NEXT_END: AtomicI64 = AtomicI64::new(i64::MAX);

/// A sanction with an end was just given.
pub fn sanction_until(end: OffsetDateTime) {
    NEXT_END.fetch_min(end.unix_timestamp(), Ordering::Relaxed);
}

pub fn spawn(state: &Shared) {
    let shared = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(until_next(OffsetDateTime::now_utc(), CLOSE_AT)).await;
            if let Err(error) = close_day(&shared).await {
                tracing::error!(code = error.code, "the daily work failed");
            }
        }
    });
    let shared = state.clone();
    tokio::spawn(async move {
        // 0: not read yet, so the first turn asks the database.
        NEXT_END.store(0, Ordering::Relaxed);
        let mut turn = tokio::time::interval(SANCTIONS_EVERY);
        turn.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            turn.tick().await;
            if NEXT_END.load(Ordering::Relaxed) > OffsetDateTime::now_utc().unix_timestamp() {
                continue;
            }
            if let Err(error) = end_sanctions(&shared).await {
                tracing::error!(code = error.code, "timed sanctions were not ended");
            }
        }
    });
}

/// Writes yesterday's numbers and removes what is no longer needed.
pub async fn close_day(state: &Shared) -> Result<(), ApiError> {
    let mut tx = state.db.begin_server().await?;
    sqlx::query("select forum.server_close_day()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn end_sanctions(state: &Shared) -> Result<(), ApiError> {
    // One given while the query runs keeps its own, earlier, date.
    NEXT_END.store(i64::MAX, Ordering::Relaxed);
    let result = async {
        let mut tx = state.db.begin_server().await?;
        let next: Option<OffsetDateTime> =
            sqlx::query_scalar("select forum.server_expire_sanctions()")
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        Ok::<_, ApiError>(next)
    }
    .await;
    match result {
        Ok(next) => {
            if let Some(next) = next {
                sanction_until(next);
            }
            Ok(())
        }
        Err(error) => {
            // Again at the next turn.
            NEXT_END.store(0, Ordering::Relaxed);
            Err(error)
        }
    }
}

fn until_next(now: OffsetDateTime, at: Time) -> Duration {
    let mut next = now.replace_time(at);
    if next <= now {
        next += time::Duration::DAY;
    }
    (next - now).unsigned_abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn the_next_seven_o_clock() {
        let hour = |hours: u64| Duration::from_secs(hours * 3600);
        assert_eq!(
            until_next(datetime!(2026-12-28 5:00 UTC), CLOSE_AT),
            hour(2)
        );
        assert_eq!(
            until_next(datetime!(2026-12-28 7:00 UTC), CLOSE_AT),
            hour(24)
        );
        assert_eq!(
            until_next(datetime!(2026-12-31 8:00 UTC), CLOSE_AT),
            hour(23)
        );
    }
}
