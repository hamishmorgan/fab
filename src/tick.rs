//! The tick: one pass of the fab. It ends the runs that finished, fires the routines that are due,
//! and then takes the next step for each open task that does not wait for another open task. A
//! tick is safe to repeat: each step depends only on the store, on the state of the forge, and on
//! the time of the tick.
//!
//! The builder of a task is one agent session in a sandbox with no credentials. It commits, and
//! stops. The tick pushes its commits to the branch of the task, opens the pull request, and
//! resumes the session with the results of the checks and the review, and with the answers of the
//! owner. A session that waits holds no slot.

use crate::gate::{self, Step};
use crate::project::{self, Project};
use crate::session::{self, Field, Run};
use crate::{Store, acceptance, decision, event, findings, objective, pr_state, routine, task};
use anyhow::Result;
use serde::Deserialize;
use serde_json::json;

/// The actor of the changes that the tick makes.
pub const ACTOR: &str = "fab";

/// The forge: the host of the repository and its pull requests.
pub trait Forge {
    /// The state of a pull request.
    fn pull_request(&self, number: i64) -> Result<gate::PullRequest>;
    /// Gets the commits of a run, and pushes them to the branch of the task, unless the branch has
    /// them. Gives the newest commit of the builder, or none when the builder has no commits.
    fn push(&self, run: &Run, branch: &str) -> Result<Option<String>>;
    /// Opens a pull request, and gives its number.
    fn open(&self, branch: &str, title: &str, body: &str) -> Result<i64>;
    fn comment(&self, number: i64, body: &str) -> Result<()>;
    /// Merges the base branch into the branch of a pull request.
    fn update(&self, number: i64) -> Result<Update>;
    /// Asks the owner to review a pull request.
    fn request_review(&self, number: i64) -> Result<()>;
    /// Merges a pull request, only if its head is still `head`.
    fn merge(&self, number: i64, head: &str) -> Result<()>;
    /// What the builder needs to know to fix the step: a log of the failed checks, or the review.
    fn feedback(&self, number: i64, step: &Step) -> Result<String>;
    /// The body of the newest comment of the review workflow on a pull request, if any.
    fn review_comment(&self, number: i64) -> Result<Option<String>>;
    /// Runs the review of the commit `head` again, after the review ended with an error.
    fn rerun_review(&self, head: &str) -> Result<()>;
    /// Brings the mirror, which each sandbox fetches, up to date with the forge.
    fn fetch(&self) -> Result<()>;
}

/// The forges of the repositories of the projects.
pub trait Forges {
    /// The forge of a repository on GitHub, as owner/name.
    fn forge(&self, repository: &str) -> Result<&dyn Forge>;
}

/// The project of a task.
fn project_of(store: &Store, task: i64) -> Result<Project> {
    project::show(store, &task::show(store, task)?.task.project)
}

/// The forge of the repository of the project of a task.
fn forge_of<'a>(store: &Store, forges: &'a dyn Forges, task: i64) -> Result<&'a dyn Forge> {
    forges.forge(&project_of(store, task)?.repository)
}

/// The result of an update of a pull request.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Update {
    Done,
    /// The default branch conflicts with the branch of the pull request, so the forge did not
    /// update it.
    Conflict,
    /// The base branch has no commits that the branch of the pull request does not have, so
    /// the forge did not update it. The compare API can say that the branch is behind after
    /// the branch has the commits of the base. The tick waits, and asks the owner when the
    /// disagreement lasts longer than [`gate::STALE`] for one head.
    NotNeeded,
}

/// What a run of the builder left.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct Output {
    /// The final message of the agent.
    #[serde(default)]
    pub report: String,
    /// Tasks that the builder adds.
    #[serde(default)]
    pub tasks: Vec<NewTask>,
    /// A question for the owner.
    #[serde(default)]
    pub decision: Option<decision::Question>,
    /// An assessment of the objective that the task assesses. The tick ignores the assessment of
    /// a task that assesses no objective.
    #[serde(default)]
    pub assessment: Option<objective::Assessment>,
    /// The run left commits that the default branch does not have.
    #[serde(default)]
    pub commits: bool,
    /// The cost of the run, as the agent gives it: `cost_usd`, `turns`, and `duration_ms`.
    #[serde(default)]
    pub usage: serde_json::Value,
    /// When the usage limit that stopped the agent resets, in seconds since 1970, if the agent
    /// gives it.
    #[serde(default)]
    pub resets_at: Option<u64>,
    /// The newest state of each usage limit of the subscription that the run read.
    #[serde(default)]
    pub limits: Vec<crate::limits::Limit>,
}

/// A task that a builder adds.
#[derive(Debug, Clone, Deserialize)]
pub struct NewTask {
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// The ids of existing tasks that the task waits for.
    #[serde(default)]
    pub after: Vec<i64>,
    /// The positions of earlier entries that the task waits for. The first entry is 1.
    #[serde(default)]
    pub after_entries: Vec<usize>,
}

/// The state of a run.
#[derive(Debug)]
pub enum RunState {
    Running,
    /// The run ended, with the exit status of the agent, or none if the host lost the run.
    Ended(Option<i64>, Box<Output>),
}

