//! A plugin that waits on the person: what it asks, how long it is watched, and how the
//! screens show its link.

use super::{PluginManager, single_component};
use crate::{now_ms, Inner};
use lounge_plugin_api::Ask;
use lounge_plugins::host::Services;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

/// A plugin's ask, with when its wait began and the watch kept on it, if one is.
pub(crate) struct PendingAsk {
    pub ask: Ask,
    pub since_ms: i64,
    /// When the plugin first asked, which only the person's own refresh moves on.
    pub first_ms: i64,
    pub watch: Option<u64>,
}

impl PendingAsk {
    /// When the wait a new ask belongs to began, and whether it is still watched. The wait runs
    /// from the plugin's first ask, so one that keeps changing its code cannot keep the watch up.
    /// Only the person moves it on, by refreshing or by having the plugin's page open.
    pub(super) fn carried_on(earlier: Option<&PendingAsk>, ask: &Ask, now_ms: i64) -> (i64, bool) {
        let since_ms = earlier.map_or(now_ms, |p| p.since_ms);
        (since_ms, ask.watch && now_ms - since_ms < ASK_AGAIN_FOR_MS)
    }

    /// As `carried_on`, for an ask first made at `first_ms`. One made again with none before it,
    /// as after a refresh that failed or a restart, starts no watch when it was first made too
    /// long ago for a return to the home to start one.
    pub(super) fn begun(earlier: Option<&PendingAsk>, ask: &Ask, first_ms: i64, now_ms: i64) -> (i64, bool) {
        if earlier.is_none() && now_ms - first_ms >= WATCH_ON_RETURN_FOR_MS {
            return (first_ms, false);
        }
        PendingAsk::carried_on(earlier, ask, now_ms)
    }
}

/// The store's name for when a plugin first asked, which outlives the process.
pub(super) fn first_asked_key(id: &str) -> String {
    format!("asked_first:{id}")
}

/// When the ask a plugin makes now was first made. It is what is remembered, or what the store
/// holds from before a restart where no full refresh has been made since. The person's own
/// refresh, noted as 0, makes it a new ask.
pub(super) fn first_asked(remembered: Option<i64>, stored: Option<i64>, last_success_ms: Option<i64>, now: i64) -> i64 {
    match remembered {
        Some(0) => now,
        Some(at) => at,
        None => stored.filter(|&at| at > 0 && at <= now && last_success_ms.is_none_or(|done| at > done)).unwrap_or(now),
    }
}

/// How often a plugin whose ask finishes elsewhere, such as a sign-in code, is refreshed to see
/// whether it has, and for how long after the ask first showed or the person last refreshed it
/// or had its page open. After that it waits like any failed refresh.
const ASK_AGAIN_EVERY: Duration = Duration::from_secs(5);
pub(super) const ASK_AGAIN_FOR_MS: i64 = 5 * 60_000;
/// For how long after a plugin first asked a return to the home starts its watch again. An ask
/// left for longer is looked at once on each return, and watched when its page is opened.
pub(super) const WATCH_ON_RETURN_FOR_MS: i64 = 24 * 3_600_000;
/// The longest an open page keeps a watch up, so one left open does not ask all night.
pub(super) const ASK_AGAIN_WHILE_SHOWN_MS: i64 = 30 * 60_000;
/// A page not heard from for this long has been closed.
pub(super) const PAGE_GONE_MS: i64 = 15_000;

/// Refreshes a plugin that shows a sign-in code once more in a few seconds, so the TV notices
/// by itself when the code has been entered.
pub(super) fn ask_again_soon(inner: &Arc<Inner>, id: &str, watch: u64) {
    let (weak, id) = (Arc::downgrade(inner), id.to_string());
    std::thread::spawn(move || {
        std::thread::sleep(ASK_AGAIN_EVERY);
        let Some(inner) = weak.upgrade() else { return };
        // Only the watch this thread belongs to goes on; an ask made since has its own.
        let ours = inner.plugins.asks.lock().get_mut(&id).filter(|p| p.watch == Some(watch)).map(|p| p.watch = None).is_some();
        if ours && inner.screen_on.load(Ordering::Relaxed) {
            inner.plugins.refresh_soon(&id);
        }
    });
}

