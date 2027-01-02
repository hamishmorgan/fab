//! Tests of reviews: protected changes, review requests, and reruns of a review that ends with
//! an error.

use super::*;

#[test]
fn a_protected_change_merges_after_the_owner_approves_its_head_on_the_forge() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    fab.tick();
    assert_eq!(
        *fab.forge.review_requests.borrow(),
        vec![101],
        "the tick asks once"
    );
    assert!(
        fab.open_decisions().is_empty(),
        "the task waits for no decision"
    );
    assert!(fab.forge.merged.borrow().is_empty());

    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
    assert_eq!(fab.starts(), 1, "an approval does not resume the builder");
}

#[test]
fn a_new_head_of_a_protected_change_needs_a_new_review() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    {
        let mut prs = fab.forge.prs.borrow_mut();
        let pr = prs.get_mut(&101).unwrap();
        pr.approved = None;
        pr.head = "h2".into();
    }
    fab.tick();
    assert_eq!(*fab.forge.review_requests.borrow(), vec![101, 101]);
    assert!(fab.forge.merged.borrow().is_empty());
}

#[test]
fn a_review_that_ends_with_an_error_runs_again_after_a_wait_and_then_goes_to_the_owner() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.level = Level::Protected;
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    let reruns = |fab: &Fab| fab.forge.reruns.borrow().clone();
    fab.now += WAIT - 1;
    fab.tick();
    assert!(
        reruns(&fab).is_empty(),
        "the review runs again after a wait"
    );
    fab.now += 1;
    fab.tick();
    assert_eq!(reruns(&fab), vec!["h1"]);
    assert!(fab.open_decisions().is_empty());
    assert!(fab.forge.review_requests.borrow().is_empty());

    // Until the rerun gives a result, the old error is no question, and a long review after the
    // rerun is not stale.
    fab.tick();
    fab.forge.prs.borrow_mut().entry(101).and_modify(|pr| {
        pr.review = Outcome::Pending;
        pr.age = gate::STALE + WAIT;
    });
    fab.tick();
    assert_eq!(reruns(&fab), vec!["h1"]);
    assert!(fab.open_decisions().is_empty());

    // The same head ends with an error again: the owner decides.
    fab.now += 600;
    let now = fab.now;
    fab.forge.prs.borrow_mut().entry(101).and_modify(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = now;
    });
    fab.tick();
    fab.tick();
    assert_eq!(reruns(&fab), vec!["h1"]);
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("the review ended with an error"));
    assert_eq!(open[0].options.len(), 2);
}

#[test]
fn a_rerun_of_the_review_that_gives_no_result_goes_to_the_owner() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    fab.now += WAIT;
    fab.tick();
    assert_eq!(fab.forge.reruns.borrow().len(), 1);
    fab.now += gate::STALE;
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    fab.now += 1;
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
    assert_eq!(fab.forge.reruns.borrow().len(), 1);
}

#[test]
fn a_new_head_gets_its_own_rerun_of_the_review() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    fab.now += WAIT;
    fab.tick();
    fab.forge.prs.borrow_mut().entry(101).and_modify(|pr| {
        pr.head = "h2".into();
        pr.review_at = errored + WAIT + 1;
    });
    fab.now += WAIT + 1;
    fab.tick();
    assert_eq!(*fab.forge.reruns.borrow(), vec!["h1", "h2"]);
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn a_refused_review_request_leaves_the_change_waiting() {
    let mut fab = Fab::new();
    fab.forge.refuse_reviews.set(true);
    fab.with_pr(|pr| pr.level = Level::Protected);
    for _ in 0..3 {
        fab.tick();
    }
    assert_eq!(fab.failures(), 0);
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "a notice tells the owner");
    assert!(open[0].notice);
    assert_eq!(
        *fab.forge.review_requests.borrow(),
        vec![101],
        "asked once for the head"
    );
    assert_eq!(fab.starts(), 1);
    assert!(fab.forge.merged.borrow().is_empty());

    fab.answer_last("ok");
    fab.tick();
    assert_eq!(fab.starts(), 1, "the answer of a notice resumes no builder");
    assert!(
        fab.open_decisions().is_empty(),
        "and the tick does not ask again"
    );
    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
}

#[test]
fn a_notice_does_not_hold_the_merge() {
    let mut fab = Fab::new();
    fab.forge.refuse_reviews.set(true);
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
    assert_eq!(fab.starts(), 1);
}
