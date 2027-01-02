//! Tests of runs that stop at the usage limit, and of the pause until the limit resets.

use super::*;

#[test]
fn a_review_error_waits_for_the_usage_limit_to_reset_before_it_runs_again() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    // The run of another task stops at the usage limit.
    let other = fab.add("Two");
    fab.tick();
    let reset = fab.now + 3 * WAIT;
    fab.end(other, None, limited(Some(reset)));
    fab.tick();
    fab.now += WAIT;
    fab.tick();
    assert!(fab.forge.reruns.borrow().is_empty());
    fab.now = reset;
    fab.tick();
    assert_eq!(*fab.forge.reruns.borrow(), vec!["h1"]);
}

#[test]
fn a_run_at_the_usage_limit_waits_for_the_reset_and_resumes_with_the_same_reason() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(task, None, limited(Some(fab.now + 3600)));
    fab.tick();
    // No question for the owner, and no runs until the reset, also for other tasks.
    fab.add("Two");
    fab.now += 3599;
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);

    fab.now += 1;
    fab.tick();
    assert_eq!(fab.starts(), 4);
    {
        let started = fab.runner.started.borrow();
        assert_eq!(started[2].task, task);
        assert!(started[2].resume);
        assert!(started[2].prompt.contains("usage limit"));
    }
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "fix-review");

    // The retry ends as any run does.
    fab.end(task, None, Fab::report("No idea."));
    fab.tick();
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn a_run_at_the_usage_limit_with_no_reset_time_waits_for_a_while() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, limited(None));
    fab.tick();
    fab.now += WAIT - 1;
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 1);
    fab.now += 1;
    fab.tick();
    assert_eq!(fab.starts(), 2);
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "start");
}

#[test]
fn a_report_that_only_mentions_the_usage_limit_is_not_a_stop_at_the_limit() {
    assert!(at_limit(LIMIT));
    assert!(!at_limit(&format!(
        "The run of task 14 ended with \"{LIMIT}\"."
    )));
    assert!(!at_limit("Done."));
}

#[test]
fn a_retry_after_the_usage_limit_that_did_not_start_is_tried_again() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, None, limited(Some(fab.now + 60)));
    fab.tick();
    fab.now += 60;
    fab.runner.fail_start.set(true);
    fab.tick();
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 3);
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "fix-review");
}

#[test]
fn a_retry_after_the_usage_limit_that_fails_each_time_goes_to_the_owner_once() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, limited(Some(fab.now + 60)));
    fab.tick();
    fab.now += 60;
    fab.runner.break_start.set(true);
    fab.tick();
    fab.tick();
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn a_later_stop_at_the_usage_limit_with_an_earlier_reset_does_not_end_the_pause() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(one, None, limited(Some(fab.now + 5 * 3600)));
    fab.tick();
    fab.end(two, None, limited(None));
    fab.tick();
    fab.now += WAIT;
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.now += 5 * 3600 - WAIT;
    fab.tick();
    assert_eq!(fab.starts(), 4);
}

#[test]
fn the_owner_ends_the_pause_at_the_usage_limit_and_a_later_stop_pauses_again() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(one, None, limited(Some(fab.now + 5 * 3600)));
    fab.end(two, None, limited(Some(fab.now + 5 * 3600)));
    fab.tick();
    assert_eq!(fab.starts(), 2);
    // The owner knows that the limit no longer holds, for example after a change of plan.
    super::resume(&mut fab.store, "owner").unwrap();
    fab.tick();
    assert_eq!(fab.starts(), 4);
    {
        let started = fab.runner.started.borrow();
        assert!(started[2].resume && started[3].resume);
        assert!(started[2].prompt.contains("usage limit"));
    }
    let resumed = event::list(
        &fab.store,
        &event::Filter {
            kind: Some("fab.resumed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].actor, "owner");
    // A stop at the limit after the resume pauses the tick again.
    fab.end(one, None, limited(Some(fab.now + 3600)));
    fab.tick();
    fab.add("Three");
    fab.tick();
    assert_eq!(fab.starts(), 4);
}
