//! Tests of the tick, with a fake forge and a fake runner.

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
    /// The pull requests and heads that the owner accepted.
    accepted: RefCell<Vec<(i64, String)>>,
    /// The heads whose review ran again.
    reruns: RefCell<Vec<String>>,
    /// The number of blocking findings of the review of each head.
    blocking: RefCell<HashMap<String, u64>>,
    /// The heads whose number of blocking findings the tick read.
    blocking_reads: RefCell<Vec<String>>,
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
    fn blocking(&self, _number: i64, head: &str) -> Result<Option<u64>> {
        self.blocking_reads.borrow_mut().push(head.into());
        Ok(self.blocking.borrow().get(head).copied())
    }
    fn fetch(&self) -> Result<()> {
        *self.mirror.borrow_mut() = self.merged.borrow().clone();
        Ok(())
    }
    fn accept(&self, number: i64, head: &str) -> Result<()> {
        self.accepted.borrow_mut().push((number, head.into()));
        // As on GitHub, the status of the review of the head is now a success.
        if let Some(pr) = self.prs.borrow_mut().get_mut(&number)
            && pr.head == head
        {
            pr.review = Outcome::Success;
        }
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
        accepted: None,
        age: 0,
        review_at: 0,
    }
}

#[test]
fn the_first_prompt_says_what_the_sandbox_hides() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.tick();
    let prompt = fab.last_prompt();
    assert!(prompt.contains("The sandbox shows the host read-only"));
    assert!(prompt.contains(
        "Of the host, only this checkout, your home directory, and $FAB_OUT are writable."
    ));
    assert!(prompt.contains("a builder in the same sandbox can do"));
    assert!(!prompt.contains("Do not read the store"));
    assert!(
        prompt
            .contains("a read-only copy of the store and of the runs, from the start of your run")
    );
    assert!(prompt.contains("Read the store only with the command `fab`, not with SQL"));
    assert!(prompt.contains("$FAB_HOME/tasks/<task>/runs/<run>"));
    assert!(prompt.contains("`fab` refuses each change"));
    assert!(!prompt.contains("Never read the transcripts of agent sessions"));
    assert!(prompt.contains("\"after\" (an array of the ids of existing tasks)"));
    assert!(prompt.contains("\"after_entries\" (an array of the positions of earlier entries"));
    assert!(prompt.contains(
        "The builder of a task that you add starts at once from the default branch, without the commits of this task."
    ));
    assert!(prompt.contains("give it \"after\" with the id of this task, 1."));
}

#[test]
fn a_tick_starts_open_tasks_up_to_the_slots() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.add("Two");
    fab.add("Three");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    let started = fab.runner.started.borrow();
    assert!(!started[0].resume);
    assert!(started[0].prompt.contains("## Task 1: One"));
    assert!(started[0].prompt.contains("The body."));
    drop(started);
    fab.tick();
    assert_eq!(fab.starts(), 2, "running tasks start no second run");
}

#[test]
fn the_commits_of_a_run_open_a_pull_request_with_the_goal() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, Some("h1"), Fab::report("## Done\n\nI did it."));
    fab.tick();
    let opened = fab.forge.opened.borrow();
    assert_eq!(opened.len(), 1);
    let (branch, title, body) = &opened[0];
    assert_eq!(branch, "task/1");
    assert_eq!(title, "One");
    assert!(body.starts_with("## Goal\n\nTask 1: One\n\nThe body."));
    assert!(
        body.contains("### Done"),
        "the report cannot end the goal: {body}"
    );
    drop(opened);
    let session = session::get(&fab.store, task).unwrap().unwrap();
    assert_eq!(session.pr, Some(101));
}

#[test]
fn a_run_without_commits_asks_the_owner_and_resumes_with_the_answer() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, Fab::report("I could not."));
    fab.tick();
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("I could not."));
    fab.tick();
    assert_eq!(fab.starts(), 1, "a task waits for its decision");

    fab.answer_last("Try harder.");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    let started = fab.runner.started.borrow();
    assert!(started[1].resume);
    assert!(started[1].prompt.contains("Try harder."));
    drop(started);
    fab.tick();
    assert_eq!(fab.starts(), 2, "an answer is given once");
}

#[test]
fn a_builder_can_add_tasks_and_ask_a_decision() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output: Output = serde_json::from_str(
        r#"{"report": "Asked.", "tasks": [{"title": "Two", "body": "More."}],
            "decision": {"question": "Which?", "options": ["a", "b"], "recommendation": "a"}}"#,
    )
    .unwrap();
    fab.end(task, None, output);
    fab.tick();
    let tasks = task::list(&fab.store, task::States::Open).unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[1].parent, Some(task));
    let events = event::list(
        &fab.store,
        &event::Filter {
            subject: Some("task/2".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(events[0].actor, "builder/task-1");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].question, "Which?");
    assert_eq!(open[0].options, vec!["a", "b"]);
}

/// A resumed builder can write the tasks of its earlier run again. A done subtask can be new work.
#[test]
fn a_builder_does_not_add_an_open_subtask_again() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let earlier = task::add(&mut fab.store, "builder/task-1", "Two", "", Some(task), &[]).unwrap();
    task::done(&mut fab.store, "owner", earlier.id).unwrap();
    task::add(
        &mut fab.store,
        "builder/task-1",
        "Three",
        "",
        Some(task),
        &[],
    )
    .unwrap();
    let output: Output = serde_json::from_str(
        r#"{"tasks": [{"title": "Two"}, {"title": "Three"}, {"title": "Four"}, {"title": "Four"}]}"#,
    )
    .unwrap();
    fab.end(task, None, output);
    fab.tick();
    let titles: Vec<String> = task::list(&fab.store, task::States::Open)
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(titles, vec!["One", "Three", "Two", "Four"]);
}

