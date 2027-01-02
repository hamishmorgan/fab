//! The runner of builders: each run is an agent in a bubblewrap sandbox, as a process that lives
//! on after the tick ends.
//!
//! The sandbox makes the host read-only. `/tmp`, `/home`, `/root`, `/run/user`, and the home of the
//! user of the tick, where keys, tokens, and agent sockets are, are private, and show only the
//! binds of the sandbox. The sandbox shows the package of the agent at `/run/user/fab/agent`, not
//! at its real path, which can be in a home. Of the host, only the clone of the task, the home of
//! the agent, and the output directory of the run are writable. The clone is of the mirror of the
//! repository of the project of the task. The mirror is read-only, so that the run can fetch the
//! branch of the task and the newest default branch. The builder of a task of another project also
//! reads a copy of the charter of the fab, read-only, at `$FAB_CHARTER`. The builder gets no GitHub
//! credentials. The network is open.
//!
//! The sandbox has its own process ids. Its first process ends when the script in the sandbox ends,
//! and when the script outside the sandbox ends, with `--die-with-parent`. The kernel then ends each
//! other process of the sandbox, so no process of the agent lives on after its run.
//!
//! The sandbox also hides the home of the fab, where the store and the runs are. It shows the
//! [view](crate::view) of the run read-only instead, and the command `fab` of the tick on PATH, at
//! `/run/user/fab/bin/fab`, set to read the view and to refuse each change.
//!
//! A read-only socket still connects, so the sandbox also hides the sockets of Docker, Podman,
//! and containerd. The host must not give the user of the tick access to other
//! privileged sockets.
//!
//! A run lives on when the service of the tick stops: with a systemd user manager, each run has a
//! scope of its own, which `systemd-run --user --scope` makes. systemd does not supervise the run
//! further: the run keeps all its state in the directory of the run, where the tick reads it, also
//! on a host with no user manager.

use crate::layout::Layout;
use crate::project::{self, Project};
use crate::session::Run;
use crate::tick::{Output, RunState, Runner};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The directory of the command `fab` in the sandbox, which is on PATH. It is outside the homes,
/// because bubblewrap makes each directory of the path of a bind, and the directories of the real
/// path, in the home of the user, would show that home. The sandbox mounts an empty tmpfs on
/// `/run/user`, so bubblewrap can make the directory.
const FAB_BIN: &str = "/run/user/fab/bin";

/// The directory of the package of the agent in the sandbox. It is outside the homes, because
/// bubblewrap makes each directory of the path of a bind, and the directories of the real path,
/// for example in the home of the user, where an installer can put the agent, would show that
/// home. The sandbox mounts an empty tmpfs on `/run/user`, so bubblewrap can make the directory.
const AGENT_PACKAGE: &str = "/run/user/fab/agent";

/// The seconds after its start in the store by which a run has written its process id. A run
/// with no process id after them never started, and is lost.
const LAUNCH: u64 = 120;

/// The author of the commits of a builder: the GitHub account that the tick pushes as.
pub struct Author {
    pub name: String,
    pub email: String,
}

/// Runs builders in bubblewrap sandboxes.
pub struct Sandbox {
    pub layout: Layout,
    /// The real path of the agent program. The sandbox hides home directories, and shows the
    /// directory of the package of the agent at `AGENT_PACKAGE`.
    pub agent: PathBuf,
    /// The real path of the command `fab`, which the sandbox shows on PATH, in `FAB_BIN`, to read
    /// the view of the run.
    pub fab: PathBuf,
    /// The store, which the view of each run copies.
    pub store: PathBuf,
    /// The subscription token of the agent, from `claude setup-token`.
    pub token: String,
    pub model: String,
    /// The time limit of one run, as for timeout(1).
    pub timeout: String,
    pub author: Author,
}

/// The script that runs in the sandbox: a merge of the branch of the task from the mirror, the
/// agent, and then a bundle of the commits that the default branch of the mirror does not have,
/// which the tick reads as data. A clone lives for its whole task, and a fetch does not move
/// `origin/HEAD`, so the script sets it to the default branch of the mirror in each run. Code can
/// add commits to the branch on the forge, for example to update it from the default branch. If
/// the merge fails, the prompt says so. Its arguments: the time limit, the agent, the model, the
/// session flag, the session id, the prompt file, and the output directory.
const INNER: &str = r#"
branch=$(git branch --show-current)
note=""
if ! git fetch -q origin; then
  note="Code could not run \`git fetch origin\`. Fetch, and merge \`origin/$branch\` if it exists."
elif ! git remote set-head origin --auto > /dev/null 2>&1; then
  note="Code could not run \`git remote set-head origin --auto\`. Run it, so that \`origin/HEAD\` is the default branch, and merge \`origin/$branch\` if it exists."
elif git rev-parse -q --verify "refs/remotes/origin/$branch" > /dev/null \
  && ! git merge -q --no-edit "origin/$branch" > /dev/null 2>&1; then
  git merge --abort 2> /dev/null
  note="Code could not merge \`origin/$branch\` into your branch. Merge it, and resolve the conflicts."
fi
timeout "$1" "$2" -p --output-format stream-json --verbose --permission-mode bypassPermissions \
  --strict-mcp-config --model "$3" "$4" "$5" < <(if [[ -n "$note" ]]; then printf '%s\n\n' "$note"; fi; cat "$6")
status=$?
git -c core.hooksPath=/dev/null -c core.fsmonitor=false bundle create -q "$7/change.bundle" HEAD \
  --not origin/HEAD 2> /dev/null || rm -f "$7/change.bundle"
exit "$status"
"#;

/// The script outside the sandbox: it runs its arguments, and records the process id and the exit
/// status, which `state` reads. It removes the view, at `$FAB_VIEW`, before it writes the exit
/// status, so that it cannot remove the view of the next run. It never uses `$FAB_HOME`, which is
/// for the command `fab` in the sandbox.
const OUTER: &str = r#"
echo $$ > "$RUN/pid"
"$@" > "$RUN/transcript.jsonl" 2> "$RUN/agent.err"
status=$?
rm -rf "$FAB_VIEW"
echo $status > "$RUN/exit"
"#;

impl Runner for Sandbox {
    fn files(&self, run: &Run) -> PathBuf {
        self.layout.run(run.task, run.id)
    }
    fn new_session(&self) -> Result<String> {
        Ok(std::fs::read_to_string("/proc/sys/kernel/random/uuid")?
            .trim()
            .to_string())
    }

    /// The agent keeps the transcript of a session in a file `<id>.jsonl` in a directory of
    /// `projects` in its configuration directory.
    fn has_session(&self, task: i64, agent_session: &str) -> bool {
        let projects = self.layout.agent_home(task).join(".claude/projects");
        let name = format!("{agent_session}.jsonl");
        std::fs::read_dir(projects)
            .into_iter()
            .flatten()
            .flatten()
            .any(|project| project.path().join(&name).is_file())
    }

