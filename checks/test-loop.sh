#!/usr/bin/env bash
# Tests factory/loop.sh in a temporary repository, with a tick that fails.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git init -q --bare "$tmp/origin.git"
git clone -q "$tmp/origin.git" "$tmp/repo" 2> /dev/null
mkdir "$tmp/repo/factory"
cp factory/loop.sh "$tmp/repo/factory/"
printf '#!/usr/bin/env bash\nexit 3\n' > "$tmp/repo/factory/tick.sh"
chmod +x "$tmp/repo/factory/tick.sh"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" -c user.name=test -c user.email=test@example.invalid -c core.hooksPath=/dev/null commit -qm test
git -C "$tmp/repo" push -q origin HEAD:main 2> /dev/null

# One tick, then the loop sleeps, and the time limit ends it.
out=$(FAB_HOME="$tmp/fab" FAB_INTERVAL=30 timeout 5 "$tmp/repo/factory/loop.sh" 2>&1)
if [[ "$out" != *"the tick failed with exit status 3"* ]]; then
  echo "FAIL: a failed tick is logged with its exit status: $out"
  exit 1
fi
