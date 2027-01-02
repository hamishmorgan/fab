# Checks

The checks that each change must pass before its review.
[`all.sh`](all.sh) runs them all, and CI runs `all.sh`.

| Check | What it finds |
| --- | --- |
| [`charter.sh`](charter.sh) | A decision without the sections Value and Reason, or that the charter index does not list. |
| [`uncommitted-secrets.sh`](uncommitted-secrets.sh) | Secrets in the changes that are not committed, new files included, with gitleaks. |
| shellcheck | Errors in shell scripts. |
| gitleaks | Secrets, in the full history. |
| markdownlint | Errors in markdown. |
| rustfmt | Rust code that is not formatted. |
| clippy | Warnings in Rust code. |
| cargo test | Failing tests of the library and the command `fab`. |
