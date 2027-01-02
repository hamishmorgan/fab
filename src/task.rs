//! Tasks: jobs for agents.

use crate::{Store, decision, decision::Decision, event, wait};
use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use serde::Serialize;
use serde_json::{Value, json};

/// One job for an agent.
#[derive(Debug, Serialize)]
pub struct Task {
    pub id: i64,
    /// The task that this task is part of.
    pub parent: Option<i64>,
    pub title: String,
    /// The goal of the task, and what the agent needs to know.
    pub body: String,
    /// `open`, `done` (its work happened), or `dropped` (nobody needs its work).
    pub state: String,
    pub created_at: String,
    /// The routine that added the task.
    pub routine: Option<i64>,
    /// The name of the project of the task.
    pub project: String,
    /// The tasks that this task waits for, done or not.
    pub after: Vec<i64>,
    /// The task is open, and waits for a task that is open. The tick takes no step for it.
    pub waiting: bool,
    /// The role of the agent that runs on the task.
    pub role: Role,
    /// Who added the task, from its `task.added` event.
    pub actor: Option<String>,
}

/// The role of the agent that runs on a task. The role picks the prompt of the agent, and whether
/// it commits. It does not let the agent record an assessment: only the task of a routine of an
/// objective does that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Makes the change of the task, which merges as one pull request.
    Builder,
    /// Assesses an objective, and commits nothing.
    Assessor,
    /// Reviews the history of the fab, and commits nothing.
    Auditor,
}

impl Role {
    const ALL: [Role; 3] = [Role::Builder, Role::Assessor, Role::Auditor];

    /// The name of the role in the store.
    pub fn name(self) -> &'static str {
        match self {
            Role::Builder => "builder",
            Role::Assessor => "assessor",
            Role::Auditor => "auditor",
        }
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl rusqlite::types::FromSql for Role {
    fn column_result(value: rusqlite::types::ValueRef) -> rusqlite::types::FromSqlResult<Self> {
        let name = value.as_str()?;
        Role::ALL
            .into_iter()
            .find(|r| r.name() == name)
            .ok_or_else(|| {
                rusqlite::types::FromSqlError::Other(format!("{name} is not a role").into())
            })
    }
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
    Dropped,
    All,
}

/// The columns of a task, from the table `tasks`, and its waits.
const COLUMNS: &str = "id, parent, title, body, state, created_at, routine, project,
     (SELECT json_group_array(after) FROM
       (SELECT after FROM waits WHERE waits.task = tasks.id ORDER BY after)),
     state = 'open' AND EXISTS (SELECT 1 FROM waits JOIN tasks AS t ON t.id = waits.after
       WHERE waits.task = tasks.id AND t.state = 'open'),
     role,
     (SELECT actor FROM events WHERE subject = 'task/' || tasks.id AND kind = 'task.added'
       ORDER BY id LIMIT 1)";

/// Adds an open task that waits for the tasks in `after`, in the project of its parent, or in the
/// fab: see [`add_to`].
pub fn add(
    store: &mut Store,
    actor: &str,
    title: &str,
    body: &str,
    parent: Option<i64>,
    after: &[i64],
) -> Result<Task> {
    add_to(store, actor, None, title, body, parent, after)
}

/// Adds an open task that waits for the tasks in `after`, in `project`. With no project, the task
/// is in the project of its parent, or in the fab.
pub fn add_to(
    store: &mut Store,
    actor: &str,
    project: Option<&str>,
    title: &str,
    body: &str,
    parent: Option<i64>,
    after: &[i64],
) -> Result<Task> {
    store.change(|tx| {
        if let Some(parent) = parent {
            get_in(tx, parent)?;
        }
        if let Some(project) = project {
            crate::project::get_in(tx, project)?;
        }
        insert(tx, actor, title, body, parent, after, None, project)
    })
}

/// Adds an open task that waits for the tasks in `after`, in a transaction. A task from a routine
/// gives the routine. The project is as in [`add_to`]. A task from a routine of an
/// objective is an assessor, and each other task is a builder.
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert(
    tx: &Transaction,
    actor: &str,
    title: &str,
    body: &str,
    parent: Option<i64>,
    after: &[i64],
    routine: Option<i64>,
    project: Option<&str>,
) -> Result<Task> {
    let project = match (project, parent) {
        (Some(project), _) => project.to_string(),
        (None, Some(parent)) => get_in(tx, parent)?.project,
        (None, None) => crate::project::FAB.to_string(),
    };
    tx.execute(
        "INSERT INTO tasks (parent, title, body, routine, project, role) VALUES (?1, ?2, ?3, ?4, ?5,
           CASE WHEN EXISTS (SELECT 1 FROM routines WHERE id = ?4 AND objective IS NOT NULL)
             THEN 'assessor' ELSE 'builder' END)",
        params![parent, title, body, routine, project],
    )?;
    let id = tx.last_insert_rowid();
    for &a in after {
        wait::insert_in(tx, id, a)?;
    }
    let mut data = json!({
        "title": title, "body": body, "parent": parent, "after": after, "project": project,
    });
    if let Some(routine) = routine {
        data["routine"] = json!(routine);
    }
    event::record(tx, actor, "task.added", &subject(id), &data)?;
    get_in(tx, id)
}

/// Marks an open task as done: its work happened.
pub fn done(store: &mut Store, actor: &str, id: i64) -> Result<Task> {
    close(store, actor, id, "done", &json!({}))
}

