#![allow(dead_code)] // Each test file uses a different part.

use ad150::{
    authority::Authority,
    callers::{Caller, Callers},
    events::Events,
    filter::{Filters, List, ListKind},
    in_page::InPage,
    pac::Pac,
    pins::Pins,
    proxy::Proxy,
    resolve::{Found, Resolver},
    upstream::Upstream,
};
use rustls_pki_types::CertificateDer;
use std::{
    net::{SocketAddr, SocketAddrV4},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// Takes everyone for the same.
struct Everyone(Caller);

impl Callers for Everyone {
    fn who(&self, _from: SocketAddrV4, _to: SocketAddrV4) -> Caller {
        self.0.clone()
    }
}

/// The app's own settings for putting scripts into pages, switched on whatever they say.
pub fn in_page() -> InPage {
    let settings = include_str!("../../data/in-page.json");
    let mut settings: serde_json::Value = serde_json::from_str(settings).unwrap();
    settings["enabled"] = true.into();
    InPage::parse(&settings.to_string(), include_str!("../../data/scriptlet-sources.json")).unwrap()
}

/// A folder of our own, removed at the end.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("ad150-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed));
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Running {
    pub address: SocketAddr,
    pub folder: Folder,
}

pub struct Settings<'a> {
    pub sites: &'a [(&'a str, SocketAddr)],
    pub roots: Vec<CertificateDer<'static>>,
    pub pins: Pins,
    pub caller: Caller,
    /// Has it be the proxy of the whole PC.
    pub pac: Option<Pac>,
    /// Besides the ones all tests have.
    pub rules: &'a str,
    pub in_page: InPage,
}

impl Default for Settings<'_> {
    fn default() -> Self {
        Self {
            sites: &[],
            roots: vec![],
            pins: Pins::chrome(),
            caller: Caller::Browser(None),
            pac: None,
            rules: "",
            in_page: InPage::off(),
        }
    }
}

/// Starts a proxy that blocks `||ads.test^` and anything under `/ads/`.
pub async fn start(settings: Settings<'_>) -> Running {
    let folder = Folder::new();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let proxy = Proxy {
        extensions: settings.pac.as_ref().map(|_| Arc::default()),
        pac: settings.pac,
        in_page: settings.in_page,
        filters: Arc::new(Filters::new([List {
            text: format!("||ads.test^\n/ads/*\n{}", settings.rules),
            kind: ListKind::Ordinary,
        }])),
        authority: Authority::open(&folder.0).unwrap(),
        upstream: Upstream::new(settings.roots, settings.pins).unwrap(),
        callers: Arc::new(Everyone(settings.caller)),
        resolver: Resolver {
            overrides: settings
                .sites
                .iter()
                .map(|(host, to)| (host.to_string(), Found { addresses: vec![*to], alias_of: None }))
                .collect(),
        },
        events: Events::default(),
    };
    tokio::spawn(Arc::new(proxy).serve(listener));
    Running { address, folder }
}

pub async fn read_head<S: AsyncRead + Unpin>(stream: &mut S) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.expect("connection closed before the head ended"));
    }
    String::from_utf8(head).unwrap()
}

pub async fn ask(stream: &mut TcpStream, line: &str, headers: &str) -> String {
    stream.write_all(format!("{line} HTTP/1.1\r\nHost: x\r\n{headers}\r\n").as_bytes()).await.unwrap();
    read_head(stream).await
}

/// Opens a tunnel to `host` as Chrome would.
pub async fn connect(proxy: &Running, host: &str) -> TcpStream {
    let mut stream = TcpStream::connect(proxy.address).await.unwrap();
    let head = ask(&mut stream, &format!("CONNECT {host}:443"), "").await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    stream
}
