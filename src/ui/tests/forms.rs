//! Tests of the forms of the UI: each form takes an action of the command `fab` as the owner, and
//! each post needs the secret of the UI.

use super::*;
use crate::event;

/// A form body with the secret and the fields `fields`, which must need no encoding.
fn form(fields: &str) -> String {
    format!("secret={SECRET}&{fields}")
}

impl Fixture {
    /// The place that a post of `form` to `url` sends the browser to, after a 303.
    fn post(&self, url: &str, form: &str) -> String {
        let response = self.ui.post(url, form);
        assert_eq!(response.status, 303, "{url}: {}", response.body);
        response.location.expect("a 303 has a location")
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
    let page = f.page(&format!("/decisions/{id}"));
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
    let page = f.page(&format!("/decisions/{id}"));
    assert!(!page.contains("<form"), "{page}");
}

#[test]
fn the_tasks_page_has_a_form_that_adds_a_task_as_the_owner() {
    let mut f = fixture();
    let parent = f.task("The parent", "", None);
    let other = f.task("The other", "", None);
    let page = f.page("/tasks");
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
    let page = f.page(&format!("/tasks/{id}"));
    for action in ["edit", "done", "drop"] {
        at(&page, &format!("action=\"/tasks/{id}/{action}\""));
    }
    // The form of the edit has the text of the task.
    at(&page, "value=\"Old title\"");
    at(&page, ">Old body</textarea>");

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
    let page = f.page(&format!("/tasks/{id}"));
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
fn a_post_that_the_library_refuses_shows_the_error_and_changes_nothing() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    let response = f.ui.post(&format!("/tasks/{id}/drop"), &form("reason=+"));
    assert_eq!(response.status, 400, "{}", response.body);
    at(&response.body, "a drop needs a reason");
    let response = f.ui.post("/tasks", &form("title=T&parent=x"));
    assert_eq!(response.status, 400, "{}", response.body);
    let response = f.ui.post("/tasks/9/done", &form(""));
    assert_eq!(response.status, 400, "{}", response.body);
    assert_eq!(task::list(&f.store, task::States::All).unwrap().len(), 1);
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn a_post_without_the_secret_changes_nothing() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    for body in ["", "secret=", "secret=WRONG", "secret=SECRET-VALUEX"] {
        let response = f.ui.post(&format!("/tasks/{id}/done"), body);
        assert_eq!(response.status, 403, "{body}: {}", response.body);
    }
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn a_post_to_a_path_with_no_action_is_not_found_and_a_get_of_an_action_changes_nothing() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    assert_eq!(f.ui.post("/", &form("")).status, 404);
    assert_eq!(f.ui.post("/tasks/x/done", &form("")).status, 404);
    assert_eq!(f.ui.get(&format!("/tasks/{id}/done")).status, 404);
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}

#[test]
fn a_ui_with_no_secret_refuses_each_post() {
    let mut f = fixture();
    let id = f.task("The task", "", None);
    f.ui.secret = String::new();
    let response = f.ui.post(&format!("/tasks/{id}/done"), "secret=");
    assert_eq!(response.status, 403, "{}", response.body);
    at(&response.body, "read-only");
    assert_eq!(task::show(&f.store, id).unwrap().task.state, "open");
}
