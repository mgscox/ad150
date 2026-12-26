//! Writes the lists as rules that ad150 Lite's extension gives Safari, which blocks by itself: ad150
//! Lite never sees a connection. They begin as a content blocker's, which is what the lists can be
//! turned into. Hiding is left to the extension's own code, which can do more.

use crate::{
    directives::applicable,
    filter::{List, ListKind},
};
use adblock::{
    content_blocking::CbType,
    lists::{FilterFormat, FilterSet, ParseOptions},
};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::Path,
    time::Duration,
};

/// Safari takes no list with more.
const MOST: usize = 150_000;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Whether a line hides something, or changes a page.
fn is_cosmetic(line: &str) -> bool {
    ["##", "#@#", "#?#", "#$#"].iter().any(|mark| line.contains(mark))
}

/// A content blocker's rules, and how many there was no room for.
fn convert(lists: impl IntoIterator<Item = List>, most: usize) -> (Vec<Value>, usize) {
    let mut set = FilterSet::new(true);
    for List { text, kind } in lists {
        let format = if kind == ListKind::Hosts { FilterFormat::Hosts } else { FilterFormat::Standard };
        let text = applicable(&text);
        let network: Vec<_> = text.lines().filter(|line| !is_cosmetic(line)).collect();
        set.add_filter_list(network.join("\n"), ParseOptions { format, ..Default::default() });
    }
    let (rules, _) = set.into_content_blocking().expect("the set keeps the original lines");
    // The lists have more ways to write hiding than `is_cosmetic` knows.
    let rules = rules.into_iter().filter(|rule| rule.action.typ != CbType::CssDisplayNone);
    // Exceptions come last and undo what is before them, so they must all stay.
    let (exceptions, mut blocks): (Vec<_>, Vec<_>) =
        rules.partition(|rule| rule.action.typ == CbType::IgnorePreviousRules);
    let room = most.saturating_sub(exceptions.len());
    let dropped = blocks.len().saturating_sub(room);
    blocks.truncate(room);
    // With nothing to block there is nothing to undo.
    if blocks.is_empty() {
        return (Vec::new(), dropped);
    }
    blocks.extend(exceptions);
    (blocks.iter().map(|rule| json!(rule)).collect(), dropped)
}

/// Safari takes no more from an extension.
const MOST_IN_EXTENSION: usize = 30_000;
/// So that no rule is too long to hand over.
const HOSTS_IN_ONE: usize = 1000;

/// The host that a rule is for, if that is all it says. `||ads.` is not a whole one.
fn host_of(filter: &str) -> Option<String> {
    let rest = filter.strip_prefix(r"^[^:]+:(//)?([^/]+\.)?")?;
    let rest = match rest.find('[') {
        Some(at) if rest.ends_with(']') && !rest[at + 1..rest.len() - 1].contains(']') => &rest[..at],
        Some(_) => return None,
        None => rest.strip_suffix('/').unwrap_or(rest),
    };
    let host = rest.replace(r"\.", ".").replace(r"\-", "-");
    let last = host.rsplit_once('.')?.1;
    let is_whole = host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
        && (last.starts_with("xn--")
            || last.len() > 1 && last.chars().all(|c| c.is_ascii_alphabetic())
            || host.parse::<std::net::Ipv4Addr>().is_ok());
    is_whole.then_some(host)
}

