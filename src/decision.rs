//! Decisions: questions that a task asks the owner.

use crate::{Store, event, owner, task};
use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A question, with options and a recommendation. It is open until it has an answer.
#[derive(Debug, Serialize)]
pub struct Decision {
    pub id: i64,
    /// The task that asked. Only this task waits for the answer.
    pub task: i64,
    pub question: String,
    pub options: Vec<String>,
    pub recommendation: Option<String>,
    pub answer: Option<String>,
    pub created_at: String,
    pub answered_at: Option<String>,
    /// When the tick gave the answer to the builder.
    pub delivered_at: Option<String>,
    /// The answer only closes the decision, and goes to no builder.
    pub notice: bool,
}

const COLUMNS: &str = "id, task, question, options, recommendation, answer, created_at, \
     answered_at, delivered_at, notice";

/// A question for the owner: what the store asks, and what a builder writes to ask.
#[derive(Debug, Clone, Deserialize)]
pub struct Question {
    pub question: String,
    #[serde(default)]
    pub options: Vec<String>,
    pub recommendation: Option<String>,
}

/// Asks a question for a task.
pub fn ask(store: &mut Store, actor: &str, task: i64, question: &Question) -> Result<Decision> {
    insert(store, actor, task, false, |_| question.clone())
}

/// Asks the owner about something that the owner does outside the store. The answer of a notice
/// only closes it, and a notice holds no task.
pub(crate) fn notify(
    store: &mut Store,
    actor: &str,
    task: i64,
    question: &Question,
) -> Result<Decision> {
    insert(store, actor, task, true, |_| question.clone())
}

/// Asks a question that `make` writes from the id of the new decision, so that the question can
/// give the exact command that answers it.
pub(crate) fn ask_with(
    store: &mut Store,
    actor: &str,
    task: i64,
    make: impl FnOnce(i64) -> Question,
) -> Result<Decision> {
    insert(store, actor, task, false, make)
}

/// The command that answers decision `id`.
pub(crate) fn answer_command(id: i64) -> String {
    format!("fab decision answer {id} \"<your answer>\"")
}

fn insert(
    store: &mut Store,
    actor: &str,
    task: i64,
    notice: bool,
    make: impl FnOnce(i64) -> Question,
) -> Result<Decision> {
    store.change(|tx| {
        task::get_in(tx, task)?;
        tx.execute(
            "INSERT INTO decisions (task, question, options, notice) VALUES (?1, '', '[]', ?2)",
            params![task, notice],
        )?;
        let id = tx.last_insert_rowid();
        let q = make(id);
        tx.execute(
            "UPDATE decisions SET question = ?2, options = ?3, recommendation = ?4 WHERE id = ?1",
            params![
                id,
                q.question,
                serde_json::to_string(&q.options)?,
                q.recommendation
            ],
        )?;
        let decision = get_in(tx, id)?;
        event::record(
            tx,
            actor,
            "decision.asked",
            &subject(decision.id),
            &json!({"task": task, "question": q.question, "options": q.options,
                    "recommendation": q.recommendation, "notice": notice}),
        )?;
        Ok(decision)
    })
}

/// Answers an open decision. Only the owner answers.
pub fn answer(store: &mut Store, actor: &str, id: i64, answer: &str) -> Result<Decision> {
    owner::check(actor, "answers a decision")?;
    store.change(|tx| {
        if get_in(tx, id)?.answer.is_some() {
            bail!("decision {id} already has an answer");
        }
        tx.execute(
            "UPDATE decisions SET answer = ?2, answered_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            params![id, answer],
        )?;
        event::record(tx, actor, "decision.answered", &subject(id), &json!({"answer": answer}))?;
        get_in(tx, id)
    })
}

