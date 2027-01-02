//! The page of a task: its role, who added it, its project, its body, its routine, its parent and
//! subtasks, the tasks that it waits for and that wait for it, its decisions, its session, its pull
//! request, its state on GitHub, the acceptance of its change by the owner, the findings of the
//! newest review of the pull request, its runs, and, while it is open, the forms that change it.

use super::html::Html;
use super::{Ui, forms, parts};
use crate::{Store, acceptance, decision, findings, pr_state, routine, session, task};
use anyhow::Result;

/// The page of task `id`, or none if the task does not exist.
pub fn page(ui: &Ui, store: &Store, id: i64, owner: bool) -> Result<Option<String>> {
    let tasks = task::list(store, task::States::All)?;
    let Some(t) = tasks.iter().find(|t| t.id == id) else {
        return Ok(None);
    };
    let mut html = Html::new(&ui.token);
    html.raw("<p>")
        .text(&format!("State: {}. Priority: {}. ", t.state, t.priority))
        .text(if t.waiting {
            "The task waits for tasks that are open, so the tick takes no step for it. "
        } else {
            ""
        })
        .text(&format!("Role: {}. ", t.role))
        .text(&match &t.actor {
            Some(actor) => format!("Added by {actor} at {}. ", t.created_at),
            None => format!("Added at {}. ", t.created_at),
        })
        .text("Project: ");
    parts::project_link(&mut html, &t.project);
    html.text(". ")
        .link(&format!("/events?subject=task/{id}"), "Events")
        .raw("</p>\n<div class=\"text\">")
        .text(&t.body)
        .raw("</div>\n");

    if let Some(parent) = t.parent.and_then(|p| tasks.iter().find(|o| o.id == p)) {
        html.raw("<p>Part of ");
        parts::task_link(&mut html, parent.id, &parent.title);
        html.raw("</p>\n");
    }
    if let Some(routine) = t.routine {
        let routines = routine::list(store)?;
        let title = routines
            .iter()
            .find(|r| r.id == routine)
            .map_or("", |r| r.title.as_str());
        html.raw("<p>Added by ");
        parts::routine_link(&mut html, routine, title);
        html.raw("</p>\n");
    }
    let children: Vec<_> = tasks.iter().filter(|c| c.parent == Some(id)).collect();
    list(&mut html, "Subtasks", &children);
    let after: Vec<_> = tasks.iter().filter(|a| t.after.contains(&a.id)).collect();
    list(&mut html, "Waits for", &after);
    let waiters: Vec<_> = tasks.iter().filter(|w| w.after.contains(&id)).collect();
    list(&mut html, "Waited for by", &waiters);

    html.raw("<h2>Decisions</h2>\n");
    let decisions = decision::for_task(store, id)?;
    if decisions.is_empty() {
        html.raw("<p>None.</p>\n");
    }
    for d in &decisions {
        parts::decision(&mut html, d);
    }

    html.raw("<h2>Session</h2>\n");
    match session::get(store, id)? {
        None => {
            html.raw("<p>None: no builder started.</p>\n");
        }
        Some(s) => {
            html.raw("<table><tr><th>Agent session</th><td>")
                .text(&s.agent_session)
                .raw("</td></tr><tr><th>Pull request</th><td>");
            match s.pr {
                Some(pr) => parts::pr_link(&mut html, store, &t.project, pr)?,
                None => {
                    html.raw("None");
                }
            }
            html.raw("</td></tr><tr><th>State on GitHub</th><td>");
            match pr_state::current(store, id)? {
                Some(state) => html.text(&parts::pr_state(&state)),
                None => html.raw("Not read"),
            };
            if let Some(a) = acceptance::of(store, id)? {
                html.raw("</td></tr><tr><th>Accepted</th><td>")
                    .text(&parts::acceptance(&a));
            }
            html.raw("</td></tr><tr><th>Commit with feedback</th><td>")
                .text(s.fed_head.as_deref().unwrap_or("None"))
                .raw("</td></tr><tr><th>Commit asked about</th><td>")
                .text(s.asked_head.as_deref().unwrap_or("None"))
                .raw("</td></tr></table>\n");
        }
    }

    if let Some(review) = findings::current(store, id)? {
        self::review(&mut html, &review);
    }

    html.raw("<h2>Runs</h2>\n");
    let runs = session::runs(store, id)?;
    html.raw("<table><tr><th>Run</th><th>Reason</th><th>Started</th><th>Ended</th><th>Exit status</th></tr>\n");
    for run in &runs {
        html.raw("<tr><td>")
            .link(&format!("/runs/{}", run.id), &format!("Run {}", run.id))
            .raw("</td><td>")
            .text(&run.reason)
            .raw("</td><td>")
            .text(&run.started_at)
            .raw("</td><td>")
            .text(run.ended_at.as_deref().unwrap_or("Running"))
            .raw("</td><td>")
            .text(&run.exit.map_or("None".to_string(), |e| e.to_string()))
            .raw("</td></tr>\n");
    }
    html.raw("</table>\n");
    if t.state == "open" && forms::offer(&mut html, ui, owner) {
        change(&mut html, ui, t);
    }
    Ok(Some(html.page(&format!("Task {id}: {}", t.title))))
}

