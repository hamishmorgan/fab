//! The page of the events: all events, newest first, or only the events about one subject.

use super::html::Html;
use super::{Ui, parts};
use crate::{Store, event};
use anyhow::Result;

pub fn page(ui: &Ui, store: &Store, subject: Option<String>) -> Result<String> {
    let mut html = Html::new(&ui.token);
    html.raw(
        "<form method=\"get\" action=\"/events\"><label>Subject <input name=\"subject\" value=\"",
    )
    .text(subject.as_deref().unwrap_or_default())
    .raw("\" placeholder=\"task/1\"></label> <button>Filter</button></form>\n");
    let filter = event::Filter {
        subject,
        ..Default::default()
    };
    parts::events(&mut html, event::list(store, &filter)?.iter().rev());
    Ok(html.page("Events"))
}
