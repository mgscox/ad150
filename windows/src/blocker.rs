//! Turns the blocker on and off, and knows how it is doing. All of it happens on a thread of its
//! own, as Windows may be waiting for the user to answer.

use crate::{
    choices::{self, Choices, Own},
    history::{History, today},
    key::Key,
    registry::{BROWSERS, Registry, installed},
    routing::{Held, Other, Routing},
    trust::Roots,
    view::{Browser, Counts, List, State, Update, View},
};
use ad150::{
    authority::Authority,
    control,
    events::{Events, Kept},
    lists::Https,
    local::{Local, Options, Serves},
    pins::Pins,
    platform,
    releases::{self, Release},
    resolve::Resolver,
    upstream::Upstream,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};
use tokio::runtime::Runtime;
use windows_sys::Win32::Foundation::ERROR_CANCELLED;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

/// Browsers have heard by then that Windows' proxy setting has changed, and go direct.
const LET_GO: Duration = Duration::from_millis(800);
const SAVE_EVERY: Duration = Duration::from_secs(30);
/// What tells a browser where the messaging host is, which versions before had.
const HOST_MANIFEST: &str = "com.ad150.host.json";
const SWITCHED_OFF: &str =
    "ad150 is no longer Windows’ proxy, as that setting was changed. Try Again puts it back.";
/// An extension says every minute that it is there, in seconds.
const SILENCE: u64 = 120;
/// The user's choices and counts.
const SETTINGS: &str = "app.json";
/// The key of versions before it moved to Windows' keystore, and what it was called while being made.
const OLD_KEY: [&str; 2] = ["root-key.pem", "root-key.partial"];
/// Reading the rules takes a while, so not once for each of several switches.
const SETTLED: Duration = Duration::from_secs(1);
/// Between looks for a new version, in seconds. And the wait after a failure.
const DAY: u64 = 24 * 60 * 60;
const HOUR: Duration = Duration::from_secs(60 * 60);
const KEEPS_FAILING: &str = "ad150 stopped answering several times, and is off now. Your browsers still work, but ads aren’t blocked.";

/// Where everything is. Tests have places of their own.
#[derive(Clone)]
pub struct Places {
    /// ad150's files for this user.
    pub dir: PathBuf,
    /// The folder with `ad150.exe`, and what came with it.
    pub programs: PathBuf,
    pub registry: Registry,
    pub roots: Roots,
    pub key: Key,
}

impl Places {
    pub fn usual() -> io::Result<Self> {
        let program = std::env::current_exe()?;
        #[allow(unused_mut)]
        let (mut registry, mut roots) = ("Software".to_owned(), "Root".to_owned());
        // For trying the app without changing anything on this PC. Not in what people get, where it
        // would make the app believe that a certificate is trusted when it is not.
        #[cfg(debug_assertions)]
        for (name, usual) in [("AD150_REGISTRY", &mut registry), ("AD150_ROOTS", &mut roots)] {
            if let Ok(other) = std::env::var(name) {
                *usual = other;
            }
        }
        // One for each folder that the app is told to use.
        let key = match std::env::var("AD150_DIR") {
            Ok(dir) => format!("ad150 local root {}", dir.replace('\\', "/")),
            Err(_) => "ad150 local root".into(),
        };
        Ok(Self {
            dir: control::default_dir(),
            programs: program.parent().map(Path::to_owned).unwrap_or_default(),
            registry: Registry(registry),
            roots: Roots(roots),
            key: Key(key),
        })
    }

    pub fn routing(&self) -> Routing {
        Routing { registry: self.registry.clone(), dir: self.dir.clone() }
    }

    /// Versions before had the browsers' extension talk to a program of its own.
    fn remove_host(&self) -> io::Result<()> {
        self.registry.remove_host()?;
        delete(&self.dir.join(HOST_MANIFEST))
    }

    /// Everything the user agreed to is still so.
    fn is_set_up(&self) -> bool {
        // With the key of an older version, it is not: `replace_old_key`.
        let Ok(Some(key)) = self.key.open() else { return false };
        Authority::with_key(&self.dir, key).is_ok_and(|authority| self.still_trusts(authority.root()))
    }

    fn still_trusts(&self, root: &[u8]) -> bool {
        self.key.exists() && self.roots.trusts(root).unwrap_or(false)
    }

    /// The key used to be a file that other programs of the user could copy. Nobody can tell whether
    /// one did, so it is deleted and not moved, and its certificate goes. If the user says no to that,
    /// it does no harm without the key, and Remove asks again.
    fn replace_old_key(&self) -> io::Result<()> {
        if OLD_KEY.iter().any(|name| self.dir.join(name).exists()) {
            self.delete_old_key()?;
            let _ = self.roots.remove();
        }
        Ok(())
    }

    fn delete_old_key(&self) -> io::Result<()> {
        OLD_KEY.iter().try_for_each(|name| delete(&self.dir.join(name)))
    }

