//! Tests of the feedback that resumes a builder: failed checks, failed reviews, and new commits.

use super::*;

#[test]
fn failed_checks_resume_the_builder_once_for_each_commit() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    assert!(fab.last_prompt().contains("feedback for #101: FixChecks"));
    assert!(fab.runner.started.borrow()[1].resume);

    // The builder stops with no new commit: the owner decides.
    fab.end(task, None, Fab::report("No idea."));
    fab.tick();
    fab.tick();
    assert_eq!(fab.starts(), 2);
    assert_eq!(fab.open_decisions().len(), 1);

    // After the answer, the builder resumes, and the tick can ask again.
    fab.answer_last("Look at the log.");
    fab.tick();
    assert_eq!(fab.starts(), 3);
    fab.end(task, None, Fab::report("Still no idea."));
    fab.tick();
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn a_new_commit_gets_new_feedback() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, Some("h2"), Fab::report("Fixed."));
    // The push changes the head of the pull request, and the new commit fails the review too.
    fab.forge.prs.borrow_mut().insert(101, {
        let mut pr = clean("h2");
        pr.review = Outcome::Failure;
        pr
    });
    fab.tick();
    assert_eq!(fab.forge.comments.borrow().len(), 1);
    assert_eq!(fab.starts(), 3);
    assert!(fab.last_prompt().contains("FixReview"));
}

#[test]
fn a_stale_head_from_the_forge_after_a_push_waits_for_the_next_tick() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, Some("h2"), Fab::report("Fixed."));
    // The tick pushes h2, but the forge still gives h1, which the builder got feedback about.
    fab.tick();
    assert_eq!(fab.forge.comments.borrow().len(), 1, "the tick pushed h2");
    assert!(
        fab.open_decisions().is_empty(),
        "the builder made a new commit"
    );
    assert_eq!(fab.starts(), 2);

    // When the forge gives h2, the builder gets the feedback about it.
    fab.forge.prs.borrow_mut().insert(101, {
        let mut pr = clean("h2");
        pr.review = Outcome::Failure;
        pr
    });
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 3);
    assert!(fab.last_prompt().contains("FixReview"));
}

#[test]
fn feedback_whose_run_did_not_start_is_given_again() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.runner.fail_start.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    fab.tick();
    assert!(
        fab.open_decisions().is_empty(),
        "the builder did not get the feedback"
    );
    assert_eq!(fab.starts(), 2);
    assert!(fab.last_prompt().contains("FixChecks"));
}
