//! What the system can vouch for about other processes.

pub use crate::platform::family_owns_connection;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{Pid, parent};
    use std::{
        net::{SocketAddr, SocketAddrV4, TcpListener, TcpStream},
        process::{Child, Command, Stdio},
        time::Instant,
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

    const CONNECT_TO: &str = "AD150_TEST_CONNECT_TO";

    /// The child in the test below. Does nothing in an ordinary run.
    #[test]
    fn holds_a_connection_if_told_to() {
        if let Ok(to) = std::env::var(CONNECT_TO) {
            let _held = TcpStream::connect(to).unwrap();
            // Until the parent ends it, or has gone.
            let _ = std::io::stdin().read_line(&mut String::new());
        }
    }

    /// This same program, running only the test above.
    fn hold_a_connection(to: SocketAddrV4) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "process::tests::holds_a_connection_if_told_to"])
            .env(CONNECT_TO, to.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn finds_connections_held_by_a_process_or_its_child_only() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = v4(listener.local_addr().unwrap());

        let mine = TcpStream::connect(to).unwrap();
        listener.accept().unwrap();
        let from = v4(mine.local_addr().unwrap());

        let mut child = hold_a_connection(to);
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

    /// `cargo test --release --lib -- --ignored --nocapture how_long`
    #[test]
    #[ignore = "it measures, and checks nothing"]
    fn how_long_it_takes_to_admit_a_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = v4(listener.local_addr().unwrap());
        let mut child = hold_a_connection(to);
        let (_held, from) = listener.accept().unwrap();
        let mut times: Vec<_> = (0..500)
            .map(|_| {
                let start = Instant::now();
                assert!(family_owns_connection(me(), v4(from), to));
                start.elapsed()
            })
            .collect();
        times.sort();
        println!("median {:?}, 95% within {:?}, longest {:?}", times[250], times[475], times[499]);
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
