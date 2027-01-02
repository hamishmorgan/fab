//! The library of the fab: the store and its only writer, the projects, the routines, the
//! objectives, the trust record, the gate, the tick, and the UI.
//!
//! Each change is one transaction that also records an [`event`]. The command `fab` calls this
//! library.

pub mod acceptance;
pub mod decision;
pub mod event;
pub mod findings;
pub mod gate;
pub mod github;
pub mod layout;
pub mod limits;
pub mod objective;
pub mod owner;
pub mod pace;
pub mod pr_state;
pub mod project;
pub mod routine;
pub mod run;
pub mod sandbox;
pub mod session;
pub mod status;
pub mod store;
pub mod task;
pub mod tick;
pub mod trust;
pub mod ui;
pub mod view;
pub mod wait;

pub use store::Store;

/// The time, in seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
