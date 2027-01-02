//! Tests of the page of the merged changes: the usage of each, and whether it needed the owner.

use super::*;
use serde_json::json;

impl Fixture {
    /// A run of `task` that ended with `usage`.
    fn run_with(&mut self, task: i64, usage: serde_json::Value) {
        if session::get(&self.store, task).unwrap().is_none() {
            session::create(&mut self.store, "fab", task, "a-session").unwrap();
        }
        let run = session::start_run(&mut self.store, "fab", task, "start").unwrap();
        session::end_run(&mut self.store, "fab", &run, Some(0), &usage, "").unwrap();
    }
}

/// The row of the table in `page` that links to task `id`.
fn row(page: &str, id: i64) -> String {
    let row = &page[at(page, &format!("href=\"/tasks/{id}\""))..];
    row[..at(row, "</tr>")].to_string()
}

#[test]
fn the_merged_page_lists_the_merged_changes_newest_first_with_their_usage() {
    let mut f = fixture();
    let old = f.task("Old change", "", None);
    f.run_with(
        old,
        json!({"cost_usd": 0.5, "turns": 3, "duration_ms": 9000}),
    );
    f.run_with(
        old,
        json!({"cost_usd": 0.25, "turns": 2, "duration_ms": 1000}),
    );
    f.pr_event(old, "pr.merged", 12);
    f.pr_event(old, "pr.ended", 12);
    let open = f.task("Open change", "", None);
    f.pr_event(open, "pr.opened", 13);
    // A change that merged outside the tick has only the event pr.ended.
    let new = f.task("New change", "", None);
    f.pr_event(new, "pr.ended", 14);
    let page = f.page("/merged");
    assert!(!page.contains("Open change"), "{page}");
    assert!(at(&page, "New change") < at(&page, "Old change"), "{page}");
    // One row for each change, with the total usage of the runs of its task.
    assert_eq!(page.matches("Old change").count(), 1, "{page}");
    let old_row = row(&page, old);
    at(
        &old_row,
        "href=\"https://github.com/hamishmorgan/fab/pull/12\"",
    );
    at(&old_row, "$0.75, 5 turns, 10 s, 2 runs");
    let new_row = row(&page, new);
    at(
        &new_row,
        "href=\"https://github.com/hamishmorgan/fab/pull/14\"",
    );
    at(&new_row, "$0.00, 0 turns, 0 s, 0 runs");
    // The menu of each page links to the merged changes.
    at(&f.page("/"), "href=\"/merged\"");
}

#[test]
fn the_merged_page_says_whether_each_change_needed_the_owner() {
    let mut f = fixture();
    let alone = f.task("Change alone", "", None);
    f.pr_event(alone, "pr.merged", 1);
    let asked = f.task("Change with a decision", "", None);
    let d = f.ask(asked, "A question?");
    f.pr_event(asked, "pr.merged", 2);
    let approved = f.task("Change with an approval", "", None);
    f.pr_event(approved, "pr.review_requested", 3);
    f.pr_event(approved, "pr.merged", 3);
    let accepted = f.task("Change with an acceptance", "", None);
    f.pr_event(accepted, "pr.accepted", 4);
    f.pr_event(accepted, "pr.merged", 4);
    let page = f.page("/merged");
    at(&row(&page, alone), "<td>No</td>");
    let asked_row = row(&page, asked);
    at(&asked_row, "Yes");
    at(&asked_row, &format!("href=\"/decisions/{d}\""));
    let approved_row = row(&page, approved);
    at(&approved_row, "Yes");
    at(&approved_row, "an approval of the owner");
    let accepted_row = row(&page, accepted);
    at(&accepted_row, "Yes");
    at(&accepted_row, "an acceptance of the owner");
}

#[test]
fn the_merged_page_says_when_there_are_no_merged_changes() {
    let f = fixture();
    at(&f.page("/merged"), "None.");
}
