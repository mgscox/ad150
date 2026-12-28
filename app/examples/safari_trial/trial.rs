//! The proxy for the Safari trial. Not part of the product.
//!
//! Runs as two processes. The first only watches the second and kills it if it stops
//! answering: Safari and other apps wait for a frozen proxy, but not for a missing one.

use ad150::{
    authority::Authority,
    callers::{Caller, Callers},
    events::Events,
    filter::{Filters, List, ListKind, Session},
    in_page::InPage,
    link::{self, PROTOCOL},
    lists::{self, Https, InUse, Store, Updater},
    pins::Pins,
    platform::{self, Listener, Stream, is_signed_as},
    process,
    proxy::Proxy,
    resolve::{Found, Resolver},
    upstream::Upstream,
};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use serde_json::{Value, json};
use std::{
    collections::HashMap, error::Error, io, io::Read, net::SocketAddrV4, path::PathBuf, process::Stdio,
    sync::Arc,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::mpsc,
};

const USAGE: &str = "usage: safari_trial --dir DIR --pac FILE [--port N] [--pac-port N] [--log-requests]
                    [--filter-list FILE]... [--trusted-list FILE]... [--hosts-list FILE]...
                    [--lists DIR]  keeps the default lists there, up to date
For tests: [--app-of PID] [--resolve HOST=IP:PORT]... [--trust-root FILE]...";

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

unsafe extern "C" {
    /// Private to macOS: which app a helper process is working for.
    safe fn responsibility_get_pid_responsible_for_pid(pid: i32) -> i32;
}

/// Safari's network connections, which a helper belonging to macOS makes for it.
struct Safari {
    /// Tests name another app that uses the same engine.
    instead: Option<i32>,
}

impl Callers for Safari {
    fn who(&self, from: SocketAddrV4, to: SocketAddrV4) -> Caller {
        // These helpers are children of launchd.
        let is_safari = platform::children(1)
            .into_iter()
            // Paths prove nothing. This only saves looking closely at everything else.
            .filter(|pid| {
                libproc::proc_pid::pidpath(*pid)
                    .is_ok_and(|path| path.ends_with("/com.apple.WebKit.Networking"))
            })
            .filter(|pid| process::family_owns_connection(*pid, from, to))
            .any(|pid| {
                let app = responsibility_get_pid_responsible_for_pid(pid);
                is_signed_as(pid, r#"identifier "com.apple.WebKit.Networking" and anchor apple"#)
                    && match self.instead {
                        Some(instead) => app == instead,
                        None => is_signed_as(app, r#"identifier "com.apple.Safari" and anchor apple"#),
                    }
            });
        if is_safari { Caller::Browser(None) } else { Caller::Stranger }
    }
}

/// Answers the extension, and the process watching this one.
async fn answer(mut listener: Listener, session: Arc<Session>) {
    loop {
        let Ok(stream) = listener.accept().await else {
            tokio::task::yield_now().await;
            continue;
        };
        let session = session.clone();
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(stream);
            let hello = json!({"type": "hello", "protocol": PROTOCOL});
            write.write_all(format!("{hello}\n").as_bytes()).await?;
            let mut lines = BufReader::new(read).lines();
            while let Some(line) = lines.next_line().await? {
                let question: Value = serde_json::from_str(&line)?;
                // Anything running as this user can get here, so nothing here changes a setting.
                let reply = match question["ask"].as_str() {
                    Some("page" | "names") => json!({"type": "answer", "answer": session.answer(&question)}),
                    _ => json!({"type": "pong"}),
                };
                write.write_all(format!("{reply}\n").as_bytes()).await?;
            }
            io::Result::Ok(())
        });
    }
}

/// Hands out the rules file, which says port 0 where the proxy's belongs. Every app that follows the Mac's proxy setting reads it.
async fn serve_pac(listener: TcpListener, pac: String) {
    let reply: Arc<str> = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/x-ns-proxy-autoconfig\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{pac}",
        pac.len()
    )
    .into();
    loop {
        let Ok((mut stream, _)) = listener.accept().await else {
            tokio::task::yield_now().await;
            continue;
        };
        let reply = reply.clone();
        tokio::spawn(async move {
            let (read, mut write) = stream.split();
            let mut lines = BufReader::new(read).lines();
            while lines.next_line().await?.is_some_and(|line| !line.is_empty()) {}
            write.write_all(reply.as_bytes()).await
        });
    }
}

