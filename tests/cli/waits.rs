//! Tests of the tasks that a task waits for.

use super::*;

#[test]
fn a_task_can_wait_for_other_tasks_and_list_and_show_give_the_waits() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two"]);
    let three = fab.ok(&["task", "add", "--title", "Three", "--after", "1,2"]);
    assert_eq!(three["after"], serde_json::json!([1, 2]));
    assert_eq!(three["waiting"], true);
    assert_eq!(fab.ok(&["task", "show", "3"])["task"]["waiting"], true);
    let list = fab.ok(&["task", "list"]);
    assert_eq!(list[0]["after"], serde_json::json!([]));
    assert_eq!(list[0]["waiting"], false);

    fab.ok(&["task", "done", "1"]);
    assert_eq!(fab.ok(&["task", "show", "3"])["task"]["waiting"], true);
    fab.ok(&["task", "done", "2"]);
    let shown = fab.ok(&["task", "show", "3"]);
    assert_eq!(shown["task"]["after"], serde_json::json!([1, 2]));
    assert_eq!(
        shown["task"]["waiting"], false,
        "a done task no longer blocks"
    );
}

#[test]
fn a_wait_on_a_task_that_does_not_exist_or_on_itself_is_refused() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    let err = fab.fails(&["task", "add", "--title", "Two", "--after", "9"]);
    assert!(err.contains("task 9"), "{err}");
    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![1], "nothing is added");
    let err = fab.fails(&["task", "wait", "1", "--after", "1"]);
    assert!(err.contains("itself"), "{err}");
    fab.fails(&["task", "wait", "1", "--after", "9"]);
    fab.fails(&["task", "wait", "9", "--after", "1"]);
}

#[test]
fn a_wait_that_makes_a_cycle_is_refused() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two", "--after", "1"]);
    fab.ok(&["task", "add", "--title", "Three", "--after", "2"]);
    let err = fab.fails(&["task", "wait", "1", "--after", "3"]);
    assert!(err.contains("cycle"), "{err}");
    assert_eq!(
        fab.ok(&["task", "show", "1"])["task"]["after"],
        serde_json::json!([])
    );
}

#[test]
fn a_wait_can_be_added_and_removed_on_an_open_task_and_records_events() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two"]);
    let waits = fab.ok(&["task", "wait", "2", "--after", "1"]);
    assert_eq!(waits["after"], serde_json::json!([1]));
    fab.fails(&["task", "wait", "2", "--after", "1"]);
    let unwaits = fab.ok(&["task", "unwait", "2", "--after", "1"]);
    assert_eq!(unwaits["after"], serde_json::json!([]));
    assert_eq!(unwaits["waiting"], false);
    fab.fails(&["task", "unwait", "2", "--after", "1"]);
    fab.ok(&["task", "done", "2"]);
    let err = fab.fails(&["task", "wait", "2", "--after", "1"]);
    assert!(err.contains("not open"), "{err}");

    let events = fab.ok(&["events", "--subject", "task/2"]);
    let kinds: Vec<(&str, &Value)> = events
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["kind"].as_str().unwrap(), &e["data"]))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (
                "task.added",
                &serde_json::json!({
                    "title": "Two", "body": "", "parent": null, "after": [], "project": "fab",
                    "priority": 0
                })
            ),
            ("task.waited", &serde_json::json!({"after": 1})),
            ("task.unwaited", &serde_json::json!({"after": 1})),
            ("task.done", &serde_json::json!({})),
        ]
    );
}

#[test]
fn a_dropped_task_does_not_block_a_task_that_waits_for_it() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two", "--after", "1"]);
    assert_eq!(fab.ok(&["task", "show", "2"])["task"]["waiting"], true);
    fab.owner_ok(&["task", "drop", "1", "--reason", "Not needed."]);
    assert_eq!(fab.ok(&["task", "show", "2"])["task"]["waiting"], false);
}
