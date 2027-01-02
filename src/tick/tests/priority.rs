//! Tests of the order of the tick: it takes the open tasks in the order of their priority.

use super::*;

#[test]
fn the_tick_starts_the_tasks_of_the_highest_priority_first() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    let three = fab.add("Three");
    task::prioritize(&mut fab.store, "owner", three, 1).unwrap();
    task::prioritize(&mut fab.store, "owner", one, -1).unwrap();
    fab.tick();
    let started: Vec<i64> = fab.runner.started.borrow().iter().map(|s| s.task).collect();
    assert_eq!(started, vec![three, two]);
}

#[test]
fn a_subtask_of_a_builder_gets_the_priority_of_its_task() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    task::prioritize(&mut fab.store, "owner", task, 4).unwrap();
    fab.tick();
    let output: Output =
        serde_json::from_str(r#"{"report": "Split.", "tasks": [{"title": "Two"}]}"#).unwrap();
    fab.end(task, None, output);
    fab.tick();
    let sub = task::list(&fab.store, task::States::All)
        .unwrap()
        .into_iter()
        .find(|t| t.parent == Some(task))
        .unwrap();
    assert_eq!(sub.priority, 4);
}
