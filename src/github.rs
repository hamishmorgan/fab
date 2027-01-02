//! The forge on GitHub, through the command `gh` and a bare mirror of the repository.

use crate::gate::{self, Mergeable, Outcome, Step};
use crate::layout::Layout;
use crate::project::Project;
use crate::sandbox::Author;
use crate::session::Run;
use crate::tick::{Forge, Forges, Update};
use crate::trust::{Level, Record};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The repository of a project on GitHub, for example `owner/name`.
pub struct GitHub {
    repo: String,
    /// The mirror of the repository.
    mirror: PathBuf,
    /// The GitHub account of the owner. Only its review approves a change to a protected path.
    owner: String,
    layout: Layout,
}

impl GitHub {
    /// Makes the mirror of the repository of a project if it does not exist, and brings it up to
    /// date with GitHub.
    pub fn new(project: &Project, owner: &str, layout: &Layout) -> Result<GitHub> {
        let repo = &project.repository;
        let mirror = layout.mirror(&project.name);
        if !mirror.exists() {
            if let Some(parent) = mirror.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let url = format!("https://github.com/{repo}");
            run(Command::new("git")
                .args(["clone", "-q", "--bare", &url])
                .arg(&mirror))?;
        }
        let github = GitHub {
            repo: repo.to_string(),
            mirror,
            owner: owner.to_string(),
            layout: layout.clone(),
        };
        github.fetch()?;
        Ok(github)
    }

    /// The author for the commits of the account that `gh` uses.
    pub fn author(&self) -> Result<Author> {
        let user: Value = serde_json::from_str(&self.gh(&["api", "user"])?)?;
        match (user["login"].as_str(), user["id"].as_u64()) {
            (Some(login), Some(id)) => Ok(noreply(login, id)),
            _ => bail!("gh api user gave no login and id"),
        }
    }

    fn gh(&self, args: &[&str]) -> Result<String> {
        run(Command::new("gh").args(args))
    }

