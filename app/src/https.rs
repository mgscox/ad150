//! Fetching the filter lists with ad150's own TLS, for the versions that have it.

use crate::{
    http::address,
    lists::{Fetch, SIZE_LIMIT},
    resolve::Resolver,
    upstream::Upstream,
};
use http_body_util::{BodyExt, Empty, Limited};
use hyper::{Request, StatusCode, Uri, body::Bytes, client, header};
use hyper_util::rt::TokioIo;
use std::{error::Error, io, time::Duration};
use tokio::time::timeout;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const FETCH_WITHIN: Duration = Duration::from_secs(120);
/// More than any honest address needs.
const REDIRECTS: usize = 5;

/// Fetches over HTTPS only, straight from the server.
pub struct Https {
    pub resolver: Resolver,
    pub upstream: Upstream,
}

/// Where a redirect leads. `get` refuses whatever is not HTTPS.
fn redirected(from: &Uri, to: &str) -> String {
    match to.strip_prefix('/') {
        Some(rest) if !rest.starts_with('/') => {
            format!("https://{}{to}", from.authority().map_or("", |authority| authority.as_str()))
        }
        Some(_) => format!("https:{to}"),
        None => to.to_owned(),
    }
}

impl Https {
    async fn get(&self, url: &str) -> Result<String> {
        let mut url = url.to_owned();
        for _ in 0..=REDIRECTS {
            match self.get_once(&url).await? {
                Ok(text) => return Ok(text),
                Err(elsewhere) => url = elsewhere,
            }
        }
        Err("too many redirects".into())
    }

    /// The text, or else where the server says to look.
    async fn get_once(&self, url: &str) -> Result<std::result::Result<String, String>> {
        let uri: Uri = url.parse()?;
        let host = uri.host().filter(|_| uri.scheme_str() == Some("https")).ok_or("not an https address")?;
        let port = uri.port_u16().unwrap_or(443);
        let (stream, _) = self.resolver.connect(host, port).await.map_err(io::Error::from)?;
        let stream = self.upstream.secure(host, stream, vec![b"http/1.1".to_vec()]).await?;
        let (mut sender, connection) = client::conn::http1::handshake(TokioIo::new(stream)).await?;
        tokio::spawn(connection);
        let path = uri.path_and_query().map_or("/", |path| path.as_str());
        let request = Request::get(path)
            .header(header::HOST, address("", host, port, "").trim_start_matches("://"))
            .header(header::USER_AGENT, "ad150")
            .header(header::CONNECTION, "close")
            .body(Empty::<Bytes>::new())?;
        let response = sender.send_request(request).await?;
        if response.status().is_redirection()
            && let Some(to) = response.headers().get(header::LOCATION)
        {
            return Ok(Err(redirected(&uri, to.to_str()?)));
        }
        if response.status() != StatusCode::OK {
            return Err(format!("the server said {}", response.status()).into());
        }
        // Fails if the server stops short of the length it promised.
        let body = Limited::new(response.into_body(), SIZE_LIMIT).collect().await?.to_bytes();
        Ok(Ok(String::from_utf8(body.into())?))
    }
}

impl Fetch for Https {
    async fn fetch(&self, address: &str) -> Result<String> {
        timeout(FETCH_WITHIN, self.get(address)).await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_redirects_as_servers_write_them() {
        let from = "https://a.test:8443/x/list.txt".parse().unwrap();
        assert_eq!(redirected(&from, "/y"), "https://a.test:8443/y");
        assert_eq!(redirected(&from, "//b.test/y"), "https://b.test/y");
        assert_eq!(redirected(&from, "https://b.test/y"), "https://b.test/y");
    }
}
