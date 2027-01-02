//! Asking one search plugin.

use super::{ArtBudget, PluginEntry, PluginManager, SearchGroup, push_log, with_artwork, with_carried};
use lounge_plugins::host::{kept_results, Stop, SEARCH_LIMIT};
use lounge_plugins::http::host_permitted;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The time the pictures of one plugin's results may take.
const SEARCH_ART_TIME: Duration = Duration::from_secs(4);

/// Who a search is for. A newer search takes the place of an older one for the same asker only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SearchFor {
    Screen,
    Question,
}

/// The number of the newest search for each asker.
#[derive(Default)]
pub(crate) struct NewestSearches {
    screen: Arc<AtomicU64>,
    question: Arc<AtomicU64>,
}

impl NewestSearches {
    /// Starts a search, which takes the place of the one before it for the same asker.
    pub fn start(&self, asker: SearchFor) -> SearchTurn {
        let newest = match asker {
            SearchFor::Screen => &self.screen,
            SearchFor::Question => &self.question,
        };
        SearchTurn { asker, number: newest.fetch_add(1, Ordering::SeqCst) + 1, newest: Arc::clone(newest) }
    }
}

/// One search, until a newer one for the same asker takes its place.
#[derive(Clone)]
pub(crate) struct SearchTurn {
    pub asker: SearchFor,
    number: u64,
    newest: Arc<AtomicU64>,
}

impl SearchTurn {
    pub fn replaced(&self) -> bool {
        self.newest.load(Ordering::SeqCst) != self.number
    }
}

impl PluginManager {
    /// Ask one search plugin, and get one picture for each thing it finds. Once a newer search
    /// takes this one's place, the plugin stops at its next host call.
    pub(super) fn search(&self, place: usize, entry: &PluginEntry, query: &str, turn: &SearchTurn) -> Option<SearchGroup> {
        let own = turn.clone();
        let replaced: Stop = Arc::new(move || own.replaced());
        if replaced() {
            return None;
        }
        let plugin = self.loaded(&entry.id, &entry.manifest).ok()?;
        if !self.host.can_search(&plugin) {
            return None;
        }
        let items = match self.host.search_until(&plugin, query, SEARCH_LIMIT, Arc::clone(&replaced)) {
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
        let budget = ArtBudget { downloads: SEARCH_LIMIT as usize, bytes: 24 * 1024 * 1024, deadline: Instant::now() + SEARCH_ART_TIME };
        let (ready, _) = with_artwork(&fetcher, &permitted, &dir, items, &budget);
        let (ready, ..) = with_carried(self.plugin_dir(&entry.id), &dir, &entry.manifest, ready);
        Some(SearchGroup { place, plugin: entry.id.clone(), plugin_name: entry.manifest.name.clone(), items: ready })
    }
}
