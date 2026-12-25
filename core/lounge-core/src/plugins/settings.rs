//! A plugin's settings, and where an update asks to reach until the person allows it.

use super::PluginManager;
use crate::Inner;
use lounge_plugin_api::Manifest;
use lounge_words::{mark, t, tr};
use std::collections::HashMap;

/// How a setting's save went.
#[derive(Debug, PartialEq)]
pub(crate) enum Kept {
    Saved,
    /// The setting cannot take the value.
    Refused,
    /// The value was sound and the store did not take it, as on a full TV.
    NotSaved,
}

/// Stores one of a plugin's settings. Moving an address setting to another host forgets the
/// plugin's passwords, so a password only ever goes to the server it was entered for, whoever
/// changes the address. A secret that is itself an address is kept, as it goes only to its own.
pub(crate) fn store_setting(store: &lounge_store::Store, manifest: &Manifest, id: &str, key: &str, value: Option<&str>) -> Kept {
    let spec = manifest.settings.iter().find(|s| s.key == key);
    // A password is kept exactly as typed, since spaces at its ends can be part of it.
    let password = spec.is_some_and(|s| s.kind == lounge_plugin_api::SettingKind::Password);
    let value = value.map(|v| if password { v } else { v.trim() }).filter(|v| !v.is_empty());
    // A choice keeps one of its options, and a number with bounds a number within them.
    let kept = match (spec, value) {
        (Some(spec), Some(value)) => match spec.kept(value) {
            Some(kept) => Some(kept),
            None => return Kept::Refused,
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
    match store.plugin_setting_set(id, key, value) {
        Ok(()) => Kept::Saved,
        Err(e) => {
            tracing::warn!("plugin {id}: a setting was not kept ({e})");
            Kept::NotSaved
        }
    }
}

/// How an update that newly accepts home servers' own certificates is named among the hosts it asks to reach.
// Translators: stands in a list of server names, as in "asks to reach example.com and servers with a certificate of their own".
pub(super) const SELF_SIGNED: &str = mark!("servers with a certificate of their own");

fn held_key(id: &str) -> String {
    format!("plugin_held:{id}")
}

/// Where a plugin turned off by its update asks to reach, until the person allows it.
pub(crate) fn held_back(store: &lounge_store::Store, id: &str) -> Vec<String> {
    store.meta(&held_key(id)).ok().flatten().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// What a plugin's update asks to reach, as the screens list it.
pub(super) fn reach_in_words(held: &[String]) -> Vec<String> {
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
pub(super) fn still_held(before: &[String], added: &[String], manifest: &Manifest) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for h in before.iter().chain(added) {
        let asked = if h == SELF_SIGNED { manifest.self_signed_servers } else { manifest.fetch_hosts.contains(h) };
        if asked && !out.contains(h) {
            out.push(h.clone());
        }
    }
    out
}

pub(crate) fn configured(manifest: &Manifest, settings: &[(String, String)]) -> bool {
    manifest.settings.iter().filter(|s| s.required).all(|s| settings.iter().any(|(k, v)| k == &s.key && !v.is_empty()))
}

/// Whether a setting the plugin cannot run without is empty. One with a default counts as
/// filled, since the plugin is handed the default.
pub(crate) fn lacks_a_needed_setting(manifest: &Manifest, settings: &[(String, String)]) -> bool {
    manifest.settings.iter().filter(|s| s.required && s.default.is_none()).any(|s| !settings.iter().any(|(k, v)| k == &s.key && !v.is_empty()))
}

impl PluginManager {
    /// A plugin's settings as they are now, for what its allow list's `$key` entries stand for.
    pub(super) fn settings_of(&self, id: &str) -> HashMap<String, String> {
        self.services.with_store(|s| s.plugin_settings(id).unwrap_or_default()).unwrap_or_default().into_iter().collect()
    }
}

impl Inner {
    /// Saves one of a plugin's settings and refreshes the plugin. A value the setting cannot
    /// take is left unsaved and said in a sentence.
    pub(crate) fn plugin_set_setting(&self, id: &str, key: &str, value: Option<String>) -> Result<(), String> {
        if !self.installed(id) {
            return Ok(());
        }
        let enabled = {
            let state = self.state.lock();
            let Some(entry) = state.plugins.iter().find(|p| p.id == id) else { return Ok(()) };
            match store_setting(&state.store, &entry.manifest, id, key, value.as_deref()) {
                Kept::Saved => {}
                Kept::Refused => {
                    let label = entry.manifest.settings.iter().find(|s| s.key == key).map_or(key, |s| s.label.as_str());
                    // Translators: {setting} is the label of one of a plugin's settings, such as "Units" or "Days ahead".
                    return Err(t!("{setting} can't take that value.", setting = label));
                }
                Kept::NotSaved => return Err(lounge_words::tr(crate::companion::NOT_SAVED)),
            }
            entry.enabled
        };
        if enabled {
            self.plugins.refresh_now(id);
        }
        Ok(())
    }
}
