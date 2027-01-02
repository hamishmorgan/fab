//! Tests of the questions that the tick asks the owner: each says in plain words what happened,
//! the evidence, what each option does with its exact command, and the recommended option and why.

use super::assessments::{assessed, assessing};
use super::*;

/// The only open question, which the test checks for plain words.
pub(super) fn question(fab: &Fab) -> decision::Decision {
    let open = fab.open_decisions();
    assert_eq!(open.len(), 1, "one question: {open:?}");
    let d = open.into_iter().next().unwrap();
    for name in [
        "FixChecks",
        "FixReview",
        "FixConflict",
        "How does the builder continue?",
    ] {
        assert!(
            !d.question.contains(name),
            "a name from the code: {}",
            d.question
        );
    }
    assert!(d.question.contains("Recommended: "), "{}", d.question);
    let ask = d.question.split("Recommended: ").next().unwrap();
    assert!(
        ask.trim_end().ends_with('?'),
        "no specific question: {}",
        d.question
    );
    assert!(d.options.len() >= 2, "{:?}", d.options);
    for option in &d.options {
        assert!(
            option.contains('`'),
            "an option without a command: {option}"
        );
    }
    let recommended = d.recommendation.as_deref().unwrap();
    assert!(d.options.iter().any(|o| o == recommended));
    d
}

/// The option that answers this decision gives the command to answer it.
pub(super) fn answers(d: &decision::Decision) -> bool {
    let command = format!("`fab decision answer {} ", d.id);
    d.options.iter().any(|o| o.contains(&command))
}

const LINK: &str = "https://github.com/hamishmorgan/fab/pull/101";

#[test]
fn a_closed_pull_request_asks_in_plain_words() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.open = false);
    fab.tick();
    let d = question(&fab);
    assert!(
        d.question.contains("closed without a merge"),
        "{}",
        d.question
    );
    assert!(d.question.contains(LINK), "{}", d.question);
    assert!(answers(&d));
    assert_eq!(
        d.recommendation.as_deref(),
        Some(drop_task(1, "Pull request #101 closed without a merge.").as_str())
    );
}

#[test]
fn the_same_error_twice_asks_in_plain_words() {
    let mut fab = Fab::new();
    fab.add("One");
    fab.forge.break_pull_request.set(true);
    fab.tick();
    fab.end(1, Some("h1"), Fab::report("Done."));
    fab.tick();
    fab.tick();
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("cannot read the pull request"));
    assert!(d.question.contains("fab events --subject task/1"));
    assert!(d.question.contains("journalctl --user -u fab"));
    assert!(answers(&d));
}

#[test]
fn a_draft_asks_in_plain_words() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.draft = true);
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("draft"));
    assert!(d.question.contains(LINK));
    assert!(
        d.options
            .iter()
            .any(|o| o.contains("`gh pr ready 101 --repo hamishmorgan/fab`"))
    );
    assert!(answers(&d));
}

#[test]
fn checks_that_do_not_finish_ask_in_plain_words() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| {
        pr.checks = Outcome::Pending;
        pr.age = gate::STALE + 1;
    });
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("commit h1"), "{}", d.question);
    assert!(
        d.question
            .contains("gh pr checks 101 --repo hamishmorgan/fab")
    );
    assert!(answers(&d));
}

#[test]
fn an_update_that_finds_nothing_to_merge_asks_in_plain_words() {
    let mut fab = Fab::new();
    fab.with_pr(|pr| pr.behind = true);
    fab.forge.refuse_updates.set(Some(Update::NotNeeded));
    fab.tick();
    fab.now += gate::STALE + 1;
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("finds nothing to merge"));
    assert!(d.question.contains("commit h1"));
    assert!(answers(&d));
}

#[test]
fn a_refused_review_request_tells_the_owner_in_plain_words() {
    let mut fab = Fab::new();
    fab.forge.refuse_reviews.set(true);
    fab.with_pr(|pr| pr.level = Level::Protected);
    fab.tick();
    let d = question(&fab);
    assert!(d.notice);
    assert!(d.question.contains("commit h1"));
    assert!(d.question.contains(LINK));
    assert!(d.question.contains("does not approve"));
}

