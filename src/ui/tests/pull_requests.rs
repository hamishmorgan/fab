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
