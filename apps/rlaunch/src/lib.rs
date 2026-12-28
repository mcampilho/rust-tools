//! rlaunch: a portable application menu. The library holds everything but the
//! window (`main.rs`), so it can be tested without one.

pub mod app;
pub mod category;
pub mod files;
pub mod i18n;
pub mod items;
pub mod portableapps;
pub mod settings;
pub mod sources;
pub mod storage;
pub mod ui;
pub mod xdg;
