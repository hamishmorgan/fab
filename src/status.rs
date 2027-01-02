//! The status of the fab: whether the loop runs the tick, whether the last tick failed, and whether
//! the tick starts no runs because of the usage limit. The command `fab` records the end of each
//! tick in the one row of the table `ticks`, not as an event, so that a tick that does nothing adds
//! no event. The status only reads the store, so a read-only fab gives it too. It does not say
//! whether a run or a task goes well: their events say that.

use crate::{Store, tick};
use anyhow::Result;
use rusqlite::OptionalExtension;
use serde::Serialize;

/// The age of the last tick, in seconds, after which the loop probably does not run: ten pauses of
/// the loop, which is longer than a build of the newest code and a tick.
pub const STALE: u64 = 600;

/// The status of the fab at one time.
#[derive(Debug, Serialize)]
pub struct Status {
    /// The last tick, or none before the first tick.
    pub tick: Option<Tick>,
    /// There is no tick, or the last tick is older than [`STALE`]: the loop probably does not run.
    pub stale: bool,
    /// The time until which the tick starts no runs because of the usage limit, if that time is
    /// later than the time of the status.
    pub limited_until: Option<String>,
}

/// The end of the last tick.
#[derive(Debug, Serialize)]
pub struct Tick {
    /// The time of the end, in UTC.
    pub at: String,
    /// The error of the tick, or none when it succeeded.
    pub error: Option<String>,
}

/// Records the end of a tick at `at`, in seconds since 1970, with its error, if it failed. It
/// replaces the record of the tick before it, and records no event.
pub fn ticked(store: &mut Store, at: u64, error: Option<&str>) -> Result<()> {
    store.change(|tx| {
        tx.execute(
            "INSERT OR REPLACE INTO ticks (id, at, error) VALUES (1, ?1, ?2)",
            rusqlite::params![i64::try_from(at)?, error],
        )?;
        Ok(())
    })
}

/// The status of the fab at `now`, in seconds since 1970.
pub fn get(store: &Store, now: u64) -> Result<Status> {
    let conn = store.conn();
    let last: Option<(i64, Option<String>)> = conn
        .query_row("SELECT at, error FROM ticks WHERE id = 1", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let stale = last
        .as_ref()
        .is_none_or(|(at, _)| now.saturating_sub(u64::try_from(*at).unwrap_or(0)) > STALE);
    let tick = match last {
        Some((at, error)) => Some(Tick {
            at: time(store, u64::try_from(at)?)?,
            error,
        }),
        None => None,
    };
    let until = tick::paused_until(store)?;
    let limited_until = if now < until {
        Some(time(store, until)?)
    } else {
        None
    };
    Ok(Status {
        tick,
        stale,
        limited_until,
    })
}

/// A time in seconds since 1970, in UTC, in the form of the times of the events.
fn time(store: &Store, seconds: u64) -> Result<String> {
    Ok(store.conn().query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch')",
        [i64::try_from(seconds)?],
        |row| row.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 2027-01-02T03:04:05Z.
    const NOW: u64 = 1_798_859_045;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("store.db")).unwrap();
        (dir, store)
    }

    fn limited(store: &mut Store, until: u64) {
        store
            .change(|tx| {
                crate::event::record(tx, "fab", "run.limited", "task/1", &json!({"until": until}))
            })
            .unwrap();
    }

    #[test]
    fn a_fab_with_no_tick_is_stale() {
        let (_dir, store) = store();
        let status = get(&store, NOW).unwrap();
        assert!(status.tick.is_none());
        assert!(status.stale);
        assert!(status.limited_until.is_none());
    }

    #[test]
    fn the_status_has_the_time_of_the_last_tick_and_is_stale_only_after_a_while() {
        let (_dir, mut store) = store();
        ticked(&mut store, NOW - 60, None).unwrap();
        let status = get(&store, NOW).unwrap();
        let tick = status.tick.unwrap();
        assert_eq!(tick.at, "2027-01-02T03:03:05Z");
        assert!(tick.error.is_none());
        assert!(!status.stale);
        assert!(get(&store, NOW - 60 + STALE + 1).unwrap().stale);
    }

    #[test]
    fn the_newest_tick_replaces_the_last_one_with_its_error_and_adds_no_event() {
        let (_dir, mut store) = store();
        ticked(&mut store, NOW - 120, None).unwrap();
        ticked(&mut store, NOW, Some("the forge is down")).unwrap();
        let tick = get(&store, NOW).unwrap().tick.unwrap();
        assert_eq!(tick.at, "2027-01-02T03:04:05Z");
        assert_eq!(tick.error.as_deref(), Some("the forge is down"));
        ticked(&mut store, NOW, None).unwrap();
        assert!(get(&store, NOW).unwrap().tick.unwrap().error.is_none());
        let events = crate::event::list(&store, &crate::event::Filter::default()).unwrap();
        assert!(events.is_empty(), "{events:?}");
    }

    #[test]
    fn the_status_has_the_end_of_the_pause_at_the_usage_limit_until_it_passes_or_a_resume() {
        let (_dir, mut store) = store();
        limited(&mut store, NOW + 3600);
        let status = get(&store, NOW).unwrap();
        assert_eq!(
            status.limited_until.as_deref(),
            Some("2027-01-02T04:04:05Z")
        );
        assert!(get(&store, NOW + 3600).unwrap().limited_until.is_none());
        tick::resume(&mut store, "owner").unwrap();
        assert!(get(&store, NOW).unwrap().limited_until.is_none());
    }
}
