//! The gate: the next step for one pull request of the fab. It decides, and changes nothing.
//!
//! The builder is the agent that made the change. Questions for the owner are decisions in the
//! store, not labels, so the gate reads no labels.
//!
//! One merge at a time, and the step [`Step::Update`], make a merge queue: each change merges only
//! after the checks pass, and the review passes or the owner accepts the change, on top of the
//! newest default branch. The README says why the fab does not use the merge queue of GitHub.

use crate::trust::Level;
use serde::{Deserialize, Serialize};

/// The result of a check or of the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// No result exists for the head of the pull request.
    None,
    Pending,
    Success,
    /// A check failed, or the review has blocking findings.
    Failure,
    /// The check or the review did not finish, for example after an error.
    Error,
}

/// Whether GitHub can merge the pull request into the default branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mergeable {
    Yes,
    Conflicting,
    /// GitHub has not computed it.
    Unknown,
}

/// What the gate knows about one pull request.
#[derive(Debug, Clone)]
pub struct PullRequest {
    pub open: bool,
    pub merged: bool,
    pub draft: bool,
    pub mergeable: Mergeable,
    /// The base branch of the pull request has commits that the pull request does not have.
    pub behind: bool,
    pub checks: Outcome,
    pub review: Outcome,
    /// The trust level of the paths that the pull request changes, also the old paths of renamed
    /// files, from the trust record on the default branch.
    pub level: Level,
    /// The newest commit of the pull request.
    pub head: String,
    /// The commit that the owner approved in a review on the forge, if any. An approval counts only for that
    /// commit: any later commit, also a commit from [`Step::Update`], needs a new approval.
    pub approved: Option<String>,
    /// The commit that the owner accepted in place of a passing review, if any.
    pub accepted: Option<String>,
    /// The seconds since the newest commit of the pull request.
    pub age: u64,
    /// When the review ended with an error, in seconds since 1970, or 0 if it did not.
    pub review_at: u64,
}

