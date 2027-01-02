# Projects

A project is one repository, with its own charter and trust record.
Each task has a project.
The fab is the project `fab`, with the repository `hamishmorgan/fab`: the store makes it, and gives it each task from before projects.
A task that names no project is in the project of its parent, or in the fab.

The tick works on the repository of the project of each task.
The builder clones that repository, the tick pushes the commits of the builder to it and opens the pull request there, and the gate reads the checks, the review, and the trust record of that repository.
Each repository has a mirror in `$FAB_HOME`: `mirror.git` for the fab, and `mirrors/<name>.git` for each other project.
The repository needs the checks `Checks` and `Review` on its pull requests, as the fab has, and a trust record `trust` on its default branch.
The tick reads the default branch of each repository from GitHub in each tick.
The charter of the fab governs how the fab works on each project.
The charter and the trust record of another project govern only the code of that project, and do not override the charter of the fab: the first prompt of the builder of another project says so, and gives it a read-only copy of the charter of the fab at `$FAB_CHARTER`.
An error of the repository of another project, for example when GitHub cannot give it, stops only the tasks of that project.
An error of the repository of the fab stops the tick, because the builders of all projects read the charter of the fab from its mirror.
`fab tick --repo`, or `FAB_REPO`, is optional: when it is given, the tick refuses to run unless it is the repository of the project `fab`.

A project has a name and a repository on GitHub, as `owner/name`.
No two projects have the same name or the same repository.
GitHub ignores the case of letters in a repository, so `Owner/Site` and `owner/site` are the same repository.
Adding a project records the event `project.added`.

```sh
fab project add --name site --repository owner/site
fab project list
fab project show site
fab task add --title "Write the home page" --project site
```

`fab task list` and `fab task show` give the name of the project of each task in `project`.
