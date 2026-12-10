//! Local persistence in a small `key=value` text file (see `rt-core`).
//!
//! Location: next to the executable when a `rpause.portable` marker is
//! there; otherwise `%APPDATA%\rpause` on Windows or
//! `$XDG_CONFIG_HOME/rpause` (`~/.config/rpause`) elsewhere. What was paused
//! (`paused.txt`) is kept in the same folder.

pub use rt_core::store::{Location, Place, Store};

/// Where rpause keeps its settings.
pub const PLACE: Place = Place { app: "rpause", file: "settings.ini", file_marks_portable: false };

/// The data folder: portable, or the user's.
pub fn detect() -> Location {
    Location::detect(PLACE)
}
