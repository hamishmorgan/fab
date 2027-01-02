//! Tests of dropped tasks.

use super::*;

#[test]
fn the_run_of_a_dropped_task_opens_no_pull_request() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    task::drop(&mut fab.store, "owner", task, "Not needed.").unwrap();
    fab.end(task, Some("h1"), Fab::report("Done."));
    fab.tick();
    assert!(fab.forge.opened.borrow().is_empty());
    assert!(fab.open_decisions().is_empty());
    assert!(session::open_runs(&fab.store).unwrap().is_empty());
}

#[test]
fn a_dropped_task_does_not_start() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    task::drop(&mut fab.store, "owner", task, "Not needed.").unwrap();
    fab.tick();
    assert_eq!(fab.starts(), 0);
}

#[test]
fn the_option_to_drop_a_task_names_the_command_to_drop_it() {
    assert!(drop_task(7, "x").contains("fab task drop 7 --reason"));
}
