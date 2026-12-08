#!/usr/bin/env bash
# One step of the fab. It handles the open pull requests of the fab, and when none is in progress, it
# starts the oldest issue with the label fab. It runs the builder at most once.
# Usage: tick.sh. loop.sh runs it. See README.md.
#
# Environment: as for loop.sh and build.sh. The token of the builder comes from FAB_OAUTH_TOKEN, or
# from the file ~/.config/fab/env.
#   FAB_MAX_BUILDS  the most builder runs for one pull request. The default is 8.
set -euo pipefail
cd "$(dirname "$0")/.."
home=${FAB_HOME:-$HOME/.local/share/fab}
repo=$(gh repo view --json nameWithOwner --jq .nameWithOwner)
mkdir -p "$home/runs" "$home/state"
# Logs go to stderr, so that functions can print their results on stdout.
log() { echo "$(date -Is) $*" >&2; }

if [[ -z "${FAB_OAUTH_TOKEN:-}" && -f "$HOME/.config/fab/env" ]]; then
  # Read the value. Do not source the file: that runs whatever it contains.
  FAB_OAUTH_TOKEN=$(sed -n 's/^FAB_OAUTH_TOKEN=//p' "$HOME/.config/fab/env" | tail -1) \
    || { log "cannot read $HOME/.config/fab/env"; exit 1; }
fi
export FAB_OAUTH_TOKEN

# Sends an issue or a pull request to the owner. $1 is issue or pr, $2 the number, $3 the reason.
to_owner() {
  gh "$1" edit "$2" --add-label owner > /dev/null
  gh "$1" comment "$2" --body "The fab sent this to the owner: $3" > /dev/null
  log "$1 #$2 to the owner: $3"
}

# The task text of issue $1, for the prompt and for the goal of the pull request. A "## " heading in the
# issue would end the goal section, so headings move down one level.
task() {
  gh issue view "$1" --json number,title,body --jq '"Issue #\(.number): \(.title)\n\n\(.body)"' | sed 's/^## /### /'
}

# Writes the prompt for issue $2 to $1/prompt.md. $3 is extra text for a fix.
prompt() {
  cat > "$1/prompt.md" << PROMPT
You are the builder of a fab: a software factory that improves its own code. This checkout is the repository of the fab. Read AGENTS.md first, and obey it.

You have no GitHub credentials. Do not push, and do not open a pull request: code does that after you stop. Commit your work on the current branch, in small commits that each have one subject. Run checks/all.sh before you stop, and fix what it finds. Leave nothing uncommitted.

Your final message becomes your report in the pull request. Say what you did, what remains, and what you did not verify. If the task needs a decision by the owner, or you cannot do it, make no commits, and start your final message with "BLOCKED:". Then give one specific question, the options, and your recommendation.

## Task

$(task "$2")
$3
PROMPT
}

# Runs the builder in a new clone at branch $2 for issue $1, with extra prompt text $3. Prints the run
# directory.
build() {
  local run
  run="$home/runs/$(date -u +%Y%m%d-%H%M%S)-$1"
  mkdir -p "$run"
  git clone -q --no-tags "https://github.com/$repo" "$run/work"
  if git -C "$run/work" rev-parse -q --verify "origin/$2" > /dev/null; then
    git -C "$run/work" checkout -q -B "$2" "origin/$2"
  else
    git -C "$run/work" checkout -q -b "$2"
  fi
  prompt "$run" "$1" "$3"
  log "builder starts for issue #$1 in $run"
  local status=0
  factory/build.sh "$run/work" "$run" || status=$?
  log "builder ended with exit status $status"
  echo "$run"
}

# The final message of the builder in run $1, and its usage.
report() { jq -s -r 'map(select(.type == "result")) | last | .result // ""' "$1/transcript.jsonl" 2> /dev/null || true; }
usage() {
  jq -s -r 'map(select(.type == "result")) | last | if . == null then "unknown" else
    "\(.num_turns) turns, \((.duration_ms // 0) / 60000 | round) minutes, \((.total_cost_usd // 0) * 100 | round / 100) USD at API prices" end' \
    "$1/transcript.jsonl" 2> /dev/null || echo unknown
}

# Gets the commits of run $1 into this repository, and prints the commit. Prints nothing if there are none.
commits() {
  [[ -s "$1/out/change.bundle" ]] || return 0
  # The bundle needs the commit of the default branch that the clone had.
  git fetch -q origin
  git fetch -q --no-tags "$1/out/change.bundle" HEAD
  git rev-parse FETCH_HEAD
}

# The pull request body for issue $1, with the report of run $2.
body() {
  printf '## Goal\n\n%s\n\nCloses #%s\n\n## Report of the builder\n\n%s\n' "$(task "$1")" "$1" "$(report "$2" | sed 's/^## /### /')"
}

