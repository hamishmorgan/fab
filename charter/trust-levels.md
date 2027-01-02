# Trust levels

## Value

Each path has a trust level. There are three levels, from the highest:

- `protected`: only the owner approves a change.
- `overseer`: an [overseer](overseers.md) or the owner approves a change.
- `standard`: a change merges without the owner after the checks pass and the [review](independent-review.md) has no blocking findings.

A change to paths at different trust levels needs the approval of the highest level. While an overseer and the owner approve with the same account on the forge, the gate cannot tell their approvals apart, so the overseer keeps to its level by its own instructions, until each has its own credential. The trust record is the file `trust` in the root of the repository. It is a list of rules. Each rule gives a path pattern and a trust level. If more than one rule matches a path, the highest level applies. A path that no rule matches is `standard`.

## Reason

Changes carry different risks. If all changes need the owner, the owner is the bottleneck that the fab exists to remove. An overseer can judge a change to the code, but not a change to the rules that judge the fab, so the code has its own level between the two. If no change needs the owner, the fab can weaken its own gates.

With the highest level for overlaps, the order of the rules does not matter, and a new rule cannot make a path less protected. Code reads the trust record, so the gate does not depend on an agent's judgement.
