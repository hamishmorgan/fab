# The command `fab`

The command `fab` controls the store: one SQLite file with the projects, the tasks, the routines, the objectives, the decisions, and the events of the fab.
Each change records an event with its actor, and the store refuses to change or delete an event.
Each command prints JSON.
The builder needs the token of the agent in `FAB_OAUTH_TOKEN`, or in `~/.config/fab/env`.
Run `cargo run -- --help` for the commands.
The store is `store.db` in `$FAB_HOME`, which is `~/.local/share/fab` by default.
Each command that changes the store, other than `fab tick`, needs an actor: set `FAB_ACTOR` or `--actor` to name who runs it, for example `owner`, or the name of an overseer agent.
Only the actor `owner` answers a decision and drops a task, also a task that a retire of an objective drops.
The actor is a name, not a proof, so this refusal stops a mistake, as the refusal to change an event does, but not an agent that sets `FAB_ACTOR=owner`, and no answer in the store approves a change to a protected path.
Only a review on GitHub by the account of the owner (`FAB_OWNER`, by default the owner of the repository of the fab) approves it, for the commit that it reviews.
GitHub does not let an account review its own pull request, so the fab needs a GitHub account of its own: while it uses the account of the owner, a protected change waits.
`fab tick` records its own changes as the actor `fab`, the tasks, decisions, and assessments that a builder writes as the actor `builder/task-<id>`, and the tasks of a routine as the actor `routine/<id>`.
`fab tick` does not run the checks or the review, which CI runs, and does not repeat: the loop runs it again.
`fab status` shows whether the loop runs, as [the status of the fab](status.md) says.

The command `fab` reads each record that the UI shows.
These commands only read, so they work in a read-only fab too:

```sh
fab task show 1              # the task, its decisions, its session, its runs, the state and the review of its pull request, and its acceptance
fab run list --task 1        # the runs, oldest first: all runs, or the runs of one task
fab run show 3 --prompt --transcript   # the reason, the times, the exit status, the usage, the report, and the files
fab decision show 2          # the decision, who asked it, who answered it, and the run before it
fab events --subject task/1  # the events, oldest first
fab limits                   # the newest state of each usage limit, and the run that read it
```

The session of a task gives the agent session, the pull request, the commit that the builder last got feedback about, and the commit that the tick last asked the owner about.
`fab run show` removes the token of the agent from the prompt and the transcript, as the UI does, so it needs the token, as the tick does.
A read-only fab needs no token, because the view of a builder has no token.