#[test]
fn a_builder_that_only_adds_tasks_splits_its_task() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output: Output =
        serde_json::from_str(r#"{"tasks": [{"title": "Two"}, {"title": "Three"}]}"#).unwrap();
    fab.end(task, None, output);
    fab.tick();
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "open");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "only the owner drops the task");
    assert_eq!(
        open[0].recommendation.as_deref(),
        Some(drop_task(task).as_str())
    );
}

#[test]
fn a_forge_failure_leaves_the_run_open_and_the_next_tick_tries_again() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, Some("h1"), Fab::report("Done."));
    fab.forge.fail_open.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    assert_eq!(session::open_runs(&fab.store).unwrap().len(), 1);
    fab.tick();
    assert_eq!(fab.forge.opened.borrow().len(), 1);
    assert!(session::open_runs(&fab.store).unwrap().is_empty());
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn a_failed_start_goes_to_the_owner() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.runner.fail_start.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    fab.tick();
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "the task does not wait without a decision");
    fab.answer_last("Try again.");
    fab.tick();
    assert_eq!(fab.starts(), 1, "the failed start did not start");
    let started = fab.runner.started.borrow();
    assert!(!started[0].resume, "the agent session is new");
    assert!(started[0].prompt.contains("You are the builder"));
    assert!(started[0].prompt.contains("Try again."));
}

#[test]
fn failed_checks_resume_the_builder_once_for_each_commit() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    assert!(fab.last_prompt().contains("feedback for #101: FixChecks"));
    assert!(fab.runner.started.borrow()[1].resume);

    // The builder stops with no new commit: the owner decides.
    fab.end(task, None, Fab::report("No idea."));
    fab.tick();
    fab.tick();
    assert_eq!(fab.starts(), 2);
    assert_eq!(fab.open_decisions().len(), 1);

    // After the answer, the builder resumes, and the tick can ask again.
    fab.answer_last("Look at the log.");
    fab.tick();
    assert_eq!(fab.starts(), 3);
    fab.end(task, None, Fab::report("Still no idea."));
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn a_new_commit_gets_new_feedback() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, Some("h2"), Fab::report("Fixed."));
    // The push changes the head of the pull request, and the new commit fails the review too.
    fab.forge.prs.borrow_mut().insert(101, {
        let mut pr = clean("h2");
        pr.review = Outcome::Failure;
        pr
    });
    fab.tick();
    assert_eq!(fab.forge.comments.borrow().len(), 1);
    assert_eq!(fab.starts(), 3);
    assert!(fab.last_prompt().contains("FixReview"));
}

#[test]
fn a_stale_head_from_the_forge_after_a_push_waits_for_the_next_tick() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, Some("h2"), Fab::report("Fixed."));
    // The tick pushes h2, but the forge still gives h1, which the builder got feedback about.
    fab.tick();
    assert_eq!(fab.forge.comments.borrow().len(), 1, "the tick pushed h2");
    assert!(
        fab.open_decisions().is_empty(),
        "the builder made a new commit"
    );
    assert_eq!(fab.starts(), 2);

    // When the forge gives h2, the builder gets the feedback about it.
    fab.forge.prs.borrow_mut().insert(101, {
        let mut pr = clean("h2");
        pr.review = Outcome::Failure;
        pr
    });
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 3);
    assert!(fab.last_prompt().contains("FixReview"));
}

#[test]
fn a_protected_change_merges_after_the_owner_approves_its_head_on_the_forge() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    fab.tick();
    assert_eq!(
        *fab.forge.review_requests.borrow(),
        vec![101],
        "the tick asks once"
    );
    assert!(
        fab.open_decisions().is_empty(),
        "the task waits for no decision"
    );
    assert!(fab.forge.merged.borrow().is_empty());

    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
    assert_eq!(fab.starts(), 1, "an approval does not resume the builder");
}

#[test]
fn a_new_head_of_a_protected_change_needs_a_new_review() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    {
        let mut prs = fab.forge.prs.borrow_mut();
        let pr = prs.get_mut(&101).unwrap();
        pr.approved = None;
        pr.head = "h2".into();
    }
    fab.tick();
    assert_eq!(*fab.forge.review_requests.borrow(), vec![101, 101]);
    assert!(fab.forge.merged.borrow().is_empty());
}

#[test]
fn a_review_that_ends_with_an_error_runs_again_after_a_wait_and_then_goes_to_the_owner() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.level = Level::Protected;
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    let reruns = |fab: &Fab| fab.forge.reruns.borrow().clone();
    fab.now += WAIT - 1;
    fab.tick();
    assert!(
        reruns(&fab).is_empty(),
        "the review runs again after a wait"
    );
    fab.now += 1;
    fab.tick();
    assert_eq!(reruns(&fab), vec!["h1"]);
    assert!(fab.open_decisions().is_empty());
    assert!(fab.forge.review_requests.borrow().is_empty());

    // Until the rerun gives a result, the old error is no question, and a long review after the
    // rerun is not stale.
    fab.tick();
    fab.forge.prs.borrow_mut().entry(101).and_modify(|pr| {
        pr.review = Outcome::Pending;
        pr.age = gate::STALE + WAIT;
    });
    fab.tick();
    assert_eq!(reruns(&fab), vec!["h1"]);
    assert!(fab.open_decisions().is_empty());

    // The same head ends with an error again: the owner decides.
    fab.now += 600;
    let now = fab.now;
    fab.forge.prs.borrow_mut().entry(101).and_modify(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = now;
    });
    fab.tick();
    fab.tick();
    assert_eq!(reruns(&fab), vec!["h1"]);
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("the review ended with an error"));
    assert_eq!(open[0].options.len(), 2);
}

