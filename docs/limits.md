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

The tick paces its runs from that state, so that the fab reaches each limit shortly before it resets, and not long before.
The pace of a limit is the part of the limit that is left, divided by the part of its window that is left: the window is 5 hours or 7 days, and ends at the reset.
The smallest pace decides: the tick starts runs up to the number of slots times that pace, rounded, and at least 1.
So a limit that the fab uses as fast as the time passes or slower gives all slots, and a limit that it uses faster gives fewer runs when the slots times its pace rounds to less than the slots.
A limit whose reset is past is unused until a run reads a new state, and a window that the fab does not know does not change the pace.
With no state, for example in a new store, the tick starts runs up to the number of slots.
The state is only as new as the last run that ended, and the owner uses the same subscription outside the fab, so the utilization can grow between runs.
The tick sees that growth when the next run ends, and at least 1 run starts, so that a new state comes.
The pace does not replace the pause at a stop at the limit: the tick still starts no runs until the limit resets.