    fn gh_input(&self, args: &[&str], input: &str) -> Result<String> {
        let mut child = Command::new("gh")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot run gh")?;
        child
            .stdin
            .take()
            .expect("stdin is piped")
            .write_all(input.as_bytes())?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            bail!(
                "gh {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// The newest commit status `Review` of the commit `head`, if any. The review workflow sets it,
    /// with the run of the workflow in `target_url`.
    fn review_status(&self, head: &str) -> Result<Option<Value>> {
        let combined: Value = serde_json::from_str(
            &self.gh(&["api", &format!("repos/{}/commits/{head}/status", self.repo)])?,
        )?;
        Ok(combined["statuses"]
            .as_array()
            .and_then(|s| s.iter().find(|s| s["context"] == "Review"))
            .cloned())
    }

    /// The default branch of the repository: the branch that `HEAD` of the mirror names.
    fn base(&self) -> Result<String> {
        Ok(git(&self.mirror, &["symbolic-ref", "--short", "HEAD"])?
            .trim()
            .to_string())
    }

    fn view(&self, number: i64, fields: &str) -> Result<Value> {
        let n = number.to_string();
        let out = self.gh(&["pr", "view", &n, "--repo", &self.repo, "--json", fields])?;
        Ok(serde_json::from_str(&out)?)
    }
}

/// The forges of the repositories of some projects: each repository on GitHub with its own mirror.
pub struct Repositories {
    /// The forge of each repository, or the error that made it.
    forges: Vec<(String, Result<GitHub, String>)>,
}

impl Repositories {
    /// The forge of the fab, and a new forge for each other project. An error of one other
    /// project stops only the tasks of that project.
    pub fn new(fab: GitHub, projects: &[Project], owner: &str, layout: &Layout) -> Repositories {
        let mut forges = vec![(fab.repo.clone(), Ok(fab))];
        forges.extend(projects.iter().map(|p| {
            let forge = GitHub::new(p, owner, layout).map_err(|e| format!("{e:#}"));
            (p.repository.clone(), forge)
        }));
        Repositories { forges }
    }
}

impl Forges for Repositories {
    fn forge(&self, repository: &str) -> Result<&dyn Forge> {
        match self.forges.iter().find(|(r, _)| r == repository) {
            Some((_, Ok(forge))) => Ok(forge),
            Some((_, Err(err))) => bail!("cannot reach {repository}: {err}"),
            None => bail!("the tick has no forge for {repository}"),
        }
    }
}

impl Forge for GitHub {
    fn pull_request(&self, number: i64) -> Result<gate::PullRequest> {
        let pr = self.view(
            number,
            "state,isDraft,mergeable,statusCheckRollup,headRefOid,baseRefName,commits",
        )?;
        let head = pr["headRefOid"].as_str().unwrap_or_default().to_string();
        let base = pr["baseRefName"]
            .as_str()
            .context("the pull request has no base branch")?;
        let check = rollup(&pr, "CheckRun", "name", "Checks");
        let checks_outcome = match check {
            None => Outcome::None,
            Some(c) if c["status"] != "COMPLETED" => Outcome::Pending,
            Some(c) if c["conclusion"] == "SUCCESS" => Outcome::Success,
            Some(_) => Outcome::Failure,
        };
        let review = rollup(&pr, "StatusContext", "context", "Review");
        let review_outcome = match review.map(|c| c["state"].as_str().unwrap_or_default()) {
            None => Outcome::None,
            Some("SUCCESS") => Outcome::Success,
            Some("FAILURE") => Outcome::Failure,
            Some("PENDING" | "EXPECTED") => Outcome::Pending,
            Some(_) => Outcome::Error,
        };
        let review_at = match review_outcome {
            Outcome::Error => self
                .review_status(&head)?
                .and_then(|s| s["updated_at"].as_str().and_then(seconds))
                .unwrap_or(0),
            _ => 0,
        };
        let behind: i64 = self
            .gh(&[
                "api",
                &compare(&self.repo, base, &head),
                "--jq",
                ".behind_by",
            ])?
            .trim()
            .parse()?;
        // The mirror has each change whole: the API of GitHub gives at most 3000 files of a pull
        // request. GitHub can make a head, for example when it updates a branch, so get it.
        let mirror = self.mirror.as_path();
        if git(mirror, &["cat-file", "-e", &format!("{head}^{{commit}}")]).is_err() {
            git(mirror, &["fetch", "-q", "--no-tags", "origin", &head])?;
        }
        let level = level(mirror, &self.base()?, &head)?;
        let reviews: Value = serde_json::from_str(&self.gh(&[
            "api",
            "--paginate",
            "--slurp",
            &format!("repos/{}/pulls/{number}/reviews", self.repo),
        ])?)?;
        let approval = approved(&reviews, &self.owner, &head);
        let committed = pr["commits"]
            .as_array()
            .and_then(|c| c.last())
            .and_then(|c| c["committedDate"].as_str())
            .and_then(seconds)
            .unwrap_or(0);
        Ok(gate::PullRequest {
            open: pr["state"] == "OPEN",
            merged: pr["state"] == "MERGED",
            draft: pr["isDraft"] == true,
            mergeable: match pr["mergeable"].as_str() {
                Some("MERGEABLE") => Mergeable::Yes,
                Some("CONFLICTING") => Mergeable::Conflicting,
                _ => Mergeable::Unknown,
            },
            behind: behind > 0,
            checks: checks_outcome,
            review: review_outcome,
            level,
            head,
            approved: approval,
            age: crate::now().saturating_sub(committed),
            review_at,
        })
    }

    fn push(&self, run: &Run, branch: &str) -> Result<Option<String>> {
        let bundle = self.layout.bundle(run.task);
        if !crate::sandbox::bundle(&self.layout.out(run.task, run.id), &bundle)? {
            return Ok(None);
        }
        let mirror = self.mirror.as_path();
        // A bundle is data: fetching it runs nothing from the clone of the builder.
        git(
            mirror,
            &[
                "fetch",
                "-q",
                "--no-tags",
                &bundle.to_string_lossy(),
                "HEAD",
            ],
        )?;
        let head = git(mirror, &["rev-parse", "FETCH_HEAD"])?
            .trim()
            .to_string();
        let reference = format!("refs/heads/{branch}");
        let old = git(mirror, &["rev-parse", "-q", "--verify", &reference])
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        // The branch can be ahead of the builder, for example after an update of the pull request.
        // A force push would then undo that work.
        if contains(mirror, &old, &head) {
            return Ok(Some(head));
        }
        // The repository is public, and CI finds a secret only after the push. The builder can
        // change the hooks of its clone, so code runs the check here.
        no_secrets(mirror, &self.base()?, &head)?;
        git(
            mirror,
            &[
                "push",
                "-q",
                &format!("--force-with-lease={reference}:{old}"),
                "origin",
                &format!("{head}:{reference}"),
            ],
        )?;
        git(mirror, &["update-ref", &reference, &head])?;
        Ok(Some(head))
    }

    fn open(&self, branch: &str, title: &str, body: &str) -> Result<i64> {
        let url = self.gh_input(
            &[
                "pr",
                "create",
                "--repo",
                &self.repo,
                "--base",
                &self.base()?,
                "--head",
                branch,
                "--title",
                title,
                "--body-file",
                "-",
            ],
            body,
        )?;
        let number = url.trim().rsplit('/').next().unwrap_or_default();
        number
            .parse()
            .with_context(|| format!("gh pr create gave no pull request: {url}"))
    }

    fn comment(&self, number: i64, body: &str) -> Result<()> {
        let n = number.to_string();
        self.gh_input(
            &[
                "pr",
                "comment",
                &n,
                "--repo",
                &self.repo,
                "--body-file",
                "-",
            ],
            body,
        )?;
        Ok(())
    }

    fn request_review(&self, number: i64) -> Result<()> {
        // GitHub refuses when the owner is the author.
        self.gh(&[
            "api",
            "-X",
            "POST",
            &format!("repos/{}/pulls/{number}/requested_reviewers", self.repo),
            "-f",
            &format!("reviewers[]={}", self.owner),
        ])?;
        Ok(())
    }

    fn update(&self, number: i64) -> Result<Update> {
        updated(self.gh(&[
            "api",
            "-X",
            "PUT",
            &format!("repos/{}/pulls/{number}/update-branch", self.repo),
        ]))
    }

    fn merge(&self, number: i64, head: &str) -> Result<()> {
        self.gh(&[
            "api",
            "-X",
            "PUT",
            &format!("repos/{}/pulls/{number}/merge", self.repo),
            "-f",
            "merge_method=squash",
            "-f",
            &format!("sha={head}"),
        ])?;
        Ok(())
    }

    fn rerun_review(&self, head: &str) -> Result<()> {
        let url = self
            .review_status(head)?
            .and_then(|s| s["target_url"].as_str().map(str::to_string))
            .unwrap_or_default();
        let id = run_id(&url);
        if id.is_empty() {
            bail!("the status Review of {head} names no run of a workflow: {url:?}");
        }
        // A rerun of a run that GitHub started for an event gets the same event, so it reviews
        // the same head.
        self.gh(&["run", "rerun", id, "--repo", &self.repo])?;
        Ok(())
    }

    /// The body of the newest comment of the review workflow on a pull request, if any.
    fn review_comment(&self, number: i64) -> Result<Option<String>> {
        // --slurp gives one array of the pages, so the newest review is the last of all pages.
        let pages: Value = serde_json::from_str(&self.gh(&[
            "api",
            "--paginate",
            "--slurp",
            &format!("repos/{}/issues/{number}/comments", self.repo),
        ])?)?;
        Ok(pages
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten()
            .rfind(|c| {
                c["user"]["login"] == "github-actions[bot]"
                    && c["body"]
                        .as_str()
                        .is_some_and(|b| b.starts_with("<!-- fab-review: "))
            })
            .and_then(|c| c["body"].as_str())
            .map(str::to_string))
    }

    fn fetch(&self) -> Result<()> {
        git(
            &self.mirror,
            &[
                "fetch",
                "-q",
                "--prune",
                "origin",
                "+refs/heads/*:refs/heads/*",
            ],
        )?;
        // A bare clone does not move its HEAD when the default branch on GitHub changes.
        let remote = git(&self.mirror, &["ls-remote", "--symref", "origin", "HEAD"])?;
        let head = remote
            .lines()
            .find_map(|l| l.strip_prefix("ref: ")?.strip_suffix("\tHEAD"))
            .context("the repository gives no default branch")?;
        git(&self.mirror, &["symbolic-ref", "HEAD", head])?;
        Ok(())
    }

    fn feedback(&self, number: i64, step: &Step) -> Result<String> {
        match step {
            Step::FixChecks => {
                let pr = self.view(number, "statusCheckRollup")?;
                let url = rollup(&pr, "CheckRun", "name", "Checks")
                    .and_then(|c| c["detailsUrl"].as_str())
                    .unwrap_or_default()
                    .to_string();
                let id = run_id(&url);
                let log = self
                    .gh(&["run", "view", id, "--repo", &self.repo, "--log-failed"])
                    .unwrap_or_else(|e| format!("The log is not available: {e}"));
                let lines: Vec<&str> = log.lines().collect();
                let tail = lines[lines.len().saturating_sub(150)..].join("\n");
                Ok(format!(
                    "## The checks failed\n\nCI checks failed on your pull request. The end of the log of the failed steps:\n\n```text\n{tail}\n```"
                ))
            }
            Step::FixReview => {
                let review = self
                    .review_comment(number)?
                    .unwrap_or("The review comment is not available.".to_string());
                Ok(fix_review(&review))
            }
            _ => Ok(format!(
                "## The change conflicts\n\nYour branch conflicts with the default branch. Run `git fetch origin`, rebase onto origin/{}, and resolve the conflicts so that the change still does what the task asks.",
                self.base()?
            )),
        }
    }
}

/// The feedback of a fix-review run, with the comment of the review.
fn fix_review(review: &str) -> String {
    format!(
        "## The review found defects\n\nAn independent review found defects in your pull request. Fix each blocking finding, and nothing else. If you do not agree with a finding, write your reason in the change, where a reader of the code sees it. For a finding that does not block and is worth doing, add a task in $FAB_OUT/tasks.json, with \"after\" the id of this task if it changes the code of this change, or name the finding in your report.\n\n{review}"
    )
}

/// The path in the API of GitHub that compares the head of a pull request with its base branch.
/// It is the same branch that update-branch merges.
fn compare(repo: &str, base: &str, head: &str) -> String {
    format!("repos/{repo}/compare/{base}...{head}")
}

/// The id of the run of a workflow, from its URL, such as
/// `https://github.com/o/r/actions/runs/123/job/456`.
fn run_id(url: &str) -> &str {
    url.split("/runs/")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or_default()
}

/// The result of an update, from the result of `gh api` for `update-branch`.
fn updated(result: Result<String>) -> Result<Update> {
    match result {
        Ok(_) => Ok(Update::Done),
        // GitHub answers HTTP 422, and `gh` writes its message to stderr.
        Err(err) if format!("{err:#}").contains("merge conflict between base and head") => {
            Ok(Update::Conflict)
        }
        Err(err) if format!("{err:#}").contains("no new commits on the base branch") => {
            Ok(Update::NotNeeded)
        }
        Err(err) => Err(err),
    }
}

/// The head, if the newest review by `owner` that approves or rejects is an approval of the
/// commit `head`. `reviews` has the pages of reviews of a pull request, as `--slurp` gives them.
fn approved(reviews: &Value, owner: &str, head: &str) -> Option<String> {
    let last = reviews
        .as_array()?
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter(|r| r["user"]["login"] == owner)
        .rfind(|r| r["state"] != "COMMENTED" && r["state"] != "PENDING")?;
    (last["state"] == "APPROVED" && last["commit_id"] == head).then(|| head.to_string())
}

/// The trust level of the change from the default branch `branch` to `head`, in a repository that
/// has both. The trust record comes from the default branch, so a change cannot weaken its own gate.
fn level(repo: &Path, branch: &str, head: &str) -> Result<Level> {
    let record = Record::parse(&git(repo, &["show", &format!("{branch}:trust")])?)?;
    // Without rename detection, a rename counts at its old path and at its new path.
    let paths = git(
        repo,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            &format!("{branch}...{head}"),
        ],
    )?;
    Ok(record.level(paths.lines()))
}

/// The exit status of gitleaks when it finds a secret. gitleaks gives 1 for an error too, so the
/// check sets another status for a secret, and tells the two apart.
const LEAK: i32 = 3;

/// Fails if the commits from the default branch `branch` to `head` have a secret, or if the check
/// cannot run. Only a secret refuses the output of the run, because only the builder can remove it.
fn no_secrets(repo: &Path, branch: &str, head: &str) -> Result<()> {
    let scan = Command::new("gitleaks")
        .args([
            "git",
            "--no-banner",
            "--redact",
            "--exit-code",
            &LEAK.to_string(),
        ])
        .args([
            "--report-format",
            "json",
            "--report-path",
            "-",
            "--log-opts",
        ])
        .arg(format!("{branch}..{head}"))
        .arg(repo)
        .output()
        .context("cannot run gitleaks")?;
    match scan.status.code() {
        Some(0) => Ok(()),
        Some(LEAK) => {
            let findings = match findings(&scan.stdout) {
                Ok(list) => format!("It gives each finding without its text:\n\n{list}\n"),
                Err(e) => format!("The tick could not read the report of gitleaks: {e:#}.\n\n"),
            };
            Err(crate::tick::refuse(format!(
                "the secret check (gitleaks) found possible secrets in the commits of the builder, so the tick does not push them. {findings}For a real secret, remove it. For a false positive, change the text so that the rule does not match it, for example with a test value that the test builds at run time. Do not add a gitleaks:allow comment. Then rewrite each commit that has a finding, so that no commit in {branch}..HEAD has one. Before you stop, run `gitleaks git --no-banner --redact --log-opts {branch}..HEAD .`, and fix what it finds"
            )))
        }
        _ => bail!(
            "the secret check failed with {}, so the tick does not push the commits of the builder: {}",
            scan.status,
            String::from_utf8_lossy(&scan.stderr).trim()
        ),
    }
}

/// The findings in a JSON report of gitleaks, as a markdown list. Only the rule, the file, the
/// line, and the commit of each, so that no text of a secret leaves the report.
fn findings(report: &[u8]) -> Result<String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Finding {
        #[serde(rename = "RuleID")]
        rule_id: String,
        file: String,
        start_line: u64,
        commit: String,
    }
    let findings: Vec<Finding> = serde_json::from_slice(report)?;
    Ok(findings
        .iter()
        .map(|f| {
            format!(
                "- rule {} at {}:{}, in commit {}\n",
                f.rule_id, f.file, f.start_line, f.commit
            )
        })
        .collect())
}

