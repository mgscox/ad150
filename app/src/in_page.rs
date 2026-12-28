//! Puts uBlock Origin's scripts into the pages themselves, so that no browser needs an extension for
//! them. Where ad150's extension is on as well, it leaves these pages' scripts to this.
//! Which scripts a page gets is up to the filter lists, as for the extension.
//!
//! On by default. `data/in-page.json` holds the settings, and a file of the same shape and name in
//! ad150's folder replaces it when ad150 starts:
//! - `enabled`: whether anything is put into pages. If not, nothing here changes anything.
//! - `destinations`, `contentTypes`, `charsets`: which responses are pages. A page that does not
//!   name its charset is one too.
//! - `prefixLimit`: how many bytes of a page to hold back while looking for its head.
//! - `removeHeaders`: what is no longer true of a changed page, or would have the browser keep it.
//! - `skipSites`: sites whose pages are left alone.
//! - `keepPolicySites`: sites whose Content Security Policy is never changed. Their pages only get
//!   scripts if the policy lets those in as it is.
//! - `groups`: sites by name, to switch off together.
//!
//! The user's own choice, from the Mac app, comes on top and counts at once (`choose`).
//!
//! The rules in `data/in-page.txt` add to the lists. The scripts in `data/scriptlet-sources.json`
//! are under the GPL, so ad150 Lite must not have this module.

mod head;
mod policy;

use crate::{
    filter::{Filters, drop_posing, host_of, kind, text, within},
    http::{Body, normalise},
};
use aws_lc_rs::digest::{SHA256, digest};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use head::{Place, place};
use http_body_util::{BodyExt, combinators::Fuse};
use hyper::{
    HeaderMap, Method, Request, Response, StatusCode,
    body::{Body as Stream, Bytes, Frame},
    header::{self, HeaderName, HeaderValue},
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, io,
    path::Path,
    pin::Pin,
    sync::RwLock,
    task::{Context, Poll, ready},
};

const SETTINGS: &str = include_str!("../data/in-page.json");
const RULES: &str = include_str!("../data/in-page.txt");
const SOURCES: &str = include_str!("../data/scriptlet-sources.json");

type Result<T> = std::result::Result<T, String>;

pub struct InPage {
    /// None while it is off.
    settings: Option<Settings>,
    choice: RwLock<Choice>,
}

/// What the user chose, as the Mac app has it in `page-scripts.json`.
struct Choice {
    on: bool,
    /// Sites whose pages are left alone.
    off: Vec<String>,
}

struct Settings {
    destinations: Vec<String>,
    content_types: Vec<String>,
    charsets: Vec<String>,
    prefix_limit: usize,
    remove_headers: Vec<HeaderName>,
    /// Those of the groups that are switched off as well.
    skip_sites: Vec<String>,
    keep_policy_sites: Vec<String>,
    library: Library,
}

/// What goes between the tags of a page's `<script>`.
pub struct Script(String);

impl InPage {
    pub fn off() -> Self {
        Self::with(None)
    }

    fn with(settings: Option<Settings>) -> Self {
        Self { settings, choice: RwLock::new(Choice { on: true, off: Vec::new() }) }
    }

    /// Goes by the user's choice, for every page from now on: `{"on": true, "off": ["a.test"]}`.
    /// One that cannot be read changes nothing.
    pub fn choose(&self, choice: &str) -> Result<()> {
        let choice: Value = serde_json::from_str(choice).map_err(|error| error.to_string())?;
        let on = choice["on"].as_bool().ok_or("\"on\" is missing")?;
        let off = choice["off"].as_array().ok_or("\"off\" is missing")?.iter();
        let off = off.map(|site| site.as_str().map(normalise).filter(|site| !site.is_empty()));
        let off = off.collect::<Option<_>>().ok_or("\"off\" has something other than sites")?;
        *self.choice.write().unwrap() = Choice { on, off };
        Ok(())
    }

    /// Whether the user lets scripts into the page at `url`.
    fn may(&self, url: &str) -> bool {
        let choice = self.choice.read().unwrap();
        choice.on && !is_on(url, &choice.off)
    }

    /// Goes by the file in `dir`, if there is one. If something is wrong, it is off, and says why.
    pub fn open(dir: &Path) -> (Self, Option<String>) {
        let opened = match fs::read_to_string(dir.join("in-page.json")) {
            Ok(settings) => Self::parse(&settings, SOURCES),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::parse(SETTINGS, SOURCES),
            Err(error) => Err(error.to_string()),
        };
        match opened {
            Ok(opened) => (opened, None),
            Err(why) => (Self::off(), Some(why)),
        }
    }

