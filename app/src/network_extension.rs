//! The blocker inside a macOS network extension, which the Mac app carries.
//!
//! macOS hands the extension each connection along with the process that made it, so
//! there is no port here for anyone to connect to. The extension asks for one end of a
//! private pair of sockets instead, and speaks to it as to any proxy.

use crate::{
    authority::{Authority, RootKey},
    callers::Callers,
    companion,
    events::{Events, Kept},
    extension::Extensions,
    filter::{Filters, List, ListKind, Session},
    link::PROTOCOL,
    lists::{self, Https, Store, Updater},
    pins::Pins,
    platform::{self, Listener},
    proxy::Proxy,
    resolve::{Found, Resolver},
    upstream::Upstream,
};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    error::Error,
    ffi::{CStr, c_char, c_int},
    io,
    net::SocketAddrV4,
    os::fd::IntoRawFd,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, OnceLock},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    runtime::Runtime,
    sync::Notify,
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

/// Nobody is served over a port.
struct Nobody;

impl Callers for Nobody {
    fn admit(&self, _: SocketAddrV4, _: SocketAddrV4) -> bool {
        false
    }
}

struct Blocker {
    runtime: Runtime,
    proxy: Arc<Proxy>,
    store: Option<Arc<Store>>,
    update_lists: Arc<Notify>,
    extensions: Arc<Extensions>,
}

static KEPT: Kept = Kept::new();
static BLOCKER: OnceLock<Blocker> = OnceLock::new();

/// Answers the Safari extension.
async fn answer(mut listener: Listener, session: Arc<Session>, extensions: Arc<Extensions>) {
    loop {
        let Ok(stream) = listener.accept().await else {
            tokio::task::yield_now().await;
            continue;
        };
        let (session, extensions) = (session.clone(), extensions.clone());
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(stream);
            let hello = json!({"type": "hello", "protocol": PROTOCOL});
            write.write_all(format!("{hello}\n").as_bytes()).await?;
            let mut lines = BufReader::new(read).lines();
            while let Some(line) = lines.next_line().await? {
                let question: Value = serde_json::from_str(&line)?;
                let answer = match question["ask"].as_str() {
                    Some("page" | "names") => json!(session.answer(&question)),
                    Some("handled") => {
                        extensions.handled();
                        json!({})
                    }
                    _ => Value::Null,
                };
                write
                    .write_all(format!("{}\n", json!({"type": "answer", "answer": answer})).as_bytes())
                    .await?;
            }
            io::Result::Ok(())
        });
    }
}

fn start(dir: PathBuf, key: Option<RootKey>) -> Result<Blocker> {
    let runtime = Runtime::new()?;
    let events = Events { requests: dir.join("log-requests").exists(), kept: Some(&KEPT) };
    // Tests bring their own rules, root and hosts.
    let (rules, root) = (dir.join("rules.txt"), dir.join("site-ca.pem"));
    let store = match rules.exists() {
        true => None,
        false => Some(Arc::new(Store::open(&dir.join("lists"), lists::defaults())?)),
    };
    let lists = match &store {
        Some(store) => store.load(),
        None => vec![List { text: std::fs::read_to_string(rules)?, kind: ListKind::Ordinary }],
    };
    let roots = if root.exists() { vec![CertificateDer::from_pem_file(root)?] } else { Vec::new() };
    let mut overrides = HashMap::new();
    for line in std::fs::read_to_string(dir.join("hosts.txt")).unwrap_or_default().lines() {
        let (host, address) = line.split_once('=').ok_or("hosts.txt: HOST=IP:PORT")?;
        overrides.insert(host.to_owned(), Found { addresses: vec![address.parse()?], alias_of: None });
    }
    let filters = Arc::new(Filters::new(lists));
    let extensions = Arc::new(Extensions::default());
    let proxy = Arc::new(Proxy {
        filters: filters.clone(),
        authority: match key {
            Some(key) => Authority::with_key(&dir, key)?,
            None => Authority::open(&dir)?,
        },
        upstream: Upstream::new(roots, Pins::chrome())?,
        callers: Arc::new(Nobody),
        resolver: Resolver { overrides },
        events,
        extensions: Some(extensions.clone()),
    });
    let control = runtime.block_on(platform::listen(&dir))?;
    runtime.spawn(answer(control, Arc::new(filters.clone().session()), extensions.clone()));
    let update_lists = Arc::new(Notify::new());
    if let Some(store) = store.clone() {
        let fetch =
            Https { resolver: Resolver::default(), upstream: Upstream::new(Vec::new(), Pins::chrome())? };
        runtime.spawn(Updater { store, fetch, filters, events }.run(update_lists.clone()));
    }
    Ok(Blocker { runtime, proxy, store, update_lists, extensions })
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
    if BLOCKER.get().is_some() {
        return 0;
    }
    match start(dir, key) {
        Ok(blocker) => BLOCKER.set(blocker).map_or(1, |()| 0),
        Err(error) => {
            println!("{}", json!({"event": "not started", "why": error.to_string()}));
            1
        }
    }
}

/// A new connection to the blocker, which the caller must close. Negative if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn ad150_connect() -> c_int {
    let connect = || -> Option<c_int> {
        let blocker = BLOCKER.get()?;
        let (theirs, ours) = UnixStream::pair().ok()?;
        ours.set_nonblocking(true).ok()?;
        let _inside = blocker.runtime.enter();
        let ours = tokio::net::UnixStream::from_std(ours).ok()?;
        blocker.runtime.spawn(blocker.proxy.clone().converse(ours));
        Some(theirs.into_raw_fd())
    };
    connect().unwrap_or(-1)
}

/// Writes how the blocker is doing, a JSON object to a line, and returns the length. Nothing
/// if it is not running or `room` is too small. The first line is the totals, and the rest is
/// what happened since the last time. No sites are named.
///
/// # Safety
/// `out` must have `room` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad150_report(out: *mut u8, room: usize) -> usize {
    let Some(blocker) = BLOCKER.get() else { return 0 };
    let mut lines =
        companion::status(&blocker.proxy.filters, &blocker.extensions, blocker.store.as_deref()).to_string();
    for event in KEPT.take() {
        lines.push('\n');
        lines.push_str(&event.to_string());
    }
    if lines.len() > room {
        return 0;
    }
    unsafe { std::ptr::copy_nonoverlapping(lines.as_ptr(), out, lines.len()) };
    lines.len()
}

/// Fetches every filter list now, whether it is due or not.
#[unsafe(no_mangle)]
pub extern "C" fn ad150_update_lists() {
    if let Some(blocker) = BLOCKER.get() {
        blocker.update_lists.notify_one();
    }
}
