//! Tests of projects, and of the project of each task.

use super::*;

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
