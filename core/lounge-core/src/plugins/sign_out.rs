//! Signing a plugin out: forgetting the sign-in it keeps on this TV.

use super::{PluginManager, keep_published_rows, push_log};
use crate::{now_ms, screensavers, worker, Inner};
use lounge_plugin_api::Manifest;
use lounge_words::{t, tr};
use std::time::Instant;

/// Whether a plugin keeps something under the keys its manifest names for its sign-in.
pub(super) fn keeps_sign_in(store: &lounge_store::Store, id: &str, manifest: &Manifest) -> bool {
    !manifest.sign_in_keys.is_empty() && store.plugin_kv_holds_any(id, &manifest.sign_in_keys).unwrap_or(false)
}

impl PluginManager {
    /// Whether a plugin was signed out after a call of its own that began at `began`. What such
    /// a call brings belongs to the sign-in that is gone.
    pub(crate) fn signed_out_since(&self, id: &str, began: Instant) -> bool {
        self.services.signed_out.lock().get(id).is_some_and(|(at, _)| began <= *at)
    }
}

impl Inner {
    /// Signs a plugin out. The keys its manifest names for its sign-in are deleted, with what
    /// it asked and what it showed under that sign-in, and a plugin that is on refreshes, so its
    /// page offers the sign-in again. Its settings stay as they are.
    pub(crate) fn plugin_sign_out(&self, id: &str) -> Result<(), String> {
        let enabled = {
            let mut state = self.state.lock();
            let Some(entry) = state.plugins.iter().find(|p| p.id == id) else {
                return Err(t!("That plugin isn't installed any more."));
            };
            let (enabled, mut keys) = (entry.enabled, entry.manifest.sign_in_keys.clone());
            if keys.is_empty() {
                return Err(t!("{plugin} keeps no sign-in on this TV.", plugin = entry.manifest.name));
            }
            // A sign-in that landed on the phone and was not yet taken goes too.
            keys.push(lounge_plugin_api::CALLBACK_KEY.to_string());
            if let Err(e) = state.store.plugin_kv_forget(id, &keys) {
                tracing::warn!("plugin {id}: its sign-in was not forgotten ({e})");
                return Err(tr(crate::companion::NOT_SAVED));
            }
            // Noted with the state still held, under which every write to the store is checked, so
            // a call that began before this cannot write the keys back, and its refresh shows nothing.
            self.plugins.services.signed_out.lock().insert(id.to_string(), (Instant::now(), keys));
            self.plugins.forget_ask(id);
            self.plugins.forget_landing(id);
            self.plugins.forget_live(id);
            // The pictures its tiles had were the account's too.
            if let Some(art) = self.plugins.plugin_art_dir(id) {
                let _ = std::fs::remove_dir_all(art);
            }
            let source = format!("plugin:{id}");
            let _ = state.store.replace_items(&source, &[], now_ms());
            state.stored_rows.forget(&source);
            screensavers::clear(&state.store, id);
            keep_published_rows(&mut state, id, Vec::new());
            state.graph.replace_source(&source, Vec::new());
            enabled
        };
        tracing::info!("plugin {id}: signed out");
        push_log(&self.plugins.logs, id, 1, "signed out: the sign-in kept on this TV was forgotten");
        if enabled {
            self.plugins.refresh_now(id);
        }
        self.enqueue_job(worker::Job::Rebuild);
        Ok(())
    }
}
