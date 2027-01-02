//! Running a plugin's refresh and keeping what it brought.

use super::{ART_BYTES, ART_DOWNLOADS, ART_TIME, ArtBudget, PendingAsk, PluginEntry, PluginJob, PluginManager, ReadyItem, ask_again_soon, clip_chars, first_asked, first_asked_key, lacks_a_needed_setting, prune_art_dir, push_log, with_artwork, with_carried};
use crate::{now_ms, screensavers, worker, Inner};
use lounge_plugin_api::{PublishedRow, Ask, ItemKind as ApiItemKind, RefreshContext};
use lounge_plugins::host::{kept, rowless, Kept, WINDOW_HOURS};
use lounge_plugins::http::host_permitted;
use lounge_words::t;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Refreshes waiting and running, so a plugin never has two of either.
#[derive(Default)]
pub(super) struct Refreshes {
    /// Plugins with a refresh waiting to run; asking again meanwhile adds nothing.
    pub(super) queued: HashSet<String>,
    /// Plugins whose refresh is running, each with whether another was requested meanwhile.
    pub(super) running: HashMap<String, bool>,
    /// Plugins whose next refresh the person asked for.
    pub(super) asked_for: HashSet<String>,
}

/// Why a refresh brought no items: it failed, or the plugin waits on the person.
enum Stopped {
    Failed(String),
    Asks(Ask),
}

impl From<String> for Stopped {
    fn from(e: String) -> Stopped {
        Stopped::Failed(e)
    }
}

fn published_rows_key(plugin: &str) -> String {
    format!("rows:{plugin}")
}

/// The rows a plugin's last refresh published, as the store kept them for a new start.
pub(crate) fn stored_published_rows(store: &lounge_store::Store, plugin: &str) -> Vec<PublishedRow> {
    store.meta(&published_rows_key(plugin)).ok().flatten().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// Takes away everything a plugin has on the home screen and in the screensaver.
pub(crate) fn forget_shown(state: &mut crate::State, plugin: &str) {
    let source = format!("plugin:{plugin}");
    let _ = state.store.replace_items(&source, &[], now_ms());
    state.stored_rows.forget(&source);
    screensavers::clear(&state.store, plugin);
    keep_published_rows(state, plugin, Vec::new());
    state.graph.replace_source(&source, Vec::new());
}

/// Takes a plugin's rows away after a refresh that brought nothing, when a setting it cannot run
/// without is empty: they were read with a setting that is gone.
fn let_go_when_unset(inner: &Inner, state: &mut crate::State, entry: &PluginEntry) {
    if state.store.plugin_settings(&entry.id).is_ok_and(|settings| lacks_a_needed_setting(&entry.manifest, &settings)) {
        inner.plugins.forget_live(&entry.id);
        forget_shown(state, &entry.id);
    }
}

/// Puts the rows a refresh published in place of the ones before, and writes them down only
/// when they differ. Rows that could not be written stay as they were, so the next refresh
/// tries again.
pub(crate) fn keep_published_rows(state: &mut crate::State, plugin: &str, rows: Vec<PublishedRow>) {
    if state.published_rows.get(plugin).map(Vec::as_slice).unwrap_or_default() == rows.as_slice() {
        return;
    }
    if let Err(e) = state.store.set_meta(&published_rows_key(plugin), &serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into())) {
        tracing::warn!("plugin {plugin}: could not store its rows: {e}");
        return;
    }
    if rows.is_empty() {
        state.published_rows.remove(plugin);
    } else {
        state.published_rows.insert(plugin.to_string(), rows);
    }
}

/// How long a press waits for another before its plugin is refreshed, and the longest it waits.
const PRESS_SETTLES: Duration = Duration::from_millis(250);
const PRESS_WAITS_AT_MOST: Duration = Duration::from_secs(1);
/// How long after that refresh the plugin is read once more, for a device that reports late.
const SECOND_LOOK: Duration = Duration::from_secs(2);

/// How long a change to a plugin's hidden rows waits for another before the plugin is
/// refreshed, and the longest it waits.
pub(crate) const ROWS_SETTLE: Duration = Duration::from_secs(2);
const ROWS_WAIT_AT_MOST: Duration = Duration::from_secs(10);