/// Closes the open decisions of a task that the owner drops, in the transaction of the drop: the
/// answer says why, and goes to no builder. Records the event `decision.closed` for each.
pub(crate) fn close_for_dropped_in(
    tx: &rusqlite::Transaction,
    actor: &str,
    task: i64,
    reason: &str,
) -> Result<()> {
    let why = format!("Closed: task {task} was dropped: {reason}");
    let open: Vec<i64> = tx
        .prepare("SELECT id FROM decisions WHERE task = ?1 AND answer IS NULL ORDER BY id")?
        .query_map([task], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for id in open {
        tx.execute(
            "UPDATE decisions SET answer = ?2,
               answered_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
               delivered_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            params![id, why],
        )?;
        event::record(
            tx,
            actor,
            "decision.closed",
            &subject(id),
            &json!({"reason": why}),
        )?;
    }
    Ok(())
}

/// Records that the tick gave the answer of a decision to the builder.
pub(crate) fn deliver(store: &mut Store, actor: &str, id: i64) -> Result<()> {
    store.change(|tx| {
        tx.execute(
            "UPDATE decisions SET delivered_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            [id],
        )?;
        event::record(tx, actor, "decision.delivered", &subject(id), &json!({}))
    })
}

/// The decisions, oldest first: only the open ones, or all of them.
pub fn list(store: &Store, all: bool) -> Result<Vec<Decision>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM decisions WHERE ?1 OR answer IS NULL ORDER BY id"
    ))?;
    let rows = stmt.query_map([all], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The decisions that a task asked for, oldest first.
pub fn for_task(store: &Store, task: i64) -> Result<Vec<Decision>> {
    let mut stmt = store.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM decisions WHERE task = ?1 ORDER BY id"
    ))?;
    let rows = stmt.query_map([task], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Decision `id`, or none if it does not exist.
pub fn get(store: &Store, id: i64) -> Result<Option<Decision>> {
    Ok(store
        .conn()
        .query_row(
            &format!("SELECT {COLUMNS} FROM decisions WHERE id = ?1"),
            [id],
            from_row,
        )
        .optional()?)
}

/// A decision, who asked and answered it, and its run.
#[derive(Debug, Serialize)]
pub struct Details {
    #[serde(flatten)]
    pub decision: Decision,
    /// The actor of the event `decision.asked`.
    pub asked_by: Option<String>,
    /// The actor of the event `decision.answered`, or of `decision.closed` for a decision that a
    /// drop of its task closed, or none while the decision is open.
    pub answered_by: Option<String>,
    /// The newest run of the task that started before the decision, or none if no run did.
    pub run: Option<i64>,
}

/// Shows decision `id`.
pub fn show(store: &Store, id: i64) -> Result<Details> {
    let decision = get(store, id)?.with_context(|| format!("decision {id} does not exist"))?;
    let events = event::list(
        store,
        &event::Filter {
            subject: Some(subject(id)),
            ..Default::default()
        },
    )?;
    let event = |kind: &str| events.iter().find(|e| e.kind == kind);
    let asked = event("decision.asked");
    let run = match asked {
        Some(asked) => {
            let started = event::Filter {
                subject: Some(task::subject(decision.task)),
                kind: Some("run.started".into()),
                before: Some(asked.id),
                limit: Some(1),
                ..Default::default()
            };
            event::list(store, &started)?
                .first()
                .and_then(|e| e.data["run"].as_i64())
        }
        None => None,
    };
    Ok(Details {
        asked_by: asked.map(|e| e.actor.clone()),
        answered_by: event("decision.answered")
            .or_else(|| event("decision.closed"))
            .map(|e| e.actor.clone()),
        run,
        decision,
    })
}

pub(crate) fn subject(id: i64) -> String {
    format!("decision/{id}")
}

fn get_in(conn: &rusqlite::Connection, id: i64) -> Result<Decision> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM decisions WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .with_context(|| format!("decision {id} does not exist"))
}

fn from_row(row: &Row) -> rusqlite::Result<Decision> {
    let options: String = row.get(3)?;
    let options = serde_json::from_str(&options).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Decision {
        id: row.get(0)?,
        task: row.get(1)?,
        question: row.get(2)?,
        options,
        recommendation: row.get(4)?,
        answer: row.get(5)?,
        created_at: row.get(6)?,
        answered_at: row.get(7)?,
        delivered_at: row.get(8)?,
        notice: row.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_owner_answers_a_decision() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        let t = task::add(&mut store, "tester", "One", "", None, &[]).unwrap();
        let q = Question {
            question: "Why?".into(),
            options: vec![],
            recommendation: None,
        };
        let d = ask(&mut store, "tester", t.id, &q).unwrap();
        let err = answer(&mut store, "tester", d.id, "Because.").unwrap_err();
        assert!(
            err.to_string()
                .contains("only the owner answers a decision"),
            "{err}"
        );
        assert_eq!(get(&store, d.id).unwrap().unwrap().answer, None);
        let answered = answer(&mut store, owner::OWNER, d.id, "Because.").unwrap();
        assert_eq!(answered.answer.as_deref(), Some("Because."));
    }

    #[test]
    fn a_drop_of_a_task_closes_its_open_decisions_and_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        let t = task::add(&mut store, "tester", "One", "", None, &[]).unwrap();
        let other = task::add(&mut store, "tester", "Two", "", None, &[]).unwrap();
        let q = Question {
            question: "Why?".into(),
            options: vec![],
            recommendation: None,
        };
        let answered = ask(&mut store, "tester", t.id, &q).unwrap();
        answer(&mut store, owner::OWNER, answered.id, "Because.").unwrap();
        let open = ask(&mut store, "tester", t.id, &q).unwrap();
        let kept = ask(&mut store, "tester", other.id, &q).unwrap();
        task::drop(&mut store, owner::OWNER, t.id, "Main has the fix.").unwrap();

        let closed = get(&store, open.id).unwrap().unwrap();
        let why = "Closed: task 1 was dropped: Main has the fix.";
        assert_eq!(closed.answer.as_deref(), Some(why));
        assert!(closed.delivered_at.is_some(), "no builder gets the answer");
        assert_eq!(
            get(&store, answered.id).unwrap().unwrap().answer.as_deref(),
            Some("Because.")
        );
        assert_eq!(get(&store, kept.id).unwrap().unwrap().answer, None);
        let events = event::list(
            &store,
            &event::Filter {
                subject: Some(subject(open.id)),
                ..Default::default()
            },
        )
        .unwrap();
        let last = events.last().unwrap();
        assert_eq!(last.kind, "decision.closed");
        assert_eq!(last.actor, owner::OWNER);
        assert_eq!(last.data["reason"], why);
        assert_eq!(
            show(&store, open.id).unwrap().answered_by.as_deref(),
            Some(owner::OWNER)
        );
    }
}
