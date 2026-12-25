//! Installing, removing and turning plugins on and off, and how the screens list them.

use super::{PendingAsk, PluginEntry, PluginManager, SELF_SIGNED, SET_ASIDE, clip_bytes, configured, held_back, keep_published_rows, keeps_sign_in, push_log, reach_in_words, set_held_back, shown_ask, still_held};
use crate::{now_ms, screensavers, worker, Inner, PluginInfo, PluginSettingInfo, PluginSettingOption};
use lounge_plugin_api::{valid_plugin_id, version_older, NeedsNewer, Kind, Manifest};
use lounge_plugins::bundle::Bundle;
use lounge_store::PluginRow;
use lounge_words::t;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The picture a plugin is known by: its own icon, or that of an app on the TV it is for.
pub(crate) fn icon_of(plugins: &PluginManager, graph: &lounge_graph::Graph, id: &str, for_apps: &[String]) -> Option<String> {
    plugins.icon_path(id).or_else(|| for_apps.iter().find_map(|package| graph.get(&format!("app:{package}"))?.artwork.logo.clone()))
}

/// The file a plugin's icon is kept in, named for the picture. A changed icon gets a new name,
/// so a screen that remembers pictures by their path shows the new one.
fn icon_file(png: &[u8]) -> String {
    format!("icon-{}.png", &blake3::hash(png).to_hex()[..16])
}

/// The manifest as the store keeps it. The icon is kept as a file, so the manifest that is
/// stored and read at every call goes without it.
fn stored_manifest(manifest_json: &[u8]) -> String {
    let whole = String::from_utf8_lossy(manifest_json).into_owned();
    match serde_json::from_str::<serde_json::Value>(&whole) {
        Ok(serde_json::Value::Object(mut fields)) if fields.contains_key("icon") => {
            fields.remove("icon");
            serde_json::Value::Object(fields).to_string()
        }
        _ => whole,
    }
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
        note: None,
        items,
        settings: setting_infos,
        for_apps: manifest.for_apps.clone(),
        update_asks_to_reach: Vec::new(),
        answers_alone: manifest.answers_alone,
        told: manifest.told,
        icon_path: None,
        refreshing: false,
        can_sign_out: false,
    }
}

