# Protection mechanism

## Value

Agents in the fab hold no credentials for the forge. Code pushes their commits, opens pull requests, and merges. The code merges a change only when the gate allows it, and the gate sends each change to a protected path to the owner, and each change to a path at the level `overseer` to an overseer or the owner. A ruleset on the default branch requires a pull request, and the checks `Checks` and `Review`.

## Reason

An agent without credentials cannot merge, push to the default branch, or weaken the ruleset, whatever it is told. The gate is code at a protected path, so the fab cannot change it alone.
