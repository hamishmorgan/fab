#!/usr/bin/env bash
# Prints the trust level of a change: the highest level of its paths. See charter/trust-levels.md.
# Usage: trust.sh <trust record> < paths, one on each line
set -euo pipefail
record=$1
levels=(standard protected)
rank() {
  local i
  for i in "${!levels[@]}"; do [[ "${levels[$i]}" == "$1" ]] && { echo "$i"; return; }; done
  echo "Unknown trust level in $record: $1" >&2
  exit 2
}

patterns=() ranks=()
while read -r pattern level _; do
  [[ -z "$pattern" || "$pattern" == \#* ]] && continue
  patterns+=("$pattern")
  ranks+=("$(rank "$level")")
done < "$record"

highest=0
while IFS= read -r path; do
  [[ -z "$path" ]] && continue
  for i in "${!patterns[@]}"; do
    # The pattern is not quoted, so that it matches as a glob.
    # shellcheck disable=SC2053
    if [[ "$path" == ${patterns[$i]} ]] && ((ranks[i] > highest)); then highest=${ranks[$i]}; fi
  done
done
echo "${levels[$highest]}"
