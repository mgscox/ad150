//! Windows' proxy setting, which has every program that goes by it ask ad150 where to connect. It is
//! the user's, and others change it too: company policies, VPN programs, other blockers. So ad150 takes
//! it only while nobody else has it, and gives it back.
//!
//! `routing.json` in ad150's folder says what was there before, for as long as ad150 has the setting.

use crate::{
    registry::{Registry, number, text},
    wide,
};
use ad150::pac;
use serde_json::{Value, json};
use std::{
    fs, io,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    ptr::{null, null_mut},
    time::{Duration, SystemTime},
};
use windows_sys::Win32::{
    Foundation::GlobalFree,
    Networking::{
        WinHttp::{WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WinHttpGetIEProxyConfigForCurrentUser},
        WinInet::{
            INTERNET_OPTION_PER_CONNECTION_OPTION, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
            INTERNET_PER_CONN_AUTOCONFIG_URL, INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_FLAGS_UI,
            INTERNET_PER_CONN_OPTION_LISTW, INTERNET_PER_CONN_OPTIONW, INTERNET_PER_CONN_OPTIONW_0,
            INTERNET_PER_CONN_PROXY_SERVER, InternetQueryOptionW, InternetSetOptionW,
            PROXY_TYPE_AUTO_PROXY_URL, PROXY_TYPE_DIRECT, PROXY_TYPE_PROXY,
        },
    },
    System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
};

/// Where the proxy is, unless something else is there already. Below the ports that Windows gives out.
pub const PORT: u16 = 44309;
const FILE: &str = "routing.json";
/// Where Windows keeps the setting. Only tests go there themselves.
const SETTINGS: &str = r"Microsoft\Windows\CurrentVersion\Internet Settings";

/// As Windows has it, for the ordinary connection.
#[derive(Clone, Debug, PartialEq, Default)]
struct Setting {
    /// Which of the rest count. Windows keeps what is switched off.
    flags: u32,
    server: String,
    /// The address of a script.
    script: String,
}

/// Who has the setting.
#[derive(Clone, Debug, PartialEq)]
pub enum Held {
    /// Nobody: programs connect directly, or Windows looks for a proxy on the network.
    Free,
    Ours,
    Other(Other),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Other {
    /// A proxy, or the address of a script.
    Proxy(String),
    /// The connection in use, such as a VPN, has a setting of its own.
    Connection,
    Policy,
}

impl Other {
    pub fn explain(&self) -> String {
        match self {
            Self::Proxy(proxy) => {
                let mut proxy = proxy.clone();
                if proxy.chars().count() > 40 {
                    proxy = proxy.chars().take(39).chain(['…']).collect();
                }
                format!("Another proxy is set in Windows: {proxy}. ad150 leaves it alone, and waits.")
            }
            Self::Connection => {
                "Your VPN or dial-up connection has proxy settings of its own. ad150 waits until it ends."
                    .into()
            }
            Self::Policy => {
                "Your organisation manages this PC’s proxy settings, so ad150 can’t set itself there.".into()
            }
        }
    }
}

#[derive(Clone)]
pub struct Routing {
    pub registry: Registry,
    /// ad150's own folder.
    pub dir: PathBuf,
}

fn is_ours(script: &str) -> bool {
    let path = script.strip_prefix("http://127.0.0.1:").and_then(|rest| rest.find('/').map(|at| &rest[at..]));
    path.is_some_and(|path| path.split('?').next() == Some(pac::PATH))
}

impl Routing {
    pub fn held(&self) -> io::Result<Held> {
        if self.is_managed() {
            return Ok(Held::Other(Other::Policy));
        }
        let setting = self.read()?;
        let has = |flag, value: &str| setting.flags & flag != 0 && !value.is_empty();
        let in_use = self.in_use();
        Ok(match in_use {
            _ if has(PROXY_TYPE_AUTO_PROXY_URL, &setting.script) => match is_ours(&setting.script) {
                true if in_use.is_some_and(|in_use| !is_ours(&in_use)) => Held::Other(Other::Connection),
                true => Held::Ours,
                false => Held::Other(Other::Proxy(setting.script)),
            },
            _ if has(PROXY_TYPE_PROXY, &setting.server) => Held::Other(Other::Proxy(setting.server)),
            Some(in_use) if !in_use.is_empty() => Held::Other(Other::Connection),
            _ => Held::Free,
        })
    }

