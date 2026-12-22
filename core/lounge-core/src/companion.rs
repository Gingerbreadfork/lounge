//! The companion server's view of the core: snapshots, actions, layout, plugins, backup. Every
//! failure it hands the phone is a sentence with the cause and the fix.

use crate::{engine, now_ms, plugins, worker, CompanionStatus, CoreError, Inner, PairingInfo};
use lounge_companion::{reads_as_sentence, sentence_or, AppRef, CompanionActions, DeviceInfo, GroupRef, LayoutDoc, LayoutPatch, LiveRef, NamedRef, Pressed, RowRef, SheetRef, SourceRef};
use lounge_graph::Layout;
use lounge_plugins::http::{Fetcher, Reach};
use lounge_words::{mark, t, tr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

struct CoreActions {
    inner: Weak<Inner>,
}

impl CoreActions {
    fn inner(&self) -> Result<Arc<Inner>, String> {
        self.inner.upgrade().ok_or_else(|| t!("Lounge on the TV is restarting. Try again in a moment."))
    }
}

/// What a press left, in the phone's terms: a sheet's plugin and id, or a live picture's
/// plugin, title and address.
fn pressed(did: engine::Did) -> Pressed {
    let mut pressed = Pressed { say: did.say, ..Pressed::default() };
    let Some(shows) = did.shows else { return pressed };
    if let Some((plugin, id)) = shows.strip_prefix("sheet:").and_then(|s| s.split_once(':')) {
        pressed.sheet = Some(SheetRef { plugin: plugin.to_string(), id: id.to_string() });
    } else if let Some((plugin, title, url)) = worker::live_parts(&shows) {
        pressed.live = Some(LiveRef { plugin: plugin.to_string(), title: title.to_string(), url: url.to_string() });
    }
    pressed
}

/// A sheet for the phone: every row with what it can do, and none of the actions behind it.
fn phone_sheet(sheet: &crate::PluginSheet) -> serde_json::Value {
    use crate::PluginSheetRowKind as Kind;
    let rows: Vec<serde_json::Value> = sheet
        .rows
        .iter()
        .map(|r| {
            let mut row = serde_json::json!({ "id": r.id, "title": r.title, "glyph": r.glyph, "subtitle": r.subtitle, "value": r.value, "on": r.on });
            let does = match &r.kind {
                Kind::Text => serde_json::json!({ "kind": "text" }),
                Kind::Group => serde_json::json!({ "kind": "group" }),
                Kind::Press { .. } => serde_json::json!({ "kind": "press" }),
                Kind::Step { down, up, press } => serde_json::json!({ "kind": "step", "down": down.is_some(), "up": up.is_some(), "press": press.is_some() }),
                Kind::Open { sheet } => serde_json::json!({ "kind": "open", "sheet": sheet }),
                Kind::Confirm { ask, .. } => serde_json::json!({ "kind": "confirm", "ask": ask }),
            };
            if let (Some(row), Some(does)) = (row.as_object_mut(), does.as_object()) {
                row.extend(does.clone());
            }
            row
        })
        .collect();
    serde_json::json!({ "title": sheet.title, "subtitle": sheet.subtitle, "footnote": sheet.footnote, "rows": rows })
}

/// The action behind one press of a sheet's row: `which` is press, down or up.
fn row_action(sheet: &crate::PluginSheet, row: &str, which: &str) -> Option<String> {
    use crate::PluginSheetRowKind as Kind;
    match (&sheet.rows.iter().find(|r| r.id == row)?.kind, which) {
        (Kind::Press { action } | Kind::Confirm { action, .. }, "press") => Some(action.clone()),
        (Kind::Step { press, .. }, "press") => press.clone(),
        (Kind::Step { down, .. }, "down") => down.clone(),
        (Kind::Step { up, .. }, "up") => up.clone(),
        _ => None,
    }
}

const NOT_SAVED: &str = mark!("The TV couldn't save that. Check it has free space, then try again.");
/// How long a search or a question from the phone waits for Lounge to come to the front.
const FRONT_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
/// The longest question the phone may send to Ask AI.
const ASK_CHARS: usize = 300;

/// Brings Lounge to the front when another app is there, and says whether it got there. What
/// opens inside Lounge waits for this, so Lounge's arrival home cannot close it again.
fn bring_forward(inner: &Inner) -> bool {
    let mut in_front = inner.screen_on.load(Ordering::Relaxed);
    if !in_front {
        if let Err(e) = inner.platform.send_key("home".to_string()) {
            tracing::warn!("companion: could not bring Lounge forward ({e})");
        }
        let deadline = std::time::Instant::now() + FRONT_WAIT;
        while !in_front && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            in_front = inner.screen_on.load(Ordering::Relaxed);
        }
    }
    in_front
}
// Translators: "Download backup" is a button in the phone app.
const NOT_A_BACKUP: &str = mark!("That file isn't a Lounge backup. Choose a file that Download backup saved.");

