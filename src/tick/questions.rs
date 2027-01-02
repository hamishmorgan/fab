//! The questions that the tick asks the owner. The tick asks only when the owner must choose. Each
//! question says in plain words what happened and the evidence, each option says what it does and
//! gives its exact command, and the question says which option the tick recommends, and why.
//!
//! This module only writes text. The tick decides when to ask.

use crate::decision::{Question, answer_command};
use crate::gate;

/// Builds a question from what happened, the options, the position of the recommended option, the
/// reason for it, and `ask`: the one specific question for the owner, which comes after the facts.
fn build(what: String, options: Vec<String>, recommend: usize, why: &str, ask: String) -> Question {
    let recommended = options[recommend].clone();
    let label = recommended.split(':').next().unwrap_or_default();
    Question {
        question: format!("{what}\n\n{ask}\n\nRecommended: \"{label}\", because {why}"),
        options,
        recommendation: Some(recommended),
    }
}

/// A text as one argument of a shell command.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// An indented block, which a line of the text cannot end.
fn block(text: &str) -> String {
    let text = text.trim_end();
    if text.is_empty() {
        return "    (empty)".to_string();
    }
    text.lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The web address of a pull request.
fn link(repository: &str, pr: i64) -> String {
    format!("https://github.com/{repository}/pull/{pr}")
}

/// The option that drops a task, with its reason.
pub(super) fn drop_task(task: i64, reason: &str) -> String {
    format!(
        "Drop the task: run `fab task drop {task} --reason {}`. The drop closes this question, and no builder runs for the task again.",
        quote(reason)
    )
}

/// The option that guides the builder of decision `d`.
fn guide(d: i64) -> String {
    format!(
        "Guide the builder: run `{}` with what it must do. The builder resumes with your answer.",
        answer_command(d)
    )
}

/// The option that fixes a cause outside the work of the task.
fn fix(d: i64) -> String {
    format!(
        "Fix the cause, and then run `{}` with what you fixed. The builder resumes with your answer, and the tick tries the step again.",
        answer_command(d)
    )
}

/// Where the owner finds the history of a task and the log of the tick.
fn history(task: i64) -> String {
    format!(
        "The history of the task is in `fab events --subject task/{task}`, and the log of the tick is in `journalctl --user -u fab`."
    )
}

/// The same error stopped the tick twice in a row. `ended` is the run that the tick ended without
/// its output, if any.
pub(super) fn failed(d: i64, task: i64, error: &str, ended: Option<i64>) -> Question {
    let run = match ended {
        Some(run) => format!(
            " The tick ended run {run}, and took nothing of its output. Its commits stay in the clone of the task, and the next run brings them again."
        ),
        None => String::new(),
    };
    build(
        format!(
            "The tick tried twice to take the next step for task {task}, and failed both times with the same error:\n\n{}\n\nThe cause does not go away by itself.{run} {}",
            block(error),
            history(task)
        ),
        vec![
            fix(d),
            drop_task(task, &format!("The tick fails with: {error}")),
        ],
        0,
        "an error of the tick is not a fault of the work of the task, so the task can go on when the cause is gone.",
        format!("Do you fix the cause, or drop task {task}?"),
    )
}

/// A task has no pull request, no open run, and no question, so the tick has no next step for it.
/// `runs` is the number of its runs, `session` says whether its agent session exists, and `last`
/// is the newest run and its report.
pub(super) fn no_step(
    d: i64,
    task: i64,
    runs: usize,
    session: bool,
    last: Option<(i64, &str)>,
) -> Question {
    let what = if session {
        let noun = if runs == 1 { "run" } else { "runs" };
        format!(
            "Its agent session exists, and it has {runs} {noun}, but none of them left a pull request."
        )
    } else {
        format!("The tick started its builder {runs} times, and the builder never started.")
    };
    let last = match last {
        Some((run, report)) => format!(" The report of its last run, {run}:\n\n{}", block(report)),
        None => " It has no runs.".to_string(),
    };
    build(
        format!(
            "Task {task} has no pull request, no open run, and no open question, so the tick has no next step for it. {what}{last}\n\n{}",
            history(task)
        ),
        vec![fix(d), drop_task(task, "Its builder cannot go on.")],
        0,
        "the builder can go on when the cause is gone.",
        format!("Do you fix the cause, or drop task {task}?"),
    )
}

/// The pull request of a task closed without a merge.
pub(super) fn closed(d: i64, task: i64, repository: &str, pr: i64) -> Question {
    build(
        format!(
            "Pull request #{pr} of task {task} closed without a merge: {}. The fab does not close pull requests, so a person or GitHub closed it.",
            link(repository, pr)
        ),
        vec![
            drop_task(task, &format!("Pull request #{pr} closed without a merge.")),
            format!(
                "Keep the task: run `{}` with what the builder must do. The builder resumes with your answer, and its next commits open a new pull request.",
                answer_command(d)
            ),
        ],
        0,
        "a pull request usually closes because nobody needs the change.",
        format!("Do you drop task {task}, or keep it with new guidance?"),
    )
}

/// What the builder got for a step that it fixes.
fn feedback(step: &gate::Step) -> &'static str {
    match step {
        gate::Step::FixChecks => "the log of the failed checks",
        gate::Step::FixReview => "the blocking findings of the review",
        _ => "the conflict with the default branch",
    }
}

