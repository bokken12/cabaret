//! The server adds no behaviour of its own, only scheduling and a host: everything it does, `cab`
//! on a device with the same credentials can do.

pub mod app;
pub mod auth;
pub mod config;
pub mod document;
pub mod exports;
pub mod http;
pub mod log;
pub mod sync;
pub mod ui;
pub mod viewing;
mod welcome;
