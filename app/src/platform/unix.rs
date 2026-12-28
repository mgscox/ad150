//! What macOS and Linux have in common.

use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tokio::net::{UnixListener, UnixStream};

pub use libc::AI_CANONNAME;

pub type Pid = i32;
pub type Stream = UnixStream;

/// The app's end of the control link: a socket in a folder only this user can open.
pub struct Listener(UnixListener);

impl Listener {
    pub async fn accept(&mut self) -> io::Result<Stream> {
        Ok(self.0.accept().await?.0)
    }
}

fn socket_path(dir: &Path) -> PathBuf {
    dir.join("control.sock")
}

/// Fails if another copy of the app is listening.
pub async fn listen(dir: &Path) -> io::Result<Listener> {
    create_private_dir(dir)?;
    if connect(dir).await.is_ok() {
        return Err(io::Error::new(io::ErrorKind::AddrInUse, "ad150 is already running"));
    }
    let path = socket_path(dir);
    // Left behind by a run that was killed: nothing answers on it.
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => UnixListener::bind(path).map(Listener),
    }
}

pub async fn connect(dir: &Path) -> io::Result<Stream> {
    UnixStream::connect(socket_path(dir)).await
}

/// The process at the other end. The kernel says, so there is nothing to forge.
pub fn peer(stream: &Stream) -> io::Result<Option<Pid>> {
    Ok(stream.peer_cred()?.pid())
}

/// Ends a process at once. A frozen one cannot act on a polite request.
pub fn kill(pid: Pid) {
    // SAFETY: sends a signal; touches no memory.
    unsafe { libc::kill(pid, libc::SIGKILL) };
}

/// Keeps a process's number from going to another process, which nothing here can do.
pub struct Held;

pub fn hold(_: Pid) -> Option<Held> {
    Some(Held)
}

/// Whether this is a shell that browsers start a messaging host through. They use none here.
pub fn is_shell(_: Pid) -> bool {
    false
}

pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// Fails if there is already something there.
pub fn create_private_file(path: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}
