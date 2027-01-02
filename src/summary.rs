//! The summary of the fab for the owner: what waits for the owner, and what happens now. It reads
//! the store and the status of the fab, and changes nothing. `fab status` gives it as JSON, and the
//! overview of the UI shows it first. It does not read the forge: it gives the state of each pull
//! request that the tick recorded, so it lists only the pull requests of tasks. It does not list an
//! open pull request that no task owns, such as a pull request of an overseer.

use crate::gate::Outcome;
use crate::pr_state::{self, Approval};
use crate::status::{self, Status};
use crate::{Store, decision, objective, project, routine, session, task};
use anyhow::Result;
use serde::Serialize;

/// What waits for the owner, and what happens now.
#[derive(Debug, Serialize)]
pub struct Summary {
    /// Each thing that only the owner can move.
    pub waits: Vec<Wait>,
    pub happening: Happening,
}

/// One thing that only the owner can move.
#[derive(Debug, Serialize)]
pub struct Wait {
    /// The thing, for example "Decision 3".
    pub what: String,
    /// Why it waits for the owner.
    pub reason: String,
    /// What the owner must do, in plain words.
    pub action: String,
    /// The command that does it, if one does.
    pub command: Option<String>,
    /// The page that shows it or does it: a path of the UI, or a URL on the forge.
    pub link: Option<String>,
}

/// What happens now.
#[derive(Debug, Serialize)]
pub struct Happening {
    /// The runs that run.
    pub runs: Vec<Running>,
    /// The pull requests of open tasks whose checks or review have no result yet.
    pub checking: Vec<PullRequest>,
    /// The pull requests of open tasks whose checks and review passed, and which need no approval
    /// of the owner, or have it: the gate merges them.
    pub merging: Vec<PullRequest>,
    /// The number of open tasks that wait for open tasks.
    pub waiting_tasks: usize,
    /// The next assessment of each objective that is not retired.
    pub assessments: Vec<Assessment>,
}

/// A run that runs.
#[derive(Debug, Serialize)]
pub struct Running {
    pub run: i64,
    pub task: i64,
    pub title: String,
    pub reason: String,
    pub since: String,
}

/// The pull request of an open task.
#[derive(Debug, Serialize)]
pub struct PullRequest {
    pub task: i64,
    pub title: String,
    pub pr: i64,
    pub url: String,
    pub state: pr_state::State,
}

/// The next assessment of an objective.
#[derive(Debug, Serialize)]
pub struct Assessment {
    pub objective: i64,
    pub title: String,
    /// The open task of an assessment of the objective, if one is open.
    pub open: Option<i64>,
    /// When the schedule of the objective fires next, in UTC. None when it has no active schedule,
    /// or when its schedule never fired, so that the next tick fires it.
    pub due: Option<String>,
    /// The objective has an active schedule.
    pub scheduled: bool,
}

/// The summary, with the status of the fab, or the error that reading the status gave.
pub fn get(store: &Store, status: Result<&Status, &anyhow::Error>) -> Result<Summary> {
    let tasks = task::list(store, task::States::Open)?;
    let title = |id: i64| {
        tasks
            .iter()
            .find(|t| t.id == id)
            .map_or_else(String::new, |t| t.title.clone())
    };
    let mut waits = Vec::new();
    loop_waits(&mut waits, status);
    for d in decision::list(store, false)? {
        waits.push(Wait {
            what: format!("Decision {}", d.id),
            reason: format!("Task {} asks: {}", d.task, d.question),
            action: "Answer the decision.".into(),
            command: Some(format!("fab decision answer {} \"<answer>\"", d.id)),
            link: Some(format!("/decisions/{}", d.id)),
        });
    }
    let mut checking = Vec::new();
    let mut merging = Vec::new();
    for t in &tasks {
        let Some(state) = pr_state::current(store, t.id)? else {
            continue;
        };
        let repository = project::show(store, &t.project)?.repository;
        let pr = PullRequest {
            task: t.id,
            title: t.title.clone(),
            pr: state.pr,
            url: format!("https://github.com/{repository}/pull/{}", state.pr),
            state,
        };
        let pending = |o: Outcome| matches!(o, Outcome::None | Outcome::Pending);
        let s = &pr.state;
        if s.approval == Some(Approval::Waits) {
            waits.push(Wait {
                what: format!("Pull request #{} of task {}", pr.pr, pr.task),
                reason: "It changes a protected path, and its checks and review passed.".into(),
                action: "Approve the newest commit in a review on GitHub, or request changes."
                    .into(),
                command: None,
                link: Some(pr.url.clone()),
            });
        } else if pending(s.checks) || (s.checks == Outcome::Success && pending(s.review)) {
            checking.push(pr);
        } else if s.checks == Outcome::Success
            && s.review == Outcome::Success
            && matches!(s.approval, None | Some(Approval::Approved))
        {
            merging.push(pr);
        }
    }
    let runs = session::open_runs(store)?
        .into_iter()
        .map(|r| Running {
            run: r.id,
            task: r.task,
            title: title(r.task),
            reason: r.reason,
            since: r.started_at,
        })
        .collect();
    let happening = Happening {
        runs,
        checking,
        merging,
        waiting_tasks: tasks.iter().filter(|t| t.waiting).count(),
        assessments: assessments(store, &tasks)?,
    };
    Ok(Summary { waits, happening })
}

