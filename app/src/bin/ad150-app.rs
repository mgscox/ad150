use ad150::{
    authority::Authority,
    browsers::Browsers,
    callers::PairedBrowsers,
    control,
    events::Events,
    filter::{Filters, List, ListKind},
    in_page::InPage,
    lists::{self, Https, InUse, Store, Updater},
    pins::Pins,
    platform,
    proxy::Proxy,
    resolve::{Found, Resolver},
    upstream::Upstream,
};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use serde_json::json;
use std::{collections::HashMap, error::Error, sync::Arc};
use tokio::net::TcpListener;

const USAGE: &str =
    "usage: ad150-app [--port N] [--filter-list FILE]... [--trusted-list FILE]... [--hosts-list FILE]...
                 [--log-requests]
Without lists of its own to use, it fetches the default ones and keeps them up to date.
For tests: [--resolve HOST=IP:PORT[=ALIAS_OF]]... [--trust-root FILE]...";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let (mut port, mut requests) = (0u16, false);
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

    let events = Events { requests, kept: None };
    let dir = control::default_dir();
    // The control socket also stops a second copy from starting.
    let control = platform::listen(&dir).await?;
    let mut allowed = Browsers::built_in();
    if let Err(why) = allowed.add_from(&dir) {
        events.lifecycle(json!({"event": "browsers.json ignored", "why": why}));
    }
    let browsers = Arc::new(PairedBrowsers::new(allowed));
    let (in_page, problem) = InPage::open(&dir);
    if let Some(why) = problem {
        events.lifecycle(json!({"event": "nothing is put into pages", "why": why}));
    }
    let store = match lists.is_empty() {
        true => {
            Some(Arc::new(Store::open(&dir.join("lists"), lists::defaults())?.with_ours(in_page.rules())))
        }
        false => {
            lists.push(List { text: in_page.rules().to_owned(), kind: ListKind::Trusted });
            None
        }
    };
    let filters = Arc::new(Filters::new(store.as_ref().map_or(lists, |store| store.load())));
    let proxy = Arc::new(Proxy {
        extensions: None,
        filters: filters.clone(),
        in_page,
        authority: Authority::open(&dir)?,
        upstream: Upstream::new(roots, Pins::chrome())?,
        callers: browsers.clone(),
        resolver: Resolver { overrides },
        events,
    });
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(control::serve(control, port, browsers, filters.clone(), events));
    events.lifecycle(json!({"event": "listening", "port": port}));
    if let Some(store) = store {
        let fetch =
            Https { resolver: Resolver::default(), upstream: Upstream::new(Vec::new(), Pins::chrome())? };
        tokio::spawn(
            Updater { lists: Arc::new(InUse::new(store, filters, true, |_, _| true)), fetch, events }
                .run(Arc::default()),
        );
    }
    proxy.serve(listener).await;
    Ok(())
}
