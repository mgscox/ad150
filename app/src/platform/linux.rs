//! The adapter for Linux.

pub use super::unix::*;

use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use serde_json::Value;
use std::{
    fs,
    net::SocketAddrV4,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
    time::{Duration, SystemTime},
};
use upki::{
    Config, ConfigPath,
    revocation::{Manifest, RevocationCheckInput, RevocationStatus, Store},
};
use webpki::{EndEntityCert, KeyUsage, anchor_from_trusted_cert};

/// Where a program keeps its files for this user.
pub fn data_dir() -> PathBuf {
    // The standard says to ignore a folder that is not a full path.
    let chosen = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|dir| dir.is_absolute());
    chosen.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
}

pub fn parent(pid: Pid) -> Option<Pid> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status.lines().find_map(|line| line.strip_prefix("PPid:"))?.trim().parse().ok()
}

fn children(pid: Pid) -> Vec<Pid> {
    let processes = fs::read_dir("/proc").into_iter().flatten().flatten();
    processes
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .filter(|process| parent(*process) == Some(pid))
        .collect()
}

/// How to tell a browser from a program that only says it is one. Programs are not signed on
/// Linux, so this goes by where they are.
#[derive(Debug, PartialEq)]
pub struct Browser {
    /// What people call it.
    pub name: String,
    /// The programs themselves, one for each release channel or distribution. Not the scripts
    /// or links that start them.
    pub paths: Vec<PathBuf>,
}

impl Browser {
    /// Reads an entry of `browsers.json`.
    pub fn read(entry: &Value) -> Result<Self, String> {
        let path = |value: &Value| {
            let path = PathBuf::from(value.as_str()?);
            let plain = |part| matches!(part, Component::RootDir | Component::Normal(_));
            (path.is_absolute() && path.components().all(plain)).then_some(path)
        };
        let paths = entry["paths"].as_array().filter(|paths| !paths.is_empty());
        let paths = paths.and_then(|paths| paths.iter().map(path).collect());
        let paths = paths.ok_or_else(|| format!("\"paths\" is missing or wrong in {entry}"))?;
        let paths: Vec<PathBuf> = paths;
        let name = entry["name"].as_str().map(str::to_owned);
        Ok(Self { name: name.unwrap_or_else(|| paths[0].display().to_string()), paths })
    }
}

/// Whether only the administrator can change what is at `path`: the file, or any folder on
/// the way to it. Access lists count too, as they show up in the group's permissions.
fn is_the_administrators(path: &Path) -> bool {
    path.ancestors().all(|part| {
        fs::symlink_metadata(part)
            .is_ok_and(|part| part.uid() == 0 && part.mode() & 0o022 == 0 && !part.is_symlink())
    })
}

/// Whether the process runs a browser that the administrator installed. This says less than a
/// signature does: whoever starts a program on Linux can make it load code of their own.
pub fn is_browser(pid: Pid, browser: &Browser) -> bool {
    let running = format!("/proc/{pid}/exe");
    let Ok(path) = fs::read_link(&running) else {
        return false;
    };
    // Anyone can have a private view of the disk, in which another program is at that path.
    // So it has to be the same file as the one we see there.
    let file = |path: &Path| fs::metadata(path).ok().map(|file| (file.dev(), file.ino()));
    let same = file(Path::new(&running)).is_some_and(|running| file(&path) == Some(running));
    browser.paths.contains(&path) && same && is_the_administrators(&path)
}

/// An address as the system writes it: each four bytes as the number they make in memory.
fn written(ip: &[u8], port: u16) -> String {
    let groups = ip.as_chunks().0.iter().map(|group| u32::from_ne_bytes(*group));
    let ip: String = groups.map(|group| format!("{group:08X}")).collect();
    format!("{ip}:{port:04X}")
}

/// The number the system gave the socket at `from` that is connected to `to`.
fn socket_number(from: SocketAddrV4, to: SocketAddrV4) -> Option<String> {
    let look = |table: &str, ends: [String; 2]| {
        let table = fs::read_to_string(table).ok()?;
        table.lines().find_map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            (*fields.get(1..3)? == ends).then(|| fields.get(9).map(|number| number.to_string()))?
        })
    };
    look("/proc/net/tcp", [from, to].map(|end| written(&end.ip().octets(), end.port())))
        // A socket for both kinds of address writes the older kind as the newer.
        .or_else(|| {
            let ends = [from, to].map(|end| written(&end.ip().to_ipv6_mapped().octets(), end.port()));
            look("/proc/net/tcp6", ends)
        })
        // One that no process holds any more.
        .filter(|number| number != "0")
}

