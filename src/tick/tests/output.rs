//! Tests of the output of a builder: the tasks that it adds and the decision that it asks.

use super::*;

#[test]
fn a_builder_can_add_tasks_and_ask_a_decision() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output: Output = serde_json::from_str(
        r#"{"report": "Asked.", "tasks": [{"title": "Two", "body": "More."}],
            "decision": {"question": "Which?", "options": ["a", "b"], "recommendation": "a"}}"#,
    )
    .unwrap();
    fab.end(task, None, output);
    fab.tick();
    let tasks = task::list(&fab.store, task::States::Open).unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[1].parent, Some(task));
    let events = event::list(
        &fab.store,
        &event::Filter {
            subject: Some("task/2".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(events[0].actor, "builder/task-1");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].question, "Which?");
    assert_eq!(open[0].options, vec!["a", "b"]);
}

/// A resumed builder can write the tasks of its earlier run again. A done subtask can be new work.
#[test]
fn a_builder_does_not_add_an_open_subtask_again() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let earlier = task::add(&mut fab.store, "builder/task-1", "Two", "", Some(task), &[]).unwrap();
    task::done(&mut fab.store, "owner", earlier.id).unwrap();
    task::add(
        &mut fab.store,
        "builder/task-1",
        "Three",
        "",
        Some(task),
        &[],
    )
    .unwrap();
    let output: Output = serde_json::from_str(
        r#"{"tasks": [{"title": "Two"}, {"title": "Three"}, {"title": "Four"}, {"title": "Four"}]}"#,
    )
    .unwrap();
    fab.end(task, None, output);
    fab.tick();
    let titles: Vec<String> = task::list(&fab.store, task::States::Open)
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(titles, vec!["One", "Three", "Two", "Four"]);
}

#[test]
fn a_builder_that_only_adds_tasks_splits_its_task() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output: Output =
        serde_json::from_str(r#"{"tasks": [{"title": "Two"}, {"title": "Three"}]}"#).unwrap();
    fab.end(task, None, output);
    fab.tick();
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "open");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "only the owner drops the task");
    assert_eq!(
        open[0].recommendation.as_deref(),
        Some(drop_task(task, "Tasks 2 and 3 do its work.").as_str())
    );
}
