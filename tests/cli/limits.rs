//! Tests of the usage limits, and of the end of a pause at a usage limit.

use super::*;

#[test]
fn resume_records_who_ended_the_pause_at_the_usage_limit() {
    let fab = Fab::new();
    let events = fab.ok(&["resume"]);
    assert_eq!(events.as_array().unwrap().len(), 1);
    assert_eq!(events[0]["kind"], "fab.resumed");
    assert_eq!(events[0]["actor"], "tester");
    assert_eq!(fab.ok(&["events"]).as_array().unwrap().len(), 1);
}

#[test]
fn the_status_gives_the_newest_state_of_each_usage_limit() {
    let fab = Fab::new();
    assert_eq!(fab.ok(&["status"])["limits"], serde_json::json!([]));
    let mut store = fab::Store::open(&fab.store()).unwrap();
    let task = fab::task::add(&mut store, "tester", "One", "", None, &[]).unwrap();
    let run = fab::session::start_run(&mut store, "tester", task.id, "start").unwrap();
    let limit = fab::limits::Limit {
        window: "seven_day".into(),
        utilization: 0.5,
        resets_at: 1798952400,
        status: "allowed".into(),
    };
    fab::session::end_run(
        &mut store,
        "tester",
        &run,
        Some(0),
        &Value::Null,
        &[limit],
        "",
    )
    .unwrap();
    let limits = &fab.ok(&["status"])["limits"];
    assert_eq!(limits[0]["window"], "seven_day");
    assert_eq!(limits[0]["utilization"], 0.5);
    assert_eq!(limits[0]["resets_at"], 1798952400);
    assert_eq!(limits[0]["status"], "allowed");
    assert_eq!(limits[0]["run"], run.id);
}
