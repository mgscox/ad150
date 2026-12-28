//! What the blocker inside the full Mac app and the one inside ad150 Lite have in common: the
//! filter lists, answering the Safari extension, and telling the app how things are going.

use crate::{
    companion,
    events::{Events, Kept},
    extension::Extensions,
    filter::{Filters, Library, List, ListKind, Session},
    link::PROTOCOL,
    lists::{self, Fetch, InUse, Nudges, Store, Updater},
    platform::{self, Listener},
    safari_rules::part,
};
use serde_json::{Value, json};
use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    runtime::Runtime,
};

pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub struct Embedded {
    pub runtime: Runtime,
    pub filters: Arc<Filters>,
    pub extensions: Arc<Extensions>,
    pub events: Events,
    store: Option<Arc<Store>>,
    lists: Option<Arc<InUse>>,
    nudges: Arc<Nudges>,
}

/// Rules for the extension that blocks by itself, in the app's folder.
pub const EXTENSION_RULES: &str = "extension-rules.jsonl";

static KEPT: Kept = Kept::new();
static RUNNING: OnceLock<Embedded> = OnceLock::new();

/// Answers the Safari extension. While there is a file at `paused`, it gets nothing to do.
async fn answer(
    mut listener: Listener,
    session: Arc<Session>,
    extensions: Arc<Extensions>,
    dir: Arc<PathBuf>,
    events: Events,
) {
    loop {
        let Ok(stream) = listener.accept().await else {
            tokio::task::yield_now().await;
            continue;
        };
        let (session, extensions, dir) = (session.clone(), extensions.clone(), dir.clone());
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(stream);
            let hello = json!({"type": "hello", "protocol": PROTOCOL});
            write.write_all(format!("{hello}\n").as_bytes()).await?;
            let mut lines = BufReader::new(read).lines();
            while let Some(line) = lines.next_line().await? {
                let is_paused = dir.join("paused").exists();
                let question: Value = serde_json::from_str(&line)?;
                let answer = match question["ask"].as_str() {
                    Some("page" | "names") if !is_paused => json!(session.answer(&question)),
                    Some("handled") => {
                        extensions.handled();
                        json!({})
                    }
                    // The rest is for the extension that blocks by itself (blocking.js).
                    Some("rules") if is_paused => json!({"version": "paused", "rules": [], "next": null}),
                    Some("rules") => {
                        let from = question["from"].as_u64().unwrap_or(0) as usize;
                        json!(part(&dir.join(EXTENSION_RULES), question["have"].as_str(), from))
                    }
                    Some("blocked") => {
                        extensions.blocked_more(question["count"].as_u64().unwrap_or(0));
                        json!({})
                    }
                    Some("loaded") => {
                        events.lifecycle(match question["problem"].as_str() {
                            Some(why) => json!({"event": "rules refused", "why": why}),
                            None => json!({"event": "rules loaded"}),
                        });
                        json!({})
                    }
                    _ => Value::Null,
                };
                write
                    .write_all(format!("{}\n", json!({"type": "answer", "answer": answer})).as_bytes())
                    .await?;
            }
            std::io::Result::Ok(())
        });
    }
}

impl Embedded {
    /// Keeps its files in `dir`, and gets the lists through `fetch`. `changed` is given the lists now, and again when any changes, as
    /// `InUse::changed` says.
    /// `ours` are rules of ad150's own to add to the lists.
    pub fn start(
        dir: &Path,
        library: Library,
        ours: &'static str,
        fetch: impl Fetch,
        changed: impl Fn(Vec<List>, bool, Events) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        // A Rust program does this by itself, but the apps are Swift. Without it, macOS ends the whole
        // app when a browser closes a connection that is being written to.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
        let runtime = Runtime::new()?;
        let events = Events { requests: dir.join("log-requests").exists(), kept: Some(&KEPT) };
        let changed = move |lists, wanted_now| changed(lists, wanted_now, events);
        // Tests bring their own rules.
        let rules = dir.join("rules.txt");
        let store = match rules.exists() {
            true => None,
            false => {
                let store = Store::open(&dir.join("lists"), lists::defaults())?;
                Some(Arc::new(store.choosing(dir.join("lists.json")).with_ours(ours)))
            }
        };
        let load = || -> Result<Vec<List>> {
            Ok(match &store {
                Some(store) => store.load(),
                None => vec![
                    List { text: std::fs::read_to_string(&rules)?, kind: ListKind::Ordinary },
                    List { text: ours.to_owned(), kind: ListKind::Trusted },
                ],
            })
        };
        let is_done = changed(load()?, false);
        let filters = Arc::new(Filters::with(library, load()?));
        let extensions = Arc::new(Extensions::default());
        let control = runtime.block_on(platform::listen(dir))?;
        let session = Arc::new(filters.clone().session());
        runtime.spawn(answer(control, session, extensions.clone(), Arc::new(dir.to_owned()), events));
        let nudges = Arc::new(Nudges::default());
        let lists = store.clone().map(|store| Arc::new(InUse::new(store, filters.clone(), is_done, changed)));
        if let Some(lists) = lists.clone() {
            runtime.spawn(Updater { lists, fetch, events }.run(nudges.clone()));
        }
        Ok(Self { runtime, filters, extensions, events, store, lists, nudges })
    }

    pub fn running() -> Option<&'static Self> {
        RUNNING.get()
    }

    /// Returns 0, for the apps, if it is running.
    pub fn run(started: Result<Self>) -> i32 {
        match started {
            Ok(embedded) => RUNNING.set(embedded).map_or(1, |()| 0),
            Err(error) => {
                println!("{}", json!({"event": "not started", "why": error.to_string()}));
                1
            }
        }
    }
}

/// Writes how the blocker is doing, a JSON object to a line, and returns the length. Nothing
/// if it is not running or `room` is too small. The first line is the totals, and the rest is
/// what happened since the last time. No sites are named.
///
/// # Safety
/// `out` must have `room` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad150_report(out: *mut u8, room: usize) -> usize {
    let Some(running) = Embedded::running() else { return 0 };
    let mut lines =
        companion::status(&running.filters, &running.extensions, running.store.as_deref()).to_string();
    for event in KEPT.take() {
        lines.push('\n');
        lines.push_str(&event.to_string());
    }
    if lines.len() > room {
        return 0;
    }
    unsafe { std::ptr::copy_nonoverlapping(lines.as_ptr(), out, lines.len()) };
    lines.len()
}

/// Fetches every filter list now, whether it is due or not.
#[unsafe(no_mangle)]
pub extern "C" fn ad150_update_lists() {
    if let Some(running) = Embedded::running() {
        running.nudges.all.notify_one();
    }
}

/// Goes by the user's choice of lists, in `lists.json`, as it is now. Returns once they are in use,
/// which takes a second or so.
#[unsafe(no_mangle)]
pub extern "C" fn ad150_read_lists() {
    if let Some(running) = Embedded::running()
        && let Some(lists) = &running.lists
    {
        let _inside = running.runtime.enter();
        lists.choose();
        running.nudges.due.notify_one();
    }
}
