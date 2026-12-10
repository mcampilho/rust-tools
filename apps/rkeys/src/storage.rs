//! Local persistence in a small `key=value` text file (see `rt-core`).
//!
//! Location: next to the executable when a `rkeys.portable` marker is
//! there; otherwise `%APPDATA%\rkeys`. The macros (`macros.txt`) are kept in
//! the same folder.

pub use rt_core::store::{Location, Place, Store};

/// Where rkeys keeps its settings.
pub const PLACE: Place = Place { app: "rkeys", file: "settings.ini", file_marks_portable: false };

/// The data folder: portable, or the user's.
pub fn detect() -> Location {
    Location::detect(PLACE)
}
