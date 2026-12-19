//! Operating system services bound to the GPUI window. Services without a window live in
//! `n2n_terminal::platform`.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;
#[cfg(windows)]
pub(crate) use windows::*;
