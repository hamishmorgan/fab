//! The state of a pull request on the forge, as the owner needs to see it: the result of the
//! checks, the result of the review with its number of blocking findings, and whether the change
//! waits for an approval by the owner. The tick records each change of the state as the event
//! `pr.state`, and the UI and `fab task show` give the newest state. This module does not read
//! the forge: the tick gives it what the forge says.

use crate::gate::{self, Outcome, Step};
use crate::trust::Level;
use crate::{Store, event, session, task};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// The kind of the event of a change of the state.
pub const KIND: &str = "pr.state";

/// The state of a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub pr: i64,
    /// The newest commit of the pull request.
    pub head: String,
    pub checks: Outcome,
    pub review: Outcome,
    /// The number of blocking findings of the review of `head`, when the review failed and its
    /// comment gives the number.
    pub blocking: Option<u64>,
    /// The approval by the owner of `head`, for a change to a protected path. None for a change
    /// with no protected path.
    pub approval: Option<Approval>,
}

/// The approval by the owner of the newest commit of a change to a protected path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Approval {
    /// The owner approved the newest commit.
    Approved,
    /// The change waits for the approval: no other step comes before it.
    Waits,
    /// The change needs the approval after other steps, such as the checks or the review.
    Needed,
}

/// Records the state of pull request `pr` of `task`, as the forge gives it in `forge`, if it
/// differs from the newest state that the store has. `blocking` gives the number of blocking
/// findings of the review of the head. It is called only for a review that failed, and only
/// when the rest of the state changed or the number is not known yet, so that the tick does not
/// ask the forge on each tick.
pub fn record(
    store: &mut Store,
    actor: &str,
    task: i64,
    pr: i64,
    forge: &gate::PullRequest,
    blocking: impl FnOnce() -> Result<Option<u64>>,
) -> Result<()> {
    let approval = match forge.level {
        Level::Standard => None,
        Level::Protected if forge.approved.as_deref() == Some(forge.head.as_str()) => {
            Some(Approval::Approved)
        }
        Level::Protected if gate::step(forge) == Step::Owner(gate::NEEDS_APPROVAL) => {
            Some(Approval::Waits)
        }
        Level::Protected => Some(Approval::Needed),
    };
    let mut state = State {
        pr,
        head: forge.head.clone(),
        checks: forge.checks,
        review: forge.review,
        blocking: None,
        approval,
    };
    let old = newest(store, task)?;
    // The review of one commit gives one number of blocking findings, so the rest of the state
    // says whether the state changed. A number that the forge did not give yet, for example
    // because the comment of the review was not there, is read again.
    let same = old.as_ref().is_some_and(|old| {
        *old == State {
            blocking: old.blocking,
            ..state.clone()
        }
    });
    let counted = old.as_ref().is_some_and(|old| old.blocking.is_some());
    if same && (counted || state.review != Outcome::Failure) {
        return Ok(());
    }
    if state.review == Outcome::Failure {
        state.blocking = blocking()?;
    }
    if same && state.blocking.is_none() {
        return Ok(());
    }
    let data = serde_json::to_value(&state)?;
    store.change(|tx| event::record(tx, actor, KIND, &task::subject(task), &data))
}

/// The newest state of the pull request of `task`, if the tick read the pull request that the
/// session of the task has. The state of an earlier pull request of the task, which closed, is
/// not the state of its pull request.
pub fn current(store: &Store, task: i64) -> Result<Option<State>> {
    let pr = session::get(store, task)?.and_then(|s| s.pr);
    Ok(newest(store, task)?.filter(|state| Some(state.pr) == pr))
}

/// The newest state that the tick recorded for a pull request of `task`.
fn newest(store: &Store, task: i64) -> Result<Option<State>> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        kind: Some(KIND.to_string()),
        limit: Some(1),
        ..Default::default()
    };
    event::list(store, &filter)?
        .pop()
        .map(|e| serde_json::from_value(e.data).context("an event pr.state has no state"))
        .transpose()
}
