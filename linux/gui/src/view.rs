//! What the window says, worked out from what the blocker answers. The words are the Windows app's
//! where they can be.

use crate::choices::{self, Choices};
use serde_json::Value;
use std::{fs, path::Path, time::UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum State {
    #[default]
    Starting,
    Blocking,
    /// The blocker is not running.
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Counts {
    pub today: u64,
    pub week: u64,
}

impl Counts {
    fn read(status: &Value, name: &str) -> Self {
        let over = |days: &str| status[days][name].as_u64().unwrap_or(0);
        Self { today: over("today"), week: over("week") }
    }

    pub fn summary(&self) -> String {
        format!("{} today · {} in the last seven days", grouped(self.today), grouped(self.week))
    }
}

/// A browser on this computer that ad150 works with.
#[derive(Clone, Debug, PartialEq)]
pub struct Browser {
    pub name: String,
    /// Its extension has ad150 as the browser's proxy now.
    pub is_connected: bool,
}

/// A filter list, as the user sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub name: String,
    pub title: String,
    /// The user added it.
    pub is_own: bool,
    pub is_on: bool,
    /// When it was last known to be current, in seconds since 1970. None if there is no copy.
    pub updated: Option<u64>,
}

impl List {
    /// Every list there is, going by the user's choices and the copies in `dir`.
    pub fn all(dir: &Path, choices: &Choices) -> Vec<Self> {
        let list = |name: &str, title: &str, is_own| {
            let date = || {
                let modified = fs::metadata(choices::copy_of(dir, name)).ok()?.modified().ok()?;
                Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs())
            };
            Self {
                name: name.to_owned(),
                title: title.to_owned(),
                is_own,
                is_on: !choices.off.contains(name),
                updated: date(),
            }
        };
        let own = choices.own.iter().map(|own| list(&own.id, &own.title, true));
        let included = ad150::lists::defaults();
        own.chain(included.iter().map(|source| list(&source.name, choices::title(&source.name), false)))
            .collect()
    }

    /// `now` is in seconds since 1970.
    pub fn status(&self, now: u64) -> String {
        match self.updated {
            _ if !self.is_on => "Off".into(),
            Some(updated) => format!("Updated {}", ago(now, updated)),
            None => "Not here yet".into(),
        }
    }
}

/// Everything there is to show. Totals only, never sites.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct View {
    pub state: State,
    pub blocked: Counts,
    pub banners: Counts,
    pub browsers: Vec<Browser>,
    pub lists: Vec<List>,
    /// The user has just asked for newer lists.
    pub are_updating: bool,
    /// The blocker's, once it has answered.
    pub version: Option<String>,
}

impl View {
    /// `status` is the blocker's answer, if it gave one, `kept` what was counted before it stopped,
    /// and `installed` the browsers on this computer that ad150 works with.
    pub fn new(
        status: Option<&Value>,
        kept: &Value,
        is_starting: bool,
        installed: &[String],
        lists: Vec<List>,
    ) -> Self {
        let null = Value::Null;
        let state = match status {
            Some(_) => State::Blocking,
            None if is_starting => State::Starting,
            None => State::Paused,
        };
        let counts = status.unwrap_or(kept);
        let status = status.unwrap_or(&null);
        let paired = status["paired"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let paired: Vec<_> = paired.collect();
        // One that the user allowed in a browsers.json of their own is not among the installed.
        let more = paired.iter().filter(|name| !installed.iter().any(|known| known == *name));
        let names = installed.iter().map(|name| &**name).chain(more.copied());
        let browsers =
            names.map(|name| Browser { name: name.to_owned(), is_connected: paired.contains(&name) });
        Self {
            state,
            blocked: Counts::read(counts, "blocked"),
            banners: Counts::read(counts, "banners"),
            browsers: browsers.collect(),
            lists,
            are_updating: false,
            version: status["version"].as_str().map(str::to_owned),
        }
    }

    pub fn title(&self) -> &str {
        match self.state {
            State::Starting => "Starting…",
            State::Blocking if self.connected().is_empty() => "Waiting for a browser",
            State::Blocking => "Blocking ads",
            State::Paused => "Paused",
        }
    }

    /// A sentence or two under the title.
    pub fn detail(&self) -> String {
        match self.state {
            State::Starting => "This takes a moment.".into(),
            State::Blocking => match self.connected().as_slice() {
                [] if self.browsers.is_empty() => {
                    "ad150 works with Chrome, Edge, Chromium and Firefox. None of \
                    them is on this computer as a normal package."
                        .into()
                }
                [] => {
                    "ad150 is on. It blocks ads in a browser below that is open and has its extension.".into()
                }
                names => format!("Filtering {}.", list(names)),
            },
            State::Paused => {
                "Your browsers are going straight to the internet. ad150 starts again when you log in.".into()
            }
        }
    }

    /// Whether the switch is on.
    pub fn is_on(&self) -> bool {
        self.state != State::Paused
    }

    fn connected(&self) -> Vec<&str> {
        self.browsers.iter().filter(|browser| browser.is_connected).map(|browser| &*browser.name).collect()
    }

    /// What to say under a browser.
    pub fn browser_status(&self, browser: &Browser) -> &'static str {
        match self.state {
            State::Blocking if browser.is_connected => "✓ Filtered",
            State::Blocking => "Not connected. It has to be open, with ad150’s extension added.",
            _ => "Not filtered now",
        }
    }

