//! Tasks: jobs for agents.

use crate::session::{self, Run, Session};
use crate::{Store, decision, decision::Decision, event, owner, wait};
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
    /// The role of the agent of the task: `assessor` for a task from a routine of an objective, as
    /// the tick reads it, and `builder` for the others.
    pub role: String,
    /// The actor of the `task.added` event of the task, who added it. None if the store has no
    /// such event.
    pub actor: Option<String>,
    /// The tick takes the open tasks with a higher priority first, and the tasks of the same
    /// priority in the order of their ids.
    pub priority: i64,
}

/// The priority of a task that gets no priority and has no parent, such as a task of a routine.
pub const DEFAULT_PRIORITY: i64 = 0;

/// A task, the decisions that it asked for, its session, its runs, and the state and the review of
/// its pull request.
#[derive(Debug, Serialize)]
pub struct Details {
    pub task: Task,
    pub decisions: Vec<Decision>,
    /// The agent session that builds the task, or none if no builder started.
    pub session: Option<Session>,
    /// The runs of the session, oldest first.
    pub runs: Vec<Run>,
    /// The newest state of the pull request of the task, if the tick read it.
    pub pull_request: Option<crate::pr_state::State>,
    /// The newest change of the task that the owner accepted with blocking findings.
    pub accepted: Option<crate::acceptance::Acceptance>,
    /// The findings of the newest review of the pull request of the task, if the tick recorded
    /// them. The events `review.findings` give the findings of each review.
    pub review: Option<crate::findings::Review>,
}

/// Which tasks to list.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum States {
    Open,
    Done,
    Dropped,
    All,
}

/// The columns of a task, from the table `tasks`, its waits, its role, and its actor.
const COLUMNS: &str = "id, parent, title, body, state, created_at, routine, project, priority,
     (SELECT json_group_array(after) FROM
       (SELECT after FROM waits WHERE waits.task = tasks.id ORDER BY after)),
     state = 'open' AND EXISTS (SELECT 1 FROM waits JOIN tasks AS t ON t.id = waits.after
       WHERE waits.task = tasks.id AND t.state = 'open'),
     CASE WHEN EXISTS (SELECT 1 FROM routines
       WHERE routines.id = tasks.routine AND routines.objective IS NOT NULL)
       THEN 'assessor' ELSE 'builder' END,
     (SELECT actor FROM events WHERE subject = 'task/' || tasks.id AND kind = 'task.added'
       ORDER BY id LIMIT 1)";

/// Adds an open task that waits for the tasks in `after`, in the project of its parent, or in the
/// fab, with the priority of its parent, or the default: see [`add_to`].
pub fn add(
    store: &mut Store,
    actor: &str,
    title: &str,
    body: &str,
    parent: Option<i64>,
    after: &[i64],
) -> Result<Task> {
    add_to(store, actor, None, title, body, parent, after, None)
}

/// Adds an open task that waits for the tasks in `after`, in `project`, with `priority`. With no
/// project, the task is in the project of its parent, or in the fab. With no priority, the task
/// has the priority of its parent, or [`DEFAULT_PRIORITY`].
#[allow(clippy::too_many_arguments)]
pub fn add_to(
    store: &mut Store,
    actor: &str,
    project: Option<&str>,
    title: &str,
    body: &str,
    parent: Option<i64>,
    after: &[i64],
    priority: Option<i64>,
) -> Result<Task> {
    store.change(|tx| {
        if let Some(parent) = parent {
            get_in(tx, parent)?;
        }
        if let Some(project) = project {
            crate::project::get_in(tx, project)?;
        }
        insert(
            tx, actor, title, body, parent, after, None, project, priority,
        )
    })
}

