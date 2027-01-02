//! The view of a run: what its builder reads of the history of the fab. The view is a directory
//! with a copy of the store, `store.db`, a copy of the file of the end of the last tick, in
//! `state/last-tick`, and a copy of the runs of all tasks, in `tasks/<task>/runs/<run>`, as in the
//! home of the fab. The runner makes it before the run starts, and the sandbox shows it read-only,
//! so the builder reads the state at the start of its run.
//!
//! No file of the view, the store included, has the token of the agent. The view has no symbolic
//! links, and no output directory of a run that has not ended, which its builder can still change.
//! The view does not copy the clones or the homes of the builders.

use crate::Store;
use crate::layout::Layout;
use crate::sandbox::REDACTED;
use anyhow::{Context, Result};
use std::path::Path;

/// Makes the view `view` of the fab in `layout`, with the store `store`, and removes `token` from
/// each file of the runs. An old view at `view` goes first.
pub fn make(layout: &Layout, store: &Path, token: &str, view: &Path) -> Result<()> {
    if view.exists() {
        std::fs::remove_dir_all(view)
            .with_context(|| format!("cannot remove the old view {}", view.display()))?;
    }
    std::fs::create_dir_all(view)?;
    Store::open_read_only(store)?.copy_to(&view.join("store.db"), token)?;
    let seen = Layout {
        home: view.to_path_buf(),
    };
    // The end of the last tick, so that `fab status` in the sandbox gives it.
    let last_tick = layout.last_tick();
    if last_tick.is_file() {
        let bytes = std::fs::read(&last_tick)
            .with_context(|| format!("cannot read {}", last_tick.display()))?;
        let target = seen.last_tick();
        std::fs::create_dir_all(
            target
                .parent()
                .context("the file of the last tick has no directory")?,
        )?;
        std::fs::write(&target, redact(&bytes, token.as_bytes()))?;
    }
    let tasks = layout.home.join("tasks");
    for task in std::fs::read_dir(&tasks).into_iter().flatten() {
        let Ok(task) = task?.file_name().to_string_lossy().parse::<i64>() else {
            continue;
        };
        for run in std::fs::read_dir(layout.runs(task)).into_iter().flatten() {
            let Ok(run) = run?.file_name().to_string_lossy().parse::<i64>() else {
                continue;
            };
            let from = layout.run(task, run);
            // The run writes its exit status after its builder ends.
            let ended = from.join("exit").is_file();
            copy(&from, &seen.run(task, run), token, &|name| {
                ended || name != "out"
            })?;
        }
    }
    Ok(())
}

/// Copies the directory `from` to `to`, with only its directories and regular files, and removes
/// `token` from each file. Of `from` itself, it copies only the entries whose names `keep` keeps.
fn copy(from: &Path, to: &Path, token: &str, keep: &dyn Fn(&str) -> bool) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if !keep(&name.to_string_lossy()) {
            continue;
        }
        // The type of the entry itself: a link is neither.
        let kind = entry.file_type()?;
        let (source, target) = (entry.path(), to.join(&name));
        if kind.is_dir() {
            copy(&source, &target, token, &|_| true)?;
        } else if kind.is_file() {
            let bytes = std::fs::read(&source)
                .with_context(|| format!("cannot read {}", source.display()))?;
            std::fs::write(&target, redact(&bytes, token.as_bytes()))?;
        }
    }
    Ok(())
}

