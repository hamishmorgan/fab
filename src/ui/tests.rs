//! Tests of the pages of the UI, on a store in a temporary directory.

use super::*;
use crate::{decision, routine, session, task};

const TOKEN: &str = "TOKEN-VALUE";
const SECRET: &str = "SECRET-VALUE";
const KEY: &str = "the-owner-knows-it";
/// The header `Authorization` of the owner, with the key [`KEY`].
fn auth() -> String {
    login::basic(KEY)
}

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
        secret: SECRET.into(),
        key: KEY.into(),
    };
    Fixture {
        _home: home,
        store,
        ui,
    }
}

impl Fixture {
    /// The body of a page that the UI answers with 200 to a request with no credential.
    fn page(&self, url: &str) -> String {
        self.page_as(url, None)
    }

    /// The body of a page that the UI answers with 200 to the owner.
    fn owner_page(&self, url: &str) -> String {
        self.page_as(url, Some(auth().as_str()))
    }

    fn page_as(&self, url: &str, auth: Option<&str>) -> String {
        let response = self.ui.get(url, auth);
        assert_eq!(response.status, 200, "{url}: {}", response.body);
        response.body
    }

    fn task(&mut self, title: &str, body: &str, parent: Option<i64>) -> i64 {
        task::add(&mut self.store, "tester", title, body, parent, &[])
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

/// A form body with the secret and the fields `fields`, which must need no encoding.
fn form(fields: &str) -> String {
    format!("secret={SECRET}&{fields}")
}

/// The position of `needle` in `page`, which must contain it.
fn at(page: &str, needle: &str) -> usize {
    page.find(needle)
        .unwrap_or_else(|| panic!("the page has no {needle:?}: {page}"))
}

#[test]
fn a_path_with_no_page_is_not_found() {
    let fixture = fixture();
    assert_eq!(fixture.ui.get("/nothing", None).status, 404);
}

#[test]
fn the_overview_has_the_open_decisions_the_runs_the_task_tree_and_the_events() {
    let mut f = fixture();
    let parent = f.task("Parent task", "", None);
    let child = f.task("Child task", "", Some(parent));
    let done = f.task("Done task", "", None);
    task::done(&mut f.store, "tester", done).unwrap();
    let answered = f.ask(parent, "An answered question?");
    decision::answer(&mut f.store, "owner", answered, "Yes").unwrap();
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
    let done = at(&page, "<h2>Done tasks");
    assert!(!page[runs..done].contains("Done task"), "{page}");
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
fn a_pull_request_links_to_the_repository_of_the_project_of_its_task() {
    let mut f = fixture();
    let fab = f.task("Fab work", "", None);
    crate::project::add(&mut f.store, "tester", "site", "owner/site").unwrap();
    let site = task::add_to(
        &mut f.store,
        "tester",
        Some("site"),
        "Site work",
        "",
        None,
        &[],
        None,
    )
    .unwrap()
    .id;
    for (task, pr) in [(fab, "12"), (site, "34")] {
        session::create(&mut f.store, "fab", task, "a-session").unwrap();
        session::set(&mut f.store, "fab", task, session::Field::Pr, pr).unwrap();
    }
    let site_link = "href=\"https://github.com/owner/site/pull/34\"";
    let fab_link = "href=\"https://github.com/hamishmorgan/fab/pull/12\"";
    at(&f.page(&format!("/tasks/{site}")), site_link);
    at(&f.page(&format!("/tasks/{fab}")), fab_link);
    let list = f.page("/tasks");
    at(&list, site_link);
    at(&list, fab_link);
    f.pr_event(site, "pr.merged", 34);
    at(&f.page("/merged"), site_link);
}

#[test]
fn the_page_of_a_task_has_its_body_family_decisions_session_pull_request_and_runs() {
    let mut f = fixture();
    let parent = f.task("Parent task", "", None);
    let id = f.task("The task", "The body\nof the task.", Some(parent));
    let child = f.task("Child task", "", Some(id));
    let d = f.ask(id, "A question?");
    decision::answer(&mut f.store, "owner", d, "The answer.").unwrap();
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
    at(
        &page,
        "href=\"https://github.com/hamishmorgan/fab/pull/12\"",
    );
    at(&page, &format!("href=\"/runs/{}\"", run.id));
    at(&page, "fix-checks");
    at(&page, &format!("href=\"/events?subject=task/{id}\""));
}

#[test]
fn a_dropped_task_shows_its_state_and_is_not_an_open_task() {
    let mut f = fixture();
    let parent = f.task("Parent task", "", None);
    let child = f.task("Dropped task", "", Some(parent));
    task::drop(&mut f.store, "owner", child, "Not needed.").unwrap();
    at(&f.page(&format!("/tasks/{child}")), "State: dropped.");
    at(&f.page(&format!("/tasks/{parent}")), "(dropped)");
    let page = f.page("/");
    assert!(
        !page[..at(&page, "Newest events")].contains("Dropped task"),
        "{page}"
    );
}

#[test]
fn a_task_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/tasks/9", None).status, 404);
    assert_eq!(f.ui.get("/tasks/x", None).status, 404);
}

impl Fixture {
    fn routine(&mut self, title: &str, body: &str, trigger: routine::Trigger) -> i64 {
        routine::add(&mut self.store, "tester", title, body, &trigger)
            .unwrap()
            .id
    }

    /// Fires the routines that are due, and gives the tasks that they added.
    fn fire(&mut self) -> Vec<i64> {
        routine::fire(&mut self.store, 1_000_000).unwrap()
    }
}

#[test]
fn the_routines_page_lists_the_routines_with_their_triggers_and_states() {
    let mut f = fixture();
    let daily = f.routine("Daily routine", "", routine::Trigger::Every(86400));
    let merged = f.routine(
        "Merged routine",
        "",
        routine::Trigger::Event("pr.merged".into()),
    );
    routine::stop(&mut f.store, "tester", merged).unwrap();
    let page = f.page("/routines");
    let first = at(&page, &format!("href=\"/routines/{daily}\""));
    let second = at(&page, &format!("href=\"/routines/{merged}\""));
    assert!(first < second, "{page}");
    at(&page, "Daily routine");
    at(&page, "Every 1d");
    at(&page, "On each event pr.merged");
    at(&page, "stopped");
    // The menu of each page links to the routines.
    at(&f.page("/"), "href=\"/routines\"");
}

#[test]
fn the_routines_page_says_when_there_are_no_routines() {
    let f = fixture();
    at(&f.page("/routines"), "None.");
}

#[test]
fn the_page_of_a_routine_has_its_body_trigger_tasks_and_events() {
    let mut f = fixture();
    let id = f.routine(
        "The routine",
        "The body\nof the routine.",
        routine::Trigger::Every(90),
    );
    let other = f.routine("Other routine", "", routine::Trigger::Every(60));
    routine::stop(&mut f.store, "tester", other).unwrap();
    let task = f.fire()[0];
    let page = f.page(&format!("/routines/{id}"));
    at(&page, "The routine");
    at(&page, "The body\nof the routine.");
    at(&page, "Every 90s");
    at(&page, "active");
    at(&page, &format!("href=\"/tasks/{task}\""));
    at(&page, "routine.fired");
    at(&page, "routine.added");
    // Only the events of this routine.
    assert!(!page.contains("routine.stopped"), "{page}");
    at(&page, &format!("href=\"/events?subject=routine%2F{id}\""));
}

#[test]
fn a_routine_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/routines/9", None).status, 404);
    assert_eq!(f.ui.get("/routines/x", None).status, 404);
}

#[test]
fn the_page_of_a_task_from_a_routine_links_to_the_routine() {
    let mut f = fixture();
    let id = f.routine("The routine", "", routine::Trigger::Every(60));
    let task = f.fire()[0];
    let page = f.page(&format!("/tasks/{task}"));
    at(&page, &format!("href=\"/routines/{id}\""));
    let other = f.task("Other task", "", None);
    let page = f.page(&format!("/tasks/{other}"));
    assert!(!page.contains("href=\"/routines/"), "{page}");
}

#[test]
fn an_event_about_a_routine_links_to_the_routine() {
    let mut f = fixture();
    let id = f.routine("The routine", "", routine::Trigger::Every(60));
    at(
        &f.page("/events"),
        &format!("href=\"/routines/{id}\">routine/{id}<"),
    );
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
        session::end_run(&mut self.store, "fab", &run, Some(0), &usage, &[], report).unwrap();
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
    let response = f.ui.get(&format!("/runs/{run}/transcript.jsonl"), None);
    assert_eq!(response.status, 200);
    assert!(response.content_type.starts_with("text/plain"));
    assert_eq!(response.body, TRANSCRIPT);
}

#[test]
fn a_run_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/runs/9", None).status, 404);
    assert_eq!(f.ui.get("/runs/9/transcript.jsonl", None).status, 404);
}

