//! The forms of the UI, and the actions that their posts take: answer a decision; add, edit,
//! prioritize, finish, and drop a task, and make it wait or end its waits; add, stop, and start a
//! routine; add and retire an objective; add a project; and end the pause at the usage limit. Each
//! action calls the same function of the library as the command `fab`, with the actor `owner`, and
//! a post changes nothing that the command cannot change.
//!
//! Only a request with the key of the owner, as [`login`] says, gets the forms or changes the store.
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
use super::{Response, Ui, decode, encode};
use crate::owner::OWNER;
use crate::{Store, decision, objective, project, routine, task, tick, wait};
use anyhow::{Context, Result, bail};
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

    /// The whole number in the field `name`, or none if it is empty.
    fn number(&self, name: &str) -> Result<Option<i64>> {
        self.optional(name)
            .map(|n| {
                n.parse()
                    .with_context(|| format!("{name} is not a whole number: {n:?}"))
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

    /// The ids in the field `name`, separated by commas, of which there must be at least one, as
    /// the command `fab` requires.
    fn some_ids(&self, name: &str) -> Result<Vec<i64>> {
        let ids = self.ids(name)?;
        anyhow::ensure!(!ids.is_empty(), "{name} needs at least one id");
        Ok(ids)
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
        if !same(form.get("secret"), &self.secret) {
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

    /// Takes `action` as the owner, and gives the path of the page to show next: the page of the
    /// record that it changed, or the overview for a resume, which changes no record.
    fn act(&self, action: &Action, form: &Form) -> Result<String> {
        let mut store = open(self)?;
        let store = &mut store;
        let task = |t: task::Task| format!("/tasks/{}", t.id);
        let routine = |r: routine::Routine| format!("/routines/{}", r.id);
        let objective = |o: objective::Objective| format!("/objectives/{}", o.id);
        Ok(match *action {
            Action::Answer(id) => {
                decision::answer(store, OWNER, id, form.get("answer"))?;
                format!("/decisions/{id}")
            }
            Action::Add => task(task::add_to(
                store,
                OWNER,
                form.optional("project"),
                form.get("title"),
                form.get("body"),
                form.id("parent")?,
                &form.ids("after")?,
                form.number("priority")?,
            )?),
            Action::Edit(id) => {
                // Only the changed text goes in the edit, so that its event has only real changes.
                let old = task::show(store, id)?.task;
                let changed = |name, old: &str| Some(form.get(name)).filter(|new| *new != old);
                let title = changed("title", &old.title);
                let body = changed("body", &old.body);
                task(task::edit(store, OWNER, id, title, body)?)
            }
            Action::Priority(id) => {
                let priority = form
                    .number("priority")?
                    .context("a priority needs a number")?;
                task(task::prioritize(store, OWNER, id, priority)?)
            }
            Action::Done(id) => task(task::done(store, OWNER, id)?),
            Action::Drop(id) => task(task::drop(store, OWNER, id, form.get("reason"))?),
            Action::Wait(id) => task(wait::add(store, OWNER, id, &form.some_ids("after")?)?),
            Action::Unwait(id) => task(wait::remove(store, OWNER, id, &form.some_ids("after")?)?),
            Action::AddRoutine => {
                let trigger = match (form.optional("every"), form.optional("event")) {
                    (Some(every), None) => routine::Trigger::Every(routine::parse_every(every)?),
                    (None, Some(kind)) => routine::Trigger::Event(kind.to_string()),
                    _ => bail!("a routine needs one trigger: a schedule or an event"),
                };
                let (title, body) = (form.get("title"), form.get("body"));
                routine(routine::add(store, OWNER, title, body, &trigger)?)
            }
            Action::Stop(id) => routine(routine::stop(store, OWNER, id)?),
            Action::Start(id) => routine(routine::start(store, OWNER, id)?),
            Action::AddObjective => {
                let every = routine::parse_every(form.get("every").trim())?;
                let (title, statement) = (form.get("title"), form.get("statement"));
                objective(objective::add(store, OWNER, title, statement, every)?)
            }
            Action::Retire(id) => objective(objective::retire(store, OWNER, id)?),
            Action::AddProject => {
                let p = project::add(store, OWNER, form.get("name"), form.get("repository"))?;
                format!("/projects/{}", encode(&p.name))
            }
            Action::Resume => {
                tick::resume(store, OWNER)?;
                "/".into()
            }
        })
    }
}

/// What a post does.
enum Action {
    Answer(i64),
    Add,
    Edit(i64),
    Priority(i64),
    Done(i64),
    Drop(i64),
    Wait(i64),
    Unwait(i64),
    AddRoutine,
    Stop(i64),
    Start(i64),
    AddObjective,
    Retire(i64),
    AddProject,
    Resume,
}

impl Action {
    /// The action of a post to `path`, or none if the UI has no form at the path.
    fn of(path: &str) -> Option<Action> {
        match path {
            "/tasks" => return Some(Action::Add),
            "/routines" => return Some(Action::AddRoutine),
            "/objectives" => return Some(Action::AddObjective),
            "/projects" => return Some(Action::AddProject),
            "/resume" => return Some(Action::Resume),
            _ => {}
        }
        let (record, verb) = path.rsplit_once('/')?;
        let (kind, id) = record.strip_prefix('/')?.split_once('/')?;
        let id = id.parse().ok()?;
        match (kind, verb) {
            ("decisions", "answer") => Some(Action::Answer(id)),
            ("tasks", "edit") => Some(Action::Edit(id)),
            ("tasks", "priority") => Some(Action::Priority(id)),
            ("tasks", "done") => Some(Action::Done(id)),
            ("tasks", "drop") => Some(Action::Drop(id)),
            ("tasks", "wait") => Some(Action::Wait(id)),
            ("tasks", "unwait") => Some(Action::Unwait(id)),
            ("routines", "stop") => Some(Action::Stop(id)),
            ("routines", "start") => Some(Action::Start(id)),
            ("objectives", "retire") => Some(Action::Retire(id)),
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
