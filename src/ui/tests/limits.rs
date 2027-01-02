//! Tests of the usage limits on the overview.

use super::*;
use crate::limits::Limit;

#[test]
fn the_overview_has_the_newest_state_of_each_usage_limit() {
    let mut f = fixture();
    // The text names the number of the ended runs that the overview read.
    let unknown = |f: &Fixture, text: &str| {
        let page = f.page("/");
        let limits = at(&page, "<h2>Usage limits</h2>");
        let want = format!("<h2>Usage limits</h2>\n<p>Unknown. {text}</p>");
        assert!(page[limits..].starts_with(&want), "{page}");
    };
    unknown(&f, "No run has ended.");
    let task = f.task("One", "", None);
    let end_without_limits = |f: &mut Fixture| {
        let run = session::start_run(&mut f.store, "fab", task, "start").unwrap();
        session::end_run(
            &mut f.store,
            "fab",
            &run,
            Some(0),
            &serde_json::Value::Null,
            &[],
            "",
        )
        .unwrap();
    };
    end_without_limits(&mut f);
    unknown(&f, "The run that ended last recorded no usage limits.");
    end_without_limits(&mut f);
    unknown(
        &f,
        "None of the 2 runs that ended last recorded the usage limits.",
    );
    let run = session::start_run(&mut f.store, "fab", task, "start").unwrap();
    let limit = |window: &str, utilization: f64, resets_at: u64, status: &str| Limit {
        window: window.into(),
        utilization,
        resets_at,
        status: status.into(),
    };
    let limits = [
        limit("five_hour", 0.93, 1798718400, "allowed_warning"),
        limit("seven_day", 0.4, 1798952400, "allowed"),
    ];
    session::end_run(
        &mut f.store,
        "fab",
        &run,
        Some(0),
        &serde_json::Value::Null,
        &limits,
        "",
    )
    .unwrap();
    let page = f.page("/");
    let five = at(
        &page,
        "<td>five_hour</td><td>93%</td><td>2026-12-31T12:00:00Z</td><td>allowed_warning</td>",
    );
    let seven = at(&page, "<td>seven_day</td><td>40%</td>");
    assert!(
        five < seven && seven < at(&page, "<h2>Open tasks"),
        "{page}"
    );
    at(&page, &format!("href=\"/runs/{}\"", run.id));
}
