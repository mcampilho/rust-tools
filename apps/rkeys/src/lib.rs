//! rkeys: key macros for each program. A key pressed while a program is in
//! front types, in that program, the sequence of keys and text given to it.
//! The library holds everything but the window (`main.rs`), so it can be
//! tested without one.

pub mod commands;
#[cfg(windows)]
pub mod engine;
pub mod i18n;
pub mod keys;
pub mod lists;
pub mod macros;
pub mod page;
pub mod picker;
pub mod sequence;
pub mod settings;
pub mod storage;
pub mod ui;
pub mod watch;
