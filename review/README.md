# Review

The review that the decision [`independent-review`](../charter/independent-review.md) describes, as code.

[`review.sh`](review.sh) starts one reviewer for each lens in [`lenses/`](lenses/), in parallel. A lens is one aspect of a change to check. One reviewer does not check every aspect at once. A reviewer gets the diff, the goal, and the repository, and only tools that read files. The reviewer marks each finding that blocks: a defect, not an improvement. The review is clean when each reviewer finishes and no finding blocks. The review does not fix findings or merge.

The workflow [`review.yml`](../.github/workflows/review.yml) runs the review for each push to a pull request, after the workflow `Checks` passes. It posts the findings as a comment, collapses its earlier review comments as outdated, and sets the commit status `Review`. GitHub runs the workflow, the review code, and the lenses from `main`, and the reviewer reads `AGENTS.md` and the charter from `main`. So a pull request cannot change them for its own review.

The goal is the `## Goal` section of the pull request description. The reviewer does not get the rest of the description, because it contains the conclusions of the maker.

After five reviews with blocking findings, the workflow adds the label `blocked`, and the owner decides.

The workflow needs the secret `CLAUDE_CODE_OAUTH_TOKEN`, from `claude setup-token`, in the environment `review`. That environment allows only `main`, so a workflow on a branch cannot read the token. Pull requests from forks get no review.

To review a change before you push, check out its head, and run:

```sh
review/review.sh origin/main HEAD goal.md
```