    /// Has programs go by ad150's script, at this port. Only if nobody else has the setting.
    pub fn claim(&self, port: u16) -> io::Result<()> {
        let setting = self.read()?;
        // It may still be there from before a crash. Then the file knows what was there first.
        let before = match is_ours(&setting.script) {
            true => self.record()["before"].as_str().unwrap_or_default().to_owned(),
            false => setting.script.clone(),
        };
        self.write_record(&json!({"port": port, "before": before, "isOn": true}))?;
        // A different address each time. Browsers avoid a proxy that failed for some minutes, until the
        // setting changes, and Windows remembers what a script said.
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |now| now.as_millis());
        let script = format!("http://127.0.0.1:{port}{}?{now}", pac::PATH);
        // Whether Windows looks for a proxy on the network stays as it was. One it finds goes first.
        let flags = setting.flags | PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_PROXY_URL;
        self.write(&Setting { flags, script, ..setting })
    }

    /// Puts back what was there before, unless something else has been put there since.
    pub fn release(&self) -> io::Result<()> {
        let mut record = self.record();
        let setting = self.read()?;
        if is_ours(&setting.script) {
            let script = record["before"].as_str().unwrap_or_default().to_owned();
            // It was off, or ad150 would not have taken its place.
            let flags = setting.flags & !PROXY_TYPE_AUTO_PROXY_URL | PROXY_TYPE_DIRECT;
            self.write(&Setting { flags, script, ..setting })?;
        }
        if record["isOn"] == true {
            record["isOn"] = false.into();
            record["before"] = Value::Null;
            self.write_record(&record)?;
        }
        Ok(())
    }

    /// The port to try first. The same as the last time, for programs that have not noticed a restart.
    pub fn port(&self) -> u16 {
        self.record()["port"].as_u64().and_then(|port| port.try_into().ok()).unwrap_or(PORT)
    }