/// Refreshes a plugin once the person has stopped hiding and showing its rows for a moment.
pub(super) fn refresh_after_row_changes(inner: Weak<Inner>, changed: crossbeam_channel::Receiver<String>) {
    while let Ok(id) = changed.recv() {
        let Some(inner) = inner.upgrade() else { break };
        let first = Instant::now();
        loop {
            let latest = inner.plugins.rows_changed.lock().get(&id).copied().unwrap_or(first);
            let wait = (latest + ROWS_SETTLE).min(first + ROWS_WAIT_AT_MOST).saturating_duration_since(Instant::now());
            if wait.is_zero() {
                break;
            }
            std::thread::sleep(wait);
        }
        inner.plugins.rows_changed.lock().remove(&id);
        inner.plugins.refresh_soon(&id);
    }
}

/// Refreshes a plugin a moment after a press that changed something, and once more a little
/// later. It runs on a thread of its own, so a slow refresh elsewhere does not hold a press's up.
pub(super) fn refresh_after_presses(inner: Weak<Inner>, pressed: crossbeam_channel::Receiver<String>) {
    let mut second_looks: Vec<(Instant, String)> = Vec::new();
    loop {
        let next = second_looks.iter().map(|(at, _)| *at).min();
        let id = match next {
            Some(at) => match pressed.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(id) => Some(id),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            },
            None => match pressed.recv() {
                Ok(id) => Some(id),
                Err(_) => break,
            },
        };
        let Some(inner) = inner.upgrade() else { break };
        match id {
            Some(id) => {
                // Wait until the presses stop, but not for long.
                let first = Instant::now();
                loop {
                    let latest = inner.plugins.pressed.lock().get(&id).copied().unwrap_or(first);
                    let until = (latest + PRESS_SETTLES).min(first + PRESS_WAITS_AT_MOST);
                    let wait = until.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        break;
                    }
                    std::thread::sleep(wait);
                }
                inner.plugins.pressed.lock().remove(&id);
                second_looks.retain(|(_, other)| other != &id);
                crate::guarded("a refresh after a press", || refresh_now(&inner, &id));
                second_looks.push((Instant::now() + SECOND_LOOK, id));
            }
            None => {
                let now = Instant::now();
                let (due, later): (Vec<_>, Vec<_>) = second_looks.drain(..).partition(|(at, _)| *at <= now);
                second_looks = later;
                for (_, id) in due {
                    // A newer press brings its own refresh.
                    if !inner.plugins.pressed.lock().contains_key(&id) {
                        crate::guarded("a refresh after a press", || refresh_now(&inner, &id));
                    }
                }
            }
        }
    }
}

/// Runs a plugin's refresh on this thread, or has the one already running followed by another.
fn refresh_now(inner: &Arc<Inner>, id: &str) {
    if let Some(_running) = Running::begin(&inner.plugins, id, true) {
        run_refresh(inner, id);
    }
}

/// Marks a plugin's refresh as running for as long as it is held. When it ends, a refresh asked
/// for meanwhile is queued.
pub(super) struct Running<'a> {
    plugins: &'a PluginManager,
    id: &'a str,
    pub(super) asked_for: bool,
}

impl<'a> Running<'a> {
    /// `None` when the plugin's refresh is already running; that one is then followed by another,
    /// which counts as asked for when this was.
    pub(super) fn begin(plugins: &'a PluginManager, id: &'a str, asked_for: bool) -> Option<Running<'a>> {
        let mut refreshes = plugins.refreshes.lock();
        refreshes.queued.remove(id);
        if asked_for {
            refreshes.asked_for.insert(id.to_string());
        }
        Running::start(&mut refreshes, plugins, id)
    }

    /// Begins a refresh taken from a queue, or `None` when it no longer waits there, as when a
    /// copy queued ahead of it for the person has already run.
    pub(super) fn from_queue(plugins: &'a PluginManager, id: &'a str) -> Option<Running<'a>> {
        let mut refreshes = plugins.refreshes.lock();
        if !refreshes.queued.remove(id) {
            return None;
        }
        Running::start(&mut refreshes, plugins, id)
    }

    fn start(refreshes: &mut Refreshes, plugins: &'a PluginManager, id: &'a str) -> Option<Running<'a>> {
        if let Some(again) = refreshes.running.get_mut(id) {
            *again = true;
            return None;
        }
        refreshes.running.insert(id.to_string(), false);
        let asked_for = refreshes.asked_for.remove(id);
        Some(Running { plugins, id, asked_for })
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        {
            // Ended and queued again in one step, so the plugin never reads as idle between the two.
            let mut refreshes = self.plugins.refreshes.lock();
            let again = refreshes.running.remove(self.id).unwrap_or(false);
            if again && refreshes.queued.insert(self.id.to_string()) {
                self.plugins.send_refresh(&refreshes, self.id);
            }
        }
        // The schedule works out afresh when this plugin is next due.
        self.plugins.wake_schedule();
    }
}

