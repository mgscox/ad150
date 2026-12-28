//! Decides which requests to block. The only module that knows the engine.

use crate::{directives::applicable, http::normalise};
use adblock::{
    Engine,
    lists::{FilterFormat, FilterSet, ParseOptions},
    request::Request,
    resources::{MimeType, PermissionMask, Resource, ResourceType},
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use hyper::{
    HeaderMap, Uri,
    header::{self, HeaderValue},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

/// Lets a list use the scripts that can do real harm in the wrong hands.
const TRUSTED: PermissionMask = PermissionMask::from_bits(1);
/// Chrome refuses responses with more than 256 KB of headers.
const SCRIPTS_LIMIT: usize = 100 * 1024;
/// Sites to keep a block count for. In memory only, and never logged.
const COUNTED_SITES: usize = 1000;

#[derive(Clone, Copy, PartialEq)]
pub enum ListKind {
    Ordinary,
    /// May use the scripts that others may not.
    Trusted,
    /// One host a line, as in /etc/hosts.
    Hosts,
}

pub struct List {
    pub text: String,
    pub kind: ListKind,
}

/// Whose scripts the extension carries, for the lists to call by name.
#[derive(Clone, Copy, PartialEq)]
pub enum Library {
    /// All of uBlock Origin's. The names for a page go in a header of its response.
    Ublock,
    /// Our own, for ad150 Lite, which has no response to put a header in. The extension is told
    /// when it asks about the page.
    Ours,
}

impl Library {
    fn table(self) -> Vec<Value> {
        serde_json::from_str(match self {
            Library::Ublock => include_str!("../data/scriptlets.json"),
            Library::Ours => include_str!("../data/lite-scripts.json"),
        })
        .expect("the table is well formed")
    }
}

/// Everything made from the lists, replaced as one when they change.
struct Rules {
    engine: Engine,
    /// Pages where servers behind another name are left alone (`$cname`).
    aliases_allowed: Engine,
    /// The names of the scripts. The scripts themselves are in the extension.
    scripts: Vec<String>,
}

pub struct Filters {
    library: Library,
    rules: RwLock<Arc<Rules>>,
    /// By browser session. A request does not say which browser it came from, so
    /// whatever one of them lets through, all do.
    settings: RwLock<HashMap<u64, Settings>>,
    next_session: AtomicU64,
    counts: Mutex<HashMap<String, u64>>,
    /// Every request blocked since the start, whatever the site.
    blocked: AtomicU64,
}

struct Settings {
    /// Sites to leave alone.
    off: HashSet<String>,
    block_reports: bool,
}

/// One browser's settings. They lapse when it goes.
pub struct Session {
    filters: Arc<Filters>,
    id: u64,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.filters.settings.write().unwrap().remove(&self.id);
    }
}

pub(crate) fn text<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or("")
}

/// What the page wants the response for, in the engine's vocabulary.
pub(crate) fn kind(headers: &HeaderMap) -> &'static str {
    if headers.contains_key("ping-to") {
        return "ping";
    }
    match text(headers, "sec-fetch-dest") {
        "document" => "document",
        "iframe" | "frame" | "fencedframe" => "subdocument",
        "image" => "image",
        "script" | "worker" | "sharedworker" | "serviceworker" | "audioworklet" | "paintworklet" => "script",
        "style" | "xslt" => "stylesheet",
        "font" => "font",
        "audio" | "video" | "track" => "media",
        "object" | "embed" => "object",
        "websocket" => "websocket",
        "empty" => "xmlhttprequest",
        // Chrome leaves these headers out on plain HTTP.
        _ if text(headers, "upgrade").eq_ignore_ascii_case("websocket") => "websocket",
        _ => match text(headers, header::ACCEPT.as_str()) {
            accept if accept.starts_with("text/html") => "document",
            accept if accept.starts_with("image/") => "image",
            accept if accept.starts_with("text/css") => "stylesheet",
            _ => "other",
        },
    }
}

