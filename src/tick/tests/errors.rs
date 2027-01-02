//! Tests of errors of the tick, and of the questions about them.

use super::*;

#[test]
fn a_forge_failure_leaves_the_run_open_and_the_next_tick_tries_again() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, Some("h1"), Fab::report("Done."));
    fab.forge.fail_open.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    assert_eq!(session::open_runs(&fab.store).unwrap().len(), 1);
    fab.tick();
    assert_eq!(fab.forge.opened.borrow().len(), 1);
    assert!(session::open_runs(&fab.store).unwrap().is_empty());
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn an_error_of_one_task_does_not_stop_the_others() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    fab.end(one, Some("h1"), Fab::report("Done."));
    fab.end(two, Some("h2"), Fab::report("Done."));
    fab.forge.fail_open.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    assert_eq!(
        fab.forge.opened.borrow().len(),
        1,
        "the other task opens its pull request"
    );
}

#[test]
fn the_same_error_twice_goes_to_the_owner_once() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, Some("h1"), Fab::report("Done."));
    for _ in 0..3 {
        fab.forge.fail_open.set(true);
        fab.tick();
    }
    fab.forge.fail_open.set(false);
    assert_eq!(fab.failures(), 2, "the task waits for the owner after two");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("the forge failed"));

    fab.answer_last("Try again.");
    fab.tick();
    assert_eq!(fab.starts(), 2, "the answer resumes the builder");
    assert!(fab.last_prompt().contains("Try again."));
    fab.end(task, Some("h1"), Fab::report("Again."));
    fab.tick();
    assert_eq!(
        fab.forge.opened.borrow().len(),
        1,
        "the commits of the first run open the pull request"
    );
}

#[test]
fn a_start_that_fails_each_time_goes_to_the_owner_once() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.runner.break_start.set(true);
    for _ in 0..4 {
        fab.tick();
    }
    assert_eq!(fab.failures(), 2, "the tick stops trying after two");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("the sandbox is broken"));
}

#[test]
fn an_open_notice_does_not_stop_a_question_about_an_error() {
    let mut fab = Fab::new();
    fab.forge.refuse_reviews.set(true);
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1, "the notice");
    fab.forge.break_pull_request.set(true);
    for _ in 0..3 {
        fab.tick();
    }
    assert_eq!(fab.failures(), 2);
    let questions: Vec<_> = fab
        .open_decisions()
        .into_iter()
        .filter(|d| !d.notice)
        .collect();
    assert_eq!(questions.len(), 1);
    assert!(
        questions[0]
            .question
            .contains("cannot read the pull request")
    );
}
