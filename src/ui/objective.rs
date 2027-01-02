//! The objectives: a list of the objectives that are not retired, which the overview shows, and
//! the page of each objective with its routines, its assessments, the tasks that they added, and,
//! for the owner until it is retired, a form that retires it.

use super::html::Html;
use super::{Ui, forms, parts};
use crate::objective::{self, Objective};
use crate::{Store, event::Event};
use anyhow::Result;

/// A table of the objectives that are not retired: the unmet ones first, then the unknown ones,
/// then the met ones, and in each state the oldest first.
pub fn table(html: &mut Html, store: &Store) -> Result<()> {
    let mut objectives: Vec<Objective> = objective::list(store)?
        .into_iter()
        .filter(|o| o.retired_at.is_none())
        .collect();
    if objectives.is_empty() {
        html.raw("<p>None.</p>\n");
        return Ok(());
    }
    let rank = |o: &Objective| match o.state.as_str() {
        "unmet" => 0,
        "unknown" => 1,
        _ => 2,
    };
    objectives.sort_by_key(|o| (rank(o), o.id));
    html.raw("<table><tr><th>Objective</th><th>State</th><th>Assessed at</th></tr>\n");
    for o in &objectives {
        html.raw("<tr><td>");
        parts::objective_link(html, o.id, &o.title);
        html.raw("</td><td>")
            .text(&o.state)
            .raw("</td><td>")
            .text(o.assessed_at.as_deref().unwrap_or("never"))
            .raw("</td></tr>\n");
    }
    html.raw("</table>\n");
    Ok(())
}

/// The page of objective `id`, or none if the objective does not exist.
pub fn page(ui: &Ui, store: &Store, id: i64, owner: bool) -> Result<Option<String>> {
    if !objective::list(store)?.iter().any(|o| o.id == id) {
        return Ok(None);
    }
    let objective::Details {
        objective: o,
        routines,
        assessments,
        tasks,
    } = objective::show(store, id)?;
    let mut html = Html::new(&ui.token);
    html.raw("<div class=\"text\">")
        .text(&o.statement)
        .raw("</div>\n<p>")
        .text(&format!("State: {}. Added at {}.", o.state, o.created_at));
    if let Some(at) = &o.retired_at {
        html.text(&format!(" Retired at {at}."));
    } else {
        html.text(" Not retired.");
    }
    html.raw("</p>\n");
    if o.retired_at.is_none() && forms::offer(&mut html, ui, owner) {
        forms::start(&mut html, ui, &format!("/objectives/{id}/retire"));
        html.raw(
            "<p><button>Retire: stop its routines, and drop their open tasks</button></p>\
             </form>\n",
        );
    }
    if let Some(reasons) = &o.reasons {
        html.raw("<p>The reasons of the newest assessment:</p>\n<div class=\"text\">")
            .text(reasons)
            .raw("</div>\n");
    }

    html.raw("<h2>Routines</h2>\n");
    if routines.is_empty() {
        html.raw("<p>None.</p>\n");
    } else {
        html.raw("<ul>");
        for r in &routines {
            html.raw("<li>");
            parts::routine_link(&mut html, r.id, &r.title);
            html.text(&format!(" ({})", r.state)).raw("</li>");
        }
        html.raw("</ul>\n");
    }

    html.raw("<h2>Assessments</h2>\n");
    if assessments.is_empty() {
        html.raw("<p>None.</p>\n");
    } else {
        html.raw("<table><tr><th>At</th><th>State</th><th>Reasons</th><th>Task</th></tr>\n");
        for e in assessments.iter().rev() {
            assessment(&mut html, e);
        }
        html.raw("</table>\n");
    }

    html.raw("<h2>Tasks</h2>\n");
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
    Ok(Some(html.page(&format!("Objective {id}: {}", o.title))))
}

/// A row for an event `objective.assessed`.
fn assessment(html: &mut Html, e: &Event) {
    let state = match e.data["met"].as_bool() {
        Some(true) => "met",
        Some(false) => "unmet",
        None => "unknown",
    };
    html.raw("<tr><td>")
        .text(&e.at)
        .raw("</td><td>")
        .text(state)
        .raw("</td><td><div class=\"text\">")
        .text(e.data["reasons"].as_str().unwrap_or_default())
        .raw("</div></td><td>");
    if let Some(task) = e.data["task"].as_i64() {
        html.link(&format!("/tasks/{task}"), &format!("Task {task}"));
    }
    html.raw("</td></tr>\n");
}
