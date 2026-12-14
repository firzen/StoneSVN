//! Git CLI backend, loaded only when a Git operation is requested.
mod executor;
mod operations;
mod parser;
pub mod runtime;
pub mod settings;
pub mod shared;
mod stash;
mod state;
pub use executor::{configure, runtime_info, RuntimeInfo};
pub use operations::*;
pub use parser::{snapshot, LogEntry, Snapshot};
#[cfg(test)]
mod tests;
