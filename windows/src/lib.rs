//! What the Windows app does, apart from its window: setting this PC up and taking that back,
//! running the blocker, and what to say about it.

#![cfg(windows)]

pub mod blocker;
pub mod choices;
pub mod history;
pub mod keeper;
pub mod key;
pub mod registry;
pub mod routing;
pub mod setup;
pub mod trust;
pub mod view;

use std::{ffi::OsStr, os::windows::ffi::OsStrExt};

/// Text as Windows takes it, with a zero at the end.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}
