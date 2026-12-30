//! Tasks: jobs for agents.

use crate::{Store, decision, decision::Decision, event};
use anyhow::{Result, bail};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::json;

/// One job for an agent.
#[derive(Debug, Serialize)]
pub struct Task {
    pub id: i64,
    /// The task that this task is part of.
    pub parent: Option<i64>,
    pub title: String,
    /// The goal of the task, and what the agent needs to know.
    pub body: String,
    /// `open` or `done`.
    pub state: String,
    pub created_at: String,
}

/// A task, and the decisions that it asked for.
#[derive(Debug, Serialize)]
pub struct Details {
    pub task: Task,
    pub decisions: Vec<Decision>,
}

/// Which tasks to list.
#[derive(Debug, Clone, Copy)]
pub enum States {
    Open,
    Done,
    All,
}

const COLUMNS: &str = "id, parent, title, body, state, created_at";

/// Adds an open task.
pub fn add(
    store: &mut Store,
    actor: &str,
    title: &str,
    body: &str,
    parent: Option<i64>,
) -> Result<Task> {
    store.change(|tx| {
        if let Some(parent) = parent {
            get_in(tx, parent)?;
        }
        tx.execute(
            "INSERT INTO tasks (parent, title, body) VALUES (?1, ?2, ?3)",
            params![parent, title, body],
        )?;
        let task = get_in(tx, tx.last_insert_rowid())?;
        event::record(
            tx,
            actor,
            "task.added",
            &subject(task.id),
            &json!({"title": title, "parent": parent}),
        )?;
        Ok(task)
    })
}

/// Marks an open task as done.
pub fn done(store: &mut Store, actor: &str, id: i64) -> Result<Task> {
    store.change(|tx| {
        if get_in(tx, id)?.state != "open" {
            bail!("task {id} is not open");
        }
        tx.execute("UPDATE tasks SET state = 'done' WHERE id = ?1", [id])?;
        event::record(tx, actor, "task.done", &subject(id), &json!({}))?;
        get_in(tx, id)
    })
}

/// The tasks in `states`, oldest first.
pub fn list(store: &Store, states: States) -> Result<Vec<Task>> {
    let state = match states {
        States::Open => Some("open"),
        States::Done => Some("done"),
        States::All => None,
    };
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM tasks WHERE ?1 IS NULL OR state = ?1 ORDER BY id"
    ))?;
    let rows = stmt.query_map([state], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A task, and the decisions that it asked for.
pub fn show(store: &Store, id: i64) -> Result<Details> {
    Ok(Details {
        task: get_in(store.conn(), id)?,
        decisions: decision::for_task(store, id)?,
    })
}

/// The name of a task in events.
pub(crate) fn subject(id: i64) -> String {
    format!("task/{id}")
}

pub(crate) fn get_in(conn: &rusqlite::Connection, id: i64) -> Result<Task> {
    match conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM tasks WHERE id = ?1"),
            [id],
            from_row,
        )
        .optional()?
    {
        Some(task) => Ok(task),
        None => bail!("task {id} does not exist"),
    }
}

fn from_row(row: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        parent: row.get(1)?,
        title: row.get(2)?,
        body: row.get(3)?,
        state: row.get(4)?,
        created_at: row.get(5)?,
    })
}