#[test]
fn a_review_error_waits_for_the_usage_limit_to_reset_before_it_runs_again() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    // The run of another task stops at the usage limit.
    let other = fab.add("Two");
    fab.tick();
    let reset = fab.now + 3 * WAIT;
    fab.end(other, None, limited(Some(reset)));
    fab.tick();
    fab.now += WAIT;
    fab.tick();
    assert!(fab.forge.reruns.borrow().is_empty());
    fab.now = reset;
    fab.tick();
    assert_eq!(*fab.forge.reruns.borrow(), vec!["h1"]);
}

#[test]
fn a_rerun_of_the_review_that_gives_no_result_goes_to_the_owner() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    fab.now += WAIT;
    fab.tick();
    assert_eq!(fab.forge.reruns.borrow().len(), 1);
    fab.now += gate::STALE;
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    fab.now += 1;
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
    assert_eq!(fab.forge.reruns.borrow().len(), 1);
}

#[test]
fn a_new_head_gets_its_own_rerun_of_the_review() {
    let mut fab = Fab::new();
    let errored = fab.now;
    fab.with_pr(|pr| {
        pr.review = Outcome::Error;
        pr.review_at = errored;
    });
    fab.now += WAIT;
    fab.tick();
    fab.forge.prs.borrow_mut().entry(101).and_modify(|pr| {
        pr.head = "h2".into();
        pr.review_at = errored + WAIT + 1;
    });
    fab.now += WAIT + 1;
    fab.tick();
    assert_eq!(*fab.forge.reruns.borrow(), vec!["h1", "h2"]);
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn the_end_of_a_run_records_its_usage_and_report() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let usage = serde_json::json!({"cost_usd": 0.5, "turns": 3, "duration_ms": 9});
    fab.end(
        task,
        Some("h1"),
        Output {
            usage: usage.clone(),
            ..Fab::report("Done.")
        },
    );
    fab.tick();
    let events = crate::event::list(
        &fab.store,
        &crate::event::Filter {
            subject: Some(task::subject(task)),
            ..Default::default()
        },
    )
    .unwrap();
    let ended = events.iter().find(|e| e.kind == "run.ended").unwrap();
    assert_eq!(ended.data["usage"], usage);
    assert_eq!(ended.data["report"], "Done.");
}

#[test]
fn a_change_behind_the_default_branch_is_updated() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.behind = true);
    fab.tick();
    assert_eq!(*fab.forge.updated.borrow(), vec![101]);
    assert!(fab.forge.merged.borrow().is_empty());
}

#[test]
fn an_update_that_conflicts_resumes_the_builder_with_the_conflict() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.behind = true);
    fab.forge.refuse_updates.set(Some(Update::Conflict));
    fab.tick();
    assert_eq!(fab.starts(), 2);
    assert!(fab.last_prompt().contains("feedback for #101: FixConflict"));
    assert_eq!(fab.failures(), 0);
    assert!(fab.open_decisions().is_empty());

    // As for a conflict that the forge gives, a builder with no new commit goes to the owner.
    fab.end(task, None, Fab::report("No idea."));
    fab.tick();
    fab.tick();
    assert_eq!(fab.starts(), 2);
    assert_eq!(fab.failures(), 0);
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn one_change_merges_in_each_tick() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    fab.end(one, Some("h1"), Fab::report("Done."));
    fab.end(two, Some("h2"), Fab::report("Done."));
    fab.tick();
    fab.forge.prs.borrow_mut().insert(101, clean("h1"));
    fab.forge.prs.borrow_mut().insert(102, clean("h2"));
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
}

#[test]
fn a_run_after_a_merge_in_the_same_tick_sees_the_new_default_branch() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    fab.end(one, Some("h1"), Fab::report("Done."));
    fab.end(two, Some("h2"), Fab::report("Done."));
    fab.tick();
    fab.forge.prs.borrow_mut().insert(101, clean("h1"));
    let mut conflict = clean("h2");
    conflict.mergeable = Mergeable::Conflicting;
    fab.forge.prs.borrow_mut().insert(102, conflict);
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
    let started = fab.runner.started.borrow();
    let fix = started.last().unwrap();
    assert_eq!(fix.task, two);
    assert!(fix.prompt.contains("FixConflict"));
    assert_eq!(fix.main, vec![(101, "h1".to_string())]);
}

#[test]
fn a_merged_pull_request_finishes_its_task() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.merged = true);
    fab.tick();
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "done");
    fab.tick();
    assert_eq!(fab.starts(), 1);
}

#[test]
fn a_closed_pull_request_goes_to_the_owner_and_can_start_again() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.open = false);
    fab.tick();
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "open");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "only the owner drops the task");
    assert_eq!(
        open[0].recommendation.as_deref(),
        Some(drop_task(task).as_str())
    );

    fab.answer_last("Open it again.");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(task, Some("h1"), Fab::report("Same commits."));
    fab.tick();
    assert_eq!(fab.forge.opened.borrow().len(), 2, "a new pull request");
}

#[test]
fn feedback_whose_run_did_not_start_is_given_again() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.runner.fail_start.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    fab.tick();
    assert!(
        fab.open_decisions().is_empty(),
        "the builder did not get the feedback"
    );
    assert_eq!(fab.starts(), 2);
    assert!(fab.last_prompt().contains("FixChecks"));
}

