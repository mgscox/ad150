//! Small pieces shared by the plain and the decrypted paths.

use http_body_util::{BodyExt, Empty, combinators::BoxBody};
use hyper::{HeaderMap, Response, StatusCode, body::Bytes, header};
use std::convert::Infallible;

pub type Body = BoxBody<Bytes, hyper::Error>;

pub fn empty(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(Empty::new().map_err(|never: Infallible| match never {}).boxed());
    *response.status_mut() = status;
    response
}

/// Headers that belong to one connection, not to the request travelling over it.
const HOP_BY_HOP: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

pub fn strip_hop_by_hop(headers: &mut HeaderMap) {
    let named: Vec<String> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    for name in HOP_BY_HOP.into_iter().map(str::to_owned).chain(named) {
        headers.remove(name);
    }
}

/// Lower-cases and drops the root dot, so one host has one spelling.
pub fn normalise(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// An address for the filter engine, with the host in its one spelling. The
/// engine takes `ads.example.` for a different host from `ads.example`.
pub fn address(scheme: &str, host: &str, port: u16, path: &str) -> String {
    match (scheme, port) {
        ("https", 443) | ("http", 80) => format!("{scheme}://{host}{path}"),
        _ => format!("{scheme}://{host}:{port}{path}"),
    }
}