/// A plugin's link as an http or https address, with `https://` when it names no scheme. It is
/// opened on a phone, so one of another kind, or that names no plain host, is not shown.
pub(super) fn web_link(link: &str) -> Option<String> {
    let link = link.trim();
    let lower = link.to_ascii_lowercase();
    let full = if lower.starts_with("https://") || lower.starts_with("http://") { link.to_string() } else { format!("https://{link}") };
    let authority = full.split_once("://")?.1.split(['/', '?', '#']).next()?;
    (plain_host(authority) && !full.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(full)
}

/// Whether `authority` is a host name or address literal with at most a port after it.
fn plain_host(authority: &str) -> bool {
    let (host, port) = match authority.rfind(':') {
        // An IPv6 literal's own colons sit inside its brackets.
        Some(i) if !authority[i..].contains(']') => (&authority[..i], Some(&authority[i + 1..])),
        _ => (authority, None),
    };
    let named = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(v6) => !v6.is_empty() && v6.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.'),
        None => !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'),
    };
    named && port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

/// A plugin's ask as the screens show it: the link with its scheme, as it is read out when it is
/// short enough to type, and a QR code of it for the TV.
pub(super) fn shown_ask(id: &str, ask: &Ask, ask_dir: &Path) -> crate::PluginAsk {
    let link = ask.link.as_deref().and_then(web_link);
    // A long address is for scanning or tapping, not for reading out.
    let link_text = link.as_deref().map(|l| l.split_once("://").map_or(l, |(_, rest)| rest).trim_end_matches('/')).filter(|bare| bare.len() <= 40).map(str::to_string);
    let qr_png_path = link.as_deref().and_then(|l| ask_qr(id, l, ask_dir));
    crate::PluginAsk { say: ask.say.clone(), link, link_text, code: ask.code.clone(), after: ask.after.clone(), qr_png_path, new_code: ask.code_key.is_some(), watched: ask.watch }
}

/// The QR picture for a plugin's link, in the plugin's own folder and drawn once per link; the
/// one before it is removed.
fn ask_qr(id: &str, link: &str, ask_dir: &Path) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    link.hash(&mut hasher);
    let dir = single_component(ask_dir, id)?;
    let png = dir.join(format!("{:016x}.png", hasher.finish()));
    if !lounge_artwork::is_made(&png) {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok()?;
        lounge_companion::qr_png(link, &png, 10).ok()?;
    }
    Some(png.to_string_lossy().into_owned())
}

impl PluginManager {
    /// The plugin's page is open on the TV or a phone, so a step that finishes elsewhere stays
    /// watched, for `ASK_AGAIN_WHILE_SHOWN_MS` at most. A watch that had lapsed starts again.
    pub fn keep_watching(&self, id: &str) {
        if !self.asks.lock().get(id).is_some_and(|p| p.ask.watch) {
            return;
        }
        let now = now_ms();
        let shown_for = {
            let mut pages = self.ask_pages.lock();
            let (since, seen) = pages.entry(id.to_string()).or_insert((now, now));
            // Not heard from for a while, the page was closed and has been opened again.
            if now - *seen > PAGE_GONE_MS {
                *since = now;
            }
            *seen = now;
            now - *since
        };
        if shown_for >= ASK_AGAIN_WHILE_SHOWN_MS {
            return;
        }
        let restart = {
            let mut asks = self.asks.lock();
            let Some(pending) = asks.get_mut(id) else { return };
            let lapsed = now - pending.since_ms >= ASK_AGAIN_FOR_MS;
            pending.since_ms = now;
            // A watch still sleeping carries on by itself.
            lapsed && pending.watch.is_none()
        };
        if restart {
            self.refresh_soon(id);
            self.wake_schedule();
        }
    }

    /// Has a plugin ask for a new sign-in code: the one it keeps is deleted and the plugin is
    /// refreshed. False when it shows no code it can replace.
    pub fn new_code(&self, id: &str) -> bool {
        let Some(key) = self.asks.lock().get(id).and_then(|p| p.ask.code_key.clone()) else { return false };
        self.services.kv_delete(id, &key);
        self.refresh_now(id);
        true
    }

    /// Whether a plugin waits on the person now.
    pub fn asking(&self, id: &str) -> bool {
        self.asks.lock().contains_key(id)
    }

    /// Asks again each plugin that waits on the person. They are back at the screen, and may
    /// have done what it asked while the TV showed something else. An ask of the last day is
    /// watched again as after the person's own refresh; an older one is looked at once.
    pub fn refresh_asking(&self) {
        let now = now_ms();
        let asking: Vec<(String, bool)> = self.asks.lock().iter().map(|(id, pending)| (id.clone(), now - pending.first_ms < WATCH_ON_RETURN_FOR_MS)).collect();
        for (id, lately) in asking {
            if lately {
                self.watch_again(&id);
            } else {
                self.forget_failures(&id);
                self.refresh_soon(&id);
            }
        }
    }

    /// Forgets what a plugin was asking, and the pictures drawn for it.
    pub(super) fn forget_ask(&self, id: &str) {
        self.asks.lock().remove(id);
        self.ask_first.lock().insert(id.to_string(), 0);
        self.ask_pages.lock().remove(id);
        if let Some(dir) = single_component(&self.ask_dir, id) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