/// What the phone reads when a tile, link or control fails on the TV.
fn failed_to(inner: &Inner, action: &str, e: CoreError) -> String {
    let (verb, target) = action.split_once(':').unwrap_or((action, ""));
    match e {
        CoreError::UnknownAction { .. } => t!("That isn't on the TV's home screen any more. Choose it again from what the TV shows now."),
        CoreError::Platform { detail } => match verb {
            "open" => {
                let title = inner.state.lock().graph.get(target).map(|it| it.title.clone());
                let fallback = match title {
                    Some(title) => t!("Couldn't open {title}. Is its app still installed?", title = title),
                    None => t!("Couldn't open that. Is its app still installed?"),
                };
                sentence_or(&detail, &fallback)
            }
            "url" => sentence_or(&detail, &t!("Nothing on the TV can open that link. Install an app for it, then try again.")),
            "media" => sentence_or(&detail, &t!("The TV couldn't control what is playing. Try it from the TV.")),
            _ => sentence_or(&detail, &t!("The TV couldn't do that. Try it from the TV.")),
        },
        // A plugin's error is its own sentence, which may name a server by its address.
        CoreError::Plugin { detail } if reads_as_sentence(&detail) => detail,
        other => sentence_or(&other.to_string(), &t!("The TV couldn't do that. Try it from the TV.")),
    }
}

/// A plugin that would not install, in words. The plugin host and the installer word their own
/// failures, which pass as they are; anything else is for the log.
fn not_installed(e: String) -> String {
    if e.contains("signature") || e == lounge_plugins::PluginError::Signature.to_string() {
        tracing::warn!("companion: plugin install refused ({e})");
        return t!("That plugin's signature doesn't check out, so the TV won't install it. Get it again from its publisher.");
    }
    if reads_as_sentence(&e) {
        return e;
    }
    tracing::warn!("companion: plugin not installed ({e})");
    t!("That file isn't a Lounge plugin, or it was damaged on the way. Get it again, then install it.")
}

/// The calls a paired phone makes, as the server hands them to the core.
pub(crate) fn actions(inner: &Arc<Inner>) -> Arc<dyn CompanionActions> {
    Arc::new(CoreActions { inner: Arc::downgrade(inner) })
}

pub(crate) fn start(inner: &Arc<Inner>, port: u16) -> Result<(), String> {
    let mut slot = inner.companion.lock();
    if slot.as_ref().is_some_and(|c| port == 0 || c.port == port) {
        return Ok(());
    }
    *slot = None;
    let companion = lounge_companion::Companion::start(port, Path::new(&inner.config.data_dir), actions(inner)).map_err(|e| e.to_string())?;
    tracing::info!("companion listening on port {}", companion.port);
    *slot = Some(companion);
    Ok(())
}

pub(crate) fn status(inner: &Arc<Inner>) -> CompanionStatus {
    let slot = inner.companion.lock();
    match slot.as_ref() {
        Some(c) => CompanionStatus {
            running: true,
            url: lounge_companion::local_ip().map(|ip| format!("http://{ip}:{}", c.port)),
            port: c.port,
            paired: c.paired_devices() as u32,
            pairing: c.live_pairing(now_ms()).and_then(|info| match pictured(inner, info) {
                Ok(p) => Some(p),
                Err(e) => {
                    tracing::warn!("companion: the pairing QR code could not be drawn ({e})");
                    None
                }
            }),
        },
        None => CompanionStatus { running: false, url: None, port: 0, paired: 0, pairing: None },
    }
}

pub(crate) fn pairing(inner: &Arc<Inner>) -> Result<PairingInfo, String> {
    let slot = inner.companion.lock();
    let c = slot.as_ref().ok_or_else(|| t!("The phone companion is off. Turn it on, then try again."))?;
    let ip = lounge_companion::local_ip().ok_or_else(|| t!("The TV isn't on a network. Connect it to your Wi-Fi, then try again."))?;
    let base = format!("http://{ip}:{}", c.port);
    let info = c.new_pairing(&base, now_ms())?;
    pictured(inner, info)
}

/// A pairing with its QR picture on disk, drawn once per code. One live code at a time: earlier
/// codes' pictures go, so nothing can read a link off them.
fn pictured(inner: &Inner, info: lounge_companion::PairingInfo) -> Result<PairingInfo, String> {
    let dir = PathBuf::from(&inner.config.cache_dir).join("companion");
    let png = dir.join(format!("pair-{}-{}.png", info.code, info.expires_ms));
    if !png.exists() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("pair-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        lounge_companion::qr_png(&info.url, &png, 12).map_err(|e| e.to_string())?;
    }
    Ok(PairingInfo { code: info.code, url: info.url, qr_png_path: png.to_string_lossy().into_owned(), expires_ms: info.expires_ms })
}

