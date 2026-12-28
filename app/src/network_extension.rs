//! The blocker inside a macOS network extension, which the Mac app carries.
//!
//! macOS hands the extension each connection along with the process that made it, so
//! there is no port here for anyone to connect to. The extension asks for one end of a
//! private pair of sockets instead, and speaks to it as to any proxy.

use crate::{
    authority::{Authority, RootKey},
    callers::{Caller, Callers},
    embedded::{Embedded, Result},
    filter::Library,
    lists::Https,
    pins::Pins,
    proxy::Proxy,
    resolve::{Found, Resolver},
    upstream::Upstream,
};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_int},
    net::SocketAddrV4,
    os::fd::IntoRawFd,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

/// Nobody is served over a port.
struct Nobody;

impl Callers for Nobody {
    fn who(&self, _: SocketAddrV4, _: SocketAddrV4) -> Caller {
        Caller::Stranger
    }
}

static PROXY: OnceLock<Arc<Proxy>> = OnceLock::new();

fn start(dir: PathBuf, key: Option<RootKey>) -> Result<Embedded> {
    // Tests bring their own root and hosts.
    let root = dir.join("site-ca.pem");
    let roots = if root.exists() { vec![CertificateDer::from_pem_file(root)?] } else { Vec::new() };
    let mut overrides = HashMap::new();
    for line in std::fs::read_to_string(dir.join("hosts.txt")).unwrap_or_default().lines() {
        let (host, address) = line.split_once('=').ok_or("hosts.txt: HOST=IP:PORT")?;
        overrides.insert(host.to_owned(), Found { addresses: vec![address.parse()?], alias_of: None });
    }
    let fetch = Https { resolver: Resolver::default(), upstream: Upstream::new(Vec::new(), Pins::chrome())? };
    let embedded = Embedded::start(&dir, Library::Ublock, fetch, |_, _, _| true)?;
    let proxy = Proxy {
        filters: embedded.filters.clone(),
        authority: match key {
            Some(key) => Authority::with_key(&dir, key)?,
            None => Authority::open(&dir)?,
        },
        upstream: Upstream::new(roots, Pins::chrome())?,
        callers: Arc::new(Nobody),
        resolver: Resolver { overrides },
        events: embedded.events,
        pac: None,
        extensions: Some(embedded.extensions.clone()),
    };
    PROXY.set(Arc::new(proxy)).map_err(|_| "it was started before")?;
    Ok(embedded)
}

/// Signs `message`, writing at most `room` bytes of DER. Returns how many, or 0.
type SignWith = extern "C" fn(message: *const u8, length: usize, signature: *mut u8, room: usize) -> usize;

/// Starts the blocker, which keeps its files in `dir`. Returns 0 if it is running.
/// `public` is the root's key, 65 bytes, for which `sign` signs. Without it, as in tests, the
/// key is a file.
///
/// # Safety
/// `dir` must be a C string, and `public` null or 65 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad150_start(dir: *const c_char, public: *const u8, sign: SignWith) -> c_int {
    let dir = PathBuf::from(unsafe { CStr::from_ptr(dir) }.to_string_lossy().into_owned());
    let key = (!public.is_null()).then(|| {
        let public = unsafe { std::slice::from_raw_parts(public, 65) }.to_vec();
        RootKey::new(public, move |message| {
            let mut signature = vec![0; 128];
            let length = sign(message.as_ptr(), message.len(), signature.as_mut_ptr(), signature.len());
            signature.truncate(length);
            (length > 0).then_some(signature)
        })
    });
    if Embedded::running().is_some() {
        return 0;
    }
    Embedded::run(start(dir, key))
}

/// A new connection to the blocker, which the caller must close. Negative if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn ad150_connect() -> c_int {
    let connect = || -> Option<c_int> {
        let (blocker, proxy) = (Embedded::running()?, PROXY.get()?);
        let (theirs, ours) = UnixStream::pair().ok()?;
        ours.set_nonblocking(true).ok()?;
        let _inside = blocker.runtime.enter();
        let ours = tokio::net::UnixStream::from_std(ours).ok()?;
        blocker.runtime.spawn(proxy.clone().converse(ours));
        Some(theirs.into_raw_fd())
    };
    connect().unwrap_or(-1)
}
