//! The library of the fab: the only writer of the store, and the records in it.
//!
//! Only this library writes the store. Each change is one transaction that also records an
//! [`event`]. The command `fab` calls this library.

pub mod decision;
pub mod event;
pub mod store;
pub mod task;

pub use store::Store;
