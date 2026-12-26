//! For the Mac app, which shows how the blocker is doing. Totals only: it is never told which
//! sites were visited.

use crate::{filter::Filters, lists::Store};
use serde_json::{Value, json};

pub fn status(filters: &Filters, store: Option<&Store>) -> Value {
    json!({
        "event": "status",
        "blocked": filters.blocked(),
        "lists": store.map_or_else(Vec::new, Store::dates),
    })
}