/// How long a plugin that refreshes by the second may go without a line in its log.
const QUIET_LOG_FOR_MS: i64 = 10 * 60_000;

fn record_refresh(inner: &Inner, store: &lounge_store::Store, id: &str, error: Option<&str>) {
    let now = now_ms();
    let mut unrecorded = inner.plugins.unrecorded_refresh.lock();
    match store.plugin_set_refresh(id, now, error) {
        Ok(()) => {
            unrecorded.remove(id);
        }
        Err(e) => {
            tracing::warn!("plugin {id}: could not record its refresh: {e}");
            unrecorded.insert(id.to_string(), now);
        }
    }
}

pub(super) fn run_refresh(inner: &Arc<Inner>, id: &str) {
    let (entry, since) = {
        let state = inner.state.lock();
        let Some(entry) = state.plugins.iter().find(|p| p.id == id && p.enabled).cloned() else { return };
        let since = state.store.plugin_last_success(id).ok().flatten();
        (entry, since)
    };
    let ctx = RefreshContext {
        now_ms: now_ms(),
        utc_offset_minutes: inner.utc_offset_minutes.load(Ordering::Relaxed),
        tier: inner.config.tier.letter().to_string(),
        since_ms: since,
        window_hours: WINDOW_HOURS,
    };
    let started = Instant::now();
    inner.plugins.forget_answers(id);
    // A panic while running the plugin or fetching its pictures is that refresh's error, so the
    // plugin waits its interval rather than failing again every minute.
    let outcome = crate::guarded("a plugin refresh", || inner.plugins.refresh(&entry, &ctx, started))
        .unwrap_or_else(|| Err(Stopped::Failed(t!("the refresh stopped on an error inside Lounge"))));
    // What it brings was read with a sign-in that has since been forgotten. Another follows it.
    if inner.plugins.signed_out_since(id, started) {
        return;
    }
    if !matches!(outcome, Err(Stopped::Asks(_))) {
        inner.plugins.asks.lock().remove(id);
    }
    // A refresh made in full ends the ask; one that failed leaves it to be made again.
    if outcome.is_ok() {
        inner.plugins.ask_first.lock().remove(id);
    }
    // One that waits on the person is not failing: its code is watched at the usual pace.
    match outcome {
        Err(Stopped::Failed(_)) => inner.plugins.note_failed_refresh(id, started),
        _ => inner.plugins.forget_failures(id),
    }
    match outcome {
        Ok((items, rows, notes)) => {
            // A plugin that refreshes by the second says so only when something is different.
            let quiet = entry.manifest.refresh_seconds > 0 && {
                let mut said = inner.plugins.quiet_log.lock();
                let same = said.get(id).is_some_and(|(count, at)| *count == items.len() && ctx.now_ms - at < QUIET_LOG_FOR_MS);
                if !same {
                    said.insert(id.to_string(), (items.len(), ctx.now_ms));
                }
                same
            };
            if !quiet {
                tracing::info!("plugin {id}: {} items in {} ms", items.len(), started.elapsed().as_millis());
                push_log(&inner.plugins.logs, id, 1, &format!("refreshed: {} items in {} ms", items.len(), started.elapsed().as_millis()));
            }
            for n in &notes {
                push_log(&inner.plugins.logs, id, 2, n);
            }
            // Screensavers never become tiles; they are kept apart for the screensaver.
            let (scenes, problems) = screensavers::from_items(id, &entry.manifest.name, items.iter().map(|r| &r.item));
            for p in &problems {
                push_log(&inner.plugins.logs, id, 2, p);
            }
            let items: Vec<ReadyItem> = items.into_iter().filter(|r| r.item.kind != ApiItemKind::Screensaver).collect();
            {
                let state = inner.state.lock();
                if !state.plugins.iter().any(|p| p.id == id && p.enabled) || inner.plugins.signed_out_since(id, started) {
                    return;
                }
                record_refresh(inner, &state.store, id, None);
                screensavers::save(&state.store, id, &scenes);
                // Under the lock a plugin is turned off under, so one turned off keeps no headers.
                inner.plugins.note_tile_live(id, &items, false);
            }
            inner.enqueue_job(worker::Job::PluginItems { plugin: id.to_string(), items, rows, began: started });
        }
        // Recorded like a failure, so the plugin is tried again soon and a restart still has
        // the sentence to show; the screens are given the ask itself. Its words are cut down like
        // an error's, so only the link carries an address whole.
        Err(Stopped::Asks(ask)) => {
            let say = clip_chars(&inner.plugins.logs.cut(id, &ask.say), 1000).to_string();
            let ask = Ask { say: say.clone(), after: ask.after.as_deref().map(|after| inner.plugins.logs.cut(id, after)), ..ask };
            let now = now_ms();
            let (watch, changed) = {
                let mut state = inner.state.lock();
                // Turned off or signed out while it ran, it asks nothing.
                if !state.plugins.iter().any(|p| p.id == id && p.enabled) || inner.plugins.signed_out_since(id, started) {
                    return;
                }
                record_refresh(inner, &state.store, id, Some(&say));
                let_go_when_unset(inner, &mut state, &entry);
                let mut asks = inner.plugins.asks.lock();
                let earlier = asks.get(id);
                let changed = earlier.is_none_or(|p| p.ask != ask);
                let first_ms = {
                    let mut firsts = inner.plugins.ask_first.lock();
                    let key = first_asked_key(id);
                    let stored = || state.store.meta(&key).ok().flatten().and_then(|at| at.parse().ok());
                    let remembered = firsts.get(id).copied();
                    let first = first_asked(remembered, if remembered.is_none() { stored() } else { None }, since, now);
                    if remembered != Some(first) {
                        firsts.insert(id.to_string(), first);
                        if let Err(e) = state.store.set_meta(&key, &first.to_string()) {
                            tracing::warn!("plugin {id}: when it first asked was not kept ({e})");
                        }
                    }
                    first
                };
                let (since_ms, watched) = PendingAsk::begun(earlier, &ask, first_ms, now);
                // One watch at a time: a new one starts only when none is sleeping.
                let sleeping = earlier.and_then(|p| p.watch);
                let started = (watched && sleeping.is_none()).then(|| inner.plugins.ask_watches.fetch_add(1, Ordering::Relaxed));
                asks.insert(id.to_string(), PendingAsk { ask, since_ms, first_ms, watch: if watched { sleeping.or(started) } else { None } });
                (started, changed)
            };
            if let Some(watch) = watch {
                ask_again_soon(inner, id, watch);
            }
            // A watched ask comes round every few seconds; it is written down once.
            if changed {
                tracing::info!("plugin {id} waits on the person: {say}");
                push_log(&inner.plugins.logs, id, 1, &format!("waiting: {say}"));
                inner.enqueue_job(worker::Job::Rebuild);
            }
        }
        Err(Stopped::Failed(e)) => {
            inner.plugins.quiet_log.lock().remove(id);
            let e = clip_chars(&inner.plugins.logs.cut(id, &e), 1000).to_string();
            tracing::warn!("plugin {id}: {e}");
            push_log(&inner.plugins.logs, id, 3, &e);
            let mut state = inner.state.lock();
            record_refresh(inner, &state.store, id, Some(&e));
            let_go_when_unset(inner, &mut state, &entry);
            drop(state);
            inner.enqueue_job(worker::Job::Rebuild);
        }
    }
}

