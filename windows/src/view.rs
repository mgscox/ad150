//! What the window and the menu say, worked out from how the blocker is doing. The words are the
//! Mac app's where they can be.

use crate::{
    choices::{self, Choices},
    registry::BROWSERS,
};
use ad150::releases::Release;
use std::{collections::BTreeSet, fs, path::Path, time::UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State {
    /// Never turned on, or the user has taken the trust back.
    New,
    /// Waiting for the user to answer Windows.
    Asking,
    #[default]
    Starting,
    Blocking,
    Paused,
    Removing,
    /// On, or it would be, but something else decides where programs connect.
    Bypassed(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Browser {
    pub name: String,
    /// It has made connections through ad150 of late.
    pub is_filtered: bool,
    /// Whether its extension refuses cookie banners. None if nothing was heard from one.
    pub extension: Option<bool>,
    /// An administrator has given it a proxy of its own, so it does not come to ad150.
    pub is_managed: bool,
    /// Other programs of this user cannot change it. The blocker takes no other
    /// (`app/src/platform/windows.rs`).
    pub is_protected: bool,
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
    pub has_failed: bool,
}

impl List {
    /// `now` is in seconds since 1970.
    pub fn status(&self, now: u64) -> String {
        match self.updated {
            _ if !self.is_on => "Off".into(),
            _ if self.has_failed => "Couldn’t update".into(),
            Some(updated) => format!("Updated {}", ago(now, updated)),
            None => "Not here yet".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Lists {
    /// The user's own first.
    pub all: Vec<List>,
    pub are_updating: bool,
    /// Why the last change to them was not made.
    pub problem: Option<String>,
}

/// Whether there is a newer version.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Update {
    /// Not asked yet.
    #[default]
    Unknown,
    Asking,
    /// This is the newest.
    None,
    Newer(Release),
    Failed,
}

/// Everything there is to show. Totals only, never sites.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct View {
    pub state: State,
    pub blocked: Counts,
    pub banners: Counts,
    /// Those on this PC that ad150 works with.
    pub browsers: Vec<Browser>,
    pub lists: Lists,
    pub starts_at_login: bool,
    pub looks_for_updates: bool,
    pub update: Update,
    /// What went wrong with a setting.
    pub problem: Option<String>,
    /// Everything has been taken back, and the app can be deleted.
    pub is_removed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Counts {
    pub today: u64,
    pub week: u64,
}

impl View {
    pub fn title(&self) -> &str {
        match &self.state {
            State::New if self.is_removed => "ad150 is removed",
            State::New => "Block ads and trackers",
            State::Asking => "Windows needs your approval",
            State::Starting => "Starting…",
            State::Blocking if self.filtered().is_empty() => "Waiting for a browser",
            State::Blocking => "Blocking ads",
            State::Paused => "Paused",
            State::Removing => "Removing…",
            State::Bypassed(_) | State::Failed(_) => "Not blocking",
        }
    }

    /// A sentence or two under the title.
    pub fn detail(&self) -> String {
        match &self.state {
            State::New if self.is_removed => {
                "You can uninstall it in Windows’ settings now. If you added its extension to a browser, remove it there."
                    .into()
            }
            State::New => "Stopped before they reach your browser.".into(),
            State::Asking => {
                "Choose Yes to trust ad150’s certificate, so it can block ads on secure pages.".into()
            }
            State::Starting => "This takes a moment.".into(),
            State::Blocking => match self.filtered().as_slice() {
                [] if self.browsers.is_empty() => {
                    format!("ad150 works with {}. None of them is on this PC.", list(&BROWSERS.map(|it| it.0)))
                }
                [] => "ad150 is on. It blocks ads as soon as a browser below is opened.".into(),
                names => format!("Filtering {}.", list(names)),
            },
            State::Paused => "Your browsers are going straight to the internet.".into(),
            State::Removing => "Windows may ask before it deletes ad150’s certificate.".into(),
            State::Bypassed(why) | State::Failed(why) => why.clone(),
        }
    }

    /// The main button, unless there is only waiting to do.
    pub fn action(&self) -> Option<&'static str> {
        match self.state {
            State::New => Some("Turn On"),
            State::Paused => Some("Resume Blocking"),
            State::Bypassed(_) | State::Failed(_) => Some("Try Again"),
            State::Blocking => Some("Pause Blocking"),
            State::Asking | State::Starting | State::Removing => None,
        }
    }

    pub fn is_setting_up(&self) -> bool {
        matches!(self.state, State::New | State::Asking)
    }

    fn filtered(&self) -> Vec<&str> {
        self.browsers.iter().filter(|browser| browser.is_filtered).map(|browser| &*browser.name).collect()
    }

    /// What it did of late says nothing once ad150 is passed by.
    pub fn is_filtered(&self, browser: &Browser) -> bool {
        browser.is_filtered && self.state == State::Blocking
    }

    /// Whether there is an extension to add to it. The one in the Chrome Web Store is not for Firefox.
    pub fn takes_extension(browser: &Browser) -> bool {
        browser.name != "Firefox"
    }

    /// What to say beside a browser.
    pub fn browser_status(&self, browser: &Browser) -> String {
        let status = match () {
            _ if !browser.is_protected => return "Not supported, as it is for you only".into(),
            _ if browser.is_managed => return "Its proxy is set by your organisation".into(),
            _ if self.is_filtered(browser) => "✓ Filtered",
            _ if self.state == State::Blocking => "No traffic seen yet",
            _ => "Not filtered now",
        };
        match browser.extension {
            Some(true) => format!("{status}, and no cookie banners"),
            Some(false) => format!("{status}. Its extension is off."),
            None => status.into(),
        }
    }

    /// Once there is something to count, or something counting.
    pub fn counts_banners(&self) -> bool {
        self.banners.week > 0 || self.browsers.iter().any(|browser| browser.extension == Some(true))
    }

    /// `now` is in seconds since 1970.
    pub fn list_summary(&self, now: u64) -> String {
        let wanted: Vec<_> = self.lists.all.iter().filter(|list| list.is_on).collect();
        let arrived = wanted.iter().filter(|list| list.updated.is_some()).count();
        let failed = wanted.iter().filter(|list| list.has_failed).count();
        match wanted.iter().filter_map(|list| list.updated).max() {
            _ if self.lists.are_updating => "Updating…".into(),
            _ if self.state != State::Blocking => "Not in use now".into(),
            _ if wanted.is_empty() => "All switched off".into(),
            None if failed > 0 => "They couldn’t be fetched. ad150 tries again every hour.".into(),
            None => "Fetching for the first time".into(),
            Some(_) if failed > 0 => {
                format!("{failed} couldn’t be updated. The old copies stay in use.")
            }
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

    /// Under the setting for looking for new versions.
    pub fn update_summary(&self) -> String {
        match &self.update {
            Update::Unknown => "Asks ad150.app once a day, and sends nothing about you.".into(),
            Update::Asking => "Asking ad150.app…".into(),
            Update::None => format!("ad150 {} is the newest version.", ad150::releases::VERSION),
            Update::Newer(release) => format!("ad150 {} is available.", release.version),
            Update::Failed => "Couldn’t find out. ad150 tries again later.".into(),
        }
    }

    /// The version that there is to download, if any.
    pub fn newer(&self) -> Option<&str> {
        self.release().map(|release| &*release.version)
    }

    pub fn release(&self) -> Option<&Release> {
        if let Update::Newer(release) = &self.update { Some(release) } else { None }
    }

    /// What shows when the mouse is over the icon.
    pub fn tip(&self) -> String {
        let tip = self.state_tip();
        match self.newer() {
            Some(version) => format!("{tip}\nad150 {version} is available"),
            None => tip,
        }
    }

    fn state_tip(&self) -> String {
        let blocked = grouped(self.blocked.today);
        match self.state {
            State::New => "ad150: not set up".into(),
            State::Blocking => format!("ad150: {}\n{blocked} blocked today", self.title()),
            _ => format!("ad150: {}", self.title()),
        }
    }
}

impl List {
    /// Every list there is, going by the user's choices and the copies in `dir`.
    pub fn all(dir: &Path, choices: &Choices, failed: &BTreeSet<String>) -> Vec<Self> {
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
                has_failed: failed.contains(name),
            }
        };
        let own = choices.own.iter().map(|own| list(&own.id, &own.title, true));
        let included = ad150::lists::defaults();
        own.chain(included.iter().map(|source| list(&source.name, choices::title(&source.name), false)))
            .collect()
    }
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

/// 1234567 as 1,234,567.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(state: State, filtered: &[bool]) -> View {
        let browser = |(name, is_filtered): (&str, &bool)| Browser {
            name: name.into(),
            is_filtered: *is_filtered,
            extension: None,
            is_managed: false,
            is_protected: true,
        };
        let browsers = ["Google Chrome", "Microsoft Edge"].into_iter().zip(filtered).map(browser).collect();
        View { state, browsers, ..View::default() }
    }

    #[test]
    fn never_says_it_blocks_when_no_browser_comes_through() {
        assert_eq!(view(State::Blocking, &[true, true]).title(), "Blocking ads");
        assert_eq!(
            view(State::Blocking, &[true, true]).detail(),
            "Filtering Google Chrome and Microsoft Edge."
        );
        assert_eq!(view(State::Blocking, &[false, true]).detail(), "Filtering Microsoft Edge.");
        assert_eq!(view(State::Blocking, &[false, false]).title(), "Waiting for a browser");
        assert_eq!(
            view(State::Blocking, &[]).detail(),
            "ad150 works with Google Chrome, Microsoft Edge, Brave, Vivaldi and Firefox. None of them is on this PC."
        );
        assert_eq!(view(State::Paused, &[true]).title(), "Paused");
    }

    #[test]
    fn says_how_each_browser_is_doing() {
        let mut view = view(State::Blocking, &[true, false]);
        let status = |view: &View| view.browsers.iter().map(|it| view.browser_status(it)).collect::<Vec<_>>();
        assert_eq!(status(&view), ["✓ Filtered", "No traffic seen yet"]);
        assert!(!view.counts_banners());
        view.browsers[0].extension = Some(true);
        view.browsers[1].extension = Some(false);
        assert_eq!(
            status(&view),
            ["✓ Filtered, and no cookie banners", "No traffic seen yet. Its extension is off."]
        );
        assert!(view.counts_banners());
        view.browsers[0].is_managed = true;
        view.browsers[1].is_protected = false;
        assert!(status(&view)[0].contains("organisation") && status(&view)[1].contains("Not supported"));
        view.state = State::Bypassed("why".into());
        assert_eq!(
            (view.title(), &*view.detail(), view.action()),
            ("Not blocking", "why", Some("Try Again"))
        );
        view.browsers[0].is_managed = false;
        assert!(status(&view)[0].starts_with("Not filtered now"));
    }

    #[test]
    fn offers_what_can_be_done() {
        let action = |state| view(state, &[]).action();
        assert_eq!(action(State::New), Some("Turn On"));
        assert_eq!(action(State::Failed("why".into())), Some("Try Again"));
        assert_eq!(action(State::Asking), None);
        assert_eq!(view(State::Failed("why".into()), &[]).detail(), "why");
    }

    #[test]
    fn sums_up_the_lists() {
        let list = |updated, is_on| List {
            name: "a".into(),
            title: "A".into(),
            is_own: false,
            is_on,
            updated,
            has_failed: false,
        };
        let mut view = view(State::Blocking, &[]);
        view.lists.all =
            vec![list(Some(1000), true), list(Some(4000), true), list(None, true), list(None, false)];
        assert_eq!(view.list_summary(4000), "2 of 3 ready");
        let status = |view: &View| view.lists.all.iter().map(|list| list.status(4600)).collect::<Vec<_>>();
        assert_eq!(status(&view), ["Updated 1 hour ago", "Updated 10 minutes ago", "Not here yet", "Off"]);
        view.lists.all[2].updated = Some(3000);
        assert_eq!(view.list_summary(4030), "3 lists, updated just now");
        assert_eq!(view.list_summary(4000 + 7200), "3 lists, updated 2 hours ago");
        assert_eq!(view.list_summary(4000 + 86400), "3 lists, updated 1 day ago");
        view.lists.all[0].has_failed = true;
        assert_eq!(view.list_summary(4000), "1 couldn’t be updated. The old copies stay in use.");
        assert_eq!(status(&view)[0], "Couldn’t update");
        view.lists.all.clear();
        assert_eq!(view.list_summary(0), "All switched off");
        view.state = State::Paused;
        assert_eq!(view.list_summary(0), "Not in use now");
    }

    #[test]
    fn says_when_there_is_a_newer_version() {
        let mut view = view(State::Paused, &[]);
        assert_eq!(view.tip(), "ad150: Paused");
        view.update = Update::Newer(Release { version: "9.0.0".into(), download: String::new() });
        assert_eq!(view.tip(), "ad150: Paused\nad150 9.0.0 is available");
        assert_eq!((view.newer(), &*view.update_summary()), (Some("9.0.0"), "ad150 9.0.0 is available."));
    }

    #[test]
    fn groups_digits() {
        assert_eq!([0, 999, 1000, 1234567].map(grouped), ["0", "999", "1,000", "1,234,567"]);
    }
}