/// Runs builders in sandboxes.
pub trait Runner {
    /// Starts a run in a clone of the repository of `project`. `resume` is true when the agent
    /// session exists.
    fn start(
        &self,
        run: &Run,
        project: &Project,
        agent_session: &str,
        resume: bool,
        prompt: &str,
    ) -> Result<()>;
    /// The agent session exists, so a start resumes it.
    fn has_session(&self, task: i64, agent_session: &str) -> bool;
    fn state(&self, run: &Run) -> Result<RunState>;
    /// A new id for an agent session.
    fn new_session(&self) -> Result<String>;
}

/// The settings of the tick.
#[derive(Debug, Clone)]
pub struct Settings {
    /// The most runs at the same time.
    pub slots: usize,
    /// The time of the tick, in seconds since 1970.
    pub now: u64,
}

/// The branch of a task.
pub fn branch(task: i64) -> String {
    format!("task/{task}")
}

/// Runs one tick.
pub fn tick(
    store: &mut Store,
    forges: &dyn Forges,
    runner: &dyn Runner,
    settings: &Settings,
) -> Result<()> {
    // An error of one task stops only that task: the tick records it, and goes on.
    for run in session::open_runs(store)? {
        let result = match runner.state(&run) {
            Ok(RunState::Ended(exit, output)) => {
                finish(store, forges, &run, exit, *output, settings.now)
            }
            Ok(RunState::Running) => Ok(()),
            Err(err) => Err(err),
        };
        if let Err(err) = result {
            failed(store, run.task, Some(&run), &err)?;
        }
    }
    // Before the runs start, so that a task from a routine can start in this tick.
    routine::fire(store, settings.now)?;
    let running: Vec<i64> = session::open_runs(store)?.iter().map(|r| r.task).collect();
    let mut busy = running.len();
    // Fewer runs when the fab uses a usage limit faster than the time passes.
    let settings = &Settings {
        slots: crate::pace::slots(&crate::limits::newest(store)?, settings.slots, settings.now),
        ..settings.clone()
    };
    // The usage limit is for the whole subscription, so no task starts a run until it resets.
    if settings.now < paused_until(store)? {
        busy = busy.max(settings.slots);
    }
    let mut merged = false;
    for task in task::list(store, task::States::Open)? {
        // A task that waits takes no step, so it holds no slot.
        if running.contains(&task.id) || task.waiting {
            continue;
        }
        let id = task.id;
        if let Err(err) = step(
            store,
            forges,
            runner,
            settings,
            task,
            &mut busy,
            &mut merged,
        ) {
            failed(store, id, None, &err)?;
        }
    }
    Ok(())
}

/// Records the error of a task. The same error twice in a row goes to the owner, once: the
/// cause does not go away by itself.
fn failed(store: &mut Store, task: i64, run: Option<&Run>, err: &anyhow::Error) -> Result<()> {
    let error = format!("{err:#}");
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        ..Default::default()
    };
    // A failed start records the start and the end of its run, and a failed retry after the usage
    // limit or a loss records the limit or the loss again, so look past them.
    let again = event::list(store, &filter)?
        .iter()
        .rfind(|e| !["run.started", "run.ended", "run.limited", LOST].contains(&e.kind.as_str()))
        .is_some_and(|e| e.kind == "tick.failed" && e.data["error"] == error.as_str());
    record(store, task, "tick.failed", json!({"error": error}))?;
    let open = decision::for_task(store, task)?
        .iter()
        .any(|d| d.answer.is_none() && !d.notice);
    if again && !open {
        // A task with an open run gets no answer, so end the run. Its commits are in the bundle
        // of the next run too.
        if let Some(run) = run {
            let report = format!("The tick could not take the output of the run: {error}");
            session::end_run(
                store,
                ACTOR,
                run,
                None,
                &serde_json::Value::Null,
                &[],
                &report,
            )?;
        }
        let question = format!(
            "The tick fails for task {task} each time, with this error:\n\n{error}\n\nHow does the builder continue?"
        );
        decision::ask(store, ACTOR, task, &stuck(task, question))?;
    }
    Ok(())
}

