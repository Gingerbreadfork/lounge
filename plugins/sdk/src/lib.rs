//! The plugin SDK. Implement [`Plugin`], call [`export_plugin!`], build for
//! `wasm32-unknown-unknown`, bundle with `lgp-tool`. Everything the host offers is in [`host`].
//!
//! ```ignore
//! struct Mine;
//! impl lounge_plugin_sdk::Plugin for Mine {
//!     fn manifest() -> Manifest { ... }
//!     fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> { ... }
//! }
//! lounge_plugin_sdk::export_plugin!(Mine);
//! ```

pub use lounge_plugin_api::*;
pub use lounge_words as words;
pub use lounge_words::{mark, t, tc, tn, tr};
pub use serde_json;

use std::collections::{HashMap, HashSet};

/// Most items the host keeps from one refresh; anything after them is dropped.
pub const MAX_ITEMS: usize = 2_000;

/// The SDK's own sentences in the languages Lounge ships.
const LOCALES: words::Catalogs = &[
    ("cs", words::packed!(include_str!("../locales/cs.po"))),
    ("de", words::packed!(include_str!("../locales/de.po"))),
    ("es", words::packed!(include_str!("../locales/es.po"))),
    ("fil", words::packed!(include_str!("../locales/fil.po"))),
    ("fr", words::packed!(include_str!("../locales/fr.po"))),
    ("hu", words::packed!(include_str!("../locales/hu.po"))),
    ("id", words::packed!(include_str!("../locales/id.po"))),
    ("it", words::packed!(include_str!("../locales/it.po"))),
    ("nl", words::packed!(include_str!("../locales/nl.po"))),
    ("pl", words::packed!(include_str!("../locales/pl.po"))),
    ("pt-BR", words::packed!(include_str!("../locales/pt-BR.po"))),
    ("pt-PT", words::packed!(include_str!("../locales/pt-PT.po"))),
    ("ro", words::packed!(include_str!("../locales/ro.po"))),
    ("ru", words::packed!(include_str!("../locales/ru.po"))),
    ("zh-CN", words::packed!(include_str!("../locales/zh-CN.po"))),
    ("zh-TW", words::packed!(include_str!("../locales/zh-TW.po"))),
    ("tr", words::packed!(include_str!("../locales/tr.po"))),
];

pub trait Plugin {
    /// The plugin's translations: a language tag and its catalog. [`locales!`] writes this from
    /// the `locales` directory beside `Cargo.toml`.
    fn locales() -> words::Catalogs {
        &[]
    }
    fn manifest() -> Manifest;
    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String>;
    fn search(_query: &str, _limit: u32) -> Result<Vec<Item>, String> {
        Ok(Vec::new())
    }
    fn resolve(_action: &str) -> Result<Action, String> {
        Err(t!("This plugin can't open that."))
    }
    /// Describes the sheet an action or a sheet row named by its id.
    fn sheet(_id: &str) -> Result<Sheet, String> {
        Err(t!("This plugin has nothing more to show here."))
    }
    /// What the person did in Lounge to some of the plugin's items, oldest first: marked one
    /// as watched or hid it, or took either back. A plugin whose manifest sets `told` is
    /// handed these to pass on to its service.
    fn told(_told: &[Told]) -> Result<(), String> {
        Ok(())
    }
    /// One turn with a language model, for a plugin of the `assistant` kind.
    fn chat(_request: &ChatRequest) -> Result<ChatReply, String> {
        Err(t!("This plugin can't answer questions."))
    }
}

thread_local! {
    /// What the call in progress asks of the person, if anything.
    static ASKED: std::cell::RefCell<Option<Ask>> = const { std::cell::RefCell::new(None) };
}

/// The error for `refresh` to return while it waits on the person: `Err(sdk::ask(...))`. The TV
/// shows the ask as a step to take; its `say` is what a plain-text surface shows.
pub fn ask(ask: Ask) -> String {
    let say = ask.say.clone();
    ASKED.with(|a| *a.borrow_mut() = Some(ask));
    say
}

/// Shows `text` on the plugin's page beside what the refresh brought, for something the person
/// can do better though nothing failed, or takes it away with `None`. It stays until the plugin
/// says otherwise, so say one or the other in every refresh that works. What
/// [`note_failures`] says is kept apart and shown under it.
pub fn note(text: Option<&str>) {
    write_note(OWN_NOTE_KEY, text);
}

/// For a refresh with nothing set up to read: shows `say` on the plugin's page and brings no
/// items, so nothing read before is left on show. An error would leave it there. Call [`note`]
/// with `None` once there is something to read.
pub fn nothing_yet(say: &str) -> Result<Vec<Item>, String> {
    note(Some(say));
    Ok(Vec::new())
}

/// Where the note and the failures are each kept, so that one does not take the other's place.
const OWN_NOTE_KEY: &str = "sdk:note";
const FAILURES_KEY: &str = "sdk:note_failures";

/// Keeps one of the two under its own key, and both together for the page, the note first.
fn write_note(key: &str, text: Option<&str>) {
    let text = text.filter(|text| !text.is_empty());
    let other = host::kv_get_string(if key == OWN_NOTE_KEY { FAILURES_KEY } else { OWN_NOTE_KEY });
    let (note, failures) = if key == OWN_NOTE_KEY { (text.map(str::to_string), other) } else { (other, text.map(str::to_string)) };
    let said = [note, failures].into_iter().flatten().collect::<Vec<_>>().join("\n");
    // What the page reads is written first, so a store with one place left keeps that.
    if said.is_empty() { host::kv_delete(NOTE_KEY) } else { host::kv_set(NOTE_KEY, said.as_bytes()) }
    match text {
        Some(text) => host::kv_set(key, text.as_bytes()),
        None => host::kv_delete(key),
    }
}

/// The most failures [`note_failures`] shows at once. The plugin's log has them all.
const MOST_NOTED: usize = 3;

/// For a refresh that worked though some of its sources brought nothing: shows why on the
/// plugin's page, a line each under what [`note`] says, or shows none when nothing failed. Give it the sentences a refresh would
/// fail with. [`host::BUDGET_SPENT`] is left out, since what was put off comes with a later refresh.
pub fn note_failures<'a>(failures: impl IntoIterator<Item = &'a str>) {
    let mut lines: Vec<String> = Vec::new();
    for why in failures.into_iter().filter(|why| *why != host::BUDGET_SPENT) {
        let line = spoken(why.to_string());
        if lines.len() < MOST_NOTED && !lines.contains(&line) {
            lines.push(line);
        }
    }
    write_note(FAILURES_KEY, Some(lines.join("\n").as_str()));
}

/// [`ask`] for a sign-in with a code: the person opens `link` on their phone and enters `code`.
/// The TV shows both with a QR code and refreshes by itself until the code is taken. The
/// sentence names the page without its scheme or query, as people read it out.
pub fn sign_in(link: &str, code: &str) -> String {
    sign_in_ask(link, code, None)
}

/// [`sign_in`] for a code kept under `key` in the plugin's store. The plugin's page then offers
/// a new code, which deletes the key and refreshes, so the plugin asks for another.
pub fn sign_in_kept(link: &str, code: &str, key: &str) -> String {
    sign_in_ask(link, code, Some(key))
}

fn sign_in_ask(link: &str, code: &str, key: Option<&str>) -> String {
    let shown = link.trim_start_matches("https://").split(['?', '#']).next().unwrap_or(link).trim_end_matches('/');
    // Translators: {shown} is a web address and {code} a short code. "Refresh now" is the button on the plugin's page on the TV.
    let say = t!("Sign in: on your phone open {shown} and enter {code}, then press Refresh now here.", shown = shown, code = code);
    ask(Ask { say, link: Some(link.to_string()), code: Some(code.to_string()), after: None, watch: true, code_key: key.map(str::to_string) })
}

