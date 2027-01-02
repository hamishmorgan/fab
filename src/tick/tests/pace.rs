//! Tests of the pace: the tick starts fewer runs than the setting of slots when the fab uses a
//! usage limit faster than the time passes.

use super::*;
use crate::limits::Limit;

fn five_hour(utilization: f64, resets_at: u64) -> Output {
    Output {
        limits: vec![Limit {
            window: "five_hour".into(),
            utilization,
            resets_at,
            status: "allowed".into(),
        }],
        ..Fab::report("Done.")
    }
}

/// A fab with 3 slots, whose first run ended with the state `output`, and two open tasks that
/// have not started.
fn after(output: Output) -> Fab {
    let mut fab = Fab::new();
    fab.slots = 3;
    let one = fab.add("One");
    fab.tick();
    fab.end(one, Some("h1"), output);
    fab.add("Two");
    fab.add("Three");
    fab
}

#[test]
fn with_no_state_the_tick_starts_runs_up_to_the_setting_of_slots() {
    let mut fab = Fab::new();
    fab.slots = 3;
    for title in ["One", "Two", "Three", "Four"] {
        fab.add(title);
    }
    fab.tick();
    assert_eq!(fab.starts(), 3);
}

#[test]
fn a_limit_that_is_used_too_fast_makes_the_tick_start_fewer_runs() {
    // 80% of the limit is used, and 80% of the window is left.
    let mut fab = after(five_hour(0.8, 1_800_000_000 + 4 * 3600));
    fab.tick();
    assert_eq!(fab.starts(), 2);
    // The one slot is taken, so no more runs start.
    fab.tick();
    assert_eq!(fab.starts(), 2);
}

#[test]
fn a_limit_that_is_used_slowly_makes_the_tick_start_all_slots() {
    let mut fab = after(five_hour(0.1, 1_800_000_000 + 4 * 3600));
    fab.tick();
    assert_eq!(fab.starts(), 3);
}

#[test]
fn a_limit_whose_reset_is_past_is_unused() {
    let mut fab = after(five_hour(0.99, 1_800_000_000 - 1));
    fab.tick();
    assert_eq!(fab.starts(), 3);
}

#[test]
fn a_new_state_from_use_outside_the_fab_slows_the_tick() {
    // The fab used little, but the next run reads the use of the owner outside the fab.
    let mut fab = after(five_hour(0.1, 1_800_000_000 + 4 * 3600));
    fab.tick();
    assert_eq!(fab.starts(), 3);
    let two = fab.runner.started.borrow()[1].task;
    fab.end(two, Some("h2"), five_hour(0.9, 1_800_000_000 + 4 * 3600));
    fab.add("Four");
    fab.tick();
    // One run is still in progress, and it takes the one slot.
    assert_eq!(fab.starts(), 3);
}

#[test]
fn the_tick_still_pauses_at_a_stop_at_the_limit() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    fab.tick();
    // The state says that the limit is reset, but the run stopped at the limit.
    let output = Output {
        limits: five_hour(0.0, 1_800_000_000 - 1).limits,
        ..limited(Some(fab.now + 3600))
    };
    fab.end(one, None, output);
    fab.add("Two");
    fab.tick();
    assert_eq!(fab.starts(), 1);
    fab.now += 3600;
    fab.tick();
    assert_eq!(fab.starts(), 3);
}
