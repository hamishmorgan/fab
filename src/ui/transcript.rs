//! A transcript of an agent in a form that a person can read: the messages and the tool calls, in
//! order. The transcript is the output of `claude -p --output-format stream-json`: one JSON object
//! on each line.

use super::html::Html;
use serde_json::Value;

/// Adds the transcript `text`. A line that is not JSON, or that has a type that this function does
/// not know, shows as it is.
pub fn render(html: &mut Html, text: &str) {
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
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
            _ => details(html, "A line of an unknown type", line),
        }
    }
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
