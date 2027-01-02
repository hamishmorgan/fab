//! Parts that several pages show.

use super::html::Html;
use crate::Store;
use crate::decision::Decision;
use crate::event::Event;
use crate::gate::Outcome;
use crate::pr_state::{Approval, State};
use anyhow::Result;

/// A link to the page of a task.
pub fn task_link(html: &mut Html, id: i64, title: &str) {
    html.link(&format!("/tasks/{id}"), &format!("Task {id}: {title}"));
}

/// A link to the page of a routine.
pub fn routine_link(html: &mut Html, id: i64, title: &str) {
    html.link(
        &format!("/routines/{id}"),
        &format!("Routine {id}: {title}"),
    );
}

/// A link to the page of a project.
pub fn project_link(html: &mut Html, name: &str) {
    html.link(&format!("/projects/{name}"), &format!("Project {name}"));
}

/// A link to the page of an objective.
pub fn objective_link(html: &mut Html, id: i64, title: &str) {
    html.link(
        &format!("/objectives/{id}"),
        &format!("Objective {id}: {title}"),
    );
}

/// A decision: a link to its page, its question, options, recommendation, and answer.
pub fn decision(html: &mut Html, d: &Decision) {
    html.raw("<div class=\"decision\"><h3>")
        .link(
            &format!("/decisions/{}", d.id),
            &format!("Decision {}", d.id),
        )
        .raw("</h3><div class=\"text\">")
        .text(&d.question)
        .raw("</div>");
    if !d.options.is_empty() {
        html.raw("<p>Options:</p><ul>");
        for option in &d.options {
            html.raw("<li>").text(option).raw("</li>");
        }
        html.raw("</ul>");
    }
    if let Some(recommendation) = &d.recommendation {
        html.raw("<p>Recommendation: ")
            .text(recommendation)
            .raw("</p>");
    }
    html.raw("<p>Asked at ").text(&d.created_at);
    if d.notice {
        html.raw(". A notice: its answer only closes it");
    }
    html.raw(".</p>");
    match &d.answer {
        Some(answer) => {
            html.raw("<p>Answer, at ")
                .text(d.answered_at.as_deref().unwrap_or_default())
                .raw(":</p><div class=\"text\">")
                .text(answer)
                .raw("</div>");
        }
        None => {
            html.raw("<p>Open: it has no answer. Answer it with <code>fab decision answer ")
                .text(&d.id.to_string())
                .raw("</code>.</p>");
        }
    }
    html.raw("</div>\n");
}

/// A table of events, in the order of `events`.
pub fn events<'e>(html: &mut Html, events: impl Iterator<Item = &'e Event>) {
    html.raw("<table><tr><th>Id</th><th>At</th><th>Actor</th><th>Kind</th><th>Subject</th><th>Data</th></tr>\n");
    for e in events {
        html.raw("<tr><td>")
            .text(&e.id.to_string())
            .raw("</td><td>")
            .text(&e.at)
            .raw("</td><td>")
            .text(&e.actor)
            .raw("</td><td>")
            .text(&e.kind)
            .raw("</td><td>");
        subject(html, &e.subject);
        html.raw("</td><td><div class=\"text\">")
            .text(&e.data.to_string())
            .raw("</div></td></tr>\n");
    }
    html.raw("</table>\n");
}

/// The subject of an event, as a link to its page when it has one.
fn subject(html: &mut Html, subject: &str) {
    let page = |prefix: &str| subject.strip_prefix(prefix)?.parse::<i64>().ok();
    if let Some(name) = subject.strip_prefix("project/") {
        html.link(&format!("/projects/{name}"), subject);
        return;
    }
    match (
        page("task/"),
        page("routine/"),
        page("objective/"),
        page("decision/"),
    ) {
        (Some(id), _, _, _) => html.link(&format!("/tasks/{id}"), subject),
        (_, Some(id), _, _) => html.link(&format!("/routines/{id}"), subject),
        (_, _, Some(id), _) => html.link(&format!("/objectives/{id}"), subject),
        (_, _, _, Some(id)) => html.link(&format!("/decisions/{id}"), subject),
        _ => html.text(subject),
    };
}

/// A link to pull request `pr` of the repository of `project` on GitHub.
pub fn pr_link(html: &mut Html, store: &Store, project: &str, pr: i64) -> Result<()> {
    let repo = crate::project::show(store, project)?.repository;
    html.link(
        &format!("https://github.com/{repo}/pull/{pr}"),
        &format!("#{pr}"),
    );
    Ok(())
}

/// The state of a pull request on GitHub, in words, for example "checks passed, review failed
/// with 2 blocking findings".
pub fn pr_state(state: &State) -> String {
    let outcome = |o: Outcome| match o {
        Outcome::None => "without a result",
        Outcome::Pending => "pending",
        Outcome::Success => "passed",
        Outcome::Failure => "failed",
        Outcome::Error => "ended with an error",
    };
    let mut text = format!(
        "checks {}, review {}",
        outcome(state.checks),
        outcome(state.review)
    );
    if let Some(n) = state.blocking {
        text.push_str(&format!(" with {n} blocking findings"));
    }
    text.push_str(match state.approval {
        None => "",
        Some(Approval::Approved) => ", approved by the owner",
        Some(Approval::Waits) => ", waits for the approval of the owner",
        Some(Approval::Needed) => ", needs the approval of the owner after the other steps",
    });
    text
}

/// The acceptance of the owner, in words, for example "the owner merged commit abc on GitHub
/// with 2 blocking findings".
pub fn acceptance(a: &crate::acceptance::Acceptance) -> String {
    let findings = match a.blocking {
        Some(n) => format!("{n} blocking findings"),
        None => "blocking findings".to_string(),
    };
    format!(
        "the owner merged commit {} on GitHub with {findings}",
        a.head
    )
}
