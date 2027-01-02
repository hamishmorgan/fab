//! Tests of the assessments of objectives.

use super::*;

/// Adds an objective that a daily routine assesses, and ticks, so that its assessment starts.
/// Gives the objective and the task of the assessment.
pub(super) fn assessing(fab: &mut Fab) -> (i64, i64) {
    let objective = crate::objective::add(&mut fab.store, "owner", "Tested", "A state.", 86400)
        .unwrap()
        .id;
    fab.tick();
    let task = fab.runner.started.borrow().last().unwrap().task;
    (objective, task)
}

pub(super) fn assessed(met: bool, tasks: &[&str]) -> Output {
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
    assert!(prompt.contains(
        "Before you add a task, run `fab task list`, and `git log origin/HEAD` after `git fetch origin`."
    ));
    assert!(
        prompt.contains("no open task and no commit on the default branch already does its work")
    );
    assert!(!prompt.contains("your own change"));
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
fn an_assessment_that_makes_commits_pushes_nothing_and_resumes_and_then_goes_to_the_owner() {
    let mut fab = Fab::new();
    let (id, task) = assessing(&mut fab);
    fab.end(task, Some("h1"), assessed(true, &[]));
    fab.tick();
    assert!(fab.forge.pushed.borrow().is_empty());
    assert!(fab.forge.opened.borrow().is_empty());
    assert_eq!(objective(&fab, id).state, "unknown");
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "open");
    // The builder resumes with the reason, with a prompt that asks for no commits.
    assert!(fab.open_decisions().is_empty());
    assert_eq!(fab.starts(), 2);
    let prompt = fab.last_prompt();
    assert!(prompt.contains("makes no commits"), "{prompt}");
    assert!(prompt.contains("Commit nothing"), "{prompt}");
    // The same refusal again goes to the owner, and ends the run.
    fab.end(task, Some("h1"), assessed(true, &[]));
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
    assert_eq!(objective(&fab, id).state, "unknown");
    assert_eq!(fab.starts(), 2, "the builder resumes with the reason");
    assert!(fab.last_prompt().contains("not an earlier entry"));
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
