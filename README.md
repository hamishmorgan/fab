# fab

A software factory for one owner. Agents take tasks, make changes, and merge them after the checks and an independent review pass. The first project of the fab is its own code.

The [charter](charter/README.md) says what good looks like. It is the source of trust: only the owner changes it.

## How it works

1. A task in the store is work for the fab. The owner and overseers add tasks with the command `fab`. A builder can add tasks too: subtasks of its own task. A [routine](#routines) adds tasks on a schedule or on an event. The tick does not add a subtask again while an open subtask of the same task has its title.
2. The loop runs `fab tick`, and then pauses for a minute. The tick fires the routines that are due, and then starts a builder agent in a sandbox for each open task that does not [wait](#queue-work-with-after), up to the number of slots (`FAB_SLOTS`, 2 by default, any number from 1 up), the most runs at the same time. The tick opens a pull request with the commits of the builder.
3. CI runs the checks, and then the review. The tick resumes the builder with the failed checks, the blocking findings, and conflicts. A builder that waits gives up its sandbox. The tick has no cap on the runs of a builder: the builder writes a decision when its attempts do not narrow the problem, and the tick asks the owner when a fix run gives the same commit again. A run that stops at the usage limit of the subscription is not a question for the owner: the tick starts no runs until the limit resets, or for 30 minutes when the transcript gives no time of the reset, and then resumes the session with the same reason. The owner ends the pause at once with `fab resume`, for example after a change of plan, and a later stop at the usage limit pauses the tick again. A run that the host loses, for example because something outside the fab stops it, ends with no exit status. Its cause is not the work, so it is not a question for the owner either: the tick takes nothing of its output, and resumes the session with the same reason. The tick asks the owner only when the resume is lost too, so that a cause that repeats does not loop. A review that ends with an error says nothing about the change, so it is not a question for the owner either: after 30 minutes, and after the usage limit resets, the tick runs the review workflow again on GitHub. The tick asks the owner only when the review of the same commit ends with an error again, or gives no result for an hour after the rerun.
4. When the checks pass and the review has no blocking findings, the tick merges the change, at most one change in each tick. A change to a protected path waits for a review on GitHub by the owner that approves its newest commit. The same review accepts a change whose review has blocking findings, in place of a passing review, when the owner gives it after the review of that commit found them, so that an approval from before the findings does not accept them: the tick records the event `pr.accepted`, sets the status `Review` of that commit to success, and merges the change when its checks pass. An acceptance counts only for the commit that it approves, so a new commit, also an update from the base branch, needs a new acceptance. A change that is behind its base branch gets the base branch from update-branch on GitHub first. When update-branch finds nothing to merge, but GitHub still says that the change is behind, the tick waits, and asks the owner when this lasts for an hour for the same commit.
5. The tick reads the state of an open pull request on GitHub when it takes the next step for its task, and records each change of that state, not each read, as the event `pr.state`: the result of the checks, the result of the review, with the number of blocking findings when the review failed, and, for a change to a protected path, the approval of the owner for the newest commit in `approval`. It is `approved`, `waits` when the change waits for the approval and for nothing else, or `needed` when other steps come first. `fab task show` gives the newest state of the pull request of the task in `pull_request`. The UI shows it on the page of the task, and in the overview for each open task with a pull request, for example "checks passed, review passed, waits for the approval of the owner".
6. A question of a builder is a decision in the store too. Only its task waits for the answer.

## Projects

A project is one repository, with its own charter and trust record. Each task has a project. The fab is the project `fab`, with the repository `hamishmorgan/fab`: the store makes it, and gives it each task from before projects. A task that names no project is in the project of its parent, or in the fab.

The tick works on the repository of the project of each task. The builder clones that repository, the tick pushes the commits of the builder to it and opens the pull request there, and the gate reads the checks, the review, and the trust record of that repository. Each repository has a mirror in `$FAB_HOME`: `mirror.git` for the fab, and `mirrors/<name>.git` for each other project. The repository needs the checks `Checks` and `Review` on its pull requests, as the fab has, and a trust record `trust` on its default branch `main`. The charter of the fab governs how the fab works on each project. The charter and the trust record of another project govern only the code of that project, and do not override the charter of the fab: the first prompt of the builder of another project says so, and gives it a read-only copy of the charter of the fab at `$FAB_CHARTER`. An error of the repository of another project, for example when GitHub cannot give it, stops only the tasks of that project. An error of the repository of the fab stops the tick, because the builders of all projects read the charter of the fab from its mirror. `fab tick --repo`, or `FAB_REPO`, is optional: when it is given, the tick refuses to run unless it is the repository of the project `fab`.

A project has a name and a repository on GitHub, as `owner/name`. No two projects have the same name or the same repository. GitHub ignores the case of letters in a repository, so `Owner/Site` and `owner/site` are the same repository. Adding a project records the event `project.added`.

```sh
fab project add --name site --repository owner/site
fab project list
fab project show site
fab task add --title "Write the home page" --project site
```

`fab task list` and `fab task show` give the name of the project of each task in `project`.

## Routines

A routine is a template for a task that the fab adds by itself. It has a title and a body, which each task that it adds gets, and one trigger:

- A schedule: the routine fires every interval, given in a short form such as `30m`, `6h`, or `1d`. A new schedule fires in the next tick. A schedule that was missed, for example while the fab was paused, fires once, and its next interval counts from that fire.
- An event: the routine fires once for each new event of a kind in the store, for example `pr.merged`, at most once in each tick. It does not fire for the events from before it was added. The events that come while its last task is open wait, and fire one by one after that task is done.

The tick fires the routines at the time of the tick. A routine does not add a task while the last task that it added is open, so its tasks do not pile up. A task from a routine is a normal task, with the id of its routine in `routine`.

The owner and overseers manage routines with the command `fab`. A builder cannot: it only adds tasks.

```sh
fab routine add --title "Check the dependencies" --body "Update the dependencies that are out of date." --every 1d
fab routine add --title "Assess the merged change" --event pr.merged
fab routine list
fab routine show 1     # the routine and the tasks that it added
fab routine stop 1     # it does not fire until it starts again
fab routine start 1    # an event trigger skips the events from while it was stopped
```

cron or a systemd timer could add tasks on a schedule. The fab does not use them, because a routine also fires on events in the store, adds no task while its last task is open, and uses the time of the tick, so that tests control it.

## Queue work with after

A task can wait for other tasks. The tick takes no step for a task while a task that it waits for is open: it starts no run for it, and merges nothing for it. A task that waits takes no slot. A task that is done or dropped no longer blocks.

- `fab task add --title <title> --after 6,7` adds a task that waits for tasks 6 and 7.
- `fab task wait <id> --after <ids>` makes an open task wait for more tasks, and `fab task unwait <id> --after <ids>` ends waits.
- A wait can name only a task that exists. The store refuses a wait of a task for itself, and a wait that makes a cycle.
- `fab task list` and `fab task show` give the waits of each task in `after`, and `waiting` is true for an open task that waits for an open task. The UI shows what each waiting task waits for.
- A builder orders its subtasks in `$FAB_OUT/tasks.json`: an entry waits for existing tasks with `"after": [<id>, ...]`, and for earlier entries with `"after_entries": [<position>, ...]`, where the first entry is 1. The tick gives each entry the id of the task that it adds. The tick adds no task of a run whose entries wait for a task that does not exist or for an entry that is not earlier, and records the error. A subtask starts at once from the default branch, without the commits of its parent, so the first prompt of a builder, except a builder of an assessment, tells it to make a subtask wait for its task when the subtask builds on or changes the code of that task.

Each wait records an event: `task.added` gives the waits of a new task, and `task.waited` and `task.unwaited` give each change.

## Objectives

An objective is a state that the fab keeps, for example "Each command of fab has a test that runs it". It has a title, a statement, which is the state in prose, and a state: `unknown` until its first assessment, and then `met` or `unmet`, with the time and the reasons of the newest assessment. An objective is not a metric: an agent judges the repository against the statement.

`fab objective add` gives an objective a routine with a schedule. The schedule finds a regression. When the last assessment of an objective added tasks, in `tasks` of the event `objective.assessed`, and they are all done or dropped, the tick fires a routine of the objective once for that assessment. The event `routine.fired` of that fire gives the event of the assessment in `assessment`. No routine of an objective fires while an assessment of the objective is open. The event trigger of a routine of an objective does not fire: an assessment after each merge judges the work of other tasks too, and the assessment after the tasks of the last assessment judges the work that it asked for. When the store opens, it gives a daily schedule to each routine with an event trigger of an objective that has no schedule, and records the event `routine.changed`. The task of a routine of an objective assesses the objective. Its builder reads the repository in its sandbox, judges the state against the statement, makes no commits, and writes `$FAB_OUT/assessment.json`: `{"met": true, "reasons": "...", "tasks": []}`. The tick records the assessment as the event `objective.assessed`, and as the state of the objective. It adds the tasks as subtasks of the task of the assessment, except a task whose title an open task of an earlier assessment has, and then marks the task of the assessment as done. The tasks wait for other tasks with `"after"` and `"after_entries"`, as the entries of `tasks.json` do. An assessment that is unmet and gives no tasks goes to the owner as a decision. The tick pushes no commits of an assessment, and opens no pull request for it. A run of an assessment that made commits is an error: the tick records nothing of the run, and the error goes to the owner when it repeats, as each error of the tick does. The builder writes a decision for the work that it cannot do in the sandbox.

The tick records an assessment only from the task of a routine of the objective, which the store gives. So a builder cannot add or change an objective, or change the standard that it is judged by. Only the owner and overseers add and retire objectives, with the command `fab`. A retire drops the open tasks of the objective, so only the owner retires an objective that has an open task. An objective has no command that changes its statement: retire it, and add a new one.

A good statement says a state that a reader can check by looking at the repository:

- A state, not an action: "Each command has a test that runs it", not "Add tests for the commands". An action is a task.
- A state, not a metric: "Each module says what it does not do", not "Coverage is above 80%". A metric is a check, which code runs.
- One state, which has one reading. Two states are two objectives.

```sh
fab objective add --title "Tested commands" --statement "Each command of fab has a test that runs it." --every 1d
fab objective list
fab objective show 1     # the objective, its routines, its assessments, and the tasks that they added
fab objective retire 1   # stops its routines, and drops their open tasks
```

## The command `fab`

The command `fab` controls the store: one SQLite file with the projects, the tasks, the routines, the objectives, the decisions, and the events of the fab. Each change records an event with its actor, and the store refuses to change or delete an event. Each command prints JSON. The builder needs the token of the agent in `FAB_OAUTH_TOKEN`, or in `~/.config/fab/env`. Run `cargo run -- --help` for the commands. The store is `store.db` in `$FAB_HOME`, which is `~/.local/share/fab` by default. Each command that changes the store, other than `fab tick`, needs an actor: set `FAB_ACTOR` or `--actor` to name who runs it, for example `owner`, or the name of an overseer agent. Only the actor `owner` answers a decision and drops a task, also a task that a retire of an objective drops. The actor is a name, not a proof, so this refusal stops a mistake, as the refusal to change an event does, but not an agent that sets `FAB_ACTOR=owner`, and no answer or command of `fab` approves a change to a protected path or accepts a change. Only a review on GitHub by the account of the owner (`FAB_OWNER`, by default the owner of the repository of the fab) approves or accepts it, for the commit that it reviews. GitHub does not let an account review its own pull request, so the fab needs a GitHub account of its own: while it uses the account of the owner, a protected change waits, and the owner cannot accept a change. `fab tick` records its own changes as the actor `fab`, the tasks, decisions, and assessments that a builder writes as the actor `builder/task-<id>`, and the tasks of a routine as the actor `routine/<id>`. `fab tick` does not run the checks or the review, which CI runs, and does not repeat: the loop runs it again.

A task is open, done, or dropped. Done means that its work happened, and dropped means that nobody needs its work, for example because its plan changed, or another task does its work. The tick starts only open tasks. The owner and overseers change tasks with the command `fab`. A builder cannot edit or drop a task: it only adds tasks.

```sh
fab task add --title "Write the store" --body "Use SQLite."
fab task list --state all    # open, done, dropped, or all; open by default
fab task edit 1 --title "Write the store in SQLite"    # an open task; --body too
fab task drop 1 --reason "Task 3 does its work."
fab task done 2
```

The event of an edit keeps the old and the new text, and the event of a drop keeps the reason.

The command `fab` reads each record that the UI shows. These commands only read, so they work in a read-only fab too:

```sh
fab task show 1              # the task, its decisions, its session, its runs, and the state of its pull request
fab run list --task 1        # the runs, oldest first: all runs, or the runs of one task
fab run show 3 --prompt --transcript   # the reason, the times, the exit status, the usage, the report, and the files
fab decision show 2          # the decision, who asked it, who answered it, and the run before it
fab events --subject task/1  # the events, oldest first
```

The session of a task gives the agent session, the pull request, the commit that the builder last got feedback about, and the commit that the tick last asked the owner about. `fab run show` removes the token of the agent from the prompt and the transcript, as the UI does, so it needs the token, as the tick does. A read-only fab needs no token, because the view of a builder has no token.

A builder reads the history of the fab, and cannot change it. Before each run, the tick makes the view of the run: a copy of the store, which the backup API of SQLite makes as one read, and a copy of the runs of all tasks, in `tasks/<task>/runs/<run>`, with the token of the agent removed from the copy of the store and from each file of the runs. The view has no symbolic links, and no output directory of a run that has not ended. The sandbox hides the home of the fab, and shows the view read-only as `$FAB_HOME`, with the command `fab` of the tick on PATH. There, `FAB_READ_ONLY` is set, so `fab` opens the copy read-only, and refuses each command that changes the store, with an error that says that a builder adds tasks and decisions through `$FAB_OUT/tasks.json` and `$FAB_OUT/decision.json`. The run removes its view when it ends. So the view gives a builder no new way to write: the tick adds the tasks and decisions of a builder only from `$FAB_OUT`.

`fab ui` serves web pages about the store and the runs: the open decisions, the running runs, the tasks with their projects, the projects with their repositories, tasks, and events, the routines with their tasks and events, the objectives with their assessments and the tasks that they added, the events, and each run with its report, prompt, and transcript. A page lists all decisions, newest first, with a filter for open, answered, or all decisions. The page of each decision shows its full text, who asked it, who answered it, its task, and the newest run of its task that started before the decision. A page lists the merged changes, newest first: for each, its task, its pull request, the total usage of the runs of its task, and whether it needed the owner, because its task asked a decision or waited for an approval of the owner on GitHub. The page derives these from the events. The pages of the tasks show the role of each task, `assessor` for a task from a routine of an objective and `builder` for the others, and the actor who added it. It listens on `127.0.0.1:7070`. `--addr` or `FAB_UI_ADDR` changes the address, which must be a loopback address. Each process that reaches its port reads the pages, so reach it from another host through an SSH tunnel: run `ssh -N -L 7070:127.0.0.1:7070 <host>`, and then open `http://localhost:7070/`. Each link to a pull request goes to the repository of the project of its task. It needs the token of the agent, as the tick does, to remove it from the text that it shows. When the file of its binary changes, it runs the new file in its own process, with the same arguments, so that it runs the newest build: [`factory/README.md`](factory/README.md#run-the-ui) says how to run it as a service.

The UI takes the actions of the command `fab` through forms, as the actor `owner`: the page of an open decision answers it, the page of the tasks adds a task, and the page of an open task edits, finishes, and drops it. Each form calls the same function of the library as the command, so the store checks and refuses the same changes. A GET request only reads: it opens the store read-only. Only a POST of a form by the owner changes the store, and only the owner gets the forms. Apart from the store, the UI writes only the file `ui-key`, once when it starts, if the file does not exist. The owner logs in at `/login` with HTTP Basic authentication: the user name `owner`, and the key in the file `ui-key` in the home of the fab, which the UI makes, readable only by its user, when the file does not exist. Another process on the host that reaches the port of the UI, such as an agent in its sandbox, gets no forms, and its POST changes nothing: the sandbox hides the home of the fab, and the view of a run has no key. A browser sends the key only to the origin of the UI, with its port. The browser of the owner sends the key also with a POST from a page of another site, so the UI guards each POST against such a page too. Each form has a secret, which the process of the UI makes from random bytes when it starts, and the UI refuses each POST without it, for example from a form that the UI showed before it started again. A page of another site cannot read the secret: the browser does not let it read the pages of the UI, and the UI answers only requests to a loopback name, so a name of another site that resolves to a loopback address does not make the UI the same site. The UI also refuses each POST with an `Origin` other than its own. With `FAB_READ_ONLY`, the UI has no key, shows no forms, and refuses each POST.

Beads is an established tool that could replace the store. The fab does not use it, because the fab needs one writer that checks each change and records an event in the same transaction. GitHub has a merge queue that could replace the merge queue of the tick, but GitHub offers it only for a repository that an organization owns.

## Layout

| Path | Purpose |
| --- | --- |
| `charter/` | The decisions of the fab. |
| `trust` | The trust record: the trust level of each path. |
| `factory/` | The loop, which runs the tick on a host, and the systemd user units that run the loop and the UI. |
| `review/` | The review. |
| `checks/` | The checks. |
| `src/`, `Cargo.toml` | The library: the store and its only writer, the projects, the routines, the objectives, the trust record, the gate, the tick, and the UI. Also the command `fab`. |
| `tests/` | The tests of the command `fab`. |
| `.github/` | The workflows that run the checks and the review. |
| `.githooks/` | The secret check before each commit. |
| `flake.nix` | The development tools. |
