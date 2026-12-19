//! When each plugin's refresh falls due, and how long the schedule sleeps.

use super::{PluginEntry, PluginManager};
use crate::{now_ms, Inner};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How often the refresh thread looks for plugins whose refresh is due.
pub(super) const DUE_EVERY: Duration = Duration::from_secs(60);
/// The least it sleeps between looks, so a refresh that is running is not asked after in a spin.
const DUE_NO_SOONER: Duration = Duration::from_millis(500);
/// The soonest a failed refresh is tried again, however short the plugin's interval.
const RETRY_NO_SOONER_MS: i64 = 60_000;

/// How long the schedule sleeps before its next look: a minute, or until the first plugin that
/// refreshes by the second falls due, so its tiles are never older than it asked for.
pub(super) fn schedule_pace(inner: &Inner) -> Duration {
    if !inner.screen_on.load(Ordering::Relaxed) {
        return DUE_EVERY;
    }
    // One whose refresh is waiting or running wakes the schedule itself when it ends.
    let refreshing = inner.plugins.refreshing();
    let state = inner.state.lock();
    let fast = |p: &&PluginEntry| p.enabled && p.manifest.refresh_seconds > 0 && !refreshing.contains(&p.id);
    if !state.plugins.iter().any(|p| fast(&p)) {
        return DUE_EVERY;
    }
    let rows = state.store.plugins().unwrap_or_default();
    let unrecorded = inner.plugins.unrecorded_refresh.lock();
    let now = now_ms();
    let soonest = state
        .plugins
        .iter()
        .filter(fast)
        .map(|p| {
            let row = rows.iter().find(|r| r.id == p.id);
            let last = row.and_then(|r| r.last_refresh_ms).max(unrecorded.get(&p.id).copied());
            due_in_ms(last, row.is_some_and(|r| r.last_error.is_some()), refresh_every_ms(&state.store, p), now)
        })
        .min()
        .unwrap_or(i64::MAX);
    Duration::from_millis(soonest.clamp(0, DUE_EVERY.as_millis() as i64) as u64).max(DUE_NO_SOONER)
}

/// How soon a failed refresh is tried again, when the plugin's own interval is longer. A sign-in
/// that waits on the user fails until it is done, and its code must not expire in between.
const RETRY_AFTER_FAILURE_MS: i64 = 5 * 60_000;

/// Whether a plugin last refreshed at `last_ms` is due again at `now`, refreshing every `every_ms`.
pub(super) fn refresh_due(last_ms: Option<i64>, failed: bool, every_ms: i64, now: i64) -> bool {
    due_in_ms(last_ms, failed, every_ms, now) <= 0
}

/// How long until such a plugin is due, in milliseconds; nothing or less once it is.
pub(super) fn due_in_ms(last_ms: Option<i64>, failed: bool, every_ms: i64, now: i64) -> i64 {
    let Some(last) = last_ms else { return 0 };
    let mut every = every_ms;
    if failed {
        every = every.clamp(RETRY_NO_SOONER_MS, RETRY_AFTER_FAILURE_MS);
    }
    last + every - now
}

/// How long a plugin leaves between refreshes with its settings as they stand, in milliseconds.
fn refresh_every_ms(store: &lounge_store::Store, plugin: &PluginEntry) -> i64 {
    if plugin.manifest.refresh_seconds == 0 {
        return plugin.manifest.refresh_every_ms(&|_| None);
    }
    let settings = store.plugin_settings(&plugin.id).unwrap_or_default();
    plugin.manifest.refresh_every_ms(&|key| settings.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
}

/// The enabled plugins whose refresh is due and neither waiting nor running, or none while the
/// screen is off.
fn due(inner: &Inner) -> Vec<String> {
    if !inner.screen_on.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let refreshing = inner.plugins.refreshing();
    let state = inner.state.lock();
    let rows = state.store.plugins().unwrap_or_default();
    let unrecorded = inner.plugins.unrecorded_refresh.lock();
    let now = now_ms();
    state
        .plugins
        .iter()
        .filter(|p| p.enabled && !refreshing.contains(&p.id))
        .filter(|p| {
            let row = rows.iter().find(|r| r.id == p.id);
            let last = row.and_then(|r| r.last_refresh_ms).max(unrecorded.get(&p.id).copied());
            refresh_due(last, row.is_some_and(|r| r.last_error.is_some()), refresh_every_ms(&state.store, p), now)
        })
        .map(|p| p.id.clone())
        .collect()
}

/// Queue a refresh for each plugin whose refresh is due, rather than leave it for the next
/// check a minute on.
pub(crate) fn refresh_what_is_due(inner: &Inner) {
    for id in due(inner) {
        inner.plugins.refresh_soon(&id);
    }
}

/// Queue a refresh for each plugin that fell due while Lounge was closed, rather than leave it
/// for the first check a minute after opening. One whose last refresh failed, or stopped to ask
/// the person something, is tried again too: what it asked is only remembered while Lounge runs.
pub(crate) fn refresh_due_soon(inner: &Inner) {
    let mut ids = due(inner);
    if inner.screen_on.load(Ordering::Relaxed) {
        let state = inner.state.lock();
        ids.extend(stopped_last_time(&state.plugins, &state.store.plugins().unwrap_or_default()));
    }
    for id in ids {
        inner.plugins.refresh_soon(&id);
    }
}

/// The plugins that are on and whose last refresh brought an error or an ask.
pub(super) fn stopped_last_time(entries: &[PluginEntry], rows: &[lounge_store::PluginRow]) -> Vec<String> {
    entries.iter().filter(|p| p.enabled && rows.iter().any(|r| r.id == p.id && r.last_error.is_some())).map(|p| p.id.clone()).collect()
}

impl PluginManager {
    /// Has the schedule look again now: the screen has come on, or a plugin's settings have
    /// changed how often it refreshes.
    pub fn wake_schedule(&self) {
        let _ = self.wake_tx.try_send(());
    }
}
