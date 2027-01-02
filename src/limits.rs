//! The usage limits of the subscription: the part of each limit that is used, by the fab or by
//! anything else on the subscription, and when the limit resets. The agent gives the state of each
//! limit in the rate limit events of its transcript, and the end of each run records the newest
//! state in the event `run.ended`. This module reads the state.

use crate::{Store, event};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The number of the newest ended runs that [`newest`] reads. Runs end in a different order than
/// they read their state, so the newest state can be in a run that ended before the newest one.
pub const RUNS: u32 = 20;

/// The state of one usage limit, as the agent gives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    /// The window of the limit, for example `five_hour` or `seven_day`.
    pub window: String,
    /// The part of the limit that is used, from 0 to 1.
    pub utilization: f64,
    /// When the limit resets, in seconds since 1970.
    pub resets_at: u64,
    /// `allowed`, `allowed_warning` when the limit is near, or `rejected` when it is reached.
    pub status: String,
}

/// The state of a limit, with the time of the end of the run that recorded it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    #[serde(flatten)]
    pub limit: Limit,
    /// The run that recorded the state.
    pub run: i64,
    /// The time of the end of that run.
    pub at: String,
}

/// The state of each limit in the newest rate limit event of a transcript that gives a valid state
/// of a limit, in the order of the names of the windows.
pub fn from_transcript(lines: &[Value]) -> Vec<Limit> {
    lines
        .iter()
        .filter(|v| v["type"] == "rate_limit_event")
        .rev()
        .map(|v| limits(&v["rate_limit_info"]["unifiedWindows"]))
        .find(|limits| !limits.is_empty())
        .unwrap_or_default()
}

/// The valid states in the windows of one rate limit event, in the order of the names of the
/// windows.
fn limits(windows: &Value) -> Vec<Limit> {
    let Some(windows) = windows.as_object() else {
        return Vec::new();
    };
    let mut limits: Vec<Limit> = windows
        .iter()
        .filter_map(|(window, state)| {
            Some(Limit {
                window: window.clone(),
                utilization: state["utilization"].as_f64()?,
                resets_at: state["resetsAt"].as_f64()? as u64,
                status: state["status"].as_str()?.to_string(),
            })
        })
        .collect();
    limits.sort_by(|a, b| a.window.cmp(&b.window));
    limits
}

/// The newest state of each limit, from the [`RUNS`] newest ended runs, in the order of the names
/// of the windows. The state that resets last is the newest, and of two states that reset at the
/// same time, the one with the larger utilization, because the utilization of a limit only grows
/// until it resets.
pub fn newest(store: &Store) -> Result<Vec<Reading>> {
    Ok(newest_of(&ended(store)?))
}

/// The events `run.ended` of the [`RUNS`] newest ended runs, oldest first.
pub fn ended(store: &Store) -> Result<Vec<event::Event>> {
    event::list(
        store,
        &event::Filter {
            kind: Some("run.ended".into()),
            limit: Some(RUNS),
            ..Default::default()
        },
    )
}

/// The newest state of each limit in the events `run.ended` of `ended`, as [`newest`] says.
pub fn newest_of(ended: &[event::Event]) -> Vec<Reading> {
    let mut newest: Vec<Reading> = Vec::new();
    for e in ended {
        let limits: Vec<Limit> =
            serde_json::from_value(e.data["limits"].clone()).unwrap_or_default();
        for limit in limits {
            let reading = Reading {
                limit,
                run: e.data["run"].as_i64().unwrap_or_default(),
                at: e.at.clone(),
            };
            let key = |r: &Reading| (r.limit.resets_at, r.limit.utilization);
            match newest
                .iter_mut()
                .find(|r| r.limit.window == reading.limit.window)
            {
                Some(old) if key(old) < key(&reading) => *old = reading,
                Some(_) => {}
                None => newest.push(reading),
            }
        }
    }
    newest.sort_by(|a, b| a.limit.window.cmp(&b.limit.window));
    newest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{session, task};
    use serde_json::json;

    fn limit(window: &str, utilization: f64, resets_at: u64, status: &str) -> Limit {
        Limit {
            window: window.into(),
            utilization,
            resets_at,
            status: status.into(),
        }
    }

    #[test]
    fn a_transcript_gives_the_newest_state_of_each_limit() {
        let event = |five: f64, seven: f64| {
            json!({"type": "rate_limit_event", "rate_limit_info": {
                "status": "allowed", "resetsAt": 1798906200, "rateLimitType": "five_hour",
                "unifiedWindows": {
                    "seven_day": {"utilization": seven, "resetsAt": 1798952400, "status": "allowed"},
                    "five_hour": {"utilization": five, "resetsAt": 1798906200, "status": "allowed_warning", "surpassedThreshold": 0.9},
                },
            }})
        };
        let lines = [
            event(0.5, 0.2),
            event(0.91, 0.25),
            json!({"type": "assistant"}),
            // An event of an older agent, with no windows, gives nothing.
            json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed", "resetsAt": 1}}),
            // An event with empty windows, or with windows that give no valid state, gives nothing
            // too.
            json!({"type": "rate_limit_event", "rate_limit_info": {"unifiedWindows": {}}}),
            json!({"type": "rate_limit_event", "rate_limit_info": {"unifiedWindows": {"five_hour": {"status": "allowed"}}}}),
            json!({"type": "result", "result": "Done."}),
        ];
        assert_eq!(
            from_transcript(&lines),
            [
                limit("five_hour", 0.91, 1798906200, "allowed_warning"),
                limit("seven_day", 0.25, 1798952400, "allowed"),
            ]
        );
        assert_eq!(from_transcript(&lines[2..]), []);
    }

    #[test]
    fn the_newest_state_of_a_limit_resets_last_and_has_the_most_utilization() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        assert_eq!(newest(&store).unwrap(), []);
        let id = task::add(&mut store, "tester", "One", "", None, &[])
            .unwrap()
            .id;
        let mut end = |limits: &[Limit]| {
            let run = session::start_run(&mut store, "tester", id, "start").unwrap();
            session::end_run(
                &mut store,
                "tester",
                &run,
                Some(0),
                &Value::Null,
                limits,
                "",
            )
            .unwrap();
            run.id
        };
        end(&[limit("five_hour", 0.9, 100, "allowed")]);
        let seven = end(&[
            limit("five_hour", 0.2, 200, "allowed"),
            limit("seven_day", 0.4, 900, "allowed"),
        ]);
        // A run that ends later, but read its state earlier.
        end(&[limit("five_hour", 0.1, 200, "allowed")]);
        let five = end(&[limit("five_hour", 0.3, 200, "allowed")]);
        end(&[]);
        let newest = newest(&store).unwrap();
        let got: Vec<(&Limit, i64)> = newest.iter().map(|r| (&r.limit, r.run)).collect();
        assert_eq!(
            got,
            [
                (&limit("five_hour", 0.3, 200, "allowed"), five),
                (&limit("seven_day", 0.4, 900, "allowed"), seven),
            ]
        );
        assert!(!newest[0].at.is_empty());
    }
}