async fn watch(dir: PathBuf) -> Result<()> {
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .args(std::env::args_os().skip(1))
        .arg("--serve")
        .stdin(Stdio::piped()) // Closes if this process dies, which ends the other.
        .spawn()?;
    let pid = child.id() as i32;
    let _open = child.stdin.take(); // Waiting for a child closes its input otherwise.
    let (_ask, questions) = mpsc::channel(1);
    let (out, mut messages) = mpsc::channel(8);
    let connect = move || {
        let dir = dir.clone();
        async move { platform::connect(&dir).await }
    };
    // Our own child, whose id is ours until it is waited for.
    let kill = move |_: &Stream| platform::kill(pid);
    tokio::spawn(link::supervise(connect, kill, questions, out));
    tokio::spawn(async move { while messages.recv().await.is_some() {} });
    let status = tokio::task::spawn_blocking(move || child.wait()).await??;
    println!("{}", json!({"event": "stopped", "why": status.to_string()}));
    std::process::exit(1)
}

#[tokio::main]
pub async fn main() -> Result<()> {
    let (mut port, mut pac_port, mut requests, mut serve) = (0u16, 0u16, false, false);
    let (mut dir, mut pac, mut instead, mut store) = (None, None, None, None);
    let (mut lists, mut roots, mut overrides) = (Vec::new(), Vec::new(), HashMap::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(USAGE);
        match arg.as_str() {
            "--serve" => serve = true,
            "--dir" => dir = Some(PathBuf::from(value()?)),
            "--pac" => pac = Some(value()?),
            "--port" => port = value()?.parse()?,
            "--pac-port" => pac_port = value()?.parse()?,
            "--log-requests" => requests = true,
            "--app-of" => instead = Some(responsibility_get_pid_responsible_for_pid(value()?.parse()?)),
            "--lists" => store = Some(PathBuf::from(value()?)),
            "--trusted-list" => lists.push((value()?, ListKind::Trusted)),
            "--hosts-list" => lists.push((value()?, ListKind::Hosts)),
            "--filter-list" => lists.push((value()?, ListKind::Ordinary)),
            "--trust-root" => roots.push(CertificateDer::from_pem_file(value()?)?),
            "--resolve" => {
                let rule = value()?;
                let (host, address) = rule.split_once('=').ok_or(USAGE)?;
                overrides
                    .insert(host.to_owned(), Found { addresses: vec![address.parse()?], alias_of: None });
            }
            _ => return Err(USAGE.into()),
        }
    }
    let dir = dir.ok_or(USAGE)?;
    if !serve {
        return watch(dir).await;
    }
    std::thread::spawn(|| {
        let _ = io::stdin().read(&mut [0]);
        std::process::exit(0)
    });

    let pac = std::fs::read_to_string(pac.ok_or(USAGE)?)?;
    let lists = lists.into_iter().map(|(path, kind)| Ok(List { text: std::fs::read_to_string(path)?, kind }));
    let mut lists = lists.collect::<io::Result<Vec<_>>>()?;
    let store = store.map(|dir| Store::open(&dir, lists::defaults())).transpose()?.map(Arc::new);
    lists.extend(store.iter().flat_map(|store| store.load()));
    let filters = Arc::new(Filters::new(lists));
    let proxy = Arc::new(Proxy {
        extensions: None,
        pac: None,
        filters: filters.clone(),
        in_page: InPage::off(),
        authority: Authority::open(&dir)?,
        upstream: Upstream::new(roots, Pins::chrome())?,
        callers: Arc::new(Safari { instead }),
        resolver: Resolver { overrides },
        events: Events { requests, kept: None },
    });
    let proxy_listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let pac_listener = TcpListener::bind(("127.0.0.1", pac_port)).await?;
    let (port, pac_port) = (proxy_listener.local_addr()?.port(), pac_listener.local_addr()?.port());
    let control = platform::listen(&dir).await?;
    tokio::spawn(answer(control, Arc::new(filters.clone().session())));
    tokio::spawn(serve_pac(pac_listener, pac.replace("const PORT = 0;", &format!("const PORT = {port};"))));
    println!(
        "{}",
        json!({"event": "listening", "port": port, "pacPort": pac_port, "pid": std::process::id()})
    );
    if let Some(store) = store {
        let fetch =
            Https { resolver: Resolver::default(), upstream: Upstream::new(Vec::new(), Pins::chrome())? };
        tokio::spawn(
            Updater {
                lists: Arc::new(InUse::new(store, filters, true, |_, _| true)),
                fetch,
                events: Events { requests, kept: None },
            }
            .run(Arc::default()),
        );
    }
    proxy.serve(proxy_listener).await;
    Ok(())
}
