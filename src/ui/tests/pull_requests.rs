//! Tests of the state of a pull request on GitHub, on the page of its task and on the overview.

use super::*;
use crate::{event, pr_state};
use serde_json::json;

impl Fixture {
    /// An open task with the pull request `pr`.
    fn with_pr(&mut self, title: &str, pr: i64) -> i64 {
        let id = self.task(title, "", None);
        session::create(&mut self.store, "fab", id, "a-session").unwrap();
        session::set(
            &mut self.store,
            "fab",
            id,
            session::Field::Pr,
            &pr.to_string(),
        )
        .unwrap();
        id
    }

    /// Records a state of a pull request of `task`, as the tick does.
    fn state(&mut self, task: i64, data: serde_json::Value) {
        self.store
            .change(|tx| event::record(tx, "fab", pr_state::KIND, &task::subject(task), &data))
            .unwrap();
    }
}

/// The part of the overview with the open tasks.
fn open_tasks(overview: &str) -> &str {
    &overview[at(overview, "<h2>Open tasks</h2>")..at(overview, "<h2>Objectives</h2>")]
}

#[test]
fn the_task_page_and_the_overview_show_the_newest_state_of_the_pull_request() {
    let mut f = fixture();
    let green = f.with_pr("Green change", 12);
    f.state(
        green,
        json!({"pr": 12, "head": "abc", "checks": "pending", "review": "none", "blocking": null, "approval": null}),
    );
    f.state(
        green,
        json!({"pr": 12, "head": "abc", "checks": "success", "review": "success", "blocking": null, "approval": "waits"}),
    );
    let waits = "checks passed, review passed, waits for the approval of the owner";
    at(&f.page(&format!("/tasks/{green}")), waits);
    let overview = f.page("/");
    let tasks = open_tasks(&overview);
    let item = &tasks[at(tasks, "Green change")..];
    at(
        item,
        "href=\"https://github.com/hamishmorgan/fab/pull/12\">#12</a>: ",
    );
    at(item, waits);
    assert!(!tasks.contains("pending"), "only the newest state: {tasks}");

    let failing = f.with_pr("Failing change", 13);
    f.state(
        failing,
        json!({"pr": 13, "head": "def", "checks": "success", "review": "failure", "blocking": 2, "approval": "needed"}),
    );
    at(
        &f.page(&format!("/tasks/{failing}")),
        "checks passed, review failed with 2 blocking findings, needs the approval of the owner after the other steps",
    );

    // The state of an earlier pull request of the task is not the state of its pull request.
    let reopened = f.with_pr("Reopened change", 14);
    f.state(
        reopened,
        json!({"pr": 9, "head": "abc", "checks": "failure", "review": "none", "blocking": null, "approval": null}),
    );
    let page = f.page(&format!("/tasks/{reopened}"));
    assert!(!page.contains("checks failed"), "{page}");
    assert!(pr_state::current(&f.store, reopened).unwrap().is_none());

    // A task that is not open is not in the open tasks.
    task::done(&mut f.store, "fab", green).unwrap();
    assert!(!open_tasks(&f.page("/")).contains(waits));
}

#[test]
fn the_task_page_shows_the_findings_of_the_newest_review_of_the_pull_request() {
    let mut f = fixture();
    let id = f.with_pr("Reviewed change", 12);
    let review = |head: &str, text: &str| {
        json!({"pr": 12, "head": head, "lenses": [
            {"lens": "charter", "findings": [
                {"blocking": true, "text": text},
                {"blocking": false, "text": "`b.rs`: <a long word>."},
            ], "blocking": 1},
            {"lens": "loss", "findings": [], "blocking": 0},
            {"lens": "fewer-words", "findings": null, "blocking": null},
        ]})
    };
    for data in [
        review("abc", "An older finding."),
        review("def", "`a.rs:3`: The check is wrong."),
    ] {
        f.store
            .change(|tx| event::record(tx, "fab", crate::findings::KIND, &task::subject(id), &data))
            .unwrap();
    }
    let page = f.page(&format!("/tasks/{id}"));
    let section = &page[at(&page, "<h2>Review</h2>")..];
    at(section, "The review of def");
    let charter = at(section, "charter: 2 findings, 1 blocking");
    let blocking = at(
        section,
        "<strong>Blocking.</strong> `a.rs:3`: The check is wrong.",
    );
    at(section, "`b.rs`: &lt;a long word&gt;.");
    at(section, "loss: no findings");
    at(section, "fewer-words: the reviewer did not finish");
    assert!(charter < blocking);
    assert!(
        !page.contains("An older finding."),
        "only the newest review: {page}"
    );
}
