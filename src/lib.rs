//! The library of the fab: the store and its only writer, the projects, the routines, the
//! objectives, the trust record, the gate, the tick, and the UI.
//!
//! Each change is one transaction that also records an [`event`]. The command `fab` calls this
//! library.

pub mod acceptance;
pub mod decision;
pub mod event;
pub mod findings;
pub mod gate;
pub mod github;
pub mod layout;
pub mod limits;
pub mod objective;
pub mod owner;
pub mod pace;
pub mod pr_state;
pub mod project;
pub mod routine;
pub mod run;
pub mod sandbox;
pub mod session;
pub mod status;
pub mod store;
pub mod summary;
pub mod task;
pub mod tick;
pub mod trust;
pub mod ui;
pub mod view;
pub mod wait;

pub use store::Store;

/// The time, in seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The seconds since 1970 of a UTC time such as `2026-12-30T16:42:02Z`. The crates `time` and
/// `chrono` could parse it. The fab does not use them: GitHub and the store give times only in
/// this form, and the fab needs only ages in seconds.
pub fn seconds(time: &str) -> Option<u64> {
    let (date, clock) = time.strip_suffix('Z')?.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut c = clock.split(':').map(|p| p.parse::<f64>());
    let (h, min, s) = (c.next()?.ok()?, c.next()?.ok()?, c.next()?.ok()?);
    // Days from 1970-01-01 to the date, in the proleptic Gregorian calendar.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + (h as i64) * 3600 + (min as i64) * 60 + s as i64;
    u64::try_from(secs).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_utc_time_gives_its_seconds_since_1970() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(seconds("2026-12-30T16:42:02Z"), Some(1_798_648_922));
        assert_eq!(seconds("2026-12-30T16:42:02.5Z"), Some(1_798_648_922));
        assert_eq!(seconds("not a time"), None);
    }
}