fn named(r: crate::ItemRef) -> NamedRef {
    NamedRef { id: r.id, title: r.title, icon_path: r.icon_path }
}

fn layout_doc(inner: &Inner) -> LayoutDoc {
    let state = inner.state.lock();
    let graph = &state.graph;
    let l = &graph.layout;
    // The same rows the TV's own editor lists, in the same order and words.
    let available_rows = engine::row_infos(&state, &inner.config)
        .into_iter()
        .map(|r| RowRef { id: r.id, title: r.title, shown: r.shown, chosen: r.chosen, count: r.count, detail: r.detail })
        .collect();
    let apps = graph
        .all_apps()
        .into_iter()
        .filter_map(|it| {
            let package = it.package()?.to_string();
            let pinned = l.pinned_apps.contains(&package);
            Some(AppRef { package, title: it.title.clone(), icon_path: it.artwork.logo.clone(), pinned })
        })
        .collect();
    LayoutDoc {
        row_order: engine::effective_row_order(&state),
        available_rows,
        hidden: l.hidden.iter().cloned().collect(),
        pinned_apps: l.pinned_apps.clone(),
        stage_pins: l.stage_pins.clone(),
        enabled_channels: l.enabled_channels.iter().copied().collect(),
        row_visibility: l.row_visibility.clone(),
        apps,
        hidden_items: engine::hidden_items(&state).into_iter().map(named).collect(),
        stage_items: l.stage_pins.iter().map(|id| named(engine::item_ref(graph, id))).collect(),
        recent_apps: l.recent_apps,
        muted_providers: l.muted_providers.iter().cloned().collect(),
        continue_sources: engine::continue_sources(&state, &inner.plugins).into_iter().map(|s| SourceRef { id: s.id, title: s.title, icon_path: s.icon_path, count: s.count, shown: s.shown }).collect(),
        dismissed_notices: l.dismissed_notices.iter().filter(|id| !engine::is_tv_notice(id)).cloned().collect(),
        groups: l.groups.iter().map(|g| GroupRef { id: g.id.clone(), name: g.name.clone(), apps: g.apps.clone() }).collect(),
        renamed_apps: l.app_names.keys().filter_map(|p| graph.own_app_name(p).map(|own| (p.clone(), own.to_string()))).collect(),
    }
}

#[derive(Serialize, Deserialize)]
struct Backup {
    version: u32,
    layout: Layout,
    plugins: Vec<BackupPlugin>,
    /// The shell's own settings by name: the theme, the background and the like. A backup made
    /// before they were kept has none, and restoring it leaves them alone.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    preferences: BTreeMap<String, String>,
}

/// The most settings a backup may hand the shell, and the longest a name and a value may be.
/// A value can be a list of app names, so it has room for the longest the shell keeps.
const MAX_PREFERENCES: usize = 64;
const MAX_PREFERENCE_BYTES: usize = 64 * 1024;

#[derive(Serialize, Deserialize)]
struct BackupPlugin {
    id: String,
    enabled: bool,
    settings: Vec<(String, String)>,
}

impl CompanionActions for CoreActions {
    fn phone_view(&self, what: &str) -> Result<String, String> {
        self.inner()?.platform.phone_view(what.to_string()).map_err(|e| e.to_string())
    }

    fn phone_command(&self, command: &str) -> Result<(), String> {
        self.inner()?.platform.control(command.to_string()).map_err(|e| e.to_string())
    }

    fn alert(&self, alert: lounge_companion::Alert) -> Result<(), String> {
        let inner = self.inner()?;
        let said = serde_json::to_string(&alert).map_err(|e| e.to_string())?;
        // The shell words its own refusal, such as having no leave to draw over another app.
        inner.platform.control(format!("alert:{said}")).map_err(|e| e.to_string())
    }

    fn device_info(&self) -> DeviceInfo {
        let (name, model, tier) = match self.inner() {
            Ok(i) => (i.config.device_name.clone(), i.config.device_name.clone(), i.config.tier.letter().to_string()),
            Err(_) => ("TV".into(), String::new(), String::new()),
        };
        // Ask AI is no part of Kids mode, so a phone is not offered it there.
        let ask = self.inner().is_ok_and(|i| {
            let state = i.state.lock();
            !state.kids.on && crate::plugins::answerer(&state).is_some()
        });
        DeviceInfo { name, model, version: env!("CARGO_PKG_VERSION").to_string(), tier, lang: lounge_words::language(), ask }
    }

