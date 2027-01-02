//! The pages of the projects: a list of the projects, and the page of each project with its
//! repository, its tasks, newest first, and its events.

use super::html::Html;
use super::{Ui, encode, events, parts};
use crate::{Store, event, project, task};
use anyhow::Result;

/// The list of the projects, oldest first.
pub fn list(ui: &Ui, store: &Store) -> Result<String> {
    let mut html = Html::new(&ui.token);
    html.raw("<table><tr><th>Project</th><th>Repository</th><th>Added</th></tr>\n");
    for p in &project::list(store)? {
        html.raw("<tr><td>");
        parts::project_link(&mut html, &p.name);
        html.raw("</td><td>");
        repository_link(&mut html, &p.repository);
        html.raw("</td><td>")
            .text(&p.created_at)
            .raw("</td></tr>\n");
    }
    html.raw("</table>\n");
    Ok(html.page("Projects"))
}

/// The page of project `name`, or none if the project does not exist.
pub fn page(ui: &Ui, store: &Store, name: &str) -> Result<Option<String>> {
    let Some(p) = project::list(store)?.into_iter().find(|p| p.name == name) else {
        return Ok(None);
    };
    let mut html = Html::new(&ui.token);
    html.raw("<p>Repository: ");
    repository_link(&mut html, &p.repository);
    html.text(&format!(". Added at {}.", p.created_at))
        .raw("</p>\n");

    html.raw("<h2>Tasks</h2>\n");
    let mut tasks: Vec<_> = task::list(store, task::States::All)?
        .into_iter()
        .filter(|t| t.project == p.name)
        .collect();
    tasks.sort_by_key(|t| std::cmp::Reverse(t.id));
    if tasks.is_empty() {
        html.raw("<p>None.</p>\n");
    } else {
        html.raw("<ul>");
        for t in &tasks {
            html.raw("<li>");
            parts::task_link(&mut html, t.id, &t.title);
            html.text(&format!(" ({})", t.state)).raw("</li>");
        }
        html.raw("</ul>\n");
    }

    let subject = project::subject(&p.name);
    html.raw("<h2>Events</h2>\n<p>")
        .link(
            &format!("/events?subject={}", encode(&subject)),
            "All events",
        )
        .raw("</p>\n");
    let filter = event::Filter {
        subject: Some(subject),
        limit: Some(events::PAGE),
        ..Default::default()
    };
    parts::events(&mut html, event::list(store, &filter)?.iter().rev());
    Ok(Some(html.page(&format!("Project {}", p.name))))
}

/// A link to a repository on GitHub, given as owner/name.
fn repository_link(html: &mut Html, repository: &str) {
    html.link(&format!("https://github.com/{repository}"), repository);
}
