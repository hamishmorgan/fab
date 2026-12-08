#!/usr/bin/env bash
# Runs the builder agent in a sandbox, on one checkout of the repository.
# Usage: build.sh <checkout> <run directory>
#
# The prompt is <run directory>/prompt.md. The script writes the transcript of the agent to
# <run directory>/transcript.jsonl, and the new commits, from the default branch to HEAD, to
# <run directory>/out/change.bundle. If the agent made no commits, there is no bundle.
# Exit status: the exit status of the agent. 124 is the time limit. The script also writes it to
# <run directory>/status.
#
# The sandbox makes the host read-only, and hides the home directories and the runtime directories of
# users, where keys, tokens, and agent sockets are. Only the checkout, the home of the agent, the output
# directory, and a private /tmp are writable. The agent gets no GitHub credentials. The network is open.
#
# Environment:
#   FAB_OAUTH_TOKEN   the subscription token of the agent, from `claude setup-token`. Required.
#   FAB_BUILD_MODEL   the model. The default is claude-opus-5-5.
#   FAB_BUILD_TIMEOUT the time limit, as for timeout(1). The default is 60m.
set -euo pipefail
work=$(realpath "$1")
run=$(realpath "$2")
: "${FAB_OAUTH_TOKEN:?FAB_OAUTH_TOKEN is not set}"
mkdir -p "$run/home" "$run/out"
printf '[user]\n\tname = fab\n\temail = fab@users.noreply.github.com\n' > "$run/home/.gitconfig"

# The agent program can be in a home directory, which the sandbox hides. Use its real path, and make
# the directory of its package visible.
agent=$(readlink -f "$(command -v claude)")
package=$(dirname "$(dirname "$agent")")

status=0
# The variables in the inner script expand in the inner shell.
# shellcheck disable=SC2016
env -i PATH="$PATH" HOME="$run/home" TERM=dumb LANG="${LANG:-C.UTF-8}" GIT_CONFIG_NOSYSTEM=1 \
  CLAUDE_CONFIG_DIR="$run/home/.claude" CLAUDE_CODE_OAUTH_TOKEN="$FAB_OAUTH_TOKEN" \
  bwrap --ro-bind / / --dev /dev --proc /proc --tmpfs /tmp --tmpfs /home --tmpfs /run/user \
  --ro-bind "$package" "$package" --bind "$work" "$work" --bind "$run/home" "$run/home" \
  --bind "$run/out" "$run/out" --ro-bind "$run/prompt.md" "$run/prompt.md" \
  --chdir "$work" --die-with-parent --unshare-pid \
  bash -c '
    timeout "$1" "$2" -p --output-format stream-json --verbose --permission-mode bypassPermissions \
      --strict-mcp-config --model "$3" < "$4"
    status=$?
    # The bundle has the new commits. The loop reads it as data, and runs nothing from the checkout.
    git -c core.hooksPath=/dev/null -c core.fsmonitor=false bundle create -q "$5/change.bundle" HEAD --not origin/main \
      2> /dev/null || rm -f "$5/change.bundle"
    exit "$status"
  ' build "${FAB_BUILD_TIMEOUT:-60m}" "$agent" "${FAB_BUILD_MODEL:-claude-opus-5-5}" "$run/prompt.md" "$run/out" \
  > "$run/transcript.jsonl" 2> "$run/agent.err" || status=$?
echo "$status" > "$run/status"
exit "$status"
