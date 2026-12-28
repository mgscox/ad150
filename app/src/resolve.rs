use crate::{http::normalise, platform::AI_CANONNAME};
use dns_lookup::{AddrInfoHints, SockType, getaddrinfo};
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, SocketAddr},
};
use tokio::{net::TcpStream, task::spawn_blocking};

/// Finds and connects to upstream servers.
#[derive(Default)]
pub struct Resolver {
    /// Test-only fixed answers, by hostname. The requested port is ignored.
    pub overrides: HashMap<String, Found>,
}

/// What a hostname stands for.
#[derive(Clone)]
pub struct Found {
    pub addresses: Vec<SocketAddr>,
    /// The server's own name, when the hostname is only another name for it. Some
    /// trackers hide behind a name on the site that uses them.
    pub alias_of: Option<String>,
}

/// Chrome guards local services by looking at the address it connects to. Behind
/// a proxy it only sees the proxy, so a public name pointing at loopback would
/// slip past. The PAC script never sends real local hosts here, so refuse them.
fn is_this_machine(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_unspecified() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unspecified() || ip.is_unicast_link_local(),
    }
}

/// Why there is no connection to a server.
#[derive(Debug)]
pub enum Unreachable {
    /// The network's own DNS says the host is nowhere (0.0.0.0), its way of blocking it.
    Hidden,
    Failed(io::Error),
}

impl From<io::Error> for Unreachable {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

impl From<Unreachable> for io::Error {
    fn from(reason: Unreachable) -> Self {
        match reason {
            Unreachable::Hidden => Self::other("the network hides this host"),
            Unreachable::Failed(error) => error,
        }
    }
}

fn is_hidden(addresses: &[SocketAddr]) -> bool {
    !addresses.is_empty() && addresses.iter().all(|address| address.ip().to_canonical().is_unspecified())
}

/// Asks the system, so that the user's own DNS settings, VPN and hosts file all count.
fn look_up(host: &str, port: u16) -> io::Result<Found> {
    let hints =
        AddrInfoHints { flags: AI_CANONNAME, socktype: SockType::Stream.into(), ..Default::default() };
    let answers =
        getaddrinfo(Some(host), Some(&port.to_string()), Some(hints))?.collect::<io::Result<Vec<_>>>()?;
    let name = answers.iter().find_map(|answer| answer.canonname.as_deref()).map(normalise);
    Ok(Found {
        addresses: answers.iter().map(|answer| answer.sockaddr).collect(),
        // An address is not another name for anything, though Windows spells it differently.
        alias_of: name.filter(|name| !name.is_empty() && name != host && host.parse::<IpAddr>().is_err()),
    })
}

impl Resolver {
    /// Connects, and says what the hostname was another name for, if anything. Never to this machine.
    pub async fn connect(&self, host: &str, port: u16) -> Result<(TcpStream, Option<String>), Unreachable> {
        self.reach(host, port, false).await
    }

    /// As `connect`, for a program that could as well connect to this machine by itself.
    pub async fn connect_anywhere(&self, host: &str, port: u16) -> Result<TcpStream, Unreachable> {
        Ok(self.reach(host, port, true).await?.0)
    }

    async fn reach(
        &self,
        host: &str,
        port: u16,
        anywhere: bool,
    ) -> Result<(TcpStream, Option<String>), Unreachable> {
        if let Some(found) = self.overrides.get(host) {
            if is_hidden(&found.addresses) {
                return Err(Unreachable::Hidden);
            }
            return Ok((TcpStream::connect(&found.addresses[..]).await?, found.alias_of.clone()));
        }
        let bare = host.trim_start_matches('[').trim_end_matches(']').to_owned();
        let mut found = spawn_blocking(move || look_up(&bare, port)).await.map_err(io::Error::from)??;
        if is_hidden(&found.addresses) {
            return Err(Unreachable::Hidden);
        }
        found.addresses.retain(|address| anywhere || !is_this_machine(address.ip()));
        if found.addresses.is_empty() {
            return Err(io::Error::other("host has no address outside this machine").into());
        }
        Ok((TcpStream::connect(&found.addresses[..]).await?, found.alias_of))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_this_machine_in_every_spelling() {
        for ip in ["127.0.0.1", "127.9.9.9", "0.0.0.0", "169.254.1.1", "::1", "::ffff:127.0.0.1", "fe80::1"] {
            assert!(is_this_machine(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["93.184.216.34", "192.168.1.1", "2606:4700::1"] {
            assert!(!is_this_machine(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn a_host_is_hidden_only_when_it_has_no_real_address() {
        let hidden = |ips: &[&str]| {
            is_hidden(&ips.iter().map(|ip| SocketAddr::new(ip.parse().unwrap(), 443)).collect::<Vec<_>>())
        };
        assert!(hidden(&["0.0.0.0"]));
        assert!(hidden(&["::", "0.0.0.0"]));
        assert!(!hidden(&["0.0.0.0", "93.184.216.34"]));
        assert!(!hidden(&["127.0.0.1"]));
        assert!(!hidden(&[]));
    }

    #[test]
    fn looks_up_names_and_plain_addresses() {
        let found = look_up("localhost", 80).unwrap();
        assert!(found.addresses.iter().all(|address| address.ip().is_loopback() && address.port() == 80));
        // Windows gives this machine's name. Nothing comes of it: no one may connect here.
        assert!(found.alias_of.is_none() || cfg!(windows));
        let found = look_up("192.0.2.1", 443).unwrap();
        assert_eq!(found.addresses, ["192.0.2.1:443".parse().unwrap()]);
        assert_eq!(found.alias_of, None);
        assert!(look_up("no-such-host.invalid", 443).is_err());
    }
}