    fn start(
        &self,
        run: &Run,
        project: &Project,
        agent_session: &str,
        resume: bool,
        prompt: &str,
    ) -> Result<()> {
        let mirror = self.layout.mirror(&project.name);
        let clone = self.layout.checkout(run.task);
        let home = self.layout.agent_home(run.task);
        let dir = self.layout.run(run.task, run.id);
        let out = self.layout.out(run.task, run.id);
        if !clone.exists() {
            // The clone is new, so git can run in it.
            let status = Command::new("git")
                .args(["clone", "-q", "--no-tags"])
                .arg(&mirror)
                .arg(&clone)
                .status()?;
            if !status.success() {
                bail!("cannot clone the mirror for task {}", run.task);
            }
            let status = Command::new("git")
                .arg("-C")
                .arg(&clone)
                .args(["checkout", "-q", "-b", &crate::tick::branch(run.task)])
                .status()?;
            if !status.success() {
                bail!("cannot make the branch of task {}", run.task);
            }
        }
        std::fs::create_dir_all(&home)?;
        std::fs::create_dir_all(&out)?;
        std::fs::write(
            home.join(".gitconfig"),
            format!(
                "[user]\n\tname = {}\n\temail = {}\n",
                self.author.name, self.author.email
            ),
        )?;
        let prompt_file = dir.join("prompt.md");
        std::fs::write(&prompt_file, prompt)?;
        let view = self.layout.view(run.task);
        crate::view::make(&self.layout, &self.store, &self.token, &view)?;
        // The builder of another project reads the charter of the fab, which its checkout does not
        // have.
        let charter = if project.name == project::FAB {
            None
        } else {
            Some(copy_charter(&self.layout, run.task)?)
        };

        let agent = &self.agent;
        let package = agent
            .parent()
            .and_then(Path::parent)
            .context("the agent has no package directory")?
            .to_path_buf();
        let agent = Path::new(AGENT_PACKAGE).join(agent.strip_prefix(&package)?);
        let path = match std::env::var("PATH") {
            Ok(path) if !path.is_empty() => format!("{FAB_BIN}:{path}"),
            _ => FAB_BIN.to_string(),
        };
        let flag = if resume { "--resume" } else { "--session-id" };

        // The environment is new, and the token is only in it: arguments are visible to all users.
        let mut command = launcher(
            run,
            user_manager_of_host().as_ref(),
            &self.new_session()?[..8],
        );
        command
            .env("RUN", &dir)
            .env("PATH", &path)
            .env("HOME", &home)
            .env("TERM", "dumb")
            .env("LANG", "C.UTF-8")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("CLAUDE_CODE_OAUTH_TOKEN", &self.token)
            .env("FAB_OUT", &out)
            // The command fab reads the view, as the home of a fab, and changes nothing.
            .env("FAB_HOME", &view)
            .env("FAB_STORE", view.join("store.db"))
            .env("FAB_READ_ONLY", "1")
            .envs(charter.iter().map(|c| ("FAB_CHARTER", c.join("charter"))))
            .env("FAB_VIEW", &view)
            .args(["bash", "-c", OUTER, "run"])
            .args([
                "bwrap",
                "--ro-bind",
                "/",
                "/",
                "--dev",
                "/dev",
                "--proc",
                "/proc",
            ])
            .args([
                "--tmpfs",
                "/tmp",
                "--tmpfs",
                "/home",
                "--tmpfs",
                "/run/user",
                "--tmpfs",
                "/root",
            ])
            // A container engine can mount the host.
            .args(engine_sockets().iter().flat_map(|socket| {
                [
                    "--ro-bind".to_string(),
                    "/dev/null".to_string(),
                    socket.display().to_string(),
                ]
            }))
            // The home of the user of the tick holds the credentials of the forge. Hide it before the
            // binds, which can be in it.
            .args(
                std::env::var_os("HOME")
                    .and_then(|home| exposed(Path::new(&home)))
                    .map(|home| ["--tmpfs".to_string(), home.display().to_string()])
                    .into_iter()
                    .flatten(),
            )
            // The home of the fab holds the store, and the runs with the token. The run reads only
            // its view.
            .args(
                exposed(&self.layout.home)
                    .map(|home| ["--tmpfs".to_string(), home.display().to_string()])
                    .into_iter()
                    .flatten(),
            )
            .arg("--ro-bind")
            .arg(&package)
            .arg(AGENT_PACKAGE)
            .arg("--ro-bind")
            .arg(&self.fab)
            .arg(format!("{FAB_BIN}/fab"))
            .args(bind("--ro-bind", &view))
            .args(bind("--ro-bind", &mirror))
            .args(charter.iter().flat_map(|c| bind("--ro-bind", c)))
            .args(bind("--bind", &clone))
            .args(bind("--bind", &home))
            .args(bind("--bind", &out))
            .args(bind("--ro-bind", &prompt_file))
            .arg("--chdir")
            .arg(&clone)
            // Only the outer script removes the view.
            .args(["--unsetenv", "FAB_VIEW"])
            .args([
                "--die-with-parent",
                "--unshare-pid",
                "bash",
                "-c",
                INNER,
                "inner",
            ])
            .arg(&self.timeout)
            .arg(&agent)
            .arg(&self.model)
            .arg(flag)
            .arg(agent_session)
            .arg(&prompt_file)
            .arg(&out);
        let status = command.status().context("cannot start the run")?;
        if !status.success() {
            bail!("the launcher of the run failed: {status}");
        }
        Ok(())
    }

    fn state(&self, run: &Run) -> Result<RunState> {
        let dir = self.layout.run(run.task, run.id);
        let out = self.layout.out(run.task, run.id);
        // The run makes the file of its exit status before it writes the status, so a file that
        // does not parse is not written yet.
        let exit = || {
            std::fs::read_to_string(dir.join("exit"))
                .ok()
                .and_then(|exit| exit.trim().parse().ok())
        };
        let ended = |exit| {
            Ok(RunState::Ended(
                exit,
                Box::new(output(&dir, &out, &self.token, exit)),
            ))
        };
        if let Some(exit) = exit() {
            return ended(Some(exit));
        }
        let pid = std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
        let Ok(pid) = pid.trim().parse::<u32>() else {
            // setsid -f returns before the run writes all of its process id. A run writes it
            // within seconds, so a run with no process id long after its start never started,
            // for example because the tick stopped between the start in the store and the launch.
            let age =
                crate::seconds(&run.started_at).map(|start| crate::now().saturating_sub(start));
            if age.is_some_and(|age| age > LAUNCH) {
                return ended(exit());
            }
            return Ok(RunState::Running);
        };
        // The host can give the id of a lost run to another process. The arguments of the run
        // have the path of its output directory. The arguments of a process can briefly read as
        // empty, for example while it ends, so only other arguments show another process.
        let proc = PathBuf::from(format!("/proc/{pid}"));
        let path = out.to_string_lossy();
        let other = std::fs::read(proc.join("cmdline"))
            .is_ok_and(|c| !c.is_empty() && !String::from_utf8_lossy(&c).contains(path.as_ref()));
        if proc.exists() && !other {
            return Ok(RunState::Running);
        }
        // The run can write its exit status and end between the two reads. If it did not, the
        // host lost the run.
        ended(exit())
    }
}

