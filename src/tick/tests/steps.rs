//! Tests of the steps that the tick takes in place of a question to the owner, each with a limit,
//! so that a cause that repeats still reaches the owner.

use super::questions::{answers, question};
use super::*;

fn kinds(fab: &Fab, task: i64) -> Vec<String> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        ..Default::default()
    };
    event::list(&fab.store, &filter)
        .unwrap()
        .into_iter()
        .map(|e| e.kind)
        .collect()
}

fn waits_for_a_missing_task() -> Output {
    serde_json::from_str(r#"{"report": "Done.", "tasks": [{"title": "Two", "after": [9]}]}"#)
        .unwrap()
}

#[test]
fn a_refused_output_resumes_the_builder_with_the_reason_and_a_second_refusal_asks() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, Some("h1"), waits_for_a_missing_task());
    fab.tick();
    assert!(fab.open_decisions().is_empty(), "the builder can fix it");
    assert!(
        fab.forge.pushed.borrow().is_empty(),
        "the tick pushed nothing"
    );
    assert_eq!(task::list(&fab.store, task::States::Open).unwrap().len(), 1);
    assert!(
        session::open_runs(&fab.store).unwrap().len() == 1,
        "the resume"
    );
    assert_eq!(fab.starts(), 2);
    let prompt = fab.last_prompt();
    assert!(
        prompt.contains("refused the output of your last run"),
        "{prompt}"
    );
    assert!(prompt.contains("task 9 does not exist"), "{prompt}");
    assert!(kinds(&fab, task).contains(&REFUSED.to_string()));
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs[1].reason, "start", "the resume keeps the reason");

    // The same refusal again: the owner decides.
    fab.end(task, Some("h1"), waits_for_a_missing_task());
    fab.tick();
    assert_eq!(fab.starts(), 2);
    let d = question(&fab);
    assert!(
        d.question.contains("task 9 does not exist"),
        "{}",
        d.question
    );
    assert!(
        d.question.contains("already resumed the builder once"),
        "{}",
        d.question
    );
    assert!(answers(&d));
    assert!(session::open_runs(&fab.store).unwrap().is_empty());
}

#[test]
fn a_run_with_no_commits_resumes_once_and_then_asks() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, Fab::report("I stopped."));
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);
    let prompt = fab.last_prompt();
    assert!(prompt.contains("no commits"), "{prompt}");
    assert!(prompt.contains("$FAB_OUT/no-change.json"), "{prompt}");
    assert!(prompt.contains("$FAB_OUT/wait.json"), "{prompt}");

    fab.end(task, None, Fab::report("I stopped again."));
    fab.tick();
    assert_eq!(fab.starts(), 2);
    let d = question(&fab);
    assert!(d.question.contains("I stopped again."));
    assert!(d.question.contains("Runs 1 and 2"), "{}", d.question);
    assert!(answers(&d));
}

#[test]
fn a_task_that_needs_no_change_asks_to_drop_it_with_the_reason() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output: Output = serde_json::from_str(
        r#"{"report": "Nothing to do.", "no_change": {"reason": "Commit 7cd6621 (#46) fixed it: tests/cli.rs:9."}}"#,
    )
    .unwrap();
    fab.end(task, None, output);
    fab.tick();
    assert_eq!(fab.starts(), 1, "no resume");
    let d = question(&fab);
    assert!(d.question.contains("needs no change"), "{}", d.question);
    assert!(d.question.contains("tests/cli.rs:9"), "{}", d.question);
    let drop = drop_task(task, "Commit 7cd6621 (#46) fixed it: tests/cli.rs:9.");
    assert_eq!(d.recommendation.as_deref(), Some(drop.as_str()));
    assert!(answers(&d));

    // The drop closes the question.
    task::drop(&mut fab.store, "owner", task, "Main has the fix.").unwrap();
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn a_builder_makes_its_task_wait_and_resumes_when_the_wait_ends() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    let other = fab.add("Other");
    fab.tick();
    let output: Output = serde_json::from_str(&format!(
        r#"{{"report": "Waits.", "wait": {{"after": [{other}], "reason": "It builds on the branch of task {other}."}}}}"#
    ))
    .unwrap();
    fab.end(task, None, output);
    fab.tick();
    assert!(fab.open_decisions().is_empty(), "no question");
    let shown = task::show(&fab.store, task).unwrap().task;
    assert_eq!(shown.after, vec![other]);
    assert!(shown.waiting);
    let events = event::list(
        &fab.store,
        &event::Filter {
            subject: Some(task::subject(task)),
            kind: Some("task.waited".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(events[0].actor, "builder/task-1");
    fab.tick();
    assert_eq!(fab.starts(), 2, "the task does not start while it waits");

    task::done(&mut fab.store, "owner", other).unwrap();
    fab.tick();
    assert_eq!(fab.starts(), 3);
    let prompt = fab.last_prompt();
    assert_eq!(fab.runner.started.borrow()[2].task, task);
    assert!(prompt.contains(&format!("task {other}")), "{prompt}");
    assert!(prompt.contains("done or dropped"), "{prompt}");
    fab.tick();
    assert_eq!(fab.starts(), 3, "one resume");
}

#[test]
fn a_wait_for_a_missing_task_is_refused() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output: Output =
        serde_json::from_str(r#"{"wait": {"after": [9], "reason": "Why."}}"#).unwrap();
    fab.end(task, None, output);
    fab.tick();
    assert!(fab.last_prompt().contains("task 9 does not exist"));
    assert!(task::show(&fab.store, task).unwrap().task.after.is_empty());
}

#[test]
fn the_first_prompt_says_how_to_wait_to_report_no_change_and_to_ask_in_plain_words() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.tick();
    let prompt = fab.last_prompt();
    for text in [
        "$FAB_OUT/wait.json",
        "$FAB_OUT/no-change.json",
        "only a choice that has more than one sensible answer",
        "in plain words",
        "the exact command",
        "which option you recommend, and why",
    ] {
        assert!(prompt.contains(text), "{text}: {prompt}");
    }
    assert!(RESUME.contains("$FAB_OUT/wait.json"));
    assert!(RESUME.contains("$FAB_OUT/no-change.json"));
}

#[test]
fn a_refused_run_keeps_its_usage_and_its_exit_status() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let mut output = waits_for_a_missing_task();
    output.usage = json!({"cost_usd": 1.5, "turns": 7});
    fab.end_with(task, Some("h1"), output, Some(0));
    fab.tick();
    let ended = event::list(
        &fab.store,
        &event::Filter {
            subject: Some(task::subject(task)),
            kind: Some("run.ended".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].data["usage"]["cost_usd"], 1.5);
    assert_eq!(ended[0].data["exit"], 0, "a refused run is not lost");
    assert_eq!(session::runs(&fab.store, task).unwrap()[0].exit, Some(0));
}

#[test]
fn a_report_of_no_change_on_a_task_with_a_pull_request_asks_to_drop_it() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2, "the builder gets the failed checks");
    let output: Output = serde_json::from_str(
        r#"{"report": "Main fixed it.", "no_change": {"reason": "Commit abc (#46) fixed it."}}"#,
    )
    .unwrap();
    fab.end(task, None, output);
    fab.tick();
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("needs no change"), "{}", d.question);
    assert!(
        d.question
            .contains("Pull request #101 of the task stays open"),
        "{}",
        d.question
    );
    let drop = drop_task(task, "Commit abc (#46) fixed it.");
    assert_eq!(d.recommendation.as_deref(), Some(drop.as_str()));
}