    pub fn forget(&self) -> io::Result<()> {
        match fs::remove_file(self.dir.join(FILE)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Whether the proxy still answers. A frozen one still accepts connections, as Windows does that
    /// for it. True while ad150 has not got the setting, as then nobody waits for it.
    pub fn is_alive(&self, within: Duration) -> bool {
        let record = self.record();
        if record["isOn"] != true {
            return true;
        }
        let ask = || -> io::Result<bool> {
            use io::{Read, Write};
            let to = SocketAddr::from(([127, 0, 0, 1], self.port()));
            let mut stream = TcpStream::connect_timeout(&to, within)?;
            stream.set_read_timeout(Some(within))?;
            write!(stream, "GET {} HTTP/1.1\r\nHost: {to}\r\nConnection: close\r\n\r\n", pac::PATH)?;
            Ok(stream.read(&mut [0; 16])? > 0)
        };
        ask().unwrap_or(false)
    }

    fn record(&self) -> Value {
        let text = fs::read_to_string(self.dir.join(FILE)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write_record(&self, record: &Value) -> io::Result<()> {
        // Swapped in whole, so that a crash cannot leave half of it.
        let partial = self.dir.join(format!("{FILE}.partial"));
        fs::write(&partial, record.to_string())?;
        fs::rename(partial, self.dir.join(FILE))
    }

    /// Whether an administrator has decided about the setting.
    fn is_managed(&self) -> bool {
        self.policies().into_iter().any(|(hive, software)| {
            let settings = format!(r"{software}\Policies\{SETTINGS}");
            let locks = format!(r"{software}\Policies\Microsoft\Internet Explorer\Control Panel");
            ["AutoConfigURL", "ProxyServer"].iter().any(|name| text(hive, &settings, name).is_some())
                || number(hive, &settings, "ProxySettingsPerUser") == Some(0)
                || ["Proxy", "Autoconfig"].iter().any(|name| number(hive, &locks, name) == Some(1))
        })
    }

    /// Whether an administrator has given this browser a proxy setting of its own, so that it does not
    /// go by Windows'. `policies` is the browser's key among them.
    pub fn is_browser_managed(&self, policies: &str) -> bool {
        self.policies().into_iter().any(|(hive, software)| {
            let key = format!(r"{software}\Policies\{policies}");
            let has = |name: &str| text(hive, &key, name).is_some_and(|value| !value.is_empty());
            text(hive, &key, "ProxyMode").is_some_and(|mode| mode != "system")
                || ["ProxySettings", "ProxyServer", "ProxyPacUrl"].into_iter().any(has)
                || number(hive, &key, "ProxyServerMode").is_some_and(|mode| mode != 3)
                // Firefox has its own names for this.
                || text(hive, &format!(r"{key}\Proxy"), "Mode").is_some_and(|mode| mode != "system")
        })
    }

    fn policies(&self) -> Vec<(windows_sys::Win32::System::Registry::HKEY, &str)> {
        let mut places = vec![(HKEY_CURRENT_USER, &*self.registry.0)];
        if self.is_real() {
            places.push((HKEY_LOCAL_MACHINE, "Software"));
        }
        places
    }

    /// Tests have a key of their own, which means nothing to Windows.
    fn is_real(&self) -> bool {
        self.registry.0 == "Software"
    }

    /// The script or proxy that programs are told about now, for the connection in use. None if
    /// Windows does not say.
    fn in_use(&self) -> Option<String> {
        if !self.is_real() {
            return None;
        }
        let mut found = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        // SAFETY: there is room for the answer, and its texts are ours to free.
        unsafe {
            if WinHttpGetIEProxyConfigForCurrentUser(&mut found) == 0 {
                return None;
            }
            take(found.lpszProxyBypass);
            let (script, proxy) = (take(found.lpszAutoConfigUrl), take(found.lpszProxy));
            Some(if script.is_empty() { proxy } else { script })
        }
    }

    fn read(&self) -> io::Result<Setting> {
        if self.is_real() {
            return read(null());
        }
        let get = |name| self.registry.get(SETTINGS, name).unwrap_or_default();
        Ok(Setting {
            flags: get("Flags").parse().unwrap_or(PROXY_TYPE_DIRECT),
            server: get("ProxyServer"),
            script: get("AutoConfigURL"),
        })
    }

    /// Leaves the server alone.
    fn write(&self, setting: &Setting) -> io::Result<()> {
        if self.is_real() {
            write(null(), setting)?;
            for option in [INTERNET_OPTION_SETTINGS_CHANGED, INTERNET_OPTION_REFRESH] {
                // SAFETY: these take nothing. They have running programs look at the setting again.
                unsafe { InternetSetOptionW(null(), option, null(), 0) };
            }
            return Ok(());
        }
        self.registry.set(SETTINGS, "Flags", &setting.flags.to_string())?;
        self.registry.set(SETTINGS, "AutoConfigURL", &setting.script)
    }
}

/// # Safety
/// `text` must be null, or text from Windows that ends in a zero and is ours to free.
unsafe fn take(text: *mut u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: as above.
    unsafe {
        let length = (0..).take_while(|&at| *text.add(at) != 0).count();
        let copy = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        GlobalFree(text.cast());
        copy
    }
}

type Session = *const core::ffi::c_void;

fn list(options: &mut [INTERNET_PER_CONN_OPTIONW]) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        // The ordinary connection, and not a VPN or a modem.
        pszConnection: null_mut(),
        dwOptionCount: options.len() as u32,
        dwOptionError: 0,
        pOptions: options.as_mut_ptr(),
    }
}

/// The user's setting, or that of one session of WinINet.
fn read(session: Session) -> io::Result<Setting> {
    let ask = |flags| {
        let option = |option| INTERNET_PER_CONN_OPTIONW { dwOption: option, ..Default::default() };
        let mut options =
            [flags, INTERNET_PER_CONN_PROXY_SERVER, INTERNET_PER_CONN_AUTOCONFIG_URL].map(option);
        let mut list = list(&mut options);
        let mut size = list.dwSize;
        // SAFETY: `list` says how many options there are, and the texts that come back are ours to free.
        unsafe {
            let done = InternetQueryOptionW(
                session,
                INTERNET_OPTION_PER_CONNECTION_OPTION,
                (&raw mut list).cast(),
                &mut size,
            );
            if done == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Setting {
                flags: options[0].Value.dwValue,
                server: take(options[1].Value.pszValue),
                script: take(options[2].Value.pszValue),
            })
        }
    };
    // What the user has chosen, and not what Windows has made of it. Older versions do not know it.
    ask(INTERNET_PER_CONN_FLAGS_UI).or_else(|_| ask(INTERNET_PER_CONN_FLAGS))
}

fn write(session: Session, setting: &Setting) -> io::Result<()> {
    let mut script = wide(&setting.script);
    let mut options = [
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_FLAGS,
            Value: INTERNET_PER_CONN_OPTIONW_0 { dwValue: setting.flags },
        },
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_AUTOCONFIG_URL,
            Value: INTERNET_PER_CONN_OPTIONW_0 { pszValue: script.as_mut_ptr() },
        },
    ];
    let list = list(&mut options);
    // SAFETY: `list` says how many options there are, and the text outlives the call.
    let done = unsafe {
        InternetSetOptionW(
            session,
            INTERNET_OPTION_PER_CONNECTION_OPTION,
            (&raw const list).cast(),
            list.dwSize,
        )
    };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::registry::tests::Hive;
    use std::{io::Read, net::TcpListener, thread};
    use windows_sys::Win32::Networking::WinInet::{
        INTERNET_OPEN_TYPE_DIRECT, InternetCloseHandle, InternetOpenW, PROXY_TYPE_AUTO_DETECT,
    };

    struct Test(Routing, #[allow(dead_code)] Hive);

    impl Test {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ad150-routing-{name}-{}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            let hive = Hive::new(name);
            Self(Routing { registry: hive.0.clone(), dir }, hive)
        }

        fn set(&self, flags: u32, server: &str, script: &str) {
            self.0.registry.set(SETTINGS, "ProxyServer", server).unwrap();
            self.0.write(&Setting { flags, server: String::new(), script: script.into() }).unwrap();
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0.dir);
        }
    }

    /// Has some other program take the setting.
    pub fn take_over(routing: &Routing, script: &str) {
        let flags = PROXY_TYPE_DIRECT | if script.is_empty() { 0 } else { PROXY_TYPE_AUTO_PROXY_URL };
        routing.write(&Setting { flags, server: String::new(), script: script.into() }).unwrap();
    }

    #[test]
    fn takes_the_setting_and_puts_it_back() {
        let test = Test::new("round");
        let routing = &test.0;
        // Switched off but remembered, as Windows does it. And looking for a proxy on the network.
        let flags = PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_DETECT;
        test.set(flags, "old:1", "http://old.test/x.pac");
        let before = routing.read().unwrap();
        assert_eq!((routing.held().unwrap(), routing.port()), (Held::Free, PORT));

        routing.claim(5000).unwrap();
        assert_eq!((routing.held().unwrap(), routing.port()), (Held::Ours, 5000));
        let ours = routing.read().unwrap();
        assert_eq!(ours.flags, flags | PROXY_TYPE_AUTO_PROXY_URL);
        assert!(ours.script.starts_with("http://127.0.0.1:5000/ad150.pac?"), "{}", ours.script);
        // As after a crash.
        thread::sleep(Duration::from_millis(2));
        routing.claim(5001).unwrap();
        assert_ne!(routing.read().unwrap().script, ours.script);

        routing.release().unwrap();
        assert_eq!(routing.read().unwrap(), before);
        assert_eq!((routing.held().unwrap(), routing.port()), (Held::Free, 5001));
        routing.release().unwrap();
        assert_eq!(routing.read().unwrap(), before);
        routing.forget().unwrap();
        assert!(!routing.dir.join(FILE).exists());
    }

    #[test]
    fn leaves_what_others_put_there_alone() {
        let test = Test::new("others");
        let routing = &test.0;
        test.set(PROXY_TYPE_DIRECT | PROXY_TYPE_PROXY, "corp:8080", "");
        assert_eq!(routing.held().unwrap(), Held::Other(Other::Proxy("corp:8080".into())));
        test.set(PROXY_TYPE_DIRECT, "corp:8080", "");
        routing.claim(5000).unwrap();
        take_over(routing, "http://vpn.test/x.pac");
        assert_eq!(routing.held().unwrap(), Held::Other(Other::Proxy("http://vpn.test/x.pac".into())));
        routing.release().unwrap();
        assert_eq!(routing.read().unwrap().script, "http://vpn.test/x.pac");

        for script in ["http://127.0.0.1:1/other.pac", "http://127.0.0.1", "http://a.test/ad150.pac", ""] {
            assert!(!is_ours(script), "{script}");
        }
    }

    #[test]
    fn knows_what_an_administrator_has_decided() {
        let test = Test::new("policy");
        let routing = &test.0;
        let chrome = r"Google\Chrome";
        assert!(!routing.is_browser_managed(chrome));
        routing.registry.set(r"Policies\Google\Chrome", "ProxyMode", "system").unwrap();
        assert!(!routing.is_browser_managed(chrome));
        routing.registry.set(r"Policies\Google\Chrome", "ProxyMode", "direct").unwrap();
        assert!(routing.is_browser_managed(chrome) && !routing.is_browser_managed(r"Microsoft\Edge"));
        assert_eq!(routing.held().unwrap(), Held::Free);
        routing.registry.set(&format!(r"Policies\{SETTINGS}"), "AutoConfigURL", "http://corp.test/").unwrap();
        assert_eq!(routing.held().unwrap(), Held::Other(Other::Policy));
    }

    /// What `claim` asks of Windows, for a session that ends with the test. The user's setting stays.
    #[test]
    fn windows_takes_and_gives_a_setting_in_this_shape() {
        // SAFETY: the name ends in a zero, and the session is closed once.
        unsafe {
            let session =
                InternetOpenW(wide("ad150 test").as_ptr(), INTERNET_OPEN_TYPE_DIRECT, null(), null(), 0);
            assert!(!session.is_null());
            let flags = PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_PROXY_URL;
            let script = "http://127.0.0.1:5000/ad150.pac?1";
            let ours = Setting { flags, server: String::new(), script: script.into() };
            let written = write(session, &ours);
            let found = read(session);
            InternetCloseHandle(session);
            written.unwrap();
            assert_eq!(found.unwrap(), ours);
        }
        // Reading the user's own does no harm.
        assert!(read(null()).unwrap().flags & PROXY_TYPE_DIRECT != 0);
    }

    #[test]
    fn notices_a_proxy_that_does_not_answer() {
        let test = Test::new("alive");
        let within = Duration::from_millis(300);
        assert!(test.0.is_alive(within));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        test.0.claim(listener.local_addr().unwrap().port()).unwrap();
        // Windows accepts the connection, but nobody answers.
        assert!(!test.0.is_alive(within));
        let answering = thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 512]);
                let _ = io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\n\r\n");
            }
        });
        assert!(test.0.is_alive(Duration::from_secs(5)));
        answering.join().unwrap();
        test.0.release().unwrap();
        assert!(test.0.is_alive(within));
    }
}
