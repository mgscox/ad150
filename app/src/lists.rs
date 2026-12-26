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
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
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
/// More than any honest address needs.
const REDIRECTS: usize = 5;
/// What the names of the user's own lists begin with.
const OWN: &str = "own-";

#[derive(Clone)]
pub struct Source {
    pub name: String,
    /// None for the user's own lists: it depends on what is in them.
    pub kind: Option<ListKind>,
    /// Tried in order. None for a list from a file, which the app copies here itself.
    pub addresses: Vec<String>,
    /// For a list that does not say how long it is good for.
    pub good_for: Duration,
    /// Whether the user wants it.
    pub on: bool,
}

/// uBlock Origin's default lists, from the places uBlock gets them.
pub fn defaults() -> Vec<Source> {
    const UBLOCK: [&str; 2] = ["https://ublockorigin.github.io/uAssetsCDN", "https://ublockorigin.pages.dev"];
    const EASYLIST: [&str; 2] = ["https://ublockorigin.github.io/uAssets", "https://ublockorigin.pages.dev"];
    const URLHAUS: [&str; 2] =
        ["https://malware-filter.gitlab.io/urlhaus-filter", "https://curbengh.github.io/malware-filter"];
    const PETER_LOWE: [&str; 1] = ["https://pgl.yoyo.org/adservers"];
    let source = |name: &str, kind, hosts: &[&str], path: &str, days| Source {
        name: name.to_owned(),
        kind: Some(kind),
        addresses: hosts.iter().map(|host| format!("{host}/{path}")).collect(),
        good_for: DAY * days,
        on: true,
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

/// The user's choices, as the Mac app writes them: `{"off": ["easylist"], "own": [{"id": "own-1",
/// "address": "https://…"}]}`. A list of the user's own without an address came from a file.
fn chosen(offered: &[Source], choices: &Value) -> Vec<Source> {
    let off: Vec<_> = choices["off"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let own = choices["own"].as_array().into_iter().flatten().filter_map(|own| {
        let name = own["id"].as_str()?;
        // It becomes the name of a file.
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
        (name.starts_with(OWN) && name.chars().all(plain)).then(|| Source {
            name: name.to_owned(),
            kind: None,
            addresses: own["address"].as_str().map(str::to_owned).into_iter().collect(),
            good_for: DAY * 4,
            on: true,
        })
    });
    let mut sources: Vec<_> = offered.iter().cloned().chain(own).collect();
    for source in &mut sources {
        source.on = !off.contains(&source.name.as_str());
    }
    sources
}

/// Hosts files and bare lists of hosts mean something else than filters do.
fn kind_of(text: &str) -> ListKind {
    let is_host = |word: &str| {
        word.contains('.') && word.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
    };
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(['#', '!']))
        .take(50)
        .peekable();
    let hosts = lines.peek().is_some()
        && lines.all(|line| {
            let mut words = line.split_whitespace().take_while(|word| !word.starts_with('#'));
            match (words.next(), words.next()) {
                (Some(host), None) => is_host(host),
                (Some(ip), Some(host)) => {
                    ip.parse::<std::net::IpAddr>().is_ok() && (is_host(host) || host == "localhost")
                }
                _ => false,
            }
        });
    if hosts { ListKind::Hosts } else { ListKind::Ordinary }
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

/// Where a redirect leads. `get` refuses whatever is not HTTPS.
fn redirected(from: &Uri, to: &str) -> String {
    match to.strip_prefix('/') {
        Some(rest) if !rest.starts_with('/') => {
            format!("https://{}{to}", from.authority().map_or("", |authority| authority.as_str()))
        }
        Some(_) => format!("https:{to}"),
        None => to.to_owned(),
    }
}

impl Https {
    async fn get(&self, url: &str) -> Result<String> {
        let mut url = url.to_owned();
        for _ in 0..=REDIRECTS {
            match self.get_once(&url).await? {
                Ok(text) => return Ok(text),
                Err(elsewhere) => url = elsewhere,
            }
        }
        Err("too many redirects".into())
    }

    /// The text, or else where the server says to look.
    async fn get_once(&self, url: &str) -> Result<std::result::Result<String, String>> {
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
        if response.status().is_redirection()
            && let Some(to) = response.headers().get(header::LOCATION)
        {
            return Ok(Err(redirected(&uri, to.to_str()?)));
        }
        if response.status() != StatusCode::OK {
            return Err(format!("the server said {}", response.status()).into());
        }
        // Fails if the server stops short of the length it promised.
        let body = Limited::new(response.into_body(), SIZE_LIMIT).collect().await?.to_bytes();
        Ok(Ok(String::from_utf8(body.into())?))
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
    /// Before the user's choices.
    offered: Vec<Source>,
    sources: RwLock<Vec<Source>>,
    /// The file with the user's choices.
    choices: Option<PathBuf>,
}

impl Store {
    pub fn open(dir: &Path, sources: Vec<Source>) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_owned(),
            sources: RwLock::new(sources.clone()),
            offered: sources,
            choices: None,
        })
    }

    /// The same, but going by the user's choices in a file, which need not be there yet.
    pub fn choosing(mut self, choices: PathBuf) -> Self {
        self.choices = Some(choices);
        self.read_choices();
        self
    }

    /// Reads the user's choices again, and deletes the copies of lists they have removed.
    fn read_choices(&self) {
        let Some(choices) = &self.choices else { return };
        let choices = match fs::read_to_string(choices) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(choices) => choices,
                // Better the choices from before than none.
                Err(_) => return,
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Value::Null,
            Err(_) => return,
        };
        let sources = chosen(&self.offered, &choices);
        for file in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let path = file.path();
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            if name.starts_with(OWN) && !sources.iter().any(|source| source.name == name) {
                let _ = fs::remove_file(&path);
            }
        }
        *self.sources.write().unwrap() = sources;
    }

    fn sources(&self) -> Vec<Source> {
        self.sources.read().unwrap().clone()
    }

    fn path(&self, source: &Source) -> PathBuf {
        self.dir.join(format!("{}.txt", source.name))
    }

    /// Every list the user wants that there is a copy of. The rest are missing until they arrive.
    /// The user's own come first, as Safari has no room for all the rules if there are too many.
    pub fn load(&self) -> Vec<List> {
        let read = |source: &Source| {
            let text = fs::read_to_string(self.path(source)).ok()?;
            Some(List { kind: source.kind.unwrap_or_else(|| kind_of(&text)), text })
        };
        let mut sources = self.sources();
        sources.sort_by_key(|source| !source.name.starts_with(OWN));
        sources.iter().filter(|source| source.on).filter_map(read).collect()
    }

    /// When each list was last known to be current, in seconds since 1970. Null for one
    /// that has never arrived.
    pub fn dates(&self) -> Vec<Value> {
        let date = |source: &Source| {
            let modified = fs::metadata(self.path(source)).ok()?.modified().ok()?;
            Some(modified.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs())
        };
        let sources = self.sources();
        sources.iter().map(|source| json!({"name": source.name, "updated": date(source)})).collect()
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

/// Puts the copies on disk to work.
pub struct InUse {
    store: Arc<Store>,
    filters: Arc<Filters>,
    /// Given the lists whenever any has changed, and whether that is what the user is waiting for.
    /// If it answers no, it is asked again every hour.
    changed: Box<dyn Fn(Vec<List>, bool) -> bool + Send + Sync>,
    is_done: AtomicBool,
    /// One at a time, or an older set of lists could end up in use.
    turn: Mutex<()>,
}

impl InUse {
    pub fn new(
        store: Arc<Store>,
        filters: Arc<Filters>,
        is_done: bool,
        changed: impl Fn(Vec<List>, bool) -> bool + Send + Sync + 'static,
    ) -> Self {
        let is_done = AtomicBool::new(is_done);
        Self { store, filters, changed: Box::new(changed), is_done, turn: Mutex::new(()) }
    }

    /// Reading the rules takes a second or so of solid work.
    fn apply(&self, wanted_now: bool) {
        let _turn = self.turn.lock().unwrap();
        self.filters.replace(self.store.load());
        self.is_done.store((self.changed)(self.store.load(), wanted_now), Relaxed);
    }

    /// Goes by the user's choices as they are now.
    pub fn choose(&self) {
        self.store.read_choices();
        self.apply(true);
    }
}

pub struct Updater<F> {
    pub lists: Arc<InUse>,
    pub fetch: F,
    pub events: Events,
}

/// What an updater can be told to do before the hour is up.
#[derive(Default)]
pub struct Nudges {
    /// Fetch every list.
    pub all: Notify,
    /// Fetch those that are due, such as one the user has just added.
    pub due: Notify,
}

impl<F: Fetch> Updater<F> {
    async fn update(&self, source: &Source) -> Result<bool> {
        let mut problem = "it has no address".into();
        for address in &source.addresses {
            match self.fetch.fetch(address).await {
                Ok(text) if is_list(&text) => return Ok(self.lists.store.save(source, &text)?),
                Ok(_) => problem = "what came back is not a list".into(),
                Err(error) => problem = error,
            }
        }
        Err(problem)
    }

    /// Fetches the lists that are due, and puts any changes to work at once. One
    /// that cannot be had stays as it was.
    pub async fn refresh(&self, now: SystemTime) {
        if !self.fetch_those(|source| self.lists.store.is_due(source, now), false).await
            && !self.lists.is_done.load(Relaxed)
        {
            let lists = self.lists.clone();
            let _ = spawn_blocking(move || lists.apply(false)).await;
        }
    }

    /// Whether any list changed. One that was not there before is always wanted now.
    async fn fetch_those(&self, wanted: impl Fn(&Source) -> bool, mut wanted_now: bool) -> bool {
        let mut changed = Vec::new();
        let fetched = |source: &Source| source.on && !source.addresses.is_empty();
        for source in self.lists.store.sources().iter().filter(|source| fetched(source) && wanted(source)) {
            let is_first = !self.lists.store.path(source).exists();
            match self.update(source).await {
                Ok(true) => {
                    changed.push(source.name.clone());
                    wanted_now |= is_first;
                }
                Ok(false) => {}
                Err(problem) => self.events.lifecycle(
                    json!({"event": "list not updated", "list": source.name, "why": problem.to_string()}),
                ),
            }
        }
        if changed.is_empty() {
            return false;
        }
        let lists = self.lists.clone();
        if spawn_blocking(move || lists.apply(wanted_now)).await.is_ok() {
            self.events.lifecycle(json!({"event": "lists updated", "lists": changed}));
        }
        true
    }

    /// Looks every hour, and when nudged.
    pub async fn run(self, nudges: Arc<Nudges>) {
        self.refresh(SystemTime::now()).await;
        loop {
            tokio::select! {
                () = sleep(LOOK_EVERY) => self.refresh(SystemTime::now()).await,
                () = nudges.due.notified() => self.refresh(SystemTime::now()).await,
                () = nudges.all.notified() => {
                    self.fetch_those(|_| true, true).await;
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
            name: "one".into(),
            kind: Some(ListKind::Ordinary),
            addresses: vec!["first".into(), "second".into()],
            good_for: DAY * 2,
            on: true,
        }];
        let store = Arc::new(Store::open(&folder.0, sources).unwrap().choosing(folder.0.join("lists.json")));
        let (asked, heard) = mpsc::unbounded_channel();
        let fetch = Script { answers: Mutex::new(answers.to_vec()), asked };
        let filters = Arc::new(Filters::new(store.load()));
        let lists = Arc::new(InUse::new(store, filters, true, |_, _| true));
        (Updater { lists, fetch, events: Events::default() }, heard)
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
        assert!(!blocks(&updater.lists.filters, "ads.test"));
        updater.refresh(SystemTime::now()).await;
        assert!(blocks(&updater.lists.filters, "ads.test"));
        assert_eq!(updater.lists.store.load()[0].text, "||ads.test^");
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
        assert!(blocks(&updater.lists.filters, "new.test") && !blocks(&updater.lists.filters, "old.test"));
        // This copy does not say, so the source's own figure counts.
        updater.refresh(start + HOUR * 47).await;
        assert!(asked.try_recv().is_err());
        updater.refresh(start + HOUR * 49).await;
        assert!(blocks(&updater.lists.filters, "newer.test"));
    }

    #[tokio::test]
    async fn a_copy_dated_in_the_future_is_due() {
        let folder = Folder::new("future");
        fs::write(folder.0.join("one.txt"), "||old.test^").unwrap();
        let (updater, _asked) = updater(&folder, &[Some("||new.test^")]);
        updater.refresh(SystemTime::now() - DAY).await;
        assert!(blocks(&updater.lists.filters, "new.test"));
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
        assert!(blocks(&updater.lists.filters, "old.test"));
        assert_eq!(updater.lists.store.load()[0].text, old);
        updater.refresh(later).await;
        assert!(blocks(&updater.lists.filters, "new.test"));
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
        let (nudges, store) = (Arc::new(Nudges::default()), updater.lists.store.clone());
        assert!(store.dates()[0]["updated"].as_u64().is_some());
        let start = Instant::now();
        nudges.all.notify_one();
        tokio::spawn(updater.run(nudges));
        let (_, at) = asked.recv().await.unwrap();
        assert!(at - start < LOOK_EVERY);
    }

    #[test]
    fn a_list_that_never_arrived_has_no_date() {
        let folder = Folder::new("no-date");
        let (updater, _asked) = updater(&folder, &[]);
        assert_eq!(updater.lists.store.dates(), [json!({"name": "one", "updated": null})]);
    }

    fn choose(folder: &Folder, choices: Value) {
        fs::write(folder.0.join("lists.json"), choices.to_string()).unwrap();
    }

    #[tokio::test]
    async fn a_list_switched_off_is_neither_used_nor_fetched_but_kept() {
        let folder = Folder::new("off");
        fs::write(folder.0.join("one.txt"), "||ads.test^").unwrap();
        let (updater, mut asked) = updater(&folder, &[]);
        assert!(blocks(&updater.lists.filters, "ads.test"));
        choose(&folder, json!({"off": ["one"]}));
        updater.lists.choose();
        assert!(!blocks(&updater.lists.filters, "ads.test"));
        updater.refresh(SystemTime::now() + DAY * 9).await;
        assert!(asked.try_recv().is_err());
        choose(&folder, json!({"off": []}));
        updater.lists.choose();
        assert!(blocks(&updater.lists.filters, "ads.test"));
    }

    #[tokio::test]
    async fn uses_the_users_own_lists_until_they_are_removed() {
        let folder = Folder::new("own");
        fs::write(folder.0.join("one.txt"), "||old.test^").unwrap();
        let (updater, mut asked) = updater(&folder, &[Some("0.0.0.0 fetched.test")]);
        let address = "https://lists.test/a.txt";
        choose(&folder, json!({"own": [{"id": "own-1", "address": address}, {"id": "own-2"}]}));
        fs::write(folder.0.join("own-2.txt"), "||filed.test^").unwrap();
        updater.lists.choose();
        assert!(blocks(&updater.lists.filters, "filed.test"));
        // Only the one with an address is fetched, and it turns out to be a hosts file.
        updater.refresh(SystemTime::now()).await;
        assert_eq!(asked.try_recv().unwrap().0, address);
        assert!(asked.try_recv().is_err());
        assert!(blocks(&updater.lists.filters, "fetched.test"));
        choose(&folder, json!({"own": [{"id": "own-2"}]}));
        updater.lists.choose();
        assert!(!blocks(&updater.lists.filters, "fetched.test"));
        assert!(!folder.0.join("own-1.txt").exists() && folder.0.join("own-2.txt").exists());
        assert!(blocks(&updater.lists.filters, "old.test"));
    }

    #[test]
    fn choices_cannot_name_other_files_and_broken_ones_change_nothing() {
        let own = |id: &str| chosen(&[], &json!({"own": [{"id": id}]})).len();
        assert_eq!((own("own-A1"), own("own-../x"), own("easylist")), (1, 0, 0));
        let folder = Folder::new("broken");
        let (updater, _asked) = updater(&folder, &[]);
        choose(&folder, json!({"off": ["one"]}));
        updater.lists.choose();
        fs::write(folder.0.join("lists.json"), "{").unwrap();
        updater.lists.choose();
        assert!(!updater.lists.store.sources()[0].on);
    }

    #[test]
    fn tells_hosts_from_filters() {
        for text in
            ["# x\n0.0.0.0 a.test # ad\n:: b.test", "127.0.0.1 localhost\n127.0.0.1 a.test", "a.test\nb.test"]
        {
            assert!(kind_of(text) == ListKind::Hosts, "{text}");
        }
        for text in ["! x\n||a.test^", "a.test\n/ads/*", "a.test##.ad", "##.ad"] {
            assert!(kind_of(text) == ListKind::Ordinary, "{text}");
        }
    }

    #[test]
    fn follows_redirects_as_servers_write_them() {
        let from = "https://a.test:8443/x/list.txt".parse().unwrap();
        assert_eq!(redirected(&from, "/y"), "https://a.test:8443/y");
        assert_eq!(redirected(&from, "//b.test/y"), "https://b.test/y");
        assert_eq!(redirected(&from, "https://b.test/y"), "https://b.test/y");
    }

    #[tokio::test]
    async fn says_which_changes_the_user_waits_for_and_asks_again() {
        let folder = Folder::new("waits");
        fs::write(folder.0.join("one.txt"), "||old.test^").unwrap();
        let (mut updater, _asked) = updater(&folder, &[Some("||new.test^"), Some("||newer.test^")]);
        let told = Arc::new(Mutex::new(Vec::new()));
        let (store, filters, tell) =
            (updater.lists.store.clone(), updater.lists.filters.clone(), told.clone());
        updater.lists = Arc::new(InUse::new(store, filters, true, move |_, wanted_now| {
            tell.lock().unwrap().push(wanted_now);
            tell.lock().unwrap().len() > 1
        }));
        let later = SystemTime::now() + DAY * 3;
        updater.refresh(later).await; // It has to wait,
        updater.refresh(SystemTime::now()).await; // is asked again with nothing new,
        updater.refresh(SystemTime::now()).await; // and then no more.
        assert_eq!(*told.lock().unwrap(), [false, false]);
        updater.lists.choose();
        fs::remove_file(folder.0.join("one.txt")).unwrap();
        updater.refresh(SystemTime::now()).await;
        assert_eq!(*told.lock().unwrap(), [false, false, true, true]);
    }
}
