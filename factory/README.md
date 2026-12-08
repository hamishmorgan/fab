# Factory

The components that run the fab on a host.

| Component | Job | Does not |
| --- | --- | --- |
| [`loop.sh`](loop.sh) | Gets the newest code of the fab, and runs a tick, then pauses, without end. | Decide anything. |
| [`tick.sh`](tick.sh) | Acts on the open pull requests of the fab, and starts the oldest issue with the label `fab` when no pull request is in progress. Pushes, opens pull requests, and merges. | Decide whether a change merges. |
| [`gate.sh`](gate.sh) | Decides the next step for one pull request: wait, fix, merge, or send to the owner. | Change anything. |
| [`trust.sh`](trust.sh) | Gives the trust level of a list of paths, from the trust record. | Decide what each level allows. |
| [`build.sh`](build.sh) | Runs the builder agent in a sandbox with no GitHub credentials, and gives its commits as a bundle. | Push, or read GitHub. |

One pull request is in progress at a time. A pull request with the label `owner` or `blocked` waits for the owner, and does not stop other work.

## Run the fab

The host needs nix, `gh` with a login that can push to the repository, and `claude`.

1. Clone the repository to the state directory: `git clone https://github.com/hamishmorgan/fab ~/.local/share/fab/repo`.
2. Make a token for the builder with `claude setup-token`. Put it in `~/.config/fab/env` as the line `FAB_OAUTH_TOKEN=<token>`, and make the file private with `chmod 600`.
3. Start the loop as a user service:

   ```sh
   systemd-run --user --unit fab --property SyslogIdentifier=fab \
     --working-directory ~/.local/share/fab/repo --setenv PATH="$PATH" \
     nix develop --command factory/loop.sh
   ```

The log is in `journalctl --user -t fab`. Do not use `-u fab`: it misses lines from short-lived processes. Each builder run has a directory in `~/.local/share/fab/runs/`, with the prompt, the transcript, and the clone. To pause the fab, create `~/.local/share/fab/pause`. To stop it, run `systemctl --user stop fab`.
