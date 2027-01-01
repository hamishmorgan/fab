//! Waits: a task waits for other tasks. The tick takes no step for a task while a task that it
//! waits for is open. A task that is done or dropped no longer blocks.

use crate::{Store, event, task, task::Task};
use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, params};
use serde_json::json;

/// Makes the open task `task` wait for each task in `after`.
pub fn add(store: &mut Store, actor: &str, task: i64, after: &[i64]) -> Result<Task> {
    change(store, actor, task, after, "task.waited", insert_in)
}

/// Ends the waits of the open task `task` for each task in `after`.
pub fn remove(store: &mut Store, actor: &str, task: i64, after: &[i64]) -> Result<Task> {
    change(
        store,
        actor,
        task,
        after,
        "task.unwaited",
        |tx, task, after| {
            let removed = tx.execute(
                "DELETE FROM waits WHERE task = ?1 AND after = ?2",
                params![task, after],
            )?;
            ensure!(removed == 1, "task {task} does not wait for task {after}");
            Ok(())
        },
    )
}

fn change(
    store: &mut Store,
    actor: &str,
    task: i64,
    after: &[i64],
    kind: &str,
    each: impl Fn(&Connection, i64, i64) -> Result<()>,
) -> Result<Task> {
    store.change(|tx| {
        if task::get_in(tx, task)?.state != "open" {
            bail!("task {task} is not open");
        }
        for &a in after {
            each(tx, task, a)?;
            event::record(tx, actor, kind, &task::subject(task), &json!({"after": a}))?;
        }
        task::get_in(tx, task)
    })
}

/// Makes `task` wait for `after`. Refuses a task that does not exist, a wait that exists, and a
/// wait that makes a cycle, which includes a wait of a task for itself.
pub(crate) fn insert_in(conn: &Connection, task: i64, after: i64) -> Result<()> {
    task::get_in(conn, after)?;
    ensure!(task != after, "task {task} cannot wait for itself");
    // The tasks that `after` waits for, directly or through other tasks.
    let cycle: bool = conn.query_row(
        "WITH RECURSIVE reach (id) AS (
           SELECT ?1 UNION SELECT waits.after FROM waits JOIN reach ON waits.task = reach.id)
         SELECT EXISTS (SELECT 1 FROM reach WHERE id = ?2)",
        params![after, task],
        |row| row.get(0),
    )?;
    ensure!(
        !cycle,
        "task {after} waits for task {task}, so a wait of task {task} for task {after} makes a cycle"
    );
    let added = conn.execute(
        "INSERT OR IGNORE INTO waits (task, after) VALUES (?1, ?2)",
        params![task, after],
    )?;
    ensure!(added == 1, "task {task} already waits for task {after}");
    Ok(())
}
