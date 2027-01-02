//! Tests of the priority in the UI: the pages give it, the overview takes the open tasks in its
//! order, and the forms of the owner set it.

use super::*;

/// A form body with the secret and the fields `fields`, which must need no encoding.
fn form(fields: &str) -> String {
    format!("secret={SECRET}&{fields}")
}

#[test]
fn the_pages_give_the_priority_and_the_overview_takes_the_open_tasks_in_its_order() {
    let mut f = fixture();
    let low = f.task("Low task", "", None);
    let high = f.task("High task", "", None);
    f.task("Child task", "", Some(low));
    let other = f.task("Other child", "", Some(low));
    task::prioritize(&mut f.store, "tester", low, -1).unwrap();
    task::prioritize(&mut f.store, "tester", high, 7).unwrap();
    task::prioritize(&mut f.store, "tester", other, 2).unwrap();
    let page = f.page("/");
    let tasks = &page[at(&page, "<h2>Open tasks")..at(&page, "<h2>Objectives")];
    assert!(at(tasks, "High task") < at(tasks, "Low task"), "{page}");
    assert!(at(tasks, "Other child") < at(tasks, "Child task"), "{page}");
    at(tasks, "(priority 7)");

    let page = f.page(&format!("/tasks/{high}"));
    at(&page, "Priority: 7.");
    let page = f.page("/tasks");
    at(&page, "<th>Priority</th>");
    let row = &page[at(&page, &format!("href=\"/tasks/{high}\""))..];
    at(&row[..at(row, "</tr>")], "<td>7</td>");
}

#[test]
fn the_owner_sets_the_priority_of_a_new_task_and_of_an_open_task() {
    let f = fixture();
    let location = f.ui.post(
        "/tasks",
        Some(auth().as_str()),
        &form("title=New&body=&parent=&project=&after=&priority=3"),
    );
    assert_eq!(location.status, 303, "{}", location.body);
    assert_eq!(task::show(&f.store, 1).unwrap().task.priority, 3);
    // An empty priority is the default, or that of the parent.
    f.ui.post(
        "/tasks",
        Some(auth().as_str()),
        &form("title=Sub&body=&parent=1&project=&after=&priority="),
    );
    assert_eq!(task::show(&f.store, 2).unwrap().task.priority, 3);

    let page = f.owner_page("/tasks/1");
    at(&page, "action=\"/tasks/1/priority\"");
    at(&page, "name=\"priority\" value=\"3\"");
    let response = f.ui.post(
        "/tasks/1/priority",
        Some(auth().as_str()),
        &form("priority=-4"),
    );
    assert_eq!(response.status, 303, "{}", response.body);
    assert_eq!(task::show(&f.store, 1).unwrap().task.priority, -4);
    let response = f.ui.post(
        "/tasks/1/priority",
        Some(auth().as_str()),
        &form("priority=high"),
    );
    assert_eq!(response.status, 400, "{}", response.body);
}
