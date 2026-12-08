#!/usr/bin/env bash
# Prints what the fab does, for overseers: the open pull requests of the fab with their gate steps, the
# open issues with the label fab, and the last five builder runs. It changes nothing.
# Usage: status.sh
#
# Environment: FAB_HOME, as for loop.sh. The runs are in $FAB_HOME/runs.
set -euo pipefail
cd "$(dirname "$0")/.."
home=${FAB_HOME:-$HOME/.local/share/fab}

# The same selection as tick.sh: branches fab/<issue> in this repository.
prs=$(gh pr list --state open --json number,headRefName,isCrossRepository,labels \
  --jq '.[] | select((.headRefName | startswith("fab/")) and (.isCrossRepository | not))
    | "\(.number) \(.headRefName) \([.labels[].name] | join(",") | if . == "" then "none" else . end)"')
echo "Open pull requests of the fab"
[[ -z "$prs" ]] && echo "  none"
while read -r pr branch labels; do
  [[ -z "$pr" ]] && continue
  step=$(factory/gate.sh "$pr" 2>&1) || step="the gate failed: $step"
  echo "  #$pr $branch labels: $labels. Gate: $step"
done <<< "$prs"

# The fab takes the oldest issue first, and does not take an issue with the label owner.
issues=$(gh issue list --state open --label fab --limit 100 --json number,title,labels \
  --jq 'sort_by(.number) | .[] | "\(if [.labels[].name] | index("owner") then "owner" else "fab" end) \(.number) \(.title)"')
open_pr() { awk -v b="fab/$1" '$2 == b { print $1 }' <<< "$prs"; }
list() {
  local kind number title pr found=0
  while read -r kind number title; do
    [[ "$kind" == "$1" ]] || continue
    found=1
    pr=$(open_pr "$number")
    echo "  #$number $title${pr:+ (pull request #$pr)}"
  done <<< "$issues"
  ((found)) || echo "  none"
}
echo
echo "Open issues with the label fab, in the order that the fab takes them"
list fab
echo "Waiting for the owner"
list owner

# A run directory is named <UTC date>-<UTC time>-<issue>, and build.sh writes the exit status of the
# agent to the file status in it.
echo
echo "The last five builder runs, newest first"
runs=
if [[ -d "$home/runs" ]]; then
  runs=$(find "$home/runs" -mindepth 1 -maxdepth 1 -type d -regextype posix-extended \
    -regex '.*/[0-9]{8}-[0-9]{6}-[0-9]+' -printf '%f\n' | sort -r | awk 'NR <= 5')
fi
[[ -z "$runs" ]] && echo "  none"
while IFS=- read -r day time issue; do
  [[ -z "$day" ]] && continue
  status=$(cat "$home/runs/$day-$time-$issue/status" 2> /dev/null || echo unknown)
  echo "  issue #$issue at ${day:0:4}-${day:4:2}-${day:6:2} ${time:0:2}:${time:2:2}:${time:4:2} UTC: exit status $status"
done <<< "$runs"