    /// `now` is in seconds since 1970.
    pub fn list_summary(&self, now: u64) -> String {
        let wanted: Vec<_> = self.lists.iter().filter(|list| list.is_on).collect();
        let arrived = wanted.iter().filter(|list| list.updated.is_some()).count();
        match wanted.iter().filter_map(|list| list.updated).max() {
            _ if self.state != State::Blocking => "Not in use now".into(),
            _ if self.are_updating => "Updating…".into(),
            _ if wanted.is_empty() => "All switched off".into(),
            None => "Fetching for the first time".into(),
            Some(_) if arrived < wanted.len() => format!("{arrived} of {} ready", wanted.len()),
            Some(newest) => {
                format!(
                    "{arrived} {}, updated {}",
                    if arrived == 1 { "list" } else { "lists" },
                    ago(now, newest)
                )
            }
        }
    }
}

/// The names of the browsers in `browsers.json` that are on this computer.
pub fn installed(browsers: &str, is_there: impl Fn(&Path) -> bool) -> Vec<String> {
    let browsers: Value = serde_json::from_str(browsers).unwrap_or_default();
    let browsers = browsers["linux"].as_array().into_iter().flatten();
    let is_here = |browser: &&Value| {
        let paths = browser["paths"].as_array().into_iter().flatten().filter_map(Value::as_str);
        paths.into_iter().any(|path| is_there(Path::new(path)))
    };
    browsers.filter(is_here).filter_map(|browser| browser["name"].as_str()).map(str::to_owned).collect()
}

/// "A, B and C"
fn list(names: &[&str]) -> String {
    match names {
        [names @ .., last] if !names.is_empty() => format!("{} and {last}", names.join(", ")),
        _ => names.concat(),
    }
}

fn ago(now: u64, then: u64) -> String {
    let (number, unit) = match now.saturating_sub(then) / 60 {
        0 => return "just now".into(),
        minutes @ 1..60 => (minutes, "minute"),
        minutes @ 60..1440 => (minutes / 60, "hour"),
        minutes => (minutes / 1440, "day"),
    };
    format!("{number} {unit}{} ago", if number == 1 { "" } else { "s" })
}