/// Takes the next step for one open task that has no run.
fn step(
    store: &mut Store,
    forges: &dyn Forges,
    runner: &dyn Runner,
    settings: &Settings,
    task: task::Task,
    busy: &mut usize,
    merged: &mut bool,
) -> Result<()> {
    let id = task.id;
    let decisions = decision::for_task(store, id)?;
    // A notice tells the owner something, and holds no task.
    if decisions.iter().any(|d| d.answer.is_none() && !d.notice) {
        return Ok(());
    }
    let mut answers = Vec::new();
    for d in decisions
        .iter()
        .filter(|d| d.answer.is_some() && d.delivered_at.is_none())
    {
        if d.notice {
            // The answer of a notice goes to no builder.
            decision::deliver(store, ACTOR, d.id)?;
        } else {
            answers.push(d);
        }
    }
    let session = session::get(store, id)?;
    // The builder of a task that assesses an objective commits nothing, so its resumes ask for no
    // commits.
    let assesses = objective::of_task(store, id)?.is_some();
    if !answers.is_empty() {
        if *busy >= settings.slots {
            return Ok(());
        }
        let mut prompt = String::from("The owner answered your questions.\n");
        for d in &answers {
            prompt.push_str(&format!(
                "\n## {}\n\n{}\n",
                d.question,
                d.answer.as_deref().unwrap_or_default()
            ));
        }
        let resume = if assesses { ASSESS_RESUME } else { RESUME };
        prompt.push_str(&format!("\n{resume}"));
        let session = match session {
            Some(s) => s,
            None => session::create(store, ACTOR, id, &runner.new_session()?)?,
        };
        begin(store, runner, &session, &task, "answer", &prompt)?;
        for d in answers {
            decision::deliver(store, ACTOR, d.id)?;
        }
        // The builder had a chance to act on the answers, so the tick can ask again.
        session::set(store, ACTOR, id, Field::AskedHead, "")?;
        *busy += 1;
        return Ok(());
    }
    if let Some((kind, why)) = interrupted(store, id)? {
        // The run did not do its work, so the same session resumes it, with the same reason.
        if *busy < settings.slots {
            let session = session.expect("a run has a session");
            let lost = kind == LOST;
            let prompt = match (lost, assesses) {
                (true, true) => ASSESS_LOST_PROMPT,
                (true, false) => LOST_PROMPT,
                (false, true) => ASSESS_LIMITED,
                (false, false) => LIMITED,
            };
            if let Err(err) = begin(store, runner, &session, &task, &why, prompt) {
                // A retry that did not start did not do the work either, so the next tick tries
                // again, with no wait.
                let data = if lost {
                    json!({"run": null, "reason": why})
                } else {
                    json!({"run": null, "reason": why, "until": settings.now})
                };
                record(store, id, &kind, data)?;
                return Err(err);
            }
            *busy += 1;
        }
        return Ok(());
    }
    let Some(session) = session else {
        if *busy < settings.slots {
            let session = session::create(store, ACTOR, id, &runner.new_session()?)?;
            begin(store, runner, &session, &task, "start", "")?;
            *busy += 1;
        }
        return Ok(());
    };
    let Some(pr) = session.pr else {
        // No run, no open decision, and no pull request: a start failed. The owner decides.
        let question = "The builder has no pull request and no run, for example because its start failed. How does the builder continue?";
        decision::ask(store, ACTOR, id, &stuck(id, question.to_string()))?;
        return Ok(());
    };
    let forge = forge_of(store, forges, id)?;
    let mut state = forge.pull_request(pr)?;
    let head = state.head.clone();
    // A merged or closed pull request has its own events.
    if state.open && !state.merged {
        let review = findings::record(store, ACTOR, id, pr, &state, || forge.review_comment(pr))?;
        let blocking = review.as_ref().map(findings::Review::blocking);
        pr_state::record(store, ACTOR, id, pr, &state, blocking)?;
    }
    let rerun = rerun_at(store, id, &head)?;
    if let Some(at) = rerun {
        // The wait for the result of the review starts again at the rerun.
        state.age = state.age.min(settings.now.saturating_sub(at));
    }
    let mut step = gate::step(&state);
    if matches!(step, Step::RerunReview) {
        step = match rerun {
            // An error says nothing about the change, and its cause, such as the usage limit,
            // can go away, so the review runs again once after a wait.
            None => {
                let after = (state.review_at + WAIT).max(paused_until(store)?);
                if settings.now >= after {
                    forge.rerun_review(&head)?;
                    let data = json!({"pr": pr, "head": head, "at": settings.now});
                    record(store, id, "review.rerun", data)?;
                }
                Step::Wait("review")
            }
            Some(at) if state.review_at > at || settings.now > at + gate::STALE => {
                Step::Owner("the review ended with an error")
            }
            // The error is from before the rerun, which has not given a result yet.
            Some(_) => Step::Wait("review"),
        };
    }
    // GitHub can refuse the update for a conflict before it says that the pull request conflicts.
    if matches!(step, Step::Update) {
        match forge.update(pr)? {
            Update::Done => {}
            Update::Conflict => step = Step::FixConflict,
            // The first refusal for a head starts the wait.
            Update::NotNeeded => {
                step = match not_needed_at(store, id, &head)? {
                    None => {
                        let data = json!({"pr": pr, "head": head, "at": settings.now});
                        record(store, id, "pr.update_not_needed", data)?;
                        Step::Wait("update")
                    }
                    Some(at) if settings.now > at + gate::STALE => Step::Owner(NOTHING_TO_MERGE),
                    Some(_) => Step::Wait("update"),
                }
            }
        }
    }
    match step {
        Step::Merged => {
            // The gate merges no change whose review failed, so the owner merged it on the
            // forge with a bypass of the ruleset. The tick records the acceptance before the
            // task is done: the tick takes no step for a done task, so an error or a stop before
            // the task is done makes the next tick find the merge and record it again, and an
            // acceptance is not lost. The readers take the newest acceptance.
            if state.review == gate::Outcome::Failure {
                let review =
                    findings::record(store, ACTOR, id, pr, &state, || forge.review_comment(pr))?;
                let blocking = review.as_ref().map(findings::Review::blocking);
                let acceptance = acceptance::Acceptance {
                    pr,
                    head: head.clone(),
                    blocking,
                };
                acceptance::record(store, ACTOR, id, &acceptance)?;
            }
            task::done(store, ACTOR, id)?;
            record(store, id, "pr.ended", json!({"pr": pr, "head": head}))?;
        }
        Step::Closed => {
            // Anyone with access to the forge can close a pull request, and only the owner
            // drops a task. The next commits of the builder open a new pull request.
            session::forget_pr(store, ACTOR, id)?;
            let resume = "Write guidance: the builder resumes with the answer, and its next commits open a new pull request.";
            let drop = drop_task(id);
            let question = decision::Question {
                question: format!(
                    "Pull request #{pr} closed without a merge. How does task {id} continue?"
                ),
                options: vec![drop.clone(), resume.to_string()],
                recommendation: Some(drop),
            };
            decision::ask(store, ACTOR, id, &question)?;
        }
        // The tick replaced the step RerunReview above.
        Step::Wait(_) | Step::RerunReview => {}
        Step::FixChecks | Step::FixReview | Step::FixConflict => {
            if session.fed_head.as_deref() == Some(head.as_str()) {
                // For a short time after a push, the forge can give the head from before it. The
                // next tick reads the head again.
                if !pushed_since_fed(store, id, pr, &head)?
                    && session.asked_head.as_deref() != Some(head.as_str())
                {
                    let question = format!(
                        "The builder of pull request #{pr} got feedback ({step:?}) and made no new commit. How does the builder continue?"
                    );
                    decision::ask(store, ACTOR, id, &stuck(id, question))?;
                    session::set(store, ACTOR, id, Field::AskedHead, &head)?;
                }
            } else if *busy < settings.slots {
                let feedback = forge.feedback(pr, &step)?;
                begin(
                    store,
                    runner,
                    &session,
                    &task,
                    reason(&step),
                    &format!("{feedback}\n\n{RESUME}"),
                )?;
                // After the start: a builder whose run did not start did not get the feedback.
                session::set(store, ACTOR, id, Field::FedHead, &head)?;
                *busy += 1;
            }
        }
        Step::Update => {
            record(store, id, "pr.updated", json!({"pr": pr, "head": head}))?;
        }
        Step::Owner(why) => {
            if session.asked_head.as_deref() != Some(head.as_str()) {
                if why == gate::NEEDS_APPROVAL {
                    // Only a review by the owner on the forge approves: no answer in the store
                    // proves who gave it. The task waits for no decision.
                    let refused = forge.request_review(pr).err().map(|e| format!("{e:#}"));
                    record(
                        store,
                        id,
                        "pr.review_requested",
                        json!({"pr": pr, "head": head, "refused": refused}),
                    )?;
                    if refused.is_some() {
                        // GitHub does not tell the owner, so the store does.
                        let question = decision::Question {
                            question: format!(
                                "Pull request #{pr} changes protected paths, and waits for your review that approves commit {head}. GitHub refused to ask you for it, because the fab uses your account. How do you approve it? An answer here only closes this notice, and does not approve."
                            ),
                            options: vec![OWN_ACCOUNT.to_string(), drop_task(id)],
                            recommendation: Some(OWN_ACCOUNT.to_string()),
                        };
                        decision::notify(store, ACTOR, id, &question)?;
                    }
                } else {
                    let question = format!(
                        "Pull request #{pr} waits for the owner: {why}. How does the builder continue?"
                    );
                    decision::ask(store, ACTOR, id, &stuck(id, question))?;
                }
                session::set(store, ACTOR, id, Field::AskedHead, &head)?;
            }
        }
        Step::Merge => {
            // One merge in each tick: the other pull requests are then behind, and are
            // checked again on top of this one.
            if !*merged {
                forge.merge(pr, &head)?;
                *merged = true;
                record(store, id, "pr.merged", json!({"pr": pr, "head": head}))?;
                // The runs that start later in this tick fetch the mirror, so it gets the merge.
                forge.fetch()?;
            }
        }
    }
    Ok(())
}

