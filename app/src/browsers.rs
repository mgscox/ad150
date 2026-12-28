//! Which browsers may use ad150: those in `data/browsers.json`, and any the user adds in a
//! `browsers.json` of the same shape in ad150's folder.
//!
//! The user's file gives nothing away. Whoever can write there can already sign with the root key.

use crate::platform::{self, Pid};
use serde_json::Value;
use std::{fs, io, path::Path};

/// How the system can tell a browser from a program that only says it is one.
#[derive(Debug, PartialEq)]
pub struct Browser {
    /// What people call it.
    pub name: String,
    /// The developer's team, which signs it. On Windows, the organisation that does.
    pub team: String,
    /// Its bundle identifiers, one for each release channel. On Windows, the names that its
    /// program was given when it was built, which are signed too.
    pub identifiers: Vec<String>,
}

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
    browsers.iter().map(browser).collect()
}

fn browser(entry: &Value) -> Result<Browser, String> {
    // These go into a signature check, so nothing that could change its meaning gets through.
    let plain = |value: &Value, allowed: &str| {
        let text = value.as_str().filter(|text| !text.is_empty())?;
        text.chars().all(|c| c.is_ascii_alphanumeric() || allowed.contains(c)).then(|| text.to_owned())
    };
    // Windows compares an organisation's name as it stands: "Example, Inc."
    let in_team = if cfg!(windows) { ".-, " } else { ".-" };
    let read = || {
        let identifiers = entry["identifiers"].as_array().filter(|identifiers| !identifiers.is_empty())?;
        let team = plain(&entry["team"], in_team)?;
        Some(Browser {
            name: entry["name"].as_str().unwrap_or(&team).to_owned(),
            team,
            identifiers: identifiers.iter().map(|id| plain(id, ".-")).collect::<Option<_>>()?,
        })
    };
    read().ok_or_else(|| format!("\"team\" or \"identifiers\" is missing or wrong in {entry}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_chrome_and_edge_and_nothing_else() {
        let browsers = Browsers::built_in();
        let known =
            |id: &str| browsers.0.iter().any(|browser| browser.identifiers.iter().any(|known| known == id));
        let (chrome, edge) = match cfg!(windows) {
            true => ("chrome.exe", "msedge.exe"),
            false => ("com.google.Chrome", "com.microsoft.edgemac"),
        };
        assert!(known(chrome) && known(edge));
        assert!(!known("org.chromium.Chromium") && !known("com.google.chrome.for.testing"));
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

        let entry = |team: &str| {
            format!(
                r#"{{"{}": [{{"team": "{team}", "identifiers": ["com.example.b"]}}]}}"#,
                std::env::consts::OS
            )
        };
        let wrong_team = if cfg!(windows) { "X; Y" } else { "X or anchor apple" };
        for wrong in ["", "{}", &entry(""), &entry(wrong_team), &entry(r#"X\" or \""#)] {
            fs::write(dir.join("browsers.json"), wrong).unwrap();
            assert!(browsers.add_from(&dir).is_err(), "{wrong}");
            assert_eq!(browsers.0.len(), built_in);
        }
        fs::write(dir.join("browsers.json"), entry("ABCDE12345")).unwrap();
        assert_eq!(browsers.add_from(&dir), Ok(()));
        let added = Browser {
            name: "ABCDE12345".into(),
            team: "ABCDE12345".into(),
            identifiers: vec!["com.example.b".into()],
        };
        assert_eq!(browsers.0.last(), Some(&added));
        fs::remove_dir_all(dir).unwrap();
    }
}
