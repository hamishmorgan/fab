//! Tests of the gate and of merges: updates, conflicts, and merged and closed pull requests.

use super::*;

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
        Some(drop_task(task, "Pull request #101 closed without a merge.").as_str())
    );

    fab.answer_last("Open it again.");
    fab.tick();
    assert_eq!(fab.starts(), 2);
    fab.end(task, Some("h1"), Fab::report("Same commits."));
    fab.tick();
    assert_eq!(fab.forge.opened.borrow().len(), 2, "a new pull request");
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