/// Memory handed across the boundary: exact-length boxed slices, allocated and freed on this side.
#[doc(hidden)]
pub fn __alloc(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let boxed = vec![0u8; len as usize].into_boxed_slice();
    Box::leak(boxed).as_mut_ptr() as i32
}

#[doc(hidden)]
pub fn __free(ptr: i32, len: i32) {
    if ptr == 0 || len <= 0 {
        return;
    }
    // SAFETY: the pointer came from `__alloc` or `__return_json` with exactly this length.
    unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr as *mut u8, len as usize))) };
}

#[doc(hidden)]
pub fn __take(ptr: i32, len: i32) -> Vec<u8> {
    if ptr == 0 || len <= 0 {
        return Vec::new();
    }
    // SAFETY: host-written input lives in memory from `__alloc`; we own it from here.
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr as *mut u8, len as usize)).into_vec() }
}

#[doc(hidden)]
pub fn __return_bytes(bytes: Vec<u8>) -> i64 {
    let len = bytes.len() as u32;
    let ptr = Box::leak(bytes.into_boxed_slice()).as_mut_ptr() as u32;
    pack(ptr, len)
}

/// A refresh's items with its rows moved to the front in the order they were published. The
/// TV reads only so many items, and a row past them would be lost with everything in it.
#[doc(hidden)]
pub fn __rows_first(items: Vec<Item>) -> Vec<Item> {
    let (mut rows, rest): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|item| item.kind == ItemKind::Row);
    rows.extend(rest);
    rows
}

#[doc(hidden)]
pub fn __return_json<T: serde::Serialize>(value: &T) -> i64 {
    let bytes = serde_json::to_vec(value).unwrap_or_else(|e| format!("{{\"err\":\"serialise: {e}\"}}").into_bytes());
    __return_bytes(bytes)
}

/// Has a panic write where it happened to the plugin's log, which otherwise says only that the
/// call stopped.
fn log_panics() {
    #[cfg(target_arch = "wasm32")]
    {
        static SET: std::sync::Once = std::sync::Once::new();
        SET.call_once(|| {
            std::panic::set_hook(Box::new(|panic| {
                let at = panic.location().map(|at| (at.file(), at.line(), at.column()));
                host::log(LOG_ERROR, &panic_line(at, panic.payload_as_str().unwrap_or_default()));
            }))
        });
    }
}

/// A panic as one line of the log: where it was and what it said. A file is named from its
/// crate's folder on, without where that folder was on the machine that built the plugin.
#[cfg(any(target_arch = "wasm32", test))]
fn panic_line(at: Option<(&str, u32, u32)>, said: &str) -> String {
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((file, line, column)) = at else { return format!("panicked: {said}") };
    let file = match file.rfind("/src/").filter(|_| file.starts_with('/')) {
        Some(src) => &file[file[..src].rfind('/').map_or(0, |slash| slash + 1)..],
        None => file,
    };
    format!("panicked at {file}:{line}:{column}: {said}")
}

#[doc(hidden)]
pub fn __call<I: serde::de::DeserializeOwned, O: serde::Serialize>(ptr: i32, len: i32, f: impl FnOnce(I) -> Result<O, String>) -> i64 {
    log_panics();
    let input = __take(ptr, len);
    ASKED.with(|a| a.borrow_mut().take());
    let outcome: Outcome<O> = match serde_json::from_slice::<I>(&input) {
        Ok(i) => match f(i) {
            Ok(o) => Outcome::Ok(o),
            Err(e) => asked_or_failed(spoken(e), ASKED.with(|a| a.borrow_mut().take())),
        },
        Err(e) => Outcome::Err(format!("bad input: {e}")),
    };
    __return_json(&outcome)
}

/// The SDK's errors that are constants, for plugins to compare with, in the language in use.
fn spoken(error: String) -> String {
    if [host::TOO_LARGE, host::PIECES_TOO_LARGE, host::REQUEST_TOO_LARGE, host::BYTES_NEED_NEWER, host::BUDGET_SPENT, GUIDE_KEPT].contains(&error.as_str()) { words::tr(&error) } else { error }
}

/// An error that carries what [`ask`] made is the ask, with whatever the plugin said around it;
/// any other error is a failure.
fn asked_or_failed<O>(error: String, asked: Option<Ask>) -> Outcome<O> {
    match asked {
        Some(ask) if error.contains(&ask.say) => Outcome::Ask(Ask { say: error, ..ask }),
        _ => Outcome::Err(error),
    }
}

/// Puts the language Lounge is shown in into use for the call that follows.
#[doc(hidden)]
pub fn __speak<P: Plugin>() {
    log_panics();
    let wanted = host::setting(LOCALE_SETTING).unwrap_or_else(|| words::SOURCE.to_string());
    words::speak(&wanted, &[P::locales(), LOCALES]);
}

/// The manifest in English, with what each language the plugin ships says for its text.
#[doc(hidden)]
pub fn __manifest<P: Plugin>() -> Manifest {
    log_panics();
    let shipped = [P::locales(), LOCALES];
    let mut manifest = words::in_language(words::SOURCE, &[], P::manifest);
    for (tag, _) in P::locales() {
        let theirs = words::in_language(tag, &shipped, P::manifest);
        let (english, said) = (manifest.shown_texts(), theirs.shown_texts());
        if english.len() != said.len() {
            continue;
        }
        let said: std::collections::BTreeMap<String, String> =
            english.iter().zip(&said).filter(|(english, said)| english != said).map(|(english, said)| (english.to_string(), said.to_string())).collect();
        if !said.is_empty() {
            manifest.locales.insert(tag.to_string(), said);
        }
    }
    manifest
}

/// Writes [`Plugin::locales`] inside a plugin's `impl`, from `locales/<tag>.po` beside its
/// `Cargo.toml`. With no tags it is the languages Lounge itself ships.
#[macro_export]
macro_rules! locales {
    () => {
        $crate::locales!("cs", "de", "es", "fil", "fr", "hu", "id", "it", "nl", "pl", "pt-BR", "pt-PT", "ro", "ru", "tr", "zh-CN", "zh-TW");
    };
    ($($tag:literal),+ $(,)?) => {
        fn locales() -> $crate::words::Catalogs {
            &[$(($tag, $crate::words::packed!(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $tag, ".po"))))),+]
        }
    };
}

/// A manifest's `icon` from a PNG file beside `Cargo.toml`: `icon: sdk::icon!("icon.png")`. The
/// picture is square, from 64 to 512 pixels a side and at most 64 KB.
#[macro_export]
macro_rules! icon {
    ($file:literal) => {
        Some($crate::base64_encode(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $file))))
    };
}

