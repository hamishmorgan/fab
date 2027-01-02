# The status of the fab

A tick that has nothing to do records no event, so the events do not show that the loop runs.
Instead, `fab tick` writes the time of its end, and its error if it failed, to the file `state/last-tick` in `$FAB_HOME`, which each tick replaces.
The file is outside the store, so a tick changes no record of the store only to say that it ran.
The error in the file has no token of the agent.

`fab status` shows the file, with the time of the end of the last tick in `tick.at`, its error in `tick.error`, and `stale` when no tick ended in the last 10 minutes.
From the events, it also gives in `limited_until` the time until which the tick starts no runs because of the usage limit.
It gives in `limits` the newest state of each [usage limit](limits.md).
`fab status` only reads, so it works in the sandbox of a builder too, where it shows the state at the start of the run.

The overview of [the UI](ui.md) shows the status first, with a warning for each problem in it.
