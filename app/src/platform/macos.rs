//! The adapter for macOS.

pub use super::unix::*;

use libproc::{
    bsd_info::BSDInfo,
    file_info::{ListFDs, ProcFDType, pidfdinfo},
    net_info::{SocketFDInfo, SocketInfoKind},
    proc_pid::{listpidinfo, pidinfo},
    processes::{ProcFilter, pids_by_type},
};
use security_framework::{
    base::Error,
    certificate::SecCertificate,
    os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement},
    policy::SecPolicy,
    secure_transport::SslProtocolSide,
    trust::SecTrust,
};
use serde_json::Value;
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    path::PathBuf,
};

/// Where a program keeps its files for this user.
pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support")
}

pub fn parent(pid: Pid) -> Option<Pid> {
    pidinfo::<BSDInfo>(pid, 0).ok().map(|info| info.pbi_ppid as Pid)
}

pub fn children(pid: Pid) -> Vec<Pid> {
    let children = pids_by_type(ProcFilter::ByParentProcess { ppid: pid as u32 }).unwrap_or_default();
    children.into_iter().map(|pid| pid as Pid).collect()
}

/// Checks the running code's signature, so a renamed or copied path proves nothing.
pub fn is_signed_as(pid: Pid, requirement: &str) -> bool {
    let mut attributes = GuestAttributes::new();
    attributes.set_pid(pid);
    requirement.parse::<SecRequirement>().is_ok_and(|requirement| {
        SecCode::copy_guest_with_attribues(None, &attributes, Flags::NONE)
            .and_then(|code| code.check_validity(Flags::NONE, &requirement))
            .is_ok()
    })
}

/// How to tell a browser from a program that only says it is one.
#[derive(Debug, PartialEq)]
pub struct Browser {
    /// The developer's team, which signs it.
    pub team: String,
    /// Its bundle identifiers, one for each release channel.
    pub identifiers: Vec<String>,
}

impl Browser {
    /// Reads an entry of `browsers.json`.
    pub fn read(entry: &Value) -> Result<Self, String> {
        // These go into a signature check, so nothing that could change its meaning gets through.
        let plain = |value: &Value| {
            let text = value.as_str().filter(|text| !text.is_empty())?;
            text.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)).then(|| text.to_owned())
        };
        let read = || {
            let identifiers =
                entry["identifiers"].as_array().filter(|identifiers| !identifiers.is_empty())?;
            Some(Self {
                team: plain(&entry["team"])?,
                identifiers: identifiers.iter().map(plain).collect::<Option<_>>()?,
            })
        };
        read().ok_or_else(|| format!("\"team\" or \"identifiers\" is missing or wrong in {entry}"))
    }
}

pub fn is_browser(pid: Pid, browser: &Browser) -> bool {
    let identifiers: Vec<_> = browser.identifiers.iter().map(|id| format!("identifier \"{id}\"")).collect();
    let (identifiers, team) = (identifiers.join(" or "), &browser.team);
    // The core of what such browsers ask of their own updates.
    let requirement =
        format!("({identifiers}) and anchor apple generic and certificate leaf[subject.OU] = \"{team}\"");
    is_signed_as(pid, &requirement)
}

/// Whether the process holds the socket at `from` that is connected to `to`.
pub fn owns_connection(pid: Pid, from: SocketAddrV4, to: SocketAddrV4) -> bool {
    let Ok(info) = pidinfo::<BSDInfo>(pid, 0) else {
        return false;
    };
    // Room for descriptors opened between the two calls.
    let descriptors = listpidinfo::<ListFDs>(pid, info.pbi_nfiles as usize + 64).unwrap_or_default();
    descriptors
        .iter()
        .filter(|descriptor| matches!(ProcFDType::from(descriptor.proc_fdtype), ProcFDType::Socket))
        .filter_map(|descriptor| pidfdinfo::<SocketFDInfo>(pid, descriptor.proc_fd).ok())
        .filter(|socket| matches!(SocketInfoKind::from(socket.psi.soi_kind), SocketInfoKind::Tcp))
        .any(|socket| {
            // SAFETY: the kind says which member of each union the kernel filled in,
            // and an IPv4 address is plain bytes whichever family it is.
            let (local, remote) = unsafe {
                let tcp = socket.psi.soi_proto.pri_tcp.tcpsi_ini;
                (
                    (tcp.insi_laddr.ina_46.i46a_addr4.s_addr, tcp.insi_lport),
                    (tcp.insi_faddr.ina_46.i46a_addr4.s_addr, tcp.insi_fport),
                )
            };
            let address = |(ip, port): (u32, i32)| {
                SocketAddrV4::new(Ipv4Addr::from(u32::from_be(ip)), u16::from_be(port as u16))
            };
            address(local) == from && address(remote) == to
        })
}

/// The path from site to root that the system settled on, or nothing if it trusts none.
/// `sent` is the site's certificate, then any it sent along.
pub fn verified_chain(
    sent: &[impl AsRef<[u8]>],
    extra_roots: &[impl AsRef<[u8]>],
    host: &str,
) -> Vec<Vec<u8>> {
    let evaluate = || -> Result<Vec<Vec<u8>>, Error> {
        let load = |certificate: &[u8]| SecCertificate::from_der(certificate);
        let sent = sent.iter().map(|sent| load(sent.as_ref())).collect::<Result<Vec<_>, _>>()?;
        let policy = SecPolicy::create_ssl(SslProtocolSide::SERVER, Some(host));
        let mut trust = SecTrust::create_with_certificates(&sent, &[policy])?;
        if !extra_roots.is_empty() {
            trust.set_anchor_certificates(
                &extra_roots.iter().map(|root| load(root.as_ref())).collect::<Result<Vec<_>, _>>()?,
            )?;
            trust.set_trust_anchor_certificates_only(false)?;
        }
        if trust.evaluate_with_error().is_err() {
            return Ok(Vec::new());
        }
        Ok(trust.chain().iter().map(|certificate| certificate.to_der()).collect())
    };
    evaluate().unwrap_or_default()
}

/// The library that checks sites leaves it to macOS, which looks for this as well.
pub fn may_be_revoked(_sent: &[impl AsRef<[u8]>], _extra_roots: &[impl AsRef<[u8]>], _host: &str) -> bool {
    false
}

/// macOS does this itself.
pub async fn update_revocations() -> Option<Result<(), String>> {
    None
}
