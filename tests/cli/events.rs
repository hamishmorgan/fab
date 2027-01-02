//! Tests of events, and of the actor of each change.

use super::*;

#[test]
fn each_change_records_an_event_with_its_actor() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["decision", "ask", "--task", "1", "--question", "Why?"]);
    fab.owner_ok(&["decision", "answer", "1", "Because."]);
    fab.ok(&["task", "done", "1"]);
    // A command that fails changes nothing, so it records no event.
    fab.fails(&["task", "done", "1"]);

    let events = fab.ok(&["events"]);
    let kinds: Vec<(&str, &str, &str)> = events
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["kind"].as_str().unwrap(),
                e["subject"].as_str().unwrap(),
                e["actor"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("task.added", "task/1", "tester"),
            ("decision.asked", "decision/1", "tester"),
            ("decision.answered", "decision/1", "owner"),
            ("task.done", "task/1", "tester"),
        ]
    );
    assert_eq!(events[0]["data"]["title"], "One");
    assert_eq!(events[0]["data"]["body"], "");
    assert_eq!(events[2]["data"]["answer"], "Because.");
}

#[test]
fn events_can_be_read_by_subject_and_after_an_id() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two"]);
    fab.ok(&["task", "done", "1"]);
    assert_eq!(ids(&fab.ok(&["events", "--subject", "task/1"])), vec![1, 3]);
    assert_eq!(ids(&fab.ok(&["events", "--after", "1"])), vec![2, 3]);
}

#[test]
fn the_actor_flag_overrides_the_environment() {
    let fab = Fab::new();
    fab.ok(&["--actor", "overseer", "task", "add", "--title", "One"]);
    assert_eq!(fab.ok(&["events"])[0]["actor"], "overseer");
}

#[test]
fn events_cannot_be_changed_or_deleted() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    let db = rusqlite::Connection::open(fab.store()).unwrap();
    assert!(
        db.execute("UPDATE events SET actor = 'someone else'", [])
            .is_err()
    );
    assert!(db.execute("DELETE FROM events", []).is_err());
    assert_eq!(fab.ok(&["events"])[0]["actor"], "tester");
}

#[test]
fn a_change_without_an_actor_is_an_error() {
    let fab = Fab::new();
    let out = fab_command(fab.home.path())
        .args(["task", "add", "--title", "One"])
        .env_remove("FAB_ACTOR")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("needs an actor")
    );
    assert_eq!(fab.ok(&["task", "list"]), serde_json::json!([]));
}
