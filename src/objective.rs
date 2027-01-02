//! Objectives: states that the fab keeps, in prose. The tasks of the routines of an objective
//! assess it: a builder judges the state of the repository against the statement.
//!
//! Only the owner and overseers add or retire an objective, with the command `fab`. The output of
//! a builder only records an assessment of the objective that its task assesses, so that a
//! builder cannot change the standard that it is judged by.

use crate::routine::{self, Routine, Trigger};
use crate::tick::NewTask;
use crate::{Store, event, event::Event, task, task::Task};
use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A state that the fab keeps.
#[derive(Debug, Serialize)]
pub struct Objective {
    pub id: i64,
    pub title: String,
    /// The state, in prose.
    pub statement: String,
    /// `unknown` until the first assessment, and then `met` or `unmet`.
    pub state: String,
    /// The reasons of the newest assessment.
    pub reasons: Option<String>,
    /// The time of the newest assessment.
    pub assessed_at: Option<String>,
    /// A retired objective is not assessed.
    pub retired_at: Option<String>,
    pub created_at: String,
}

/// What the builder of an assessment writes to `$FAB_OUT/assessment.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct Assessment {
    pub met: bool,
    pub reasons: String,
    /// The tasks that meet an unmet objective.
    #[serde(default)]
    pub tasks: Vec<NewTask>,
}

/// An objective, its routines, its assessments, and the tasks that the assessments added.
#[derive(Debug, Serialize)]
pub struct Details {
    pub objective: Objective,
    pub routines: Vec<Routine>,
    /// The events `objective.assessed`, oldest first.
    pub assessments: Vec<Event>,
    pub tasks: Vec<Task>,
}

const COLUMNS: &str = "id, title, statement, met, reasons, assessed_at, retired_at, created_at";

/// Adds an objective, and a routine that assesses it every `every` seconds.
pub fn add(
    store: &mut Store,
    actor: &str,
    title: &str,
    statement: &str,
    every: u64,
) -> Result<Objective> {
    store.change(|tx| {
        tx.execute(
            "INSERT INTO objectives (title, statement) VALUES (?1, ?2)",
            params![title, statement],
        )?;
        let id = tx.last_insert_rowid();
        let data = json!({"title": title, "statement": statement});
        event::record(tx, actor, "objective.added", &subject(id), &data)?;
        // An objective has no command that changes its statement, so its routine keeps a copy.
        let task_title = format!("Assess objective {id}: {title}");
        let body = assessment_body(id, statement);
        let every = Trigger::Every(every);
        routine::insert(tx, actor, &task_title, &body, &every, Some(id))?;
        get_in(tx, id)
    })
}