    /// The home without the screensaver's pictures, made once for each revision however many
    /// phones are sent it.
    fn snapshot_json(&self) -> String {
        let Ok(inner) = self.inner() else { return "null".to_string() };
        let snapshot = inner.snapshot.read();
        let mut kept = inner.snapshot_json.lock();
        if kept.1.is_empty() || kept.0 != snapshot.revision {
            let served = crate::HomeSnapshot { wallpapers: Vec::new(), ..snapshot.clone() };
            *kept = (snapshot.revision, serde_json::to_string(&served).unwrap_or_else(|_| "null".to_string()));
        }
        kept.1.clone()
    }

    fn perform(&self, action: &str) -> Result<Option<String>, String> {
        let inner = self.inner()?;
        engine::perform(&inner, action).map(|done| done.say).map_err(|e| failed_to(&inner, action, e))
    }

    fn perform_here(&self, action: &str) -> Result<Pressed, String> {
        let inner = self.inner()?;
        engine::perform_for(&inner, action, true).map(pressed).map_err(|e| failed_to(&inner, action, e))
    }

    fn sheet_json(&self, plugin: &str, id: &str) -> Result<String, String> {
        let inner = self.inner()?;
        let sheet = crate::PluginSheet::from(inner.plugins.read_sheet(plugin, id)?);
        let json = phone_sheet(&sheet).to_string();
        inner.plugins.note_phone_sheet(plugin, id, sheet);
        Ok(json)
    }

    fn sheet_press(&self, plugin: &str, sheet: &str, row: &str, which: &str) -> Result<Pressed, String> {
        let inner = self.inner()?;
        // The row is pressed as the phone was shown it; a TV that has since restarted reads it again.
        let shown = match inner.plugins.phone_sheet(plugin, sheet) {
            Some(shown) => shown,
            None => crate::PluginSheet::from(inner.plugins.read_sheet(plugin, sheet)?),
        };
        let action = row_action(&shown, row, which).ok_or_else(|| t!("That has changed since it was shown. Close this and open it again."))?;
        let link = lounge_graph::DeepLink::PluginResolve { plugin: plugin.to_string(), action };
        engine::dispatch_for(&inner, link, true).map(pressed).map_err(|e| failed_to(&inner, "press:", e))
    }

    fn live_picture(&self, plugin: &str, url: &str) -> Result<Vec<u8>, String> {
        let inner = self.inner()?;
        // Only an address a press handed out is fetched, never one the phone made up.
        inner.plugins.live_action(plugin, url).ok_or("not a picture that is being shown")?;
        inner.plugins.picture(plugin, url)
    }

    fn live_again(&self, plugin: &str, url: &str) -> Result<String, String> {
        engine::live_again(&*self.inner()?, plugin, url).map_err(|e| e.to_string())
    }

    fn live_on_tv(&self, plugin: &str, url: &str, title: &str) -> Result<(), String> {
        let inner = self.inner()?;
        let action = inner.plugins.live_action(plugin, url).ok_or_else(|| t!("The picture has no address now. Open it again."))?;
        let link = if action.is_empty() {
            lounge_graph::DeepLink::Control(worker::live_control(plugin, title, url))
        } else {
            lounge_graph::DeepLink::PluginResolve { plugin: plugin.to_string(), action }
        };
        engine::dispatch(&inner, link).map(|_| ()).map_err(|e| failed_to(&inner, "press:", e))
    }

    fn tv_controls_json(&self) -> Result<String, String> {
        let controls = self.inner()?.platform.tv_controls().map_err(|e| e.to_string())?;
        serde_json::to_string(&controls).map_err(|e| e.to_string())
    }

    fn tv_control(&self, id: &str) -> Result<(), String> {
        self.inner()?.platform.run_tv_control(id.to_string()).map_err(|e| e.to_string())
    }

    fn launch(&self, package: &str) -> Result<(), String> {
        let launched = self.inner()?.platform.launch_app(package.to_string(), String::new());
        launched.map_err(|e| sentence_or(&e.to_string(), &t!("The TV couldn't open that app. Is it still installed?")))
    }

    fn send_key(&self, key: &str) -> Result<(), String> {
        self.inner()?.platform.send_key(key.to_string()).map_err(|e| sentence_or(&e.to_string(), &t!("The TV didn't take that key. Try again.")))
    }

    fn type_text(&self, text: &str) -> Result<(), String> {
        self.inner()?.platform.type_text(text.to_string()).map_err(|e| sentence_or(&e.to_string(), &t!("The TV didn't take the text. Try again.")))
    }

