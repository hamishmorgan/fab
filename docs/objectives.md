# Objectives

An objective is a state that the fab keeps, for example "Each command of fab has a test that runs it".
It has a title, a statement, which is the state in prose, and a state: `unknown` until its first assessment, and then `met` or `unmet`, with the time and the reasons of the newest assessment.
An objective is not a metric: an agent judges the repository against the statement.

`fab objective add` gives an objective a routine with a schedule.
The schedule finds a regression.
When the last assessment of an objective added tasks, in `tasks` of the event `objective.assessed`, and they are all done or dropped, the tick fires a routine of the objective once for that assessment.
The event `routine.fired` of that fire gives the event of the assessment in `assessment`.
No routine of an objective fires while an assessment of the objective is open.
The event trigger of a routine of an objective does not fire: an assessment after each merge judges the work of other tasks too, and the assessment after the tasks of the last assessment judges the work that it asked for.
When the store opens, it gives a daily schedule to each routine with an event trigger of an objective that has no schedule, and records the event `routine.changed`.
The task of a routine of an objective assesses the objective.
Its builder reads the repository in its sandbox, judges the state against the statement, makes no commits, and writes `$FAB_OUT/assessment.json`: `{"met": true, "reasons": "...", "tasks": []}`.
The tick records the assessment as the event `objective.assessed`, and as the state of the objective.
It adds the tasks as subtasks of the task of the assessment, except a task whose title an open task of an earlier assessment has, and then marks the task of the assessment as done.
The tasks wait for other tasks with `"after"` and `"after_entries"`, as the entries of `tasks.json` do.
An assessment that is unmet and gives no tasks goes to the owner as a decision.
The tick pushes no commits of an assessment, and opens no pull request for it.
A run of an assessment that made commits is refused: the tick pushes nothing, records no assessment and no tasks of the run, takes none of the files of the run, and resumes the builder with the reason.
The tick asks the owner when the next run is refused too, or makes no change, as [how it works](how-it-works.md) says.
The builder writes a decision for the work that it cannot do in the sandbox.

The tick records an assessment only from the task of a routine of the objective, which the store gives.
So a builder cannot add or change an objective, or change the standard that it is judged by.
Only the owner and overseers add and retire objectives, with the command `fab`.
A retire drops the open tasks of the objective, so only the owner retires an objective that has an open task.
An objective has no command that changes its statement: retire it, and add a new one.

A good statement says a state that a reader can check by looking at the repository:

- A state, not an action: "Each command has a test that runs it", not "Add tests for the commands".
  An action is a task.
- A state, not a metric: "Each module says what it does not do", not "Coverage is above 80%".
  A metric is a check, which code runs.
- One state, which has one reading.
  Two states are two objectives.

```sh
fab objective add --title "Tested commands" --statement "Each command of fab has a test that runs it." --every 1d
fab objective list
fab objective show 1     # the objective, its routines, its assessments, and the tasks that they added
fab objective retire 1   # stops its routines, and drops their open tasks
```
