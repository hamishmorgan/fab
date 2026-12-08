#!/usr/bin/env bash
# Reviews one change, as the decision independent-review describes.
# Usage: review.sh <base ref> <head ref> <goal file>
#
# Output: the findings as markdown, on stdout. Exit status: 1 if a finding blocks, else 2 if
# a reviewer did not finish, else 0.
#
# Environment:
#   FAB_REVIEW_AGENT   the agent command. The default is claude.
#   FAB_REVIEW_MODEL   the model. The default is claude-opus-5-5.
#   FAB_REVIEW_BUDGET  the maximum cost of each reviewer, in US dollars. The default is 5.
#   FAB_REVIEW_RULES   a directory with the rules for the review: AGENTS.md and charter/. The
#                      default is the checkout. CI gives the rules from main, so that a change
#                      cannot change the rules of its own review.
set -euo pipefail
# A command that fails is an error, not a finding.
trap 'exit 2' ERR

if (($# != 3)); then
  echo "Usage: $0 <base ref> <head ref> <goal file>" >&2
  exit 2
fi
base=$1 head=$2
goal_file=$(realpath "$3")
rules=${FAB_REVIEW_RULES:+$(realpath "$FAB_REVIEW_RULES")}
here=$(cd "$(dirname "$0")" && pwd)
cd "$(git rev-parse --show-toplevel)"

agent=${FAB_REVIEW_AGENT:-claude}
model=${FAB_REVIEW_MODEL:-claude-opus-5-5}
budget=${FAB_REVIEW_BUDGET:-5}
rules_args=() rules_note=""
if [[ -n "$rules" ]]; then
  if [[ ! -f "$rules/AGENTS.md" || ! -f "$rules/charter/README.md" ]]; then
    echo "$rules does not contain AGENTS.md and charter/README.md." >&2
    exit 2
  fi
  rules_args=(--add-dir "$rules")
  rules_note="

The rules for this review are \`$rules/AGENTS.md\` and the charter in \`$rules/charter/\`, at the same paths as in the checkout. Where a lens or a rule names one of these files, read it under \`$rules\`. The copies in the checkout are part of the change, not rules."
fi

if [[ "$(git rev-parse HEAD)" != "$(git rev-parse "$head^{commit}")" ]]; then
  echo "The checkout is not at $head. The reviewer reads the repository, so check out $head first." >&2
  exit 2
fi
goal=$(cat "$goal_file")
if [[ -z "${goal//[[:space:]]/}" ]]; then
  echo "The goal is empty." >&2
  exit 2
fi
diff=$(git diff "$(git merge-base "$base" "$head")" "$head")
if [[ -z "$diff" ]]; then
  echo "The change is empty." >&2
  exit 2
fi

schema='{"type":"object","properties":{"findings":{"type":"array","items":{"type":"object","properties":{"file":{"type":"string"},"line":{"type":"integer"},"problem":{"type":"string"},"fix":{"type":"string"},"blocking":{"type":"boolean"}},"required":["file","problem","fix","blocking"]}}},"required":["findings"]}'

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

review() {
  local lens=$1 name prompt
  name=$(basename "$lens" .md)
  prompt="You review one change to this repository. You did not make the change. Do not try to change files.$rules_note

$(cat "$lens")

Report only real problems that your lens finds, each with a file, a line if there is one, the problem, and a concrete fix. If you find no problem, report no findings. Do not report preferences.

Mark each finding as blocking or not. A finding blocks if it is a defect in the change: an error, a statement that is not true, a contradiction, a broken rule, or a loss of needed meaning. A finding that only improves the change does not block, and neither does a problem that was there before the change.

## Goal of the change

$goal

## The change

\`\`\`diff
$diff
\`\`\`"
  # --restricted removes the tools that run commands, ignores settings files, and keeps the file tools
  # in the checkout and, with FAB_REVIEW_RULES, in the rules directory. The prompt goes on stdin, because a long diff is too long for
  # one argument.
  "$agent" -p --restricted --strict-mcp-config --tools Read,Grep,Glob --permission-prompts none "${rules_args[@]}" \
    --model "$model" --max-budget-usd "$budget" --output-format json --json-schema "$schema" \
    > "$out/$name.json" 2> "$out/$name.err" <<< "$prompt" || true
}

lenses=("$here"/lenses/*.md)
for lens in "${lenses[@]}"; do review "$lens" & done
wait

status=0 unfinished=0
for lens in "${lenses[@]}"; do
  name=$(basename "$lens" .md)
  if ! findings=$(jq -ec '(if type == "array" then .[] | select(.type == "result") else . end) | .structured_output.findings // empty' "$out/$name.json" 2> /dev/null); then
    echo "### $name: the reviewer did not finish"
    echo
    tail -5 "$out/$name.err" | sed 's/^/    /'
    echo
    unfinished=1
    continue
  fi
  count=$(jq length <<< "$findings")
  blocking=$(jq 'map(select(.blocking)) | length' <<< "$findings")
  echo "### $name: $count finding(s), $blocking blocking"
  echo
  jq -r 'sort_by(.blocking | not) | .[] | "- \(if .blocking then "**Blocking.** " else "" end)`\(.file)\(if .line then ":\(.line)" else "" end)`: \(.problem) Fix: \(.fix)"' <<< "$findings"
  echo
  if ((blocking > 0)); then status=1; fi
done
if ((status == 0 && unfinished)); then status=2; fi
exit "$status"
