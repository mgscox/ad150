//! What the installer and the uninstaller have the program do for them (`windows/installer.iss`), without
//! a window: end the copy that is running, and take back all that ad150 did to this PC. Each gives the
//! code that the program ends with.

use crate::{blocker::Places, wide};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::null,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_COMMAND},
};

/// Ends the copy that is running, which puts Windows' proxy setting back. May be followed by a program,
/// whose copies are to end too.
pub const END: &str = "--end";
/// Ends it, takes everything back and deletes ad150's folder, with the user's choices and counts.
pub const REMOVE: &str = "--remove";
/// After `REMOVE`: asks the user nothing. As Windows would ask about the certificate, that stays.
pub const SILENT: &str = "--silent";

/// All of it was done. For `END`, there was nothing to end.
pub const DONE: i32 = 0;
pub const FAILED: i32 = 1;
/// All but this: Windows still trusts the certificate. Its key is gone, so nobody can use it.
pub const STILL_TRUSTED: i32 = 2;
/// For `END`: there was a copy, and it has ended.
pub const ENDED: i32 = 10;

/// The menu's item that quits, by number. Versions before have the same.
pub const QUIT: usize = 201;

/// A copy that is asked to quit saves its counts, and gives browsers a moment to go direct.
const QUITS_WITHIN: Duration = Duration::from_secs(15);

/// What a copy is known by to a second one. A copy that keeps its files elsewhere, as tests do, is
/// not a second one.
pub fn class() -> *const u16 {
    static CLASS: OnceLock<Vec<u16>> = OnceLock::new();
    let name = || match std::env::var("AD150_DIR") {
        // Neither name may have a `\` in it.
        Ok(dir) => wide(format!("ad150 {}", dir.replace('\\', "/"))),
        Err(_) => wide("ad150"),
    };
    CLASS.get_or_init(name).as_ptr()
}

pub fn end(program: Option<&Path>) -> i32 {
    match end_copies(program) {
        Ok(false) => DONE,
        Ok(true) => ENDED,
        Err(error) => fail(&error),
    }
}

pub fn remove(is_silent: bool) -> i32 {
    let removed = std::env::current_exe()
        .and_then(|program| end_copies(Some(&program)))
        .and_then(|_| take_back(&Places::usual()?, !is_silent));
    match removed {
        Ok(true) => DONE,
        Ok(false) => STILL_TRUSTED,
        Err(error) => fail(&error),
    }
}

/// Nobody sees this, unless they send it to a file.
fn fail(error: &io::Error) -> i32 {
    eprintln!("{error}");
    FAILED
}

/// Whether the certificate is gone too. If one thing fails, the rest is done all the same.
fn take_back(places: &Places, may_ask: bool) -> io::Result<bool> {
    let steps = [
        places.routing().release(),
        places.registry.do_not_start_at_login(),
        places.registry.remove_host(),
        // Before Windows asks about the certificate. Whatever the answer, it is of no use to anyone then.
        places.key.delete(),
        match fs::remove_dir_all(&places.dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            done => done,
        },
    ];
    if may_ask {
        // What counts is whether it is still there.
        let _ = places.roots.remove();
    }
    steps.into_iter().collect::<io::Result<()>>()?;
    Ok(!places.roots.has_any()?)
}

/// Every process of `program`, and of the copy with a window, wherever that is. Says whether there were
/// any. Another copy also watches the first (`keeper.rs`), and ends with it.
fn end_copies(program: Option<&Path>) -> io::Result<bool> {
    let mut programs: Vec<_> = program.map(same).into_iter().collect();
    // SAFETY: the name ends in a zero, and there is room for the number.
    let (window, pid) = unsafe {
        let (window, mut pid) = (FindWindowW(class(), null()), 0);
        GetWindowThreadProcessId(window, &mut pid);
        (window, pid)
    };
    let mut is_ours = false;
    if !window.is_null() {
        let running = path_of(&open(pid)?)?;
        // Another program may have a window of that name.
        is_ours = running.file_name().is_some_and(|name| name.eq_ignore_ascii_case("ad150.exe"));
        if is_ours {
            programs.push(same(&running));
        }
    }
    // Before asking, as it may be gone at once.
    let copies = copies_of(&programs)?;
    if is_ours {
        // SAFETY: only numbers go in.
        unsafe { PostMessageW(window, WM_COMMAND, QUIT, 0) };
    }
    wait_or_end(&copies, QUITS_WITHIN)?;
    Ok(!copies.is_empty())
}

