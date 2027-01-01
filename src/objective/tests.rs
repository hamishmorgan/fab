//! Tests of objectives: their state, their assessments, and their retirement.

use super::*;

const T: u64 = 1_800_000_000;

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("store.db")).unwrap();
    (dir, store)
}

/// Adds an objective that a daily routine assesses.
fn daily(store: &mut Store) -> i64 {
    let every = Trigger::Every(86400);
    add(
        store,
        "owner",
        "Tested",
        "Each command has a test.",
        &[every],
    )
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
fn an_objective_needs_a_trigger_and_can_have_several() {
    let (_dir, mut store) = store();
    assert!(add(&mut store, "owner", "None", "A state.", &[]).is_err());
    let triggers = [Trigger::Every(86400), Trigger::Event("pr.merged".into())];
    let id = add(&mut store, "owner", "Both", "A state.", &triggers)
        .unwrap()
        .id;
    assert_eq!(show(&store, id).unwrap().routines.len(), 2);
    assert_eq!(list(&store).unwrap().len(), 1);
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
