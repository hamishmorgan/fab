//! Tests of the pages of the UI, on a store in a temporary directory.

use super::*;
use crate::{decision, session, task};

const TOKEN: &str = "TOKEN-VALUE";

/// A fab home with a store, and the UI that reads it.
struct Fixture {
    _home: tempfile::TempDir,
    store: Store,
    ui: Ui,
}

fn fixture() -> Fixture {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("store.db");
    let store = Store::open(&path).unwrap();
    let ui = Ui {
        store: path,
        layout: Layout {
            home: home.path().to_path_buf(),
        },
        token: TOKEN.into(),
        repo: "an-owner/a-repo".into(),
    };
    Fixture {
        _home: home,
        store,
        ui,
    }
}

impl Fixture {
    /// The body of a page that the UI answers with 200.
    fn page(&self, url: &str) -> String {
        let response = self.ui.get(url);
        assert_eq!(response.status, 200, "{url}: {}", response.body);
        response.body
    }

    fn task(&mut self, title: &str, body: &str, parent: Option<i64>) -> i64 {
        task::add(&mut self.store, "tester", title, body, parent)
            .unwrap()
            .id
    }

    fn ask(&mut self, task: i64, question: &str) -> i64 {
        let question = decision::Question {
            question: question.into(),
            options: vec!["Yes".into(), "No".into()],
            recommendation: Some("Yes".into()),
        };
        decision::ask(&mut self.store, "tester", task, &question)
            .unwrap()
            .id
    }
}

/// The position of `needle` in `page`, which must contain it.
fn at(page: &str, needle: &str) -> usize {
    page.find(needle)
        .unwrap_or_else(|| panic!("the page has no {needle:?}: {page}"))
}

#[test]
fn a_path_with_no_page_is_not_found() {
    let fixture = fixture();
    assert_eq!(fixture.ui.get("/nothing").status, 404);
}

#[test]
fn the_overview_has_the_open_decisions_the_runs_the_task_tree_and_the_events() {
    let mut f = fixture();
    let parent = f.task("Parent task", "", None);
    let child = f.task("Child task", "", Some(parent));
    let done = f.task("Done task", "", None);
    task::done(&mut f.store, "tester", done).unwrap();
    let answered = f.ask(parent, "An answered question?");
    decision::answer(&mut f.store, "tester", answered, "Yes").unwrap();
    f.ask(child, "An open question?");
    session::create(&mut f.store, "fab", child, "a-session").unwrap();
    let run = session::start_run(&mut f.store, "fab", child, "start").unwrap();
    let page = f.page("/");
    // The open decisions come first, because they block work.
    let decisions = at(&page, "An open question?");
    let newest = at(&page, "Newest events");
    assert!(!page[..newest].contains("An answered question?"), "{page}");
    let runs = at(&page, &format!("href=\"/runs/{}\"", run.id));
    let tasks = at(&page, "Parent task");
    assert!(decisions < runs && runs < tasks, "{page}");
    // The subtask is in a list inside the item of its parent.
    let tree = &page[tasks..];
    assert!(
        tree.find("<ul>").unwrap() < tree.find("Child task").unwrap(),
        "{page}"
    );
    assert!(!page[runs..newest].contains("Done task"), "{page}");
    at(&page, &format!("href=\"/tasks/{child}\""));
    // The newest event comes first.
    let events = at(&page, "run.started");
    assert!(events < page.rfind("task.added").unwrap(), "{page}");
}

#[test]
fn the_page_of_a_task_has_its_body_family_decisions_session_pull_request_and_runs() {
    let mut f = fixture();
    let parent = f.task("Parent task", "", None);
    let id = f.task("The task", "The body\nof the task.", Some(parent));
    let child = f.task("Child task", "", Some(id));
    let d = f.ask(id, "A question?");
    decision::answer(&mut f.store, "tester", d, "The answer.").unwrap();
    session::create(&mut f.store, "fab", id, "a-session").unwrap();
    session::set(&mut f.store, "fab", id, session::Field::Pr, "12").unwrap();
    let run = session::start_run(&mut f.store, "fab", id, "fix-checks").unwrap();
    let page = f.page(&format!("/tasks/{id}"));
    at(&page, "The body\nof the task.");
    at(&page, &format!("href=\"/tasks/{parent}\""));
    at(&page, &format!("href=\"/tasks/{child}\""));
    at(&page, "A question?");
    at(&page, "The answer.");
    at(&page, "a-session");
    at(&page, "href=\"https://github.com/an-owner/a-repo/pull/12\"");
    at(&page, &format!("href=\"/runs/{}\"", run.id));
    at(&page, "fix-checks");
    at(&page, &format!("href=\"/events?subject=task/{id}\""));
}

#[test]
fn a_task_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/tasks/9").status, 404);
    assert_eq!(f.ui.get("/tasks/x").status, 404);
}

#[test]
fn the_events_page_has_all_events_newest_first_and_a_filter_by_subject() {
    let mut f = fixture();
    let one = f.task("One", "", None);
    let two = f.task("Two", "", None);
    task::done(&mut f.store, "tester", one).unwrap();
    let page = f.page("/events");
    let done = at(&page, "task.done");
    let added = at(&page, "task.added");
    assert!(done < added, "{page}");
    at(&page, "<form method=\"get\" action=\"/events\">");
    // A form gives the subject in percent-encoding.
    let page = f.page(&format!("/events?subject=task%2F{two}"));
    at(&page, &format!("value=\"task/{two}\""));
    assert!(!page.contains("task.done"), "{page}");
    at(&page, "task.added");
}

#[test]
fn a_query_is_decoded() {
    assert_eq!(
        param("a=1&subject=task%2F4+x%", "subject").unwrap(),
        "task/4 x%"
    );
    assert_eq!(decode("%+1%zz%41"), "% 1%zzA");
    assert_eq!(param("a=1", "subject"), None);
}