impl PluginManager {
    /// A refresh that follows something the person did. A plugin that waits on them is watched
    /// afresh, and what it asks next counts as asked for the first time.
    pub fn refresh_now(&self, id: &str) {
        self.ask_first.lock().insert(id.to_string(), 0);
        if let Some(pending) = self.asks.lock().get_mut(id) {
            pending.first_ms = now_ms();
        }
        self.watch_again(id);
    }

    /// Refreshes a plugin and starts the watch on what it asks over.
    pub(super) fn watch_again(&self, id: &str) {
        if let Some(pending) = self.asks.lock().get_mut(id) {
            pending.since_ms = now_ms();
        }
        self.ask_pages.lock().remove(id);
        self.forget_failures(id);
        self.queue_refresh(id, true);
        self.wake_schedule();
    }

    /// Queue a refresh. One requested while the plugin's refresh runs follows it.
    pub fn refresh_soon(&self, id: &str) {
        self.queue_refresh(id, false);
    }

    /// Queue a refresh unless the plugin's refresh is running or waiting already.
    pub(super) fn refresh_if_idle(&self, id: &str) {
        let mut refreshes = self.refreshes.lock();
        if !refreshes.running.contains_key(id) && refreshes.queued.insert(id.to_string()) {
            self.send_refresh(&refreshes, id);
        }
    }

