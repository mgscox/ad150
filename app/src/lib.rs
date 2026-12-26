//! A loopback proxy that decrypts Chrome's traffic, blocks by address, and passes
//! on the rest, plus the control link that tells the extension it is alive.

pub mod authority;
pub mod browsers;
pub mod callers;
pub mod companion;
pub mod control;
pub mod directives;
pub mod events;
pub mod extension;
pub mod filter;
pub mod http;
pub mod intercept;
pub mod link;
pub mod lists;
#[cfg(target_os = "macos")]
pub mod network_extension;
pub mod pins;
pub mod platform;
pub mod process;
pub mod proxy;
pub mod resolve;
pub mod tape;
pub mod upstream;
