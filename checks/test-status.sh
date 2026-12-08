#!/usr/bin/env bash
# Tests factory/status.sh with a fake gh that returns fixed data, and a fake directory of builder runs.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
cat > "$tmp/bin/gh" << 'GH'
#!/usr/bin/env bash
# Prints the fixed data for the call, through the --jq filter of the caller, so that the test tests it.
case "$1 $2" in
  "pr list") data='[{"number":12,"headRefName":"fab/5","isCrossRepository":false,"labels":[{"name":"owner"}]},
    {"number":13,"headRefName":"other","isCrossRepository":false,"labels":[]},
    {"number":14,"headRefName":"fab/9","isCrossRepository":true,"labels":[]}]' ;;
  "issue list") data='[{"number":9,"title":"Nine","labels":[{"name":"fab"}]},
    {"number":3,"title":"Three","labels":[{"name":"fab"},{"name":"owner"}]},
    {"number":5,"title":"Five","labels":[{"name":"fab"}]},
    {"number":4,"title":"Four","labels":[{"name":"fab"}]}]' ;;
  "pr view") data='{"state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","labels":[{"name":"owner"}],
    "statusCheckRollup":[],"commits":[{"committedDate":"2025-12-31T23:50:00Z"}]}' ;;
  *) echo "fake gh: unexpected call: $*" >&2; exit 1 ;;
esac
filter=.
while (($#)); do [[ "$1" == --jq ]] && filter=$2; shift; done
jq -r "$filter" <<< "$data"
GH
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH" FAB_HOME="$tmp/home" FAB_NOW=1767225600 # 2026-01-01T00:00:00Z

runs="$tmp/home/runs"
for run in 20261201-100000-2 20261202-100000-3 20261203-100000-4 20261204-100000-5 20261205-100000-6 20261206-100000-7; do
  mkdir -p "$runs/$run"
done
mkdir -p "$runs/notes"
echo 0 > "$runs/20261206-100000-7/status"
echo 124 > "$runs/20261204-100000-5/status"

want='Open pull requests of the fab
  #12 fab/5 labels: owner. Gate: owner the pull request has the label owner

Open issues with the label fab, in the order that the fab takes them
  #4 Four
  #5 Five (pull request #12)
  #9 Nine
Waiting for the owner
  #3 Three

The last five builder runs, newest first
  issue #7 at 2026-12-06 10:00:00 UTC: exit status 0
  issue #6 at 2026-12-05 10:00:00 UTC: exit status unknown
  issue #5 at 2026-12-04 10:00:00 UTC: exit status 124
  issue #4 at 2026-12-03 10:00:00 UTC: exit status unknown
  issue #3 at 2026-12-02 10:00:00 UTC: exit status unknown'

fail=0
got=$(factory/status.sh 2>&1)
if [[ "$got" != "$want" ]]; then
  echo "FAIL: the output differs:"
  diff <(echo "$want") <(echo "$got")
  fail=1
fi

rm -rf "$runs"
got=$(factory/status.sh 2>&1 | tail -2)
want='The last five builder runs, newest first
  none'
if [[ "$got" != "$want" ]]; then
  echo "FAIL: no runs: want '$want', got '$got'"
  fail=1
fi
exit "$fail"
