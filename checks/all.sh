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

# Scans the changes that are not committed, also new files, as a commit that no branch has:
# gitleaks git scans only commits, and the tick scans each commit before it pushes it.
# The pre-commit hook does not cover this in the clone of a builder, which sets no core.hooksPath,
# and a builder can run the checks before its last commit, so a new file that it commits after
# them reaches the tick unscanned.
uncommitted_secrets() {
  local index tree commit
  index=$(mktemp) || return 1
  tree=$(GIT_INDEX_FILE=$index git read-tree HEAD && GIT_INDEX_FILE=$index git add -A &&
    GIT_INDEX_FILE=$index git write-tree)
  local status=$?
  rm -f "$index"
  ((status == 0)) || return 1
  [[ $tree == "$(git rev-parse 'HEAD^{tree}')" ]] && return 0
  commit=$(GIT_AUTHOR_NAME=checks GIT_AUTHOR_EMAIL=checks@localhost \
    GIT_COMMITTER_NAME=checks GIT_COMMITTER_EMAIL=checks@localhost \
    git commit-tree "$tree" -p HEAD -m "The changes that are not committed") || return 1
  gitleaks git --no-banner --redact --log-opts "HEAD..$commit" .
}

run "charter format" checks/charter.sh
run "shell scripts" shellcheck factory/*.sh checks/*.sh review/*.sh .githooks/pre-commit
run "secrets" gitleaks git --no-banner --redact .
# Not through run: shellcheck then finds no call of the function (SC2329), and fails.
echo "== secrets in the changes that are not committed"
uncommitted_secrets || status=1
run "markdown lint" markdownlint-cli2 "**/*.md"
run "rust format" cargo fmt --check
run "rust lints" cargo clippy --locked --all-targets -- -D warnings
run "rust tests" cargo test --locked
exit "$status"
