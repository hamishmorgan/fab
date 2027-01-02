//! The store: one SQLite file that holds the records of the fab.

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, Transaction};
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
-- A notice: its answer only closes it, and goes to no builder.
ALTER TABLE decisions ADD COLUMN notice INTEGER NOT NULL DEFAULT 0;
-- When the tick gave the answer to the builder.
ALTER TABLE decisions ADD COLUMN delivered_at TEXT;
-- The answers from before the tick are not for a builder.
UPDATE decisions SET delivered_at = answered_at WHERE answer IS NOT NULL;
-- The agent session that builds a task, and its pull request.
CREATE TABLE sessions (
  task INTEGER PRIMARY KEY REFERENCES tasks (id),
  agent_session TEXT NOT NULL,
  pr INTEGER,
  -- The commit of the pull request that the builder last got feedback about.
  fed_head TEXT,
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
"#,
    r#"
-- A routine: a template for a task that the tick adds by itself, on one trigger.
CREATE TABLE routines (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  body TEXT NOT NULL DEFAULT '',
  -- A schedule: the routine fires every this number of seconds.
  every INTEGER CHECK (every > 0),
  -- An event trigger: the routine fires once for each new event of this kind.
  event TEXT,
  state TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'stopped')),
  -- The time of the tick that last fired the schedule, in seconds since 1970.
  fired_at INTEGER,
  -- The id of the newest event that the event trigger took or skipped.
  seen INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  CHECK ((every IS NULL) <> (event IS NULL))
);
-- The routine that added the task.
ALTER TABLE tasks ADD COLUMN routine INTEGER REFERENCES routines (id);
"#,
    r#"
-- A wait: the task waits while the task `after` is open.
CREATE TABLE waits (
  task INTEGER NOT NULL REFERENCES tasks (id),
  after INTEGER NOT NULL REFERENCES tasks (id),
  PRIMARY KEY (task, after),
  CHECK (task <> after)
);
"#,
    r#"
