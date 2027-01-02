//! The page of all tasks: one page of tasks, newest first, with a filter by state. A link at the
//! end goes to the page of older tasks.

use super::html::Html;
use super::{Ui, parts};
use crate::Store;
use crate::task::{self, States};
use anyhow::Result;

/// The number of tasks on a page.
pub(super) const PAGE: u32 = 50;

/// The states of the filter, with the value of the parameter `state` for each.
const FILTERS: [(&str, States); 4] = [
    ("all", States::All),
    ("open", States::Open),
    ("done", States::Done),
    ("dropped", States::Dropped),
];

/// The page of the tasks in the state `state` (by default all), with an id smaller than
/// `before`, or of the newest tasks.
pub fn page(ui: &Ui, store: &Store, state: Option<String>, before: Option<i64>) -> Result<String> {
    let (name, states) = FILTERS
        .into_iter()
        .find(|(name, _)| Some(*name) == state.as_deref())
        .unwrap_or(FILTERS[0]);
    let mut html = Html::new(&ui.token);
    html.raw("<p>State:");
    for (filter, _) in FILTERS {
        html.raw(" ");
        if filter == name {
            html.raw("<b>").text(filter).raw("</b>");
        } else {
            html.link(&format!("/tasks?state={filter}"), filter);
        }
    }
    html.raw("</p>\n");
    // One more task than the page shows tells if there are older tasks.
    let tasks = task::summaries(store, states, before, PAGE + 1)?;
    let older = tasks.len() > PAGE as usize;
    let page = &tasks[..tasks.len().min(PAGE as usize)];
    html.raw("<table><tr><th>Task</th><th>State</th><th>Parent</th><th>Added</th><th>Done</th><th>Pull request</th></tr>\n");
    for s in page {
        let t = &s.task;
        html.raw("<tr><td>");
        parts::task_link(&mut html, t.id, &t.title);
        html.raw("</td><td>").text(&t.state).raw("</td><td>");
        if let Some(parent) = t.parent {
            html.link(&format!("/tasks/{parent}"), &format!("Task {parent}"));
        }
        html.raw("</td><td>")
            .text(&t.created_at)
            .raw("</td><td>")
            .text(s.done_at.as_deref().unwrap_or_default())
            .raw("</td><td>");
        if let Some(pr) = s.pr {
            parts::pr_link(&mut html, store, &t.project, pr)?;
            if let Some(state) = s.pr_state {
                html.text(&format!(" ({state})"));
            }
        }
        html.raw("</td></tr>\n");
    }
    html.raw("</table>\n");
    if older {
        let href = format!(
            "/tasks?state={name}&before={}",
            page[PAGE as usize - 1].task.id
        );
        html.raw("<p>").link(&href, "Older tasks").raw("</p>\n");
    }
    Ok(html.page("Tasks"))
}
