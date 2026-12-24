//! Library crate: everything except process startup lives here, so
//! integration tests can build the exact same app the binary runs.

pub mod app;
pub mod config;
pub mod db;
pub mod domain;
pub mod error;
pub mod repository;
pub mod routes;
pub mod service;
pub mod state;
pub mod telemetry;