#[test]
fn an_error_of_one_task_does_not_stop_the_others() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    fab.end(one, Some("h1"), Fab::report("Done."));
    fab.end(two, Some("h2"), Fab::report("Done."));
    fab.forge.fail_open.set(true);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    assert_eq!(
        fab.forge.opened.borrow().len(),
        1,
        "the other task opens its pull request"
    );
}

#[test]
fn the_same_error_twice_goes_to_the_owner_once() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, Some("h1"), Fab::report("Done."));
    for _ in 0..3 {
        fab.forge.fail_open.set(true);
        fab.tick();
    }
    fab.forge.fail_open.set(false);
    assert_eq!(fab.failures(), 2, "the task waits for the owner after two");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("the forge failed"));

    fab.answer_last("Try again.");
    fab.tick();
    assert_eq!(fab.starts(), 2, "the answer resumes the builder");
    assert!(fab.last_prompt().contains("Try again."));
    fab.end(task, Some("h1"), Fab::report("Again."));
    fab.tick();
    assert_eq!(
        fab.forge.opened.borrow().len(),
        1,
        "the commits of the first run open the pull request"
    );
}

#[test]
fn a_report_whose_comment_failed_is_posted_by_the_retry() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(1, Some("h2"), Fab::report("Fixed."));
    fab.forge.fail_comment.set(true);
    fab.tick();
    assert!(fab.forge.comments.borrow().is_empty());
    fab.tick();
    let comments = fab.forge.comments.borrow();
    assert_eq!(comments.len(), 1);
    assert!(comments[0].1.contains("h2") && comments[0].1.contains("Fixed."));
}

#[test]
fn a_run_without_new_commits_posts_no_report() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.tick();
    fab.end(1, Some("h1"), Fab::report("Nothing to fix."));
    fab.tick();
    assert!(fab.forge.comments.borrow().is_empty());
}

#[test]
fn the_run_of_a_dropped_task_opens_no_pull_request() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    task::drop(&mut fab.store, "owner", task, "Not needed.").unwrap();
    fab.end(task, Some("h1"), Fab::report("Done."));
    fab.tick();
    assert!(fab.forge.opened.borrow().is_empty());
    assert!(fab.open_decisions().is_empty());
    assert!(session::open_runs(&fab.store).unwrap().is_empty());
}

#[test]
fn a_dropped_task_does_not_start() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    task::drop(&mut fab.store, "owner", task, "Not needed.").unwrap();
    fab.tick();
    assert_eq!(fab.starts(), 0);
}

#[test]
fn the_option_to_drop_a_task_names_the_command_to_drop_it() {
    assert!(drop_task(7).contains("fab task drop 7 --reason"));
}

#[test]
fn a_refused_review_request_leaves_the_change_waiting() {
    let mut fab = Fab::new();
    fab.forge.refuse_reviews.set(true);
    fab.with_pr(|pr| pr.level = Level::Protected);
    for _ in 0..3 {
        fab.tick();
    }
    assert_eq!(fab.failures(), 0);
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "a notice tells the owner");
    assert!(open[0].notice);
    assert_eq!(
        *fab.forge.review_requests.borrow(),
        vec![101],
        "asked once for the head"
    );
    assert_eq!(fab.starts(), 1);
    assert!(fab.forge.merged.borrow().is_empty());

    fab.answer_last("ok");
    fab.tick();
    assert_eq!(fab.starts(), 1, "the answer of a notice resumes no builder");
    assert!(
        fab.open_decisions().is_empty(),
        "and the tick does not ask again"
    );
    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
}

#[test]
fn a_start_that_fails_each_time_goes_to_the_owner_once() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.checks = Outcome::Failure);
    fab.runner.break_start.set(true);
    for _ in 0..4 {
        fab.tick();
    }
    assert_eq!(fab.failures(), 2, "the tick stops trying after two");
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(open[0].question.contains("the sandbox is broken"));
}

#[test]
fn a_notice_does_not_hold_the_merge() {
    let mut fab = Fab::new();
    fab.forge.refuse_reviews.set(true);
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
    assert_eq!(fab.starts(), 1);
}

#[test]
fn an_open_notice_does_not_stop_a_question_about_an_error() {
    let mut fab = Fab::new();
    fab.forge.refuse_reviews.set(true);
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1, "the notice");
    fab.forge.break_pull_request.set(true);
    for _ in 0..3 {
        fab.tick();
    }
    assert_eq!(fab.failures(), 2);
    let questions: Vec<_> = fab
        .open_decisions()
        .into_iter()
        .filter(|d| !d.notice)
        .collect();
    assert_eq!(questions.len(), 1);
    assert!(
        questions[0]
            .question
            .contains("cannot read the pull request")
    );
}

/// The report of a run that stopped at the 5-hour usage limit, as the agent gives it.
const LIMIT: &str = "You've hit your 5-hour limit · resets 8:50pm (Europe/London)";

fn limited(resets_at: Option<u64>) -> Output {
    Output {
        resets_at,
        ..Fab::report(LIMIT)
    }
}

#[test]
fn a_run_at_the_usage_limit_waits_for_the_reset_and_resumes_with_the_same_reason() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(task, None, limited(Some(fab.now + 3600)));
    fab.tick();
    // No question for the owner, and no runs until the reset, also for other tasks.
    fab.add("Two");
    fab.now += 3599;
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);

    fab.now += 1;
    fab.tick();
    assert_eq!(fab.starts(), 4);
    {
        let started = fab.runner.started.borrow();
        assert_eq!(started[2].task, task);
        assert!(started[2].resume);
        assert!(started[2].prompt.contains("usage limit"));
    }
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "fix-review");

    // The retry ends as any run does.
    fab.end(task, None, Fab::report("No idea."));
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn a_run_at_the_usage_limit_with_no_reset_time_waits_for_a_while() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, limited(None));
    fab.tick();
    fab.now += WAIT - 1;
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 1);
    fab.now += 1;
    fab.tick();
    assert_eq!(fab.starts(), 2);
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "start");
}

