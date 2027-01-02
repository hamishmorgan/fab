//! Tests of objectives: their state, their assessments, and their retirement.

use super::*;

const T: u64 = 1_800_000_000;
const DAY: u64 = 86400;

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("store.db")).unwrap();
    (dir, store)
}

/// Adds an objective that a daily routine assesses.
fn daily(store: &mut Store) -> i64 {
    add(store, "owner", "Tested", "Each command has a test.", DAY)
        .unwrap()
        .id
}

/// Fires the routines, and gives the task of the assessment.
fn assessment_task(store: &mut Store) -> i64 {
    let added = routine::fire(store, T).unwrap();
    assert_eq!(added.len(), 1);
    added[0]
}

fn new_task(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        body: String::new(),
        after: vec![],
        after_entries: vec![],
    }
}

fn unmet(tasks: &[&str]) -> Assessment {
    Assessment {
        met: false,
        reasons: "The command tick has no test.".into(),
        tasks: tasks.iter().map(|t| new_task(t)).collect(),
    }
}

#[test]
fn a_new_objective_is_unknown_and_has_a_routine_that_assesses_it() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let objective = get_in(store.conn(), id).unwrap();
    assert_eq!(objective.state, "unknown");
    assert_eq!((objective.reasons, objective.assessed_at), (None, None));
    let routines = show(&store, id).unwrap().routines;
    assert_eq!(routines.len(), 1);
    assert_eq!(routines[0].objective, Some(id));
    let task = assessment_task(&mut store);
    let task = task::show(&store, task).unwrap().task;
    assert_eq!(task.title, format!("Assess objective {id}: Tested"));
    assert!(task.body.contains("Each command has a test."));
    assert!(task.body.contains("$FAB_OUT/assessment.json"));
    assert_eq!(of_task(&store, task.id).unwrap(), Some(id));
}

#[test]
fn a_task_that_is_not_from_an_objective_assesses_none() {
    let (_dir, mut store) = store();
    let task = task::add(&mut store, "owner", "One", "", None, &[])
        .unwrap()
        .id;
    assert_eq!(of_task(&store, task).unwrap(), None);
    let every = Trigger::Every(3600);
    routine::add(&mut store, "owner", "Look", "", &every).unwrap();
    let task = routine::fire(&mut store, T).unwrap()[0];
    assert_eq!(of_task(&store, task).unwrap(), None);
}

#[test]
fn an_assessment_sets_met_or_unmet_with_its_reasons() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let task = assessment_task(&mut store);
    assess(&mut store, "builder", id, task, &unmet(&["Test tick"])).unwrap();
    let objective = get_in(store.conn(), id).unwrap();
    assert_eq!(objective.state, "unmet");
    assert_eq!(
        objective.reasons.as_deref(),
        Some("The command tick has no test.")
    );
    assert!(objective.assessed_at.is_some());
    let met = Assessment {
        met: true,
        reasons: "Each command has a test.".into(),
        tasks: vec![],
    };
    assess(&mut store, "builder", id, task, &met).unwrap();
    let objective = get_in(store.conn(), id).unwrap();
    assert_eq!(objective.state, "met");
    assert_eq!(
        objective.reasons.as_deref(),
        Some("Each command has a test.")
    );
    let assessments = show(&store, id).unwrap().assessments;
    assert_eq!(assessments.len(), 2);
    assert_eq!(assessments[0].kind, "objective.assessed");
    assert_eq!(assessments[0].actor, "builder");
    assert_eq!(assessments[0].data["met"], false);
    assert_eq!(assessments[0].data["task"], task);
    assert_eq!(assessments[1].data["met"], true);
}

#[test]
fn the_tasks_of_an_assessment_are_added_once_while_they_are_open() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let first = assessment_task(&mut store);
    let added = assess(&mut store, "builder", id, first, &unmet(&["A", "B"])).unwrap();
    assert_eq!(added.len(), 2);
    for &t in &added {
        assert_eq!(task::show(&store, t).unwrap().task.parent, Some(first));
    }
    task::done(&mut store, "owner", first).unwrap();
    task::done(&mut store, "owner", added[0]).unwrap();
    // A later assessment adds again only the task that is done.
    let second = routine::fire(&mut store, T + 86400).unwrap()[0];
    let again = assess(&mut store, "builder", id, second, &unmet(&["A", "B"])).unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(task::show(&store, again[0]).unwrap().task.title, "A");
    let details = show(&store, id).unwrap();
    assert_eq!(details.tasks.len(), 3);
    assert_eq!(details.assessments[1].data["tasks"], json!(again));
}