/// How long the tick waits after a run stopped at the usage limit, when the run gives no time
/// of the reset, in seconds.
const WAIT: u64 = 1800;

/// The prompt that resumes a run that stopped at the usage limit.
const LIMITED: &str = "Your last run stopped at the usage limit of the subscription, and the limit has \
reset. Continue the work that your last prompt asked for. Commit, run checks/all.sh, and stop. \
Your final message is your report.";

/// The prompt that resumes an assessment that stopped at the usage limit.
const ASSESS_LIMITED: &str = "Your last run stopped at the usage limit of the subscription, and the limit \
has reset. Continue the assessment that your last prompt asked for. Commit nothing, write \
$FAB_OUT/assessment.json, and stop. Your final message is your report.";

/// The start of each prompt that resumes a run that the host lost.
macro_rules! lost_start {
    () => {
        "Your last run was lost: it ended with no exit status, for example because something \
outside the fab stopped it. Code took nothing of its output: it pushed no commits, and read no \
files from $FAB_OUT, which is a new directory for each run. "
    };
}

/// The prompt that resumes a run that the host lost.
const LOST_PROMPT: &str = concat!(
    lost_start!(),
    "Continue the work that your last prompt asked for, and write again to $FAB_OUT each file \
that the work needs. Commit, run checks/all.sh, and stop. Your final message is your report."
);