    pub fn parse(settings: &str, sources: &str) -> Result<Self> {
        let read = |text| serde_json::from_str::<Value>(text).map_err(|error| error.to_string());
        let (enabled, settings) = Settings::parse(&read(settings)?, || Library::parse(&read(sources)?))?;
        Ok(Self::with(enabled.then_some(settings)))
    }

    /// Our own rules, to use along with the lists. Those are to be trusted.
    pub fn rules(&self) -> &'static str {
        if self.settings.is_some() { RULES } else { "" }
    }

    /// Call before a request goes out. If the page it is for is to get a script, this returns that,
    /// and has the site send a whole page that can be read.
    pub fn prepare<B>(&self, filters: &Filters, url: &str, request: &mut Request<B>) -> Option<Script> {
        let settings = self.settings.as_ref()?;
        if !self.may(url) || !settings.wants(request.method(), url, request.headers()) {
            return None;
        }
        let script = settings.library.script(&filters.calls(url, request.headers()))?;
        let headers = request.headers_mut();
        headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        headers.remove(header::IF_NONE_MATCH);
        headers.remove(header::IF_MODIFIED_SINCE);
        Some(script)
    }

    /// Call with what came back, and the headers that the request had at first. Whatever does not
    /// get the script in the page is left to the extension, unless the user wants no scripts there.
    pub fn finish(
        &self,
        filters: &Filters,
        url: &str,
        request: &HeaderMap,
        script: Option<Script>,
        mut response: Response<Body>,
    ) -> Response<Body> {
        if !self.may(url) {
            drop_posing(response.headers_mut());
            return response;
        }
        if let (Some(settings), Some(script)) = (&self.settings, script)
            && let Some(element) = settings.admit(url, script, &mut response)
        {
            filters.attach_scripts(url, request, response.headers_mut(), true);
            let limit = settings.prefix_limit;
            return response.map(|body| Injected::new(body, element, limit).boxed());
        }
        filters.attach_scripts(url, request, response.headers_mut(), false);
        response
    }
}

/// Whether `url` is on one of the sites.
fn is_on(url: &str, sites: &[String]) -> bool {
    host_of(url).is_none_or(|host| sites.iter().any(|site| within(&host, site)))
}

impl Settings {
    /// Returns whether it is switched on as well. The scripts are only read if it is.
    fn parse(file: &Value, library: impl FnOnce() -> Result<Library>) -> Result<(bool, Self)> {
        const KEYS: [&str; 9] = [
            "enabled",
            "destinations",
            "contentTypes",
            "charsets",
            "prefixLimit",
            "removeHeaders",
            "skipSites",
            "keepPolicySites",
            "groups",
        ];
        let entries = file.as_object().ok_or("it is not an object")?;
        // Most likely a misspelling, which would otherwise go unnoticed.
        if let Some(key) = entries.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(format!("\"{key}\" is not a setting"));
        }
        let switch =
            |of: &Value| of["enabled"].as_bool().ok_or_else(|| format!("\"enabled\" is missing in {of}"));
        let words = |of: &Value, key: &str| -> Result<Vec<String>> {
            let words = of[key].as_array().into_iter().flatten().map(|word| {
                let word = word.as_str().filter(|word| !word.is_empty())?;
                let plain = |c: char| c.is_ascii_alphanumeric() || "-._/+".contains(c);
                word.chars().all(plain).then(|| word.to_ascii_lowercase())
            });
            let words = words.collect::<Option<Vec<_>>>().filter(|_| of[key].is_array());
            words.ok_or_else(|| format!("\"{key}\" is missing or wrong"))
        };
        let sites = |of: &Value, key: &str| -> Result<Vec<String>> {
            let sites = words(of, key)?;
            match sites.iter().find(|site| site.contains('/')) {
                Some(site) => Err(format!("\"{site}\" is not a site")),
                None => Ok(sites.iter().map(|site| normalise(site)).collect()),
            }
        };