-- An objective: a state that the fab keeps, in prose, which the tasks of its routines assess.
CREATE TABLE objectives (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  statement TEXT NOT NULL,
  -- The newest assessment: 1 when met, 0 when unmet, and NULL before the first.
  met INTEGER,
  reasons TEXT,
  assessed_at TEXT,
  retired_at TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
-- The objective that the tasks of the routine assess.
ALTER TABLE routines ADD COLUMN objective INTEGER REFERENCES objectives (id);
"#,
    r#"
-- A third state: dropped, for a task whose work nobody needs. SQLite cannot change a check, so
-- the table is made again, in the way that the SQLite documentation of ALTER TABLE gives.
CREATE TABLE tasks_new (
  id INTEGER PRIMARY KEY,
  parent INTEGER REFERENCES tasks (id),
  title TEXT NOT NULL,
  body TEXT NOT NULL DEFAULT '',
  state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done', 'dropped')),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  routine INTEGER REFERENCES routines (id)
);
INSERT INTO tasks_new (id, parent, title, body, state, created_at, routine)
  SELECT id, parent, title, body, state, created_at, routine FROM tasks;
DROP TABLE tasks;
ALTER TABLE tasks_new RENAME TO tasks;
"#,
    r#"
-- A project: one repository, with its own charter and trust record. The fab is a project, and
-- each task from before this version is a task of the fab.
CREATE TABLE projects (
  name TEXT PRIMARY KEY,
  -- The repository on GitHub, as owner/name. GitHub ignores the case of both parts.
  repository TEXT NOT NULL UNIQUE COLLATE NOCASE,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
INSERT INTO projects (name, repository) VALUES ('fab', 'hamishmorgan/fab');
ALTER TABLE tasks ADD COLUMN project TEXT NOT NULL DEFAULT 'fab' REFERENCES projects (name);
"#,
    r#"
-- The event trigger of a routine of an objective does not fire, because the fab assesses an
-- objective on a schedule. So an objective with no schedule gets a daily one, in place of each
-- routine with an event trigger.
CREATE TEMP TABLE unscheduled AS
  SELECT id FROM routines WHERE objective IS NOT NULL AND every IS NULL AND objective NOT IN (
    SELECT objective FROM routines WHERE objective IS NOT NULL AND every IS NOT NULL);
INSERT INTO events (actor, kind, subject, data)
  SELECT 'fab', 'routine.changed', 'routine/' || id,
    '{"every": 86400, "event": null, "reason": "An objective is assessed on a schedule, not on an event."}'
  FROM unscheduled ORDER BY id;
UPDATE routines SET every = 86400, event = NULL WHERE id IN (SELECT id FROM unscheduled);
DROP TABLE unscheduled;
"#,
    r#"
-- The priority of a task: the tick takes the open tasks with a higher priority first, and tasks
-- of the same priority in the order of their ids.
ALTER TABLE tasks ADD COLUMN priority INTEGER NOT NULL DEFAULT 0;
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

    /// Opens the store at `path` only to read it. The store must exist and have the newest schema.
    /// In WAL mode, a read takes no lock that blocks a writer.
    pub fn open_read_only(path: &Path) -> Result<Store> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)
            .with_context(|| format!("cannot open {} to read", path.display()))?;
        conn.busy_timeout(Duration::from_secs(10))?;
        let version = schema_version(&conn)?;
        let known = MIGRATIONS.len();
        anyhow::ensure!(
            version >= known,
            "the store has schema version {version}, and this fab reads only version {known}: the \
             next `fab tick` brings the store to version {known}"
        );
        anyhow::ensure!(
            version == known,
            "the store has schema version {version}, and this fab reads only version {known}: run \
             the newest build of fab"
        );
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

    /// Writes a copy of the store to the new file `path`, as one read sees it, with each `token`
    /// in its text replaced by [`REDACTED`](crate::sandbox::REDACTED). The copy has a rollback
    /// journal, not a write-ahead log, so that it opens read-only on a read-only mount.
    pub fn copy_to(&self, path: &Path, token: &str) -> Result<()> {
        let mut copy =
            Connection::open(path).with_context(|| format!("cannot make {}", path.display()))?;
        // One step of all pages is one read, so the copy is consistent while other processes
        // write.
        let backup = rusqlite::backup::Backup::new(&self.conn, &mut copy)?;
        anyhow::ensure!(
            backup.step(-1)? == rusqlite::backup::StepResult::Done,
            "the store is busy, so it has no copy"
        );
        drop(backup);
        copy.pragma_update(None, "journal_mode", "DELETE")?;
        if !token.is_empty() {
            redact(&mut copy, token)?;
        }
        // The free pages can still have the token, and VACUUM writes the file again without them.
        copy.execute_batch("VACUUM")?;
        Ok(())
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
    // A step can make a table again, which drops the table that other tables refer to. So the
    // foreign keys are off during the steps, and checked before the commit. SQLite ignores this
    // pragma inside a transaction.
    conn.pragma_update(None, "foreign_keys", false)?;
    let result = migrate_steps(conn);
    conn.pragma_update(None, "foreign_keys", true)?;
    result
}

fn migrate_steps(conn: &mut Connection) -> Result<()> {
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
    let broken: i64 = tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
        row.get(0)
    })?;
    anyhow::ensure!(
        broken == 0,
        "the migration breaks {broken} foreign keys, so the store does not change"
    );
    tx.pragma_update(None, "user_version", i64::try_from(MIGRATIONS.len())?)?;
    tx.commit()?;
    Ok(())
}

