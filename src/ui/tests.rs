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
fn the_overview_has_only_the_newest_events() {
    let mut f = fixture();
    for i in 0..=overview::EVENTS {
        f.task(&format!("Task {i}"), "", None);
    }
    let page = f.page("/");
    at(&page, &format!("<tr><td>{}</td>", overview::EVENTS + 1));
    assert!(!page.contains("<tr><td>1</td>"), "{page}");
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
fn the_events_page_has_the_events_newest_first_and_a_filter_by_subject() {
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
fn the_events_page_has_one_page_of_events_and_a_link_to_older_events() {
    let mut f = fixture();
    let one = f.task("One", "", None);
    f.task("Two", "", None);
    // Events 3 and later are about task 1.
    for _ in 0..events::PAGE {
        session::forget_pr(&mut f.store, "tester", one).unwrap();
    }
    let newest = i64::from(events::PAGE) + 2;
    let page = f.page("/events");
    at(&page, &format!("<tr><td>{newest}</td>"));
    assert!(!page.contains("<tr><td>2</td>"), "{page}");
    at(&page, "href=\"/events?before=3\"");
    // The link to older events keeps the subject.
    let page = f.page("/events?subject=task%2F1");
    at(&page, "href=\"/events?subject=task%2F1&amp;before=3\"");
    let page = f.page("/events?subject=task%2F1&before=3");
    at(&page, "<tr><td>1</td>");
    assert!(!page.contains("<tr><td>2</td>"), "{page}");
    assert!(!page.contains("before="), "{page}");
}

#[test]
fn a_query_is_decoded() {
    assert_eq!(
        param("a=1&subject=task%2F4+x%", "subject").unwrap(),
        "task/4 x%"
    );
    assert_eq!(decode("%+1%zz%41"), "% 1%zzA");
    assert_eq!(param("a=1", "subject"), None);
    assert_eq!(encode("task/1 & x"), "task%2F1%20%26%20x");
    assert_eq!(decode(&encode("ä+%")), "ä+%");
}

/// A transcript in the form of the agent: the start, a message, a tool call, its result, and the
/// result of the run.
const TRANSCRIPT: &str = r#"{"type":"system","subtype":"init","model":"a-model"}
{"type":"assistant","message":{"content":[{"type":"text","text":"I look at the files."},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls -la"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"README.md\nsrc"}]}}
not JSON
{"type":"result","result":"Done.","total_cost_usd":0.5,"num_turns":3,"duration_ms":9000}
"#;

impl Fixture {
    /// A task with a run that ended, with `prompt`, `transcript`, and `report`. Gives the id of
    /// the task and of the run.
    fn ended_run(&mut self, prompt: &str, transcript: &str, report: &str) -> (i64, i64) {
        let task = self.task("The task", "", None);
        session::create(&mut self.store, "fab", task, "a-session").unwrap();
        let run = session::start_run(&mut self.store, "fab", task, "start").unwrap();
        let dir = self.ui.layout.run(task, run.id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("prompt.md"), prompt).unwrap();
        std::fs::write(dir.join("transcript.jsonl"), transcript).unwrap();
        let usage = serde_json::json!({"cost_usd": 0.5, "turns": 3, "duration_ms": 9000});
        session::end_run(&mut self.store, "fab", &run, Some(0), &usage, report).unwrap();
        (task, run.id)
    }
}

#[test]
fn the_page_of_a_run_has_its_times_usage_report_prompt_and_transcript() {
    let mut f = fixture();
    let (task, run) = f.ended_run("Do the task.", TRANSCRIPT, "The report.");
    let page = f.page(&format!("/runs/{run}"));
    at(&page, &format!("href=\"/tasks/{task}\""));
    at(&page, "start");
    at(&page, "Ended");
    at(&page, "Exit status");
    at(&page, "$0.5");
    at(&page, "3 turns");
    at(&page, "9 s");
    at(&page, "The report.");
    at(&page, "Do the task.");
    // The transcript is in order, and readable.
    let text = at(&page, "I look at the files.");
    let call = at(&page, "Bash");
    let input = at(&page, "ls -la");
    let result = at(&page, "README.md\nsrc");
    assert!(text < call && call < input && input < result, "{page}");
    at(&page, "not JSON");
    at(&page, &format!("href=\"/runs/{run}/transcript.jsonl\""));
}

#[test]
fn the_raw_transcript_of_a_run_is_plain_text() {
    let mut f = fixture();
    let (_, run) = f.ended_run("", TRANSCRIPT, "");
    let response = f.ui.get(&format!("/runs/{run}/transcript.jsonl"));
    assert_eq!(response.status, 200);
    assert!(response.content_type.starts_with("text/plain"));
    assert_eq!(response.body, TRANSCRIPT);
}

#[test]
fn a_run_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/runs/9").status, 404);
    assert_eq!(f.ui.get("/runs/9/transcript.jsonl").status, 404);
}

/// The HTML pages, and the raw transcript, of a store where each text has `text`.
fn all_pages(text: &str) -> (Vec<String>, Response) {
    let mut f = fixture();
    let transcript = TRANSCRIPT.replace("I look at the files.", text);
    let transcript = transcript.replace("ls -la", text);
    let (task, run) = f.ended_run(text, &transcript, text);
    let child = f.task(text, text, Some(task));
    f.ask(child, text);
    let pages = [
        "/",
        &format!("/tasks/{task}"),
        &format!("/tasks/{child}"),
        &format!("/runs/{run}"),
        "/events",
    ]
    .iter()
    .map(|url| f.page(url))
    .collect();
    (pages, f.ui.get(&format!("/runs/{run}/transcript.jsonl")))
}

#[test]
fn the_pages_escape_all_text_as_html() {
    let (pages, raw) = all_pages("<script>alert(1)</script><img src=x>");
    for page in pages {
        assert!(!page.contains("<script>"), "{page}");
        assert!(!page.contains("<img"), "{page}");
    }
    // A browser does not read plain text as HTML.
    assert!(raw.content_type.starts_with("text/plain"));
}

#[test]
fn the_pages_show_no_token() {
    let (pages, raw) = all_pages("The token is TOKEN-VALUE.");
    for page in pages.iter().chain([&raw.body]) {
        assert!(!page.contains(TOKEN), "{page}");
        assert!(
            page.contains("The token is [the token of the agent]."),
            "{page}"
        );
    }
}
