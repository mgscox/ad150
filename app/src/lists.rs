//! The filter lists: where they come from, the copies on disk, and keeping those fresh.

use crate::{
    events::Events,
    filter::{Filters, List, ListKind},
    http::address,
    resolve::Resolver,
    upstream::Upstream,
};
use http_body_util::{BodyExt, Empty, Limited};
use hyper::{Request, StatusCode, Uri, body::Bytes, client, header};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{
    sync::Notify,
    task::spawn_blocking,
    time::{sleep, timeout},
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often to look for lists that are due. Short, because the wait stands still
/// while the computer sleeps, and because it is also the wait after a failure.
const LOOK_EVERY: Duration = HOUR;
const FETCH_WITHIN: Duration = Duration::from_secs(120);
/// Several times the size of the largest list.
const SIZE_LIMIT: usize = 20 * 1024 * 1024;

pub struct Source {
    pub name: &'static str,
    pub kind: ListKind,
    /// Tried in order.
    pub addresses: Vec<String>,
    /// For a list that does not say how long it is good for.
    pub good_for: Duration,
}

/// uBlock Origin's default lists, from the places uBlock gets them.
pub fn defaults() -> Vec<Source> {
    const UBLOCK: [&str; 2] = ["https://ublockorigin.github.io/uAssetsCDN", "https://ublockorigin.pages.dev"];
    const EASYLIST: [&str; 2] = ["https://ublockorigin.github.io/uAssets", "https://ublockorigin.pages.dev"];
    const URLHAUS: [&str; 2] =
        ["https://malware-filter.gitlab.io/urlhaus-filter", "https://curbengh.github.io/malware-filter"];
    const PETER_LOWE: [&str; 1] = ["https://pgl.yoyo.org/adservers"];
    let source = |name, kind, hosts: &[&str], path: &str, days| Source {
        name,
        kind,
        addresses: hosts.iter().map(|host| format!("{host}/{path}")).collect(),
        good_for: DAY * days,
    };
    use ListKind::*;
    vec![
        source("easylist", Ordinary, &EASYLIST, "thirdparties/easylist.txt", 4),
        source("easyprivacy", Ordinary, &EASYLIST, "thirdparties/easyprivacy.txt", 4),
        source("urlhaus", Ordinary, &URLHAUS, "urlhaus-filter-agh-online.txt", 1),
        source("ublock-filters", Trusted, &UBLOCK, "filters/filters.min.txt", 5),
        source("ublock-privacy", Trusted, &UBLOCK, "filters/privacy.min.txt", 5),
        source("ublock-unbreak", Trusted, &UBLOCK, "filters/unbreak.min.txt", 5),
        source("ublock-quick-fixes", Trusted, &UBLOCK, "filters/quick-fixes.min.txt", 1),
        source("ublock-badware", Trusted, &UBLOCK, "filters/badware.min.txt", 5),
        source(
            "peter-lowe",
            Hosts,
            &PETER_LOWE,
            "serverlist.php?hostformat=hosts&showintro=1&mimetype=plaintext",
            13,
        ),
    ]
}

/// What a list says about itself: `! Expires: 4 days (update frequency)`.
fn expiry(text: &str) -> Option<Duration> {
    let value = text.lines().take(30).find_map(|line| line.strip_prefix("! Expires:"))?.trim();
    let digits = value.find(|c: char| !c.is_ascii_digit()).unwrap_or(value.len());
    let (number, unit) = value.split_at(digits);
    let unit = if unit.trim_start().starts_with('h') { HOUR } else { DAY };
    // Whatever it says, neither hammer the server nor keep a list for ever.
    Some(unit.saturating_mul(number.parse().ok()?).clamp(HOUR, DAY * 30))
}

/// A sign-in page or an error page is not a list, and would leave nothing blocked.
fn is_list(text: &str) -> bool {
    let start = text.trim_start_matches('\u{feff}').trim_start();
    !start.is_empty() && !start.starts_with('<')
}

pub trait Fetch: Send + Sync + 'static {
    fn fetch(&self, address: &str) -> impl Future<Output = Result<String>> + Send;
}

/// Fetches over HTTPS only, straight from the server.
pub struct Https {
    pub resolver: Resolver,
    pub upstream: Upstream,
}

