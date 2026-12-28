//! Whether there is a newer version, for an app that no store updates.

use crate::lists::Fetch;
use serde_json::{Value, json};
use std::error::Error;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

/// This version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where the installers are, and beside them the file that says which is the newest. The Windows build
/// writes both (`windows/build.ps1`).
const SITE: &str = "https://ad150.app/";
const LATEST: &str = "https://ad150.app/windows.json";

/// In the order they came out: 1.2.0-beta is older than 1.2.0.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version([u64; 3], bool);

impl Version {
    fn read(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text).split('+').next()?;
        let (numbers, is_final) = match text.split_once('-') {
            Some((numbers, _)) => (numbers, false),
            None => (text, true),
        };
        let mut version = [0; 3];
        let mut parts = numbers.split('.');
        for number in &mut version {
            *number = parts.next()?.parse().ok()?;
        }
        parts.next().is_none().then_some(Self(version, is_final))
    }
}

/// Whether this version is newer than the one that is running.
pub fn is_newer(version: &str) -> bool {
    Version::read(version) > Version::read(VERSION)
}

/// A version that there is to download.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// The address of its installer.
    pub download: String,
}

impl Release {
    /// None unless it is a version, with an address on ad150's own site. The app opens that address.
    pub fn read(from: &Value) -> Option<Self> {
        let text = |name: &str| from[name].as_str().map(str::to_owned);
        let (version, download) = (text("version")?, text("download")?);
        Version::read(&version)?;
        download.starts_with(SITE).then_some(Self { version, download })
    }

    pub fn write(&self) -> Value {
        json!({"version": self.version, "download": self.download})
    }
}

/// The release that the site's answer names, if it is newer than `current`.
fn newer_in(answer: &str, current: &str) -> Result<Option<Release>> {
    let release = Release::read(&serde_json::from_str(answer)?).ok_or("the answer names no release")?;
    Ok((Version::read(&release.version) > Version::read(current)).then_some(release))
}

/// Asks ad150's site for the newest version. Says which it is, if it is newer than this one.
pub async fn newer(fetch: &impl Fetch) -> Result<Option<Release>> {
    newer_in(&fetch.fetch(LATEST).await?, VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lists::Https,
        pins::Pins,
        resolve::{Found, Resolver},
        upstream::Upstream,
    };
    use rustls_pki_types::{CertificateDer, pem::PemObject};

    const INSTALLER: &str = "https://ad150.app/download/ad150-setup-0.2.0-x64.exe";

    /// As `windows/build.ps1` writes it.
    fn answer(version: &str, download: &str) -> String {
        json!({"version": version, "download": download, "size": 4, "sha256": "ab"}).to_string()
    }

    #[test]
    fn puts_versions_in_order() {
        let read = |text| Version::read(text).unwrap();
        for (older, newer) in [
            ("0.1.1", "0.1.2"),
            ("0.9.9", "0.10.0"),
            ("0.99.0", "v1.0.0"),
            ("1.2.0-beta.2", "1.2.0"),
            ("1.1.9", "1.2.0-beta.1"),
        ] {
            assert!(read(older) < read(newer), "{older} {newer}");
        }
        assert_eq!(read("v1.2.3+build"), read("1.2.3"));
        for wrong in ["", "v", "1.2", "1.2.3.4", "1.2.x", "latest", "1.2.-3", "99999999999999999999.0.0"] {
            assert_eq!(Version::read(wrong), None, "{wrong}");
        }
        assert!(Version::read(VERSION).is_some());
    }

    #[test]
    fn offers_only_a_newer_version_from_its_own_site() {
        let newer = |version| newer_in(&answer(version, INSTALLER), "0.1.1").unwrap();
        let release = newer("0.2.0").unwrap();
        assert_eq!((&*release.version, &*release.download), ("0.2.0", INSTALLER));
        assert_eq!(Release::read(&release.write()), Some(release));
        assert_eq!(newer("0.1.1"), None);
        assert_eq!(newer("0.1.0"), None);
        for wrong in ["", "<html>", "{}", "[]", r#"{"version": "0.2.0"}"#, &answer("nightly", INSTALLER)] {
            assert!(newer_in(wrong, "0.1.1").is_err(), "{wrong}");
        }
        for elsewhere in ["https://ad150.app.test/x.exe", "http://ad150.app/x.exe", "file:///c:/x.exe", ""] {
            assert!(newer_in(&answer("0.2.0", elsewhere), "0.1.1").is_err(), "{elsewhere}");
        }
    }

    /// Against a copy of the site behind TLS of our own: `tools/emulated-updates.mjs` runs this.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "it needs the emulated site"]
    async fn asks_an_emulated_site() {
        let address = std::env::var("AD150_EMULATED").unwrap().parse().unwrap();
        let root = CertificateDer::from_pem_file(std::env::var("AD150_EMULATED_ROOT").unwrap()).unwrap();
        let found = Found { addresses: vec![address], alias_of: None };
        let fetch = Https {
            resolver: Resolver { overrides: [("ad150.app".into(), found)].into() },
            upstream: Upstream::new(vec![root], Pins::chrome()).unwrap(),
        };
        let newer = newer(&fetch).await.map(|release| release.map(|release| release.version));
        println!("newer: {:?}", newer.map_err(|error| error.to_string()));
    }
}
