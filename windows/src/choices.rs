//! Which filter lists the user wants. The blocker (`app/src/lists.rs`) reads the same file, and the
//! Mac app writes it in the same shape. The window for Linux (`linux/gui`) uses this file as it is,
//! so nothing here may be only for Windows.

use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A filter list the user has added.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    /// Begins with "own-". The blocker keeps its copy under this name.
    pub id: String,
    pub title: String,
    /// None for one from a file, of which there is only the copy.
    pub address: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Choices {
    /// By name. New ones start on.
    pub off: BTreeSet<String>,
    pub own: Vec<Own>,
}

fn file(dir: &Path) -> PathBuf {
    dir.join("lists.json")
}

/// Where the blocker looks for its copy of a list.
pub fn copy_of(dir: &Path, name: &str) -> PathBuf {
    dir.join("lists").join(format!("{name}.txt"))
}

impl Choices {
    /// Fails if the file is there but makes no sense, as writing would then lose what is in it.
    pub fn read(dir: &Path) -> io::Result<Self> {
        let choices: Value = match fs::read_to_string(file(dir)) {
            Ok(text) => serde_json::from_str(&text)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let texts = |value: &Value| -> Vec<String> {
            value.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
        };
        let own = choices["own"].as_array().into_iter().flatten().filter_map(|own| {
            let id = own["id"].as_str()?;
            // It becomes the name of a file. The blocker is as strict.
            let is_plain = id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            let address = own["address"].as_str().map(str::to_owned);
            (id.starts_with("own-") && is_plain).then(|| Own {
                id: id.to_owned(),
                title: own["title"].as_str().or(address.as_deref()).unwrap_or(id).to_owned(),
                address,
            })
        });
        Ok(Self { off: texts(&choices["off"]).into_iter().collect(), own: own.collect() })
    }

    pub fn write(&self, dir: &Path) -> io::Result<()> {
        let own = self.own.iter().map(|own| {
            let mut entry = json!({"id": own.id, "title": own.title});
            if let Some(address) = &own.address {
                entry["address"] = json!(address);
            }
            entry
        });
        let choices = json!({"off": self.off, "own": own.collect::<Vec<_>>()});
        // Swapped in whole, so that the blocker never reads half of it.
        let partial = dir.join("lists.json.partial");
        fs::write(&partial, choices.to_string())?;
        fs::rename(partial, file(dir))
    }
}

/// One that no list has had, going by the clock.
fn new_id() -> String {
    format!("own-{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_nanos()))
}

impl Own {
    /// None if what the user typed is not a web address. The blocker fetches over HTTPS only.
    pub fn typed(text: &str) -> Option<Self> {
        let text = text.trim();
        let rest = match text.split_once("://") {
            Some((scheme, rest)) => {
                ["http", "https"].iter().any(|known| scheme.eq_ignore_ascii_case(known)).then_some(rest)?
            }
            None => text,
        };
        // The part after a # is not for the server.
        let rest = rest.split('#').next()?;
        let (host, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let (name, port) = host.split_once(':').unwrap_or((host, "443"));
        let is_host = name.contains('.')
            && !name.starts_with('.')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c));
        if !is_host || port.parse::<u16>().is_err() || !path.chars().all(|c| c.is_ascii_graphic()) {
            return None;
        }
        let last = path.split('?').next()?.trim_end_matches('/').rsplit('/').next()?;
        let title = last.rsplit_once('.').map_or(last, |(title, _)| title);
        Some(Self {
            id: new_id(),
            title: if title.is_empty() { name } else { title }.to_owned(),
            address: Some(format!("https://{host}{path}")),
        })
    }

    /// Copies the user's file to where the blocker looks. None if it is not a list.
    pub fn from_file(dir: &Path, file: &Path) -> io::Result<Option<Self>> {
        if fs::metadata(file)?.len() > ad150::lists::SIZE_LIMIT as u64 {
            return Ok(None);
        }
        let Some(text) = list_in(&fs::read(file)?) else { return Ok(None) };
        let title = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let list = Self { id: new_id(), title, address: None };
        fs::create_dir_all(dir.join("lists"))?;
        fs::write(copy_of(dir, &list.id), text)?;
        Ok(Some(list))
    }
}

/// The text of a file, if it could be a filter list. A web page or a picture is not.
fn list_in(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}');
    let start = text.trim_start();
    (!start.is_empty() && !start.starts_with('<') && !text.contains('\0')).then(|| text.to_owned())
}

