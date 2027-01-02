# How it works

1. A task in the store is work for the fab.
   The owner and overseers add tasks with the command `fab`.
   A builder can add tasks too: subtasks of its own task.
   A [routine](routines.md) adds tasks on a schedule or on an event.
   The tick does not add a subtask again while an open subtask of the same task has its title.
   The first prompt of a builder tells it to add a task only when no open task, in `fab task list`, and no commit on the default branch, in `git log origin/HEAD`, already does its work, and, except in an assessment, to add no task for work that its own change does.
2. The loop runs `fab tick`, and then pauses for a minute.
   The tick fires the routines that are due, and then starts a builder agent in a sandbox for each open task that does not [wait](waits.md), in the order of their [priority](priority.md), up to the number of slots (`FAB_SLOTS`, 2 by default, any number from 1 up), the most runs at the same time, or fewer when the fab uses a [usage limit](limits.md) too fast.
   The tick opens a pull request with the commits of the builder.
3. CI runs the checks, and then the review.
   The tick resumes the builder with the failed checks, the blocking findings, and conflicts.
   A builder that waits gives up its sandbox.
   The tick has no cap on the runs of a builder: the builder writes a decision when its attempts do not narrow the problem, and the tick asks the owner when a fix run gives the same commit again.
   The tick looks again at the next tick before it asks, because GitHub can give the commit from before a push for a moment.
   A start of a builder that fails is not a question for the owner either: the tick starts it again, and asks the owner when the same error comes twice in a row, or after 3 starts of a builder whose agent session never started.
   A task whose agent session exists, but that has no pull request, no open run, and no question, goes to the owner at once, because a resume needs a reason.
   A check of the tick that refuses the output of a run, such as the secret check when it finds a secret, or a wait of an entry of `tasks.json` for a task that does not exist, is not a question for the owner either: the tick pushes nothing, takes none of the files of the run, and resumes the session with the reason.
   The reason of the secret check gives the rule, the file, the line, and the commit of each finding, but not the text of the secret, so that the builder rewrites its commits.
   A run that makes no commits, adds no tasks, and asks nothing gets a resume too, which asks the builder to commit, or to say why it makes no change.
   The tick makes one such resume, after a refused run or a run with no change, whatever the cause, since the last commit that it pushed for the task or the last answer of the owner: the next such run goes to the owner, so that causes that take turns do not loop.
   A builder whose task needs no change, for example because the default branch already does its work, writes `{"reason": "..."}` with the evidence to `$FAB_OUT/no-change.json`, and the tick asks the owner to drop the task, with the exact command and that reason.
   A run that stops at the usage limit of the subscription is not a question for the owner: the tick starts no runs until the limit resets, or for 30 minutes when the transcript gives no time of the reset, and then resumes the session with the same reason.
   The owner ends the pause at once with `fab resume`, for example after a change of plan, and a later stop at the usage limit pauses the tick again.
   A run that the host loses, for example because something outside the fab stops it, ends with no exit status.
   The tick finds such a run when its process is gone with no exit status, or when the run still has no process id 2 minutes after its start, because the tick stopped before it launched the run.
   Its cause is not the work, so it is not a question for the owner either: the tick takes nothing of its output, and resumes the session with the same reason.
   The tick asks the owner only when the resume is lost too, so that a cause that repeats does not loop.
   A review that ends with an error says nothing about the change, so it is not a question for the owner either: after 30 minutes, and after the usage limit resets, the tick runs the review workflow again on GitHub.
   The tick asks the owner only when the review of the same commit ends with an error again, or gives no result for an hour after the rerun.
4. When the checks pass and the review has no blocking findings, the tick merges the change, at most one change in each tick.
   A change to a protected path waits for a review on GitHub by the owner that approves its newest commit.
   A change that is behind its base branch gets the base branch from update-branch on GitHub first.
   When update-branch finds nothing to merge, but GitHub still says that the change is behind, the tick waits, and asks the owner when this lasts for an hour for the same commit.
   The tick never merges a change whose review has blocking findings, and the fab writes no commit status.
   The owner accepts such a change on GitHub: merge the pull request with the bypass of the ruleset, which only an admin of the repository has, so no agent or bot of the fab can.
   When the tick finds a pull request merged, and the review of its merged commit failed, it records the event `pr.accepted`, with the pull request in `pr`, the commit in `head`, and the number of blocking findings in `blocking`, besides the event `pr.ended` of each merge that it finds.
   `fab task show` gives the newest acceptance of the task in `accepted`, and the UI shows it on the page of the task and on the page of the merged changes.
5. The tick reads the state of an open pull request on GitHub when it takes the next step for its task, and records each change of that state, not each read, as the event `pr.state`: the result of the checks, the result of the review, with the number of blocking findings when the review failed, and, for a change to a protected path, the approval of the owner for the newest commit in `approval`.
   It is `approved`, `waits` when the change waits for the approval and for nothing else, or `needed` when other steps come first.
   `fab task show` gives the newest state of the pull request of the task in `pull_request`.
   The UI shows it on the page of the task, and in the overview for each open task with a pull request, for example "checks passed, review passed, waits for the approval of the owner".
   When the review of the newest commit passes or fails, the tick also reads the review comment, and records its findings as the event `review.findings`, once for each commit: the pull request, the commit, and, for each lens, its findings, each with `blocking` and its text as the comment gives them.
   Each lens also has `blocking`, the number of blocking findings that its heading in the comment gives, and a lens whose reviewer did not finish has `null` findings and `blocking`.
   The number of blocking findings in `pr.state` is the sum of `blocking` of the lenses.
   `fab task show` gives the findings of the newest review of the pull request of the task in `review`, and the UI shows them on the page of the task.
   A reviewer runs in CI and does not read the store, so no finding of an earlier review reaches its prompt, as the decision independent review says.
6. A question of a builder is a decision in the store too.
   Only its task waits for the answer.
   The tick asks the owner only when the owner must choose.
   Each question of the tick says in plain words what happened and the evidence, such as the pull request, the commit, and the report of the run.
   Each option says what it does, and gives its exact command, for example `fab decision answer <id> "<your answer>"` or `fab task drop <id> --reason <reason>`.
   The question says which option the tick recommends, and why.
