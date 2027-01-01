# Design

## Value

The fab has the design that this decision gives. The other decisions of the charter say how the fab works; this decision says what the fab is. [README.md](../README.md) says how the code works, and where it differs from this design, the code is wrong or this design is out of date, and the owner decides which.

### Work model

Each concept is a record in the store, or a file in a repository. Code makes each change of state.

- A **project** is one repository, with its charter, its trust record, and its tasks, objectives, and routines in the store. The fab is a project, and it can have more projects. Each project has its own charter, and the charter of one project does not apply to another.
- A **task** is one job for an agent, which one builder can deliver as one pull request. A task has a goal, a project, a state, and an actor, who added it. It can have a parent, and it can wait for other tasks.
- A **decision** is a question with options and a recommendation. It goes to the owner, and only the owner answers it. Only the task that asks it waits.
- An **objective** is a state that a project keeps, in prose. An assessment judges it against the repository and the history of the fab, and adds tasks toward it when it does not hold. The fab assesses each objective on a schedule, so that it finds a regression, and when the last open task that its assessments added is done.
- A **routine** is a trigger, a schedule or an event, and a template for a task.
- An **event** is a permanent record of one thing that happened: a command, a run, a push, a result of the checks, a finding of a review, a decision, an answer, a merge. Events are the receipts of the fab.

### Agents

Each agent runs in one role, on one task, in a sandbox. The roles are:

- A **builder** makes the change of a task, on the branch of that task, and owns its pull request until it merges: it fixes the failed checks, the blocking findings, and the conflicts.
- A **reviewer** checks one aspect of a change, without the conclusions of the builder, as [independent review](independent-review.md) says.
- An **assessor** judges an objective, and commits nothing.
- An **auditor** reviews the history of the fab since its last run: the tasks, the runs and their transcripts, the checks, the reviews, the decisions, and the merges. It adds a task for each problem that it finds, and a decision for each question that only the owner can answer.

An agent reads the store and the runs with a read-only command `fab`, and adds tasks and decisions only through its output, which code checks and applies. No agent answers a decision, changes an objective, or writes the store directly. An agent that waits, for the checks, a review, or an answer, stops, and gives up its slot. Code resumes its session when the input comes.

### Components

- **The store** is a SQLite file, with one library as its only writer. The library checks each change, and records its event in the same transaction.
- **The command `fab`** controls each part of the store, for the owner and the [overseers](overseers.md). Each command that changes the store records an event with its actor.
- **The tick** fires the routines, starts and resumes agents in 2 to 4 slots, and takes the next step for each task. It stops starting runs while the usage limit of the subscription is reached. A loop runs it on the host, as a service that starts when the host starts.
- **The sandbox** runs one agent in its own checkout, with no credentials for the forge.
- **The review** runs in CI after the checks, with one reviewer for each lens, and sets a required status.
- **The gate** merges one change at a time, after the checks and the review pass on its newest commit, and sends each change to a protected path to the owner.
- **The UI** shows each record of the store, down to each event and transcript, the open records and the closed records. For each merged change, it shows its cost in usage, and whether it needed the owner. It takes the same actions as the command `fab`.

### The owner

The owner gives direction: the charter, the objectives, and the answers to decisions. The owner does not review each change. The owner checks the receipts in the UI, and approves each change to a protected path on the forge.

## Reason

An objective needs a standard that a reader can check. This decision is that standard for the fab as a whole, so that an assessment can find the distance between the fab and its design, and add the tasks that close it. The design is in the charter, so only the owner changes it, and the fab cannot move its own target.