/// The processes of these programs, but for this one.
fn copies_of(programs: &[String]) -> io::Result<Vec<OwnedHandle>> {
    let others = processes()?.into_iter().filter(|pid| *pid != std::process::id());
    let is_copy = |process: &OwnedHandle| path_of(process).is_ok_and(|path| programs.contains(&same(&path)));
    Ok(others.filter_map(|pid| open(pid).ok()).filter(is_copy).collect())
}

/// Waits for them to end by themselves, and then ends them.
fn wait_or_end(copies: &[OwnedHandle], within: Duration) -> io::Result<()> {
    let start = Instant::now();
    for copy in copies {
        if !has_ended(copy, within.saturating_sub(start.elapsed())) {
            // The code that Task Manager leaves, after which the keeper does not start it again.
            // SAFETY: the handle is open.
            unsafe { TerminateProcess(copy.as_raw_handle(), 1) };
            if !has_ended(copy, Duration::from_secs(5)) {
                return Err(io::Error::other("ad150 is running, and could not be ended"));
            }
        }
    }
    Ok(())
}

/// The same for one file, however its path is written.
fn same(path: &Path) -> String {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    path.to_string_lossy().to_lowercase()
}

fn open(pid: u32) -> io::Result<OwnedHandle> {
    let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
    // SAFETY: the handle is valid, and closed when it goes out of use.
    unsafe {
        let process = OpenProcess(rights, 0, pid);
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(process))
    }
}

fn has_ended(process: &OwnedHandle, within: Duration) -> bool {
    // SAFETY: the handle is open.
    unsafe { WaitForSingleObject(process.as_raw_handle(), within.as_millis() as u32) == WAIT_OBJECT_0 }
}

fn path_of(process: &OwnedHandle) -> io::Result<PathBuf> {
    let mut path = vec![0; 32_768]; // As long as a path can be.
    let mut length = path.len() as u32;
    // SAFETY: `length` says how much room there is in `path`.
    if unsafe { QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut length) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(OsString::from_wide(&path[..length as usize]).into())
}

fn processes() -> io::Result<Vec<u32>> {
    // SAFETY: `entry` says its own size, and the handle is closed when it goes out of use.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let list = OwnedHandle::from_raw_handle(list);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut pids = Vec::new();
        let mut is_there = Process32FirstW(list.as_raw_handle(), &mut entry);
        while is_there != 0 {
            pids.push(entry.th32ProcessID);
            is_there = Process32NextW(list.as_raw_handle(), &mut entry);
        }
        Ok(pids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocker::tests::Setting;
    use ad150::authority::Authority;
    use std::process::{Command, Stdio};

    #[test]
    fn takes_everything_back_but_the_trust_if_it_may_not_ask() {
        let setting = Setting::new("setup");
        let places = &setting.places;
        let set_up = || {
            fs::create_dir_all(&places.dir).unwrap();
            let authority = Authority::with_key(&places.dir, places.key.open_or_make().unwrap()).unwrap();
            places.roots.trust(authority.root()).unwrap();
            places.registry.start_at_login(Path::new("ad150.exe")).unwrap();
            places.routing().claim(1).unwrap();
        };
        for (may_ask, is_gone) in [(false, false), (true, true)] {
            set_up();
            assert_eq!(take_back(places, may_ask).unwrap(), is_gone);
            assert!(!places.dir.exists() && !places.key.exists() && !places.registry.starts_at_login());
            assert_eq!(places.routing().held().unwrap(), crate::routing::Held::Free);
        }
        // Again, with nothing left to do.
        assert!(take_back(places, false).unwrap());
    }

    #[test]
    fn ends_every_copy_of_a_program_and_no_other() {
        let dir = std::env::temp_dir().join(format!("ad150-setup-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let (ours, other) = (dir.join("ours.exe"), dir.join("other.exe"));
        let ping = Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\PING.EXE");
        let start = |program: &Path| {
            fs::copy(&ping, program).unwrap();
            Command::new(program).args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap()
        };
        let (mut first, mut second) = (start(&ours), start(&other));
        // Processes that have no window to ask are ended after a while.
        let copies = copies_of(&[same(&ours)]).unwrap();
        assert_eq!(copies.len(), 1);
        wait_or_end(&copies, Duration::ZERO).unwrap();
        assert_eq!(first.wait().unwrap().code(), Some(1));
        assert!(second.try_wait().unwrap().is_none());
        assert!(copies_of(&[same(&ours)]).unwrap().is_empty());
        second.kill().unwrap();
        second.wait().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
