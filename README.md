# fab

A software factory for one owner. Agents take issues, make changes, and merge them after the checks and an independent review pass. The first project of the fab is its own code.

The [charter](charter/README.md) says what good looks like. It is the source of trust: only the owner changes it.

## How it works

1. An issue with the label `fab` is work for the fab. Overseers add the label.
2. The loop takes the oldest such issue. A builder agent makes the change in a sandbox, and the loop opens a pull request.
3. CI runs the checks, and then the review. The loop gives failed checks and blocking findings back to the builder.
4. When the checks pass and the review has no blocking findings, the gate merges the change. A change to a protected path gets the label `owner`, and waits for the owner.

## The command `fab`

The command `fab` controls the store: one SQLite file with the tasks, the decisions, and the events of the fab. Each change records an event with its actor, and the store refuses to change or delete an event. Each command prints JSON. The command `fab` does not run agents or merge changes, and the loop takes its work from issues, not from the store. Run `cargo run -- --help` for the commands. The store is `store.db` in `$FAB_HOME`, which is `~/.local/share/fab` by default. Set `FAB_ACTOR` to name who runs the commands, for example an overseer agent.

Beads is an established tool that could replace the store. The fab does not use it, because the fab needs one writer that checks each change and records an event in the same transaction.

## Layout

| Path | Purpose |
| --- | --- |
| `charter/` | The decisions of the fab. |
| `trust` | The trust record: the trust level of each path. |
| `factory/` | The loop, the builder, and the gate. |
| `review/` | The review. |
| `checks/` | The checks. |
| `src/`, `Cargo.toml` | The library that is the only writer of the store, and the command `fab`. |
| `tests/` | The tests of the command `fab`. |
| `.github/` | The workflows that run the checks and the review. |
| `.githooks/` | The secret check before each commit. |
| `flake.nix` | The development tools. |

## Labels

| Label | Use |
| --- | --- |
| `fab` | Work for the fab. |
| `owner` | Work that waits for the owner: a question, a change to a protected path, or a failure that the fab cannot fix. |
