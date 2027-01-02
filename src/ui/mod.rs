//! The UI: web pages about the store and the runs, which `fab ui` serves, and forms that take the
//! actions of the command `fab` as the owner. A GET request only reads: it opens the store
//! read-only. Only a POST of a form changes the store, as [`forms`] says. Apart from the store, the
//! UI writes only the key file `ui-key`, once when it starts if the file does not exist, as
//! [`login`] says.
//!
//! Each request opens the store, and closes it at the end, so the UI holds no lock and no old view
//! of the store between requests.

mod decisions;
mod events;
mod forms;
mod html;
mod limits;
mod login;
mod merged;
mod objective;
mod overview;
mod parts;
mod project;
mod restart;
mod routine;
mod run;
mod server;
mod summary;
mod task;
mod tasks;
mod transcript;

use crate::Store;
use crate::layout::Layout;
use anyhow::Result;
use html::Html;
use std::path::PathBuf;

pub use forms::secret;
pub use login::{basic, key};
pub use restart::Binary;
pub use server::serve;

/// What the UI reads.
pub struct Ui {
    pub store: PathBuf,
    pub layout: Layout,
    /// The token of the agent, which no page shows.
    pub token: String,
    /// The secret that each form has, and that each post needs: see [`forms`].
    pub secret: String,
    /// The key of the owner: see [`login`]. With no key, the UI has no owner, and refuses each
    /// post, as a read-only fab does.
    pub key: String,
}

/// The answer to a request.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
    /// More headers, such as the place that a redirect sends the browser to.
    pub headers: Vec<(&'static str, String)>,
}

const HTML: &str = "text/html; charset=utf-8";

impl Ui {
    /// The answer to a GET request of `url`, a path with an optional query, with the header
    /// `Authorization` `auth`. It only reads.
    pub fn get(&self, url: &str, auth: Option<&str>) -> Response {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        if path == "/login" {
            return self.login(auth);
        }
        let owner = self.is_owner(auth);
        let store = Store::open_read_only(&self.store);
        match store.and_then(|store| self.route(&store, path, query, owner)) {
            Ok(Some(response)) => response,
            Ok(None) => self.error(404, "Not found", "The UI has no page at this path."),
            Err(err) => self.error(500, "Error", &format!("{err:#}")),
        }
    }

    /// The answer for a path, or none if the UI has no page at the path. Only the `owner` gets the
    /// forms.
    fn route(
        &self,
        store: &Store,
        path: &str,
        query: &str,
        owner: bool,
    ) -> Result<Option<Response>> {
        if path == "/" {
            return Ok(Some(ok(overview::page(self, store, owner)?)));
        }
        if path == "/tasks" {
            let state = param(query, "state");
            let before = param(query, "before").and_then(|b| b.parse().ok());
            return Ok(Some(ok(tasks::page(self, store, state, before, owner)?)));
        }
        if let Some(id) = id(path, "/tasks/") {
            return Ok(task::page(self, store, id, owner)?.map(ok));
        }
        if let Some(id) = id(path, "/objectives/") {
            return Ok(objective::page(self, store, id, owner)?.map(ok));
        }
        if path == "/decisions" {
            return Ok(Some(ok(decisions::list(
                self,
                store,
                param(query, "state"),
            )?)));
        }
        if let Some(id) = id(path, "/decisions/") {
            return Ok(decisions::page(self, store, id, owner)?.map(ok));
        }
        if path == "/merged" {
            return Ok(Some(ok(merged::page(self, store)?)));
        }
        if path == "/routines" {
            return Ok(Some(ok(routine::list(self, store, owner)?)));
        }
        if let Some(id) = id(path, "/routines/") {
            return Ok(routine::page(self, store, id, owner)?.map(ok));
        }
        if path == "/projects" {
            return Ok(Some(ok(project::list(self, store)?)));
        }
        if let Some(name) = path.strip_prefix("/projects/") {
            return Ok(project::page(self, store, name)?.map(ok));
        }
        if let Some(rest) = path.strip_prefix("/runs/") {
            if let Some(id) = rest
                .strip_suffix("/transcript.jsonl")
                .and_then(|id| id.parse().ok())
            {
                return Ok(run::raw_transcript(self, store, id)?.map(|body| Response {
                    status: 200,
                    content_type: "text/plain; charset=utf-8",
                    body,
                    headers: Vec::new(),
                }));
            }
            if let Ok(id) = rest.parse() {
                return Ok(run::page(self, store, id)?.map(ok));
            }
        }
        if path == "/events" {
            let subject = param(query, "subject").filter(|s| !s.is_empty());
            let before = param(query, "before").and_then(|b| b.parse().ok());
            return Ok(Some(ok(events::page(self, store, subject, before)?)));
        }
        Ok(None)
    }

    fn error(&self, status: u16, title: &str, text: &str) -> Response {
        let mut html = Html::new(&self.token);
        html.raw("<p>").text(text).raw("</p>");
        Response {
            status,
            content_type: HTML,
            body: html.page(title),
            headers: Vec::new(),
        }
    }
}

/// The id in a path `<prefix><id>`.
fn id(path: &str, prefix: &str) -> Option<i64> {
    path.strip_prefix(prefix)?.parse().ok()
}

/// The value of the parameter `name` in a query, decoded.
fn param(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| decode(value))
}

/// Encodes text in percent-encoding for a query. Only letters, digits, and `-_.~` stay as they are.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Decodes the percent-encoding of a form, where `+` is a space.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
                continue;
            }
            (b'+', _) => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A redirect that sends the browser to `location`, with a GET.
fn redirect(location: &str) -> Response {
    Response {
        status: 303,
        content_type: "text/plain; charset=utf-8",
        body: String::new(),
        headers: vec![("Location", location.to_string())],
    }
}

fn ok(body: String) -> Response {
    Response {
        status: 200,
        content_type: HTML,
        body,
        headers: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