/// Replaces each `token` in `bytes` with [`REDACTED`]. The bytes need not be UTF-8.
fn redact(bytes: &[u8], token: &[u8]) -> Vec<u8> {
    if token.is_empty() {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        if rest.starts_with(token) {
            out.extend_from_slice(REDACTED.as_bytes());
            rest = &rest[token.len()..];
        } else {
            out.push(rest[0]);
            rest = &rest[1..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "TOKEN-VALUE";

    /// A fab home with a store of one task, and two runs of task 1: run 1 ended, and run 2 runs.
    /// Each file of the runs has the token.
    fn setup() -> (tempfile::TempDir, Layout) {
        let root = tempfile::tempdir().unwrap();
        let layout = Layout {
            home: root.path().join("fab"),
        };
        let mut store = Store::open(&layout.home.join("store.db")).unwrap();
        crate::task::add(&mut store, "tester", "One", "", None, &[]).unwrap();
        for run in [1, 2] {
            std::fs::create_dir_all(layout.out(1, run)).unwrap();
            let dir = layout.run(1, run);
            std::fs::write(dir.join("transcript.jsonl"), format!("a {TOKEN} b\n")).unwrap();
            std::fs::write(layout.out(1, run).join("tasks.json"), TOKEN).unwrap();
        }
        std::fs::write(layout.run(1, 1).join("exit"), "0\n").unwrap();
        (root, layout)
    }

    #[test]
    fn a_view_has_the_store_and_the_runs_without_the_token() {
        let (root, layout) = setup();
        // Bytes that are not UTF-8 stay, and the token goes out of them too.
        let binary = [&[0xff, 0xfe][..], TOKEN.as_bytes(), &[0x00]].concat();
        std::fs::write(layout.out(1, 1).join("change.bundle"), &binary).unwrap();
        let view = root.path().join("view");
        make(&layout, &layout.home.join("store.db"), TOKEN, &view).unwrap();
        let store = Store::open_read_only(&view.join("store.db")).unwrap();
        let tasks = crate::task::list(&store, crate::task::States::All).unwrap();
        assert_eq!(tasks[0].title, "One");
        let seen = Layout { home: view };
        let read = |path: std::path::PathBuf| std::fs::read(path).unwrap();
        assert_eq!(
            read(seen.run(1, 1).join("transcript.jsonl")),
            format!("a {REDACTED} b\n").as_bytes()
        );
        assert_eq!(read(seen.out(1, 1).join("tasks.json")), REDACTED.as_bytes());
        assert_eq!(
            read(seen.out(1, 1).join("change.bundle")),
            [&[0xff, 0xfe][..], REDACTED.as_bytes(), &[0x00]].concat()
        );
        assert_eq!(
            read(seen.run(1, 2).join("transcript.jsonl")),
            format!("a {REDACTED} b\n").as_bytes()
        );
    }

    #[test]
    fn a_view_has_no_output_of_a_running_run_and_no_links() {
        let (root, layout) = setup();
        let secret = root.path().join("secret");
        std::fs::write(&secret, "a secret").unwrap();
        std::os::unix::fs::symlink(&secret, layout.out(1, 1).join("decision.json")).unwrap();
        std::os::unix::fs::symlink(&secret, layout.run(1, 1).join("link")).unwrap();
        let view = root.path().join("view");
        make(&layout, &layout.home.join("store.db"), TOKEN, &view).unwrap();
        let seen = Layout { home: view };
        assert!(seen.out(1, 1).join("tasks.json").is_file());
        assert!(!seen.out(1, 1).join("decision.json").exists());
        assert!(!seen.run(1, 1).join("link").exists());
        assert!(seen.run(1, 2).join("transcript.jsonl").is_file());
        assert!(!seen.out(1, 2).exists());
    }

    #[test]
    fn a_new_view_replaces_the_old_one_and_has_no_other_views() {
        let (_root, layout) = setup();
        let view = layout.view(1);
        std::fs::create_dir_all(&view).unwrap();
        std::fs::write(view.join("old"), "").unwrap();
        // The view of another task is not part of the runs.
        std::fs::create_dir_all(layout.view(2).join("tasks")).unwrap();
        make(&layout, &layout.home.join("store.db"), TOKEN, &view).unwrap();
        assert!(!view.join("old").exists());
        assert!(view.join("store.db").is_file());
        let tasks: Vec<_> = std::fs::read_dir(view.join("tasks"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(tasks, ["1"]);
        let task: Vec<_> = std::fs::read_dir(view.join("tasks/1"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(task, ["runs"]);
    }

    #[test]
    fn a_view_has_the_end_of_the_last_tick_without_the_token() {
        let (root, layout) = setup();
        let view = root.path().join("view");
        make(&layout, &layout.home.join("store.db"), TOKEN, &view).unwrap();
        let seen = Layout { home: view.clone() };
        assert!(!seen.last_tick().exists());
        crate::status::ticked(&layout, 60, Some(&format!("a {TOKEN} b"))).unwrap();
        make(&layout, &layout.home.join("store.db"), TOKEN, &view).unwrap();
        let text = std::fs::read_to_string(seen.last_tick()).unwrap();
        assert!(!text.contains(TOKEN), "{text}");
        assert!(text.contains(REDACTED), "{text}");
    }
}
