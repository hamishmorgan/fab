//! Tests of where the store is, and of several processes that use it at the same time.

use super::*;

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