# Fixes pull request $1 for the gate step $2.
fix() {
  local pr=$1 step=$2 branch issue old extra run sha count
  branch=$(gh pr view "$pr" --json headRefName --jq .headRefName)
  issue=${branch#fab/}
  old=$(gh pr view "$pr" --json headRefOid --jq .headRefOid)
  count=$(($(cat "$home/state/pr-$pr" 2> /dev/null || echo 0) + 1))
  if ((count > ${FAB_MAX_BUILDS:-8})); then
    to_owner pr "$pr" "the builder ran ${FAB_MAX_BUILDS:-8} times, and the gate still asks for a fix ($step)."
    return
  fi
  echo "$count" > "$home/state/pr-$pr"
  case $step in
    fix-checks*)
      local id
      id=$(sed -n 's|.*/actions/runs/\([0-9]*\).*|\1|p' <<< "${step#fix-checks }")
      extra="
## Fix: the checks failed

The branch has an earlier version of this change, and CI checks failed on it. Fix the change. The end of the log of the failed steps:

\`\`\`text
$(gh run view "$id" --log-failed 2> /dev/null | tail -150 || echo "The log is not available.")
\`\`\`"
      ;;
    fix-review)
      extra="
## Fix: the review found defects

The branch has an earlier version of this change. An independent review found defects in it. Fix each blocking finding. If you do not agree with a finding, write your reason in the change, where a reader of the code sees it. You can leave findings that do not block, and name them in your report.

$(gh api --paginate "repos/$repo/issues/$pr/comments" \
        --jq '[.[] | select(.user.login == "github-actions[bot]" and (.body | startswith("<!-- fab-review: ")))] | last | .body')"
      ;;
    fix-conflict)
      extra="
## Fix: the change conflicts

The branch has an earlier version of this change, and it conflicts with origin/main. Rebase it onto origin/main, and resolve the conflicts so that the change still does what the task asks."
      ;;
  esac
  run=$(build "$issue" "$branch" "$extra")
  sha=$(commits "$run")
  if [[ -z "$sha" || "$sha" == "$old" ]]; then
    to_owner pr "$pr" "the builder made no new commits for the step $step. Its report:

$(report "$run")"
    return
  fi
  git push -q --force-with-lease="refs/heads/$branch:$old" origin "$sha:refs/heads/$branch"
  gh pr edit "$pr" --body "$(body "$issue" "$run")" > /dev/null
  gh pr comment "$pr" --body "Builder run $count for \`${step%% *}\`: $(usage "$run")." > /dev/null
  log "pushed ${sha:0:7} to pull request #$pr"
}

# Starts issue $1.
start() {
  local issue=$1 run sha message pr
  run=$(build "$issue" "fab/$issue" "")
  sha=$(commits "$run")
  message=$(report "$run")
  if [[ -z "$sha" ]]; then
    to_owner issue "$issue" "the builder made no commits. Its report:

${message:-No report. See the run directory $run on the host.}"
    return
  fi
  git push -q origin "$sha:refs/heads/fab/$issue"
  pr=$(gh pr create --base main --head "fab/$issue" --title "$(gh issue view "$issue" --json title --jq .title)" --body "$(body "$issue" "$run")")
  gh pr comment "$pr" --body "Builder run 1: $(usage "$run")." > /dev/null
  echo 1 > "$home/state/pr-${pr##*/}"
  log "opened $pr"
}

# The open pull requests of the fab: branches fab/<issue> in this repository.
prs=$(gh pr list --state open --json number,headRefName,isCrossRepository,labels \
  --jq '.[] | select((.headRefName | startswith("fab/")) and (.isCrossRepository | not)) | "\(.number) \(.headRefName) \([.labels[].name] | join(","))"')
in_progress=0
while read -r pr branch labels; do
  [[ -z "$pr" ]] && continue
  [[ ",$labels," == *,owner,* || ",$labels," == *,blocked,* ]] && continue
  step=$(factory/gate.sh "$pr")
  log "pull request #$pr ($branch): $step"
  case $step in
    merge) gh pr merge "$pr" --squash > /dev/null && log "merged #$pr" ;;
    owner*) to_owner pr "$pr" "${step#owner }." ;;
    wait*) in_progress=1 ;;
    fix-*)
      fix "$pr" "$step"
      exit 0
      ;;
  esac
done <<< "$prs"
((in_progress)) && exit 0

# The oldest open issue with the label fab, without the label owner, and without an open pull request.
taken=" $(cut -d' ' -f2 <<< "$prs" | sed -n 's|^fab/||p' | tr '\n' ' ') "
issue=$(gh issue list --state open --label fab --limit 100 --json number,labels \
  --jq '[.[] | select([.labels[].name] | index("owner") | not) | .number] | sort | .[]' |
  while read -r n; do if [[ "$taken" != *" $n "* ]]; then echo "$n"; fi; done | head -1)
if [[ -z "$issue" ]]; then
  log "no work"
  exit 0
fi
start "$issue"
