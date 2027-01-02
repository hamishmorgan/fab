//! The forms of the UI, and the actions that their posts take: answer a decision, and add, edit,
//! finish, and drop a task. Each action calls the same function of the library as the command
//! `fab`, with the actor `owner`, and a post changes nothing that the command cannot change.
//!
//! Only the owner changes the store. So only a request with the key of the owner, as [`login`]
//! says, gets the forms, and a post without the key changes nothing. This keeps out each process
//! on the host that reaches the port of the UI, such as an agent in its sandbox.
//!
//! The browser of the owner sends the key with each request to the UI, also with a post from a
//! page of another site. So each post must also show that it comes from a page of the UI. Each
//! form has the secret of the UI, which the process makes when it starts, and a post without it
//! changes nothing. The pages of another site cannot read the secret: a browser does not let a
//! page read the answer of another origin, and the server answers only requests to a loopback
//! name, so a name of another site that resolves to a loopback address does not make the UI its
//! origin. The server also refuses a post with an `Origin` of another site.
//!
//! [`login`]: super::login

use super::html::Html;
use super::{Response, Ui, decode};
use crate::owner::OWNER;
use crate::{Store, decision, task};
use anyhow::{Context, Result};
use std::io::Read;

/// The number of random bytes in a secret.
const SECRET_BYTES: usize = 16;

/// A new secret for the forms of one process: random bytes from the kernel, in hex.
pub fn secret() -> Result<String> {
    let mut bytes = [0u8; SECRET_BYTES];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .context("cannot read random bytes for the secret of the UI")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether a page for the `owner` gets forms. If it does not, adds a note that says why.
pub(super) fn offer(html: &mut Html, ui: &Ui, owner: bool) -> bool {
    if owner {
        return true;
    }
    if ui.key.is_empty() {
        html.raw("<p class=\"note\">This UI is read-only: it changes nothing.</p>\n");
    } else {
        html.raw(
            "<p class=\"note\"><a href=\"/login\">Log in</a> as the owner to change this.</p>\n",
        );
    }
    false
}

/// Starts a form that posts to `action`, with the secret of the UI.
pub(super) fn start(html: &mut Html, ui: &Ui, action: &str) {
    html.raw("<form method=\"post\" action=\"")
        .text(action)
        .raw("\"><input type=\"hidden\" name=\"secret\" value=\"")
        .text(&ui.secret)
        .raw("\">");
}

/// The fields of a form body.
struct Form(Vec<(String, String)>);

impl Form {
    fn parse(body: &str) -> Form {
        Form(
            body.split('&')
                .filter_map(|pair| pair.split_once('='))
                .map(|(key, value)| (decode(key), decode(value).replace("\r\n", "\n")))
                .collect(),
        )
    }

    /// The value of the field `name`, or the empty text if the form has no such field.
    fn get(&self, name: &str) -> &str {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value.as_str())
    }

    /// The value of the field `name`, or none if it is empty.
    fn optional(&self, name: &str) -> Option<&str> {
        Some(self.get(name).trim()).filter(|value| !value.is_empty())
    }

    /// The id in the field `name`, or none if it is empty.
    fn id(&self, name: &str) -> Result<Option<i64>> {
        self.optional(name)
            .map(|id| {
                id.parse()
                    .with_context(|| format!("{name} is not an id: {id:?}"))
            })
            .transpose()
    }

    /// The ids in the field `name`, separated by commas.
    fn ids(&self, name: &str) -> Result<Vec<i64>> {
        self.get(name)
            .split(',')
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(|id| {
                id.parse()
                    .with_context(|| format!("{name} is not an id: {id:?}"))
            })
            .collect()
    }
}

impl Ui {
    /// The answer to a POST request of `path` with the form body `body`, and the header
    /// `Authorization` `auth`. It changes the store only when `auth` has the key of the owner, and
    /// the form has the secret of the UI.
    pub fn post(&self, path: &str, auth: Option<&str>, body: &str) -> Response {
        if !self.is_owner(auth) {
            return self.unauthorized();
        }
        let form = Form::parse(body);
        if self.secret.is_empty() || !same(form.get("secret"), &self.secret) {
            return self.error(
                403,
                "Refused",
                "The form does not have the secret of this UI. Load the page again, and send \
                 the form again.",
            );
        }
        let Some(action) = Action::of(path) else {
            return self.error(404, "Not found", "The UI has no form at this path.");
        };
        match self.act(&action, &form) {
            Ok(location) => super::redirect(&location),
            Err(err) => self.error(400, "Refused", &format!("{err:#}")),
        }
    }

    /// Takes `action` as the owner, and gives the path of the page of the record that it changed.
    fn act(&self, action: &Action, form: &Form) -> Result<String> {
        let mut store = open(self)?;
        let store = &mut store;
        let id = match *action {
            Action::Answer(id) => {
                decision::answer(store, OWNER, id, form.get("answer"))?;
                return Ok(format!("/decisions/{id}"));
            }
            Action::Add => {
                task::add_to(
                    store,
                    OWNER,
                    form.optional("project"),
                    form.get("title"),
                    form.get("body"),
                    form.id("parent")?,
                    &form.ids("after")?,
                )?
                .id
            }
            Action::Edit(id) => {
                // Only the changed text goes in the edit, so that its event has only real changes.
                let old = task::show(store, id)?.task;
                let changed = |name, old: &str| Some(form.get(name)).filter(|new| *new != old);
                let title = changed("title", &old.title);
                let body = changed("body", &old.body);
                task::edit(store, OWNER, id, title, body)?.id
            }
            Action::Done(id) => task::done(store, OWNER, id)?.id,
            Action::Drop(id) => task::drop(store, OWNER, id, form.get("reason"))?.id,
        };
        Ok(format!("/tasks/{id}"))
    }
}

/// What a post does.
enum Action {
    Answer(i64),
    Add,
    Edit(i64),
    Done(i64),
    Drop(i64),
}

impl Action {
    /// The action of a post to `path`, or none if the UI has no form at the path.
    fn of(path: &str) -> Option<Action> {
        if path == "/tasks" {
            return Some(Action::Add);
        }
        let (record, verb) = path.rsplit_once('/')?;
        if let Some(id) = record.strip_prefix("/decisions/") {
            let id = id.parse().ok()?;
            return (verb == "answer").then_some(Action::Answer(id));
        }
        let id = record.strip_prefix("/tasks/")?.parse().ok()?;
        match verb {
            "edit" => Some(Action::Edit(id)),
            "done" => Some(Action::Done(id)),
            "drop" => Some(Action::Drop(id)),
            _ => None,
        }
    }
}

/// Opens the store to write, as the command `fab` does. The store must exist and have the version
/// that this build reads, so that a post does not make a store or change its schema.
fn open(ui: &Ui) -> Result<Store> {
    Store::open_read_only(&ui.store)?;
    Store::open(&ui.store)
}

/// `given` is `secret`, in a time that does not depend on where they differ.
pub(super) fn same(given: &str, secret: &str) -> bool {
    given.len() == secret.len()
        && given
            .bytes()
            .zip(secret.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_new_each_time() {
        let (one, two) = (secret().unwrap(), secret().unwrap());
        assert_eq!(one.len(), 2 * SECRET_BYTES);
        assert_ne!(one, two);
    }
}
