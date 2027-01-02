//! Tests of tasks: add, show, list, done, drop, and edit.

use super::*;

#[test]
fn an_added_task_is_open_and_can_be_shown() {
    let fab = Fab::new();
    let task = fab.ok(&[
        "task",
        "add",
        "--title",
        "Write the store",
        "--body",
        "Use SQLite.",
    ]);
    assert_eq!(task["id"], 1);
    assert_eq!(task["state"], "open");
    assert_eq!(task["parent"], Value::Null);

    let shown = fab.ok(&["task", "show", "1"]);
    assert_eq!(shown["task"]["title"], "Write the store");
    assert_eq!(shown["task"]["body"], "Use SQLite.");
    assert_eq!(shown["decisions"], serde_json::json!([]));
}

#[test]
fn a_child_task_needs_a_parent_that_exists() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "Parent"]);
    let child = fab.ok(&["task", "add", "--title", "Child", "--parent", "1"]);
    assert_eq!(child["parent"], 1);
    fab.fails(&["task", "add", "--title", "Orphan", "--parent", "9"]);
}

#[test]
fn a_task_that_does_not_exist_is_an_error() {
    let fab = Fab::new();
    let err = fab.fails(&["task", "show", "9"]);
    assert!(err.contains("task 9"), "{err}");
    fab.fails(&["task", "done", "9"]);
}

#[test]
fn list_gives_open_tasks_unless_told_otherwise() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two"]);
    let done = fab.ok(&["task", "done", "1"]);
    assert_eq!(done["state"], "done");

    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![2]);
    assert_eq!(ids(&fab.ok(&["task", "list", "--state", "done"])), vec![1]);
    assert_eq!(
        ids(&fab.ok(&["task", "list", "--state", "all"])),
        vec![1, 2]
    );
}

#[test]
fn a_done_task_cannot_be_done_again() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "done", "1"]);
    fab.fails(&["task", "done", "1"]);
}

#[test]
fn a_dropped_task_has_its_own_state_and_its_reason_in_its_event() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two"]);
    fab.owner_fails(&["task", "drop", "1"]);
    fab.owner_fails(&["task", "drop", "1", "--reason", ""]);
    let dropped = fab.owner_ok(&["task", "drop", "1", "--reason", "Task 2 does its work."]);
    assert_eq!(dropped["state"], "dropped");
    fab.owner_fails(&["task", "drop", "1", "--reason", "Again."]);
    fab.fails(&["task", "done", "1"]);
    fab.owner_fails(&["task", "drop", "9", "--reason", "No such task."]);

    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![2]);
    assert_eq!(
        ids(&fab.ok(&["task", "list", "--state", "dropped"])),
        vec![1]
    );
    assert_eq!(
        ids(&fab.ok(&["task", "list", "--state", "done"])),
        Vec::<i64>::new()
    );
    let all = fab.ok(&["task", "list", "--state", "all"]);
    assert_eq!(all[0]["state"], "dropped");

    let events = fab.ok(&["events", "--subject", "task/1"]);
    assert_eq!(events[1]["kind"], "task.dropped");
    assert_eq!(events[1]["actor"], "owner");
    assert_eq!(events[1]["data"]["reason"], "Task 2 does its work.");
    assert_eq!(events.as_array().unwrap().len(), 2);
}

#[test]
fn an_edit_of_an_open_task_records_the_old_and_the_new_text() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One", "--body", "Old body."]);
    fab.fails(&["task", "edit", "1"]);
    let edited = fab.ok(&["task", "edit", "1", "--title", "New title"]);
    assert_eq!(edited["title"], "New title");
    assert_eq!(edited["body"], "Old body.");
    let edited = fab.ok(&[
        "task",
        "edit",
        "1",
        "--title",
        "Last title",
        "--body",
        "New body.",
    ]);
    assert_eq!(edited["title"], "Last title");
    assert_eq!(edited["body"], "New body.");
    assert_eq!(fab.ok(&["task", "show", "1"])["task"]["body"], "New body.");

    let events = fab.ok(&["events", "--subject", "task/1"]);
    assert_eq!(events[1]["kind"], "task.edited");
    assert_eq!(events[1]["actor"], "tester");
    assert_eq!(
        events[1]["data"],
        serde_json::json!({"title": {"old": "One", "new": "New title"}})
    );
    assert_eq!(
        events[2]["data"],
        serde_json::json!({
            "title": {"old": "New title", "new": "Last title"},
            "body": {"old": "Old body.", "new": "New body."},
        })
    );

    fab.fails(&["task", "edit", "9", "--title", "No such task"]);
    fab.ok(&["task", "done", "1"]);
    fab.fails(&["task", "edit", "1", "--title", "Too late"]);
    assert_eq!(
        fab.ok(&["events", "--subject", "task/1"])
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn show_and_list_give_the_role_and_the_actor_of_each_task() {
    let fab = Fab::new();
    let added = fab.ok(&["task", "add", "--title", "Build"]);
    assert_eq!(added["role"], "builder");
    assert_eq!(added["actor"], "tester");
    fab.ok(&[
        "objective",
        "add",
        "--title",
        "Tested",
        "--statement",
        "Each command of fab has a test that runs it.",
        "--every",
        "1d",
    ]);
    // The tick adds an assessment from the routine of the objective, but it needs GitHub, so the
    // test adds the task of the routine to the store as the tick does.
    let conn = rusqlite::Connection::open(fab.store()).unwrap();
    conn.execute_batch(
        "INSERT INTO tasks (title, body, routine, project) VALUES ('Assess', '', 1, 'fab');
         INSERT INTO events (actor, kind, subject) VALUES ('routine/1', 'task.added', 'task/2');",
    )
    .unwrap();
    let shown = fab.ok(&["task", "show", "1"]);
    assert_eq!(shown["task"]["role"], "builder");
    assert_eq!(shown["task"]["actor"], "tester");
    let shown = fab.ok(&["task", "show", "2"]);
    assert_eq!(shown["task"]["role"], "assessor");
    assert_eq!(shown["task"]["actor"], "routine/1");
    let list = fab.ok(&["task", "list"]);
    let list = list.as_array().unwrap();
    assert_eq!(list[0]["role"], "builder");
    assert_eq!(list[0]["actor"], "tester");
    assert_eq!(list[1]["role"], "assessor");
    assert_eq!(list[1]["actor"], "routine/1");
}
