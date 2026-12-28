//! App side of the control link, which only this user can open.

use crate::{
    callers::PairedBrowsers,
    events::Events,
    extension::Extensions,
    filter::Filters,
    link::PROTOCOL,
    platform::{self, Listener},
};
use serde_json::{Value, json};
use std::{io, path::PathBuf, sync::Arc};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    task::JoinSet,
};

/// `AD150_DIR`, or the per-user application folder.
pub fn default_dir() -> PathBuf {
    std::env::var_os("AD150_DIR").map_or_else(|| platform::data_dir().join("ad150"), PathBuf::from)
}

/// Hangs up on everyone when it is dropped.
pub async fn serve(
    mut listener: Listener,
    port: u16,
    browsers: Arc<PairedBrowsers>,
    filters: Arc<Filters>,
    extensions: Arc<Extensions>,
    events: Events,
) {
    let mut conversations = JoinSet::new();
    loop {
        while conversations.try_join_next().is_some() {}
        let Ok(stream) = listener.accept().await else {
            tokio::task::yield_now().await;
            continue;
        };
        let (browsers, session, extensions) =
            (browsers.clone(), filters.clone().session(), extensions.clone());
        conversations.spawn(async move {
            let host = platform::peer(&stream)?;
            let pair = move || host.and_then(|host| browsers.pair(host));
            let Some(_paired) = tokio::task::spawn_blocking(pair).await? else {
                events.lifecycle(json!({"event": "pairing refused"}));
                return Ok(());
            };
            events.lifecycle(json!({"event": "paired"}));
            let hello = json!({"type": "hello", "protocol": PROTOCOL, "port": port});
            let (read, mut write) = tokio::io::split(stream);
            write.write_all(format!("{hello}\n").as_bytes()).await?;
            let mut lines = BufReader::new(read).lines();
            while let Some(line) = lines.next_line().await? {
                let mut message: Value = serde_json::from_str(&line)?;
                let reply = match message["type"].as_str() {
                    Some("ask") => {
                        let id = message["id"].take();
                        let answer = match message["ask"].as_str() {
                            // Only that there was a cookie banner, not where.
                            Some("handled") => {
                                extensions.handled();
                                json!({})
                            }
                            _ => session.answer(&message),
                        };
                        json!({"type": "answer", "id": id, "answer": answer})
                    }
                    _ => json!({"type": "pong"}),
                };
                write.write_all(format!("{reply}\n").as_bytes()).await?;
            }
            io::Result::Ok(())
        });
    }
}
