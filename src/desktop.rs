//! Operating system services bound to the GPUI window. Services without a window live in
//! `n2n_terminal::platform`.
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::*;
