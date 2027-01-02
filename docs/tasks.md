# Tasks

A task is open, done, or dropped.
Done means that its work happened, and dropped means that nobody needs its work, for example because its plan changed, or another task does its work.
The tick starts only open tasks.
The owner and overseers change tasks with the command `fab`.
A builder cannot edit or drop a task: it only adds tasks.

```sh
fab task add --title "Write the store" --body "Use SQLite."
fab task list --state all    # open, done, dropped, or all; open by default
fab task edit 1 --title "Write the store in SQLite"    # an open task; --body too
fab task drop 1 --reason "Task 3 does its work."
fab task done 2
```

The event of an edit keeps the old and the new text, and the event of a drop keeps the reason.
`fab task list` and `fab task show` give the role of each task, `assessor` for a task from a routine of an objective and `builder` for the others, and the actor who added it, as the UI does.
Nobody needs the answers of a dropped task, so a drop closes the open decisions of the task: each gets the answer `Closed: task <id> was dropped: <reason>`, and the event `decision.closed`, and no builder gets the answer.
