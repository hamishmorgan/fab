//! The pace of the fab: how many runs the tick starts at most, so that the fab reaches each usage
//! limit shortly before it resets, and not long before. This module does not read the store, and
//! does not pause the tick at a stop at the limit: the tick does that.

use crate::limits::Reading;

/// The number of runs that the tick starts at most, from the newest state of each limit, the
/// setting of slots, and the time now, in seconds since 1970.
///
/// The pace of a limit is the part of the limit that is left, divided by the part of its window
/// that is left. The smallest pace decides: the slots times that pace, rounded, from 1 up to all
/// slots. A limit whose reset is past is unused until a run reads a new state, and a window that
/// the fab does not know does not change the pace. At least one run starts, so that a new state
/// comes.
pub fn slots(readings: &[Reading], slots: usize, now: u64) -> usize {
    let pace = readings
        .iter()
        .filter_map(|r| pace(r, now))
        .fold(f64::INFINITY, f64::min);
    let paced = (slots as f64 * pace).round();
    if paced >= slots as f64 {
        slots
    } else {
        (paced as usize).max(1)
    }
}

/// The pace of one limit, as [`slots`] says, or none if its window is unknown or its reset is
/// past.
fn pace(reading: &Reading, now: u64) -> Option<f64> {
    let limit = &reading.limit;
    let window = window(&limit.window)?;
    let left = limit.resets_at.checked_sub(now).filter(|&s| s > 0)?;
    let time = left.min(window) as f64 / window as f64;
    Some((1.0 - limit.utilization).max(0.0) / time)
}

/// The length of a window that the fab knows, in seconds.
fn window(name: &str) -> Option<u64> {
    match name {
        "five_hour" => Some(5 * 3600),
        "seven_day" => Some(7 * 24 * 3600),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::Limit;

    const NOW: u64 = 1_800_000_000;
    const HOUR: u64 = 3600;

    fn reading(window: &str, utilization: f64, resets_at: u64) -> Reading {
        Reading {
            limit: Limit {
                window: window.into(),
                utilization,
                resets_at,
                status: "allowed".into(),
            },
            run: 1,
            at: String::new(),
        }
    }

    #[test]
    fn with_no_state_the_tick_uses_the_setting_of_slots() {
        assert_eq!(slots(&[], 4, NOW), 4);
    }

    #[test]
    fn a_limit_that_is_used_as_fast_as_the_time_passes_or_slower_gives_all_slots() {
        // 1 hour of 5 has passed: 20% of the window.
        let resets = NOW + 4 * HOUR;
        assert_eq!(slots(&[reading("five_hour", 0.2, resets)], 4, NOW), 4);
        assert_eq!(slots(&[reading("five_hour", 0.05, resets)], 4, NOW), 4);
    }

    #[test]
    fn a_limit_that_is_used_faster_than_the_time_passes_gives_fewer_slots() {
        // 60% of the limit is left for 80% of the window: 0.75 of the pace.
        let resets = NOW + 4 * HOUR;
        assert_eq!(slots(&[reading("five_hour", 0.4, resets)], 4, NOW), 3);
        // 20% of the limit is left for 80% of the window.
        assert_eq!(slots(&[reading("five_hour", 0.8, resets)], 4, NOW), 1);
    }

    #[test]
    fn the_tick_always_starts_at_least_one_run() {
        let resets = NOW + 4 * HOUR;
        assert_eq!(slots(&[reading("five_hour", 1.0, resets)], 4, NOW), 1);
        assert_eq!(slots(&[reading("five_hour", 1.0, NOW + 1)], 1, NOW), 1);
    }

    #[test]
    fn the_limit_that_is_nearest_to_being_reached_too_early_decides() {
        let five = reading("five_hour", 0.2, NOW + 4 * HOUR);
        // 2 of 7 days have passed, and 60% of the weekly limit is used.
        let seven = reading("seven_day", 0.6, NOW + 5 * 24 * HOUR);
        assert_eq!(slots(&[five.clone(), seven.clone()], 4, NOW), 2);
        assert_eq!(slots(&[seven, five], 4, NOW), 2);
    }

    #[test]
    fn a_limit_whose_reset_is_past_is_unused() {
        assert_eq!(slots(&[reading("five_hour", 1.0, NOW)], 4, NOW), 4);
        assert_eq!(slots(&[reading("seven_day", 0.9, NOW - HOUR)], 4, NOW), 4);
    }

    #[test]
    fn an_old_state_gives_more_slots_as_the_time_passes() {
        // The state comes from the last run that ended, and the time goes on after it.
        let five = [reading("five_hour", 0.5, NOW + 4 * HOUR)];
        assert_eq!(slots(&five, 4, NOW), 3);
        assert_eq!(slots(&five, 4, NOW + 2 * HOUR), 4);
    }

    #[test]
    fn a_window_that_the_fab_does_not_know_does_not_change_the_pace() {
        assert_eq!(slots(&[reading("one_day", 0.99, NOW + HOUR)], 4, NOW), 4);
    }
}
