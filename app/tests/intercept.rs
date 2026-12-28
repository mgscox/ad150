//! Chrome's side is played by a TLS client that notes which certificate it is
//! shown and trusts anything, so a test can tell ours from the site's own.

mod common;

use ad150::{
    callers::Caller,
    lists::{Fetch, Https},
    pac::Pac,
    pins::{Pins, fingerprint},
    resolve::{Found, Resolver},
    upstream::Upstream,
};
use common::*;
use http_body_util::{BodyExt, Empty};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    client, server,
    service::service_fn,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject};
use std::{
    convert::Infallible,
    net::SocketAddr,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{
    TlsAcceptor, TlsConnector,
    client::TlsStream,
    rustls::{
        self, ClientConfig, DigitallySignedStruct, RootCertStore, ServerConfig, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::aws_lc_rs,
        server::WebPkiClientVerifier,
    },
};

const DAY: Duration = Duration::from_secs(86_400);

struct Ca {
    certificate: CertificateDer<'static>,
    issuer: Issuer<'static, KeyPair>,
}

fn ca() -> Ca {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let certificate = params.self_signed(&key).unwrap().into();
    Ca { certificate, issuer: Issuer::new(params, key) }
}

#[derive(Clone, Copy)]
enum Flaw {
    None,
    Expired,
    WrongHost,
    SelfSigned,
    UnknownIssuer,
}

fn certificate(ca: &Ca, flaw: Flaw) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let key = KeyPair::generate().unwrap();
    let name = if matches!(flaw, Flaw::WrongHost) { "elsewhere.test" } else { "site.test" };
    let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
    // Without a name of its own it has the issuer's, and Windows takes it for self-signed.
    params.distinguished_name.push(DnType::CommonName, name);
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let end = if matches!(flaw, Flaw::Expired) { SystemTime::now() - DAY } else { SystemTime::now() + DAY };
    params.not_before = (end - DAY * 3).into();
    params.not_after = end.into();
    let signed = match flaw {
        Flaw::SelfSigned => params.self_signed(&key),
        Flaw::UnknownIssuer => params.signed_by(&key, &self::ca().issuer),
        _ => params.signed_by(&key, &ca.issuer),
    };
    (signed.unwrap().into(), PrivateKeyDer::Pkcs8(key.serialize_der().into()))
}

/// A site that answers with the address it was asked for, and echoes WebSockets.
async fn site(ca: &Ca, flaw: Flaw, alpn: &[&[u8]], wants_client_certificate: bool) -> (SocketAddr, Vec<u8>) {
    site_sending(ca, flaw, alpn, wants_client_certificate, vec![]).await
}

/// As `site`, but sends `extra` certificates along with its own.
async fn site_sending(
    ca: &Ca,
    flaw: Flaw,
    alpn: &[&[u8]],
    wants_client_certificate: bool,
    extra: Vec<CertificateDer<'static>>,
) -> (SocketAddr, Vec<u8>) {
    let (certificate, key) = certificate(ca, flaw);
    let fingerprint = certificate.to_vec();
    let builder = ServerConfig::builder_with_provider(aws_lc_rs::default_provider().into())
        .with_safe_default_protocol_versions()
        .unwrap();
    let builder = if wants_client_certificate {
        let mut roots = RootCertStore::empty();
        roots.add(ca.certificate.clone()).unwrap();
        let verifier =
            WebPkiClientVerifier::builder_with_provider(roots.into(), aws_lc_rs::default_provider().into())
                .allow_unauthenticated()
                .build()
                .unwrap();
        builder.with_client_cert_verifier(verifier)
    } else {
        builder.with_no_client_auth()
    };
    let mut config = builder.with_single_cert([vec![certificate], extra].concat(), key).unwrap();
    config.alpn_protocols = alpn.iter().map(|name| name.to_vec()).collect();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(stream) = acceptor.accept(stream).await else { return };
                let h2 = stream.get_ref().1.alpn_protocol() == Some(b"h2");
                let stream = TokioIo::new(stream);
                if h2 {
                    let builder = server::conn::http2::Builder::new(TokioExecutor::new());
                    let _ = builder.serve_connection(stream, service_fn(reply)).await;
                } else {
                    let builder = server::conn::http1::Builder::new();
                    let _ = builder.serve_connection(stream, service_fn(reply)).with_upgrades().await;
                }
            });
        }
    });
    (address, fingerprint)
}

