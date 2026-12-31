//! The UI: read-only web pages about the store and the runs, which `fab ui` serves. It does not
//! change the store or any file, and it has no forms that change anything: the owner acts through
//! the command `fab`.
//!
//! Each request opens the store read-only, and closes it at the end, so the UI holds no lock and
//! no old view of the store between requests.

mod html;
mod overview;
mod parts;

use crate::Store;
use crate::layout::Layout;
use anyhow::Result;
use html::Html;
use std::path::PathBuf;

/// What the UI reads.
pub struct Ui {
    pub store: PathBuf,
    pub layout: Layout,
    /// The token of the agent, which no page shows.
    pub token: String,
    /// The repository on GitHub, as owner/name, for the links to pull requests.
    pub repo: String,
}

/// The answer to a request.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

const HTML: &str = "text/html; charset=utf-8";

impl Ui {
    /// The answer to a GET request of `url`, a path with an optional query.
    pub fn get(&self, url: &str) -> Response {
        let (path, _query) = url.split_once('?').unwrap_or((url, ""));
        let page = |store: &Store| -> Result<Option<Response>> {
            Ok(match path {
                "/" => Some(ok(overview::page(self, store)?)),
                _ => None,
            })
        };
        match Store::open_read_only(&self.store).and_then(|store| page(&store)) {
            Ok(Some(response)) => response,
            Ok(None) => self.error(404, "Not found", "The UI has no page at this path."),
            Err(err) => self.error(500, "Error", &format!("{err:#}")),
        }
    }

    fn error(&self, status: u16, title: &str, text: &str) -> Response {
        let mut html = Html::new(&self.token);
        html.raw("<p>").text(text).raw("</p>");
        Response {
            status,
            content_type: HTML,
            body: html.page(title),
        }
    }
}

fn ok(body: String) -> Response {
    Response {
        status: 200,
        content_type: HTML,
        body,
    }
}

#[cfg(test)]
mod tests;
