//! Per-operation guarantees. Importing this crate starts no workers.
#[cfg(feature = "commands")]
pub mod command_policy;
#[cfg(feature = "commands")]
pub mod commands;
#[cfg(feature = "periodic")]
pub mod periodic;
#[cfg(feature = "periodic")]
mod periodic_policy;
pub mod refresh;
mod refresh_policy;
#[cfg(feature = "workflow")]
pub mod workflow;
#[cfg(feature = "workflow")]
mod workflow_policy;
