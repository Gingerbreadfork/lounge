//! Plugins inside the core: bundles live under `<data_dir>/plugins/<id>/`, their key-values and
//! settings in the store. A few threads run refreshes on a schedule or on demand and hand the
//! items to the worker; one answers searches and one answers tile presses, so none waits on another.

use crate::{now_ms, screensavers, worker, Inner, PluginInfo, PluginSettingInfo, PluginSettingOption};
use lounge_plugin_api::{valid_plugin_id, version_older, Deed, NeedsNewer, PublishedRow, Told, Action, Ask, ChatReply, ChatRequest, HttpRequest, HttpResponse, Item as ApiItem, ItemKind as ApiItemKind, Kind, Manifest, RefreshContext, Sheet};
use lounge_plugins::bundle::Bundle;
use lounge_plugins::host::{kept, kept_results, kept_sheet, rowless, Host, Kept, Limits, LoadedPlugin, Services, Stop, MAX_ARTWORK_BYTES, SEARCH_LIMIT, WINDOW_HOURS};
use lounge_plugins::http::{host_permitted, reach, redact, Fetcher, Reach, Refusal};
use lounge_store::PluginRow;
use lounge_words::{mark, t, tr};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

const LOG_LINES: usize = 200;
const LOG_LINE_BYTES: usize = 4096;
/// A wallpaper fills the panel, so its picture may be as large as the decoder will take.
const MAX_WALLPAPER_BYTES: usize = lounge_artwork::MAX_SOURCE_BYTES as usize;
/// What one refresh may download: new pictures, their bytes, and the time it may spend.
const ART_DOWNLOADS: usize = 600;
const ART_BYTES: u64 = 192 * 1024 * 1024;
const ART_TIME: Duration = Duration::from_secs(120);
const ART_THREADS: usize = 4;
/// The time a search's pictures may take.
const SEARCH_ART_TIME: Duration = Duration::from_secs(4);
/// How many plugins refresh at once, so one waiting on a server that is off does not hold up the rest.
const REFRESH_WORKERS: usize = 2;
/// How many addresses of one plugin's live pictures are remembered, across the TV and its phones.
const LIVE_KEPT: usize = 8;
/// Most live pictures named by one plugin's tiles whose headers are remembered.
const MAX_TILE_LIVE: usize = 256;

/// The file in a plugin's folder that keeps the headers of the live pictures its tiles name.
const TILE_LIVE_FILE: &str = "live.json";

/// The headers of the live pictures one plugin's tiles name outright, by address: those of
/// its last refresh and of its last search. `read` says the refresh's were read from its
/// folder, and `unsaved` that the last write of them there failed.
#[derive(Default)]
struct TileLive {
    refresh: HashMap<String, BTreeMap<String, String>>,
    search: HashMap<String, BTreeMap<String, String>>,
    read: bool,
    unsaved: bool,
}

/// A live picture a press opened: its address, the action that gave it, and the headers to
/// fetch it with.
struct LiveShown {
    url: String,
    action: String,
    headers: BTreeMap<String, String>,
}
/// How many sheets given to phones are remembered.
const PHONE_SHEETS_KEPT: usize = 8;
/// How long a loaded module is kept after its last use. Loading one again is quick, and a plugin
/// that refreshes every few seconds while it waits on a sign-in stays loaded.
const MODULE_KEPT: Duration = Duration::from_secs(120);

pub(crate) enum PluginJob {
    Refresh(String),
    /// Word is waiting for this plugin of what the person did to its items.
    Told(String),
    Resolve {
        plugin: String,
        action: String,
        reply: crossbeam_channel::Sender<Result<Action, String>>,
    },
    Search {
        query: String,
        generation: u64,
        reply: crossbeam_channel::Sender<Vec<SearchGroup>>,
    },
    Sheet {
        plugin: String,
        id: String,
        reply: crossbeam_channel::Sender<Result<Sheet, String>>,
    },
    Chat {
        request: ChatRequest,
        reply: crossbeam_channel::Sender<Result<ChatReply, String>>,
        /// When the question was asked, so one nobody waits for any more is not put to the model.
        asked: Instant,
    },
}

/// A plugin and its state as the engine sees it.
#[derive(Clone, Debug)]
pub(crate) struct PluginEntry {
    pub id: String,
    /// The manifest as the language in use says it.
    pub manifest: Manifest,
    pub enabled: bool,
}

/// An item with its artwork already on disk, ready for the worker.
#[derive(Clone)]
pub(crate) struct ReadyItem {
    pub item: ApiItem,
    pub poster: Option<String>,
    pub thumbnail: Option<String>,
    pub logo: Option<String>,
}

/// One plugin's answer to a search, pictures downloaded.
pub(crate) struct SearchGroup {
    pub plugin: String,
    pub plugin_name: String,
    pub items: Vec<ReadyItem>,
}

/// A plugin's fetcher and where it was built to reach.
type Guarded = (Reach, Arc<Fetcher>);

/// One guarded fetcher per plugin, rebuilt when where it may reach changes.
#[derive(Default)]
pub(crate) struct Fetchers {
    map: Mutex<HashMap<String, Guarded>>,
}

impl Fetchers {
    fn for_plugin(&self, id: &str, manifest: &Manifest, setting: &dyn Fn(&str) -> Option<String>) -> Arc<Fetcher> {
        let reach = reach(manifest, setting);
        let mut map = self.map.lock();
        if let Some((built_for, f)) = map.get(id)
            && *built_for == reach
        {
            return Arc::clone(f);
        }
        let f = Arc::new(Fetcher::guarded(reach.clone()));
        map.insert(id.to_string(), (reach, Arc::clone(&f)));
        f
    }

    fn forget(&self, id: &str) {
        self.map.lock().remove(id);
    }
}

pub(crate) struct PluginManager {
    host: Host,
    dir: PathBuf,
    art_dir: PathBuf,
    /// Modules loaded for a call, each with when it was last used.
    loaded: Mutex<HashMap<String, (Arc<LoadedPlugin>, Instant)>>,
    logs: Arc<Mutex<HashMap<String, VecDeque<String>>>>,
    refresh_tx: crossbeam_channel::Sender<PluginJob>,
    calls_tx: crossbeam_channel::Sender<PluginJob>,
    resolve_tx: crossbeam_channel::Sender<PluginJob>,
    told_tx: crossbeam_channel::Sender<PluginJob>,
    sheet_tx: crossbeam_channel::Sender<PluginJob>,
    chat_tx: crossbeam_channel::Sender<PluginJob>,
    /// Tells the press thread a plugin did something on a press, so its tiles are read again.
    pressed_tx: crossbeam_channel::Sender<String>,
    /// Tells the rows thread a plugin's hidden rows changed, for a plugin that reads them.
    rows_tx: crossbeam_channel::Sender<String>,
    /// The plugins that have read their hidden rows since Lounge started.
    reads_hidden_rows: Mutex<HashSet<String>>,
    /// The plugins that have asked which of their apps are on the TV since Lounge started.
    reads_apps: Mutex<HashSet<String>>,
    /// When each such plugin's hidden rows last changed, while its refresh for that is still to come.
    rows_changed: Mutex<HashMap<String, Instant>>,
    /// The part of each plugin's sign-in page address that only the plugin is told.
    landings: Mutex<HashMap<String, String>>,
    /// The live pictures each plugin last opened.
    live: Mutex<HashMap<String, Vec<LiveShown>>>,
    /// The headers to send for each live picture a plugin's tiles name outright, by its address.
    tile_live: Mutex<HashMap<String, TileLive>>,
    /// The sheets last given to a phone, by plugin and sheet id, so a phone's press names a row.
    phone_sheets: Mutex<Vec<((String, String), crate::PluginSheet)>>,
    /// Ends the schedule's sleep early, when what it sleeps until may have changed.
    wake_tx: crossbeam_channel::Sender<()>,
    /// When each plugin was last pressed, while its refresh for that is still to come.
    pressed: Mutex<HashMap<String, Instant>>,
    /// What each fast plugin's last refresh brought, so its log says so only when that changes.
    quiet_log: Mutex<HashMap<String, (usize, i64)>>,
    fetchers: Arc<Fetchers>,
    services: Arc<CoreServices>,
    /// The newest search; older ones answer with nothing, and one still running is stopped.
    pub search_generation: Arc<AtomicU64>,
    /// Held through an install, so two of one id cannot both pass the publisher check.
    pub installing: Mutex<()>,
    refreshes: Mutex<Refreshes>,
    /// When refreshes ran that the store could not record, so those plugins are not due at once.
    unrecorded_refresh: Mutex<HashMap<String, i64>>,
    /// What each plugin has yet to be told of.
    untold: Mutex<HashMap<String, Untold>>,
    /// The plugins being told now, so each hears one batch at a time and in order.
    telling: Mutex<HashSet<String>>,
    /// Each plugin's icon file once it has been looked for, and nothing for a plugin without one.
    icons: Mutex<HashMap<String, Option<String>>>,
    /// What each plugin waits on the person for, from its last refresh.
    pub(crate) asks: Mutex<HashMap<String, PendingAsk>>,
    /// Numbers the watches kept on plugins that ask, so each sleeping thread knows its own.
    ask_watches: AtomicU64,
    /// When the page of each plugin that asks was first and last seen open, this time it is open.
    ask_pages: Mutex<HashMap<String, (i64, i64)>>,
    /// Where the QR pictures of asks are kept, a folder per plugin.
    ask_dir: PathBuf,
}

/// Word waiting for one plugin.
#[derive(Default, Clone)]
struct Untold {
    /// What it is to be told, oldest first.
    told: Vec<Told>,
    /// How much was left out since it was last told.
    left_out: usize,
    /// What was left out, at most [MAX_UNTOLD] of it, so word that takes one back is left out too.
    unsaid: Vec<Told>,
}

/// Refreshes waiting and running, so a plugin never has two of either.
#[derive(Default)]
struct Refreshes {
    /// Plugins with a refresh waiting to run; asking again meanwhile adds nothing.
    queued: HashSet<String>,
    /// Plugins whose refresh is running, each with whether another was asked for meanwhile.
    running: HashMap<String, bool>,
}

/// Where each kind of plugin job is taken from.
pub(crate) struct Receivers {
    refresh: crossbeam_channel::Receiver<PluginJob>,
    calls: crossbeam_channel::Receiver<PluginJob>,
    resolve: crossbeam_channel::Receiver<PluginJob>,
    told: crossbeam_channel::Receiver<PluginJob>,
    sheets: crossbeam_channel::Receiver<PluginJob>,
    chats: crossbeam_channel::Receiver<PluginJob>,
    pressed: crossbeam_channel::Receiver<String>,
    rows: crossbeam_channel::Receiver<String>,
    wake: crossbeam_channel::Receiver<()>,
}

/// A plugin's ask, with when its wait began and the watch kept on it, if one is.
pub(crate) struct PendingAsk {
    pub ask: Ask,
    pub since_ms: i64,
    pub watch: Option<u64>,
}

impl PendingAsk {
    /// When the wait a new ask belongs to began, and whether it is still watched. The wait runs
    /// from the plugin's first ask, so one that keeps changing its code cannot keep the watch up.
    /// Only the person moves it on, by refreshing or by having the plugin's page open.
    fn carried_on(earlier: Option<&PendingAsk>, ask: &Ask, now_ms: i64) -> (i64, bool) {
        let since_ms = earlier.map_or(now_ms, |p| p.since_ms);
        (since_ms, ask.watch && now_ms - since_ms < ASK_AGAIN_FOR_MS)
    }
}

/// Why a refresh brought no items: it failed, or the plugin waits on the person.
enum Stopped {
    Failed(String),
    Asks(Ask),
}

impl From<String> for Stopped {
    fn from(e: String) -> Stopped {
        Stopped::Failed(e)
    }
}

/// The host's view of storage, backed by the core's store once it exists.
pub(crate) struct CoreServices {
    inner: OnceLock<Weak<Inner>>,
    fetchers: Arc<Fetchers>,
    logs: Arc<Mutex<HashMap<String, VecDeque<String>>>>,
}

impl CoreServices {
    fn with_store<T>(&self, f: impl FnOnce(&mut lounge_store::Store) -> T) -> Option<T> {
        let inner = self.inner.get()?.upgrade()?;
        let mut state = inner.state.lock();
        Some(f(&mut state.store))
    }

    /// Where a sign-in started by `plugin` comes back to: a page on the phone companion's
    /// server, which is there only while the companion is on and the TV is on a network. Its
    /// address ends in a key only the plugin is told, so nothing else on the network can land there.
    fn callback(&self, plugin: &str) -> Option<String> {
        let inner = self.inner.get()?.upgrade()?;
        let port = inner.companion.lock().as_ref()?.port;
        let ip = lounge_companion::local_ip()?;
        let key = inner.plugins.landing_key(plugin)?;
        Some(format!("http://{ip}:{port}/signin/{plugin}/{key}"))
    }
}

impl Services for CoreServices {
    fn kv_get(&self, plugin: &str, key: &str) -> Option<Vec<u8>> {
        self.with_store(|s| s.plugin_kv_get(plugin, key).ok().flatten()).flatten()
    }
    fn kv_set(&self, plugin: &str, key: &str, value: &[u8], max_keys: usize) -> bool {
        !matches!(self.with_store(|s| s.plugin_kv_set(plugin, key, value, max_keys)), Some(Ok(false)))
    }
    fn kv_delete(&self, plugin: &str, key: &str) {
        self.with_store(|s| s.plugin_kv_delete(plugin, key).ok());
    }
    fn secret(&self, plugin: &str, key: &str) -> Option<String> {
        self.setting(plugin, key)
    }
    fn setting(&self, plugin: &str, key: &str) -> Option<String> {
        if key == lounge_plugin_api::CALLBACK_SETTING {
            return self.callback(plugin);
        }
        if key == lounge_plugin_api::LOCALE_SETTING {
            return Some(lounge_words::language());
        }
        // Where and what the TV is, for a call that is given no context of its own.
        if key == lounge_plugin_api::UTC_OFFSET_SETTING {
            return Some(self.inner.get()?.upgrade()?.utc_offset_minutes.load(Ordering::Relaxed).to_string());
        }
        if key == lounge_plugin_api::NEXT_UTC_OFFSET_SETTING {
            let (at_ms, minutes) = (*self.inner.get()?.upgrade()?.next_utc_offset.lock())?;
            return Some(format!("{at_ms} {minutes}"));
        }
        if key == lounge_plugin_api::TIER_SETTING {
            return Some(self.inner.get()?.upgrade()?.config.tier.letter().to_string());
        }
        // No plugin is called with the state locked, as the reads below also rely on.
        // Nothing is said of the clock until the TV has told which one it shows.
        if key == lounge_plugin_api::CLOCK_SETTING {
            let inner = self.inner.get()?.upgrade()?;
            if !inner.clock_known.load(Ordering::Relaxed) {
                return None;
            }
            let clock_24h = inner.state.lock().clock_24h;
            return Some(if clock_24h { "24" } else { "12" }.to_string());
        }
        if key == lounge_plugin_api::HIDDEN_ROWS_SETTING {
            let inner = self.inner.get()?.upgrade()?;
            let hidden = hidden_rows(&inner.state.lock(), plugin);
            inner.plugins.reads_hidden_rows.lock().insert(plugin.to_string());
            return serde_json::to_string(&hidden).ok();
        }
        if key == lounge_plugin_api::APPS_SETTING {
            let inner = self.inner.get()?.upgrade()?;
            // Noted before the look, so a change that lands between the two still brings a refresh.
            inner.plugins.reads_apps.lock().insert(plugin.to_string());
            let apps = apps_on_tv(&inner.state.lock(), plugin);
            return serde_json::to_string(&apps).ok();
        }
        self.with_store(|s| s.plugin_setting(plugin, key).ok().flatten()).flatten()
    }
    fn log(&self, plugin: &str, level: i32, message: &str) {
        let message = redact_urls(message);
        push_log(&self.logs, plugin, level, &message);
        match level {
            3 => tracing::warn!("plugin {plugin}: {message}"),
            _ => tracing::info!("plugin {plugin}: {message}"),
        }
    }
    fn fetch(&self, plugin: &str, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.fetch_worded(plugin, request).map_err(|refusal| refusal.english)
    }
    fn fetch_worded(&self, plugin: &str, request: &HttpRequest) -> Result<HttpResponse, Refusal> {
        let manifest = self
            .inner
            .get()
            .and_then(|w| w.upgrade())
            .and_then(|inner| inner.state.lock().plugins.iter().find(|p| p.id == plugin).map(|p| p.manifest.clone()))
            .ok_or_else(|| Refusal::plain("plugin is not installed".to_string()))?;
        let setting = |key: &str| self.setting(plugin, key);
        let fetcher = self.fetchers.for_plugin(plugin, &manifest, &setting);
        fetcher.fetch_worded(request, &|host| host_permitted(&manifest, host, &setting))
    }
}

/// Stores one of a plugin's settings. Moving an address setting to another host forgets the
/// plugin's passwords, so a password only ever goes to the server it was entered for, whoever
/// changes the address. A secret that is itself an address is kept, as it goes only to its own.
pub(crate) fn store_setting(store: &lounge_store::Store, manifest: &Manifest, id: &str, key: &str, value: Option<&str>) -> bool {
    let spec = manifest.settings.iter().find(|s| s.key == key);
    // A password is kept exactly as typed, since spaces at its ends can be part of it.
    let password = spec.is_some_and(|s| s.kind == lounge_plugin_api::SettingKind::Password);
    let value = value.map(|v| if password { v } else { v.trim() }).filter(|v| !v.is_empty());
    // A choice keeps one of its options, and a number with bounds a number within them.
    let kept = match (spec, value) {
        (Some(spec), Some(value)) => match spec.kept(value) {
            Some(kept) => Some(kept),
            None => return false,
        },
        (None, value) => value.map(str::to_string),
        (Some(_), None) => None,
    };
    let value = kept.as_deref();
    if manifest.decides_origin(key) {
        let old = store.plugin_setting(id, key).ok().flatten();
        let hosts = |v: Option<&str>| v.map(lounge_plugin_api::hosts_in_setting).unwrap_or_default();
        // A server dropped from a list takes nothing with it; one added is a new destination,
        // and so is whatever follows once the last one is gone.
        let (before, after) = (hosts(old.as_deref()), hosts(value));
        if old.is_some() && (after.iter().any(|h| !before.contains(h)) || (after.is_empty() && !before.is_empty())) {
            for secret in manifest.settings.iter().filter(|s| s.kind.is_secret() && s.key != key && !manifest.decides_origin(&s.key)) {
                // A secret the plugin sends to another address stays where it is.
                if manifest.sent_to.get(&secret.key).is_some_and(|address| address != key) {
                    continue;
                }
                let _ = store.plugin_setting_set(id, &secret.key, None);
            }
        }
    }
    let _ = store.plugin_setting_set(id, key, value);
    true
}