/// Adds an open task that waits for the tasks in `after`, in a transaction. A task from a routine
/// gives the routine. The project and the priority are as in [`add_to`].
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
    priority: Option<i64>,
) -> Result<Task> {
    let parent_task = parent.map(|p| get_in(tx, p)).transpose()?;
    let project = match (project, &parent_task) {
        (Some(project), _) => project.to_string(),
        (None, Some(parent)) => parent.project.clone(),
        (None, None) => crate::project::FAB.to_string(),
    };
    let priority = priority
        .or(parent_task.map(|p| p.priority))
        .unwrap_or(DEFAULT_PRIORITY);
    tx.execute(
        "INSERT INTO tasks (parent, title, body, routine, project, priority)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![parent, title, body, routine, project, priority],
    )?;
    let id = tx.last_insert_rowid();
    for &a in after {
        wait::insert_in(tx, id, a)?;
    }
    let mut data = json!({
        "title": title, "body": body, "parent": parent, "after": after, "project": project,
        "priority": priority,
    });
    if let Some(routine) = routine {
        data["routine"] = json!(routine);
    }
    event::record(tx, actor, "task.added", &subject(id), &data)?;
    // After the event, which gives the actor of the task.
    get_in(tx, id)
}

/// Marks an open task as done: its work happened.
pub fn done(store: &mut Store, actor: &str, id: i64) -> Result<Task> {
    close(store, actor, id, "done", &json!({}))
}

/// Marks an open task as dropped: nobody needs its work. The event keeps the reason. Only the owner
/// drops a task.
pub fn drop(store: &mut Store, actor: &str, id: i64, reason: &str) -> Result<Task> {
    owner::check(actor, "drops a task")?;
    if reason.trim().is_empty() {
        bail!("a drop needs a reason");
    }
    store.change(|tx| {
        open_in(tx, id)?;
        drop_in(tx, actor, id, reason)?;
        get_in(tx, id)
    })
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

/// Gives an open task a new priority. The event keeps the old and the new priority.
pub fn prioritize(store: &mut Store, actor: &str, id: i64, priority: i64) -> Result<Task> {
    store.change(|tx| {
        let old = open_in(tx, id)?;
        tx.execute(
            "UPDATE tasks SET priority = ?1 WHERE id = ?2",
            params![priority, id],
        )?;
        let data = json!({"old": old.priority, "new": priority});
        event::record(tx, actor, "task.prioritized", &subject(id), &data)?;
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

/// Marks a task as dropped in a transaction. The event keeps the reason. Each drop goes through
/// here, so only the owner drops a task. Nobody needs the answers of a dropped task, so the drop
/// closes its open decisions.
pub(crate) fn drop_in(tx: &Transaction, actor: &str, id: i64, reason: &str) -> Result<()> {
    owner::check(actor, "drops a task")?;
    decision::close_for_dropped_in(tx, actor, id, reason)?;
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

/// The tasks in `states`, the highest priority first, and the oldest first among the tasks of the
/// same priority.
pub fn list(store: &Store, states: States) -> Result<Vec<Task>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM tasks WHERE ?1 IS NULL OR state = ?1 ORDER BY priority DESC, id"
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

/// Shows a task, its decisions, its session, its runs, and the state and the review of its pull
/// request.
pub fn show(store: &Store, id: i64) -> Result<Details> {
    Ok(Details {
        task: get_in(store.conn(), id)?,
        decisions: decision::for_task(store, id)?,
        session: session::get(store, id)?,
        runs: session::runs(store, id)?,
        pull_request: crate::pr_state::current(store, id)?,
        accepted: crate::acceptance::of(store, id)?,
        review: crate::findings::current(store, id)?,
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
        priority: row.get(8)?,
        after: serde_json::from_str(&row.get::<_, String>(9)?).unwrap_or_default(),
        waiting: row.get(10)?,
        role: row.get(11)?,
        actor: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_owner_drops_a_task() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        let t = add(&mut store, "tester", "One", "", None, &[]).unwrap();
        let err = drop(&mut store, "tester", t.id, "Not needed.").unwrap_err();
        assert!(
            err.to_string().contains("only the owner drops a task"),
            "{err}"
        );
        assert_eq!(get_in(store.conn(), t.id).unwrap().state, "open");
        let dropped = drop(&mut store, owner::OWNER, t.id, "Not needed.").unwrap();
        assert_eq!(dropped.state, "dropped");
    }
}