    fn ask(&self, question: &str) -> Result<(), String> {
        let inner = self.inner()?;
        let question = question.split_whitespace().collect::<Vec<_>>().join(" ");
        if question.is_empty() {
            return Err(t!("Type a question first."));
        }
        {
            let state = inner.state.lock();
            if state.kids.on {
                return Err(t!("That isn't part of Kids mode."));
            }
            if crate::plugins::answerer(&state).is_none() {
                return Err(t!("Ask AI is off on the TV. Turn it on there in Settings, under Ask AI."));
            }
        }
        let in_front = bring_forward(&inner);
        let question: String = question.chars().take(ASK_CHARS).collect();
        inner.platform.control(format!("ask:{question}")).map_err(|e| sentence_or(&e.to_string(), &t!("The TV couldn't take the question. Try again.")))?;
        if in_front {
            Ok(())
        } else {
            Err(t!("The answer is in Lounge, but another app is still in front on the TV. Press Home to see it."))
        }
    }

    fn tell(&self) -> String {
        let Ok(inner) = self.inner() else { return "{}".into() };
        serde_json::json!({ "address": inner.tell.address(), "events": crate::tell::EVENTS, "last": inner.tell.last() }).to_string()
    }

    fn set_tell(&self, address: Option<String>) -> Result<String, String> {
        let inner = self.inner()?;
        inner.tell.set_address(&inner.state.lock().store, address.as_deref())?;
        Ok(self.tell())
    }

    fn test_tell(&self) -> Result<(), String> {
        let sent = self.inner()?.tell.test();
        match sent.problem {
            Some(problem) => Err(problem),
            None => Ok(()),
        }
    }

    fn kids(&self) -> String {
        let Ok(inner) = self.inner() else { return "{}".into() };
        let clock = crate::kids::Clock::of(&inner);
        let mut state = inner.state.lock();
        crate::kids::account(&mut state, &clock);
        let mut said = serde_json::to_value(crate::kids::status(&state, &clock)).unwrap_or_default();
        // The home a phone sees in Kids mode has only the allowed apps, so the whole list goes here.
        let installed: Vec<serde_json::Value> = state
            .graph
            .every_app()
            .iter()
            .filter_map(|app| app.package().map(|package| serde_json::json!({ "package": package, "title": app.title })))
            .collect();
        if let Some(map) = said.as_object_mut() {
            map.insert("installed".into(), installed.into());
            // So the phone writes times as the TV's clock shows them.
            map.insert("clock24h".into(), state.clock_24h.into());
        }
        said.to_string()
    }

    fn set_kids(&self, change: lounge_companion::KidsChange) -> Result<String, String> {
        let inner = self.inner()?;
        let clock = crate::kids::Clock::of(&inner);
        {
            let mut state = inner.state.lock();
            if let Some(apps) = change.apps {
                let mut kept: Vec<String> = Vec::new();
                for package in apps {
                    if !package.is_empty() && package.len() <= 255 && !kept.contains(&package) {
                        kept.push(package);
                    }
                }
                state.graph.layout.kids_apps = kept;
                let layout = state.graph.layout.clone();
                state.store.save_layout(&layout).map_err(|e| {
                    tracing::warn!("companion: the apps of Kids mode were not kept ({e})");
                    tr(NOT_SAVED)
                })?;
            }
            if let Some(code) = change.code.as_deref() {
                crate::kids::set_code(&mut state, code)?;
            }
            if change.cancel_reset {
                crate::kids::cancel_reset(&mut state);
            }
            if let Some(minutes) = change.daily_minutes {
                crate::kids::set_daily(&mut state, Some(minutes), &clock)?;
            }
            if let Some(bedtime) = change.bedtime {
                let bedtime = bedtime.map(|b| crate::KidsBedtime { from_minute: b.from_minute, to_minute: b.to_minute });
                crate::kids::set_bedtime(&mut state, bedtime, &clock)?;
            }
            match change.on {
                Some(true) => crate::kids::start(&mut state, &clock)?,
                Some(false) => crate::kids::end(&mut state),
                None => {}
            }
            if let Some(minutes) = change.more_minutes {
                crate::kids::more_time(&mut state, minutes, &clock)?;
            }
        }
        inner.enqueue_job(worker::Job::Rebuild);
        Ok(self.kids())
    }

    fn search(&self, query: &str) -> Result<(), String> {
        let inner = self.inner()?;
        let in_front = bring_forward(&inner);
        inner.platform.control(format!("search:{query}")).map_err(|e| sentence_or(&e.to_string(), &t!("The TV couldn't start the search. Try again.")))?;
        if in_front {
            Ok(())
        } else {
            Err(t!("The search is open in Lounge, but another app is still in front on the TV. Press Home to see it."))
        }
    }

    fn layout(&self) -> LayoutDoc {
        self.inner().map(|i| layout_doc(&i)).unwrap_or_default()
    }

