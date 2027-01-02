//! Tests of the `fab` command, run as a separate process against a store in a temporary directory.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `fab` with the fab home `home` and the actor `tester`. It does not take the store or
/// `FAB_READ_ONLY` from the environment, which has them when a builder runs the tests.
fn fab_command(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fab"));
    command
        .env("FAB_HOME", home)
        .env("FAB_ACTOR", "tester")
        .env_remove("FAB_STORE")
        .env_remove("FAB_READ_ONLY");
    command
}

/// A temporary fab home, and the store in it.
struct Fab {
    home: tempfile::TempDir,
}

impl Fab {
    fn new() -> Fab {
        Fab {
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn store(&self) -> PathBuf {
        self.home.path().join("store.db")
    }

    /// Runs `fab` with the actor `tester`, and gives the exit status, stdout, and stderr.
    fn run(&self, args: &[&str]) -> (bool, String, String) {
        let out = fab_command(self.home.path()).args(args).output().unwrap();
        (
            out.status.success(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }

    /// Runs `fab`, expects success, and parses stdout as JSON.
    fn ok(&self, args: &[&str]) -> Value {
        let (ok, out, err) = self.run(args);
        assert!(ok, "fab {args:?} failed: {err}");
        serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("fab {args:?} gave no JSON ({e}): {out}"))
    }

    /// Runs `fab`, expects failure, and gives stderr.
    fn fails(&self, args: &[&str]) -> String {
        let (ok, out, err) = self.run(args);
        assert!(!ok, "fab {args:?} succeeded: {out}");
        err
    }

    /// Runs `fab` with the actor `owner`, expects success, and parses stdout as JSON.
    fn owner_ok(&self, args: &[&str]) -> Value {
        self.ok(&[&["--actor", "owner"], args].concat())
    }

    /// Runs `fab` with the actor `owner`, expects failure, and gives stderr.
    fn owner_fails(&self, args: &[&str]) -> String {
        self.fails(&[&["--actor", "owner"], args].concat())
    }
}

fn ids(list: &Value) -> Vec<i64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_i64().unwrap())
        .collect()
}

#[test]
fn the_store_is_made_in_fab_home() {
    let fab = Fab::new();
    fab.ok(&["task", "list"]);
    assert!(fab.store().exists());
}

#[test]
fn a_store_path_overrides_fab_home() {
    let fab = Fab::new();
    let other = fab.home.path().join("other.db");
    fab.ok(&["--store", other.to_str().unwrap(), "task", "list"]);
    assert!(other.exists());
    assert!(!fab.store().exists());
}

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
fn several_processes_can_write_at_the_same_time() {
    let fab = Fab::new();
    fab.ok(&["task", "list"]);
    let writers: Vec<_> = (0..16)
        .map(|i| {
            fab_command(fab.home.path())
                .args(["task", "add", "--title", &format!("Task {i}")])
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for mut writer in writers {
        assert!(writer.wait().unwrap().success());
    }
    assert_eq!(fab.ok(&["task", "list"]).as_array().unwrap().len(), 16);
    assert_eq!(fab.ok(&["events"]).as_array().unwrap().len(), 16);
}

#[test]
fn a_read_does_not_wait_for_a_writer() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    let writer = rusqlite::Connection::open(fab.store()).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let start = std::time::Instant::now();
    assert_eq!(ids(&fab.ok(&["task", "list"])), vec![1]);
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "the read waited for the writer"
    );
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

#[test]
fn the_help_of_the_tick_names_the_token_of_the_builders() {
    let (ok, help, _) = Fab::new().run(&["tick", "--help"]);
    assert!(ok);
    assert!(help.contains("FAB_OAUTH_TOKEN"), "{help}");
}

#[test]
fn the_tick_refuses_zero_slots() {
    let fab = Fab::new();
    let err = fab.fails(&["tick", "--repo", "o/r", "--slots", "0"]);
    assert!(err.contains("--slots"), "{err}");
    let out = fab_command(fab.home.path())
        .env("FAB_SLOTS", "0")
        .args(["tick", "--repo", "o/r"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("--slots"), "{err}");
}

#[test]
fn the_tick_accepts_any_number_of_slots_from_1_up() {
    // The repository o/r is not the repository of the project fab, so the tick fails, but only
    // after it accepts the number of slots.
    let fab = Fab::new();
    for slots in ["1", "2", "5", "100"] {
        let err = fab.fails(&["tick", "--repo", "o/r", "--slots", slots]);
        assert!(err.contains("o/r"), "{slots}: {err}");
        assert!(!err.contains("--slots"), "{slots}: {err}");
        let out = fab_command(fab.home.path())
            .env("FAB_SLOTS", slots)
            .args(["tick", "--repo", "o/r"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(err.contains("o/r"), "{slots}: {err}");
        assert!(!err.contains("--slots"), "{slots}: {err}");
    }
}

#[test]
fn the_help_of_the_tick_says_that_the_slots_start_at_1() {
    let (ok, help, _) = Fab::new().run(&["tick", "--help"]);
    assert!(ok);
    assert!(help.contains("from 1 up"), "{help}");
}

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
                    "title": "Two", "body": "", "parent": null, "after": [], "project": "fab"
                })
            ),
            ("task.waited", &serde_json::json!({"after": 1})),
            ("task.unwaited", &serde_json::json!({"after": 1})),
            ("task.done", &serde_json::json!({})),
        ]
    );
}