impl Https {
    async fn get(&self, url: &str) -> Result<String> {
        let uri: Uri = url.parse()?;
        let host = uri.host().filter(|_| uri.scheme_str() == Some("https")).ok_or("not an https address")?;
        let port = uri.port_u16().unwrap_or(443);
        let (stream, _) = self.resolver.connect(host, port).await.map_err(io::Error::from)?;
        let stream = self.upstream.secure(host, stream, vec![b"http/1.1".to_vec()]).await?;
        let (mut sender, connection) = client::conn::http1::handshake(TokioIo::new(stream)).await?;
        tokio::spawn(connection);
        let path = uri.path_and_query().map_or("/", |path| path.as_str());
        let request = Request::get(path)
            .header(header::HOST, address("", host, port, "").trim_start_matches("://"))
            .header(header::USER_AGENT, "ad150")
            .header(header::CONNECTION, "close")
            .body(Empty::<Bytes>::new())?;
        let response = sender.send_request(request).await?;
        if response.status() != StatusCode::OK {
            return Err(format!("the server said {}", response.status()).into());
        }
        // Fails if the server stops short of the length it promised.
        let body = Limited::new(response.into_body(), SIZE_LIMIT).collect().await?.to_bytes();
        Ok(String::from_utf8(body.into())?)
    }
}

impl Fetch for Https {
    async fn fetch(&self, address: &str) -> Result<String> {
        timeout(FETCH_WITHIN, self.get(address)).await?
    }
}

/// The copies on disk. A file's date is when it was last known to be current.
pub struct Store {
    dir: PathBuf,
    sources: Vec<Source>,
}

impl Store {
    pub fn open(dir: &Path, sources: Vec<Source>) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        Ok(Self { dir: dir.to_owned(), sources })
    }

    fn path(&self, source: &Source) -> PathBuf {
        self.dir.join(format!("{}.txt", source.name))
    }

    /// Every list there is a copy of. The rest are missing until they arrive.
    pub fn load(&self) -> Vec<List> {
        let read = |source: &Source| {
            Some(List { text: fs::read_to_string(self.path(source)).ok()?, kind: source.kind })
        };
        self.sources.iter().filter_map(read).collect()
    }

    /// When each list was last known to be current, in seconds since 1970. Null for one
    /// that has never arrived.
    pub fn dates(&self) -> Vec<Value> {
        let date = |source: &Source| {
            let modified = fs::metadata(self.path(source)).ok()?.modified().ok()?;
            Some(modified.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs())
        };
        self.sources.iter().map(|source| json!({"name": source.name, "updated": date(source)})).collect()
    }

    fn is_due(&self, source: &Source, now: SystemTime) -> bool {
        let path = self.path(source);
        let age = || {
            let good_for = expiry(&fs::read_to_string(&path).ok()?).unwrap_or(source.good_for);
            // A date in the future says the clock was wrong, not that the list is fresh.
            let age = now.duration_since(fs::metadata(&path).ok()?.modified().ok()?).ok()?;
            Some(age >= good_for)
        };
        age().unwrap_or(true)
    }

    /// Returns whether the text is new.
    fn save(&self, source: &Source, text: &str) -> io::Result<bool> {
        let path = self.path(source);
        let changed = fs::read_to_string(&path).ok().as_deref() != Some(text);
        // Swapped in whole, so that a crash cannot leave half a list.
        let partial = path.with_extension("partial");
        fs::write(&partial, text)?;
        fs::rename(partial, path)?;
        Ok(changed)
    }
}

pub struct Updater<F> {
    pub store: Arc<Store>,
    pub fetch: F,
    pub filters: Arc<Filters>,
    pub events: Events,
}

impl<F: Fetch> Updater<F> {
    async fn update(&self, source: &Source) -> Result<bool> {
        let mut problem = "it has no address".into();
        for address in &source.addresses {
            match self.fetch.fetch(address).await {
                Ok(text) if is_list(&text) => return Ok(self.store.save(source, &text)?),
                Ok(_) => problem = "what came back is not a list".into(),
                Err(error) => problem = error,
            }
        }
        Err(problem)
    }