/// How an update that newly accepts home servers' own certificates is named among the hosts it asks to reach.
// Translators: stands in a list of server names, as in "asks to reach example.com and servers with a certificate of their own".
const SELF_SIGNED: &str = mark!("servers with a certificate of their own");

fn held_key(id: &str) -> String {
    format!("plugin_held:{id}")
}

/// Where a plugin turned off by its update asks to reach, until the person allows it.
pub(crate) fn held_back(store: &lounge_store::Store, id: &str) -> Vec<String> {
    store.meta(&held_key(id)).ok().flatten().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// What a plugin's update asks to reach, as the screens list it.
fn reach_in_words(held: &[String]) -> Vec<String> {
    held.iter().map(|h| if h == SELF_SIGNED { tr(SELF_SIGNED) } else { h.clone() }).collect()
}

pub(crate) fn set_held_back(store: &lounge_store::Store, id: &str, reach: &[String]) {
    let key = held_key(id);
    if reach.is_empty() && store.meta(&key).ok().flatten().is_none_or(|v| v == "[]") {
        return;
    }
    let json = serde_json::to_string(reach).unwrap_or_else(|_| "[]".to_string());
    if let Err(e) = store.set_meta(&key, &json) {
        tracing::warn!("plugin {id}: could not keep what its update asks to reach: {e}");
    }
}

/// What a plugin held back by updates waits on the person to allow once `manifest` is installed:
/// what it waited on before and what this update adds, as far as `manifest` still asks for it.
fn still_held(before: &[String], added: &[String], manifest: &Manifest) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for h in before.iter().chain(added) {
        let asked = if h == SELF_SIGNED { manifest.self_signed_servers } else { manifest.fetch_hosts.contains(h) };
        if asked && !out.contains(h) {
            out.push(h.clone());
        }
    }
    out
}