/// The HTML pages, and the raw transcript, of a store where each text has `text`.
fn all_pages(text: &str) -> (Vec<String>, Response) {
    let mut f = fixture();
    let transcript = TRANSCRIPT.replace("I look at the files.", text);
    let transcript = transcript.replace("ls -la", text);
    let (task, run) = f.ended_run(text, &transcript, text);
    let child = f.task(text, text, Some(task));
    f.ask(child, text);
    let routine = f.routine(text, text, routine::Trigger::Event(text.into()));
    let objective = f.objective(text, text);
    f.assess(objective, false, text, &[text]);
    f.pr_event(child, "pr.merged", 1);
    let pages = [
        "/",
        &format!("/objectives/{objective}"),
        "/routines",
        &format!("/routines/{routine}"),
        &format!("/tasks/{task}"),
        &format!("/tasks/{child}"),
        &format!("/runs/{run}"),
        "/events",
        "/tasks",
        "/decisions",
        "/decisions/1",
        "/merged",
        "/projects/fab",
    ]
    .iter()
    // The owner sees the most: the pages and their forms.
    .map(|url| f.owner_page(url))
    .collect();
    (
        pages,
        f.ui.get(&format!("/runs/{run}/transcript.jsonl"), None),
    )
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

#[test]
fn a_task_that_waits_shows_as_waiting_with_links_to_what_it_waits_for() {
    let mut f = fixture();
    let first = f.task("First task", "", None);
    let done = f.task("Done task", "", None);
    task::done(&mut f.store, "tester", done).unwrap();
    let id = task::add(
        &mut f.store,
        "tester",
        "Waiting task",
        "",
        None,
        &[first, done],
    )
    .unwrap()
    .id;
    let page = f.page("/");
    let waiting = &page[at(&page, "Waiting task")..];
    at(waiting, "waits for");
    at(waiting, &format!("href=\"/tasks/{first}\""));
    let page = f.page(&format!("/tasks/{id}"));
    at(&page, "waits for");
    let waits = &page[at(&page, "<h2>Waits for</h2>")..];
    at(waits, &format!("href=\"/tasks/{first}\""));
    at(waits, &format!("href=\"/tasks/{done}\""));
    let page = f.page(&format!("/tasks/{first}"));
    at(&page, &format!("href=\"/tasks/{id}\""));
}

mod accepted;
mod decisions;
mod forms;
mod limits;
mod merged;
mod objectives;
mod priority;
mod projects;
mod pull_requests;
mod status;
mod summary;
mod tasks;
