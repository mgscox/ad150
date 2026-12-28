//! There is only a Safari on macOS. Cargo has no way to leave an example out elsewhere.

#[cfg(target_os = "macos")]
mod trial;

#[cfg(target_os = "macos")]
use trial::main;

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("safari_trial is only for macOS");
}