    fn set_layout(&self, patch: LayoutPatch) -> Result<LayoutDoc, String> {
        let inner = self.inner()?;
        if patch.hidden.is_some() {
            return Err(t!("This page is out of date. Reload it on this phone, then try again."));
        }
        let changed = {
            let mut state = inner.state.lock();
            let hidden_before = plugins::hidden_rows_of_all(&state);
            // Changed on a copy, so a layout that fails to save never takes effect.
            let mut layout = state.graph.layout.clone();
            if let Some(order) = patch.row_order {
                layout.row_order = order;
            }
            // A plugin is told what this patch hides and shows. An id named both ways asks for nothing,
            // and a plugin's item is hidden only while the home holds it, so none hears of a made-up one.
            let (hide, show) = (patch.hide.unwrap_or_default(), patch.show.unwrap_or_default());
            let listed = |id: &String| !id.starts_with("plugin:") || state.graph.get(id).is_some();
            let hid: Vec<String> = hide.iter().filter(|id| !show.contains(id) && listed(id)).filter(|id| layout.hidden.insert((*id).clone())).cloned().collect();
            let showed: Vec<String> = show.iter().filter(|id| !hide.contains(id)).filter(|id| layout.hidden.remove(*id)).cloned().collect();
            if let Some(pins) = patch.pinned_apps {
                layout.pinned_apps = pins;
            }
            if let Some(pins) = patch.stage_pins {
                layout.stage_pins = pins;
            }
            if let Some(channels) = patch.enabled_channels {
                layout.enabled_channels = channels.into_iter().collect();
            }
            if let Some(visibility) = patch.row_visibility {
                layout.row_visibility = visibility;
            }
            if let Some(count) = patch.recent_apps {
                layout.recent_apps = count.min(60);
            }
            if let Some(muted) = patch.muted_providers {
                layout.muted_providers = muted.into_iter().collect();
            }
            if let Some(dismissed) = patch.dismissed_notices {
                layout.dismissed_notices = engine::merged_dismissals(&state, dismissed);
                // Dismissing the offer of Lite mode is its answer, kept apart from the layout so a reset keeps it.
                if layout.dismissed_notices.contains(engine::NOTICE_LITE) && !state.graph.layout.dismissed_notices.contains(engine::NOTICE_LITE) {
                    engine::answer_lite_offer(&mut state);
                }
            }
            for g in patch.new_groups.unwrap_or_default() {
                if !layout.groups.iter().any(|known| known.id == g.id) {
                    layout.groups.push(lounge_graph::AppGroup { id: g.id, name: g.name, apps: g.apps });
                }
            }
            for g in patch.groups.unwrap_or_default() {
                if let Some(known) = layout.groups.iter_mut().find(|known| known.id == g.id) {
                    // A name that would not be kept leaves the group its old one.
                    if !lounge_graph::AppGroup::tidy_name(&g.name).is_empty() {
                        known.name = g.name;
                    }
                    known.apps = g.apps;
                }
            }
            if let Some(gone) = patch.deleted_groups {
                layout.groups.retain(|g| !gone.contains(&g.id));
            }
            if let Some(names) = patch.app_names {
                for (package, name) in names {
                    let name = lounge_graph::Layout::tidy_app_name(&name);
                    if name.is_empty() {
                        layout.app_names.remove(&package);
                    } else if package.len() <= 255 {
                        layout.app_names.insert(package, name);
                    }
                }
            }
            layout.normalise();
            state.store.save_layout(&layout).map_err(|e| {
                tracing::warn!("companion: layout not saved ({e})");
                tr(NOT_SAVED)
            })?;
            let new_channels = layout.enabled_channels.difference(&state.graph.layout.enabled_channels).next().is_some();
            state.graph.layout = layout;
            state.graph.name_apps();
            // A plugin hears of what the phone hid or showed, as it would from the TV.
            hid.iter().for_each(|id| plugins::tell(&inner, &state, id, lounge_plugin_api::Deed::Hidden));
            showed.iter().for_each(|id| plugins::tell(&inner, &state, id, lounge_plugin_api::Deed::Shown));
            if new_channels {
                worker::want_program_art(&inner, &mut state);
            }
            plugins::hidden_rows_changed(&state, &hidden_before)
        };
        for plugin in changed {
            inner.plugins.rows_hidden_or_shown(&plugin);
        }
        inner.enqueue_job(worker::Job::Rebuild);
        Ok(layout_doc(&inner))
    }

    fn plugins_json(&self) -> String {
        self.inner().ok().and_then(|i| serde_json::to_string(&i.plugins_info()).ok()).unwrap_or_else(|| "[]".into())
    }

    fn install_plugin(&self, path: &Path) -> Result<String, String> {
        let info = self.inner()?.plugin_install(path, false).map_err(not_installed)?;
        serde_json::to_string(&info).map_err(|e| e.to_string())
    }

