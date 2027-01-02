//! The findings of the reviews of pull requests. The tick reads the comment of the review
//! workflow when the review of the newest commit of a pull request finishes, and records its
//! findings as the event `review.findings`, once for each commit. `fab task show` and the UI give
//! the findings of the newest review. This module does not read the forge: the tick gives it the
//! comment that the forge has. No reviewer reads the store, so no finding reaches the prompt of a
//! reviewer.

use crate::gate::{self, Outcome};
use crate::{Store, event, session, task};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// The kind of the event of the findings of one review.
pub const KIND: &str = "review.findings";

/// The findings of the review of one commit of a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub pr: i64,
    /// The commit that the review reviewed.
    pub head: String,
    /// The lenses, in the order of the comment.
    pub lenses: Vec<Lens>,
}

/// The findings of the reviewer of one lens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lens {
    /// The name of the lens, for example `charter`.
    pub lens: String,
    /// The findings, or none when the reviewer did not finish.
    pub findings: Option<Vec<Finding>>,
    /// The number of blocking findings that the heading of the lens gives, or none when the
    /// reviewer did not finish. A line of the text of a finding can look like a finding, so the
    /// heading, not the findings, gives the number.
    pub blocking: Option<u64>,
}

/// One finding, as the comment gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub blocking: bool,
    /// The file, the problem, and the fix.
    pub text: String,
}

impl Review {
    /// The number of blocking findings of all lenses, as their headings give it.
    pub fn blocking(&self) -> u64 {
        self.lenses.iter().filter_map(|l| l.blocking).sum()
    }
}

/// Records the findings of the review of the head of pull request `pr` of `task`, unless the
/// store has them, and gives them if the store has them now. `comment` gives the newest comment
/// of the review workflow. The function reads the comment only when the review of the head passed
/// or failed and the store has no findings of that head yet.
pub fn record(
    store: &mut Store,
    actor: &str,
    task: i64,
    pr: i64,
    forge: &gate::PullRequest,
    comment: impl FnOnce() -> Result<Option<String>>,
) -> Result<Option<Review>> {
    if !matches!(forge.review, Outcome::Success | Outcome::Failure) {
        return Ok(None);
    }
    let reviews = all(store, task)?;
    if let Some(review) = reviews
        .into_iter()
        .find(|r| r.pr == pr && r.head == forge.head)
    {
        return Ok(Some(review));
    }
    // The workflow posts its comment before it sets the status, but the comment can still be
    // of an older commit, so the tick reads it again in the next tick.
    let Some(review) = comment()?.and_then(|body| parse(&body, pr, &forge.head)) else {
        return Ok(None);
    };
    let data = serde_json::to_value(&review)?;
    store.change(|tx| event::record(tx, actor, KIND, &task::subject(task), &data))?;
    Ok(Some(review))
}

/// The findings of the newest review of the pull request that the session of `task` has, if the
/// tick recorded them.
pub fn current(store: &Store, task: i64) -> Result<Option<Review>> {
    let pr = session::get(store, task)?.and_then(|s| s.pr);
    Ok(all(store, task)?.into_iter().rfind(|r| Some(r.pr) == pr))
}

/// The findings of the reviews of the pull requests of `task`, oldest first.
fn all(store: &Store, task: i64) -> Result<Vec<Review>> {
    let filter = event::Filter {
        subject: Some(task::subject(task)),
        kind: Some(KIND.to_string()),
        ..Default::default()
    };
    event::list(store, &filter)?
        .into_iter()
        .map(|e| serde_json::from_value(e.data).context("an event review.findings has no findings"))
        .collect()
}

/// The findings in the comment of the review workflow, if the comment is the review of the
/// commit `head` and gives the findings of at least one lens. The comment has the heading
/// `## Review of <commit>: <result>`, with the first 7 characters of the commit. For each lens,
/// it has a line `### <lens>: <n> finding(s), <m> blocking`, or `### <lens>: the reviewer did
/// not finish`. Each finding starts with `- `, and `- **Blocking.** ` for a blocking finding,
/// and its text, with its blank lines, goes on to the next finding or lens.
fn parse(body: &str, pr: i64, head: &str) -> Option<Review> {
    let commit = head.get(..7)?;
    let mut lines = body.lines();
    lines
        .find(|l| l.starts_with("## Review of "))?
        .strip_prefix(&format!("## Review of {commit}: "))?;
    let mut lenses: Vec<Lens> = Vec::new();
    for line in lines {
        if let Some((lens, rest)) = line.strip_prefix("### ").and_then(|h| h.split_once(": ")) {
            let blocking = rest
                .strip_suffix(" blocking")
                .and_then(|r| r.rsplit_once(" finding(s), "))
                .and_then(|(_, m)| m.parse().ok());
            lenses.push(Lens {
                lens: lens.to_string(),
                findings: blocking.map(|_| Vec::new()),
                blocking,
            });
            continue;
        }
        let Some(findings) = lenses.last_mut().and_then(|l| l.findings.as_mut()) else {
            continue;
        };
        if let Some(item) = line.strip_prefix("- ") {
            let text = item.strip_prefix("**Blocking.** ");
            findings.push(Finding {
                blocking: text.is_some(),
                text: text.unwrap_or(item).to_string(),
            });
        } else if let Some(finding) = findings.last_mut() {
            finding.text.push('\n');
            finding.text.push_str(line);
        }
    }
    for finding in lenses
        .iter_mut()
        .flat_map(|l| l.findings.iter_mut().flatten())
    {
        finding.text.truncate(finding.text.trim_end().len());
    }
    (!lenses.is_empty()).then(|| Review {
        pr,
        head: head.to_string(),
        lenses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_gives_the_findings_of_the_review_of_its_commit_only() {
        let body = "<!-- fab-review: blocking -->\n## Review of abcdef1: blocking\n\n\
### charter: 2 finding(s), 1 blocking\n\n- **Blocking.** `a.rs:3`: x Fix: y\n- `b.rs`: z\n\n\
### loss: 0 finding(s), 0 blocking\n\n### fewer-words: 3 finding(s), 2 blocking\n\n\
- **Blocking.** `c.rs`: u\n- **Blocking.** `d.rs`: v\n- `e.rs`: w\n\n";
        let review = parse(body, 7, "abcdef1234").unwrap();
        assert_eq!(review.blocking(), 3);
        assert_eq!(review.lenses.len(), 3);
        assert_eq!(
            review.lenses[0].findings.as_deref(),
            Some(
                &[
                    Finding {
                        blocking: true,
                        text: "`a.rs:3`: x Fix: y".into()
                    },
                    Finding {
                        blocking: false,
                        text: "`b.rs`: z".into()
                    }
                ][..]
            )
        );
        assert_eq!(
            parse(body, 7, "1234567890"),
            None,
            "the review of another commit"
        );
        let unfinished =
            "<!-- fab-review: error -->\n## Review of abcdef1: error\n\nThe reviewer failed.\n";
        assert_eq!(parse(unfinished, 7, "abcdef1234"), None);
        // The heading of a lens gives its number of blocking findings, also when a line of the text
        // of a finding looks like a finding.
        let lookalike = "## Review of abcdef1: clean\n\n### charter: 1 finding(s), 0 blocking\n\n\
- `a.rs`: x\n\n- **Blocking.** y\n";
        assert_eq!(parse(lookalike, 7, "abcdef1234").unwrap().blocking(), 0);
    }
}
