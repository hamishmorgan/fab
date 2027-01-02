//! Tests of the tick, with a fake forge and a fake runner. This module has the shared helpers,
//! and each submodule has the tests of one subject.

use super::*;
use crate::gate::{Mergeable, Outcome};
use crate::project::Project;
use crate::trust::Level;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
struct FakeForge {
    prs: RefCell<HashMap<i64, gate::PullRequest>>,
    /// The head of the newest bundle of each task, which stays until a run makes a new one.
    pushes: RefCell<HashMap<i64, String>>,
    /// The tasks of the runs whose commits the tick pushed.
    pushed: RefCell<Vec<i64>>,
    /// The next open fails.
    fail_open: std::cell::Cell<bool>,
    /// The next comment fails.
    fail_comment: std::cell::Cell<bool>,
    opened: RefCell<Vec<(String, String, String)>>,
    comments: RefCell<Vec<(i64, String)>>,
    updated: RefCell<Vec<i64>>,
    /// The pull requests that the default branch on the forge has, in the order of their merge.
    merged: RefCell<Vec<(i64, String)>>,
    /// The merged pull requests that the mirror has: a fetch brings it up to date with `merged`.
    mirror: Rc<RefCell<Vec<(i64, String)>>>,
    review_requests: RefCell<Vec<i64>>,
    /// Each read of a pull request fails.
    break_pull_request: std::cell::Cell<bool>,
    /// GitHub refuses each review request, as for a pull request of the owner.
    refuse_reviews: std::cell::Cell<bool>,
    /// The answer of each update that the forge refuses without an error.
    refuse_updates: std::cell::Cell<Option<Update>>,
    /// The heads whose review ran again.
    reruns: RefCell<Vec<String>>,
    /// The body of the newest comment of the review workflow on each pull request.
    reviews: RefCell<HashMap<i64, String>>,
    /// The pull requests whose review comment the tick read.
    review_reads: RefCell<Vec<i64>>,
    /// Each push refuses the commits of the run, as the secret check does for a secret.
    refuse_push: std::cell::Cell<bool>,
}

impl Forge for FakeForge {
    fn pull_request(&self, number: i64) -> Result<gate::PullRequest> {
        if self.break_pull_request.get() {
            anyhow::bail!("the forge cannot read the pull request");
        }
        // A pull request that the test did not set waits for its checks.
        Ok(self.prs.borrow().get(&number).cloned().unwrap_or_else(|| {
            let mut pr = clean("new");
            pr.checks = Outcome::Pending;
            pr
        }))
    }
    fn push(&self, run: &Run, _branch: &str) -> Result<Option<String>> {
        if self.refuse_push.get() {
            return Err(refuse("the secret check found a secret"));
        }
        self.pushed.borrow_mut().push(run.task);
        Ok(self.pushes.borrow().get(&run.task).cloned())
    }
    fn open(&self, branch: &str, title: &str, body: &str) -> Result<i64> {
        if self.fail_open.replace(false) {
            anyhow::bail!("the forge failed");
        }
        let mut opened = self.opened.borrow_mut();
        opened.push((branch.into(), title.into(), body.into()));
        Ok(100 + opened.len() as i64)
    }
    fn comment(&self, number: i64, body: &str) -> Result<()> {
        if self.fail_comment.replace(false) {
            anyhow::bail!("the forge failed");
        }
        self.comments.borrow_mut().push((number, body.into()));
        Ok(())
    }
    fn update(&self, number: i64) -> Result<Update> {
        if let Some(refusal) = self.refuse_updates.get() {
            return Ok(refusal);
        }
        self.updated.borrow_mut().push(number);
        Ok(Update::Done)
    }
    fn request_review(&self, number: i64) -> Result<()> {
        self.review_requests.borrow_mut().push(number);
        if self.refuse_reviews.get() {
            anyhow::bail!("an account cannot review its own pull request");
        }
        Ok(())
    }
    fn merge(&self, number: i64, head: &str) -> Result<()> {
        self.merged.borrow_mut().push((number, head.into()));
        Ok(())
    }
    fn feedback(&self, number: i64, step: &Step) -> Result<String> {
        Ok(format!("feedback for #{number}: {step:?}"))
    }
    fn rerun_review(&self, head: &str) -> Result<()> {
        self.reruns.borrow_mut().push(head.into());
        Ok(())
    }
    fn review_comment(&self, number: i64) -> Result<Option<String>> {
        self.review_reads.borrow_mut().push(number);
        Ok(self.reviews.borrow().get(&number).cloned())
    }
    fn fetch(&self) -> Result<()> {
        *self.mirror.borrow_mut() = self.merged.borrow().clone();
        Ok(())
    }
}

