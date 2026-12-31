//! The runner of builders: each run is an agent in a bubblewrap sandbox, as a process that lives
//! on after the tick ends.
//!
//! The sandbox makes the host read-only. `/tmp`, `/home`, `/root`, `/run/user`, and the home of the
//! user of the tick, where keys, tokens, and agent sockets are, are empty and private. Of the host,
//! only the clone of the task, the home of the agent, and the output directory of the run are
//! writable. The mirror is read-only, so that the builder can fetch the newest default branch. The
//! builder gets no GitHub credentials. The network is open.
//!
//! A read-only socket still connects, so the sandbox also hides the sockets of Docker, Podman,
//! and containerd. The host must not give the user of the tick access to other
//! privileged sockets.
//!
//! `systemd-run --user` could supervise the runs. The fab does not use it, because `setsid` needs no
//! session bus, and keeps all the state of a run in the directory of the run, where the tick
//! reads it.

use crate::layout::Layout;
use crate::session::Run;
use crate::tick::{Output, RunState, Runner};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs builders in bubblewrap sandboxes.
pub struct Sandbox {
    pub layout: Layout,
    /// The real path of the agent program. The sandbox hides home directories, and shows the
    /// directory of the package of the agent.
    pub agent: PathBuf,
    /// The subscription token of the agent, from `claude setup-token`.
    pub token: String,
    pub model: String,
    /// The time limit of one run, as for timeout(1).
    pub timeout: String,
}

/// The script that runs in the sandbox: the agent, and then a bundle of the new commits, which the
/// tick reads as data. Its arguments: the time limit, the agent, the model, the session flag, the
/// session id, the prompt file, and the output directory.
const INNER: &str = r#"
timeout "$1" "$2" -p --output-format stream-json --verbose --permission-mode bypassPermissions \
  --strict-mcp-config --model "$3" "$4" "$5" < "$6"
status=$?
git -c core.hooksPath=/dev/null -c core.fsmonitor=false bundle create -q "$7/change.bundle" HEAD \
  --not origin/main 2> /dev/null || rm -f "$7/change.bundle"
exit "$status"
"#;

impl Runner for Sandbox {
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

