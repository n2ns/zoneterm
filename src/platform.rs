//! Operating system services shared by the engine and the window. Nothing here depends on
//! GPUI. Window-bound services live in the application's `desktop` module.
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