#[test]
fn an_unmet_assessment_with_no_tasks_asks_in_plain_words() {
    let mut fab = Fab::new();
    let (_, task) = assessing(&mut fab);
    fab.end(task, None, assessed(false, &[]));
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("The reasons."));
    assert!(
        d.options
            .iter()
            .any(|o| o.contains("`fab objective retire 1`"))
    );
    assert!(answers(&d));
}

#[test]
fn a_split_task_asks_in_plain_words() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    let output: Output =
        serde_json::from_str(r#"{"tasks": [{"title": "Two"}, {"title": "Three"}]}"#).unwrap();
    fab.end(task, None, output);
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("tasks 2 and 3"), "{}", d.question);
    assert_eq!(
        d.recommendation.as_deref(),
        Some(drop_task(task, "Tasks 2 and 3 do its work.").as_str())
    );
    assert!(answers(&d));
}

#[test]
fn a_second_lost_run_asks_in_plain_words() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    *fab.runner.home.borrow_mut() = "/custom/home".into();
    fab.tick();
    fab.lose(task, Output::default());
    fab.tick();
    fab.lose(task, Output::default());
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("Runs 1 and 2"), "{}", d.question);
    assert!(d.question.contains("journalctl --user -u fab"));
    assert!(
        d.question.contains("`/custom/home/tasks/1/runs/2`"),
        "the files of the run in the home of the fab: {}",
        d.question
    );
    assert!(!d.question.contains("~/.local/share/fab"));
    assert!(answers(&d));
}

#[test]
fn a_task_with_no_next_step_asks_in_plain_words() {
    let mut fab = Fab::new();
    fab.add("One");
    // Starts that fail with a new error each time: the tick stops after three.
    for _ in 0..3 {
        fab.runner.fail_start.set(true);
        fab.tick();
        fab.runner.break_start.set(true);
        fab.tick();
        fab.runner.break_start.set(false);
    }
    let d = question(&fab);
    assert!(d.question.contains("no pull request"), "{}", d.question);
    assert!(
        d.question
            .contains("The tick started its builder 3 times, and the builder never started."),
        "{}",
        d.question
    );
    assert!(d.question.contains("the sandbox"), "{}", d.question);
    assert!(answers(&d));
}

#[test]
fn the_tick_looks_again_at_the_next_tick_before_it_says_that_a_run_made_no_new_commit() {
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, Some("h2"), Fab::report("Fixed."));
    // GitHub gives the head from before the push for a moment.
    fab.tick();
    assert!(
        fab.open_decisions().is_empty(),
        "the tick looks again first"
    );
    fab.forge.prs.borrow_mut().insert(101, clean("h2"));
    fab.tick();
    assert!(fab.open_decisions().is_empty(), "the new commit is there");

    // With no new commit at the next tick either, the owner decides.
    let mut fab = Fab::new();
    let task = fab.with_pr(|pr| pr.review = Outcome::Failure);
    fab.tick();
    fab.end(task, None, Fab::report("I disagree with the finding."));
    fab.tick();
    assert!(fab.open_decisions().is_empty());
    let events = event::list(
        &fab.store,
        &event::Filter {
            subject: Some(task::subject(task)),
            kind: Some(NO_NEW_COMMIT.into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].data["head"], "h1");
    fab.tick();
    let d = question(&fab);
    assert!(d.question.contains("the blocking findings of the review"));
    assert!(d.question.contains("commit h1"));
    assert!(d.question.contains("I disagree with the finding."));
    assert!(d.question.contains(LINK));
    assert!(answers(&d));
}

#[test]
fn a_task_whose_session_exists_but_has_no_next_step_asks_with_the_real_facts() {
    let mut fab = Fab::new();
    let task = fab.add("One");
    fab.tick();
    // The run ends outside the tick, so the task has a session, one run, and no pull request.
    let run = session::open_runs(&fab.store).unwrap().remove(0);
    session::end_run(
        &mut fab.store,
        "fab",
        &run,
        Some(0),
        &json!(null),
        &[],
        "Gone.",
    )
    .unwrap();
    fab.tick();
    assert_eq!(
        fab.starts(),
        1,
        "a session that exists does not start again"
    );
    let d = question(&fab);
    assert!(
        d.question
            .contains("Its agent session exists, and it has 1 runs"),
        "{}",
        d.question
    );
    assert!(!d.question.contains("never started"), "{}", d.question);
    assert!(d.question.contains("Gone."), "{}", d.question);
    assert_eq!(d.task, task);
}
