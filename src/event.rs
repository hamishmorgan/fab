//! Events: the permanent record of each change to the store.

use crate::Store;
use anyhow::Result;
use rusqlite::{Row, Transaction, params};
use serde::Serialize;
use serde_json::Value;

/// One thing that happened.
#[derive(Debug, Serialize)]
pub struct Event {
    pub id: i64,
    pub at: String,
    /// Who made the change, for example the owner, or an overseer agent.
    pub actor: String,
    /// What happened, for example `task.added`.
    pub kind: String,
    /// The record that changed, for example `task/1`.
    pub subject: String,
    pub data: Value,
}

/// Which events to read.
#[derive(Debug)]
pub struct Filter {
    pub subject: Option<String>,
    /// Only events with a larger id. A reader that polls gives the last id it read.
    pub after: Option<i64>,
}

/// Records an event, in the transaction of the change that it describes.
pub(crate) fn record(
    tx: &Transaction,
    actor: &str,
    kind: &str,
    subject: &str,
    data: &Value,
) -> Result<()> {
    tx.execute(
        "INSERT INTO events (actor, kind, subject, data) VALUES (?1, ?2, ?3, ?4)",
        params![actor, kind, subject, data.to_string()],
    )?;
    Ok(())
}

/// The events that match `filter`, oldest first.
pub fn list(store: &Store, filter: &Filter) -> Result<Vec<Event>> {
    let mut stmt = store.conn().prepare(
        "SELECT id, at, actor, kind, subject, data FROM events
         WHERE (?1 IS NULL OR subject = ?1) AND id > coalesce(?2, 0) ORDER BY id",
    )?;
    let rows = stmt.query_map(params![filter.subject, filter.after], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn from_row(row: &Row) -> rusqlite::Result<Event> {
    let data: String = row.get(5)?;
    Ok(Event {
        id: row.get(0)?,
        at: row.get(1)?,
        actor: row.get(2)?,
        kind: row.get(3)?,
        subject: row.get(4)?,
        data: serde_json::from_str(&data).unwrap_or(Value::String(data)),
    })
}

/// Records an event that describes no change to the store, for example a change on the forge.
pub(crate) fn record_change(
    store: &mut Store,
    actor: &str,
    kind: &str,
    subject: &str,
    data: &Value,
) -> Result<()> {
    store.change(|tx| record(tx, actor, kind, subject, data))
}
