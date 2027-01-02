# fab

A software factory for one owner.
Agents take tasks, make changes, and merge them after the checks and an independent review pass.
The first project of the fab is its own code.

The [charter](charter/README.md) says what good looks like.
It is the source of trust: only the owner changes it.

Read [`docs/README.md`](docs/README.md) and each file that it lists.

Beads is an established tool that could replace the store.
The fab does not use it, because the fab needs one writer that checks each change and records an event in the same transaction.
GitHub has a merge queue that could replace the merge queue of the tick, but GitHub offers it only for a repository that an organization owns.

## Layout

| Path | Purpose |
| --- | --- |
| `charter/` | The decisions of the fab. |
| `docs/` | How the fab works, one subject in each file. |
| `trust` | The trust record: the trust level of each path. |
| `factory/` | The loop, which runs the tick on a host, and the systemd user units that run the loop and the UI. |
| `review/` | The review. |
| `checks/` | The checks. |
| `src/`, `Cargo.toml` | The library: the store and its only writer, the projects, the routines, the objectives, the trust record, the gate, the tick, and the UI. Also the command `fab`. |
| `tests/` | The tests of the command `fab`. |
| `.github/` | The workflows that run the checks and the review. |
| `.githooks/` | The secret check before each commit. |
| `flake.nix` | The development tools. |