        let destinations = words(file, "destinations")?;
        if let Some(other) = destinations.iter().find(|it| !["document", "subdocument"].contains(&&***it)) {
            return Err(format!("\"{other}\" is not a destination that shows pages"));
        }
        let mut skip_sites = sites(file, "skipSites")?;
        let mut names = HashSet::new();
        for group in file["groups"].as_array().ok_or("\"groups\" is missing or wrong")? {
            let name = group["id"].as_str().ok_or_else(|| format!("\"id\" is missing in {group}"))?;
            if !names.insert(name) {
                return Err(format!("there are two groups called \"{name}\""));
            }
            let sites = sites(group, "sites")?;
            if !switch(group)? {
                skip_sites.extend(sites);
            }
        }
        let limit = file["prefixLimit"].as_u64().filter(|limit| (1024..=1024 * 1024).contains(limit));
        let remove_headers = words(file, "removeHeaders")?;
        let enabled = switch(file)?;
        let settings = Self {
            destinations,
            content_types: words(file, "contentTypes")?,
            charsets: words(file, "charsets")?,
            prefix_limit: limit.ok_or("\"prefixLimit\" is not from 1024 to 1048576")? as usize,
            remove_headers: remove_headers
                .iter()
                .map(|name| name.parse().map_err(|_| format!("\"{name}\" is not a header")))
                .collect::<Result<_>>()?,
            skip_sites,
            keep_policy_sites: sites(file, "keepPolicySites")?,
            library: if enabled { library()? } else { Library::default() },
        };
        Ok((enabled, settings))
    }

    /// Whether a request is for a page that may get a script.
    fn wants(&self, method: &Method, url: &str, headers: &HeaderMap) -> bool {
        // On plain HTTP browsers do not say what a request is for, and a page's own request can
        // look like one for a page. This is only sent for pages.
        let says = |name: &str| headers.contains_key(name);
        let certain = says("sec-fetch-dest") || says("upgrade-insecure-requests");
        // The page around a frame may insist on the frame's policy, which must not change then.
        let fixed = says("sec-required-csp");
        let part = says("range");
        method != Method::HEAD
            && certain
            && !fixed
            && !part
            && self.destinations.iter().any(|it| it == kind(headers))
            && !is_on(url, &self.skip_sites)
    }

    fn is_page(&self, response: &Response<Body>) -> bool {
        let headers = response.headers();
        let lower = |name: &str| text(headers, name).trim().to_ascii_lowercase();
        let content_type = lower("content-type");
        let mut parts = content_type.split(';').map(str::trim);
        let known = parts.next().is_some_and(|kind| self.content_types.iter().any(|known| known == kind));
        let charset = parts.find_map(|part| part.strip_prefix("charset="));
        let readable = charset.is_none_or(|charset| {
            let charset = charset.trim().trim_matches(['"', '\'']);
            self.charsets.iter().any(|known| known == charset)
        });
        let one_type = headers.get_all(header::CONTENT_TYPE).iter().count() == 1;
        let plain =
            !headers.contains_key(header::CONTENT_ENCODING) || lower("content-encoding") == "identity";
        let shown = !headers.contains_key(header::CONTENT_DISPOSITION)
            || lower("content-disposition").split(';').next().is_some_and(|how| how.trim() == "inline");
        response.status() == StatusCode::OK && one_type && known && readable && plain && shown
    }

    /// Changes the headers to let the script in, and returns the element to put in the page.
    fn admit(&self, url: &str, Script(script): Script, response: &mut Response<Body>) -> Option<Bytes> {
        if !self.is_page(response) {
            return None;
        }
        let hash = format!("'sha256-{}'", BASE64_STANDARD.encode(digest(&SHA256, script.as_bytes())));
        let pass = policy::pass(response.headers(), &hash)?;
        if !pass.changed.is_empty() && is_on(url, &self.keep_policy_sites) {
            return None;
        }
        let headers = response.headers_mut();
        for (name, values) in pass.changed {
            headers.remove(name);
            for value in values {
                headers.append(name, value);
            }
        }
        for name in &self.remove_headers {
            headers.remove(name);
        }
        let nonce = pass.nonce.map_or(String::new(), |nonce| format!(" nonce=\"{nonce}\""));
        Some(format!("<script{nonce}>{script}</script>").into())
    }
}

/// uBlock Origin's scripts, by name.
#[derive(Default)]
struct Library(HashMap<String, Scriptlet>);

struct Scriptlet {
    /// What the source calls it.
    function: String,
    source: String,
    dependencies: Vec<String>,
}

