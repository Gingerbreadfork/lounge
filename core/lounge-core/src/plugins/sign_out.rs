//! Signing a plugin out: forgetting the sign-in it keeps on this TV.

use super::{PluginManager, keep_published_rows, push_log};
use crate::{now_ms, screensavers, worker, Inner};
use lounge_plugin_api::Manifest;
use lounge_words::{t, tr};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// What opens the name of an art folder moved out of the way to be deleted. No plugin's id
/// opens with it.
pub(super) const SET_ASIDE: &str = ".gone-";

/// Moves a plugin's art folder out of the way under another name, which takes no longer for
/// many pictures than for few, and answers that name for deleting. One that will not move is
/// deleted where it stands.
fn set_aside(art: &Path) -> Option<PathBuf> {
    let aside = art.with_file_name(format!("{SET_ASIDE}{}", art.file_name()?.to_string_lossy()));
    // One left by a sign-out that was cut short would be in the way.
    if aside.exists() {
        let _ = std::fs::remove_dir_all(&aside);
    }
    match std::fs::rename(art, &aside) {
        Ok(()) => Some(aside),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => {
            let _ = std::fs::remove_dir_all(art);
            None
        }
    }
}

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
        let (enabled, art) = {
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
            // The pictures its tiles had were the account's too. They are out of reach at once
            // and deleted below, with the state let go.
            let art = self.plugins.plugin_art_dir(id).and_then(|art| set_aside(&art));
            let source = format!("plugin:{id}");
            let _ = state.store.replace_items(&source, &[], now_ms());
            state.stored_rows.forget(&source);
            screensavers::clear(&state.store, id);
            keep_published_rows(&mut state, id, Vec::new());
            state.graph.replace_source(&source, Vec::new());
            (enabled, art)
        };
        if let Some(art) = art {
            let _ = std::fs::remove_dir_all(art);
        }
        tracing::info!("plugin {id}: signed out");
        push_log(&self.plugins.logs, id, 1, "signed out: the sign-in kept on this TV was forgotten");
        if enabled {
            self.plugins.refresh_now(id);
        }
        self.enqueue_job(worker::Job::Rebuild);
        Ok(())
    }
}
