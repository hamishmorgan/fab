//! Tests of routines.

use super::*;

#[test]
fn a_routine_has_one_trigger() {
    let fab = Fab::new();
    let every = fab.ok(&["routine", "add", "--title", "Look", "--every", "6h"]);
    assert_eq!(every["every"], 6 * 3600);
    assert_eq!(every["event"], Value::Null);
    assert_eq!(every["state"], "active");
    let on = fab.ok(&[
        "routine",
        "add",
        "--title",
        "Assess",
        "--body",
        "Assess it.",
        "--event",
        "pr.merged",
    ]);
    assert_eq!(on["event"], "pr.merged");
    assert_eq!(on["body"], "Assess it.");
    fab.fails(&["routine", "add", "--title", "None"]);
    fab.fails(&[
        "routine", "add", "--title", "Both", "--every", "1d", "--event", "x",
    ]);
    fab.fails(&["routine", "add", "--title", "Bad", "--every", "soon"]);
    assert_eq!(ids(&fab.ok(&["routine", "list"])), vec![1, 2]);
}

#[test]
fn a_routine_can_be_stopped_shown_and_started() {
    let fab = Fab::new();
    fab.ok(&["routine", "add", "--title", "Look", "--every", "30m"]);
    assert_eq!(fab.ok(&["routine", "stop", "1"])["state"], "stopped");
    fab.fails(&["routine", "stop", "1"]);
    let shown = fab.ok(&["routine", "show", "1"]);
    assert_eq!(shown["routine"]["state"], "stopped");
    assert_eq!(shown["tasks"], serde_json::json!([]));
    assert_eq!(fab.ok(&["routine", "start", "1"])["state"], "active");
    let err = fab.fails(&["routine", "show", "9"]);
    assert!(err.contains("routine 9"), "{err}");
    let events = fab.ok(&["events", "--subject", "routine/1"]);
    let kinds: Vec<&str> = events
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["routine.added", "routine.stopped", "routine.started"]
    );
    assert_eq!(events[0]["actor"], "tester");
}
