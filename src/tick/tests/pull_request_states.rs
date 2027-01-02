//! Tests of the states of pull requests that the tick records.

use super::*;

impl Fab {
    /// The states of the pull requests of `task` that the tick recorded, oldest first.
    fn states(&self, task: i64) -> Vec<serde_json::Value> {
        let filter = event::Filter {
            subject: Some(task::subject(task)),
            kind: Some(pr_state::KIND.into()),
            ..Default::default()
        };
        event::list(&self.store, &filter)
            .unwrap()
            .into_iter()
            .map(|e| e.data)
            .collect()
    }
}

/// A state of pull request 101 with the commit `head`.
fn state(head: &str, checks: &str, review: &str, approval: serde_json::Value) -> serde_json::Value {
    json!({"pr": 101, "head": head, "checks": checks, "review": review, "blocking": null, "approval": approval})
}

#[test]
fn the_tick_records_each_change_of_the_state_of_a_pull_request_once() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    fab.tick();
    assert_eq!(
        fab.states(task),
        vec![
            // The tick read the pull request once before the test set it.
            state("new", "pending", "success", json!(null)),
            state("h1", "success", "success", json!("waits")),
        ]
    );
    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    let approved = state("h1", "success", "success", json!("approved"));
    assert_eq!(fab.states(task).last(), Some(&approved));
    // fab task show gives the newest state.
    let shown = serde_json::to_value(task::show(&fab.store, task).unwrap()).unwrap();
    assert_eq!(shown["pull_request"], approved);
}

#[test]
fn a_protected_change_that_fails_its_checks_needs_the_approval_after_them() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| {
        pr.level = Level::Protected;
        pr.checks = Outcome::Failure;
    });
    fab.tick();
    assert_eq!(
        fab.states(task).last(),
        Some(&state("h1", "failure", "success", json!("needed")))
    );
}

/// A failed review of the commit `abcdef1234` with 2 blocking findings.
const FAILED: &str = "<!-- fab-review: blocking -->\n## Review of abcdef1: blocking\n\n\
### charter: 1 finding(s), 1 blocking\n\n- **Blocking.** `a.rs`: x Fix: y\n\n\
### loss: 1 finding(s), 1 blocking\n\n- **Blocking.** `b.rs`: x Fix: y\n\n";

#[test]
fn the_state_of_a_failed_review_gives_its_blocking_findings_which_the_tick_reads_once() {
    let mut fab = Fab::new();
    fab.forge.reviews.borrow_mut().insert(101, FAILED.into());
    let task = fab.with_pr(|pr| {
        pr.head = "abcdef1234".into();
        pr.review = Outcome::Failure;
    });
    fab.forge.review_reads.borrow_mut().clear();
    fab.tick();
    fab.end(task, None, Fab::report("I disagree with the finding."));
    fab.tick();
    fab.tick();
    let mut failed = state("abcdef1234", "success", "failure", json!(null));
    failed["blocking"] = json!(2);
    assert_eq!(fab.states(task).len(), 2);
    assert_eq!(fab.states(task).last(), Some(&failed));
    assert_eq!(*fab.forge.review_reads.borrow(), vec![101]);
}

#[test]
fn a_count_of_blocking_findings_that_the_forge_did_not_give_is_read_again() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| {
        pr.head = "abcdef1234".into();
        pr.review = Outcome::Failure;
    });
    fab.forge.review_reads.borrow_mut().clear();
    fab.tick();
    // The comment of the review comes after the first read.
    fab.forge.reviews.borrow_mut().insert(101, FAILED.into());
    fab.end(task, None, Fab::report("I disagree with the finding."));
    fab.tick();
    fab.tick();
    let unknown = state("abcdef1234", "success", "failure", json!(null));
    let mut counted = unknown.clone();
    counted["blocking"] = json!(2);
    assert_eq!(fab.states(task)[1..], [unknown, counted]);
    assert_eq!(*fab.forge.review_reads.borrow(), vec![101; 2]);
}