/// The waits of the loop: a stale loop, a tick that failed, and a pause at the usage limit.
fn loop_waits(waits: &mut Vec<Wait>, status: Result<&Status, &anyhow::Error>) {
    let log = Some("journalctl --user -u fab".to_string());
    let status = match status {
        Ok(status) => status,
        Err(err) => {
            waits.push(Wait {
                what: "The status of the fab".into(),
                reason: format!("It cannot be read: {err:#}"),
                action: "Read the log of the loop, and fix the cause.".into(),
                command: log,
                link: None,
            });
            return;
        }
    };
    if status.stale {
        waits.push(Wait {
            what: "The loop".into(),
            reason: format!(
                "No tick ended in the last {} minutes: the loop does not run, is paused, or cannot build the newest code.",
                status::STALE / 60
            ),
            action: "Read the log of the loop, and start it again or fix the cause.".into(),
            command: log.clone(),
            link: None,
        });
    }
    if let Some(error) = status.tick.as_ref().and_then(|t| t.error.as_ref()) {
        waits.push(Wait {
            what: "The last tick".into(),
            reason: format!("It failed: {error}"),
            action: "Fix the cause of the error.".into(),
            command: log,
            link: None,
        });
    }
    if let Some(until) = &status.limited_until {
        waits.push(Wait {
            what: "The pause at the usage limit".into(),
            reason: format!(
                "The tick starts no runs until {until}, because the usage limit of the subscription is reached."
            ),
            action: "Wait for the reset, or end the pause now.".into(),
            command: Some("fab resume".into()),
            link: None,
        });
    }
}

/// The next assessment of each objective that is not retired, given the open tasks.
fn assessments(store: &Store, open: &[task::Task]) -> Result<Vec<Assessment>> {
    let routines = routine::list(store)?;
    let mut out = Vec::new();
    for o in objective::list(store)? {
        if o.retired_at.is_some() {
            continue;
        }
        let mine: Vec<&routine::Routine> = routines
            .iter()
            .filter(|r| r.objective == Some(o.id))
            .collect();
        let open = open
            .iter()
            .find(|t| mine.iter().any(|r| t.routine == Some(r.id)))
            .map(|t| t.id);
        let schedules = mine
            .iter()
            .filter(|r| r.state == "active")
            .filter_map(|r| Some((r.every?, r.fired_at)));
        let mut scheduled = false;
        let mut next: Option<Option<i64>> = None;
        for (every, fired) in schedules {
            scheduled = true;
            let due = fired.map(|f| f.saturating_add(every));
            next = Some(match (next, due) {
                (None, due) => due,
                (Some(None), _) | (_, None) => None,
                (Some(Some(a)), Some(b)) => Some(a.min(b)),
            });
        }
        let due = match next.flatten() {
            Some(at) => Some(status::time(store, u64::try_from(at)?)?),
            None => None,
        };
        out.push(Assessment {
            objective: o.id,
            title: o.title,
            open,
            due,
            scheduled,
        });
    }
    Ok(out)
}
