//! Asking every searchable plugin at once.

use super::{ArtBudget, PluginEntry, PluginManager, SearchGroup, push_log, with_artwork, with_carried};
use lounge_plugins::host::{kept_results, Stop, SEARCH_LIMIT};
use lounge_plugins::http::host_permitted;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The time a search's pictures may take.
const SEARCH_ART_TIME: Duration = Duration::from_secs(4);

impl PluginManager {
    /// Ask every searchable plugin in `entries` at once; each answer gets one picture per item.
    /// Once a newer search than `generation` starts, each plugin stops at its next host call.
    pub(super) fn search(&self, entries: &[PluginEntry], query: &str, generation: u64) -> Vec<SearchGroup> {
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
