//! The overview: the status of the fab, which says whether the loop runs the tick, the open
//! decisions, which block work, the running runs, the newest state of each usage limit, the open
//! tasks as a tree of parents and subtasks in the order of their priority, with each priority other
//! than the default, the state on GitHub of the pull request of each, and what each waiting task
//! waits for, the objectives that are not retired, the tasks that were done most recently, the
//! newest events, and, for the owner, the forms that add an objective, add a project, and end the
//! pause at the usage limit.

use super::html::Html;
use super::{Ui, forms, limits, objective, parts};
use crate::layout::Layout;
use crate::pr_state;
use crate::task::{self, Task};
use crate::{Store, decision, event, session, status};
use anyhow::Result;

/// The number of events that the overview shows.
pub(super) const EVENTS: u32 = 20;

/// The number of done tasks that the overview shows.
pub(super) const DONE: u32 = 10;

pub fn page(ui: &Ui, store: &Store, owner: bool) -> Result<String> {
    let mut html = Html::new(&ui.token);
    status(&mut html, store, &ui.layout)?;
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

    html.raw("<h2>Usage limits</h2>\n");
    limits::table(&mut html, store)?;

    html.raw("<h2>Open tasks</h2>\n");
    // A subtask is under its parent. A subtask of a task that is not open is at the top.
    let open: Vec<&Task> = tasks.iter().filter(|t| t.state == "open").collect();
    let roots: Vec<&Task> = open
        .iter()
        .copied()
        .filter(|t| t.parent.is_none_or(|p| !open.iter().any(|o| o.id == p)))
        .collect();
    tree(&mut html, store, &open, &roots)?;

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

    html.raw("<h2>Change the fab</h2>\n");
    if forms::offer(&mut html, ui, owner) {
        change(&mut html, ui);
    }
    Ok(html.page("The fab"))
}

/// The forms that add an objective, add a project, and end the pause at the usage limit.
fn change(html: &mut Html, ui: &Ui) {
    html.raw("<h3>Add an objective</h3>\n");
    forms::start(html, ui, "/objectives");
    html.raw(
        "<p><label>Title <input name=\"title\" size=\"60\" required></label> \
         <label>Assess every <input name=\"every\" size=\"6\" required placeholder=\"1d\">\
         </label></p><p><label>Statement: the state that the fab keeps<br>\
         <textarea name=\"statement\" rows=\"4\" cols=\"80\" required></textarea></label></p>\
         <p><button>Add</button></p></form>\n",
    );
    html.raw("<h3>Add a project</h3>\n");
    forms::start(html, ui, "/projects");
    html.raw(
        "<p><label>Name <input name=\"name\" size=\"20\" required></label> \
         <label>Repository on GitHub <input name=\"repository\" size=\"40\" required \
         placeholder=\"owner/name\"></label> <button>Add</button></p></form>\n",
    );
    html.raw("<h3>Resume</h3>\n");
    forms::start(html, ui, "/resume");
    html.raw(
        "<p><button>End the pause at the usage limit now</button> A later stop at the usage \
         limit pauses the tick again.</p></form>\n",
    );
}

/// A list of tasks, each with a list of its subtasks.
fn tree(html: &mut Html, store: &Store, tasks: &[&Task], level: &[&Task]) -> Result<()> {
    if level.is_empty() {
        return Ok(());
    }
    html.raw("<ul>");
    for t in level {
        html.raw("<li>");
        parts::task_link(html, t.id, &t.title);
        if t.priority != task::DEFAULT_PRIORITY {
            html.text(&format!(" (priority {})", t.priority));
        }
        if let Some(state) = pr_state::current(store, t.id)? {
            html.raw(" (");
            parts::pr_link(html, store, &t.project, state.pr)?;
            html.text(&format!(": {})", parts::pr_state(&state)));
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
        tree(html, store, tasks, &children)?;
        html.raw("</li>");
    }
    html.raw("</ul>\n");
    Ok(())
}

/// The status of the fab: the end of the last tick, with a warning when it is old, its error, and
/// the pause at the usage limit.
fn status(html: &mut Html, store: &Store, layout: &Layout) -> Result<()> {
    html.raw("<h2>Status</h2>\n");
    // A status that cannot be read does not hide the rest of the overview.
    let status = match status::get(store, layout, crate::now()) {
        Ok(status) => status,
        Err(err) => {
            html.raw("<p class=\"alert\">The status cannot be read:</p>\n<pre>")
                .text(&format!("{err:#}"))
                .raw("</pre>\n");
            return Ok(());
        }
    };
    if let Some(until) = &status.limited_until {
        html.raw("<p class=\"alert\">The tick starts no runs until ")
            .text(until)
            .raw(", because the usage limit of the subscription is reached. <code>fab resume</code> ends the pause.</p>\n");
    }
    match &status.tick {
        None => {
            html.raw("<p>No tick has ended.</p>\n");
        }
        Some(tick) => {
            html.raw("<p>The last tick ended at ")
                .text(&tick.at)
                .raw(".</p>\n");
            if let Some(error) = &tick.error {
                html.raw("<p class=\"alert\">The last tick failed:</p>\n<pre>")
                    .text(error)
                    .raw("</pre>\n");
            }
        }
    }
    if status.stale {
        html.raw("<p class=\"alert\">No tick ended in the last ")
            .text(&(status::STALE / 60).to_string())
            .raw(" minutes. The loop does not run, is paused, or cannot build the newest code: its log is in <code>journalctl --user -u fab</code>.</p>\n");
    }
    Ok(())
}
