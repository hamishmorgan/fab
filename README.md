# fab

A software factory for one owner. Agents take tasks, make changes, and merge them after the checks and an independent review pass. The first project of the fab is its own code.

The [charter](charter/README.md) says what good looks like. It is the source of trust: only the owner changes it.

## How it works

1. A task in the store is work for the fab. The owner and overseers add tasks with the command `fab`. A builder can add tasks too: subtasks of its own task. The tick does not add a subtask again while an open subtask of the same task has its title.
2. The loop runs `fab tick`, and then pauses for a minute. The tick starts a builder agent in a sandbox for each open task, up to the number of slots (`FAB_SLOTS`), the most runs at the same time. The tick opens a pull request with the commits of the builder.
3. CI runs the checks, and then the review. The tick resumes the builder with the failed checks, the blocking findings, and conflicts. A builder that waits gives up its sandbox. The tick has no cap on the runs of a builder: the builder writes a decision when its attempts do not narrow the problem, and the tick asks the owner when a fix run gives the same commit again. A run that stops at the usage limit of the subscription is not a question for the owner: the tick starts no runs until the limit resets, or for 30 minutes when the transcript gives no time of the reset, and then resumes the session with the same reason.
4. When the checks pass and the review has no blocking findings, the tick merges the change, at most one change in each tick. A change to a protected path waits for a review on GitHub by the owner that approves its newest commit.
5. A question of a builder is a decision in the store too. Only its task waits for the answer.

## The command `fab`

The command `fab` controls the store: one SQLite file with the tasks, the decisions, and the events of the fab. Each change records an event with its actor, and the store refuses to change or delete an event. Each command prints JSON. The builder needs the token of the agent in `FAB_OAUTH_TOKEN`, or in `~/.config/fab/env`. Run `cargo run -- --help` for the commands. The store is `store.db` in `$FAB_HOME`, which is `~/.local/share/fab` by default. Each command that changes the store, other than `fab tick`, needs an actor: set `FAB_ACTOR` or `--actor` to name who runs it, for example `owner`, or the name of an overseer agent. The actor is a name, not a proof, so no answer in the store approves a change to a protected path. Only a review on GitHub by the account of the owner (`FAB_OWNER`, by default the owner of the repository) approves it, for the commit that it reviews. GitHub does not let an account review its own pull request, so the fab needs a GitHub account of its own: while it uses the account of the owner, a protected change waits. `fab tick` records its own changes as the actor `fab`, and the tasks and decisions that a builder writes as the actor `builder/task-<id>`. `fab tick` does not run the checks or the review, which CI runs, and does not repeat: the loop runs it again.

`fab ui` serves read-only web pages about the store and the runs: the open decisions, the running runs, the tasks, the events, and each run with its report, prompt, and transcript. It listens on `127.0.0.1:7070`. `--addr` or `FAB_UI_ADDR` changes the address, which must be a loopback address. The UI has no authentication, so reach it from another host through an SSH tunnel: run `ssh -N -L 7070:127.0.0.1:7070 <host>`, and then open `http://localhost:7070/`. The UI needs the repository in `--repo` or `FAB_REPO`, for the links to pull requests. It needs the token of the agent, as the tick does, to remove it from the text that it shows. It opens the store read-only, and does not change any file.

Beads is an established tool that could replace the store. The fab does not use it, because the fab needs one writer that checks each change and records an event in the same transaction. GitHub has a merge queue that could replace the merge queue of the tick, but GitHub offers it only for a repository that an organization owns.

## Layout

| Path | Purpose |
| --- | --- |
| `charter/` | The decisions of the fab. |
| `trust` | The trust record: the trust level of each path. |
| `factory/` | The loop, which runs the tick on a host. |
| `review/` | The review. |
| `checks/` | The checks. |
| `src/`, `Cargo.toml` | The library: the store and its only writer, the trust record, the gate, the tick, and the UI. Also the command `fab`. |
| `tests/` | The tests of the command `fab`. |
| `.github/` | The workflows that run the checks and the review. |
| `.githooks/` | The secret check before each commit. |
| `flake.nix` | The development tools. |