impl Library {
    fn parse(file: &Value) -> Result<Self> {
        let scriptlets = file["scriptlets"].as_object().ok_or("there are no scriptlets")?;
        let read = |entry: &Value| {
            let dependencies = entry["dependencies"].as_array()?.iter();
            Some(Scriptlet {
                function: entry["function"].as_str()?.to_owned(),
                source: entry["source"].as_str()?.to_owned(),
                dependencies: dependencies
                    .map(|name| Some(name.as_str()?.to_owned()))
                    .collect::<Option<_>>()?,
            })
        };
        let mut library = HashMap::new();
        for (name, entry) in scriptlets {
            let scriptlet = read(entry).ok_or_else(|| format!("the scriptlet {name} is incomplete"))?;
            if !can_go_in_a_page(&scriptlet.source) {
                return Err(format!("the scriptlet {name} cannot go in a page"));
            }
            if let Some(missing) = scriptlet.dependencies.iter().find(|name| !scriptlets.contains_key(*name))
            {
                return Err(format!("the scriptlet {name} needs {missing}, which is not there"));
            }
            library.insert(name.clone(), scriptlet);
        }
        Ok(Self(library))
    }

    /// The scripts that are called and what those need, each once, and then the calls. None if
    /// there is nothing to call.
    fn script(&self, calls: &[Value]) -> Option<Script> {
        let (mut sources, mut written, mut called) = (String::new(), HashSet::new(), String::new());
        for call in calls {
            let [name, arguments @ ..] = call.as_array()?.as_slice() else { continue };
            let Some((name, scriptlet)) = self.0.get_key_value(name.as_str()?) else { continue };
            self.write(name, &mut written, &mut sources);
            let arguments: Vec<_> = arguments.iter().map(literal).collect();
            // One that fails must not stop the others.
            called.push_str(&format!("try{{{}({})}}catch{{}}\n", scriptlet.function, arguments.join(",")));
        }
        // The element goes, so that a page finds itself as its site wrote it. The mark keeps the
        // scripts from being put in twice, should the page be written again.
        (!called.is_empty()).then(|| {
            Script(format!(
                "(()=>{{\"use strict\";\ndocument.currentScript?.remove();\n\
                 const mark=Symbol.for(\"ad150\");\nif(Object.hasOwn(document,mark))return;\n\
                 Object.defineProperty(document,mark,{{value:true}});\n\
                 const scriptletGlobals={{}};\n{sources}{called}}})();"
            ))
        })
    }

    /// Dependencies first, as classes have to be there before they are used.
    fn write<'a>(&'a self, name: &'a str, written: &mut HashSet<&'a str>, sources: &mut String) {
        if let Some(scriptlet) = self.0.get(name).filter(|_| written.insert(name)) {
            for dependency in &scriptlet.dependencies {
                self.write(dependency, written, sources);
            }
            sources.push_str(&scriptlet.source);
            sources.push('\n');
        }
    }
}

/// Whether browsers read it the same in any encoding, and to its end. They change line ends,
/// after which the hash would be wrong.
fn can_go_in_a_page(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    source.is_ascii()
        && !source.contains(['\r', '\0'])
        && !["</script", "<script", "<!--"].iter().any(|mark| lower.contains(mark))
}