/// Whether `root` or one of its direct children holds the socket at `from`
/// that is connected to `to`. Chrome's network process is such a child.
pub fn family_owns_connection(root: Pid, from: SocketAddrV4, to: SocketAddrV4) -> bool {
    std::iter::once(root).chain(children(root)).any(|pid| owns_connection(pid, from, to))
}

/// Whether the process holds the socket at `from` that is connected to `to`.
fn owns_connection(pid: Pid, from: SocketAddrV4, to: SocketAddrV4) -> bool {
    let Some(number) = socket_number(from, to) else {
        return false;
    };
    let socket = PathBuf::from(format!("socket:[{number}]"));
    let descriptors = fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten();
    descriptors.map(|open| open.path()).any(|open| fs::read_link(open).is_ok_and(|open| open == socket))
}

/// As the library that checks sites reads them: once.
static SYSTEM_ROOTS: LazyLock<Vec<CertificateDer>> =
    LazyLock::new(|| rustls_native_certs::load_native_certs().certs);

/// The path from site to root that the library settled on, or nothing if it trusts none.
/// `sent` is the site's certificate, then any it sent along.
pub fn verified_chain(
    sent: &[impl AsRef<[u8]>],
    extra_roots: &[impl AsRef<[u8]>],
    host: &str,
) -> Vec<Vec<u8>> {
    let evaluate = || {
        let sent: Vec<_> = sent.iter().map(|sent| CertificateDer::from(sent.as_ref())).collect();
        let (site, others) = sent.split_first()?;
        let site = EndEntityCert::try_from(site).ok()?;
        site.verify_is_valid_for_subject_name(&ServerName::try_from(host).ok()?).ok()?;

        let extra_roots = extra_roots.iter().map(|root| CertificateDer::from(root.as_ref()));
        let roots: Vec<_> = extra_roots.chain(SYSTEM_ROOTS.iter().cloned()).collect();
        let (roots, anchors): (Vec<_>, Vec<_>) =
            roots.iter().filter_map(|root| Some((root, anchor_from_trusted_cert(root).ok()?))).unzip();
        let usage = KeyUsage::server_auth();
        let path = site
            .verify_for_usage(
                webpki::ALL_VERIFICATION_ALGS,
                &anchors,
                others,
                UnixTime::now(),
                usage,
                None,
                None,
            )
            .ok()?;
        let root = roots[anchors.iter().position(|anchor| anchor == path.anchor())?];
        let between = path.intermediate_certificates().map(|certificate| certificate.der().to_vec());
        Some([vec![site.der().to_vec()], between.collect(), vec![root.to_vec()]].concat())
    };
    evaluate().unwrap_or_default()
}

/// How old the list of revoked certificates may be. It is made anew twice a day.
const REVOCATIONS_LAST: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// The list is Mozilla's, as Firefox uses it. A copy that the system keeps up to date serves
/// as well as our own.
fn revocations() -> Option<Config> {
    Config::from_file_or_user_default(&ConfigPath::new(None).ok()?).ok()
}

fn is_recent(revocations: &Config) -> bool {
    let read = || -> Option<Manifest> {
        let manifest = fs::read(revocations.cache_dir.join("revocation/manifest.json")).ok()?;
        serde_json::from_slice(&manifest).ok()
    };
    let made = read()
        .and_then(|manifest| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(manifest.generated_at)));
    // One from the future is as recent as can be.
    made.is_some_and(|made| made.elapsed().map_or(true, |age| age < REVOCATIONS_LAST))
}

