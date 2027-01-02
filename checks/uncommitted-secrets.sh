#!/usr/bin/env bash
# Scans the changes that are not committed, new files included, as a commit that no branch has,
# because gitleaks git scans only commits.
# A builder can run the checks before its last commit, and its clone has no pre-commit hook.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
dir=$(mktemp -d) || exit 1
trap 'rm -rf "$dir"' EXIT
# A path that does not exist yet: git takes it as an empty index.
export GIT_INDEX_FILE=$dir/index
git read-tree HEAD && git add -A || exit 1
tree=$(git write-tree) || exit 1
unset GIT_INDEX_FILE
[[ $tree == "$(git rev-parse 'HEAD^{tree}')" ]] && exit 0
commit=$(GIT_AUTHOR_NAME=checks GIT_AUTHOR_EMAIL=checks@localhost \
  GIT_COMMITTER_NAME=checks GIT_COMMITTER_EMAIL=checks@localhost \
  git commit-tree "$tree" -p HEAD -m "The changes that are not committed") || exit 1
gitleaks git --no-banner --redact --log-opts "HEAD..$commit" .
