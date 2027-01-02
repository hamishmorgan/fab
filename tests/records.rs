//! Tests of the commands of `fab` that read the records that the UI shows: the runs, the session
//! of a task, and one decision. Each works in a read-only fab too.

use fab::layout::Layout;
use fab::session::{self, Field};
use fab::{Store, decision, task};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

const TOKEN: &str = "TOKEN-VALUE";

/// Runs `fab` in the fab home `home`, with the token of the agent, and gives the exit status,
/// stdout, and stderr.
fn fab(home: &Path, read_only: bool, args: &[&str]) -> (bool, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fab"));
    command
        .args(args)
        .env("FAB_HOME", home)
        .env("FAB_OAUTH_TOKEN", TOKEN)
        .env_remove("FAB_ACTOR")
        .env_remove("FAB_STORE")
        .env_remove("FAB_READ_ONLY");
    if read_only {
        command.env("FAB_READ_ONLY", "1");
    }
    let out = command.output().unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

/// Runs `fab`, read-only and not, expects the same JSON from both, and gives it.
fn ok(home: &Path, args: &[&str]) -> Value {
    let parse = |read_only| {
        let (ok, out, err) = fab(home, read_only, args);
        assert!(ok, "fab {args:?} failed: {err}");
        serde_json::from_str::<Value>(&out).unwrap_or_else(|e| panic!("no JSON ({e}): {out}"))
    };
    let value = parse(false);
    assert_eq!(parse(true), value, "fab {args:?}");
    value
}

/// A store with task 1, which has a session and an ended run 1, and task 2, which has a run 2
/// that runs. Run 1 has a prompt and a transcript with the token.
fn fixture() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let mut store = Store::open(&home.path().join("store.db")).unwrap();
    let one = task::add(&mut store, "owner", "One", "", None, &[]).unwrap();
    let two = task::add(&mut store, "owner", "Two", "", None, &[]).unwrap();
    session::create(&mut store, "fab", one.id, "session-1").unwrap();
    session::set(&mut store, "fab", one.id, Field::Pr, "7").unwrap();
    session::set(&mut store, "fab", one.id, Field::FedHead, "abc").unwrap();
    let run = session::start_run(&mut store, "fab", one.id, "start").unwrap();
    let usage = json!({"cost_usd": 1.5, "turns": 3, "duration_ms": 4000});
    session::end_run(&mut store, "fab", &run, Some(0), &usage, &[], "Did it.").unwrap();
    session::start_run(&mut store, "fab", two.id, "start").unwrap();
    let dir = Layout {
        home: home.path().to_path_buf(),
    }
    .run(one.id, run.id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("prompt.md"), format!("Prompt {TOKEN}.")).unwrap();
    std::fs::write(
        dir.join("transcript.jsonl"),
        format!("{{\"t\":\"{TOKEN}\"}}\n"),
    )
    .unwrap();
    home
}

fn ids(list: &Value) -> Vec<i64> {
    let list = list.as_array().unwrap();
    list.iter().map(|v| v["id"].as_i64().unwrap()).collect()
}

#[test]
fn run_list_gives_the_runs_oldest_first_or_only_the_runs_of_a_task() {
    let home = fixture();
    let all = ok(home.path(), &["run", "list"]);
    assert_eq!(ids(&all), vec![1, 2]);
    assert_eq!(all[0]["task"], 1);
    assert_eq!(all[0]["reason"], "start");
    assert_eq!(all[0]["exit"], 0);
    assert!(all[0]["ended_at"].is_string());
    assert!(all[1]["ended_at"].is_null());
    assert_eq!(
        ids(&ok(home.path(), &["run", "list", "--task", "2"])),
        vec![2]
    );
}

#[test]
fn run_show_gives_the_reason_times_exit_usage_and_report() {
    let home = fixture();
    let run = ok(home.path(), &["run", "show", "1"]);
    assert_eq!(run["id"], 1);
    assert_eq!(run["task"], 1);
    assert_eq!(run["reason"], "start");
    assert!(run["started_at"].is_string());
    assert!(run["ended_at"].is_string());
    assert_eq!(run["exit"], 0);
    assert_eq!(run["usage"]["turns"], 3);
    assert_eq!(run["report"], "Did it.");
    assert!(run.get("prompt").is_none(), "{run}");
    assert!(run.get("transcript").is_none(), "{run}");
    let running = ok(home.path(), &["run", "show", "2"]);
    assert!(running["ended_at"].is_null());
    assert!(running["usage"].is_null());
    assert!(running["report"].is_null());
}

