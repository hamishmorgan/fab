# Queue work with after

A task can wait for other tasks.
The tick takes no step for a task while a task that it waits for is open: it starts no run for it, and merges nothing for it.
A task that waits takes no slot.
A task that is done or dropped no longer blocks.

- `fab task add --title <title> --after 6,7` adds a task that waits for tasks 6 and 7.
- `fab task wait <id> --after <ids>` makes an open task wait for more tasks, and `fab task unwait <id> --after <ids>` ends waits.
- A wait can name only a task that exists.
  The store refuses a wait of a task for itself, and a wait that makes a cycle.
- `fab task list` and `fab task show` give the waits of each task in `after`, and `waiting` is true for an open task that waits for an open task.
  The UI shows what each waiting task waits for.
- A builder orders its subtasks in `$FAB_OUT/tasks.json`: an entry waits for existing tasks with `"after": [<id>, ...]`, and for earlier entries with `"after_entries": [<position>, ...]`, where the first entry is 1.
  The tick gives each entry the id of the task that it adds.
  The tick adds no task of a run whose entries wait for a task that does not exist or for an entry that is not earlier, and resumes the builder with the reason.
  A subtask starts at once from the default branch, without the commits of its parent, so the first prompt of a builder, except a builder of an assessment, tells it to make a subtask wait for its task when the subtask builds on or changes the code of that task.
- A builder makes its own task wait with `$FAB_OUT/wait.json`: `{"after": [<id>, ...], "reason": "..."}`, for example when its task builds on the unmerged branch of another task.
  The tick adds the waits, as `fab task wait` does, as the actor of the builder, and resumes the session once when the task no longer waits.
  The tick refuses a wait for a task that does not exist, or for the task itself, and resumes the builder with the reason.
  It adds the waits only after the push, so a run that the tick refuses leaves no waits.
  A wait that makes a cycle is an error of the tick.

Each wait records an event: `task.added` gives the waits of a new task, and `task.waited` and `task.unwaited` give each change.
