use crate::{
    authority::Authority,
    callers::{Caller, Callers},
    events::Events,
    extension::{self, Extensions},
    filter::Filters,
    http::{Body, address, empty, normalise, strip_hop_by_hop},
    in_page::InPage,
    intercept,
    pac::Pac,
    resolve::{Resolver, Unreachable},
    upstream::Upstream,
};
use http_body_util::BodyExt;
use hyper::{
    Method, Request, Response, StatusCode, Uri,
    body::Incoming,
    client::{self, conn::http1::SendRequest},
    header, server,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::json;
use std::{convert::Infallible, net::SocketAddr, sync::Arc};
use tokio::{
    io::{AsyncRead, AsyncWrite, copy_bidirectional},
    net::{TcpListener, TcpStream},
    sync::Mutex,
};

/// As many headers as Chrome takes.
const HEADER_COUNT: usize = 256;
/// Which browser it is, from the Mac app's network extension, the only one that `converse` serves.
const BROWSER: &str = "ad150-browser";

pub struct Proxy {
    pub filters: Arc<Filters>,
    pub in_page: InPage,
    pub authority: Authority,
    pub upstream: Upstream,
    pub callers: Arc<dyn Callers>,
    pub resolver: Resolver,
    pub events: Events,
    /// For the Mac and Windows apps: elsewhere the extension has a messaging host.
    pub extensions: Option<Arc<Extensions>>,
    /// For the Windows app, which has Windows send every program here.
    pub pac: Option<Pac>,
}

/// One connection to the proxy.
struct Conversation {
    caller: Caller,
    /// The last connection made for a plain request, and to where.
    last: Mutex<Option<(String, SendRequest<Incoming>)>>,
}

impl Proxy {
    pub async fn serve(self: Arc<Self>, listener: TcpListener) {
        loop {
            // An accept error (such as too many open files) concerns one connection.
            let Ok((stream, from)) = listener.accept().await else {
                tokio::task::yield_now().await;
                continue;
            };
            let proxy = self.clone();
            tokio::spawn(async move {
                // Hang up without a word: a stranger learns nothing about what is here.
                match proxy.who(&stream, from).await {
                    Caller::Stranger => proxy.events.request(|| json!({"event": "refused"})),
                    caller => proxy.converse_with(caller, stream).await,
                }
            });
        }
    }

    /// Serves one connection from a browser already known to be welcome.
    pub async fn converse(self: Arc<Self>, stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) {
        self.converse_with(Caller::Browser(None), stream).await;
    }

    async fn converse_with(
        self: Arc<Self>,
        caller: Caller,
        stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
    ) {
        let conversation = Arc::new(Conversation { caller, last: Mutex::default() });
        let service = service_fn(move |request| {
            let (proxy, conversation) = (self.clone(), conversation.clone());
            async move { Ok::<_, Infallible>(proxy.handle(request, &conversation).await) }
        });
        // Errors here mean the client went away.
        let _ = server::conn::http1::Builder::new()
            .preserve_header_case(true)
            .max_headers(HEADER_COUNT)
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades()
            .await;
    }

    async fn who(&self, stream: &TcpStream, from: SocketAddr) -> Caller {
        let (Ok(SocketAddr::V4(to)), SocketAddr::V4(from)) = (stream.local_addr(), from) else {
            return Caller::Stranger;
        };
        let callers = self.callers.clone();
        // Asking the system about every open file of a process can take a while.
        tokio::task::spawn_blocking(move || callers.who(from, to)).await.unwrap_or(Caller::Stranger)
    }

    async fn handle(
        self: Arc<Self>,
        mut request: Request<Incoming>,
        conversation: &Conversation,
    ) -> Response<Body> {
        let host = normalise(request.uri().host().unwrap_or(""));
        if host.is_empty() {
            return match &self.pac {
                Some(pac) => pac.answer(request.uri().path(), request.headers()),
                None => empty(StatusCode::BAD_REQUEST),
            };
        }
        let is_private = self.pac.as_ref().is_some_and(|pac| pac.never_decrypts(&host));
        if conversation.caller == Caller::Other || is_private {
            return self.pass(request, host, conversation).await;
        }
        if request.method() == Method::CONNECT {
            let port = request.uri().port_u16().unwrap_or(443);
            if let Some(extensions) = self.extensions.clone().filter(|_| host == extension::HOST) {
                let browser = match &conversation.caller {
                    Caller::Browser(Some(name)) => Some(name.clone()),
                    _ => {
                        request.headers().get(BROWSER).and_then(|name| name.to_str().ok()).map(str::to_owned)
                    }
                };
                let extension = Some((extensions, browser));
                tokio::spawn(async move {
                    if let Ok(client) = hyper::upgrade::on(request).await {
                        let _ = intercept::stand_in(&self.authority, client, &host, extension).await;
                    }
                });
                return empty(StatusCode::OK);
            }
            let found = self.resolver.connect(&host, port).await;
            if let Err(reason) = &found {
                let action = if matches!(reason, Unreachable::Hidden) { "hidden" } else { "unreachable" };
                self.events.request(|| json!({"event": "connection", "host": host, "action": action}));
            }
            if let Err(Unreachable::Failed(_)) = found {
                return empty(StatusCode::BAD_GATEWAY);
            }
            tokio::spawn(async move {
                if let Ok(client) = hyper::upgrade::on(request).await {
                    // Errors here mean one side went away.
                    let _ = match found {
                        Ok((server, alias_of)) => {
                            intercept::run(self, client, server, host, port, alias_of).await
                        }
                        Err(_) => intercept::stand_in(&self.authority, client, &host, None).await,
                    };
                }
            });
            return empty(StatusCode::OK);
        }

        let method = request.method().as_str();
        let port = request.uri().port_u16().unwrap_or(80);
        let path = request.uri().path_and_query().map_or("/", |path| path.as_str());
        let url = address("http", &host, port, path);
        let mut blocked = self.filters.blocks(method, &url, request.headers(), None);
        let mut server = None;
        if !blocked {
            server = self.resolver.connect(&host, port).await.ok();
            if let Some((_, Some(alias_of))) = &server {
                blocked = self.filters.blocks(method, &url, request.headers(), Some(alias_of));
            }
        }
        self.events.request(|| {
            let action = if blocked { "blocked" } else { "forwarded" };
            json!({"event": "request", "method": method, "host": host, "url": url, "action": action})
        });
        if blocked {
            return empty(StatusCode::FORBIDDEN);
        }
        match server {
            Some((server, _)) => {
                let headers = request.headers().clone();
                let script = self.in_page.prepare(&self.filters, &url, &mut request);
                match conversation.forward(request, server).await {
                    Ok(response) => self.in_page.finish(&self.filters, &url, &headers, script, response),
                    Err(_) => empty(StatusCode::BAD_GATEWAY),
                }
            }
            None => empty(StatusCode::BAD_GATEWAY),
        }
    }

    /// Takes a request where it wants to go, unread and unfiltered.
    async fn pass(
        &self,
        request: Request<Incoming>,
        host: String,
        conversation: &Conversation,
    ) -> Response<Body> {
        self.events.request(|| json!({"event": "connection", "host": host, "action": "passed"}));
        let is_tunnel = request.method() == Method::CONNECT;
        let port = request.uri().port_u16().unwrap_or(if is_tunnel { 443 } else { 80 });
        // Browsers keep web pages from reaching this machine by looking at addresses, and here they
        // cannot. Another program could connect there without ad150 too.
        let server = match conversation.caller {
            Caller::Other => self.resolver.connect_anywhere(&host, port).await,
            _ => self.resolver.connect(&host, port).await.map(|(server, _)| server),
        };
        let Ok(mut server) = server else {
            return empty(StatusCode::BAD_GATEWAY);
        };
        if !is_tunnel {
            return conversation
                .forward(request, server)
                .await
                .unwrap_or_else(|_| empty(StatusCode::BAD_GATEWAY));
        }
        tokio::spawn(async move {
            if let Ok(client) = hyper::upgrade::on(request).await {
                // An error means that one side went away.
                let _ = copy_bidirectional(&mut TokioIo::new(client), &mut server).await;
            }
        });
        empty(StatusCode::OK)
    }
}

impl Conversation {
    async fn forward(
        &self,
        mut request: Request<Incoming>,
        upstream: TcpStream,
    ) -> hyper::Result<Response<Body>> {
        let to = request.uri().authority().map(|to| to.as_str().to_ascii_lowercase()).unwrap_or_default();
        let path = request.uri().path_and_query().map_or("/", |path| path.as_str());
        if let Ok(uri) = path.parse::<Uri>() {
            *request.uri_mut() = uri;
        }
        strip_hop_by_hop(request.headers_mut());

        let mut last = self.last.lock().await;
        let mut sender = match last.take() {
            Some((same, sender))
                if same == to && !sender.is_closed() && signs_in_the_connection(&request) =>
            {
                sender
            }
            _ => connect(upstream).await?,
        };
        sender.ready().await?;
        let mut response = sender.send_request(request).await?;
        *last = Some((to, sender));
        strip_hop_by_hop(response.headers_mut());
        Ok(response.map(|body| body.boxed()))
    }
}

/// With these, which company networks use, the server signs in a connection and not a request. The steps of
/// it have to arrive over the same one.
fn signs_in_the_connection(request: &Request<Incoming>) -> bool {
    let kind = request.headers().get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());
    kind.and_then(|value| value.split(' ').next())
        .is_some_and(|kind| ["ntlm", "negotiate"].contains(&&*kind.to_ascii_lowercase()))
}

async fn connect(upstream: TcpStream) -> hyper::Result<SendRequest<Incoming>> {
    let (sender, connection) = client::conn::http1::Builder::new()
        .preserve_header_case(true)
        .max_headers(HEADER_COUNT)
        .handshake(TokioIo::new(upstream))
        .await?;
    tokio::spawn(connection);
    Ok(sender)
}
