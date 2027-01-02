//! Tests of the priority of a task: `fab task add --priority`, `fab task priority`, and the
//! order of `fab task list`.

use super::*;

#[test]
fn the_open_tasks_are_listed_by_priority_and_then_by_id() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    let two = fab.ok(&["task", "add", "--title", "Two", "--priority", "5"]);
    assert_eq!(two["priority"], 5);
    fab.ok(&["task", "add", "--title", "Three", "--priority", "-1"]);
    let four = fab.ok(&["task", "add", "--title", "Four", "--parent", "2"]);
    assert_eq!(
        four["priority"], 5,
        "a subtask gets the priority of its parent"
    );
    fab.ok(&["task", "add", "--title", "Five"]);
    assert_eq!(fab.ok(&["task", "show", "1"])["task"]["priority"], 0);
    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![2, 4, 1, 5, 3]);
}

#[test]
fn a_priority_changes_the_order_of_an_open_task_and_records_an_event() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two"]);
    let two = fab.ok(&["task", "priority", "2", "3"]);
    assert_eq!(two["priority"], 3);
    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![2, 1]);
    fab.ok(&["task", "priority", "2", "-2"]);
    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![1, 2]);
    let events = fab.ok(&["events", "--subject", "task/2"]);
    let last = events.as_array().unwrap().last().unwrap();
    assert_eq!(last["kind"], "task.prioritized");
    assert_eq!(last["actor"], "tester");
    assert_eq!(last["data"], serde_json::json!({"old": 3, "new": -2}));

    fab.ok(&["task", "done", "1"]);
    let err = fab.fails(&["task", "priority", "1", "4"]);
    assert!(err.contains("not open"), "{err}");
    fab.fails(&["task", "priority", "9", "4"]);
}
