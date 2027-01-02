//! Routines: templates for tasks that the tick adds by itself, on a schedule or on an event.
//!
//! A routine does not add a task while the last task that it added is open, and the routine of an
//! objective does not add a task while any assessment of the objective is open. A routine of an
//! objective fires on its schedule, and when the last assessment of the objective added tasks and
//! they are all done or dropped; its event trigger does not fire. The owner and overseers manage
//! routines with the command `fab`. A builder only adds tasks.

use crate::{Store, event, task, task::Task};
use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use serde::Serialize;
use serde_json::json;

/// A template for a task, and the trigger that adds it.
#[derive(Debug, Serialize)]
pub struct Routine {
    pub id: i64,
    /// The title of each task that the routine adds.
    pub title: String,
    /// The body of each task that the routine adds.
    pub body: String,
    /// A schedule: the routine fires every this number of seconds.
    pub every: Option<i64>,
    /// An event trigger: the routine fires once for each new event of this kind.
    pub event: Option<String>,
    /// `active` or `stopped`.
    pub state: String,
    /// The time of the tick that last fired the schedule, in seconds since 1970.
    pub fired_at: Option<i64>,
    /// The id of the newest event that the event trigger took or skipped.
    pub seen: i64,
    pub created_at: String,
    /// The objective that the tasks of the routine assess.
    pub objective: Option<i64>,
}

/// What fires a routine.
#[derive(Debug, Clone)]
pub enum Trigger {
    /// Every this number of seconds.
    Every(u64),
    /// Once for each new event of this kind.
    Event(String),
}

/// A routine, and the tasks that it added.
#[derive(Debug, Serialize)]
pub struct Details {
    pub routine: Routine,
    pub tasks: Vec<Task>,
}

const COLUMNS: &str = "id, title, body, every, event, state, fired_at, seen, created_at, objective";

/// Reads an interval in a short form, such as `90s`, `30m`, `6h`, or `1d`, as seconds.
pub fn parse_every(text: &str) -> Result<u64> {
    let bad = || format!("{text:?} is not an interval such as 30m, 6h, or 1d");
    let unit = text.chars().last().with_context(bad)?;
    let scale = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => bail!(bad()),
    };
    let count: u64 = text[..text.len() - 1].parse().ok().with_context(bad)?;
    anyhow::ensure!(count > 0, bad());
    count.checked_mul(scale).with_context(bad)
}

/// Adds an active routine. An event trigger takes only the events that come after it.
pub fn add(
    store: &mut Store,
    actor: &str,
    title: &str,
    body: &str,
    trigger: &Trigger,
) -> Result<Routine> {
    store.change(|tx| insert(tx, actor, title, body, trigger, None))
}

/// Adds an active routine in a transaction. The routine of an objective gives the objective.
pub(crate) fn insert(
    tx: &Transaction,
    actor: &str,
    title: &str,
    body: &str,
    trigger: &Trigger,
    objective: Option<i64>,
) -> Result<Routine> {
    let (every, kind) = match trigger {
        Trigger::Every(seconds) => (Some(i64::try_from(*seconds)?), None),
        Trigger::Event(kind) => (None, Some(kind.as_str())),
    };
    tx.execute(
        "INSERT INTO routines (title, body, every, event, objective) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![title, body, every, kind, objective],
    )?;
    let id = tx.last_insert_rowid();
    let mut data = json!({"title": title, "body": body, "every": every, "event": kind});
    if let Some(objective) = objective {
        data["objective"] = json!(objective);
    }
    event::record(tx, actor, "routine.added", &subject(id), &data)?;
    skip_old_events(tx, id)?;
    get_in(tx, id)
}

