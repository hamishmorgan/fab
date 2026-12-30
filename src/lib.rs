//! The core of the fab: the store, and the records in it.
//!
//! Only this library writes the store. Each change is one transaction that also records an
//! [`event`]. The command-line interface, and later the controller and the UI, call this library.
//! Sessions never call it: they send requests to the controller.

pub mod decision;
pub mod event;
pub mod store;
pub mod task;

pub use store::Store;
