//! The library of the fab: the only writer of the store, and the records in it.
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

pub use store::Store;
