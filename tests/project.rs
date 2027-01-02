//! Tests of the projects in the command `fab`: each project is one repository, and each task has
//! a project.

use serde_json::{Value, json};
use std::process::Command;

/// Runs `fab` with the actor `tester` in the fab home `home`, and gives the exit status, stdout,
/// and stderr.
fn run(home: &tempfile::TempDir, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_fab"))
        .args(args)
        .env("FAB_HOME", home.path())
        .env("FAB_ACTOR", "tester")
        .env_remove("FAB_STORE")
        .env_remove("FAB_READ_ONLY")
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

/// Runs `fab`, expects success, and parses stdout as JSON.
fn ok(home: &tempfile::TempDir, args: &[&str]) -> Value {
    let (ok, out, err) = run(home, args);
    assert!(ok, "fab {args:?} failed: {err}");
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("fab {args:?} gave no JSON ({e}): {out}"))
}

/// Runs `fab`, expects failure, and gives stderr.
fn fails(home: &tempfile::TempDir, args: &[&str]) -> String {
    let (ok, out, err) = run(home, args);
    assert!(!ok, "fab {args:?} succeeded: {out}");
    err
}

#[test]
fn a_new_store_has_the_fab_as_its_one_project() {
    let home = tempfile::tempdir().unwrap();
    let projects = ok(&home, &["project", "list"]);
    assert_eq!(projects.as_array().unwrap().len(), 1);
    assert_eq!(projects[0]["name"], "fab");
    assert_eq!(projects[0]["repository"], "hamishmorgan/fab");
    assert_eq!(ok(&home, &["project", "show", "fab"])["name"], "fab");
}

#[test]
fn an_added_project_can_be_listed_and_shown_and_records_an_event() {
    let home = tempfile::tempdir().unwrap();
    let added = ok(
        &home,
        &[
            "project",
            "add",
            "--name",
            "site",
            "--repository",
            "owner/site",
        ],
    );
    assert_eq!(added["name"], "site");
    assert_eq!(added["repository"], "owner/site");
    let names: Vec<Value> = ok(&home, &["project", "list"])
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].clone())
        .collect();
    assert_eq!(names, vec![json!("fab"), json!("site")]);
    assert_eq!(
        ok(&home, &["project", "show", "site"])["repository"],
        "owner/site"
    );
    let events = ok(&home, &["events", "--subject", "project/site"]);
    assert_eq!(events.as_array().unwrap().len(), 1);
    assert_eq!(events[0]["kind"], "project.added");
    assert_eq!(events[0]["actor"], "tester");
    assert_eq!(
        events[0]["data"],
        json!({"name": "site", "repository": "owner/site"})
    );
}

#[test]
fn a_project_needs_a_new_name_and_a_new_repository_as_owner_and_name() {
    let home = tempfile::tempdir().unwrap();
    let add = |name: &str, repository: &str| {
        fails(
            &home,
            &["project", "add", "--name", name, "--repository", repository],
        )
    };
    assert!(add("fab", "owner/other").contains("exists"));
    assert!(add("other", "hamishmorgan/fab").contains("has a project"));
    for repository in ["site", "owner/", "/site", "a/b/c", "owner/si te"] {
        let err = add("site", repository);
        assert!(err.contains("owner/name"), "{repository}: {err}");
    }
    for name in ["", "two words", "a/b"] {
        let err = add(name, "owner/site");
        assert!(err.contains("name"), "{name:?}: {err}");
    }
    let err = fails(&home, &["project", "show", "site"]);
    assert!(err.contains("project site does not exist"), "{err}");
    assert_eq!(ok(&home, &["events"]), json!([]));
}

#[test]
fn a_task_is_in_the_fab_unless_it_names_a_project_or_has_a_parent() {
    let home = tempfile::tempdir().unwrap();
    ok(
        &home,
        &[
            "project",
            "add",
            "--name",
            "site",
            "--repository",
            "owner/site",
        ],
    );
    assert_eq!(
        ok(&home, &["task", "add", "--title", "One"])["project"],
        "fab"
    );
    let two = ok(
        &home,
        &["task", "add", "--title", "Two", "--project", "site"],
    );
    assert_eq!(two["project"], "site");
    // A subtask is in the project of its parent, unless it names a project.
    let three = ok(&home, &["task", "add", "--title", "Three", "--parent", "2"]);
    assert_eq!(three["project"], "site");
    let four = ok(
        &home,
        &[
            "task",
            "add",
            "--title",
            "Four",
            "--parent",
            "2",
            "--project",
            "fab",
        ],
    );
    assert_eq!(four["project"], "fab");
    assert_eq!(ok(&home, &["task", "show", "2"])["task"]["project"], "site");
    let projects: Vec<Value> = ok(&home, &["task", "list"])
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["project"].clone())
        .collect();
    assert_eq!(
        projects,
        vec![json!("fab"), json!("site"), json!("site"), json!("fab")]
    );
    let events = ok(&home, &["events", "--subject", "task/2"]);
    assert_eq!(events[0]["data"]["project"], "site");
    let err = fails(
        &home,
        &["task", "add", "--title", "Five", "--project", "nothing"],
    );
    assert!(err.contains("project nothing does not exist"), "{err}");
}

#[test]
fn a_read_only_fab_reads_the_projects_and_adds_none() {
    let home = tempfile::tempdir().unwrap();
    ok(&home, &["project", "list"]);
    let read_only = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_fab"))
            .args(args)
            .env("FAB_HOME", home.path())
            .env("FAB_ACTOR", "tester")
            .env("FAB_READ_ONLY", "1")
            .env_remove("FAB_STORE")
            .output()
            .unwrap()
    };
    assert!(read_only(&["project", "list"]).status.success());
    assert!(read_only(&["project", "show", "fab"]).status.success());
    let out = read_only(&[
        "project",
        "add",
        "--name",
        "site",
        "--repository",
        "owner/site",
    ]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("the store is read-only")
    );
}
