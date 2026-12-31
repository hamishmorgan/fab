//! Tasks: jobs for agents.

use crate::{Store, decision, decision::Decision, event, wait};
use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Row, Transaction, params};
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
    /// The routine that added the task.
    pub routine: Option<i64>,
    /// The tasks that this task waits for, done or not.
    pub after: Vec<i64>,
    /// The task is open, and waits for a task that is open. The tick takes no step for it.
    pub waiting: bool,
}

/// A task, and the decisions that it asked for.
#[derive(Debug, Serialize)]
pub struct Details {
    pub task: Task,
    pub decisions: Vec<Decision>,
}

/// Which tasks to list.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum States {
    Open,
    Done,
    All,
}

/// The columns of a task, from the table `tasks`, and its waits.
const COLUMNS: &str = "id, parent, title, body, state, created_at, routine,
     (SELECT json_group_array(after) FROM
       (SELECT after FROM waits WHERE waits.task = tasks.id ORDER BY after)),
     state = 'open' AND EXISTS (SELECT 1 FROM waits JOIN tasks AS t ON t.id = waits.after
       WHERE waits.task = tasks.id AND t.state = 'open')";

/// Adds an open task that waits for the tasks in `after`.
pub fn add(
    store: &mut Store,
    actor: &str,
    title: &str,
    body: &str,
    parent: Option<i64>,
    after: &[i64],
) -> Result<Task> {
    store.change(|tx| {
        if let Some(parent) = parent {
            get_in(tx, parent)?;
        }
        insert(tx, actor, title, body, parent, after, None)
    })
}

/// Adds an open task that waits for the tasks in `after`, in a transaction. A task from a routine
/// gives the routine.
pub(crate) fn insert(
    tx: &Transaction,
    actor: &str,
    title: &str,
    body: &str,
    parent: Option<i64>,
    after: &[i64],
    routine: Option<i64>,
) -> Result<Task> {
    tx.execute(
        "INSERT INTO tasks (parent, title, body, routine) VALUES (?1, ?2, ?3, ?4)",
        params![parent, title, body, routine],
    )?;
    let id = tx.last_insert_rowid();
    for &a in after {
        wait::insert_in(tx, id, a)?;
    }
    let task = get_in(tx, id)?;
    let mut data = json!({"title": title, "body": body, "parent": parent, "after": after});
    if let Some(routine) = routine {
        data["routine"] = json!(routine);
    }
    event::record(tx, actor, "task.added", &subject(task.id), &data)?;
    Ok(task)
}

/// Marks an open task as done.
pub fn done(store: &mut Store, actor: &str, id: i64) -> Result<Task> {
    store.change(|tx| {
        if get_in(tx, id)?.state != "open" {
            bail!("task {id} is not open");
        }
        done_in(tx, actor, id)?;
        get_in(tx, id)
    })
}

/// Marks a task as done in a transaction.
pub(crate) fn done_in(tx: &Transaction, actor: &str, id: i64) -> Result<()> {
    tx.execute("UPDATE tasks SET state = 'done' WHERE id = ?1", [id])?;
    event::record(tx, actor, "task.done", &subject(id), &json!({}))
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

/// Shows a task.
pub fn show(store: &Store, id: i64) -> Result<Details> {
    Ok(Details {
        task: get_in(store.conn(), id)?,
        decisions: decision::for_task(store, id)?,
    })
}

pub(crate) fn subject(id: i64) -> String {
    format!("task/{id}")
}

pub(crate) fn get_in(conn: &rusqlite::Connection, id: i64) -> Result<Task> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM tasks WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .with_context(|| format!("task {id} does not exist"))
}

fn from_row(row: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        parent: row.get(1)?,
        title: row.get(2)?,
        body: row.get(3)?,
        state: row.get(4)?,
        created_at: row.get(5)?,
        routine: row.get(6)?,
        after: serde_json::from_str(&row.get::<_, String>(7)?).unwrap_or_default(),
        waiting: row.get(8)?,
    })
}
