//! The blocker inside ad150 Lite, for the App Store. It sees no connections and decrypts nothing:
//! it keeps the lists, writes Safari's rules from them, and answers the Safari extension.

use crate::{
    embedded::{EXTENSION_RULES, Embedded},
    filter::Library,
    lists::{Fetch, SIZE_LIMIT},
    safari_rules,
};
use serde_json::json;
use std::{
    error::Error,
    ffi::{CStr, CString, c_char, c_int},
    path::PathBuf,
};

/// Gets what is at `address` over HTTPS, writing at most `room` bytes. Returns how many, or 0.
type FetchWith = extern "C" fn(address: *const c_char, out: *mut u8, room: usize) -> usize;

/// Lets the app do the fetching, with macOS's own encryption. Having none of its own keeps ad150 Lite
/// out of the export rules for apps that bring some.
struct ByApp(FetchWith);

impl Fetch for ByApp {
    async fn fetch(&self, address: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
        let (fetch, address) = (self.0, CString::new(address)?);
        let list = tokio::task::spawn_blocking(move || {
            let mut list = vec![0; SIZE_LIMIT];
            let length = fetch(address.as_ptr(), list.as_mut_ptr(), list.len());
            list.truncate(length);
            list
        });
        match list.await? {
            list if list.is_empty() => Err("it could not be fetched".into()),
            list => Ok(String::from_utf8(list)?),
        }
    }
}

/// Starts it, with its files in `dir`. Returns 0 if it is running.
///
/// # Safety
/// `dir` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad150_lite_start(dir: *const c_char, fetch: FetchWith) -> c_int {
    let dir = PathBuf::from(unsafe { CStr::from_ptr(dir) }.to_string_lossy().into_owned());
    if Embedded::running().is_some() {
        return 0;
    }
    let path = dir.join(EXTENSION_RULES);
    Embedded::run(Embedded::start(&dir, Library::Ours, "", ByApp(fetch), move |lists, wanted_now, events| {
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
