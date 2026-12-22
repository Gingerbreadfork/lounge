//! Backups of how the TV is set up: the file a phone downloads and restores, the few Lounge keeps
//! by itself before each update, and the notice that offers one after settings were lost.

use crate::{engine, now_ms, plugins, worker, Inner, State};
use lounge_graph::Layout;
use lounge_store::LOST_AT;
use lounge_words::{mark, t, tr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(PartialEq, Serialize, Deserialize)]
struct Backup {
    version: u32,
    layout: Layout,
    plugins: Vec<BackupPlugin>,
    /// The shell's own settings by name: the theme, the background and the like. A backup made
    /// before they were kept has none, and restoring it leaves them alone.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    preferences: BTreeMap<String, String>,
}

#[derive(PartialEq, Serialize, Deserialize)]
struct BackupPlugin {
    id: String,
    enabled: bool,
    settings: Vec<(String, String)>,
}

impl Backup {
    /// Whether the person has set anything up that a backup would bring back.
    fn worth_keeping(&self) -> bool {
        let untouched = Layout { dismissed_notices: self.layout.dismissed_notices.clone(), tv_controls_off: self.layout.tv_controls_off, ..Layout::default() };
        self.layout != untouched || self.plugins.iter().any(|p| p.enabled || !p.settings.is_empty())
    }
}

/// The most settings a backup may hand the shell, and the longest a name and a value may be.
/// A value can be a list of app names, so it has room for the longest the shell keeps.
const MAX_PREFERENCES: usize = 64;
pub(crate) const MAX_PREFERENCE_BYTES: usize = 64 * 1024;

const NOT_SAVED: &str = mark!("The TV couldn't save that. Check it has free space, then try again.");
// Translators: "Download backup" is a button in the phone app.
const NOT_A_BACKUP: &str = mark!("That file isn't a Lounge backup. Choose a file that Download backup saved.");

/// How the TV is set up now, and whether all of it could be read. It holds no secrets.
fn now(inner: &Inner) -> (Backup, bool) {
    let mut whole = true;
    // Asked for before the state is locked: the shell answers in its own time.
    let preferences = inner.platform.preferences().unwrap_or_else(|e| {
        tracing::warn!("backup: the TV's own settings are left out ({e})");
        whole = false;
        Default::default()
    });
    let state = inner.state.lock();
    let plugins = state
        .plugins
        .iter()
        .map(|p| BackupPlugin {
            id: p.id.clone(),
            enabled: p.enabled,
            // Only what the plugin declares as a setting, and never a secret.
            settings: state
                .store
                .plugin_settings(&p.id)
                .unwrap_or_else(|e| {
                    tracing::warn!("backup: the settings of {} are left out ({e})", p.id);
                    whole = false;
                    Vec::new()
                })
                .into_iter()
                .filter(|(k, _)| p.manifest.settings.iter().any(|s| &s.key == k && !s.kind.is_secret()))
                .collect(),
        })
        .collect();
    // This TV's own notices are no other TV's business, and a dismissal carried back would hide a new one.
    let mut layout = state.graph.layout.clone();
    layout.dismissed_notices.retain(|id| !engine::is_tv_notice(id));
    (Backup { version: 1, layout, plugins, preferences: preferences.into_iter().collect() }, whole)
}

pub(crate) fn export(inner: &Inner) -> String {
    serde_json::to_string_pretty(&now(inner).0).unwrap_or_else(|_| "{}".into())
}

