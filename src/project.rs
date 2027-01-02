//! Projects: each project is one repository, with its own charter and trust record. The fab is a
//! project, and each task has a project.
//!
//! This module only keeps the records. The tick works on one repository, which it gets from its
//! settings, not from the projects.

use crate::{Store, event};
use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::json;

/// The name of the project of the fab itself: the project of a task that names no project.
pub const FAB: &str = "fab";

/// One repository that the fab works on.
#[derive(Debug, Serialize)]
pub struct Project {
    /// The name of the project, which other records use to refer to it.
    pub name: String,
    /// The repository on GitHub, as owner/name.
    pub repository: String,
    pub created_at: String,
}

const COLUMNS: &str = "name, repository, created_at";

/// Adds a project. The name and the repository must be new.
pub fn add(store: &mut Store, actor: &str, name: &str, repository: &str) -> Result<Project> {
    let word = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    if !word(name) {
        bail!("the name of a project is letters, digits, '-', '_', and '.', and not {name:?}");
    }
    if !repository
        .split_once('/')
        .is_some_and(|(o, n)| word(o) && word(n))
    {
        bail!("the repository is owner/name on GitHub, and not {repository:?}");
    }
    store.change(|tx| {
        if get_in(tx, name).is_ok() {
            bail!("project {name} exists");
        }
        let owner: Option<String> = tx
            .query_row(
                "SELECT name FROM projects WHERE repository = ?1",
                [repository],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(owner) = owner {
            bail!("{repository} has a project: {owner}");
        }
        tx.execute(
            "INSERT INTO projects (name, repository) VALUES (?1, ?2)",
            params![name, repository],
        )?;
        let data = json!({"name": name, "repository": repository});
        event::record(tx, actor, "project.added", &subject(name), &data)?;
        get_in(tx, name)
    })
}

/// The projects, oldest first.
pub fn list(store: &Store) -> Result<Vec<Project>> {
    let mut stmt = store
        .conn()
        .prepare(&format!("SELECT {COLUMNS} FROM projects ORDER BY rowid"))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Shows a project.
pub fn show(store: &Store, name: &str) -> Result<Project> {
    get_in(store.conn(), name)
}

pub(crate) fn subject(name: &str) -> String {
    format!("project/{name}")
}

pub(crate) fn get_in(conn: &rusqlite::Connection, name: &str) -> Result<Project> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM projects WHERE name = ?1"),
        [name],
        from_row,
    )
    .optional()?
    .with_context(|| format!("project {name} does not exist"))
}

fn from_row(row: &Row) -> rusqlite::Result<Project> {
    Ok(Project {
        name: row.get(0)?,
        repository: row.get(1)?,
        created_at: row.get(2)?,
    })
}
