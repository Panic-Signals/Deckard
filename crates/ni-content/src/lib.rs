//! Read-only discovery of installed Native Access content. No host, GUI, or database dependency.
mod catalog;
pub mod folders;
pub mod macos;
pub mod paths;
mod preset_databases;
pub mod windows;
pub mod wine;
pub use catalog::*;
pub use paths::wine_to_host;
pub use preset_databases::{PresetDatabase, PresetPathStyle};

pub mod metadata;
#[doc(hidden)]
pub mod msgpack;

pub mod resources;
