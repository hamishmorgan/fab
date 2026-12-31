# Work from tasks

## Value

All work starts from a task in the store of the fab. The owner and overseers add tasks with the command `fab`. An agent in the fab can add a task for work that it finds, and the fab takes that task like any other task. The store records who added each task. To drop a task, the owner marks it dropped, with a reason. Done means that the work happened. Anything that belongs to a time goes in the store, not in files: plans, status, choices, reports, and known gaps.

## Reason

A task in the store is a durable record that people and code can both read. The fab must find and plan work for itself, or the owner becomes the bottleneck. Because the store records who added each task, the owner can see where work came from, and drop work that nobody needs.
