#!/usr/bin/env bash
# Decides the next step for one pull request of the fab. It changes nothing.
# Usage: gate.sh <pull request number>
#
# Prints one line, a step and a reason:
#   wait <reason>       the checks or the review have not finished
#   fix-checks <url>    the checks failed: the builder fixes the change
#   fix-review          the review has blocking findings: the builder fixes the change
#   fix-conflict        the change conflicts with the default branch: the builder rebases it
#   merge               the change can merge without the owner
#   owner <reason>      the change waits for the owner
#
# Environment:
#   FAB_STALE_MINUTES  the time after the last commit after which a missing result goes to the owner.
#                      The default is 60.
set -euo pipefail
cd "$(dirname "$0")/.."
pr=$1
now=${FAB_NOW:-$(date +%s)}
stale=$((${FAB_STALE_MINUTES:-60} * 60))

json=$(gh pr view "$pr" --json state,isDraft,mergeable,labels,statusCheckRollup,commits)
get() { jq -r "$1" <<< "$json"; }

[[ "$(get .state)" == OPEN ]] || { echo "owner the pull request is not open"; exit 0; }
labels=" $(get '[.labels[].name] | join(" ")') "
for label in blocked owner; do
  [[ "$labels" == *" $label "* ]] && { echo "owner the pull request has the label $label"; exit 0; }
done
[[ "$(get .isDraft)" == true ]] && { echo "owner the pull request is a draft"; exit 0; }

age=$((now - $(date -d "$(get '.commits | last | .committedDate')" +%s)))
checks=$(get '[.statusCheckRollup[] | select(.__typename == "CheckRun" and .name == "Checks")] | last
  | if . == null then "none" elif .status != "COMPLETED" then "pending" else (.conclusion | ascii_downcase) end')
checks_url=$(get '[.statusCheckRollup[] | select(.__typename == "CheckRun" and .name == "Checks")] | last | .detailsUrl // ""')
review=$(get '[.statusCheckRollup[] | select(.__typename == "StatusContext" and .context == "Review")] | last
  | if . == null then "none" else (.state | ascii_downcase) end')

if [[ "$(get .mergeable)" == CONFLICTING ]]; then echo fix-conflict; exit 0; fi
case $checks in
  none | pending)
    if ((age > stale)); then echo "owner the checks did not finish"; else echo "wait checks"; fi
    exit 0
    ;;
  success) ;;
  *) echo "fix-checks $checks_url"; exit 0 ;;
esac
case $review in
  none | pending)
    if ((age > stale)); then echo "owner the review did not finish"; else echo "wait review"; fi
    exit 0
    ;;
  success) ;;
  failure) echo fix-review; exit 0 ;;
  *) echo "owner the review ended with $review"; exit 0 ;;
esac

# A rename counts at its old path and at its new path.
level=$(gh api --paginate "repos/{owner}/{repo}/pulls/$pr/files" --jq '.[] | .filename, (.previous_filename // empty)' |
  factory/trust.sh trust)
if [[ "$level" != standard ]]; then echo "owner the change has paths at the trust level $level"; exit 0; fi
if [[ "$(get .mergeable)" != MERGEABLE ]]; then echo "wait mergeable"; exit 0; fi
echo merge
