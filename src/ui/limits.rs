//! The table of the usage limits of the subscription: the newest state of each limit, as the runs
//! that ended last read it from the agent.

use super::html::Html;
use crate::{Store, limits};
use anyhow::Result;

/// The table of the newest state of each usage limit, or a paragraph that says that no run
/// recorded one.
pub fn table(html: &mut Html, store: &Store) -> Result<()> {
    let ended = limits::ended(store)?;
    let readings = limits::newest_of(&ended);
    if readings.is_empty() {
        // The text names the number of the ended runs that it read, which is at most
        // [`limits::RUNS`].
        let text = match ended.len() {
            0 => "No run has ended.".to_string(),
            1 => "The run that ended last recorded no usage limits.".to_string(),
            n => format!("None of the {n} runs that ended last recorded the usage limits."),
        };
        html.raw("<p>Unknown. ").text(&text).raw("</p>\n");
        return Ok(());
    }
    html.raw(
        "<table><tr><th>Limit</th><th>Used</th><th>Resets at</th><th>Status</th><th>Read by</th></tr>\n",
    );
    for r in &readings {
        // The agent gives the time of the reset in seconds since 1970, and SQLite formats it.
        let resets: String = store.conn().query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch')",
            [r.limit.resets_at as i64],
            |row| row.get(0),
        )?;
        html.raw("<tr><td>")
            .text(&r.limit.window)
            .raw("</td><td>")
            .text(&format!("{:.0}%", r.limit.utilization * 100.0))
            .raw("</td><td>")
            .text(&resets)
            .raw("</td><td>")
            .text(&r.limit.status)
            .raw("</td><td>");
        html.link(&format!("/runs/{}", r.run), &format!("Run {}", r.run))
            .text(&format!(" (ended at {})", r.at))
            .raw("</td></tr>\n");
    }
    html.raw("</table>\n");
    Ok(())
}