/// The real paths of the sockets of container engines on the host.
fn engine_sockets() -> Vec<PathBuf> {
    let mut sockets: Vec<PathBuf> = [
        "/run/docker.sock",
        "/var/run/docker.sock",
        "/run/podman/podman.sock",
        "/run/containerd/containerd.sock",
    ]
    .iter()
    .filter_map(|path| Path::new(path).canonicalize().ok())
    .collect();
    sockets.sort();
    sockets.dedup();
    sockets
}

/// The systemd user manager of the host, which gives each run a scope of its own.
struct UserManager {
    /// The real path of systemd-run.
    systemd_run: PathBuf,
    /// `XDG_RUNTIME_DIR`, where systemd-run finds the user manager.
    runtime_dir: PathBuf,
    /// `DBUS_SESSION_BUS_ADDRESS`, if it is set.
    bus: Option<std::ffi::OsString>,
}

/// The user manager of the host of the tick, if it has one.
fn user_manager_of_host() -> Option<UserManager> {
    user_manager(
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS").as_deref(),
    )
}

/// The user manager in the runtime directory `runtime_dir`: it has the socket `systemd/private`
/// there. It also needs systemd-run on PATH.
fn user_manager(
    runtime_dir: Option<&std::ffi::OsStr>,
    bus: Option<&std::ffi::OsStr>,
) -> Option<UserManager> {
    let runtime_dir = PathBuf::from(runtime_dir?);
    if !runtime_dir.join("systemd/private").exists() {
        return None;
    }
    Some(UserManager {
        systemd_run: which("systemd-run").ok()?,
        runtime_dir,
        bus: bus.map(Into::into),
    })
}

/// The command that starts the program in its arguments as a run, with a new environment, with
/// `setsid -f`, and with a user manager in the scope `fab-run-<task>-<run>-<unique>`. Two fabs on
/// one host, or two tests, can start runs with the same task and run id, so `unique` makes the
/// name of the scope new. The run does not get the variables that find the user manager.
fn launcher(run: &Run, manager: Option<&UserManager>, unique: &str) -> Command {
    let Some(manager) = manager else {
        let mut command = Command::new("setsid");
        command.env_clear().arg("-f");
        return command;
    };
    let mut command = Command::new(&manager.systemd_run);
    command
        .env_clear()
        .env("XDG_RUNTIME_DIR", &manager.runtime_dir);
    if let Some(bus) = &manager.bus {
        command.env("DBUS_SESSION_BUS_ADDRESS", bus);
    }
    command
        // systemd-run expands $ in the command of a scope by default, which would empty each
        // variable of the script of the run.
        .args([
            "--user",
            "--scope",
            "--expand-environment=no",
            "--quiet",
            "--collect",
            "--unit",
        ])
        .arg(format!("fab-run-{}-{}-{unique}", run.task, run.id))
        .args(["--", "env", "-u", "XDG_RUNTIME_DIR", "-u"])
        .arg("DBUS_SESSION_BUS_ADDRESS")
        .args(["setsid", "-f"]);
    command
}

/// The real path of a home directory that the fixed mounts of the sandbox do not hide.
fn exposed(home: &Path) -> Option<PathBuf> {
    let home = home.canonicalize().ok()?;
    let hidden = ["/home", "/root", "/run/user", "/tmp"];
    (!hidden.iter().any(|dir| home.starts_with(dir))).then_some(home)
}