async fn reply(mut request: Request<Incoming>) -> Result<Response<String>, Infallible> {
    if request.headers().contains_key("upgrade") {
        let upgrade = hyper::upgrade::on(&mut request);
        tokio::spawn(async move {
            let (mut read, mut write) = tokio::io::split(TokioIo::new(upgrade.await.unwrap()));
            let _ = tokio::io::copy(&mut read, &mut write).await;
        });
        let response =
            Response::builder().status(101).header("upgrade", "websocket").header("connection", "Upgrade");
        return Ok(response.body(String::new()).unwrap());
    }
    Ok(Response::new(format!("{:?} {}", request.version(), request.uri().path())))
}

#[derive(Debug)]
struct TrustsAnything;

impl ServerCertVerifier for TrustsAnything {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        aws_lc_rs::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

async fn secure(
    stream: TcpStream,
    name: &str,
    config: ClientConfig,
) -> std::io::Result<TlsStream<TcpStream>> {
    let name = ServerName::try_from(name.to_owned()).unwrap();
    TlsConnector::from(Arc::new(config)).connect(name, stream).await
}

fn builder() -> rustls::ConfigBuilder<ClientConfig, rustls::WantsVerifier> {
    ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
        .with_safe_default_protocol_versions()
        .unwrap()
}

/// Connects through the proxy. Returns the certificate shown as well.
async fn visit(proxy: &Running, name: &str, alpn: &[&[u8]]) -> (TlsStream<TcpStream>, Vec<u8>) {
    let mut config = builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(TrustsAnything))
        .with_no_client_auth();
    config.alpn_protocols = alpn.iter().map(|name| name.to_vec()).collect();
    let stream = secure(connect(proxy, "site.test").await, name, config).await.unwrap();
    let shown = stream.get_ref().1.peer_certificates().unwrap()[0].to_vec();
    (stream, shown)
}

