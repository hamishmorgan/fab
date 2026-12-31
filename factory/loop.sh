#!/usr/bin/env bash
# Runs the fab: one tick, then a pause, without end. Each tick builds and runs the newest code from
# the default branch, so a merged change to the fab takes effect at the next tick.
# Usage: loop.sh. See README.md.
#
# Environment:
#   FAB_HOME      the state of the fab on this host. The default is ~/.local/share/fab.
#   FAB_REPO      the repository of the fab. The default is hamishmorgan/fab.
#   FAB_INTERVAL  the pause between ticks, in seconds. The default is 60.
# `fab tick --help` gives the other variables.
# If the file $FAB_HOME/pause exists, the loop does no ticks until an overseer deletes it.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
home=${FAB_HOME:-$HOME/.local/share/fab}
mkdir -p "$home"
while true; do
  if [[ -e "$home/pause" ]]; then
    echo "$(date -Is) paused: $home/pause exists"
  elif ! git fetch -q origin; then
    echo "$(date -Is) could not fetch the newest code"
  elif ! git checkout -q -f --detach origin/main; then
    echo "$(date -Is) could not check out the newest code"
  elif ! cargo build -q --release --locked; then
    echo "$(date -Is) could not build the newest code"
  else
    target/release/fab tick --repo "${FAB_REPO:-hamishmorgan/fab}" \
      || echo "$(date -Is) the tick failed with exit status $?"
  fi
  sleep "${FAB_INTERVAL:-60}"
done
