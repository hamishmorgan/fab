//! Tests of the start and the end of runs: the prompts, the pull requests, and the reports.

use super::*;

#[test]
fn the_first_prompt_says_what_the_sandbox_hides() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.tick();
    let prompt = fab.last_prompt();
    assert!(prompt.contains("The sandbox shows the host read-only"));
    assert!(prompt.contains(
        "Of the host, only this checkout, your home directory, and $FAB_OUT are writable."
    ));
    assert!(prompt.contains("a builder in the same sandbox can do"));
    assert!(!prompt.contains("Do not read the store"));
    assert!(
        prompt
            .contains("a read-only copy of the store and of the runs, from the start of your run")
    );
    assert!(prompt.contains("Read the store only with the command `fab`, not with SQL"));
    assert!(prompt.contains("$FAB_HOME/tasks/<task>/runs/<run>"));
    assert!(prompt.contains("`fab` refuses each change"));
    assert!(!prompt.contains("Never read the transcripts of agent sessions"));
    assert!(prompt.contains("\"after\" (an array of the ids of existing tasks)"));
    assert!(prompt.contains("\"after_entries\" (an array of the positions of earlier entries"));
    assert!(prompt.contains(
        "The builder of a task that you add starts at once from the default branch, without the commits of this task."
    ));
    assert!(prompt.contains("give it \"after\" with the id of this task, 1."));
    assert!(prompt.contains(
        "Before you add a task, run `fab task list`, and `git log origin/HEAD` after `git fetch origin`."
    ));
    assert!(
        prompt.contains("no open task and no commit on the default branch already does its work")
    );
    assert!(prompt.contains("Add no task for work that your own change does."));
}

#[test]
fn a_tick_starts_open_tasks_up_to_the_slots() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.add("Two");
    fab.add("Three");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    let started = fab.runner.started.borrow();
    assert!(!started[0].resume);
    assert!(started[0].prompt.contains("## Task 1: One"));
    assert!(started[0].prompt.contains("The body."));
    drop(started);
    fab.tick();
    assert_eq!(fab.starts(), 2, "running tasks start no second run");
}

#[test]
fn the_commits_of_a_run_open_a_pull_request_with_the_goal() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, Some("h1"), Fab::report("## Done\n\nI did it."));
    fab.tick();
    let opened = fab.forge.opened.borrow();
    assert_eq!(opened.len(), 1);
    let (branch, title, body) = &opened[0];
    assert_eq!(branch, "task/1");
    assert_eq!(title, "One");
    assert!(body.starts_with("## Goal\n\nTask 1: One\n\nThe body."));
    assert!(
        body.contains("### Done"),
        "the report cannot end the goal: {body}"
    );
    drop(opened);
    let session = session::get(&fab.store, task).unwrap().unwrap();
    assert_eq!(session.pr, Some(101));
}

#[test]
fn a_run_without_commits_resumes_once_then_asks_the_owner_and_resumes_with_the_answer() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, Fab::report("I stopped."));
    fab.tick();
    assert_eq!(fab.starts(), 2, "the tick resumes the builder once");
    fab.end(task, None, Fab::report("I could not."));
    fab.tick();
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("I could not."));
    fab.tick();
    assert_eq!(fab.starts(), 2, "a task waits for its decision");

    fab.answer_last("Try harder.");
    fab.tick();
    assert_eq!(fab.starts(), 3);
    let started = fab.runner.started.borrow();
    assert!(started[2].resume);
    assert!(started[2].prompt.contains("Try harder."));
    drop(started);
    fab.tick();
    assert_eq!(fab.starts(), 3, "an answer is given once");
}

#[test]
fn a_failed_start_starts_again_and_the_same_failure_twice_goes_to_the_owner() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.runner.fail_start.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    fab.tick();
    assert!(fab.open_decisions().is_empty(), "the tick starts again");
    assert_eq!(fab.starts(), 1);
    {
        let started = fab.runner.started.borrow();
        assert!(!started[0].resume, "the agent session is new");
        assert!(started[0].prompt.contains("You are the builder"));
    }

    let mut fab = Fab::new();
    fab.add("One");
    fab.runner.break_start.set(true);
    fab.tick();
    fab.tick();
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "the same error twice");
    fab.runner.break_start.set(false);
    fab.answer_last("Try again.");
    fab.tick();
    assert_eq!(fab.starts(), 1);
    let started = fab.runner.started.borrow();
    assert!(!started[0].resume, "the agent session is new");
    assert!(started[0].prompt.contains("You are the builder"));
    assert!(started[0].prompt.contains("Try again."));
}

#[test]
fn the_end_of_a_run_records_its_usage_limits_and_report() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let usage = serde_json::json!({"cost_usd": 0.5, "turns": 3, "duration_ms": 9});
    let limits = vec![crate::limits::Limit {
        window: "five_hour".into(),
        utilization: 0.4,
        resets_at: 1798718400,
        status: "allowed".into(),
    }];
    fab.end(
        task,
        Some("h1"),
        Output {
            usage: usage.clone(),
            limits: limits.clone(),
            ..Fab::report("Done.")
        },
    );
    fab.tick();
    let events = crate::event::list(
        &fab.store,
        &crate::event::Filter {
            subject: Some(task::subject(task)),
            ..Default::default()
        },
    )
    .unwrap();
    let ended = events.iter().find(|e| e.kind == "run.ended").unwrap();
    assert_eq!(ended.data["usage"], usage);
    assert_eq!(ended.data["limits"], serde_json::to_value(&limits).unwrap());
    assert_eq!(ended.data["report"], "Done.");
}

#[test]
fn a_report_whose_comment_failed_is_posted_by_the_retry() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(1, Some("h2"), Fab::report("Fixed."));
    fab.forge.fail_comment.set(true);
    fab.tick();
    assert!(fab.forge.comments.borrow().is_empty());
    fab.tick();
    let comments = fab.forge.comments.borrow();
    assert_eq!(comments.len(), 1);
    assert!(comments[0].1.contains("h2") && comments[0].1.contains("Fixed."));
}

#[test]
fn a_run_without_new_commits_posts_no_report() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.tick();
    fab.end(1, Some("h1"), Fab::report("Nothing to fix."));
    fab.tick();
    assert!(fab.forge.comments.borrow().is_empty());
}

#[test]
fn the_tick_fires_the_routines_before_it_starts_runs() {
    let mut fab = Fab::new();
    let every = crate::routine::Trigger::Every(3600);
    crate::routine::add(&mut fab.store, "owner", "Look", "Look at it.", &every).unwrap();
    fab.tick();
    let tasks = task::list(&fab.store, task::States::Open).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].routine, Some(1));
    assert_eq!(fab.starts(), 1);
    assert!(fab.last_prompt().contains("## Task 1: Look\n\nLook at it."));
    // The time of the tick decides when a schedule is due.
    task::done(&mut fab.store, "owner", 1).unwrap();
    fab.now += 3599;
    fab.tick();
    assert!(
        task::list(&fab.store, task::States::Open)
            .unwrap()
            .is_empty()
    );
    fab.now += 1;
    fab.tick();
    assert_eq!(task::list(&fab.store, task::States::Open).unwrap().len(), 1);
}
