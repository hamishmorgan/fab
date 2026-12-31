//! A transcript of an agent in a form that a person can read: the messages and the tool calls, in
//! order. The transcript is the output of `claude -p --output-format stream-json`: one JSON object
//! on each line.

use super::html::Html;
use serde_json::Value;

/// Adds the transcript `text`. A line that is not JSON, or that has a type that this function does
/// not know, shows as it is. Of the progress lines of a tool call, which are heartbeats, only the
/// last one shows.
pub fn render(html: &mut Html, text: &str) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let values: Vec<Option<Value>> = lines.iter().map(|l| serde_json::from_str(l).ok()).collect();
    let mut last_progress = std::collections::HashMap::new();
    for (i, value) in values.iter().enumerate() {
        if let Some(v) = value.as_ref().filter(|v| v["type"] == "tool_progress") {
            last_progress.insert(v["tool_use_id"].to_string(), i);
        }
    }
    for (i, (line, value)) in lines.iter().zip(&values).enumerate() {
        let Some(value) = value else {
            details(html, "A line that is not JSON", line);
            continue;
        };
        match value["type"].as_str() {
            Some("system") => {
                let subtype = value["subtype"].as_str().unwrap_or_default();
                details(html, &format!("System: {subtype}"), line);
            }
            Some("assistant") => content(html, "Agent", &value["message"]["content"]),
            Some("user") => content(html, "Prompt", &value["message"]["content"]),
            Some("result") => {
                html.raw("<div class=\"role\">Result</div><div class=\"text\">")
                    .text(value["result"].as_str().unwrap_or_default())
                    .raw("</div>\n");
            }
            Some("rate_limit_event") => rate_limit(html, &value["rate_limit_info"]),
            Some("tool_progress") => {
                if last_progress.get(&value["tool_use_id"].to_string()) == Some(&i) {
                    progress(html, value);
                }
            }
            _ => details(html, "A line of an unknown type", line),
        }
    }
}

/// A rate limit event as one line. A status other than `allowed` stands out.
fn rate_limit(html: &mut Html, info: &Value) {
    let status = info["status"].as_str().unwrap_or("unknown");
    html.raw(if status == "allowed" {
        "<div class=\"note\">"
    } else {
        "<div class=\"note alert\">"
    });
    html.text("Rate limit (")
        .text(info["rateLimitType"].as_str().unwrap_or("unknown"))
        .text("): ")
        .text(status);
    if let Some(resets) = info["resetsAt"].as_f64() {
        html.text(", resets at ").text(&utc(resets as i64));
    }
    html.raw("</div>\n");
}

/// The last progress line of a tool call: the tool, the time that the call took, and the time.
fn progress(html: &mut Html, value: &Value) {
    let name = value["tool_name"].as_str().unwrap_or_default();
    let elapsed = &value["elapsed_time_seconds"];
    let at = value["written_at"].as_str().unwrap_or("an unknown time");
    html.raw("<div class=\"note\">")
        .text(&format!("Tool progress: {name}, {elapsed} s, at {at}"))
        .raw("</div>\n");
}

/// The UTC time of `seconds` since 1970, such as `2026-12-31T12:00:00Z`. The crates `time` and
/// `chrono` could do this. The UI does not use them, because it needs only this one form.
fn utc(seconds: i64) -> String {
    let (days, secs) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // The date of a count of days since 1970-01-01, in the proleptic Gregorian calendar.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

/// The content of a message: a text, or a list of blocks.
fn content(html: &mut Html, role: &str, content: &Value) {
    let blocks = match content {
        Value::String(text) => vec![serde_json::json!({"type": "text", "text": text})],
        Value::Array(blocks) => blocks.clone(),
        other => vec![other.clone()],
    };
    for block in &blocks {
        match block["type"].as_str() {
            Some("text") => {
                html.raw("<div class=\"role\">")
                    .text(role)
                    .raw("</div><div class=\"text\">")
                    .text(block["text"].as_str().unwrap_or_default())
                    .raw("</div>\n");
            }
            Some("thinking") => {
                let thinking = block["thinking"].as_str().unwrap_or_default();
                details(html, "Thinking", thinking);
            }
            Some("tool_use") => {
                let name = block["name"].as_str().unwrap_or_default();
                let input = serde_json::to_string_pretty(&block["input"]).unwrap_or_default();
                details(html, &format!("Tool call: {name}"), &input);
            }
            Some("tool_result") => {
                let summary = if block["is_error"] == true {
                    "Tool result: an error"
                } else {
                    "Tool result"
                };
                details(html, summary, &result_text(&block["content"]));
            }
            _ => details(html, "A block of an unknown type", &block.to_string()),
        }
    }
}

/// The text of the content of a tool result: a text, or a list of blocks.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .map(|b| match b["text"].as_str() {
                Some(text) => text.to_string(),
                None => b.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

/// A part that the reader opens: a summary, and a text.
fn details(html: &mut Html, summary: &str, text: &str) {
    html.raw("<details><summary>")
        .text(summary)
        .raw("</summary><pre>")
        .text(text)
        .raw("</pre></details>\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(text: &str) -> String {
        let mut html = Html::new("");
        render(&mut html, text);
        html.finish()
    }

    /// A rate limit event with `status`, which resets at 2026-12-31T12:00:00Z.
    fn rate_limit(status: &str) -> String {
        format!(
            r#"{{"type":"rate_limit_event","uuid":"u1","session_id":"s1","written_at":"2026-12-31T10:00:00Z","rate_limit_info":{{"status":"{status}","resetsAt":1798718400,"rateLimitType":"five_hour","overageStatus":"rejected","overageResetsAt":1798722000,"isUsingOverage":false,"unifiedWindows":{{}},"usageScopes":{{}}}}}}"#
        )
    }

    #[test]
    fn a_rate_limit_event_is_one_line_with_its_status_and_reset_time() {
        let out = rendered(&rate_limit("allowed"));
        assert_eq!(
            out,
            "<div class=\"note\">Rate limit (five_hour): allowed, resets at 2026-12-31T12:00:00Z</div>\n"
        );
    }

    #[test]
    fn a_rate_limit_status_other_than_allowed_stands_out() {
        let out = rendered(&rate_limit("rejected"));
        assert_eq!(
            out,
            "<div class=\"note alert\">Rate limit (five_hour): rejected, resets at 2026-12-31T12:00:00Z</div>\n"
        );
    }

    fn progress(id: &str, seconds: u64, at: &str) -> String {
        format!(
            r#"{{"type":"tool_progress","tool_use_id":"{id}","tool_name":"Bash","parent_tool_use_id":"","session_id":"s1","uuid":"u{seconds}","written_at":"{at}","elapsed_time_seconds":{seconds},"heartbeat":true}}"#
        )
    }

    #[test]
    fn only_the_last_progress_line_of_a_tool_call_shows() {
        let text = [
            progress("t1", 30, "2026-12-31T10:00:30Z"),
            progress("t2", 5, "2026-12-31T10:00:35Z"),
            progress("t1", 60, "2026-12-31T10:01:00Z"),
        ]
        .join("\n");
        let out = rendered(&text);
        assert_eq!(
            out,
            "<div class=\"note\">Tool progress: Bash, 5 s, at 2026-12-31T10:00:35Z</div>\n\
             <div class=\"note\">Tool progress: Bash, 60 s, at 2026-12-31T10:01:00Z</div>\n"
        );
    }

    #[test]
    fn unix_seconds_give_a_utc_time() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_825_600), "2000-02-29T12:00:00Z");
        assert_eq!(utc(1_798_718_400), "2026-12-31T12:00:00Z");
    }
}
