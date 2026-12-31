//! The page of the events: one page of events, newest first, or only the events about one
//! subject. A link at the end goes to the page of older events.

use super::html::Html;
use super::{Ui, encode, parts};
use crate::{Store, event};
use anyhow::Result;

/// The number of events on a page.
pub(super) const PAGE: u32 = 50;

/// The page of the events with an id smaller than `before`, or of the newest events.
pub fn page(
    ui: &Ui,
    store: &Store,
    subject: Option<String>,
    before: Option<i64>,
) -> Result<String> {
    let mut html = Html::new(&ui.token);
    html.raw(
        "<form method=\"get\" action=\"/events\"><label>Subject <input name=\"subject\" value=\"",
    )
    .text(subject.as_deref().unwrap_or_default())
    .raw("\" placeholder=\"task/1\"></label> <button>Filter</button></form>\n");
    // One more event than the page shows tells if there are older events.
    let filter = event::Filter {
        subject,
        before,
        limit: Some(PAGE + 1),
        ..Default::default()
    };
    let events = event::list(store, &filter)?;
    let older = events.len() > PAGE as usize;
    let page = &events[usize::from(older)..];
    parts::events(&mut html, page.iter().rev());
    if older {
        let mut href = String::from("/events?");
        if let Some(subject) = &filter.subject {
            href.push_str(&format!("subject={}&", encode(subject)));
        }
        href.push_str(&format!("before={}", page[0].id));
        html.raw("<p>").link(&href, "Older events").raw("</p>\n");
    }
    Ok(html.page("Events"))
}
