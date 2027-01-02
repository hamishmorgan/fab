//! Tests of the findings of the reviews that the tick records.

use super::*;

/// The head of the pull request whose review comment [`COMMENT`] is.
const HEAD: &str = "abcdef1234";

/// A review comment of [`HEAD`] with 2 findings, of which 1 blocks, and a reviewer that did not
/// finish. The text of a finding can have more than one line, and a blank line.
const COMMENT: &str = "<!-- fab-review: blocking -->
## Review of abcdef1: blocking

### charter: 2 finding(s), 1 blocking

- **Blocking.** `a.rs:3`: The check is wrong. Fix: Check it.
- `b.rs`: A word is long.

It has a blank line. Fix: Use a short word.

### loss: 0 finding(s), 0 blocking

### fewer-words: the reviewer did not finish

    Error: the budget ran out.

";

/// The findings of [`COMMENT`], as the event gives them.
fn findings() -> serde_json::Value {
    json!({
        "pr": 101,
        "head": HEAD,
        "lenses": [
            {"lens": "charter", "findings": [
                {"blocking": true, "text": "`a.rs:3`: The check is wrong. Fix: Check it."},
                {"blocking": false, "text": "`b.rs`: A word is long.\n\nIt has a blank line. Fix: Use a short word."},
            ], "blocking": 1},
            {"lens": "loss", "findings": [], "blocking": 0},
            {"lens": "fewer-words", "findings": null, "blocking": null},
        ],
    })
}

impl Fab {
    /// The findings of the reviews of `task` that the tick recorded, oldest first.
    fn findings(&self, task: i64) -> Vec<serde_json::Value> {
        let filter = event::Filter {
            subject: Some(task::subject(task)),
            kind: Some(crate::findings::KIND.into()),
            ..Default::default()
        };
        event::list(&self.store, &filter)
            .unwrap()
            .into_iter()
            .map(|e| e.data)
            .collect()
    }
}

#[test]
fn the_tick_records_the_findings_of_the_review_of_a_head_once() {
    let mut fab = Fab::new();
    fab.forge.reviews.borrow_mut().insert(101, COMMENT.into());
    let task = fab.with_pr(|pr| {
        pr.head = HEAD.into();
        pr.review = Outcome::Failure;
    });
    fab.forge.review_reads.borrow_mut().clear();
    fab.tick();
    fab.end(task, None, Fab::report("I disagree with the finding."));
    fab.tick();
    fab.tick();
    assert_eq!(fab.findings(task), vec![findings()]);
    assert_eq!(*fab.forge.review_reads.borrow(), vec![101]);
    // fab task show gives the findings of the newest review of the pull request.
    let shown = serde_json::to_value(task::show(&fab.store, task).unwrap()).unwrap();
    assert_eq!(shown["review"], findings());
}

#[test]
fn the_tick_records_the_findings_of_a_review_that_passed() {
    let mut fab = Fab::new();
    let passed = "<!-- fab-review: clean -->\n## Review of abcdef1: clean\n\n\
### charter: 1 finding(s), 0 blocking\n\n- `b.rs`: A word is long. Fix: Use a short word.\n\n";
    fab.forge.reviews.borrow_mut().insert(101, passed.into());
    let task = fab.with_pr(|pr| pr.head = HEAD.into());
    fab.tick();
    let text = "`b.rs`: A word is long. Fix: Use a short word.";
    assert_eq!(
        fab.findings(task),
        vec![json!({"pr": 101, "head": HEAD, "lenses": [
            {"lens": "charter", "findings": [{"blocking": false, "text": text}], "blocking": 0},
        ]})]
    );
}

#[test]
fn the_comment_of_the_review_of_another_head_is_read_again() {
    let mut fab = Fab::new();
    let older = COMMENT.replace("abcdef1", "0123456");
    fab.forge.reviews.borrow_mut().insert(101, older);
    let task = fab.with_pr(|pr| {
        pr.head = HEAD.into();
        pr.review = Outcome::Failure;
    });
    fab.forge.review_reads.borrow_mut().clear();
    fab.tick();
    assert_eq!(fab.findings(task), Vec::<serde_json::Value>::new());
    fab.forge.reviews.borrow_mut().insert(101, COMMENT.into());
    fab.end(task, None, Fab::report("I disagree with the finding."));
    fab.tick();
    assert_eq!(fab.findings(task), vec![findings()]);
    assert_eq!(*fab.forge.review_reads.borrow(), vec![101, 101]);
}

#[test]
fn the_tick_reads_no_comment_of_a_review_that_did_not_finish() {
    let mut fab = Fab::new();
    fab.forge.reviews.borrow_mut().insert(101, COMMENT.into());
    let task = fab.with_pr(|pr| {
        pr.head = HEAD.into();
        pr.review = Outcome::Pending;
    });
    fab.forge.review_reads.borrow_mut().clear();
    fab.tick();
    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().review = Outcome::Error;
    fab.tick();
    assert_eq!(fab.findings(task), Vec::<serde_json::Value>::new());
    assert_eq!(*fab.forge.review_reads.borrow(), Vec::<i64>::new());
}