/// The prompt that resumes an assessment that the host lost.
const ASSESS_LOST_PROMPT: &str = concat!(
    lost_start!(),
    "Continue the assessment that your last prompt asked for. Commit nothing, write \
$FAB_OUT/assessment.json, and stop. Your final message is your report."
);

/// The report of the agent says that it stopped at a usage limit, for example
/// "You've hit your 5-hour limit · resets 8:50pm (Europe/London)". The agent gives the reset
/// time in a time zone, and the fab has no time zone database, so the runner gives the reset time
/// from the rate limit events of the transcript, in [`Output::resets_at`].
fn at_limit(report: &str) -> bool {
    report.starts_with("You've hit your ")
        && report.lines().next().is_some_and(|l| l.contains(" limit"))
}

/// Ends the pause at the usage limit now, for the owner, who knows that the limit no longer
/// holds, for example after a change of plan. Records the event `fab.resumed`. A later stop at
/// the usage limit pauses the tick again.
pub fn resume(store: &mut Store, actor: &str) -> Result<()> {
    store.change(|tx| event::record(tx, actor, "fab.resumed", "fab", &json!({})))
}

/// The time until which the tick starts no runs, in seconds since 1970: the latest end of the
/// waits after the runs that stopped at the usage limit. The limit is for the whole subscription,
/// so a later stop with an earlier end does not end the wait of an earlier stop. The owner ends
/// the waits of the stops before it with [`resume`].
pub(crate) fn paused_until(store: &Store) -> Result<u64> {
    let resumed = event::Filter {
        kind: Some("fab.resumed".to_string()),
        limit: Some(1),
        ..Default::default()
    };
    let after = event::list(store, &resumed)?.first().map(|e| e.id);
    let filter = event::Filter {
        kind: Some("run.limited".to_string()),
        after,
        ..Default::default()
    };
    Ok(event::list(store, &filter)?
        .iter()
        .filter_map(|e| e.data["until"].as_u64())
        .max()
        .unwrap_or(0))
}

/// The kind of the event of a run that the host lost.
const LOST: &str = "run.lost";

/// The events that say whether the newest run of a task did its work: its start, and a stop at
/// the usage limit or a loss, which the tick resumes.
const INTERRUPTS: [&str; 3] = ["run.started", "run.limited", LOST];

/// The kind of the event and the reason of the newest run of a task, if the run stopped at the
/// usage limit or was lost, and has not been resumed.
fn interrupted(store: &Store, task: i64) -> Result<Option<(String, String)>> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        ..Default::default()
    };
    Ok(event::list(store, &filter)?
        .iter()
        .rfind(|e| INTERRUPTS.contains(&e.kind.as_str()))
        .filter(|e| e.kind != "run.started")
        .and_then(|e| Some((e.kind.clone(), e.data["reason"].as_str()?.to_string()))))
}

/// The run resumes a lost run: the newest of [`INTERRUPTS`] before its start is a loss.
fn resumes_lost(store: &Store, run: &Run) -> Result<bool> {
    let filter = event::Filter {
        subject: Some(task::subject(run.task)),
        ..Default::default()
    };
    let events = event::list(store, &filter)?;
    let start = events
        .iter()
        .position(|e| e.kind == "run.started" && e.data["run"] == run.id)
        .unwrap_or(events.len());
    Ok(events[..start]
        .iter()
        .rfind(|e| INTERRUPTS.contains(&e.kind.as_str()))
        .is_some_and(|e| e.kind == LOST))
}

/// When the tick ran the review of the commit `head` of a task again, if it did, in seconds
/// since 1970.
fn rerun_at(store: &Store, task: i64, head: &str) -> Result<Option<u64>> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        kind: Some("review.rerun".to_string()),
        ..Default::default()
    };
    Ok(event::list(store, &filter)?
        .iter()
        .rfind(|e| e.data["head"] == head)
        .and_then(|e| e.data["at"].as_u64()))
}

/// The reason of the step Owner when the forge and its compare API disagree for too long.
const NOTHING_TO_MERGE: &str =
    "the compare API says that the branch is behind, and update-branch finds nothing to merge";

/// When the forge first refused to update the commit `head` of a task because the update was
/// not needed, if it did, in seconds since 1970.
fn not_needed_at(store: &Store, task: i64, head: &str) -> Result<Option<u64>> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        kind: Some("pr.update_not_needed".to_string()),
        ..Default::default()
    };
    Ok(event::list(store, &filter)?
        .iter()
        .find(|e| e.data["head"] == head)
        .and_then(|e| e.data["at"].as_u64()))
}