/// What a request may be, in the engine's vocabulary.
///
/// Browsers do not say that a request is a beacon, but over HTTP/2 they give them a
/// priority of their own. Without that, data whose sender cannot read the reply is
/// most likely one, and rules for ordinary requests count too.
fn kinds(method: &str, headers: &HeaderMap) -> Vec<&'static str> {
    let kind = kind(headers);
    // Chrome asks permission first (OPTIONS) for some.
    if kind != "xmlhttprequest" || !matches!(method, "POST" | "OPTIONS") {
        return vec![kind];
    }
    match text(headers, "priority").split(',').next().unwrap_or("").trim() {
        "u=4" | "u=7" => vec!["ping"], // Chrome, then Safari.
        "" if text(headers, "sec-fetch-mode") == "no-cors" => vec![kind, "ping"],
        _ => vec![kind],
    }
}

/// Reports Chrome sends by itself, telling a site what went wrong on a page. It
/// labels the older kind. The newer kind has no label, unlike anything a page sends.
fn is_report(headers: &HeaderMap) -> bool {
    match text(headers, "sec-fetch-dest") {
        "report" => true,
        "" => text(headers, "content-type").starts_with("application/reports+json"),
        _ => false,
    }
}

/// The page that asked, as far as the headers say. Empty means "some other site".
fn source<'a>(url: &'a str, headers: &'a HeaderMap) -> &'a str {
    for name in ["referer", "origin"] {
        let value = text(headers, name);
        if !value.is_empty() && value != "null" {
            return value;
        }
    }
    match text(headers, "sec-fetch-site") {
        "cross-site" => "",
        _ => url,
    }
}

pub(crate) fn host_of(url: &str) -> Option<String> {
    Some(normalise(url.parse::<Uri>().ok()?.host()?))
}

