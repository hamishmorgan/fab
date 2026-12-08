#!/usr/bin/env bash
# Tests factory/gate.sh with a fake gh that returns fixed pull request data.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
bin=$(mktemp -d)
trap 'rm -rf "$bin"' EXIT
cat > "$bin/gh" << 'GH'
#!/usr/bin/env bash
case "$1 $2" in
  "pr view") printf '%s\n' "$FAKE_PR" ;;
  # The filter of the caller, so that the test tests it.
  "api --paginate") printf '%s\n' "$FAKE_FILES" | jq -r "$5" ;;
  *) echo "fake gh: unexpected call: $*" >&2; exit 1 ;;
esac
GH
chmod +x "$bin/gh"
export PATH="$bin:$PATH" FAB_NOW=1767225600 # 2026-01-01T00:00:00Z

fail=0
# pr <mergeable> <checks: none|pending|success|failure> <review: none|pending|success|failure|error> [label] [commit date]
pr() {
  local checks='[]' review='[]'
  case $2 in
    none) ;;
    pending) checks='[{"__typename":"CheckRun","name":"Checks","status":"IN_PROGRESS","conclusion":"","detailsUrl":"u"}]' ;;
    *) checks="[{\"__typename\":\"CheckRun\",\"name\":\"Checks\",\"status\":\"COMPLETED\",\"conclusion\":\"${2^^}\",\"detailsUrl\":\"https://x/run\"}]" ;;
  esac
  [[ $3 != none ]] && review="[{\"__typename\":\"StatusContext\",\"context\":\"Review\",\"state\":\"${3^^}\"}]"
  jq -n --arg m "$1" --argjson c "$checks" --argjson r "$review" --arg l "${4:-}" --arg d "${5:-2025-12-31T23:50:00Z}" \
    '{state:"OPEN",isDraft:false,mergeable:$m,labels:(if $l == "" then [] else [{name:$l}] end),
      statusCheckRollup:($c + $r),commits:[{committedDate:$d}]}'
}
expect() {
  local want=$1 got
  got=$(factory/gate.sh 7 2>&1)
  if [[ "$got" != "$want" ]]; then
    echo "FAIL: $2: want '$want', got '$got'"
    fail=1
  fi
}
export FAKE_FILES='[{"filename":"factory/loop.sh"}]'

FAKE_PR=$(pr MERGEABLE success success) expect merge "clean"
FAKE_PR=$(pr UNKNOWN success success) expect "wait mergeable" "mergeable not known"
FAKE_PR=$(pr CONFLICTING success success) expect fix-conflict "conflict"
FAKE_PR=$(pr MERGEABLE pending none) expect "wait checks" "checks running"
FAKE_PR=$(pr MERGEABLE none none "" 2025-12-31T22:00:00Z) expect "owner the checks did not finish" "no checks after a long time"
FAKE_PR=$(pr MERGEABLE failure none) expect "fix-checks https://x/run" "checks failed"
FAKE_PR=$(pr MERGEABLE success pending) expect "wait review" "review running"
FAKE_PR=$(pr MERGEABLE success none "" 2025-12-31T22:00:00Z) expect "owner the review did not finish" "no review after a long time"
FAKE_PR=$(pr MERGEABLE success failure) expect fix-review "blocking findings"
FAKE_PR=$(pr MERGEABLE success error) expect "owner the review ended with error" "review error"
FAKE_PR=$(pr MERGEABLE success success blocked) expect "owner the pull request has the label blocked" "blocked"
FAKE_PR=$(pr MERGEABLE success success owner) expect "owner the pull request has the label owner" "owner"
FAKE_FILES='[{"filename":"charter/purpose.md"}]' FAKE_PR=$(pr MERGEABLE success success) \
  expect "owner the change has paths at the trust level protected" "protected path"
FAKE_FILES='[{"filename":"docs/a.md","previous_filename":"trust"}]' FAKE_PR=$(pr MERGEABLE success success) \
  expect "owner the change has paths at the trust level protected" "rename of a protected path"
exit "$fail"
