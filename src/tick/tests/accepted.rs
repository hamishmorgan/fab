//! Tests of the acceptance of the owner: a merge on the forge while the review of the merged
//! commit has blocking findings.

use super::*;

impl Fab {
    /// The data of the events `kind` of `task`, oldest first.
    fn data(&self, task: i64, kind: &str) -> Vec<serde_json::Value> {
        let filter = event::Filter {
            subject: Some(task::subject(task)),
            kind: Some(kind.into()),
            ..Default::default()
        };
        event::list(&self.store, &filter)
            .unwrap()
            .into_iter()
            .map(|e| e.data)
            .collect()
    }
}

/// The head of the merged pull request.
const HEAD: &str = "abcdef1234";

/// A failed review of [`HEAD`] with 2 blocking findings.
const FAILED: &str = "<!-- fab-review: blocking -->\n## Review of abcdef1: blocking\n\n\
### charter: 2 finding(s), 2 blocking\n\n- **Blocking.** `a.rs`: x Fix: y\n- **Blocking.** `b.rs`: x Fix: y\n\n";

#[test]
fn a_merge_while_the_review_has_blocking_findings_is_the_acceptance_of_the_owner() {
    let mut fab = Fab::new();
    fab.forge.reviews.borrow_mut().insert(101, FAILED.into());
    let task = fab.with_pr(|pr| {
        pr.head = HEAD.into();
        pr.merged = true;
        pr.open = false;
        pr.review = Outcome::Failure;
    });
    fab.tick();
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "done");
    assert_eq!(fab.data(task, "pr.ended").len(), 1);
    assert_eq!(
        fab.data(task, "pr.accepted"),
        vec![json!({"pr": 101, "head": HEAD, "blocking": 2})]
    );
    assert!(
        fab.forge.merged.borrow().is_empty(),
        "the tick did not merge"
    );
    let shown = serde_json::to_value(task::show(&fab.store, task).unwrap()).unwrap();
    assert_eq!(
        shown["accepted"],
        json!({"pr": 101, "head": HEAD, "blocking": 2})
    );
}

#[test]
fn a_merge_after_a_review_with_no_blocking_findings_is_no_acceptance() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| {
        pr.head = HEAD.into();
        pr.merged = true;
        pr.open = false;
    });
    fab.tick();
    assert!(fab.data(task, "pr.accepted").is_empty());
    let shown = serde_json::to_value(task::show(&fab.store, task).unwrap()).unwrap();
    assert_eq!(shown["accepted"], json!(null));
}

#[test]
fn the_gate_does_not_merge_a_change_whose_review_has_blocking_findings() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.tick();
    assert!(fab.forge.merged.borrow().is_empty());
}

#[test]
fn the_acceptance_is_recorded_while_the_task_is_still_open() {
    let mut fab = Fab::new();
    fab.forge.reviews.borrow_mut().insert(101, FAILED.into());
    let task = fab.with_pr(|pr| {
        pr.head = HEAD.into();
        pr.merged = true;
        pr.open = false;
        pr.review = Outcome::Failure;
    });
    fab.tick();
    // Each write is its own transaction, so a stop of the tick between them keeps the earlier
    // ones. The task is done last: a stop before it makes the next tick find the merge again.
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        ..Default::default()
    };
    let kinds: Vec<String> = event::list(&fab.store, &filter)
        .unwrap()
        .into_iter()
        .map(|e| e.kind)
        .filter(|k| k == "pr.accepted" || k == "task.done")
        .collect();
    assert_eq!(kinds, vec!["pr.accepted", "task.done"]);
}
