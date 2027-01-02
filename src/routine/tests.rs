//! Tests of routines: when they fire, and the tasks that they add.

use super::*;

const T: u64 = 1_800_000_000;
const HOUR: u64 = 3600;

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("store.db")).unwrap();
    (dir, store)
}

fn hourly(store: &mut Store) -> i64 {
    add(store, "owner", "Look", "Look at it.", &Trigger::Every(HOUR))
        .unwrap()
        .id
}

fn on_merge(store: &mut Store) -> i64 {
    let trigger = Trigger::Event("pr.merged".into());
    add(store, "owner", "Assess", "Assess it.", &trigger)
        .unwrap()
        .id
}

fn merged(store: &mut Store) {
    store
        .change(|tx| event::record(tx, "fab", "pr.merged", "task/1", &json!({})))
        .unwrap();
}

/// Fires the routines, and marks the tasks that they added as done, so that they can fire again.
fn fire_and_finish(store: &mut Store, now: u64) -> usize {
    let added = fire(store, now).unwrap();
    for &id in &added {
        task::done(store, "owner", id).unwrap();
    }
    added.len()
}

#[test]
fn an_interval_has_a_short_form() {
    assert_eq!(parse_every("90s").unwrap(), 90);
    assert_eq!(parse_every("30m").unwrap(), 1800);
    assert_eq!(parse_every("6h").unwrap(), 6 * HOUR);
    assert_eq!(parse_every("1d").unwrap(), 24 * HOUR);
    for bad in ["", "m", "0m", "5", "5x", "-5m", "1.5h"] {
        assert!(parse_every(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_task_from_a_routine_is_a_normal_task_with_a_link_to_its_routine() {
    let (_dir, mut store) = store();
    let routine = hourly(&mut store);
    let added = fire(&mut store, T).unwrap();
    assert_eq!(added.len(), 1);
    let task = task::show(&store, added[0]).unwrap().task;
    assert_eq!(
        (task.title.as_str(), task.body.as_str()),
        ("Look", "Look at it.")
    );
    assert_eq!((task.state.as_str(), task.routine), ("open", Some(routine)));
    assert_eq!(task.priority, task::DEFAULT_PRIORITY);
    let filter = event::Filter {
        subject: Some(task::subject(task.id)),
        ..Default::default()
    };
    let events = event::list(&store, &filter).unwrap();
    assert_eq!(events[0].kind, "task.added");
    assert_eq!(events[0].actor, format!("routine/{routine}"));
    let tasks = show(&store, routine).unwrap().tasks;
    assert_eq!(tasks.iter().map(|t| t.id).collect::<Vec<_>>(), added);
}

#[test]
fn a_schedule_fires_when_it_is_due_and_not_before() {
    let (_dir, mut store) = store();
    hourly(&mut store);
    // A new schedule is due at once.
    assert_eq!(fire_and_finish(&mut store, T), 1);
    assert_eq!(fire_and_finish(&mut store, T + HOUR - 1), 0);
    assert_eq!(fire_and_finish(&mut store, T + HOUR), 1);
    assert_eq!(fire_and_finish(&mut store, T + HOUR), 0);
}

#[test]
fn a_missed_schedule_fires_once() {
    let (_dir, mut store) = store();
    hourly(&mut store);
    assert_eq!(fire_and_finish(&mut store, T), 1);
    assert_eq!(fire_and_finish(&mut store, T + 10 * HOUR + 5), 1);
    assert_eq!(fire_and_finish(&mut store, T + 10 * HOUR + 5), 0);
    // The next interval counts from the fire, not from the missed times.
    assert_eq!(fire_and_finish(&mut store, T + 11 * HOUR + 4), 0);
    assert_eq!(fire_and_finish(&mut store, T + 11 * HOUR + 5), 1);
}

#[test]
fn a_routine_adds_no_task_while_its_last_task_is_open() {
    let (_dir, mut store) = store();
    hourly(&mut store);
    let first = fire(&mut store, T).unwrap();
    assert!(fire(&mut store, T + 5 * HOUR).unwrap().is_empty());
    task::done(&mut store, "owner", first[0]).unwrap();
    assert_eq!(fire(&mut store, T + 5 * HOUR).unwrap().len(), 1);
}

#[test]
fn an_event_trigger_fires_on_a_new_event_and_not_on_old_ones() {
    let (_dir, mut store) = store();
    merged(&mut store);
    on_merge(&mut store);
    assert_eq!(fire_and_finish(&mut store, T), 0);
    merged(&mut store);
    assert_eq!(fire_and_finish(&mut store, T), 1);
    assert_eq!(fire_and_finish(&mut store, T), 0);
}

#[test]
fn an_event_trigger_fires_once_for_each_event_and_once_in_each_tick() {
    let (_dir, mut store) = store();
    on_merge(&mut store);
    merged(&mut store);
    merged(&mut store);
    assert_eq!(fire_and_finish(&mut store, T), 1);
    assert_eq!(fire_and_finish(&mut store, T), 1);
    assert_eq!(fire_and_finish(&mut store, T), 0);
}

#[test]
fn an_event_trigger_waits_while_its_last_task_is_open() {
    let (_dir, mut store) = store();
    on_merge(&mut store);
    merged(&mut store);
    let first = fire(&mut store, T).unwrap();
    merged(&mut store);
    assert!(fire(&mut store, T).unwrap().is_empty());
    task::done(&mut store, "owner", first[0]).unwrap();
    assert_eq!(fire(&mut store, T).unwrap().len(), 1);
}

#[test]
fn a_stopped_routine_does_not_fire() {
    let (_dir, mut store) = store();
    let schedule = hourly(&mut store);
    let trigger = on_merge(&mut store);
    stop(&mut store, "owner", schedule).unwrap();
    stop(&mut store, "owner", trigger).unwrap();
    merged(&mut store);
    assert_eq!(fire_and_finish(&mut store, T), 0);
    assert!(stop(&mut store, "owner", schedule).is_err());
    // A schedule that starts again is due; an event trigger skips the events from while it was
    // stopped.
    start(&mut store, "owner", schedule).unwrap();
    start(&mut store, "owner", trigger).unwrap();
    assert!(start(&mut store, "owner", trigger).is_err());
    assert_eq!(fire_and_finish(&mut store, T), 1);
    merged(&mut store);
    assert_eq!(fire_and_finish(&mut store, T), 1);
}

#[test]
fn each_change_of_a_routine_records_an_event() {
    let (_dir, mut store) = store();
    let id = hourly(&mut store);
    stop(&mut store, "owner", id).unwrap();
    start(&mut store, "owner", id).unwrap();
    fire(&mut store, T).unwrap();
    let filter = event::Filter {
        subject: Some(subject(id)),
        ..Default::default()
    };
    let kinds: Vec<String> = event::list(&store, &filter)
        .unwrap()
        .into_iter()
        .map(|e| e.kind)
        .collect();
    let expected = [
        "routine.added",
        "routine.stopped",
        "routine.started",
        "routine.fired",
    ];
    assert_eq!(kinds, expected);
}

#[test]
fn a_schedule_whose_next_fire_is_past_the_end_of_time_does_not_fire_again() {
    let (_dir, mut store) = store();
    let every = Trigger::Every(parse_every("9223372036854774807s").unwrap());
    add(&mut store, "owner", "Never again", "", &every).unwrap();
    assert_eq!(fire_and_finish(&mut store, T), 1);
    assert_eq!(fire_and_finish(&mut store, T + HOUR), 0);
}

#[test]
fn no_routine_of_an_objective_fires_while_an_assessment_of_it_is_open() {
    let (_dir, mut store) = store();
    let objective = crate::objective::add(&mut store, "owner", "Tested", "A state.", HOUR)
        .unwrap()
        .id;
    let every = Trigger::Every(HOUR);
    store
        .change(|tx| insert(tx, "owner", "Assess", "", &every, Some(objective)))
        .unwrap();
    // Both schedules are due, and the second waits while the assessment of the first is open.
    let first = fire(&mut store, T).unwrap();
    assert_eq!(first.len(), 1);
    assert!(fire(&mut store, T).unwrap().is_empty());
    task::done(&mut store, "owner", first[0]).unwrap();
    let second = fire(&mut store, T).unwrap();
    assert_eq!(second.len(), 1);
    let routine = |t: i64| task::show(&store, t).unwrap().task.routine;
    assert_ne!(routine(first[0]), routine(second[0]));
}

#[test]
fn the_event_trigger_of_a_routine_of_an_objective_adds_no_assessment() {
    let (_dir, mut store) = store();
    let objective = crate::objective::add(&mut store, "owner", "Tested", "A state.", HOUR)
        .unwrap()
        .id;
    assert_eq!(fire_and_finish(&mut store, T), 1);
    let trigger = Trigger::Event("pr.merged".into());
    store
        .change(|tx| insert(tx, "owner", "Assess", "", &trigger, Some(objective)))
        .unwrap();
    merged(&mut store);
    assert_eq!(fire_and_finish(&mut store, T), 0);
}

#[test]
fn the_store_gives_a_schedule_to_an_objective_whose_only_routine_has_an_event_trigger() {
    let (dir, mut store) = store();
    let objective = crate::objective::add(&mut store, "owner", "Tested", "A state.", HOUR)
        .unwrap()
        .id;
    let routine = store
        .change(|tx| {
            tx.execute("DELETE FROM routines WHERE objective = ?1", [objective])?;
            let trigger = Trigger::Event("pr.merged".into());
            insert(tx, "owner", "Assess", "", &trigger, Some(objective))
        })
        .unwrap()
        .id;
    // The store is at the version before the step that gives the schedule.
    store
        .conn()
        .execute_batch("ALTER TABLE tasks DROP COLUMN priority; PRAGMA user_version = 7;")
        .unwrap();
    drop(store);
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let changed = show(&store, routine).unwrap().routine;
    assert_eq!((changed.every, changed.event), (Some(86400), None));
    let filter = event::Filter {
        subject: Some(subject(routine)),
        kind: Some("routine.changed".into()),
        ..Default::default()
    };
    let events = event::list(&store, &filter).unwrap();
    assert_eq!(events[0].actor, "fab");
    assert_eq!(events[0].data["every"], 86400);
    assert_eq!(fire(&mut store, T).unwrap().len(), 1);
}
