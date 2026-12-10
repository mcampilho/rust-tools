//! rpause: closes or suspends the programs chosen for a while, and starts
//! them again as they were. The library holds everything but the window
//! (`main.rs`), so it can be tested without one.

pub mod app;
pub mod category;
pub mod commands;
pub mod i18n;
pub mod model;
pub mod page;
pub mod settings;
pub mod snapshot;
pub mod state;
pub mod storage;
pub mod ui;