    /// Queues a refresh. One the person asked for goes ahead of the others, even when it already
    /// waits among them.
    fn queue_refresh(&self, id: &str, asked_for: bool) {
        let mut refreshes = self.refreshes.lock();
        if asked_for {
            refreshes.asked_for.insert(id.to_string());
        }
        if let Some(again) = refreshes.running.get_mut(id) {
            *again = true;
        } else if refreshes.queued.insert(id.to_string()) || asked_for {
            self.send_refresh(&refreshes, id);
        }
    }

    fn send_refresh(&self, refreshes: &Refreshes, id: &str) {
        let tx = if refreshes.asked_for.contains(id) { &self.asked_tx } else { &self.refresh_tx };
        let _ = tx.send(PluginJob::Refresh(id.to_string()));
    }

    /// The plugins with a refresh waiting or running.
    pub(super) fn refreshing(&self) -> HashSet<String> {
        let refreshes = self.refreshes.lock();
        refreshes.queued.iter().chain(refreshes.running.keys()).cloned().collect()
    }

    /// Has the plugin's tiles read again shortly, after a press that changed something. Presses
    /// in quick succession bring one refresh.
    pub fn refresh_after_press(&self, id: &str) {
        let waiting = self.pressed.lock().insert(id.to_string(), Instant::now()).is_some();
        if !waiting {
            let _ = self.pressed_tx.send(id.to_string());
        }
    }

    /// Has a plugin that reads its hidden rows refreshed once one of them was hidden or shown.
    /// Changes in quick succession bring one refresh.
    pub fn rows_hidden_or_shown(&self, id: &str) {
        if !self.reads_hidden_rows.lock().contains(id) {
            return;
        }
        let waiting = self.rows_changed.lock().insert(id.to_string(), Instant::now()).is_some();
        if !waiting {
            let _ = self.rows_tx.send(id.to_string());
        }
    }

    /// Run a refresh now and download its artwork; returns items ready for the worker, the
    /// rows it published and sentences worth putting in the plugin's log. `began` is when it
    /// began. Signed out since, its pictures are not fetched, as nothing of it will be shown.
    fn refresh(&self, entry: &PluginEntry, ctx: &RefreshContext, began: Instant) -> Result<(Vec<ReadyItem>, Vec<PublishedRow>, Vec<String>), Stopped> {
        let started = std::time::SystemTime::now();
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        let (items, sent) = self.host.refresh_counted(&plugin, ctx).map_err(|e| match e {
            lounge_plugins::PluginError::Asks(ask) => Stopped::Asks(ask),
            e => Stopped::Failed(e.to_string()),
        })?;
        let kept = kept(items, sent);
        let stray = rowless(&entry.manifest, &kept);
        let Kept { items, rows, mut notes } = kept;
        notes.extend(stray);
        let unfit = items.iter().filter(|item| item.beside_clock.as_deref().is_some_and(|text| crate::worker::clock_reading(text).is_none())).count();
        if unfit > 0 {
            notes.push(format!("{unfit} readings for beside the clock are not shown: each is one line of at most {} characters", lounge_plugin_api::BESIDE_CLOCK_CHARS));
        }
        let dir = self.plugin_art_dir(&entry.id).ok_or_else(|| Stopped::Failed(format!("invalid plugin id {:?}", entry.id)))?;
        let settings = self.settings_of(&entry.id);
        let setting = |key: &str| settings.get(key).cloned();
        let fetcher = self.fetchers.for_plugin(&entry.id, &entry.manifest, &setting);
        let permitted = |host: &str| !self.signed_out_since(&entry.id, began) && host_permitted(&entry.manifest, host, &setting);
        let budget = ArtBudget { downloads: ART_DOWNLOADS, bytes: ART_BYTES, deadline: Instant::now() + ART_TIME };
        let (ready, skipped) = with_artwork(&fetcher, &permitted, &dir, items, &budget);
        let (ready, unlisted, missing, undrawn) = with_carried(self.plugin_dir(&entry.id), &dir, &entry.manifest, ready);
        if undrawn > 0 {
            notes.push(format!("{undrawn} carried SVG pictures are not drawn: one is at most {} KB and has no document type", lounge_plugin_api::MAX_VECTOR_BYTES / 1024));
        }
        if unlisted > 0 {
            notes.push(format!("{unlisted} pictures named with asset: are not among those the bundle carries"));
        }
        if missing > 0 {
            notes.push(format!("{missing} pictures the bundle carries are not on this TV; install the plugin again to put them there"));
        }
        if skipped > 0 {
            notes.push(format!("{skipped} pictures were not downloaded this time; they come with later refreshes"));
        }
        prune_art_dir(&dir, &ready, started);
        Ok((ready, rows, notes))
    }
}
