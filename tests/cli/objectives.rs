//! Tests of objectives.

use super::*;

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
