//! The owner: the actor who alone takes some actions.
//!
//! The actor is a name, not a proof. So this check stops a mistake, not an agent that gives the
//! name of the owner.

use anyhow::{Result, bail};

/// The name of the owner as an actor.
pub const OWNER: &str = "owner";

/// Refuses `action`, for example "answers a decision", unless `actor` is the owner.
pub(crate) fn check(actor: &str, action: &str) -> Result<()> {
    if actor != OWNER {
        bail!("only the owner {action}, and the actor is {actor:?}");
    }
    Ok(())
}
