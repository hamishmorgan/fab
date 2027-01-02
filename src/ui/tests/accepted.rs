//! Tests of the acceptance of the owner, on the page of the task and on the page of the merged
//! changes.

use super::*;
use crate::acceptance::{self, Acceptance};

impl Fixture {
    /// A task whose pull request `pr` the owner merged with 2 blocking findings.
    fn accepted(&mut self, title: &str, pr: i64) -> i64 {
        let id = self.task(title, "", None);
        session::create(&mut self.store, "fab", id, "a-session").unwrap();
        let pr_text = pr.to_string();
        session::set(&mut self.store, "fab", id, session::Field::Pr, &pr_text).unwrap();
        self.pr_event(id, "pr.ended", pr);
        let acceptance = Acceptance {
            pr,
            head: "abc".into(),
            blocking: Some(2),
        };
        acceptance::record(&mut self.store, "fab", id, &acceptance).unwrap();
        id
    }
}

const ACCEPTED: &str = "the owner merged commit abc on GitHub with 2 blocking findings";

#[test]
fn the_page_of_a_task_shows_the_acceptance_of_the_owner() {
    let mut f = fixture();
    let id = f.accepted("Accepted change", 12);
    at(&f.page(&format!("/tasks/{id}")), ACCEPTED);
    let other = f.task("Other change", "", None);
    session::create(&mut f.store, "fab", other, "b-session").unwrap();
    assert!(
        !f.page(&format!("/tasks/{other}"))
            .contains("blocking findings")
    );
}

#[test]
fn the_merged_page_shows_the_acceptance_of_the_owner() {
    let mut f = fixture();
    let id = f.accepted("Accepted change", 12);
    let page = f.page("/merged");
    let row = &page[at(&page, &format!("href=\"/tasks/{id}\""))..];
    let row = &row[..at(row, "</tr>")];
    at(row, "Yes:");
    at(row, ACCEPTED);
}
