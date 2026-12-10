//! rkeys: key macros for each program. A key pressed while a program is in
//! front types, in that program, the sequence of keys and text given to it.
//!
//! The window is driven by winit and drawn on the CPU (tiny-skia + ab_glyph)
//! into a softbuffer surface. The keyboard hook and the typing run on threads
//! of their own (`engine.rs`). Windows only: elsewhere the program says so.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod shell;

#[cfg(windows)]
fn main() {
    shell::main();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("rkeys works on Windows only: it needs the keyboard of the whole session.");
    std::process::exit(1);
}
