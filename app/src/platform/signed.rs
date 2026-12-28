//! What macOS and Windows have in common: programs there are signed.

use serde_json::Value;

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

impl Browser {
    /// Reads an entry of `browsers.json`.
    pub fn read(entry: &Value) -> Result<Self, String> {
        // These go into a signature check, so nothing that could change its meaning gets through.
        let plain = |value: &Value, allowed: &str| {
            let text = value.as_str().filter(|text| !text.is_empty())?;
            text.chars().all(|c| c.is_ascii_alphanumeric() || allowed.contains(c)).then(|| text.to_owned())
        };
        // Windows compares an organisation's name as it stands: "Example, Inc."
        let in_team = if cfg!(windows) { ".-, " } else { ".-" };
        let read = || {
            let identifiers =
                entry["identifiers"].as_array().filter(|identifiers| !identifiers.is_empty())?;
            let team = plain(&entry["team"], in_team)?;
            Some(Self {
                name: entry["name"].as_str().unwrap_or(&team).to_owned(),
                team,
                identifiers: identifiers.iter().map(|id| plain(id, ".-")).collect::<Option<_>>()?,
            })
        };
        read().ok_or_else(|| format!("\"team\" or \"identifiers\" is missing or wrong in {entry}"))
    }
}
