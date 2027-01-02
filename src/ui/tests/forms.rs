//! Tests of the forms of the UI: each form takes an action of the command `fab` as the owner. Only
//! the owner sees the forms, and each post needs the credential of the owner and the secret of the
//! forms.

use super::*;
use crate::{event, objective, project};

/// A form body with the secret and the fields `fields`, which must need no encoding.
fn form(fields: &str) -> String {
    format!("secret={SECRET}&{fields}")
}

/// The value of the header `name` of `response`.
fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response
        .headers
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.as_str())
}

impl Fixture {
    /// The place that a post of `form` to `url` by the owner sends the browser to, after a 303.
    fn post(&self, url: &str, form: &str) -> String {
        let response = self.ui.post(url, Some(auth().as_str()), form);
        assert_eq!(response.status, 303, "{url}: {}", response.body);
        header(&response, "Location")
            .expect("a 303 has a location")
            .to_string()
    }

    /// The newest event about `subject`.
    fn newest(&self, subject: &str) -> event::Event {
        let filter = event::Filter {
            subject: Some(subject.into()),
            ..Default::default()
        };
        event::list(&self.store, &filter).unwrap().pop().unwrap()
    }
}

#[test]
fn the_page_of_an_open_decision_has_a_form_that_answers_it_as_the_owner() {
    let mut f = fixture();
    let task = f.task("The task", "", None);
    let id = f.ask(task, "A question?");
    let page = f.owner_page(&format!("/decisions/{id}"));
    at(&page, &format!("action=\"/decisions/{id}/answer\""));
    at(&page, &format!("name=\"secret\" value=\"{SECRET}\""));
    let location = f.post(
        &format!("/decisions/{id}/answer"),
        &form("answer=Yes%2C+do+it.%0D%0AThen+stop."),
    );
    assert_eq!(location, format!("/decisions/{id}"));
    let d = decision::get(&f.store, id).unwrap().unwrap();
    assert_eq!(d.answer.as_deref(), Some("Yes, do it.\nThen stop."));
    assert_eq!(f.newest(&format!("decision/{id}")).actor, "owner");
    // An answered decision has no form.
    let page = f.owner_page(&format!("/decisions/{id}"));
    assert!(!page.contains("<form"), "{page}");
}

#[test]
fn the_tasks_page_has_a_form_that_adds_a_task_as_the_owner() {
    let mut f = fixture();
    let parent = f.task("The parent", "", None);
    let other = f.task("The other", "", None);
    let page = f.owner_page("/tasks");
    at(&page, "action=\"/tasks\"");
    at(&page, &format!("name=\"secret\" value=\"{SECRET}\""));
    let location = f.post(
        "/tasks",
        &form(&format!(
            "title=A+new+task&body=One%0D%0ATwo&parent={parent}&project=&after={other}%2C+{parent}"
        )),
    );
    let id = other + 1;
    assert_eq!(location, format!("/tasks/{id}"));
    let t = task::show(&f.store, id).unwrap().task;
    assert_eq!(t.title, "A new task");
    assert_eq!(t.body, "One\nTwo");
    assert_eq!(t.parent, Some(parent));
    assert_eq!(t.project, "fab");
    assert_eq!(t.after, vec![parent, other]);
    assert_eq!(f.newest(&format!("task/{id}")).actor, "owner");
    // Empty fields are no parent and no waits.
    f.post("/tasks", &form("title=Alone&body=&parent=&project=&after="));
    let t = task::show(&f.store, id + 1).unwrap().task;
    assert_eq!((t.parent, t.after), (None, vec![]));
}

