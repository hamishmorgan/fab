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
#[derive(Debug, Default)]
pub struct Filter {
    pub subject: Option<String>,
    /// Only events of this kind, for example `run.limited`.
    pub kind: Option<String>,
    /// Only events with a larger id. A reader that polls gives the last id it read.
    pub after: Option<i64>,
    /// Only events with a smaller id. A reader that pages back gives the oldest id it read.
    pub before: Option<i64>,
    /// At most this number of events: the newest that match.
    pub limit: Option<u32>,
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
         WHERE (?1 IS NULL OR subject = ?1) AND (?5 IS NULL OR kind = ?5)
         AND id > coalesce(?2, 0) AND (?3 IS NULL OR id < ?3) ORDER BY id DESC LIMIT coalesce(?4, -1)",
    )?;
    let params = params![
        filter.subject,
        filter.after,
        filter.before,
        filter.limit,
        filter.kind
    ];
    let mut events = stmt
        .query_map(params, from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    // The query reads newest first, so that the limit keeps the newest.
    events.reverse();
    Ok(events)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with_tasks(n: usize) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        for i in 0..n {
            crate::task::add(&mut store, "tester", &format!("Task {i}"), "", None, &[]).unwrap();
        }
        (dir, store)
    }

    fn ids(store: &Store, filter: &Filter) -> Vec<i64> {
        list(store, filter).unwrap().iter().map(|e| e.id).collect()
    }

    #[test]
    fn a_limit_keeps_the_newest_events_oldest_first() {
        let (_dir, store) = store_with_tasks(5);
        let filter = Filter {
            limit: Some(2),
            ..Filter::default()
        };
        assert_eq!(ids(&store, &filter), vec![4, 5]);
    }

    #[test]
    fn before_keeps_only_events_with_a_smaller_id() {
        let (_dir, store) = store_with_tasks(5);
        let filter = Filter {
            before: Some(4),
            limit: Some(2),
            ..Filter::default()
        };
        assert_eq!(ids(&store, &filter), vec![2, 3]);
    }
}
