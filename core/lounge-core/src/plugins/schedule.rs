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
            due_in_ms(last, failure(inner, row), refresh_every_ms(&state.store, p), now)
        })
        .min()
        .unwrap_or(i64::MAX);
    Duration::from_millis(soonest.clamp(0, DUE_EVERY.as_millis() as i64) as u64).max(DUE_NO_SOONER)
}

/// How soon a failed refresh is tried again, when the plugin's own interval is longer. A sign-in
/// that waits on the user fails until it is done, and its code must not expire in between.
const RETRY_AFTER_FAILURE_MS: i64 = 5 * 60_000;
/// The longest a refresh waits after its sign-in was refused again and again. Many servers lock
/// an account, or shut the TV out, when they are asked too often.
const RETRY_REFUSED_MS: i64 = 6 * 60 * 60_000;

/// How a plugin's refreshes have failed, one after another.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Failing {
    /// How many failed after the first.
    pub again: u32,
    /// Whether the last one ended on a sign-in the server refused.
    pub refused: bool,
}

impl Failing {
    /// How long to wait before the next try: twice as long each time, up to the plugin's own
    /// interval, or to a few hours when it is the sign-in that is refused.
    fn wait_ms(self, every_ms: i64) -> i64 {
        let first = every_ms.clamp(RETRY_NO_SOONER_MS, RETRY_AFTER_FAILURE_MS);
        let most = if self.refused { every_ms.max(RETRY_REFUSED_MS) } else { every_ms.max(first) };
        (first << self.again.min(16)).min(most)
    }
}

/// How the last refresh in `row` failed, or nothing when it did not. After a restart it counts as the first.
fn failure(inner: &Inner, row: Option<&lounge_store::PluginRow>) -> Option<Failing> {
    let row = row.filter(|r| r.last_error.is_some())?;
    Some(inner.plugins.failing.lock().get(&row.id).copied().unwrap_or_default())
}

/// Whether a plugin last refreshed at `last_ms` is due again at `now`, refreshing every `every_ms`.
pub(super) fn refresh_due(last_ms: Option<i64>, failed: Option<Failing>, every_ms: i64, now: i64) -> bool {
    due_in_ms(last_ms, failed, every_ms, now) <= 0
}

/// How long until such a plugin is due, in milliseconds; nothing or less once it is.
pub(super) fn due_in_ms(last_ms: Option<i64>, failed: Option<Failing>, every_ms: i64, now: i64) -> i64 {
    let Some(last) = last_ms else { return 0 };
    last + failed.map_or(every_ms, |f| f.wait_ms(every_ms)) - now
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
    due_among(inner, |_| true)
}

/// The enabled plugins that `counts` picks, whose refresh is due and neither waiting nor running.
fn due_among(inner: &Inner, counts: impl Fn(&PluginEntry) -> bool) -> Vec<String> {
    let refreshing = inner.plugins.refreshing();
    let state = inner.state.lock();
    let rows = state.store.plugins().unwrap_or_default();
    let unrecorded = inner.plugins.unrecorded_refresh.lock();
    let now = now_ms();
    state
        .plugins
        .iter()
        .filter(|p| p.enabled && counts(p) && !refreshing.contains(&p.id))
        .filter(|p| {
            let row = rows.iter().find(|r| r.id == p.id);
            let last = row.and_then(|r| r.last_refresh_ms).max(unrecorded.get(&p.id).copied());
            refresh_due(last, failure(inner, row), refresh_every_ms(&state.store, p), now)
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

/// The plugins that keep things at home up to date by the second and are due, whatever is on the screen.
pub(super) fn switches_due(inner: &Inner) -> Vec<String> {
    due_among(inner, |p| p.manifest.refresh_seconds > 0)
}

/// Queue a refresh for each plugin whose switches may be out of date in the TV controls that
/// have just opened over another app.
pub(crate) fn refresh_switches(inner: &Inner) {
    for id in switches_due(inner) {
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

    /// Notes what a server answered a plugin with: whether it was to refuse its sign-in.
    pub(super) fn note_answer(&self, id: &str, status: Option<u16>) {
        let mut refused = self.refused.lock();
        if matches!(status, Some(401 | 403)) {
            refused.insert(id.to_string());
        } else {
            refused.remove(id);
        }
    }

    /// Counts a refresh that failed, so the next try waits longer than the last.
    pub(super) fn note_failure(&self, id: &str) {
        let refused = self.refused.lock().contains(id);
        let mut failing = self.failing.lock();
        let again = failing.get(id).map_or(0, |f| f.again.saturating_add(1));
        failing.insert(id.to_string(), Failing { again, refused });
    }

    /// Forgets how a plugin's refreshes failed: one worked, or the person has done something about it.
    pub(super) fn forget_failures(&self, id: &str) {
        self.failing.lock().remove(id);
    }
}
