//! guise as a library, so `mise` can drive it in-process.
//!
//! The `guise` binary (`main.rs`) is a thin wrapper over [`cli::dispatch`].

pub mod account;
pub mod app;
pub mod cli;
pub mod config;
pub mod doctor;
pub mod paths;
