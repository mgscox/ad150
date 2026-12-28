//! Starting and stopping the blocker, which is a systemd service of the user's where there is
//! systemd, and otherwise a program that the desktop starts at login.

use ad150::desk::{self, Ask};
use std::{
    fs, io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const UNIT: &str = "ad150.service";

pub struct Service {
    is_systemds: bool,
    /// Where the programs are.
    folder: PathBuf,
}

fn systemctl(arguments: &[&str]) -> Command {
    let mut command = Command::new("systemctl");
    command.arg("--user").args(arguments).stdin(Stdio::null()).stderr(Stdio::null());
    command
}

/// Runs it without waiting for it, as starting the service takes a while.
fn run(mut command: Command) -> io::Result<()> {
    let mut child = command.stdout(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

impl Service {
    pub fn find() -> Self {
        let is_systemds = systemctl(&["cat", UNIT]).output().is_ok_and(|output| output.status.success());
        let program = std::env::current_exe().unwrap_or_default();
        Self { is_systemds, folder: program.parent().unwrap_or(Path::new("/")).to_owned() }
    }

    /// Where the extension is, for the user to add to a browser.
    pub fn extension(&self) -> PathBuf {
        self.folder.join("extension")
    }

    /// The file that Firefox is given, which takes another extension than the others, and whether
    /// Mozilla has signed it, so that Firefox keeps it. Only a release has that one.
    pub fn firefox_extension(&self) -> (PathBuf, bool) {
        let signed = self.folder.join("ad150-firefox.xpi");
        match signed.is_file() {
            true => (signed, true),
            false => (self.folder.join("extension-firefox/manifest.json"), false),
        }
    }

    /// How long after `start` it may take before `is_starting` knows.
    pub fn patience(&self) -> u64 {
        if self.is_systemds { 3 } else { 30 }
    }

    /// Whether it is on its way, going by systemd. Without systemd, nobody knows.
    pub fn is_starting(&self) -> bool {
        let state = systemctl(&["is-active", UNIT]).output();
        self.is_systemds
            && state.is_ok_and(|state| [&b"active\n"[..], b"activating\n"].contains(&&state.stdout[..]))
    }

    pub fn start(&self) -> io::Result<()> {
        if self.is_systemds {
            return run(systemctl(&["start", UNIT]));
        }
        // As install.sh starts it.
        let cache = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/ad150");
        fs::create_dir_all(&cache)?;
        let log = fs::File::create(cache.join("log"))?;
        let mut command = Command::new(self.folder.join("app.sh"));
        command.stdin(Stdio::null()).stderr(log.try_clone()?).stdout(log).process_group(0);
        std::thread::spawn({
            let mut child = command.spawn()?;
            move || child.wait()
        });
        Ok(())
    }

    /// Until the user starts it again, or logs in again.
    pub fn stop(&self, dir: &Path) -> io::Result<()> {
        match self.is_systemds {
            true => run(systemctl(&["stop", UNIT])),
            false => desk::ask(dir, Ask::Quit).map(drop),
        }
    }
}