/// Marks an open task as dropped: nobody needs its work. The event keeps the reason.
pub fn drop(store: &mut Store, actor: &str, id: i64, reason: &str) -> Result<Task> {
    if reason.trim().is_empty() {
        bail!("a drop needs a reason");
    }
    close(store, actor, id, "dropped", &json!({"reason": reason}))
}

/// Gives an open task a new title, a new body, or both. The event keeps the old and the new text.
pub fn edit(
    store: &mut Store,
    actor: &str,
    id: i64,
    title: Option<&str>,
    body: Option<&str>,
) -> Result<Task> {
    if title.is_none() && body.is_none() {
        bail!("an edit needs a new title or a new body");
    }
    store.change(|tx| {
        let old = open_in(tx, id)?;
        let mut data = json!({});
        if let Some(title) = title {
            tx.execute(
                "UPDATE tasks SET title = ?1 WHERE id = ?2",
                params![title, id],
            )?;
            data["title"] = json!({"old": old.title, "new": title});
        }
        if let Some(body) = body {
            tx.execute(
                "UPDATE tasks SET body = ?1 WHERE id = ?2",
                params![body, id],
            )?;
            data["body"] = json!({"old": old.body, "new": body});
        }
        event::record(tx, actor, "task.edited", &subject(id), &data)?;
        get_in(tx, id)
    })
}

/// Moves an open task to `state`, and records the event `task.<state>` with `data`.
fn close(store: &mut Store, actor: &str, id: i64, state: &str, data: &Value) -> Result<Task> {
    store.change(|tx| {
        open_in(tx, id)?;
        close_in(tx, actor, id, state, data)?;
        get_in(tx, id)
    })
}

/// Marks a task as dropped in a transaction. The event keeps the reason.
pub(crate) fn drop_in(tx: &Transaction, actor: &str, id: i64, reason: &str) -> Result<()> {
    close_in(tx, actor, id, "dropped", &json!({"reason": reason}))
}

fn close_in(tx: &Transaction, actor: &str, id: i64, state: &str, data: &Value) -> Result<()> {
    tx.execute(
        "UPDATE tasks SET state = ?1 WHERE id = ?2",
        params![state, id],
    )?;
    event::record(tx, actor, &format!("task.{state}"), &subject(id), data)
}

/// The task `id`, which must be open.
fn open_in(tx: &Transaction, id: i64) -> Result<Task> {
    let task = get_in(tx, id)?;
    if task.state != "open" {
        bail!("task {id} is not open");
    }
    Ok(task)
}

/// The tasks in `states`, oldest first.
pub fn list(store: &Store, states: States) -> Result<Vec<Task>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM tasks WHERE ?1 IS NULL OR state = ?1 ORDER BY id"
    ))?;
    let rows = stmt.query_map([state(states)], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A task in a list of tasks: the task, when it was done, and its pull request.
#[derive(Debug)]
pub struct Summary {
    pub task: Task,
    /// The time of the `task.done` event.
    pub done_at: Option<String>,
    /// The newest pull request of the task: of its session, or of its newest `pr.` event.
    pub pr: Option<i64>,
    /// The state of the pull request, from the newest event about it: `open`, `merged`, or
    /// `closed`. None if no event tells it.
    pub pr_state: Option<&'static str>,
}

/// At most `limit` tasks in `states` with an id smaller than `before`, newest first.
pub fn summaries(
    store: &Store,
    states: States,
    before: Option<i64>,
    limit: u32,
) -> Result<Vec<Summary>> {
    // The tick records `pr.` events about a pull request, and `session.pr_forgotten` when the
    // pull request closed without a merge.
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS},
           (SELECT at FROM events WHERE subject = 'task/' || tasks.id AND kind = 'task.done'
            ORDER BY id DESC LIMIT 1) AS done_at,
           coalesce((SELECT pr FROM sessions WHERE task = tasks.id),
             (SELECT json_extract(data, '$.pr') FROM events
              WHERE subject = 'task/' || tasks.id AND kind LIKE 'pr.%' ORDER BY id DESC LIMIT 1)) AS pr,
           (SELECT kind FROM events WHERE subject = 'task/' || tasks.id
            AND (kind LIKE 'pr.%' OR kind = 'session.pr_forgotten') ORDER BY id DESC LIMIT 1) AS pr_kind
         FROM tasks WHERE (?1 IS NULL OR state = ?1) AND (?2 IS NULL OR id < ?2)
         ORDER BY id DESC LIMIT ?3"
    ))?;
    let rows = stmt.query_map(params![state(states), before, limit], |row| {
        let kind: Option<String> = row.get("pr_kind")?;
        Ok(Summary {
            task: from_row(row)?,
            done_at: row.get("done_at")?,
            pr: row.get("pr")?,
            pr_state: kind.map(|kind| match kind.as_str() {
                "pr.merged" | "pr.ended" => "merged",
                "session.pr_forgotten" => "closed",
                _ => "open",
            }),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The state of the tasks in `states`, or none for all states.
fn state(states: States) -> Option<&'static str> {
    match states {
        States::Open => Some("open"),
        States::Done => Some("done"),
        States::Dropped => Some("dropped"),
        States::All => None,
    }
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
        project: row.get(7)?,
        after: serde_json::from_str(&row.get::<_, String>(8)?).unwrap_or_default(),
        waiting: row.get(9)?,
        role: row.get(10)?,
        actor: row.get(11)?,
    })
}
