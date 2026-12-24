//! Chrome's built-in list of the keys it expects from certain sites.
//!
//! A mismatch only means the site is not decrypted: Chrome then sees the real
//! certificate and decides. So an out-of-date list costs filtering, never access.

use aws_lc_rs::digest::{SHA256, digest};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use x509_parser::prelude::{FromDer, X509Certificate};

#[derive(Default)]
struct Set {
    expected: HashSet<String>,
    refused: HashSet<String>,
}

struct Host {
    set: String,
    subdomains: bool,
}

pub struct Pins {
    sets: HashMap<String, Set>,
    hosts: HashMap<String, Host>,
}

/// Identifies the public key in a certificate, in lower-case hex.
pub fn fingerprint(certificate: &[u8]) -> Option<String> {
    let (_, certificate) = X509Certificate::from_der(certificate).ok()?;
    let hash = digest(&SHA256, certificate.public_key().raw);
    Some(hash.as_ref().iter().map(|byte| format!("{byte:02x}")).collect())
}

impl Pins {
    /// The list as of the last run of `tools/update-chrome-pins.mjs`.
    pub fn chrome() -> Self {
        Self::parse(include_str!("../data/chrome-pins.json")).expect("the built-in pin list is well formed")
    }

    pub fn parse(json: &str) -> Option<Self> {
        let json: Value = serde_json::from_str(json).ok()?;
        let hashes = |value: &Value| -> Option<HashSet<String>> {
            value.as_array()?.iter().map(|hash| hash.as_str().map(str::to_owned)).collect()
        };
        let sets: HashMap<_, _> = json["sets"]
            .as_object()?
            .iter()
            .map(|(name, set)| {
                let set = Set { expected: hashes(&set["expected"])?, refused: hashes(&set["refused"])? };
                Some((name.clone(), set))
            })
            .collect::<Option<_>>()?;
        let hosts: HashMap<_, _> = json["hosts"]
            .as_object()?
            .iter()
            .map(|(name, host)| {
                let set = host["set"].as_str().filter(|set| sets.contains_key(*set))?.to_owned();
                Some((name.clone(), Host { set, subdomains: host["subdomains"].as_bool()? }))
            })
            .collect::<Option<_>>()?;
        Some(Self { sets, hosts })
    }

    /// The closest entry wins, as in Chrome.
    fn set_for(&self, host: &str) -> Option<&Set> {
        let mut name = host;
        loop {
            if let Some(entry) = self.hosts.get(name)
                && (entry.subdomains || name == host)
            {
                return self.sets.get(&entry.set);
            }
            name = name.split_once('.')?.1;
        }
    }

    pub fn cover(&self, host: &str) -> bool {
        self.set_for(host).is_some()
    }

    /// `chain` holds the fingerprints of the verified chain, root included.
    pub fn accept(&self, host: &str, chain: &[String]) -> bool {
        self.set_for(host).is_none_or(|set| {
            let expected = set.expected.is_empty() || chain.iter().any(|key| set.expected.contains(key));
            expected && !chain.iter().any(|key| set.refused.contains(key))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pins() -> Pins {
        Pins::parse(
            r#"{
                "sets": {"a": {"expected": ["1", "2"], "refused": ["9"]}, "b": {"expected": ["3"], "refused": []}},
                "hosts": {
                    "site.test": {"set": "a", "subdomains": true},
                    "deep.site.test": {"set": "b", "subdomains": true},
                    "alone.test": {"set": "a", "subdomains": false}
                }
            }"#,
        )
        .unwrap()
    }

    fn accept(host: &str, chain: &[&str]) -> bool {
        pins().accept(host, &chain.iter().map(|key| key.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn needs_an_expected_key_and_no_refused_one() {
        assert!(accept("site.test", &["7", "2"]));
        assert!(!accept("site.test", &["7"]));
        assert!(!accept("site.test", &["2", "9"]));
        assert!(!accept("site.test", &[]));
    }

    #[test]
    fn covers_subdomains_only_where_the_list_says_so() {
        assert!(!accept("www.site.test", &["7"]));
        assert!(!accept("alone.test", &["7"]));
        assert!(accept("www.alone.test", &["7"]));
        assert!(accept("notsite.test", &["7"]));
    }

    #[test]
    fn the_closest_entry_wins() {
        assert!(accept("x.deep.site.test", &["3"]));
        assert!(!accept("x.deep.site.test", &["1"]));
    }

    #[test]
    fn the_built_in_list_loads_and_covers_what_chrome_covers() {
        let pins = Pins::chrome();
        for host in ["www.google.com", "www.youtube.com", "pinning-test.badssl.com"] {
            assert!(pins.cover(host), "{host}");
        }
        assert!(!pins.cover("example.com"));
    }
}