/// Whether the site's certificate has been revoked, or there is no telling. The library does
/// not look. `sent`, `extra_roots` and `host` are as for `verified_chain`.
pub fn may_be_revoked(sent: &[impl AsRef<[u8]>], extra_roots: &[impl AsRef<[u8]>], host: &str) -> bool {
    let chain: Vec<_> =
        verified_chain(sent, extra_roots, host).into_iter().map(CertificateDer::from).collect();
    // Nobody keeps a list for the tests' own roots.
    if chain.last().is_some_and(|root| extra_roots.iter().any(|extra| extra.as_ref() == root.as_ref())) {
        return false;
    }
    let status = || {
        let question = RevocationCheckInput::from_certificates(&chain).ok()?;
        let revocations = revocations().filter(is_recent)?;
        // The list goes by the public logs of certificates. One that is in none, such as a
        // company's own, is for the browser to judge.
        if question.sct_timestamps.is_empty() {
            return None;
        }
        Store::from_config(&revocations).check(&question).ok()
    };
    // The list lags behind certificates made in the last day or so. Those pass, as in Firefox.
    !matches!(status(), Some(RevocationStatus::NotRevoked | RevocationStatus::NotCoveredByRevocationData))
}

/// Fetches what is new in the list of revoked certificates.
pub async fn update_revocations() -> Option<Result<(), String>> {
    let update = async {
        let revocations = revocations().ok_or("there is nowhere to keep it")?;
        upki::fetch(false, &revocations).await.map_err(|error| error.to_string())
    };
    Some(update.await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::{SocketAddr, TcpListener, TcpStream},
        process::{Child, Command},
    };

    struct Running(Child);

    impl Running {
        fn new(program: &Path) -> Self {
            Self(Command::new(program).arg("60").spawn().unwrap())
        }

        fn is(&self, path: &Path) -> bool {
            is_browser(self.0.id() as Pid, &Browser { name: String::new(), paths: vec![path.to_owned()] })
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn a_browser_is_at_its_path_and_only_the_administrator_can_replace_it() {
        let sleep = fs::canonicalize("/usr/bin/sleep").unwrap();
        let installed = Running::new(&sleep);
        assert!(installed.is(&sleep));
        assert!(!installed.is(Path::new("/opt/google/chrome/chrome")));

        // Anyone can write to the folder for temporary files, even if this copy is root's.
        let folder = std::env::temp_dir().join(format!("ad150-copy-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let copy = fs::canonicalize(&folder).unwrap().join("chrome");
        fs::copy(&sleep, &copy).unwrap();
        let copied = Running::new(&copy);
        assert!(!copied.is(&copy));
        assert!(!copied.is(&sleep));
        fs::remove_dir_all(folder).unwrap();
        assert!(!copied.is(&copy));
    }

    #[test]
    fn a_folder_that_others_can_write_to_spoils_the_path() {
        assert!(is_the_administrators(Path::new("/usr/bin")));
        assert!(!is_the_administrators(&std::env::temp_dir()));
        assert!(!is_the_administrators(Path::new("/no/such/file")));
        // A link says nothing about where it leads.
        assert!(!is_the_administrators(Path::new("/proc/self")));
    }

    #[test]
    fn finds_a_connection_from_a_socket_for_both_kinds_of_address() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(to) = listener.local_addr().unwrap() else { unreachable!() };
        let _held = TcpStream::connect((to.ip().to_ipv6_mapped(), to.port())).unwrap();
        let (_other_end, from) = listener.accept().unwrap();
        let SocketAddr::V4(from) = from else { unreachable!() };
        let me = std::process::id() as Pid;
        assert!(owns_connection(me, from, to));
        // The other end is ours as well.
        assert!(owns_connection(me, to, from));
        assert!(!owns_connection(me, from, SocketAddrV4::new(*to.ip(), 1)));
        assert!(!owns_connection(1, from, to));
    }

    #[test]
    fn a_certificate_nobody_vouches_for_may_be_revoked() {
        let none: [&[u8]; 0] = [];
        assert!(may_be_revoked(&none, &none, "site.test"));
        assert!(may_be_revoked(&[b"nonsense"], &none, "site.test"));
    }

    #[test]
    fn a_list_of_revoked_certificates_goes_out_of_date() {
        let folder = std::env::temp_dir().join(format!("ad150-revoked-{}", std::process::id()));
        fs::create_dir_all(folder.join("revocation")).unwrap();
        let mut config = Config::try_default().unwrap();
        config.cache_dir = folder.clone();
        assert!(!is_recent(&config));
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
        for (age, recent) in [(Duration::ZERO, true), (REVOCATIONS_LAST * 2, false)] {
            let made = (now - age).as_secs();
            let manifest = format!(r#"{{"generated_at": {made}, "comment": "", "files": []}}"#);
            fs::write(folder.join("revocation/manifest.json"), manifest).unwrap();
            assert_eq!(is_recent(&config), recent);
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
