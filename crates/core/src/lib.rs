//! Shared desktop use cases. Window handles and event delivery belong to the host.
pub mod commands;
pub mod error;
pub mod helper;
pub mod identity;
pub mod logging;
pub mod models;
pub mod ownership;
pub mod services;
pub mod state;
pub mod storage;

#[cfg(test)]
mod security_properties;
