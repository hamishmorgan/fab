//! The page of all tasks: one page of tasks, newest first, with a filter by state. A link at the
//! end goes to the page of older tasks, and a form at the end adds a task.

use super::html::Html;
use super::{Ui, forms, parts};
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
pub fn page(
    ui: &Ui,
    store: &Store,
    state: Option<String>,
    before: Option<i64>,
    owner: bool,
) -> Result<String> {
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
    html.raw("<table><tr><th>Task</th><th>Project</th><th>State</th><th>Priority</th><th>Role</th><th>Added by</th><th>Parent</th><th>Added</th><th>Done</th><th>Pull request</th></tr>\n");
    for s in page {
        let t = &s.task;
        html.raw("<tr><td>");
        parts::task_link(&mut html, t.id, &t.title);
        html.raw("</td><td>");
        parts::project_link(&mut html, &t.project);
        html.raw("</td><td>")
            .text(&t.state)
            .raw("</td><td>")
            .text(&t.priority.to_string())
            .raw("</td><td>")
            .text(&t.role)
            .raw("</td><td>")
            .text(t.actor.as_deref().unwrap_or_default())
            .raw("</td><td>");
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
    if forms::offer(&mut html, ui, owner) {
        html.raw("<h2>Add a task</h2>\n");
        forms::start(&mut html, ui, "/tasks");
        html.raw(
            "<p><label>Title <input name=\"title\" size=\"80\" required></label></p>\
             <p><label>Body<br><textarea name=\"body\" rows=\"10\" cols=\"80\"></textarea></label></p>\
             <p><label>Parent <input name=\"parent\" size=\"6\"></label> \
             <label>Project <input name=\"project\" size=\"12\"></label> \
             <label>Waits for <input name=\"after\" size=\"20\" placeholder=\"6, 7\"></label> \
             <label>Priority <input name=\"priority\" size=\"6\"></label></p>\
             <p><button>Add</button></p></form>\n",
        );
    }
    Ok(html.page("Tasks"))
}
