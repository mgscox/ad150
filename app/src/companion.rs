//! For the Mac and Windows apps, which show how the blocker is doing. Totals only: it is never told which
//! sites were visited.

use crate::{extension::Extensions, filter::Filters, lists::Store};
use serde_json::{Value, json};

pub fn status(filters: &Filters, extensions: &Extensions, store: Option<&Store>) -> Value {
    json!({
        "event": "status",
        "blocked": filters.blocked() + extensions.blocked(),
        "banners": extensions.banners(),
        "extensions": extensions.browsers(),
        "lists": store.map_or_else(Vec::new, Store::dates),
    })
}