#[test]
fn a_report_that_only_mentions_the_usage_limit_is_not_a_stop_at_the_limit() {
    assert!(at_limit(LIMIT));
    assert!(!at_limit(&format!(
        "The run of task 14 ended with \"{LIMIT}\"."
    )));
    assert!(!at_limit("Done."));
}

#[test]
fn a_retry_after_the_usage_limit_that_did_not_start_is_tried_again() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, None, limited(Some(fab.now + 60)));
    fab.tick();
    fab.now += 60;
    fab.runner.fail_start.set(true);
    fab.tick();
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 3);
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "fix-review");
}

#[test]
fn a_retry_after_the_usage_limit_that_fails_each_time_goes_to_the_owner_once() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.end(task, None, limited(Some(fab.now + 60)));
    fab.tick();
    fab.now += 60;
    fab.runner.break_start.set(true);
    fab.tick();
    fab.tick();
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn a_later_stop_at_the_usage_limit_with_an_earlier_reset_does_not_end_the_pause() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(one, None, limited(Some(fab.now + 5 * 3600)));
    fab.tick();
    fab.end(two, None, limited(None));
    fab.tick();
    fab.now += WAIT;
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.now += 5 * 3600 - WAIT;
    fab.tick();
    assert_eq!(fab.starts(), 4);
}

#[test]
fn the_tick_fires_the_routines_before_it_starts_runs() {
    let mut fab = Fab::new();
    let every = crate::routine::Trigger::Every(3600);
    crate::routine::add(&mut fab.store, "owner", "Look", "Look at it.", &every).unwrap();
    fab.tick();
    let tasks = task::list(&fab.store, task::States::Open).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].routine, Some(1));
    assert_eq!(fab.starts(), 1);
    assert!(fab.last_prompt().contains("## Task 1: Look\n\nLook at it."));
    // The time of the tick decides when a schedule is due.
    task::done(&mut fab.store, "owner", 1).unwrap();
    fab.now += 3599;
    fab.tick();
    assert!(
        task::list(&fab.store, task::States::Open)
            .unwrap()
            .is_empty()
    );
    fab.now += 1;
    fab.tick();
    assert_eq!(task::list(&fab.store, task::States::Open).unwrap().len(), 1);
}

#[test]
fn a_task_that_waits_does_not_start_or_take_a_slot_until_its_last_wait_is_done() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    let three = task::add(&mut fab.store, "owner", "Three", "", None, &[one, two])
        .unwrap()
        .id;
    let four = fab.add("Four");
    fab.slots = 3;
    fab.tick();
    let started: Vec<i64> = fab.runner.started.borrow().iter().map(|s| s.task).collect();
    assert_eq!(
        started,
        vec![one, two, four],
        "a task that waits takes no slot"
    );

    task::done(&mut fab.store, "owner", one).unwrap();
    fab.end(one, None, Fab::report("Dropped."));
    fab.tick();
    assert_eq!(
        fab.starts(),
        3,
        "a task waits while one of its waits is open"
    );
    task::done(&mut fab.store, "owner", two).unwrap();
    fab.end(two, None, Fab::report("Dropped."));
    fab.tick();
    assert_eq!(fab.starts(), 4);
    assert_eq!(fab.runner.started.borrow()[3].task, three);
}

#[test]
fn a_builder_entry_can_wait_for_tasks_and_for_earlier_entries() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    let other = fab.add("Other");
    fab.tick();
    let output: Output = serde_json::from_str(&format!(
        r#"{{"tasks": [{{"title": "Two"}}, {{"title": "Three", "after": [{other}], "after_entries": [1]}}]}}"#
    ))
    .unwrap();
    fab.end(task, Some("h1"), output);
    fab.tick();
    let tasks = task::list(&fab.store, task::States::Open).unwrap();
    let two = tasks.iter().find(|t| t.title == "Two").unwrap();
    let three = tasks.iter().find(|t| t.title == "Three").unwrap();
    assert_eq!(two.after, Vec::<i64>::new());
    assert_eq!(three.after, vec![other, two.id]);
    assert!(three.waiting);
    assert_eq!(fab.failures(), 0);
}

#[test]
fn a_builder_entry_that_waits_for_a_later_entry_or_a_missing_task_adds_no_tasks() {
    for after in [
        r#""after_entries": [2]"#,
        r#""after_entries": [1]"#,
        r#""after": [9]"#,
    ] {
        let mut fab = Fab::new();
        let task = fab.add("One");
        fab.tick();
        let output: Output = serde_json::from_str(&format!(
            r#"{{"tasks": [{{"title": "Two", {after}}}, {{"title": "Three"}}]}}"#
        ))
        .unwrap();
        fab.end(task, Some("h1"), output);
        fab.tick();
        assert_eq!(fab.failures(), 1, "{after}");
        assert_eq!(task::list(&fab.store, task::States::Open).unwrap().len(), 1);
        assert_eq!(
            session::open_runs(&fab.store).unwrap().len(),
            1,
            "the run stays open"
        );
    }
}