#[test]
fn the_page_of_an_open_task_has_forms_that_edit_finish_and_drop_it_as_the_owner() {
    let mut f = fixture();
    let id = f.task("Old title", "Old body", None);
    let page = f.owner_page(&format!("/tasks/{id}"));
    for action in ["edit", "done", "drop"] {
        at(&page, &format!("action=\"/tasks/{id}/{action}\""));
    }
    // The form of the edit has the text of the task.
    at(&page, "value=\"Old title\"");
    at(&page, ">\nOld body</textarea>");

    // Only the changed text goes in the edit.
    let location = f.post(
        &format!("/tasks/{id}/edit"),
        &form("title=New+title&body=Old+body"),
    );
    assert_eq!(location, format!("/tasks/{id}"));
    let edit = f.newest(&format!("task/{id}"));
    assert_eq!(
        (edit.kind.as_str(), edit.actor.as_str()),
        ("task.edited", "owner")
    );
    assert_eq!(edit.data["title"]["new"], "New title");
    assert!(edit.data.get("body").is_none(), "{}", edit.data);

    f.post(&format!("/tasks/{id}/done"), &form(""));
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "done");
    assert_eq!(f.newest(&format!("task/{id}")).actor, "owner");
    // A task that is not open has no forms.
    let page = f.owner_page(&format!("/tasks/{id}"));
    assert!(!page.contains("<form"), "{page}");

    let other = f.task("Other", "", None);
    f.post(
        &format!("/tasks/{other}/drop"),
        &form("reason=Task+1+does+its+work."),
    );
    let drop = f.newest(&format!("task/{other}"));
    assert_eq!(
        (drop.kind.as_str(), drop.actor.as_str()),
        ("task.dropped", "owner")
    );
    assert_eq!(drop.data["reason"], "Task 1 does its work.");
}

#[test]
fn the_edit_form_keeps_a_body_that_starts_with_a_new_line() {
    let mut f = fixture();
    let id = f.task("Title", "\nBody", None);
    // A browser drops the first new line after the start tag of a textarea, so the page has one
    // more.
    at(
        &f.owner_page(&format!("/tasks/{id}")),
        ">\n\nBody</textarea>",
    );
    f.post(
        &format!("/tasks/{id}/edit"),
        &form("title=New&body=%0D%0ABody"),
    );
    let edit = f.newest(&format!("task/{id}"));
    assert!(edit.data.get("body").is_none(), "{}", edit.data);
}

#[test]
fn a_post_that_the_library_refuses_shows_the_error_and_changes_nothing() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    let response = f.ui.post(
        &format!("/tasks/{id}/drop"),
        Some(auth().as_str()),
        &form("reason=+"),
    );
    assert_eq!(response.status, 400, "{}", response.body);
    at(&response.body, "a drop needs a reason");
    let response =
        f.ui.post("/tasks", Some(auth().as_str()), &form("title=T&parent=x"));
    assert_eq!(response.status, 400, "{}", response.body);
    let response = f.ui.post("/tasks/9/done", Some(auth().as_str()), &form(""));
    assert_eq!(response.status, 400, "{}", response.body);
    assert_eq!(task::list(&f.store, task::States::All).unwrap().len(), 1);
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn a_post_without_the_secret_changes_nothing() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    for body in ["", "secret=", "secret=WRONG", "secret=SECRET-VALUEX"] {
        let response =
            f.ui.post(&format!("/tasks/{id}/done"), Some(auth().as_str()), body);
        assert_eq!(response.status, 403, "{body}: {}", response.body);
    }
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn a_client_without_the_key_of_the_owner_gets_no_forms_and_changes_nothing() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    let decision = f.ask(id, "A question?");
    let routine = f.routine("Check", "", routine::Trigger::Every(3600));
    let objective = objective::add(&mut f.store, "tester", "Green", "It is green.", 86400)
        .unwrap()
        .id;
    // A process on the host, such as an agent in its sandbox, reads the pages, but not the secret.
    for url in [
        "/".to_string(),
        "/tasks".to_string(),
        format!("/tasks/{id}"),
        format!("/decisions/{decision}"),
        "/routines".to_string(),
        format!("/routines/{routine}"),
        format!("/objectives/{objective}"),
    ] {
        let page = f.page(&url);
        assert!(!page.contains("<form"), "{page}");
        assert!(!page.contains(SECRET), "{page}");
        at(&page, "href=\"/login\"");
    }
    let wrong = login::basic("wrong");
    let bearer = format!("Bearer {KEY}");
    for auth in [None, Some(wrong.as_str()), Some(bearer.as_str())] {
        let response = f.ui.post(&format!("/tasks/{id}/done"), auth, &form(""));
        assert_eq!(response.status, 401, "{auth:?}: {}", response.body);
    }
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn the_login_asks_the_browser_for_the_key_of_the_owner() {
    let f = fixture();
    let response = f.ui.get("/login", None);
    assert_eq!(response.status, 401, "{}", response.body);
    at(
        header(&response, "WWW-Authenticate").unwrap(),
        "Basic realm=",
    );
    at(&response.body, "ui-key");
    let response = f.ui.get("/login", Some(auth().as_str()));
    assert_eq!(response.status, 303, "{}", response.body);
    assert_eq!(header(&response, "Location"), Some("/"));
}

