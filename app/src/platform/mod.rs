//! Everything that differs between operating systems, and nothing else.
//!
//! Each system has one adapter, which supplies every name below. The rest of the app uses
//! only these, so it is the same code everywhere. An adapter that lacks one, or gives it
//! another shape, does not compile. The tests here hold for any adapter.
//!
//! To add a system, write its adapter and name it here. `unix` has what macOS and Linux
//! can share, and `signed` what macOS and Windows can.

#[cfg(unix)]
mod unix;

#[cfg(any(target_os = "macos", windows))]
mod signed;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod adapter;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod adapter;

#[cfg(windows)]
#[path = "windows.rs"]
mod adapter;

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
compile_error!("no adapter for this system yet: see docs/windows-and-linux.md");

/// Processes: who is who, and which of them holds a connection.
pub use adapter::{Browser, Held, Pid, family_owns_connection, hold, is_browser, is_shell, kill, parent};

/// The control link between the app and the messaging host.
pub use adapter::{Listener, Stream, connect, listen, peer};

/// Files that only this user can read, and where to keep them.
pub use adapter::{create_private_dir, create_private_file, data_dir};

/// The system's own view of certificates and hostnames.
pub use adapter::{AI_CANONNAME, may_be_revoked, update_revocations, verified_chain};

/// For the Safari trial, which is only for macOS.
#[cfg(target_os = "macos")]
pub use adapter::{children, is_signed_as};

/// For the Windows app, which says so if a browser would be refused, and starts again after a `kill`.
#[cfg(windows)]
pub use adapter::{KILLED, is_protected};

/// For the same app, which is the proxy of every program on the PC and has to tell them apart.
#[cfg(windows)]
pub use adapter::{Program, caller_at, callers_of, program_of};

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::ErrorKind, path::PathBuf, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        time::{sleep, timeout},
    };

    /// Short, because the path of a socket may not be long.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("ad150-{name}-{}", std::process::id())))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn the_link_carries_bytes_and_says_who_is_there() {
        let folder = Folder::new("link");
        assert!(connect(&folder.0).await.is_err());
        let mut listener = listen(&folder.0).await.unwrap();
        let (client, server) = tokio::join!(connect(&folder.0), listener.accept());
        let (mut client, mut server) = (client.unwrap(), server.unwrap());
        let me = std::process::id() as Pid;
        assert_eq!(peer(&client).unwrap(), Some(me));
        assert_eq!(peer(&server).unwrap(), Some(me));
        client.write_all(b"ask").await.unwrap();
        let mut heard = [0; 3];
        server.read_exact(&mut heard).await.unwrap();
        assert_eq!(&heard, b"ask");
    }

    #[tokio::test]
    async fn only_one_copy_of_the_app_can_listen_at_a_time() {
        let folder = Folder::new("one");
        let first = listen(&folder.0).await.unwrap();
        assert_eq!(listen(&folder.0).await.err().unwrap().kind(), ErrorKind::AddrInUse);
        drop(first);
        // Another test may be starting a program just now. On Unix, that has a copy of all we have open
        // until it is running, so the first may go on listening for a moment. Not asked too often: over
        // a hundred callers that nobody answers fill its queue, and then it seems to be gone.
        let again = async {
            while let Err(error) = listen(&folder.0).await {
                assert_eq!(error.kind(), ErrorKind::AddrInUse);
                sleep(Duration::from_millis(50)).await;
            }
        };
        timeout(Duration::from_secs(5), again).await.expect("the first still listens");
    }

    #[test]
    fn a_private_file_never_replaces_one_already_there() {
        let folder = Folder::new("file");
        create_private_dir(&folder.0).unwrap();
        create_private_file(&folder.0.join("key")).unwrap();
        assert_eq!(create_private_file(&folder.0.join("key")).unwrap_err().kind(), ErrorKind::AlreadyExists);
    }
}