    fn plugin_command(&self, id: &str, command: &str) -> Result<(), String> {
        let inner = self.inner()?;
        match command {
            "enable" => inner.plugin_switch(id, true),
            "disable" => inner.plugin_switch(id, false),
            "refresh" => {
                if !inner.state.lock().plugins.iter().any(|p| p.id == id) {
                    return Err(t!("That plugin isn't installed any more."));
                }
                inner.plugins.refresh_now(id);
            }
            // Neither says anything when the plugin has since stopped asking.
            "new-code" => {
                inner.plugins.new_code(id);
            }
            "watch" => inner.plugins.keep_watching(id),
            "remove" => inner.plugin_remove(id).map_err(|e| sentence_or(&e, &t!("The TV couldn't remove that plugin. Try again.")))?,
            other => {
                tracing::warn!("companion: unknown plugin command {other}");
                return Err(t!("Lounge on the TV doesn't know that command. Update Lounge, then try again."));
            }
        }
        Ok(())
    }

    fn set_plugin_setting(&self, id: &str, key: &str, value: Option<String>) -> Result<(), String> {
        self.inner()?.plugin_set_setting(id, key, value)
    }

    fn plugin_log(&self, id: &str) -> Vec<String> {
        self.inner().map(|i| i.plugins.logs(id)).unwrap_or_default()
    }

    /// Only a plugin that is asking for a sign-in is handed one, and only at the address it was
    /// given, so the page cannot be used to write into a plugin or to finish a sign-in for it.
    fn signed_in(&self, plugin: &str, key: &str, query: &str) -> Result<String, String> {
        const NOT_WAITING: &str = mark!("Nothing on the TV is waiting for this sign-in. Start it again from the plugin's page on the TV.");
        let inner = self.inner()?;
        let name = inner.state.lock().plugins.iter().find(|p| p.id == plugin && p.enabled).map(|p| p.manifest.name.clone());
        let Some(name) = name else { return Err(tr(NOT_WAITING)) };
        if query.is_empty() || !inner.plugins.asking(plugin) || !inner.plugins.landing_is(plugin, key) {
            return Err(tr(NOT_WAITING));
        }
        let kept = crate::plugins::clip_bytes(query, lounge_plugin_api::MAX_CALLBACK_BYTES);
        let stored = inner.state.lock().store.plugin_kv_set(plugin, lounge_plugin_api::CALLBACK_KEY, kept.as_bytes(), lounge_plugins::host::Limits::default().kv_keys);
        if !matches!(stored, Ok(true)) {
            tracing::warn!("companion: the sign-in for {plugin} could not be kept");
            return Err(t!("The TV couldn't keep the sign-in. Free some space on the TV, then start it again."));
        }
        inner.plugins.forget_landing(plugin);
        inner.plugins.refresh_now(plugin);
        Ok(name)
    }

    fn diagnostics_json(&self) -> String {
        let Ok(inner) = self.inner() else { return "{}".into() };
        let state = inner.state.lock();
        serde_json::json!({
            "items": state.graph.len(),
            "revision": state.revision,
            "ffiCalls": inner.ffi_calls.load(std::sync::atomic::Ordering::Relaxed),
            "lastBuildMs": inner.last_build_micros.load(std::sync::atomic::Ordering::Relaxed) / 1000,
            "lastIngestMs": inner.last_ingest_ms.load(std::sync::atomic::Ordering::Relaxed),
            "databaseBytes": state.store.db_bytes(),
            "queueDepth": inner.queue_depth.load(std::sync::atomic::Ordering::Relaxed),
            "plugins": state.plugins.len(),
            "pluginsEnabled": state.plugins.iter().filter(|p| p.enabled).count(),
            "uptimeMs": now_ms() - inner.started_ms,
            "tier": format!("{:?}", inner.config.tier),
        })
        .to_string()
    }

