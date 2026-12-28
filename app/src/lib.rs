//! A loopback proxy that decrypts Chrome's traffic, blocks by address, and passes
//! on the rest, plus the control link that tells the extension it is alive.

#[cfg(feature = "decrypting")]
pub mod authority;
pub mod browsers;
pub mod callers;
pub mod companion;
pub mod control;
#[cfg(target_os = "linux")]
pub mod desk;
pub mod directives;
#[cfg(target_os = "macos")]
pub mod embedded;
pub mod events;
pub mod extension;
pub mod filter;
pub mod http;
#[cfg(feature = "decrypting")]
pub mod https;
#[cfg(feature = "decrypting")]
pub mod in_page;
#[cfg(feature = "decrypting")]
pub mod intercept;
pub mod link;
pub mod lists;
#[cfg(target_os = "macos")]
pub mod lite;
#[cfg(feature = "decrypting")]
pub mod local;
#[cfg(all(target_os = "macos", feature = "decrypting"))]
pub mod network_extension;
#[cfg(feature = "decrypting")]
pub mod pac;
#[cfg(feature = "decrypting")]
pub mod pins;
pub mod platform;
pub mod process;
#[cfg(feature = "decrypting")]
pub mod proxy;
#[cfg(feature = "decrypting")]
pub mod releases;
pub mod resolve;
pub mod safari_rules;
pub mod tape;
#[cfg(feature = "decrypting")]
pub mod upstream;
