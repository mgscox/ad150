use crate::{
    authority::Authority,
    callers::Callers,
    events::Events,
    extension::{self, Extensions},
    filter::Filters,
    http::{Body, address, empty, normalise, strip_hop_by_hop},
    in_page::InPage,
    intercept,
    resolve::{Resolver, Unreachable},
    upstream::Upstream,
};
use http_body_util::BodyExt;
use hyper::{
    Method, Request, Response, StatusCode, Uri, body::Incoming, client, server, service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::json;
use std::{convert::Infallible, net::SocketAddr, sync::Arc};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpListener, TcpStream},
};

pub struct Proxy {
    pub filters: Arc<Filters>,
    pub in_page: InPage,
    pub authority: Authority,
    pub upstream: Upstream,
    pub callers: Arc<dyn Callers>,
    pub resolver: Resolver,
    pub events: Events,
    /// Only for the Mac app: elsewhere the extension has a messaging host.
    pub extensions: Option<Arc<Extensions>>,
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
                if !proxy.admits(&stream, from).await {
                    proxy.events.request(|| json!({"event": "refused"}));
                    return;
                }
                proxy.converse(stream).await;
            });
        }
    }

    /// Serves one connection from a caller already known to be welcome.
    pub async fn converse(self: Arc<Self>, stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) {
        let service = service_fn(move |request| {
            let proxy = self.clone();
            async move { Ok::<_, Infallible>(proxy.handle(request).await) }
        });
        // Errors here mean the client went away.
        let _ = server::conn::http1::Builder::new()
            .preserve_header_case(true)
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades()
            .await;
    }

    async fn admits(&self, stream: &TcpStream, from: SocketAddr) -> bool {
        let (Ok(SocketAddr::V4(to)), SocketAddr::V4(from)) = (stream.local_addr(), from) else {
            return false;
        };
        let callers = self.callers.clone();
        // Asking the system about every open file of a process can take a while.
        tokio::task::spawn_blocking(move || callers.admit(from, to)).await.unwrap_or(false)
    }

    async fn handle(self: Arc<Self>, mut request: Request<Incoming>) -> Response<Body> {
        let host = normalise(request.uri().host().unwrap_or(""));
        if host.is_empty() {
            return empty(StatusCode::BAD_REQUEST);
        }
        if request.method() == Method::CONNECT {
            let port = request.uri().port_u16().unwrap_or(443);
            if let Some(extensions) = self.extensions.clone().filter(|_| host == extension::HOST) {
                tokio::spawn(async move {
                    if let Ok(client) = hyper::upgrade::on(request).await {
                        let _ = intercept::stand_in(&self.authority, client, &host, Some(extensions)).await;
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
                match forward(request, server).await {
                    Ok(response) => self.in_page.finish(&self.filters, &url, &headers, script, response),
                    Err(_) => empty(StatusCode::BAD_GATEWAY),
                }
            }
            None => empty(StatusCode::BAD_GATEWAY),
        }
    }
}

async fn forward(mut request: Request<Incoming>, upstream: TcpStream) -> hyper::Result<Response<Body>> {
    let (mut sender, connection) = client::conn::http1::Builder::new()
        .preserve_header_case(true)
        .handshake(TokioIo::new(upstream))
        .await?;
    tokio::spawn(connection);

    let path = request.uri().path_and_query().map_or("/", |path| path.as_str());
    if let Ok(uri) = path.parse::<Uri>() {
        *request.uri_mut() = uri;
    }
    strip_hop_by_hop(request.headers_mut());
    let mut response = sender.send_request(request).await?;
    strip_hop_by_hop(response.headers_mut());
    Ok(response.map(|body| body.boxed()))
}
