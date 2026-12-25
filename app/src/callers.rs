//! Who may use the proxy: the browser that started our messaging host, and
//! nothing else on the machine.

use crate::{
    browsers::Browsers,
    platform::{self, Pid},
    process,
};
use std::{
    net::SocketAddrV4,
    sync::{Arc, Mutex},
};

pub trait Callers: Send + Sync {
    /// Whether to serve the connection made `from` one address `to` the proxy's.
    fn admit(&self, from: SocketAddrV4, to: SocketAddrV4) -> bool;
}

pub struct PairedBrowsers {
    allowed: Browsers,
    /// Browser process ids, one entry per live messaging host.
    paired: Mutex<Vec<Pid>>,
}

/// Keeps a browser paired until dropped.
pub struct Pairing {
    browsers: Arc<PairedBrowsers>,
    browser: Pid,
}

impl PairedBrowsers {
    pub fn new(allowed: Browsers) -> Self {
        Self { allowed, paired: Mutex::default() }
    }

    pub fn count(&self) -> usize {
        self.paired.lock().unwrap().len()
    }

    /// A browser starts the messaging host itself, so the host's parent is the
    /// browser to trust, provided it really is one we allow.
    pub fn pair(self: Arc<Self>, host: Pid) -> Option<Pairing> {
        let browser = platform::parent(host)?;
        if !self.allowed.include(browser) {
            return None;
        }
        self.paired.lock().unwrap().push(browser);
        Some(Pairing { browsers: self, browser })
    }
}

impl Drop for Pairing {
    fn drop(&mut self) {
        let mut browsers = self.browsers.paired.lock().unwrap();
        if let Some(index) = browsers.iter().position(|browser| *browser == self.browser) {
            browsers.swap_remove(index);
        }
    }
}

impl Callers for PairedBrowsers {
    fn admit(&self, from: SocketAddrV4, to: SocketAddrV4) -> bool {
        let browsers = self.paired.lock().unwrap().clone();
        browsers.into_iter().any(|browser| process::family_owns_connection(browser, from, to))
    }
}
