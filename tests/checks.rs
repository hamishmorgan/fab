//! Tests of the scripts of the checks.

use std::path::Path;
use std::process::Command;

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

/// Runs the scan of the changes that are not committed in `repo`, and gives whether it passed.
fn scan(repo: &Path) -> bool {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("checks/uncommitted-secrets.sh");
    Command::new(script)
        .current_dir(repo)
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn the_scan_of_the_changes_that_are_not_committed_finds_a_secret_in_a_new_file() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.md"), "a\n").unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "seed"]);
    assert!(scan(repo), "a clean tree passes");
    std::fs::write(repo.join("a.md"), "b\n").unwrap();
    assert!(scan(repo), "a change with no secret passes");
    // A new random token in the form of GitHub, so that no token is in this file.
    let random = |_| std::fs::read_to_string("/proc/sys/kernel/random/uuid").unwrap();
    let token: String = (0..2)
        .map(random)
        .collect::<String>()
        .replace(['-', '\n'], "");
    let leak = format!("token = \"ghp_{}\"\n", &token[..36]);
    std::fs::write(repo.join("b.toml"), leak).unwrap();
    assert!(!scan(repo), "a new file that is not committed fails");
    // The scan leaves the index as it was: the new file is still not added.
    let status = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&status.stdout).contains("?? b.toml"));
}
