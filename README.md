# fab

A software factory for one owner. Agents take issues, make changes, and merge them after the checks and an independent review pass. The first project of the fab is its own code.

The [charter](charter/README.md) says what good looks like. It is the source of trust: only the owner changes it.

## How it works

1. An issue with the label `fab` is work for the fab. Overseers add the label.
2. The loop takes the oldest such issue. A builder agent makes the change in a sandbox, and the loop opens a pull request.
3. CI runs the checks, and then the review. The loop gives failed checks and blocking findings back to the builder.
4. When the checks pass and the review has no blocking findings, the gate merges the change. A change to a protected path gets the label `owner`, and waits for the owner.

## The command `fab`

The command `fab` controls the store: one SQLite file with the tasks, the decisions, and the events of the fab. Each change records an event with its actor, and the store refuses to change or delete an event. Each command prints JSON. `fab tick` does one pass of the fab: it starts a builder in a sandbox for each open task, up to the number of slots (`FAB_SLOTS`), the most runs at the same time, and moves the pull request of each task through the gate. A builder owns its pull request: `fab tick` resumes it with the failures of the checks and the findings of the review. `fab tick` merges at most one pull request in each pass. The builder needs the token of the agent in `FAB_OAUTH_TOKEN`, or in `~/.config/fab/env`. The loop does not run `fab tick`, and takes its work from issues. Run `cargo run -- --help` for the commands. The store is `store.db` in `$FAB_HOME`, which is `~/.local/share/fab` by default. Each command that changes the store, other than `fab tick`, needs an actor: set `FAB_ACTOR` or `--actor` to name who runs it, for example `owner`, or the name of an overseer agent. The actor is a name, not a proof, so no answer in the store approves a change to a protected path. Only a review on GitHub by the account of the owner (`FAB_OWNER`, by default the owner of the repository) approves it, for the commit that it reviews. GitHub does not let an account review its own pull request, so the fab needs a GitHub account of its own: while it uses the account of the owner, a protected change waits. `fab tick` records its own changes as the actor `fab`, and the tasks and decisions that a builder writes as the actor `builder/task-<id>`. `fab tick` does not run the checks or the review, which CI runs, and does not repeat: a caller outside it runs it again.

Beads is an established tool that could replace the store. The fab does not use it, because the fab needs one writer that checks each change and records an event in the same transaction. GitHub has a merge queue that could replace the merge queue of the tick, but GitHub offers it only for a repository that an organization owns.

## Layout

| Path | Purpose |
| --- | --- |
| `charter/` | The decisions of the fab. |
| `trust` | The trust record: the trust level of each path. |
| `factory/` | The loop, the builder, and the gate. |
| `review/` | The review. |
| `checks/` | The checks. |
| `src/`, `Cargo.toml` | The library: the store and its only writer, the trust record, the gate, and the tick. Also the command `fab`. |
| `tests/` | The tests of the command `fab`. |
| `.github/` | The workflows that run the checks and the review. |
| `.githooks/` | The secret check before each commit. |
| `flake.nix` | The development tools. |

## Labels

| Label | Use |
| --- | --- |
| `fab` | Work for the fab. |
| `owner` | Work that waits for the owner: a question, a change to a protected path, or a failure that the fab cannot fix. |