/// The end of the prompt of each resume.
const RESUME: &str = "Fix what this asks, commit, run checks/all.sh, and stop. If your attempts do not \
narrow the problem, do not try more of the same: write a decision to $FAB_OUT/decision.json, and \
stop. Your final message is your report.";

/// The end of the prompt of each resume of an assessment.
const ASSESS_RESUME: &str = "Continue the assessment with this. Commit nothing, write \
$FAB_OUT/assessment.json, and stop. If your attempts do not narrow the problem, do not try more of the \
same: write a decision to $FAB_OUT/decision.json, and stop. Your final message is your report.";

/// The way to approve a protected change while the fab uses the account of the owner.
const OWN_ACCOUNT: &str = "Give the fab a GitHub account of its own, so that the account FAB_OWNER can review \
the pull request, and approve it on GitHub.";

/// The option, and the recommendation, to guide a builder that cannot go on alone.
const GUIDE: &str = "Write guidance: the builder resumes with the answer.";

fn drop_task(task: i64) -> String {
    format!("Drop the task: run `fab task drop {task} --reason <why>`.")
}

/// A question about a builder that cannot go on alone.
fn stuck(task: i64, question: String) -> decision::Question {
    decision::Question {
        question,
        options: vec![GUIDE.to_string(), drop_task(task)],
        recommendation: Some(GUIDE.to_string()),
    }
}

fn reason(step: &Step) -> &'static str {
    match step {
        Step::FixChecks => "fix-checks",
        Step::FixReview => "fix-review",
        _ => "fix-conflict",
    }
}

/// The first prompt of a builder. The builder of a task that assesses an objective commits
/// nothing, so its prompt asks for no commits, no checks, and no pull request, and does not tell it
/// to make the tasks that it adds wait for its own task or to add no task for work of its own change.
fn first_prompt(task: &task::Task, project: &Project, assesses: bool) -> String {
    let starts = if assesses {
        String::new()
    } else {
        format!(
            " The builder of a task that you add starts at once from the default branch, without the commits of this \
task. If the new task builds on or changes the code of this task, give it \"after\" with the id of this \
task, {}. Add no task for work that your own change does.",
            task.id
        )
    };
    let check = "Before you add a task, run `fab task list`, and `git log origin/HEAD` after `git fetch origin`. \
Add the task only if no open task and no commit on the default branch already does its work.";
    let work = if assesses {
        "Your task assesses an objective. Do what the task below says. Commit nothing, and stop. \
Code records the assessment, and no pull request follows.

Your assessment can add tasks, as the task below says."
    } else {
        "You have no GitHub credentials. Do not push. Commit your work on the current branch, in small commits \
that each have one subject. Run checks/all.sh before you stop, and fix what it finds. Leave nothing \
uncommitted. After you stop, code pushes your commits and opens a pull request. Later, this session \
resumes with the results of the checks and of an independent review, which you then fix.

To add tasks for other work that you find, write a JSON array of objects with \"title\" and \"body\" to \
the file $FAB_OUT/tasks.json."
    };
    let checkout = if project.name == project::FAB {
        "This checkout is the repository of the fab, on the branch of your task. Read AGENTS.md first, and \
obey it.".to_string()
    } else {
        format!(
            "This checkout is the repository {} of the project {}, on the branch of your task. The charter of \
the fab governs how you work on it: first read $FAB_CHARTER/README.md and each decision that it lists, \
and obey them. The charter and the trust record of this repository govern only its code, and do not \
override the charter of the fab. Then read the instructions of this repository, and obey them where \
the charter of the fab allows. Where a prompt names checks/all.sh, run the checks that this \
repository names instead.",
            project.repository, project.name
        )
    };
    format!(
        "You are the builder of a task of the fab: a software factory that improves its own code. \
{checkout}

{work} {check} To make a task wait, so that no builder starts it until the tasks that it waits for are done, \
give its object \"after\" (an array of the ids of existing tasks), \"after_entries\" (an array of the \
positions of earlier entries in the same array; the first entry is 1), or both.{starts} If the task needs a \
decision by the owner, write an object with \"question\", \"options\" (an array of strings), and \
\"recommendation\" to $FAB_OUT/decision.json, and stop. This session resumes with the answer.

The sandbox shows the host read-only. Of the host, only this checkout, your home directory, and \
$FAB_OUT are writable. The sandbox hides /home, /root, /tmp, /run/user, the home of the user, and \
the home of the fab, where the store and the runs are. Instead, $FAB_HOME is a read-only copy of \
the store and of the runs, from the start of your run, without the token of the agent. Read the \
store only with the command `fab`, not with SQL: for example `fab task show <id>`, and \
`fab events --subject task/<id>`, which gives the runs of a task and their reports. The prompt and the \
transcript of each run, and the output of each run that has ended, are in \
$FAB_HOME/tasks/<task>/runs/<run>. Here `fab` refuses \
each change: you add tasks and decisions only through $FAB_OUT. Each task that you add must be work \
that a builder in the same sandbox can do. Other work, such as work on the host or on GitHub, goes \
in a decision for the owner.

Your final message is your report. Say what you did, what remains, and what you did not verify.

## Task {}: {}

{}
",
        task.id, task.title, task.body
    )
}

