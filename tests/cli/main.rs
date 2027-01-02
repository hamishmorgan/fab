//! Tests of the `fab` command, run as a separate process against a store in a temporary directory.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `fab` with the fab home `home` and the actor `tester`. It does not take the store or
/// `FAB_READ_ONLY` from the environment, which has them when a builder runs the tests.
fn fab_command(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fab"));
    command
        .env("FAB_HOME", home)
        .env("FAB_ACTOR", "tester")
        .env_remove("FAB_STORE")
        .env_remove("FAB_READ_ONLY");
    command
}

/// A temporary fab home, and the store in it.
struct Fab {
    home: tempfile::TempDir,
}

impl Fab {
    fn new() -> Fab {
        Fab {
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn store(&self) -> PathBuf {
        self.home.path().join("store.db")
    }

    /// Runs `fab` with the actor `tester`, and gives the exit status, stdout, and stderr.
    fn run(&self, args: &[&str]) -> (bool, String, String) {
        let out = fab_command(self.home.path()).args(args).output().unwrap();
        (
            out.status.success(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }

    /// Runs `fab`, expects success, and parses stdout as JSON.
    fn ok(&self, args: &[&str]) -> Value {
        let (ok, out, err) = self.run(args);
        assert!(ok, "fab {args:?} failed: {err}");
        serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("fab {args:?} gave no JSON ({e}): {out}"))
    }

    /// Runs `fab`, expects failure, and gives stderr.
    fn fails(&self, args: &[&str]) -> String {
        let (ok, out, err) = self.run(args);
        assert!(!ok, "fab {args:?} succeeded: {out}");
        err
    }

    /// Runs `fab` with the actor `owner`, expects success, and parses stdout as JSON.
    fn owner_ok(&self, args: &[&str]) -> Value {
        self.ok(&[&["--actor", "owner"], args].concat())
    }

    /// Runs `fab` with the actor `owner`, expects failure, and gives stderr.
    fn owner_fails(&self, args: &[&str]) -> String {
        self.fails(&[&["--actor", "owner"], args].concat())
    }
}

fn ids(list: &Value) -> Vec<i64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_i64().unwrap())
        .collect()
}

mod decisions;
mod events;
mod limits;
mod objectives;
mod priority;
mod projects;
mod routines;
mod status;
mod store;
mod tasks;
mod tick;
mod waits;
