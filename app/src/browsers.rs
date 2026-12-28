//! Which browsers may use ad150: those in `data/browsers.json`, and any the user adds in a
//! `browsers.json` of the same shape in ad150's folder.
//!
//! The user's file gives nothing away. Whoever can write there can already sign with the root key.

use crate::platform::{self, Browser, Pid};
use serde_json::Value;
use std::{fs, io, path::Path};

pub struct Browsers(Vec<Browser>);

impl Browsers {
    pub fn built_in() -> Self {
        Self(parse(include_str!("../data/browsers.json")).expect("the built-in browser list is well formed"))
    }

    /// Adds the user's own. A file with a mistake in it adds nothing, and says why.
    pub fn add_from(&mut self, dir: &Path) -> Result<(), String> {
        match fs::read_to_string(dir.join("browsers.json")) {
            Ok(text) => self.0.extend(parse(&text)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        Ok(())
    }

    /// Which of them the process is, if any.
    pub fn find(&self, pid: Pid) -> Option<&Browser> {
        self.0.iter().find(|browser| platform::is_browser(pid, browser))
    }
}

fn parse(text: &str) -> Result<Vec<Browser>, String> {
    let file: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let system = std::env::consts::OS;
    let browsers = file[system].as_array().ok_or_else(|| format!("it has no list called \"{system}\""))?;
    browsers.iter().map(Browser::read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", windows))]
    mod cases {
        use super::Browser;

        /// Who has to have signed each, too.
        pub const KNOWN: &[(&str, &str)] = match cfg!(windows) {
            true => &[
                ("Google LLC", "chrome.exe"),
                ("Microsoft Corporation", "msedge.exe"),
                ("Brave Software, Inc.", "brave.exe"),
                ("Vivaldi Technologies AS", "vivaldi.exe"),
                ("Mozilla Corporation", "firefox.exe"),
            ],
            false => &[
                ("EQHXZ8M8AV", "com.google.Chrome"),
                ("UBF8T346G9", "com.microsoft.edgemac"),
                ("KL8N8XSYF4", "com.brave.Browser"),
                ("KL8N8XSYF4", "com.brave.Browser.beta"),
                ("KL8N8XSYF4", "com.brave.Browser.nightly"),
                ("4XF3XNRN6Y", "com.vivaldi.Vivaldi"),
                ("S6N382Y83G", "company.thebrowser.Browser"),
                // Arc's helper, which makes its connections, spells it this way.
                ("S6N382Y83G", "company.thebrowser.browser"),
                ("43AQ936H96", "org.mozilla.firefox"),
            ],
        };
        pub const UNKNOWN: &[&str] = &[
            "org.chromium.Chromium",
            "com.google.chrome.for.testing",
            "com.operasoftware.Opera",
            "opera.exe",
            "chrome_proxy.exe",
        ];
        pub const WRONG: [&str; 3] = [
            r#"{"team": "", "identifiers": ["com.example.b"]}"#,
            match cfg!(windows) {
                true => r#"{"team": "X; Y", "identifiers": ["com.example.b"]}"#,
                false => r#"{"team": "X or anchor apple", "identifiers": ["com.example.b"]}"#,
            },
            r#"{"team": "X\" or \"", "identifiers": ["com.example.b"]}"#,
        ];
        pub const RIGHT: &str = r#"{"team": "ABCDE12345", "identifiers": ["com.example.b"]}"#;

        pub fn right() -> Browser {
            Browser {
                name: "ABCDE12345".into(),
                team: "ABCDE12345".into(),
                identifiers: vec!["com.example.b".into()],
            }
        }

        pub fn names(browser: &Browser) -> Vec<&str> {
            browser.identifiers.iter().map(String::as_str).collect()
        }

        pub fn signer(browser: &Browser) -> &str {
            &browser.team
        }
    }

    #[cfg(target_os = "linux")]
    mod cases {
        use super::Browser;

        /// Nobody signs them here.
        pub const KNOWN: &[(&str, &str)] = &[
            ("", "/opt/google/chrome/chrome"),
            ("", "/opt/microsoft/msedge/msedge"),
            ("", "/usr/lib/chromium/chromium"),
            ("", "/usr/lib/firefox/firefox-bin"),
            ("", "/usr/lib/firefox-esr/firefox-esr"),
        ];
        // The first is a script, which is not what runs in the end. Nothing from Snap is known.
        pub const UNKNOWN: &[&str] = &[
            "/usr/bin/google-chrome",
            "/snap/bin/chromium",
            "/usr/bin/firefox",
            "/snap/firefox/current/usr/lib/firefox/firefox",
        ];
        pub const WRONG: [&str; 4] = [
            r#"{"paths": []}"#,
            r#"{"paths": ["opt/b"]}"#,
            r#"{"paths": ["/opt/../home/b"]}"#,
            r#"{"paths": ["/opt/b", 1]}"#,
        ];
        pub const RIGHT: &str = r#"{"name": "Example", "paths": ["/opt/example/b"]}"#;

        pub fn right() -> Browser {
            Browser { name: "Example".into(), paths: vec!["/opt/example/b".into()] }
        }

        pub fn names(browser: &Browser) -> Vec<&str> {
            browser.paths.iter().filter_map(|path| path.to_str()).collect()
        }

        pub fn signer(_: &Browser) -> &str {
            ""
        }
    }

    #[test]
    fn knows_the_usual_browsers_and_nothing_else() {
        let browsers = Browsers::built_in();
        let of =
            |name: &str| browsers.0.iter().filter(|it| cases::names(it).contains(&name)).collect::<Vec<_>>();
        for (signer, name) in cases::KNOWN {
            assert!(matches!(*of(name), [browser] if cases::signer(browser) == *signer), "{name}");
        }
        for name in cases::UNKNOWN {
            assert!(of(name).is_empty(), "{name}");
        }
        assert!(browsers.find(std::process::id() as Pid).is_none());
        assert!(browsers.find(1).is_none());
    }

    #[test]
    fn adds_the_users_browsers_unless_the_file_is_wrong() {
        let dir = std::env::temp_dir().join(format!("ad150-browsers-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut browsers = Browsers::built_in();
        let built_in = browsers.0.len();
        assert_eq!(browsers.add_from(&dir), Ok(()));

        let file = |entry: &str| format!(r#"{{"{}": [{entry}]}}"#, std::env::consts::OS);
        let wrong = cases::WRONG.map(file);
        for wrong in ["", "{}"].into_iter().chain(wrong.iter().map(String::as_str)) {
            fs::write(dir.join("browsers.json"), wrong).unwrap();
            assert!(browsers.add_from(&dir).is_err(), "{wrong}");
            assert_eq!(browsers.0.len(), built_in);
        }
        fs::write(dir.join("browsers.json"), file(cases::RIGHT)).unwrap();
        assert_eq!(browsers.add_from(&dir), Ok(()));
        assert_eq!(browsers.0.last(), Some(&cases::right()));
        fs::remove_dir_all(dir).unwrap();
    }
}
