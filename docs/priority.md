# Priority

Each task has a priority, a whole number.
The tick takes the next step for the open tasks in the order of their priority: a higher number goes first, and tasks of the same priority go in the order of their ids, the oldest first.
So a task with a higher priority gets a free slot first, and, of the changes that are ready to merge in the same tick, merges first.
A higher number is first, so that "a higher priority" means what it says.
The default, 0, lets a task go before or after the default tasks with no change to them.

- `fab task add --priority <n>` gives a new task a priority.
  A task without one gets the priority of its parent, so a subtask of a builder goes with its task, or the default, 0, for example a task of a routine.
- `fab task priority <id> <n>` gives an open task a new priority, and records the event `task.prioritized` with the old and the new priority.
  The owner and overseers change priorities.
  A builder cannot: it only adds tasks.
- `fab task list` gives the tasks in this order.
  It and `fab task show` give the priority of each task in `priority`.
- The UI gives the priority of each task.
  The overview shows the open tasks as a tree: each task is under its parent, and the tasks at each level go in this order.