/// "1,234,567"
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BROWSERS: &str = include_str!("../../../app/data/browsers.json");

    fn chrome_and_edge() -> Vec<String> {
        installed(BROWSERS, |path| {
            path.starts_with("/opt/google/chrome") || path.starts_with("/opt/microsoft")
        })
    }

    fn lists(dates: &[(bool, Option<u64>)]) -> Vec<List> {
        let list = |(is_on, updated): &(bool, Option<u64>)| List {
            name: "easylist".into(),
            title: "EasyList".into(),
            is_own: false,
            is_on: *is_on,
            updated: *updated,
        };
        dates.iter().map(list).collect()
    }

    #[test]
    fn finds_the_browsers_that_are_here() {
        assert_eq!(chrome_and_edge(), ["Google Chrome", "Microsoft Edge"]);
        assert!(installed(BROWSERS, |path| path == Path::new("/snap/bin/chromium")).is_empty());
        assert!(installed("{", |_| true).is_empty());
    }

    #[test]
    fn says_how_the_blocker_is_doing() {
        let installed = chrome_and_edge();
        let status = json!({
            "paired": ["Google Chrome", "My Browser"], "version": "1.2.3",
            "today": {"blocked": 1234, "banners": 2}, "week": {"blocked": 1234567, "banners": 30},
        });
        let view = View::new(Some(&status), &Value::Null, false, &installed, Vec::new());
        assert_eq!((view.title(), view.is_on()), ("Blocking ads", true));
        assert_eq!(view.detail(), "Filtering Google Chrome and My Browser.");
        assert_eq!(view.blocked.summary(), "1,234 today · 1,234,567 in the last seven days");
        assert_eq!(view.banners, Counts { today: 2, week: 30 });
        assert_eq!(view.version.as_deref(), Some("1.2.3"));
        let names: Vec<_> =
            view.browsers.iter().map(|browser| (&*browser.name, browser.is_connected)).collect();
        assert_eq!(names, [("Google Chrome", true), ("Microsoft Edge", false), ("My Browser", true)]);
        assert_eq!(view.browser_status(&view.browsers[0]), "✓ Filtered");
        assert!(view.browser_status(&view.browsers[1]).starts_with("Not connected"));

        let view = View::new(Some(&json!({})), &Value::Null, false, &installed, Vec::new());
        assert_eq!(view.title(), "Waiting for a browser");
        assert!(view.detail().starts_with("ad150 is on."));
        let view = View::new(Some(&json!({})), &Value::Null, false, &[], Vec::new());
        assert!(view.detail().contains("None of them is on this computer"));

        let view = View::new(None, &Value::Null, true, &installed, Vec::new());
        assert_eq!((view.title(), view.is_on()), ("Starting…", true));
        let kept = json!({"today": {"blocked": 5}, "week": {"blocked": 8}});
        let view = View::new(None, &kept, false, &installed, Vec::new());
        assert_eq!((view.title(), view.is_on()), ("Paused", false));
        assert_eq!(view.browser_status(&view.browsers[0]), "Not filtered now");
        assert_eq!((view.blocked, view.banners), (Counts { today: 5, week: 8 }, Counts::default()));
    }

    #[test]
    fn sums_up_the_lists() {
        let summary = |status: Option<&Value>, dates: &[(bool, Option<u64>)]| {
            View::new(status, &Value::Null, false, &[], lists(dates)).list_summary(10_000)
        };
        let on = json!({});
        let on = Some(&on);
        assert_eq!(
            summary(on, &[(true, Some(2_800)), (true, Some(1_000)), (false, None)]),
            "2 lists, updated 2 hours ago"
        );
        assert_eq!(summary(on, &[(true, Some(9_990))]), "1 list, updated just now");
        assert_eq!(summary(on, &[(true, Some(9_000)), (true, None)]), "1 of 2 ready");
        assert_eq!(summary(on, &[(true, None)]), "Fetching for the first time");
        assert_eq!(summary(on, &[(false, Some(1))]), "All switched off");
        assert_eq!(summary(None, &[(true, Some(1))]), "Not in use now");
        let mut view = View::new(on, &Value::Null, false, &[], lists(&[(true, Some(1))]));
        view.are_updating = true;
        assert_eq!(view.list_summary(10_000), "Updating…");
        let [list, off] = &lists(&[(true, Some(1_000_000 - 3 * 86_400)), (false, Some(1))])[..] else {
            panic!()
        };
        assert_eq!(
            (list.status(1_000_000), off.status(1_000_000)),
            ("Updated 3 days ago".into(), "Off".into())
        );
    }

    #[test]
    fn groups_digits() {
        let all = [0, 999, 1000, 12_345, 123_456, 1_000_000].map(grouped);
        assert_eq!(all, ["0", "999", "1,000", "12,345", "123,456", "1,000,000"]);
    }
}
