# The UI

`fab ui` serves web pages about the store and the runs: what waits for the owner and what happens now, the status of the fab, the open decisions, the usage limits, the tasks with their projects, the projects with their repositories, tasks, and events, the routines with their tasks and events, the objectives with their assessments and the tasks that they added, the events, and each run with its report, prompt, and transcript.
The overview shows what waits for the owner and what happens now first, and then the status, as [the status of the fab](status.md) says.
A page lists all decisions, newest first, with a filter for open, answered, or all decisions.
The page of each decision shows its full text, who asked it, who answered it, its task, and the newest run of its task that started before the decision.
A page lists the merged changes, newest first: for each, its task, its pull request, the total usage of the runs of its task, and whether it needed the owner, because its task asked a decision, waited for an approval of the owner on GitHub, or merged with the acceptance of the owner.
The page derives these from the events.
The pages of the tasks show the role of each task, `assessor` for a task from a routine of an objective and `builder` for the others, and the actor who added it.
It listens on `127.0.0.1:7070`.
`--addr` or `FAB_UI_ADDR` changes the address, which must be a loopback address.
Each process that reaches its port reads the pages, so reach it from another host through an SSH tunnel: run `ssh -N -L 7070:127.0.0.1:7070 <host>`, and then open `http://localhost:7070/`.
Each link to a pull request goes to the repository of the project of its task.
It needs the token of the agent, as the tick does, to remove it from the text that it shows.
When the file of its binary changes, it runs the new file in its own process, with the same arguments, so that it runs the newest build: [`factory/README.md`](../factory/README.md#run-the-ui) says how to run it as a service.

The UI takes the actions of the command `fab` through forms, as the actor `owner`: the page of an open decision answers it; the page of the tasks adds a task; the page of an open task edits, prioritizes, finishes, and drops it, and makes it wait or ends its waits; the page of the routines adds a routine; the page of a routine stops or starts it; the page of an objective that is not retired retires it; and the overview adds an objective, adds a project, and ends the pause at the usage limit.
Each form calls the same function of the library as the command, so the store checks and refuses the same changes.
A GET request only reads: it opens the store read-only.
Only a POST of a form by the owner changes the store, and only the owner gets the forms.
Apart from the store, the UI writes only the file `ui-key`, once when it starts, if the file does not exist.
The owner logs in at `/login` with HTTP Basic authentication: the user name `owner`, and the key in the file `ui-key` in the home of the fab, which the UI makes, readable only by its user, when the file does not exist.
Another process on the host that reaches the port of the UI, such as an agent in its sandbox, gets no forms, and its POST changes nothing: the sandbox hides the home of the fab, and the view of a run has no key.
A browser sends the key only to the origin of the UI, with its port.
The browser of the owner sends the key also with a POST from a page of another site, so the UI guards each POST against such a page too.
Each form has a secret, which the process of the UI makes from random bytes when it starts, and the UI refuses each POST without it, for example from a form that the UI showed before it started again.
A page of another site cannot read the secret: the browser does not let it read the pages of the UI, and the UI answers only requests to a loopback name, so a name of another site that resolves to a loopback address does not make the UI the same site.
The UI also refuses each POST with an `Origin` other than its own.
With `FAB_READ_ONLY`, the UI has no key, shows no forms, and refuses each POST.