/// Replaces each `token` in each text value of the store of `conn` with
/// [`REDACTED`](crate::sandbox::REDACTED). A token has no characters that JSON escapes, so this
/// also replaces it in the JSON of the events. The triggers that keep the events unchangeable go
/// during the change, and come back the same.
fn redact(conn: &mut Connection, token: &str) -> Result<()> {
    let tx = conn.transaction()?;
    let names = |sql: &str| -> Result<Vec<(String, String)>> {
        let mut statement = tx.prepare(sql)?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    };
    let triggers = names("SELECT name, sql FROM sqlite_master WHERE type = 'trigger'")?;
    let tables = names(
        "SELECT name, sql FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
    )?;
    for (name, _) in &triggers {
        tx.execute_batch(&format!("DROP TRIGGER \"{name}\""))?;
    }
    for (table, _) in &tables {
        let columns: Vec<String> = {
            let mut statement = tx.prepare("SELECT name FROM pragma_table_info(?1)")?;
            let rows = statement.query_map([table], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for column in columns {
            tx.execute(
                &format!(
                    "UPDATE \"{table}\" SET \"{column}\" = replace(\"{column}\", ?1, ?2) \
                     WHERE typeof(\"{column}\") = 'text' AND instr(\"{column}\", ?1) > 0"
                ),
                [token, crate::sandbox::REDACTED],
            )?;
        }
    }
    for (_, sql) in &triggers {
        tx.execute_batch(sql)?;
    }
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
    fn a_store_opened_read_only_reads_and_refuses_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let mut store = Store::open(&path).unwrap();
        crate::task::add(&mut store, "tester", "One", "", None, &[]).unwrap();
        drop(store);
        let mut store = Store::open_read_only(&path).unwrap();
        let tasks = crate::task::list(&store, crate::task::States::All).unwrap();
        assert_eq!(tasks.len(), 1);
        assert!(crate::task::add(&mut store, "tester", "Two", "", None, &[]).is_err());
    }

    #[test]
    fn a_copy_of_the_store_reads_on_a_read_only_file_and_keeps_the_state_of_its_time() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let mut store = Store::open(&path).unwrap();
        crate::task::add(&mut store, "tester", "One", "", None, &[]).unwrap();
        let view = dir.path().join("view");
        std::fs::create_dir(&view).unwrap();
        let copy = view.join("store.db");
        store.copy_to(&copy, "TOKEN-VALUE").unwrap();
        crate::task::add(&mut store, "tester", "Two", "", None, &[]).unwrap();
        // A reader of a store in WAL mode writes next to the store; a reader of the copy does not.
        for file in [&copy, &view] {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o555)).unwrap();
        }
        let read = Store::open_read_only(&copy);
        std::fs::set_permissions(&view, std::fs::Permissions::from_mode(0o755)).unwrap();
        let read = read.unwrap();
        let tasks = crate::task::list(&read, crate::task::States::All).unwrap();
        assert_eq!(tasks.len(), 1);
        let mode: String = read
            .conn()
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "delete");
    }

    #[test]
    fn a_copy_of_the_store_has_no_token_and_keeps_its_events_unchangeable() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        let task =
            crate::task::add(&mut store, "tester", "One TOKEN-VALUE", "", None, &[]).unwrap();
        crate::session::create(&mut store, "tester", task.id, "a-session").unwrap();
        let run = crate::session::start_run(&mut store, "tester", task.id, "start").unwrap();
        let usage = serde_json::json!({"cost_usd": 1});
        crate::session::end_run(
            &mut store,
            "tester",
            &run,
            Some(0),
            &usage,
            &[],
            "It is TOKEN-VALUE.",
        )
        .unwrap();
        let copy = dir.path().join("copy.db");
        store.copy_to(&copy, "TOKEN-VALUE").unwrap();
        let bytes = std::fs::read(&copy).unwrap();
        assert!(!bytes.windows(11).any(|w| w == b"TOKEN-VALUE"));
        let read = Store::open_read_only(&copy).unwrap();
        let tasks = crate::task::list(&read, crate::task::States::All).unwrap();
        assert_eq!(tasks[0].title, "One [the token of the agent]");
        let events = crate::event::list(&read, &crate::event::Filter::default()).unwrap();
        let ended = events.iter().find(|e| e.kind == "run.ended").unwrap();
        assert_eq!(ended.data["report"], "It is [the token of the agent].");
        drop(read);
        let conn = Connection::open(&copy).unwrap();
        assert!(conn.execute("DELETE FROM events", []).is_err());
    }

    #[test]
    fn a_store_of_another_version_does_not_open_read_only_and_the_error_names_the_fix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let store = Store::open(&path).unwrap();
        let error = |version: usize| {
            store
                .conn()
                .pragma_update(None, "user_version", i64::try_from(version).unwrap())
                .unwrap();
            format!("{:#}", Store::open_read_only(&path).err().unwrap())
        };
        let older = error(MIGRATIONS.len() - 1);
        assert!(
            older.contains("the next `fab tick` brings the store"),
            "{older}"
        );
        let newer = error(MIGRATIONS.len() + 1);
        assert!(newer.contains("run the newest build of fab"), "{newer}");
    }

    #[test]
    fn a_store_at_version_5_keeps_its_records_and_can_drop_a_task() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let conn = Connection::open(&path).unwrap();
        for step in &MIGRATIONS[..5] {
            conn.execute_batch(step).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 5;
             INSERT INTO routines (title, every) VALUES ('Look', 60);
             INSERT INTO tasks (title, body, routine) VALUES ('One', 'The body.', 1);
             INSERT INTO tasks (parent, title, state) VALUES (1, 'Two', 'done');
             INSERT INTO decisions (task, question) VALUES (1, 'Why?');
             INSERT INTO sessions (task, agent_session) VALUES (1, 'a-session');
             INSERT INTO runs (task, reason) VALUES (1, 'start');
             INSERT INTO waits (task, after) VALUES (2, 1);",
        )
        .unwrap();
        drop(conn);
        let mut store = Store::open(&path).unwrap();
        let tasks = crate::task::list(&store, crate::task::States::All).unwrap();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].body, "The body.");
        assert_eq!(tasks[0].routine, Some(1));
        assert_eq!(tasks[1].parent, Some(1));
        assert_eq!(tasks[1].state, "done");
        assert_eq!(tasks[1].after, vec![1]);
        assert_eq!(crate::decision::for_task(&store, 1).unwrap().len(), 1);
        assert_eq!(crate::session::runs(&store, 1).unwrap().len(), 1);
        crate::task::drop(&mut store, "owner", 1, "Not needed.").unwrap();
        // The foreign keys and the check of the state still hold.
        let conn = store.conn();
        assert!(
            conn.execute("INSERT INTO tasks (parent, title) VALUES (9, 'Orphan')", [])
                .is_err()
        );
        assert!(
            conn.execute("UPDATE tasks SET state = 'lost' WHERE id = 1", [])
                .is_err()
        );
    }

    #[test]
    fn a_store_at_version_6_gets_the_fab_as_the_project_of_each_task() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let conn = Connection::open(&path).unwrap();
        for step in &MIGRATIONS[..6] {
            conn.execute_batch(step).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 6;
             INSERT INTO tasks (title) VALUES ('One');
             INSERT INTO tasks (parent, title, state) VALUES (1, 'Two', 'dropped');",
        )
        .unwrap();
        drop(conn);
        let store = Store::open(&path).unwrap();
        let projects = crate::project::list(&store).unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "fab");
        assert_eq!(projects[0].repository, "hamishmorgan/fab");
        let tasks = crate::task::list(&store, crate::task::States::All).unwrap();
        assert_eq!(tasks.len(), 2);
        assert!(tasks.iter().all(|t| t.project == "fab"));
        // The project of a task must exist.
        let conn = store.conn();
        assert!(
            conn.execute("UPDATE tasks SET project = 'nothing' WHERE id = 1", [])
                .is_err()
        );
    }

    #[test]
    fn a_store_at_version_8_gets_the_default_priority_for_each_task() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let conn = Connection::open(&path).unwrap();
        for step in &MIGRATIONS[..8] {
            conn.execute_batch(step).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 8;
             INSERT INTO tasks (title) VALUES ('One');
             INSERT INTO tasks (title) VALUES ('Two');",
        )
        .unwrap();
        drop(conn);
        let store = Store::open(&path).unwrap();
        let tasks = crate::task::list(&store, crate::task::States::All).unwrap();
        let order: Vec<(i64, i64)> = tasks.iter().map(|t| (t.id, t.priority)).collect();
        let default = crate::task::DEFAULT_PRIORITY;
        assert_eq!(order, vec![(1, default), (2, default)]);
    }

    #[test]
    fn a_store_that_does_not_exist_does_not_open_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        assert!(Store::open_read_only(&path).is_err());
        assert!(!path.exists());
    }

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