/// Adds an objective that a daily routine assesses, and ticks, so that its assessment starts.
/// Gives the objective and the task of the assessment.
fn assessing(fab: &mut Fab) -> (i64, i64) {
    let objective = crate::objective::add(&mut fab.store, "owner", "Tested", "A state.", 86400)
        .unwrap()
        .id;
    fab.tick();
    let task = fab.runner.started.borrow().last().unwrap().task;
    (objective, task)
}

fn assessed(met: bool, tasks: &[&str]) -> Output {
    Output {
        report: "Assessed.".into(),
        assessment: Some(crate::objective::Assessment {
            met,
            reasons: "The reasons.".into(),
            tasks: tasks
                .iter()
                .map(|t| NewTask {
                    title: t.to_string(),
                    body: String::new(),
                    after: vec![],
                    after_entries: vec![],
                })
                .collect(),
        }),
        ..Output::default()
    }
}

fn objective(fab: &Fab, id: i64) -> crate::objective::Objective {
    crate::objective::show(&fab.store, id).unwrap().objective
}

#[test]
fn the_tick_records_an_assessment_and_finishes_its_task() {
    let mut fab = Fab::new();
    let (id, task) = assessing(&mut fab);
    assert!(fab.last_prompt().contains("Assess objective 1"));
    fab.end(task, None, assessed(true, &[]));
    fab.tick();
    let objective = objective(&fab, id);
    assert_eq!(objective.state, "met");
    assert_eq!(objective.reasons.as_deref(), Some("The reasons."));
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "done");
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn the_first_prompt_of_an_assessment_asks_for_no_commits() {
    let mut fab = Fab::new();
    assessing(&mut fab);
    let prompt = fab.last_prompt();
    assert!(prompt.contains("Assess objective 1"));
    assert!(prompt.contains("Commit nothing"));
    assert!(prompt.contains("$FAB_OUT/assessment.json"));
    assert!(!prompt.contains("Commit your work"));
    assert!(!prompt.contains("checks/all.sh"));
    assert!(!prompt.contains("opens a pull request"));
    assert!(!prompt.contains("$FAB_OUT/tasks.json"));
    assert!(prompt.contains("The sandbox shows the host read-only"));
    assert!(!prompt.contains("Never read the transcripts of agent sessions"));
    assert!(prompt.contains("\"after_entries\" (an array of the positions of earlier entries"));
    assert!(prompt.contains("$FAB_OUT/decision.json"));
    assert!(!prompt.contains("without the commits of this task"));
}

#[test]
fn an_assessment_pushes_nothing() {
    let mut fab = Fab::new();
    let (_, task) = assessing(&mut fab);
    fab.end(task, None, assessed(true, &[]));
    fab.tick();
    assert!(fab.forge.pushed.borrow().is_empty());
}

#[test]
fn an_assessment_that_makes_commits_pushes_nothing_and_goes_to_the_owner() {
    let mut fab = Fab::new();
    let (id, task) = assessing(&mut fab);
    fab.end(task, Some("h1"), assessed(true, &[]));
    fab.tick();
    assert!(fab.forge.pushed.borrow().is_empty());
    assert!(fab.forge.opened.borrow().is_empty());
    assert_eq!(fab.failures(), 1);
    assert_eq!(objective(&fab, id).state, "unknown");
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "open");
    // The same error twice goes to the owner, and ends the run.
    fab.tick();
    let decisions = fab.open_decisions();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].task, task);
    assert!(decisions[0].question.contains("makes no commits"));
    assert!(session::open_runs(&fab.store).unwrap().is_empty());
    assert!(fab.forge.opened.borrow().is_empty());
}

#[test]
fn the_tasks_of_an_unmet_assessment_are_added_as_subtasks() {
    let mut fab = Fab::new();
    let (id, task) = assessing(&mut fab);
    fab.end(task, None, assessed(false, &["Add a test"]));
    fab.tick();
    assert_eq!(objective(&fab, id).state, "unmet");
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "done");
    let open = task::list(&fab.store, task::States::Open).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].title.as_str(), open[0].parent),
        ("Add a test", Some(task))
    );
    assert_eq!(fab.starts(), 2);
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn an_unmet_assessment_with_no_tasks_goes_to_the_owner() {
    let mut fab = Fab::new();
    let (id, task) = assessing(&mut fab);
    fab.end(task, None, assessed(false, &[]));
    fab.tick();
    assert_eq!(objective(&fab, id).state, "unmet");
    let decisions = fab.open_decisions();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].task, task);
    assert!(decisions[0].question.contains("The reasons."));
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "open");
}

#[test]
fn an_assessment_resumes_with_prompts_that_ask_for_no_commits() {
    let mut fab = Fab::new();
    let (_, task) = assessing(&mut fab);
    fab.end(task, None, assessed(false, &[]));
    fab.tick();
    fab.answer_last("Look again.");
    fab.tick();
    let answer = fab.last_prompt();
    assert!(answer.contains("Look again."));
    fab.end(task, None, limited(None));
    fab.tick();
    fab.now += WAIT;
    fab.tick();
    let limit = fab.last_prompt();
    assert!(limit.contains("usage limit"));
    for prompt in [answer, limit] {
        assert!(prompt.contains("Commit nothing"));
        assert!(prompt.contains("$FAB_OUT/assessment.json"));
        assert!(!prompt.contains("checks/all.sh"));
    }
}

#[test]
fn a_builder_output_cannot_change_an_objective() {
    let mut fab = Fab::new();
    let (id, assessment) = assessing(&mut fab);
    // The builder of a task that assesses no objective writes an assessment.
    let other = fab.add("Two");
    fab.tick();
    fab.end(other, Some("h1"), assessed(false, &["Lower the standard"]));
    fab.tick();
    assert_eq!(objective(&fab, id).state, "unknown");
    let details = crate::objective::show(&fab.store, id).unwrap();
    assert!(details.assessments.is_empty());
    assert!(details.tasks.is_empty());
    assert_eq!(
        task::show(&fab.store, assessment).unwrap().task.state,
        "open"
    );
}