/// The branch head `old` has the commit `head`: it is the same commit, or a later one.
fn contains(repo: &Path, old: &str, head: &str) -> bool {
    !old.is_empty() && git(repo, &["merge-base", "--is-ancestor", head, old]).is_ok()
}

/// Runs git in `dir`, a repository that code owns.
fn git(dir: &Path, args: &[&str]) -> Result<String> {
    run(Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args))
}

fn run(command: &mut Command) -> Result<String> {
    let out = command
        .output()
        .with_context(|| format!("cannot run {command:?}"))?;
    if !out.status.success() {
        bail!(
            "{command:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8(out.stdout)?)
}

/// The newest entry of a type in the `statusCheckRollup` of a pull request, whose field `key` is
/// `name`: a run of a workflow, or a commit status.
fn rollup<'a>(pr: &'a Value, typename: &str, key: &str, name: &str) -> Option<&'a Value> {
    pr["statusCheckRollup"]
        .as_array()?
        .iter()
        .rfind(|c| c["__typename"] == typename && c[key] == name)
}

/// The author for the commits of an account. GitHub links an address `<id>+<login>@users.noreply.github.com`
/// to the account with that id only, so the commits name no other account.
fn noreply(login: &str, id: u64) -> Author {
    Author {
        name: login.to_string(),
        email: format!("{id}+{login}@users.noreply.github.com"),
    }
}

