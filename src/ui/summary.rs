//! The summary at the top of the overview: what waits for the owner, and what happens now, as
//! [`crate::summary`] gives them. Each section says "Nothing." when it is empty.

use super::html::Html;
use super::parts;
use crate::summary::{PullRequest, Summary};

/// Shows `summary`, with a link to the open pull requests on GitHub of each repository in
/// `repositories`, because the summary lists only the pull requests of tasks.
pub fn show(html: &mut Html, summary: &Summary, repositories: &[String]) {
    html.raw("<h2>Waits for you</h2>\n");
    if summary.waits.is_empty() {
        html.raw("<p>Nothing.</p>\n");
    } else {
        html.raw("<ul>");
        for w in &summary.waits {
            html.raw("<li>");
            match &w.link {
                Some(link) => html.link(link, &w.what),
                None => html.text(&w.what),
            };
            html.raw(": ").text(&w.reason).raw(" ").text(&w.action);
            if let Some(command) = &w.command {
                html.raw(" <code>").text(command).raw("</code>");
            }
            html.raw("</li>");
        }
        html.raw("</ul>\n");
    }
    html.raw("<p>This list has only the pull requests of tasks. The open pull requests that no task owns, such as a pull request of an overseer, are on GitHub:");
    for repository in repositories {
        html.raw(" ").link(
            &format!("https://github.com/{repository}/pulls"),
            repository,
        );
    }
    html.raw(".</p>\n");

    html.raw("<h2>Happening now</h2>\n");
    let h = &summary.happening;
    if h.runs.is_empty()
        && h.checking.is_empty()
        && h.merging.is_empty()
        && h.waiting_tasks == 0
        && h.assessments.is_empty()
    {
        html.raw("<p>Nothing.</p>\n");
        return;
    }
    if !h.runs.is_empty() {
        html.raw("<p>Running:</p><ul>");
        for r in &h.runs {
            html.raw("<li>");
            html.link(&format!("/runs/{}", r.run), &format!("Run {}", r.run))
                .text(&format!(" ({}, since {}) of ", r.reason, r.since));
            parts::task_link(html, r.task, &r.title);
            html.raw("</li>");
        }
        html.raw("</ul>\n");
    }
    pull_requests(html, "In checks or in review", &h.checking);
    pull_requests(html, "Wait to merge", &h.merging);
    if h.waiting_tasks > 0 {
        let tasks = if h.waiting_tasks == 1 {
            "1 task waits".to_string()
        } else {
            format!("{} tasks wait", h.waiting_tasks)
        };
        html.raw("<p>").text(&tasks).raw(" for other tasks.</p>\n");
    }
    if !h.assessments.is_empty() {
        html.raw("<p>Next assessments:</p><ul>");
        for a in &h.assessments {
            html.raw("<li>");
            parts::objective_link(html, a.objective, &a.title);
            match (a.open, &a.due) {
                (Some(task), _) => {
                    html.raw(": an assessment is open, ")
                        .link(&format!("/tasks/{task}"), &format!("task {task}"));
                }
                (None, Some(due)) => {
                    html.text(&format!(": due at {due}"));
                }
                (None, None) if a.scheduled => {
                    html.raw(": due at the next tick");
                }
                (None, None) => {
                    html.raw(": no active schedule");
                }
            }
            html.raw("</li>");
        }
        html.raw("</ul>\n");
    }
}

/// A list of pull requests under a label.
fn pull_requests(html: &mut Html, label: &str, prs: &[PullRequest]) {
    if prs.is_empty() {
        return;
    }
    html.raw("<p>").text(label).raw(":</p><ul>");
    for pr in prs {
        html.raw("<li>");
        html.link(&pr.url, &format!("#{}", pr.pr)).raw(" of ");
        parts::task_link(html, pr.task, &pr.title);
        html.text(&format!(": {}", parts::pr_state(&pr.state)))
            .raw("</li>");
    }
    html.raw("</ul>\n");
}
