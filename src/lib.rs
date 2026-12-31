//! The library of the fab: the store and its only writer, the trust record, the gate, the tick, and
//! the UI.
//!
//! Each change is one transaction that also records an [`event`]. The command `fab` calls this
//! library.

pub mod decision;
pub mod event;
pub mod gate;
pub mod github;
pub mod layout;
pub mod sandbox;
pub mod session;
pub mod store;
pub mod task;
pub mod tick;
pub mod trust;
pub mod ui;

pub use store::Store;
