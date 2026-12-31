//! The page of a run: its reason, its times, its exit status, its usage, the report, the prompt,
//! and the transcript. Also the raw transcript, as plain text.

use super::html::Html;
use super::{Ui, transcript};
use crate::sandbox::redact;
use crate::session::{self, Run};
use crate::{Store, event, task};
use anyhow::Result;
use serde_json::Value;

/// The page of run `id`, or none if the run does not exist.
pub fn page(ui: &Ui, store: &Store, id: i64) -> Result<Option<String>> {
    let Some(run) = session::run(store, id)? else {
        return Ok(None);
    };
    let title = task::show(store, run.task)?.task.title;
    // The end of the run records its usage and the report.
    let filter = event::Filter {
        subject: Some(task::subject(run.task)),
        ..Default::default()
    };
    let ended = event::list(store, &filter)?
        .into_iter()
        .find(|e| e.kind == "run.ended" && e.data["run"] == id);
    let mut html = Html::new(&ui.token);
    html.raw("<table><tr><th>Task</th><td>");
    super::parts::task_link(&mut html, run.task, &title);
    html.raw("</td></tr><tr><th>Reason</th><td>")
        .text(&run.reason)
        .raw("</td></tr><tr><th>Started</th><td>")
        .text(&run.started_at)
        .raw("</td></tr><tr><th>Ended</th><td>")
        .text(
            run.ended_at
                .as_deref()
                .unwrap_or("Not yet: the run is running"),
        )
        .raw("</td></tr><tr><th>Exit status</th><td>")
        .text(&run.exit.map_or("None".to_string(), |e| e.to_string()))
        .raw("</td></tr><tr><th>Usage</th><td>")
        .text(&usage(
            ended.as_ref().map_or(&Value::Null, |e| &e.data["usage"]),
        ))
        .raw("</td></tr></table>\n<h2>Report</h2>\n<div class=\"text\">")
        .text(match &ended {
            Some(e) => e.data["report"].as_str().unwrap_or_default(),
            None => "None: the run has not ended.",
        })
        .raw("</div>\n<h2>Prompt</h2>\n<pre>")
        .text(&file(ui, &run, "prompt.md").unwrap_or("None: the run has no prompt file.".into()))
        .raw("</pre>\n<h2>Transcript</h2>\n<p>");
    html.link(
        &format!("/runs/{id}/transcript.jsonl"),
        "The raw JSON lines",
    )
    .raw("</p>\n");
    match file(ui, &run, "transcript.jsonl") {
        Some(text) => transcript::render(&mut html, &text),
        None => {
            html.raw("<p>None: the run has no transcript.</p>\n");
        }
    }
    Ok(Some(html.page(&format!("Run {id} of task {}", run.task))))
}

/// The raw transcript of run `id`, without the token, or none if the run or its transcript does
/// not exist.
pub fn raw_transcript(ui: &Ui, store: &Store, id: i64) -> Result<Option<String>> {
    Ok(session::run(store, id)?
        .and_then(|run| file(ui, &run, "transcript.jsonl"))
        .map(|text| redact(&text, &ui.token)))
}

/// A file in the directory of a run, if it exists.
fn file(ui: &Ui, run: &Run, name: &str) -> Option<String> {
    let path = ui.layout.run(run.task, run.id).join(name);
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The usage of a run, as the agent gives it: `cost_usd`, `turns`, and `duration_ms`.
fn usage(usage: &Value) -> String {
    if usage.is_null() {
        return "None".to_string();
    }
    let seconds = usage["duration_ms"].as_f64().unwrap_or_default() / 1000.0;
    format!(
        "${}, {} turns, {seconds:.0} s",
        usage["cost_usd"], usage["turns"]
    )
}
