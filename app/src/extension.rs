//! What Chrome's extension tells the Mac app.
//!
//! Chrome lets an extension speak only to programs set up in a folder that a sandboxed app
//! cannot write to. The Mac app is handed Chrome's connections, though, so the extension sends
//! a request to an address where nobody is, and ad150 answers it. Any page can try the same,
//! so only requests that Chrome says are the extension's count.

use crate::http::{Body, empty};
use http_body_util::{BodyExt, Limited};
use hyper::{
    Method, Request, StatusCode,
    body::Incoming,
    header::{self, HeaderValue},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Mutex, time::Instant};

/// Reserved for examples (RFC 5737), so no site is ever here.
pub const HOST: &str = "192.0.2.150";
/// Added to Chrome by hand, which follows from the key in the manifest.
pub const BY_HAND: &str = "chrome-extension://pfedeoecjpfjgopomffknlahalchkbdl";
const ORIGINS: [&str; 2] = [
    BY_HAND,
    // From the Chrome Web Store, which gives its copy a key of its own.
    "chrome-extension://bfeppbdanakpgkkbpnhligglmhcjjnji",
];
const LARGEST: usize = 1024;
/// Far more than there are browsers to name.
const MOST: usize = 16;

/// What the extensions have said. Never which sites they were on.
#[derive(Default)]
pub struct Extensions(Mutex<Heard>);

#[derive(Default)]
struct Heard {
    banners: u64,
    blocked: u64,
    browsers: BTreeMap<String, (Instant, bool)>,
}

impl Extensions {
    /// A cookie banner was refused or hidden.
    pub fn handled(&self) {
        self.0.lock().unwrap().banners += 1;
    }

    pub fn banners(&self) -> u64 {
        self.0.lock().unwrap().banners
    }

    /// Requests that Safari blocked by the extension's own rules.
    pub fn blocked_more(&self, count: u64) {
        let blocked = &mut self.0.lock().unwrap().blocked;
        *blocked = blocked.saturating_add(count);
    }

    pub fn blocked(&self) -> u64 {
        self.0.lock().unwrap().blocked
    }

    /// When each browser's extension last spoke, and whether it was refusing cookies.
    pub fn browsers(&self) -> Vec<Value> {
        let heard = self.0.lock().unwrap();
        let entry = |(name, (when, on)): (&String, &(Instant, bool))| json!({"browser": name, "on": on, "ago": when.elapsed().as_secs()});
        heard.browsers.iter().map(entry).collect()
    }

    /// `browser` is the one that it came from, if ad150 knows. It goes before what the extension says,
    /// which takes every browser but Edge for Chrome.
    fn hear(&self, message: &Value, browser: Option<&str>) -> bool {
        match message["ask"].as_str() {
            Some("handled") => self.handled(),
            Some("here") => {
                let browser = browser.or(message["browser"].as_str());
                let (Some(browser), Some(on)) = (browser, message["on"].as_bool()) else {
                    return false;
                };
                let browsers = &mut self.0.lock().unwrap().browsers;
                if browsers.len() == MOST && !browsers.contains_key(browser) {
                    return false;
                }
                browsers.insert(browser.to_owned(), (Instant::now(), on));
            }
            _ => return false,
        }
        true
    }

    pub async fn answer(&self, request: Request<Incoming>, browser: Option<&str>) -> hyper::Response<Body> {
        let ours =
            request.method() == Method::POST && request.headers().get(header::ORIGIN).is_some_and(is_ours);
        if !ours {
            return empty(StatusCode::FORBIDDEN);
        }
        let Ok(body) = Limited::new(request.into_body(), LARGEST).collect().await else {
            return empty(StatusCode::BAD_REQUEST);
        };
        match serde_json::from_slice(&body.to_bytes()) {
            Ok(message) if self.hear(&message, browser) => empty(StatusCode::OK),
            _ => empty(StatusCode::BAD_REQUEST),
        }
    }
}

fn is_ours(origin: &HeaderValue) -> bool {
    ORIGINS.iter().any(|ours| origin == ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_own_extensions() {
        let ours = |origin| is_ours(&HeaderValue::from_static(origin));
        assert!(ours("chrome-extension://pfedeoecjpfjgopomffknlahalchkbdl"));
        assert!(ours("chrome-extension://bfeppbdanakpgkkbpnhligglmhcjjnji"));
        assert!(!ours("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!ours("https://site.test"));
    }

    /// Chrome's rule: the start of the key's SHA-256, in letters from a to p.
    #[cfg(feature = "decrypting")]
    #[test]
    fn the_key_in_the_manifest_gives_the_id() {
        use base64::{Engine, prelude::BASE64_STANDARD};
        let manifest: Value = serde_json::from_str(include_str!("../../extension/manifest.json")).unwrap();
        let key = BASE64_STANDARD.decode(manifest["key"].as_str().unwrap()).unwrap();
        let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &key);
        let letters = hash.as_ref()[..16].iter().flat_map(|byte| [byte >> 4, byte & 15]);
        let id: String = letters.map(|four| char::from(b'a' + four)).collect();
        assert_eq!(BY_HAND, format!("chrome-extension://{id}"));
    }

    #[test]
    fn hears_only_what_it_knows() {
        let extensions = Extensions::default();
        assert!(extensions.hear(&json!({"ask": "here", "browser": "Google Chrome", "on": true}), None));
        assert!(extensions.hear(&json!({"ask": "here", "browser": "Google Chrome", "on": false}), None));
        assert!(extensions.hear(&json!({"ask": "handled", "browser": "Google Chrome"}), None));
        assert!(!extensions.hear(&json!({"ask": "here", "browser": "Google Chrome"}), None));
        assert!(!extensions.hear(&json!({"ask": "page", "url": "https://site.test/"}), None));
        assert_eq!(extensions.banners(), 1);
        assert_eq!(extensions.browsers(), [json!({"browser": "Google Chrome", "on": false, "ago": 0})]);
        // Brave's says that it is in Chrome.
        assert!(
            extensions.hear(&json!({"ask": "here", "browser": "Google Chrome", "on": true}), Some("Brave"))
        );
        let both = [("Brave", true), ("Google Chrome", false)];
        assert_eq!(
            extensions.browsers(),
            both.map(|(name, on)| json!({"browser": name, "on": on, "ago": 0}))
        );
        for number in 0..20 {
            extensions.hear(&json!({"ask": "here", "browser": number.to_string(), "on": true}), None);
        }
        assert_eq!(extensions.browsers().len(), MOST);
    }
}