#[test]
fn an_objective_can_be_added_listed_shown_and_retired() {
    let fab = Fab::new();
    let added = fab.ok(&[
        "objective",
        "add",
        "--title",
        "Tested",
        "--statement",
        "Each command of fab has a test that runs it.",
        "--every",
        "1d",
    ]);
    assert_eq!(added["state"], "unknown");
    fab.fails(&[
        "objective",
        "add",
        "--title",
        "None",
        "--statement",
        "A state.",
    ]);
    assert_eq!(ids(&fab.ok(&["objective", "list"])), vec![1]);
    let shown = fab.ok(&["objective", "show", "1"]);
    assert_eq!(shown["objective"]["title"], "Tested");
    let routines = shown["routines"].as_array().unwrap();
    assert_eq!(routines.len(), 1);
    assert_eq!(routines[0]["every"], 86400);
    assert_eq!(shown["assessments"], serde_json::json!([]));
    let retired = fab.ok(&["objective", "retire", "1"]);
    assert!(retired["retired_at"].is_string());
    fab.fails(&["objective", "retire", "1"]);
    let err = fab.fails(&["objective", "show", "9"]);
    assert!(err.contains("objective 9"), "{err}");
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
fn a_dropped_task_does_not_block_a_task_that_waits_for_it() {
    let fab = Fab::new();
    fab.ok(&["task", "add", "--title", "One"]);
    fab.ok(&["task", "add", "--title", "Two", "--after", "1"]);
    assert_eq!(fab.ok(&["task", "show", "2"])["task"]["waiting"], true);
    fab.owner_ok(&["task", "drop", "1", "--reason", "Not needed."]);
    assert_eq!(fab.ok(&["task", "show", "2"])["task"]["waiting"], false);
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
fn a_new_store_has_the_fab_as_its_one_project() {
    let fab = Fab::new();
    let projects = fab.ok(&["project", "list"]);
    assert_eq!(projects.as_array().unwrap().len(), 1);
    assert_eq!(projects[0]["name"], "fab");
    assert_eq!(projects[0]["repository"], "hamishmorgan/fab");
    assert_eq!(fab.ok(&["project", "show", "fab"])["name"], "fab");
}

#[test]
fn an_added_project_can_be_listed_and_shown_and_records_an_event() {
    let fab = Fab::new();
    let added = fab.ok(&[
        "project",
        "add",
        "--name",
        "site",
        "--repository",
        "owner/site",
    ]);
    assert_eq!(added["name"], "site");
    assert_eq!(added["repository"], "owner/site");
    let names: Vec<Value> = fab
        .ok(&["project", "list"])
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].clone())
        .collect();
    assert_eq!(
        names,
        vec![serde_json::json!("fab"), serde_json::json!("site")]
    );
    assert_eq!(
        fab.ok(&["project", "show", "site"])["repository"],
        "owner/site"
    );
    let events = fab.ok(&["events", "--subject", "project/site"]);
    assert_eq!(events.as_array().unwrap().len(), 1);
    assert_eq!(events[0]["kind"], "project.added");
    assert_eq!(events[0]["actor"], "tester");
    assert_eq!(
        events[0]["data"],
        serde_json::json!({"name": "site", "repository": "owner/site"})
    );
}

#[test]
fn a_project_needs_a_new_name_and_a_new_repository_as_owner_and_name() {
    let fab = Fab::new();
    let add = |name: &str, repository: &str| {
        fab.fails(&["project", "add", "--name", name, "--repository", repository])
    };
    assert!(add("fab", "owner/other").contains("exists"));
    assert!(add("other", "hamishmorgan/fab").contains("has a project"));
    // GitHub ignores the case of an owner and of a name.
    assert!(add("other", "HamishMorgan/FAB").contains("has a project"));
    for repository in ["site", "owner/", "/site", "a/b/c", "owner/si te"] {
        let err = add("site", repository);
        assert!(err.contains("owner/name"), "{repository}: {err}");
    }
    for name in ["", "two words", "a/b"] {
        let err = add(name, "owner/site");
        assert!(err.contains("name"), "{name:?}: {err}");
    }
    let err = fab.fails(&["project", "show", "site"]);
    assert!(err.contains("project site does not exist"), "{err}");
    assert_eq!(fab.ok(&["events"]), serde_json::json!([]));
}