/// What to call one of the lists that come with ad150 (`app/src/lists.rs`).
pub fn title(name: &str) -> &str {
    match name {
        "easylist" => "EasyList",
        "easyprivacy" => "EasyPrivacy",
        "urlhaus" => "URLhaus malicious sites",
        "ublock-filters" => "uBlock filters",
        "ublock-privacy" => "uBlock privacy",
        "ublock-unbreak" => "uBlock unbreak",
        "ublock-quick-fixes" => "uBlock quick fixes",
        "ublock-badware" => "uBlock badware risks",
        "peter-lowe" => "Peter Lowe’s ad servers",
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_web_address_however_it_is_typed() {
        let typed = |text| Own::typed(text).map(|own| (own.title, own.address.unwrap()));
        let list = |title: &str, address: &str| Some((title.to_owned(), address.to_owned()));
        assert_eq!(typed(" https://a.test/x/my.list.txt "), list("my.list", "https://a.test/x/my.list.txt"));
        assert_eq!(typed("HTTP://a.test/ads.txt#top"), list("ads", "https://a.test/ads.txt"));
        assert_eq!(typed("a.test"), list("a.test", "https://a.test"));
        assert_eq!(typed("a.test:8443/?list=1"), list("a.test", "https://a.test:8443/?list=1"));
        for wrong in ["", "ads", "ftp://a.test/x", "file:///c:/x", "https://", "a.test/a b", "me@a.test/x"] {
            assert_eq!(typed(wrong), None, "{wrong}");
        }
        assert_eq!(typed("a.test:port/x"), None);
    }

    #[test]
    fn tells_a_list_from_other_files() {
        assert_eq!(list_in("\u{feff}||ads.test^\n".as_bytes()).as_deref(), Some("||ads.test^\n"));
        for wrong in [&b""[..], b" \n", b"\n<!DOCTYPE html>", b"||ads.test^\0", b"\xff\xfe|\0"] {
            assert_eq!(list_in(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn writes_what_it_reads_and_keeps_a_file_it_does_not_understand() {
        let dir = std::env::temp_dir().join(format!("ad150-choices-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        assert_eq!(Choices::read(&dir).unwrap(), Choices::default());
        let mac = r#"{"off":["easylist"],"own":[{"id":"own-1","title":"Mine","address":"https://a.test/x"},
            {"id":"own-2","title":"File","file":"AAAA"},{"id":"../x","title":"No"},{"id":"own-3"}]}"#;
        fs::write(file(&dir), mac).unwrap();
        let choices = Choices::read(&dir).unwrap();
        assert!(choices.off.contains("easylist"));
        let own: Vec<_> = choices.own.iter().map(|own| (&*own.id, &*own.title)).collect();
        assert_eq!(own, [("own-1", "Mine"), ("own-2", "File"), ("own-3", "own-3")]);
        choices.write(&dir).unwrap();
        assert_eq!(Choices::read(&dir).unwrap(), choices);
        fs::write(file(&dir), "{").unwrap();
        assert!(Choices::read(&dir).is_err());

        fs::write(dir.join("My rules.txt"), "||ads.test^").unwrap();
        let own = Own::from_file(&dir, &dir.join("My rules.txt")).unwrap().unwrap();
        assert_eq!((&*own.title, &own.address), ("My rules", &None));
        assert_eq!(fs::read_to_string(copy_of(&dir, &own.id)).unwrap(), "||ads.test^");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn has_a_title_for_every_list_that_comes_with_it() {
        for list in ad150::lists::defaults() {
            assert_ne!(title(&list.name), list.name);
        }
    }
}
