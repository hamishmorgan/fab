//! Tests of the summary at the top of the overview: what waits for the owner, and what happens.

use super::*;
use crate::{event, pr_state, status};
use serde_json::json;

/// The part of the overview from the heading `from` to the heading `to`.
fn section<'a>(page: &'a str, from: &str, to: &str) -> &'a str {
    &page[at(page, from)..at(page, to)]
}

fn waits(page: &str) -> &str {
    section(page, "<h2>Waits for you</h2>", "<h2>Happening now</h2>")
}

fn happening(page: &str) -> &str {
    section(page, "<h2>Happening now</h2>", "<h2>Status</h2>")
}

impl Fixture {
    /// An open task with the pull request `pr`, in the state `state`.
    fn pr_in(&mut self, title: &str, pr: i64, state: serde_json::Value) -> i64 {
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
        let mut data = json!({"pr": pr, "head": "abc", "blocking": null, "approval": null});
        data.as_object_mut()
            .unwrap()
            .extend(state.as_object().unwrap().clone());
        self.store
            .change(|tx| event::record(tx, "fab", pr_state::KIND, &task::subject(id), &data))
            .unwrap();
        id
    }
}

#[test]
fn the_summary_comes_first_and_says_nothing_when_nothing_waits_or_happens() {
    let f = fixture();
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    let page = f.page("/");
    let first = at(&page, "<h2>");
    assert_eq!(first, at(&page, "<h2>Waits for you</h2>"), "{page}");
    at(waits(&page), "Nothing.");
    at(happening(&page), "Nothing.");
}

#[test]
fn an_open_decision_waits_for_the_owner_with_a_link_and_its_command() {
    let mut f = fixture();
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    let task = f.task("A task", "", None);
    let d = f.ask(task, "An open question?");
    let page = f.page("/");
    let waits = waits(&page);
    at(waits, &format!("href=\"/decisions/{d}\""));
    at(waits, "An open question?");
    at(waits, &format!("fab decision answer {d}"));
    assert!(!waits.contains("Nothing."), "{waits}");
    decision::answer(&mut f.store, "owner", d, "Yes").unwrap();
    at(self::waits(&f.page("/")), "Nothing.");
}

#[test]
fn a_pull_request_that_waits_for_the_approval_of_the_owner_waits_for_the_owner() {
    let mut f = fixture();
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    f.pr_in(
        "Protected change",
        21,
        json!({"checks": "success", "review": "success", "approval": "waits"}),
    );
    f.pr_in(
        "Early protected change",
        22,
        json!({"checks": "pending", "review": "none", "approval": "needed"}),
    );
    let page = f.page("/");
    let waits = waits(&page);
    at(
        waits,
        "href=\"https://github.com/hamishmorgan/fab/pull/21\"",
    );
    at(waits, "Approve the newest commit");
    assert!(!waits.contains("pull/22"), "{waits}");
}

#[test]
fn a_stale_loop_a_failed_tick_and_a_pause_at_the_usage_limit_wait_for_the_owner() {
    let mut f = fixture();
    let page = f.page("/");
    at(waits(&page), "journalctl --user -u fab");
    status::ticked(&f.ui.layout, crate::now(), Some("the forge is down")).unwrap();
    let until = crate::now() + 3600;
    f.store
        .change(|tx| event::record(tx, "fab", "run.limited", "task/1", &json!({"until": until})))
        .unwrap();
    let page = f.page("/");
    let waits = waits(&page);
    at(waits, "the forge is down");
    at(waits, "fab resume");
    assert!(!waits.contains("No tick ended"), "{waits}");
}

#[test]
fn the_summary_shows_the_runs_the_pull_requests_the_waiting_tasks_and_the_assessments() {
    let mut f = fixture();
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    let running = f.task("Running task", "", None);
    session::create(&mut f.store, "fab", running, "a-session").unwrap();
    let run = session::start_run(&mut f.store, "fab", running, "fix-checks").unwrap();
    f.pr_in(
        "Checked change",
        31,
        json!({"checks": "pending", "review": "none"}),
    );
    f.pr_in(
        "Reviewed change",
        32,
        json!({"checks": "success", "review": "pending"}),
    );
    f.pr_in(
        "Green change",
        33,
        json!({"checks": "success", "review": "success"}),
    );
    f.pr_in(
        "Failed change",
        34,
        json!({"checks": "failure", "review": "none"}),
    );
    task::add(&mut f.store, "tester", "Waiting task", "", None, &[running]).unwrap();
    f.objective("Tested commands", "Each command has a test.");
    let page = f.page("/");
    let now = happening(&page);
    let runs = at(now, &format!("href=\"/runs/{}\"", run.id));
    at(&now[runs..], "fix-checks");
    let checks = at(now, "In checks or in review");
    let merge = at(now, "Wait to merge");
    assert!(checks < merge, "{now}");
    at(&now[checks..merge], "pull/31");
    at(&now[checks..merge], "pull/32");
    at(&now[merge..], "pull/33");
    assert!(!now.contains("pull/34"), "the builder fixes it: {now}");
    at(now, "1 task waits for other tasks");
    at(now, "Objective 1: Tested commands");
    at(now, "the next tick");
}

#[test]
fn the_waits_link_to_the_open_pull_requests_of_each_project_that_no_task_owns() {
    let mut f = fixture();
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    crate::project::add(&mut f.store, "tester", "site", "owner/site").unwrap();
    let page = f.page("/");
    let waits = waits(&page);
    at(waits, "Nothing.");
    let note = at(waits, "no task owns");
    at(
        &waits[note..],
        "href=\"https://github.com/hamishmorgan/fab/pulls\"",
    );
    at(
        &waits[note..],
        "href=\"https://github.com/owner/site/pulls\"",
    );
}