#[test]
fn the_assessment_of_an_objective_that_retired_during_the_run_is_not_recorded() {
    let mut fab = Fab::new();
    let (id, task) = assessing(&mut fab);
    crate::objective::retire(&mut fab.store, "owner", id).unwrap();
    fab.end(task, None, assessed(false, &["Add a test"]));
    fab.tick();
    assert_eq!(objective(&fab, id).state, "unknown");
    assert!(
        task::list(&fab.store, task::States::Open)
            .unwrap()
            .is_empty()
    );
    assert_eq!(fab.failures(), 0);
}

#[test]
fn an_assessment_whose_entry_waits_for_a_later_entry_changes_nothing() {
    let mut fab = Fab::new();
    let (id, task) = assessing(&mut fab);
    let mut output = assessed(false, &["Two", "Three"]);
    output.assessment.as_mut().unwrap().tasks[0].after_entries = vec![2];
    fab.end(task, None, output);
    fab.tick();
    assert_eq!(fab.failures(), 1);
    assert_eq!(objective(&fab, id).state, "unknown");
    assert_eq!(
        session::open_runs(&fab.store).unwrap().len(),
        1,
        "the run stays open"
    );
}

#[test]
fn the_owner_ends_the_pause_at_the_usage_limit_and_a_later_stop_pauses_again() {
    let mut fab = Fab::new();
    let one = fab.add("One");
    let two = fab.add("Two");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(one, None, limited(Some(fab.now + 5 * 3600)));
    fab.end(two, None, limited(Some(fab.now + 5 * 3600)));
    fab.tick();
    assert_eq!(fab.starts(), 2);
    // The owner knows that the limit no longer holds, for example after a change of plan.
    super::resume(&mut fab.store, "owner").unwrap();
    fab.tick();
    assert_eq!(fab.starts(), 4);
    {
        let started = fab.runner.started.borrow();
        assert!(started[2].resume && started[3].resume);
        assert!(started[2].prompt.contains("usage limit"));
    }
    let resumed = event::list(
        &fab.store,
        &event::Filter {
            kind: Some("fab.resumed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].actor, "owner");
    // A stop at the limit after the resume pauses the tick again.
    fab.end(one, None, limited(Some(fab.now + 3600)));
    fab.tick();
    fab.add("Three");
    fab.tick();
    assert_eq!(fab.starts(), 4);
}

#[test]
fn an_update_that_is_not_needed_waits_and_records_no_update() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.behind = true);
    fab.forge.refuse_updates.set(Some(Update::NotNeeded));
    fab.tick();
    let events = crate::event::list(
        &fab.store,
        &crate::event::Filter {
            subject: Some(task::subject(task)),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(events.iter().all(|e| e.kind != "pr.updated"));
    assert_eq!(fab.failures(), 0);
    assert!(fab.open_decisions().is_empty());
    assert!(fab.forge.merged.borrow().is_empty());
}

#[test]
fn an_update_that_stays_not_needed_for_the_same_head_goes_to_the_owner() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.behind = true);
    fab.forge.refuse_updates.set(Some(Update::NotNeeded));
    fab.tick();
    fab.now += gate::STALE;
    fab.tick();
    assert!(fab.open_decisions().is_empty(), "the tick waits a while");
    fab.now += 1;
    fab.tick();
    fab.tick();
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1);
    assert!(
        open[0]
            .question
            .contains("update-branch finds nothing to merge")
    );
    assert!(fab.forge.merged.borrow().is_empty());
}

#[test]
fn a_new_head_waits_again_for_an_update_that_is_not_needed() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.behind = true);
    fab.forge.refuse_updates.set(Some(Update::NotNeeded));
    fab.tick();
    fab.now += gate::STALE;
    fab.forge
        .prs
        .borrow_mut()
        .entry(101)
        .and_modify(|pr| pr.head = "h2".into());
    fab.tick();
    fab.now += 1;
    fab.tick();
    assert!(fab.open_decisions().is_empty());
}

#[test]
fn a_lost_run_resumes_with_the_same_reason_and_a_second_loss_goes_to_the_owner() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.lose(task, Output::default());
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 3);
    {
        let started = fab.runner.started.borrow();
        assert!(started[2].resume);
        assert!(started[2].prompt.contains("lost"));
        assert!(started[2].prompt.contains("$FAB_OUT"));
    }
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs.last().unwrap().reason, "fix-review");

    // The same cause again: the owner decides.
    fab.lose(task, Output::default());
    fab.tick();
    fab.tick();
    assert_eq!(fab.starts(), 3);
    let decisions = fab.open_decisions();
    assert_eq!(decisions.len(), 1);
    assert!(decisions[0].question.contains("lost"));

    // After the answer, a loss resumes again with no question.
    fab.answer_last("Try again.");
    fab.tick();
    assert_eq!(fab.starts(), 4);
    fab.lose(task, Output::default());
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 5);
}

#[test]
fn a_lost_first_run_resumes_instead_of_asking_the_owner() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.lose(task, Output::default());
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);
    let runs = session::runs(&fab.store, task).unwrap();
    assert_eq!(runs[0].exit, None);
    assert!(runs[0].ended_at.is_some());
    assert_eq!(runs[1].reason, "start");
}

