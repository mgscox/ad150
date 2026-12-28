//! The script that tells programs what to send through the proxy, for the Windows app. Windows'
//! proxy setting has its address, and the proxy itself hands it out.

use crate::http::{Body, empty};
use http_body_util::{BodyExt, Full};
use hyper::{
    HeaderMap, Response, StatusCode,
    header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue},
};
use serde_json::{Map, Value};
use std::{collections::HashSet, convert::Infallible};

/// Where the proxy has it.
pub const PATH: &str = "/ad150.pac";
const SCRIPT: &str = include_str!("../data/proxy.pac");
/// The list that all of ad150 shares.
const NEVER_DECRYPT: &str = include_str!("../../extension/never-decrypt.js");

pub struct Pac {
    script: String,
    never_decrypt: HashSet<&'static str>,
}

/// What is in quotes in the list. It has no quotes for anything else.
fn never_decrypt() -> HashSet<&'static str> {
    let code = NEVER_DECRYPT.lines().filter(|line| !line.trim_start().starts_with("//"));
    code.flat_map(|line| line.split('"').skip(1).step_by(2)).collect()
}

impl Pac {
    pub fn new(port: u16) -> Self {
        let never_decrypt = never_decrypt();
        let sites: Map<_, _> = never_decrypt.iter().map(|site| (site.to_string(), 1.into())).collect();
        let script = format!("var PORT = {port};\nvar NEVER_DECRYPT = {};\n{SCRIPT}", Value::Object(sites));
        Self { script, never_decrypt }
    }

    /// Whether the script keeps this host away from the proxy because of what is on it. Should it come
    /// all the same, it is not to be decrypted.
    pub fn never_decrypts(&self, host: &str) -> bool {
        let above = host.match_indices('.').map(|(dot, _)| &host[dot + 1..]);
        std::iter::once(host).chain(above).any(|name| self.never_decrypt.contains(name))
    }

    /// Answers a request that is for the proxy itself. Not one by a web page, which has no business
    /// knowing that ad150 is here.
    pub fn answer(&self, path: &str, headers: &HeaderMap) -> Response<Body> {
        if path != PATH || headers.get("sec-fetch-site").is_some_and(|site| site != "none") {
            return empty(StatusCode::BAD_REQUEST);
        }
        let body = Full::from(self.script.clone()).map_err(|never: Infallible| match never {}).boxed();
        let mut response = Response::new(body);
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/x-ns-proxy-autoconfig"));
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // What the script decides is tested in spike/pac.test.mjs.
    #[test]
    fn has_the_port_and_the_whole_list() {
        let pac = Pac::new(8123);
        assert!(pac.script.starts_with("var PORT = 8123;\nvar NEVER_DECRYPT = {\""));
        assert!(pac.never_decrypt.len() > 180);
        for site in &pac.never_decrypt {
            assert!(site.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)), "{site}");
        }
        for host in ["paypal.com", "www.paypal.com", "www.tax.service.gov.uk", "gov"] {
            assert!(pac.never_decrypts(host), "{host}");
        }
        for host in ["notpaypal.com", "gov.example.com", "com", ""] {
            assert!(!pac.never_decrypts(host), "{host}");
        }
    }
}
