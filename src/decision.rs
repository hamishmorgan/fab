//! Decisions: questions that a task asks the owner.

use crate::{Store, event, task};
use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::json;

/// A question, with options and a recommendation. It is open until it has an answer.
#[derive(Debug, Serialize)]
pub struct Decision {
    pub id: i64,
    /// The task that asked. Only this task waits for the answer.
    pub task: i64,
    /// `question`, or `approval`: the answer `merge` approves the commit `head`.
    pub kind: String,
    pub head: Option<String>,
    pub question: String,
    pub options: Vec<String>,
    pub recommendation: Option<String>,
    pub answer: Option<String>,
    pub created_at: String,
    pub answered_at: Option<String>,
    /// When the tick gave the answer to the builder, or used it.
    pub delivered_at: Option<String>,
    /// The actor that answered. An approval counts only when the owner answered it.
    pub answered_by: Option<String>,
}

/// The answer that approves the commit of an approval.
pub const APPROVE: &str = "merge";

/// The actor of the owner. The actor is a name that the caller gives, not a proof: the builder
/// cannot write the store, so it cannot approve, but an overseer must not use this name.
pub const OWNER: &str = "owner";

const COLUMNS: &str = "id, task, kind, head, question, options, recommendation, answer, created_at, \
     answered_at, delivered_at, answered_by";

/// Asks a question for a task.
pub fn ask(
    store: &mut Store,
    actor: &str,
    task: i64,
    question: &str,
    options: &[String],
    recommendation: Option<&str>,
) -> Result<Decision> {
    ask_kind(
        store,
        actor,
        task,
        "question",
        None,
        question,
        options,
        recommendation,
    )
}

/// Asks the owner to approve the commit `head` of the pull request of a task.
pub fn ask_approval(
    store: &mut Store,
    actor: &str,
    task: i64,
    head: &str,
    question: &str,
) -> Result<Decision> {
    let options = [
        APPROVE.to_string(),
        "any other answer: feedback for the builder".to_string(),
    ];
    ask_kind(
        store,
        actor,
        task,
        "approval",
        Some(head),
        question,
        &options,
        Some("merge: the gate asks only when the checks and the review passed on this commit"),
    )
}

#[allow(clippy::too_many_arguments)]
fn ask_kind(
    store: &mut Store,
    actor: &str,
    task: i64,
    kind: &str,
    head: Option<&str>,
    question: &str,
    options: &[String],
    recommendation: Option<&str>,
) -> Result<Decision> {
    store.change(|tx| {
        task::get_in(tx, task)?;
        tx.execute(
            "INSERT INTO decisions (task, kind, head, question, options, recommendation)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                task,
                kind,
                head,
                question,
                serde_json::to_string(options)?,
                recommendation
            ],
        )?;
        let decision = get_in(tx, tx.last_insert_rowid())?;
        event::record(
            tx,
            actor,
            "decision.asked",
            &subject(decision.id),
            &json!({"task": task, "kind": kind, "head": head, "question": question,
                    "options": options, "recommendation": recommendation}),
        )?;
        Ok(decision)
    })
}

/// Answers an open decision.
pub fn answer(store: &mut Store, actor: &str, id: i64, answer: &str) -> Result<Decision> {
    store.change(|tx| {
        if get_in(tx, id)?.answer.is_some() {
            bail!("decision {id} already has an answer");
        }
        tx.execute(
            "UPDATE decisions SET answer = ?2, answered_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), answered_by = ?3 WHERE id = ?1",
            params![id, answer, actor],
        )?;
        event::record(tx, actor, "decision.answered", &subject(id), &json!({"answer": answer}))?;
        get_in(tx, id)
    })
}

/// Records that the tick gave the answer of a decision to the builder, or used it.
pub(crate) fn deliver(store: &mut Store, actor: &str, id: i64) -> Result<()> {
    store.change(|tx| {
        tx.execute(
            "UPDATE decisions SET delivered_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            [id],
        )?;
        event::record(tx, actor, "decision.delivered", &subject(id), &json!({}))
    })
}

/// The decisions, oldest first: only the open ones, or all of them.
pub fn list(store: &Store, all: bool) -> Result<Vec<Decision>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM decisions WHERE ?1 OR answer IS NULL ORDER BY id"
    ))?;
    let rows = stmt.query_map([all], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The decisions that a task asked for, oldest first.
pub fn for_task(store: &Store, task: i64) -> Result<Vec<Decision>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM decisions WHERE task = ?1 ORDER BY id"
    ))?;
    let rows = stmt.query_map([task], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn subject(id: i64) -> String {
    format!("decision/{id}")
}

fn get_in(conn: &rusqlite::Connection, id: i64) -> Result<Decision> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM decisions WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .with_context(|| format!("decision {id} does not exist"))
}

fn from_row(row: &Row) -> rusqlite::Result<Decision> {
    let options: String = row.get(5)?;
    let options = serde_json::from_str(&options).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Decision {
        id: row.get(0)?,
        task: row.get(1)?,
        kind: row.get(2)?,
        head: row.get(3)?,
        question: row.get(4)?,
        options,
        recommendation: row.get(6)?,
        answer: row.get(7)?,
        created_at: row.get(8)?,
        answered_at: row.get(9)?,
        delivered_at: row.get(10)?,
        answered_by: row.get(11)?,
    })
}
