//! The status of the fab: whether the loop runs the tick, whether the last tick failed, whether
//! the tick starts no runs because of the usage limit, and the newest state of each usage limit.
//! The command `fab` writes the end of each tick to the file [`Layout::last_tick`], which each tick
//! replaces. The file is outside the store, so a tick that does nothing changes no record and adds
//! no event. The status only reads, so a read-only fab gives it too. It does not say whether a run
//! or a task goes well: their events say that.

use crate::layout::Layout;
use crate::{Store, limits, tick};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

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
    /// The newest state of each usage limit of the subscription, as [`limits::newest`] gives it.
    pub limits: Vec<limits::Reading>,
}

/// The end of the last tick.
#[derive(Debug, Serialize)]
pub struct Tick {
    /// The time of the end, in UTC.
    pub at: String,
    /// The error of the tick, or none when it succeeded.
    pub error: Option<String>,
}

/// The content of the file of the last tick.
#[derive(Serialize, Deserialize)]
struct Ended {
    /// In seconds since 1970.
    at: u64,
    error: Option<String>,
}

/// Writes the end of a tick at `at`, in seconds since 1970, with its error, if it failed, to the
/// file of the last tick. A rename replaces the file, so that a reader never sees half of it.
pub fn ticked(layout: &Layout, at: u64, error: Option<&str>) -> Result<()> {
    let path = layout.last_tick();
    let dir = path
        .parent()
        .context("the file of the last tick has no directory")?;
    std::fs::create_dir_all(dir).with_context(|| format!("cannot make {}", dir.display()))?;
    let new = path.with_extension("new");
    let ended = Ended {
        at,
        error: error.map(str::to_string),
    };
    std::fs::write(&new, serde_json::to_string(&ended)?)
        .with_context(|| format!("cannot write {}", new.display()))?;
    std::fs::rename(&new, &path).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// The status of the fab at `now`, in seconds since 1970.
pub fn get(store: &Store, layout: &Layout, now: u64) -> Result<Status> {
    let path = layout.last_tick();
    let last: Option<Ended> = match std::fs::read_to_string(&path) {
        Ok(text) => Some(
            serde_json::from_str(&text)
                .with_context(|| format!("{} is not the end of a tick", path.display()))?,
        ),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err).with_context(|| format!("cannot read {}", path.display())),
    };
    let stale = last
        .as_ref()
        .is_none_or(|l| now.saturating_sub(l.at) > STALE);
    let tick = match last {
        Some(l) => Some(Tick {
            at: time(store, l.at)?,
            error: l.error,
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
        limits: limits::newest(store)?,
    })
}

/// A time in seconds since 1970, in UTC.
pub(crate) fn time(store: &Store, seconds: u64) -> Result<String> {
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

    fn fab() -> (tempfile::TempDir, Layout, Store) {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout {
            home: dir.path().to_path_buf(),
        };
        let store = Store::open(&layout.home.join("store.db")).unwrap();
        (dir, layout, store)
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
        let (_dir, layout, store) = fab();
        let status = get(&store, &layout, NOW).unwrap();
        assert!(status.tick.is_none());
        assert!(status.stale);
        assert!(status.limited_until.is_none());
    }

    #[test]
    fn the_status_has_the_time_of_the_last_tick_and_is_stale_only_after_a_while() {
        let (_dir, layout, store) = fab();
        ticked(&layout, NOW - 60, None).unwrap();
        let status = get(&store, &layout, NOW).unwrap();
        let tick = status.tick.unwrap();
        assert_eq!(tick.at, "2027-01-02T03:03:05Z");
        assert!(tick.error.is_none());
        assert!(!status.stale);
        assert!(get(&store, &layout, NOW - 60 + STALE + 1).unwrap().stale);
    }

    #[test]
    fn the_newest_tick_replaces_the_last_one_with_its_error_outside_the_store() {
        let (_dir, layout, store) = fab();
        ticked(&layout, NOW - 120, None).unwrap();
        ticked(&layout, NOW, Some("the forge is down")).unwrap();
        let tick = get(&store, &layout, NOW).unwrap().tick.unwrap();
        assert_eq!(tick.at, "2027-01-02T03:04:05Z");
        assert_eq!(tick.error.as_deref(), Some("the forge is down"));
        ticked(&layout, NOW, None).unwrap();
        assert!(
            get(&store, &layout, NOW)
                .unwrap()
                .tick
                .unwrap()
                .error
                .is_none()
        );
        let events = crate::event::list(&store, &crate::event::Filter::default()).unwrap();
        assert!(events.is_empty(), "{events:?}");
        let state: Vec<_> = std::fs::read_dir(layout.home.join("state"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(state, ["last-tick"]);
    }

    #[test]
    fn a_file_of_the_last_tick_that_is_not_json_is_an_error() {
        let (_dir, layout, store) = fab();
        ticked(&layout, NOW, None).unwrap();
        std::fs::write(layout.last_tick(), "half").unwrap();
        let err = format!("{:#}", get(&store, &layout, NOW).unwrap_err());
        assert!(err.contains("is not the end of a tick"), "{err}");
    }

    #[test]
    fn the_status_has_the_end_of_the_pause_at_the_usage_limit_until_it_passes_or_a_resume() {
        let (_dir, layout, mut store) = fab();
        limited(&mut store, NOW + 3600);
        let status = get(&store, &layout, NOW).unwrap();
        assert_eq!(
            status.limited_until.as_deref(),
            Some("2027-01-02T04:04:05Z")
        );
        assert!(
            get(&store, &layout, NOW + 3600)
                .unwrap()
                .limited_until
                .is_none()
        );
        tick::resume(&mut store, "owner").unwrap();
        assert!(get(&store, &layout, NOW).unwrap().limited_until.is_none());
    }
}
