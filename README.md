# fab

A software factory for one owner. Agents take issues, make changes, and merge them after the checks and an independent review pass. The first project of the fab is its own code.

The [charter](charter/README.md) says what good looks like. It is the source of trust: only the owner changes it.

## How it works

1. An issue with the label `fab` is work for the fab. Overseers add the label.
2. The loop takes the oldest such issue. A builder agent makes the change in a sandbox, and the loop opens a pull request.
3. CI runs the checks, and then the review. The loop gives failed checks and blocking findings back to the builder.
4. When the checks pass and the review has no blocking findings, the gate merges the change. A change to a protected path gets the label `owner`, and waits for the owner.

## Layout

| Path | Purpose |
| --- | --- |
| `charter/` | The decisions of the fab. |
| `trust` | The trust record: the trust level of each path. |
| `factory/` | The loop, the builder, and the gate. |
| `review/` | The review. |
| `checks/` | The checks. |
| `.github/` | The workflows that run the checks and the review. |
| `.githooks/` | The secret check before each commit. |
| `flake.nix` | The development tools. |

## Labels

| Label | Use |
| --- | --- |
| `fab` | Work for the fab. |
| `owner` | Work that waits for the owner: a question, a change to a protected path, or a failure that the fab cannot fix. |
| `blocked` | A pull request with blocking findings in five reviews. The owner decides. |