/// The routines, oldest first.
pub fn list(store: &Store) -> Result<Vec<Routine>> {
    let mut stmt = store
        .conn()
        .prepare(&format!("SELECT {COLUMNS} FROM routines ORDER BY id"))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Shows a routine and the tasks that it added.
pub fn show(store: &Store, id: i64) -> Result<Details> {
    let routine = get_in(store.conn(), id)?;
    let tasks = task::list(store, task::States::All)?
        .into_iter()
        .filter(|t| t.routine == Some(id))
        .collect();
    Ok(Details { routine, tasks })
}

/// Stops an active routine: it does not fire until it starts again.
pub fn stop(store: &mut Store, actor: &str, id: i64) -> Result<Routine> {
    store.change(|tx| {
        if get_in(tx, id)?.state != "active" {
            bail!("routine {id} is not active");
        }
        stop_in(tx, actor, id)?;
        get_in(tx, id)
    })
}

/// Stops a routine in a transaction.
pub(crate) fn stop_in(tx: &Transaction, actor: &str, id: i64) -> Result<()> {
    tx.execute("UPDATE routines SET state = 'stopped' WHERE id = ?1", [id])?;
    event::record(tx, actor, "routine.stopped", &subject(id), &json!({}))
}

/// Starts a stopped routine again. An event trigger skips the events from while it was stopped.
/// The routine of a retired objective does not start.
pub fn start(store: &mut Store, actor: &str, id: i64) -> Result<Routine> {
    store.change(|tx| {
        let routine = get_in(tx, id)?;
        if routine.state != "stopped" {
            bail!("routine {id} is not stopped");
        }
        if let Some(objective) = routine.objective
            && crate::objective::get_in(tx, objective)?
                .retired_at
                .is_some()
        {
            bail!("routine {id} assesses objective {objective}, which is retired");
        }
        tx.execute("UPDATE routines SET state = 'active' WHERE id = ?1", [id])?;
        event::record(tx, actor, "routine.started", &subject(id), &json!({}))?;
        skip_old_events(tx, id)?;
        get_in(tx, id)
    })
}

/// Fires each active routine that is due, at the time `now` of the tick, and gives the tasks that
/// the routines added.
pub(crate) fn fire(store: &mut Store, now: u64) -> Result<Vec<i64>> {
    let now = i64::try_from(now)?;
    let mut added = Vec::new();
    for id in list(store)?.iter().map(|r| r.id) {
        let task = store.change(|tx| {
            // Read the routine in the transaction, so that a change at the same time counts.
            let routine = get_in(tx, id)?;
            if routine.state != "active" || task_is_open(tx, &routine)? {
                return Ok(None);
            }
            // An objective is assessed only on a schedule and when the tasks of its last
            // assessment are done, so the event trigger of its routine does not fire.
            let takes_trigger = routine.objective.is_none() || routine.every.is_some();
            let trigger = if takes_trigger {
                triggered(tx, &routine, now)?
            } else {
                None
            };
            let data = match trigger {
                Some(data) => Some(data),
                None => routine
                    .objective
                    .map(|objective| crate::objective::work_is_done(tx, objective))
                    .transpose()?
                    .flatten()
                    .map(|assessment| json!({"assessment": assessment})),
            };
            let Some(mut data) = data else {
                return Ok(None);
            };
            let actor = subject(routine.id);
            let task = task::insert(
                tx,
                &actor,
                &routine.title,
                &routine.body,
                None,
                &[],
                Some(routine.id),
                None,
            )?;
            data["task"] = json!(task.id);
            event::record(tx, &actor, "routine.fired", &subject(routine.id), &data)?;
            Ok(Some(task.id))
        })?;
        added.extend(task);
    }
    Ok(added)
}

/// Takes the trigger of a routine when it is due, and gives the data of the fire.
fn triggered(tx: &Transaction, routine: &Routine, now: i64) -> Result<Option<serde_json::Value>> {
    match (routine.every, &routine.event) {
        (Some(every), _) => {
            // A missed schedule fires once, and its next interval counts from this fire. A next
            // fire past the end of time never comes.
            let waits = |at: i64| at.checked_add(every).is_none_or(|due| now < due);
            if routine.fired_at.is_some_and(waits) {
                return Ok(None);
            }
            tx.execute(
                "UPDATE routines SET fired_at = ?1 WHERE id = ?2",
                params![now, routine.id],
            )?;
            Ok(Some(json!({"at": now})))
        }
        (None, Some(kind)) => {
            let Some(event) = next_event(tx, kind, routine.seen)? else {
                return Ok(None);
            };
            tx.execute(
                "UPDATE routines SET seen = ?1 WHERE id = ?2",
                params![event, routine.id],
            )?;
            Ok(Some(json!({"event": event})))
        }
        (None, None) => bail!("routine {} has no trigger", routine.id),
    }
}

/// Whether the last task of the routine is open, or, for the routine of an objective, any
/// assessment of the objective.
fn task_is_open(tx: &Transaction, routine: &Routine) -> Result<bool> {
    Ok(match routine.objective {
        Some(objective) => tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tasks t JOIN routines r ON t.routine = r.id
             WHERE r.objective = ?1 AND t.state = 'open')",
            [objective],
            |row| row.get(0),
        )?,
        None => tx
            .query_row(
                "SELECT state = 'open' FROM tasks WHERE routine = ?1 ORDER BY id DESC LIMIT 1",
                [routine.id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(false),
    })
}

/// The id of the oldest event of `kind` after the event `seen`.
fn next_event(tx: &Transaction, kind: &str, seen: i64) -> Result<Option<i64>> {
    Ok(tx.query_row(
        "SELECT min(id) FROM events WHERE kind = ?1 AND id > ?2",
        params![kind, seen],
        |row| row.get(0),
    )?)
}

/// The subject of the events of a routine, and the actor of the tasks that it adds.
pub(crate) fn subject(id: i64) -> String {
    format!("routine/{id}")
}

fn skip_old_events(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE routines SET seen = (SELECT coalesce(max(id), 0) FROM events) WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

fn get_in(conn: &rusqlite::Connection, id: i64) -> Result<Routine> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM routines WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .with_context(|| format!("routine {id} does not exist"))
}

fn from_row(row: &Row) -> rusqlite::Result<Routine> {
    Ok(Routine {
        id: row.get(0)?,
        title: row.get(1)?,
        body: row.get(2)?,
        every: row.get(3)?,
        event: row.get(4)?,
        state: row.get(5)?,
        fired_at: row.get(6)?,
        seen: row.get(7)?,
        created_at: row.get(8)?,
        objective: row.get(9)?,
    })
}

#[cfg(test)]
mod tests;
