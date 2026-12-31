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
