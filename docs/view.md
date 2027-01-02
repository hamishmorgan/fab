# The view of a run

A builder reads the history of the fab, and cannot change it.
Before each run, the tick makes the view of the run: a copy of the store, which the backup API of SQLite makes as one read, a copy of `state/last-tick`, and a copy of the runs of all tasks, in `tasks/<task>/runs/<run>`, with the token of the agent removed from the copy of the store and from each other file.
The view has no symbolic links, and no output directory of a run that has not ended.
The sandbox hides the home of the fab, and shows the view read-only as `$FAB_HOME`, with the command `fab` of the tick on PATH.
There, `FAB_READ_ONLY` is set, so `fab` opens the copy read-only, and refuses each command that changes the store, with an error that says that a builder adds tasks and decisions through `$FAB_OUT/tasks.json` and `$FAB_OUT/decision.json`.
The run removes its view when it ends.
So the view gives a builder no new way to write: the tick adds the tasks and decisions of a builder only from `$FAB_OUT`.
