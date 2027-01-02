# Factory

[`loop.sh`](loop.sh) runs the fab on a host.
It builds the newest code of the fab, runs `fab tick`, and then pauses, without end.
It decides nothing: the tick and the gate are in the library, in [`src/`](../src).

[`fab.service`](fab.service) runs the loop, and [`fab-ui.service`](fab-ui.service) runs [the UI](#run-the-ui).
They are systemd user units: each service starts when the host starts, and starts again when it fails.

## Run the fab

The host needs nix, `gh`, `claude`, systemd, and user namespaces for bubblewrap.
The tick uses `gh` and `git` with a GitHub account of the fab, not the account of the owner, because GitHub does not let an account review its own pull request.

1. Clone the repository to the state directory: `git clone https://github.com/hamishmorgan/fab ~/.local/share/fab/repo`.
2. Make a token for the builder with `claude setup-token`.
   Put it in `~/.config/fab/env` as the line `FAB_OAUTH_TOKEN=<token>`, and make the file private with `chmod 600`.
3. Make a GitHub account for the fab.
   As the owner, invite it as a collaborator on the repository with the role Write, not Admin.
   As the account of the fab, accept the invitation.
4. As the account of the fab, make a classic personal access token with the scopes `public_repo` and `workflow`.
   Put it in `~/.config/fab/gh.env` as the line `GH_TOKEN=<token>`, and make the file private with `chmod 600`.
5. Make `git` get its credentials for GitHub from `gh`: `git config --global credential.https://github.com.helper '!gh auth git-credential'`.
   `gh` uses `GH_TOKEN` before its own login.
   The command needs no login, unlike `gh auth setup-git`.
6. Let the user services start when the host starts, without a login: `loginctl enable-linger`.
7. Install the loop as a user service, and start it:

   ```sh
   systemctl --user enable --now ~/.local/share/fab/repo/factory/fab.service
   ```

The service gets `GH_TOKEN` from `~/.config/fab/gh.env`.
The sandbox of a builder gets a new environment, so the builder does not get `GH_TOKEN`.

`systemctl --user enable` links the unit file from the clone, and the loop checks out the newest code in the clone, so the link always gives the newest unit file.
A changed unit file takes effect after `systemctl --user daemon-reload` and a restart of its service.

The loop builds the command `fab` at `~/.local/share/fab/repo/target/release/fab`.
Put that directory on `PATH`, and set `FAB_ACTOR=owner`.
To give work to the fab, add a task: `fab task add --title "<title>" --body "<goal>"`.
To see whether the loop runs, run `fab status`.
To see what the fab does, run `fab task list`, `fab decision list`, and `fab events`.
To see it in a web browser, use [the UI](#run-the-ui).
To answer a decision, run `fab decision answer <id> "<answer>"`, or use the form on its page in the UI, after you log in at `/login` with the user name `owner` and the key in `~/.local/share/fab/ui-key`.
To approve a change to a protected path, approve its pull request on GitHub as `FAB_OWNER`.
The log is in `journalctl --user -u fab`.
Each task has a directory in `~/.local/share/fab/tasks/`, with the clone of the builder, and the prompt, the transcript, and the exit status of each run.
To pause the fab, create `~/.local/share/fab/pause`.
To stop it, run `systemctl --user stop fab`.
To stop it and keep it stopped after the host starts again, run `systemctl --user disable --now fab`.
To end one run while the loop runs, end the process whose id is in the file `pid` of the run: `kill $(cat ~/.local/share/fab/tasks/<task>/runs/<run>/pid)`.
To end all runs, stop their scopes, as the next paragraph says.
The tick resumes a run that ends in either way, as [How it works](../docs/how-it-works.md) says, so to keep a run ended, drop its task first: the tick starts no run of a dropped task.
A pause only delays the resume.

A stop or a restart of `fab.service` does not end the runs of builders: each run has its own scope, `fab-run-<task>-<run>-<random>.scope`, outside the cgroup of the service, and the next tick finds the runs again.
To end all runs, run `systemctl --user stop 'fab-run-*.scope'`.
The tick resumes each run that this ends, as the paragraph above says, so to keep the runs ended, drop their tasks first.
On a host with no systemd user manager, the tick starts each run with no scope.

## Add a project

The tick works on the repository of the project of each task, as [`docs/projects.md`](../docs/projects.md) says.
To add a project, first prepare its repository on GitHub: invite the account of the fab as a collaborator with the role Write, and give the repository what `docs/projects.md` says that it needs, with a ruleset on its default branch that requires the checks.
Then add the project with `fab project add --name <name> --repository <owner>/<name>`, and its tasks with `fab task add --project <name>`.
The next tick with an open task of the project makes its mirror in `~/.local/share/fab/mirrors/`.

## Run the UI

`fab ui` serves web pages about the fab.
Run it as a second user service, next to the loop, from the binary that the loop builds:

```sh
systemctl --user enable --now ~/.local/share/fab/repo/factory/fab-ui.service
```

From another host, open an SSH tunnel to it, `ssh -N -L 7070:127.0.0.1:7070 <host>`, and open `http://localhost:7070/`.

The UI runs the newest code by itself.
When the loop builds a new binary, the UI replaces its own process with the new binary, within a second, with the same arguments.
So a merge that adds a version of the store needs no restart: until the next tick brings the store to the new version, each page names the version and the fix.
To restart the UI by hand, run `systemctl --user restart fab-ui`.
Its arguments are in [`fab-ui.service`](fab-ui.service), which takes effect as each changed unit file does.
To stop it, run `systemctl --user stop fab-ui`.
The log is in `journalctl --user -u fab-ui`.
