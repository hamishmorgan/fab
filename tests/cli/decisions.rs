//! Tests of decisions in the store, and of the actions that only the owner takes.

use super::*;

#[test]
fn a_decision_is_open_until_it_is_answered() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    let asked = fab.ok(&[
        "decision",
        "ask",
        "--task",
        "1",
        "--question",
        "Which store?",
        "--option",
        "SQLite",
        "--option",
        "Issues",
        "--recommend",
        "SQLite",
    ]);
    assert_eq!(asked["id"], 1);
    assert_eq!(asked["options"], serde_json::json!(["SQLite", "Issues"]));
    assert_eq!(asked["answer"], Value::Null);
    assert_eq!(ids(&fab.ok(&["decision", "list"])), vec![1]);
    assert_eq!(ids(&fab.ok(&["task", "show", "1"])["decisions"]), vec![1]);

    let answered = fab.owner_ok(&["decision", "answer", "1", "SQLite"]);
    assert_eq!(answered["answer"], "SQLite");
    assert!(answered["answered_at"].is_string());
    assert_eq!(ids(&fab.ok(&["decision", "list"])), Vec::<i64>::new());
    assert_eq!(ids(&fab.ok(&["decision", "list", "--all"])), vec![1]);
}

#[test]
fn a_decision_needs_a_task_and_has_one_answer() {
    let fab = Fab::new();
    fab.fails(&["decision", "ask", "--task", "9", "--question", "Why?"]);
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["decision", "ask", "--task", "1", "--question", "Why?"]);
    fab.owner_ok(&["decision", "answer", "1", "Because."]);
    fab.owner_fails(&["decision", "answer", "1", "Again."]);
    fab.owner_fails(&["decision", "answer", "9", "No such decision."]);
}

#[test]
fn only_the_owner_answers_a_decision_and_drops_a_task() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["decision", "ask", "--task", "1", "--question", "Why?"]);
    let err = fab.fails(&["decision", "answer", "1", "Because."]);
    assert!(err.contains("only the owner answers a decision"), "{err}");
    let err = fab.fails(&["task", "drop", "1", "--reason", "Not needed."]);
    assert!(err.contains("only the owner drops a task"), "{err}");
    // A refused change records no event.
    assert_eq!(fab.ok(&["events"]).as_array().unwrap().len(), 2);
    assert_eq!(ids(&fab.ok(&["decision", "list"])), vec![1]);
    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![1]);

    fab.owner_ok(&["decision", "answer", "1", "Because."]);
    fab.owner_ok(&["task", "drop", "1", "--reason", "Not needed."]);
}