pub(crate) fn within(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

const SERVER_TIMING: &str = "server-timing";

/// Takes out what a site sends in the header that `attach_scripts` uses, if it poses as ours.
pub(crate) fn drop_posing(response: &mut HeaderMap) {
    let posing = |value: &HeaderValue| value.as_bytes().windows(5).any(|part| part == b"ad150");
    let theirs: Vec<_> =
        response.get_all(SERVER_TIMING).iter().filter(|value| !posing(value)).cloned().collect();
    response.remove(SERVER_TIMING);
    for value in theirs {
        response.append(SERVER_TIMING, value);
    }
}

impl Rules {
    fn new(library: Library, lists: impl IntoIterator<Item = List>) -> Self {
        let mut set = FilterSet::new(false);
        let mut allowed = String::new();
        for List { text, kind } in lists {
            let permissions = if kind == ListKind::Trusted { TRUSTED } else { PermissionMask::default() };
            let format = if kind == ListKind::Hosts { FilterFormat::Hosts } else { FilterFormat::Standard };
            let text = applicable(&text);
            // The engine does not know this option. Turned round, the rules match
            // the pages they are for.
            for site in text.lines().filter_map(|line| line.strip_prefix("@@")?.strip_suffix("$cname")) {
                allowed.push_str(site);
                allowed.push('\n');
            }
            set.add_filter_list(text, ParseOptions { permissions, format, ..Default::default() });
        }
        let mut engine = Engine::new_with_filter_set(set);
        let mut set = FilterSet::new(false);
        set.add_filter_list(allowed, ParseOptions::default());
        let aliases_allowed = Engine::new_with_filter_set(set);

        // The engine expects to hold the scripts and to write out calls to them.
        // It gets empty functions with telling names, so that the calls can be
        // turned back into a name and arguments for the extension.
        let table = library.table();
        let name = |script: &Value| script["name"].as_str().unwrap().to_owned();
        engine.use_resources(table.iter().enumerate().map(|(index, script)| Resource {
            name: name(script),
            aliases: serde_json::from_value(script["aliases"].clone()).unwrap(),
            kind: ResourceType::Mime(MimeType::ApplicationJavascript),
            content: BASE64_STANDARD.encode(format!("function s{index}() {{}}")),
            dependencies: Vec::new(),
            permission: if script["trusted"] == true { TRUSTED } else { PermissionMask::default() },
        }));
        Self { engine, aliases_allowed, scripts: table.iter().map(name).collect() }
    }

    /// Which scripts to run with which arguments, from the calls that the engine writes.
    fn calls(&self, written: &str) -> Vec<Value> {
        let call = |line: &str| {
            let (index, arguments) = line.strip_prefix('s')?.strip_suffix(')')?.split_once('(')?;
            let mut call = vec![json!(self.scripts.get(index.parse::<usize>().ok()?)?)];
            call.extend(serde_json::from_str::<Vec<Value>>(&format!("[{arguments}]")).ok()?);
            Some(Value::from(call))
        };
        written.lines().filter_map(call).collect()
    }
}

impl Filters {
    pub fn new(lists: impl IntoIterator<Item = List>) -> Self {
        Self::with(Library::Ublock, lists)
    }

    pub fn with(library: Library, lists: impl IntoIterator<Item = List>) -> Self {
        Self {
            library,
            rules: RwLock::new(Arc::new(Rules::new(library, lists))),
            settings: RwLock::default(),
            next_session: AtomicU64::new(0),
            counts: Mutex::default(),
            blocked: AtomicU64::default(),
        }
    }

    /// Swaps in other lists. Until they are ready, requests are held to the old ones.
    pub fn replace(&self, lists: impl IntoIterator<Item = List>) {
        let rules = Arc::new(Rules::new(self.library, lists));
        *self.rules.write().unwrap() = rules;
    }

    fn rules(&self) -> Arc<Rules> {
        self.rules.read().unwrap().clone()
    }

    pub fn blocked(&self) -> u64 {
        self.blocked.load(Relaxed)
    }

    pub fn session(self: Arc<Self>) -> Session {
        Session { id: self.next_session.fetch_add(1, Relaxed), filters: self }
    }

    fn is_off(&self, host: &str) -> bool {
        self.settings.read().unwrap().values().flat_map(|browser| &browser.off).any(|site| within(host, site))
    }

    fn blocks_reports(&self) -> bool {
        self.settings.read().unwrap().values().all(|browser| browser.block_reports)
    }

    /// What the rules say: block, leave alone, or nothing.
    fn verdict(&self, method: &str, url: &str, source: &str, kinds: &[&str]) -> Option<bool> {
        let rules = self.rules();
        // An address the engine cannot read matches no rule.
        let results = kinds
            .iter()
            .filter_map(|kind| Request::new(url, source, kind, method).ok())
            .map(|request| rules.engine.check_network_request(&request));
        let (mut block, mut allow) = (false, false);
        for result in results {
            block |= result.should_block();
            allow |= result.exception.is_some();
        }
        (block || allow).then_some(!allow)
    }

    /// Whether the server behind another name is one to block. Names on the same
    /// domain hide nothing, and neither does the page's own.
    fn blocks_alias(&self, method: &str, url: &str, alias_of: &str, source: &str, kinds: &[&str]) -> bool {
        let Some((scheme, host)) = url.split_once("://").map(|(scheme, _)| scheme).zip(host_of(url)) else {
            return false;
        };
        let page = host_of(source).unwrap_or_default();
        let allowed = Request::new(&format!("https://{page}/"), "", "other", "GET")
            .is_ok_and(|page| self.rules().aliases_allowed.check_network_request(&page).should_block());
        // Many sites share one server, so the path says nothing about whose it is.
        let real = format!("{scheme}://{alias_of}/");
        let elsewhere = Request::new(&real, &format!("https://{host}/"), "other", method)
            .is_ok_and(|request| request.is_third_party);
        host != page && !allowed && elsewhere && self.verdict(method, &real, source, kinds) == Some(true)
    }

    /// `alias_of` is the server's own name, when the address uses another.
    pub fn blocks(&self, method: &str, url: &str, headers: &HeaderMap, alias_of: Option<&str>) -> bool {
        let kinds = kinds(method, headers);
        // The engine would refuse whole pages on listed hosts. Without a page to
        // explain that and offer a way past, the user would just see an error.
        if kinds == ["document"] {
            return false;
        }
        let source = source(url, headers);
        let page = host_of(source).unwrap_or_default();
        if self.is_off(&page) {
            return false;
        }
        let blocked = is_report(headers) && self.blocks_reports()
            || self.verdict(method, url, source, &kinds).unwrap_or_else(|| {
                alias_of.is_some_and(|alias_of| self.blocks_alias(method, url, alias_of, source, &kinds))
            });
        if blocked {
            self.blocked.fetch_add(1, Relaxed);
            let mut counts = self.counts.lock().unwrap();
            if counts.len() >= COUNTED_SITES && !counts.contains_key(&page) {
                counts.clear();
            }
            *counts.entry(page).or_default() += 1;
        }
        blocked
    }

    /// Tells the extension which scripts to run in a page, in a header it can read
    /// before the page starts. The site's own entries stay, except any posing as ours.
    /// Where they are `in_page` already, only frames without an address of their own still need them.
    pub fn attach_scripts(&self, url: &str, request: &HeaderMap, response: &mut HeaderMap, in_page: bool) {
        let ours = self.scripts(url, request, response, in_page);
        drop_posing(response);
        let theirs: Vec<_> = response.get_all(SERVER_TIMING).iter().cloned().collect();
        response.remove(SERVER_TIMING);
        for value in ours.into_iter().chain(theirs) {
            response.append(SERVER_TIMING, value);
        }
    }

    /// Which scripts the rules want run in a page, each with its arguments. None where ad150 is
    /// switched off.
    pub(crate) fn calls(&self, url: &str, request: &HeaderMap) -> Vec<Value> {
        let page = host_of(url);
        if page.is_none_or(|page| self.is_off(&page))
            || self.is_off(&host_of(source(url, request)).unwrap_or_default())
        {
            return Vec::new();
        }
        let rules = self.rules();
        rules.calls(&rules.engine.url_cosmetic_resources(url).injected_script)
    }

    /// Only responses that are pages get any.
    fn scripts(
        &self,
        url: &str,
        request: &HeaderMap,
        response: &HeaderMap,
        in_page: bool,
    ) -> Option<HeaderValue> {
        let is_page = matches!(kind(request), "document" | "subdocument")
            && matches!(
                text(response, "content-type").split(';').next()?.trim(),
                "text/html" | "application/xhtml+xml"
            );
        let calls = if is_page { self.calls(url, request) } else { Vec::new() };
        if calls.is_empty() {
            return None;
        }
        let encoded = BASE64_STANDARD.encode(Value::from(calls).to_string());
        if encoded.len() > SCRIPTS_LIMIT {
            return None;
        }
        // tools/build-scriptlets.mjs has the reader of both names.
        let name = if in_page { "ad150-done" } else { "ad150" };
        HeaderValue::try_from(format!("{name};desc=\"{encoded}\"")).ok()
    }
}

impl Session {
    /// Answers one question from the extension.
    pub fn answer(&self, question: &Value) -> Value {
        let strings = |name: &str| -> Vec<&str> {
            question[name].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
        };
        let filters = &self.filters;
        match question["ask"].as_str() {
            // What to hide on a page, before looking at what is on it.
            Some("page") => {
                let url = question["url"].as_str().unwrap_or("");
                let rules = filters.rules();
                let found = rules.engine.url_cosmetic_resources(url);
                let mut answer = json!({
                    "hide": found.hide_selectors,
                    "procedural": found.procedural_actions,
                    "exceptions": found.exceptions,
                    "generic": !found.generichide,
                });
                if filters.library == Library::Ours {
                    answer["scripts"] = rules.calls(&found.injected_script).into();
                }
                answer
            }
            // Which of the class names and ids on a page belong to ads.
            Some("names") => {
                let exceptions = strings("exceptions").into_iter().map(str::to_owned).collect();
                let hide = filters.rules().engine.hidden_class_id_selectors(
                    strings("classes"),
                    strings("ids"),
                    &exceptions,
                );
                json!({ "hide": hide })
            }
            Some("settings") => {
                let sites = strings("off").into_iter().map(normalise).filter(|site| !site.is_empty());
                let settings =
                    Settings { off: sites.collect(), block_reports: question["blockReports"] != false };
                filters.settings.write().unwrap().insert(self.id, settings);
                json!({})
            }
            Some("count") => {
                let site = normalise(question["site"].as_str().unwrap_or(""));
                let counts = filters.counts.lock().unwrap();
                let blocked: u64 =
                    counts.iter().filter(|(host, _)| within(host, &site)).map(|(_, count)| count).sum();
                json!({ "blocked": blocked })
            }
            _ => json!({"error": "unknown question"}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        pairs.iter().map(|(name, value)| (name.parse().unwrap(), value.parse().unwrap())).collect()
    }

    fn filters(rules: &str) -> Filters {
        Filters::new([List { text: rules.to_owned(), kind: ListKind::Ordinary }])
    }

    #[test]
    fn matches_on_the_path_and_honours_exceptions() {
        let filters = filters("/banner/*/img^\n||ads.test^\n@@||ads.test/ok.js");
        let none = headers(&[]);
        assert!(filters.blocks("GET", "https://a.test/banner/1/img", &none, None));
        assert!(!filters.blocks("GET", "https://a.test/article", &none, None));
        assert!(filters.blocks("GET", "https://x.ads.test/a.js", &none, None));
        assert!(!filters.blocks("GET", "https://ads.test/ok.js", &none, None));
        assert!(!filters.blocks("GET", "https://notads.test/", &none, None));
    }

    #[test]
    fn rebuilds_type_and_origin_from_headers() {
        let filters = filters("||cdn.test/x$script,third-party\n||cdn.test/y$domain=news.test");
        let script = |site, referer| {
            headers(&[("sec-fetch-dest", "script"), ("sec-fetch-site", site), ("referer", referer)])
        };
        assert!(filters.blocks(
            "GET",
            "https://cdn.test/x",
            &script("cross-site", "https://news.test/"),
            None
        ));
        assert!(!filters.blocks(
            "GET",
            "https://cdn.test/x",
            &script("same-origin", "https://cdn.test/"),
            None
        ));
        assert!(!filters.blocks(
            "GET",
            "https://cdn.test/x",
            &headers(&[("sec-fetch-dest", "image"), ("sec-fetch-site", "cross-site")]),
            None
        ));
        // No referrer, but Chrome still says the request crossed sites.
        assert!(filters.blocks(
            "GET",
            "https://cdn.test/x",
            &headers(&[("sec-fetch-dest", "script"), ("sec-fetch-site", "cross-site")]),
            None
        ));
        assert!(filters.blocks(
            "GET",
            "https://cdn.test/y",
            &script("cross-site", "https://news.test/"),
            None
        ));
        assert!(!filters.blocks(
            "GET",
            "https://cdn.test/y",
            &script("cross-site", "https://other.test/"),
            None
        ));
    }

    #[test]
    fn leaves_pages_the_user_opens_alone() {
        let filters = filters("||ads.test^");
        let page = headers(&[("sec-fetch-dest", "document"), ("sec-fetch-site", "none")]);
        assert!(!filters.blocks("GET", "https://ads.test/", &page, None));
    }

    fn scripts(filters: &Filters, url: &str) -> Value {
        let page = headers(&[("sec-fetch-dest", "document")]);
        let html = headers(&[("content-type", "text/html; charset=utf-8")]);
        let Some(header) = filters.scripts(url, &page, &html, false) else { return Value::Null };
        let encoded =
            header.to_str().unwrap().strip_prefix("ad150;desc=\"").unwrap().strip_suffix('"').unwrap();
        serde_json::from_slice(&BASE64_STANDARD.decode(encoded).unwrap()).unwrap()
    }

    #[test]
    fn names_the_scripts_for_a_page_with_their_arguments() {
        let filters = filters(r#"site.test##+js(set, a.b, "x\"y, é")"#);
        assert_eq!(
            scripts(&filters, "https://www.site.test/"),
            json!([["set-constant.js", "a.b", "x\\\"y, é"]])
        );
        assert_eq!(scripts(&filters, "https://other.test/"), Value::Null);
        let image = headers(&[("sec-fetch-dest", "image")]);
        assert!(
            filters
                .scripts("https://site.test/", &image, &headers(&[("content-type", "text/html")]), false)
                .is_none()
        );
    }

    #[test]
    fn a_site_cannot_pose_as_the_app() {
        let filters = filters("site.test##+js(set, a, 1)");
        let request = headers(&[("sec-fetch-dest", "document")]);
        for (url, entries) in [("https://site.test/", 2), ("https://other.test/", 1)] {
            let mut response =
                headers(&[("content-type", "text/html"), ("server-timing", "ad150;desc=\"W10=\"")]);
            response.append("server-timing", HeaderValue::from_static("db;dur=5"));
            filters.attach_scripts(url, &request, &mut response, false);
            let values: Vec<_> = response.get_all("server-timing").iter().collect();
            assert_eq!(values.len(), entries, "{url}");
            assert_eq!(values[entries - 1], "db;dur=5");
            assert!(values.iter().all(|value| *value != "ad150;desc=\"W10=\""));
        }
    }

    #[test]
    fn blocks_browser_reports_unless_told_not_to() {
        let filters = Arc::new(filters(""));
        let session = filters.clone().session();
        let old = headers(&[("sec-fetch-dest", "report"), ("content-type", "application/csp-report")]);
        let new = headers(&[("origin", "https://site.test"), ("content-type", "application/reports+json")]);
        let page = headers(&[("sec-fetch-dest", "empty"), ("content-type", "application/reports+json")]);
        let blocks = |headers| filters.blocks("POST", "https://reports.test/", headers, None);
        assert!(blocks(&old) && blocks(&new));
        assert!(!blocks(&page), "a page's own request is not a report");
        session.answer(&json!({"ask": "settings", "off": ["site.test"], "blockReports": true}));
        assert!(!blocks(&new), "the site is switched off");
        session.answer(&json!({"ask": "settings", "off": [], "blockReports": false}));
        assert!(!blocks(&old) && !blocks(&new));
    }

    #[test]
    fn catches_beacons_by_the_rules_for_pings() {
        let filters = filters("*$ping,third-party\n||stats.test^$ping\n@@||fine.test^$ping");
        let beacon = headers(&[
            ("sec-fetch-dest", "empty"),
            ("sec-fetch-mode", "no-cors"),
            ("sec-fetch-site", "cross-site"),
            ("referer", "https://site.test/"),
        ]);
        let mut fetch = beacon.clone();
        fetch.insert("sec-fetch-mode", HeaderValue::from_static("cors"));
        assert!(filters.blocks("POST", "https://other.test/", &beacon, None));
        assert!(!filters.blocks("POST", "https://fine.test/", &beacon, None));
        assert!(!filters.blocks("POST", "https://www.site.test/", &beacon, None));
        assert!(!filters.blocks("GET", "https://other.test/", &beacon, None));
        assert!(!filters.blocks("POST", "https://other.test/", &fetch, None));
        // Over HTTP/2 the priority settles it, whatever the mode.
        for (request, priority, expected) in [
            (&fetch, "u=4, i", true),
            (&fetch, "u=7, i", true),
            (&fetch, "u=1, i", false),
            (&beacon, "u=1, i", false),
        ] {
            let mut request = request.clone();
            request.insert("priority", HeaderValue::from_static(priority));
            for method in ["OPTIONS", "POST"] {
                assert_eq!(filters.blocks(method, "https://other.test/", &request, None), expected);
            }
        }
    }

    #[test]
    fn sees_through_other_names() {
        let filters = filters(
            "||tracker.test^\n||cdn.test/ads/\n||a.site.test/ok\n@@||a.site.test/ok.js\n\
             @@||allowed.test^$cname\n@@||google.*^$cname",
        );
        let blocks = |page: &str, url: &str, alias_of| {
            let request = headers(&[("sec-fetch-dest", "script"), ("referer", page)]);
            filters.blocks("GET", url, &request, alias_of)
        };
        let site = "https://site.test/";
        let tracker = Some("x.tracker.test");
        assert!(blocks(site, "https://a.site.test/s.js", tracker));
        assert!(!blocks(site, "https://a.site.test/s.js", None));
        // Shared servers: only the name counts, not the path.
        assert!(!blocks(site, "https://a.site.test/ads/s.js", Some("cdn.test")));
        // A rule already lets this address through.
        assert!(!blocks(site, "https://a.site.test/ok.js", tracker));
        // The page's own host, and another name on the same domain.
        assert!(!blocks("https://a.site.test/", "https://a.site.test/s.js", tracker));
        assert!(!blocks("https://b.site.test/", "https://a.site.test/s.js", Some("ok.site.test")));
        // Pages excused by the lists.
        assert!(!blocks("https://www.allowed.test/", "https://a.allowed.test/s.js", tracker));
        assert!(!blocks("https://www.google.co.uk/", "https://a.google.co.uk/s.js", tracker));
        assert!(blocks("https://www.notgoogle.com/", "https://a.notgoogle.com/s.js", tracker));
        // Whole pages are never blocked.
        let page = headers(&[("sec-fetch-dest", "document")]);
        assert!(!filters.blocks("GET", "https://a.site.test/", &page, tracker));
    }

    #[test]
    fn reads_hosts_files() {
        let text = "# A comment\n127.0.0.1 localhost\n127.0.0.1 ads.test\n".to_owned();
        let filters = Filters::new([List { text, kind: ListKind::Hosts }]);
        let request = headers(&[("sec-fetch-dest", "script"), ("sec-fetch-site", "cross-site")]);
        for (url, expected) in
            [("https://ads.test/a", true), ("https://cdn.ads.test/a", true), ("https://notads.test/a", false)]
        {
            assert_eq!(filters.blocks("GET", url, &request, None), expected, "{url}");
        }
    }

    #[test]
    fn only_trusted_lists_reach_trusted_scripts() {
        let rule = "site.test##+js(trusted-set-constant, a, 1)";
        assert_eq!(scripts(&filters(rule), "https://site.test/"), Value::Null);
        let trusted = Filters::new([List { text: rule.to_owned(), kind: ListKind::Trusted }]);
        assert_eq!(scripts(&trusted, "https://site.test/"), json!([["trusted-set-constant.js", "a", "1"]]));
    }

    #[test]
    fn answers_what_to_hide() {
        let session =
            Arc::new(filters("site.test##.promo\n##.advert\n###sponsor\nsite.test#@#.advert")).session();
        let page = session.answer(&json!({"ask": "page", "url": "https://site.test/"}));
        assert_eq!(page["hide"], json!([".promo"]));
        assert_eq!(page["exceptions"], json!([".advert"]));
        let names = |exceptions: &Value| {
            let ask = json!({"ask": "names", "classes": ["advert", "news"], "ids": ["sponsor"], "exceptions": exceptions});
            session.answer(&ask)["hide"].clone()
        };
        assert_eq!(names(&json!([])), json!([".advert", "#sponsor"]));
        assert_eq!(names(&page["exceptions"]), json!(["#sponsor"]));
    }

    #[test]
    fn a_site_switched_off_is_left_alone_until_the_browser_goes() {
        let filters = Arc::new(filters("||ads.test^\nsite.test##+js(set, a, 1)"));
        let from = |page| {
            headers(&[("sec-fetch-dest", "script"), ("sec-fetch-site", "cross-site"), ("referer", page)])
        };
        let blocks = |page| filters.blocks("GET", "https://ads.test/a.js", &from(page), None);
        let session = filters.clone().session();
        session.answer(&json!({"ask": "settings", "off": ["site.test"]}));
        assert!(!blocks("https://www.site.test/"));
        assert!(blocks("https://notsite.test/"));
        assert_eq!(scripts(&filters, "https://site.test/"), Value::Null);
        assert_eq!(session.answer(&json!({"ask": "count", "site": "notsite.test"})), json!({"blocked": 1}));
        assert_eq!(filters.blocked(), 1);
        assert_eq!(session.answer(&json!({"ask": "count", "site": "site.test"})), json!({"blocked": 0}));
        drop(session);
        assert!(blocks("https://www.site.test/"));
    }

    #[test]
    fn gives_lites_scripts_with_the_page_and_ublocks_only_in_the_header() {
        let rules = "one.test##+js(set, a.b, true)\none.test##+js(trusted-rpnt, script, a, b)";
        let list = |kind| [List { text: rules.to_owned(), kind }];
        let ask = json!({"ask": "page", "url": "https://one.test/"});
        let scripts = |library, kind| {
            Arc::new(Filters::with(library, list(kind))).session().answer(&ask)["scripts"].clone()
        };
        let set = json!(["set-constant", "a.b", "true"]);
        assert_eq!(scripts(Library::Ours, ListKind::Ordinary), json!([set]));
        assert_eq!(scripts(Library::Ours, ListKind::Trusted).as_array().unwrap().len(), 2);
        assert_eq!(scripts(Library::Ublock, ListKind::Trusted), Value::Null);
    }
}
