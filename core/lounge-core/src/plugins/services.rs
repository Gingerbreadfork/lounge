//! What a plugin may call: its store, its settings, what the TV tells it, and fetching.

use super::{Logs, PluginManager, push_log};
use crate::Inner;
use lounge_plugin_api::{HttpRequest, HttpResponse, Manifest};
use lounge_plugins::host::Services;
use lounge_plugins::http::{host_permitted, reach, Fetcher, Opened, Reach, Refusal};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

/// How long what the TV said of a time zone is taken as said, and how many zones are remembered.
const ZONE_STANDS: Duration = Duration::from_secs(24 * 3600);
const ZONES_REMEMBERED: usize = 64;
/// How far short of the span wanted now an answer may end and still stand, in milliseconds. One
/// asked while the TV's clock was far behind ends too soon once the clock is put right.
const ZONE_SHORT_MS: i64 = 2 * 24 * 3600 * 1000;

/// What the TV said of a time zone: when, the end of the span it answered for in epoch
/// milliseconds, and the clock, or nothing for a zone it does not know.
pub(super) struct ZoneSaid {
    at: Instant,
    until_ms: i64,
    clock: Option<lounge_plugin_api::ZoneClock>,
}

/// A plugin's fetcher and where it was built to reach.
type Guarded = (Reach, Arc<Fetcher>);

/// One guarded fetcher per plugin, rebuilt when where it may reach changes.
#[derive(Default)]
pub(crate) struct Fetchers {
    map: Mutex<HashMap<String, Guarded>>,
}

impl Fetchers {
    pub(super) fn for_plugin(&self, id: &str, manifest: &Manifest, setting: &dyn Fn(&str) -> Option<String>) -> Arc<Fetcher> {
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

    pub(super) fn forget(&self, id: &str) {
        self.map.lock().remove(id);
    }
}

/// The host's view of storage, backed by the core's store once it exists.
pub(crate) struct CoreServices {
    pub(super) inner: OnceLock<Weak<Inner>>,
    pub(super) fetchers: Arc<Fetchers>,
    pub(super) logs: Arc<Logs>,
    /// The plugins whose last write to their store was not taken, each told of it once.
    pub(super) unkept: parking_lot::Mutex<std::collections::HashSet<String>>,
    /// When each plugin was last signed out, and the keys that held its sign-in then.
    pub(super) signed_out: Mutex<HashMap<String, (std::time::Instant, Vec<String>)>>,
    /// What the TV last said of each time zone asked after.
    pub(super) zones: Mutex<HashMap<String, ZoneSaid>>,
    /// The words each followed turn with a model has written so far, by the turn's name.
    pub(super) said: Mutex<HashMap<String, String>>,
}

thread_local! {
    /// The name of the followed turn with a model that this thread is running.
    static TURN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The longest name a turn is followed under, in bytes.
const TURN_NAME_BYTES: usize = 64;

/// A turn with a model being followed on this thread. Letting go of it forgets its words.
pub(super) struct Followed<'a> {
    services: &'a CoreServices,
    turn: String,
}

impl Drop for Followed<'_> {
    fn drop(&mut self) {
        TURN.set(None);
        self.services.said.lock().remove(&self.turn);
    }
}

