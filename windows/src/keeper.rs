//! A second, nearly idle copy of the program, which watches the first. If the proxy inside that freezes,
//! every program that goes by Windows' proxy setting waits for it, so this ends it and starts it again.
//! The same after a crash. If the first is not to start again, this puts Windows' proxy setting back.

use crate::{registry::IN_BACKGROUND, routing::Routing};
use ad150::platform::{self, KILLED};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::{Child, Command},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{STATUS_CONTROL_C_EXIT, WAIT_TIMEOUT},
    System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        WaitForSingleObject,
    },
};

/// Followed by the process to watch.
pub const KEEP: &str = "--keep";
/// There is a keeper already.
pub const KEPT: &str = "--kept";
/// It has failed too often, so it should not block until the user says so.
pub const STAY_OFF: &str = "--stay-off";

/// If it fails more often than this, something is wrong that starting again does not cure.
const MOST: usize = 3;
const WITHIN: Duration = Duration::from_secs(10 * 60);

/// Between questions to the proxy, and how long it has for an answer.
const ASK_EVERY: Duration = Duration::from_secs(2);
const ANSWER_WITHIN: Duration = Duration::from_secs(3);
/// This many in a row without an answer. One may only mean that the PC has just been asleep.
const UNANSWERED: usize = 2;

/// Whether a process that left this behind should be started again. Not after the user has ended it,
/// by Quit (0) or with another program such as Task Manager (1 or -1), nor when Windows has, on signing out.
fn failed(code: u32) -> bool {
    // What Rust leaves behind when it gives up.
    const PANIC: u32 = 101;
    // Windows' own numbers for crashes.
    let is_crash = code >> 28 == 0xC && code != STATUS_CONTROL_C_EXIT as u32;
    code == KILLED || code == PANIC || is_crash
}

/// Whether to block again after a failure `now`, given those before.
fn may_block(failures: &mut Vec<Instant>, now: Instant) -> bool {
    failures.retain(|failure| now.duration_since(*failure) < WITHIN);
    failures.push(now);
    failures.len() <= MOST
}

fn ad150(arguments: &[&str]) -> io::Result<Child> {
    Command::new(std::env::current_exe()?).args(arguments).spawn()
}

/// Has another copy watch this one.
pub fn start() {
    let _ = ad150(&[KEEP, &std::process::id().to_string()]);
}

/// The other copy. Ends with the one it watches, unless that failed.
pub fn keep(pid: u32, routing: &Routing) {
    let mut failures = Vec::new();
    let mut code = watch(pid, routing);
    while code.is_some_and(failed) {
        let arguments = match may_block(&mut failures, Instant::now()) {
            true => [KEPT, IN_BACKGROUND],
            false => [KEPT, STAY_OFF],
        };
        // The handle in `again` keeps its number from going to another process.
        code = ad150(&arguments).ok().and_then(|again| watch(again.id(), routing));
    }
    // After Quit it has done this itself, and may have been opened again since.
    if code != Some(0) {
        let _ = routing.release();
    }
}

/// Until the process ends, by itself or because it has stopped answering. Gives what it left behind.
fn watch(pid: u32, routing: &Routing) -> Option<u32> {
    let mut unanswered = 0;
    wait_for(pid, || {
        unanswered = if routing.is_alive(ANSWER_WITHIN) { 0 } else { unanswered + 1 };
        if unanswered == UNANSWERED {
            platform::kill(pid);
        }
    })
}

/// Until the process ends, with something to do meanwhile. Gives what it left behind.
fn wait_for(pid: u32, mut meanwhile: impl FnMut()) -> Option<u32> {
    // SAFETY: the handle is valid, and closed when it goes out of use.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(process);
        while WaitForSingleObject(process.as_raw_handle(), ASK_EVERY.as_millis() as u32) == WAIT_TIMEOUT {
            meanwhile();
        }
        let mut code = 0;
        (GetExitCodeProcess(process.as_raw_handle(), &mut code) != 0).then_some(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::Hive;
    use std::process::Stdio;

    #[test]
    fn starts_again_after_a_failure_and_not_when_the_user_ended_it() {
        assert!(failed(KILLED) && failed(101) && failed(0xC000_0005) && failed(0xC000_0409));
        // DBG_TERMINATE_PROCESS is what Windows uses on signing out.
        assert!(!failed(0) && !failed(1) && !failed(u32::MAX));
        assert!(!failed(0x4001_0004) && !failed(0xC000_013A));
        let mut child = Command::new("cmd").args(["/c", "exit 7"]).spawn().unwrap();
        assert_eq!(wait_for(child.id(), || {}), Some(7));
        child.wait().unwrap();
    }

    #[test]
    fn ends_a_copy_that_does_not_answer() {
        let hive = Hive::new("keeper");
        let dir = std::env::temp_dir().join(format!("ad150-keeper-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let routing = Routing { registry: hive.0.clone(), dir: dir.clone() };
        // Accepts connections, and says nothing.
        let frozen = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        routing.claim(frozen.local_addr().unwrap().port()).unwrap();
        let mut child =
            Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        let start = Instant::now();
        assert_eq!(watch(child.id(), &routing), Some(KILLED));
        assert!(start.elapsed() < Duration::from_secs(15));
        child.wait().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gives_up_when_it_keeps_failing() {
        let (mut failures, start) = (Vec::new(), Instant::now());
        let mut after = |minutes: u64| may_block(&mut failures, start + Duration::from_secs(60 * minutes));
        assert_eq!([after(0), after(1), after(2), after(3)], [true, true, true, false]);
        assert!(!after(9));
        // By now, only the last two are recent.
        assert!(after(13));
        assert!(after(60 * 24));
    }
}
