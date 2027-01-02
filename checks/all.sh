#!/usr/bin/env bash
# Runs the same checks as CI.
# If a tool is missing, the script runs again inside the nix development shell from flake.nix.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1

missing=()
for tool in markdownlint-cli2 shellcheck jq gitleaks cargo; do
  command -v "$tool" > /dev/null || missing+=("$tool")
done
for tool in fmt clippy; do
  cargo "$tool" --version > /dev/null 2>&1 || missing+=("cargo $tool")
done
if ((${#missing[@]})); then
  if [[ -z "${IN_NIX_SHELL:-}" ]] && command -v nix > /dev/null; then
    exec nix --extra-experimental-features "nix-command flakes" develop --command "$0" "$@"
  fi
  echo "Missing tools: ${missing[*]}. Install nix, or install the tools that flake.nix lists." >&2
  exit 1
fi

status=0
run() {
  echo "== $1"
  shift
  "$@" || status=1
}

run "charter format" checks/charter.sh
run "shell scripts" shellcheck factory/*.sh checks/*.sh review/*.sh .githooks/pre-commit
run "secrets" gitleaks git --no-banner --redact .
run "secrets in the changes that are not committed" checks/uncommitted-secrets.sh
run "markdown lint" markdownlint-cli2 "**/*.md"
run "rust format" cargo fmt --check
run "rust lints" cargo clippy --locked --all-targets -- -D warnings
run "rust tests" cargo test --locked
exit "$status"
