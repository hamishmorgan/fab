# The status of the fab

A tick that has nothing to do records no event, so the events do not show that the loop runs.
Instead, `fab tick` writes the time of its end, and its error if it failed, to the file `state/last-tick` in `$FAB_HOME`, which each tick replaces.
The file is outside the store, so a tick changes no record of the store only to say that it ran.
The error in the file has no token of the agent.

`fab status` shows the file, with the time of the end of the last tick in `tick.at`, its error in `tick.error`, and `stale` when no tick ended in the last 10 minutes.
From the events, it also gives in `limited_until` the time until which the tick starts no runs because of the usage limit.
It gives in `limits` the newest state of each [usage limit](limits.md).
`fab status` only reads, so it works in the sandbox of a builder too, where it shows the state at the start of the run.

`fab status` also gives the summary for the owner.
In `waits`, it gives each thing that only the owner can move, with its reason, what the owner must do in `action`, and the command or the link that does it: a stale loop, a tick that failed, the pause at the usage limit, each open decision, and each pull request of an open task that waits for the approval of the owner on its newest commit.
In `happening`, it gives the running runs, the pull requests whose checks or review have no result yet in `checking`, the pull requests that the gate merges in `merging`, the number of open tasks that wait for open tasks in `waiting_tasks`, and in `assessments` the open assessment of each objective, or when its schedule fires next.
The summary gives the state of each pull request that the tick recorded, and does not read GitHub.
So it lists only the pull requests of tasks: it does not list an open pull request that no task owns, such as a pull request of an overseer to `charter/`.

The overview of [the UI](ui.md) shows the summary first, in the sections "Waits for you" and "Happening now", each with "Nothing." when it is empty.
Then it shows the status, with a warning for each problem in it.
