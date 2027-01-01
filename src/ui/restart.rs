//! The UI runs the newest build of its binary. The loop builds the binary again after each merge,
//! and a new build can need a newer version of the store than the old build reads. So when the
//! file of the binary changes, the UI runs the new file in its own process, with the same
//! arguments and environment. It does not build the binary, and it does not watch other files.
//!
//! A supervisor such as systemd could restart the UI when the file changes, with a path unit. The
//! UI does not use one, because the UI then works the same way however the owner starts it.

use anyhow::{Context, Result, anyhow};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The file of the binary of this process.
pub struct Binary {
    path: PathBuf,
    /// The time of change of the file that this process runs, or that it last tried to run.
    modified: SystemTime,
}

impl Binary {
    /// The binary of this process.
    pub fn current() -> Result<Binary> {
        let path = std::env::current_exe().context("cannot find the binary of the UI")?;
        let modified = modified(&path)?;
        Ok(Binary { path, modified })
    }

    /// If the file at the path of the binary changed, replaces this process with that file, with
    /// the same arguments. Returns an error if that fails, and then tries again only after the file
    /// changes again. A build that has removed the old file and not yet made the new file is not a
    /// change.
    pub fn run_if_changed(&mut self) -> Result<()> {
        let Ok(modified) = modified(&self.path) else {
            return Ok(());
        };
        if modified == self.modified {
            return Ok(());
        }
        self.modified = modified;
        let mut args = std::env::args_os();
        let err = std::process::Command::new(&self.path)
            .arg0(args.next().unwrap_or_else(|| self.path.clone().into()))
            .args(args)
            .exec();
        Err(anyhow!("cannot run {}: {err}", self.path.display()))
    }
}

fn modified(path: &Path) -> Result<SystemTime> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .with_context(|| format!("cannot read the time of change of {}", path.display()))
}
