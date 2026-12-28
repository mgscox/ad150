//! Opens a secure connection from Chrome, reads the requests inside it, and
//! passes on those that are not blocked.
//!
//! Chrome only ever sees our certificate for a site whose own certificate has
//! just been checked, or for a host that the network hides, where there is no site.
//! In every doubtful case the bytes go through untouched and Chrome judges the site
//! itself.

use crate::{
    authority::Authority,
    extension::Extensions,
    http::{Body, address, empty, normalise, strip_hop_by_hop},
    proxy::Proxy,
    tape::Tape,
};
use http_body_util::BodyExt;
use hyper::{
    Request, Response, StatusCode,
    body::Incoming,
    client,
    header::{self, HeaderValue},
    server,
    service::service_fn,
    upgrade::Upgraded,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use serde_json::json;
use std::{
    convert::Infallible,
    io,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use tokio::{
    io::{AsyncRead, AsyncWrite, copy_bidirectional},
    net::TcpStream,
    sync::{Mutex, oneshot},
};
use tokio_rustls::{LazyConfigAcceptor, rustls::server::Acceptor};

const TLS_HANDSHAKE: u8 = 0x16;
const H2: &[u8] = b"h2";
const HTTP1: &[u8] = b"http/1.1";

/// Chrome's own limits, so that nothing is slower or smaller for passing through here.
const STREAM_WINDOW: u32 = 6 * 1024 * 1024;
const CONNECTION_WINDOW: u32 = 15 * 1024 * 1024;
const HEADER_LIST: u32 = 256 * 1024;
const HEADER_COUNT: usize = 256;

type Client = Tape<TokioIo<Upgraded>>;

/// Deals with one CONNECT: `client` is Chrome, `server` is a fresh connection to the site.
pub async fn run(
    proxy: Arc<Proxy>,
    client: Upgraded,
    server: TcpStream,
    host: String,
    port: u16,
    alias_of: Option<String>,
) -> io::Result<()> {
    let report = |action: &str, reason: &str| {
        proxy
            .events
            .request(|| json!({"event": "connection", "host": host, "action": action, "reason": reason}))
    };
    let mut client = Tape::new(TokioIo::new(client));
    if client.peek().await? != TLS_HANDSHAKE {
        report("tunnelled", "not encrypted");
        return tunnel(client, server).await;
    }

    let hello = LazyConfigAcceptor::new(Acceptor::default(), client).await?;
    let (offered, name_differs) = {
        let hello = hello.client_hello();
        let offered: Vec<Vec<u8>> = hello.alpn().into_iter().flatten().map(<[u8]>::to_vec).collect();
        (offered, hello.server_name().is_some_and(|name| normalise(name) != host))
    };
    let spoken: Vec<_> = offered.iter().filter(|name| [H2, HTTP1].contains(&&name[..])).cloned().collect();

    let secured = if name_differs {
        Err("name differs")
    } else if !offered.is_empty() && spoken.is_empty() {
        Err("unknown protocol")
    } else {
        proxy.upstream.secure(&host, server, spoken).await
    };
    let server = match secured {
        Ok(server) => server,
        Err(reason) => {
            report("tunnelled", reason);
            let (server, _) = proxy.resolver.connect(&host, port).await?;
            return tunnel(hello.io, server).await;
        }
    };
    report("decrypted", "");

    let alpn = server.get_ref().1.alpn_protocol().map(<[u8]>::to_vec);
    let h2 = alpn.as_deref() == Some(H2);
    let config = proxy.authority.impersonate(&host, alpn).map_err(io::Error::other)?;
    let mut client = hello.into_stream(Arc::new(config)).await?;
    client.get_mut().0.stop();
    relay(proxy, client, server, Address { host, port, alias_of }, h2).await.map_err(io::Error::other)
}

/// Answers in place of a site: for the address that ad150's extensions use to reach it, with the name of
/// the browser that asks if that is known, or for a host that the network hides, turning down every request.
///
/// Refusing the connection would be simpler, but Safari would then try without the
/// proxy, and can spend minutes waiting for a server at 0.0.0.0.
pub async fn stand_in(
    authority: &Authority,
    client: Upgraded,
    host: &str,
    extension: Option<(Arc<Extensions>, Option<String>)>,
) -> io::Result<()> {
    let hello = LazyConfigAcceptor::new(Acceptor::default(), TokioIo::new(client)).await?;
    let alpn = {
        let offered: Vec<_> = hello.client_hello().alpn().into_iter().flatten().collect();
        [H2, HTTP1].into_iter().find(|name| offered.contains(name)).map(<[u8]>::to_vec)
    };
    let h2 = alpn.as_deref() == Some(H2);
    let config = authority.impersonate(host, alpn).map_err(io::Error::other)?;
    let client = TokioIo::new(hello.into_stream(Arc::new(config)).await?);
    let service = service_fn(move |request| {
        let extension = extension.clone();
        async move {
            Ok::<_, Infallible>(match extension {
                Some((extensions, browser)) => extensions.answer(request, browser.as_deref()).await,
                None => empty(StatusCode::FORBIDDEN),
            })
        }
    });
    if h2 {
        server::conn::http2::Builder::new(TokioExecutor::new()).serve_connection(client, service).await
    } else {
        server::conn::http1::Builder::new().serve_connection(client, service).await
    }
    .map_err(io::Error::other)
}

async fn tunnel(client: Client, mut server: TcpStream) -> io::Result<()> {
    copy_bidirectional(&mut client.rewind(), &mut server).await.map(|_| ())
}

enum Sender {
    // HTTP/1 answers in order, so one request at a time.
    Http1(Mutex<client::conn::http1::SendRequest<Incoming>>),
    Http2(client::conn::http2::SendRequest<Incoming>),
}

struct Address {
    host: String,
    port: u16,
    /// The server's own name, when `host` is only another name for it.
    alias_of: Option<String>,
}

struct Site {
    proxy: Arc<Proxy>,
    address: Address,
    sender: Sender,
    upgraded: AtomicBool,
}

async fn relay<C, S>(proxy: Arc<Proxy>, client: C, server: S, address: Address, h2: bool) -> hyper::Result<()>
where
    C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (closing, closed) = oneshot::channel::<()>();
    let server = TokioIo::new(server);
    let sender = if h2 {
        let (sender, connection) = client::conn::http2::Builder::new(TokioExecutor::new())
            .initial_stream_window_size(STREAM_WINDOW)
            .initial_connection_window_size(CONNECTION_WINDOW)
            .max_header_list_size(HEADER_LIST)
            .handshake(server)
            .await?;
        tokio::spawn(async move {
            let _ = connection.await;
            drop(closing);
        });
        Sender::Http2(sender)
    } else {
        let (sender, connection) = client::conn::http1::Builder::new()
            .preserve_header_case(true)
            .max_headers(HEADER_COUNT)
            // Chrome puts up with these, so sites get away with them.
            .allow_spaces_after_header_name_in_responses(true)
            .allow_obsolete_multiline_headers_in_responses(true)
            .ignore_invalid_headers_in_responses(true)
            .handshake(server)
            .await?;
        tokio::spawn(async move {
            let _ = connection.with_upgrades().await;
            drop(closing);
        });
        Sender::Http1(Mutex::new(sender))
    };

    let site = Arc::new(Site { proxy, address, sender, upgraded: AtomicBool::new(false) });
    let service = {
        let site = site.clone();
        service_fn(move |request| {
            let site = site.clone();
            async move { site.answer(request).await }
        })
    };
    let client = TokioIo::new(client);

    // When the site hangs up, so do we. Chrome then opens a new connection,
    // instead of sending its next request into a dead one.
    macro_rules! serve {
        ($connection:expr) => {{
            let mut connection = pin!($connection);
            tokio::select! {
                result = connection.as_mut() => return result,
                _ = closed => {}
            }
            if !site.upgraded.load(Relaxed) {
                connection.as_mut().graceful_shutdown();
            }
            connection.await
        }};
    }
    if h2 {
        serve!(
            server::conn::http2::Builder::new(TokioExecutor::new())
                .auto_date_header(false)
                .initial_stream_window_size(STREAM_WINDOW)
                .initial_connection_window_size(CONNECTION_WINDOW)
                .max_header_list_size(HEADER_LIST)
                .serve_connection(client, service)
        )
    } else {
        serve!(
            server::conn::http1::Builder::new()
                .auto_date_header(false)
                .preserve_header_case(true)
                .max_headers(HEADER_COUNT)
                .serve_connection(client, service)
                .with_upgrades()
        )
    }
}

impl Site {
    /// The address asked for, if it belongs to this connection.
    fn url(&self, request: &Request<Incoming>) -> Option<String> {
        let authority = match request.uri().authority() {
            Some(authority) => authority.clone(),
            None => request.headers().get(header::HOST)?.to_str().ok()?.parse().ok()?,
        };
        let Address { host, port, .. } = &self.address;
        let ours = normalise(authority.host()) == *host && authority.port_u16().unwrap_or(443) == *port;
        let path = request.uri().path_and_query().map_or("/", |path| path.as_str());
        ours.then(|| address("https", host, *port, path))
    }

    async fn answer(&self, mut request: Request<Incoming>) -> hyper::Result<Response<Body>> {
        let Some(url) = self.url(&request) else {
            return Ok(empty(StatusCode::MISDIRECTED_REQUEST));
        };
        let method = request.method().as_str();
        let blocked =
            self.proxy.filters.blocks(method, &url, request.headers(), self.address.alias_of.as_deref());
        self.proxy.events.request(|| {
            let action = if blocked { "blocked" } else { "forwarded" };
            json!({"event": "request", "method": method, "host": self.address.host, "url": url, "action": action})
        });
        if blocked {
            return Ok(empty(StatusCode::FORBIDDEN));
        }
        let headers = request.headers().clone();
        let Proxy { filters, in_page, .. } = &*self.proxy;
        let script = in_page.prepare(filters, &url, &mut request);
        let response = self.send(request).await?;
        Ok(in_page.finish(filters, &url, &headers, script, response))
    }

    async fn send(&self, request: Request<Incoming>) -> hyper::Result<Response<Body>> {
        // An error drops the connection, or resets the stream. That is what
        // Chrome would have met, and it knows when to try again.
        match &self.sender {
            Sender::Http1(sender) => self.send_http1(sender, request).await,
            Sender::Http2(sender) => {
                let mut sender = sender.clone();
                sender.ready().await?;
                Ok(sender.send_request(request).await?.map(|body| body.boxed()))
            }
        }
    }

    async fn send_http1(
        &self,
        sender: &Mutex<client::conn::http1::SendRequest<Incoming>>,
        mut request: Request<Incoming>,
    ) -> hyper::Result<Response<Body>> {
        let upgrade = request.headers().get(header::UPGRADE).cloned();
        let ours = upgrade.is_some().then(|| hyper::upgrade::on(&mut request));
        strip_hop_by_hop(request.headers_mut());
        restore_upgrade(request.headers_mut(), upgrade);

        let mut sender = sender.lock().await;
        sender.ready().await?;
        let mut response = sender.send_request(request).await?;
        drop(sender);

        let switching = response.status() == StatusCode::SWITCHING_PROTOCOLS;
        let upgrade = response.headers().get(header::UPGRADE).cloned().filter(|_| switching);
        if let (true, Some(ours)) = (switching, ours) {
            self.upgraded.store(true, Relaxed);
            let theirs = hyper::upgrade::on(&mut response);
            tokio::spawn(async move {
                if let (Ok(ours), Ok(theirs)) = tokio::join!(ours, theirs) {
                    let _ = copy_bidirectional(&mut TokioIo::new(ours), &mut TokioIo::new(theirs)).await;
                }
            });
        }
        strip_hop_by_hop(response.headers_mut());
        restore_upgrade(response.headers_mut(), upgrade);
        Ok(response.map(|body| body.boxed()))
    }
}

fn restore_upgrade(headers: &mut header::HeaderMap, upgrade: Option<HeaderValue>) {
    if let Some(upgrade) = upgrade {
        headers.insert(header::UPGRADE, upgrade);
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    }
}
