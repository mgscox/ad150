use ad150::{
    control,
    events::Events,
    filter::{List, ListKind},
    local::{Local, Options},
    resolve::Found,
};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use std::error::Error;

const USAGE: &str =
    "usage: ad150-app [--port N] [--filter-list FILE]... [--trusted-list FILE]... [--hosts-list FILE]...
                 [--log-requests]
Without lists of its own to use, it fetches the default ones and keeps them up to date.
For tests: [--resolve HOST=IP:PORT[=ALIAS_OF]]... [--trust-root FILE]...
On Windows also [--every-program], to be the proxy of whatever is sent here, as the Windows app is.";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let (mut options, mut requests) = (Options::default(), false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(USAGE);
        match arg.as_str() {
            "--port" => options.port = value()?.parse()?,
            "--filter-list" | "--trusted-list" | "--hosts-list" => {
                let kind = match arg.as_str() {
                    "--trusted-list" => ListKind::Trusted,
                    "--hosts-list" => ListKind::Hosts,
                    _ => ListKind::Ordinary,
                };
                options.lists.push(List { text: std::fs::read_to_string(value()?)?, kind });
            }
            "--log-requests" => requests = true,
            #[cfg(windows)]
            "--every-program" => options.serves = ad150::local::Serves::All,
            "--trust-root" => options.trust_roots.push(CertificateDer::from_pem_file(value()?)?),
            "--resolve" => {
                let rule = value()?;
                let (host, address) = rule.split_once('=').ok_or(USAGE)?;
                let (address, alias_of) = match address.split_once('=') {
                    Some((address, name)) => (address, Some(name.to_owned())),
                    None => (address, None),
                };
                options
                    .overrides
                    .insert(host.to_owned(), Found { addresses: vec![address.parse()?], alias_of });
            }
            _ => return Err(USAGE.into()),
        }
    }

    let dir = control::default_dir();
    let running = std::sync::Arc::new(Local::start(&dir, options, Events { requests, kept: None }).await?);
    // For the window, which is another program.
    #[cfg(target_os = "linux")]
    if let Err(why) = ad150::desk::serve(&dir, running.clone()).await {
        eprintln!("ad150's window cannot reach it: {why}");
    }
    let _running = running;
    std::future::pending().await
}
