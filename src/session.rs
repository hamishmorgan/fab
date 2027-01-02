//! Sessions: the agent session that builds a task, its pull request, and its runs.

use crate::limits::Limit;
use crate::{Store, event, task};
use anyhow::Result;
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::json;

/// The agent session that builds a task. Each run starts or resumes it, so the builder keeps its
/// context from the first run to the merge.
#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub task: i64,
    /// The id of the agent session, for a resume.
    pub agent_session: String,
    pub pr: Option<i64>,
    /// The commit of the pull request that the builder last got feedback about.
    pub fed_head: Option<String>,
    /// The commit that the tick last asked the owner about.
    pub asked_head: Option<String>,
}

/// A field of a session that the tick sets.
#[derive(Debug, Clone, Copy)]
pub enum Field {
    Pr,
    FedHead,
    AskedHead,
}

impl Field {
    fn column(self) -> &'static str {
        match self {
            Field::Pr => "pr",
            Field::FedHead => "fed_head",
            Field::AskedHead => "asked_head",
        }
    }
}

/// One start or resume of the agent session of a task.
#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub id: i64,
    pub task: i64,
    /// Why the run started, for example `start`, `fix-checks`, or `answer`.
    pub reason: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    /// The exit status of the agent. A run that the host lost has no status.
    pub exit: Option<i64>,
}

const SESSION: &str = "task, agent_session, pr, fed_head, asked_head";
const RUN: &str = "id, task, reason, started_at, ended_at, exit";

/// The session of a task, if it has one.
pub fn get(store: &Store, task: i64) -> Result<Option<Session>> {
    Ok(store
        .conn()
        .query_row(
            &format!("SELECT {SESSION} FROM sessions WHERE task = ?1"),
            [task],
            session_from_row,
        )
        .optional()?)
}

/// Makes the session of a task.
pub fn create(store: &mut Store, actor: &str, task: i64, agent_session: &str) -> Result<Session> {
    store.change(|tx| {
        task::get_in(tx, task)?;
        tx.execute(
            "INSERT INTO sessions (task, agent_session) VALUES (?1, ?2)",
            params![task, agent_session],
        )?;
        event::record(
            tx,
            actor,
            "session.created",
            &task::subject(task),
            &json!({"agent_session": agent_session}),
        )?;
        Ok(())
    })?;
    Ok(get(store, task)?.expect("the session exists"))
}

/// Sets a field of the session of a task.
pub fn set(store: &mut Store, actor: &str, task: i64, field: Field, value: &str) -> Result<()> {
    store.change(|tx| {
        let column = field.column();
        tx.execute(
            &format!("UPDATE sessions SET {column} = ?2 WHERE task = ?1"),
            params![task, value],
        )?;
        event::record(
            tx,
            actor,
            "session.set",
            &task::subject(task),
            &json!({"field": column, "value": value}),
        )
    })
}

/// Forgets the pull request of a task, so that the next commits of its builder open a new one.
pub fn forget_pr(store: &mut Store, actor: &str, task: i64) -> Result<()> {
    store.change(|tx| {
        tx.execute("UPDATE sessions SET pr = NULL WHERE task = ?1", [task])?;
        event::record(
            tx,
            actor,
            "session.pr_forgotten",
            &task::subject(task),
            &json!({}),
        )
    })
}

/// Records the start of a run.
pub fn start_run(store: &mut Store, actor: &str, task: i64, reason: &str) -> Result<Run> {
    store.change(|tx| {
        tx.execute(
            "INSERT INTO runs (task, reason) VALUES (?1, ?2)",
            params![task, reason],
        )?;
        let id = tx.last_insert_rowid();
        event::record(
            tx,
            actor,
            "run.started",
            &task::subject(task),
            &json!({"run": id, "reason": reason}),
        )?;
        Ok(tx.query_row(
            &format!("SELECT {RUN} FROM runs WHERE id = ?1"),
            [id],
            run_from_row,
        )?)
    })
}

/// Records the end of a run, with the exit status of the agent, or none if the host lost it, the
/// usage of the run, which gives its cost, the newest state of each usage limit of the subscription
/// that the run read, and the report of the builder.
pub fn end_run(
    store: &mut Store,
    actor: &str,
    run: &Run,
    exit: Option<i64>,
    usage: &serde_json::Value,
    limits: &[Limit],
    report: &str,
) -> Result<()> {
    store.change(|tx| {
        tx.execute(
            "UPDATE runs SET ended_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), exit = ?2 WHERE id = ?1",
            params![run.id, exit],
        )?;
        event::record(
            tx,
            actor,
            "run.ended",
            &task::subject(run.task),
            &json!({"run": run.id, "exit": exit, "usage": usage, "limits": limits, "report": report}),
        )
    })
}

/// The runs that have not ended, oldest first.
pub fn open_runs(store: &Store) -> Result<Vec<Run>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {RUN} FROM runs WHERE ended_at IS NULL ORDER BY id"
    ))?;
    let rows = stmt.query_map([], run_from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The runs of a task, oldest first.
pub fn runs(store: &Store, task: i64) -> Result<Vec<Run>> {
    list_runs(store, Some(task))
}

/// The runs of a task, or all runs, oldest first.
pub fn list_runs(store: &Store, task: Option<i64>) -> Result<Vec<Run>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {RUN} FROM runs WHERE ?1 IS NULL OR task = ?1 ORDER BY id"
    ))?;
    let rows = stmt.query_map([task], run_from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A run, if it exists.
pub fn run(store: &Store, id: i64) -> Result<Option<Run>> {
    Ok(store
        .conn()
        .query_row(
            &format!("SELECT {RUN} FROM runs WHERE id = ?1"),
            [id],
            run_from_row,
        )
        .optional()?)
}

fn session_from_row(row: &Row) -> rusqlite::Result<Session> {
    Ok(Session {
        task: row.get(0)?,
        agent_session: row.get(1)?,
        pr: row.get(2)?,
        fed_head: row.get(3)?,
        asked_head: row.get(4)?,
    })
}

fn run_from_row(row: &Row) -> rusqlite::Result<Run> {
    Ok(Run {
        id: row.get(0)?,
        task: row.get(1)?,
        reason: row.get(2)?,
        started_at: row.get(3)?,
        ended_at: row.get(4)?,
        exit: row.get(5)?,
    })
}
