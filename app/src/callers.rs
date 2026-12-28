//! Who is at the other end of a connection to the proxy, and what they get.
//!
//! With the extension that has a messaging host, only the browser that started the host may use the
//! proxy. The Windows app is the PC's proxy, so there any program may, but only browsers are filtered.

use crate::{
    browsers::Browsers,
    platform::{self, Held, Pid},
    process,
};
#[cfg(windows)]
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use std::{
    net::SocketAddrV4,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Caller {
    /// Its pages are decrypted and filtered. With its name in `browsers.json`, where that is known.
    Browser(Option<String>),
    /// Another program, whose connections pass through as they are.
    Other,
    /// Nobody to serve.
    Stranger,
}

pub trait Callers: Send + Sync {
    /// Who made the connection `from` one address `to` the proxy's.
    fn who(&self, from: SocketAddrV4, to: SocketAddrV4) -> Caller;
}

/// Any program on this machine. In case of doubt it is not a browser, and nothing is decrypted.
#[cfg(windows)]
pub struct AnyProgram {
    allowed: Browsers,
    /// The browser that each program is, if any. Looking at a signature takes a while.
    known: Mutex<HashMap<platform::Program, Option<String>>>,
    /// When each browser last made a connection.
    seen: Mutex<HashMap<String, Instant>>,
}

#[cfg(windows)]
impl AnyProgram {
    /// A browser that has been quiet for longer may be closed, or have another proxy by now.
    const RECENT: Duration = Duration::from_secs(10 * 60);

    pub fn new(allowed: Browsers) -> Self {
        Self { allowed, known: Mutex::default(), seen: Mutex::default() }
    }

    /// The name of the browser that the process is, if it is one that we allow. The process that
    /// makes a browser's connections runs the same program as the browser itself.
    fn browser(&self, pid: Pid) -> Option<String> {
        let program = platform::program_of(pid)?;
        if let Some(known) = self.known.lock().unwrap().get(&program) {
            return known.clone();
        }
        let name = self.allowed.find(pid).map(|browser| browser.name.clone());
        self.known.lock().unwrap().insert(program, name.clone());
        name
    }

    /// The names of the browsers that use the proxy on this port now, or did a moment ago.
    pub fn browsers(&self, port: u16) -> Vec<String> {
        let mut pids = platform::callers_of(port);
        pids.sort();
        pids.dedup();
        let now: Vec<_> = pids.into_iter().filter_map(|pid| self.browser(pid)).collect();
        let mut seen = self.seen.lock().unwrap();
        seen.extend(now.into_iter().map(|name| (name, Instant::now())));
        seen.retain(|_, when| when.elapsed() < Self::RECENT);
        let mut names: Vec<_> = seen.keys().cloned().collect();
        names.sort();
        names
    }
}

#[cfg(windows)]
impl Callers for AnyProgram {
    fn who(&self, from: SocketAddrV4, to: SocketAddrV4) -> Caller {
        match platform::caller_at(from, to).and_then(|pid| self.browser(pid)) {
            Some(name) => {
                self.seen.lock().unwrap().insert(name.clone(), Instant::now());
                Caller::Browser(Some(name))
            }
            None => Caller::Other,
        }
    }
}

pub struct PairedBrowsers {
    allowed: Browsers,
    /// Browsers' process ids and names, one entry per live messaging host.
    paired: Mutex<Vec<(Pid, String)>>,
}

/// Keeps a browser paired until dropped.
pub struct Pairing {
    browsers: Arc<PairedBrowsers>,
    browser: Pid,
    _held: Held,
}

impl PairedBrowsers {
    pub fn new(allowed: Browsers) -> Self {
        Self { allowed, paired: Mutex::default() }
    }

    /// A browser starts the messaging host itself, so the host's parent is the
    /// browser to trust, provided it really is one we allow. If it did so through the
    /// system's shell, the browser is the shell's parent.
    pub fn pair(self: Arc<Self>, host: Pid) -> Option<Pairing> {
        let starter = || {
            let starter = platform::parent(host)?;
            if platform::is_shell(starter) { platform::parent(starter) } else { Some(starter) }
        };
        let browser = starter()?;
        let _held = platform::hold(browser)?;
        // It may have ended, and another process got its number, before it was held.
        if starter() != Some(browser) {
            return None;
        }
        let name = self.allowed.find(browser)?.name.clone();
        self.paired.lock().unwrap().push((browser, name));
        Some(Pairing { browsers: self, browser, _held })
    }

    /// The names of the browsers that are paired now.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.paired.lock().unwrap().iter().map(|(_, name)| name.clone()).collect();
        names.sort();
        names.dedup();
        names
    }
}

impl Drop for Pairing {
    fn drop(&mut self) {
        let mut browsers = self.browsers.paired.lock().unwrap();
        if let Some(index) = browsers.iter().position(|(browser, _)| *browser == self.browser) {
            browsers.swap_remove(index);
        }
    }
}

impl Callers for PairedBrowsers {
    fn who(&self, from: SocketAddrV4, to: SocketAddrV4) -> Caller {
        let browsers: Vec<_> = self.paired.lock().unwrap().iter().map(|(browser, _)| *browser).collect();
        match browsers.into_iter().any(|browser| process::family_owns_connection(browser, from, to)) {
            true => Caller::Browser(None),
            false => Caller::Stranger,
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::net::{SocketAddr, TcpListener, TcpStream};

    #[test]
    fn takes_a_program_that_is_no_browser_for_what_it_is() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mine = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let v4 = |address| if let SocketAddr::V4(address) = address { address } else { unreachable!() };
        let (from, to) = (v4(mine.local_addr().unwrap()), v4(listener.local_addr().unwrap()));
        assert_eq!(platform::caller_at(from, to), Some(std::process::id()));
        assert_eq!(platform::callers_of(to.port()), [std::process::id()]);
        let programs = AnyProgram::new(Browsers::built_in());
        assert_eq!(programs.who(from, to), Caller::Other);
        assert_eq!(programs.known.lock().unwrap().len(), 1);
        // Nobody holds this one.
        assert_eq!(programs.who(to, from), Caller::Other);
        assert!(programs.browsers(to.port()).is_empty());
    }
}
