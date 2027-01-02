//! Tests of tasks that wait for other tasks.

use super::*;

#[test]
fn a_task_that_waits_does_not_start_or_take_a_slot_until_its_last_wait_is_done() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    let three = task::add(&mut fab.store, "owner", "Three", "", None, &[one, two])
        .unwrap()
        .id;
    let four = fab.add("Four");
    fab.slots = 3;
    fab.tick();
    let started: Vec<i64> = fab.runner.started.borrow().iter().map(|s| s.task).collect();
    assert_eq!(
        started,
        vec![one, two, four],
        "a task that waits takes no slot"
    );

    task::done(&mut fab.store, "owner", one).unwrap();
    fab.end(one, None, Fab::report("Dropped."));
    fab.tick();
    assert_eq!(
        fab.starts(),
        3,
        "a task waits while one of its waits is open"
    );
    task::done(&mut fab.store, "owner", two).unwrap();
    fab.end(two, None, Fab::report("Dropped."));
    fab.tick();
    assert_eq!(fab.starts(), 4);
    assert_eq!(fab.runner.started.borrow()[3].task, three);
}

#[test]
fn a_builder_entry_can_wait_for_tasks_and_for_earlier_entries() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    let other = fab.add("Other");
    fab.tick();
    let output: Output = serde_json::from_str(&format!(
        r#"{{"tasks": [{{"title": "Two"}}, {{"title": "Three", "after": [{other}], "after_entries": [1]}}]}}"#
    ))
    .unwrap();
    fab.end(task, Some("h1"), output);
    fab.tick();
    let tasks = task::list(&fab.store, task::States::Open).unwrap();
    let two = tasks.iter().find(|t| t.title == "Two").unwrap();
    let three = tasks.iter().find(|t| t.title == "Three").unwrap();
    assert_eq!(two.after, Vec::<i64>::new());
    assert_eq!(three.after, vec![other, two.id]);
    assert!(three.waiting);
    assert_eq!(fab.failures(), 0);
}

#[test]
fn a_builder_entry_that_waits_for_a_later_entry_or_a_missing_task_adds_no_tasks_and_resumes() {
    for after in [
        r#""after_entries": [2]"#,
        r#""after_entries": [1]"#,
        r#""after": [9]"#,
    ] {
        let mut fab = Fab::new();
        let task = fab.add("One");
        fab.tick();
        let output: Output = serde_json::from_str(&format!(
            r#"{{"tasks": [{{"title": "Two", {after}}}, {{"title": "Three"}}]}}"#
        ))
        .unwrap();
        fab.end(task, Some("h1"), output);
        fab.tick();
        assert_eq!(task::list(&fab.store, task::States::Open).unwrap().len(), 1);
        assert!(fab.forge.opened.borrow().is_empty(), "{after}");
        assert_eq!(fab.starts(), 2, "the builder resumes with the reason");
        assert!(fab.last_prompt().contains("tasks.json"), "{after}");
    }
}
