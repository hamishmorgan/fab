#!/usr/bin/env bash
# Checks the format of the charter: each decision has a title, then the sections Value and Reason, in
# that order, and the index lists each decision once.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)/charter" || exit 1
fail=0
error() { echo "charter/$1: $2"; fail=1; }

for file in *.md; do
  [[ "$file" == README.md ]] && continue
  [[ "$(head -1 "$file")" == "# "* ]] || error "$file" "the first line is not a title"
  sections=$(grep '^## ' "$file" | tr '\n' '|')
  [[ "$sections" == "## Value|## Reason|" ]] || error "$file" "the sections are not Value, then Reason"
  count=$(grep -cxF -- "- [$(head -1 "$file" | sed "s/^# //")](${file})" README.md)
  ((count == 1)) || error "$file" "the index of README.md lists it $count times, not once"
done
while read -r link; do
  [[ -f "$link" ]] || error README.md "the link $link has no file"
done < <(grep -o '](\([^)]*\))' README.md | sed 's/^](\(.*\))$/\1/')
exit "$fail"
