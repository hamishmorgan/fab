//! Tests of the status of the tick.

use super::*;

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
