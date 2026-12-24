//! What the system can vouch for about other processes.

use crate::platform::{Pid, children, owns_connection};
use std::net::SocketAddrV4;

/// Whether `root` or one of its direct children holds the socket at `from`
/// that is connected to `to`. Chrome's network process is such a child.
pub fn family_owns_connection(root: Pid, from: SocketAddrV4, to: SocketAddrV4) -> bool {
    std::iter::once(root).chain(children(root)).any(|pid| owns_connection(pid, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{is_google_chrome, parent};
    use std::{
        net::{SocketAddr, TcpListener, TcpStream},
        process::{Command, Stdio},
    };

    fn v4(address: SocketAddr) -> SocketAddrV4 {
        match address {
            SocketAddr::V4(address) => address,
            SocketAddr::V6(_) => unreachable!(),
        }
    }

    fn me() -> Pid {
        std::process::id() as Pid
    }

    #[test]
    fn finds_connections_held_by_a_process_or_its_child_only() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = v4(listener.local_addr().unwrap());

        let mine = TcpStream::connect(to).unwrap();
        listener.accept().unwrap();
        let from = v4(mine.local_addr().unwrap());

        let mut child = Command::new("/usr/bin/nc")
            .args(["127.0.0.1", &to.port().to_string()])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let (_held, childs) = listener.accept().unwrap();
        let pid = child.id() as Pid;

        assert_eq!(parent(pid), Some(me()));
        assert!(family_owns_connection(me(), from, to));
        assert!(family_owns_connection(me(), v4(childs), to));
        assert!(family_owns_connection(pid, v4(childs), to));
        // The child is not our parent, so it gets no say over our connection.
        assert!(!family_owns_connection(pid, from, to));

        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn other_programs_are_not_chrome() {
        assert!(!is_google_chrome(me()));
        assert!(!is_google_chrome(1));
    }
}