/// Records the start of a run, and starts it. A new agent session gets the first prompt before
/// `prompt`.
fn begin(
    store: &mut Store,
    runner: &dyn Runner,
    session: &session::Session,
    task: &task::Task,
    why: &str,
    prompt: &str,
) -> Result<()> {
    let project = project::show(store, &task.project)?;
    let resume = runner.has_session(session.task, &session.agent_session);
    let prompt = if resume {
        prompt.to_string()
    } else {
        let assesses = objective::of_task(store, task.id)?.is_some();
        format!("{}\n{prompt}", first_prompt(task, &project, assesses))
    };
    let run = session::start_run(store, ACTOR, session.task, why)?;
    if let Err(err) = runner.start(&run, &project, &session.agent_session, resume, &prompt) {
        session::end_run(
            store,
            ACTOR,
            &run,
            None,
            &serde_json::Value::Null,
            &[],
            &format!("The run did not start: {err:#}"),
        )?;
        return Err(err);
    }
    Ok(())
}

/// Ends a run: pushes its commits, and then records its outputs and its end. When the forge
/// fails, the run stays open, and the next tick tries again.
fn finish(
    store: &mut Store,
    forges: &dyn Forges,
    run: &Run,
    exit: Option<i64>,
    output: Output,
    now: u64,
) -> Result<()> {
    let id = run.task;
    let session = session::get(store, id)?.expect("a run has a session");
    let task = task::show(store, id)?.task;
    if task.state != "open" {
        // The owner dropped the task while its builder ran: keep only the record of the run.
        return session::end_run(
            store,
            ACTOR,
            run,
            exit,
            &output.usage,
            &output.limits,
            &output.report,
        );
    }
    let Some(exit) = exit else {
        return lost(store, run, &output);
    };
    // Before any change, so that a run whose tasks the tick cannot add stays open, and the tick
    // records the error.
    check_waits(store, "tasks.json", &output.tasks)?;
    // The store, not the builder, says which objective a task assesses.
    let objective = objective::of_task(store, id)?;
    if let (Some(assessment), Some(_)) = (&output.assessment, objective) {
        check_waits(store, "assessment.json", &assessment.tasks)?;
    }
    // An assessment judges the default branch, so the commits of its builder go nowhere, and the
    // task is done when the tick records its assessment.
    anyhow::ensure!(
        objective.is_none() || !output.commits,
        "the builder made commits, but a task that assesses an objective makes no commits, so the tick pushed nothing and recorded nothing of the run"
    );
    let pushed = match objective {
        Some(_) => None,
        None => {
            let forge = forge_of(store, forges, id)?;
            forge.push(run, &branch(id))?.map(|head| (forge, head))
        }
    };
    let has_pr = match (&pushed, session.pr) {
        (Some((forge, head)), None) => {
            let body = format!(
                "## Goal\n\nTask {id}: {}\n\n{}\n\n## Report of the builder\n\n{}\n",
                task.title,
                demote(&task.body),
                demote(&output.report)
            );
            let pr = forge.open(&branch(id), &task.title, &body)?;
            session::set(store, ACTOR, id, Field::Pr, &pr.to_string())?;
            record(store, id, "pr.opened", json!({"pr": pr, "head": head}))?;
            true
        }
        // A retry after a failed comment pushes nothing new, so the store says what is reported.
        (Some((forge, head)), Some(pr))
            if reported(store, id)?.as_deref() != Some(head.as_str()) =>
        {
            forge.comment(
                pr,
                &format!("Report of the builder for {head}:\n\n{}", output.report),
            )?;
            record(store, id, "pr.pushed", json!({"pr": pr, "head": head}))?;
            true
        }
        (_, pr) => pr.is_some(),
    };
    session::end_run(
        store,
        ACTOR,
        run,
        Some(exit),
        &output.usage,
        &output.limits,
        &output.report,
    )?;
    let actor = format!("builder/task-{id}");
    // A resumed builder can write the tasks of its earlier runs again, so an open subtask with
    // the same title is not added again.
    let mut open: Vec<(String, i64)> = task::list(store, task::States::Open)?
        .into_iter()
        .filter(|t| t.parent == Some(id))
        .map(|t| (t.title, t.id))
        .collect();
    let mut added = Vec::new();
    // The id of each entry: the task that the tick adds, or the open subtask with its title.
    let mut ids: Vec<i64> = Vec::new();
    for new in &output.tasks {
        if let Some((_, existing)) = open.iter().find(|(title, _)| *title == new.title) {
            ids.push(*existing);
            continue;
        }
        let mut after = new.after.clone();
        after.extend(new.after_entries.iter().map(|&p| ids[p - 1]));
        after.sort_unstable();
        after.dedup();
        let task = task::add(store, &actor, &new.title, &new.body, Some(id), &after)?;
        added.push(task.id);
        ids.push(task.id);
        open.push((new.title.clone(), task.id));
    }
    let assessment = match (&output.assessment, objective) {
        (Some(assessment), Some(objective)) => {
            objective::assess(store, &actor, objective, id, assessment)?;
            Some((objective, assessment))
        }
        _ => None,
    };
    if let Some(d) = &output.decision {
        decision::ask(store, &actor, id, d)?;
    } else if at_limit(&output.report) {
        // The cause is the subscription, not the work, so the owner gets no question.
        let until = output.resets_at.filter(|&t| t > now).unwrap_or(now + WAIT);
        record(
            store,
            id,
            "run.limited",
            json!({"run": run.id, "reason": run.reason, "until": until}),
        )?;
    } else if let Some((objective, assessment)) = assessment {
        if !assessment.met && assessment.tasks.is_empty() {
            let question = format!(
                "Objective {objective} is unmet, and its assessment gives no tasks that meet it. The reasons:\n\n{}\n\nHow does the fab meet it?",
                assessment.reasons
            );
            decision::ask(store, ACTOR, id, &stuck(id, question))?;
        } else if !has_pr {
            // The assessment is the work of the task. Its tasks are open tasks of their own.
            task::done(store, ACTOR, id)?;
        }
    } else if !has_pr && added.is_empty() {
        let question = format!(
            "The builder made no commits (exit status {exit}). Its report:\n\n{}\n\nHow does the builder continue?",
            output.report
        );
        decision::ask(store, ACTOR, id, &stuck(id, question))?;
    } else if !has_pr {
        // Only the owner drops a task, so the owner decides whether the new tasks replace it.
        let drop = drop_task(id);
        let question = decision::Question {
            question: format!(
                "The builder made no commits, and split task {id} into the tasks {added:?}. Its report:\n\n{}\n\nDo the new tasks replace task {id}?",
                output.report
            ),
            options: vec![drop.clone(), GUIDE.to_string()],
            recommendation: Some(drop),
        };
        decision::ask(store, ACTOR, id, &question)?;
    }
    Ok(())
}

