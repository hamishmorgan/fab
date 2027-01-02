//! The pages of the routines: a list of the routines, and the page of each routine with its
//! tasks and its events. For the owner, the list has a form that adds a routine, and the page of a
//! routine has a form that stops or starts it.

use super::html::Html;
use super::{Ui, encode, events, forms, parts};
use crate::routine::{self, Routine};
use crate::{Store, event};
use anyhow::Result;

/// The list of the routines, oldest first.
pub fn list(ui: &Ui, store: &Store, owner: bool) -> Result<String> {
    let mut html = Html::new(&ui.token);
    let routines = routine::list(store)?;
    if routines.is_empty() {
        html.raw("<p>None.</p>\n");
    } else {
        html.raw("<table><tr><th>Routine</th><th>Trigger</th><th>State</th></tr>\n");
        for r in &routines {
            html.raw("<tr><td>");
            parts::routine_link(&mut html, r.id, &r.title);
            html.raw("</td><td>")
                .text(&trigger(r))
                .raw("</td><td>")
                .text(&r.state)
                .raw("</td></tr>\n");
        }
        html.raw("</table>\n");
    }
    if forms::offer(&mut html, ui, owner) {
        html.raw("<h2>Add a routine</h2>\n");
        forms::start(&mut html, ui, "/routines");
        html.raw(
            "<p><label>Title <input name=\"title\" size=\"80\" required></label></p>\
             <p><label>Body<br><textarea name=\"body\" rows=\"10\" cols=\"80\"></textarea></label>\
             </p><p>One trigger: <label>every <input name=\"every\" size=\"6\" placeholder=\"6h\">\
             </label> or <label>on each event <input name=\"event\" size=\"20\" \
             placeholder=\"pr.merged\"></label></p><p><button>Add</button></p></form>\n",
        );
    }
    Ok(html.page("Routines"))
}

/// The page of routine `id`, or none if the routine does not exist.
pub fn page(ui: &Ui, store: &Store, id: i64, owner: bool) -> Result<Option<String>> {
    if !routine::list(store)?.iter().any(|r| r.id == id) {
        return Ok(None);
    }
    let routine::Details { routine: r, tasks } = routine::show(store, id)?;
    let mut html = Html::new(&ui.token);
    html.raw("<p>")
        .text(&format!(
            "{}. State: {}. Added at {}.",
            trigger(&r),
            r.state,
            r.created_at
        ))
        .raw("</p>\n<div class=\"text\">")
        .text(&r.body)
        .raw("</div>\n");
    if forms::offer(&mut html, ui, owner) {
        let (verb, button) = if r.state == "active" {
            ("stop", "Stop: it does not fire until it starts again")
        } else {
            ("start", "Start again")
        };
        forms::start(&mut html, ui, &format!("/routines/{id}/{verb}"));
        html.raw("<p><button>")
            .text(button)
            .raw("</button></p></form>\n");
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

    let subject = routine::subject(id);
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
    Ok(Some(html.page(&format!("Routine {id}: {}", r.title))))
}

/// The trigger of a routine, in words.
fn trigger(r: &Routine) -> String {
    match (r.every, &r.event) {
        (Some(every), _) => format!("Every {}", interval(every)),
        (None, Some(kind)) => format!("On each event {kind}"),
        (None, None) => "No trigger".into(),
    }
}

/// An interval in seconds, in the short form of `fab routine add --every`, with the largest unit
/// that gives a whole number.
fn interval(seconds: i64) -> String {
    let (count, unit) = [(86400, "d"), (3600, "h"), (60, "m")]
        .into_iter()
        .find(|(scale, _)| seconds % scale == 0)
        .map_or((seconds, "s"), |(scale, unit)| (seconds / scale, unit));
    format!("{count}{unit}")
}
