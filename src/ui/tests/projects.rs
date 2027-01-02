//! Tests of the pages of the projects, and of the project on the pages of the tasks.

use super::*;
use crate::project;

impl Fixture {
    /// Adds the project `name`, with a task in it, and gives the id of the task.
    fn project_with_task(&mut self, name: &str, title: &str) -> i64 {
        project::add(&mut self.store, "tester", name, "an-owner/site").unwrap();
        task::add_to(
            &mut self.store,
            "tester",
            Some(name),
            title,
            "",
            None,
            &[],
            None,
        )
        .unwrap()
        .id
    }
}

#[test]
fn the_projects_page_lists_the_projects_with_their_repositories() {
    let mut f = fixture();
    f.project_with_task("site", "Write the home page");
    let page = f.page("/projects");
    let fab = at(&page, "href=\"/projects/fab\"");
    let site = at(&page, "href=\"/projects/site\"");
    // The oldest project comes first.
    assert!(fab < site, "{page}");
    at(&page, "hamishmorgan/fab");
    at(&page, "an-owner/site");
    // Each page links to the projects.
    at(&f.page("/"), "<a href=\"/projects\">Projects</a>");
}

#[test]
fn the_page_of_a_project_has_its_repository_its_tasks_and_its_events() {
    let mut f = fixture();
    let id = f.project_with_task("site", "Write the home page");
    let other = f.task("A task of the fab", "", None);
    let page = f.page("/projects/site");
    at(&page, "href=\"https://github.com/an-owner/site\"");
    at(&page, &format!("href=\"/tasks/{id}\""));
    assert!(
        !page.contains(&format!("href=\"/tasks/{other}\"")),
        "{page}"
    );
    at(&page, "project.added");
    at(&page, "href=\"/events?subject=project%2Fsite\"");
}

#[test]
fn a_project_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/projects/nothing", None).status, 404);
}

#[test]
fn the_pages_of_the_tasks_link_to_the_project_of_each_task() {
    let mut f = fixture();
    let id = f.project_with_task("site", "Write the home page");
    at(&f.page(&format!("/tasks/{id}")), "href=\"/projects/site\"");
    let tasks = f.page("/tasks");
    let row = &tasks[at(&tasks, &format!("href=\"/tasks/{id}\""))..];
    at(&row[..at(row, "</tr>")], "href=\"/projects/site\"");
}

#[test]
fn an_event_about_a_project_links_to_the_project() {
    let mut f = fixture();
    f.project_with_task("site", "Write the home page");
    at(
        &f.page("/events"),
        "<a href=\"/projects/site\">project/site</a>",
    );
}

#[test]
fn the_page_of_a_project_lists_its_tasks_newest_first_whatever_their_priority() {
    let mut f = fixture();
    let older = f.project_with_task("site", "Older task");
    let newer = task::add_to(
        &mut f.store,
        "tester",
        Some("site"),
        "Newer task",
        "",
        None,
        &[],
        None,
    )
    .unwrap()
    .id;
    task::prioritize(&mut f.store, "tester", newer, 5).unwrap();
    task::prioritize(&mut f.store, "tester", older, -5).unwrap();
    let page = f.page("/projects/site");
    assert!(
        at(&page, &format!("href=\"/tasks/{newer}\""))
            < at(&page, &format!("href=\"/tasks/{older}\"")),
        "{page}"
    );
}