/// Ends a run that the host lost: a run with no exit status, for example because something
/// outside the fab stopped it. The cause is not the work, so the next tick resumes the session
/// with the same reason, and the owner gets a question only when the resume is lost too, so that
/// a cause that repeats does not loop.
///
/// A run with no exit status is lost even when it has a report, or files in its output: the
/// script of the run writes the exit status last, after the agent and after the bundle of its
/// commits, so the tick cannot tell a whole output from a part. So the tick takes nothing of it,
/// and pushes nothing. The commits stay in the clone of the task, and are in the bundle of the
/// next run.
fn lost(store: &mut Store, run: &Run, output: &Output) -> Result<()> {
    let id = run.task;
    session::end_run(
        store,
        ACTOR,
        run,
        None,
        &output.usage,
        &output.limits,
        &output.report,
    )?;
    if resumes_lost(store, run)? {
        let question = format!(
            "Run {} of task {id} was lost, as the run before it was: it ended with no exit status, for example because something outside the fab stopped it. Its report:\n\n{}\n\nHow does the builder continue?",
            run.id, output.report
        );
        return decision::ask(store, ACTOR, id, &stuck(id, question)).map(|_| ());
    }
    record(
        store,
        id,
        LOST,
        json!({"run": run.id, "reason": run.reason}),
    )
}

/// Refuses tasks of a builder that wait for a task that does not exist, or for an entry that is
/// not earlier.
fn check_waits(store: &Store, file: &str, tasks: &[NewTask]) -> Result<()> {
    for (i, new) in tasks.iter().enumerate() {
        for &a in &new.after {
            task::show(store, a)?;
        }
        for &p in &new.after_entries {
            anyhow::ensure!(
                (1..=i).contains(&p),
                "entry {} of {file} waits for entry {p}, which is not an earlier entry",
                i + 1
            );
        }
    }
    Ok(())
}

/// Whether the tick pushed to the pull request `pr` of a task a head other than `fed`, after the
/// builder got feedback about `fed`: then a forge that gives `fed` gives a stale head.
fn pushed_since_fed(store: &Store, task: i64, pr: i64, fed: &str) -> Result<bool> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        ..Default::default()
    };
    let events = event::list(store, &filter)?;
    let newest = events.iter().rfind(|e| {
        (e.kind == "session.set" && e.data["field"] == "fed_head")
            || (e.kind == "pr.pushed" && e.data["pr"] == pr)
    });
    Ok(newest.is_some_and(|e| e.kind == "pr.pushed" && e.data["head"] != fed))
}

/// The newest head of a task that the tick reported on its pull request.
fn reported(store: &Store, task: i64) -> Result<Option<String>> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        ..Default::default()
    };
    Ok(event::list(store, &filter)?
        .iter()
        .rfind(|e| e.kind == "pr.opened" || e.kind == "pr.pushed")
        .and_then(|e| e.data["head"].as_str().map(str::to_string)))
}

fn record(store: &mut Store, task: i64, kind: &str, data: serde_json::Value) -> Result<()> {
    store.change(|tx| event::record(tx, ACTOR, kind, &task::subject(task), &data))
}

/// Moves the headings of `text` down one level, so that they cannot end the goal section, which
/// the review reads.
fn demote(text: &str) -> String {
    text.lines()
        .map(|line| {
            if line.starts_with('#') {
                format!("#{line}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
