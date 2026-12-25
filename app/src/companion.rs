//! For the Mac app, which starts this program and shows how it is doing. Totals only: it
//! is never told which sites were visited.

use crate::{callers::PairedBrowsers, events::Events, filter::Filters, lists::Store};
use serde_json::{Value, json};
use std::{io::BufRead, sync::Arc, time::Duration};
use tokio::{sync::Notify, time::sleep};

const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Reports each change on standard output.
pub async fn report(
    filters: Arc<Filters>,
    browsers: Arc<PairedBrowsers>,
    store: Option<Arc<Store>>,
    events: Events,
) {
    let mut reported = Value::Null;
    loop {
        let status = json!({
            "event": "status",
            "blocked": filters.blocked(),
            "browsers": browsers.count(),
            "lists": store.as_ref().map_or_else(Vec::new, |store| store.dates()),
        });
        if status != reported {
            events.lifecycle(status.clone());
            reported = status;
        }
        sleep(LOOK_EVERY).await;
    }
}

/// Takes orders on standard input. It closes when the Mac app goes, however that
/// happens, and there is then nobody left to stop this program.
pub fn obey(update_lists: Arc<Notify>) {
    std::thread::spawn(move || {
        for order in std::io::stdin().lock().lines().map_while(Result::ok) {
            if order == "update lists" {
                update_lists.notify_one();
            }
        }
        std::process::exit(0);
    });
}
