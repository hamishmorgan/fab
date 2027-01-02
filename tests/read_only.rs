//! Tests of the command `fab` with `FAB_READ_ONLY`, as in the sandbox of a builder: it reads the
//! store, and refuses each change.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

/// Runs `fab` with the actor `tester` in the fab home `home`, and gives the exit status, stdout,
/// and stderr.
fn fab(home: &Path, read_only: bool, args: &[&str]) -> (bool, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fab"));
    command
        .args(args)
        .env("FAB_HOME", home)
        .env("FAB_ACTOR", "tester")
        .env_remove("FAB_STORE")
        .env_remove("FAB_READ_ONLY");
    if read_only {
        command.env("FAB_READ_ONLY", "1");
    }
    let out = command.output().unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn json(out: &str) -> Value {
    serde_json::from_str(out).unwrap_or_else(|e| panic!("no JSON ({e}): {out}"))
}

#[test]
fn a_read_only_fab_reads_the_store() {
    let home = tempfile::tempdir().unwrap();
    assert!(fab(home.path(), false, &["task", "add", "--title", "One"]).0);
    assert!(
        fab(
            home.path(),
            false,
            &["decision", "ask", "--task", "1", "--question", "Why?"]
        )
        .0
    );
    for args in [
        &["task", "list"][..],
        &["task", "show", "1"],
        &["decision", "list", "--all"],
        &["routine", "list"],
        &["objective", "list"],
        &["project", "list"],
        &["project", "show", "fab"],
        &["events"],
        &["run", "list"],
        &["decision", "show", "1"],
        &["status"],
        &["limits"],
    ] {
        let (ok, out, err) = fab(home.path(), true, args);
        assert!(ok, "fab {args:?} failed: {err}");
        json(&out);
    }
    let (_, out, _) = fab(home.path(), true, &["task", "list"]);
    assert_eq!(json(&out)[0]["title"], "One");
}

#[test]
fn a_read_only_fab_refuses_each_change_and_says_how_a_builder_adds_work() {
    let home = tempfile::tempdir().unwrap();
    assert!(fab(home.path(), false, &["task", "add", "--title", "One"]).0);
    assert!(
        fab(
            home.path(),
            false,
            &["routine", "add", "--title", "R", "--every", "1d"]
        )
        .0
    );
    let (_, before, _) = fab(home.path(), false, &["events"]);
    for args in [
        &["task", "add", "--title", "Two"][..],
        &["task", "done", "1"],
        &["task", "wait", "1", "--after", "1"],
        &["task", "unwait", "1", "--after", "1"],
        &["task", "drop", "1", "--reason", "No."],
        &["task", "edit", "1", "--title", "New"],
        &["decision", "ask", "--task", "1", "--question", "Why?"],
        &["decision", "answer", "1", "Because."],
        &["routine", "add", "--title", "S", "--every", "1d"],
        &["routine", "stop", "1"],
        &["routine", "start", "1"],
        &[
            "objective",
            "add",
            "--title",
            "O",
            "--statement",
            "S.",
            "--every",
            "1d",
        ],
        &["objective", "retire", "1"],
        &[
            "project",
            "add",
            "--name",
            "site",
            "--repository",
            "owner/site",
        ],
        &["resume"],
        &["tick", "--repo", "owner/name"],
    ] {
        let (ok, out, err) = fab(home.path(), true, args);
        assert!(!ok, "fab {args:?} succeeded: {out}");
        assert!(
            err.contains("the store is read-only"),
            "fab {args:?}: {err}"
        );
        assert!(err.contains("$FAB_OUT/tasks.json"), "fab {args:?}: {err}");
        assert!(
            err.contains("$FAB_OUT/decision.json"),
            "fab {args:?}: {err}"
        );
    }
    let (_, after, _) = fab(home.path(), false, &["events"]);
    assert_eq!(json(&before), json(&after));
}

#[test]
fn a_read_only_fab_does_not_make_a_store() {
    let home = tempfile::tempdir().unwrap();
    assert!(!fab(home.path(), true, &["task", "list"]).0);
    assert!(!home.path().join("store.db").exists());
}