/// Copies the charter of the fab from the default branch of its mirror to a new directory of a task,
/// which the builder of the task reads. Gives the directory, which has the directory `charter`.
fn copy_charter(layout: &Layout, task: i64) -> Result<PathBuf> {
    let dir = layout.charter(task);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    let mut archive = Command::new("git")
        .arg("--git-dir")
        .arg(layout.mirror(project::FAB))
        .args(["archive", "HEAD", "charter"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .context("cannot run git archive")?;
    let stdout = archive.stdout.take().expect("stdout is piped");
    let tar = Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(&dir)
        .stdin(stdout)
        .status()?;
    if !archive.wait()?.success() || !tar.success() {
        bail!("cannot copy the charter of the fab for task {task}");
    }
    Ok(dir)
}

fn bind(flag: &str, path: &Path) -> [String; 3] {
    let path = path.display().to_string();
    [flag.to_string(), path.clone(), path]
}

/// The real path of a program on PATH.
pub fn which(program: &str) -> Result<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
        .with_context(|| format!("{program} is not on PATH"))?
        .canonicalize()
        .with_context(|| format!("cannot find the real path of {program}"))
}

/// The text that replaces the token of the agent.
pub const REDACTED: &str = "[the token of the agent]";

/// Removes the token of the agent from `text`. A token has only characters that JSON and HTML do
/// not escape.
pub fn redact(text: &str, token: &str) -> String {
    if token.is_empty() {
        text.to_string()
    } else {
        text.replace(token, REDACTED)
    }
}

/// The number of lines at the end of agent.err that the report of a run with no report gives.
const ERR_LINES: usize = 20;

/// The file `name` in the output directory `out` of a run, open to read, if it exists.
///
/// The builder writes `out`. A link can point to a file of the host, and a FIFO blocks a read,
/// so a file that is not a regular file is an error. The open does not follow a link and does
/// not block, and the check uses the open file, so a process that replaces the file after the
/// check does not change what the caller reads.
pub fn open(out: &Path, name: &str) -> Result<Option<std::fs::File>> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(out.join(name));
    let not_regular = || anyhow::anyhow!("The file {name} is not a regular file.");
    match file {
        Ok(file) if file.metadata()?.is_file() => Ok(Some(file)),
        Ok(_) => Err(not_regular()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        // An open with O_NOFOLLOW of a link fails with ELOOP.
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => Err(not_regular()),
        Err(e) => Err(e).with_context(|| format!("The file {name} cannot be read.")),
    }
}

/// Copies the bundle of the new commits in the output directory `out` of a run to `copy`, if the
/// run made one, and says if it did. Git reads the copy, which the builder cannot change. A bundle
/// that is not a regular file is an error, as [`open`] says.
pub fn bundle(out: &Path, copy: &Path) -> Result<bool> {
    let Some(mut file) = open(out, "change.bundle")? else {
        return Ok(false);
    };
    let mut to = std::fs::File::create(copy)
        .with_context(|| format!("cannot make the copy {}", copy.display()))?;
    std::io::copy(&mut file, &mut to).context("cannot copy the file change.bundle")?;
    Ok(true)
}

/// What a run left: the final message of the agent, and the files in its output directory. A
/// file that is not valid goes into the report, so that the owner sees it.
fn output(dir: &Path, out: &Path, token: &str, exit: Option<i64>) -> Output {
    let mut output = Output::default();
    // The agent has the token in its environment. The text of the builder goes to the forge, so
    // the token goes out of it.
    let redact = |text: String| redact(&text, token);
    let read = |path: PathBuf| std::fs::read_to_string(path).map(redact);
    if let Ok(transcript) = read(dir.join("transcript.jsonl")) {
        let lines: Vec<serde_json::Value> = transcript
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        // A limit that stopped the agent has the status `rejected`. The status `allowed_warning`
        // warns of a limit that is near, and does not stop the agent.
        output.resets_at = lines
            .iter()
            .map(|v| &v["rate_limit_info"])
            .rfind(|info| info["status"] == "rejected")
            .and_then(|info| info["resetsAt"].as_f64())
            .map(|t| t as u64);
        output.limits = crate::limits::from_transcript(&lines);
        let result = lines.iter().rfind(|v| v["type"] == "result");
        if let Some(result) = result {
            output.report = result["result"].as_str().unwrap_or_default().to_string();
            output.usage = serde_json::json!({
                "cost_usd": result["total_cost_usd"],
                "turns": result["num_turns"],
                "duration_ms": result["duration_ms"],
            });
        }
    }
    if output.report.is_empty() {
        // The cause, for example a failure of bwrap or of the start of the agent, is in agent.err.
        let status = match exit {
            Some(exit) => format!("The exit status is {exit}."),
            None => "The run has no exit status.".to_string(),
        };
        let err = std::fs::read(dir.join("agent.err"))
            .map(|bytes| redact(String::from_utf8_lossy(&bytes).into_owned()));
        let err = match &err {
            Err(_) => Err("The run has no file agent.err."),
            Ok(text) if text.trim().is_empty() => Err("The file agent.err is empty."),
            Ok(text) => Ok(text.trim_end().lines().collect::<Vec<_>>()),
        };
        output.report = match err {
            Err(note) => format!("The agent gave no report. {status} {note}"),
            // An indented block, not a fence: a line of agent.err cannot end it, and `demote`
            // in the tick does not change its lines.
            Ok(lines) => format!(
                "The agent gave no report. {status} The last lines of agent.err:\n\n{}",
                lines[lines.len().saturating_sub(ERR_LINES)..]
                    .iter()
                    .map(|line| format!("    {line}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        };
    }
    // The run makes the bundle only when it has new commits.
    match open(out, "change.bundle") {
        Ok(bundle) => output.commits = bundle.is_some(),
        Err(e) => output.report.push_str(&format!("\n\n{e:#}")),
    }
    if let Some(tasks) = file(out, "tasks.json", token, &mut output.report) {
        output.tasks = tasks;
    }
    output.decision = file(out, "decision.json", token, &mut output.report);
    output.assessment = file(out, "assessment.json", token, &mut output.report);
    output.wait = file(out, "wait.json", token, &mut output.report);
    output.no_change = file(out, "no-change.json", token, &mut output.report);
    output
}

/// The JSON in the file `name` in the output directory `out`, if the file exists. A file that
/// [`open`] refuses, or that is not valid, gives a note in `report`.
fn file<T: serde::de::DeserializeOwned>(
    out: &Path,
    name: &str,
    token: &str,
    report: &mut String,
) -> Option<T> {
    let value = match open(out, name) {
        Ok(None) => return None,
        Ok(Some(mut file)) => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut file, &mut text)
                .map_err(anyhow::Error::from)
                .and_then(|_| Ok(serde_json::from_str(&redact(&text, token))?))
                .map_err(|e| format!("The file {name} is not valid: {e}"))
        }
        Err(e) => Err(format!("{e:#}")),
    };
    value
        .inspect_err(|e| report.push_str(&format!("\n\n{e}")))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run of task 7.
    pub(super) fn run(id: i64) -> Run {
        Run {
            id,
            task: 7,
            reason: "start".into(),
            started_at: String::new(),
            ended_at: None,
            exit: None,
        }
    }

    #[test]
    fn the_output_of_a_run_has_the_last_result_and_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(
            dir.path().join("transcript.jsonl"),
            "{\"type\":\"result\",\"result\":\"first\"}\nnot json\n{\"type\":\"result\",\"result\":\"Done.\",\"total_cost_usd\":0.5,\"num_turns\":3,\"duration_ms\":9}\n",
        )
        .unwrap();
        std::fs::write(out.join("tasks.json"), r#"[{"title": "Two"}]"#).unwrap();
        std::fs::write(out.join("decision.json"), "{not json").unwrap();
        let output = output(dir.path(), &out, "TOKEN-VALUE", Some(0));
        assert!(output.report.starts_with("Done."));
        assert!(output.report.contains("decision.json is not valid"));
        assert_eq!(output.tasks.len(), 1);
        assert!(output.decision.is_none());
        assert_eq!(
            output.usage,
            serde_json::json!({"cost_usd": 0.5, "turns": 3, "duration_ms": 9})
        );
    }

    #[test]
    fn a_fifo_or_a_link_in_the_output_of_a_run_gives_a_note_and_does_not_block() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(out.join("tasks.json"))
            .status()
            .unwrap();
        assert!(status.success());
        let host = dir.path().join("host.json");
        std::fs::write(&host, r#"{"question": "Q", "options": []}"#).unwrap();
        std::os::unix::fs::symlink(&host, out.join("decision.json")).unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let path = dir.path().to_path_buf();
        std::thread::spawn(move || {
            let _ = send.send(output(&path, &out, "TOKEN-VALUE", Some(0)));
        });
        let output = receive
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the read of the output blocks");
        assert!(output.tasks.is_empty());
        assert!(output.decision.is_none());
        assert!(
            output
                .report
                .contains("The file tasks.json is not a regular file.")
        );
        assert!(
            output
                .report
                .contains("The file decision.json is not a regular file.")
        );
    }

    #[test]
    fn the_output_of_a_run_with_a_bundle_has_commits() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        assert!(!output(dir.path(), &out, "TOKEN-VALUE", Some(0)).commits);
        std::fs::write(out.join("change.bundle"), "").unwrap();
        assert!(output(dir.path(), &out, "TOKEN-VALUE", Some(0)).commits);
    }

    #[test]
    fn a_bundle_that_is_not_a_regular_file_gives_no_commits() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let path = out.join("change.bundle");
        let copy = dir.path().join("copy.bundle");
        let host = dir.path().join("host");
        std::fs::write(&host, "host").unwrap();
        std::os::unix::fs::symlink(&host, &path).unwrap();
        assert!(bundle(&out, &copy).is_err(), "a link");
        assert!(!copy.exists(), "a copy of a link");
        let output = output(dir.path(), &out, "TOKEN-VALUE", Some(0));
        assert!(!output.commits);
        assert!(
            output
                .report
                .contains("change.bundle is not a regular file")
        );
        std::fs::remove_file(&path).unwrap();
        let status = Command::new("mkfifo").arg(&path).status().unwrap();
        assert!(status.success());
        // A read of a FIFO with no writer blocks, so the check must not block.
        assert!(bundle(&out, &copy).is_err(), "a FIFO");
        assert!(!super::output(dir.path(), &out, "TOKEN-VALUE", Some(0)).commits);
        std::fs::remove_file(&path).unwrap();
        assert!(!bundle(&out, &copy).unwrap());
        std::fs::write(&path, "data").unwrap();
        assert!(bundle(&out, &copy).unwrap());
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "data");
    }

    /// A process can replace a file of the output after the check. The read uses the file that
    /// the check opened, not the path.
    #[test]
    fn a_file_of_the_output_is_read_from_the_file_that_the_check_opened() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let path = out.join("tasks.json");
        std::fs::write(&path, "checked").unwrap();
        let mut file = open(&out, "tasks.json").unwrap().unwrap();
        let host = dir.path().join("host");
        std::fs::write(&host, "host").unwrap();
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&host, &path).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut file, &mut text).unwrap();
        assert_eq!(text, "checked");
        assert!(open(&out, "tasks.json").is_err(), "a link");
        assert!(open(&out, "decision.json").unwrap().is_none());
    }

    /// The script of a run removes the view, and never the home of the fab, whatever `FAB_HOME`
    /// is.
    #[test]
    fn the_script_of_a_run_removes_the_view_and_not_the_home_of_the_fab() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("fab");
        let view = dir.path().join("view");
        let run = dir.path().join("run");
        for path in [&home, &view, &run] {
            std::fs::create_dir(path).unwrap();
        }
        std::fs::write(home.join("store.db"), "").unwrap();
        let status = Command::new("bash")
            .env("RUN", &run)
            .env("FAB_HOME", &home)
            .env("FAB_VIEW", &view)
            .args(["-c", OUTER, "run", "true"])
            .status()
            .unwrap();
        assert!(status.success());
        assert!(home.join("store.db").exists(), "the home of the fab");
        assert!(!view.exists(), "the view");
        assert_eq!(std::fs::read_to_string(run.join("exit")).unwrap(), "0\n");
    }

    #[test]
    fn the_output_of_a_run_has_its_assessment() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(
            out.join("assessment.json"),
            r#"{"met": false, "reasons": "No test.", "tasks": [{"title": "Add a test"}]}"#,
        )
        .unwrap();
        let assessment = output(dir.path(), &out, "TOKEN-VALUE", Some(0))
            .assessment
            .unwrap();
        assert!(!assessment.met);
        assert_eq!(assessment.reasons, "No test.");
        assert_eq!(assessment.tasks[0].title, "Add a test");
        std::fs::write(out.join("assessment.json"), r#"{"met": true}"#).unwrap();
        let output = output(dir.path(), &out, "TOKEN-VALUE", Some(0));
        assert!(output.assessment.is_none());
        assert!(output.report.contains("assessment.json is not valid"));
    }

    #[test]
    fn the_output_of_a_run_has_its_wait_and_its_report_that_the_task_needs_no_change() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(
            out.join("wait.json"),
            r#"{"after": [48], "reason": "Its branch."}"#,
        )
        .unwrap();
        std::fs::write(out.join("no-change.json"), r#"{"reason": "Main has #46."}"#).unwrap();
        let output = output(dir.path(), &out, "TOKEN-VALUE", Some(0));
        let wait = output.wait.unwrap();
        assert_eq!(
            (wait.after, wait.reason.as_str()),
            (vec![48], "Its branch.")
        );
        assert_eq!(output.no_change.unwrap().reason, "Main has #46.");
    }

    #[test]
    fn the_output_of_a_run_at_the_usage_limit_has_the_reset_time() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let event = |status: &str, resets: u64| {
            format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"{status}","resetsAt":{resets},"rateLimitType":"five_hour"}}}}"#
            )
        };
        let transcript = [
            event("rejected", 1),
            event("rejected", 1798718400),
            event("allowed_warning", 1798999999),
            event("allowed", 2),
            r#"{"type":"result","result":"You've hit your 5-hour limit · resets 8:50pm (Europe/London)"}"#.to_string(),
        ];
        std::fs::write(dir.path().join("transcript.jsonl"), transcript.join("\n")).unwrap();
        let output = output(dir.path(), &out, "TOKEN-VALUE", Some(1));
        assert_eq!(output.resets_at, Some(1798718400));
        // The events have no windows, so they give no state of the limits.
        assert_eq!(output.limits, []);
        let windows = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.4,"resetsAt":1798718400,"status":"allowed"}}}}"#;
        std::fs::write(dir.path().join("transcript.jsonl"), windows).unwrap();
        let output = super::output(dir.path(), &out, "TOKEN-VALUE", Some(0));
        assert_eq!(output.limits[0].utilization, 0.4);
    }

    #[test]
    fn a_home_outside_the_hidden_directories_is_exposed() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(exposed(dir.path()), None, "/tmp is hidden");
        assert_eq!(exposed(Path::new("/root")), None);
        assert_eq!(exposed(Path::new("/does/not/exist")), None);
        assert_eq!(exposed(Path::new("/var")), Some(PathBuf::from("/var")));
    }

    #[test]
    fn the_output_of_a_run_has_no_token() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(
            dir.path().join("transcript.jsonl"),
            "{\"type\":\"result\",\"result\":\"The token is TOKEN-VALUE.\"}\n",
        )
        .unwrap();
        std::fs::write(
            out.join("tasks.json"),
            r#"[{"title": "TOKEN-VALUE", "body": "x TOKEN-VALUE"}]"#,
        )
        .unwrap();
        let output = output(dir.path(), &out, "TOKEN-VALUE", Some(0));
        assert_eq!(output.report, "The token is [the token of the agent].");
        assert_eq!(output.tasks[0].title, "[the token of the agent]");
        assert!(!output.tasks[0].body.contains("TOKEN-VALUE"));
    }

    /// A sandbox with no agent, to read the state of runs in the directory `root`.
    fn bare(root: &Path) -> Sandbox {
        Sandbox {
            layout: Layout {
                home: root.to_path_buf(),
            },
            agent: PathBuf::new(),
            fab: PathBuf::new(),
            store: PathBuf::new(),
            token: String::new(),
            model: String::new(),
            timeout: String::new(),
            author: Author {
                name: String::new(),
                email: String::new(),
            },
        }
    }

    /// A stop of the tick between the start of a run in the store and its launch leaves a run
    /// that never started: its directory has only its prompt. The run is lost when it still has
    /// no process id some minutes after its start.
    #[test]
    fn a_run_with_no_process_id_minutes_after_its_start_is_lost() {
        let root = tempfile::tempdir().unwrap();
        let sandbox = bare(root.path());
        let run = Run {
            started_at: "2027-01-02T17:55:42.950Z".into(),
            ..run(1)
        };
        let dir = sandbox.layout.run(7, 1);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("prompt.md"), "The prompt.").unwrap();
        let state = sandbox.state(&run).unwrap();
        assert!(matches!(state, RunState::Ended(None, _)), "{state:?}");
    }

    /// The launch of a run returns before the run writes its process id.
    #[test]
    fn a_run_with_no_process_id_just_after_its_start_is_running() {
        let root = tempfile::tempdir().unwrap();
        let sandbox = bare(root.path());
        let now = Command::new("date")
            .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
            .output()
            .unwrap();
        let run = Run {
            started_at: String::from_utf8(now.stdout).unwrap().trim().into(),
            ..run(1)
        };
        let dir = sandbox.layout.run(7, 1);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("prompt.md"), "The prompt.").unwrap();
        let state = sandbox.state(&run).unwrap();
        assert!(matches!(state, RunState::Running), "{state:?}");
    }

    /// The run makes its exit file, and then writes the status into it. Between the two, the file
    /// is empty, and the run is still running.
    #[test]
    fn a_run_with_an_empty_exit_file_is_running() {
        let root = tempfile::tempdir().unwrap();
        let sandbox = bare(root.path());
        let run = run(1);
        let dir = sandbox.layout.run(7, 1);
        let out = sandbox.layout.out(7, 1);
        std::fs::create_dir_all(&out).unwrap();
        // A process with the output directory in its arguments, as the run has. As the run, it
        // writes its own process id. Its arguments can read as those of the test until it does.
        let mut process = Command::new("sh")
            .args(["-c", r#"echo $$ > "$0/../pid"; sleep 10; true"#])
            .arg(&out)
            .spawn()
            .unwrap();
        while std::fs::read_to_string(dir.join("pid")).map_or(true, |pid| !pid.ends_with('\n')) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        std::fs::write(dir.join("exit"), "").unwrap();
        let state = sandbox.state(&run).unwrap();
        process.kill().unwrap();
        process.wait().unwrap();
        assert!(matches!(state, RunState::Running), "{state:?}");
    }

    fn words(command: &Command) -> Vec<String> {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|word| word.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_run_starts_in_its_own_scope_when_the_host_has_a_user_manager() {
        let manager = UserManager {
            systemd_run: PathBuf::from("/bin/systemd-run"),
            runtime_dir: PathBuf::from("/run/user/1000"),
            bus: Some("unix:path=/run/user/1000/bus".into()),
        };
        let command = launcher(&run(3), Some(&manager), "0a1b2c3d");
        assert_eq!(
            words(&command),
            [
                "/bin/systemd-run",
                "--user",
                "--scope",
                "--expand-environment=no",
                "--quiet",
                "--collect",
                "--unit",
                "fab-run-7-3-0a1b2c3d",
                "--",
                "env",
                "-u",
                "XDG_RUNTIME_DIR",
                "-u",
                "DBUS_SESSION_BUS_ADDRESS",
                "setsid",
                "-f"
            ]
        );
        // systemd-run finds the user manager with these, and the run does not get them.
        let envs: Vec<_> = command.get_envs().collect();
        assert!(envs.contains(&("XDG_RUNTIME_DIR".as_ref(), Some("/run/user/1000".as_ref()))));
        assert!(envs.contains(&(
            "DBUS_SESSION_BUS_ADDRESS".as_ref(),
            Some("unix:path=/run/user/1000/bus".as_ref())
        )));
        assert_eq!(
            words(&launcher(&run(3), None, "0a1b2c3d")),
            ["setsid", "-f"]
        );
        assert!(
            launcher(&run(3), None, "0a1b2c3d")
                .get_envs()
                .next()
                .is_none()
        );
    }

    #[test]
    fn a_host_has_a_user_manager_when_its_socket_exists() {
        let dir = tempfile::tempdir().unwrap();
        assert!(user_manager(Some(dir.path().as_os_str()), None).is_none());
        assert!(user_manager(None, None).is_none());
        std::fs::create_dir(dir.path().join("systemd")).unwrap();
        std::fs::write(dir.path().join("systemd/private"), "").unwrap();
        // The test passes where systemd-run is on PATH, and the fab needs systemd.
        let manager = user_manager(Some(dir.path().as_os_str()), None).unwrap();
        assert_eq!(manager.runtime_dir, dir.path());
        assert!(manager.systemd_run.ends_with("systemd-run"));
    }

    #[test]
    fn a_run_with_no_transcript_has_a_report_that_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let output = output(dir.path(), &dir.path().join("out"), "TOKEN-VALUE", None);
        assert_eq!(
            output.report,
            "The agent gave no report. The run has no exit status. The run has no file agent.err."
        );
    }

    #[test]
    fn a_run_with_a_blank_agent_err_has_a_report_that_says_so() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("agent.err"), "\n  \n").unwrap();
        let output = output(dir.path(), &dir.path().join("out"), "TOKEN-VALUE", Some(1));
        assert_eq!(
            output.report,
            "The agent gave no report. The exit status is 1. The file agent.err is empty."
        );
    }

    #[test]
    fn a_run_with_no_report_gives_its_exit_status_and_the_end_of_agent_err() {
        let dir = tempfile::tempdir().unwrap();
        let mut lines: Vec<String> = (1..=30).map(|n| format!("line {n} TOKEN-VALUE")).collect();
        lines.extend(["```".to_string(), "# heading".to_string()]);
        lines.extend(std::iter::repeat_n(String::new(), 25));
        std::fs::write(dir.path().join("agent.err"), lines.join("\n")).unwrap();
        let output = output(dir.path(), &dir.path().join("out"), "TOKEN-VALUE", Some(1));
        assert!(
            output.report.starts_with(
                "The agent gave no report. The exit status is 1. The last lines of agent.err:\
                 \n\n    line 13 [the token of the agent]\n"
            ),
            "{}",
            output.report
        );
        assert!(
            output
                .report
                .ends_with("line 30 [the token of the agent]\n    ```\n    # heading"),
            "{}",
            output.report
        );
        assert!(!output.report.contains("line 12 "));
        assert!(!output.report.contains("TOKEN-VALUE"));
    }
}