    fn export_json(&self) -> String {
        let Ok(inner) = self.inner() else { return "{}".into() };
        // Asked for before the state is locked: the shell answers in its own time.
        let preferences = inner.platform.preferences().unwrap_or_else(|e| {
            tracing::warn!("companion: the TV's own settings are left out of the backup ({e})");
            Default::default()
        });
        let state = inner.state.lock();
        let plugins = state
            .plugins
            .iter()
            .map(|p| BackupPlugin {
                id: p.id.clone(),
                enabled: p.enabled,
                settings: state
                    .store
                    .plugin_settings(&p.id)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|(k, _)| !p.manifest.settings.iter().any(|s| &s.key == k && s.kind.is_secret()))
                    .collect(),
            })
            .collect();
        // This TV's own notices are no other TV's business, and a dismissal carried back would hide a new one.
        let mut layout = state.graph.layout.clone();
        layout.dismissed_notices.retain(|id| !engine::is_tv_notice(id));
        let backup = Backup { version: 1, layout, plugins, preferences: preferences.into_iter().collect() };
        serde_json::to_string_pretty(&backup).unwrap_or_else(|_| "{}".into())
    }

    fn import_json(&self, json: &str) -> Result<(), String> {
        let backup: Backup = serde_json::from_str(json).map_err(|e| {
            tracing::warn!("companion: not a backup ({e})");
            tr(NOT_A_BACKUP)
        })?;
        if backup.version != 1 {
            return Err(t!("That backup comes from a newer Lounge. Update Lounge on the TV, then restore it."));
        }
        let inner = self.inner()?;
        let mut layout = backup.layout.clone();
        layout.normalise();
        let changed = {
            let mut state = inner.state.lock();
            let hidden_before = plugins::hidden_rows_of_all(&state);
            let from_backup = std::mem::take(&mut layout.dismissed_notices);
            layout.dismissed_notices = engine::merged_dismissals(&state, from_backup.into_iter().filter(|id| !engine::is_tv_notice(id)));
            // The TV's own setting says this, and tells the core again if the restore changes it.
            layout.tv_controls_off = state.graph.layout.tv_controls_off;
            state.store.save_layout(&layout).map_err(|e| {
                tracing::warn!("companion: restored layout not saved ({e})");
                tr(NOT_SAVED)
            })?;
            state.graph.layout = layout;
            state.graph.name_apps();
            // Only settings an installed plugin declares, and never a secret, which no backup
            // carries; each goes through the rule that keeps passwords with their server.
            for p in &backup.plugins {
                let Some(manifest) = state.plugins.iter().find(|e| e.id == p.id).map(|e| e.manifest.clone()) else { continue };
                for (k, v) in &p.settings {
                    if manifest.settings.iter().any(|s| &s.key == k && !s.kind.is_secret()) {
                        plugins::store_setting(&state.store, &manifest, &p.id, k, Some(v));
                    }
                }
            }
            plugins::hidden_rows_changed(&state, &hidden_before)
        };
        for plugin in changed {
            inner.plugins.rows_hidden_or_shown(&plugin);
        }
        for p in &backup.plugins {
            // One whose update asks to reach more stays off until the person allows that.
            let may = {
                let state = inner.state.lock();
                state.plugins.iter().any(|e| e.id == p.id) && !(p.enabled && !plugins::held_back(&state.store, &p.id).is_empty())
            };
            if may {
                inner.plugin_set_enabled(&p.id, p.enabled);
            }
        }
        inner.enqueue_job(worker::Job::Rebuild);
        // The shell knows its own settings and takes only the names and values it recognises.
        let preferences: std::collections::HashMap<String, String> = backup
            .preferences
            .into_iter()
            .filter(|(name, value)| name.len() <= MAX_PREFERENCE_BYTES && value.len() <= MAX_PREFERENCE_BYTES)
            .take(MAX_PREFERENCES)
            .collect();
        if !preferences.is_empty() {
            inner.platform.restore_preferences(preferences).map_err(|e| {
                tracing::warn!("companion: restored settings not saved ({e})");
                t!("The layout is restored, but the TV couldn't save its look and sound settings. Check it has free space, then restore again.")
            })?;
        }
        Ok(())
    }

    fn is_plugin_icon(&self, file: &Path) -> bool {
        let Ok(inner) = self.inner() else { return false };
        let installed: Vec<String> = inner.state.lock().plugins.iter().map(|p| p.id.clone()).collect();
        installed.iter().filter_map(|id| inner.plugins.icon_path(id)).any(|icon| std::fs::canonicalize(icon).is_ok_and(|icon| icon == file))
    }

    fn art_roots(&self) -> Vec<PathBuf> {
        let Ok(inner) = self.inner() else { return Vec::new() };
        let cache = PathBuf::from(&inner.config.cache_dir);
        ["art", "plugin-art", "tvart", "banners", "sessions"].iter().map(|d| cache.join(d)).collect()
    }

    fn temp_dir(&self) -> PathBuf {
        self.inner().map(|i| PathBuf::from(&i.config.cache_dir).join("companion-tmp")).unwrap_or_default()
    }

    fn download(&self, url: &str, into: &Path) -> Result<(), String> {
        let dir = into.parent().ok_or("bad path")?;
        // A bundle the person linked from the phone may come from the internet or the home
        // network, but the link must not reach the TV's own services.
        let reach = Reach { whole_home: true, ..Reach::default() };
        let fetched = Fetcher::guarded(reach).download(url, dir, 16 * 1024 * 1024, std::time::Duration::from_secs(20), &|_| true).map_err(|e| {
            let e = e.to_string();
            tracing::warn!("companion: plugin download failed ({e})");
            if e.contains("this device") {
                t!("That link leads back to the TV itself. Use a link to the plugin on the internet or another device.")
            } else {
                t!("The TV couldn't download that link. Check the address, then try again.")
            }
        })?;
        std::fs::rename(&fetched.path, into).map_err(|e| {
            tracing::warn!("companion: downloaded plugin not kept ({e})");
            tr(NOT_SAVED)
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;
