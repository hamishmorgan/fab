//! Tests of the status of the fab on the overview, after the summary: the last tick, its error,
//! and the pause at the usage limit.

use super::*;
use crate::status;
use serde_json::json;

#[test]
fn the_overview_shows_the_time_of_the_last_tick_after_the_summary_and_no_warning_when_it_is_new() {
    let mut f = fixture();
    let task = f.task("A task", "", None);
    f.ask(task, "An open question?");
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    let page = f.page("/");
    let tick = at(&page, "The last tick ended at ");
    assert!(at(&page, "<h2>Happening now</h2>") < tick, "{page}");
    assert!(tick < at(&page, "<h2>Open decisions</h2>"), "{page}");
    assert!(!page.contains("class=\"alert\""), "{page}");
}

#[test]
fn the_overview_warns_when_no_tick_ran_or_the_last_tick_is_old() {
    let f = fixture();
    let page = f.page("/");
    at(&page, "No tick has ended");
    at(&page, "No tick ended in the last 10 minutes");
    status::ticked(&f.ui.layout, crate::now() - status::STALE - 60, None).unwrap();
    let page = f.page("/");
    at(&page, "The last tick ended at ");
    at(&page, "No tick ended in the last 10 minutes");
}

#[test]
fn the_overview_shows_the_error_of_the_last_tick() {
    let f = fixture();
    let error = format!("the forge <b>is down</b> for {TOKEN}");
    status::ticked(&f.ui.layout, crate::now(), Some(&error)).unwrap();
    let page = f.page("/");
    at(&page, "The last tick failed");
    at(&page, "the forge &lt;b&gt;is down&lt;/b&gt;");
    assert!(!page.contains(TOKEN), "{page}");
}

#[test]
fn the_overview_shows_until_when_the_tick_starts_no_runs_because_of_the_usage_limit() {
    let mut f = fixture();
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    let until = crate::now() + 3600;
    f.store
        .change(|tx| {
            crate::event::record(tx, "fab", "run.limited", "task/1", &json!({"until": until}))
        })
        .unwrap();
    let page = f.page("/");
    at(&page, "The tick starts no runs until ");
    at(&page, "usage limit");
    crate::tick::resume(&mut f.store, "owner").unwrap();
    assert!(!f.page("/").contains("starts no runs"));
}

#[test]
fn a_file_of_the_last_tick_that_cannot_be_read_does_not_hide_the_rest_of_the_overview() {
    let mut f = fixture();
    let task = f.task("A task", "", None);
    f.ask(task, "An open question?");
    status::ticked(&f.ui.layout, crate::now(), None).unwrap();
    std::fs::write(f.ui.layout.last_tick(), "half").unwrap();
    let page = f.page("/");
    at(&page, "is not the end of a tick");
    at(&page, "An open question?");
}
