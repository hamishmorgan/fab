//! Tests of the arguments of the command `fab tick`.

use super::*;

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
