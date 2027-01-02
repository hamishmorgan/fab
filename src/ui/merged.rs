//! The page of the merged changes, newest first: for each, its task, its pull request, the total
//! usage of the runs of its task, and whether it needed the owner. The page derives all of this
//! from the events.
//!
//! A change merged when its task has the event `pr.merged`, which the tick records when it
//! merges, or `pr.ended`, which the tick records when it finds the pull request merged. The
//! change needed the owner when its task asked a decision, or waited for an approval of the
//! owner on GitHub, which the event `pr.review_requested` records, or when the owner accepted it
//! with blocking findings, which the event `pr.accepted` records.

use super::html::Html;
use super::{Ui, parts};
use crate::event::{self, Event};
use crate::{Store, acceptance, task};
use anyhow::Result;
use std::collections::HashSet;

/// The page of the merged changes.
pub fn page(ui: &Ui, store: &Store) -> Result<String> {
    let kind = |kind: &str| {
        event::list(
            store,
            &event::Filter {
                kind: Some(kind.into()),
                ..Default::default()
            },
        )
    };
    let mut merges = kind("pr.merged")?;
    merges.extend(kind("pr.ended")?);
    merges.sort_by_key(|e| e.id);
    // The first merge event of each task is its change.
    let mut seen = HashSet::new();
    merges.retain(|e| seen.insert(e.subject.clone()));
    let ended = kind("run.ended")?;
    let asked = kind("decision.asked")?;
    let approvals = kind("pr.review_requested")?;
    let acceptances = kind(acceptance::KIND)?;
    let tasks = task::list(store, task::States::All)?;
    let mut html = Html::new(&ui.token);
    if merges.is_empty() {
        html.raw("<p>None.</p>\n");
        return Ok(html.page("Merged changes"));
    }
    html.raw("<table><tr><th>Task</th><th>Pull request</th><th>Merged</th><th>Usage</th><th>Needed the owner</th></tr>\n");
    for merge in merges.iter().rev() {
        let id = merge
            .subject
            .strip_prefix("task/")
            .and_then(|id| id.parse().ok());
        let Some(id) = id else { continue };
        let Some(t) = tasks.iter().find(|t| t.id == id) else {
            continue;
        };
        html.raw("<tr><td>");
        parts::task_link(&mut html, id, &t.title);
        html.raw("</td><td>");
        if let Some(pr) = merge.data["pr"].as_i64() {
            parts::pr_link(&mut html, store, &t.project, pr)?;
        }
        html.raw("</td><td>")
            .text(&merge.at)
            .raw("</td><td>")
            .text(&usage(ended.iter().filter(|e| e.subject == merge.subject)))
            .raw("</td><td>");
        let decisions: Vec<i64> = asked
            .iter()
            .filter(|e| e.data["task"].as_i64() == Some(id))
            .filter_map(|e| e.subject.strip_prefix("decision/")?.parse().ok())
            .collect();
        let approval = approvals.iter().any(|e| e.subject == merge.subject);
        // The newest acceptance of the task, as the page of the task shows it.
        let accepted = acceptances
            .iter()
            .rev()
            .find(|e| e.subject == merge.subject)
            .and_then(|e| serde_json::from_value::<acceptance::Acceptance>(e.data.clone()).ok());
        if decisions.is_empty() && !approval && accepted.is_none() {
            html.raw("No");
        } else {
            html.raw("Yes:");
            for d in decisions {
                html.raw(" ")
                    .link(&format!("/decisions/{d}"), &format!("Decision {d}"));
            }
            if approval {
                html.raw(" an approval of the owner on GitHub");
            }
            if let Some(a) = &accepted {
                html.raw(" ").text(&parts::acceptance(a));
            }
        }
        html.raw("</td></tr>\n");
    }
    html.raw("</table>\n");
    Ok(html.page("Merged changes"))
}

/// The total usage of the runs that `ended` records: `cost_usd`, `turns`, and `duration_ms`.
fn usage<'e>(ended: impl Iterator<Item = &'e Event>) -> String {
    let (mut cost, mut turns, mut ms, mut runs) = (0.0, 0, 0.0, 0);
    for e in ended {
        let usage = &e.data["usage"];
        cost += usage["cost_usd"].as_f64().unwrap_or_default();
        turns += usage["turns"].as_i64().unwrap_or_default();
        ms += usage["duration_ms"].as_f64().unwrap_or_default();
        runs += 1;
    }
    format!(
        "${cost:.2}, {turns} turns, {:.0} s, {runs} {}",
        ms / 1000.0,
        if runs == 1 { "run" } else { "runs" }
    )
}
