//! What ad150 writes in this user's part of the registry: starting at sign-in. And what it reads there.
//! The proxy setting is in `routing.rs`.

use crate::wide;
use std::{
    io,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
    System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
        RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
    },
};

/// What versions before used to have the browsers' extension talk to them.
const HOST: &str = "com.ad150.host";
/// Each browser's name in `app/data/browsers.json`, its program, and its key in the registry.
pub const BROWSERS: [(&str, &str, &str); 5] = [
    ("Google Chrome", "chrome.exe", r"Google\Chrome"),
    ("Microsoft Edge", "msedge.exe", r"Microsoft\Edge"),
    ("Brave", "brave.exe", r"BraveSoftware\Brave"),
    ("Vivaldi", "vivaldi.exe", "Vivaldi"),
    ("Firefox", "firefox.exe", r"Mozilla\Firefox"),
];
const RUN: &str = r"Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "ad150";
/// Has the app start without its window.
pub const IN_BACKGROUND: &str = "--background";

fn check(error: u32) -> io::Result<()> {
    if error == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(error as i32)) }
}

/// What is not there needs no deleting.
fn gone(error: u32) -> io::Result<()> {
    check(if matches!(error, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) { 0 } else { error })
}

pub(crate) fn text(hive: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut value = vec![0u16; 32_768];
    let mut size = size_of_val(value.as_slice()) as u32;
    // SAFETY: `size` says how much room there is in `value`.
    let error = unsafe {
        RegGetValueW(
            hive,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    check(error).ok()?;
    // The size is in bytes, and counts the zero at the end.
    String::from_utf16(&value[..(size as usize / 2).saturating_sub(1)]).ok()
}

pub(crate) fn number(hive: HKEY, key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let (mut value, mut size) = (0u32, 4);
    // SAFETY: there is room for the one number.
    let error = unsafe {
        RegGetValueW(
            hive,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    check(error).ok().map(|()| value)
}

/// Whether the user has Windows show apps dark.
pub fn is_dark() -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    number(HKEY_CURRENT_USER, key, "AppsUseLightTheme") == Some(0)
}

/// Where the browser is on this PC, for this user or for all.
pub fn installed(program: &str) -> Option<PathBuf> {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{program}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|hive| text(hive, &key, ""))
        .map(|path| PathBuf::from(path.trim_matches('"')))
        .find(|path| path.exists())
}

/// A key of this user's, which is `Software` but for tests.
#[derive(Clone)]
pub struct Registry(pub String);

impl Registry {
    pub fn set(&self, key: &str, name: &str, value: &str) -> io::Result<()> {
        let (key, name, value) = (wide(format!(r"{}\{key}", self.0)), wide(name), wide(value));
        let size = size_of_val(value.as_slice()) as u32;
        // SAFETY: all end in a zero, and `size` is that of `value`.
        check(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                size,
            )
        })
    }

    pub fn get(&self, key: &str, name: &str) -> Option<String> {
        text(HKEY_CURRENT_USER, &format!(r"{}\{key}", self.0), name)
    }

    /// Takes away what versions before told Chrome and Edge about their messaging host.
    pub fn remove_host(&self) -> io::Result<()> {
        BROWSERS
            .iter()
            .try_for_each(|(_, _, key)| self.delete(&format!(r"{key}\NativeMessagingHosts\{HOST}")))
    }

    fn delete(&self, key: &str) -> io::Result<()> {
        let key = wide(format!(r"{}\{key}", self.0));
        // SAFETY: `key` ends in a zero.
        gone(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) })
    }

    pub fn start_at_login(&self, program: &Path) -> io::Result<()> {
        self.set(RUN, NAME, &format!("\"{}\" {IN_BACKGROUND}", program.display()))
    }

    pub fn starts_at_login(&self) -> bool {
        self.get(RUN, NAME).is_some()
    }

    pub fn do_not_start_at_login(&self) -> io::Result<()> {
        let key = wide(format!(r"{}\{RUN}", self.0));
        // SAFETY: both end in a zero.
        gone(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(NAME).as_ptr()) })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A key that goes when the test ends.
    pub struct Hive(pub Registry);

    impl Hive {
        pub fn new(name: &str) -> Self {
            Self(Registry(format!(r"Software\ad150-test-{name}-{}", std::process::id())))
        }
    }

    impl Drop for Hive {
        fn drop(&mut self) {
            let key = wide(&self.0.0);
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
        }
    }

    #[test]
    fn takes_back_only_its_own_host() {
        let hive = Hive::new("host");
        hive.0.remove_host().unwrap();
        let keys = [r"Google\Chrome\NativeMessagingHosts", r"Microsoft\Edge\NativeMessagingHosts"];
        for key in keys {
            hive.0.set(&format!(r"{key}\{HOST}"), "", "x").unwrap();
            hive.0.set(&format!(r"{key}\com.other"), "", "x").unwrap();
        }
        hive.0.remove_host().unwrap();
        for key in keys {
            assert_eq!(hive.0.get(&format!(r"{key}\{HOST}"), ""), None);
            assert_eq!(hive.0.get(&format!(r"{key}\com.other"), "").as_deref(), Some("x"));
        }
    }

    #[test]
    fn starts_at_login_and_stops_that() {
        let hive = Hive::new("login");
        hive.0.do_not_start_at_login().unwrap();
        hive.0.start_at_login(Path::new(r"C:\Program Files\ad150\ad150.exe")).unwrap();
        assert!(hive.0.starts_at_login());
        let line = r#""C:\Program Files\ad150\ad150.exe" --background"#;
        assert_eq!(hive.0.get(RUN, NAME).as_deref(), Some(line));
        hive.0.do_not_start_at_login().unwrap();
        assert!(!hive.0.starts_at_login());
    }

    /// The window can only speak for a browser under the name that the blocker has for it.
    #[test]
    fn lists_the_browsers_that_the_blocker_knows() {
        let known: serde_json::Value =
            serde_json::from_str(include_str!("../../app/data/browsers.json")).unwrap();
        let known = known["windows"].as_array().unwrap().iter();
        let known: Vec<_> = known.map(|it| (&it["name"], &it["identifiers"][0])).collect();
        let ours = BROWSERS.map(|(name, program, _)| (name.into(), program.into()));
        assert_eq!(known, ours.each_ref().map(|(name, program)| (name, program)));
    }

    #[test]
    fn finds_the_browsers_on_this_pc() {
        assert!(installed("msedge.exe").is_some_and(|edge| ad150::platform::is_protected(&edge)));
        assert_eq!(installed("ad150-is-no-browser.exe"), None);
    }
}