/// The builder got feedback on `head`, and its run gave no new commit, also at the next tick.
pub(super) fn same_head(
    d: i64,
    task: i64,
    repository: &str,
    pr: i64,
    step: &gate::Step,
    head: &str,
    last: Option<(i64, &str)>,
) -> Question {
    let report = match last {
        Some((run, report)) => format!("The report of run {run}:\n\n{}", block(report)),
        None => String::new(),
    };
    build(
        format!(
            "The builder of task {task} got {} for commit {head} of pull request #{pr}, and its run ended with no new commit: {}. The tick looked again at the next tick, and the newest commit is still {head}. {report}",
            feedback(step),
            link(repository, pr)
        ),
        vec![
            guide(d),
            drop_task(task, "Its builder cannot fix its pull request."),
        ],
        0,
        "the report says why the builder stopped, and an answer lets it go on.",
        format!("Do you guide the builder, or drop task {task}?"),
    )
}

/// The pull request of a task waits for the owner for the reason `why`, which is a reason of
/// [`gate::Step::Owner`] or [`super::NOTHING_TO_MERGE`].
pub(super) fn owner(
    d: i64,
    task: i64,
    repository: &str,
    pr: i64,
    head: &str,
    why: &str,
) -> Question {
    let at = format!(
        "pull request #{pr} of task {task}, at commit {head}: {}",
        link(repository, pr)
    );
    let checks = format!("`gh pr checks {pr} --repo {repository}`");
    let rerun = |what: &str| {
        format!(
            "Run {what} again: find the failed or stuck run with {checks}, run `gh run rerun <run id> --repo {repository}`, and then run `{}` with what you did. The builder resumes with your answer.",
            answer_command(d)
        )
    };
    let reason = "The pull request does not need this task.";
    match why {
        "the pull request is a draft" => build(
            format!(
                "The tick cannot merge {at}. The pull request is a draft, and the fab opens no drafts, so a person made it a draft."
            ),
            vec![
                format!(
                    "Mark it ready: run `gh pr ready {pr} --repo {repository}`, and then run `{}` with what you did. The builder resumes with your answer, and the tick merges when the checks and the review pass.",
                    answer_command(d)
                ),
                drop_task(task, reason),
            ],
            0,
            "the fab makes no drafts, so the draft is likely a mistake.",
            format!("Do you mark the pull request ready, or drop task {task}?"),
        ),
        "the checks did not finish" | "the review did not finish" => {
            let what = if why.contains("checks") {
                "the checks"
            } else {
                "the review"
            };
            build(
                format!(
                    "{} of {at} gave no result for an hour after the commit. See them with {checks}.",
                    capital(what)
                ),
                vec![rerun(what), drop_task(task, reason)],
                0,
                "a run of the workflow that gives no result is usually stuck on GitHub, and a new run ends it.",
                format!("Do you run {what} again, or drop task {task}?"),
            )
        }
        "the review ended with an error" => build(
            format!(
                "The review of {at} ended with an error. The tick ran the review again after 30 minutes, and it ended with an error again, or gave no result for an hour. See it with {checks}."
            ),
            vec![rerun("the review"), drop_task(task, reason)],
            0,
            "an error of the review says nothing about the change.",
            format!("Do you run the review again, or drop task {task}?"),
        ),
        super::NOTHING_TO_MERGE => build(
            format!(
                "GitHub says that {at} is behind the default branch, but its update-branch finds nothing to merge. This lasted for an hour for the same commit."
            ),
            vec![
                format!(
                    "Let the builder rebase: run `{}` with \"Rebase onto the default branch, and push a new commit.\". The builder resumes with your answer, and its new commit gets new checks.",
                    answer_command(d)
                ),
                drop_task(task, reason),
            ],
            0,
            "a new commit on top of the default branch ends the disagreement of GitHub.",
            format!("Do you let the builder rebase, or drop task {task}?"),
        ),
        _ => build(
            format!("The tick cannot merge {at}. The reason: {why}."),
            vec![guide(d), drop_task(task, reason)],
            0,
            "an answer lets the builder go on.",
            format!("Do you guide the builder, or drop task {task}?"),
        ),
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

/// A notice: a protected change waits for the approval of the owner, and GitHub refused to ask.
pub(super) fn approval(task: i64, repository: &str, pr: i64, head: &str) -> Question {
    build(
        format!(
            "Pull request #{pr} of task {task} changes protected paths, so it merges only after the account FAB_OWNER approves commit {head} in a review on GitHub: {}. GitHub refused to ask you for the review, because the fab uses your account, and GitHub does not let an account review its own pull request. An answer here only closes this notice, and does not approve.",
            link(repository, pr)
        ),
        vec![
            format!(
                "Give the fab a GitHub account of its own: the fab then opens its pull requests with that account, and you approve this one on GitHub as FAB_OWNER, with `gh pr review {pr} --repo {repository} --approve`."
            ),
            drop_task(task, "The owner does not approve its protected change."),
        ],
        0,
        "only a review on GitHub by FAB_OWNER approves a protected change.",
        format!("Do you give the fab a GitHub account of its own, or drop task {task}?"),
    )
}

/// The assessment of an objective is unmet and gives no tasks.
pub(super) fn unmet(d: i64, task: i64, objective: i64, reasons: &str) -> Question {
    build(
        format!(
            "The assessment of objective {objective}, in task {task}, says that the objective does not hold, and it adds no tasks that make it hold. Its reasons:\n\n{}",
            block(reasons)
        ),
        vec![
            format!(
                "Guide the assessor: run `{}` with the work that you want. The assessor resumes with your answer, and can add tasks.",
                answer_command(d)
            ),
            format!(
                "Retire the objective: run `fab objective retire {objective}`. The retire also drops task {task}."
            ),
        ],
        0,
        "the assessor knows what it found, and an answer lets it add the tasks.",
        format!("Do you guide the assessor, or retire objective {objective}?"),
    )
}

/// The builder made no commits, and added tasks in place of its work.
pub(super) fn split(d: i64, task: i64, added: &[i64], report: &str) -> Question {
    let list = match added {
        [one] => format!("task {one}"),
        [rest @ .., last] => format!(
            "tasks {} and {last}",
            rest.iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        [] => "no tasks".to_string(),
    };
    let does = if added.len() == 1 { "does" } else { "do" };
    build(
        format!(
            "The builder of task {task} made no commits, and added {list} in place of its own work. Only you drop a task. Its report:\n\n{}",
            block(report)
        ),
        vec![
            drop_task(task, &format!("{} {does} its work.", capital(&list))),
            format!(
                "Keep the task: run `{}` with the work that remains for it. The builder resumes with your answer.",
                answer_command(d)
            ),
        ],
        0,
        "the builder says that the new tasks do the work of the task.",
        format!(
            "Do the new tasks replace task {task}, so that you drop it, or does it keep work of its own?"
        ),
    )
}

/// Two runs in a row ended with no exit status.
/// `files` is the directory of the files of the last run.
pub(super) fn lost(
    d: i64,
    task: i64,
    before: i64,
    run: i64,
    files: &std::path::Path,
    report: &str,
) -> Question {
    build(
        format!(
            "Runs {before} and {run} of task {task} both ended with no exit status: something outside the fab stopped them, for example a restart of the host, a stop of the scopes of the runs, or the memory limit. The tick resumed the builder once after the first, and stops here so that a cause that repeats does not loop. The files of the run are in `{}`. {} The report of run {run}:\n\n{}",
            files.display(),
            history(task),
            block(report)
        ),
        vec![fix(d), drop_task(task, "Its runs are lost each time.")],
        0,
        "the cause is outside the work of the task.",
        format!("Do you fix the cause, or drop task {task}?"),
    )
}

/// Two runs in a row made no commits, added no tasks, and asked nothing. `before` is the first.
pub(super) fn no_commits(
    d: i64,
    task: i64,
    before: Option<i64>,
    run: i64,
    exit: i64,
    report: &str,
) -> Question {
    let runs = match before {
        Some(before) => format!("Runs {before} and {run}"),
        None => format!("Run {run}"),
    };
    build(
        format!(
            "{runs} of task {task} ended with no commits, no new tasks, no question, and no report that the task needs no change. The tick already resumed the builder once since its last pushed commit or your last answer, after a run that it refused or that made no change, and it stops here so that a cause that repeats does not loop. The last run ended with exit status {exit}, and this report:\n\n{}",
            block(report)
        ),
        vec![guide(d), drop_task(task, "Its builder makes no change.")],
        0,
        "the report says why the builder stopped, and an answer lets it go on.",
        format!("Do you guide the builder, or drop task {task}?"),
    )
}

/// A check of the tick refused the output of a run, after the tick already resumed the builder
/// once with no progress.
pub(super) fn refused(d: i64, task: i64, run: i64, reason: &str) -> Question {
    build(
        format!(
            "The tick refused the output of run {run} of task {task}, for this reason:\n\n{}\n\nSo it pushed none of the commits of the run, and took none of its files. The tick already resumed the builder once since its last pushed commit or your last answer, after a run that it refused or that made no change, and it stops here so that a cause that repeats does not loop. {}",
            block(reason),
            history(task)
        ),
        vec![
            guide(d),
            drop_task(task, &format!("Its builder cannot fix: {reason}")),
        ],
        0,
        "the builder can fix the cause with more guidance.",
        format!("Do you guide the builder, or drop task {task}?"),
    )
}

/// The builder reports that its task needs no change, with the evidence. `pr` is the pull request
/// of the task, if it has one.
pub(super) fn no_change(
    d: i64,
    task: i64,
    pr: Option<i64>,
    reason: &str,
    report: &str,
) -> Question {
    let pr = match pr {
        Some(pr) => format!(
            " Pull request #{pr} of the task stays open, and the tick merges nothing for the task until you answer."
        ),
        None => String::new(),
    };
    build(
        format!(
            "The builder of task {task} found that the task needs no change.{pr} Its reason:\n\n{}\n\nIts report:\n\n{}",
            block(reason),
            block(report)
        ),
        vec![
            drop_task(task, reason),
            format!(
                "Keep the task: run `{}` with the change that the task still needs. The builder resumes with your answer.",
                answer_command(d)
            ),
        ],
        0,
        "the builder gives evidence that the work already happened, and only you drop a task. Check the evidence first.",
        format!("Do you drop task {task}, or keep it with the change that it still needs?"),
    )
}