/// Puts a backup's layout and settings in place of the TV's. An error is a sentence.
pub(crate) fn import(inner: &Inner, json: &str) -> Result<(), String> {
    let backup: Backup = serde_json::from_str(json).map_err(|e| {
        tracing::warn!("restore: not a backup ({e})");
        tr(NOT_A_BACKUP)
    })?;
    if backup.version != 1 {
        return Err(t!("That backup comes from a newer Lounge. Update Lounge on the TV, then restore it."));
    }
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
            tracing::warn!("restore: layout not saved ({e})");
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
        // What was lost is answered by whatever backup the person chose, once it found the plugins.
        if state.damage.is_some_and(|d| d.ready) {
            put_right(&mut state);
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
            tracing::warn!("restore: settings not saved ({e})");
            t!("The layout is restored, but the TV couldn't save its look and sound settings. Check it has free space, then restore again.")
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The backups Lounge keeps by itself
// ---------------------------------------------------------------------------

/// How many backups are kept on the TV. The oldest goes as a new one comes.
const KEPT: usize = 3;

fn dir(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("backups")
}

/// When each backup kept under `data_dir` was made, newest first.
fn kept_in(data_dir: &str) -> Vec<i64> {
    let mut made: Vec<i64> = std::fs::read_dir(dir(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json")?.parse().ok())
        .collect();
    made.sort_unstable_by(|a, b| b.cmp(a));
    made
}

pub(crate) fn kept(inner: &Inner) -> Vec<i64> {
    kept_in(&inner.config.data_dir)
}

fn read_kept(inner: &Inner, at_ms: i64) -> std::io::Result<String> {
    std::fs::read_to_string(dir(&inner.config.data_dir).join(format!("{at_ms}.json")))
}

/// Keeps a backup of how the TV is set up now, unless nothing was set up or the newest one kept
/// already says the same. One that would lack what was lost or cannot be read is not kept, as it
/// would push out a good one.
pub(crate) fn keep(inner: &Inner) {
    if pending(&inner.state.lock()) {
        return;
    }
    let (backup, whole) = now(inner);
    if !whole {
        return;
    }
    let kept = kept(inner);
    let newest = kept.first().and_then(|&at| serde_json::from_str::<Backup>(&read_kept(inner, at).ok()?).ok());
    if !backup.worth_keeping() || newest.is_some_and(|newest| newest == backup) {
        return;
    }
    let dir = dir(&inner.config.data_dir);
    // Later than the newest even when the TV's clock was put back, so the order holds.
    let at = kept.first().map_or(now_ms(), |&newest| now_ms().max(newest + 1));
    let written = std::fs::create_dir_all(&dir).and_then(|()| {
        let half = dir.join("new");
        std::fs::write(&half, serde_json::to_vec_pretty(&backup)?)?;
        std::fs::File::open(&half)?.sync_all()?;
        std::fs::rename(&half, dir.join(format!("{at}.json")))
    });
    if let Err(e) = written {
        tracing::warn!("no backup kept: {e}");
        return;
    }
    for old in kept.iter().skip(KEPT - 1) {
        let _ = std::fs::remove_file(dir.join(format!("{old}.json")));
    }
}

/// Restores the backup kept at `at_ms`, keeping one of how things stand first.
pub(crate) fn restore_kept(inner: &Inner, at_ms: i64) -> Result<(), String> {
    // Read before the present state is kept, which can push this one out.
    let json = read_kept(inner, at_ms).map_err(|e| {
        tracing::warn!("kept backup not read: {e}");
        t!("The TV doesn't have that backup any more. Choose another one.")
    })?;
    keep(inner);
    import(inner, &json)
}

// ---------------------------------------------------------------------------
// Settings lost with a damaged database
// ---------------------------------------------------------------------------

/// Settings the person chose that were lost with a damaged database.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Damage {
    at_ms: i64,
    /// Whether there was a backup to offer.
    backup: bool,
    /// Whether the plugins that come with Lounge are back, so a restore finds them.
    ready: bool,
}

/// What `store` notes as lost and not yet answered, or what `lost` says was lost just now.
pub(crate) fn damage(store: &lounge_store::Store, data_dir: &str, lost: bool) -> Option<Damage> {
    let at_ms = if lost {
        let at = now_ms();
        if let Err(e) = store.set_meta(LOST_AT, &at.to_string()) {
            tracing::warn!("the loss of settings was not noted: {e}");
        }
        at
    } else {
        store.meta(LOST_AT).ok()??.parse().ok()?
    };
    Some(Damage { at_ms, backup: !kept_in(data_dir).is_empty(), ready: false })
}

/// Whether a database that is not there yet had settings once, as a backup shows.
pub(crate) fn had_settings(data_dir: &str) -> bool {
    !kept_in(data_dir).is_empty()
}

fn notice_id(damage: &Damage) -> String {
    format!("{NOTICE}{}", damage.at_ms)
}

/// How the id of the notice of lost settings begins.
pub(crate) const NOTICE: &str = "notice:damage:";

/// Whether settings were lost and the person has not answered the notice of it.
pub(crate) fn pending(state: &State) -> bool {
    state.damage.is_some_and(|d| !state.graph.layout.dismissed_notices.contains(&notice_id(&d)))
}

/// The id of the notice of lost settings, while there is one to show.
pub(crate) fn shown_notice(state: &State) -> Option<String> {
    state.damage.filter(|d| d.ready).map(|d| notice_id(&d))
}

/// Notes that the plugins that come with Lounge are in place, so a restore finds them.
pub(crate) fn plugins_ready(state: &mut State) -> bool {
    match &mut state.damage {
        Some(damage) if !damage.ready => {
            damage.ready = true;
            true
        }
        _ => false,
    }
}

/// Takes the notice of lost settings down for good.
pub(crate) fn put_right(state: &mut State) {
    if state.damage.take().is_some()
        && let Err(e) = state.store.set_meta(LOST_AT, "")
    {
        tracing::warn!("the answer to the loss of settings was not saved: {e}");
    }
}

/// The notice's title, the line under it and what a press does.
pub(crate) fn notice_words(state: &State) -> Option<(String, String, &'static str)> {
    let damage = state.damage.filter(|_| pending(state))?;
    // Translators: the title of a tile with room for about 265 pixels: the TV's storage was damaged and some of what the person set up is gone.
    let title = t!("Some settings were lost");
    Some(if damage.backup {
        // Translators: under that title; the press puts the newest backup back.
        (title, t!("Press to restore the last backup"), "damage:restore")
    } else {
        // Translators: under that title, when there is no backup; the press opens the list of plugins.
        (title, t!("Press to check your plugins"), "damage:plugins")
    })
}

/// Does what a press of the notice says, and gives back what to tell the person.
pub(crate) fn answer(inner: &Inner, choice: &str) -> Result<Option<String>, String> {
    if choice == "restore" {
        let reads = |&at: &i64| read_kept(inner, at).is_ok_and(|json| serde_json::from_str::<Backup>(&json).is_ok());
        let newest = kept(inner).into_iter().find(reads).ok_or_else(|| t!("The TV doesn't have that backup any more. Choose another one."))?;
        restore_kept(inner, newest)?;
        return Ok(Some(t!("Restored. Plugins may ask you to sign in again.")));
    }
    put_right(&mut inner.state.lock());
    inner.enqueue_job(worker::Job::Rebuild);
    inner.platform.control("plugins".into()).map_err(|e| e.to_string())?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::tests::{test_config, Quiet};
    use crate::{Core, HomeSnapshot, LayoutCommand};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    const PLUGIN: &str = "tv.example.films";

    fn open(dir: &Path) -> Arc<Core> {
        Core::open(test_config(dir), Arc::new(Quiet)).unwrap()
    }

    /// A plugin with a setting, a password and something it never declared.
    fn put_plugin(core: &Core) {
        let manifest = serde_json::json!({ "id": PLUGIN, "name": "Films", "version": "1", "settings": [
            { "key": "server", "label": "Server", "kind": "text" },
            { "key": "password", "label": "Password", "kind": "password" },
        ] });
        let mut state = core.inner.state.lock();
        let row = lounge_store::PluginRow { id: PLUGIN.into(), manifest_json: manifest.to_string(), publisher: String::new(), enabled: false, built_in: true, installed_ms: 0, last_refresh_ms: None, last_error: None, last_success_ms: None };
        state.store.plugin_upsert(&row).unwrap();
        state.plugins = plugins::entries_from_rows(&state.store.plugins().unwrap());
    }

    fn put_settings(core: &Core) {
        let state = core.inner.state.lock();
        for (key, value) in [("server", "http://nas:8096"), ("password", "hunter2"), ("old_token", "abc")] {
            state.store.plugin_setting_set(PLUGIN, key, Some(value)).unwrap();
        }
    }

    fn setting(core: &Core, key: &str) -> Option<String> {
        core.inner.state.lock().store.plugin_setting(PLUGIN, key).unwrap()
    }

    fn pin(core: &Core, package: &str) {
        core.command(LayoutCommand::PinApp { package: package.into() });
        wait(core, |c| c.inner.state.lock().graph.layout.pinned_apps.iter().any(|p| p == package));
    }

    fn wait(core: &Core, done: impl Fn(&Core) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(core) {
            assert!(Instant::now() < deadline, "it never happened");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn notice(s: &HomeSnapshot) -> Option<(String, String)> {
        s.rows.iter().find(|r| r.id.starts_with(NOTICE)).map(|r| (r.tiles[0].subtitle.clone().unwrap(), r.tiles[0].action.clone()))
    }

    /// Another TV's folder holding the database and the backups of the one in `dir`, whose core
    /// keeps its own files open.
    fn copied(dir: &Path) -> tempfile::TempDir {
        let to = tempfile::tempdir().unwrap();
        let (from, data) = (dir.join("data"), to.path().join("data"));
        std::fs::create_dir_all(data.join("backups")).unwrap();
        let db = rusqlite::Connection::open(from.join(crate::DB_FILE)).unwrap();
        db.execute("VACUUM INTO ?1", [data.join(crate::DB_FILE).to_str().unwrap()]).unwrap();
        for at in kept_in(from.to_str().unwrap()) {
            std::fs::copy(from.join(format!("backups/{at}.json")), data.join(format!("backups/{at}.json"))).unwrap();
        }
        to
    }

    /// Spoils the page a table of the database starts on.
    fn spoil(dir: &Path, table: &str) {
        let path = dir.join("data").join(crate::DB_FILE);
        let page = rusqlite::Connection::open(&path).unwrap().query_row("SELECT rootpage FROM sqlite_master WHERE name = ?1", [table], |r| r.get::<_, i64>(0)).unwrap() as usize - 1;
        let mut bytes = std::fs::read(&path).unwrap();
        let size = u16::from_be_bytes([bytes[16], bytes[17]]) as usize;
        bytes[page * size..(page + 1) * size].fill(0x5a);
        std::fs::write(&path, bytes).unwrap();
    }

    /// Leaves the database as the power going in the middle of a repair does: rebuilt, and not yet in its place.
    fn half_repaired(dir: &Path) {
        let path = dir.join("data").join(crate::DB_FILE);
        lounge_store::Store::rebuild(&path).unwrap();
        std::fs::rename(&path, path.with_extension("rebuilt")).unwrap();
    }

    #[test]
    fn a_repair_cut_short_tells_of_lost_settings_only_when_some_were() {
        for table in ["items", "layout"] {
            let dir = tempfile::tempdir().unwrap();
            let core = open(dir.path());
            pin(&core, "tv.a");
            core.keep_backup();
            let dir = copied(dir.path());
            spoil(dir.path(), table);
            half_repaired(dir.path());

            let core = open(dir.path());
            let lost = table == "layout";
            assert_eq!(core.settings_lost(), lost, "{table}");
            assert_eq!(core.inner.state.lock().graph.layout.pinned_apps.is_empty(), lost, "{table}");
        }
    }

    #[test]
    fn a_backup_is_kept_only_when_there_is_something_new_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        core.keep_backup();
        put_plugin(&core);
        core.keep_backup();
        assert!(kept(&core.inner).is_empty(), "nothing was set up yet");
        for (n, app) in ["tv.a", "tv.b", "tv.c", "tv.d"].into_iter().enumerate() {
            pin(&core, app);
            core.keep_backup();
            core.keep_backup();
            assert_eq!(kept(&core.inner).len(), (n + 1).min(KEPT));
        }
        let made = kept(&core.inner);
        assert!(made.windows(2).all(|w| w[0] > w[1]), "{made:?}");
        assert!(read_kept(&core.inner, made[0]).unwrap().contains("tv.d") && !read_kept(&core.inner, made[2]).unwrap().contains("tv.c"));
    }

    #[test]
    fn a_kept_backup_holds_no_password_and_brings_the_layout_back() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        put_plugin(&core);
        put_settings(&core);
        pin(&core, "tv.a");
        core.keep_backup();
        let first = kept(&core.inner)[0];
        let json = read_kept(&core.inner, first).unwrap();
        assert!(json.contains("nas:8096") && !json.contains("hunter2") && !json.contains("old_token"), "{json}");

        pin(&core, "tv.b");
        restore_kept(&core.inner, first).unwrap();
        assert_eq!(core.inner.state.lock().graph.layout.pinned_apps, ["tv.a"]);
        // How things stood before the restore is kept as well, so it can be undone.
        let made = kept(&core.inner);
        assert_eq!(made.len(), 2);
        restore_kept(&core.inner, made[0]).unwrap();
        assert_eq!(core.inner.state.lock().graph.layout.pinned_apps, ["tv.a", "tv.b"]);
        assert!(restore_kept(&core.inner, 5).unwrap_err().contains("doesn't have that backup"));
    }

    #[test]
    fn lost_settings_are_told_of_and_a_press_brings_the_last_backup_back() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        put_plugin(&core);
        put_settings(&core);
        pin(&core, "tv.a");
        core.keep_backup();
        let dir = copied(dir.path());
        spoil(dir.path(), "layout");

        let core = open(dir.path());
        assert!(core.settings_lost());
        assert!(core.inner.state.lock().graph.layout.pinned_apps.is_empty());
        // What was not on the damaged page is still there, the password with it.
        assert_eq!(setting(&core, "password").as_deref(), Some("hunter2"));
        // What is left is no backup to keep, and a restore waits for the plugins to be in place.
        pin(&core, "tv.z");
        core.keep_backup();
        assert_eq!(kept(&core.inner).len(), 1);
        assert_eq!(notice(&core.snapshot()), None);
        core.bundled_plugins_ready();
        wait(&core, |c| notice(&c.snapshot()).is_some());
        let (line, action) = notice(&core.snapshot()).unwrap();
        assert_eq!(line, "Press to restore the last backup");
        assert!(core.perform(action).unwrap().say.unwrap().starts_with("Restored"));
        assert_eq!(core.inner.state.lock().graph.layout.pinned_apps, ["tv.a"]);
        wait(&core, |c| notice(&c.snapshot()).is_none());
        assert!(!open(copied(dir.path()).path()).settings_lost());
    }

    #[test]
    fn damage_to_what_plugins_were_told_is_found_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        put_plugin(&core);
        put_settings(&core);
        core.inner.state.lock().store.plugin_kv_set(PLUGIN, "token", b"abc", 8).unwrap();
        core.keep_backup();
        for table in ["plugin_settings", "plugin_kv", "meta"] {
            let dir = copied(dir.path());
            spoil(dir.path(), table);
            let core = open(dir.path());
            wait(&core, |c| c.settings_lost());
            assert_eq!(setting(&core, "server").is_some(), table != "plugin_settings", "{table}");
            // The newest backup may be damaged as well, and then the one before it is restored.
            std::fs::write(dir.path().join("data/backups/9000000000000.json"), "{").unwrap();
            core.bundled_plugins_ready();
            wait(&core, |c| notice(&c.snapshot()).is_some());
            assert!(core.perform("damage:restore".into()).unwrap().say.unwrap().starts_with("Restored"));
            assert_eq!(setting(&core, "server").as_deref(), Some("http://nas:8096"), "{table}");
        }
    }

    #[test]
    fn a_backup_that_would_lack_something_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        put_plugin(&core);
        put_settings(&core);
        pin(&core, "tv.a");
        let db = rusqlite::Connection::open(dir.path().join("data").join(crate::DB_FILE)).unwrap();
        db.execute("ALTER TABLE plugin_settings RENAME TO away", []).unwrap();
        core.keep_backup();
        assert!(kept(&core.inner).is_empty());
        db.execute("ALTER TABLE away RENAME TO plugin_settings", []).unwrap();
        core.keep_backup();
        assert_eq!(kept(&core.inner).len(), 1);
    }

    #[test]
    fn a_restore_before_the_plugins_are_back_leaves_the_notice() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        put_plugin(&core);
        put_settings(&core);
        core.keep_backup();
        let dir = copied(dir.path());
        spoil(dir.path(), "plugin_settings");
        let core = open(dir.path());
        let made = kept(&core.inner)[0];
        restore_kept(&core.inner, made).unwrap();
        assert!(core.settings_lost());
        core.bundled_plugins_ready();
        restore_kept(&core.inner, made).unwrap();
        assert!(!core.settings_lost());
    }

    #[test]
    fn a_dismissed_notice_of_lost_settings_stays_away() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::write(dir.path().join("data").join(crate::DB_FILE), vec![0x5a; 8192]).unwrap();
        let core = open(dir.path());
        core.bundled_plugins_ready();
        wait(&core, |c| notice(&c.snapshot()).is_some());
        assert_eq!(notice(&core.snapshot()).unwrap().0, "Press to check your plugins");
        let id = shown_notice(&core.inner.state.lock()).unwrap();
        core.command(LayoutCommand::DismissNotice { id });
        wait(&core, |c| !c.settings_lost());
        assert!(!open(copied(dir.path()).path()).settings_lost());
    }

    #[test]
    fn a_database_that_is_gone_is_told_of_where_a_backup_shows_there_was_one() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        assert!(!core.settings_lost());
        pin(&core, "tv.a");
        core.keep_backup();
        let dir = copied(dir.path());
        crate::set_storage_aside(dir.path().join("data").to_string_lossy().into_owned()).unwrap();
        assert!(open(dir.path()).settings_lost());
    }
}
