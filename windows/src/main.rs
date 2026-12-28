//! ad150 for Windows: a window and an icon in the notification area, with the blocker inside.

// No console.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    window::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This is the app for Windows. For a Mac, see mac/.");
}
