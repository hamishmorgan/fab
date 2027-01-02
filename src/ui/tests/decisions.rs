//! Tests of the page of all decisions, and of the page of each decision.

use super::*;

/// The row of the table in `page` that links to decision `id`.
fn row(page: &str, id: i64) -> String {
    let row = &page[at(page, &format!("href=\"/decisions/{id}\""))..];
    row[..at(row, "</tr>")].to_string()
}

#[test]
fn the_decisions_page_lists_the_decisions_newest_first_with_their_answers() {
    let mut f = fixture();
    let task = f.task("The task", "", None);
    let answered = f.ask(task, "An answered question?\nMore text.");
    let d = decision::answer(&mut f.store, "owner", answered, "Yes, do it.").unwrap();
    let open = f.ask(task, "An open question?");
    let page = f.page("/decisions");
    assert!(
        at(&page, "An open question?") < at(&page, "An answered question?"),
        "{page}"
    );
    let answered_row = row(&page, answered);
    at(&answered_row, &format!("href=\"/tasks/{task}\""));
    at(&answered_row, &d.created_at);
    at(&answered_row, "Yes, do it.");
    at(&answered_row, "owner");
    at(&answered_row, d.answered_at.as_deref().unwrap());
    // The list has the first line of the question, and the page of the decision has all of it.
    assert!(!answered_row.contains("More text."), "{answered_row}");
    let open_row = row(&page, open);
    at(&open_row, "<td>Open</td>");
    at(&open_row, &format!("href=\"/tasks/{task}\""));
}

#[test]
fn the_filter_keeps_only_the_decisions_of_a_state_and_the_links_keep_it() {
    let mut f = fixture();
    let task = f.task("The task", "", None);
    let answered = f.ask(task, "An answered question?");
    decision::answer(&mut f.store, "owner", answered, "Yes").unwrap();
    f.ask(task, "An open question?");
    let page = f.page("/decisions?state=open");
    at(&page, "An open question?");
    assert!(!page.contains("An answered question?"), "{page}");
    let page = f.page("/decisions?state=answered");
    at(&page, "An answered question?");
    assert!(!page.contains("An open question?"), "{page}");
    for page in [f.page("/decisions"), f.page("/decisions?state=all")] {
        at(&page, "An open question?");
        at(&page, "An answered question?");
        at(&page, "href=\"/decisions?state=open\"");
        at(&page, "href=\"/decisions?state=answered\"");
    }
}

#[test]
fn the_page_of_a_decision_has_its_full_text_its_task_and_its_run() {
    let mut f = fixture();
    let (task, run) = f.ended_run("", "", "");
    let id = f.ask(task, "A question?\nWith a second line.");
    decision::answer(&mut f.store, "owner", id, "The answer.").unwrap();
    let page = f.page(&format!("/decisions/{id}"));
    at(&page, "A question?\nWith a second line.");
    at(&page, "<li>Yes</li>");
    at(&page, "<li>No</li>");
    at(&page, "Recommendation: Yes");
    at(&page, "The answer.");
    at(&page, "owner");
    at(&page, "tester");
    at(&page, &format!("href=\"/tasks/{task}\""));
    at(&page, &format!("href=\"/runs/{run}\""));
    at(&page, &format!("href=\"/events?subject=decision/{id}\""));
}

#[test]
fn a_decision_before_any_run_has_no_run() {
    let mut f = fixture();
    let task = f.task("The task", "", None);
    let id = f.ask(task, "A question?");
    session::create(&mut f.store, "fab", task, "a-session").unwrap();
    session::start_run(&mut f.store, "fab", task, "start").unwrap();
    let page = f.page(&format!("/decisions/{id}"));
    assert!(!page.contains("href=\"/runs/"), "{page}");
    at(&page, "Open");
}

#[test]
fn a_decision_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/decisions/9", None).status, 404);
    assert_eq!(f.ui.get("/decisions/x", None).status, 404);
}

#[test]
fn each_page_that_shows_a_decision_links_to_it_and_to_the_decisions() {
    let mut f = fixture();
    let task = f.task("The task", "", None);
    let id = f.ask(task, "A question?");
    for url in ["/".to_string(), format!("/tasks/{task}")] {
        let page = f.page(&url);
        at(&page, &format!("href=\"/decisions/{id}\""));
        at(&page, "href=\"/decisions\"");
    }
    at(&f.page("/events"), &format!("href=\"/decisions/{id}\""));
}

#[test]
fn a_decision_that_a_drop_closed_shows_its_answer_and_who_closed_it() {
    let mut f = fixture();
    let task = f.task("The task", "", None);
    let closed = f.ask(task, "An open question?");
    task::drop(&mut f.store, "owner", task, "Main has the fix.").unwrap();
    let page = f.page("/decisions");
    let closed_row = row(&page, closed);
    at(&closed_row, "Closed: task 1 was dropped: Main has the fix.");
    at(&closed_row, "</div></td><td>owner</td>");
}
