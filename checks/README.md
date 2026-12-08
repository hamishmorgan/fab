# Checks

The checks that each change must pass before its review. [`all.sh`](all.sh) runs them all, and CI runs `all.sh`.

| Check | What it finds |
| --- | --- |
| [`charter.sh`](charter.sh) | A decision without the sections Value and Reason, or that the charter index does not list. |
| [`test-trust.sh`](test-trust.sh) | An error in [`factory/trust.sh`](../factory/trust.sh). |
| [`test-gate.sh`](test-gate.sh) | An error in [`factory/gate.sh`](../factory/gate.sh). |
| shellcheck | Errors in shell scripts. |
| gitleaks | Secrets, in the full history. |
| markdownlint | Errors in markdown. |
