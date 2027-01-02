//! Tests of runs that the host loses: runs that end with no exit status.

use super::*;

#[test]
fn a_lost_run_resumes_with_the_same_reason_and_a_second_loss_goes_to_the_owner() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.lose(task, Output::default());
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 3);
    {
        let started = fab.runner.started.borrow();
        assert!(started[2].resume);
        assert!(started[2].prompt.contains("lost"));
        assert!(started[2].prompt.contains("$FAB_OUT"));
    }
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "fix-review");

    // The same cause again: the owner decides.
    fab.lose(task, Output::default());
    fab.tick();
    fab.tick();
    assert_eq!(fab.starts(), 3);
    let decisions = fab.open_decisions();
    assert_eq!(decisions.len(), 1);
    assert!(decisions[0].question.contains("no exit status"));

    // After the answer, a loss resumes again with no question.
    fab.answer_last("Try again.");
    fab.tick();
    assert_eq!(fab.starts(), 4);
    fab.lose(task, Output::default());
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 5);
}

#[test]
fn a_lost_first_run_resumes_instead_of_asking_the_owner() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.lose(task, Output::default());
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs[0].exit, None);
    assert!(runs[0].ended_at.is_some());
    assert_eq!(runs[1].reason, "start");
}

#[test]
fn the_tick_takes_nothing_of_the_output_of_a_lost_run() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output = Output {
        report: "Done.".into(),
        tasks: vec![NewTask {
            title: "More".into(),
            body: String::new(),
            after: vec![],
            after_entries: vec![],
        }],
        decision: Some(decision::Question {
            question: "Which?".into(),
            options: vec!["A".into(), "B".into()],
            recommendation: None,
        }),
        ..Output::default()
    };
    fab.forge.pushes.borrow_mut().insert(task, "h1".into());
    fab.lose(task, output);
    fab.tick();
    assert!(fab.forge.pushed.borrow().is_empty());
    assert!(fab.forge.opened.borrow().is_empty());
    assert!(fab.open_decisions().is_empty());
    assert_eq!(task::list(&fab.store, task::States::Open).unwrap().len(), 1);
    assert_eq!(fab.starts(), 2);
}

#[test]
fn a_retry_after_a_lost_run_that_did_not_start_is_tried_again() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.lose(task, Output::default());
    fab.runner.fail_start.set(true);
    fab.tick();
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);
    // The run that started retries the lost run, so its loss goes to the owner.
    fab.lose(task, Output::default());
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}