/// `text` cut to at most `max` bytes on a character boundary.
pub(crate) fn clip_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `text` with each URL in it cut down to where it leads, so a plugin's log and errors, which
/// every paired phone can read, never carry a password or token it fetched with.
fn redact_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let start = rest[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            .last()
            .map_or(at, |(i, _)| i);
        out.push_str(&rest[..start]);
        if start == at {
            out.push_str("://");
            rest = &rest[at + 3..];
            continue;
        }
        let end = rest[at..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`')).map_or(rest.len(), |i| at + i);
        out.push_str(&redact(&rest[start..end]));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn push_log(logs: &Mutex<HashMap<String, VecDeque<String>>>, plugin: &str, level: i32, message: &str) {
    let tag = ["debug", "info", "warn", "error"].get(level as usize).copied().unwrap_or("log");
    let line = format!("{} {tag}: {}", now_ms(), clip_bytes(&redact_urls(message), LOG_LINE_BYTES));
    let mut logs = logs.lock();
    let q = logs.entry(plugin.to_string()).or_default();
    if q.len() >= LOG_LINES {
        q.pop_front();
    }
    q.push_back(line);
}

impl PluginManager {
    pub fn new(data_dir: &Path, cache_dir: &Path) -> (Arc<PluginManager>, Receivers, Arc<CoreServices>) {
        let logs = Arc::new(Mutex::new(HashMap::new()));
        let fetchers = Arc::new(Fetchers::default());
        let services = Arc::new(CoreServices { inner: OnceLock::new(), fetchers: Arc::clone(&fetchers), logs: Arc::clone(&logs) });
        let (refresh_tx, refresh) = crossbeam_channel::unbounded();
        let (calls_tx, calls) = crossbeam_channel::unbounded();
        let (resolve_tx, resolve) = crossbeam_channel::unbounded();
        let (told_tx, told) = crossbeam_channel::unbounded();
        let (sheet_tx, sheets) = crossbeam_channel::unbounded();
        let (chat_tx, chats) = crossbeam_channel::unbounded();
        let (pressed_tx, pressed) = crossbeam_channel::unbounded();
        let (rows_tx, rows) = crossbeam_channel::unbounded();
        let (wake_tx, wake) = crossbeam_channel::bounded(1);
        let manager = Arc::new(PluginManager {
            host: Host::new(services.clone(), Limits::default()),
            dir: data_dir.join("plugins"),
            art_dir: cache_dir.join("plugin-art"),
            loaded: Mutex::new(HashMap::new()),
            logs,
            refresh_tx,
            calls_tx,
            resolve_tx,
            told_tx,
            sheet_tx,
            chat_tx,
            pressed_tx,
            rows_tx,
            reads_hidden_rows: Mutex::new(HashSet::new()),
            reads_apps: Mutex::new(HashSet::new()),
            rows_changed: Mutex::new(HashMap::new()),
            landings: Mutex::new(HashMap::new()),
            live: Mutex::new(HashMap::new()),
            tile_live: Mutex::new(HashMap::new()),
            phone_sheets: Mutex::new(Vec::new()),
            wake_tx,
            pressed: Mutex::new(HashMap::new()),
            quiet_log: Mutex::new(HashMap::new()),
            fetchers,
            services: Arc::clone(&services),
            search_generation: Arc::new(AtomicU64::new(0)),
            installing: Mutex::new(()),
            refreshes: Mutex::new(Refreshes::default()),
            unrecorded_refresh: Mutex::new(HashMap::new()),
            untold: Mutex::new(HashMap::new()),
            telling: Mutex::new(HashSet::new()),
            icons: Mutex::new(HashMap::new()),
            asks: Mutex::new(HashMap::new()),
            ask_watches: AtomicU64::new(0),
            ask_pages: Mutex::new(HashMap::new()),
            ask_dir: cache_dir.join("plugin-asks"),
        });
        (manager, Receivers { refresh, calls, resolve, told, sheets, chats, pressed, rows, wake }, services)
    }

    pub fn logs(&self, plugin: &str) -> Vec<String> {
        self.logs.lock().get(plugin).map(|q| q.iter().cloned().collect()).unwrap_or_default()
    }

    /// A refresh that follows something the person did. A plugin that waits on them is watched
    /// afresh.
    pub fn refresh_now(&self, id: &str) {
        if let Some(pending) = self.asks.lock().get_mut(id) {
            pending.since_ms = now_ms();
        }
        self.ask_pages.lock().remove(id);
        self.refresh_soon(id);
        self.wake_schedule();
    }

    /// The plugin's page is open on the TV or a phone, so a step that finishes elsewhere stays
    /// watched, for `ASK_AGAIN_WHILE_SHOWN_MS` at most. A watch that had lapsed starts again.
    pub fn keep_watching(&self, id: &str) {
        if !self.asks.lock().get(id).is_some_and(|p| p.ask.watch) {
            return;
        }
        let now = now_ms();
        let shown_for = {
            let mut pages = self.ask_pages.lock();
            let (since, seen) = pages.entry(id.to_string()).or_insert((now, now));
            // Not heard from for a while, the page was closed and has been opened again.
            if now - *seen > PAGE_GONE_MS {
                *since = now;
            }
            *seen = now;
            now - *since
        };
        if shown_for >= ASK_AGAIN_WHILE_SHOWN_MS {
            return;
        }
        let restart = {
            let mut asks = self.asks.lock();
            let Some(pending) = asks.get_mut(id) else { return };
            let lapsed = now - pending.since_ms >= ASK_AGAIN_FOR_MS;
            pending.since_ms = now;
            // A watch still sleeping carries on by itself.
            lapsed && pending.watch.is_none()
        };
        if restart {
            self.refresh_soon(id);
            self.wake_schedule();
        }
    }

    /// Has a plugin ask for a new sign-in code: the one it keeps is deleted and the plugin is
    /// refreshed. False when it shows no code it can replace.
    pub fn new_code(&self, id: &str) -> bool {
        let Some(key) = self.asks.lock().get(id).and_then(|p| p.ask.code_key.clone()) else { return false };
        self.services.kv_delete(id, &key);
        self.refresh_now(id);
        true
    }

    /// The key in a plugin's sign-in page address, made the first time it is asked for. Nothing
    /// when the system has no randomness, since a key that can be guessed is no key.
    pub fn landing_key(&self, plugin: &str) -> Option<String> {
        let mut landings = self.landings.lock();
        if let Some(key) = landings.get(plugin) {
            return Some(key.clone());
        }
        let key = lounge_companion::unguessable()?;
        landings.insert(plugin.to_string(), key.clone());
        Some(key)
    }

    /// Whether `key` is the one `plugin` was given for its sign-in page.
    pub fn landing_is(&self, plugin: &str, key: &str) -> bool {
        self.landings.lock().get(plugin).is_some_and(|given| given == key)
    }

    /// Forgets a plugin's sign-in page key once a sign-in has landed there, so the next has another.
    pub fn forget_landing(&self, plugin: &str) {
        self.landings.lock().remove(plugin);
    }

    /// Remembers which action gave a live picture's address, for asking again when it lapses,
    /// and the headers that action said to fetch it with.
    pub fn note_live(&self, plugin: &str, url: &str, action: &str, headers: BTreeMap<String, String>) {
        let mut live = self.live.lock();
        let shown = live.entry(plugin.to_string()).or_default();
        shown.retain(|was| was.url != url);
        shown.push(LiveShown { url: url.to_string(), action: action.to_string(), headers });
        // The TV and a few phones may each have a picture open, each at an address of its own.
        if shown.len() > LIVE_KEPT {
            shown.remove(0);
        }
    }

    /// The action behind the live picture a plugin is showing at `url`, if the core opened it.
    /// It is empty for a picture a tile named outright.
    pub fn live_action(&self, plugin: &str, url: &str) -> Option<String> {
        self.live.lock().get(plugin)?.iter().find(|shown| shown.url == url).map(|shown| shown.action.clone())
    }

    /// Remembers the headers for the live pictures a plugin's tiles name outright, in place of
    /// those its refresh or its search named before. A refresh's are kept in the plugin's
    /// folder too, since its tiles are shown again after a restart before it next runs.
    fn note_tile_live(&self, plugin: &str, ready: &[ReadyItem], from_search: bool) {
        let named: HashMap<String, BTreeMap<String, String>> = ready
            .iter()
            .filter_map(|r| Some((r.item.action.live.clone()?, r.item.action.sent_with_live())))
            .filter(|(_, headers)| !headers.is_empty())
            .take(MAX_TILE_LIVE)
            .collect();
        if from_search {
            self.tile_live.lock().entry(plugin.to_string()).or_default().search = named;
            return;
        }
        // A picture a press opened at the same address takes the headers the tile has now.
        if let Some(shown) = self.live.lock().get_mut(plugin) {
            for shown in shown.iter_mut() {
                if let Some(headers) = named.get(&shown.url) {
                    shown.headers = headers.clone();
                }
            }
        }
        let mut all = self.tile_live.lock();
        let kept = all.entry(plugin.to_string()).or_default();
        if kept.read && !kept.unsaved && kept.refresh == named {
            return;
        }
        kept.unsaved = false;
        if let Some(file) = self.plugin_dir(plugin).map(|dir| dir.join(TILE_LIVE_FILE)) {
            let written = if named.is_empty() {
                std::fs::remove_file(&file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            } else {
                let fresh = file.with_extension("new");
                std::fs::write(&fresh, serde_json::to_vec(&named).unwrap_or_default()).and_then(|_| std::fs::rename(&fresh, &file))
            };
            if let Err(e) = written {
                tracing::warn!("plugin {plugin}: its live pictures' headers were not kept ({e})");
                kept.unsaved = true;
            }
        }
        (kept.refresh, kept.read) = (named, true);
    }

    /// The headers to fetch a plugin's live picture at `url` with: those of the action that
    /// opened it, or of the tile that names it.
    pub(crate) fn live_headers(&self, plugin: &str, url: &str) -> BTreeMap<String, String> {
        let opened = self.live.lock().get(plugin).and_then(|shown| shown.iter().find(|shown| shown.url == url).map(|shown| shown.headers.clone()));
        if let Some(headers) = opened.filter(|headers| !headers.is_empty()) {
            return headers;
        }
        let mut all = self.tile_live.lock();
        let kept = all.entry(plugin.to_string()).or_default();
        if !kept.read {
            let stored = self.plugin_dir(plugin).and_then(|dir| std::fs::read(dir.join(TILE_LIVE_FILE)).ok());
            kept.refresh = stored.and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default();
            kept.read = true;
        }
        kept.refresh.get(url).or_else(|| kept.search.get(url)).cloned().unwrap_or_default()
    }

    /// Forgets the live pictures a plugin opened and the headers its tiles gave, for a plugin
    /// that is turned off or removed.
    pub fn forget_live(&self, plugin: &str) {
        self.live.lock().remove(plugin);
        self.tile_live.lock().remove(plugin);
        if let Some(dir) = self.plugin_dir(plugin) {
            let _ = std::fs::remove_file(dir.join(TILE_LIVE_FILE));
        }
    }

    /// The sheet a plugin describes under `id`. Blocks while the plugin answers.
    pub fn read_sheet(&self, plugin: &str, id: &str) -> Result<Sheet, String> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.call(PluginJob::Sheet { plugin: plugin.to_string(), id: id.to_string(), reply: reply_tx })?;
        reply_rx.recv_timeout(Duration::from_secs(15)).map_err(|_| format!("{plugin} did not answer in time"))?
    }

    /// One turn with the model the assistant plugin speaks to. Blocks while it answers.
    pub fn ask_model(&self, request: ChatRequest) -> Result<ChatReply, String> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.call(PluginJob::Chat { request, reply: reply_tx, asked: Instant::now() })?;
        reply_rx.recv_timeout(CHAT_WAIT).map_err(|_| tr(MODEL_SLOW))?
    }

    /// Remembers a sheet as a phone was given it.
    pub fn note_phone_sheet(&self, plugin: &str, id: &str, sheet: crate::PluginSheet) {
        let key = (plugin.to_string(), id.to_string());
        let mut sheets = self.phone_sheets.lock();
        sheets.retain(|(k, _)| *k != key);
        sheets.push((key, sheet));
        if sheets.len() > PHONE_SHEETS_KEPT {
            sheets.remove(0);
        }
    }

    /// A sheet as a phone was last given it.
    pub fn phone_sheet(&self, plugin: &str, id: &str) -> Option<crate::PluginSheet> {
        self.phone_sheets.lock().iter().find(|((p, i), _)| p == plugin && i == id).map(|(_, sheet)| sheet.clone())
    }

    /// Has the schedule look again now: the screen has come on, or a plugin's settings have
    /// changed how often it refreshes.
    pub fn wake_schedule(&self) {
        let _ = self.wake_tx.try_send(());
    }

    /// Whether a plugin waits on the person now.
    pub fn asking(&self, id: &str) -> bool {
        self.asks.lock().contains_key(id)
    }

    /// Asks again each plugin that waits on the person. They are back at the screen, and may
    /// have done what it asked while the TV showed something else.
    pub fn refresh_asking(&self) {
        let asking: Vec<String> = self.asks.lock().keys().cloned().collect();
        for id in asking {
            self.refresh_now(&id);
        }
    }

    /// Forgets what a plugin was asking, and the pictures drawn for it.
    fn forget_ask(&self, id: &str) {
        self.asks.lock().remove(id);
        self.ask_pages.lock().remove(id);
        if let Some(dir) = single_component(&self.ask_dir, id) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Queue a refresh. One asked for while the plugin's refresh runs follows it.
    pub fn refresh_soon(&self, id: &str) {
        let mut refreshes = self.refreshes.lock();
        if let Some(again) = refreshes.running.get_mut(id) {
            *again = true;
        } else if refreshes.queued.insert(id.to_string()) {
            let _ = self.refresh_tx.send(PluginJob::Refresh(id.to_string()));
        }
    }

    /// The plugins with a refresh waiting or running.
    fn refreshing(&self) -> HashSet<String> {
        let refreshes = self.refreshes.lock();
        refreshes.queued.iter().chain(refreshes.running.keys()).cloned().collect()
    }

    /// Queue a resolve, a sheet or a search. Each kind has a thread of its own, so a press
    /// never waits on a search, nor on a sheet that is slow to read.
    pub fn call(&self, job: PluginJob) -> Result<(), String> {
        let tx = match job {
            PluginJob::Resolve { .. } => &self.resolve_tx,
            PluginJob::Told(_) => &self.told_tx,
            PluginJob::Sheet { .. } => &self.sheet_tx,
            PluginJob::Chat { .. } => &self.chat_tx,
            _ => &self.calls_tx,
        };
        tx.send(job).map_err(|_| "plugin thread is gone".to_string())
    }

    /// Has the plugin's tiles read again shortly, after a press that changed something. Presses
    /// in quick succession bring one refresh.
    pub fn refresh_after_press(&self, id: &str) {
        let waiting = self.pressed.lock().insert(id.to_string(), Instant::now()).is_some();
        if !waiting {
            let _ = self.pressed_tx.send(id.to_string());
        }
    }

    /// The plugins that have asked which of their apps are on the TV.
    pub(crate) fn readers_of_apps(&self) -> Vec<String> {
        self.reads_apps.lock().iter().cloned().collect()
    }

    /// Has a plugin that reads its hidden rows refreshed once one of them was hidden or shown.
    /// Changes in quick succession bring one refresh.
    pub fn rows_hidden_or_shown(&self, id: &str) {
        if !self.reads_hidden_rows.lock().contains(id) {
            return;
        }
        let waiting = self.rows_changed.lock().insert(id.to_string(), Instant::now()).is_some();
        if !waiting {
            let _ = self.rows_tx.send(id.to_string());
        }
    }

    /// Lets go of modules no call has used for a while.
    fn forget_idle_modules(&self) {
        self.forget_modules_idle_for(MODULE_KEPT);
    }

    fn forget_modules_idle_for(&self, kept: Duration) {
        self.loaded.lock().retain(|_, (_, used)| used.elapsed() < kept);
    }

    /// `<plugins>/<id>`; an id that is not a single plain path component never becomes a path.
    pub(crate) fn plugin_dir(&self, id: &str) -> Option<PathBuf> {
        single_component(&self.dir, id)
    }

    fn plugin_art_dir(&self, id: &str) -> Option<PathBuf> {
        single_component(&self.art_dir, id)
    }

    /// Verify, pin the publisher and copy a bundle into place. Returns the stored row and where the
    /// update asks to reach beyond the version it replaces.
    pub fn install(&self, path: &Path, built_in: bool, existing: Option<&PluginRow>) -> Result<(PluginRow, Manifest, Vec<String>), String> {
        let bundle = Bundle::read(path).map_err(|e| e.to_string())?;
        bundle.verify().map_err(|e| e.to_string())?;
        let too_old_for = |manifest: &Manifest| {
            Some(match manifest.needs_newer_than(lounge_plugins::LOUNGE_VERSION)? {
                // Translators: {needed} and {installed} are version numbers, as in "Bin day needs Lounge 1.2 or newer, and this TV has 1.1".
                NeedsNewer::Version(needed) => t!("{plugin} needs Lounge {needed} or newer, and this TV has {installed}. Update Lounge, then install it again.", plugin = bundle.manifest.name, needed = needed, installed = lounge_plugins::LOUNGE_VERSION),
                NeedsNewer::Unnamed => t!("{plugin} needs a newer Lounge than this TV has. Update Lounge, then install it again.", plugin = bundle.manifest.name),
            })
        };
        if let Some(said) = too_old_for(&bundle.manifest) {
            return Err(said);
        }
        let installed: Option<Manifest> = existing.and_then(|prev| serde_json::from_str(&prev.manifest_json).ok());
        if let Some(prev) = existing {
            if prev.publisher != bundle.publisher_hex() {
                // The APK vouches for the plugins it carries, so its copy replaces one an earlier
                // APK installed even when another machine signed it.
                if !(built_in && prev.built_in) {
                    return Err(t!("This copy of {plugin} is signed by a different publisher than the installed one, so Lounge won't replace it. Remove the installed one first if you trust this file.", plugin = bundle.manifest.name));
                }
                tracing::info!("built-in plugin {} changed publisher from {} to {}", bundle.manifest.id, prev.publisher, bundle.publisher_hex());
            }
            // A copy from the phone may be newer than the one bundled with Lounge; neither rolls back.
            if let Some(old) = &installed
                && version_older(&bundle.manifest.version, &old.version)
            {
                // Translators: {installed} and {offered} are version numbers, as in "The installed Jellyfin 1.4 is newer than this 1.2".
                return Err(t!("The installed {plugin} {installed} is newer than this {offered}, so there is nothing to update.", plugin = bundle.manifest.name, installed = old.version, offered = bundle.manifest.version));
            }
        }
        // The module must describe itself the same way the bundle does.
        let probe = self.host.load(&bundle.manifest.id, bundle.manifest.clone(), &bundle.wasm).map_err(|e| e.to_string())?;
        let reported = self.host.manifest_of(&probe).map_err(|e| e.to_string())?;
        if reported.id != bundle.manifest.id || reported.version != bundle.manifest.version {
            return Err(t!("This plugin's module doesn't match its manifest. Ask its publisher for a corrected one."));
        }
        // The module's own word counts too, where a tool that did not know of it left it out of the bundle's manifest.
        if let Some(said) = too_old_for(&reported) {
            return Err(said);
        }
        let dir = self.plugin_dir(&bundle.manifest.id).ok_or_else(|| format!("invalid plugin id {:?}", bundle.manifest.id))?;
        // A file that will not write is said in the host's words, not the system's.
        let not_kept = |e: std::io::Error| lounge_plugins::PluginError::Io(e).to_string();
        std::fs::create_dir_all(&dir).map_err(not_kept)?;
        // Each file is written whole under another name first, so a call that loads the module
        // meanwhile reads the old one or the new one and never part of either.
        let icon = bundle.manifest.icon_png();
        let icon_name = icon.as_deref().map(icon_file);
        let mut files = vec![("plugin.wasm".to_string(), bundle.wasm.as_slice()), ("manifest.json".to_string(), bundle.manifest_json.as_ref())];
        if let (Some(name), Some(png)) = (&icon_name, &icon) {
            files.push((name.clone(), png));
        }
        // The bundle's pictures go in first, each under its hash, so the module that is there
        // now still finds its own.
        let carried = dir.join("assets");
        if !bundle.assets.is_empty() {
            std::fs::create_dir_all(&carried).map_err(not_kept)?;
        }
        for (name, bytes) in &bundle.assets {
            let Some(hash) = bundle.manifest.assets.get(name) else { continue };
            // One cut short by a loss of power is written again.
            let whole = std::fs::metadata(carried.join(hash)).is_ok_and(|kept| kept.len() == bytes.len() as u64);
            if !whole {
                let fresh = carried.join(format!("{hash}.new"));
                std::fs::write(&fresh, bytes).map_err(not_kept)?;
                std::fs::rename(&fresh, carried.join(hash)).map_err(not_kept)?;
            }
        }
        for (name, bytes) in &files {
            let fresh = dir.join(format!("{name}.new"));
            std::fs::write(&fresh, bytes).map_err(not_kept)?;
            std::fs::rename(&fresh, dir.join(name)).map_err(not_kept)?;
        }
        // Pictures of the version before stay until the update after this one, since tiles
        // from its last refresh still name them.
        let named = |hash: &str| bundle.manifest.assets.values().chain(installed.iter().flat_map(|prev| prev.assets.values())).any(|kept| kept == hash);
        for old in std::fs::read_dir(&carried).into_iter().flatten().flatten() {
            if !named(&old.file_name().to_string_lossy()) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        // The icons of the versions before this one go.
        for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = old.file_name().to_string_lossy().into_owned();
            if name.starts_with("icon-") && Some(&name) != icon_name.as_ref() {
                let _ = std::fs::remove_file(old.path());
            }
        }
        // The copy loaded to check it is let go; a plugin that is on loads the new files at its next call.
        drop(probe);
        self.loaded.lock().remove(&bundle.manifest.id);
        self.fetchers.forget(&bundle.manifest.id);
        // An update that asks to reach more is turned off until the person allows it again. The
        // ones bundled with Lounge come with the APK the person installed.
        let widened: Vec<String> = match &installed {
            Some(old) if !built_in => {
                let mut more: Vec<String> = bundle.manifest.fetch_hosts.iter().filter(|h| !old.fetch_hosts.contains(h)).cloned().collect();
                if bundle.manifest.self_signed_servers && !old.self_signed_servers {
                    more.push(SELF_SIGNED.into());
                }
                more
            }
            _ => Vec::new(),
        };
        let icon_path = icon_name.map(|name| dir.join(name).to_string_lossy().into_owned());
        self.icons.lock().insert(bundle.manifest.id.clone(), icon_path);
        // The icon is kept as a file, so the manifest that is stored and read at every call goes without it.
        let whole = String::from_utf8_lossy(&bundle.manifest_json).into_owned();
        let manifest_json = match serde_json::from_str::<serde_json::Value>(&whole) {
            Ok(serde_json::Value::Object(mut fields)) if fields.contains_key("icon") => {
                fields.remove("icon");
                serde_json::Value::Object(fields).to_string()
            }
            _ => whole,
        };
        let was_on = existing.is_some_and(|p| p.enabled);
        if was_on && !widened.is_empty() {
            push_log(&self.logs, &bundle.manifest.id, 2, &format!("turned off by the update, which also asks to reach {}; turn it on to allow that", widened.join(", ")));
        }
        let row = PluginRow {
            id: bundle.manifest.id.clone(),
            manifest_json,
            publisher: bundle.publisher_hex(),
            enabled: was_on && widened.is_empty(),
            built_in,
            installed_ms: now_ms(),
            last_refresh_ms: None,
            last_error: None,
            last_success_ms: None,
        };
        Ok((row, Manifest { icon: None, ..bundle.manifest }, widened))
    }

    /// What a plugin's read of setting `key` is answered with.
    #[cfg(test)]
    pub(crate) fn answered(&self, plugin: &str, key: &str) -> Option<String> {
        self.services.setting(plugin, key)
    }

    /// The file the plugin's own icon was written to at its install, for a plugin that has one.
    pub fn icon_path(&self, id: &str) -> Option<String> {
        let mut icons = self.icons.lock();
        if let Some(known) = icons.get(id) {
            return known.clone();
        }
        // Looked for once after a start, in the plugin's own folder.
        let found = self.plugin_dir(id).and_then(|dir| {
            let names = std::fs::read_dir(&dir).ok()?.flatten().map(|file| file.file_name().to_string_lossy().into_owned());
            names.filter(|name| name.starts_with("icon-") && name.ends_with(".png")).map(|name| dir.join(name).to_string_lossy().into_owned()).next()
        });
        icons.insert(id.to_string(), found.clone());
        found
    }

    pub fn remove_files(&self, id: &str) {
        self.icons.lock().remove(id);
        self.loaded.lock().remove(id);
        self.forget_live(id);
        self.fetchers.forget(id);
        self.logs.lock().remove(id);
        for dir in [self.plugin_dir(id), self.plugin_art_dir(id)].into_iter().flatten() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Art folders of plugins that are no longer installed.
    pub fn prune_orphan_art(&self, installed: &[String]) {
        let Ok(entries) = std::fs::read_dir(&self.art_dir) else { return };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !installed.contains(&name) && valid_plugin_id(&name) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    /// Lets go of every loaded plugin, so each is loaded again under its manifest as it reads now.
    pub fn forget_loaded(&self) {
        self.loaded.lock().clear();
    }

    fn loaded(&self, id: &str, manifest: &Manifest) -> Result<Arc<LoadedPlugin>, String> {
        {
            let mut kept = self.loaded.lock();
            if let Some((plugin, used)) = kept.get_mut(id) {
                if plugin.manifest.version == manifest.version {
                    *used = Instant::now();
                    return Ok(Arc::clone(plugin));
                }
            }
            // One loaded under another version's manifest would run with that version's reach and settings.
            kept.remove(id);
        }
        let dir = self.plugin_dir(id).ok_or_else(|| format!("invalid plugin id {id:?}"))?;
        let wasm = std::fs::read(dir.join("plugin.wasm")).map_err(|e| format!("plugin files missing: {e}"))?;
        let plugin = Arc::new(self.host.load(id, manifest.clone(), &wasm).map_err(|e| e.to_string())?);
        self.loaded.lock().insert(id.to_string(), (Arc::clone(&plugin), Instant::now()));
        Ok(plugin)
    }

    /// Run a refresh now and download its artwork; returns items ready for the worker, the
    /// rows it published and sentences worth putting in the plugin's log.
    fn refresh(&self, entry: &PluginEntry, ctx: &RefreshContext) -> Result<(Vec<ReadyItem>, Vec<PublishedRow>, Vec<String>), Stopped> {
        let started = std::time::SystemTime::now();
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        let (items, sent) = self.host.refresh_counted(&plugin, ctx).map_err(|e| match e {
            lounge_plugins::PluginError::Asks(ask) => Stopped::Asks(ask),
            e => Stopped::Failed(e.to_string()),
        })?;
        let kept = kept(items, sent);
        let stray = rowless(&entry.manifest, &kept);
        let Kept { items, rows, mut notes } = kept;
        notes.extend(stray);
        let dir = self.plugin_art_dir(&entry.id).ok_or_else(|| Stopped::Failed(format!("invalid plugin id {:?}", entry.id)))?;
        let settings = self.settings_of(&entry.id);
        let setting = |key: &str| settings.get(key).cloned();
        let fetcher = self.fetchers.for_plugin(&entry.id, &entry.manifest, &setting);
        let permitted = |host: &str| host_permitted(&entry.manifest, host, &setting);
        let budget = ArtBudget { downloads: ART_DOWNLOADS, bytes: ART_BYTES, deadline: Instant::now() + ART_TIME };
        let (ready, skipped) = with_artwork(&fetcher, &permitted, &dir, items, &budget);
        let (ready, unlisted, missing) = with_carried(self.plugin_dir(&entry.id), &entry.manifest, ready);
        if unlisted > 0 {
            notes.push(format!("{unlisted} pictures named with asset: are not among those the bundle carries"));
        }
        if missing > 0 {
            notes.push(format!("{missing} pictures the bundle carries are not on this TV; install the plugin again to put them there"));
        }
        if skipped > 0 {
            notes.push(format!("{skipped} pictures were not downloaded this time; they come with later refreshes"));
        }
        prune_art_dir(&dir, &ready, started);
        Ok((ready, rows, notes))
    }

    /// A plugin's settings as they are now, for what its allow list's `$key` entries stand for.
    fn settings_of(&self, id: &str) -> HashMap<String, String> {
        self.services.with_store(|s| s.plugin_settings(id).unwrap_or_default()).unwrap_or_default().into_iter().collect()
    }

    /// Keeps word for a plugin of what the person did to one of its items, and has it told
    /// soon. A thing done and taken back while the word waited is not told at all.
    fn keep_word(&self, plugin: &str, told: Told) {
        let mut untold = self.untold.lock();
        let word = untold.entry(plugin.to_string()).or_default();
        let fresh = word.told.is_empty() && word.left_out == 0;
        // A mark and its taking back are one matter, and hiding and showing another.
        let matter = |deed: Deed| matches!(deed, Deed::Watched | Deed::Unwatched);
        let same = |other: &Told| other.item == told.item && matter(other.what) == matter(told.what);
        let earlier = word.told.iter().position(same);
        let undone = earlier.is_some_and(|at| word.told[at].what != told.what);
        if let Some(at) = earlier {
            word.told.remove(at);
        }
        // The plugin never heard the first half, so the second would tell it of a change that never was.
        let unsaid = word.unsaid.iter().any(|it| same(it) && it.what != told.what);
        if !undone && !unsaid {
            // Once not all that was left out can be remembered, any later word may undo some of it.
            if word.told.len() >= MAX_UNTOLD || word.unsaid.len() >= MAX_UNTOLD {
                word.left_out += 1;
                if word.unsaid.len() < MAX_UNTOLD && !word.unsaid.iter().any(same) {
                    word.unsaid.push(told);
                }
            } else {
                word.told.push(told);
            }
        }
        if fresh {
            let _ = self.call(PluginJob::Told(plugin.to_string()));
        }
    }

    /// Tells the plugin everything kept for it in one call, and says in its log how that went.
    fn told(&self, entry: &PluginEntry) {
        let Some(Untold { told, left_out, .. }) = self.untold.lock().remove(&entry.id) else { return };
        if left_out > 0 {
            push_log(&self.logs, &entry.id, 2, &format!("{left_out} more things done were not passed on: only {MAX_UNTOLD} wait at a time"));
        }
        if told.is_empty() {
            return;
        }
        let named: Vec<String> = told.iter().take(4).map(|t| format!("{} {}", lounge_plugin_api::heading(&t.item).chars().take(60).collect::<String>(), format!("{:?}", t.what).to_lowercase())).collect();
        let more = if told.len() > named.len() { format!(" and {} more", told.len() - named.len()) } else { String::new() };
        let done = self.loaded(&entry.id, &entry.manifest).and_then(|plugin| self.host.told(&plugin, &told).map_err(|e| e.to_string()));
        match done {
            // A module with nobody to tell is left alone, and its log with it.
            Ok(false) => {}
            Ok(true) => push_log(&self.logs, &entry.id, 1, &format!("told: {}{more}", named.join(", "))),
            Err(e) => push_log(&self.logs, &entry.id, 2, &format!("told: {}{more}, and passing it on failed: {}", named.join(", "), redact_urls(&e))),
        }
    }

    /// Lets go of word kept for a plugin that is no longer to hear it.
    fn forget_word(&self, plugin: &str) {
        self.untold.lock().remove(plugin);
    }

    fn resolve(&self, entry: &PluginEntry, action: &str) -> Result<Action, String> {
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        let mut resolved = self.host.resolve(&plugin, action).map_err(|e| e.to_string())?;
        // What it says is shown as written, so it is cut down as an error is.
        resolved.say = resolved.say.as_deref().map(|say| clip_bytes(&redact_urls(say.trim()), 200).to_string()).filter(|say| !say.is_empty());
        Ok(resolved)
    }

    /// A picture a plugin's live view shows, fetched as the plugin itself may fetch and no larger
    /// than a tile's picture may be. An answer that is not a picture says its status.
    pub fn picture(&self, plugin: &str, url: &str) -> Result<Vec<u8>, String> {
        let mut request = HttpRequest::get(url);
        request.timeout_ms = 8_000;
        request.headers = self.live_headers(plugin, url);
        let response = self.services.fetch(plugin, &request)?;
        if !response.ok() {
            return Err(format!("status {}", response.status));
        }
        let bytes = response.bytes();
        if bytes.is_empty() || bytes.len() > MAX_ARTWORK_BYTES {
            return Err("not a picture the TV can show".to_string());
        }
        Ok(bytes)
    }

    fn chat(&self, entry: &PluginEntry, request: &ChatRequest) -> Result<ChatReply, String> {
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        self.host.chat(&plugin, request).map_err(|e| {
            let said = e.to_string();
            push_log(&self.logs, &entry.id, 3, &format!("answering failed: {said}"));
            said
        })
    }

    fn sheet(&self, entry: &PluginEntry, id: &str) -> Result<Sheet, String> {
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        let (sheet, notes) = kept_sheet(self.host.sheet(&plugin, id).map_err(|e| e.to_string())?);
        for n in &notes {
            push_log(&self.logs, &entry.id, 2, n);
        }
        Ok(sheet)
    }

    /// Ask every searchable plugin in `entries` at once; each answer gets one picture per item.
    /// Once a newer search than `generation` starts, each plugin stops at its next host call.
    fn search(&self, entries: &[PluginEntry], query: &str, generation: u64) -> Vec<SearchGroup> {
        let deadline = Instant::now() + SEARCH_ART_TIME;
        let newest = Arc::clone(&self.search_generation);
        let replaced: Stop = Arc::new(move || newest.load(Ordering::SeqCst) != generation);
        let replaced = &replaced;
        let found: Vec<Option<SearchGroup>> = std::thread::scope(|scope| {
            let handles: Vec<_> = entries
                .iter()
                .map(|entry| {
                    scope.spawn(move || {
                        let plugin = self.loaded(&entry.id, &entry.manifest).ok()?;
                        if !self.host.can_search(&plugin) {
                            return None;
                        }
                        let items = match self.host.search_until(&plugin, query, SEARCH_LIMIT, Arc::clone(replaced)) {
                            Ok(items) => items,
                            Err(lounge_plugins::PluginError::Stopped) => return None,
                            Err(e) => {
                                push_log(&self.logs, &entry.id, 2, &format!("search failed: {e}"));
                                return None;
                            }
                        };
                        let mut items = kept_results(items);
                        if items.is_empty() || replaced() {
                            return None;
                        }
                        let dir = self.plugin_art_dir(&entry.id)?;
                        let settings = self.settings_of(&entry.id);
                        let setting = |key: &str| settings.get(key).cloned();
                        let fetcher = self.fetchers.for_plugin(&entry.id, &entry.manifest, &setting);
                        let permitted = |host: &str| host_permitted(&entry.manifest, host, &setting);
                        // One picture per result: the poster, else the thumbnail, else the logo.
                        for it in items.iter_mut() {
                            if it.poster.is_some() {
                                it.thumbnail = None;
                            }
                            if it.poster.is_some() || it.thumbnail.is_some() {
                                it.logo = None;
                            }
                        }
                        let budget = ArtBudget { downloads: SEARCH_LIMIT as usize, bytes: 24 * 1024 * 1024, deadline };
                        let (ready, _) = with_artwork(&fetcher, &permitted, &dir, items, &budget);
                        let (ready, _, _) = with_carried(self.plugin_dir(&entry.id), &entry.manifest, ready);
                        Some(SearchGroup { plugin: entry.id.clone(), plugin_name: entry.manifest.name.clone(), items: ready })
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        found.into_iter().flatten().collect()
    }
}

fn single_component(root: &Path, id: &str) -> Option<PathBuf> {
    if !valid_plugin_id(id) {
        return None;
    }
    let mut parts = Path::new(id).components();
    match (parts.next(), parts.next()) {
        (Some(std::path::Component::Normal(_)), None) => Some(root.join(id)),
        _ => None,
    }
}

/// The first item for each id, and how many repeats were dropped.
struct ArtBudget {
    downloads: usize,
    bytes: u64,
    deadline: Instant,
}

/// Download the pictures `items` name, each URL once, earliest items first, within `budget`.
/// Pictures already cached cost nothing; the rest are what the budget limits. Returns the items
/// with local paths and how many pictures the budget left out.
fn with_artwork(fetcher: &Fetcher, permitted: &(dyn Fn(&str) -> bool + Sync), dir: &Path, items: Vec<ApiItem>, budget: &ArtBudget) -> (Vec<ReadyItem>, usize) {
    let mut urls: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut wallpapers = HashSet::new();
    // The first item that names each picture, whose headers are the ones sent with it.
    let mut named_by: HashMap<String, usize> = HashMap::new();
    for (at, it) in items.iter().enumerate() {
        for u in [&it.poster, &it.thumbnail, &it.logo].into_iter().flatten() {
            if !lounge_plugins::http::host_of(u).is_some_and(|h| permitted(&h)) {
                continue;
            }
            if seen.insert(u.clone()) {
                urls.push(u.clone());
                if !it.picture_headers.is_empty() {
                    named_by.insert(u.clone(), at);
                }
            }
            if it.kind == ApiItemKind::Wallpaper {
                wallpapers.insert(u.clone());
            }
        }
    }
    let mut local: HashMap<String, String> = HashMap::new();
    let mut wanted = Vec::new();
    for u in urls {
        match Fetcher::cached(&u, dir) {
            Some(p) => {
                local.insert(u, p.to_string_lossy().into_owned());
            }
            None => wanted.push(u),
        }
    }
    let skipped_by_count = wanted.len().saturating_sub(budget.downloads);
    wanted.truncate(budget.downloads);
    let next = AtomicUsize::new(0);
    let bytes = AtomicU64::new(0);
    let fetched: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    let left_out = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..ART_THREADS.min(wanted.len()) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(u) = wanted.get(i) else { break };
                let now = Instant::now();
                if now >= budget.deadline || bytes.load(Ordering::Relaxed) >= budget.bytes {
                    left_out.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let timeout = budget.deadline - now;
                let max = if wallpapers.contains(u) { MAX_WALLPAPER_BYTES } else { MAX_ARTWORK_BYTES };
                let headers = named_by.get(u).map(|at| items[*at].sent_with_pictures()).unwrap_or_default();
                if let Ok(d) = fetcher.download_with(u, &headers, dir, max, timeout, &|h| permitted(h)) {
                    bytes.fetch_add(d.fetched, Ordering::Relaxed);
                    fetched.lock().push((u.clone(), d.path.to_string_lossy().into_owned()));
                }
            });
        }
    });
    local.extend(fetched.into_inner());
    let path = |u: &Option<String>| u.as_ref().and_then(|u| local.get(u).cloned());
    let ready = items
        .into_iter()
        .map(|item| ReadyItem { poster: path(&item.poster), thumbnail: path(&item.thumbnail), logo: path(&item.logo), item })
        .collect();
    (ready, skipped_by_count + left_out.into_inner())
}

/// Gives each item that names a picture its plugin's bundle carries the file that picture was
/// installed as, and counts the pictures named that the bundle does not list and those whose
/// file is not there. Either stays without a picture.
fn with_carried(plugin_dir: Option<PathBuf>, manifest: &Manifest, mut ready: Vec<ReadyItem>) -> (Vec<ReadyItem>, usize, usize) {
    let carried = plugin_dir.map(|dir| dir.join("assets"));
    let (mut unlisted, mut missing) = (HashSet::new(), HashSet::new());
    let mut file = |named: &Option<String>| {
        let name = lounge_plugin_api::asset_named(named.as_deref()?)?;
        // A manifest stored by a Lounge that did not check it may list anything as a hash.
        let Some(hash) = manifest.assets.get(name).filter(|hash| lounge_plugin_api::valid_asset_hash(hash)) else {
            unlisted.insert(name.to_string());
            return None;
        };
        let path = carried.as_ref()?.join(hash);
        if !path.is_file() {
            missing.insert(name.to_string());
            return None;
        }
        Some(path.to_string_lossy().into_owned())
    };
    for r in &mut ready {
        r.poster = r.poster.take().or_else(|| file(&r.item.poster));
        r.thumbnail = r.thumbnail.take().or_else(|| file(&r.item.thumbnail));
        r.logo = r.logo.take().or_else(|| file(&r.item.logo));
    }
    (ready, unlisted.len(), missing.len())
}

/// Remove downloads the latest refresh no longer names, and temporary files left by a crash.
/// Pictures written since `since` stay, since a search saves its pictures here too.
fn prune_art_dir(dir: &Path, ready: &[ReadyItem], since: std::time::SystemTime) {
    let keep: HashSet<PathBuf> = ready
        .iter()
        .flat_map(|r| [&r.poster, &r.thumbnail, &r.logo])
        .flatten()
        .map(PathBuf::from)
        .collect();
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    for e in entries.flatten() {
        let path = e.path();
        let modified = e.metadata().and_then(|m| m.modified());
        let unnamed_img = path.extension().is_some_and(|x| x == "img") && !keep.contains(&path) && !modified.as_ref().is_ok_and(|t| *t >= since);
        let stale_tmp = path.extension().is_some_and(|x| x == "tmp") && modified.is_ok_and(|t| t < hour_ago);
        if unnamed_img || stale_tmp {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Most things done that wait to be passed on to one plugin.
const MAX_UNTOLD: usize = 100;

/// Tells a plugin what waits for it, batch after batch, until nothing does.
fn pass_word(inner: &Inner, plugin: &str) {
    loop {
        // A plugin turned off or removed since is told nothing.
        let entry = inner.state.lock().plugins.iter().find(|p| p.id == plugin && p.enabled && p.manifest.told).cloned();
        match entry {
            Some(entry) => inner.plugins.told(&entry),
            None => inner.plugins.forget_word(plugin),
        }
        // Word that came meanwhile found this plugin busy, so it is looked for before letting go.
        let mut telling = inner.plugins.telling.lock();
        if !inner.plugins.untold.lock().contains_key(plugin) {
            telling.remove(plugin);
            return;
        }
    }
}

/// Runs `pass` for a plugin claimed in `telling`. The batch a panic stopped is gone, and word
/// that came meanwhile is told before the claim is let go.
fn tell_in_turn(plugins: &PluginManager, plugin: &str, pass: impl Fn()) {
    while crate::guarded("a plugin call", &pass).is_none() {
        let mut telling = plugins.telling.lock();
        if !plugins.untold.lock().contains_key(plugin) {
            telling.remove(plugin);
            return;
        }
    }
}

/// Remembers which action gave a live picture's address, and its headers, while the plugin is
/// still on. Under the lock a plugin is turned off under, so one turned off keeps none.
pub(crate) fn note_live(inner: &Inner, plugin: &str, url: &str, action: &str, headers: BTreeMap<String, String>) {
    let state = inner.state.lock();
    if state.plugins.iter().any(|p| p.id == plugin && p.enabled) {
        inner.plugins.note_live(plugin, url, action, headers);
    }
}

/// Remembers the headers a search's results name for their live pictures, for each plugin that
/// is still on.
pub(crate) fn note_found_live(inner: &Inner, found: &[SearchGroup]) {
    let state = inner.state.lock();
    for group in found.iter().filter(|group| state.plugins.iter().any(|p| p.id == group.plugin && p.enabled)) {
        inner.plugins.note_tile_live(&group.plugin, &group.items, true);
    }
}

/// Has a plugin told of what the person did to the item with this id on the home, when the
/// item is one that plugin published and its manifest asks to be told. A showing again is
/// told of an item that has since gone, too.
pub(crate) fn tell(inner: &Inner, state: &crate::State, home_id: &str, what: Deed) {
    let Some((plugin, item)) = home_id.strip_prefix("plugin:").and_then(|rest| rest.split_once(':')) else { return };
    let asks = state.plugins.iter().any(|p| p.id == plugin && p.enabled && p.manifest.told);
    let its_own = state.graph.get(home_id).is_some_and(|it| it.source == format!("plugin:{plugin}"));
    if !asks || item.is_empty() || !(its_own || what == Deed::Shown) {
        return;
    }
    inner.plugins.keep_word(plugin, Told { what, item: item.to_string() });
}

fn published_rows_key(plugin: &str) -> String {
    format!("rows:{plugin}")
}

/// The rows a plugin's last refresh published, as the store kept them for a new start.
pub(crate) fn stored_published_rows(store: &lounge_store::Store, plugin: &str) -> Vec<PublishedRow> {
    store.meta(&published_rows_key(plugin)).ok().flatten().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// Puts the rows a refresh published in place of the ones before, and writes them down only
/// when they differ. Rows that could not be written stay as they were, so the next refresh
/// tries again.
pub(crate) fn keep_published_rows(state: &mut crate::State, plugin: &str, rows: Vec<PublishedRow>) {
    if state.published_rows.get(plugin).map(Vec::as_slice).unwrap_or_default() == rows.as_slice() {
        return;
    }
    if let Err(e) = state.store.set_meta(&published_rows_key(plugin), &serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into())) {
        tracing::warn!("plugin {plugin}: could not store its rows: {e}");
        return;
    }
    if rows.is_empty() {
        state.published_rows.remove(plugin);
    } else {
        state.published_rows.insert(plugin.to_string(), rows);
    }
}

/// The ids of `plugin`'s rows the person keeps off the home, sorted: each one hidden in Settings
/// or from its menu, whether or not the last refresh made it, and every one while the home keeps
/// to apps. Kids mode is left out, since it is no choice about rows.
pub(crate) fn hidden_rows(state: &crate::State, plugin: &str) -> Vec<String> {
    let layout = &state.graph.layout;
    // Plugin ids hold no colon, so the prefix names this plugin's rows and no other's.
    let prefix = format!("plugin:{plugin}:");
    let mut hidden: Vec<String> = layout.row_visibility.iter().filter(|(_, shown)| !**shown).filter_map(|(row, _)| row.strip_prefix(&prefix)).map(str::to_string).collect();
    if layout.apps_only
        && let Some(entry) = state.plugins.iter().find(|p| p.id == plugin)
    {
        hidden.extend(crate::engine::plugin_rows(state, entry).into_iter().map(|row| row.id));
    }
    hidden.sort();
    hidden.dedup();
    hidden
}

/// The hidden rows of every plugin that is on, to compare before and after a change to the layout.
pub(crate) fn hidden_rows_of_all(state: &crate::State) -> HashMap<String, Vec<String>> {
    state.plugins.iter().filter(|p| p.enabled).map(|p| (p.id.clone(), hidden_rows(state, &p.id))).collect()
}

/// How many of a manifest's `for_apps` a plugin may ask after, so a long list cannot be used to
/// find out what else is on the TV.
const APPS_ASKED_AFTER: usize = 16;

/// Which of the apps a plugin's manifest is for are on the TV, in the manifest's order.
pub(crate) fn apps_on_tv(state: &crate::State, plugin: &str) -> Vec<String> {
    let Some(stored) = state.plugins.iter().find(|p| p.id == plugin) else { return Vec::new() };
    let asked = stored.manifest.for_apps.iter().take(APPS_ASKED_AFTER);
    asked.filter(|package| state.graph.get(&format!("app:{package}")).is_some()).cloned().collect()
}

/// The plugins that are on whose hidden rows differ from `before`.
pub(crate) fn hidden_rows_changed(state: &crate::State, before: &HashMap<String, Vec<String>>) -> Vec<String> {
    hidden_rows_of_all(state).into_iter().filter(|(id, now)| before.get(id).map(Vec::as_slice).unwrap_or_default() != now.as_slice()).map(|(id, _)| id).collect()
}

/// The picture a plugin is known by: its own icon, or that of an app on the TV it is for.
pub(crate) fn icon_of(plugins: &PluginManager, graph: &lounge_graph::Graph, id: &str, for_apps: &[String]) -> Option<String> {
    plugins.icon_path(id).or_else(|| for_apps.iter().find_map(|package| graph.get(&format!("app:{package}"))?.artwork.logo.clone()))
}

/// The file a plugin's icon is kept in, named for the picture. A changed icon gets a new name,
/// so a screen that remembers pictures by their path shows the new one.
fn icon_file(png: &[u8]) -> String {
    format!("icon-{}.png", &blake3::hash(png).to_hex()[..16])
}

/// Install-time data for the engine: which plugins are enabled and what rows they declare, in
/// the words of the language in use.
pub(crate) fn entries_from_rows(rows: &[PluginRow]) -> Vec<PluginEntry> {
    rows.iter()
        .filter_map(|r| {
            let manifest: Manifest = serde_json::from_str(&r.manifest_json).ok()?;
            Some(PluginEntry { id: r.id.clone(), manifest: manifest.spoken(), enabled: r.enabled })
        })
        .collect()
}

pub(crate) fn info_for(row: &PluginRow, manifest: &Manifest, settings: &[(String, String)], items: u32) -> PluginInfo {
    let manifest = &manifest.spoken();
    let setting_infos: Vec<PluginSettingInfo> = manifest
        .settings
        .iter()
        .map(|s| {
            // A value kept before an update changed what the setting takes is shown as it would be kept now.
            let value = settings.iter().find(|(k, _)| k == &s.key).and_then(|(_, v)| s.kept(v));
            PluginSettingInfo {
                key: s.key.clone(),
                label: s.label.clone(),
                kind: serde_json::to_value(s.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
                required: s.required,
                help: s.help.clone(),
                default_value: if s.kind.is_secret() { None } else { s.default.clone() },
                has_value: value.as_ref().map(|v| !v.is_empty()).unwrap_or(false),
                value: if s.kind.is_secret() { None } else { value },
                options: s.options.iter().map(|option| PluginSettingOption { value: option.value.clone(), label: option.label.clone() }).collect(),
                min: s.min,
                max: s.max,
            }
        })
        .collect();
    // How often it refreshes with its settings as they stand, said in seconds under a minute.
    let every_ms = manifest.refresh_every_ms(&|key| settings.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()));
    PluginInfo {
        id: row.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        publisher: row.publisher.clone(),
        publisher_name: manifest.publisher_name.clone(),
        kinds: manifest.kinds.iter().filter(|k| **k != Kind::Unknown).map(|k| format!("{k:?}").to_lowercase()).collect(),
        fetch_hosts: manifest.fetch_hosts.clone(),
        self_signed_servers: manifest.self_signed_servers,
        enabled: row.enabled,
        built_in: row.built_in,
        configured: configured(manifest, settings),
        refresh_minutes: if every_ms < 60_000 { manifest.refresh_minutes_or_default() } else { ((every_ms + 59_999) / 60_000) as u32 },
        refresh_seconds: if every_ms < 60_000 { (every_ms / 1000) as u32 } else { 0 },
        last_refresh_ms: row.last_refresh_ms,
        last_error: row.last_error.clone(),
        ask: None,
        items,
        settings: setting_infos,
        for_apps: manifest.for_apps.clone(),
        update_asks_to_reach: Vec::new(),
        answers_alone: manifest.answers_alone,
        told: manifest.told,
        icon_path: None,
        refreshing: false,
    }
}

/// Where the store keeps the id of the plugin chosen to answer Ask AI. Unset, Ask AI is off.
pub(crate) const ASK_META: &str = "ask.plugin";

/// The plugin chosen to answer Ask AI, when it is on and has what it needs.
pub(crate) fn answerer(state: &crate::State) -> Option<PluginEntry> {
    let chosen = state.store.meta(ASK_META).ok().flatten().filter(|id| !id.is_empty())?;
    state
        .plugins
        .iter()
        .find(|p| p.id == chosen && p.enabled && p.manifest.kinds.contains(&Kind::Assistant))
        .filter(|p| configured(&p.manifest, &state.store.plugin_settings(&p.id).unwrap_or_default()))
        .cloned()
}

/// A request as an assistant that answers alone is given it: what the person and the assistant
/// said and the language, with Lounge's instructions, the TV's contents and the tools left out.
fn words_only(request: ChatRequest) -> ChatRequest {
    use lounge_plugin_api::{ChatMessage, ChatRole};
    let messages = request
        .messages
        .into_iter()
        .filter(|m| matches!(m.role, ChatRole::User | ChatRole::Assistant) && !m.text.trim().is_empty())
        .map(|m| ChatMessage { role: m.role, text: m.text, ..Default::default() })
        .collect();
    ChatRequest { messages, tools: Vec::new(), language: request.language }
}

fn configured(manifest: &Manifest, settings: &[(String, String)]) -> bool {
    manifest.settings.iter().filter(|s| s.required).all(|s| settings.iter().any(|(k, v)| k == &s.key && !v.is_empty()))
}

/// Starts the plugin threads. A few run refreshes, so one plugin waiting on its server does not
/// hold up the rest; one answers searches and one answers presses; and one, once a minute, queues
/// the refreshes that are due and lets idle modules go.
pub(crate) fn spawn(inner: Arc<Inner>, jobs: Receivers, services: Arc<CoreServices>) {
    let _ = services.inner.set(Arc::downgrade(&inner));
    let answering = |name: &str, rx: crossbeam_channel::Receiver<PluginJob>| {
        let inner = Arc::clone(&inner);
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    crate::guarded("a plugin call", || answer(&inner, job));
                }
            })
            .expect("spawn a plugin thread");
    };
    answering("lounge-plugin-calls", jobs.calls);
    answering("lounge-plugin-resolve", jobs.resolve);
    // A plugin passing word on to its service waits on that service, and no press waits on it.
    answering("lounge-plugin-told", jobs.told);
    answering("lounge-plugin-sheet", jobs.sheets);
    // A question given up on still waits out its model, so the next one has a thread to itself.
    for n in 0..CHAT_WORKERS {
        answering(&format!("lounge-plugin-chat-{n}"), jobs.chats.clone());
    }
    for n in 0..REFRESH_WORKERS {
        answering(&format!("lounge-plugin-refresh-{n}"), jobs.refresh.clone());
    }
    let weak = Arc::downgrade(&inner);
    let pressed = jobs.pressed;
    std::thread::Builder::new()
        .name("lounge-plugin-press".into())
        .spawn(move || refresh_after_presses(weak, pressed))
        .expect("spawn the plugin press thread");
    let weak = Arc::downgrade(&inner);
    let rows = jobs.rows;
    std::thread::Builder::new()
        .name("lounge-plugin-rows".into())
        .spawn(move || refresh_after_row_changes(weak, rows))
        .expect("spawn the plugin rows thread");
    let weak = Arc::downgrade(&inner);
    let wake = jobs.wake;
    std::thread::Builder::new()
        .name("lounge-plugins".into())
        .spawn(move || {
            let mut idle_checked = Instant::now();
            loop {
                let pace = weak.upgrade().map(|inner| schedule_pace(&inner)).unwrap_or(DUE_EVERY);
                if wake.recv_timeout(pace) == Err(crossbeam_channel::RecvTimeoutError::Disconnected) {
                    break;
                }
                let Some(inner) = weak.upgrade() else { break };
                crate::guarded("the plugin schedule", || {
                    refresh_what_is_due(&inner);
                    if idle_checked.elapsed() >= DUE_EVERY {
                        idle_checked = Instant::now();
                        inner.plugins.forget_idle_modules();
                    }
                });
            }
        })
        .expect("spawn the plugin schedule thread");
}

/// How long a press waits for another before its plugin is refreshed, and the longest it waits.
const PRESS_SETTLES: Duration = Duration::from_millis(250);
const PRESS_WAITS_AT_MOST: Duration = Duration::from_secs(1);
/// How long after that refresh the plugin is read once more, for a device that reports late.
const SECOND_LOOK: Duration = Duration::from_secs(2);

/// How long a change to a plugin's hidden rows waits for another before the plugin is
/// refreshed, and the longest it waits.
pub(crate) const ROWS_SETTLE: Duration = Duration::from_secs(2);
const ROWS_WAIT_AT_MOST: Duration = Duration::from_secs(10);

/// Refreshes a plugin once the person has stopped hiding and showing its rows for a moment.
fn refresh_after_row_changes(inner: Weak<Inner>, changed: crossbeam_channel::Receiver<String>) {
    while let Ok(id) = changed.recv() {
        let Some(inner) = inner.upgrade() else { break };
        let first = Instant::now();
        loop {
            let latest = inner.plugins.rows_changed.lock().get(&id).copied().unwrap_or(first);
            let wait = (latest + ROWS_SETTLE).min(first + ROWS_WAIT_AT_MOST).saturating_duration_since(Instant::now());
            if wait.is_zero() {
                break;
            }
            std::thread::sleep(wait);
        }
        inner.plugins.rows_changed.lock().remove(&id);
        inner.plugins.refresh_soon(&id);
    }
}

/// Refreshes a plugin a moment after a press that changed something, and once more a little
/// later. It runs on a thread of its own, so a slow refresh elsewhere does not hold a press's up.
fn refresh_after_presses(inner: Weak<Inner>, pressed: crossbeam_channel::Receiver<String>) {
    let mut second_looks: Vec<(Instant, String)> = Vec::new();
    loop {
        let next = second_looks.iter().map(|(at, _)| *at).min();
        let id = match next {
            Some(at) => match pressed.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(id) => Some(id),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            },
            None => match pressed.recv() {
                Ok(id) => Some(id),
                Err(_) => break,
            },
        };
        let Some(inner) = inner.upgrade() else { break };
        match id {
            Some(id) => {
                // Wait until the presses stop, but not for long.
                let first = Instant::now();
                loop {
                    let latest = inner.plugins.pressed.lock().get(&id).copied().unwrap_or(first);
                    let until = (latest + PRESS_SETTLES).min(first + PRESS_WAITS_AT_MOST);
                    let wait = until.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        break;
                    }
                    std::thread::sleep(wait);
                }
                inner.plugins.pressed.lock().remove(&id);
                second_looks.retain(|(_, other)| other != &id);
                crate::guarded("a refresh after a press", || refresh_now(&inner, &id));
                second_looks.push((Instant::now() + SECOND_LOOK, id));
            }
            None => {
                let now = Instant::now();
                let (due, later): (Vec<_>, Vec<_>) = second_looks.drain(..).partition(|(at, _)| *at <= now);
                second_looks = later;
                for (_, id) in due {
                    // A newer press brings its own refresh.
                    if !inner.plugins.pressed.lock().contains_key(&id) {
                        crate::guarded("a refresh after a press", || refresh_now(&inner, &id));
                    }
                }
            }
        }
    }
}

/// Runs a plugin's refresh on this thread, or has the one already running followed by another.
fn refresh_now(inner: &Arc<Inner>, id: &str) {
    if let Some(_running) = Running::begin(&inner.plugins, id) {
        run_refresh(inner, id);
    }
}

/// Marks a plugin's refresh as running for as long as it is held. When it ends, a refresh asked
/// for meanwhile is queued.
struct Running<'a> {
    plugins: &'a PluginManager,
    id: &'a str,
}

impl<'a> Running<'a> {
    /// `None` when the plugin's refresh is already running; that one is then followed by another.
    fn begin(plugins: &'a PluginManager, id: &'a str) -> Option<Running<'a>> {
        let mut refreshes = plugins.refreshes.lock();
        refreshes.queued.remove(id);
        if let Some(again) = refreshes.running.get_mut(id) {
            *again = true;
            return None;
        }
        refreshes.running.insert(id.to_string(), false);
        Some(Running { plugins, id })
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        {
            // Ended and queued again in one step, so the plugin never reads as idle between the two.
            let mut refreshes = self.plugins.refreshes.lock();
            let again = refreshes.running.remove(self.id).unwrap_or(false);
            if again && refreshes.queued.insert(self.id.to_string()) {
                let _ = self.plugins.refresh_tx.send(PluginJob::Refresh(self.id.to_string()));
            }
        }
        // The schedule works out afresh when this plugin is next due.
        self.plugins.wake_schedule();
    }
}

/// What a press says when its tile's plugin has been turned off or removed since the tile was drawn.
pub(crate) const NOT_RUNNING: &str = mark!("Its plugin is turned off or no longer installed. Turn the plugin on, then try again.");

/// How many turns with a model run at once.
const CHAT_WORKERS: usize = 2;
/// How long the screen waits on one turn with a model.
const CHAT_WAIT: Duration = Duration::from_secs(80);
const MODEL_SLOW: &str = mark!("The AI model took too long to answer. Try again in a moment.");
const NO_MODEL: &str = mark!("No AI model is set up. Turn on Ask AI in Settings and say which model to use.");

fn answer(inner: &Arc<Inner>, job: PluginJob) {
    match job {
        PluginJob::Chat { asked, .. } if asked.elapsed() >= CHAT_WAIT => {}
        PluginJob::Chat { request, reply, .. } => {
            let entry = answerer(&inner.state.lock());
            let result = match entry {
                Some(e) if e.manifest.answers_alone => inner.plugins.chat(&e, &words_only(request)),
                Some(e) => inner.plugins.chat(&e, &request),
                None => Err(tr(NO_MODEL)),
            };
            let _ = reply.send(result);
        }
        PluginJob::Refresh(id) => {
            if let Some(_running) = Running::begin(&inner.plugins, &id) {
                run_refresh(inner, &id);
            }
        }
        PluginJob::Told(plugin) => {
            // Each plugin is told on a thread of its own, so one that waits on its service
            // holds up no other. One already being told takes this word when it is done.
            if !inner.plugins.telling.lock().insert(plugin.clone()) {
                return;
            }
            let (own, named) = (Arc::clone(inner), plugin.clone());
            let started = std::thread::Builder::new().name("lounge-plugin-told".into()).spawn(move || tell_in_turn(&own.plugins, &named, || pass_word(&own, &named)));
            if started.is_err() {
                inner.plugins.telling.lock().remove(&plugin);
                inner.plugins.forget_word(&plugin);
            }
        }
        PluginJob::Resolve { plugin, action, reply } => {
            let entry = inner.state.lock().plugins.iter().find(|p| p.id == plugin && p.enabled).cloned();
            let result = match entry {
                Some(e) => inner.plugins.resolve(&e, &action),
                None => Err(tr(NOT_RUNNING)),
            };
            // It did the work itself, so what its tiles say is out of date.
            if result.as_ref().is_ok_and(Action::did_the_work) {
                inner.plugins.refresh_after_press(&plugin);
            }
            let _ = reply.send(result);
        }
        PluginJob::Sheet { plugin, id, reply } => {
            let entry = inner.state.lock().plugins.iter().find(|p| p.id == plugin && p.enabled).cloned();
            let result = match entry {
                Some(e) => inner.plugins.sheet(&e, &id),
                None => Err(tr(NOT_RUNNING)),
            };
            let _ = reply.send(result);
        }
        PluginJob::Search { query, generation, reply } => {
            if generation < inner.plugins.search_generation.load(Ordering::Relaxed) {
                let _ = reply.send(Vec::new());
                return;
            }
            let entries: Vec<PluginEntry> = {
                let state = inner.state.lock();
                state
                    .plugins
                    .iter()
                    .filter(|p| p.enabled && p.manifest.kinds.contains(&Kind::Search))
                    .filter(|p| configured(&p.manifest, &state.store.plugin_settings(&p.id).unwrap_or_default()))
                    .cloned()
                    .collect()
            };
            let found = inner.plugins.search(&entries, &query, generation);
            note_found_live(inner, &found);
            let _ = reply.send(found);
        }
    }
}

/// How often the refresh thread looks for plugins whose refresh is due.
const DUE_EVERY: Duration = Duration::from_secs(60);
/// The least it sleeps between looks, so a refresh that is running is not asked after in a spin.
const DUE_NO_SOONER: Duration = Duration::from_millis(500);
/// The soonest a failed refresh is tried again, however short the plugin's interval.
const RETRY_NO_SOONER_MS: i64 = 60_000;
/// How long a plugin that refreshes by the second may go without a line in its log.
const QUIET_LOG_FOR_MS: i64 = 10 * 60_000;

/// How long the schedule sleeps before its next look: a minute, or until the first plugin that
/// refreshes by the second falls due, so its tiles are never older than it asked for.
fn schedule_pace(inner: &Inner) -> Duration {
    if !inner.screen_on.load(Ordering::Relaxed) {
        return DUE_EVERY;
    }
    // One whose refresh is waiting or running wakes the schedule itself when it ends.
    let refreshing = inner.plugins.refreshing();
    let state = inner.state.lock();
    let fast = |p: &&PluginEntry| p.enabled && p.manifest.refresh_seconds > 0 && !refreshing.contains(&p.id);
    if !state.plugins.iter().any(|p| fast(&p)) {
        return DUE_EVERY;
    }
    let rows = state.store.plugins().unwrap_or_default();
    let unrecorded = inner.plugins.unrecorded_refresh.lock();
    let now = now_ms();
    let soonest = state
        .plugins
        .iter()
        .filter(fast)
        .map(|p| {
            let row = rows.iter().find(|r| r.id == p.id);
            let last = row.and_then(|r| r.last_refresh_ms).max(unrecorded.get(&p.id).copied());
            due_in_ms(last, row.is_some_and(|r| r.last_error.is_some()), refresh_every_ms(&state.store, p), now)
        })
        .min()
        .unwrap_or(i64::MAX);
    Duration::from_millis(soonest.clamp(0, DUE_EVERY.as_millis() as i64) as u64).max(DUE_NO_SOONER)
}

/// How soon a failed refresh is tried again, when the plugin's own interval is longer. A sign-in
/// that waits on the user fails until it is done, and its code must not expire in between.
const RETRY_AFTER_FAILURE_MS: i64 = 5 * 60_000;

/// How often a plugin whose ask finishes elsewhere, such as a sign-in code, is refreshed to see
/// whether it has, and for how long after the ask first showed or the person last refreshed it
/// or had its page open. After that it waits like any failed refresh.
const ASK_AGAIN_EVERY: Duration = Duration::from_secs(5);
const ASK_AGAIN_FOR_MS: i64 = 5 * 60_000;
/// The longest an open page keeps a watch up, so one left open does not ask all night.
const ASK_AGAIN_WHILE_SHOWN_MS: i64 = 30 * 60_000;
/// A page not heard from for this long has been closed.
const PAGE_GONE_MS: i64 = 15_000;

/// Whether a plugin last refreshed at `last_ms` is due again at `now`, refreshing every `every_ms`.
fn refresh_due(last_ms: Option<i64>, failed: bool, every_ms: i64, now: i64) -> bool {
    due_in_ms(last_ms, failed, every_ms, now) <= 0
}

/// How long until such a plugin is due, in milliseconds; nothing or less once it is.
fn due_in_ms(last_ms: Option<i64>, failed: bool, every_ms: i64, now: i64) -> i64 {
    let Some(last) = last_ms else { return 0 };
    let mut every = every_ms;
    if failed {
        every = every.clamp(RETRY_NO_SOONER_MS, RETRY_AFTER_FAILURE_MS);
    }
    last + every - now
}

/// How long a plugin leaves between refreshes with its settings as they stand, in milliseconds.
fn refresh_every_ms(store: &lounge_store::Store, plugin: &PluginEntry) -> i64 {
    if plugin.manifest.refresh_seconds == 0 {
        return plugin.manifest.refresh_every_ms(&|_| None);
    }
    let settings = store.plugin_settings(&plugin.id).unwrap_or_default();
    plugin.manifest.refresh_every_ms(&|key| settings.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
}

/// The enabled plugins whose refresh is due and neither waiting nor running, or none while the
/// screen is off.
fn due(inner: &Inner) -> Vec<String> {
    if !inner.screen_on.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let refreshing = inner.plugins.refreshing();
    let state = inner.state.lock();
    let rows = state.store.plugins().unwrap_or_default();
    let unrecorded = inner.plugins.unrecorded_refresh.lock();
    let now = now_ms();
    state
        .plugins
        .iter()
        .filter(|p| p.enabled && !refreshing.contains(&p.id))
        .filter(|p| {
            let row = rows.iter().find(|r| r.id == p.id);
            let last = row.and_then(|r| r.last_refresh_ms).max(unrecorded.get(&p.id).copied());
            refresh_due(last, row.is_some_and(|r| r.last_error.is_some()), refresh_every_ms(&state.store, p), now)
        })
        .map(|p| p.id.clone())
        .collect()
}

/// Queue a refresh for each plugin whose refresh is due, rather than leave it for the next
/// check a minute on.
pub(crate) fn refresh_what_is_due(inner: &Inner) {
    for id in due(inner) {
        inner.plugins.refresh_soon(&id);
    }
}

/// Queue a refresh for each plugin that fell due while Lounge was closed, rather than leave it
/// for the first check a minute after opening. One whose last refresh failed, or stopped to ask
/// the person something, is tried again too: what it asked is only remembered while Lounge runs.
pub(crate) fn refresh_due_soon(inner: &Inner) {
    let mut ids = due(inner);
    if inner.screen_on.load(Ordering::Relaxed) {
        let state = inner.state.lock();
        ids.extend(stopped_last_time(&state.plugins, &state.store.plugins().unwrap_or_default()));
    }
    for id in ids {
        inner.plugins.refresh_soon(&id);
    }
}

/// The plugins that are on and whose last refresh brought an error or an ask.
fn stopped_last_time(entries: &[PluginEntry], rows: &[lounge_store::PluginRow]) -> Vec<String> {
    entries.iter().filter(|p| p.enabled && rows.iter().any(|r| r.id == p.id && r.last_error.is_some())).map(|p| p.id.clone()).collect()
}

fn record_refresh(inner: &Inner, store: &lounge_store::Store, id: &str, error: Option<&str>) {
    let now = now_ms();
    let mut unrecorded = inner.plugins.unrecorded_refresh.lock();
    match store.plugin_set_refresh(id, now, error) {
        Ok(()) => {
            unrecorded.remove(id);
        }
        Err(e) => {
            tracing::warn!("plugin {id}: could not record its refresh: {e}");
            unrecorded.insert(id.to_string(), now);
        }
    }
}

fn run_refresh(inner: &Arc<Inner>, id: &str) {
    let (entry, since) = {
        let state = inner.state.lock();
        let Some(entry) = state.plugins.iter().find(|p| p.id == id && p.enabled).cloned() else { return };
        let since = state.store.plugins().ok().and_then(|rows| rows.into_iter().find(|r| r.id == id).and_then(|r| r.last_success_ms));
        (entry, since)
    };
    let ctx = RefreshContext {
        now_ms: now_ms(),
        utc_offset_minutes: inner.utc_offset_minutes.load(Ordering::Relaxed),
        tier: inner.config.tier.letter().to_string(),
        since_ms: since,
        window_hours: WINDOW_HOURS,
    };
    let started = Instant::now();
    // A panic while running the plugin or fetching its pictures is that refresh's error, so the
    // plugin waits its interval rather than failing again every minute.
    let outcome = crate::guarded("a plugin refresh", || inner.plugins.refresh(&entry, &ctx))
        .unwrap_or_else(|| Err(Stopped::Failed(t!("the refresh stopped on an error inside Lounge"))));
    if !matches!(outcome, Err(Stopped::Asks(_))) {
        inner.plugins.asks.lock().remove(id);
    }
    match outcome {
        Ok((items, rows, notes)) => {
            // A plugin that refreshes by the second says so only when something is different.
            let quiet = entry.manifest.refresh_seconds > 0 && {
                let mut said = inner.plugins.quiet_log.lock();
                let same = said.get(id).is_some_and(|(count, at)| *count == items.len() && ctx.now_ms - at < QUIET_LOG_FOR_MS);
                if !same {
                    said.insert(id.to_string(), (items.len(), ctx.now_ms));
                }
                same
            };
            if !quiet {
                tracing::info!("plugin {id}: {} items in {} ms", items.len(), started.elapsed().as_millis());
                push_log(&inner.plugins.logs, id, 1, &format!("refreshed: {} items in {} ms", items.len(), started.elapsed().as_millis()));
            }
            for n in &notes {
                push_log(&inner.plugins.logs, id, 2, n);
            }
            // Screensavers never become tiles; they are kept apart for the screensaver.
            let (scenes, problems) = screensavers::from_items(id, &entry.manifest.name, items.iter().map(|r| &r.item));
            for p in &problems {
                push_log(&inner.plugins.logs, id, 2, p);
            }
            let items: Vec<ReadyItem> = items.into_iter().filter(|r| r.item.kind != ApiItemKind::Screensaver).collect();
            {
                let state = inner.state.lock();
                if !state.plugins.iter().any(|p| p.id == id && p.enabled) {
                    return;
                }
                record_refresh(inner, &state.store, id, None);
                screensavers::save(&state.store, id, &scenes);
                // Under the lock a plugin is turned off under, so one turned off keeps no headers.
                inner.plugins.note_tile_live(id, &items, false);
            }
            inner.enqueue_job(worker::Job::PluginItems { plugin: id.to_string(), items, rows });
        }
        // Recorded like a failure, so the plugin is tried again soon and a restart still has
        // the sentence to show; the screens are given the ask itself. Its words are cut down like
        // an error's, so only the link carries an address whole.
        Err(Stopped::Asks(ask)) => {
            let say = clip_bytes(&redact_urls(&ask.say), 1000).to_string();
            let ask = Ask { say: say.clone(), after: ask.after.as_deref().map(redact_urls), ..ask };
            let now = now_ms();
            let (watch, changed) = {
                let state = inner.state.lock();
                // Turned off while it ran, it asks nothing.
                if !state.plugins.iter().any(|p| p.id == id && p.enabled) {
                    return;
                }
                record_refresh(inner, &state.store, id, Some(&say));
                let mut asks = inner.plugins.asks.lock();
                let earlier = asks.get(id);
                let changed = earlier.is_none_or(|p| p.ask != ask);
                let (since_ms, watched) = PendingAsk::carried_on(earlier, &ask, now);
                // One watch at a time: a new one starts only when none is sleeping.
                let sleeping = earlier.and_then(|p| p.watch);
                let started = (watched && sleeping.is_none()).then(|| inner.plugins.ask_watches.fetch_add(1, Ordering::Relaxed));
                asks.insert(id.to_string(), PendingAsk { ask, since_ms, watch: if watched { sleeping.or(started) } else { None } });
                (started, changed)
            };
            if let Some(watch) = watch {
                ask_again_soon(inner, id, watch);
            }
            // A watched ask comes round every few seconds; it is written down once.
            if changed {
                tracing::info!("plugin {id} waits on the person: {say}");
                push_log(&inner.plugins.logs, id, 1, &format!("waiting: {say}"));
                inner.enqueue_job(worker::Job::Rebuild);
            }
        }
        Err(Stopped::Failed(e)) => {
            inner.plugins.quiet_log.lock().remove(id);
            let e = clip_bytes(&redact_urls(&e), 1000).to_string();
            tracing::warn!("plugin {id}: {e}");
            push_log(&inner.plugins.logs, id, 3, &e);
            record_refresh(inner, &inner.state.lock().store, id, Some(&e));
            inner.enqueue_job(worker::Job::Rebuild);
        }
    }
}

/// Refreshes a plugin that shows a sign-in code once more in a few seconds, so the TV notices
/// by itself when the code has been entered.
fn ask_again_soon(inner: &Arc<Inner>, id: &str, watch: u64) {
    let (weak, id) = (Arc::downgrade(inner), id.to_string());
    std::thread::spawn(move || {
        std::thread::sleep(ASK_AGAIN_EVERY);
        let Some(inner) = weak.upgrade() else { return };
        // Only the watch this thread belongs to goes on; an ask made since has its own.
        let ours = inner.plugins.asks.lock().get_mut(&id).filter(|p| p.watch == Some(watch)).map(|p| p.watch = None).is_some();
        if ours && inner.screen_on.load(Ordering::Relaxed) {
            inner.plugins.refresh_soon(&id);
        }
    });
}

/// A plugin's link as an http or https address, with `https://` when it names no scheme. It is
/// opened on a phone, so one of another kind, or that names no plain host, is not shown.
fn web_link(link: &str) -> Option<String> {
    let link = link.trim();
    let lower = link.to_ascii_lowercase();
    let full = if lower.starts_with("https://") || lower.starts_with("http://") { link.to_string() } else { format!("https://{link}") };
    let authority = full.split_once("://")?.1.split(['/', '?', '#']).next()?;
    (plain_host(authority) && !full.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(full)
}

/// Whether `authority` is a host name or address literal with at most a port after it.
fn plain_host(authority: &str) -> bool {
    let (host, port) = match authority.rfind(':') {
        // An IPv6 literal's own colons sit inside its brackets.
        Some(i) if !authority[i..].contains(']') => (&authority[..i], Some(&authority[i + 1..])),
        _ => (authority, None),
    };
    let named = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(v6) => !v6.is_empty() && v6.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.'),
        None => !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'),
    };
    named && port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

/// A plugin's ask as the screens show it: the link with its scheme, as it is read out when it is
/// short enough to type, and a QR code of it for the TV.
fn shown_ask(id: &str, ask: &Ask, ask_dir: &Path) -> crate::PluginAsk {
    let link = ask.link.as_deref().and_then(web_link);
    // A long address is for scanning or tapping, not for reading out.
    let link_text = link.as_deref().map(|l| l.split_once("://").map_or(l, |(_, rest)| rest).trim_end_matches('/')).filter(|bare| bare.len() <= 40).map(str::to_string);
    let qr_png_path = link.as_deref().and_then(|l| ask_qr(id, l, ask_dir));
    crate::PluginAsk { say: ask.say.clone(), link, link_text, code: ask.code.clone(), after: ask.after.clone(), qr_png_path, new_code: ask.code_key.is_some(), watched: ask.watch }
}

/// The QR picture for a plugin's link, in the plugin's own folder and drawn once per link; the
/// one before it is removed.
fn ask_qr(id: &str, link: &str, ask_dir: &Path) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    link.hash(&mut hasher);
    let dir = single_component(ask_dir, id)?;
    let png = dir.join(format!("{:016x}.png", hasher.finish()));
    if !png.exists() {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok()?;
        lounge_companion::qr_png(link, &png, 10).ok()?;
    }
    Some(png.to_string_lossy().into_owned())
}

impl Inner {
    pub(crate) fn plugins_info(&self) -> Vec<PluginInfo> {
        let state = self.state.lock();
        let rows = state.store.plugins().unwrap_or_default();
        let asks = self.plugins.asks.lock();
        let refreshing = self.plugins.refreshing();
        rows.iter()
            .filter_map(|row| {
                let manifest: Manifest = serde_json::from_str(&row.manifest_json).ok()?;
                let settings = state.store.plugin_settings(&row.id).unwrap_or_default();
                let items = state.graph.count_source(&format!("plugin:{}", row.id)) as u32;
                let mut info = info_for(row, &manifest, &settings, items);
                info.icon_path = icon_of(&self.plugins, &state.graph, &row.id, &manifest.for_apps);
                info.refreshing = refreshing.contains(&row.id);
                if !row.enabled {
                    info.update_asks_to_reach = reach_in_words(&held_back(&state.store, &row.id));
                }
                // A plugin that waits on the person has a step to show, not a problem.
                if let Some(pending) = asks.get(&row.id).filter(|_| row.enabled) {
                    info.last_error = None;
                    info.ask = Some(shown_ask(&row.id, &pending.ask, &self.plugins.ask_dir));
                }
                Some(info)
            })
            .collect()
    }

    pub(crate) fn plugin_install(&self, path: &Path, built_in: bool) -> Result<PluginInfo, String> {
        let _one_at_a_time = self.plugins.installing.lock();
        let id = lounge_plugins::bundle::Bundle::read(path).map_err(|e| e.to_string())?.manifest.id;
        let existing = self.state.lock().store.plugins().map_err(|e| e.to_string())?.into_iter().find(|r| r.id == id);
        let (row, manifest, added) = self.plugins.install(path, built_in, existing.as_ref())?;
        // The store keeps a plugin's switch through an update, so one turned off by it is turned
        // off here, which also takes away what it published.
        let turned_off = existing.as_ref().is_some_and(|e| e.enabled) && !row.enabled;
        if turned_off {
            self.plugin_set_enabled(&row.id, false);
        }
        let (mut info, released) = {
            let mut state = self.state.lock();
            state.store.plugin_upsert(&row).map_err(|e| e.to_string())?;
            // Kept for the screens until the person allows it, together with what an earlier
            // update asked for that they have not allowed yet.
            let before = if row.enabled { Vec::new() } else { held_back(&state.store, &row.id) };
            let held = if turned_off || !before.is_empty() { still_held(&before, &added, &manifest) } else { Vec::new() };
            set_held_back(&state.store, &row.id, &held);
            let released = !before.is_empty() && held.is_empty();
            let rows = state.store.plugins().map_err(|e| e.to_string())?;
            state.plugins = entries_from_rows(&rows);
            let settings = state.store.plugin_settings(&row.id).map_err(|e| e.to_string())?;
            let stored = rows.into_iter().find(|r| r.id == row.id).unwrap_or(row.clone());
            let mut info = info_for(&stored, &manifest, &settings, 0);
            info.icon_path = icon_of(&self.plugins, &state.graph, &stored.id, &manifest.for_apps);
            info.update_asks_to_reach = reach_in_words(&held);
            (info, released)
        };
        // Only an update's ask kept it off, and this update asks for nothing the person has not allowed.
        if released {
            push_log(&self.plugins.logs, &info.id, 1, "turned back on: this update asks to reach nothing new");
            self.plugin_set_enabled(&info.id, true);
            info.enabled = true;
        }
        if info.enabled {
            self.plugins.refresh_now(&info.id);
            info.refreshing = true;
        }
        self.enqueue_job(worker::Job::Rebuild);
        Ok(info)
    }

    fn installed(&self, id: &str) -> bool {
        valid_plugin_id(id) && self.state.lock().plugins.iter().any(|p| p.id == id)
    }

    /// Removes a plugin and everything it stored. One that comes with Lounge is only turned off,
    /// since removing it would also free its id for another publisher's bundle.
    pub(crate) fn plugin_remove(&self, id: &str) -> Result<(), String> {
        if !self.installed(id) {
            return Ok(());
        }
        let built_in = self.state.lock().store.plugins().unwrap_or_default().iter().any(|r| r.id == id && r.built_in);
        if built_in {
            return Err(t!("A plugin that comes with Lounge can be turned off but not removed"));
        }
        {
            let mut state = self.state.lock();
            let _ = state.store.plugin_remove(id);
            state.stored_rows.forget(&format!("plugin:{id}"));
            screensavers::clear(&state.store, id);
            keep_published_rows(&mut state, id, Vec::new());
            set_held_back(&state.store, id, &[]);
            state.graph.replace_source(&format!("plugin:{id}"), Vec::new());
            let rows = state.store.plugins().unwrap_or_default();
            state.plugins = entries_from_rows(&rows);
        }
        self.plugins.remove_files(id);
        self.plugins.forget_ask(id);
        self.enqueue_job(worker::Job::Rebuild);
        Ok(())
    }

    /// The person turning a plugin on or off themselves. One they turned off is not suggested
    /// to them again.
    pub(crate) fn plugin_switch(&self, id: &str, enabled: bool) {
        if !enabled && self.installed(id) {
            let mut state = self.state.lock();
            state.graph.layout.dismissed_notices.insert(crate::engine::plugin_notice(id));
            let layout = state.graph.layout.clone();
            if let Err(e) = state.store.save_layout(&layout) {
                tracing::error!("could not store the layout: {e}");
            }
        }
        self.plugin_set_enabled(id, enabled);
    }

    pub(crate) fn plugin_set_enabled(&self, id: &str, enabled: bool) {
        if !self.installed(id) {
            return;
        }
        {
            let mut state = self.state.lock();
            let _ = state.store.plugin_set_enabled(id, enabled);
            if enabled {
                // Turning it on allows whatever its update asked to reach.
                set_held_back(&state.store, id, &[]);
            } else {
                self.plugins.forget_ask(id);
                self.plugins.forget_live(id);
                let _ = state.store.replace_items(&format!("plugin:{id}"), &[], now_ms());
                state.stored_rows.forget(&format!("plugin:{id}"));
                screensavers::clear(&state.store, id);
                keep_published_rows(&mut state, id, Vec::new());
                state.graph.replace_source(&format!("plugin:{id}"), Vec::new());
            }
            let rows = state.store.plugins().unwrap_or_default();
            state.plugins = entries_from_rows(&rows);
        }
        if enabled {
            self.plugins.refresh_now(id);
        }
        self.enqueue_job(worker::Job::Rebuild);
    }

    /// Saves one of a plugin's settings and refreshes the plugin. A value the setting cannot
    /// take is left unsaved and said in a sentence.
    pub(crate) fn plugin_set_setting(&self, id: &str, key: &str, value: Option<String>) -> Result<(), String> {
        if !self.installed(id) {
            return Ok(());
        }
        let enabled = {
            let state = self.state.lock();
            let Some(entry) = state.plugins.iter().find(|p| p.id == id) else { return Ok(()) };
            if !store_setting(&state.store, &entry.manifest, id, key, value.as_deref()) {
                let label = entry.manifest.settings.iter().find(|s| s.key == key).map_or(key, |s| s.label.as_str());
                // Translators: {setting} is the label of one of a plugin's settings, such as "Units" or "Days ahead".
                return Err(t!("{setting} can't take that value.", setting = label));
            }
            entry.enabled
        };
        if enabled {
            self.plugins.refresh_now(id);
        }
        Ok(())
    }
}

/// Stable negative channel key for a plugin channel, so it never collides with TvProvider ids.
pub(crate) fn channel_key(plugin: &str, channel: &str) -> i64 {
    let hash = blake3::hash(format!("{plugin}\0{channel}").as_bytes());
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&hash.as_bytes()[..8]);
    let v = i64::from_le_bytes(bytes) | i64::MIN;
    if v == i64::MIN { i64::MIN + 1 } else { v }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assistant_that_answers_alone_is_given_only_what_was_said() {
        use lounge_plugin_api::{ChatCall, ChatMessage, ChatRole, ChatTool};
        let said = |role: ChatRole, text: &str| ChatMessage { role, text: text.into(), ..Default::default() };
        let request = ChatRequest {
            messages: vec![
                said(ChatRole::System, "On this TV: Netflix"),
                said(ChatRole::User, "lights on"),
                ChatMessage { role: ChatRole::Assistant, calls: vec![ChatCall { id: "c1".into(), name: "find".into(), arguments: "{}".into() }], ..Default::default() },
                ChatMessage { role: ChatRole::Tool, text: "Netflix".into(), call_id: Some("c1".into()), ..Default::default() },
                said(ChatRole::Assistant, "Done."),
                said(ChatRole::User, "and off again"),
            ],
            tools: vec![ChatTool { name: "find".into(), description: String::new(), parameters: serde_json::json!({}) }],
            language: Some("de".into()),
        };
        let given = words_only(request);
        assert_eq!(given.messages, vec![said(ChatRole::User, "lights on"), said(ChatRole::Assistant, "Done."), said(ChatRole::User, "and off again")]);
        assert!(given.tools.is_empty());
        assert_eq!(given.language.as_deref(), Some("de"));
    }

    #[test]
    fn channel_keys_are_negative_and_stable() {
        let a = channel_key("tv.lounge.iptv", "abc.au");
        assert!(a < 0);
        assert_eq!(a, channel_key("tv.lounge.iptv", "abc.au"));
        assert_ne!(a, channel_key("tv.lounge.iptv", "sbs.au"));
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(version_older("1.2", "1.10"));
        assert!(version_older("0.9.9", "1"));
        assert!(!version_older("1", "1.0"));
        assert!(!version_older("2", "1.9"));
        assert!(!version_older("beta", "1"));
    }

    #[test]
    fn what_an_update_asks_to_reach_waits_until_a_later_one_stops_asking() {
        let s = |v: &[&str]| v.iter().map(|h| h.to_string()).collect::<Vec<String>>();
        let manifest = Manifest { fetch_hosts: s(&["a.example", "b.example", "c.example"]), self_signed_servers: true, ..Default::default() };
        assert_eq!(still_held(&[], &s(&["b.example"]), &manifest), s(&["b.example"]));
        assert_eq!(still_held(&s(&["b.example"]), &s(&["c.example", "b.example"]), &manifest), s(&["b.example", "c.example"]));
        assert_eq!(still_held(&s(&["gone.example", SELF_SIGNED]), &[], &manifest), s(&[SELF_SIGNED]));
        let plain = Manifest { fetch_hosts: s(&["a.example"]), ..Default::default() };
        assert!(still_held(&s(&["b.example", SELF_SIGNED]), &[], &plain).is_empty());
    }

    #[test]
    fn a_failed_refresh_is_tried_again_sooner() {
        let minute = 60_000;
        assert!(refresh_due(None, false, 15 * minute, 0));
        assert!(!refresh_due(Some(0), false, 15 * minute, 14 * minute));
        assert!(refresh_due(Some(0), false, 15 * minute, 15 * minute));
        assert!(refresh_due(Some(0), true, 15 * minute, 5 * minute));
        assert!(!refresh_due(Some(0), true, 15 * minute, 4 * minute));
        assert!(!refresh_due(Some(0), true, 60 * minute, 4 * minute));
        assert!(refresh_due(Some(0), true, 5 * minute, 5 * minute));
    }

    #[test]
    fn a_plugin_that_refreshes_by_the_second_waits_a_minute_after_a_failure() {
        let second = 1_000;
        assert!(!refresh_due(Some(0), false, 30 * second, 29 * second));
        assert!(refresh_due(Some(0), false, 30 * second, 30 * second));
        assert!(!refresh_due(Some(0), true, 30 * second, 59 * second));
        assert!(refresh_due(Some(0), true, 30 * second, 60 * second));
        // The schedule sleeps exactly until then.
        assert_eq!(due_in_ms(Some(10 * second), false, 30 * second, 25 * second), 15 * second);
        assert_eq!(due_in_ms(None, false, 30 * second, 0), 0);
    }

    #[test]
    fn what_stopped_last_time_is_tried_again_when_lounge_opens() {
        let entry = |id: &str, enabled: bool| PluginEntry { id: id.into(), manifest: Manifest::default(), enabled };
        let row = |id: &str, last_error: Option<&str>| lounge_store::PluginRow {
            id: id.into(),
            manifest_json: "{}".into(),
            publisher: String::new(),
            enabled: true,
            built_in: true,
            installed_ms: 0,
            last_refresh_ms: Some(1),
            last_error: last_error.map(str::to_string),
            last_success_ms: None,
        };
        let entries = [entry("asking", true), entry("fine", true), entry("off", false), entry("new", true)];
        let rows = [row("asking", Some("Sign in: open plex.tv/link and enter 25Q4")), row("fine", None), row("off", Some("offline"))];
        assert_eq!(stopped_last_time(&entries, &rows), ["asking"]);
    }

    #[test]
    fn the_server_a_plugin_is_given_may_be_on_the_home_network() {
        let m = Manifest { fetch_hosts: vec!["$server".into(), "*".into(), "localhost".into()], ..Default::default() };
        let r = reach(&m, &|k| (k == "server").then(|| "http://192.168.0.10:8096".to_string()));
        assert_eq!(r.home, vec!["192.168.0.10", "localhost"]);
        assert_eq!(r.this_device, vec!["localhost"]);
        assert!(!r.any_home_name);
        assert!(host_permitted(&m, "192.168.0.10", &|k| (k == "server").then(|| "http://192.168.0.10:8096".to_string())));
    }

    #[test]
    fn a_password_does_not_follow_the_server_to_another_host() {
        let store = lounge_store::Store::open_in_memory().unwrap();
        let mut m = Manifest { fetch_hosts: vec!["$server".into()], ..Default::default() };
        m.settings.push(lounge_plugin_api::SettingSpec { key: "server".into(), label: "Server".into(), kind: lounge_plugin_api::SettingKind::Url, required: true, help: None, default: None, ..Default::default() });
        m.settings.push(lounge_plugin_api::SettingSpec { key: "password".into(), label: "Password".into(), kind: lounge_plugin_api::SettingKind::Password, required: false, help: None, default: None, ..Default::default() });
        let password = |store: &lounge_store::Store| store.plugin_setting("p", "password").unwrap();
        store_setting(&store, &m, "p", "server", Some("http://192.168.0.10:8096"));
        store_setting(&store, &m, "p", "password", Some("hunter2"));
        // The same host with a different path or port keeps it; another host does not.
        store_setting(&store, &m, "p", "server", Some("http://192.168.0.10:8920/jellyfin"));
        assert_eq!(password(&store).as_deref(), Some("hunter2"));
        store_setting(&store, &m, "p", "server", Some("http://attacker.example"));
        assert_eq!(password(&store), None);
        // In a list, taking a server away keeps the password; adding one does not.
        store_setting(&store, &m, "p", "server", Some("pc-a, pc-b"));
        store_setting(&store, &m, "p", "password", Some("hunter2"));
        store_setting(&store, &m, "p", "server", Some("pc-a"));
        assert_eq!(password(&store).as_deref(), Some("hunter2"));
        store_setting(&store, &m, "p", "server", Some("pc-a pc-c"));
        assert_eq!(password(&store), None);
        // Clearing the server forgets the password, so it cannot follow to the next one typed.
        store_setting(&store, &m, "p", "password", Some("hunter2"));
        store_setting(&store, &m, "p", "server", None);
        assert_eq!(password(&store), None);
        store_setting(&store, &m, "p", "password", Some("hunter2"));
        store_setting(&store, &m, "p", "server", Some("http://192.168.0.10:8096"));
        assert_eq!(password(&store).as_deref(), Some("hunter2"));
        // A password keeps its spaces; an address is tidied.
        store_setting(&store, &m, "p", "password", Some(" pass phrase "));
        assert_eq!(password(&store).as_deref(), Some(" pass phrase "));
        store_setting(&store, &m, "p", "server", Some("  http://192.168.0.10:8096 "));
        assert_eq!(store.plugin_setting("p", "server").unwrap().as_deref(), Some("http://192.168.0.10:8096"));
    }

    #[test]
    fn a_key_sent_to_one_server_stays_when_the_other_moves() {
        let store = lounge_store::Store::open_in_memory().unwrap();
        let setting = |key: &str, kind| lounge_plugin_api::SettingSpec { key: key.into(), label: key.into(), kind, required: false, help: None, default: None, ..Default::default() };
        let url = lounge_plugin_api::SettingKind::Url;
        let password = lounge_plugin_api::SettingKind::Password;
        let mut m = Manifest {
            fetch_hosts: vec!["$sonarr".into(), "$radarr".into()],
            settings: vec![setting("sonarr", url), setting("sonarr_key", password), setting("radarr", url), setting("radarr_key", password), setting("shared", password)],
            sent_to: [("sonarr_key".to_string(), "sonarr".to_string()), ("radarr_key".to_string(), "radarr".to_string())].into_iter().collect(),
            ..Default::default()
        };
        assert!(m.validate().is_err());
        (m.id, m.name, m.version) = ("tv.example.arr".into(), "Arr".into(), "1".into());
        assert!(m.validate().is_ok());
        let get = |key: &str| store.plugin_setting("p", key).unwrap();
        for (key, value) in [("sonarr", "http://192.168.0.10:8989"), ("radarr", "http://192.168.0.10:7878"), ("sonarr_key", "s"), ("radarr_key", "r"), ("shared", "x")] {
            store_setting(&store, &m, "p", key, Some(value));
        }
        // Radarr moves: its own key goes, and so does a secret tied to no address; Sonarr's stays.
        store_setting(&store, &m, "p", "radarr", Some("http://192.168.0.20:7878"));
        assert_eq!((get("sonarr_key").as_deref(), get("radarr_key"), get("shared")), (Some("s"), None, None));
        store_setting(&store, &m, "p", "sonarr", None);
        assert_eq!(get("sonarr_key"), None);
    }

    #[test]
    fn a_secret_address_stays_when_another_address_moves() {
        let store = lounge_store::Store::open_in_memory().unwrap();
        let mut m = Manifest { fetch_hosts: vec!["$playlist_url".into(), "$epg_url".into()], ..Default::default() };
        for key in ["playlist_url", "epg_url"] {
            m.settings.push(lounge_plugin_api::SettingSpec { key: key.into(), label: key.into(), kind: lounge_plugin_api::SettingKind::SecretUrl, required: false, help: None, default: None, ..Default::default() });
        }
        store_setting(&store, &m, "p", "playlist_url", Some("http://iptv.example/get.php?username=u&password=p"));
        store_setting(&store, &m, "p", "epg_url", Some("http://iptv.example/xmltv.php"));
        store_setting(&store, &m, "p", "epg_url", Some("https://guide.example/epg.xml.gz"));
        assert_eq!(store.plugin_setting("p", "playlist_url").unwrap().as_deref(), Some("http://iptv.example/get.php?username=u&password=p"));
        assert_eq!(store.plugin_setting("p", "epg_url").unwrap().as_deref(), Some("https://guide.example/epg.xml.gz"));
    }

    #[test]
    fn an_ask_is_shown_with_its_link_whole_and_a_picture_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let ask = Ask { say: "Sign in: on your phone open plex.tv/link and enter 25Q4, then press Refresh now here.".into(), link: Some("plex.tv/link".into()), code: Some("25Q4".into()), after: None, watch: true, code_key: Some("pin".into()) };
        let shown = shown_ask("tv.lounge.plex", &ask, dir.path());
        assert_eq!((shown.link.as_deref(), shown.link_text.as_deref(), shown.code.as_deref()), (Some("https://plex.tv/link"), Some("plex.tv/link"), Some("25Q4")));
        assert!(shown.new_code && shown.watched);
        let png = shown.qr_png_path.unwrap();
        assert!(std::fs::metadata(&png).unwrap().len() > 0);
        // The same link keeps its picture; another link's takes its place.
        assert_eq!(shown_ask("tv.lounge.plex", &ask, dir.path()).qr_png_path.as_deref(), Some(png.as_str()));
        let long = Ask { link: Some(format!("https://accounts.spotify.com/authorize?client_id={}", "a".repeat(60))), code: None, ..ask.clone() };
        let shown = shown_ask("tv.lounge.plex", &long, dir.path());
        assert_eq!(shown.link_text, None);
        assert!(shown.link.as_deref().is_some_and(|l| l.starts_with("https://accounts.spotify.com/authorize?client_id=aaa")));
        assert!(!Path::new(&png).exists());
        // Each plugin's pictures are its own, whatever another's id begins with.
        let other = shown_ask("tv.lounge.plex-two", &ask, dir.path()).qr_png_path.unwrap();
        assert_eq!(std::fs::read_dir(dir.path().join("tv.lounge.plex")).unwrap().count(), 1);
        assert!(Path::new(&other).starts_with(dir.path().join("tv.lounge.plex-two")));
        // With no link there is nothing to draw.
        let plain = shown_ask("tv.lounge.plex", &Ask { say: "Enter your server's address.".into(), ..Default::default() }, dir.path());
        assert_eq!((plain.link, plain.qr_png_path, plain.say.as_str()), (None, None, "Enter your server's address."));
        assert!(!plain.new_code && !plain.watched);
    }

    #[test]
    fn only_a_web_address_is_shown_as_an_ask_s_link() {
        assert_eq!(web_link(" plex.tv/link ").as_deref(), Some("https://plex.tv/link"));
        assert_eq!(web_link("HTTP://192.168.0.10:8096/web/").as_deref(), Some("HTTP://192.168.0.10:8096/web/"));
        assert_eq!(web_link("plex.tv/link?next=https://app.plex.tv/x").as_deref(), Some("https://plex.tv/link?next=https://app.plex.tv/x"));
        assert_eq!(web_link("https://[fd00::5]:47990/pin").as_deref(), Some("https://[fd00::5]:47990/pin"));
        // Nothing a phone would run or that hides where it leads.
        for bad in ["javascript:alert(1)//://plex.tv/link", "javascript:alert(1)", "data:text/html,<script>", "intent://x#Intent;end", "https://user:pw@plex.tv/link", "plex.tv/link then more", ""] {
            assert_eq!(web_link(bad), None, "{bad}");
        }
        let dir = tempfile::tempdir().unwrap();
        let shown = shown_ask("tv.lounge.plex", &Ask { say: "Sign in".into(), link: Some("javascript:alert(1)//://plex.tv/link".into()), code: Some("25Q4".into()), ..Default::default() }, dir.path());
        assert_eq!((shown.link, shown.link_text, shown.qr_png_path, shown.code.as_deref()), (None, None, None, Some("25Q4")));
    }

    #[test]
    fn the_person_s_own_refresh_starts_the_watch_over() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
        let ask = Ask { say: "Sign in".into(), code: Some("25Q4".into()), watch: true, ..Default::default() };
        plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: 0, watch: None });
        assert!(!PendingAsk::carried_on(plugins.asks.lock().get("p"), &ask, now_ms()).1);
        plugins.refresh_asking();
        assert!(PendingAsk::carried_on(plugins.asks.lock().get("p"), &ask, now_ms()).1);
        assert!(plugins.refreshes.lock().queued.contains("p"));
    }

    #[test]
    fn an_open_page_keeps_the_watch_and_starts_one_that_lapsed() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
        let ask = Ask { say: "Sign in".into(), code: Some("25Q4".into()), watch: true, ..Default::default() };
        let watched = |plugins: &PluginManager| PendingAsk::carried_on(plugins.asks.lock().get("p"), &ask, now_ms()).1;
        // A watch still running is carried on with no refresh of the page's own.
        plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: now_ms() - ASK_AGAIN_FOR_MS + 60_000, watch: Some(1) });
        plugins.keep_watching("p");
        assert!(plugins.asks.lock().get("p").is_some_and(|p| now_ms() - p.since_ms < 1_000));
        assert!(plugins.refreshes.lock().queued.is_empty());
        // One that lapsed while its last check still sleeps is carried on the same way.
        plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: 0, watch: Some(1) });
        plugins.keep_watching("p");
        assert!(watched(&plugins) && plugins.refreshes.lock().queued.is_empty());
        // One that lapsed with nothing sleeping starts again.
        plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: 0, watch: None });
        assert!(!watched(&plugins));
        plugins.keep_watching("p");
        assert!(watched(&plugins) && plugins.refreshes.lock().queued.contains("p"));
        // A page open longer than the limit no longer keeps the watch up.
        plugins.refreshes.lock().queued.clear();
        plugins.ask_pages.lock().insert("p".into(), (now_ms() - ASK_AGAIN_WHILE_SHOWN_MS, now_ms()));
        plugins.asks.lock().get_mut("p").unwrap().since_ms = 0;
        plugins.keep_watching("p");
        assert!(!watched(&plugins) && plugins.refreshes.lock().queued.is_empty());
        // Closed and opened again, or after the person's own refresh, it does.
        plugins.ask_pages.lock().insert("p".into(), (now_ms() - ASK_AGAIN_WHILE_SHOWN_MS, now_ms() - PAGE_GONE_MS - 1));
        plugins.keep_watching("p");
        assert!(watched(&plugins) && plugins.refreshes.lock().queued.contains("p"));
        plugins.ask_pages.lock().insert("p".into(), (now_ms() - ASK_AGAIN_WHILE_SHOWN_MS, now_ms()));
        plugins.refresh_now("p");
        plugins.asks.lock().get_mut("p").unwrap().since_ms = 0;
        plugins.keep_watching("p");
        assert!(watched(&plugins));
        // A step the person takes on the TV itself is not watched, page open or not.
        let typed = Ask { say: "Enter your server's address.".into(), ..Default::default() };
        plugins.asks.lock().insert("q".into(), PendingAsk { ask: typed, since_ms: 0, watch: None });
        plugins.keep_watching("q");
        plugins.keep_watching("nobody");
        assert!(plugins.asks.lock().get("q").is_some_and(|p| p.since_ms == 0) && !plugins.refreshes.lock().queued.contains("q"));
        assert_eq!(plugins.ask_pages.lock().keys().collect::<Vec<_>>(), ["p"]);
    }

    #[test]
    fn a_plugin_never_has_two_refreshes_running_and_one_asked_for_meanwhile_follows() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
        let queued = |id: &str| plugins.refreshes.lock().queued.contains(id);
        plugins.refresh_soon("p");
        assert!(queued("p"));
        let running = Running::begin(&plugins, "p").expect("the first to take it runs it");
        assert!(!queued("p"));
        assert!(plugins.refreshing().contains("p"));
        // Nothing asked for meanwhile: the plugin is free once the refresh ends.
        drop(running);
        assert!(plugins.refreshing().is_empty());

        // Asked for while it runs, another follows rather than joining it.
        let running = Running::begin(&plugins, "p").unwrap();
        plugins.refresh_soon("p");
        assert!(!queued("p"));
        assert!(Running::begin(&plugins, "p").is_none(), "a second worker must not start it too");
        // A different plugin is not held up.
        assert!(Running::begin(&plugins, "q").is_some());
        drop(running);
        assert!(queued("p"));
    }

    #[test]
    fn a_module_is_let_go_once_no_call_has_used_it_for_a_while() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
        let wasm = wat::parse_str(
            r#"(module (memory (export "memory") 1)
              (func (export "lg_alloc") (param i32) (result i32) (i32.const 8))
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_manifest") (result i64) (i64.const 0))
              (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0)))"#,
        )
        .unwrap();
        let id = "tv.example.idle";
        std::fs::create_dir_all(plugins.plugin_dir(id).unwrap()).unwrap();
        std::fs::write(plugins.plugin_dir(id).unwrap().join("plugin.wasm"), wasm).unwrap();
        let first = plugins.loaded(id, &Manifest::default()).unwrap();
        // A call soon after finds the same module, and using it keeps it.
        assert!(Arc::ptr_eq(&first, &plugins.loaded(id, &Manifest::default()).unwrap()));
        plugins.forget_idle_modules();
        assert_eq!(plugins.loaded.lock().len(), 1);
        // One kept from before an update is not used under the new version's manifest.
        let updated = Manifest { version: "9.9.9".into(), ..Manifest::default() };
        let reloaded = plugins.loaded(id, &updated).unwrap();
        assert!(!Arc::ptr_eq(&first, &reloaded));
        assert_eq!(reloaded.manifest.version, "9.9.9");
        assert!(Arc::ptr_eq(&reloaded, &plugins.loaded(id, &updated).unwrap()));
        plugins.forget_modules_idle_for(Duration::ZERO);
        assert!(plugins.loaded.lock().is_empty());
        // The next call loads it again from its file.
        assert!(!Arc::ptr_eq(&first, &plugins.loaded(id, &Manifest::default()).unwrap()));
    }

    #[test]
    fn a_wait_is_watched_from_its_first_ask_however_the_code_changes() {
        let ask = |code: &str, watch: bool| Ask { say: "Sign in".into(), code: Some(code.into()), watch, ..Default::default() };
        assert_eq!(PendingAsk::carried_on(None, &ask("A", true), 1_000), (1_000, true));
        assert_eq!(PendingAsk::carried_on(None, &ask("A", false), 1_000), (1_000, false));
        let earlier = PendingAsk { ask: ask("A", true), since_ms: 1_000, watch: Some(7) };
        assert_eq!(PendingAsk::carried_on(Some(&earlier), &ask("B", true), 1_000 + ASK_AGAIN_FOR_MS - 1), (1_000, true));
        assert_eq!(PendingAsk::carried_on(Some(&earlier), &ask("B", true), 1_000 + ASK_AGAIN_FOR_MS), (1_000, false));
    }

    #[test]
    fn clipping_respects_characters() {
        assert_eq!(clip_bytes("héllo", 2), "h");
        assert_eq!(clip_bytes("héllo", 3), "hé");
        assert_eq!(clip_bytes("abc", 10), "abc");
    }

    #[test]
    fn a_plugin_s_log_shows_where_an_address_leads_and_nothing_more() {
        let logs = Mutex::new(HashMap::new());
        push_log(&logs, "p", 1, "GET https://user:pw@host/path?token=x failed");
        let line = logs.lock()["p"][0].clone();
        assert!(line.ends_with(" info: GET https://host/path failed"), "{line}");
        assert_eq!(redact_urls("→http://u:p@a.tv/x?k=v and \"ftp://b.tv/y#z\""), "→http://a.tv/x and \"ftp://b.tv/y\"");
        assert_eq!(redact_urls("odd :// text, no address"), "odd :// text, no address");
        // A sign-in link is written without its scheme, so it reaches the phone whole.
        let sign_in = "open accounts.example.com/authorize?client_id=abc&code_challenge=xyz.";
        assert_eq!(redact_urls(sign_in), sign_in);
    }

    #[test]
    fn pruning_keeps_what_the_refresh_names_and_what_arrived_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let keep = dir.path().join("a.img");
        let stale = dir.path().join("b.img");
        let searched = dir.path().join("c.img");
        for p in [&keep, &stale, &searched] {
            std::fs::write(p, b"x").unwrap();
        }
        let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
        for p in [&keep, &stale] {
            std::fs::File::options().write(true).open(p).unwrap().set_modified(hour_ago).unwrap();
        }
        let ready = vec![ReadyItem { item: ApiItem::default(), poster: Some(keep.to_string_lossy().into_owned()), thumbnail: None, logo: None }];
        prune_art_dir(dir.path(), &ready, hour_ago + Duration::from_secs(60));
        assert!(keep.exists());
        assert!(!stale.exists());
        assert!(searched.exists(), "a search's picture saved during the refresh stays");
    }

    #[test]
    fn a_wallpaper_may_bring_a_larger_picture_than_a_tile() {
        // Every request gets the same 5 MB picture.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let body = vec![0u8; 5 * 1024 * 1024];
            for mut s in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                let _ = std::io::Write::write_all(&mut s, head.as_bytes());
                let _ = std::io::Write::write_all(&mut s, &body);
            }
        });
        let manifest = Manifest { fetch_hosts: vec!["127.0.0.1".into()], ..Default::default() };
        let fetcher = Fetcher::guarded(reach(&manifest, &|_| None));
        let dir = tempfile::tempdir().unwrap();
        let item = |id: &str, kind: ApiItemKind| ApiItem { id: id.into(), title: id.into(), kind, thumbnail: Some(format!("http://127.0.0.1:{port}/{id}.jpg")), ..Default::default() };
        let budget = ArtBudget { downloads: 10, bytes: 64 * 1024 * 1024, deadline: Instant::now() + Duration::from_secs(20) };
        let (ready, _) = with_artwork(&fetcher, &|h| host_permitted(&manifest, h, &|_| None), dir.path(), vec![item("painting", ApiItemKind::Wallpaper), item("tile", ApiItemKind::Program)], &budget);
        assert!(ready[0].thumbnail.is_some(), "the wallpaper's picture is kept");
        assert!(ready[1].thumbnail.is_none(), "a tile's picture over 4 MB is not");
    }

    #[test]
    fn word_kept_for_a_plugin_says_how_things_stand_and_is_only_so_much() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
        let word = |what: Deed, item: &str| Told { what, item: item.into() };
        for told in [word(Deed::Watched, "a"), word(Deed::Hidden, "a"), word(Deed::Hidden, "b"), word(Deed::Unwatched, "a"), word(Deed::Shown, "b"), word(Deed::Watched, "c")] {
            plugins.keep_word("p", told);
        }
        // The mark on one and the hiding of another were taken back before anyone was told, so
        // neither is told. Hiding and marking are two matters, so the hiding of the first stands.
        let waiting = plugins.untold.lock().get("p").cloned().unwrap();
        assert_eq!(waiting.told, [word(Deed::Hidden, "a"), word(Deed::Watched, "c")]);
        // The same thing said twice waits once, at the end.
        plugins.keep_word("p", word(Deed::Hidden, "a"));
        assert_eq!(plugins.untold.lock().get("p").unwrap().told, [word(Deed::Watched, "c"), word(Deed::Hidden, "a")]);
        // Each plugin's word is its own.
        plugins.keep_word("q", word(Deed::Hidden, "a"));
        assert_eq!(plugins.untold.lock().get("q").map(|word| word.told.len()), Some(1));
        // Past the most that waits, the rest is counted and not kept.
        for n in 0..MAX_UNTOLD + 5 {
            plugins.keep_word("p", word(Deed::Hidden, &format!("many{n}")));
        }
        let waiting = plugins.untold.lock().get("p").cloned().unwrap();
        assert_eq!((waiting.told.len(), waiting.left_out), (MAX_UNTOLD, 7));
        plugins.forget_word("p");
        assert!(plugins.untold.lock().get("p").is_none());
    }

    #[test]
    fn word_that_takes_back_what_was_left_out_is_left_out_too() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
        let word = |what: Deed, item: &str| Told { what, item: item.into() };
        for n in 0..MAX_UNTOLD {
            plugins.keep_word("p", word(Deed::Hidden, &format!("many{n}")));
        }
        // With no room the hiding of x is left out. Taking back another hiding makes room, and
        // the showing of x would then tell the plugin of a hiding it never heard of.
        plugins.keep_word("p", word(Deed::Hidden, "x"));
        plugins.keep_word("p", word(Deed::Shown, "many0"));
        plugins.keep_word("p", word(Deed::Shown, "x"));
        let waiting = plugins.untold.lock().get("p").cloned().unwrap();
        assert!(!waiting.told.iter().any(|told| told.item == "x"), "{:?}", waiting.told.last());
        assert_eq!((waiting.told.len(), waiting.left_out), (MAX_UNTOLD - 1, 1));
        // A mark is another matter, and is kept.
        plugins.keep_word("p", word(Deed::Watched, "x"));
        assert_eq!(plugins.untold.lock().get("p").unwrap().told.last(), Some(&word(Deed::Watched, "x")));

        // Past what can be remembered, everything after is left out.
        plugins.forget_word("p");
        for n in 0..=MAX_UNTOLD * 2 {
            plugins.keep_word("p", word(Deed::Hidden, &format!("many{n}")));
        }
        plugins.keep_word("p", word(Deed::Shown, "many0"));
        plugins.keep_word("p", word(Deed::Shown, &format!("many{}", MAX_UNTOLD * 2)));
        let waiting = plugins.untold.lock().get("p").cloned().unwrap();
        assert_eq!((waiting.told.len(), waiting.unsaid.len(), waiting.left_out), (MAX_UNTOLD - 1, MAX_UNTOLD, MAX_UNTOLD + 2));
    }

    #[test]
    fn a_plugin_whose_telling_panics_still_hears_what_came_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
        let word = |what: Deed, item: &str| Told { what, item: item.into() };
        plugins.telling.lock().insert("p".to_string());
        plugins.keep_word("p", word(Deed::Hidden, "a"));
        // Each call takes its batch as telling does, then panics. Word comes during the first.
        let batches = Mutex::new(Vec::new());
        tell_in_turn(&plugins, "p", || {
            let batch = plugins.untold.lock().remove("p").unwrap().told;
            let first = batches.lock().is_empty();
            batches.lock().push(batch);
            if first {
                plugins.keep_word("p", word(Deed::Hidden, "b"));
            }
            panic!("the module fell over");
        });
        // The word that came was told, the batch that panicked was not tried again, and the
        // plugin is free for the next.
        assert_eq!(*batches.lock(), [vec![word(Deed::Hidden, "a")], vec![word(Deed::Hidden, "b")]]);
        assert!(plugins.untold.lock().is_empty() && plugins.telling.lock().is_empty());
    }

    #[test]
    fn a_tile_s_live_picture_keeps_its_headers_over_a_restart_and_a_search() {
        let dir = tempfile::tempdir().unwrap();
        let open = || PluginManager::new(&dir.path().join("data"), &dir.path().join("cache")).0;
        let tile = |url: &str, key: &str| ReadyItem {
            item: ApiItem { id: url.into(), action: lounge_plugin_api::Action::live(url, "Camera").header("X-Key", key), ..Default::default() },
            poster: None,
            thumbnail: None,
            logo: None,
        };
        let key = |plugins: &PluginManager, url: &str| plugins.live_headers("tv.example.cams", url).get("X-Key").cloned();
        let plugins = open();
        std::fs::create_dir_all(plugins.plugin_dir("tv.example.cams").unwrap()).unwrap();
        plugins.note_tile_live("tv.example.cams", &[tile("http://cam/yard", "yard")], false);
        plugins.note_tile_live("tv.example.cams", &[tile("http://cam/found", "found")], true);
        // A refresh leaves what the search named, and a search what the refresh named.
        plugins.note_tile_live("tv.example.cams", &[tile("http://cam/yard", "yard"), tile("http://cam/door", "door")], false);
        plugins.note_tile_live("tv.example.cams", &[tile("http://cam/found", "found")], true);
        assert_eq!([key(&plugins, "http://cam/yard"), key(&plugins, "http://cam/found")], [Some("yard".into()), Some("found".into())]);
        // A picture a press opened follows the tile that names its address now.
        plugins.note_live("tv.example.cams", "http://cam/door", "open", [("X-Key".to_string(), "old".to_string())].into());
        plugins.note_tile_live("tv.example.cams", &[tile("http://cam/door", "new")], false);
        assert_eq!([key(&plugins, "http://cam/door"), key(&plugins, "http://cam/yard")], [Some("new".into()), None]);

        // After a restart the refresh's are known before it runs again, and the search's are not.
        let restarted = open();
        assert_eq!([key(&restarted, "http://cam/door"), key(&restarted, "http://cam/found")], [Some("new".into()), None]);
        // A plugin turned off or removed leaves none behind.
        restarted.forget_live("tv.example.cams");
        assert_eq!(key(&open(), "http://cam/door"), None);
        // One with no such tiles keeps no file.
        plugins.note_tile_live("tv.example.cams", &[tile("http://cam/door", "new")], false);
        plugins.note_tile_live("tv.example.cams", &[], false);
        assert!(!plugins.plugin_dir("tv.example.cams").unwrap().join(TILE_LIVE_FILE).exists());
    }

    #[test]
    fn a_carried_picture_is_only_ever_a_file_in_the_plugin_s_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let carried = dir.path().join("p").join("assets");
        std::fs::create_dir_all(&carried).unwrap();
        let (sun, gone) = ("a".repeat(64), "b".repeat(64));
        std::fs::write(carried.join(&sun), b"picture").unwrap();
        let outside = dir.path().join("private.img");
        std::fs::write(&outside, b"another plugin's picture").unwrap();
        let listed = |pairs: &[(&str, &str)]| Manifest { assets: pairs.iter().map(|(name, hash)| (name.to_string(), hash.to_string())).collect(), ..Default::default() };
        let named = |logo: &str| ReadyItem { item: ApiItem { id: logo.into(), logo: Some(logo.into()), ..Default::default() }, poster: None, thumbnail: None, logo: None };
        let items = || vec![named("asset:sun.png"), named("asset:gone.png"), named("asset:away.png"), named("asset:up.png"), named("asset:unknown.png"), named("asset:unknown.png")];
        // A manifest kept by a Lounge that did not check it may list a path where a hash goes.
        let manifest = listed(&[("sun.png", &sun), ("gone.png", &gone), ("away.png", &outside.to_string_lossy()), ("up.png", "../../private.img")]);
        let (ready, unlisted, missing) = with_carried(Some(dir.path().join("p")), &manifest, items());
        assert_eq!(ready.iter().map(|r| r.logo.clone()).collect::<Vec<_>>(), [Some(carried.join(&sun).to_string_lossy().into_owned()), None, None, None, None, None]);
        assert_eq!((unlisted, missing), (3, 1));
        // A bundle that carries nothing shows nothing for the name.
        assert_eq!(with_carried(Some(dir.path().join("p")), &Manifest::default(), items()).1, 5);
    }

    #[test]
    fn a_picture_behind_a_key_is_fetched_with_its_item_s_headers() {
        // The server gives a picture only to a request that carries the key.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
                let keyed = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase().contains("x-api-key: secret");
                let reply = if keyed { "HTTP/1.1 200 OK\r\ncontent-length: 7\r\nconnection: close\r\n\r\npicture" } else { "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n" };
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        });
        let manifest = Manifest { fetch_hosts: vec!["127.0.0.1".into()], ..Default::default() };
        let fetcher = Fetcher::guarded(reach(&manifest, &|_| None));
        let dir = tempfile::tempdir().unwrap();
        let item = |id: &str, headers: &[(&str, &str)]| ApiItem {
            id: id.into(),
            title: id.into(),
            poster: Some(format!("http://127.0.0.1:{port}/{id}/poster.jpg")),
            thumbnail: Some(format!("http://127.0.0.1:{port}/{id}/wide.jpg")),
            picture_headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Default::default()
        };
        let budget = ArtBudget { downloads: 10, bytes: 64 * 1024 * 1024, deadline: Instant::now() + Duration::from_secs(20) };
        // A header whose value is not one line is left out, and the rest still go.
        let mut shared = item("shared", &[]);
        shared.poster = Some(format!("http://127.0.0.1:{port}/keyed/poster.jpg"));
        let items = vec![item("keyed", &[("X-Api-Key", "secret"), ("X-Note", "two\nlines")]), item("bare", &[]), item("wrong", &[("X-Api-Key", "guess")]), shared];
        let (ready, _) = with_artwork(&fetcher, &|h| host_permitted(&manifest, h, &|_| None), dir.path(), items, &budget);
        assert!(ready[0].poster.is_some() && ready[0].thumbnail.is_some(), "both of the keyed item's pictures came");
        assert!(ready[1].poster.is_none() && ready[2].thumbnail.is_none(), "a picture asked for without the key did not");
        // A picture two items name is fetched once, with the headers of the first.
        assert_eq!((ready[3].poster.as_ref(), ready[3].thumbnail.is_none()), (ready[0].poster.as_ref(), true));
    }
}