/// An argument as JavaScript, in ASCII and without any `<`.
fn literal(argument: &Value) -> String {
    let mut literal = String::new();
    for c in argument.to_string().chars() {
        if c.is_ascii() && c != '<' && c != '\x7f' {
            literal.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                literal.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    literal
}

/// A page with an element put in on the way through.
struct Injected {
    page: Fuse<Body>,
    element: Bytes,
    limit: usize,
    /// The start of the page, until it is clear where the element goes.
    held: Option<Vec<u8>>,
    /// What to pass on before reading more of the page.
    ready: VecDeque<hyper::Result<Frame<Bytes>>>,
}

impl Injected {
    fn new(page: Body, element: Bytes, limit: usize) -> Self {
        Self { page: page.fuse(), element, limit, held: Some(Vec::new()), ready: VecDeque::new() }
    }

    /// Lets go of the start of the page, with the element in it if there is a place.
    fn release(&mut self, place: Option<usize>) {
        let start = Bytes::from(self.held.take().unwrap_or_default());
        let parts = match place {
            Some(at) => vec![start.slice(..at), self.element.clone(), start.slice(at..)],
            None => vec![start],
        };
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        self.ready.extend(parts.map(|part| Ok(Frame::data(part))));
    }

    /// As far as it can be told from what is held.
    fn place(&self) -> Place {
        let held = self.held.as_deref().unwrap_or_default();
        place(&held[..held.len().min(self.limit)])
    }

    /// For when there is no more to wait for.
    fn settle(&mut self) {
        let place = match self.place() {
            Place::At(at) | Place::Unsure(Some(at)) => Some(at),
            Place::Unsure(None) | Place::Nowhere => None,
        };
        self.release(place);
    }
}

impl Stream for Injected {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<hyper::Result<Frame<Bytes>>>> {
        loop {
            if let Some(frame) = self.ready.pop_front() {
                return Poll::Ready(Some(frame));
            }
            let frame = ready!(Pin::new(&mut self.page).poll_frame(context));
            let Some(held) = &mut self.held else { return Poll::Ready(frame) };
            match frame.map(|frame| frame.map(Frame::into_data)) {
                Some(Ok(Ok(data))) => {
                    held.extend_from_slice(&data);
                    let full = held.len() >= self.limit;
                    match self.place() {
                        Place::Unsure(_) if !full => {}
                        _ => self.settle(),
                    }
                }
                Some(Ok(Err(trailers))) => {
                    self.settle();
                    self.ready.push_back(Ok(trailers));
                }
                Some(Err(error)) => {
                    self.settle();
                    self.ready.push_back(Err(error));
                }
                None => {
                    self.settle();
                    if self.ready.is_empty() {
                        return Poll::Ready(None);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{List, ListKind};
    use serde_json::json;

    const PAGE: &str = "https://site.test/";

    fn library() -> Library {
        Library::parse(&serde_json::from_str(SOURCES).unwrap()).unwrap()
    }

    /// The built-in settings, switched on whatever they say, with some changed.
    fn settings(changes: Value) -> String {
        let mut settings: Value = serde_json::from_str(SETTINGS).unwrap();
        settings["enabled"] = json!(true);
        settings.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
        settings.to_string()
    }

    fn on(changes: Value) -> InPage {
        InPage::parse(&settings(changes), SOURCES).unwrap()
    }

    fn filters(rules: &str, kind: ListKind) -> Filters {
        Filters::new([List { text: rules.to_owned(), kind }])
    }

    /// A page that arrives in pieces.
    struct Pieces(VecDeque<&'static str>);

    impl Stream for Pieces {
        type Data = Bytes;
        type Error = hyper::Error;
        fn poll_frame(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<hyper::Result<Frame<Bytes>>>> {
            Poll::Ready(self.0.pop_front().map(|piece| Ok(Frame::data(piece.into()))))
        }
    }

    fn response(headers: &[(&'static str, &str)], pieces: &[&'static str]) -> Response<Body> {
        let mut response = Response::new(Pieces(pieces.iter().copied().collect()).boxed());
        for (name, value) in headers {
            response.headers_mut().append(*name, value.parse().unwrap());
        }
        response
    }

    fn request() -> Request<()> {
        Request::get("/")
            .header("sec-fetch-dest", "document")
            .header("accept-encoding", "gzip, br")
            .header("if-none-match", "\"a\"")
            .header("if-modified-since", "x")
            .body(())
            .unwrap()
    }

    async fn read(response: Response<Body>) -> (HeaderMap, String) {
        let (head, body) = response.into_parts();
        (head.headers, String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap())
    }

    /// What becomes of a response to `request`.
    async fn passed(
        in_page: &InPage,
        filters: &Filters,
        mut request: Request<()>,
        response: Response<Body>,
    ) -> (HeaderMap, String) {
        let original = request.headers().clone();
        let script = in_page.prepare(filters, PAGE, &mut request);
        read(in_page.finish(filters, PAGE, &original, script, response)).await
    }

    const HTML: (&str, &str) = ("content-type", "text/html; charset=UTF-8");
    const RULE: &str = "site.test##+js(set, canRunAds, true)";

    #[test]
    fn the_data_is_in_order_and_on() {
        let settings = InPage::parse(SETTINGS, SOURCES).unwrap().settings.unwrap();
        // Everything that the lists can name is there under the same name.
        let table: Vec<Value> = serde_json::from_str(include_str!("../data/scriptlets.json")).unwrap();
        for script in &table {
            assert!(settings.library.0.contains_key(script["name"].as_str().unwrap()), "{script}");
        }
        let missing = InPage::open(Path::new("/nowhere"));
        assert!(missing.0.settings.is_some() && missing.1.is_none());
        // ad150's own rules are comments and calls to scripts that are there.
        assert!(RULES.lines().all(|line| line.starts_with('!') || line.contains("##+js(")));
        let rules = RULES.lines().filter(|line| !line.starts_with('!')).count();
        let calls =
            filters(RULES, ListKind::Trusted).calls("https://www.youtube.com/watch?v=a", &HeaderMap::new());
        assert!(rules > 0 && calls.len() == rules, "{calls:?}");
        assert!(calls.iter().all(|call| settings.library.script(std::slice::from_ref(call)).is_some()));
        assert_eq!((InPage::off().rules(), on(json!({})).rules()), ("", RULES));
    }

    #[test]
    fn refuses_data_with_a_mistake_in_it() {
        for change in [
            json!({"enabled": "yes"}),
            json!({"enabeld": true}),
            json!({"destinations": ["image"]}),
            json!({"contentTypes": "text/html"}),
            json!({"charsets": [1]}),
            json!({"prefixLimit": 10}),
            json!({"removeHeaders": ["a/b"]}),
            json!({"skipSites": ["https://site.test/"]}),
            json!({"keepPolicySites": null}),
            json!({"groups": [{"id": "a", "sites": []}]}),
            json!({"groups": [{"id": "a", "enabled": true, "sites": []}, {"id": "a", "enabled": true, "sites": []}]}),
        ] {
            assert!(InPage::parse(&settings(change.clone()), SOURCES).is_err(), "{change}");
        }
        let scriptlet = |source: &str, needs: &[&str]| {
            json!({"scriptlets": {"a.js": {"function": "a", "source": source, "dependencies": needs}}})
                .to_string()
        };
        let read = |sources: &str| InPage::parse(&settings(json!({})), sources).is_ok();
        assert!(read(&scriptlet("function a() {}", &[])));
        for wrong in ["", "{}", &scriptlet("function a() {}", &["b.fn"]), &scriptlet("'</SCRIPT>'", &[])] {
            assert!(!read(wrong), "{wrong}");
        }
        assert!(!read(&scriptlet("'é'", &[])) && !read(&scriptlet("a\r\n", &[])));
    }

    #[test]
    fn writes_what_is_called_and_what_that_needs() {
        let library = library();
        let Script(script) = library
            .script(&[
                json!(["set-constant.js", "a", "1"]),
                json!(["set-constant.js", "b", "</script><!--é😀"]),
            ])
            .unwrap();
        assert!(can_go_in_a_page(&script));
        assert_eq!(script.matches("function setConstantFn(").count(), 1);
        assert_eq!(script.matches("function safeSelf(").count(), 1);
        assert!(!script.contains("function jsonPrune("));
        assert!(script.contains(r#"try{setConstant("a","1")}catch{}"#));
        assert!(script.contains(r#"setConstant("b","\u003c/script>\u003c!--\u00e9\ud83d\ude00")"#));
        assert!(library.script(&[]).is_none());
        assert!(library.script(&[json!(["unheard-of.js"])]).is_none());
    }

    #[test]
    fn has_the_scripts_that_ublock_uses_on_video_sites() {
        let library = library();
        let wanted = |name: &str, kind| {
            let filters = filters(&format!("site.test##+js({name}, a, b)"), kind);
            library.script(&filters.calls(PAGE, &HeaderMap::new())).is_some()
        };
        for (name, trusted) in [
            ("json-prune", false),
            ("json-prune-fetch-response", false),
            ("json-prune-xhr-response", false),
            ("set-constant", false),
            ("set", false),
            ("remove-node-text", false),
            ("rmnt", false),
            ("adjust-setTimeout", false),
            ("nano-stb", false),
            ("trusted-replace-fetch-response", true),
            ("trusted-rpfr", true),
            ("trusted-replace-xhr-response", true),
            ("trusted-edit-inbound-object", true),
            ("trusted-prevent-dom-bypass", true),
            ("trusted-replace-node-text", true),
            ("replace-node-text", true),
            ("trusted-rpnt", true),
            ("rpnt", true),
        ] {
            assert!(wanted(name, ListKind::Trusted), "{name}");
            assert_eq!(wanted(name, ListKind::Ordinary), !trusted, "{name}");
        }
    }

    #[tokio::test]
    async fn puts_the_script_in_and_corrects_the_headers() {
        let filters = filters(RULE, ListKind::Ordinary);
        let headers = [
            HTML,
            ("content-length", "50"),
            ("etag", "\"a\""),
            ("accept-ranges", "bytes"),
            ("repr-digest", "sha-256=:a:"),
            ("server-timing", "ad150;desc=\"W10=\""),
            ("server-timing", "db;dur=5"),
            ("content-security-policy", "default-src 'self'"),
            ("x-other", "kept"),
        ];
        let answer = response(&headers, &["<!doctype ht", "ml><he", "ad><title>", "x</title>"]);
        let (headers, page) = passed(&on(json!({})), &filters, request(), answer).await;
        let rest = page.strip_prefix("<!doctype html><head><script>").unwrap();
        let (script, rest) = rest.split_once("</script>").unwrap();
        assert_eq!(rest, "<title>x</title>");
        let hash = BASE64_STANDARD.encode(digest(&SHA256, script.as_bytes()));
        assert_eq!(
            headers["content-security-policy"],
            format!("default-src 'self'; script-src 'self' 'sha256-{hash}'").as_str()
        );
        for name in ["content-length", "etag", "accept-ranges", "repr-digest"] {
            assert!(!headers.contains_key(name), "{name}");
        }
        // For the extension: what frames without an address need, but not this page.
        let timing: Vec<_> = headers.get_all("server-timing").iter().collect();
        assert!(timing[0].to_str().unwrap().starts_with("ad150-done;desc="), "{timing:?}");
        assert_eq!(timing[1..], ["db;dur=5"]);
        assert_eq!(headers["x-other"], "kept");
    }

    #[tokio::test]
    async fn carries_the_pages_nonce() {
        let filters = filters(RULE, ListKind::Ordinary);
        let policy = "script-src 'nonce-abc' 'strict-dynamic'";
        let answer = response(&[HTML, ("content-security-policy", policy)], &["<head><title>"]);
        let (headers, page) = passed(&on(json!({})), &filters, request(), answer).await;
        assert!(page.starts_with("<head><script nonce=\"abc\">(()=>"), "{page}");
        assert_eq!(headers["content-security-policy"], policy);
    }

    #[test]
    fn asks_for_a_whole_page_that_can_be_read_only_where_there_is_a_script() {
        let changed = |in_page: &InPage, rule: &str, request: Request<()>| {
            let mut after = Request::from_parts(request.into_parts().0, ());
            let before = after.headers().clone();
            let script = in_page.prepare(&filters(rule, ListKind::Ordinary), PAGE, &mut after);
            assert_eq!(script.is_some(), *after.headers() != before);
            script.is_some().then(|| after.headers().clone())
        };
        let headers = changed(&on(json!({})), RULE, request()).unwrap();
        assert_eq!(headers["accept-encoding"], "identity");
        assert!(!headers.contains_key("if-none-match") && !headers.contains_key("if-modified-since"));

        let with = |name: &'static str, value: &'static str| {
            let mut request = request();
            request.headers_mut().insert(name, HeaderValue::from_static(value));
            request
        };
        let mut head = request();
        *head.method_mut() = Method::HEAD;
        // Plain HTTP: a page's own request, and then one for a page.
        let mut own = with("accept", "text/html, */*");
        own.headers_mut().remove("sec-fetch-dest");
        let mut plain = own.headers().clone();
        plain.insert("upgrade-insecure-requests", HeaderValue::from_static("1"));
        for request in [
            head,
            own,
            with("sec-fetch-dest", "image"),
            with("sec-fetch-dest", "empty"),
            with("range", "bytes=0-"),
            with("sec-required-csp", "script-src 'self'"),
        ] {
            assert!(changed(&on(json!({})), RULE, request).is_none());
        }
        let mut page = Request::get("/").body(()).unwrap();
        *page.headers_mut() = plain;
        assert!(changed(&on(json!({})), RULE, page).is_some());

        assert!(changed(&on(json!({})), "other.test##+js(set, a, 1)", request()).is_none());
        assert!(changed(&InPage::off(), RULE, request()).is_none());
        let group = |enabled| json!({"groups": [{"id": "a", "enabled": enabled, "sites": ["site.test"]}]});
        assert!(changed(&on(group(true)), RULE, request()).is_some());
        assert!(changed(&on(group(false)), RULE, request()).is_none());
        assert!(changed(&on(json!({"skipSites": ["Site.test"]})), RULE, request()).is_none());
    }

    #[tokio::test]
    async fn leaves_what_it_cannot_change_to_the_extension() {
        let filters = filters(RULE, ListKind::Ordinary);
        let csp = "content-security-policy";
        for (name, value) in [
            ("content-encoding", "gzip"),
            ("content-disposition", "attachment; filename=a.html"),
            ("content-type", "text/html; charset=utf-16"),
            ("content-type", "application/xhtml+xml"),
            (csp, "sandbox"),
            (csp, "script-src 'self'"),
        ] {
            let mut answer = response(&[HTML, ("content-length", "6"), ("etag", "\"a\"")], &["<head>"]);
            answer.headers_mut().insert(name, value.parse().unwrap());
            let mut expected = answer.headers().clone();
            filters.attach_scripts(PAGE, request().headers(), &mut expected, false);
            let in_page = on(json!({"keepPolicySites": ["site.test"]}));
            let (headers, page) = passed(&in_page, &filters, request(), answer).await;
            assert_eq!(page, "<head>", "{value}");
            assert_eq!(headers, expected, "{value}");
            assert!(headers.contains_key("server-timing"));
        }
        let mut missing = response(&[HTML], &["<head>"]);
        *missing.status_mut() = StatusCode::NOT_FOUND;
        assert_eq!(passed(&on(json!({})), &filters, request(), missing).await.1, "<head>");
    }

    #[tokio::test]
    async fn changes_nothing_while_it_is_off() {
        let filters = filters(RULE, ListKind::Ordinary);
        let off = on(json!({"enabled": false}));
        let answer = || response(&[HTML, ("content-length", "6"), ("etag", "\"a\"")], &["<head>"]);
        let mut expected = answer().headers().clone();
        filters.attach_scripts(PAGE, request().headers(), &mut expected, false);
        let mut sent = request();
        assert!(off.prepare(&filters, PAGE, &mut sent).is_none());
        assert_eq!(sent.headers(), request().headers());
        assert_eq!(passed(&off, &filters, request(), answer()).await, (expected, "<head>".to_owned()));
    }

    #[tokio::test]
    async fn goes_by_the_users_choice_at_once() {
        let (filters, in_page) = (filters(RULE, ListKind::Ordinary), on(json!({})));
        let posing = ("server-timing", "ad150;desc=\"W10=\"");
        let is_in = async || {
            let (headers, page) =
                passed(&in_page, &filters, request(), response(&[HTML, posing], &["<head>"])).await;
            // Where the user wants none, the extension is not told of any either.
            assert_eq!(headers.contains_key("server-timing"), page != "<head>");
            page != "<head>"
        };
        assert!(is_in().await);
        for (choice, expected) in [
            (json!({"on": true, "off": ["Site.test."]}), false),
            (json!({"on": true, "off": ["test"]}), false),
            (json!({"on": true, "off": ["www.site.test", "te.test"]}), true),
            (json!({"on": false, "off": []}), false),
            (json!({"on": true, "off": []}), true),
        ] {
            in_page.choose(&choice.to_string()).unwrap();
            assert_eq!(is_in().await, expected, "{choice}");
        }
        in_page.choose(r#"{"on": false, "off": []}"#).unwrap();
        for wrong in ["", "[]", r#"{"on": true}"#, r#"{"off": []}"#, r#"{"on": true, "off": [""]}"#] {
            assert!(in_page.choose(wrong).is_err(), "{wrong}");
        }
        assert!(!is_in().await);
    }

    #[tokio::test]
    async fn holds_back_no_more_than_the_limit() {
        let through = async |pieces: &[&'static str]| {
            let body = Injected::new(response(&[], pieces).into_body(), "<X>".into(), 16);
            String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap()
        };
        assert_eq!(through(&["<!-- a long comment -->", "<head>"]).await, "<!-- a long comment --><head>");
        assert_eq!(through(&["<head><meta name=a>", "<p>"]).await, "<head><X><meta name=a><p>");
        assert_eq!(through(&["<head>"]).await, "<head><X>");
        assert_eq!(through(&["<!doctype html"]).await, "<!doctype html");
        assert_eq!(through(&[]).await, "");
        // As soon as the place is known, everything goes on as it comes.
        let page = response(&[], &["<he", "ad><p>", "rest"]).into_body();
        let mut body = Injected::new(page, "<X>".into(), 16);
        let mut frames = Vec::new();
        while let Some(frame) = body.frame().await {
            frames.push(frame.unwrap().into_data().unwrap());
        }
        assert_eq!(frames, ["<head>", "<X>", "<p>", "rest"]);
    }
}
