//! ad150's window on Linux: how the blocker is doing, a switch to pause it, and its filter lists.

// What the Windows app has for choosing lists is the same here: the file is the blocker's.
#[cfg(target_os = "linux")]
#[path = "../../../windows/src/choices.rs"]
mod choices;
#[cfg(target_os = "linux")]
mod lists;
#[cfg(target_os = "linux")]
mod service;
#[cfg(target_os = "linux")]
mod view;
#[cfg(target_os = "linux")]
mod window;

#[cfg(target_os = "linux")]
fn main() -> gtk::glib::ExitCode {
    window::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This is the window for Linux. For a Mac, see mac/, and for Windows, windows/.");
}