    fn start(&self, run: &Run, agent_session: &str, resume: bool, prompt: &str) -> Result<()> {
        let clone = self.layout.checkout(run.task);
        let home = self.layout.agent_home(run.task);
        let dir = self.layout.run(run.task, run.id);
        let out = self.layout.out(run.task, run.id);
        if !clone.exists() {
            // The clone is new, so git can run in it.
            let status = Command::new("git")
                .args(["clone", "-q", "--no-tags"])
                .arg(self.layout.mirror())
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
            "[user]\n\tname = fab\n\temail = fab@users.noreply.github.com\n",
        )?;
        let prompt_file = dir.join("prompt.md");
        std::fs::write(&prompt_file, prompt)?;

        let agent = &self.agent;
        let package = agent
            .parent()
            .and_then(Path::parent)
            .context("the agent has no package directory")?
            .to_path_buf();
        let path = std::env::var("PATH").unwrap_or_default();
        let flag = if resume { "--resume" } else { "--session-id" };

        // setsid -f starts the run in its own session, so the run lives on after the tick ends.
        // The outer script records the process id and the exit status, which `state` reads.
        let outer = r#"
echo $$ > "$RUN/pid"
"$@" > "$RUN/transcript.jsonl" 2> "$RUN/agent.err"
echo $? > "$RUN/exit"
"#;
        // The environment is new, and the token is only in it: arguments are visible to all users.
        let mut command = Command::new("setsid");
        command
            .env_clear()
            .env("RUN", &dir)
            .env("PATH", &path)
            .env("HOME", &home)
            .env("TERM", "dumb")
            .env("LANG", "C.UTF-8")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("CLAUDE_CODE_OAUTH_TOKEN", &self.token)
            .env("FAB_OUT", &out)
            .args(["-f", "bash", "-c", outer, "run"])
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
            .args(bind("--ro-bind", &package))
            .args(bind("--ro-bind", &self.layout.mirror()))
            .args(bind("--bind", &clone))
            .args(bind("--bind", &home))
            .args(bind("--bind", &out))
            .args(bind("--ro-bind", &prompt_file))
            .arg("--chdir")
            .arg(&clone)
            .args([
                "--die-with-parent",
                "--unshare-pid",
                "bash",
                "-c",
                INNER,
                "inner",
            ])
            .arg(&self.timeout)
            .arg(agent)
            .arg(&self.model)
            .arg(flag)
            .arg(agent_session)
            .arg(&prompt_file)
            .arg(&out);
        let status = command.status().context("cannot start the run")?;
        if !status.success() {
            bail!("setsid failed to start the run");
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
        let ended = |exit| Ok(RunState::Ended(exit, output(&dir, &out, &self.token)));
        if let Some(exit) = exit() {
            return ended(Some(exit));
        }
        let pid = std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
        let Ok(pid) = pid.trim().parse::<u32>() else {
            // setsid -f returns before the run writes all of its process id.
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

/// The real path of a home directory that the fixed mounts of the sandbox do not hide.
fn exposed(home: &Path) -> Option<PathBuf> {
    let home = home.canonicalize().ok()?;
    let hidden = ["/home", "/root", "/run/user", "/tmp"];
    (!hidden.iter().any(|dir| home.starts_with(dir))).then_some(home)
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

/// What a run left: the final message of the agent, and the files in its output directory. A
/// file that is not valid goes into the report, so that the owner sees it.
fn output(dir: &Path, out: &Path, token: &str) -> Output {
    let mut output = Output::default();
    // The agent has the token in its environment. The text of the builder goes to the forge, so
    // the token goes out of it. A token has only characters that JSON does not escape.
    let read = |path: PathBuf| {
        std::fs::read_to_string(path).map(|text| {
            if token.is_empty() {
                text
            } else {
                text.replace(token, "[the token of the agent]")
            }
        })
    };
    if let Ok(transcript) = read(dir.join("transcript.jsonl")) {
        let result = transcript
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .rfind(|v| v["type"] == "result");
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
        output.report = "The agent gave no report.".to_string();
    }
    if let Ok(text) = read(out.join("tasks.json")) {
        match serde_json::from_str(&text) {
            Ok(tasks) => output.tasks = tasks,
            Err(e) => output
                .report
                .push_str(&format!("\n\nThe file tasks.json is not valid: {e}")),
        }
    }
    if let Ok(text) = read(out.join("decision.json")) {
        match serde_json::from_str(&text) {
            Ok(decision) => output.decision = Some(decision),
            Err(e) => output
                .report
                .push_str(&format!("\n\nThe file decision.json is not valid: {e}")),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let output = output(dir.path(), &out, "TOKEN-VALUE");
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
        let output = output(dir.path(), &out, "TOKEN-VALUE");
        assert_eq!(output.report, "The token is [the token of the agent].");
        assert_eq!(output.tasks[0].title, "[the token of the agent]");
        assert!(!output.tasks[0].body.contains("TOKEN-VALUE"));
    }

    /// The run makes its exit file, and then writes the status into it. Between the two, the file
    /// is empty, and the run is still running.
    #[test]
    fn a_run_with_an_empty_exit_file_is_running() {
        let root = tempfile::tempdir().unwrap();
        let sandbox = Sandbox {
            layout: Layout {
                home: root.path().to_path_buf(),
            },
            agent: PathBuf::new(),
            token: String::new(),
            model: String::new(),
            timeout: String::new(),
        };
        let run = Run {
            id: 1,
            task: 7,
            reason: "start".into(),
            started_at: String::new(),
            ended_at: None,
            exit: None,
        };
        let dir = sandbox.layout.run(7, 1);
        let out = sandbox.layout.out(7, 1);
        std::fs::create_dir_all(&out).unwrap();
        // A process with the output directory in its arguments, as the run has.
        let mut process = Command::new("sh")
            .args(["-c", "sleep 10; true", "run"])
            .arg(&out)
            .spawn()
            .unwrap();
        std::fs::write(dir.join("pid"), format!("{}\n", process.id())).unwrap();
        std::fs::write(dir.join("exit"), "").unwrap();
        let state = sandbox.state(&run).unwrap();
        process.kill().unwrap();
        process.wait().unwrap();
        assert!(matches!(state, RunState::Running), "{state:?}");
    }

    #[test]
    fn a_run_with_no_transcript_has_a_report_that_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let output = output(dir.path(), &dir.path().join("out"), "TOKEN-VALUE");
        assert_eq!(output.report, "The agent gave no report.");
    }
}

/// Runs a real sandbox with a fake agent. It needs bubblewrap and user namespaces, which CI runners
/// can lack, so it runs only on request: `cargo test -- --ignored`.
#[cfg(test)]
mod sandbox_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// A fake agent: it fails if it can see the home of the user, else it commits, adds a task,
    /// and gives a report in the form of the real agent.
    const AGENT: &str = r#"#!/usr/bin/env bash
cat > /dev/null
if [[ -e "HOME_OF_USER" ]]; then echo '{"type":"result","result":"the home is visible"}'; exit 1; fi
echo change > change.txt
git add change.txt
git commit -q -m change
echo '[{"title": "Next"}]' > "$FAB_OUT/tasks.json"
echo "{\"type\":\"result\",\"result\":\"Committed with $*.\"}"
"#;

    #[test]
    #[ignore]
    fn a_run_in_the_sandbox_gives_a_bundle_and_a_report() {
        let root = tempfile::tempdir().unwrap();
        let layout = Layout {
            home: root.path().join("fab"),
        };
        let seed = root.path().join("seed");
        std::fs::create_dir_all(&seed).unwrap();
        git(&seed, &["init", "-q", "-b", "main"]);
        std::fs::write(seed.join("README.md"), "seed\n").unwrap();
        git(&seed, &["add", "."]);
        git(
            &seed,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "seed",
            ],
        );
        let status = Command::new("git")
            .args(["clone", "-q", "--bare"])
            .arg(&seed)
            .arg(layout.mirror())
            .status()
            .unwrap();
        assert!(status.success());
        let agent = root.path().join("agent/bin/claude");
        std::fs::create_dir_all(agent.parent().unwrap()).unwrap();
        let user_home = std::env::var("HOME").unwrap();
        std::fs::write(&agent, AGENT.replace("HOME_OF_USER", &user_home)).unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let sandbox = Sandbox {
            layout: layout.clone(),
            agent: agent.canonicalize().unwrap(),
            token: "not a token".into(),
            model: "a-model".into(),
            timeout: "1m".into(),
        };
        let run = Run {
            id: 1,
            task: 7,
            reason: "start".into(),
            started_at: String::new(),
            ended_at: None,
            exit: None,
        };
        sandbox.start(&run, "an-id", false, "Do it.").unwrap();
        let mut state = sandbox.state(&run).unwrap();
        for _ in 0..100 {
            if !matches!(state, RunState::Running) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            state = sandbox.state(&run).unwrap();
        }
        let RunState::Ended(exit, output) = state else {
            panic!("the run did not end")
        };
        assert_eq!(
            output.report,
            "Committed with -p --output-format stream-json --verbose --permission-mode \
             bypassPermissions --strict-mcp-config --model a-model --session-id an-id."
        );
        assert_eq!(exit, Some(0));
        assert_eq!(output.tasks.len(), 1);
        assert!(layout.out(7, 1).join("change.bundle").exists());
    }
}