impl PluginManager {
    /// Verify, pin the publisher and copy a bundle into place. Returns the stored row and where the
    /// update asks to reach beyond the version it replaces.
    pub(crate) fn install(&self, bundle: Bundle, built_in: bool, existing: Option<&PluginRow>) -> Result<(PluginRow, Manifest, Vec<String>), String> {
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
        let manifest_json = stored_manifest(&bundle.manifest_json);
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

    /// Whether installing a bundle again would leave everything as it is: the same publisher,
    /// manifest and module, with its icon and pictures in place.
    pub(crate) fn already_installed(&self, bundle: &Bundle, existing: &PluginRow) -> bool {
        let Some(dir) = self.plugin_dir(&bundle.manifest.id) else { return false };
        let same = |name: &str, bytes: &[u8]| std::fs::read(dir.join(name)).is_ok_and(|kept| kept == bytes);
        let whole = |path: PathBuf, len: usize| std::fs::metadata(path).is_ok_and(|kept| kept.len() == len as u64);
        existing.publisher == bundle.publisher_hex()
            && existing.manifest_json == stored_manifest(&bundle.manifest_json)
            && same("manifest.json", &bundle.manifest_json)
            && same("plugin.wasm", &bundle.wasm)
            && bundle.manifest.icon_png().is_none_or(|png| whole(dir.join(icon_file(&png)), png.len()))
            && bundle.assets.iter().all(|(name, bytes)| bundle.manifest.assets.get(name).is_some_and(|hash| whole(dir.join("assets").join(hash), bytes.len())))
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
        self.logs.forget(id);
        for dir in [self.plugin_dir(id), self.plugin_art_dir(id)].into_iter().flatten() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Art folders of plugins that are no longer installed, and any a sign-out moved out of
    /// the way and did not get to delete.
    pub fn prune_orphan_art(&self, installed: &[String]) {
        let Ok(entries) = std::fs::read_dir(&self.art_dir) else { return };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if (!installed.contains(&name) && valid_plugin_id(&name)) || name.starts_with(SET_ASIDE) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

impl Inner {
    pub(crate) fn plugins_info(&self) -> Vec<PluginInfo> {
        let state = self.state.lock();
        let rows = state.store.plugins().unwrap_or_default();
        let asks = self.plugins.asks.lock();
        let refreshing = self.plugins.refreshing();
        rows.iter().filter_map(|row| self.row_info(&state, row, &asks, &refreshing)).collect()
    }

    /// One plugin as `plugins_info` has it, without reading the others.
    pub(crate) fn plugin_info(&self, id: &str) -> Option<PluginInfo> {
        let state = self.state.lock();
        let row = state.store.plugin(id).ok()??;
        let asks = self.plugins.asks.lock();
        let refreshing = self.plugins.refreshing();
        self.row_info(&state, &row, &asks, &refreshing)
    }

    fn row_info(&self, state: &crate::State, row: &PluginRow, asks: &HashMap<String, PendingAsk>, refreshing: &HashSet<String>) -> Option<PluginInfo> {
        // Reading a manifest again is slow with many plugins, and this is asked for every second or two.
        let read: Manifest;
        let manifest = match state.plugins.iter().find(|entry| entry.id == row.id) {
            Some(entry) => &entry.manifest,
            None => {
                read = serde_json::from_str(&row.manifest_json).ok()?;
                &read
            }
        };
        let settings = state.store.plugin_settings(&row.id).unwrap_or_default();
        let items = state.graph.count_source(&format!("plugin:{}", row.id)) as u32;
        let mut info = info_for(row, manifest, &settings, items);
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
        if row.enabled && info.last_error.is_none() && info.ask.is_none() {
            info.note = self.plugin_note(&state.store, &row.id);
        }
        // While a sign-in step shows there is no one to sign out, whatever else is still kept.
        let signing_in = info.ask.as_ref().is_some_and(|ask| ask.link.is_some() || ask.code.is_some());
        info.can_sign_out = !signing_in && keeps_sign_in(&state.store, &row.id, manifest);
        Some(info)
    }

    /// What the plugin's last refresh left for its page to say, cut to length as an error is.
    fn plugin_note(&self, store: &lounge_store::Store, id: &str) -> Option<String> {
        let kept = store.plugin_kv_get(id, lounge_plugin_api::NOTE_KEY).ok()??;
        let text = self.plugins.logs.cut(id, String::from_utf8_lossy(&kept).trim());
        Some(clip_bytes(&text, 1000).to_string()).filter(|text| !text.is_empty())
    }

    pub(crate) fn plugin_install(&self, path: &Path, built_in: bool) -> Result<PluginInfo, String> {
        let _one_at_a_time = self.plugins.installing.lock();
        let bundle = Bundle::read(path).map_err(|e| e.to_string())?;
        let existing = self.state.lock().store.plugins().map_err(|e| e.to_string())?.into_iter().find(|r| r.id == bundle.manifest.id);
        // The copy an update of Lounge carries again unchanged is left in place. One that is on
        // still refreshes in its turn, so tiles follow what the new Lounge makes of them.
        if let Some(prev) = existing.as_ref().filter(|prev| built_in && prev.built_in)
            && self.plugins.already_installed(&bundle, prev)
        {
            tracing::info!("built-in plugin {} {} is installed already", prev.id, bundle.manifest.version);
            if prev.enabled {
                self.plugins.refresh_soon(&prev.id);
            }
            let state = self.state.lock();
            let (asks, refreshing) = (self.plugins.asks.lock(), self.plugins.refreshing());
            return self.row_info(&state, prev, &asks, &refreshing).ok_or_else(|| format!("plugin {}: its stored manifest does not read", prev.id));
        }
        // A newer copy the person installed stays, and Lounge carrying an older one is no failure.
        if built_in
            && let Some(prev) = existing.as_ref()
            && let Ok(old) = serde_json::from_str::<Manifest>(&prev.manifest_json)
            && version_older(&bundle.manifest.version, &old.version)
        {
            tracing::info!("built-in plugin {} {} is older than the installed {}", prev.id, bundle.manifest.version, old.version);
            let state = self.state.lock();
            let (asks, refreshing) = (self.plugins.asks.lock(), self.plugins.refreshing());
            return self.row_info(&state, prev, &asks, &refreshing).ok_or_else(|| format!("plugin {}: its stored manifest does not read", prev.id));
        }
        let (row, manifest, added) = self.plugins.install(bundle, built_in, existing.as_ref())?;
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
            info.can_sign_out = keeps_sign_in(&state.store, &stored.id, &manifest);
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
            // One that comes with an update of Lounge waits its turn; one the person gave goes first.
            if built_in {
                self.plugins.refresh_soon(&info.id);
            } else {
                self.plugins.refresh_now(&info.id);
            }
            info.refreshing = true;
        }
        self.enqueue_job(worker::Job::Rebuild);
        Ok(info)
    }

    pub(super) fn installed(&self, id: &str) -> bool {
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
            state.graph.forget_opened(&format!("plugin:{id}:"));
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
}
