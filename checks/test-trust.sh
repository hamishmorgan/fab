#!/usr/bin/env bash
# Tests factory/trust.sh against a small trust record.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
record=$(mktemp)
trap 'rm -f "$record"' EXIT
printf '%s\n' '# A comment' 'charter/*   protected' 'review/*  protected' 'docs/*  standard' '' > "$record"

fail=0
expect() {
  local want=$1 got
  shift
  got=$(printf '%s\n' "$@" | factory/trust.sh "$record" 2>&1)
  if [[ "$got" != "$want" ]]; then
    echo "FAIL: paths [$*]: want '$want', got '$got'"
    fail=1
  fi
}
expect standard README.md
expect protected charter/purpose.md
expect protected charter/a/b.md
expect standard docs/x.md
expect protected docs/x.md review/review.sh
expect protected review/review.sh docs/x.md
expect protected README.md charter/README.md
expect standard
expect standard xcharter/a.md
# A pattern is not a regular expression or a prefix.
expect standard charter
exit "$fail"
