# Usage limits

The agent gives the state of each usage limit of the subscription in the rate limit events of its transcript.
The window of a limit names it, for example `five_hour`, the 5-hour limit, or `seven_day`, the weekly limit.
The state of a limit gives its window, its utilization, which is the part of the limit that is used, from 0 to 1, the time of its reset, in seconds since 1970, and its status.
The status is `allowed`, `allowed_warning` when the limit is near, or `rejected` when the limit is reached.
The state is of the whole subscription: it does not say how much of a limit one run used.
The end of each run records the newest state that its transcript gives, in `limits` of the event `run.ended`.
Runs end in a different order than they read the state, so `limits` of `fab status` and the overview of the UI give, of the 20 runs that ended last, the state of each limit that resets last, and of those the one with the largest utilization, with the run that read it.

```sh
fab status    # {..., "limits": [{"window": "five_hour", "utilization": 0.93, "resets_at": 1798906200, "status": "allowed_warning", "run": 82, "at": "..."}, ...]}
```
