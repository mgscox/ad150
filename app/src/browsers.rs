//! Which browsers may use ad150: those in `data/browsers.json`, and any the user adds in a
//! `browsers.json` of the same shape in ad150's folder.
//!
//! The user's file gives nothing away. Whoever can write there can already read the root key.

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

    pub fn include(&self, pid: Pid) -> bool {
        self.0.iter().any(|browser| platform::is_browser(pid, browser))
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

    #[cfg(target_os = "macos")]
    mod cases {
        use super::Browser;

        pub const KNOWN: [&str; 2] = ["com.google.Chrome", "com.microsoft.edgemac"];
        pub const UNKNOWN: [&str; 2] = ["org.chromium.Chromium", "com.google.chrome.for.testing"];
        pub const WRONG: [&str; 3] = [
            r#"{"team": "", "identifiers": ["com.example.b"]}"#,
            r#"{"team": "X or anchor apple", "identifiers": ["com.example.b"]}"#,
            r#"{"team": "X\" or \"", "identifiers": ["com.example.b"]}"#,
        ];
        pub const RIGHT: &str = r#"{"team": "ABCDE12345", "identifiers": ["com.example.b"]}"#;

        pub fn right() -> Browser {
            Browser { team: "ABCDE12345".into(), identifiers: vec!["com.example.b".into()] }
        }

        pub fn names(browser: &Browser) -> Vec<&str> {
            browser.identifiers.iter().map(String::as_str).collect()
        }
    }

    #[cfg(target_os = "linux")]
    mod cases {
        use super::Browser;

        pub const KNOWN: [&str; 3] =
            ["/opt/google/chrome/chrome", "/opt/microsoft/msedge/msedge", "/usr/lib/chromium/chromium"];
        // The first is a script, which is not what runs in the end.
        pub const UNKNOWN: [&str; 2] = ["/usr/bin/google-chrome", "/snap/bin/chromium"];
        pub const WRONG: [&str; 4] = [
            r#"{"paths": []}"#,
            r#"{"paths": ["opt/b"]}"#,
            r#"{"paths": ["/opt/../home/b"]}"#,
            r#"{"paths": ["/opt/b", 1]}"#,
        ];
        pub const RIGHT: &str = r#"{"paths": ["/opt/example/b"]}"#;

        pub fn right() -> Browser {
            Browser { paths: vec!["/opt/example/b".into()] }
        }

        pub fn names(browser: &Browser) -> Vec<&str> {
            browser.paths.iter().filter_map(|path| path.to_str()).collect()
        }
    }

    #[test]
    fn knows_the_usual_browsers_and_nothing_else() {
        let browsers = Browsers::built_in();
        let known = |name: &str| browsers.0.iter().any(|browser| cases::names(browser).contains(&name));
        assert!(cases::KNOWN.into_iter().all(known));
        assert!(!cases::UNKNOWN.into_iter().any(known));
        assert!(!browsers.include(std::process::id() as Pid));
        assert!(!browsers.include(1));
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
