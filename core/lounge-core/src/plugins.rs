//! Plugins inside the core: bundles live under `<data_dir>/plugins/<id>/`, their key-values and
//! settings in the store. A few threads run refreshes on a schedule or on demand and hand the
//! items to the worker; one answers searches and one answers tile presses, so none waits on another.

use lounge_plugin_api::{valid_plugin_id, Action, ChatReply, ChatRequest, Item as ApiItem, Manifest, Sheet};
use lounge_plugins::host::{Host, Limits, LoadedPlugin};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

mod artwork;
mod asks;
mod install;
mod jobs;
mod lanes;
mod live;
mod logs;
mod refresh;
mod schedule;
mod search;
mod services;
mod settings;
mod sign_out;
mod told;

#[cfg(test)]
mod tests;

use artwork::*;
pub(crate) use asks::*;
pub(crate) use install::*;
pub(crate) use jobs::*;
pub(crate) use live::*;
pub(crate) use logs::*;
pub(crate) use refresh::*;
pub(crate) use schedule::*;
pub(crate) use search::*;
pub(crate) use services::*;
pub(crate) use settings::*;
use sign_out::*;
pub(crate) use told::*;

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
        /// When it was pressed, so nothing happens once the screen has said it did not.
        asked: Instant,
    },
    Search {
        query: String,
        turn: SearchTurn,
        /// Each plugin's answer as it comes, and the end once the last sender is let go.
        reply: crossbeam_channel::Sender<SearchGroup>,
    },
    Sheet {
        plugin: String,
        id: String,
        reply: crossbeam_channel::Sender<Result<Sheet, String>>,
        asked: Instant,
    },
    Chat {
        request: ChatRequest,
        reply: crossbeam_channel::Sender<Result<ChatReply, String>>,
        /// When the question was asked, so one nobody waits for any more is not put to the model.
        asked: Instant,
        /// The name the words written so far can be read under while the turn runs.
        turn: Option<String>,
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
    /// Where the plugin stands among those asked.
    pub place: usize,
    pub plugin: String,
    pub plugin_name: String,
    pub items: Vec<ReadyItem>,
}

pub(crate) struct PluginManager {
    host: Host,
    dir: PathBuf,
    art_dir: PathBuf,
    /// Modules loaded for a call, each with when it was last used.
    loaded: Mutex<HashMap<String, (Arc<LoadedPlugin>, Instant)>>,
    logs: Arc<Logs>,
    refresh_tx: crossbeam_channel::Sender<PluginJob>,
    /// Refreshes the person asked for, which the refresh threads take first.
    asked_tx: crossbeam_channel::Sender<PluginJob>,
    calls_tx: crossbeam_channel::Sender<PluginJob>,
    /// The presses, sheets and searches each plugin has yet to answer.
    lanes: lanes::Lanes,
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
    /// The newest searches; older ones answer with nothing, and one still running is stopped.
    pub searches: NewestSearches,
    /// Held through an install, so two of one id cannot both pass the publisher check.
    pub installing: Mutex<()>,
    refreshes: Mutex<Refreshes>,
    /// When refreshes ran that the store could not record, so those plugins are not due at once.
    unrecorded_refresh: Mutex<HashMap<String, i64>>,
    /// How the refreshes of each plugin have failed since one last worked or the person asked for one.
    failing: Mutex<HashMap<String, Failing>>,
    /// Plugins with a fetch that reached no server since their last refresh began.
    unreached: Mutex<HashSet<String>>,
    /// When the TV last got a network back, and whether that is still to be acted on once the home is in sight.
    network_back: Mutex<(Option<std::time::Instant>, bool)>,
    /// The plugins whose latest request a server refused the sign-in of.
    refused: Mutex<HashSet<String>>,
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
    /// When each plugin that waits on the person first asked, kept through a refresh that fails.
    /// A time of 0 has the next ask count as a new one.
    pub(super) ask_first: Mutex<HashMap<String, i64>>,
    /// When the page of each plugin that asks was first and last seen open, this time it is open.
    ask_pages: Mutex<HashMap<String, (i64, i64)>>,
    /// Where the QR pictures of asks are kept, a folder per plugin.
    ask_dir: PathBuf,
}

/// Where each kind of plugin job is taken from.
pub(crate) struct Receivers {
    refresh: crossbeam_channel::Receiver<PluginJob>,
    asked: crossbeam_channel::Receiver<PluginJob>,
    calls: crossbeam_channel::Receiver<PluginJob>,
    chats: crossbeam_channel::Receiver<PluginJob>,
    pressed: crossbeam_channel::Receiver<String>,
    rows: crossbeam_channel::Receiver<String>,
    wake: crossbeam_channel::Receiver<()>,
}

impl PluginManager {
    pub fn new(data_dir: &Path, cache_dir: &Path) -> (Arc<PluginManager>, Receivers, Arc<CoreServices>) {
        let logs = Arc::new(Logs::default());
        let fetchers = Arc::new(Fetchers::default());
        let services = Arc::new(CoreServices { inner: OnceLock::new(), fetchers: Arc::clone(&fetchers), logs: Arc::clone(&logs), unkept: Default::default(), signed_out: Default::default(), zones: Default::default(), said: Default::default() });
        let (refresh_tx, refresh) = crossbeam_channel::unbounded();
        let (asked_tx, asked) = crossbeam_channel::unbounded();
        let (calls_tx, calls) = crossbeam_channel::unbounded();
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
            asked_tx,
            calls_tx,
            lanes: lanes::Lanes::default(),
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
            searches: NewestSearches::default(),
            installing: Mutex::new(()),
            refreshes: Mutex::new(Refreshes::default()),
            unrecorded_refresh: Mutex::new(HashMap::new()),
            failing: Mutex::new(HashMap::new()),
            unreached: Mutex::new(HashSet::new()),
            network_back: Mutex::new((None, false)),
            refused: Mutex::new(HashSet::new()),
            untold: Mutex::new(HashMap::new()),
            telling: Mutex::new(HashSet::new()),
            icons: Mutex::new(HashMap::new()),
            asks: Mutex::new(HashMap::new()),
            ask_watches: AtomicU64::new(0),
            ask_pages: Mutex::new(HashMap::new()),
            ask_first: Mutex::new(HashMap::new()),
            ask_dir: cache_dir.join("plugin-asks"),
        });
        (manager, Receivers { refresh, asked, calls, chats, pressed, rows, wake }, services)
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

/// Stable negative channel key for a plugin channel, so it never collides with TvProvider ids.
pub(crate) fn channel_key(plugin: &str, channel: &str) -> i64 {
    let hash = blake3::hash(format!("{plugin}\0{channel}").as_bytes());
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&hash.as_bytes()[..8]);
    let v = i64::from_le_bytes(bytes) | i64::MIN;
    if v == i64::MIN { i64::MIN + 1 } else { v }
}
