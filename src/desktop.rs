//! Operating system services bound to the GPUI window. Services without a window live in
//! `zoneterm_engine::platform`.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
/// GPUI posts them on macOS and Linux.
#[cfg(not(windows))]
pub(crate) mod notifications;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;
#[cfg(windows)]
pub(crate) use windows::*;
