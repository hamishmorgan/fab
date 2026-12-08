#!/usr/bin/env bash
# Tests factory/tick.sh with a fake gh. No builder runs.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
tmp=$(mktemp -d)
trap 'chmod -R u+rwx "$tmp"; rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/home/.config/fab"
cat > "$tmp/bin/gh" << 'GH'
#!/usr/bin/env bash
case "$1 $2" in
  "repo view") echo owner/fab ;;
  # Pull request 6 for issue 5 waits for the owner, so the gate does not run.
  "pr list") echo "6 fab/5 owner" ;;
  "issue list") echo 5 ;;
  *) echo "fake gh: unexpected call: $*" >&2; exit 1 ;;
esac
GH
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH" HOME="$tmp/home" FAB_HOME="$tmp/fab"

fail() {
  echo "FAIL: $1"
  failed=1
}
failed=0

# A token file that cannot be read ends the tick with a message. Root reads any file, so skip as root.
if ((EUID != 0)); then
  echo FAB_OAUTH_TOKEN=x > "$HOME/.config/fab/env"
  chmod 000 "$HOME/.config/fab/env"
  out=$(factory/tick.sh 2>&1) && fail "an unreadable token file does not end the tick with an error"
  [[ "$out" == *"cannot read $HOME/.config/fab/env"* ]] || fail "the log does not name the unreadable token file: $out"
  chmod 600 "$HOME/.config/fab/env"
fi

# When each issue has a pull request, the tick has no work, and succeeds.
out=$(FAB_OAUTH_TOKEN=x factory/tick.sh 2>&1) || fail "each issue taken: the tick fails: $out"
[[ "$out" == *"no work"* ]] || fail "each issue taken: the tick does not log no work: $out"
exit "$failed"