/// Runs a real sandbox with a fake agent. It needs bubblewrap and user namespaces, which CI runners
/// can lack, so it runs only on request: `cargo test -- --ignored`.
#[cfg(test)]
mod sandbox_tests {
    use super::tests::run;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// A fake agent: it fails if it can see the home of the user, or the command `fab` or its
    /// package at their real paths, which can be in that home. Else it commits, adds a task, and
    /// gives a report in the form of the real agent.
    const AGENT: &str = r#"#!/usr/bin/env bash
cat > /dev/null
if [[ -e "HOME_OF_USER" ]]; then echo '{"type":"result","result":"the home is visible"}'; exit 1; fi
if [[ -e "REAL_FAB" ]]; then echo '{"type":"result","result":"fab is at its real path"}'; exit 1; fi
if [[ -e "REAL_PACKAGE" ]]; then echo '{"type":"result","result":"the package is at its real path"}'; exit 1; fi
echo change > change.txt
git add change.txt
git commit -q -m change
echo '[{"title": "Next"}]' > "$FAB_OUT/tasks.json"
echo "{\"type\":\"result\",\"result\":\"Committed with $*.\"}"
"#;

    /// A fake agent that reports the files of the checkout, and the first line of its prompt.
    const LOOK: &str = r#"#!/usr/bin/env bash
prompt=$(head -n 1)
echo "{\"type\":\"result\",\"result\":\"$(ls | tr '\n' ' ')| $prompt\"}"
"#;