/// The next step for a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The pull request merged.
    Merged,
    /// The pull request closed without a merge.
    Closed,
    /// Nothing to do until a result comes. The text says what the step waits for.
    Wait(&'static str),
    /// The checks failed: the builder fixes the change.
    FixChecks,
    /// The review has blocking findings: the builder fixes the change.
    FixReview,
    /// The change conflicts with the default branch: the builder rebases it.
    FixConflict,
    /// The change is behind its base branch: code updates the branch, and the checks and the
    /// review run again on the result.
    Update,
    /// The review ended with an error, which says nothing about the change: the review runs
    /// again.
    RerunReview,
    /// The review has blocking findings, and the owner accepts the newest commit in place of a
    /// passing review: code records the acceptance, and sets the status of the review to success.
    Accept,
    /// The change needs the owner: a decision. The text is the reason.
    Owner(&'static str),
    Merge,
}

/// The seconds after the newest commit after which a missing result goes to the owner.
pub const STALE: u64 = 60 * 60;

/// The reason of the step Owner that only an approval of the owner ends.
pub const NEEDS_APPROVAL: &str = "the change has paths at the trust level protected";

/// Decides the next step for `pr`.
pub fn step(pr: &PullRequest) -> Step {
    if pr.merged {
        return Step::Merged;
    }
    if !pr.open {
        return Step::Closed;
    }
    if pr.draft {
        return Step::Owner("the pull request is a draft");
    }
    if pr.mergeable == Mergeable::Conflicting {
        return Step::FixConflict;
    }
    match pr.checks {
        Outcome::None | Outcome::Pending if pr.age > STALE => {
            return Step::Owner("the checks did not finish");
        }
        Outcome::None | Outcome::Pending => return Step::Wait("checks"),
        Outcome::Success => {}
        Outcome::Failure | Outcome::Error => return Step::FixChecks,
    }
    let approved = pr.approved.as_deref() == Some(pr.head.as_str());
    let accepted = pr.accepted.as_deref() == Some(pr.head.as_str());
    match pr.review {
        Outcome::None | Outcome::Pending if pr.age > STALE => {
            return Step::Owner("the review did not finish");
        }
        Outcome::None | Outcome::Pending => return Step::Wait("review"),
        Outcome::Success => {}
        Outcome::Failure if !accepted => return Step::FixReview,
        Outcome::Failure => {}
        Outcome::Error => return Step::RerunReview,
    }
    // Update before the owner approves, so that the owner approves the commit that merges.
    if pr.behind {
        return Step::Update;
    }
    if pr.review == Outcome::Failure {
        return Step::Accept;
    }
    if pr.level == Level::Protected && !approved {
        return Step::Owner(NEEDS_APPROVAL);
    }
    match pr.mergeable {
        Mergeable::Yes => Step::Merge,
        _ => Step::Wait("mergeable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pull request that can merge.
    fn ready() -> PullRequest {
        PullRequest {
            open: true,
            merged: false,
            draft: false,
            mergeable: Mergeable::Yes,
            behind: false,
            checks: Outcome::Success,
            review: Outcome::Success,
            level: Level::Standard,
            head: "b".to_string(),
            approved: None,
            accepted: None,
            age: 0,
            review_at: 0,
        }
    }

    fn with(change: impl FnOnce(&mut PullRequest)) -> Step {
        let mut pr = ready();
        change(&mut pr);
        step(&pr)
    }

    #[test]
    fn a_clean_change_merges() {
        assert_eq!(step(&ready()), Step::Merge);
    }

    #[test]
    fn a_merged_or_closed_pull_request_has_no_more_steps() {
        assert_eq!(with(|pr| pr.merged = true), Step::Merged);
        assert_eq!(with(|pr| pr.open = false), Step::Closed);
    }

    #[test]
    fn a_draft_goes_to_the_owner() {
        assert_eq!(
            with(|pr| pr.draft = true),
            Step::Owner("the pull request is a draft")
        );
    }

    #[test]
    fn a_conflict_goes_back_to_the_builder_first() {
        assert_eq!(
            with(|pr| {
                pr.mergeable = Mergeable::Conflicting;
                pr.checks = Outcome::Pending;
            }),
            Step::FixConflict
        );
    }

    #[test]
    fn the_checks_come_before_the_review() {
        assert_eq!(
            with(|pr| pr.checks = Outcome::Pending),
            Step::Wait("checks")
        );
        assert_eq!(with(|pr| pr.checks = Outcome::None), Step::Wait("checks"));
        assert_eq!(
            with(|pr| {
                pr.checks = Outcome::Failure;
                pr.review = Outcome::Failure;
            }),
            Step::FixChecks
        );
        assert_eq!(with(|pr| pr.checks = Outcome::Error), Step::FixChecks);
    }

    #[test]
    fn the_review_must_be_clean() {
        assert_eq!(
            with(|pr| pr.review = Outcome::Pending),
            Step::Wait("review")
        );
        assert_eq!(with(|pr| pr.review = Outcome::Failure), Step::FixReview);
        assert_eq!(with(|pr| pr.review = Outcome::Error), Step::RerunReview);
    }

    #[test]
    fn a_result_that_does_not_come_goes_to_the_owner() {
        let stale = |change: fn(&mut PullRequest)| {
            with(|pr| {
                change(pr);
                pr.age = STALE + 1;
            })
        };
        assert_eq!(
            stale(|pr| pr.checks = Outcome::None),
            Step::Owner("the checks did not finish")
        );
        assert_eq!(
            stale(|pr| pr.review = Outcome::Pending),
            Step::Owner("the review did not finish")
        );
        assert_eq!(stale(|_| {}), Step::Merge);
    }

    #[test]
    fn a_protected_change_needs_the_approval_of_the_owner_for_its_newest_commit() {
        let protected = |approved: Option<&str>| {
            with(|pr| {
                pr.level = Level::Protected;
                pr.approved = approved.map(str::to_string);
            })
        };
        let owner = Step::Owner(NEEDS_APPROVAL);
        assert_eq!(protected(None), owner);
        assert_eq!(protected(Some("b")), Step::Merge);
        // An approval of an older commit does not count for the newest commit.
        assert_eq!(protected(Some("a")), owner);
    }

    #[test]
    fn the_owner_can_accept_a_change_in_place_of_a_passing_review() {
        let blocked = |accepted: Option<&str>| {
            with(|pr| {
                pr.review = Outcome::Failure;
                pr.accepted = accepted.map(str::to_string);
            })
        };
        assert_eq!(blocked(Some("b")), Step::Accept);
        assert_eq!(blocked(None), Step::FixReview);
        // An acceptance counts only for the commit that it names.
        assert_eq!(blocked(Some("a")), Step::FixReview);
        assert_eq!(
            with(|pr| {
                pr.review = Outcome::Failure;
                pr.approved = Some("b".to_string());
            }),
            Step::FixReview,
            "an approval from before the findings does not accept them"
        );
        assert_eq!(
            with(|pr| {
                pr.review = Outcome::Failure;
                pr.accepted = Some("b".to_string());
                pr.checks = Outcome::Failure;
            }),
            Step::FixChecks,
            "an acceptance does not replace the checks"
        );
        assert_eq!(
            with(|pr| {
                pr.review = Outcome::Failure;
                pr.accepted = Some("b".to_string());
                pr.behind = true;
            }),
            Step::Update,
            "the owner accepts the commit that merges"
        );
    }

    #[test]
    fn a_change_behind_the_default_branch_is_updated_before_it_merges() {
        assert_eq!(with(|pr| pr.behind = true), Step::Update);
        assert_eq!(
            with(|pr| {
                pr.behind = true;
                pr.level = Level::Protected;
            }),
            Step::Update,
            "a protected change is updated before the owner approves it"
        );
        assert_eq!(
            with(|pr| {
                pr.behind = true;
                pr.review = Outcome::Failure;
            }),
            Step::FixReview
        );
    }

    #[test]
    fn a_change_waits_until_github_knows_if_it_can_merge() {
        assert_eq!(
            with(|pr| pr.mergeable = Mergeable::Unknown),
            Step::Wait("mergeable")
        );
    }
}
