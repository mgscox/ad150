//! The blocker inside ad150 Lite, for the App Store. It sees no connections and decrypts nothing:
//! it keeps the lists, writes Safari's rules from them, and answers the Safari extension.

use crate::{
    embedded::{EXTENSION_RULES, Embedded},
    filter::Library,
    safari_rules,
};
use serde_json::json;
use std::{
    ffi::{CStr, c_char, c_int},
    path::PathBuf,
};

/// Starts it, with its files in `dir`. Returns 0 if it is running.
///
/// # Safety
/// `dir` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad150_lite_start(dir: *const c_char) -> c_int {
    let dir = PathBuf::from(unsafe { CStr::from_ptr(dir) }.to_string_lossy().into_owned());
    if Embedded::running().is_some() {
        return 0;
    }
    let path = dir.join(EXTENSION_RULES);
    Embedded::run(Embedded::start(&dir, Library::Ours, move |lists, wanted_now, events| {
        match safari_rules::write(lists, &path, wanted_now) {
            Ok(Some(dropped)) => {
                events.lifecycle(json!({"event": "rules left out", "count": dropped}));
                true
            }
            Ok(None) => false,
            Err(error) => {
                println!("Safari's rules were not written: {error}");
                false
            }
        }
    }))
}