/// The forms that edit, prioritize, finish, drop, and change the waits of the open task `t`.
fn change(html: &mut Html, ui: &Ui, t: &task::Task) {
    html.raw("<h2>Change the task</h2>\n");
    forms::start(html, ui, &format!("/tasks/{}/edit", t.id));
    html.raw("<p><label>Title <input name=\"title\" size=\"80\" required value=\"")
        .text(&t.title)
        .raw("\"></label></p><p><label>Body<br><textarea name=\"body\" rows=\"10\" cols=\"80\">\n")
        .text(&t.body)
        .raw("</textarea></label></p><p><button>Edit</button></p></form>\n");
    forms::start(html, ui, &format!("/tasks/{}/priority", t.id));
    html.raw("<p><label>Priority <input name=\"priority\" value=\"")
        .text(&t.priority.to_string())
        .raw(
            "\" size=\"6\" required></label> \
             <button>Set: a higher priority goes first</button></p></form>\n",
        );
    forms::start(html, ui, &format!("/tasks/{}/done", t.id));
    html.raw("<p><button>Done: its work happened</button></p></form>\n");
    forms::start(html, ui, &format!("/tasks/{}/drop", t.id));
    html.raw(
        "<p><label>Reason <input name=\"reason\" size=\"80\" required></label> \
         <button>Drop: nobody needs its work</button></p></form>\n",
    );
    forms::start(html, ui, &format!("/tasks/{}/wait", t.id));
    html.raw(
        "<p><label>Wait for <input name=\"after\" size=\"20\" required placeholder=\"6, 7\">\
         </label> <button>Wait</button></p></form>\n",
    );
    forms::start(html, ui, &format!("/tasks/{}/unwait", t.id));
    html.raw(
        "<p><label>Wait no longer for <input name=\"after\" size=\"20\" required \
         placeholder=\"6, 7\"></label> <button>End the waits</button></p></form>\n",
    );
}

/// A section with a list of tasks and their states, unless the list is empty.
fn list(html: &mut Html, heading: &str, tasks: &[&task::Task]) {
    if tasks.is_empty() {
        return;
    }
    html.raw("<h2>").text(heading).raw("</h2>\n<ul>");
    for t in tasks {
        html.raw("<li>");
        parts::task_link(html, t.id, &t.title);
        html.text(&format!(" ({})", t.state)).raw("</li>");
    }
    html.raw("</ul>\n");
}

/// A section with the findings of a review, for each lens.
fn review(html: &mut Html, review: &findings::Review) {
    html.raw("<h2>Review</h2>\n<p>")
        .text(&format!("The review of {}.", review.head))
        .raw("</p>\n");
    for lens in &review.lenses {
        let summary = match &lens.findings {
            None => "the reviewer did not finish".to_string(),
            Some(f) if f.is_empty() => "no findings".to_string(),
            Some(f) => {
                let plural = if f.len() == 1 { "" } else { "s" };
                let blocking = lens.blocking.unwrap_or_default();
                format!("{} finding{plural}, {blocking} blocking", f.len())
            }
        };
        html.raw("<h3>")
            .text(&format!("{}: {summary}", lens.lens))
            .raw("</h3>\n");
        let Some(found) = lens.findings.as_ref().filter(|f| !f.is_empty()) else {
            continue;
        };
        html.raw("<ul>");
        for finding in found {
            html.raw("<li class=\"text\">");
            if finding.blocking {
                html.raw("<strong>Blocking.</strong> ");
            }
            html.text(&finding.text).raw("</li>");
        }
        html.raw("</ul>\n");
    }
}
