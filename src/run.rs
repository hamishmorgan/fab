//! The record of one run, as the command `fab` and the UI show it: the run, its usage, its report,
//! and the files of its directory. It only reads.

use crate::event::{self, Event};
use crate::layout::Layout;
use crate::sandbox::redact;
use crate::session::{self, Run};
use crate::{Store, task};
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;

/// A run, with its usage and its report, and the files that the caller asked for.
#[derive(Debug, Serialize)]
pub struct Details {
    #[serde(flatten)]
    pub run: Run,
    /// The usage of the run, as the agent gives it, or null if the run has not ended.
    pub usage: Value,
    /// The report of the builder, or none if the run has not ended.
    pub report: Option<String>,
    /// The prompt, without the token of the agent, if the caller asked for it. It is null if the
    /// run has no prompt file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<Option<String>>,
    /// The transcript, as for the prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript: Option<Option<String>>,
}

/// The files of a run to show.
#[derive(Debug, Default, Clone, Copy)]
pub struct Files {
    pub prompt: bool,
    pub transcript: bool,
}

/// The run `id`, with the files in `files`, with `token` removed from them.
pub fn show(store: &Store, layout: &Layout, id: i64, files: Files, token: &str) -> Result<Details> {
    let run = session::run(store, id)?.with_context(|| format!("run {id} does not exist"))?;
    let ended = ended(store, &run)?;
    let read = |wanted: bool, name: &str| {
        wanted.then(|| file(layout, &run, name).map(|text| redact(&text, token)))
    };
    Ok(Details {
        usage: ended
            .as_ref()
            .map_or(Value::Null, |e| e.data["usage"].clone()),
        report: ended.map(|e| e.data["report"].as_str().unwrap_or_default().to_string()),
        prompt: read(files.prompt, "prompt.md"),
        transcript: read(files.transcript, "transcript.jsonl"),
        run,
    })
}

/// The event `run.ended` of a run, which records its usage and its report, if the run has ended.
pub fn ended(store: &Store, run: &Run) -> Result<Option<Event>> {
    let filter = event::Filter {
        subject: Some(task::subject(run.task)),
        kind: Some("run.ended".into()),
        ..Default::default()
    };
    Ok(event::list(store, &filter)?
        .into_iter()
        .find(|e| e.data["run"] == run.id))
}

/// A file in the directory of a run, if it exists, with the token of the agent in it.
pub fn file(layout: &Layout, run: &Run, name: &str) -> Option<String> {
    let bytes = std::fs::read(layout.run(run.task, run.id).join(name)).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