    /// Deletes what ad150 made or fetched. The user's choices and counts stay, and the lists they added.
    fn delete_files(&self) -> io::Result<()> {
        self.key.delete()?;
        self.delete_old_key()?;
        delete(&self.dir.join("root.pem"))?;
        self.routing().forget()?;
        let lists = self.dir.join("lists");
        for file in fs::read_dir(&lists).into_iter().flatten().flatten() {
            if !file.file_name().to_string_lossy().starts_with("own-") {
                delete(&file.path())?;
            }
        }
        // Only if it is empty.
        let _ = fs::remove_dir(lists);
        Ok(())
    }
}

/// What is not there needs no deleting.
fn delete(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// In seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |now| now.as_secs())
}

/// The blocker, while it is on.
struct Running {
    /// The certificate it goes by.
    root: Vec<u8>,
    runtime: Runtime,
    local: Local,
    since: Instant,
}

static KEPT: Kept = Kept::new();

impl Running {
    fn start(places: &Places, root: &[u8]) -> Result<Self> {
        let runtime = Runtime::new()?;
        KEPT.take();
        let events = Events { requests: false, kept: Some(&KEPT) };
        let options = Options {
            port: places.routing().port(),
            serves: Serves::All,
            key: Some(places.key.open_or_make()?),
            ..Options::default()
        };
        let local = runtime.block_on(Local::start(&places.dir, options, events))?;
        Ok(Self { root: root.to_vec(), runtime, local, since: Instant::now() })
    }

    /// For when programs have been told to go direct. It gives them a moment to hear it.
    fn stop(self) {
        thread::sleep(LET_GO);
        self.runtime.shutdown_timeout(Duration::from_secs(2));
    }
}

pub enum Order {
    /// Blocks, or stops that.
    Toggle,
    UpdateLists,
    /// Switches one on or off, by name.
    UseList(String, bool),
    /// One from an address, as the user typed it.
    AddList(String),
    AddListFrom(PathBuf),
    RemoveList(String),
    LookForUpdate,
    /// Whether to do that every day.
    LookForUpdates(bool),
    StartAtLogin(bool),
    Remove,
    Quit,
}

struct Blocker<S: Fn(&View)> {
    places: Places,
    view: View,
    show: S,
    running: Option<Running>,
    /// Windows' proxy setting is someone else's. Once it is free, ad150 goes on by itself.
    is_waiting: bool,
    blocked: History,
    banners: History,
    /// The user's own choice, which turning ad150 on then leaves alone.
    login: Option<bool>,
    failed_lists: BTreeSet<String>,
    choices: Choices,
    /// When the user last changed those, if the blocker does not know yet.
    chosen_at: Option<Instant>,
    /// When ad150.app last said which version is the newest, in seconds since 1970.
    looked_at: u64,
    /// When it last did not.
    look_failed_at: Option<Instant>,
    answer: Option<Receiver<Result<Option<Release>>>>,
    saved: Value,
    saved_at: Instant,
}

/// Starts the thread. `show` is called on it, whenever there is something new to show.
/// If it `stays_off`, it does not block until the user says so.
pub fn run(
    places: Places,
    stays_off: bool,
    show: impl Fn(&View) + Send + 'static,
) -> (Sender<Order>, JoinHandle<()>) {
    let (order, orders) = channel();
    let thread = thread::spawn(move || {
        // The window would go on saying that it blocks. Ended like this, the app is started again.
        let _guard = EndIfPanicking;
        Blocker::new(places, show).work(&orders, stays_off);
    });
    (order, thread)
}

struct EndIfPanicking;

impl Drop for EndIfPanicking {
    fn drop(&mut self) {
        if thread::panicking() {
            std::process::exit(101);
        }
    }
}

/// Asks ad150.app, on a thread of its own. It may take a while.
fn look_for_update() -> Receiver<Result<Option<Release>>> {
    let (tell, answer) = channel();
    thread::spawn(move || {
        let ask = || -> Result<Option<Release>> {
            let fetch =
                Https { resolver: Resolver::default(), upstream: Upstream::new(Vec::new(), Pins::chrome())? };
            let runtime =
                tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build()?;
            runtime.block_on(async {
                // Checking a certificate needs one of the runtime's own threads.
                tokio::spawn(async move { releases::newer(&fetch).await }).await?
            })
        };
        let _ = tell.send(ask());
    });
    answer
}