#[test]
fn a_task_is_in_the_fab_unless_it_names_a_project_or_has_a_parent() {
    let fab = Fab::new();
    fab.ok(&[
        "project",
        "add",
        "--name",
        "site",
        "--repository",
        "owner/site",
    ]);
    assert_eq!(fab.ok(&["task", "add", "--title", "One"])["project"], "fab");
    let two = fab.ok(&["task", "add", "--title", "Two", "--project", "site"]);
    assert_eq!(two["project"], "site");
    // A subtask is in the project of its parent, unless it names a project.
    let three = fab.ok(&["task", "add", "--title", "Three", "--parent", "2"]);
    assert_eq!(three["project"], "site");
    let four = fab.ok(&[
        "task",
        "add",
        "--title",
        "Four",
        "--parent",
        "2",
        "--project",
        "fab",
    ]);
    assert_eq!(four["project"], "fab");
    assert_eq!(fab.ok(&["task", "show", "2"])["task"]["project"], "site");
    let projects: Vec<Value> = fab
        .ok(&["task", "list"])
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["project"].clone())
        .collect();
    assert_eq!(projects, ["fab", "site", "site", "fab"]);
    let events = fab.ok(&["events", "--subject", "task/2"]);
    assert_eq!(events[0]["data"]["project"], "site");
    let err = fab.fails(&["task", "add", "--title", "Five", "--project", "nothing"]);
    assert!(err.contains("project nothing does not exist"), "{err}");
}

#[test]
fn resume_records_who_ended_the_pause_at_the_usage_limit() {
    let fab = Fab::new();
    let events = fab.ok(&["resume"]);
    assert_eq!(events.as_array().unwrap().len(), 1);
    assert_eq!(events[0]["kind"], "fab.resumed");
    assert_eq!(events[0]["actor"], "tester");
    assert_eq!(fab.ok(&["events"]).as_array().unwrap().len(), 1);
}

#[test]
fn a_tick_refuses_a_repo_that_is_not_the_repository_of_the_fab() {
    let fab = Fab::new();
    let err = fab.fails(&["tick", "--repo", "someone/else"]);
    assert!(
        err.contains(
            "--repo is someone/else, but the repository of the project fab is hamishmorgan/fab"
        ),
        "{err}"
    );
}

#[test]
fn the_status_says_that_no_tick_ran() {
    let fab = Fab::new();
    fab.ok(&["task", "list"]);
    let status = fab.ok(&["status"]);
    assert_eq!(status["tick"], Value::Null);
    assert_eq!(status["stale"], true);
    assert_eq!(status["limited_until"], Value::Null);
}

#[test]
fn a_tick_that_fails_records_its_error_in_the_status() {
    let fab = Fab::new();
    // With no programs on PATH, the tick cannot reach the forge.
    let out = fab_command(fab.home.path())
        .env("PATH", "")
        .env("HOME", fab.home.path())
        .env_remove("FAB_OAUTH_TOKEN")
        .env_remove("FAB_REPO")
        .args(["tick"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    let status = fab.ok(&["status"]);
    assert_eq!(status["stale"], false, "{status}");
    let error = status["tick"]["error"].as_str().unwrap();
    assert!(err.contains(error), "{err} does not have {error}");
    assert!(status["tick"]["at"].as_str().unwrap().ends_with('Z'));
    assert!(fab.home.path().join("state/last-tick").is_file());
}

#[test]
fn the_status_and_its_file_have_no_token_from_the_error_of_a_tick() {
    let fab = Fab::new();
    // The tick refuses this --repo, and its error names it.
    let out = fab_command(fab.home.path())
        .env("FAB_OAUTH_TOKEN", "TOKEN-VALUE")
        .args(["tick", "--repo", "someone/TOKEN-VALUE"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("TOKEN-VALUE")
    );
    let file = std::fs::read_to_string(fab.home.path().join("state/last-tick")).unwrap();
    assert!(!file.contains("TOKEN-VALUE"), "{file}");
    let status = fab.ok(&["status"]);
    let error = status["tick"]["error"].as_str().unwrap();
    assert!(error.contains("--repo is someone/"), "{error}");
    assert!(!status.to_string().contains("TOKEN-VALUE"), "{status}");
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

#[test]
fn limits_gives_the_newest_state_of_each_usage_limit() {
    let fab = Fab::new();
    assert_eq!(fab.ok(&["limits"]), serde_json::json!([]));
    let mut store = fab::Store::open(&fab.store()).unwrap();
    let task = fab::task::add(&mut store, "tester", "One", "", None, &[]).unwrap();
    let run = fab::session::start_run(&mut store, "tester", task.id, "start").unwrap();
    let limit = fab::limits::Limit {
        window: "seven_day".into(),
        utilization: 0.5,
        resets_at: 1798952400,
        status: "allowed".into(),
    };
    fab::session::end_run(
        &mut store,
        "tester",
        &run,
        Some(0),
        &Value::Null,
        &[limit],
        "",
    )
    .unwrap();
    let limits = fab.ok(&["limits"]);
    assert_eq!(limits[0]["window"], "seven_day");
    assert_eq!(limits[0]["utilization"], 0.5);
    assert_eq!(limits[0]["resets_at"], 1798952400);
    assert_eq!(limits[0]["status"], "allowed");
    assert_eq!(limits[0]["run"], run.id);
}