#[test]
fn the_tick_takes_nothing_of_the_output_of_a_lost_run() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output = Output {
        report: "Done.".into(),
        tasks: vec![NewTask {
            title: "More".into(),
            body: String::new(),
            after: vec![],
            after_entries: vec![],
        }],
        decision: Some(decision::Question {
            question: "Which?".into(),
            options: vec!["A".into(), "B".into()],
            recommendation: None,
        }),
        ..Output::default()
    };
    fab.forge.pushes.borrow_mut().insert(task, "h1".into());
    fab.lose(task, output);
    fab.tick();
    assert!(fab.forge.pushed.borrow().is_empty());
    assert!(fab.forge.opened.borrow().is_empty());
    assert!(fab.open_decisions().is_empty());
    assert_eq!(task::list(&fab.store, task::States::Open).unwrap().len(), 1);
    assert_eq!(fab.starts(), 2);
}

#[test]
fn a_retry_after_a_lost_run_that_did_not_start_is_tried_again() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    fab.lose(task, Output::default());
    fab.runner.fail_start.set(true);
    fab.tick();
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);
    // The run that started retries the lost run, so its loss goes to the owner.
    fab.lose(task, Output::default());
    fab.tick();
    assert_eq!(fab.open_decisions().len(), 1);
}

#[test]
fn a_lost_assessment_resumes_with_a_prompt_that_asks_for_no_commits() {
    let mut fab = Fab::new();
    let (_, task) = assessing(&mut fab);
    fab.lose(task, Output::default());
    fab.tick();
    let prompt = fab.last_prompt();
    assert!(prompt.contains("lost"));
    assert!(prompt.contains("Commit nothing"));
}

#[test]
fn the_owner_accepts_a_change_whose_review_has_blocking_findings() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| {
        pr.review = Outcome::Failure;
        pr.accepted = Some("h1".into());
    });
    fab.tick();
    assert_eq!(*fab.forge.accepted.borrow(), vec![(101, "h1".to_string())]);
    assert_eq!(fab.starts(), 1, "an acceptance does not resume the builder");
    let accepted = crate::event::list(
        &fab.store,
        &crate::event::Filter {
            subject: Some(task::subject(task)),
            kind: Some("pr.accepted".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(accepted.len(), 1);
    assert_eq!(accepted[0].data["head"], "h1");
    // The status of the review is now a success, so the next tick merges.
    fab.tick();
    assert_eq!(*fab.forge.merged.borrow(), vec![(101, "h1".to_string())]);
    assert_eq!(fab.forge.accepted.borrow().len(), 1);
}

impl Fab {
    /// The states of the pull requests of `task` that the tick recorded, oldest first.
    fn states(&self, task: i64) -> Vec<serde_json::Value> {
        let filter = event::Filter {
            subject: Some(task::subject(task)),
            kind: Some(pr_state::KIND.into()),
            ..Default::default()
        };
        event::list(&self.store, &filter)
            .unwrap()
            .into_iter()
            .map(|e| e.data)
            .collect()
    }
}

/// A state of pull request 101 with the commit `head`.
fn state(head: &str, checks: &str, review: &str, approval: serde_json::Value) -> serde_json::Value {
    json!({"pr": 101, "head": head, "checks": checks, "review": review, "blocking": null, "approval": approval})
}

#[test]
fn the_tick_records_each_change_of_the_state_of_a_pull_request_once() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    fab.tick();
    assert_eq!(
        fab.states(task),
        vec![
            // The tick read the pull request once before the test set it.
            state("new", "pending", "success", json!(null)),
            state("h1", "success", "success", json!("waits")),
        ]
    );
    fab.forge.prs.borrow_mut().get_mut(&101).unwrap().approved = Some("h1".into());
    fab.tick();
    let approved = state("h1", "success", "success", json!("approved"));
    assert_eq!(fab.states(task).last(), Some(&approved));
    // fab task show gives the newest state.
    let shown = serde_json::to_value(task::show(&fab.store, task).unwrap()).unwrap();
    assert_eq!(shown["pull_request"], approved);
}

#[test]
fn a_protected_change_that_fails_its_checks_needs_the_approval_after_them() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| {
        pr.level = Level::Protected;
        pr.checks = Outcome::Failure;
    });
    fab.tick();
    assert_eq!(
        fab.states(task).last(),
        Some(&state("h1", "failure", "success", json!("needed")))
    );
}

#[test]
fn the_state_of_a_failed_review_gives_its_blocking_findings_which_the_tick_reads_once() {
    let mut fab = Fab::new();
    fab.forge.blocking.borrow_mut().insert("h1".into(), 2);
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, None, Fab::report("I disagree with the finding."));
    fab.tick();
    fab.tick();
    let mut failed = state("h1", "success", "failure", json!(null));
    failed["blocking"] = json!(2);
    assert_eq!(fab.states(task).len(), 2);
    assert_eq!(fab.states(task).last(), Some(&failed));
    assert_eq!(*fab.forge.blocking_reads.borrow(), vec!["h1".to_string()]);
}

#[test]
fn a_count_of_blocking_findings_that_the_forge_did_not_give_is_read_again() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    // The comment of the review comes after the first read.
    fab.forge.blocking.borrow_mut().insert("h1".into(), 2);
    fab.end(task, None, Fab::report("I disagree with the finding."));
    fab.tick();
    fab.tick();
    let unknown = state("h1", "success", "failure", json!(null));
    let mut counted = unknown.clone();
    counted["blocking"] = json!(2);
    assert_eq!(fab.states(task)[1..], [unknown, counted]);
    assert_eq!(
        *fab.forge.blocking_reads.borrow(),
        vec!["h1".to_string(); 2]
    );
}

mod projects;
