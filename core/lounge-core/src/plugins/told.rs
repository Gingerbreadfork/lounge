//! Telling a plugin what the person did to its items.

use super::{PluginEntry, PluginJob, PluginManager, push_log, redact_urls};
use crate::Inner;
use lounge_plugin_api::{Deed, Told};

/// Word waiting for one plugin.
#[derive(Default, Clone)]
pub(super) struct Untold {
    /// What it is to be told, oldest first.
    pub(super) told: Vec<Told>,
    /// How much was left out since it was last told.
    pub(super) left_out: usize,
    /// What was left out, at most [MAX_UNTOLD] of it, so word that takes one back is left out too.
    pub(super) unsaid: Vec<Told>,
}

/// Most things done that wait to be passed on to one plugin.
pub(super) const MAX_UNTOLD: usize = 100;

/// Tells a plugin what waits for it, batch after batch, until nothing does.
pub(super) fn pass_word(inner: &Inner, plugin: &str) {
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
pub(super) fn tell_in_turn(plugins: &PluginManager, plugin: &str, pass: impl Fn()) {
    while crate::guarded("a plugin call", &pass).is_none() {
        let mut telling = plugins.telling.lock();
        if !plugins.untold.lock().contains_key(plugin) {
            telling.remove(plugin);
            return;
        }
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

impl PluginManager {
    /// Keeps word for a plugin of what the person did to one of its items, and has it told
    /// soon. A thing done and taken back while the word waited is not told at all.
    pub(super) fn keep_word(&self, plugin: &str, told: Told) {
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
    pub(super) fn forget_word(&self, plugin: &str) {
        self.untold.lock().remove(plugin);
    }
}
