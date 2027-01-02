//! Tests of the page of all tasks, and of the done tasks on the overview.

use super::*;
use crate::event;

impl Fixture {
    /// Records an event about pull request `pr` of `task`, as the tick does.
    pub(super) fn pr_event(&mut self, task: i64, kind: &str, pr: i64) {
        self.store
            .change(|tx| {
                let data = serde_json::json!({"pr": pr, "head": "abc"});
                event::record(tx, "fab", kind, &task::subject(task), &data)
            })
            .unwrap();
    }
}

#[test]
fn the_tasks_page_lists_a_done_task_with_its_times_parent_and_pull_request() {
    let mut f = fixture();
    let parent = f.task("Parent task", "", None);
    let id = f.task("Done task", "", Some(parent));
    session::create(&mut f.store, "fab", id, "a-session").unwrap();
    session::set(&mut f.store, "fab", id, session::Field::Pr, "12").unwrap();
    f.pr_event(id, "pr.opened", 12);
    f.pr_event(id, "pr.merged", 12);
    let done = task::done(&mut f.store, "fab", id).unwrap();
    let page = f.page("/tasks");
    let row = &page[at(&page, &format!("href=\"/tasks/{id}\""))..];
    let row = &row[..at(row, "</tr>")];
    at(row, "Done task");
    at(row, "done");
    at(row, &format!("href=\"/tasks/{parent}\""));
    at(row, &done.created_at);
    at(row, "href=\"https://github.com/hamishmorgan/fab/pull/12\"");
    at(row, "merged");
    // The time of the done event, after the time of the add.
    let done_at = &event::list(
        &f.store,
        &event::Filter {
            kind: Some("task.done".into()),
            ..Default::default()
        },
    )
    .unwrap()[0]
        .at;
    at(row, done_at);
    // The newest task comes first.
    assert!(at(&page, "Done task") < at(&page, "Parent task"), "{page}");
    // Each page links to the tasks.
    at(&f.page("/events"), "<a href=\"/tasks\">Tasks</a>");
}

#[test]
fn the_tasks_page_shows_the_state_of_a_pull_request_that_the_store_knows() {
    let mut f = fixture();
    let open = f.task("Open pull request", "", None);
    f.pr_event(open, "pr.opened", 3);
    let closed = f.task("Closed pull request", "", None);
    f.pr_event(closed, "pr.opened", 4);
    session::forget_pr(&mut f.store, "fab", closed).unwrap();
    let page = f.page("/tasks");
    let row = |id: i64| {
        let row = &page[at(&page, &format!("href=\"/tasks/{id}\""))..];
        row[..at(row, "</tr>")].to_string()
    };
    at(&row(open), "pull/3\">#3</a> (open)");
    at(&row(closed), "pull/4\">#4</a> (closed)");
}

#[test]
fn the_filter_keeps_only_the_tasks_of_a_state_and_the_links_keep_it() {
    let mut f = fixture();
    f.task("An open task", "", None);
    let done = f.task("A done task", "", None);
    task::done(&mut f.store, "tester", done).unwrap();
    let page = f.page("/tasks?state=done");
    at(&page, "A done task");
    assert!(!page.contains("An open task"), "{page}");
    let page = f.page("/tasks?state=open");
    at(&page, "An open task");
    assert!(!page.contains("A done task"), "{page}");
    let page = f.page("/tasks?state=all");
    at(&page, "An open task");
    at(&page, "A done task");
    at(&page, "href=\"/tasks?state=done\"");
    at(&page, "href=\"/tasks?state=open\"");
}

#[test]
fn the_tasks_page_has_one_page_of_tasks_and_a_link_to_older_tasks() {
    let mut f = fixture();
    for i in 1..=crate::ui::tasks::PAGE + 1 {
        let id = f.task(&format!("Task number {i}."), "", None);
        task::done(&mut f.store, "tester", id).unwrap();
    }
    f.task("An open task", "", None);
    let page = f.page("/tasks?state=done");
    at(
        &page,
        &format!("Task number {}.", crate::ui::tasks::PAGE + 1),
    );
    assert!(!page.contains("Task number 1."), "{page}");
    at(&page, "href=\"/tasks?state=done&amp;before=2\"");
    let page = f.page("/tasks?state=done&before=2");
    at(&page, "Task number 1.");
    assert!(!page.contains("Task number 2."), "{page}");
    assert!(!page.contains("before="), "{page}");
}

#[test]
fn the_overview_shows_the_newest_done_tasks() {
    let mut f = fixture();
    let first = f.task("The first done task", "", None);
    let ids: Vec<i64> = (0..overview::DONE)
        .map(|i| f.task(&format!("Done {i}."), "", None))
        .collect();
    f.task("A task that is still open", "", None);
    task::done(&mut f.store, "tester", first).unwrap();
    for id in ids.iter().rev() {
        task::done(&mut f.store, "tester", *id).unwrap();
    }
    let page = f.page("/");
    let done = &page[at(&page, "Done tasks")..at(&page, "Newest events")];
    // The task that was done most recently comes first.
    assert!(at(done, "Done 0.") < at(done, "Done 1."), "{page}");
    assert!(!done.contains("The first done task"), "{page}");
    assert!(!done.contains("still open"), "{page}");
    at(done, "href=\"/tasks?state=done\"");
}

#[test]
fn the_filter_keeps_only_the_dropped_tasks() {
    let mut f = fixture();
    let done = f.task("A done task", "", None);
    task::done(&mut f.store, "tester", done).unwrap();
    let dropped = f.task("A dropped task", "", None);
    task::drop(&mut f.store, "owner", dropped, "Not needed.").unwrap();
    let page = f.page("/tasks?state=dropped");
    at(&page, "A dropped task");
    assert!(!page.contains("A done task"), "{page}");
    at(&f.page("/tasks"), "href=\"/tasks?state=dropped\"");
}

#[test]
fn the_pages_of_the_tasks_show_the_role_and_the_actor_of_each_task() {
    let mut f = fixture();
    let built = f.task("A builder task", "", None);
    let objective = f.objective("Tested", "Each command has a test.");
    let (assessed, _) = f.assess(objective, true, "It holds.", &[]);
    let page = f.page(&format!("/tasks/{built}"));
    at(&page, "Role: builder. ");
    at(&page, "Added by tester at ");
    let page = f.page(&format!("/tasks/{assessed}"));
    at(&page, "Role: assessor. ");
    at(&page, "Added by routine/");
    let page = f.page("/tasks");
    at(&page, "<th>Role</th><th>Added by</th>");
    let row = |id: i64| {
        let row = &page[at(&page, &format!("href=\"/tasks/{id}\""))..];
        row[..at(row, "</tr>")].to_string()
    };
    at(&row(built), "<td>builder</td><td>tester</td>");
    at(&row(assessed), "<td>assessor</td><td>routine/");
}