fn explain(error: &(dyn Error + Send + Sync + 'static)) -> String {
    match error.downcast_ref::<io::Error>() {
        Some(error) if error.raw_os_error() == Some(ERROR_CANCELLED as i32) => {
            "You chose not to trust ad150’s certificate. It can’t block ads without it.".into()
        }
        Some(error) if error.kind() == io::ErrorKind::AddrInUse => {
            "Another copy of ad150 is running. Quit that one first.".into()
        }
        _ => format!("Your browsers still work, but ads aren’t blocked. Windows said: {error}"),
    }
}

impl<S: Fn(&View)> Blocker<S> {
    fn new(places: Places, show: S) -> Self {
        let saved: Value = fs::read_to_string(places.dir.join(SETTINGS))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let newer = Release::read(&saved["newer"]).filter(|release| releases::is_newer(&release.version));
        let view = View {
            looks_for_updates: saved["looksForUpdates"].as_bool().unwrap_or(true),
            update: newer.map_or(Update::Unknown, Update::Newer),
            ..View::default()
        };
        Self {
            view,
            show,
            running: None,
            is_waiting: false,
            blocked: History::read(&saved["blocked"]),
            banners: History::read(&saved["banners"]),
            login: saved["startsAtLogin"].as_bool(),
            failed_lists: BTreeSet::new(),
            choices: Choices::read(&places.dir).unwrap_or_default(),
            chosen_at: None,
            looked_at: saved["lookedForUpdateAt"].as_u64().unwrap_or(0),
            look_failed_at: None,
            answer: None,
            saved,
            saved_at: Instant::now(),
            places,
        }
    }

    fn work(mut self, orders: &Receiver<Order>, stays_off: bool) {
        self.open(stays_off);
        loop {
            self.look();
            match orders.recv_timeout(Duration::from_secs(1)) {
                Ok(Order::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(order) => self.obey(order),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        self.stop();
        self.save();
    }

    fn obey(&mut self, order: Order) {
        self.view.problem = None;
        self.view.lists.problem = None;
        match order {
            // On already, but passed by.
            Order::Toggle if self.running.is_some() && matches!(self.view.state, State::Bypassed(_)) => {
                self.is_waiting = true;
                self.look_at_routing();
            }
            Order::Toggle if self.running.is_some() => {
                self.stop();
                self.save();
                self.become_(State::Paused);
            }
            Order::Toggle => self.turn_on(),
            Order::UpdateLists => {
                if let Some(running) = &self.running {
                    self.failed_lists.clear();
                    self.view.lists.are_updating = true;
                    running.local.update_lists();
                }
            }
            Order::UseList(name, wanted) => {
                self.failed_lists.remove(&name);
                self.choose(|choices, _| {
                    if wanted {
                        choices.off.remove(&name)
                    } else {
                        choices.off.insert(name)
                    };
                    Ok(())
                });
            }
            Order::AddList(typed) => self.choose(|choices, _| {
                let list = Own::typed(&typed).ok_or("That isn’t a web address.")?;
                if choices.own.iter().any(|own| own.address == list.address) {
                    return Err("You already have that list.".into());
                }
                choices.own.push(list);
                Ok(())
            }),
            Order::AddListFrom(file) => self.choose(|choices, dir| {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                let list = Own::from_file(dir, &file)?.ok_or(format!("{name} isn’t a filter list."))?;
                choices.own.push(list);
                Ok(())
            }),
            Order::RemoveList(name) => {
                self.failed_lists.remove(&name);
                self.choose(|choices, dir| {
                    choices.own.retain(|own| own.id != name);
                    choices.off.remove(&name);
                    // The blocker would do this too, but it may be off.
                    Ok(delete(&choices::copy_of(dir, &name))?)
                });
            }
            Order::LookForUpdate => self.look_for_update(),
            Order::LookForUpdates(wanted) => {
                self.view.looks_for_updates = wanted;
                self.save();
            }
            Order::StartAtLogin(wanted) => {
                self.login = Some(wanted);
                self.set_login(wanted);
                self.save();
            }
            Order::Remove => self.remove(),
            Order::Quit => {}
        }
        (self.show)(&self.view);
    }

    /// Changes the user's choices, and writes them down.
    fn choose(&mut self, change: impl FnOnce(&mut Choices, &Path) -> Result<()>) {
        let dir = &self.places.dir;
        let changed = || -> Result<Choices> {
            // As they are now, in case the user has edited the file.
            let mut choices = Choices::read(dir).map_err(|error| {
                format!("There is a mistake in {}: {error}", dir.join("lists.json").display())
            })?;
            change(&mut choices, dir)?;
            choices.write(dir)?;
            Ok(choices)
        };
        match changed() {
            Ok(choices) => {
                self.choices = choices;
                self.chosen_at = Some(Instant::now());
                self.view.lists.problem = None;
            }
            Err(error) => self.view.lists.problem = Some(error.to_string()),
        }
        self.look_at_lists();
    }

    fn look_for_update(&mut self) {
        if self.answer.is_none() {
            self.view.update = Update::Asking;
            self.answer = Some(look_for_update());
        }
    }

    /// Whether it is time to look for a new version. Not before the user has turned ad150 on.
    fn is_look_due(&self) -> bool {
        let is_in_use = matches!(self.view.state, State::Blocking | State::Paused);
        // A time in the future says the clock was wrong.
        let is_day_old = now().checked_sub(self.looked_at).is_none_or(|age| age >= DAY);
        let has_just_failed = self.look_failed_at.is_some_and(|failed| failed.elapsed() < HOUR);
        self.view.looks_for_updates && is_in_use && is_day_old && !has_just_failed && self.answer.is_none()
    }

    fn look_at_updates(&mut self) {
        if self.is_look_due() {
            self.look_for_update();
        }
        let answer = match self.answer.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(answer)) => answer,
            Some(Err(TryRecvError::Disconnected)) => Err("it gave up".into()),
        };
        self.answer = None;
        self.hear(answer);
    }

    fn hear(&mut self, answer: Result<Option<Release>>) {
        self.look_failed_at = answer.is_err().then(Instant::now);
        self.view.update = match answer {
            Ok(newer) => {
                self.looked_at = now();
                newer.map_or(Update::None, Update::Newer)
            }
            Err(_) => Update::Failed,
        };
        self.save();
    }

    fn become_(&mut self, state: State) {
        self.view.state = state;
        (self.show)(&self.view);
    }

    /// Starts blocking, if the user has agreed to it before.
    fn open(&mut self, stays_off: bool) {
        self.view.starts_at_login = self.places.registry.starts_at_login();
        match self.places.is_set_up() {
            true if stays_off => {
                self.release();
                self.become_(State::Failed(KEEPS_FAILING.into()));
            }
            true => self.turn_on(),
            false => {
                self.release();
                self.become_(State::New);
            }
        }
    }

    fn turn_on(&mut self) {
        self.view.is_removed = false;
        self.is_waiting = false;
        self.become_(State::Starting);
        let state = match self.places.routing().held() {
            Ok(Held::Other(other)) => self.wait_for(&other),
            Ok(Held::Free | Held::Ours) => match self.try_to_turn_on() {
                Ok(()) => State::Blocking,
                Err(error) => State::Failed(explain(&*error)),
            },
            Err(error) => State::Failed(explain(&*Box::<dyn Error + Send + Sync>::from(error))),
        };
        self.become_(state);
    }

    fn wait_for(&mut self, other: &Other) -> State {
        self.is_waiting = true;
        State::Bypassed(other.explain())
    }

    fn try_to_turn_on(&mut self) -> Result<()> {
        let places = self.places.clone();
        platform::create_private_dir(&places.dir)?;
        places.replace_old_key()?;
        let authority = Authority::with_key(&places.dir, places.key.open_or_make()?)?;
        if !places.roots.trusts(authority.root())? {
            self.become_(State::Asking);
            places.roots.trust(authority.root())?;
            self.become_(State::Starting);
        }
        places.remove_host()?;
        let running = Running::start(&places, authority.root())?;
        // Not before somebody answers there.
        if let Err(error) = places.routing().claim(running.local.port()) {
            let _ = places.routing().release();
            running.stop();
            return Err(error.into());
        }
        self.blocked.blocker_started();
        self.banners.blocker_started();
        self.failed_lists.clear();
        self.chosen_at = None;
        self.running = Some(running);
        // Without the app open, nothing blocks after a restart.
        if *self.login.get_or_insert(true) {
            self.set_login(true);
        }
        self.save();
        Ok(())
    }

    fn stop(&mut self) {
        self.look_at_counts();
        self.is_waiting = false;
        self.release();
        if let Some(running) = self.running.take() {
            running.stop();
        }
        self.view.lists.are_updating = false;
        for browser in &mut self.view.browsers {
            browser.is_filtered = false;
        }
    }

    /// Has programs go direct, or wherever they went before ad150.
    fn release(&mut self) {
        if let Err(error) = self.places.routing().release() {
            self.view.problem = Some(format!(
                "Windows’ proxy setting could not be put back. Look under Settings > Network & internet > Proxy. Windows said: {error}"
            ));
        }
    }

    fn set_login(&mut self, wanted: bool) {
        let registry = &self.places.registry;
        let done = match wanted {
            true => registry.start_at_login(&self.places.programs.join("ad150.exe")),
            false => registry.do_not_start_at_login(),
        };
        self.view.problem = done.err().map(|error| error.to_string());
        self.view.starts_at_login = registry.starts_at_login();
    }

    /// Takes everything back that the user agreed to.
    fn remove(&mut self) {
        self.stop();
        self.become_(State::Removing);
        match self.try_to_remove() {
            Ok(()) => {
                self.login = None;
                self.view.is_removed = true;
                self.view.starts_at_login = false;
                self.become_(State::New);
            }
            Err(error) => {
                self.view.problem = Some(match error.raw_os_error() {
                    Some(code) if code == ERROR_CANCELLED as i32 => {
                        "ad150’s certificate is still trusted, so nothing was removed.".into()
                    }
                    _ => format!("Not everything could be removed. Windows said: {error}"),
                });
                self.become_(State::Paused);
            }
        }
        self.save();
    }

    fn try_to_remove(&self) -> io::Result<()> {
        // First, as Windows asks the user, who may say no.
        self.places.roots.remove()?;
        self.places.remove_host()?;
        self.places.registry.do_not_start_at_login()?;
        self.places.delete_files()
    }

    /// Every second.
    fn look(&mut self) {
        let before = self.view.clone();
        if self.running.as_ref().is_some_and(|running| !self.places.still_trusts(&running.root)) {
            // The browsers would refuse a certificate that is no longer trusted.
            self.stop();
            self.view.state = State::New;
        }
        self.look_at_routing();
        self.look_at_browsers();
        self.look_at_updates();
        if self.chosen_at.is_some_and(|chosen| chosen.elapsed() > SETTLED) {
            self.chosen_at = None;
            if let Some(running) = &self.running {
                running.local.choose_lists();
            }
        }
        self.look_at_counts();
        if self.saved_at.elapsed() > SAVE_EVERY {
            self.save();
        }
        if self.view != before {
            (self.show)(&self.view);
        }
    }

    /// Whether programs still come here. Other programs change the setting too, and may put it back.
    fn look_at_routing(&mut self) {
        let is_on = matches!(self.view.state, State::Blocking | State::Bypassed(_));
        if !is_on || self.running.is_none() && !self.is_waiting {
            return;
        }
        let routing = self.places.routing();
        let state = match (routing.held(), &self.running) {
            // It may be back at the next look.
            (Err(_), _) => return,
            (Ok(Held::Other(other)), _) => self.wait_for(&other),
            // Not if Windows would have to ask the user something. They click Try Again then.
            (Ok(_), None) if !self.places.is_set_up() => return,
            (Ok(_), None) => return self.turn_on(),
            (Ok(Held::Free), Some(running)) if self.is_waiting => match routing.claim(running.local.port()) {
                Ok(()) => State::Blocking,
                Err(error) => State::Bypassed(explain(&*Box::<dyn Error + Send + Sync>::from(error))),
            },
            // Whoever switched it off by hand had a reason.
            (Ok(Held::Free), Some(_)) => State::Bypassed(SWITCHED_OFF.into()),
            (Ok(Held::Ours), Some(_)) => State::Blocking,
        };
        if state == State::Blocking {
            self.is_waiting = false;
        }
        self.view.state = state;
    }

    fn look_at_browsers(&mut self) {
        let running = self.running.as_ref();
        let filtered = running.map(|running| running.local.browsers()).unwrap_or_default();
        let status = running.map(|running| running.local.status()).unwrap_or_default();
        let has_listened = running.is_some_and(|running| running.since.elapsed().as_secs() >= SILENCE);
        // The user may have allowed others, in browsers.json.
        let mut names: BTreeSet<_> = filtered.iter().cloned().collect();
        names.extend(
            BROWSERS.iter().filter(|(_, program, _)| installed(program).is_some()).map(|it| it.0.into()),
        );
        let routing = self.places.routing();
        let browser = |name: String| {
            let known = BROWSERS.iter().find(|(known, ..)| *known == name);
            let is_filtered = filtered.contains(&name);
            let sightings = status["extensions"].as_array();
            let heard = sightings.into_iter().flatten().find(|heard| heard["browser"] == *name);
            let heard = heard.filter(|heard| heard["ago"].as_u64().is_some_and(|ago| ago < SILENCE));
            let before = self.view.browsers.iter().find(|browser| browser.name == name);
            Browser {
                // A browser that is closed says nothing, so then it is as it was.
                extension: match heard {
                    Some(heard) => heard["on"].as_bool(),
                    None if is_filtered && has_listened => None,
                    None => before.and_then(|before| before.extension),
                },
                is_managed: known.is_some_and(|(_, _, key)| routing.is_browser_managed(key)),
                is_protected: is_filtered
                    || known
                        .and_then(|(_, program, _)| installed(program))
                        .is_some_and(|program| platform::is_protected(&program)),
                is_filtered,
                name,
            }
        };
        self.view.browsers = names.into_iter().map(browser).collect();
    }

    fn look_at_counts(&mut self) {
        let today = today();
        if let Some(running) = &self.running {
            let status = running.local.status();
            self.blocked.record(status["blocked"].as_u64().unwrap_or(0), today);
            self.banners.record(status["banners"].as_u64().unwrap_or(0), today);
            let mut are_updating = self.view.lists.are_updating;
            for event in KEPT.take() {
                let list = || event["list"].as_str().unwrap_or_default().to_owned();
                match event["event"].as_str() {
                    Some("list not updated") => _ = self.failed_lists.insert(list()),
                    Some("lists checked") => are_updating = false,
                    // One that arrives makes up for failing before.
                    Some("lists updated") => {
                        for list in event["lists"].as_array().into_iter().flatten().filter_map(Value::as_str)
                        {
                            self.failed_lists.remove(list);
                        }
                    }
                    _ => {}
                }
            }
            self.view.lists.are_updating = are_updating;
        }
        self.look_at_lists();
        let counts = |history: &History| Counts { today: history.sum(1, today), week: history.sum(7, today) };
        (self.view.blocked, self.view.banners) = (counts(&self.blocked), counts(&self.banners));
    }

    fn look_at_lists(&mut self) {
        self.view.lists.all = List::all(&self.places.dir, &self.choices, &self.failed_lists);
    }

    fn save(&mut self) {
        self.saved_at = Instant::now();
        let now = json!({
            "blocked": self.blocked.save(), "banners": self.banners.save(), "startsAtLogin": self.login,
            "looksForUpdates": self.view.looks_for_updates, "lookedForUpdateAt": self.looked_at,
            "newer": self.view.release().map(Release::write),
        });
        // Nothing to keep until it has been turned on once.
        if now == self.saved || !self.places.dir.exists() {
            return;
        }
        // Swapped in whole, so that a crash cannot leave half of it.
        let (path, partial) =
            (self.places.dir.join(SETTINGS), self.places.dir.join(format!("{SETTINGS}.partial")));
        if fs::write(&partial, now.to_string()).and_then(|()| fs::rename(partial, path)).is_ok() {
            self.saved = now;
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{key, registry, routing::tests::take_over, trust};
    use std::sync::{Arc, Mutex};

    pub struct Setting {
        pub places: Places,
        _hive: registry::tests::Hive,
        _store: trust::tests::Test,
        _key: key::tests::Test,
        root: PathBuf,
    }

    impl Setting {
        pub fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("ad150-app-{name}-{}", std::process::id()));
            let (hive, store) = (registry::tests::Hive::new(name), trust::tests::Test::new(name));
            let key = key::tests::Test::new(name);
            let programs = root.join("programs");
            fs::create_dir_all(&programs).unwrap();
            // Lists that are not due, so that nothing is fetched.
            let lists = root.join("data/lists");
            fs::create_dir_all(&lists).unwrap();
            for list in ad150::lists::defaults() {
                fs::write(lists.join(format!("{}.txt", list.name)), "! nothing\n").unwrap();
            }
            fs::write(lists.join("own-1.txt"), "||ads.test^\n").unwrap();
            fs::write(root.join("data/lists.json"), r#"{"off": ["easylist"], "own": [{"id": "own-1"}]}"#)
                .unwrap();
            // A version that was looked for just now, for the same reason.
            fs::write(root.join("data/app.json"), json!({"lookedForUpdateAt": now()}).to_string()).unwrap();
            let places = Places {
                dir: root.join("data"),
                programs,
                registry: hive.0.clone(),
                roots: store.0.clone(),
                key: key.0.clone(),
            };
            Self { places, _hive: hive, _store: store, _key: key, root }
        }
    }

    impl Drop for Setting {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn turns_on_pauses_and_takes_everything_back() {
        let setting = Setting::new("round");
        let places = &setting.places;
        let states = Arc::new(Mutex::new(Vec::new()));
        let seen = states.clone();
        let mut blocker = Blocker::new(places.clone(), move |view: &View| {
            let mut seen = seen.lock().unwrap();
            if seen.last() != Some(&view.state) {
                seen.push(view.state.clone());
            }
        });
        blocker.open(false);
        blocker.look();
        assert_eq!(blocker.view.state, State::New);
        assert!(!places.dir.join("root.pem").exists() && !places.is_set_up());

        blocker.obey(Order::Toggle);
        blocker.look();
        assert_eq!(blocker.view.state, State::Blocking, "{:?}", blocker.view);
        assert_eq!(
            *states.lock().unwrap(),
            [State::New, State::Starting, State::Asking, State::Starting, State::Blocking]
        );
        assert!(places.is_set_up() && places.registry.starts_at_login() && blocker.view.starts_at_login);
        let on = blocker.view.lists.all.iter().filter(|list| list.is_on && list.updated.is_some());
        assert_eq!((on.count(), blocker.view.lists.all.len()), (9, 10));
        assert!(places.key.exists() && !places.dir.join("root-key.pem").exists());
        assert_eq!(places.routing().held().unwrap(), Held::Ours);
        // What a program that goes by the setting would find.
        assert!(places.routing().is_alive(Duration::from_secs(5)));
        let port = blocker.running.as_ref().unwrap().local.port();
        assert_eq!(port, places.routing().port());

        blocker.obey(Order::StartAtLogin(false));
        blocker.obey(Order::Toggle);
        assert_eq!(blocker.view.state, State::Paused);
        assert_eq!(places.routing().held().unwrap(), Held::Free);
        blocker.obey(Order::Toggle);
        assert_eq!(places.routing().held().unwrap(), Held::Ours);
        assert_eq!(blocker.running.as_ref().unwrap().local.port(), port);
        assert_eq!(blocker.view.state, State::Blocking);
        assert!(!places.registry.starts_at_login(), "the user's choice was overruled");

        blocker.obey(Order::Remove);
        assert_eq!(
            (&blocker.view.state, blocker.view.is_removed),
            (&State::New, true),
            "{:?}",
            blocker.view.problem
        );
        assert!(!places.key.exists() && !places.is_set_up());
        assert_eq!(places.routing().held().unwrap(), Held::Free);
        let mut left: Vec<_> = fs::read_dir(&places.dir)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["app.json", "lists", "lists.json"]);
        assert_eq!(fs::read_dir(places.dir.join("lists")).unwrap().count(), 1);
    }

    #[test]
    fn starts_by_itself_once_set_up_and_stops_when_the_trust_is_gone() {
        let setting = Setting::new("again");
        let places = &setting.places;
        let open = || {
            let mut blocker = Blocker::new(places.clone(), |_: &View| {});
            blocker.open(false);
            blocker
        };
        let mut first = open();
        first.turn_on();
        first.stop();
        let mut second = open();
        assert_eq!(second.view.state, State::Blocking);
        let third = open();
        assert!(
            matches!(&third.view.state, State::Failed(why) if why.contains("Another copy")),
            "{:?}",
            third.view.state
        );

        places.roots.remove().unwrap();
        second.look();
        assert_eq!(second.view.state, State::New);
        assert!(second.running.is_none());
    }

    #[test]
    fn makes_way_for_another_proxy_and_comes_back() {
        let setting = Setting::new("way");
        let routing = setting.places.routing();
        let mut blocker = Blocker::new(setting.places.clone(), |_: &View| {});
        fn is_bypassed<S: Fn(&View)>(blocker: &Blocker<S>, why: &str) -> bool {
            matches!(&blocker.view.state, State::Bypassed(says) if says.contains(why))
        }
        // Before the first time, nothing is asked of the user or set up.
        take_over(&routing, "http://vpn.test/x.pac");
        blocker.obey(Order::Toggle);
        assert!(is_bypassed(&blocker, "vpn.test") && blocker.running.is_none());
        take_over(&routing, "");
        blocker.look();
        assert!(is_bypassed(&blocker, "vpn.test"));
        blocker.obey(Order::Toggle);
        assert_eq!(blocker.view.state, State::Blocking);

        // While it is on.
        let ours = routing.held().unwrap();
        take_over(&routing, "http://vpn.test/x.pac");
        blocker.look();
        assert!(is_bypassed(&blocker, "vpn.test") && blocker.running.is_some());
        blocker.obey(Order::Toggle);
        assert!(is_bypassed(&blocker, "vpn.test"));
        take_over(&routing, "");
        blocker.look();
        assert_eq!((&blocker.view.state, routing.held().unwrap()), (&State::Blocking, ours));

        // Someone switched it off, and nothing else took its place.
        take_over(&routing, "");
        blocker.look();
        assert!(is_bypassed(&blocker, "Try Again"));
        blocker.look();
        assert_eq!(routing.held().unwrap(), Held::Free);
        blocker.obey(Order::Toggle);
        assert_eq!((&blocker.view.state, routing.held().unwrap()), (&State::Blocking, Held::Ours));

        // It starts when the other one is on, as at sign-in with a VPN.
        blocker.stop();
        take_over(&routing, "http://vpn.test/x.pac");
        let mut again = Blocker::new(setting.places.clone(), |_: &View| {});
        again.open(false);
        assert!(is_bypassed(&again, "vpn.test") && again.running.is_none());
        take_over(&routing, "");
        again.look();
        assert_eq!(again.view.state, State::Blocking);
        again.stop();
        assert_eq!(routing.held().unwrap(), Held::Free);
    }

    #[test]
    fn replaces_what_versions_before_left() {
        let setting = Setting::new("old");
        let places = &setting.places;
        // As the version before had it.
        let old = Authority::open(&places.dir).unwrap().root().to_vec();
        places.roots.trust(&old).unwrap();
        let host = r"Google\Chrome\NativeMessagingHosts\com.ad150.host";
        places.registry.set(host, "", "x").unwrap();
        fs::write(places.dir.join(HOST_MANIFEST), "{}").unwrap();
        let mut blocker = Blocker::new(places.clone(), |_: &View| {});
        blocker.open(false);
        assert_eq!(blocker.view.state, State::New);
        assert!(places.dir.join(OLD_KEY[0]).exists() && places.roots.trusts(&old).unwrap());

        blocker.obey(Order::Toggle);
        assert_eq!(blocker.view.state, State::Blocking);
        assert!(!places.dir.join(OLD_KEY[0]).exists() && !places.roots.trusts(&old).unwrap());
        assert!(!places.dir.join(HOST_MANIFEST).exists() && places.registry.get(host, "").is_none());
        assert!(places.is_set_up());
    }

    #[test]
    fn stays_off_after_failing_too_often_until_the_user_tries_again() {
        let setting = Setting::new("off");
        let mut first = Blocker::new(setting.places.clone(), |_: &View| {});
        first.turn_on();
        // As if it had crashed, with the setting still there.
        first.running.take().unwrap().stop();
        assert_eq!(setting.places.routing().held().unwrap(), Held::Ours);
        let mut again = Blocker::new(setting.places.clone(), |_: &View| {});
        again.open(true);
        assert_eq!(setting.places.routing().held().unwrap(), Held::Free);
        assert_eq!(again.view.state, State::Failed(KEEPS_FAILING.into()));
        again.obey(Order::Toggle);
        assert_eq!(again.view.state, State::Blocking);
    }

    #[test]
    fn changes_which_lists_are_in_use_without_a_restart() {
        let setting = Setting::new("lists");
        let dir = &setting.places.dir;
        let mut blocker = Blocker::new(setting.places.clone(), |_: &View| {});
        blocker.turn_on();
        blocker.obey(Order::UseList("easylist".into(), true));
        blocker.obey(Order::UseList("urlhaus".into(), false));
        let file = setting.root.join("Mine.txt");
        fs::write(&file, "||mine.test^\n").unwrap();
        blocker.obey(Order::AddListFrom(file));
        let mine = blocker.view.lists.all[1].clone();
        assert_eq!((&*mine.title, mine.is_own, mine.updated.is_some()), ("Mine", true, true));
        // What the blocker itself says it goes by.
        let in_use = |blocker: &Blocker<_>| -> Vec<String> {
            let status = blocker.running.as_ref().unwrap().local.status();
            let lists = status["lists"].as_array().unwrap().iter().filter(|list| list["on"] == true);
            lists.map(|list| list["name"].as_str().unwrap().to_owned()).collect()
        };
        assert!(in_use(&blocker).contains(&"urlhaus".into()));
        thread::sleep(SETTLED + Duration::from_millis(100));
        blocker.look();
        let now = in_use(&blocker);
        assert!(now.contains(&"easylist".into()) && now.contains(&mine.name));
        assert!(!now.contains(&"urlhaus".into()));

        blocker.obey(Order::RemoveList(mine.name.clone()));
        assert!(!choices::copy_of(dir, &mine.name).exists());
        blocker.obey(Order::AddList("no address".into()));
        assert_eq!(blocker.view.lists.problem.as_deref(), Some("That isn’t a web address."));
        blocker.stop();
        // While it is off, this only writes them down.
        blocker.obey(Order::AddList("a.test/list.txt".into()));
        assert_eq!(blocker.view.lists.problem, None);
        blocker.obey(Order::AddList("https://a.test/list.txt".into()));
        assert_eq!(blocker.view.lists.problem.as_deref(), Some("You already have that list."));
        assert_eq!(Choices::read(dir).unwrap(), blocker.choices);
        fs::write(dir.join("lists.json"), "{").unwrap();
        blocker.obey(Order::UseList("urlhaus".into(), true));
        assert!(blocker.view.lists.problem.as_ref().unwrap().contains("mistake"));
        assert_eq!(fs::read_to_string(dir.join("lists.json")).unwrap(), "{");
    }

    #[test]
    fn looks_for_a_new_version_once_a_day_unless_told_not_to() {
        let setting = Setting::new("newer");
        let mut blocker = Blocker::new(setting.places.clone(), |_: &View| {});
        blocker.view.state = State::Paused;
        assert!(!blocker.is_look_due());
        blocker.looked_at = now() - DAY;
        assert!(blocker.is_look_due());
        blocker.view.state = State::New;
        assert!(!blocker.is_look_due());
        blocker.view.state = State::Blocking;
        blocker.obey(Order::LookForUpdates(false));
        assert!(!blocker.is_look_due());
        blocker.obey(Order::LookForUpdates(true));
        blocker.hear(Err("no connection".into()));
        assert_eq!((blocker.view.update.clone(), blocker.is_look_due()), (Update::Failed, false));
        let release = |version: &str| Release {
            version: version.into(),
            download: "https://ad150.app/download/x.exe".into(),
        };
        blocker.hear(Ok(Some(release("99.0.0"))));
        assert!(!blocker.is_look_due());

        let again = |newer: &str| {
            let mut saved = blocker.saved.clone();
            saved["newer"] = release(newer).write();
            fs::write(setting.places.dir.join(SETTINGS), saved.to_string()).unwrap();
            Blocker::new(setting.places.clone(), |_: &View| {}).view.update
        };
        assert_eq!(again("99.0.0"), Update::Newer(release("99.0.0")));
        // The user has it by now.
        assert_eq!(again("0.0.1"), Update::Unknown);
    }

    #[test]
    fn keeps_counts_between_runs() {
        let setting = Setting::new("counts");
        let mut blocker = Blocker::new(setting.places.clone(), |_: &View| {});
        blocker.blocked.record(12, today());
        blocker.save();
        let mut again = Blocker::new(setting.places.clone(), |_: &View| {});
        again.look();
        assert_eq!(again.view.blocked, Counts { today: 12, week: 12 });
    }

    #[test]
    fn shows_every_change_of_a_setting() {
        let setting = Setting::new("shows");
        let shown = Arc::new(Mutex::new(Vec::new()));
        let seen = shown.clone();
        let mut blocker = Blocker::new(setting.places.clone(), move |view: &View| {
            seen.lock().unwrap().push(view.starts_at_login);
        });
        for wanted in [true, false, true] {
            blocker.obey(Order::StartAtLogin(wanted));
            assert_eq!(shown.lock().unwrap().last(), Some(&wanted));
        }
    }
}