#[test]
fn a_read_only_ui_has_no_key_and_refuses_each_post() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    f.ui.key = String::new();
    let page = f.page_as(&format!("/tasks/{id}"), Some(login::basic("").as_str()));
    assert!(!page.contains("<form"), "{page}");
    at(&page, "read-only");
    let response = f.ui.post(
        &format!("/tasks/{id}/done"),
        Some(login::basic("").as_str()),
        &form(""),
    );
    assert_eq!(response.status, 401, "{}", response.body);
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn a_post_to_a_path_with_no_action_is_not_found_and_a_get_of_an_action_changes_nothing() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    assert_eq!(f.ui.post("/", Some(auth().as_str()), &form("")).status, 404);
    assert_eq!(
        f.ui.post("/tasks/x/done", Some(auth().as_str()), &form(""))
            .status,
        404
    );
    assert_eq!(
        f.ui.get(&format!("/tasks/{id}/done"), Some(auth().as_str()))
            .status,
        404
    );
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn the_page_of_an_open_task_has_forms_that_make_it_wait_and_end_its_waits_as_the_owner() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    let (one, two) = (f.task("One", "", None), f.task("Two", "", None));
    let page = f.owner_page(&format!("/tasks/{id}"));
    for action in ["wait", "unwait"] {
        at(&page, &format!("action=\"/tasks/{id}/{action}\""));
    }
    let location = f.post(
        &format!("/tasks/{id}/wait"),
        &form(&format!("after={one}%2C+{two}")),
    );
    assert_eq!(location, format!("/tasks/{id}"));
    assert_eq!(task::show(&f.store, id).unwrap().task.after, vec![one, two]);
    let wait = f.newest(&format!("task/{id}"));
    assert_eq!(
        (wait.kind.as_str(), wait.actor.as_str()),
        ("task.waited", "owner")
    );

    f.post(
        &format!("/tasks/{id}/unwait"),
        &form(&format!("after={one}")),
    );
    assert_eq!(task::show(&f.store, id).unwrap().task.after, vec![two]);
    let unwait = f.newest(&format!("task/{id}"));
    assert_eq!(
        (unwait.kind.as_str(), unwait.actor.as_str()),
        ("task.unwaited", "owner")
    );
    // A wait needs a task to wait for.
    let response = f.ui.post(
        &format!("/tasks/{id}/wait"),
        Some(auth().as_str()),
        &form("after="),
    );
    assert_eq!(response.status, 400, "{}", response.body);
}

#[test]
fn the_routines_page_has_a_form_that_adds_a_routine_as_the_owner() {
    let f = fixture();
    let page = f.owner_page("/routines");
    at(&page, "action=\"/routines\"");
    at(&page, &format!("name=\"secret\" value=\"{SECRET}\""));
    let location = f.post(
        "/routines",
        &form("title=Check&body=One%0D%0ATwo&every=6h&event="),
    );
    let routines = routine::list(&f.store).unwrap();
    let r = &routines[0];
    assert_eq!(location, format!("/routines/{}", r.id));
    assert_eq!((r.title.as_str(), r.body.as_str()), ("Check", "One\nTwo"));
    assert_eq!((r.every, r.event.as_deref()), (Some(6 * 3600), None));
    assert_eq!(f.newest(&format!("routine/{}", r.id)).actor, "owner");

    f.post(
        "/routines",
        &form("title=On+merge&body=&every=&event=pr.merged"),
    );
    let r = &routine::list(&f.store).unwrap()[1];
    assert_eq!((r.every, r.event.as_deref()), (None, Some("pr.merged")));

    // A routine has one trigger.
    for trigger in [
        "every=&event=",
        "every=1d&event=pr.merged",
        "every=often&event=",
    ] {
        let response = f.ui.post(
            "/routines",
            Some(auth().as_str()),
            &form(&format!("title=T&body=&{trigger}")),
        );
        assert_eq!(response.status, 400, "{trigger}: {}", response.body);
    }
    assert_eq!(routine::list(&f.store).unwrap().len(), 2);
}

