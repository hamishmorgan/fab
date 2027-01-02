//! The acceptance of the owner: a merge of a pull request on the forge while the review of its
//! merged commit has blocking findings.
//!
//! Only an admin of the repository can merge while the status Review fails, with a bypass of
//! the ruleset, and no agent and no bot of the fab can. So such a merge is the acceptance of the
//! owner. The fab writes no commit status, and the gate does not merge such a change. This
//! module does not decide a merge: it records and reads the event `pr.accepted`.

use crate::{Store, event, task};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// The kind of the event of an acceptance.
pub const KIND: &str = "pr.accepted";

/// A change that the owner accepted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Acceptance {
    /// The number of the pull request.
    pub pr: i64,
    /// The merged commit.
    pub head: String,
    /// The number of blocking findings of the review of the merged commit, if the forge gave
    /// the review.
    pub blocking: Option<u64>,
}

/// Records that the owner accepted a change of `task`.
pub fn record(store: &mut Store, actor: &str, task: i64, acceptance: &Acceptance) -> Result<()> {
    let data = serde_json::to_value(acceptance)?;
    store.change(|tx| event::record(tx, actor, KIND, &task::subject(task), &data))
}

/// The newest acceptance of a change of `task`, if the owner accepted one.
pub fn of(store: &Store, task: i64) -> Result<Option<Acceptance>> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        kind: Some(KIND.to_string()),
        limit: Some(1),
        ..Default::default()
    };
    event::list(store, &filter)?
        .pop()
        .map(|e| serde_json::from_value(e.data).context("an event pr.accepted has no acceptance"))
        .transpose()
}