struct Started {
    run: i64,
    task: i64,
    /// The name of the project whose repository the run clones.
    project: String,
    resume: bool,
    prompt: String,
    /// The merged pull requests that the mirror had at the start, which the sandbox fetches.
    main: Vec<(i64, String)>,
}

#[derive(Default)]
struct FakeRunner {
    started: RefCell<Vec<Started>>,
    /// The mirror of the forge.
    mirror: Rc<RefCell<Vec<(i64, String)>>>,
    /// The runs that ended, with their results.
    ended: RefCell<HashMap<i64, (Option<i64>, Output)>>,
    /// The next start fails.
    fail_start: std::cell::Cell<bool>,
    /// Each start fails.
    break_start: std::cell::Cell<bool>,
    /// The home of the fab, where the files of each run are.
    home: RefCell<std::path::PathBuf>,
}

impl Runner for FakeRunner {
    fn start(
        &self,
        run: &Run,
        project: &Project,
        _agent_session: &str,
        resume: bool,
        prompt: &str,
    ) -> Result<()> {
        if self.fail_start.replace(false) {
            anyhow::bail!("the sandbox failed");
        }
        if self.break_start.get() {
            anyhow::bail!("the sandbox is broken");
        }
        self.started.borrow_mut().push(Started {
            run: run.id,
            task: run.task,
            project: project.name.clone(),
            resume,
            prompt: prompt.into(),
            main: self.mirror.borrow().clone(),
        });
        Ok(())
    }
    fn state(&self, run: &Run) -> Result<RunState> {
        // As in the sandbox, a run that ended stays ended.
        Ok(match self.ended.borrow().get(&run.id) {
            Some((exit, output)) => RunState::Ended(*exit, Box::new(output.clone())),
            None => RunState::Running,
        })
    }
    fn has_session(&self, task: i64, _agent_session: &str) -> bool {
        self.started.borrow().iter().any(|s| s.task == task)
    }
    fn files(&self, run: &Run) -> std::path::PathBuf {
        let home = self.home.borrow().clone();
        crate::layout::Layout { home }.run(run.task, run.id)
    }
    fn new_session(&self) -> Result<String> {
        Ok("agent-session".into())
    }
}

/// The repository of the second project of the tests.
const SITE: &str = "owner/site";

/// The forges of the tests: one for the repository of the fab, and one for [`SITE`]. Each other
/// repository has no forge.
struct FakeForges<'a> {
    fab: &'a FakeForge,
    site: &'a FakeForge,
}

impl Forges for FakeForges<'_> {
    fn forge(&self, repository: &str) -> Result<&dyn Forge> {
        match repository {
            "hamishmorgan/fab" => Ok(self.fab),
            SITE => Ok(self.site),
            _ => anyhow::bail!("{repository} has no forge"),
        }
    }
}

struct Fab {
    _dir: tempfile::TempDir,
    store: Store,
    /// The forge of the repository of the fab.
    forge: FakeForge,
    /// The forge of [`SITE`].
    site: FakeForge,
    runner: FakeRunner,
    slots: usize,
    /// The time of the next tick, in seconds since 1970.
    now: u64,
}

