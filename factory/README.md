# Factory

[`loop.sh`](loop.sh) runs the fab on a host. It builds the newest code of the fab, runs `fab tick`, and then pauses, without end. It decides nothing: the tick and the gate are in the library, in [`src/`](../src).

## Run the fab

The host needs nix, `gh` with a login that can push to the repository, `claude`, and user namespaces for bubblewrap.

1. Clone the repository to the state directory: `git clone https://github.com/hamishmorgan/fab ~/.local/share/fab/repo`.
2. Make a token for the builder with `claude setup-token`. Put it in `~/.config/fab/env` as the line `FAB_OAUTH_TOKEN=<token>`, and make the file private with `chmod 600`.
3. Start the loop as a user service:

   ```sh
   systemd-run --user --unit fab --working-directory ~/.local/share/fab/repo \
     nix develop --command factory/loop.sh
   ```

The loop builds the command `fab` at `~/.local/share/fab/repo/target/release/fab`. The owner sets `FAB_ACTOR=owner` in the shell, and an overseer agent sets its own name. To give work to the fab, add a task: `fab task add --title "<title>" --body "<goal>"`. To see what the fab does, run `fab task list`, `fab decision list`, and `fab events`. To answer a decision, run `fab decision answer <id> "<answer>"`. To approve a change to a protected path, approve its pull request on GitHub as `FAB_OWNER`. The log is in `journalctl --user -u fab`. Each task has a directory in `~/.local/share/fab/tasks/`, with the clone of the builder, and the prompt, the transcript, and the exit status of each run. To pause the fab, create `~/.local/share/fab/pause`. To stop it, run `systemctl --user stop fab`.