impl CoreServices {
    /// Keeps what a plugin says on this thread under the name `turn` for as long as the
    /// answer is held. A turn with no name, or one too long, is not followed.
    pub(super) fn follow(&self, turn: Option<String>) -> Option<Followed<'_>> {
        let turn = turn.filter(|turn| !turn.is_empty() && turn.len() <= TURN_NAME_BYTES)?;
        TURN.set(Some(turn.clone()));
        Some(Followed { services: self, turn })
    }

    /// The words written so far in the turn of that name: empty once they were taken back, and
    /// nothing before the first of them and after the turn.
    pub(super) fn said_in(&self, turn: &str) -> Option<String> {
        self.said.lock().get(turn).cloned()
    }

    pub(super) fn with_store<T>(&self, f: impl FnOnce(&mut lounge_store::Store) -> T) -> Option<T> {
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

impl CoreServices {
    /// Whether the plugin call running on this thread began before `plugin` was last signed out,
    /// and `key` was among those that held its sign-in. Such a call may neither put the sign-in
    /// back nor delete the one made since.
    fn signed_out_meanwhile(&self, plugin: &str, key: &str) -> bool {
        lounge_plugins::host::call_began().is_some_and(|began| self.signed_out.lock().get(plugin).is_some_and(|(at, keys)| began <= *at && keys.iter().any(|gone| gone == key)))
    }

    /// The name a plugin goes by on the screen.
    pub(super) fn name_of(&self, plugin: &str) -> Option<String> {
        let inner = self.inner.get()?.upgrade()?;
        let state = inner.state.lock();
        state.plugins.iter().find(|p| p.id == plugin).map(|p| p.manifest.name.clone())
    }
}

impl Services for CoreServices {
    fn kv_get(&self, plugin: &str, key: &str) -> Option<Vec<u8>> {
        self.with_store(|s| s.plugin_kv_get(plugin, key).ok().flatten()).flatten()
    }
    fn kv_set(&self, plugin: &str, key: &str, value: &[u8], max_keys: usize) -> bool {
        // Looked at with the state held, as a sign-out holds it from its first delete to its note.
        match self.with_store(|s| if self.signed_out_meanwhile(plugin, key) { Ok(true) } else { s.plugin_kv_set(plugin, key, value, max_keys) }) {
            Some(Ok(kept)) => {
                self.unkept.lock().remove(plugin);
                kept
            }
            // The plugin's log says so once, until a write is taken again. It is where someone
            // looks when a sign-in keeps being asked for.
            Some(Err(e)) => {
                if self.unkept.lock().insert(plugin.to_string()) {
                    tracing::warn!("plugin {plugin}: a value was not kept ({e})");
                    push_log(&self.logs, plugin, 2, "The TV could not keep something this plugin stored. Its storage may be full.");
                }
                true
            }
            None => true,
        }
    }
    fn kv_delete(&self, plugin: &str, key: &str) {
        self.with_store(|s| {
            if !self.signed_out_meanwhile(plugin, key) {
                let _ = s.plugin_kv_delete(plugin, key);
            }
        });
    }
    fn secret(&self, plugin: &str, key: &str) -> Option<String> {
        let value = self.setting(plugin, key)?;
        self.logs.note_secret(plugin, &value);
        Some(value)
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
    fn zone_clock(&self, _plugin: &str, zone: &str) -> Option<lounge_plugin_api::ZoneClock> {
        let (from_ms, until_ms) = lounge_plugin_api::zone_span(crate::now_ms());
        if let Some(said) = self.zones.lock().get(zone)
            && said.at.elapsed() < ZONE_STANDS
            && until_ms - said.until_ms <= ZONE_SHORT_MS
        {
            return said.clock.clone();
        }
        let inner = self.inner.get()?.upgrade()?;
        // Asked with nothing locked. A zone's name is the plugin's own text, so neither it nor
        // what the TV says went wrong, which may name it, is logged.
        let Ok(told) = inner.platform.zone_clock(zone.to_string(), from_ms, until_ms) else {
            tracing::warn!("the TV could not say how a time zone's clock runs");
            return None;
        };
        let clock = told.map(|told| lounge_plugin_api::ZoneClock { first: told.first_offset_minutes, changes: told.changes.iter().map(|change| (change.at_ms, change.offset_minutes)).collect() }).filter(lounge_plugin_api::ZoneClock::sound);
        let mut zones = self.zones.lock();
        if zones.len() >= ZONES_REMEMBERED && !zones.contains_key(zone) {
            zones.clear();
        }
        zones.insert(zone.to_string(), ZoneSaid { at: Instant::now(), until_ms, clock: clock.clone() });
        clock
    }
    fn log(&self, plugin: &str, level: i32, message: &str) {
        let message = self.logs.cut(plugin, message);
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
        let inner = self.inner.get().and_then(|w| w.upgrade());
        let manifest = inner
            .as_ref()
            .and_then(|inner| inner.state.lock().plugins.iter().find(|p| p.id == plugin).map(|p| p.manifest.clone()))
            .ok_or_else(|| Refusal::plain("plugin is not installed".to_string()))?;
        let setting = |key: &str| self.setting(plugin, key);
        let fetcher = self.fetchers.for_plugin(plugin, &manifest, &setting);
        let answer = fetcher.fetch_worded(request, &|host| host_permitted(&manifest, host, &setting));
        if let Some(inner) = inner {
            match &answer {
                Err(refusal) if refusal.unreached => inner.plugins.note_unreached(plugin),
                _ => inner.plugins.note_answer(plugin, answer.as_ref().ok().map(|r| r.status)),
            }
        }
        answer
    }
    /// Words are kept only for a turn that is followed, which runs on the thread they come
    /// from. Words taken back leave the turn with none, which reads apart from never having had any.
    fn said(&self, _plugin: &str, words: &str) {
        TURN.with_borrow(|turn| {
            let Some(turn) = turn else { return };
            let mut said = self.said.lock();
            if !words.is_empty() || said.contains_key(turn) {
                said.insert(turn.clone(), words.to_string());
            }
        });
    }
    fn fetch_open(&self, plugin: &str, request: &HttpRequest, until: std::time::Instant, most: u64) -> Option<Result<Opened, Refusal>> {
        let inner = self.inner.get().and_then(|w| w.upgrade());
        let manifest = inner.as_ref().and_then(|inner| inner.state.lock().plugins.iter().find(|p| p.id == plugin).map(|p| p.manifest.clone()));
        let Some(manifest) = manifest else { return Some(Err(Refusal::plain("plugin is not installed".to_string()))) };
        let setting = |key: &str| self.setting(plugin, key);
        let fetcher = self.fetchers.for_plugin(plugin, &manifest, &setting);
        let answer = fetcher.open(request, until, most, &|host| host_permitted(&manifest, host, &setting));
        if let Some(inner) = inner {
            match &answer {
                Err(refusal) if refusal.unreached => inner.plugins.note_unreached(plugin),
                _ => inner.plugins.note_answer(plugin, answer.as_ref().ok().map(|opened| opened.status)),
            }
        }
        Some(answer)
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

impl PluginManager {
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

    /// The plugins that have asked which of their apps are on the TV.
    pub(crate) fn readers_of_apps(&self) -> Vec<String> {
        self.reads_apps.lock().iter().cloned().collect()
    }

    /// What a plugin's read of setting `key` is answered with.
    #[cfg(test)]
    pub(crate) fn answered(&self, plugin: &str, key: &str) -> Option<String> {
        self.services.setting(plugin, key)
    }

    /// What a plugin that asks after the time zone `zone` is answered with.
    #[cfg(test)]
    pub(crate) fn zone_answered(&self, zone: &str) -> Option<lounge_plugin_api::ZoneClock> {
        self.services.zone_clock("tv.example.any", zone)
    }

    /// How many time zones the TV's answers are remembered for.
    #[cfg(test)]
    pub(crate) fn zones_remembered(&self) -> usize {
        self.services.zones.lock().len()
    }

    /// Takes what the TV said of every time zone as said `ago` earlier than it was, for a span
    /// that ended `short_ms` sooner.
    #[cfg(test)]
    pub(crate) fn age_zones(&self, ago: Duration, short_ms: i64) {
        for said in self.services.zones.lock().values_mut() {
            said.at = said.at.checked_sub(ago).unwrap_or(said.at);
            said.until_ms -= short_ms;
        }
    }
}