/// Exports the ABI entry points for a [`Plugin`] implementation.
#[macro_export]
macro_rules! export_plugin {
    ($plugin:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_alloc(len: i32) -> i32 {
            $crate::__alloc(len)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_free(ptr: i32, len: i32) {
            $crate::__free(ptr, len)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_manifest() -> i64 {
            $crate::__return_json(&$crate::Outcome::Ok($crate::__manifest::<$plugin>()))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_refresh(ptr: i32, len: i32) -> i64 {
            $crate::__speak::<$plugin>();
            $crate::__call(ptr, len, |ctx: $crate::RefreshContext| <$plugin as $crate::Plugin>::refresh(&ctx).map($crate::__rows_first))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_told(ptr: i32, len: i32) -> i64 {
            $crate::__speak::<$plugin>();
            $crate::__call(ptr, len, |told: Vec<$crate::Told>| <$plugin as $crate::Plugin>::told(&told))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_search(ptr: i32, len: i32) -> i64 {
            $crate::__speak::<$plugin>();
            $crate::__call(ptr, len, |q: $crate::SearchQuery| <$plugin as $crate::Plugin>::search(&q.query, q.limit))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_resolve(ptr: i32, len: i32) -> i64 {
            $crate::__speak::<$plugin>();
            $crate::__call(ptr, len, |a: String| <$plugin as $crate::Plugin>::resolve(&a))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_sheet(ptr: i32, len: i32) -> i64 {
            $crate::__speak::<$plugin>();
            $crate::__call(ptr, len, |id: String| <$plugin as $crate::Plugin>::sheet(&id))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lg_chat(ptr: i32, len: i32) -> i64 {
            $crate::__speak::<$plugin>();
            $crate::__call(ptr, len, |request: $crate::ChatRequest| <$plugin as $crate::Plugin>::chat(&request))
        }
    };
}

/// What the host lets a plugin do.
pub mod host {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    mod raw {
        #[link(wasm_import_module = "lounge")]
        unsafe extern "C" {
            pub fn fetch(ptr: i32, len: i32) -> i64;
            pub fn kv_get(ptr: i32, len: i32) -> i64;
            pub fn kv_set(kp: i32, kl: i32, vp: i32, vl: i32);
            pub fn kv_delete(ptr: i32, len: i32);
            pub fn now() -> i64;
            pub fn log(level: i32, ptr: i32, len: i32);
            pub fn secret(ptr: i32, len: i32) -> i64;
            pub fn setting(ptr: i32, len: i32) -> i64;
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn pass(bytes: &[u8]) -> (i32, i32) {
        (bytes.as_ptr() as i32, bytes.len() as i32)
    }

    #[cfg(target_arch = "wasm32")]
    fn take(packed: i64) -> Option<Vec<u8>> {
        let (ptr, len) = unpack(packed);
        if len == 0 { None } else { Some(__take(ptr as i32, len as i32)) }
    }

    /// Perform an HTTP request. The host refuses hosts outside the manifest's allow list. Any
    /// address in an error has its query string and password taken out.
    pub fn fetch(request: &HttpRequest) -> Result<HttpResponse, String> {
        // A Lounge that does not say its version would drop the bytes and send an empty body.
        if request.body_base64.is_some() && lounge_version().is_none() {
            return Err(BYTES_NEED_NEWER.to_string());
        }
        sent(request).map_err(refusal)
    }

    #[cfg(target_arch = "wasm32")]
    fn sent(request: &HttpRequest) -> Result<HttpResponse, String> {
        let req = serde_json::to_vec(request).map_err(|e| e.to_string())?;
        let (p, l) = pass(&req);
        let out = take(unsafe { raw::fetch(p, l) }).ok_or_else(|| "no response from host".to_string())?;
        drop(req);
        crate::wire::read_response(out)
    }

    /// Off the TV a fetch is answered by the [crate::testing::Host] of the test in progress.
    #[cfg(not(target_arch = "wasm32"))]
    fn sent(request: &HttpRequest) -> Result<HttpResponse, String> {
        crate::testing::fetch(request)
    }

    pub use crate::pieces::{fetch_as_it_comes, fetch_in_pieces, Pieces, PIECES_LET_GO, PIECES_TOO_LARGE};

    /// What a request says beside itself when its answer is wanted in pieces and unpacked.
    #[cfg(target_arch = "wasm32")]
    #[derive(serde::Serialize)]
    struct InPiecesOf<'a> {
        #[serde(flatten)]
        request: &'a HttpRequest,
        #[serde(flatten)]
        asks: InPieces,
    }

    /// Sends `request` asking for its answer in pieces, each as soon as it comes when
    /// `as_it_comes`, and returns the answer with whether its body follows so.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn asked_in_pieces(request: &HttpRequest, as_it_comes: bool) -> Result<(HttpResponse, bool), String> {
        let req = serde_json::to_vec(&InPiecesOf { request, asks: InPieces { in_pieces: true, unpacked: true, as_it_comes } }).map_err(|e| e.to_string())?;
        let (p, l) = pass(&req);
        let out = take(unsafe { raw::fetch(p, l) }).ok_or_else(|| "no response from host".to_string())?;
        drop(req);
        crate::wire::read_answer(out)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn asked_in_pieces(request: &HttpRequest, _as_it_comes: bool) -> Result<(HttpResponse, bool), String> {
        crate::testing::fetch_in_pieces(request)
    }

    /// The TV's next answer about the body being read in pieces, with its leading byte.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn piece() -> Option<Vec<u8>> {
        let (p, l) = pass(lounge_plugin_api::PIECE_SETTING.as_bytes());
        take(unsafe { raw::setting(p, l) })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn piece() -> Option<Vec<u8>> {
        crate::testing::piece()
    }

    /// The host's refusal of a fetch as the plugin reads it: the limits as their constants,
    /// anything else with its addresses redacted.
    pub(crate) fn refusal(e: String) -> String {
        if e == lounge_plugin_api::REQUEST_TOO_LARGE {
            REQUEST_TOO_LARGE.to_string()
        } else if e.contains("body is larger than") {
            TOO_LARGE.to_string()
        } else if e.starts_with("fetch budget ") {
            BUDGET_SPENT.to_string()
        } else {
            crate::redact(&e)
        }
    }

    /// Whether an error `fetch` returned says that the server's certificate is not one Lounge
    /// trusts, on any version of it. [`untrusted`](crate::untrusted) tells the person what to do.
    pub fn is_untrusted(error: &str) -> bool {
        error.contains(lounge_plugin_api::UNTRUSTED_CERTIFICATE)
    }

    /// Whether an error `fetch` returned says that the server took too long to answer.
    pub fn is_slow(error: &str) -> bool {
        error.contains(lounge_plugin_api::TOO_SLOW)
    }

    /// Whether an error `fetch` returned says that the manifest does not let the plugin reach
    /// that host, as when an address in a setting names another server.
    pub fn is_off_the_list(error: &str) -> bool {
        error.contains(lounge_plugin_api::OFF_THE_LIST)
    }

    /// Whether an error from reading an answer in pieces says that the body is a gzip file
    /// that does not unpack. What unpacked of it was handed over first.
    pub fn is_not_unpacked(error: &str) -> bool {
        error.contains(lounge_plugin_api::NOT_UNPACKED)
    }

    /// The error `fetch` returns when a request is bigger than the host lets a plugin send.
    pub const REQUEST_TOO_LARGE: &str = mark!("The request is larger than the 1 MB a plugin may send.");

    /// The error `fetch` returns for a body of bytes on a Lounge too old to send one.
    pub const BYTES_NEED_NEWER: &str = mark!("This needs a newer Lounge than this TV has. Update Lounge, then try again.");

    /// The error `fetch` returns when an answer is bigger than the host lets a plugin read.
    pub const TOO_LARGE: &str = mark!("The answer is larger than the 8 MB a plugin may read.");

    /// The error `fetch` returns once a call has made all the requests, or waited all the time,
    /// the host allows it.
    pub const BUDGET_SPENT: &str = mark!("The plugin reached the most it may fetch in one refresh, so it stopped early. It tries again in a few minutes.");

    /// GET a URL and return the body, failing on non-2xx.
    pub fn get_text(url: &str) -> Result<String, String> {
        let r = fetch(&HttpRequest::get(url))?;
        if !r.ok() {
            return Err(t!("The server at {address} answered with error {status}. Check the address, then try again.", address = crate::address(url), status = r.status));
        }
        Ok(if r.body_base64.is_some() { String::from_utf8_lossy(&crate::body_bytes(r)).into_owned() } else { r.body })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn kv_get(key: &str) -> Option<Vec<u8>> {
        let (p, l) = pass(key.as_bytes());
        take(unsafe { raw::kv_get(p, l) })
    }

    /// An empty value reads as none, as on the TV, which also stops a call that names a key
    /// over its limit.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn kv_get(key: &str) -> Option<Vec<u8>> {
        assert!(key.len() <= KV_KEY_BYTES, "kv key too long: {} bytes", key.len());
        crate::testing::with(|host| host.kv.get(key).cloned()).flatten().filter(|value| !value.is_empty())
    }

    pub fn kv_get_string(key: &str) -> Option<String> {
        kv_get(key).and_then(|v| String::from_utf8(v).ok())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn kv_set(key: &str, value: &[u8]) {
        let (kp, kl) = pass(key.as_bytes());
        let (vp, vl) = pass(value);
        unsafe { raw::kv_set(kp, kl, vp, vl) }
    }

    /// The TV stops a call that stores a value or names a key over its limit, so the stand-in
    /// panics. Like the TV it keeps no new key once the store holds [`KV_KEYS`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn kv_set(key: &str, value: &[u8]) {
        assert!(value.len() <= KV_VALUE_BYTES, "kv value too large: {key} is {} bytes", value.len());
        assert!(key.len() <= KV_KEY_BYTES, "kv key too long: {} bytes", key.len());
        crate::testing::with(|host| {
            if host.kv.len() < KV_KEYS || host.kv.contains_key(key) {
                host.kv.insert(key.to_string(), value.to_vec());
            }
        });
    }

    /// The longest value the store keeps, in bytes. A call that stores a longer one is stopped.
    pub const KV_VALUE_BYTES: usize = 256 * 1024;
    /// The longest key the store takes, in bytes. Any call that names a longer one is stopped.
    pub const KV_KEY_BYTES: usize = 256;
    /// How many keys a plugin's store holds. A new key past that is not kept.
    pub const KV_KEYS: usize = 256;

    /// [`kv_set`] for a value that may be too large to keep: says false and stores nothing
    /// where `kv_set` would have the TV stop the call. True says only that the key and the
    /// value are within their sizes, since a new key in a full store is still not kept.
    pub fn kv_try_set(key: &str, value: &[u8]) -> bool {
        let fits = key.len() <= KV_KEY_BYTES && value.len() <= KV_VALUE_BYTES;
        if fits {
            kv_set(key, value);
        }
        fits
    }

    #[cfg(target_arch = "wasm32")]
    pub fn kv_delete(key: &str) {
        let (p, l) = pass(key.as_bytes());
        unsafe { raw::kv_delete(p, l) }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn kv_delete(key: &str) {
        assert!(key.len() <= KV_KEY_BYTES, "kv key too long: {} bytes", key.len());
        crate::testing::with(|host| host.kv.remove(key));
    }

    #[cfg(target_arch = "wasm32")]
    pub fn now_ms() -> i64 {
        unsafe { raw::now() }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn now_ms() -> i64 {
        crate::testing::with(|host| host.now_ms).unwrap_or(0)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn log(level: i32, message: &str) {
        let (p, l) = pass(message.as_bytes());
        unsafe { raw::log(level, p, l) }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn log(level: i32, message: &str) {
        let tag = ["debug", "info", "warn", "error"].get(level as usize).unwrap_or(&"log");
        crate::testing::with(|host| host.logs.push(format!("{tag}: {message}")));
    }

    #[cfg(target_arch = "wasm32")]
    pub fn secret(key: &str) -> Option<String> {
        let (p, l) = pass(key.as_bytes());
        take(unsafe { raw::secret(p, l) }).and_then(|v| String::from_utf8(v).ok())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn secret(key: &str) -> Option<String> {
        crate::testing::with(|host| host.secret(key)).flatten()
    }

    #[cfg(target_arch = "wasm32")]
    fn raw_setting(key: &str) -> Option<String> {
        let (p, l) = pass(key.as_bytes());
        take(unsafe { raw::setting(p, l) }).and_then(|v| String::from_utf8(v).ok())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn raw_setting(key: &str) -> Option<String> {
        crate::testing::with(|host| host.setting(key)).flatten()
    }

    pub fn setting(key: &str) -> Option<String> {
        raw_setting(key).filter(|s| !s.trim().is_empty())
    }

    /// Tells the TV the words of the answer `chat` is writing, all of them so far each time,
    /// so the screen can show them before the answer is whole. An empty string takes them
    /// back. Words past [`SAID_BYTES`] bytes are left off, and Lounge 1.2.5 and older take no notice.
    pub fn say(words: &str) {
        let mut end = words.len().min(lounge_plugin_api::SAID_BYTES);
        while !words.is_char_boundary(end) {
            end -= 1;
        }
        let _ = raw_setting(&format!("{}{}", lounge_plugin_api::SAID_SETTING, &words[..end]));
    }

    /// The address of this plugin's sign-in landing page on the TV, for a service to send the
    /// person's phone back to. None while the phone companion is off.
    pub fn callback() -> Option<String> {
        setting(lounge_plugin_api::CALLBACK_SETTING)
    }

    /// The query the landing page was last opened with, without its `?`. It is read once and
    /// then forgotten.
    pub fn take_callback() -> Option<String> {
        let query = kv_get_string(lounge_plugin_api::CALLBACK_KEY)?;
        kv_delete(lounge_plugin_api::CALLBACK_KEY);
        Some(query)
    }

    /// The version of the Lounge the plugin runs on, such as "1.2.0". None on Lounge 0.9.8 and
    /// older, which do not say.
    pub fn lounge_version() -> Option<String> {
        setting(lounge_plugin_api::LOUNGE_SETTING)
    }

    /// Whether the plugin runs on Lounge `version` or a newer one, for a plugin that does more
    /// where it can. A manifest's `min_lounge` is for one that cannot run on less.
    pub fn lounge_at_least(version: &str) -> bool {
        lounge_plugin_api::is_version(version) && lounge_version().is_some_and(|here| !lounge_plugin_api::version_older(&here, version))
    }

    /// How far the TV's clock is from UTC now, in minutes, in any call. None on Lounge 0.9.8 and
    /// older, where only `refresh` is told, in its context.
    pub fn utc_offset_minutes() -> Option<i32> {
        setting(lounge_plugin_api::UTC_OFFSET_SETTING)?.trim().parse().ok()
    }

    /// When the TV's clock next changes for daylight saving, in epoch milliseconds, and its
    /// minutes from UTC from then on. None where it never changes, and on Lounge 1.0.1 and older.
    pub fn next_utc_offset() -> Option<(i64, i32)> {
        let told = setting(lounge_plugin_api::NEXT_UTC_OFFSET_SETTING)?;
        let (at_ms, minutes) = told.trim().split_once(' ')?;
        Some((at_ms.parse().ok()?, minutes.parse().ok()?))
    }

    /// How far the TV's clock is from UTC at `at_ms`, in minutes, going by the offset now and
    /// the next change the TV knows of. `now` is the offset a refresh is given in its context.
    pub fn utc_offset_at(at_ms: i64, now: i32) -> i32 {
        match next_utc_offset() {
            Some((change_ms, then)) if at_ms >= change_ms => then,
            _ => now,
        }
    }

    /// How the clock of a time zone runs, by the zone's name in the time zone database, such as
    /// `Europe/Paris`: every change from 1970 to ten years on. None for a name the TV does not
    /// know, past the 64 zones one call may ask after, and on Lounge 1.1.1 and older.
    pub fn zone(name: &str) -> Option<lounge_plugin_api::ZoneClock> {
        if !lounge_plugin_api::is_zone_name(name) {
            return None;
        }
        lounge_plugin_api::ZoneClock::parse(&setting(&format!("{}{name}", lounge_plugin_api::ZONE_SETTING))?)
    }

    /// Whether the TV shows a 24-hour clock, for writing a time of day as the TV does. None on
    /// Lounge 1.0.1 and older, which do not say.
    pub fn clock_24h() -> Option<bool> {
        match setting(lounge_plugin_api::CLOCK_SETTING)?.trim() {
            "24" => Some(true),
            "12" => Some(false),
            _ => None,
        }
    }

    /// Which of the manifest's `for_apps` are on the TV, in the manifest's order, for a plugin
    /// whose items can open in more than one app. None on Lounge 1.0.3 and older, which do not say.
    pub fn installed_apps() -> Option<Vec<String>> {
        serde_json::from_str(&setting(lounge_plugin_api::APPS_SETTING)?).ok()
    }

    /// The device's tier, `a`, `b` or `c`, where `c` is the least able, in any call. None on
    /// Lounge 0.9.8 and older, where only `refresh` is told, in its context.
    pub fn tier() -> Option<String> {
        setting(lounge_plugin_api::TIER_SETTING)
    }

    /// The ids of this plugin's rows the person keeps off the home, declared or made at a
    /// refresh, in any call. Empty on Lounge 0.9.8 and older, which do not say.
    pub fn hidden_rows() -> Vec<String> {
        setting(lounge_plugin_api::HIDDEN_ROWS_SETTING).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
    }

    /// 32 bytes of chance, new at every call, for a sign-in's verifier or state. None on Lounge
    /// 0.9.8 and older, which have none to give.
    pub fn random() -> Option<[u8; 32]> {
        let hex = setting(lounge_plugin_api::RANDOM_SETTING)?;
        let mut bytes = [0u8; 32];
        if hex.len() != 64 {
            return None;
        }
        for (byte, pair) in bytes.iter_mut().zip(hex.as_bytes().chunks(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
        }
        Some(bytes)
    }

    /// A setting's value, or [crate::not_set] for `label`, the field's name as it reads inside a
    /// sentence, such as "server address".
    pub fn required_setting(key: &str, label: &str) -> Result<String, String> {
        setting(key).ok_or_else(|| crate::not_set(label))
    }

    /// A password's value, or [crate::not_set] for `label` when it is missing or only spaces.
    pub fn required_secret(key: &str, label: &str) -> Result<String, String> {
        secret(key).filter(|value| !value.trim().is_empty()).ok_or_else(|| crate::not_set(label))
    }

    /// A server address from setting `key`, as [crate::server_address] tidies it.
    pub fn server_setting(key: &str, label: &str) -> Result<String, String> {
        Ok(crate::server_address(&required_setting(key, label)?))
    }
}

mod pieces;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;

#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => { $crate::host::log($crate::LOG_INFO, &format!($($arg)*)) };
}

#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => { $crate::host::log($crate::LOG_WARN, &format!($($arg)*)) };
}

#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => { $crate::host::log($crate::LOG_ERROR, &format!($($arg)*)) };
}

/// Days-from-civil (Howard Hinnant) so plugins can turn dates into epoch milliseconds without a
/// calendar crate.
pub fn epoch_ms(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: u32, utc_offset_minutes: i32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    (days * 86_400 + hour as i64 * 3600 + minute as i64 * 60 + second as i64 - utc_offset_minutes as i64 * 60) * 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ask_travels_as_itself_and_any_other_error_as_a_failure() {
        let said = sign_in("https://plex.tv/link", "25Q4");
        assert_eq!(said, "Sign in: on your phone open plex.tv/link and enter 25Q4, then press Refresh now here.");
        let asked = ASKED.with(|a| a.borrow_mut().take());
        // The plugin may say more around the sentence.
        let Outcome::Ask(ask) = asked_or_failed::<()>(format!("That code ran out. {said}"), asked.clone()) else { panic!("not an ask") };
        assert_eq!(ask.say, format!("That code ran out. {said}"));
        assert_eq!((ask.link.as_deref(), ask.code.as_deref(), ask.after), (Some("https://plex.tv/link"), Some("25Q4"), None));
        assert_eq!(asked_or_failed::<()>("Something else broke".into(), asked), Outcome::Err("Something else broke".into()));
        assert_eq!(asked_or_failed::<()>("plain".into(), None), Outcome::Err("plain".into()));
        assert_eq!(serde_json::to_string(&Outcome::<()>::Ask(Ask { say: "Wait".into(), ..Default::default() })).unwrap(), r#"{"ask":{"say":"Wait"}}"#);
        // The sentence names the page as it is read out; the link keeps what it carries.
        assert_eq!(sign_in("https://www.twitch.tv/activate?device-code=ABCD", "ABCD"), "Sign in: on your phone open www.twitch.tv/activate and enter ABCD, then press Refresh now here.");
        assert_eq!(sign_in("https://simkl.com/pin/", "B-1"), "Sign in: on your phone open simkl.com/pin and enter B-1, then press Refresh now here.");
        let twitch = ASKED.with(|a| a.borrow_mut().take()).unwrap();
        assert!(twitch.watch && twitch.link.as_deref() == Some("https://simkl.com/pin/") && twitch.code_key.is_none());
        // A code the plugin keeps names its key, so the TV can have it dropped.
        assert_eq!(sign_in_kept("https://plex.tv/link", "25Q4", "pin"), said);
        let kept = ASKED.with(|a| a.borrow_mut().take()).unwrap();
        assert_eq!(serde_json::to_string(&Outcome::<()>::Ask(Ask { say: "Wait".into(), ..kept })).unwrap(), r#"{"ask":{"say":"Wait","link":"https://plex.tv/link","code":"25Q4","watch":true,"code_key":"pin"}}"#);
    }

    #[test]
    fn a_refresh_s_rows_are_sent_before_its_items() {
        let item = |id: &str| Item { id: id.into(), title: id.into(), ..Default::default() };
        let sent = __rows_first(vec![item("a"), Item::new_row("r1", "One"), item("b"), Item::new_row("r2", "Two")]);
        assert_eq!(sent.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["r1", "r2", "a", "b"]);
    }

    #[test]
    fn epoch_matches_known_dates() {
        assert_eq!(epoch_ms(1970, 1, 1, 0, 0, 0, 0), 0);
        assert_eq!(epoch_ms(2000, 3, 1, 0, 0, 0, 0), 951_868_800_000);
        assert_eq!(epoch_ms(2026, 10, 19, 0, 15, 0, 0), 1_792_368_900_000);
        assert_eq!(epoch_ms(2026, 10, 19, 10, 15, 0, 600), 1_792_368_900_000);
    }

    // Pointers are 32-bit only on wasm; natively the i32 ABI would truncate them.
    #[cfg(target_arch = "wasm32")]
    #[test]
    fn alloc_and_free_roundtrip() {
        let p = __alloc(16);
        assert_ne!(p, 0);
        __free(p, 16);
        let packed = __return_json(&Outcome::Ok(1u8));
        let (ptr, len) = unpack(packed);
        let bytes = __take(ptr as i32, len as i32);
        assert_eq!(bytes, br#"{"ok":1}"#);
    }
}

/// "2026-10-17T02:09:23+00:00", "2026-10-18T22:11:00.0000000Z" or a date with a space → epoch
/// milliseconds. Fractions are kept to the millisecond; a missing zone means UTC. Anything else,
/// including text that is not ASCII where digits belong, gives `None`.
pub fn parse_iso8601(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    let num = |at: usize, len: usize| -> Option<u32> {
        let digits = b.get(at..at + len)?;
        digits.iter().all(u8::is_ascii_digit).then(|| digits.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0')))
    };
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hour, minute, second) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 24 || minute > 59 || second > 60 {
        return None;
    }
    let mut at = 19;
    let mut millis = 0;
    if matches!(b.get(at), Some(b'.' | b',')) {
        let start = at + 1;
        at = start;
        while b.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if at == start {
            return None;
        }
        millis = b[start..at].iter().chain(b"00").take(3).fold(0, |n, d| n * 10 + i64::from(d - b'0'));
    }
    let offset_minutes = match b.get(at) {
        None | Some(b'Z' | b'z') => 0,
        Some(sign @ (b'+' | b'-')) => {
            let hh = num(at + 1, 2)?;
            let mm = if b.get(at + 3) == Some(&b':') { num(at + 4, 2)? } else { num(at + 3, 2).unwrap_or(0) };
            let v = (hh * 60 + mm) as i32;
            if *sign == b'-' { -v } else { v }
        }
        _ => return None,
    };
    Some(epoch_ms(i64::from(year), month, day, hour, minute, second, offset_minutes) + millis)
}

#[cfg(test)]
mod iso_tests {
    use super::parse_iso8601;

    #[test]
    fn every_common_shape() {
        assert_eq!(parse_iso8601("2026-10-17T02:09:23+00:00"), Some(1792202963000));
        assert_eq!(parse_iso8601("2026-10-17T02:09:23.250Z"), Some(1792202963250));
        assert_eq!(parse_iso8601("2026-10-17T02:09:23.5Z"), Some(1792202963500));
        assert_eq!(parse_iso8601("2026-10-17T12:09:23+10:00"), Some(1792202963000));
        assert_eq!(parse_iso8601("2026-10-17T12:09:23+1000"), Some(1792202963000));
        assert_eq!(parse_iso8601("2026-10-16T22:09:23-04:00"), Some(1792202963000));
        assert_eq!(parse_iso8601("2026-10-17 02:09:23"), Some(1792202963000));
        assert_eq!(parse_iso8601("2026-10-18T22:11:00.0000000Z"), Some(1792361460000));
        assert_eq!(parse_iso8601("yesterday"), None);
    }

    #[test]
    fn malformed_input_gives_none_instead_of_panicking() {
        for bad in [
            "2026-10-1ÄT02:09:23Z",
            "２０２６-10-17T02:09:23Z",
            "2026-10-17T02:09:2é",
            "2026-10-17T02:09:23+1é:00",
            "2026-10-17T02:09:23.Z",
            "2026-13-17T02:09:23Z",
            "2026-+1-17T02:09:23Z",
            "2026-10-17X02:09:23Z",
            "2026-10-17T02:09:23 garbage",
            "ééééééééééééééééééééé",
            "",
        ] {
            assert_eq!(parse_iso8601(bad), None, "{bad:?}");
        }
    }
}

/// A server address as people type it, ready to put paths after: trimmed, with a scheme when
/// none was given and without a trailing slash, so "192.168.0.10:8096" works. A name out on the
/// internet gets `https://`, so a key or token is not sent to it in the clear; anything else
/// gets `http://`, as home servers answer.
pub fn server_address(value: &str) -> String {
    let address = value.trim().trim_end_matches('/');
    if address.contains("://") {
        address.to_string()
    } else if out_on_the_internet(address) {
        format!("https://{address}")
    } else {
        format!("http://{address}")
    }
}

/// Endings of names on the internet, beside the two-letter ones of countries. A name made up
/// for a home network ends otherwise and keeps `http://`.
const PUBLIC_ENDINGS: [&str; 30] = [
    "com", "org", "net", "info", "xyz", "dev", "app", "cloud", "casa", "tech", "online", "site", "live", "link", "pro", "network", "family", "house", "media", "zone", "space", "world",
    "top", "one", "page", "systems", "biz", "name", "club", "fun",
];

/// Whether an address typed with no scheme is a server out on the internet that answers over
/// https: port 443 whatever the name, or a name with a public ending and no port. A name with
/// another port keeps `http://`, since a home server reached by its own name is often plain.
fn out_on_the_internet(address: &str) -> bool {
    let host = address.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default().to_ascii_lowercase();
    if host.ends_with(":443") {
        return true;
    }
    let host = host.trim_end_matches('.');
    let Some((_, ending)) = host.rsplit_once('.') else { return false };
    let country = ending.len() == 2 && ending.bytes().all(|b| b.is_ascii_lowercase());
    !host.contains(':') && (country || PUBLIC_ENDINGS.contains(&ending))
}

const GUIDE_SHOWN_KEY: &str = "sdk:guide_shown";

/// Notes that this refresh published a guide, which [`last_guide_still_showing`] looks for.
pub fn guide_shown(ctx: &RefreshContext) {
    host::kv_set(GUIDE_SHOWN_KEY, ctx.now_ms.to_string().as_bytes());
}

/// Whether a guide an earlier refresh published still reaches into the window. A refresh whose
/// guide failed should then fail as well, so the TV keeps that guide instead of showing none; a
/// guide that never came through leaves the channels to show without one.
pub fn last_guide_still_showing(ctx: &RefreshContext) -> bool {
    guide_reaches(host::kv_get_string(GUIDE_SHOWN_KEY).and_then(|v| v.parse().ok()), ctx)
}

const GUIDE_FROM_KEY: &str = "sdk:guide_from";

/// Notes that this refresh published a guide, and the settings it was made `from`, which
/// [`last_guide_still_showing_from`] looks for. Only a sum of them is kept.
pub fn guide_shown_from(ctx: &RefreshContext, from: &str) {
    guide_shown(ctx);
    host::kv_set(GUIDE_FROM_KEY, sum(from).as_bytes());
}

/// Whether a guide published earlier from these same settings still reaches into the window.
/// After a setting has changed, a refresh whose guide failed goes ahead without one, so the
/// change is not held back by a guide made before it.
pub fn last_guide_still_showing_from(ctx: &RefreshContext, from: &str) -> bool {
    // A guide noted before the settings were summed counts as made from these.
    last_guide_still_showing(ctx) && host::kv_get_string(GUIDE_FROM_KEY).is_none_or(|kept| kept == sum(from))
}

/// Notes that this refresh goes on without a guide, so a later one does not hold on to a guide
/// that is no longer on show.
pub fn no_guide_shown() {
    host::kv_delete(GUIDE_SHOWN_KEY);
    host::kv_delete(GUIDE_FROM_KEY);
}

/// A short sum of `text`, to tell whether it has changed without keeping it.
pub fn sum(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{hash:016x}")
}

fn guide_reaches(shown_ms: Option<i64>, ctx: &RefreshContext) -> bool {
    shown_ms.is_some_and(|t| ctx.now_ms - t < i64::from(ctx.window_hours.max(1)) * 3_600_000)
}

/// Whether something added at `added_ms` arrived within the past week, the span a New badge
/// stands for.
pub fn new_this_week(added_ms: Option<i64>, now_ms: i64) -> bool {
    added_ms.is_some_and(|t| (0..7 * 86_400_000).contains(&(now_ms - t)))
}

/// The error for a refresh that failed only because its guide did.
pub const GUIDE_KEPT: &str = mark!("The guide didn't come through, so the TV is showing the last one it had. It tries again in a few minutes.");

/// `text` as it may stand anywhere in an address: letters, digits and `-._~` as they are, and
/// every other byte as `%XX`, a space as `%20`.
pub fn url_encode(text: &str) -> String {
    percent_encode(text, false)
}

/// [`url_encode`] with a space written as `+`, the way a form sends it in a query string.
pub fn url_encode_plus(text: &str) -> String {
    percent_encode(text, true)
}

fn percent_encode(text: &str, plus: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' if plus => out.push('+'),
            _ => {
                out.push('%');
                out.push(HEX[usize::from(b >> 4)] as char);
                out.push(HEX[usize::from(b & 15)] as char);
            }
        }
    }
    out
}

/// `url` without its query string, fragment, user name or password, for messages people read.
pub fn redact_url(url: &str) -> String {
    let (scheme, rest) = match url.find("://") {
        Some(i) => url.split_at(i + 3),
        None => ("", url),
    };
    let cut = rest.find(['?', '#']);
    let kept = &rest[..cut.unwrap_or(rest.len())];
    let (authority, path) = kept.split_at(kept.find('/').unwrap_or(kept.len()));
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    format!("{scheme}{host}{path}{}", if cut.is_some() { "?…" } else { "" })
}

/// `text` with every address in it passed through [`redact_url`], whatever its scheme and
/// however the scheme is written.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        // An address starts at its scheme, the letters just before the colon.
        let scheme = rest[..at].bytes().rev().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')).count();
        let tail = &rest[at - scheme..];
        let end = if scheme == 0 { 3 } else { tail.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')')).unwrap_or(tail.len()) };
        out.push_str(&rest[..at - scheme]);
        if scheme == 0 { out.push_str(&tail[..end]) } else { out.push_str(&redact_url(&tail[..end])) }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// The server in `url` as an error on the TV names it: host, port and path, without the scheme,
/// password or query.
pub fn address(url: &str) -> String {
    let url = redact_url(url);
    url.split_once("://").map_or(url.as_str(), |(_, rest)| rest).trim_end_matches('/').to_string()
}

/// The error for a server the user named that could not be reached.
pub fn didnt_answer(service: &str, url: &str) -> String {
    t!("{service} didn't answer at {address}. Check the server, then try again.", service = service, address = address(url))
}

/// The error for a server the user named whose certificate Lounge does not trust, as
/// [`host::is_untrusted`] finds.
pub fn untrusted(url: &str) -> String {
    // Translators: {address} is a server's address, such as nas:8920. A public authority is one that signs certificates for websites, such as Let's Encrypt.
    t!("Lounge couldn't trust the certificate of the server at {address}. Use the server's http:// address, or give it a certificate from a public authority.", address = address(url))
}

/// The error for a server the user named that answered with HTTP `status`.
pub fn answered_error(service: &str, url: &str, status: u16) -> String {
    t!("{service} at {address} answered with error {status}. Check the server, then try again.", service = service, address = address(url), status = status)
}

/// The error for an address where something other than `service` answered.
pub fn wrong_server(service: &str, url: &str) -> String {
    // English says "an Emby server" and "a Plex server"; a translation reads the same for both.
    if service.starts_with(['A', 'E', 'I', 'O', 'U']) {
        t!("The server at {address} didn't answer like an {service} server. Check the server address in the plugin's settings.", address = address(url), service = service)
    } else {
        t!("The server at {address} didn't answer like a {service} server. Check the server address in the plugin's settings.", address = address(url), service = service)
    }
}

/// The error for an answer from `service` at `url` that the plugin cannot read.
pub fn unreadable(service: &str, url: &str) -> String {
    t!("{service} at {address} sent a reply this plugin can't read.", service = service, address = address(url))
}

/// The error for an online service that could not be reached.
pub fn offline(service: &str) -> String {
    t!("{service} didn't answer. Check the TV's internet connection, then try again.", service = service)
}

/// The error for an online service that answered with HTTP `status`.
pub fn online_error(service: &str, status: u16) -> String {
    t!("{service} answered with error {status}. Try again later.", service = service, status = status)
}

/// The error for a setting still to fill in. `label` is the field's name as it reads inside a
/// sentence, such as "server address".
pub fn not_set(label: &str) -> String {
    // Translators: {label} names a setting, already translated, such as "server address". Word the sentence so the name can stand as it is, for example after a colon.
    t!("Add the {label} in the plugin's settings.", label = label)
}

/// [`host::fetch`] from the `service` at `server`. A server that cannot be reached gives
/// [`didnt_answer`], one with a certificate Lounge does not trust gives [`untrusted`], and the
/// cause goes to the log. [`host::TOO_LARGE`], [`host::REQUEST_TOO_LARGE`],
/// [`host::BYTES_NEED_NEWER`] and [`host::BUDGET_SPENT`] come back unchanged.
pub fn fetch_from(service: &str, server: &str, request: &HttpRequest) -> Result<HttpResponse, String> {
    fetch_or(request, |why| if host::is_untrusted(why) { untrusted(server) } else { didnt_answer(service, server) })
}

/// [`fetch_from`] for an online service, which gives [`offline`] when it cannot be reached.
pub fn fetch_online(service: &str, request: &HttpRequest) -> Result<HttpResponse, String> {
    fetch_or(request, |_| offline(service))
}

fn fetch_or(request: &HttpRequest, unreachable: impl FnOnce(&str) -> String) -> Result<HttpResponse, String> {
    host::fetch(request).map_err(|e| {
        if [host::TOO_LARGE, host::REQUEST_TOO_LARGE, host::BYTES_NEED_NEWER, host::BUDGET_SPENT].contains(&e.as_str()) {
            return e;
        }
        warn!("{e}");
        unreachable(&e)
    })
}

/// A response's body as bytes. A base64 body is decoded where it lies, so a large one is held once.
pub fn body_bytes(response: HttpResponse) -> Vec<u8> {
    match response.body_base64 {
        Some(b64) => {
            let mut bytes = b64.into_bytes();
            let n = base64_decode_in_place(&mut bytes);
            bytes.truncate(n);
            bytes
        }
        None => response.body.into_bytes(),
    }
}

/// Decodes base64 into the front of `buf` and returns the decoded length; the output never
/// overtakes the input, so one buffer serves both.
fn base64_decode_in_place(buf: &mut [u8]) -> usize {
    let (mut w, mut acc, mut bits) = (0, 0u32, 0);
    for r in 0..buf.len() {
        let v = match buf[r] {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'a'..=b'z' => c - b'a' + 26,
            c @ b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            buf[w] = (acc >> bits) as u8;
            w += 1;
            acc &= (1 << bits) - 1;
        }
    }
    w
}

/// Where the first byte of `hay` that is one of `bytes` sits. The search takes eight bytes at a
/// time, which costs a plugin far less than looking at each byte, so it suits scanning a large
/// answer for the next quote or tag.
pub fn find_first_of(hay: &[u8], bytes: &[u8]) -> Option<usize> {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGHS: u64 = 0x8080_8080_8080_8080;
    let mut words = hay.chunks_exact(8);
    let mut at = 0;
    for word in &mut words {
        let word = u64::from_le_bytes([word[0], word[1], word[2], word[3], word[4], word[5], word[6], word[7]]);
        let mut found = 0;
        for &byte in bytes {
            // A high bit is set at each byte equal to `byte`. The lowest is exact; one above it can be set by a borrow.
            let diff = word ^ (ONES * u64::from(byte));
            found |= diff.wrapping_sub(ONES) & !diff & HIGHS;
        }
        if found != 0 {
            return Some(at + (found.trailing_zeros() / 8) as usize);
        }
        at += 8;
    }
    words.remainder().iter().position(|b| bytes.contains(b)).map(|i| at + i)
}

/// Reading the host's answer to `fetch` without copying the body: the body's JSON string is
/// unescaped inside the buffer the answer arrived in, which then becomes the body.
// Only an answer from the TV arrives as JSON, so off it nothing but the tests reads one.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod wire {
    use super::HttpResponse;
    use serde::Deserialize;
    use serde_json::value::RawValue;
    use std::collections::BTreeMap;

    #[derive(Deserialize)]
    enum Envelope<'a> {
        #[serde(rename = "ok", borrow)]
        Ok(Head<'a>),
        #[serde(rename = "err")]
        Err(String),
    }

    #[derive(Deserialize)]
    struct Head<'a> {
        status: u16,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(borrow, default)]
        body: Option<&'a RawValue>,
        #[serde(borrow, default)]
        body_base64: Option<&'a RawValue>,
        #[serde(default)]
        in_pieces: bool,
    }

    type Span = (usize, usize);

    pub fn read_response(json: Vec<u8>) -> Result<HttpResponse, String> {
        read_answer(json).map(|(response, _)| response)
    }

    /// The answer, and whether it says that its body follows in pieces.
    pub fn read_answer(json: Vec<u8>) -> Result<(HttpResponse, bool), String> {
        let origin = json.as_ptr() as usize;
        let (status, headers, body, body_base64, in_pieces) = {
            let head = match serde_json::from_slice::<Envelope>(&json).map_err(|e| format!("unreadable answer from the host: {e}"))? {
                Envelope::Ok(head) => head,
                Envelope::Err(e) => return Err(e),
            };
            let span = |raw: Option<&RawValue>| raw.map(|r| (r.get().as_ptr() as usize - origin, r.get().len()));
            (head.status, head.headers, span(head.body), span(head.body_base64), head.in_pieces)
        };
        let response = match body_base64 {
            Some(b64) => {
                let body = match body {
                    Some((at, len)) => serde_json::from_slice(&json[at..at + len]).map_err(|e| e.to_string())?,
                    None => String::new(),
                };
                HttpResponse { status, headers, body, body_base64: Some(string_in_place(json, b64)?) }
            }
            None => HttpResponse { status, headers, body: body.map(|b| string_in_place(json, b)).transpose()?.unwrap_or_default(), body_base64: None },
        };
        Ok((response, in_pieces))
    }

    /// The JSON string at `span` of `json`, unescaped into the same allocation.
    fn string_in_place(mut json: Vec<u8>, (at, len): Span) -> Result<String, String> {
        if len < 2 || json[at] != b'"' {
            return Err("unreadable answer from the host: the body is not a string".into());
        }
        let start = at + 1;
        let n = unescape_in_place(&mut json[start..at + len - 1])?;
        json.copy_within(start..start + n, 0);
        json.truncate(n);
        String::from_utf8(json).map_err(|_| "unreadable answer from the host: the body is not UTF-8".to_string())
    }

    /// Unescapes JSON string content into the front of `buf` and returns its new length. An
    /// escape is never shorter than what it stands for, so writing trails reading.
    fn unescape_in_place(buf: &mut [u8]) -> Result<usize, String> {
        let bad = || "unreadable answer from the host: bad escape".to_string();
        let hex = |buf: &[u8], at: usize| -> Option<u32> { u32::from_str_radix(std::str::from_utf8(buf.get(at..at + 4)?).ok()?, 16).ok() };
        let (mut r, mut w) = (0, 0);
        while r < buf.len() {
            let next = crate::find_first_of(&buf[r..], b"\\").map_or(buf.len(), |i| r + i);
            if w != r {
                buf.copy_within(r..next, w);
            }
            w += next - r;
            r = next;
            if r == buf.len() {
                break;
            }
            let escape = *buf.get(r + 1).ok_or_else(bad)?;
            r += 2;
            let c = match escape {
                b'"' => '"',
                b'\\' => '\\',
                b'/' => '/',
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let high = hex(buf, r).ok_or_else(bad)?;
                    r += 4;
                    let low = (buf.get(r..r + 2) == Some(b"\\u")).then(|| hex(buf, r + 2)).flatten().filter(|l| (0xDC00..0xE000).contains(l));
                    match low {
                        Some(low) if (0xD800..0xDC00).contains(&high) => {
                            r += 6;
                            char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)).unwrap_or('\u{FFFD}')
                        }
                        _ => char::from_u32(high).unwrap_or('\u{FFFD}'),
                    }
                }
                _ => return Err(bad()),
            };
            w += c.encode_utf8(&mut buf[w..w + c.len_utf8()]).len();
        }
        Ok(w)
    }
}

/// Calls `each` with every element of the JSON array in `json` in turn, so a long array is
/// never held whole.
pub fn for_each_in_array<'de, T: serde::Deserialize<'de>>(json: &'de str, each: impl FnMut(T)) -> Result<(), String> {
    struct Each<T, F>(F, std::marker::PhantomData<T>);
    impl<'de, T: serde::Deserialize<'de>, F: FnMut(T)> serde::de::Visitor<'de> for Each<T, F> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(mut self, mut seq: A) -> Result<(), A::Error> {
            while let Some(item) = seq.next_element()? {
                (self.0)(item);
            }
            Ok(())
        }
    }
    let mut de = serde_json::Deserializer::from_str(json);
    serde::Deserializer::deserialize_seq(&mut de, Each(each, std::marker::PhantomData)).map_err(|e| e.to_string())?;
    de.end().map_err(|e| e.to_string())
}

/// Drops items whose id came earlier, keeping the first, and returns how many went. A row and
/// an item may share an id, so rows are told apart from the rest.
pub fn dedup_ids(items: &mut Vec<Item>) -> usize {
    let before = items.len();
    let mut seen = HashSet::new();
    items.retain(|i| seen.insert((i.kind == ItemKind::Row, i.id.clone())));
    before - items.len()
}

/// The largest share `q` such that giving every channel `min(count, q)` entries stays within
/// `budget`.
pub fn fair_share(counts: &[usize], budget: usize) -> usize {
    let fits = |q: usize| counts.iter().map(|&c| c.min(q)).sum::<usize>() <= budget;
    let (mut lo, mut hi) = (0, counts.iter().copied().max().unwrap_or(0));
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(mid) { lo = mid } else { hi = mid - 1 }
    }
    lo
}

/// Keeps at most `budget` schedule items, shared evenly between channels. Each channel keeps
/// its earliest programmes, and what one channel cannot use goes to the others, earliest first.
/// With fewer places than channels, those that come first in `items` get one each. Repeated ids
/// are dropped.
pub fn fit_schedule(items: Vec<Item>, budget: usize) -> Vec<Item> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<Item>> = HashMap::new();
    let mut seen = HashSet::new();
    for item in items {
        if !seen.insert(item.id.clone()) {
            continue;
        }
        let channel = item.channel_id.clone().unwrap_or_default();
        groups
            .entry(channel)
            .or_insert_with_key(|c| {
                order.push(c.clone());
                Vec::new()
            })
            .push(item);
    }
    let start = |i: &Item| i.start_ms.unwrap_or(i64::MAX);
    for g in groups.values_mut() {
        g.sort_by_key(start);
    }
    let counts: Vec<usize> = order.iter().map(|c| groups[c].len()).collect();
    let share = fair_share(&counts, budget);
    let used: usize = counts.iter().map(|&c| c.min(share)).sum();
    let mut extra: Vec<(i64, usize)> = order.iter().enumerate().filter_map(|(n, c)| groups[c].get(share).map(|i| (start(i), n))).collect();
    // With fewer places than channels, the channels listed first get the one programme each.
    if share > 0 {
        extra.sort_unstable();
    }
    extra.truncate(budget - used);
    let extra: HashSet<usize> = extra.into_iter().map(|(_, n)| n).collect();
    let mut out = Vec::with_capacity(budget.min(seen.len()));
    for (n, c) in order.iter().enumerate() {
        let mut g = groups.remove(c).unwrap_or_default();
        g.truncate(share + usize::from(extra.contains(&n)));
        out.extend(g);
    }
    out
}

/// Gathers schedule items for at most `budget` places. Items are held per channel and trimmed
/// as they arrive to what could still be shown, so a long guide never piles up; `finish`
/// then shares the places out as [`fit_schedule`] does.
pub struct ScheduleBudget {
    budget: usize,
    order: Vec<String>,
    channels: HashMap<String, Vec<Item>>,
    held: usize,
}

impl ScheduleBudget {
    pub fn new(budget: usize) -> ScheduleBudget {
        ScheduleBudget { budget, order: Vec::new(), channels: HashMap::new(), held: 0 }
    }

    pub fn push(&mut self, item: Item) {
        let channel = item.channel_id.clone().unwrap_or_default();
        let order = &mut self.order;
        self.channels
            .entry(channel)
            .or_insert_with_key(|c| {
                order.push(c.clone());
                Vec::new()
            })
            .push(item);
        self.held += 1;
        if self.held > 2 * self.budget + self.order.len() + 256 {
            self.trim();
        }
    }

    /// Keeps each channel's earliest programmes up to one more than its fair share. The share
    /// only shrinks as items arrive, and no channel ends up with more than one past it.
    fn trim(&mut self) {
        let start = |i: &Item| i.start_ms.unwrap_or(i64::MAX);
        for list in self.channels.values_mut() {
            list.sort_by_key(start);
            list.dedup_by(|a, b| a.id == b.id);
        }
        let counts: Vec<usize> = self.order.iter().map(|c| self.channels[c].len()).collect();
        let keep = fair_share(&counts, self.budget) + 1;
        for list in self.channels.values_mut() {
            list.truncate(keep);
        }
        self.held = self.channels.values().map(Vec::len).sum();
    }

    pub fn finish(mut self) -> Vec<Item> {
        let items = self.order.iter().flat_map(|c| self.channels.remove(c).unwrap_or_default()).collect();
        fit_schedule(items, self.budget)
    }
}

#[cfg(test)]
mod helper_tests;
