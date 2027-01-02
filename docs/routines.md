# Routines

A routine is a template for a task that the fab adds by itself.
It has a title and a body, which each task that it adds gets, and one trigger:

- A schedule: the routine fires every interval, given in a short form such as `30m`, `6h`, or `1d`.
  A new schedule fires in the next tick.
  A schedule that was missed, for example while the fab was paused, fires once, and its next interval counts from that fire.
- An event: the routine fires once for each new event of a kind in the store, for example `pr.merged`, at most once in each tick.
  It does not fire for the events from before it was added.
  The events that come while its last task is open wait, and fire one by one after that task is done.

The tick fires the routines at the time of the tick.
A routine does not add a task while the last task that it added is open, so its tasks do not pile up.
A task from a routine is a normal task, with the id of its routine in `routine`.

The owner and overseers manage routines with the command `fab`.
A builder cannot: it only adds tasks.

```sh
fab routine add --title "Check the dependencies" --body "Update the dependencies that are out of date." --every 1d
fab routine add --title "Assess the merged change" --event pr.merged
fab routine list
fab routine show 1     # the routine and the tasks that it added
fab routine stop 1     # it does not fire until it starts again
fab routine start 1    # an event trigger skips the events from while it was stopped
```

cron or a systemd timer could add tasks on a schedule.
The fab does not use them, because a routine also fires on events in the store, adds no task while its last task is open, and uses the time of the tick, so that tests control it.
