//! The store: one SQLite file that holds the records of the fab.

use anyhow::{Context, Result};
use rusqlite::{Connection, Transaction};
use std::path::Path;
use std::time::Duration;

/// The schema, one step for each version. A store at version `n` has the first `n` steps. Add a
/// step to change the schema; never change a step that exists, because stores already have it.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE tasks (
  id INTEGER PRIMARY KEY,
  parent INTEGER REFERENCES tasks (id),
  title TEXT NOT NULL,
  body TEXT NOT NULL DEFAULT '',
  state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done')),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE TABLE decisions (
  id INTEGER PRIMARY KEY,
  task INTEGER NOT NULL REFERENCES tasks (id),
  question TEXT NOT NULL,
  options TEXT NOT NULL DEFAULT '[]',
  recommendation TEXT,
  answer TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  answered_at TEXT
);
CREATE TABLE events (
  id INTEGER PRIMARY KEY,
  at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  actor TEXT NOT NULL,
  kind TEXT NOT NULL,
  subject TEXT NOT NULL,
  data TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX events_subject ON events (subject, id);
-- Events are the receipts of the fab, so the store refuses to change or delete them. This stops
-- mistakes, not a person who edits the file directly.
CREATE TRIGGER events_no_update BEFORE UPDATE ON events
  BEGIN SELECT RAISE(ABORT, 'events cannot be changed'); END;
CREATE TRIGGER events_no_delete BEFORE DELETE ON events
  BEGIN SELECT RAISE(ABORT, 'events cannot be deleted'); END;
"#,
    r#"
-- An approval is a decision that the owner answers with 'merge' to approve one commit. The answer
-- to any other decision goes to the builder.
ALTER TABLE decisions ADD COLUMN kind TEXT NOT NULL DEFAULT 'question'
  CHECK (kind IN ('question', 'approval'));
-- The commit that the decision is about, for an approval.
ALTER TABLE decisions ADD COLUMN head TEXT;
-- The actor that answered.
ALTER TABLE decisions ADD COLUMN answered_by TEXT;
-- When the tick gave the answer to the builder, or used it.
ALTER TABLE decisions ADD COLUMN delivered_at TEXT;
-- The agent session that builds a task, and its pull request.
CREATE TABLE sessions (
  task INTEGER PRIMARY KEY REFERENCES tasks (id),
  agent_session TEXT NOT NULL,
  pr INTEGER,
  -- The commit of the pull request that the builder last got feedback about.
  fed_head TEXT,
  -- The commit that the owner approved.
  approved_head TEXT,
  -- The commit that the tick last asked the owner about.
  asked_head TEXT
);
-- One run of the builder: one start or resume of its agent session.
CREATE TABLE runs (
  id INTEGER PRIMARY KEY,
  task INTEGER NOT NULL REFERENCES tasks (id),
  reason TEXT NOT NULL,
  started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  ended_at TEXT,
  exit INTEGER
);
CREATE INDEX runs_open ON runs (ended_at);
"#,
];

/// An open store.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens the store at `path`, makes it if it does not exist, and brings its schema to the
    /// newest version.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("cannot make {}", dir.display()))?;
        }
        let mut conn =
            Connection::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        // Several processes can use the store at the same time, for example parallel `fab` commands.
        conn.busy_timeout(Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut conn)?;
        Ok(Store { conn })
    }

    /// Runs `change` in one transaction. If `change` fails, nothing changes.
    pub(crate) fn change<T>(
        &mut self,
        change: impl FnOnce(&Transaction) -> Result<T>,
    ) -> Result<T> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let value = change(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }
}

fn migrate(conn: &mut Connection) -> Result<()> {
    // Most opens find the newest schema. They only read, so that a read does not wait for a writer.
    if schema_version(conn)? == MIGRATIONS.len() {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // Read the version again: another process can migrate the store before this one gets the lock.
    let version = schema_version(&tx)?;
    anyhow::ensure!(
        version <= MIGRATIONS.len(),
        "the store has schema version {version}, which is newer than this fab knows"
    );
    for step in &MIGRATIONS[version..] {
        tx.execute_batch(step)?;
    }
    tx.pragma_update(None, "user_version", i64::try_from(MIGRATIONS.len())?)?;
    tx.commit()?;
    Ok(())
}

fn schema_version(conn: &Connection) -> Result<usize> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(usize::try_from(version)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_that_fails_after_a_write_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        let result: Result<()> = store.change(|tx| {
            tx.execute("INSERT INTO tasks (title) VALUES ('One')", [])?;
            crate::event::record(tx, "tester", "task.added", "task/1", &serde_json::json!({}))?;
            anyhow::bail!("the change fails after it writes")
        });
        assert!(result.is_err());
        let count = |table: &str| -> i64 {
            store
                .conn()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        assert_eq!(count("tasks"), 0);
        assert_eq!(count("events"), 0);
    }
}
