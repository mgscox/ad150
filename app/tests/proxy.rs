mod common;

use ad150::{callers::Caller, pac::Pac};
use common::*;
use std::net::SocketAddr;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

/// Accepts one connection, reads a request head, answers with `reply`, and
/// hands back what it read.
async fn origin(reply: &'static str) -> (SocketAddr, oneshot::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (tell, seen) = oneshot::channel();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let head = read_head(&mut stream).await;
        stream.write_all(reply.as_bytes()).await.unwrap();
        let _ = tell.send(head);
    });
    (address, seen)
}

#[tokio::test]
async fn hangs_up_on_strangers_without_a_word() {
    let proxy = start(Settings { caller: Caller::Stranger, ..Default::default() }).await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    let _ = client.write_all(b"CONNECT site.test:443 HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let mut reply = Vec::new();
    // Either a clean end or a reset, depending on whether the request got there first.
    let _ = client.read_to_end(&mut reply).await;
    assert!(reply.is_empty());
}

#[tokio::test]
async fn blocks_plain_http_by_host_and_by_path() {
    let proxy = start(Settings::default()).await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    for line in ["GET http://ads.test/a.js", "GET http://ADS.test./a.js", "GET http://site.test/ads/1"] {
        let head = ask(&mut client, line, "").await;
        assert!(head.starts_with("HTTP/1.1 403"), "{line}: {head}");
    }
}

#[tokio::test]
async fn tunnels_unencrypted_bytes_untouched() {
    let (address, seen) = origin("raw reply\r\n\r\n").await;
    let proxy = start(Settings { sites: &[("site.test", address)], ..Default::default() }).await;
    let mut client = connect(&proxy, "site.test").await;
    client.write_all(b"raw bytes\r\n\r\n").await.unwrap();
    assert_eq!(read_head(&mut client).await, "raw reply\r\n\r\n");
    assert_eq!(seen.await.unwrap(), "raw bytes\r\n\r\n");
}

#[tokio::test]
async fn forwards_plain_http_without_leaking_the_proxy() {
    let (address, seen) = origin("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
    let proxy = start(Settings { sites: &[("site.test", address)], ..Default::default() }).await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    let headers = "Proxy-Authorization: x\r\nProxy-Connection: keep-alive\r\nConnection: X-Hop\r\nX-Hop: 1\r\nX-Keep: 1\r\n";
    let head = ask(&mut client, "GET http://site.test/a?b=1", headers).await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let sent = seen.await.unwrap().to_lowercase();
    assert!(sent.starts_with("get /a?b=1 http/1.1"), "{sent}");
    assert!(sent.contains("x-keep: 1"), "{sent}");
    for leak in ["proxy-", "x-hop", "via:", "forwarded"] {
        assert!(!sent.contains(leak), "{leak} in {sent}");
    }
}

#[tokio::test]
async fn will_not_reach_back_into_this_machine() {
    let proxy = start(Settings::default()).await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    for host in ["127.0.0.1", "[::1]", "localhost"] {
        let head = ask(&mut client, &format!("CONNECT {host}:80"), "").await;
        assert!(head.starts_with("HTTP/1.1 502"), "{host}: {head}");
    }
}

#[tokio::test]
async fn hands_out_its_script_but_not_to_web_pages() {
    let proxy = start(Settings { pac: Some(Pac::new(8123)), ..Default::default() }).await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    let head = ask(&mut client, "GET /ad150.pac?1", "").await;
    assert!(head.starts_with("HTTP/1.1 200") && head.contains("x-ns-proxy-autoconfig"), "{head}");
    for (line, header) in [("GET /", ""), ("GET /ad150.pac", "Sec-Fetch-Site: cross-site\r\n")] {
        let mut client = TcpStream::connect(proxy.address).await.unwrap();
        let head = ask(&mut client, line, header).await;
        assert!(head.starts_with("HTTP/1.1 400"), "{line}: {head}");
    }
}

#[tokio::test]
async fn other_programs_pass_through_unfiltered() {
    let (address, seen) = origin("HTTP/1.1 200 OK\r\nServer-Timing: x\r\nContent-Length: 0\r\n\r\n").await;
    let sites = [("ads.test", address)];
    let proxy = start(Settings {
        sites: &sites,
        caller: Caller::Other,
        pac: Some(Pac::new(1)),
        ..Default::default()
    })
    .await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    let head = ask(&mut client, "GET http://ads.test/ads/a.js", "X-Keep: 1\r\n").await;
    assert!(head.starts_with("HTTP/1.1 200") && head.to_lowercase().contains("server-timing: x"), "{head}");
    let sent = seen.await.unwrap();
    assert!(sent.starts_with("GET /ads/a.js HTTP/1.1") && sent.contains("X-Keep: 1"), "{sent}");

    // Even to this machine, where the program could connect without ad150.
    let (address, seen) = origin("raw reply\r\n\r\n").await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    let head = ask(&mut client, &format!("CONNECT {address}"), "").await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    client.write_all(b"raw bytes\r\n\r\n").await.unwrap();
    assert_eq!(read_head(&mut client).await, "raw reply\r\n\r\n");
    assert_eq!(seen.await.unwrap(), "raw bytes\r\n\r\n");
}

#[tokio::test]
async fn keeps_the_steps_of_signing_in_on_one_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let steps = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        for _ in 0..2 {
            read_head(&mut stream).await;
            stream.write_all(b"HTTP/1.1 401 No\r\nContent-Length: 0\r\n\r\n").await.unwrap();
        }
        // The request that says nothing about it gets a connection of its own.
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            // A step that went over the first connection leaves one that it opened and did not need.
            if matches!(stream.read(&mut [0; 1]).await, Ok(1)) {
                read_head(&mut stream).await;
                stream.write_all(b"HTTP/1.1 204 No\r\n\r\n").await.unwrap();
                return;
            }
        }
    });
    let sites = [("site.test", address)];
    let proxy = start(Settings { sites: &sites, caller: Caller::Other, ..Default::default() }).await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    for headers in ["Authorization: NTLM a\r\n", "Authorization: Negotiate b\r\n"] {
        let head = ask(&mut client, "GET http://site.test/", headers).await;
        assert!(head.starts_with("HTTP/1.1 401"), "{head}");
    }
    let head = ask(&mut client, "GET http://site.test/", "").await;
    assert!(head.starts_with("HTTP/1.1 204"), "{head}");
    steps.await.unwrap();
}

#[tokio::test]
async fn puts_scripts_into_plain_http_pages() {
    let reply = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 9\r\n\r\n<head><p>";
    let (address, seen) = origin(reply).await;
    let rules = "site.test##+js(set, canRunAds, true)";
    let sites = &[("site.test", address)];
    let proxy = start(Settings { sites, rules, in_page: in_page(), ..Default::default() }).await;
    let mut client = TcpStream::connect(proxy.address).await.unwrap();
    let page =
        "Accept: text/html\r\nAccept-Encoding: gzip\r\nUpgrade-Insecure-Requests: 1\r\nConnection: close\r\n";
    let head = ask(&mut client, "GET http://site.test/", page).await.to_ascii_lowercase();
    assert!(head.starts_with("http/1.1 200") && !head.contains("content-length"), "{head}");
    let mut body = String::new();
    client.read_to_string(&mut body).await.unwrap();
    assert!(body.contains("setConstant(\"canRunAds\",\"true\")"));
    assert!(seen.await.unwrap().to_ascii_lowercase().contains("accept-encoding: identity"));
}
