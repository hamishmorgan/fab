//! The overview: the open decisions, which block work, the running runs, the open tasks as a tree
//! of parents and subtasks, and the newest events.

use super::html::Html;
use super::{Ui, parts};
use crate::task::{self, Task};
use crate::{Store, decision, event, session};
use anyhow::Result;

/// The number of events that the overview shows.
const EVENTS: usize = 20;

pub fn page(ui: &Ui, store: &Store) -> Result<String> {
    let mut html = Html::new(&ui.token);
    let tasks = task::list(store, task::States::Open)?;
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
    let roots: Vec<&Task> = tasks
        .iter()
        .filter(|t| t.parent.is_none_or(|p| !tasks.iter().any(|o| o.id == p)))
        .collect();
    tree(&mut html, &tasks, &roots);

    html.raw("<h2>Newest events</h2>\n<p>");
    html.link("/events", "All events").raw("</p>\n");
    let all = event::Filter {
        subject: None,
        after: None,
    };
    parts::events(
        &mut html,
        event::list(store, &all)?.iter().rev().take(EVENTS),
    );
    Ok(html.page("The fab"))
}

/// A list of tasks, each with a list of its subtasks.
fn tree(html: &mut Html, tasks: &[Task], level: &[&Task]) {
    if level.is_empty() {
        return;
    }
    html.raw("<ul>");
    for t in level {
        html.raw("<li>");
        parts::task_link(html, t.id, &t.title);
        let children: Vec<&Task> = tasks.iter().filter(|c| c.parent == Some(t.id)).collect();
        tree(html, tasks, &children);
        html.raw("</li>");
    }
    html.raw("</ul>\n");
}
