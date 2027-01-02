//! The page of all decisions, newest first, with a filter by state, and the page of each decision
//! with its full text, who asked and answered it, its task, and its run.

use super::html::Html;
use super::{Ui, forms, parts};
use crate::decision;
use crate::{Store, event, task};
use anyhow::Result;

/// The states of the filter, with the value of the parameter `state` for each, and whether a
/// decision in the state has an answer.
const FILTERS: [(&str, Option<bool>); 3] = [
    ("all", None),
    ("open", Some(false)),
    ("answered", Some(true)),
];

/// The page of the decisions in the state `state`, by default all. The page has the first line
/// of each question: the page of the decision has all of it.
pub fn list(ui: &Ui, store: &Store, state: Option<String>) -> Result<String> {
    let (name, answered) = FILTERS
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
            html.link(&format!("/decisions?state={filter}"), filter);
        }
    }
    html.raw("</p>\n");
    let tasks = task::list(store, task::States::All)?;
    let answers = event::list(
        store,
        &event::Filter {
            kind: Some("decision.answered".into()),
            ..Default::default()
        },
    )?;
    html.raw("<table><tr><th>Decision</th><th>Task</th><th>Asked</th><th>Answer</th><th>Answered by</th><th>Answered</th></tr>\n");
    for d in decision::list(store, true)?
        .iter()
        .rev()
        .filter(|d| answered.is_none_or(|a| a == d.answer.is_some()))
    {
        let question = d.question.lines().next().unwrap_or_default();
        html.raw("<tr><td>")
            .link(
                &format!("/decisions/{}", d.id),
                &format!("Decision {}", d.id),
            )
            .raw(": ")
            .text(question)
            .raw("</td><td>");
        let title = tasks
            .iter()
            .find(|t| t.id == d.task)
            .map_or("", |t| t.title.as_str());
        parts::task_link(&mut html, d.task, title);
        html.raw("</td><td>").text(&d.created_at).raw("</td><td>");
        match &d.answer {
            Some(answer) => {
                let actor = answers
                    .iter()
                    .find(|e| e.subject == decision::subject(d.id))
                    .map_or("", |e| e.actor.as_str());
                html.raw("<div class=\"text\">")
                    .text(answer)
                    .raw("</div></td><td>")
                    .text(actor)
                    .raw("</td><td>")
                    .text(d.answered_at.as_deref().unwrap_or_default());
            }
            None => {
                html.raw("Open</td><td></td><td>");
            }
        }
        html.raw("</td></tr>\n");
    }
    html.raw("</table>\n");
    Ok(html.page("Decisions"))
}

/// The page of decision `id`, or none if the decision does not exist.
pub fn page(ui: &Ui, store: &Store, id: i64, owner: bool) -> Result<Option<String>> {
    let Some(d) = decision::get(store, id)? else {
        return Ok(None);
    };
    let title = task::show(store, d.task)?.task.title;
    let events = event::list(
        store,
        &event::Filter {
            subject: Some(decision::subject(id)),
            ..Default::default()
        },
    )?;
    let event = |kind: &str| events.iter().find(|e| e.kind == kind);
    let mut html = Html::new(&ui.token);
    html.raw("<p>For ");
    parts::task_link(&mut html, d.task, &title);
    html.raw(". ");
    let asked = event("decision.asked");
    if let Some(asked) = asked {
        html.text(&format!("Asked by {}. ", asked.actor));
    }
    if let Some(answered) = event("decision.answered") {
        html.text(&format!("Answered by {}. ", answered.actor));
    }
    html.link(
        &format!("/events?subject={}", decision::subject(id)),
        "Events",
    )
    .raw("</p>\n");
    if let Some(asked) = asked {
        match run_before(store, d.task, asked.id)? {
            Some(run) => {
                html.raw("<p>Run: ")
                    .link(&format!("/runs/{run}"), &format!("Run {run}"))
                    .raw(", the newest run of the task that started before the decision.</p>\n");
            }
            None => {
                html.raw("<p>Run: none started before the decision.</p>\n");
            }
        }
    }
    parts::decision(&mut html, &d);
    if d.answer.is_none() && forms::offer(&mut html, ui, owner) {
        html.raw("<h2>Answer</h2>\n");
        forms::start(&mut html, ui, &format!("/decisions/{id}/answer"));
        html.raw(
            "<p><textarea name=\"answer\" rows=\"4\" cols=\"80\" required></textarea></p>\
             <p><button>Answer as the owner</button></p></form>\n",
        );
    }
    Ok(Some(html.page(&format!("Decision {id}"))))
}

/// The newest run of `task` that started before the event with the id `before`.
fn run_before(store: &Store, task: i64, before: i64) -> Result<Option<i64>> {
    let started = event::Filter {
        subject: Some(task::subject(task)),
        kind: Some("run.started".into()),
        before: Some(before),
        limit: Some(1),
        ..Default::default()
    };
    Ok(event::list(store, &started)?
        .first()
        .and_then(|e| e.data["run"].as_i64()))
}