/// The output of a run that makes its task wait for `after`.
fn waits(after: &str) -> Output {
    serde_json::from_str(&format!(
        r#"{{"wait": {{"after": {after}, "reason": "Why."}}}}"#
    ))
    .unwrap()
}

fn waited(fab: &Fab, task: i64) -> usize {
    kinds(fab, task)
        .iter()
        .filter(|k| *k == "task.waited")
        .count()
}

#[test]
fn a_wait_of_a_task_for_itself_is_refused() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, waits("[1]"));
    fab.tick();
    assert!(fab.last_prompt().contains("cannot wait for itself"));
    assert_eq!(waited(&fab, task), 0);
}

#[test]
fn a_run_whose_push_the_tick_refuses_leaves_no_waits() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    let other = fab.add("Other");
    fab.tick();
    fab.forge.refuse_push.set(true);
    fab.end(task, Some("h1"), waits(&format!("[{other}]")));
    fab.tick();
    assert!(
        fab.last_prompt()
            .contains("the secret check found a secret")
    );
    assert_eq!(waited(&fab, task), 0);
    assert!(task::show(&fab.store, task).unwrap().task.after.is_empty());
}

#[test]
fn a_wait_that_makes_a_cycle_is_an_error_of_the_tick() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    let other = task::add(&mut fab.store, "owner", "Other", "", None, &[task])
        .unwrap()
        .id;
    fab.tick();
    fab.end(task, None, waits(&format!("[{other}]")));
    fab.tick();
    assert_eq!(fab.failures(), 1);
    assert_eq!(waited(&fab, task), 0);
    assert_eq!(
        session::open_runs(&fab.store).unwrap().len(),
        1,
        "the run stays open"
    );
}

#[test]
fn a_wait_that_names_a_task_twice_waits_for_it_once() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    let other = fab.add("Other");
    fab.tick();
    fab.end(task, None, waits(&format!("[{other}, {other}]")));
    fab.tick();
    assert_eq!(fab.failures(), 0);
    assert_eq!(
        task::show(&fab.store, task).unwrap().task.after,
        vec![other]
    );
    assert_eq!(waited(&fab, task), 1);
}

#[test]
fn refusals_and_empty_runs_in_a_row_reach_the_owner_whatever_their_causes() {
    // Two refusals for different reasons.
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, waits_for_a_missing_task());
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(task, None, waits("[1]"));
    fab.tick();
    assert_eq!(fab.starts(), 2, "no third run");
    let d = question(&fab);
    assert!(
        d.question.contains("cannot wait for itself"),
        "{}",
        d.question
    );

    // An empty run, and then a refused run.
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, Fab::report("Nothing."));
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(task, None, waits_for_a_missing_task());
    fab.tick();
    assert_eq!(fab.starts(), 2, "no third run");
    question(&fab);

    // A refused run, and then an empty run.
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, waits_for_a_missing_task());
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(task, None, Fab::report("Nothing."));
    fab.tick();
    assert_eq!(fab.starts(), 2, "no third run");
    question(&fab);
}