    /// Fetches the lists that are due, and puts any changes to work at once. One
    /// that cannot be had stays as it was.
    pub async fn refresh(&self, now: SystemTime) {
        self.fetch_those(|source| self.store.is_due(source, now)).await;
    }

    async fn fetch_those(&self, wanted: impl Fn(&Source) -> bool) {
        let mut changed = Vec::new();
        for source in self.store.sources.iter().filter(|source| wanted(source)) {
            match self.update(source).await {
                Ok(true) => changed.push(source.name),
                Ok(false) => {}
                Err(problem) => self.events.lifecycle(
                    json!({"event": "list not updated", "list": source.name, "why": problem.to_string()}),
                ),
            }
        }
        if changed.is_empty() {
            return;
        }
        let (store, filters) = (self.store.clone(), self.filters.clone());
        // Reading the rules takes a second or so of solid work.
        if spawn_blocking(move || filters.replace(store.load())).await.is_ok() {
            self.events.lifecycle(json!({"event": "lists updated", "lists": changed}));
        }
    }

    /// Looks every hour, and fetches every list when `now` is notified.
    pub async fn run(self, now: Arc<Notify>) {
        self.refresh(SystemTime::now()).await;
        loop {
            tokio::select! {
                () = sleep(LOOK_EVERY) => self.refresh(SystemTime::now()).await,
                () = now.notified() => {
                    self.fetch_those(|_| true).await;
                    self.events.lifecycle(json!({"event": "lists checked"}));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::HeaderMap;
    use std::sync::Mutex;
    use tokio::{sync::mpsc, time::Instant};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ad150-lists-{}-{name}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Gives out prepared answers in turn, and tells what was asked for and when.
    struct Script {
        answers: Mutex<Vec<Option<&'static str>>>,
        asked: mpsc::UnboundedSender<(String, Instant)>,
    }

    impl Fetch for Script {
        async fn fetch(&self, address: &str) -> Result<String> {
            self.asked.send((address.to_owned(), Instant::now()))?;
            let answer = self.answers.lock().unwrap().remove(0);
            answer.map(str::to_owned).ok_or_else(|| "no connection".into())
        }
    }

    type Asked = mpsc::UnboundedReceiver<(String, Instant)>;

    fn updater(folder: &Folder, answers: &[Option<&'static str>]) -> (Updater<Script>, Asked) {
        let sources = vec![Source {
            name: "one",
            kind: ListKind::Ordinary,
            addresses: vec!["first".into(), "second".into()],
            good_for: DAY * 2,
        }];
        let store = Arc::new(Store::open(&folder.0, sources).unwrap());
        let (asked, heard) = mpsc::unbounded_channel();
        let fetch = Script { answers: Mutex::new(answers.to_vec()), asked };
        let filters = Arc::new(Filters::new(store.load()));
        (Updater { store, fetch, filters, events: Events { requests: false } }, heard)
    }

    fn blocks(filters: &Filters, host: &str) -> bool {
        filters.blocks("GET", &format!("https://{host}/a.js"), &HeaderMap::new(), None)
    }

    #[test]
    fn reads_how_long_a_list_is_good_for() {
        for (line, expected) in [
            ("! Expires: 4 days (update frequency)", Some(DAY * 4)),
            ("! Expires: 12 hours", Some(HOUR * 12)),
            ("! Expires: 1 day", Some(DAY)),
            ("! Expires: 0 hours", Some(HOUR)),
            ("! Expires: 4000000000 days", Some(DAY * 30)),
            ("! Expires: soon", None),
            ("! Title: x", None),
        ] {
            assert_eq!(expiry(&format!("[Adblock Plus 2.0]\n{line}\n||a.test^")), expected, "{line}");
        }
    }

    #[tokio::test]
    async fn fetches_a_missing_list_and_uses_it_at_once() {
        let folder = Folder::new("missing");
        let (updater, _asked) = updater(&folder, &[Some("||ads.test^")]);
        assert!(!blocks(&updater.filters, "ads.test"));
        updater.refresh(SystemTime::now()).await;
        assert!(blocks(&updater.filters, "ads.test"));
        assert_eq!(updater.store.load()[0].text, "||ads.test^");
    }

    #[tokio::test]
    async fn fetches_again_only_once_the_list_runs_out() {
        let folder = Folder::new("due");
        fs::write(folder.0.join("one.txt"), "! Expires: 12 hours\n||old.test^").unwrap();
        let (updater, mut asked) = updater(&folder, &[Some("||new.test^"), Some("||newer.test^")]);
        let start = SystemTime::now();
        updater.refresh(start + HOUR * 11).await;
        assert!(asked.try_recv().is_err());
        updater.refresh(start + HOUR * 13).await;
        assert_eq!(asked.try_recv().unwrap().0, "first");
        assert!(blocks(&updater.filters, "new.test") && !blocks(&updater.filters, "old.test"));
        // This copy does not say, so the source's own figure counts.
        updater.refresh(start + HOUR * 47).await;
        assert!(asked.try_recv().is_err());
        updater.refresh(start + HOUR * 49).await;
        assert!(blocks(&updater.filters, "newer.test"));
    }

    #[tokio::test]
    async fn a_copy_dated_in_the_future_is_due() {
        let folder = Folder::new("future");
        fs::write(folder.0.join("one.txt"), "||old.test^").unwrap();
        let (updater, _asked) = updater(&folder, &[Some("||new.test^")]);
        updater.refresh(SystemTime::now() - DAY).await;
        assert!(blocks(&updater.filters, "new.test"));
    }

    #[tokio::test]
    async fn tries_the_next_address_and_otherwise_keeps_the_old_list() {
        let folder = Folder::new("fallback");
        let old = "||old.test^";
        fs::write(folder.0.join("one.txt"), old).unwrap();
        let answers = [None, Some("<!doctype html>Sign in"), Some(" \n"), Some("||new.test^")];
        let (updater, _asked) = updater(&folder, &answers);
        let later = SystemTime::now() + DAY * 3;
        updater.refresh(later).await;
        assert!(blocks(&updater.filters, "old.test"));
        assert_eq!(updater.store.load()[0].text, old);
        updater.refresh(later).await;
        assert!(blocks(&updater.filters, "new.test"));
    }

    #[tokio::test]
    async fn a_list_that_has_not_changed_counts_as_fresh_again() {
        let folder = Folder::new("same");
        fs::write(folder.0.join("one.txt"), "||old.test^").unwrap();
        let long_ago = SystemTime::now() - DAY * 9;
        fs::File::options()
            .append(true)
            .open(folder.0.join("one.txt"))
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        let (updater, mut asked) = updater(&folder, &[Some("||old.test^")]);
        updater.refresh(SystemTime::now()).await;
        assert!(asked.try_recv().is_ok());
        updater.refresh(SystemTime::now()).await;
        assert!(asked.try_recv().is_err());
    }

    /// The clock is paused: it jumps forward only when every task is waiting.
    #[tokio::test(start_paused = true)]
    async fn tries_again_after_a_failure() {
        let folder = Folder::new("again");
        let (updater, mut asked) = updater(&folder, &[None, None, Some("||ads.test^")]);
        tokio::spawn(updater.run(Arc::default()));
        let (_, first) = asked.recv().await.unwrap();
        asked.recv().await.unwrap();
        let (address, again) = asked.recv().await.unwrap();
        assert_eq!((address.as_str(), again - first), ("first", LOOK_EVERY));
    }

    #[tokio::test(start_paused = true)]
    async fn fetches_a_list_that_is_not_due_when_asked_to() {
        let folder = Folder::new("asked");
        fs::write(folder.0.join("one.txt"), "||old.test^").unwrap();
        let (updater, mut asked) = updater(&folder, &[Some("||new.test^")]);
        let (now, store) = (Arc::new(Notify::new()), updater.store.clone());
        assert!(store.dates()[0]["updated"].as_u64().is_some());
        let start = Instant::now();
        now.notify_one();
        tokio::spawn(updater.run(now));
        let (_, at) = asked.recv().await.unwrap();
        assert!(at - start < LOOK_EVERY);
    }

    #[test]
    fn a_list_that_never_arrived_has_no_date() {
        let folder = Folder::new("no-date");
        let (updater, _asked) = updater(&folder, &[]);
        assert_eq!(updater.store.dates(), [json!({"name": "one", "updated": null})]);
    }
}