    /// A fake agent that reads the view of its run: it lists the tasks and the events, tries to add
    /// a task, and reads the transcript of run 1 of task 3. It writes what it finds to
    /// $FAB_OUT/look.txt.
    const VIEW: &str = r#"#!/usr/bin/env bash
cat > /dev/null
{
  fab task list
  fab events
  fab task add --title Two 2>&1
  cat "$FAB_HOME/tasks/3/runs/1/transcript.jsonl"
} > "$FAB_OUT/look.txt"
echo '{"type":"result","result":"Looked."}'
"#;

    /// The project of the fab.
    fn the_fab() -> Project {
        Project {
            name: project::FAB.into(),
            repository: "hamishmorgan/fab".into(),
            created_at: String::new(),
        }
    }

    /// The command `fab` of this build, which `cargo test` builds next to the tests.
    fn fab() -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        exe.parent().and_then(Path::parent).unwrap().join("fab")
    }

    /// A fab home with a mirror of a repository with one commit on its default branch, trunk, and a sandbox with the
    /// fake agent `agent`. Gives the temporary directory, the sandbox, and the seed repository.
    fn setup(agent: &str) -> (tempfile::TempDir, Sandbox, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let layout = Layout {
            home: root.path().join("fab"),
        };
        let seed = root.path().join("seed");
        std::fs::create_dir_all(&seed).unwrap();
        git(&seed, &["init", "-q", "-b", "trunk"]);
        std::fs::write(seed.join("README.md"), "seed\n").unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-q", "-m", "seed"]);
        let status = Command::new("git")
            .args(["clone", "-q", "--bare"])
            .arg(&seed)
            .arg(layout.mirror("fab"))
            .status()
            .unwrap();
        assert!(status.success());
        let store = layout.home.join("store.db");
        let mut fab_store = crate::Store::open(&store).unwrap();
        crate::task::add(&mut fab_store, "tester", "One", "", None, &[]).unwrap();
        // The package of the agent is in the temporary directory, which the sandbox hides, as the
        // sandbox hides the home of the user, where an installer can put the agent.
        let package = root.path().join("agent");
        let path = package.join("bin/claude");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // A copy of the command fab in the temporary directory, which the sandbox hides, as the
        // sandbox hides the home of the user, where the command fab of the tick is.
        let fab = root.path().join("fab-bin/fab");
        std::fs::create_dir_all(fab.parent().unwrap()).unwrap();
        std::fs::copy(self::fab(), &fab).unwrap();
        let user_home = std::env::var("HOME").unwrap();
        let agent = agent
            .replace("HOME_OF_USER", &user_home)
            .replace("REAL_FAB", &fab.display().to_string())
            .replace("REAL_PACKAGE", &package.display().to_string());
        std::fs::write(&path, agent).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let sandbox = Sandbox {
            layout,
            agent: path.canonicalize().unwrap(),
            fab,
            store,
            token: "not a token".into(),
            model: "a-model".into(),
            timeout: "1m".into(),
            author: Author {
                name: "a-bot".into(),
                email: "1+a-bot@users.noreply.github.com".into(),
            },
        };
        (root, sandbox, seed)
    }

    /// Waits for a run to end, and gives its exit status and output. It prints the exit status
    /// and the errors of the agent, which the test shows if it fails.
    fn wait(sandbox: &Sandbox, run: &Run) -> (Option<i64>, Output) {
        for _ in 0..100 {
            if let RunState::Ended(exit, output) = sandbox.state(run).unwrap() {
                let errors =
                    std::fs::read_to_string(sandbox.layout.run(run.task, run.id).join("agent.err"));
                eprintln!(
                    "The run ended with the exit status {exit:?}, and the errors {errors:?}."
                );
                return (exit, *output);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("the run did not end")
    }

    #[test]
    #[ignore]
    fn a_run_in_the_sandbox_gives_a_bundle_and_a_report() {
        let (_root, sandbox, _seed) = setup(AGENT);
        let run = run(1);
        sandbox
            .start(&run, &the_fab(), "an-id", false, "Do it.")
            .unwrap();
        let (exit, output) = wait(&sandbox, &run);
        assert_eq!(
            output.report,
            "Committed with -p --output-format stream-json --verbose --permission-mode \
             bypassPermissions --strict-mcp-config --model a-model --session-id an-id."
        );
        assert_eq!(exit, Some(0));
        assert_eq!(output.tasks.len(), 1);
        assert!(sandbox.layout.out(7, 1).join("change.bundle").exists());
        let author = Command::new("git")
            .arg("-C")
            .arg(sandbox.layout.checkout(7))
            .args(["log", "-1", "--format=%an <%ae>"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&author.stdout).trim(),
            "a-bot <1+a-bot@users.noreply.github.com>"
        );
    }

    /// The sandbox has its own process ids, and its first process dies with the run. So no process
    /// of the agent lives on after the run, to change the output after the tick reads it.
    #[test]
    #[ignore]
    fn no_process_of_the_agent_lives_on_after_its_run() {
        let late = "#!/usr/bin/env bash\ncat > /dev/null\n\
                    setsid -f bash -c 'sleep 1; echo late > \"$FAB_OUT/late\"'\n\
                    echo '{\"type\":\"result\",\"result\":\"Left.\"}'\n";
        let (_root, sandbox, _seed) = setup(late);
        let run = run(1);
        sandbox
            .start(&run, &the_fab(), "an-id", false, "Leave.")
            .unwrap();
        let (exit, output) = wait(&sandbox, &run);
        assert_eq!((exit, output.report.as_str()), (Some(0), "Left."));
        std::thread::sleep(std::time::Duration::from_secs(2));
        assert!(!sandbox.layout.out(7, 1).join("late").exists());
    }

    #[test]
    #[ignore]
    fn a_run_is_in_its_own_scope_not_in_the_cgroup_of_the_tick() {
        let slow = "#!/usr/bin/env bash\ncat > /dev/null\nsleep 2\n\
                    echo '{\"type\":\"result\",\"result\":\"Waited.\"}'\n";
        let (_root, sandbox, _seed) = setup(slow);
        assert!(
            user_manager_of_host().is_some(),
            "the host has no systemd user manager"
        );
        let run = run(1);
        sandbox
            .start(&run, &the_fab(), "an-id", false, "Wait.")
            .unwrap();
        let pid = sandbox.layout.run(7, run.id).join("pid");
        while std::fs::read_to_string(&pid).map_or(true, |pid| !pid.ends_with('\n')) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let pid = std::fs::read_to_string(&pid).unwrap();
        let cgroup = std::fs::read_to_string(format!("/proc/{}/cgroup", pid.trim())).unwrap();
        let (exit, output) = wait(&sandbox, &run);
        assert_eq!((exit, output.report.as_str()), (Some(0), "Waited."));
        assert!(
            cgroup
                .trim_end()
                .rsplit_once("/fab-run-7-1-")
                .is_some_and(|(_, unit)| unit.ends_with(".scope")),
            "{cgroup}"
        );
    }

    #[test]
    #[ignore]
    fn a_run_with_no_report_gives_the_end_of_agent_err() {
        let fail =
            "#!/usr/bin/env bash\necho \"cannot start: $CLAUDE_CODE_OAUTH_TOKEN\" >&2\nexit 3\n";
        let (_root, sandbox, _seed) = setup(fail);
        let run = run(1);
        sandbox
            .start(&run, &the_fab(), "an-id", false, "Do it.")
            .unwrap();
        let (exit, output) = wait(&sandbox, &run);
        assert_eq!(exit, Some(3));
        assert_eq!(
            output.report,
            "The agent gave no report. The exit status is 3. The last lines of agent.err:\n\n\
             \x20   cannot start: [the token of the agent]"
        );
    }

    /// A fake agent that reports the files of the checkout, the charter of the fab, and whether
    /// it can change the charter.
    const CHARTER: &str = r#"#!/usr/bin/env bash
cat > /dev/null
write=$(touch "$FAB_CHARTER/new.md" 2>/dev/null && echo writable || echo read-only)
echo "{\"type\":\"result\",\"result\":\"$(ls | tr '\n' ' ')| $(cat "$FAB_CHARTER/README.md") | $write\"}"
"#;

    #[test]
    #[ignore]
    fn a_run_of_another_project_clones_its_repository_and_reads_the_charter_of_the_fab() {
        let (root, sandbox, seed) = setup(CHARTER);
        std::fs::create_dir_all(seed.join("charter")).unwrap();
        std::fs::write(seed.join("charter/README.md"), "The charter.").unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-q", "-m", "charter"]);
        let fab_mirror = sandbox.layout.mirror(project::FAB);
        git(
            &seed,
            &["push", "-q", &fab_mirror.to_string_lossy(), "trunk"],
        );
        let site = root.path().join("site");
        std::fs::create_dir_all(&site).unwrap();
        git(&site, &["init", "-q", "-b", "trunk"]);
        std::fs::write(site.join("site.md"), "site\n").unwrap();
        git(&site, &["add", "."]);
        git(&site, &["commit", "-q", "-m", "site"]);
        let mirror = sandbox.layout.mirror("site");
        std::fs::create_dir_all(mirror.parent().unwrap()).unwrap();
        let status = Command::new("git")
            .args(["clone", "-q", "--bare"])
            .arg(&site)
            .arg(&mirror)
            .status()
            .unwrap();
        assert!(status.success());
        let project = Project {
            name: "site".into(),
            repository: "owner/site".into(),
            created_at: String::new(),
        };
        let run = run(1);
        sandbox
            .start(&run, &project, "an-id", false, "Look.")
            .unwrap();
        let (_, output) = wait(&sandbox, &run);
        assert_eq!(output.report, "site.md | The charter. | read-only");
    }

    #[test]
    #[ignore]
    fn a_run_starts_with_the_commits_that_code_added_to_the_branch() {
        let (_root, sandbox, seed) = setup(LOOK);
        let first = run(1);
        sandbox
            .start(&first, &the_fab(), "an-id", false, "First.")
            .unwrap();
        wait(&sandbox, &first);
        // Code adds a commit to the branch of the task on the forge, and the mirror gets it.
        git(&seed, &["checkout", "-q", "-b", "task/7"]);
        std::fs::write(seed.join("update.txt"), "update\n").unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-q", "-m", "update"]);
        git(
            &sandbox.layout.mirror("fab"),
            &["fetch", "-q", seed.to_str().unwrap(), "task/7:task/7"],
        );
        let second = run(2);
        sandbox
            .start(&second, &the_fab(), "an-id", true, "Second.")
            .unwrap();
        let (_, output) = wait(&sandbox, &second);
        assert_eq!(output.report, "README.md update.txt | Second.");
    }

    #[test]
    #[ignore]
    fn a_run_in_an_old_clone_follows_the_default_branch_of_the_mirror() {
        let (_root, sandbox, _seed) = setup(AGENT);
        let first = run(1);
        sandbox
            .start(&first, &the_fab(), "an-id", false, "First.")
            .unwrap();
        wait(&sandbox, &first);
        // The default branch on GitHub moves from trunk to release, and the tick moves the HEAD
        // of the mirror.
        let mirror = sandbox.layout.mirror("fab");
        git(&mirror, &["branch", "-m", "trunk", "release"]);
        let clone = sandbox.layout.checkout(7);
        // A prune of the old branch in the clone, as `git fetch --prune` does.
        git(&clone, &["update-ref", "-d", "refs/remotes/origin/trunk"]);
        let second = run(2);
        sandbox
            .start(&second, &the_fab(), "an-id", true, "Second.")
            .unwrap();
        wait(&sandbox, &second);
        let head = Command::new("git")
            .arg("-C")
            .arg(&clone)
            .args(["symbolic-ref", "refs/remotes/origin/HEAD"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&head.stdout).trim(),
            "refs/remotes/origin/release"
        );
        assert!(sandbox.layout.out(7, 2).join("change.bundle").exists());
    }

    #[test]
    #[ignore]
    fn a_merge_that_fails_goes_into_the_prompt() {
        let (_root, sandbox, seed) = setup(LOOK);
        let first = run(1);
        sandbox
            .start(&first, &the_fab(), "an-id", false, "First.")
            .unwrap();
        wait(&sandbox, &first);
        // The clone and the branch on the forge change the same file in different ways.
        let clone = sandbox.layout.checkout(7);
        std::fs::write(clone.join("README.md"), "clone\n").unwrap();
        git(&clone, &["commit", "-q", "-am", "clone"]);
        git(&seed, &["checkout", "-q", "-b", "task/7"]);
        std::fs::write(seed.join("README.md"), "forge\n").unwrap();
        git(&seed, &["commit", "-q", "-am", "forge"]);
        git(
            &sandbox.layout.mirror("fab"),
            &["fetch", "-q", seed.to_str().unwrap(), "task/7:task/7"],
        );
        let second = run(2);
        sandbox
            .start(&second, &the_fab(), "an-id", true, "Second.")
            .unwrap();
        let (_, output) = wait(&sandbox, &second);
        assert!(
            output
                .report
                .starts_with("README.md | Code could not merge `origin/task/7`"),
            "{}",
            output.report
        );
        assert_eq!(
            std::fs::read_to_string(clone.join("README.md")).unwrap(),
            "clone\n"
        );
    }

    #[test]
    #[ignore]
    fn a_run_reads_a_view_of_the_store_and_the_runs_with_a_read_only_fab() {
        let (_root, sandbox, _seed) = setup(VIEW);
        let other = sandbox.layout.run(3, 1);
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(
            other.join("transcript.jsonl"),
            "The token is not a token.\n",
        )
        .unwrap();
        // The token in the store: the body of a task, and its event.
        let mut store = crate::Store::open(&sandbox.store).unwrap();
        crate::task::add(&mut store, "tester", "Two", "not a token", None, &[]).unwrap();
        drop(store);
        let run = run(1);
        sandbox
            .start(&run, &the_fab(), "an-id", false, "Look.")
            .unwrap();
        let (exit, output) = wait(&sandbox, &run);
        assert_eq!((exit, output.report.as_str()), (Some(0), "Looked."));
        let look = std::fs::read_to_string(sandbox.layout.out(7, 1).join("look.txt")).unwrap();
        assert!(look.contains("\"title\": \"One\""), "{look}");
        assert!(look.contains("fab: the store is read-only"), "{look}");
        assert!(
            look.contains("The token is [the token of the agent]."),
            "{look}"
        );
        assert!(!look.contains("not a token"), "{look}");
        let store = crate::Store::open(&sandbox.store).unwrap();
        assert_eq!(
            crate::task::list(&store, crate::task::States::All)
                .unwrap()
                .len(),
            2
        );
        // The run removes its view when it ends.
        assert!(!sandbox.layout.view(7).exists());
    }
}
