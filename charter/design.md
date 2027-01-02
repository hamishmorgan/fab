# Design

## Value

The other decisions of the charter say how the fab works; this decision says what the fab is. [README.md](../README.md) says how the code works. Where the code differs from this design, the code is wrong, and the fab closes the difference with tasks. An agent that finds this design wrong proposes a change to it, as [change proposals](change-proposals.md) says.

### Work model

The store is the SQLite file of the fab. Each concept is a record in the store or a file in a repository. The service is the one program that reads and writes the store, and it serves an API that takes and gives JSON. People and agents use the API through a client, such as the command `fab` or the UI. Each client uses it with a credential that names its actor, such as the owner, an overseer, or the agent of one run. The event of each change records its actor.

- A **project** is a record in the store for one repository, which has its own charter and trust record. The fab is a project, and it can have more projects. The charter of the fab governs how the fab works on each project. The charter of another project governs only the code of that project, and does not override the charter of the fab.
- A **task** is one job for one agent in one role. A task has a goal, a project, a state, and an actor, who added it. It can have a parent, it can wait for other tasks, and it has a priority: the tick takes the next step for the open tasks in the order of their priority, and the owner and overseers change it.
- A **run** is one execution of an agent on a task. Each run has a transcript. The runs of one task continue one **session** of the agent, so that the agent keeps its context when its task waits.
- A **decision in the store** is a question for the owner, as [questions for the owner](owner-questions.md) says. Only the owner answers it.
- A **routine** is a trigger, a schedule or an event, and a template for a task.
- An **event** is a permanent record of one thing that happened: a command, a run, a push, a result of the checks, a finding of a review, a decision in the store, an answer, a merge.
- An **objective** is a state that a project keeps, in prose. An **assessment** is a task that judges the objective against the repository and the history of the fab, and adds tasks toward it when it does not hold. The fab adds an assessment of each objective at two times: on a schedule, so that it finds a regression, and when the tasks that the last assessment added are all done or dropped. An assessment that adds no tasks gets no new assessment before the next schedule. The fab adds no assessment of an objective while another assessment of it is open.

### Agents of the fab

Each agent of the fab has one role. Overseer agents, as [overseers](overseers.md) says, are not agents of the fab. The roles are:

- A **builder** makes the change of a task, which merges as one pull request, on the branch of that task, and owns its pull request until it merges: it fixes the failed checks and the conflicts, and fixes each blocking finding or writes in the change its reason to disagree, as independent review says.
- An **assessor** does an assessment, and commits nothing. The history of the fab that it judges is the tasks, the runs and their transcripts, the checks, the reviews, the decisions in the store, and the merges.
- A **reviewer** checks one aspect of a change, without the conclusions of the builder, as [independent review](independent-review.md) says. It has only tools that read files.

No agent of the fab changes an objective or writes the store directly. A builder and an assessor each run on one task, in a sandbox: its own checkout, with no credentials for the forge. Each uses the API with the credential of its run, which permits it to read the store and the runs, to add tasks and decisions in the store, and to take the actions that its role needs on its own task. The sandbox gives the credential to the command `fab`, not to the agent. The service removes the credential from each prompt and transcript. The credential ends when its run ends. When a task needs the checks, a review, or an answer, its run ends, and the task waits. The tick resumes the session when the input comes.

### Components

- **The store** holds the state of the fab. The service checks each change, and records its event in the same transaction. The service keeps no state that it cannot read again from the store, so a stop of the service at any moment loses nothing. A run does not depend on the process of the service: when the service starts, it finds from the store each run that was in progress, and waits for it or resumes its session.
- **The service** serves the API, and runs the tick in the same process. It starts when its host starts. The credential of each client limits its actions to those of its actor. The API reports the health and the status of the service.
- **The command `fab`** controls each part of the fab for the owner. Overseer agents use it for each action except an answer to a decision in the store, the drop of a task, and the acceptance of a change, which only the owner gives.
- **The tick** fires the routines, starts and resumes runs, and takes the next step for each task. Each run takes a slot while it runs, and the number of slots is a setting. The tick stops starting runs on a subscription while the usage limit of that subscription is reached.
- **The review** runs in CI after the checks, with one reviewer for each lens, a file in `review/lenses/` that names one aspect to check. The review sets a required status.
- **The gate** merges one change at a time, after the checks pass on its newest commit. It also needs a review of that commit with no blocking findings, or the acceptance of the owner. It sends each change to a protected path to the owner.
- **The UI** shows each record of the store, down to each event and transcript. For each merged change, it shows its cost in usage, and whether it needed the owner. It takes the same actions as the command `fab`.
- **Deployment** builds the default branch and replaces the running service with the new build. It is separate from each other component: the service does not build or replace itself, and does not depend on how it is deployed.

### The owner

The owner gives direction: the charter, the objectives, and the answers to decisions in the store. The owner does not review each change. The owner checks the events in the UI, and approves each change to a protected path on the forge.

## Reason

An objective needs a standard that a reader can check. This decision is that standard for the fab as a whole, so that an assessment can find the distance between the fab and its design, and add the tasks that close it. The design is in the charter, so only the owner changes it, and the fab cannot move its own target.