/// A content blocker's rules as an extension's, with those that only name a host put together.
/// Also how many there was no room for.
fn for_extension(rules: &[Value]) -> (Vec<Value>, usize) {
    let mut made: Vec<Value> = Vec::new();
    let mut groups: HashMap<String, usize> = HashMap::new();
    let names = |value: &Value| -> Vec<Value> {
        let names = value.as_array().into_iter().flatten().filter_map(Value::as_str);
        names.map(|name| json!(name.trim_start_matches('*'))).collect()
    };
    let mut dropped = 0;
    // Exceptions first, as those must not be the ones dropped. Their priority says that they win.
    let (blocks, exceptions): (Vec<_>, Vec<_>) =
        rules.iter().partition(|rule| rule["action"]["type"] == "block");
    for (rule, blocks) in
        exceptions.into_iter().map(|rule| (rule, false)).chain(blocks.into_iter().map(|rule| (rule, true)))
    {
        let trigger = &rule["trigger"];
        let mut condition = Map::new();
        for (theirs, ours) in [("if-domain", "domains"), ("unless-domain", "excludedDomains")] {
            if trigger[theirs].is_array() {
                condition.insert(ours.into(), names(&trigger[theirs]).into());
            }
        }
        let wanted: Vec<_> =
            trigger["resource-type"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let mut kinds: Vec<_> = wanted
            .iter()
            .filter_map(|kind| {
                Some(match *kind {
                    "raw" | "fetch" => "xmlhttprequest",
                    "style-sheet" => "stylesheet",
                    "document" => "sub_frame",
                    // An extension's rules know no popups.
                    "popup" => return None,
                    other => other,
                })
            })
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        if !kinds.is_empty() {
            condition.insert("resourceTypes".into(), json!(kinds));
        } else if !wanted.is_empty() {
            continue;
        }
        if let Some([party]) = trigger["load-type"].as_array().map(Vec::as_slice) {
            let party = if party == "third-party" { "thirdParty" } else { "firstParty" };
            condition.insert("domainType".into(), party.into());
        }
        let filter = trigger["url-filter"].as_str().unwrap_or_default();
        let host = host_of(filter);
        let key = format!("{blocks}{}", Value::Object(condition.clone()));
        if let Some(host) = &host
            && let Some(at) = groups.get(&key)
            && let Some(hosts) = made[*at]["condition"]["requestDomains"].as_array_mut()
            && hosts.len() < HOSTS_IN_ONE
        {
            hosts.push(json!(host));
            continue;
        }
        if made.len() == MOST_IN_EXTENSION {
            dropped += 1;
            continue;
        }
        match host {
            Some(host) => {
                condition.insert("requestDomains".into(), json!([host]));
                groups.insert(key, made.len());
            }
            None => _ = condition.insert("regexFilter".into(), filter.into()),
        }
        let (priority, action) = if blocks { (1, "block") } else { (2, "allow") };
        made.push(
            json!({"id": made.len() + 1, "priority": priority, "action": {"type": action}, "condition": condition}),
        );
    }
    (made, dropped)
}

/// Writes them for the extension: a line that names this version, and then a rule to a line.
/// Returns how many there was no room for, or None if they have to wait: loading rules is hard
/// work for Safari, which keeps much of the memory it took. So unless they are `wanted_now`, there
/// are new ones once a day.
pub fn write(
    lists: impl IntoIterator<Item = List>,
    path: &Path,
    wanted_now: bool,
) -> io::Result<Option<usize>> {
    let (rules, dropped) = convert(lists, MOST);
    let (made, also) = for_extension(&rules);
    let lines: String = made.iter().map(|rule| format!("{rule}\n")).collect();
    let mut hasher = DefaultHasher::new();
    lines.hash(&mut hasher);
    let version = format!("{:x}", hasher.finish());
    let dropped = Some(dropped + also);
    if fs::read_to_string(path).is_ok_and(|text| text.lines().next() == Some(&version)) {
        return Ok(dropped);
    }
    // A date in the future says the clock was wrong.
    let age = || fs::metadata(path).ok()?.modified().ok()?.elapsed().ok();
    if !wanted_now && age().is_some_and(|age| age < DAY) {
        return Ok(None);
    }
    // Swapped in whole, as the extension may ask at any moment.
    let partial = path.with_extension("partial");
    fs::write(&partial, format!("{version}\n{lines}"))?;
    fs::rename(partial, path)?;
    Ok(dropped)
}

/// Some of the extension's rules, from number `from`, unless it has this version of them.
pub fn part(path: &Path, have: Option<&str>, from: usize) -> Option<Value> {
    const ROOM: usize = 256 * 1024;
    let text = fs::read_to_string(path).ok()?;
    let mut lines = text.lines();
    let version = lines.next()?;
    let (mut rules, mut size, mut next) = (Vec::new(), 0, None);
    if have != Some(version) {
        for (number, line) in lines.enumerate().skip(from) {
            if size >= ROOM {
                next = Some(number);
                break;
            }
            size += line.len();
            rules.push(serde_json::from_str::<Value>(line).ok()?);
        }
    }
    Some(json!({"version": version, "rules": rules, "next": next}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn rules(text: &str, most: usize) -> Vec<Value> {
        let list = List { text: text.to_owned(), kind: ListKind::Ordinary };
        convert([list], most).0
    }

    fn kinds(rules: &[Value]) -> Vec<&str> {
        rules.iter().map(|rule| rule["action"]["type"].as_str().unwrap()).collect()
    }

    #[test]
    fn keeps_blocking_and_exceptions_but_not_hiding() {
        let rules = rules(
            "||ads.test^\n@@||ads.test/ok.js\none.test##.promo\n##.advert\n~one.test#@?#.x\n~one.test#?@#.x",
            MOST,
        );
        assert_eq!(kinds(&rules)[0], "block");
        assert!(kinds(&rules)[1..].iter().all(|kind| *kind == "ignore-previous-rules"));
        assert!(rules.iter().all(|rule| rule["action"].get("selector").is_none()));
    }

    #[test]
    fn drops_blocks_rather_than_exceptions_when_there_are_too_many() {
        let all = rules("||a.test^\n||b.test^\n||c.test^\n@@||a.test/ok.js", MOST);
        let exceptions = kinds(&all).iter().filter(|kind| **kind != "block").count();
        let few = rules("||a.test^\n||b.test^\n||c.test^\n@@||a.test/ok.js", exceptions + 1);
        assert_eq!((few.len(), kinds(&few)[0]), (exceptions + 1, "block"));
        let list = List { text: "||a.test^\n||b.test^\n||c.test^".into(), kind: ListKind::Ordinary };
        let (kept, dropped) = convert([list], 2);
        let kept = json!(kept).to_string();
        assert!(dropped == 2 && kept.contains("a\\\\.test") && !kept.contains("b\\\\.test"));
    }

    #[test]
    fn puts_hosts_together_for_the_extension() {
        let text = "||a.test^\n||b.test^\n||ads.\n||c.test/x.js\n||d.test^$popup\n||e.test^$script,third-party,domain=one.test\n@@||a.test/ok.js";
        let (made, dropped) = for_extension(&rules(text, MOST));
        assert_eq!(dropped, 0);
        let with =
            |key: &str| made.iter().filter(|rule| !rule["condition"][key].is_null()).collect::<Vec<_>>();
        assert!(
            with("requestDomains")
                .iter()
                .any(|rule| rule["condition"]["requestDomains"] == json!(["a.test", "b.test"]))
        );
        assert!(
            with("regexFilter")
                .iter()
                .any(|rule| rule["condition"]["regexFilter"].as_str().unwrap().contains("ads"))
        );
        assert!(!json!(made).to_string().contains("d.test"));
        assert_eq!(
            with("domains")[0]["condition"],
            json!({"domains": ["one.test"], "domainType": "thirdParty", "requestDomains": ["e.test"], "resourceTypes": ["script"]})
        );
        assert!(made.iter().any(|rule| rule["priority"] == 2 && rule["action"]["type"] == "allow"));
        assert!(made.iter().enumerate().all(|(at, rule)| rule["id"] == at + 1));
    }

    #[test]
    fn writes_new_rules_once_a_day_unless_wanted_now() {
        let path = std::env::temp_dir().join(format!("ad150-rules-{}", std::process::id()));
        let list = |host: &str| [List { text: format!("||{host}^"), kind: ListKind::Ordinary }];
        let has = |host: &str| fs::read_to_string(&path).unwrap().contains(host);
        assert_eq!(write(list("one.test"), &path, false).unwrap(), Some(0), "the first ones");
        assert_eq!(write(list("two.test"), &path, false).unwrap(), None);
        assert!(has("one.test"));
        assert_eq!(write(list("one.test"), &path, false).unwrap(), Some(0), "nothing new");
        assert_eq!(write(list("three.test"), &path, true).unwrap(), Some(0));
        assert!(has("three.test"));
        let yesterday = std::time::SystemTime::now() - DAY;
        fs::File::options().append(true).open(&path).unwrap().set_modified(yesterday).unwrap();
        assert_eq!(write(list("two.test"), &path, false).unwrap(), Some(0));
        assert!(has("two.test"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn hiding_alone_makes_no_rules() {
        assert!(rules("", MOST).is_empty());
        assert!(rules("one.test##.promo", MOST).is_empty());
    }
}
