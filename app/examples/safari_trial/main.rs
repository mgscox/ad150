//! The proxy for the Safari trial, which is only for macOS. Elsewhere this does nothing.

#[cfg(target_os = "macos")]
mod trial;

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    trial::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {}