impl Fab {
    fn new() -> Fab {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("store.db")).unwrap();
        let forge = FakeForge::default();
        let runner = FakeRunner {
            mirror: forge.mirror.clone(),
            ..FakeRunner::default()
        };
        Fab {
            _dir: dir,
            store,
            forge,
            site: FakeForge::default(),
            runner,
            slots: 2,
            now: 1_800_000_000,
        }
    }

    fn add(&mut self, title: &str) -> i64 {
        task::add(&mut self.store, "owner", title, "The body.", None, &[])
            .unwrap()
            .id
    }

    fn tick(&mut self) {
        let forges = FakeForges {
            fab: &self.forge,
            site: &self.site,
        };
        tick(
            &mut self.store,
            &forges,
            &self.runner,
            &Settings {
                slots: self.slots,
                now: self.now,
            },
        )
        .unwrap();
    }

    /// Ends the newest run of `task`, with `push` as the head that its commits make.
    fn end(&self, task: i64, push: Option<&str>, output: Output) {
        self.end_with(task, push, output, Some(0));
    }

    /// Ends the newest run of `task` with the exit status `exit`, and `push` as the head that its
    /// commits make.
    fn end_with(&self, task: i64, push: Option<&str>, mut output: Output, exit: Option<i64>) {
        let run = self
            .runner
            .started
            .borrow()
            .iter()
            .rev()
            .find(|s| s.task == task)
            .unwrap()
            .run;
        let project = task::show(&self.store, task).unwrap().task.project;
        let forge = if project == crate::project::FAB {
            &self.forge
        } else {
            &self.site
        };
        if let Some(head) = push {
            forge.pushes.borrow_mut().insert(task, head.into());
        }
        // As the bundle in the sandbox, the commits stay until the default branch has them.
        output.commits = forge.pushes.borrow().contains_key(&task);
        self.runner.ended.borrow_mut().insert(run, (exit, output));
    }

    /// Ends the newest run of `task` as the host loses it: with no exit status.
    fn lose(&self, task: i64, output: Output) {
        self.end_with(task, None, output, None);
    }

    fn report(text: &str) -> Output {
        Output {
            report: text.into(),
            ..Output::default()
        }
    }

    /// The number of errors that the tick recorded.
    fn failures(&self) -> usize {
        let all = crate::event::Filter::default();
        crate::event::list(&self.store, &all)
            .unwrap()
            .iter()
            .filter(|e| e.kind == "tick.failed")
            .count()
    }

    fn starts(&self) -> usize {
        self.runner.started.borrow().len()
    }

    fn last_prompt(&self) -> String {
        self.runner.started.borrow().last().unwrap().prompt.clone()
    }

    fn open_decisions(&self) -> Vec<decision::Decision> {
        decision::list(&self.store, false).unwrap()
    }

    fn answer_last(&mut self, answer: &str) {
        let id = self.open_decisions().last().unwrap().id;
        decision::answer(&mut self.store, "owner", id, answer).unwrap();
    }

    /// Gives task 1 a pull request in the state that `change` makes from a clean one.
    fn with_pr(&mut self, change: impl FnOnce(&mut gate::PullRequest)) -> i64 {
        let task = self.add("One");
        self.tick();
        self.end(task, Some("h1"), Fab::report("Done."));
        self.tick();
        let mut pr = clean("h1");
        change(&mut pr);
        self.forge.prs.borrow_mut().insert(101, pr);
        task
    }
}

fn clean(head: &str) -> gate::PullRequest {
    gate::PullRequest {
        open: true,
        merged: false,
        draft: false,
        mergeable: Mergeable::Yes,
        behind: false,
        checks: Outcome::Success,
        review: Outcome::Success,
        level: Level::Standard,
        head: head.into(),
        approved: None,
        age: 0,
        review_at: 0,
    }
}

/// The report of a run that stopped at the 5-hour usage limit, as the agent gives it.
const LIMIT: &str = "You've hit your 5-hour limit · resets 8:50pm (Europe/London)";

fn limited(resets_at: Option<u64>) -> Output {
    Output {
        resets_at,
        ..Fab::report(LIMIT)
    }
}

mod accepted;
mod assessments;
mod dropped;
mod errors;
mod feedback;
mod lost_runs;
mod merges;
mod output;
mod pace;
mod priority;
mod projects;
mod pull_request_states;
mod questions;
mod review_findings;
mod reviews;
mod runs;
mod steps;
mod usage_limits;
mod waits;
