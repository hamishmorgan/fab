//! Where the fab keeps its files on the host, under `$FAB_HOME`.

use std::path::{Path, PathBuf};

/// The files of the fab on the host.
#[derive(Debug, Clone)]
pub struct Layout {
    pub home: PathBuf,
}

impl Layout {
    /// A bare clone of the repository of a project, which only code reads and writes. Builders
    /// clone from it, and the tick pushes from it. The mirror of the fab is `mirror.git`, and the
    /// mirror of each other project is `mirrors/<name>.git`. A project name has no `/`.
    pub fn mirror(&self, project: &str) -> PathBuf {
        if project == crate::project::FAB {
            self.home.join("mirror.git")
        } else {
            self.home.join("mirrors").join(format!("{project}.git"))
        }
    }

    /// The charter of the fab, which the runner copies from the mirror of the fab for the builder
    /// of a task of another project.
    pub fn charter(&self, task: i64) -> PathBuf {
        self.task(task).join("fab")
    }

    fn task(&self, task: i64) -> PathBuf {
        self.home.join("tasks").join(task.to_string())
    }

    /// The clone of the builder of a task. Code never runs git in it after the builder starts,
    /// because the builder can change its configuration and hooks.
    pub fn checkout(&self, task: i64) -> PathBuf {
        self.task(task).join("repo")
    }

    /// The home directory of the builder of a task. It keeps the agent session for a resume.
    pub fn agent_home(&self, task: i64) -> PathBuf {
        self.task(task).join("home")
    }

    /// The directory of the runs of a task.
    pub fn runs(&self, task: i64) -> PathBuf {
        self.task(task).join("runs")
    }

    /// The directory of one run: the prompt, the transcript, and the output.
    pub fn run(&self, task: i64, run: i64) -> PathBuf {
        self.runs(task).join(run.to_string())
    }

    /// The output directory of a run, which the builder writes.
    pub fn out(&self, task: i64, run: i64) -> PathBuf {
        self.run(task, run).join("out")
    }

    /// The copy of the bundle of a run of a task, which the tick makes, and which git fetches. The
    /// builder cannot write it.
    pub fn bundle(&self, task: i64) -> PathBuf {
        self.task(task).join("change.bundle")
    }

    /// The file of the end of the last tick, which the command `fab` writes after each tick: see
    /// [`crate::status`].
    pub fn last_tick(&self) -> PathBuf {
        self.home.join("state").join("last-tick")
    }

    /// The view of the fab that the builder of a task reads, which the runner makes again for each
    /// run: see [`crate::view`].
    pub fn view(&self, task: i64) -> PathBuf {
        self.task(task).join("view")
    }
}

/// The default home of the fab: `$FAB_HOME`, or `~/.local/share/fab`.
pub fn default_home() -> Option<PathBuf> {
    match std::env::var_os("FAB_HOME") {
        Some(home) => Some(PathBuf::from(home)),
        None => std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share/fab")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_project_has_its_own_mirror_and_the_fab_keeps_its_mirror() {
        let layout = Layout {
            home: PathBuf::from("/fab"),
        };
        assert_eq!(layout.mirror("fab"), Path::new("/fab/mirror.git"));
        assert_eq!(layout.mirror("site"), Path::new("/fab/mirrors/site.git"));
        assert_eq!(layout.mirror(".."), Path::new("/fab/mirrors/...git"));
    }
}
