//! Live pictures: the headers to fetch each with, from the press or tile that named it.

use super::{PluginManager, ReadyItem, SearchGroup};
use crate::Inner;
use lounge_plugin_api::HttpRequest;
use lounge_plugins::host::{Services, MAX_ARTWORK_BYTES};
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

/// How many addresses of one plugin's live pictures are remembered, across the TV and its phones.
const LIVE_KEPT: usize = 8;
/// Most live pictures named by one plugin's tiles whose headers are remembered.
const MAX_TILE_LIVE: usize = 256;

/// The file in a plugin's folder that keeps the headers of the live pictures its tiles name.
pub(super) const TILE_LIVE_FILE: &str = "live.json";

/// The headers of the live pictures one plugin's tiles name outright, by address: those of
/// its last refresh and of its last search. `read` says the refresh's were read from its
/// folder, and `unsaved` that the last write of them there failed.
#[derive(Default)]
pub(super) struct TileLive {
    refresh: HashMap<String, BTreeMap<String, String>>,
    search: HashMap<String, BTreeMap<String, String>>,
    read: bool,
    unsaved: bool,
}

/// A live picture a press opened: its address, the action that gave it, and the headers to
/// fetch it with.
pub(super) struct LiveShown {
    url: String,
    action: String,
    headers: BTreeMap<String, String>,
}

/// Remembers which action gave a live picture's address, and its headers, while the plugin is
/// still on and has not been signed out since `began`, when the press that gave them was made.
/// Under the lock a plugin is turned off or signed out under, so neither keeps any.
pub(crate) fn note_live(inner: &Inner, plugin: &str, url: &str, action: &str, headers: BTreeMap<String, String>, began: Instant) {
    let state = inner.state.lock();
    if state.plugins.iter().any(|p| p.id == plugin && p.enabled) && !inner.plugins.signed_out_since(plugin, began) {
        inner.plugins.note_live(plugin, url, action, headers);
    }
}

/// Remembers the headers a search's results name for their live pictures, for each plugin that
/// is still on and has not been signed out since `began`, when the search was made.
pub(crate) fn note_found_live(inner: &Inner, found: &[SearchGroup], began: Instant) {
    let state = inner.state.lock();
    let kept = |group: &&SearchGroup| state.plugins.iter().any(|p| p.id == group.plugin && p.enabled) && !inner.plugins.signed_out_since(&group.plugin, began);
    for group in found.iter().filter(kept) {
        inner.plugins.note_tile_live(&group.plugin, &group.items, true);
    }
}

impl PluginManager {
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
    pub(super) fn note_tile_live(&self, plugin: &str, ready: &[ReadyItem], from_search: bool) {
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
}