/// The seconds since 1970 of a UTC time such as `2026-12-30T16:42:02Z`. The crates `time` and
/// `chrono` could parse it. The fab does not use them: GitHub gives times only in this form, and
/// the gate needs only an age in seconds.
fn seconds(time: &str) -> Option<u64> {
    let (date, clock) = time.strip_suffix('Z')?.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut c = clock.split(':').map(|p| p.parse::<f64>());
    let (h, min, s) = (c.next()?.ok()?, c.next()?.ok()?, c.next()?.ok()?);
    // Days from 1970-01-01 to the date, in the proleptic Gregorian calendar.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + (h as i64) * 3600 + (min as i64) * 60 + s as i64;
    u64::try_from(secs).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_author_of_an_account_is_its_noreply_address_with_its_id() {
        let author = noreply("hamishmorgan-fab", 42);
        assert_eq!(author.name, "hamishmorgan-fab");
        assert_eq!(author.email, "42+hamishmorgan-fab@users.noreply.github.com");
    }

    #[test]
    fn a_fix_review_run_fixes_only_the_blocking_findings() {
        let prompt = fix_review("The findings.");
        assert!(prompt.contains("Fix each blocking finding, and nothing else."));
        assert!(prompt.contains("$FAB_OUT/tasks.json"));
        assert!(prompt.contains("\"after\""));
        assert!(!prompt.contains("You can leave"));
        assert!(prompt.ends_with("The findings."));
    }

    #[test]
    fn the_url_of_a_run_or_of_its_job_gives_the_id_of_the_run() {
        let runs = "https://github.com/o/r/actions/runs/123";
        assert_eq!(run_id(runs), "123");
        assert_eq!(run_id(&format!("{runs}/job/456")), "123");
        assert_eq!(run_id("https://example.com/"), "");
    }

    #[test]
    fn the_compare_of_a_pull_request_is_with_its_base_branch() {
        assert_eq!(
            compare("o/r", "release", "abc"),
            "repos/o/r/compare/release...abc"
        );
    }

    #[test]
    fn an_update_knows_a_conflict_and_a_base_without_new_commits() {
        let error = |stderr: &str| anyhow::anyhow!("\"gh\" \"api\" failed: {stderr}");
        let conflict = error("gh: merge conflict between base and head (HTTP 422)\n");
        assert_eq!(updated(Err(conflict)).unwrap(), Update::Conflict);
        let behind = error("gh: There are no new commits on the base branch. (HTTP 422)\n");
        assert_eq!(updated(Err(behind)).unwrap(), Update::NotNeeded);
        let other = error("gh: Not Found (HTTP 404)\n");
        assert!(updated(Err(other)).is_err());
        assert_eq!(updated(Ok(String::new())).unwrap(), Update::Done);
    }

    fn commit(repo: &Path, files: &[(&str, &str)], message: &str) -> String {
        for (path, text) in files {
            std::fs::write(repo.join(path), text).unwrap();
        }
        git(repo, &["add", "-A"]).unwrap();
        git(
            repo,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                message,
            ],
        )
        .unwrap();
        git(repo, &["rev-parse", "HEAD"])
            .unwrap()
            .trim()
            .to_string()
    }

    #[test]
    fn only_the_newest_verdict_of_the_owner_on_the_head_approves() {
        let review = |login: &str, state: &str, commit: &str| serde_json::json!({"user": {"login": login}, "state": state, "commit_id": commit});
        let pages = |reviews: Vec<Value>| serde_json::json!([reviews]);
        let approve = review("owner", "APPROVED", "h1");
        assert_eq!(
            approved(&pages(vec![approve.clone()]), "owner", "h1"),
            Some("h1".into())
        );
        assert_eq!(
            approved(&pages(vec![approve.clone()]), "owner", "h2"),
            None,
            "another head"
        );
        let other = review("overseer", "APPROVED", "h1");
        assert_eq!(
            approved(&pages(vec![other]), "owner", "h1"),
            None,
            "another account"
        );
        let comment = review("owner", "COMMENTED", "h1");
        let later = pages(vec![approve.clone(), comment]);
        assert_eq!(
            approved(&later, "owner", "h1"),
            Some("h1".into()),
            "a comment is no verdict"
        );
        let rejected = pages(vec![approve, review("owner", "CHANGES_REQUESTED", "h1")]);
        assert_eq!(approved(&rejected, "owner", "h1"), None);
        let two_pages = serde_json::json!([
            [review("owner", "CHANGES_REQUESTED", "h1")],
            [review("owner", "APPROVED", "h1")]
        ]);
        assert_eq!(
            approved(&two_pages, "owner", "h1"),
            Some("h1".into()),
            "the last page is the newest"
        );
    }

    #[test]
    fn a_branch_that_is_ahead_contains_the_head_of_the_builder() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q", "-b", "main"]).unwrap();
        let base = commit(repo, &[("a.md", "a\n")], "base");
        let builder = commit(repo, &[("a.md", "b\n")], "builder");
        let update = commit(repo, &[("c.md", "c\n")], "update");
        assert!(
            contains(repo, &update, &builder),
            "an update keeps the commit of the builder"
        );
        assert!(contains(repo, &builder, &builder));
        assert!(
            !contains(repo, &builder, &update),
            "a new commit is not in the branch"
        );
        assert!(!contains(repo, "", &base), "a new branch contains nothing");
    }

    #[test]
    fn the_secret_check_finds_a_token_in_the_commits_of_a_branch() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q", "-b", "trunk"]).unwrap();
        commit(repo, &[("a.md", "a\n")], "seed");
        git(repo, &["checkout", "-q", "-b", "change"]).unwrap();
        let clean = commit(repo, &[("a.md", "b\n")], "clean");
        no_secrets(repo, "trunk", &clean).unwrap();
        // A new random token in the form of GitHub, so that no token is in this file.
        let random = |_| std::fs::read_to_string("/proc/sys/kernel/random/uuid").unwrap();
        let token: String = (0..2)
            .map(random)
            .collect::<String>()
            .replace(['-', '\n'], "");
        let leak = commit(
            repo,
            &[("b.toml", &format!("token = \"ghp_{}\"\n", &token[..36]))],
            "leak",
        );
        let err = no_secrets(repo, "trunk", &leak).unwrap_err();
        let refusal = &err
            .downcast_ref::<crate::tick::Refusal>()
            .expect("a secret refuses the run")
            .0;
        // The builder gets the place of each finding, and never the text of the secret.
        let place = format!("rule github-pat at b.toml:1, in commit {leak}");
        assert!(refusal.contains(&place), "{refusal}");
        assert!(!refusal.contains(&token[..36]), "no secret text: {refusal}");
        // A config that gitleaks cannot read is an error of the check.
        std::fs::write(repo.join(".gitleaks.toml"), "not [valid toml").unwrap();
        let err = no_secrets(repo, "trunk", &leak).unwrap_err();
        assert!(
            err.downcast_ref::<crate::tick::Refusal>().is_none(),
            "an error of the check is not a secret: {err}"
        );
    }

    #[test]
    fn the_level_of_a_change_counts_renames_at_both_paths_and_uses_the_record_of_the_branch() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q", "-b", "trunk"]).unwrap();
        commit(
            repo,
            &[
                ("trust", "trust protected\ngate.rs protected\n"),
                ("gate.rs", "gate\n"),
                ("a.md", "a\n"),
            ],
            "seed",
        );
        git(repo, &["checkout", "-q", "-b", "change"]).unwrap();
        let doc = commit(repo, &[("a.md", "b\n")], "doc");
        assert_eq!(level(repo, "trunk", &doc).unwrap(), Level::Standard);
        git(repo, &["mv", "gate.rs", "weak.rs"]).unwrap();
        let renamed = commit(repo, &[], "rename");
        assert_eq!(level(repo, "trunk", &renamed).unwrap(), Level::Protected);
        git(repo, &["checkout", "-q", &doc]).unwrap();
        let weakened = commit(repo, &[("trust", "")], "weaken");
        assert_eq!(
            level(repo, "trunk", &weakened).unwrap(),
            Level::Protected,
            "trust is in its own record"
        );
        git(repo, &["checkout", "-q", "trunk"]).unwrap();
        let ahead = commit(repo, &[("gate.rs", "new gate\n")], "trunk moves");
        assert_ne!(ahead, doc);
        assert_eq!(
            level(repo, "trunk", &doc).unwrap(),
            Level::Standard,
            "only the changes of the branch count"
        );
    }

    #[test]
    fn the_mirror_follows_the_default_branch_of_its_origin() {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin");
        std::fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "trunk"]).unwrap();
        commit(&origin, &[("a.md", "a\n")], "seed");
        let layout = Layout {
            home: dir.path().join("fab"),
        };
        let mirror = layout.mirror("fab");
        run(Command::new("git")
            .args(["clone", "-q", "--bare"])
            .arg(&origin)
            .arg(&mirror))
        .unwrap();
        let forge = GitHub {
            repo: "o/r".into(),
            mirror,
            owner: "o".into(),
            layout,
        };
        forge.fetch().unwrap();
        assert_eq!(forge.base().unwrap(), "trunk");
        git(&origin, &["checkout", "-q", "-b", "release"]).unwrap();
        forge.fetch().unwrap();
        assert_eq!(forge.base().unwrap(), "release", "the default branch moved");
    }

    #[test]
    fn a_bundle_that_is_not_a_regular_file_is_an_error_of_the_push() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout {
            home: dir.path().to_path_buf(),
        };
        let forge = GitHub {
            repo: "o/r".into(),
            mirror: layout.mirror("fab"),
            owner: "o".into(),
            layout: layout.clone(),
        };
        let run = Run {
            id: 1,
            task: 7,
            reason: "start".into(),
            started_at: String::new(),
            ended_at: None,
            exit: None,
        };
        git(dir.path(), &["init", "-q", "--bare", "mirror.git"]).unwrap();
        let out = layout.out(7, 1);
        std::fs::create_dir_all(&out).unwrap();
        assert_eq!(forge.push(&run, "task/7").unwrap(), None, "no bundle");
        let bundle = out.join("change.bundle");
        // A read of a FIFO with no writer blocks, so the push must not give it to git.
        let status = Command::new("mkfifo").arg(&bundle).status().unwrap();
        assert!(status.success());
        assert!(forge.push(&run, "task/7").is_err(), "a FIFO");
        std::fs::remove_file(&bundle).unwrap();
        // A link to a valid bundle of the host: git fetches it, so the push must not.
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        commit(&repo, &[("a.md", "a\n")], "host");
        let host = dir.path().join("host.bundle");
        git(
            &repo,
            &["bundle", "create", "-q", &host.to_string_lossy(), "HEAD"],
        )
        .unwrap();
        std::os::unix::fs::symlink(&host, &bundle).unwrap();
        assert!(forge.push(&run, "task/7").is_err(), "a link");
        assert!(
            !layout.mirror("fab").join("FETCH_HEAD").exists(),
            "the mirror fetched nothing"
        );
        // A regular file: git fetches the copy that the push made. The mirror has no remote, so
        // the push fails after the fetch.
        std::fs::remove_file(&bundle).unwrap();
        std::fs::copy(&host, &bundle).unwrap();
        assert!(forge.push(&run, "task/7").is_err(), "no remote");
        assert!(
            layout.mirror("fab").join("FETCH_HEAD").exists(),
            "the fetch"
        );
        assert_eq!(
            std::fs::read(layout.bundle(7)).unwrap(),
            std::fs::read(&host).unwrap()
        );
    }

    #[test]
    fn a_utc_time_gives_its_seconds_since_1970() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(seconds("2026-12-30T16:42:02Z"), Some(1_798_648_922));
        assert_eq!(seconds("2026-12-30T16:42:02.5Z"), Some(1_798_648_922));
        assert_eq!(seconds("not a time"), None);
    }
}