#[test]
fn a_retired_objective_is_not_assessed() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let task = assessment_task(&mut store);
    let retired = retire(&mut store, "owner", id).unwrap();
    assert!(retired.retired_at.is_some());
    assert!(retire(&mut store, "owner", id).is_err());
    // Its open task is dropped, and its routine does not fire or start again.
    assert_eq!(task::show(&store, task).unwrap().task.state, "dropped");
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        kind: Some("task.dropped".into()),
        ..Default::default()
    };
    let dropped = event::list(&store, &filter).unwrap();
    assert_eq!(
        dropped[0].data["reason"],
        format!("Objective {id} is retired.")
    );
    let routine = show(&store, id).unwrap().routines[0].id;
    assert_eq!(
        routine::show(&store, routine).unwrap().routine.state,
        "stopped"
    );
    assert!(routine::fire(&mut store, T + 86400).unwrap().is_empty());
    assert!(routine::start(&mut store, "owner", routine).is_err());
    assert!(assess(&mut store, "builder", id, task, &unmet(&["A"])).is_err());
    assert_eq!(get_in(store.conn(), id).unwrap().state, "unknown");
}

#[test]
fn a_task_of_an_assessment_can_wait_for_an_earlier_entry() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let task = assessment_task(&mut store);
    let mut assessment = unmet(&["A", "B"]);
    assessment.tasks[1].after_entries = vec![1];
    let added = assess(&mut store, "builder", id, task, &assessment).unwrap();
    let second = task::show(&store, added[1]).unwrap().task;
    assert_eq!((second.after, second.waiting), (vec![added[0]], true));
    // An entry that is not earlier changes nothing.
    let mut bad = unmet(&["C"]);
    bad.tasks[0].after_entries = vec![1];
    assert!(assess(&mut store, "builder", id, task, &bad).is_err());
    assert_eq!(show(&store, id).unwrap().assessments.len(), 1);
}

/// Records an assessment by the builder of `task`, and marks the task as done, as the tick does.
fn assessed(store: &mut Store, id: i64, task: i64, assessment: &Assessment) -> Vec<i64> {
    let added = assess(store, "builder", id, task, assessment).unwrap();
    task::done(store, "owner", task).unwrap();
    added
}

#[test]
fn an_objective_is_assessed_again_when_the_tasks_of_its_last_assessment_are_done_or_dropped() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let first = assessment_task(&mut store);
    let added = assessed(&mut store, id, first, &unmet(&["A", "B"]));
    assert!(routine::fire(&mut store, T).unwrap().is_empty());
    task::done(&mut store, "owner", added[0]).unwrap();
    assert!(routine::fire(&mut store, T).unwrap().is_empty());
    task::drop(&mut store, "owner", added[1], "Not needed.").unwrap();
    let again = routine::fire(&mut store, T).unwrap();
    assert_eq!(again.len(), 1);
    let task = task::show(&store, again[0]).unwrap().task;
    assert_eq!(task.title, format!("Assess objective {id}: Tested"));
    assert_eq!(of_task(&store, task.id).unwrap(), Some(id));
    let filter = event::Filter {
        subject: Some(routine::subject(task.routine.unwrap())),
        kind: Some("routine.fired".into()),
        ..Default::default()
    };
    let fired = event::list(&store, &filter).unwrap();
    let assessment = show(&store, id).unwrap().assessments[0].id;
    assert_eq!(fired[1].data["assessment"], assessment);
    // The assessment is added once, also when its task ends with no assessment.
    assert!(routine::fire(&mut store, T).unwrap().is_empty());
    task::done(&mut store, "owner", again[0]).unwrap();
    assert!(routine::fire(&mut store, T).unwrap().is_empty());
}

#[test]
fn an_assessment_that_only_gives_open_tasks_again_waits_for_the_next_schedule() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let first = assessment_task(&mut store);
    let added = assessed(&mut store, id, first, &unmet(&["A"]));
    // The schedule assesses again while A is open, and the assessment adds no task.
    let second = routine::fire(&mut store, T + DAY).unwrap()[0];
    assert!(assessed(&mut store, id, second, &unmet(&["A"])).is_empty());
    task::done(&mut store, "owner", added[0]).unwrap();
    assert!(
        routine::fire(&mut store, T + 2 * DAY - 1)
            .unwrap()
            .is_empty()
    );
    assert_eq!(routine::fire(&mut store, T + 2 * DAY).unwrap().len(), 1);
}

#[test]
fn an_assessment_that_adds_no_tasks_gets_no_new_assessment_before_the_schedule() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let task = assessment_task(&mut store);
    let met = Assessment {
        met: true,
        reasons: "Each command has a test.".into(),
        tasks: vec![],
    };
    assessed(&mut store, id, task, &met);
    assert!(routine::fire(&mut store, T + DAY - 1).unwrap().is_empty());
    assert_eq!(routine::fire(&mut store, T + DAY).unwrap().len(), 1);
}

#[test]
fn only_the_owner_retires_an_objective_with_an_open_task() {
    let (_dir, mut store) = store();
    let id = daily(&mut store);
    let task = assessment_task(&mut store);
    let err = retire(&mut store, "overseer", id).unwrap_err();
    assert!(
        err.to_string().contains("only the owner drops a task"),
        "{err}"
    );
    // The refused retire changes nothing.
    assert_eq!(task::show(&store, task).unwrap().task.state, "open");
    assert!(show(&store, id).unwrap().objective.retired_at.is_none());
    retire(&mut store, "owner", id).unwrap();
    assert_eq!(task::show(&store, task).unwrap().task.state, "dropped");
}