#[test]
fn run_show_gives_the_prompt_and_the_transcript_without_the_token() {
    let home = fixture();
    let run = ok(
        home.path(),
        &["run", "show", "1", "--prompt", "--transcript"],
    );
    assert_eq!(run["prompt"], "Prompt [the token of the agent].");
    assert_eq!(run["transcript"], "{\"t\":\"[the token of the agent]\"}\n");
    // A run with no files has none.
    let running = ok(
        home.path(),
        &["run", "show", "2", "--prompt", "--transcript"],
    );
    assert!(running["prompt"].is_null(), "{running}");
    assert!(running["transcript"].is_null(), "{running}");
}

#[test]
fn run_show_of_a_run_that_does_not_exist_fails() {
    let home = fixture();
    let (ok, _, err) = fab(home.path(), false, &["run", "show", "9"]);
    assert!(!ok);
    assert!(err.contains("run 9 does not exist"), "{err}");
}

#[test]
fn task_show_gives_the_session_and_the_runs() {
    let home = fixture();
    let one = ok(home.path(), &["task", "show", "1"]);
    assert_eq!(one["session"]["agent_session"], "session-1");
    assert_eq!(one["session"]["pr"], 7);
    assert_eq!(one["session"]["fed_head"], "abc");
    assert!(one["session"]["asked_head"].is_null());
    assert_eq!(ids(&one["runs"]), vec![1]);
    assert_eq!(one["runs"][0]["reason"], "start");
    let two = ok(home.path(), &["task", "show", "2"]);
    assert!(two["session"].is_null(), "{two}");
    assert_eq!(ids(&two["runs"]), vec![2]);
}

#[test]
fn decision_show_gives_the_decision_who_asked_and_answered_it_and_its_run() {
    let home = fixture();
    let mut store = Store::open(&home.path().join("store.db")).unwrap();
    let question = decision::Question {
        question: "Why?".into(),
        options: vec!["A".into(), "B".into()],
        recommendation: Some("A".into()),
    };
    let d = decision::ask(&mut store, "builder/task-1", 1, &question).unwrap();
    let open = ok(home.path(), &["decision", "show", &d.id.to_string()]);
    assert_eq!(open["id"], d.id);
    assert_eq!(open["task"], 1);
    assert_eq!(open["question"], "Why?");
    assert_eq!(open["options"], json!(["A", "B"]));
    assert_eq!(open["asked_by"], "builder/task-1");
    assert!(open["answered_by"].is_null());
    assert_eq!(open["run"], 1);
    decision::answer(&mut store, "owner", d.id, "A.").unwrap();
    let answered = ok(home.path(), &["decision", "show", &d.id.to_string()]);
    assert_eq!(answered["answer"], "A.");
    assert_eq!(answered["answered_by"], "owner");
    let (ok, _, err) = fab(home.path(), false, &["decision", "show", "9"]);
    assert!(!ok);
    assert!(err.contains("decision 9 does not exist"), "{err}");
}

#[test]
fn a_read_only_fab_needs_no_token_for_the_files_of_a_run_and_another_fab_does() {
    // The view of a builder has no token, and no token to remove.
    let home = fixture();
    let without_token = |read_only: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fab"));
        command
            .args(["run", "show", "1", "--prompt"])
            .env("FAB_HOME", home.path())
            .env("HOME", home.path())
            .env_remove("FAB_OAUTH_TOKEN")
            .env_remove("FAB_STORE")
            .env_remove("FAB_READ_ONLY");
        if read_only {
            command.env("FAB_READ_ONLY", "1");
        }
        command.output().unwrap()
    };
    let read_only = without_token(true);
    assert!(read_only.status.success(), "{read_only:?}");
    let other = without_token(false);
    assert!(!other.status.success(), "{other:?}");
    assert!(
        String::from_utf8_lossy(&other.stderr).contains("FAB_OAUTH_TOKEN"),
        "{other:?}"
    );
}
