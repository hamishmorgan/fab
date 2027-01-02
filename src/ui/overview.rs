//! The overview: the open decisions, which block work, the running runs, the open tasks as a tree
//! of parents and subtasks, with the state on GitHub of the pull request of each and what each
//! waiting task waits for, the objectives that are not retired, the tasks that were done most
//! recently, and the newest events.

use super::html::Html;
use super::{Ui, objective, parts};
use crate::pr_state::{self, State};
use crate::task::{self, Task};
use crate::{Store, decision, event, session};
use anyhow::Result;
use std::collections::HashMap;

/// The number of events that the overview shows.
pub(super) const EVENTS: u32 = 20;

/// The number of done tasks that the overview shows.
pub(super) const DONE: u32 = 10;

pub fn page(ui: &Ui, store: &Store) -> Result<String> {
    let mut html = Html::new(&ui.token);
    let tasks = task::list(store, task::States::All)?;
    let title = |id: i64| {
        tasks
            .iter()
            .find(|t| t.id == id)
            .map_or("", |t| t.title.as_str())
    };

    html.raw("<h2>Open decisions</h2>\n");
    let decisions = decision::list(store, false)?;
    if decisions.is_empty() {
        html.raw("<p>None.</p>\n");
    }
    for d in &decisions {
        html.raw("<p>For ");
        parts::task_link(&mut html, d.task, title(d.task));
        html.raw(":</p>\n");
        parts::decision(&mut html, d);
    }

    html.raw("<h2>Running runs</h2>\n");
    let runs = session::open_runs(store)?;
    if runs.is_empty() {
        html.raw("<p>None.</p>\n");
    } else {
        html.raw("<ul>");
        for run in &runs {
            html.raw("<li>");
            html.link(&format!("/runs/{}", run.id), &format!("Run {}", run.id))
                .text(&format!(
                    " ({}, started at {}) of ",
                    run.reason, run.started_at
                ));
            parts::task_link(&mut html, run.task, title(run.task));
            html.raw("</li>");
        }
        html.raw("</ul>\n");
    }

    html.raw("<h2>Open tasks</h2>\n");
    // A subtask is under its parent. A subtask of a task that is not open is at the top.
    let open: Vec<&Task> = tasks.iter().filter(|t| t.state == "open").collect();
    let roots: Vec<&Task> = open
        .iter()
        .copied()
        .filter(|t| t.parent.is_none_or(|p| !open.iter().any(|o| o.id == p)))
        .collect();
    // The state on GitHub of the pull request of each open task that has one.
    let mut states = HashMap::new();
    for t in &open {
        if let Some(state) = pr_state::current(store, t.id)? {
            states.insert(t.id, state);
        }
    }
    tree(&mut html, store, &open, &states, &roots)?;

    html.raw("<h2>Objectives</h2>\n");
    objective::table(&mut html, store)?;

    html.raw("<h2>Done tasks</h2>\n<p>");
    html.link("/tasks?state=done", "All done tasks")
        .raw("</p>\n");
    let done = event::Filter {
        kind: Some("task.done".into()),
        limit: Some(DONE),
        ..Default::default()
    };
    let done = event::list(store, &done)?;
    if done.is_empty() {
        html.raw("<p>None.</p>\n");
    } else {
        html.raw("<ul>");
        for e in done.iter().rev() {
            let Some(id) = e
                .subject
                .strip_prefix("task/")
                .and_then(|id| id.parse().ok())
            else {
                continue;
            };
            html.raw("<li>");
            parts::task_link(&mut html, id, title(id));
            html.text(&format!(" (done at {})", e.at)).raw("</li>");
        }
        html.raw("</ul>\n");
    }

    html.raw("<h2>Newest events</h2>\n<p>");
    html.link("/events", "More events").raw("</p>\n");
    let newest = event::Filter {
        limit: Some(EVENTS),
        ..Default::default()
    };
    parts::events(&mut html, event::list(store, &newest)?.iter().rev());
    Ok(html.page("The fab"))
}

/// A list of tasks, each with a list of its subtasks.
fn tree(
    html: &mut Html,
    store: &Store,
    tasks: &[&Task],
    states: &HashMap<i64, State>,
    level: &[&Task],
) -> Result<()> {
    if level.is_empty() {
        return Ok(());
    }
    html.raw("<ul>");
    for t in level {
        html.raw("<li>");
        parts::task_link(html, t.id, &t.title);
        if let Some(state) = states.get(&t.id) {
            html.raw(" (");
            parts::pr_link(html, store, &t.project, state.pr)?;
            html.text(&format!(": {})", parts::pr_state(state)));
        }
        if t.waiting {
            // `tasks` has only the open tasks, so these are the tasks that block `t`.
            html.raw(" (waits for ");
            let open = t
                .after
                .iter()
                .filter_map(|a| tasks.iter().find(|o| o.id == *a));
            for (i, o) in open.enumerate() {
                if i > 0 {
                    html.raw(", ");
                }
                parts::task_link(html, o.id, &o.title);
            }
            html.raw(")");
        }
        let children: Vec<&Task> = tasks
            .iter()
            .copied()
            .filter(|c| c.parent == Some(t.id))
            .collect();
        tree(html, store, tasks, states, &children)?;
        html.raw("</li>");
    }
    html.raw("</ul>\n");
    Ok(())
}