async fn http1(stream: &mut TlsStream<TcpStream>, path: &str, headers: &str) -> String {
    let request = format!("GET {path} HTTP/1.1\r\nHost: site.test\r\n{headers}\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    read_head(stream).await
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_by_address_inside_an_encrypted_connection() {
    let ca = ca();
    let (address, theirs) = site(&ca, Flaw::None, &[b"http/1.1"], false).await;
    let proxy = start(Settings {
        sites: &[("site.test", address)],
        roots: vec![ca.certificate],
        ..Default::default()
    })
    .await;
    let (mut stream, shown) = visit(&proxy, "site.test", &[b"h2", b"http/1.1"]).await;
    assert_ne!(shown, theirs);
    assert_eq!(stream.get_ref().1.alpn_protocol(), Some(&b"http/1.1"[..]));

    assert!(http1(&mut stream, "/ads/1.js", "").await.starts_with("HTTP/1.1 403"));
    let head = http1(&mut stream, "/news", "").await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let mut body = [0; "HTTP/1.1 /news".len()];
    stream.read_exact(&mut body).await.unwrap();
    assert_eq!(&body, b"HTTP/1.1 /news");
}

#[tokio::test(flavor = "multi_thread")]
async fn speaks_http2_when_the_site_does() {
    let ca = ca();
    let (address, _) = site(&ca, Flaw::None, &[b"h2", b"http/1.1"], false).await;
    let proxy = start(Settings {
        sites: &[("site.test", address)],
        roots: vec![ca.certificate],
        ..Default::default()
    })
    .await;
    let (stream, _) = visit(&proxy, "site.test", &[b"h2", b"http/1.1"]).await;
    let (sender, connection) =
        client::conn::http2::handshake::<_, _, Empty<Bytes>>(TokioExecutor::new(), TokioIo::new(stream))
            .await
            .unwrap();
    tokio::spawn(connection);
    let get = |url: &str| {
        let mut sender = sender.clone();
        let request = Request::get(url).body(Empty::new()).unwrap();
        async move { sender.send_request(request).await.unwrap() }
    };
    let (blocked, allowed, misdirected) = tokio::join!(
        get("https://site.test/ads/1.js"),
        get("https://site.test/news"),
        get("https://other.test/news")
    );
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
    assert_eq!(misdirected.status(), StatusCode::MISDIRECTED_REQUEST);
    assert_eq!(allowed.into_body().collect().await.unwrap().to_bytes(), "HTTP/2.0 /news");
}

#[tokio::test(flavor = "multi_thread")]
async fn carries_websockets() {
    let ca = ca();
    let (address, _) = site(&ca, Flaw::None, &[], false).await;
    let proxy = start(Settings {
        sites: &[("site.test", address)],
        roots: vec![ca.certificate],
        ..Default::default()
    })
    .await;
    let (mut stream, _) = visit(&proxy, "site.test", &[b"http/1.1"]).await;
    let head = http1(&mut stream, "/socket", "Connection: Upgrade\r\nUpgrade: websocket\r\n").await;
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    stream.write_all(b"ping").await.unwrap();
    let mut echo = [0; 4];
    stream.read_exact(&mut echo).await.unwrap();
    assert_eq!(&echo, b"ping");
}

#[tokio::test(flavor = "multi_thread")]
async fn shows_the_sites_own_certificate_when_it_is_bad() {
    for flaw in [Flaw::Expired, Flaw::WrongHost, Flaw::SelfSigned, Flaw::UnknownIssuer] {
        let ca = ca();
        let (address, theirs) = site(&ca, flaw, &[b"http/1.1"], false).await;
        let proxy = start(Settings {
            sites: &[("site.test", address)],
            roots: vec![ca.certificate],
            ..Default::default()
        })
        .await;
        let (mut stream, shown) = visit(&proxy, "site.test", &[b"http/1.1"]).await;
        assert_eq!(shown, theirs, "flaw {}", flaw as u8);
        // Not decrypted, so not filtered: a browser that goes on regardless gets the site.
        assert!(http1(&mut stream, "/ads/1.js", "").await.starts_with("HTTP/1.1 200"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn leaves_client_certificates_to_the_browser() {
    let ca = ca();
    let (address, theirs) = site(&ca, Flaw::None, &[b"http/1.1"], true).await;
    let proxy = start(Settings {
        sites: &[("site.test", address)],
        roots: vec![ca.certificate],
        ..Default::default()
    })
    .await;
    // Twice, because a resumed session would not be asked again.
    for _ in 0..2 {
        let (_, shown) = visit(&proxy, "site.test", &[b"http/1.1"]).await;
        assert_eq!(shown, theirs);
    }
}

/// The certificate shown for `name` when ad150 is the proxy of the whole PC.
async fn shown_to(caller: Caller, name: &str) -> (Vec<u8>, Vec<u8>) {
    let ca = ca();
    let (address, theirs) = site(&ca, Flaw::None, &[b"http/1.1"], false).await;
    let proxy = start(Settings {
        sites: &[(name, address)],
        roots: vec![ca.certificate],
        caller,
        pac: Some(Pac::new(1)),
        ..Default::default()
    })
    .await;
    let config = builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(TrustsAnything))
        .with_no_client_auth();
    let mut stream = secure(connect(&proxy, name).await, name, config).await.unwrap();
    let shown = stream.get_ref().1.peer_certificates().unwrap()[0].to_vec();
    if shown == theirs {
        assert!(http1(&mut stream, "/ads/1.js", "").await.starts_with("HTTP/1.1 200"));
    }
    (shown, theirs)
}

#[tokio::test(flavor = "multi_thread")]
async fn as_the_proxy_of_the_pc_decrypts_browsers_only() {
    let (shown, theirs) = shown_to(Caller::Browser, "site.test").await;
    assert_ne!(shown, theirs);
    let (shown, theirs) = shown_to(Caller::Other, "site.test").await;
    assert_eq!(shown, theirs);
    // The script sends these past the proxy, but a browser might not go by it.
    let (shown, theirs) = shown_to(Caller::Browser, "www.paypal.com").await;
    assert_eq!(shown, theirs);
}

#[tokio::test(flavor = "multi_thread")]
async fn does_not_decrypt_when_the_name_inside_differs() {
    let ca = ca();
    let (address, theirs) = site(&ca, Flaw::None, &[b"http/1.1"], false).await;
    let proxy = start(Settings {
        sites: &[("site.test", address)],
        roots: vec![ca.certificate],
        ..Default::default()
    })
    .await;
    let (_, shown) = visit(&proxy, "hidden.test", &[b"http/1.1"]).await;
    assert_eq!(shown, theirs);
}

#[cfg(unix)]
fn only_this_user_can_open(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777 == 0o600
}

#[cfg(windows)]
fn only_this_user_can_open(path: &Path) -> bool {
    let run = |command: &mut std::process::Command| {
        String::from_utf8_lossy(&command.output().unwrap().stdout).trim().to_lowercase()
    };
    // Lists everyone the file has permissions for, as `computer\user:(F)`.
    let listed = run(std::process::Command::new("icacls").arg(path));
    let user = run(&mut std::process::Command::new("whoami"));
    listed.matches(":(").count() == 1 && listed.contains(&format!("{user}:("))
}

#[tokio::test(flavor = "multi_thread")]
async fn makes_a_root_once_and_keeps_its_key_private() {
    let ca = ca();
    let (address, _) = site(&ca, Flaw::None, &[b"http/1.1"], false).await;
    let proxy = start(Settings {
        sites: &[("site.test", address)],
        roots: vec![ca.certificate],
        ..Default::default()
    })
    .await;
    let root = CertificateDer::from_pem_file(proxy.folder.0.join("root.pem")).unwrap();
    // A client that trusts only our root, and checks properly, is satisfied.
    let mut roots = RootCertStore::empty();
    roots.add(root.clone()).unwrap();
    let config = builder().with_root_certificates(roots).with_no_client_auth();
    secure(connect(&proxy, "site.test").await, "site.test", config).await.unwrap();

    assert!(only_this_user_can_open(&proxy.folder.0.join("root-key.pem")));
    ad150::authority::Authority::open(&proxy.folder.0).unwrap();
    assert_eq!(CertificateDer::from_pem_file(proxy.folder.0.join("root.pem")).unwrap(), root);
}

/// Whether the proxy decrypts `site.test` when Chrome expects the key of `expected`.
async fn decrypts_when_pinned(
    ca: &Ca,
    expected: &Ca,
    refused: Option<&Ca>,
    extra: Vec<CertificateDer<'static>>,
) -> bool {
    let (address, theirs) = site_sending(ca, Flaw::None, &[b"http/1.1"], false, extra).await;
    let key = |ca: &Ca| fingerprint(&ca.certificate).unwrap();
    let pins = serde_json::json!({
        "sets": {"set": {"expected": [key(expected)], "refused": refused.map(key).as_slice()}},
        "hosts": {"site.test": {"set": "set", "subdomains": true}},
    });
    let proxy = start(Settings {
        sites: &[("site.test", address)],
        roots: vec![ca.certificate.clone()],
        pins: Pins::parse(&pins.to_string()).unwrap(),
        ..Default::default()
    })
    .await;
    visit(&proxy, "site.test", &[b"http/1.1"]).await.1 != theirs
}

#[tokio::test(flavor = "multi_thread")]
async fn decrypts_a_pinned_site_only_with_a_key_chrome_expects() {
    let (ours, other) = (ca(), ca());
    // The root is not sent, so this also shows that the verified chain is used.
    assert!(decrypts_when_pinned(&ours, &ours, None, vec![]).await);
    assert!(!decrypts_when_pinned(&ours, &other, None, vec![]).await);
    assert!(!decrypts_when_pinned(&ours, &ours, Some(&ours), vec![]).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn is_not_fooled_by_an_expected_certificate_sent_along_unused() {
    let (ours, other) = (ca(), ca());
    assert!(!decrypts_when_pinned(&ours, &other, None, vec![other.certificate.clone()]).await);
}

fn list_fetcher(ca: &Ca, address: SocketAddr) -> Https {
    let found = Found { addresses: vec![address], alias_of: None };
    Https {
        resolver: Resolver { overrides: [("site.test".to_owned(), found)].into() },
        upstream: Upstream::new(vec![ca.certificate.clone()], Pins::chrome()).unwrap(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn fetches_lists_only_from_servers_that_prove_who_they_are() {
    let ca = ca();
    let (address, _) = site(&ca, Flaw::None, &[b"http/1.1"], false).await;
    let lists = list_fetcher(&ca, address);
    assert_eq!(lists.fetch("https://site.test/list.txt").await.unwrap(), "HTTP/1.1 /list.txt");
    assert!(lists.fetch("http://site.test/list.txt").await.is_err());
    for flaw in [Flaw::Expired, Flaw::WrongHost, Flaw::SelfSigned, Flaw::UnknownIssuer] {
        let (address, _) = site(&ca, flaw, &[b"http/1.1"], false).await;
        assert!(list_fetcher(&ca, address).fetch("https://site.test/list.txt").await.is_err());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_lists_cut_short_and_error_pages() {
    let ca = ca();
    for (reply, whole) in [
        ("HTTP/1.1 200 OK\r\ncontent-length: 7\r\n\r\n||a.b^\n", true),
        ("HTTP/1.1 200 OK\r\ncontent-length: 700\r\n\r\n||a.b^\n", false),
        ("HTTP/1.1 503 Busy\r\ncontent-length: 7\r\n\r\n||a.b^\n", false),
    ] {
        let (certificate, key) = certificate(&ca, Flaw::None);
        let config = ServerConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = TlsAcceptor::from(Arc::new(config)).accept(stream).await.unwrap();
            read_head(&mut stream).await;
            stream.write_all(reply.as_bytes()).await.unwrap();
            stream.shutdown().await.unwrap();
        });
        let fetched = list_fetcher(&ca, address).fetch("https://site.test/list.txt").await;
        assert_eq!(fetched.is_ok(), whole, "{reply}");
    }
}
