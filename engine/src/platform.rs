//! Operating system services shared by the engine and the window. Nothing here depends on
//! GPUI. Window-bound services live in the application's `desktop` module.
/// The directory in `paths::config_root` with the settings and saved windows. Windows and macOS
/// keep the name from before ZoneTerm was renamed, so that users keep their settings.
pub const CONFIG_DIR: &str = if cfg!(target_os = "linux") {
    n2n_protocol::APP_ID
} else {
    "N2N Terminal"
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use windows::*;
