# Factory

[`loop.sh`](loop.sh) runs the fab on a host. It builds the newest code of the fab, runs `fab tick`, and then pauses, without end. It decides nothing: the tick and the gate are in the library, in [`src/`](../src).

## Run the fab

The host needs nix, `gh`, `claude`, and user namespaces for bubblewrap. The tick uses `gh` and `git` with a GitHub account of the fab, not the account of the owner, because GitHub does not let an account review its own pull request.

1. Clone the repository to the state directory: `git clone https://github.com/hamishmorgan/fab ~/.local/share/fab/repo`.
2. Make a token for the builder with `claude setup-token`. Put it in `~/.config/fab/env` as the line `FAB_OAUTH_TOKEN=<token>`, and make the file private with `chmod 600`.
3. Make a GitHub account for the fab. As the owner, invite it as a collaborator on the repository with the role Write, not Admin. As the account of the fab, accept the invitation.
4. As the account of the fab, make a classic personal access token with the scopes `public_repo` and `workflow`. Put it in `~/.config/fab/gh.env` as the line `GH_TOKEN=<token>`, and make the file private with `chmod 600`.
5. Make `git` get its credentials for GitHub from `gh`: `git config --global credential.https://github.com.helper '!gh auth git-credential'`. `gh` uses `GH_TOKEN` before its own login. The command needs no login, unlike `gh auth setup-git`.
6. Start the loop as a user service:

   ```sh
   systemd-run --user --unit fab --working-directory ~/.local/share/fab/repo \
     -p EnvironmentFile=$HOME/.config/fab/gh.env \
     nix develop --command factory/loop.sh
   ```

The sandbox of a builder gets a new environment, so the builder does not get `GH_TOKEN`.

The loop builds the command `fab` at `~/.local/share/fab/repo/target/release/fab`. Put that directory on `PATH`, and set `FAB_ACTOR=owner`. To give work to the fab, add a task: `fab task add --title "<title>" --body "<goal>"`. To see what the fab does, run `fab task list`, `fab decision list`, and `fab events`. To see it in a web browser, use [the UI](#run-the-ui). To answer a decision, run `fab decision answer <id> "<answer>"`. To approve a change to a protected path, approve its pull request on GitHub as `FAB_OWNER`. The log is in `journalctl --user -u fab`. Each task has a directory in `~/.local/share/fab/tasks/`, with the clone of the builder, and the prompt, the transcript, and the exit status of each run. To pause the fab, create `~/.local/share/fab/pause`. To stop it, run `systemctl --user stop fab`.

## Run the UI

`fab ui` serves web pages about the fab. Run it as a second user service, next to the loop, from the binary that the loop builds:

```sh
systemd-run --user --unit fab-ui -p Restart=on-failure \
  ~/.local/share/fab/repo/target/release/fab ui --repo hamishmorgan/fab
```

From another host, open an SSH tunnel to it, `ssh -N -L 7070:127.0.0.1:7070 <host>`, and open `http://localhost:7070/`.

The UI runs the newest code by itself. When the loop builds a new binary, the UI replaces its own process with the new binary, within a second, with the same arguments. So a merge that adds a version of the store needs no restart: until the next tick brings the store to the new version, each page names the version and the fix. To restart the UI by hand, for example after a change to its arguments, run `systemctl --user restart fab-ui`. To stop it, run `systemctl --user stop fab-ui`. The log is in `journalctl --user -u fab-ui`.