#[test]
fn the_page_of_a_routine_has_a_form_that_stops_or_starts_it_as_the_owner() {
    let mut f = fixture();
    let id = f.routine("Check", "", routine::Trigger::Every(3600));
    let page = f.owner_page(&format!("/routines/{id}"));
    at(&page, &format!("action=\"/routines/{id}/stop\""));
    assert!(!page.contains("/start\""), "{page}");
    let location = f.post(&format!("/routines/{id}/stop"), &form(""));
    assert_eq!(location, format!("/routines/{id}"));
    assert_eq!(
        routine::show(&f.store, id).unwrap().routine.state,
        "stopped"
    );
    let stop = f.newest(&format!("routine/{id}"));
    assert_eq!(
        (stop.kind.as_str(), stop.actor.as_str()),
        ("routine.stopped", "owner")
    );

    let page = f.owner_page(&format!("/routines/{id}"));
    at(&page, &format!("action=\"/routines/{id}/start\""));
    assert!(!page.contains("/stop\""), "{page}");
    f.post(&format!("/routines/{id}/start"), &form(""));
    assert_eq!(routine::show(&f.store, id).unwrap().routine.state, "active");
    assert_eq!(f.newest(&format!("routine/{id}")).actor, "owner");
}

#[test]
fn the_overview_has_a_form_that_adds_an_objective_and_its_page_one_that_retires_it() {
    let f = fixture();
    let page = f.owner_page("/");
    at(&page, "action=\"/objectives\"");
    let location = f.post(
        "/objectives",
        &form("title=Green&statement=The+checks+pass.&every=1d"),
    );
    let o = &objective::list(&f.store).unwrap()[0];
    assert_eq!(location, format!("/objectives/{}", o.id));
    assert_eq!(
        (o.title.as_str(), o.statement.as_str()),
        ("Green", "The checks pass.")
    );
    assert_eq!(f.newest(&format!("objective/{}", o.id)).actor, "owner");
    let r = &routine::list(&f.store).unwrap()[0];
    assert_eq!(r.every, Some(86400));
    let response = f.ui.post(
        "/objectives",
        Some(auth().as_str()),
        &form("title=T&statement=S&every="),
    );
    assert_eq!(response.status, 400, "{}", response.body);

    let page = f.owner_page(&format!("/objectives/{}", o.id));
    at(&page, &format!("action=\"/objectives/{}/retire\"", o.id));
    f.post(&format!("/objectives/{}/retire", o.id), &form(""));
    let retire = f.newest(&format!("objective/{}", o.id));
    assert_eq!(
        (retire.kind.as_str(), retire.actor.as_str()),
        ("objective.retired", "owner")
    );
    // A retired objective has no form.
    let page = f.owner_page(&format!("/objectives/{}", o.id));
    assert!(!page.contains("<form"), "{page}");
}

#[test]
fn the_overview_has_a_form_that_adds_a_project_as_the_owner() {
    let f = fixture();
    let page = f.owner_page("/");
    at(&page, "action=\"/projects\"");
    let location = f.post("/projects", &form("name=site&repository=an-owner%2Fsite"));
    assert_eq!(location, "/");
    let p = project::show(&f.store, "site").unwrap();
    assert_eq!(p.repository, "an-owner/site");
    assert_eq!(f.newest("project/site").actor, "owner");
    let response = f.ui.post(
        "/projects",
        Some(auth().as_str()),
        &form("name=other&repository=nothing"),
    );
    assert_eq!(response.status, 400, "{}", response.body);
}

#[test]
fn the_overview_has_a_form_that_ends_the_pause_at_the_usage_limit_as_the_owner() {
    let f = fixture();
    let page = f.owner_page("/");
    at(&page, "action=\"/resume\"");
    let location = f.post("/resume", &form(""));
    assert_eq!(location, "/");
    let resume = f.newest("fab");
    assert_eq!(
        (resume.kind.as_str(), resume.actor.as_str()),
        ("fab.resumed", "owner")
    );
}
