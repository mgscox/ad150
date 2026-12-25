use ad150::{
    authority::Authority,
    browsers::Browsers,
    callers::PairedBrowsers,
    companion, control,
    events::Events,
    filter::{Filters, List, ListKind},
    lists::{self, Https, Store, Updater},
    pins::Pins,
    platform,
    proxy::Proxy,
    resolve::{Found, Resolver},
    upstream::Upstream,
};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use serde_json::json;
use std::{collections::HashMap, error::Error, sync::Arc};
use tokio::{net::TcpListener, sync::Notify};

const USAGE: &str =
    "usage: ad150-app [--port N] [--filter-list FILE]... [--trusted-list FILE]... [--hosts-list FILE]...
                 [--log-requests] [--companion]
Without lists of its own to use, it fetches the default ones and keeps them up to date.
--companion is for the Mac app: reports totals, takes orders on standard input, and stops when that closes.
For tests: [--resolve HOST=IP:PORT[=ALIAS_OF]]... [--trust-root FILE]...";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let (mut port, mut requests, mut has_companion) = (0u16, false, false);
    let (mut lists, mut roots, mut overrides) = (Vec::new(), Vec::new(), HashMap::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(USAGE);
        match arg.as_str() {
            "--port" => port = value()?.parse()?,
            "--filter-list" | "--trusted-list" | "--hosts-list" => {
                let kind = match arg.as_str() {
                    "--trusted-list" => ListKind::Trusted,
                    "--hosts-list" => ListKind::Hosts,
                    _ => ListKind::Ordinary,
                };
                lists.push(List { text: std::fs::read_to_string(value()?)?, kind });
            }
            "--log-requests" => requests = true,
            "--companion" => has_companion = true,
            "--trust-root" => roots.push(CertificateDer::from_pem_file(value()?)?),
            "--resolve" => {
                let rule = value()?;
                let (host, address) = rule.split_once('=').ok_or(USAGE)?;
                let (address, alias_of) = match address.split_once('=') {
                    Some((address, name)) => (address, Some(name.to_owned())),
                    None => (address, None),
                };
                overrides.insert(host.to_owned(), Found { addresses: vec![address.parse()?], alias_of });
            }
            _ => return Err(USAGE.into()),
        }
    }

    let events = Events { requests };
    let dir = control::default_dir();
    // The control socket also stops a second copy from starting.
    let control = platform::listen(&dir).await?;
    let mut allowed = Browsers::built_in();
    if let Err(why) = allowed.add_from(&dir) {
        events.lifecycle(json!({"event": "browsers.json ignored", "why": why}));
    }
    let browsers = Arc::new(PairedBrowsers::new(allowed));
    let store = match lists.is_empty() {
        true => Some(Arc::new(Store::open(&dir.join("lists"), lists::defaults())?)),
        false => None,
    };
    let filters = Arc::new(Filters::new(store.as_ref().map_or(lists, |store| store.load())));
    let proxy = Arc::new(Proxy {
        filters: filters.clone(),
        authority: Authority::open(&dir)?,
        upstream: Upstream::new(roots, Pins::chrome())?,
        callers: browsers.clone(),
        resolver: Resolver { overrides },
        events,
    });
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(control::serve(control, port, browsers.clone(), filters.clone(), events));
    events.lifecycle(json!({"event": "listening", "port": port}));
    let update_lists = Arc::new(Notify::new());
    if has_companion {
        companion::obey(update_lists.clone());
        tokio::spawn(companion::report(filters.clone(), browsers, store.clone(), events));
    }
    if let Some(store) = store {
        let fetch =
            Https { resolver: Resolver::default(), upstream: Upstream::new(Vec::new(), Pins::chrome())? };
        tokio::spawn(Updater { store, fetch, filters, events }.run(update_lists));
    }
    proxy.serve(listener).await;
    Ok(())
}
