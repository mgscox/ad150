//! The blocker as a proxy on this machine. `ad150-app` is this and nothing else, for the browsers whose
//! extension has a messaging host. The Windows app has it inside, as the proxy of the whole PC.

#[cfg(windows)]
use crate::callers::AnyProgram;
use crate::{
    authority::{Authority, RootKey},
    browsers::Browsers,
    callers::{Callers, PairedBrowsers},
    companion, control,
    events::Events,
    extension::Extensions,
    filter::{Filters, List, ListKind},
    in_page::InPage,
    lists::{self, Https, InUse, Nudges, Store, Updater},
    pac::Pac,
    pins::Pins,
    platform,
    proxy::Proxy,
    resolve::{Found, Resolver},
    upstream::{Upstream, follow_revocations},
};
use rustls_pki_types::CertificateDer;
use serde_json::{Value, json};
use std::{collections::HashMap, error::Error, io, path::Path, sync::Arc};
use tokio::net::TcpListener;

/// Whose connections it takes.
#[derive(Clone, Copy, Default)]
pub enum Serves {
    /// Browsers whose extension has started a messaging host.
    #[default]
    Paired,
    /// Every program on this PC, which Windows' proxy setting has go by the proxy's script. Only the
    /// browsers it knows are decrypted.
    #[cfg(windows)]
    All,
}

#[derive(Default)]
pub struct Options {
    /// Any that is free, if 0. One near it if it is taken, for `Serves::All`.
    pub port: u16,
    pub serves: Serves,
    /// Lists to use instead of the default ones, which are then not fetched either.
    pub lists: Vec<List>,
    /// The root's key, if it is not to be a file in the app's folder.
    pub key: Option<RootKey>,
    /// For tests.
    pub trust_roots: Vec<CertificateDer<'static>>,
    pub overrides: HashMap<String, Found>,
}

/// Runs for as long as the runtime it was started in.
pub struct Local {
    filters: Arc<Filters>,
    #[cfg(windows)]
    programs: Option<Arc<AnyProgram>>,
    port: u16,
    paired: Option<Arc<PairedBrowsers>>,
    extensions: Arc<Extensions>,
    store: Option<Arc<Store>>,
    in_use: Option<Arc<InUse>>,
    nudges: Arc<Nudges>,
}

impl Local {
    /// Keeps its files in `dir`. Fails if another copy is using it.
    pub async fn start(
        dir: &Path,
        mut options: Options,
        events: Events,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let mut allowed = Browsers::built_in();
        if let Err(why) = allowed.add_from(dir) {
            events.lifecycle(json!({"event": "browsers.json ignored", "why": why}));
        }
        platform::create_private_dir(dir)?;
        let extensions = Arc::new(Extensions::default());
        let (in_page, problem) = InPage::open(dir);
        if let Some(why) = problem {
            events.lifecycle(json!({"event": "nothing is put into pages", "why": why}));
        }
        let store = match options.lists.is_empty() {
            true => {
                let store = Store::open(&dir.join("lists"), lists::defaults())?;
                Some(Arc::new(store.choosing(dir.join("lists.json")).with_ours(in_page.rules())))
            }
            false => {
                options.lists.push(List { text: in_page.rules().to_owned(), kind: ListKind::Trusted });
                None
            }
        };
        let filters = Arc::new(Filters::new(store.as_ref().map_or(options.lists, |store| store.load())));
        // The control link also stops a second copy from starting. Not before the lists are read, which
        // takes a while: a messaging host that gets no answer takes this for frozen, and ends it.
        let link = platform::listen(dir).await?;
        let authority = match options.key {
            Some(key) => Authority::with_key(dir, key)?,
            None => Authority::open(dir)?,
        };
        let serves_all = match options.serves {
            Serves::Paired => false,
            #[cfg(windows)]
            Serves::All => true,
        };
        let listener = match serves_all {
            true => listen_near(options.port).await?,
            false => TcpListener::bind(("127.0.0.1", options.port)).await?,
        };
        let port = listener.local_addr()?.port();
        let callers: Arc<dyn Callers>;
        #[cfg(windows)]
        let mut programs = None;
        let paired;
        match options.serves {
            Serves::Paired => {
                let browsers = Arc::new(PairedBrowsers::new(allowed));
                callers = browsers.clone();
                paired = Some(browsers.clone());
                tokio::spawn(control::serve(
                    link,
                    port,
                    browsers,
                    filters.clone(),
                    extensions.clone(),
                    events,
                ));
            }
            #[cfg(windows)]
            Serves::All => {
                let all = Arc::new(AnyProgram::new(allowed));
                callers = all.clone();
                programs = Some(all);
                paired = None;
                tokio::spawn(turn_away(link));
            }
        }
        let proxy = Arc::new(Proxy {
            extensions: serves_all.then(|| extensions.clone()),
            pac: serves_all.then(|| Pac::new(port)),
            filters: filters.clone(),
            in_page,
            authority,
            upstream: Upstream::new(options.trust_roots, Pins::chrome())?,
            callers,
            resolver: Resolver { overrides: options.overrides },
            events,
        });
        events.lifecycle(json!({"event": "listening", "port": port}));
        let revocations = tokio::spawn(follow_revocations(events));
        let nudges = Arc::new(Nudges::default());
        let in_use =
            store.clone().map(|store| Arc::new(InUse::new(store, filters.clone(), true, |_, _| true)));
        if let Some(lists) = in_use.clone() {
            let fetch =
                Https { resolver: Resolver::default(), upstream: Upstream::new(Vec::new(), Pins::chrome())? };
            let (updater, nudges) = (Updater { lists, fetch, events }, nudges.clone());
            tokio::spawn(async move {
                let _ = revocations.await;
                updater.run(nudges).await;
            });
        }
        tokio::spawn(proxy.serve(listener));
        Ok(Self {
            filters,
            #[cfg(windows)]
            programs,
            port,
            paired,
            extensions,
            store,
            in_use,
            nudges,
        })
    }

    /// How it is doing, in totals. It never names sites.
    pub fn status(&self) -> Value {
        companion::status(&self.filters, &self.extensions, self.store.as_deref())
    }

    /// Where the proxy is.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The names of the browsers that it filters now.
    #[cfg(windows)]
    pub fn browsers(&self) -> Vec<String> {
        self.programs.as_ref().map(|programs| programs.browsers(self.port)).unwrap_or_default()
    }

    /// The names of the browsers whose extension has it as their proxy now.
    pub fn paired(&self) -> Vec<String> {
        self.paired.as_ref().map(|paired| paired.names()).unwrap_or_default()
    }

    /// Fetches every filter list now, whether it is due or not.
    pub fn update_lists(&self) {
        self.nudges.all.notify_one();
    }

    /// Goes by the user's choice of lists as it is now, and fetches any that are new. Takes a second or so.
    pub fn choose_lists(&self) {
        if let Some(lists) = &self.in_use {
            lists.choose();
            self.nudges.due.notify_one();
        }
    }
}

/// One of the next few, if this port is taken, and otherwise any.
async fn listen_near(port: u16) -> io::Result<TcpListener> {
    for near in port..port.saturating_add(20) {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", near)).await {
            return Ok(listener);
        }
    }
    TcpListener::bind(("127.0.0.1", 0)).await
}

/// Hangs up on every messaging host. An older version may have left one running, and it would end an
/// app that lets it wait for a word.
#[cfg(windows)]
async fn turn_away(mut link: platform::Listener) {
    loop {
        if link.accept().await.is_err() {
            tokio::task::yield_now().await;
        }
    }
}
