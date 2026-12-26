//! For the Mac app, which shows how the blocker is doing. Totals only: it is never told which
//! sites were visited.

use crate::{filter::Filters, lists::Store};
use serde_json::{Value, json};

/// `banners` is how many cookie banners the Safari extension says it has dealt with.
pub fn status(filters: &Filters, banners: u64, store: Option<&Store>) -> Value {
    json!({
        "event": "status",
        "blocked": filters.blocked(),
        "banners": banners,
        "lists": store.map_or_else(Vec::new, Store::dates),
    })
}