/// The body of each task that assesses an objective.
fn assessment_body(id: i64, statement: &str) -> String {
    format!(
        "Assess objective {id}: judge whether the repository on this branch is in the state that \
the statement below gives. The statement is a state, not a metric: use your judgement. Read the \
repository, and run what you need, but do not change it, and make no commits.

Write your assessment to the file $FAB_OUT/assessment.json, as an object: \
{{\"met\": true or false, \"reasons\": \"...\", \"tasks\": [{{\"title\": \"...\", \"body\": \"...\"}}]}}. \
The reasons say what you found, with the evidence, such as the files and the commands. When the \
objective is unmet, the tasks are the work that meets it, each of one subject. Each task must be \
work that a builder in the same sandbox can do. If the objective is unmet and the work needs the \
owner, or cannot be done in the sandbox, write the assessment with no tasks, and write a decision \
to $FAB_OUT/decision.json.

## Statement

{statement}
"
    )
}

/// The objectives, oldest first.
pub fn list(store: &Store) -> Result<Vec<Objective>> {
    let mut stmt = store
        .conn()
        .prepare(&format!("SELECT {COLUMNS} FROM objectives ORDER BY id"))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Shows an objective, its routines, its assessments, and the tasks that they added.
pub fn show(store: &Store, id: i64) -> Result<Details> {
    let objective = get_in(store.conn(), id)?;
    let routines: Vec<Routine> = routine::list(store)?
        .into_iter()
        .filter(|r| r.objective == Some(id))
        .collect();
    let filter = event::Filter {
        subject: Some(subject(id)),
        kind: Some("objective.assessed".to_string()),
        ..Default::default()
    };
    let assessments = event::list(store, &filter)?;
    let added: Vec<i64> = assessments
        .iter()
        .flat_map(|e| e.data["tasks"].as_array().cloned().unwrap_or_default())
        .filter_map(|t| t.as_i64())
        .collect();
    let tasks = task::list(store, task::States::All)?
        .into_iter()
        .filter(|t| added.contains(&t.id))
        .collect();
    Ok(Details {
        objective,
        routines,
        assessments,
        tasks,
    })
}

/// Retires an objective: stops its routines, and drops their open tasks.
pub fn retire(store: &mut Store, actor: &str, id: i64) -> Result<Objective> {
    store.change(|tx| {
        if get_in(tx, id)?.retired_at.is_some() {
            bail!("objective {id} is retired");
        }
        tx.execute(
            "UPDATE objectives SET retired_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            [id],
        )?;
        event::record(tx, actor, "objective.retired", &subject(id), &json!({}))?;
        let routines = ids(
            tx,
            "SELECT id FROM routines WHERE objective = ?1 AND state = 'active'",
            id,
        )?;
        for routine in routines {
            routine::stop_in(tx, actor, routine)?;
        }
        let open = ids(
            tx,
            "SELECT t.id FROM tasks t JOIN routines r ON t.routine = r.id
             WHERE r.objective = ?1 AND t.state = 'open'",
            id,
        )?;
        for task in open {
            task::drop_in(tx, actor, task, &format!("Objective {id} is retired."))?;
        }
        get_in(tx, id)
    })
}

/// The objective that a task assesses, if the task is from the routine of an objective.
pub(crate) fn of_task(store: &Store, task: i64) -> Result<Option<i64>> {
    Ok(store
        .conn()
        .query_row(
            "SELECT r.objective FROM tasks t JOIN routines r ON t.routine = r.id WHERE t.id = ?1",
            [task],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

/// Records an assessment of an objective by the builder of `task`, and adds its tasks as subtasks
/// of `task`. Gives the ids of the tasks that it added.
pub(crate) fn assess(
    store: &mut Store,
    actor: &str,
    objective: i64,
    task: i64,
    assessment: &Assessment,
) -> Result<Vec<i64>> {
    store.change(|tx| {
        if get_in(tx, objective)?.retired_at.is_some() {
            bail!("objective {objective} is retired, so it is not assessed");
        }
        // The assessments of an objective find the same work again, so a task is not added
        // again while an open task of an earlier assessment has its title.
        let mut open = open_work(tx, objective)?;
        let mut added = Vec::new();
        // The open tasks of earlier assessments that this assessment gives again.
        let mut kept = Vec::new();
        // The id of each entry: the task that this adds, or the open task with its title.
        let mut ids: Vec<i64> = Vec::new();
        for (i, new) in assessment.tasks.iter().enumerate() {
            if let Some((_, existing)) = open.iter().find(|(title, _)| *title == new.title) {
                ids.push(*existing);
                kept.push(*existing);
                continue;
            }
            let mut after = new.after.clone();
            for &p in &new.after_entries {
                let entry = p.checked_sub(1).and_then(|e| ids.get(e)).with_context(|| {
                    format!("entry {} of the assessment waits for entry {p}, which is not an earlier entry", i + 1)
                })?;
                after.push(*entry);
            }
            after.sort_unstable();
            after.dedup();
            let id = task::insert(
                tx,
                actor,
                &new.title,
                &new.body,
                Some(task),
                &after,
                None,
                None,
            )?
            .id;
            added.push(id);
            ids.push(id);
            open.push((new.title.clone(), id));
        }
        tx.execute(
            "UPDATE objectives SET met = ?2, reasons = ?3,
             assessed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            params![objective, assessment.met, assessment.reasons],
        )?;
        let data = json!({"task": task, "met": assessment.met, "reasons": assessment.reasons,
                          "tasks": added, "open": kept});
        event::record(tx, actor, "objective.assessed", &subject(objective), &data)?;
        Ok(added)
    })
}

/// The id of the event of the last assessment of an objective, when that assessment gave tasks,
/// they are all done or dropped, and no task assesses the objective after it. Then the objective
/// needs a new assessment. An assessment that gives no tasks waits for the next schedule.
pub(crate) fn work_is_done(tx: &Transaction, objective: i64) -> Result<Option<i64>> {
    let last: Option<(i64, String)> = tx
        .query_row(
            "SELECT id, data FROM events WHERE kind = 'objective.assessed' AND subject = ?1
             ORDER BY id DESC LIMIT 1",
            [subject(objective)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((event, data)) = last else {
        return Ok(None);
    };
    let data: serde_json::Value = serde_json::from_str(&data)?;
    let given: Vec<i64> = ["tasks", "open"]
        .iter()
        .flat_map(|key| data[key].as_array().cloned().unwrap_or_default())
        .filter_map(|t| t.as_i64())
        .collect();
    let task = data["task"].as_i64().context("an assessment has no task")?;
    let later: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM tasks t JOIN routines r ON t.routine = r.id
         WHERE r.objective = ?1 AND t.id > ?2)",
        params![objective, task],
        |row| row.get(0),
    )?;
    if given.is_empty() || later {
        return Ok(None);
    }
    for id in given {
        let state: String = tx.query_row("SELECT state FROM tasks WHERE id = ?1", [id], |row| {
            row.get(0)
        })?;
        if state == "open" {
            return Ok(None);
        }
    }
    Ok(Some(event))
}

/// The titles and ids of the open subtasks of the tasks that assess an objective.
fn open_work(tx: &Transaction, objective: i64) -> Result<Vec<(String, i64)>> {
    let mut stmt = tx.prepare(
        "SELECT s.title, s.id FROM tasks s JOIN tasks t ON s.parent = t.id
         JOIN routines r ON t.routine = r.id WHERE r.objective = ?1 AND s.state = 'open'",
    )?;
    let rows = stmt.query_map([objective], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn ids(tx: &Transaction, sql: &str, id: i64) -> Result<Vec<i64>> {
    let mut stmt = tx.prepare(sql)?;
    let rows = stmt.query_map([id], |row| row.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The subject of the events of an objective.
fn subject(id: i64) -> String {
    format!("objective/{id}")
}

pub(crate) fn get_in(conn: &rusqlite::Connection, id: i64) -> Result<Objective> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM objectives WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .with_context(|| format!("objective {id} does not exist"))
}

fn from_row(row: &Row) -> rusqlite::Result<Objective> {
    let met: Option<bool> = row.get(3)?;
    let state = match met {
        None => "unknown",
        Some(true) => "met",
        Some(false) => "unmet",
    };
    Ok(Objective {
        id: row.get(0)?,
        title: row.get(1)?,
        statement: row.get(2)?,
        state: state.to_string(),
        reasons: row.get(4)?,
        assessed_at: row.get(5)?,
        retired_at: row.get(6)?,
        created_at: row.get(7)?,
    })
}

#[cfg(test)]
mod tests;
