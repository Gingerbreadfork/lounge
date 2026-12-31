//! The worker outlives a job that panics: a listener that panics on one snapshot gets the next.

use lounge_core::{
    AppRecord, Core, CoreConfig, DeviceTier, HomeSnapshot, LayoutCommand, Platform, PlatformError, PlaybackStatus, ProgramKind, ProgramRecord,
    SessionRecord, SnapshotListener, WatchNextType,
};
use parking_lot::Mutex;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Quiet;

impl Platform for Quiet {
    fn launch_app(&self, _: String, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn view_uri(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn switch_input(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn tune(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn control(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn open_app_info(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn media_command(&self, _: String, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn request_permission(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn play_stream(&self, _: String, _: String, _: Option<i64>, _: std::collections::HashMap<String, String>, _: bool) -> Result<(), PlatformError> { Ok(()) }
    fn send_key(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn type_text(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn preferences(&self) -> Result<std::collections::HashMap<String, String>, PlatformError> { Ok(Default::default()) }
    fn restore_preferences(&self, _: std::collections::HashMap<String, String>) -> Result<(), PlatformError> { Ok(()) }
    fn tv_controls(&self) -> Result<lounge_core::TvControls, PlatformError> { Ok(lounge_core::TvControls::default()) }
    fn run_tv_control(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn phone_view(&self, _: String) -> Result<String, PlatformError> { Ok("{}".into()) }
    fn zone_clock(&self, _: String, _: i64, _: i64) -> Result<Option<lounge_core::ZoneClock>, PlatformError> { Ok(None) }
}

/// Panics on the first snapshot the worker delivers and keeps the ones after it.
#[derive(Default)]
struct Flaky {
    calls: AtomicUsize,
    last: Mutex<Option<HomeSnapshot>>,
}

impl SnapshotListener for Flaky {
    fn on_snapshot(&self, s: HomeSnapshot) {
        // Call 0 is add_listener's own, on the test thread; call 1 is the worker's first.
        if self.calls.fetch_add(1, Ordering::SeqCst) == 1 {
            panic!("a listener that fails");
        }
        *self.last.lock() = Some(s);
    }
}

fn app(package: &str) -> AppRecord {
    AppRecord {
        package: package.into(),
        activity: format!("{package}.Main"),
        label: package.into(),
        banner_path: None,
        icon_path: None,
        last_used_ms: None,
        installed_ms: 1,
        is_game: false,
        is_leanback: true,
    }
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ok() {
        assert!(started.elapsed() < Duration::from_secs(15), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_worker_carries_on_after_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Quiet)).unwrap();
    let listener = Arc::new(Flaky::default());
    core.add_listener(listener.clone());

    core.ingest_apps(vec![app("one.app")]);
    wait_for("the snapshot that panics", || listener.calls.load(Ordering::SeqCst) >= 2);

    core.ingest_apps(vec![app("one.app"), app("two.app")]);
    wait_for("a snapshot after the panic", || {
        listener.last.lock().as_ref().is_some_and(|s| s.all_apps.len() == 2)
    });
}

/// Keeps the latest snapshot and counts them.
#[derive(Default)]
struct Latest(Mutex<Option<HomeSnapshot>>, AtomicUsize);

impl SnapshotListener for Latest {
    fn on_snapshot(&self, s: HomeSnapshot) {
        *self.0.lock() = Some(s);
        self.1.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn a_pin_past_the_stage_s_places_replaces_the_oldest() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let packages: Vec<String> = (1..=7).map(|n| format!("app{n}.tv")).collect();
    core.ingest_apps(packages.iter().map(|p| app(p)).collect());
    for p in &packages {
        core.command(LayoutCommand::PinToStage { id: format!("app:{p}") });
    }
    let pinned = |s: &HomeSnapshot| -> Vec<String> {
        let all = s.all_apps.clone();
        all.iter().filter(|t| t.stage_pinned).map(|t| t.id.clone()).collect()
    };
    wait_for("the last pin", || latest.0.lock().as_ref().is_some_and(|s| pinned(s).contains(&"app:app7.tv".to_string())));
    let now = pinned(latest.0.lock().as_ref().unwrap());
    assert_eq!(now.len(), 6);
    assert!(!now.contains(&"app:app1.tv".to_string()));
}

#[cfg(unix)]
#[test]
fn pictures_that_cannot_be_written_leave_the_worker_idle() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    // More icons than one pass prepares, all opaque, so each fails as it is written.
    let icons = dir.path().join("icons");
    std::fs::create_dir_all(&icons).unwrap();
    let apps: Vec<AppRecord> = (0..8)
        .map(|n| {
            let path = icons.join(format!("{n}.png"));
            image::RgbaImage::from_pixel(64, 36, image::Rgba([40, 80, 20 * n, 255])).save(&path).unwrap();
            AppRecord { icon_path: Some(path.to_string_lossy().into_owned()), ..app(&format!("app{n}.tv")) }
        })
        .collect();
    let art = dir.path().join("cache").join("art");
    std::fs::create_dir_all(&art).unwrap();
    std::fs::set_permissions(&art, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::File::create(art.join("probe")).is_ok() {
        // This user writes past the permissions, so no picture would fail.
        return;
    }
    let core = Core::open(config, Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    core.ingest_apps(apps);
    wait_for("the apps", || latest.0.lock().as_ref().is_some_and(|s| s.all_apps.len() == 8));
    let settled = core.diagnostics().revision;
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(core.diagnostics().revision, settled, "the worker kept rebuilding");
    std::fs::set_permissions(&art, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Waits for the rebuild after `revision` to publish: rebuilds run one after another, so once the
/// one after it has started, it has finished.
fn settle(core: &Core, revision: u64) {
    wait_for("a rebuild", || core.diagnostics().revision > revision);
    core.set_screen_state(true);
    wait_for("the rebuild after it", || core.diagnostics().revision > revision + 1);
}

#[test]
fn a_prepared_picture_left_empty_by_a_power_cut_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let icon = dir.path().join("icon.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 80, 120, 255])).save(&icon).unwrap();
    let apps = vec![AppRecord { icon_path: Some(icon.to_string_lossy().into_owned()), ..app("films.tv") }];
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let prepared = |core: &Core| core.snapshot().all_apps.first().and_then(|t| t.icon_path.clone());
    core.ingest_apps(apps.clone());
    wait_for("the icon", || prepared(&core).is_some());
    let made = prepared(&core).unwrap();
    assert!(std::fs::metadata(&made).unwrap().len() > 0);

    // The file is there and empty, and the store still names it.
    std::fs::write(&made, b"").unwrap();
    core.ingest_apps(apps);
    wait_for("the icon to be made again", || std::fs::metadata(&made).is_ok_and(|file| file.len() > 0));
    assert_eq!(prepared(&core).as_deref(), Some(made.as_str()));
}

#[test]
fn pictures_left_for_later_passes_end_as_a_full_ingest_would() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    // Twenty icons and five banners at six a pass: the first ingest and four passes.
    let pictures = dir.path().join("pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    let picture = |name: String, width: u32, n: u8| {
        let path = pictures.join(name);
        image::RgbaImage::from_pixel(width, 64, image::Rgba([40, 80, 12 * n, 255])).save(&path).unwrap();
        Some(path.to_string_lossy().into_owned())
    };
    let mut apps: Vec<AppRecord> = (0..20u8)
        .map(|n| AppRecord {
            icon_path: picture(format!("icon{n}.png"), 64, n),
            banner_path: if n % 4 == 0 { picture(format!("banner{n}.png"), 128, n) } else { None },
            ..app(&format!("app{n}.tv"))
        })
        .collect();
    apps.push(app("plain.tv"));
    let core = Core::open(config.clone(), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    core.ingest_apps(apps.clone());
    let icons = |s: &HomeSnapshot| s.all_apps.iter().filter(|t| t.icon_path.is_some()).count();
    wait_for("every icon", || latest.0.lock().as_ref().is_some_and(|s| icons(s) == 20));
    let passes = latest.0.lock().clone().unwrap();
    // One for the listener's first snapshot, one for the ingest, and the quick passes after it
    // publish together rather than one at a time, with one to spare.
    assert!(latest.1.load(Ordering::SeqCst) <= 1 + 1 + 2, "{} snapshots", latest.1.load(Ordering::SeqCst));

    // A pass writes only the items it dresses, so an app with no pictures keeps its first write.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let written = |id: &str| -> i64 { db.query_row("SELECT updated_ms FROM items WHERE id = ?1", [id], |r| r.get(0)).unwrap() };
    assert!(written("app:plain.tv") < written("app:app19.tv"));
    drop(db);

    // A restart builds its home from what the passes stored. A rebuild publishes only a home
    // that differs, so the one it opened with stays.
    drop(core);
    let core = Core::open(config, Arc::new(Quiet)).unwrap();
    let revision = core.diagnostics().revision;
    core.set_screen_state(true);
    settle(&core, revision);
    assert_eq!(core.snapshot().rows, passes.rows);
    assert_eq!(core.snapshot().stage, passes.stage);

    // Every picture is ready now, so this ingest dresses each app at once.
    let revision = core.diagnostics().revision;
    core.ingest_apps(apps);
    settle(&core, revision);
    assert_eq!(core.snapshot().rows, passes.rows);
    assert_eq!(core.snapshot().stage, passes.stage);
}

fn config(dir: &Path) -> CoreConfig {
    CoreConfig {
        data_dir: dir.join("data").to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn playing(package: &str, updated_ms: i64) -> SessionRecord {
    SessionRecord {
        package: package.into(),
        app_label: package.into(),
        title: Some("A long film".into()),
        subtitle: None,
        art_path: None,
        duration_ms: Some(7_200_000),
        position_ms: Some(60_000),
        status: PlaybackStatus::Playing,
        can_pause: true,
        can_play: true,
        can_skip_next: false,
        can_skip_previous: false,
        updated_ms,
        album: None,
        audio_app: false,
        can_seek: false,
        up_next: Vec::new(),
    }
}

/// A track an audio app plays.
fn song(package: &str, title: &str, updated_ms: i64) -> SessionRecord {
    SessionRecord {
        title: Some(title.into()),
        subtitle: Some("The band".into()),
        duration_ms: Some(200_000),
        position_ms: Some(1_000),
        audio_app: true,
        ..playing(package, updated_ms)
    }
}

fn stored_sessions(dir: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(dir.join("data").join("lounge.db")).unwrap();
    let mut stmt = db.prepare("SELECT json FROM items WHERE source = 'sessions' ORDER BY id").unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(|json| serde_json::from_str::<serde_json::Value>(&json.unwrap()).unwrap()["title"].as_str().unwrap().to_string()).collect()
}

fn stored_revision(dir: &Path) -> i64 {
    let db = rusqlite::Connection::open(dir.join("data").join("lounge.db")).unwrap();
    db.query_row("SELECT revision FROM snapshot WHERE id = 1", [], |r| r.get(0)).unwrap()
}

#[test]
fn a_restart_publishes_a_fresh_home_before_any_ingest() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    core.ingest_sessions(vec![playing("film.app", now_ms())]);
    wait_for("now playing", || latest.0.lock().as_ref().is_some_and(|s| s.now_playing.is_some()));
    drop(core);

    // The stored home still says the film is playing; nothing has said otherwise since.
    let stored = stored_revision(dir.path()) as u64;
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    wait_for("a fresh home", || latest.0.lock().as_ref().is_some_and(|s| s.revision > stored));
    assert!(latest.0.lock().as_ref().unwrap().now_playing.is_none());
}

#[test]
fn a_film_that_plays_on_is_one_sitting() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    // The shell reports the session again at each change while it plays.
    let now = now_ms();
    for minutes in [30, 15, 0] {
        core.ingest_sessions(vec![playing("film.app", now - minutes * 60_000)]);
    }
    wait_for("the last report", || latest.0.lock().as_ref().is_some_and(|s| s.now_playing.as_ref().is_some_and(|np| np.updated_ms == now)));

    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let sittings: i64 = db.query_row("SELECT SUM(count) FROM usage_hours WHERE package = 'film.app'", [], |r| r.get(0)).unwrap();
    assert_eq!(sittings, 1);
    let last_used: i64 = db.query_row("SELECT last_used_ms FROM app_usage WHERE package = 'film.app'", [], |r| r.get(0)).unwrap();
    assert_eq!(last_used, now);
}

#[test]
fn what_can_be_sought_and_what_plays_next_reach_the_card_and_a_change_is_published() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    let playing_now = || latest.0.lock().as_ref().and_then(|s| s.now_playing.clone());
    core.ingest_sessions(vec![song("music.app", "First song", now)]);
    wait_for("now playing", || playing_now().is_some());
    assert_eq!(playing_now().map(|np| (np.can_seek, np.up_next)), Some((false, Vec::new())));

    let queued = SessionRecord { can_seek: true, up_next: vec!["Second song".into(), "Third song".into()], ..song("music.app", "First song", now) };
    core.ingest_sessions(vec![queued]);
    wait_for("the queue", || playing_now().is_some_and(|np| np.up_next.len() == 2));
    assert_eq!(playing_now().map(|np| (np.can_seek, np.up_next)), Some((true, vec!["Second song".to_string(), "Third song".to_string()])));
}

#[test]
fn playback_that_moves_on_as_expected_is_not_published() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    let mut report = playing("film.app", now);
    report.position_ms = Some(30_000);
    core.ingest_sessions(vec![report]);
    wait_for("now playing", || latest.0.lock().as_ref().is_some_and(|s| s.now_playing.is_some()));
    let published = latest.1.load(Ordering::SeqCst);

    // Five seconds on, the film is five seconds further: the chip already shows that, and the
    // Stage still says 119 minutes are left.
    let revision = core.diagnostics().revision;
    let mut report = playing("film.app", now + 5_000);
    report.position_ms = Some(35_000);
    core.ingest_sessions(vec![report]);
    wait_for("a rebuild", || core.diagnostics().revision > revision);

    // A jump is news, and it is the next snapshot: the report before it published nothing.
    let mut report = playing("film.app", now + 10_000);
    report.position_ms = Some(600_000);
    core.ingest_sessions(vec![report]);
    wait_for("the jump", || latest.0.lock().as_ref().is_some_and(|s| s.now_playing.as_ref().is_some_and(|np| np.position_ms == Some(600_000))));
    assert_eq!(latest.1.load(Ordering::SeqCst), published + 1);
}

/// A three minute video in a player, `at_ms` into it.
fn short_video(updated_ms: i64, at_ms: i64) -> SessionRecord {
    SessionRecord { title: Some("A short video".into()), duration_ms: Some(180_000), position_ms: Some(at_ms), ..playing("video.app", updated_ms) }
}

/// Reports the video as it plays on, five seconds at a time, and returns once each report has been taken up.
fn play_on(core: &Core, now: i64, steps: std::ops::RangeInclusive<i64>) {
    for step in steps {
        let revision = core.diagnostics().revision;
        core.ingest_sessions(vec![short_video(now + step * 5_000, 30_000 + step * 5_000)]);
        wait_for("a rebuild", || core.diagnostics().revision > revision);
    }
}

#[test]
fn a_bar_that_moves_on_in_sight_is_drawn_and_not_stored() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    core.ingest_sessions(vec![short_video(now, 30_000)]);
    let bar = |s: &HomeSnapshot| s.stage.strip.iter().find(|t| t.title == "A short video").and_then(|t| t.progress);
    wait_for("the video on the Stage", || latest.0.lock().as_ref().is_some_and(|s| bar(s).is_some()));
    let stored = stored_revision(dir.path());

    play_on(&core, now, 1..=3);
    wait_for("the bar moved on", || latest.0.lock().as_ref().is_some_and(|s| bar(s).is_some_and(|p| p > 0.24)));
    assert_eq!(stored_revision(dir.path()), stored);

    // A pause is news of another kind, and is stored.
    let mut paused = short_video(now + 20_000, 50_000);
    paused.status = PlaybackStatus::Paused;
    core.ingest_sessions(vec![paused]);
    wait_for("the pause stored", || stored_revision(dir.path()) > stored);
}

/// Adds another listener from inside its first snapshot.
struct Reentrant {
    core: Mutex<Option<Arc<Core>>>,
    added: Arc<Latest>,
}

impl SnapshotListener for Reentrant {
    fn on_snapshot(&self, _: HomeSnapshot) {
        let core = self.core.lock().take();
        if let Some(core) = core {
            core.add_listener(self.added.clone());
        }
    }
}

#[test]
fn a_listener_may_add_another_from_its_first_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let added = Arc::new(Latest::default());
    let listener = Arc::new(Reentrant { core: Mutex::new(Some(core.clone())), added: added.clone() });
    let (done, returned) = std::sync::mpsc::channel();
    let adding = core.clone();
    std::thread::spawn(move || {
        adding.add_listener(listener);
        let _ = done.send(());
    });
    returned.recv_timeout(Duration::from_secs(5)).expect("add_listener never returned");
    assert!(added.1.load(Ordering::SeqCst) >= 1);

    core.ingest_apps(vec![app("one.app")]);
    wait_for("the added listener's next snapshot", || added.0.lock().as_ref().is_some_and(|s| !s.all_apps.is_empty()));
}

/// A channel or a programme on it, as the TV provider reports them.
fn on_channel_five(id: &str, kind: ProgramKind, start_ms: Option<i64>, end_ms: Option<i64>) -> ProgramRecord {
    ProgramRecord {
        id: id.into(),
        kind,
        package: "tv.tuner".into(),
        title: id.into(),
        subtitle: None,
        season: None,
        episode: None,
        watch_next_type: WatchNextType::Unknown,
        position_ms: None,
        duration_ms: None,
        engaged_ms: None,
        poster_path: None,
        poster_is_portrait: false,
        thumbnail_path: None,
        logo_path: None,
        intent_uri: Some("content://tv/channel/5".into()),
        channel_id: Some(5),
        channel_name: Some("Five".into()),
        channel_number: Some("5".into()),
        input_id: None,
        start_ms,
        end_ms,
        weight: 0,
        year: None,
        genres: Vec::new(),
        summary: None,
    }
}

#[test]
fn channels_from_apps_are_listed_under_their_apps_names() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    core.ingest_apps(vec![AppRecord { label: "SmartTube".into(), ..app("tube.app") }, AppRecord { label: "ABC iview".into(), ..app("abc.app") }]);
    let preview = |id: &str, package: &str, channel: i64, name: &str| ProgramRecord {
        package: package.into(),
        channel_id: Some(channel),
        channel_name: Some(name.into()),
        ..on_channel_five(id, ProgramKind::Preview, None, None)
    };
    core.ingest_programs(vec![
        preview("preview:1", "tube.app", 1, "Subscriptions"),
        preview("preview:2", "abc.app", 2, "This Week's Most Watched"),
        preview("preview:3", "tube.app", 3, "History"),
    ]);
    wait_for("the channels", || core.available_channels().len() == 3);
    let listed: Vec<(i64, String)> = core.available_channels().into_iter().map(|c| (c.id, c.name)).collect();
    assert_eq!(listed, [(2, "ABC iview: This Week's Most Watched".to_string()), (3, "SmartTube: History".to_string()), (1, "SmartTube: Subscriptions".to_string())]);
}

#[test]
fn lists_of_names_are_in_the_order_of_their_alphabet() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let labels = ["Яндекс", "Ёлка ТВ", "Жизнь", "Еда"];
    core.ingest_apps(labels.iter().enumerate().map(|(n, label)| AppRecord { label: label.to_string(), ..app(&format!("app.n{n}")) }).collect());
    let of_app = |n: usize, kind: ProgramKind| ProgramRecord {
        package: format!("app.n{n}"),
        channel_id: Some(n as i64),
        channel_name: Some("Новое".into()),
        watch_next_type: WatchNextType::Continue,
        intent_uri: Some(format!("app://{n}")),
        ..on_channel_five(&format!("{kind:?}:{n}"), kind, None, None)
    };
    core.ingest_programs((0..labels.len()).flat_map(|n| [of_app(n, ProgramKind::Preview), of_app(n, ProgramKind::WatchNext)]).collect());
    for n in 0..labels.len() {
        core.command(LayoutCommand::HideItem { id: format!("app:app.n{n}") });
    }
    let order = ["Еда", "Ёлка ТВ", "Жизнь", "Яндекс"];
    wait_for("the channels", || core.available_channels().len() == labels.len());
    assert_eq!(core.available_channels().into_iter().map(|c| c.name).collect::<Vec<_>>(), order.map(|label| format!("{label}: Новое")));
    wait_for("the sources", || core.continue_sources().len() == labels.len());
    assert_eq!(core.continue_sources().into_iter().map(|s| s.title).collect::<Vec<_>>(), order);
    wait_for("the hidden apps", || core.hidden_items().len() == labels.len());
    assert_eq!(core.hidden_items().into_iter().map(|item| item.title).collect::<Vec<_>>(), order);
}

#[test]
fn the_clock_alone_does_not_rewrite_the_stored_home() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    // How far the news has got moves its Live now tile on at every rebuild.
    let now = now_ms();
    core.ingest_programs(vec![
        on_channel_five("five", ProgramKind::Channel, None, None),
        on_channel_five("news", ProgramKind::Schedule, Some(now - 1_800_000), Some(now + 1_800_000)),
    ]);
    wait_for("Live now", || latest.0.lock().as_ref().is_some_and(|s| s.rows.iter().any(|r| r.id == "live")));
    let written = stored_revision(dir.path());
    assert_eq!(written as u64, latest.0.lock().as_ref().map_or(0, |s| s.revision));

    // A rebuild counts whether or not it finds anything new to publish.
    let rebuilt = || core.diagnostics().revision;
    for _ in 0..2 {
        let before = rebuilt();
        core.set_screen_state(true);
        wait_for("the clock's rebuild", || rebuilt() > before);
    }
    assert_eq!(stored_revision(dir.path()), written);
}

/// The tuner's channels 1 to `n`, each with its own news on now.
fn tuner(n: i64) -> Vec<ProgramRecord> {
    let now = now_ms();
    (1..=n)
        .flat_map(|c| {
            let on = |id: String, kind, start_ms, end_ms| ProgramRecord {
                intent_uri: Some(format!("content://tv/channel/{c}")),
                channel_id: Some(c),
                channel_number: Some(c.to_string()),
                ..on_channel_five(&id, kind, start_ms, end_ms)
            };
            [on(format!("chan:{c}"), ProgramKind::Channel, None, None), on(format!("news:{c}"), ProgramKind::Schedule, Some(now - 600_000), Some(now + 3_600_000))]
        })
        .collect()
}

#[test]
fn a_channel_opened_leads_live_now_from_then_on_without_a_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let live = |core: &Core| -> Vec<String> { core.snapshot().rows.iter().find(|r| r.id == "live").map(|r| r.tiles.iter().map(|t| t.id.clone()).collect()).unwrap_or_default() };
    let last = |core: &Core| core.guide(now_ms(), 3).last_channel;
    core.ingest_apps(vec![app("tv.tuner")]);
    core.ingest_programs(tuner(100));
    wait_for("Live now", || live(&core).len() == 60 && core.diagnostics().queue_depth == 0);
    assert_eq!(live(&core)[..2], ["chan:1", "chan:2"]);
    assert_eq!(last(&core), None);

    // From the guide, and from a programme that search or the phone found.
    let before = core.diagnostics().revision;
    core.perform("open:chan:90".into()).unwrap();
    core.perform("open:news:80".into()).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(core.diagnostics().revision, before, "opening a channel does not build the home again");
    assert_eq!(last(&core).as_deref(), Some("chan:80"));
    core.set_screen_state(true);
    wait_for("the channels opened", || live(&core)[..3] == ["chan:80", "chan:90", "chan:1"]);

    // A refresh replaces every channel, and a restart reads them anew.
    core.ingest_programs(tuner(101));
    wait_for("the refresh", || core.guide(now_ms(), 3).channels.len() == 101);
    assert_eq!(live(&core)[..3], ["chan:80", "chan:90", "chan:1"]);
    drop(core);
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    assert_eq!(last(&core).as_deref(), Some("chan:80"));
    wait_for("the first home", || live(&core).starts_with(&["chan:80".to_string(), "chan:90".to_string()]));

    // Hidden, it leads nothing.
    core.command(LayoutCommand::HideItem { id: "chan:80".into() });
    wait_for("the hidden channel to go", || live(&core)[0] == "chan:90");
    assert_eq!(last(&core).as_deref(), Some("chan:90"));

    // Kids mode opens what a parent allowed and keeps no note of it.
    core.set_kids_apps(vec!["tv.tuner".into()]).unwrap();
    core.set_kids_code("UULR".into()).unwrap();
    core.start_kids().unwrap();
    assert_eq!(last(&core), None);
    core.perform("open:chan:50".into()).unwrap();
    core.end_kids();
    assert_eq!(last(&core).as_deref(), Some("chan:90"));
}

#[test]
fn a_preview_channel_switched_on_gets_its_pictures_and_the_rest_stays() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let pictures = dir.path().join("pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    // Eight previews at six pictures a pass: the pass that follows the switch, and one more.
    let mut programs: Vec<ProgramRecord> = (0..8u8)
        .map(|n| {
            let path = pictures.join(format!("preview{n}.png"));
            image::RgbaImage::from_pixel(128, 72, image::Rgba([40, 80, 20 * n, 255])).save(&path).unwrap();
            ProgramRecord { thumbnail_path: Some(path.to_string_lossy().into_owned()), ..on_channel_five(&format!("preview:{n}"), ProgramKind::Preview, None, None) }
        })
        .collect();
    let now = now_ms();
    programs.push(ProgramRecord { channel_id: Some(9), ..on_channel_five("chan:9", ProgramKind::Channel, None, None) });
    programs.push(ProgramRecord { channel_id: Some(9), ..on_channel_five("prog:1", ProgramKind::Schedule, Some(now - 60_000), Some(now + 3_600_000)) });
    core.ingest_programs(programs);
    wait_for("the preview channel", || core.available_channels().iter().any(|c| c.id == 5 && c.programmes == 8));
    assert!(core.snapshot().rows.iter().all(|r| r.id != "channel:5"), "a channel is off until it is switched on");

    core.command(LayoutCommand::EnableChannel { channel_id: 5 });
    let pictured = |s: &HomeSnapshot| s.rows.iter().find(|r| r.id == "channel:5").map_or(0, |r| r.tiles.iter().filter(|t| t.artwork_path.is_some()).count());
    wait_for("a picture on every preview", || pictured(&core.snapshot()) == 8);

    // The schedule came with the same listings and lives only in the graph; it is still there.
    let snapshot = core.snapshot();
    let live = snapshot.rows.iter().find(|r| r.id == "live").expect("the tuner's channel");
    assert_eq!(live.tiles.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["prog:1"]);
}

#[test]
fn an_ingest_that_brings_the_same_rows_again_leaves_the_database_alone() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let apps = vec![app("one.tv"), app("two.tv")];
    core.ingest_apps(apps.clone());
    wait_for("the apps", || core.snapshot().all_apps.len() == 2);
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let written = |id: &str| -> i64 { db.query_row("SELECT updated_ms FROM items WHERE id = ?1", [id], |r| r.get(0)).unwrap() };
    let first = written("app:one.tv");

    let ingested = core.diagnostics().last_ingest_ms;
    std::thread::sleep(Duration::from_millis(20));
    core.ingest_apps(apps.clone());
    wait_for("the second ingest", || core.diagnostics().last_ingest_ms > ingested && core.diagnostics().queue_depth == 0);
    assert_eq!(written("app:one.tv"), first, "the same rows were written a second time");

    // A list that differs anywhere is written whole.
    let mut renamed = apps;
    renamed[1].label = "Two again".into();
    core.ingest_apps(renamed);
    wait_for("the new name", || core.snapshot().all_apps.iter().any(|t| t.title == "Two again"));
    assert!(written("app:one.tv") > first);
}

/// A Watch Next entry from an app, as the TV provider reports it.
fn watching(id: &str, package: &str) -> ProgramRecord {
    ProgramRecord {
        id: id.into(),
        kind: ProgramKind::WatchNext,
        package: package.into(),
        title: id.into(),
        subtitle: None,
        season: None,
        episode: None,
        watch_next_type: WatchNextType::Continue,
        position_ms: Some(60_000),
        duration_ms: Some(600_000),
        engaged_ms: Some(now_ms()),
        poster_path: None,
        poster_is_portrait: false,
        thumbnail_path: None,
        logo_path: None,
        intent_uri: Some(format!("intent://{package}/{id}")),
        channel_id: None,
        channel_name: None,
        channel_number: None,
        input_id: None,
        start_ms: None,
        end_ms: None,
        weight: 0,
        year: None,
        genres: Vec::new(),
        summary: None,
    }
}

#[test]
fn continue_watching_takes_back_what_the_stage_showed_when_the_stage_is_turned_off() {
    use lounge_core::LayoutCommand;
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    core.ingest_programs(vec![watching("wn:a", "tv.a"), watching("wn:b", "tv.b")]);
    let in_row = |core: &Core| core.snapshot().rows.iter().find(|r| r.id == "continue").map_or(0, |r| r.tiles.len());
    wait_for("both titles on the Stage", || core.snapshot().stage.strip.len() == 2);
    assert_eq!(in_row(&core), 0);

    core.command(LayoutCommand::SetStageShown { on: false });
    wait_for("both titles in the row", || in_row(&core) == 2);
    assert_eq!(core.home_rows().into_iter().find(|r| r.id == "continue").map(|r| r.detail), Some("2 titles".to_string()));
    drop(core);

    // It is kept, so a home built after a restart still has the row whole.
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    core.ingest_programs(vec![watching("wn:a", "tv.a"), watching("wn:b", "tv.b"), watching("wn:c", "tv.c")]);
    wait_for("three titles in the row", || in_row(&core) == 3);

    core.command(LayoutCommand::SetStageShown { on: true });
    wait_for("the row gone again", || in_row(&core) == 0);
}

#[test]
fn only_art_the_stage_frames_has_a_backdrop() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let pictures = dir.path().join("pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    let picture = |name: &str, w: u32, h: u32| {
        let path = pictures.join(name);
        image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, name.len() as u8, 255])).save(&path).unwrap();
        Some(path.to_string_lossy().into_owned())
    };
    let now = now_ms();
    core.ingest_programs(vec![
        ProgramRecord { thumbnail_path: picture("wide.png", 320, 180), ..watching("wn:wide", "tv.a") },
        ProgramRecord { thumbnail_path: picture("square.png", 200, 200), ..watching("wn:square", "tv.b") },
        // A channel of portrait art is framed, and the wide picture of what it airs stands in that frame.
        ProgramRecord { poster_path: picture("portrait.png", 200, 300), poster_is_portrait: true, ..on_channel_five("chan:5", ProgramKind::Channel, None, None) },
        ProgramRecord { thumbnail_path: picture("airing.png", 320, 180), ..on_channel_five("prog:5", ProgramKind::Schedule, Some(now - 60_000), Some(now + 3_600_000)) },
    ]);
    core.command(LayoutCommand::PinToStage { id: "chan:5".into() });
    let spotlight = |id: &str| core.snapshot().stage.spotlights.into_iter().find(|s| s.id == id);
    wait_for("every spotlight's picture", || ["wn:wide", "wn:square", "chan:5"].iter().all(|id| spotlight(id).is_some_and(|s| s.artwork_path.is_some())));

    let wide = spotlight("wn:wide").unwrap();
    assert!(!wide.framed && wide.backdrop_path.is_none());
    let square = spotlight("wn:square").unwrap();
    assert!(square.framed && square.backdrop_path.is_some());
    let channel = spotlight("chan:5").unwrap();
    let picture_of = |path: &str| Path::new(path).file_name().unwrap().to_string_lossy().split('-').next().unwrap().to_string();
    assert!(channel.framed);
    assert_eq!(picture_of(channel.backdrop_path.as_deref().expect("the airing programme's backdrop")), picture_of(channel.artwork_path.as_deref().unwrap()));
}

#[test]
fn tv_controls_turned_off_leave_the_stage_and_stay_off() {
    let dir = tempfile::tempdir().unwrap();
    let with_controls = || CoreConfig { has_tv_controls: true, ..config(dir.path()) };
    let on_stage = |core: &Core| core.snapshot().stage.strip.iter().any(|t| t.id == "device:tv");
    let core = Core::open(with_controls(), Arc::new(Quiet)).unwrap();
    wait_for("the TV controls card on the Stage", || on_stage(&core));

    core.command(LayoutCommand::SetTvControlsShown { on: false });
    wait_for("the card gone", || !on_stage(&core));
    drop(core);

    // It is kept, so a home built after a restart leaves the card out from the start.
    let core = Core::open(with_controls(), Arc::new(Quiet)).unwrap();
    core.ingest_programs(vec![watching("wn:a", "tv.a")]);
    wait_for("a title on the Stage", || core.snapshot().stage.strip.iter().any(|t| t.id == "wn:a"));
    assert!(!on_stage(&core));
    core.command(LayoutCommand::SetTvControlsShown { on: true });
    wait_for("the card back", || on_stage(&core));
}

#[test]
fn kids_mode_shows_only_what_opens_in_an_allowed_app() {
    use lounge_core::{KidsLeave, LayoutCommand};
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    core.ingest_apps(vec![app("kids.app"), app("grown.app"), app("other.app")]);
    core.ingest_programs(vec![watching("wn:kids", "kids.app"), watching("wn:grown", "grown.app")]);
    core.command(LayoutCommand::PinApp { package: "grown.app".into() });
    // Everything the home shows, on the Stage's strip and in the rows.
    let titles = |core: &Core| -> Vec<String> {
        let home = core.snapshot();
        home.stage.strip.iter().chain(home.rows.iter().flat_map(|r| r.tiles.iter())).map(|t| t.id.clone()).collect()
    };
    wait_for("the whole home", || titles(&core).contains(&"wn:grown".to_string()) && core.snapshot().all_apps.len() == 3);

    // It will not start without a code to leave it by, nor with nothing to show.
    assert!(core.start_kids().unwrap_err().to_string().contains("code"));
    assert!(core.set_kids_code("UP".into()).is_err());
    core.set_kids_code("UULR".into()).unwrap();
    assert!(core.start_kids().unwrap_err().to_string().contains("at least one app"));
    core.set_kids_apps(vec!["kids.app".into(), "gone.app".into(), "kids.app".into()]).unwrap();
    assert_eq!(core.kids_status().apps, ["kids.app", "gone.app"]);
    core.start_kids().unwrap();
    wait_for("the kids home", || core.snapshot().kids);

    let home = core.snapshot();
    assert_eq!(home.all_apps.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["app:kids.app"]);
    let shown = titles(&core);
    assert!(shown.contains(&"wn:kids".to_string()) && shown.contains(&"app:kids.app".to_string()), "{shown:?}");
    assert!(shown.iter().all(|id| !id.contains("grown") && !id.contains("other") && !id.starts_with("notice:")), "{shown:?}");
    assert!(home.stage.strip.iter().chain(home.rows.iter().flat_map(|r| r.tiles.iter())).all(|t| !t.id.contains("grown")));
    assert!(home.hidden_rows.is_empty());
    assert!(home.stage.spotlights.iter().all(|s| s.secondary.is_none()), "no way to an app's page in the TV's settings");
    assert!(core.perform("info:app:kids.app".into()).is_err());
    // A press that is not part of the mode is refused, whoever sends it.
    assert!(core.perform("open:app:kids.app".into()).is_ok());
    assert!(core.perform("open:app:grown.app".into()).unwrap_err().to_string().contains("Kids mode"));
    assert!(core.perform("control:allapps".into()).is_err());
    // Nor is what only the full home offers: a plugin's sheet, a press in one, a live picture or Ask AI.
    let refused = |said: String| assert!(said.contains("Kids mode"), "{said}");
    refused(core.plugin_sheet("p".into(), "s".into()).unwrap_err().to_string());
    refused(core.plugin_sheet_press("p".into(), "a".into()).unwrap_err().to_string());
    refused(core.plugin_live("p".into(), "http://cam/1.jpg".into()).unwrap_err().to_string());
    refused(core.plugin_picture("p".into(), "http://cam/1.jpg".into()).unwrap_err().to_string());
    refused(core.chat("{}".into()).unwrap_err().to_string());
    // A phone is not offered Ask AI, and a question from one is refused with the reason.
    let phone = core.as_phone();
    assert!(!phone.device_info().ask);
    assert!(phone.ask("what is on").unwrap_err().contains("Kids mode"));

    // Three wrong codes, and the next has to wait even when it is right.
    assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 2 });
    assert_eq!(core.leave_kids("LLLL".into()), KidsLeave::Wrong { tries_left: 1 });
    assert!(matches!(core.leave_kids("RRRR".into()), KidsLeave::Wait { .. }));
    assert!(matches!(core.leave_kids("UULR".into()), KidsLeave::Wait { .. }));
    assert!(core.kids_status().wait_until_ms.is_some());
    assert!(core.snapshot().kids);
}

#[test]
fn a_forgotten_code_s_day_ends_kids_mode_with_nobody_asking_how_it_stands() {
    let dir = tempfile::tempdir().unwrap();
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
        wait_for("the apps", || core.snapshot().all_apps.len() == 2);
        core.set_kids_apps(vec!["kids.app".into()]).unwrap();
        core.set_kids_code("UULR".into()).unwrap();
        core.start_kids().unwrap();
        wait_for("the kids home", || core.snapshot().kids);
        core.forgot_kids_code();
        wait_for("the kids home to be stored", || stored_revision(dir.path()) > 0);
    }
    // A second and a half of the day is left.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let time: String = db.query_row("SELECT value FROM meta WHERE key = 'kids.time'", [], |r| r.get(0)).unwrap();
    let mut parts: Vec<&str> = time.split(',').collect();
    parts[19] = "1500";
    db.execute("UPDATE meta SET value = ?1 WHERE key = 'kids.time'", [parts.join(",")]).unwrap();
    drop(db);
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    assert!(core.snapshot().kids, "the day is not over yet");
    // Only the home is read here, as while another app is in front and no screen asks.
    wait_for("the whole home", || !core.snapshot().kids && core.snapshot().all_apps.len() == 2);
    let status = core.kids_status();
    assert!(!status.on && !status.has_code && status.apps == ["kids.app"]);
}

#[test]
fn kids_mode_is_left_by_its_code_and_a_forgotten_code_clears_itself_in_a_day() {
    use lounge_core::KidsLeave;
    let dir = tempfile::tempdir().unwrap();
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
        wait_for("the apps", || core.snapshot().all_apps.len() == 2);
        core.set_kids_apps(vec!["kids.app".into()]).unwrap();
        core.set_kids_code("UULR".into()).unwrap();
        core.start_kids().unwrap();
        wait_for("the kids home", || core.snapshot().kids);
        assert_eq!(core.leave_kids("UULR".into()), KidsLeave::Left);
        wait_for("the whole home again", || !core.snapshot().kids && core.snapshot().all_apps.len() == 2);
        // The code and the apps are kept for next time.
        let status = core.kids_status();
        assert!(!status.on && status.has_code && status.apps == ["kids.app"]);

        core.start_kids().unwrap();
        wait_for("the kids home", || core.snapshot().kids);
        let at = core.forgot_kids_code().reset_at_ms.unwrap();
        let day = 24 * 3_600_000;
        assert!((at - now_ms() - day).abs() < 60_000);
        // Asked again, the wait does not start over.
        assert_eq!(core.forgot_kids_code().reset_at_ms, Some(at));
        // The pictures of the home may still be on their way to the database.
        wait_for("the kids home to be stored", || stored_revision(dir.path()) > 0);
    }
    // The mode outlives a restart, and so does the wait.
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        assert!(core.snapshot().kids, "the first frame after a restart is the kids home");
        let status = core.kids_status();
        assert!(status.on && status.reset_at_ms.is_some());
        // Three wrong codes bring a wait of a minute.
        assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 2 });
        assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 1 });
        let KidsLeave::Wait { until_ms } = core.leave_kids("DDDD".into()) else { panic!("no wait after three wrong codes") };
        assert!((until_ms - now_ms() - 60_000).abs() < 10_000);
        assert_eq!(core.leave_kids("UULR".into()), KidsLeave::Wait { until_ms }, "not even the right code is taken during a wait");
    }
    // Restarting the app does not get round the wait.
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        assert!(matches!(core.leave_kids("UULR".into()), KidsLeave::Wait { .. }));
    }
    // Each quiet hour takes one round of wrong codes off, so two hours after four rounds the
    // next wait is the third one, and not the first again.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    // The waits stand after the start of the TV they were counted in: the reset, the wait for a
    // code and the quiet time.
    let set_waits = |rounds: u32, reset: &str, code: i64, quiet: i64| {
        db.execute("UPDATE meta SET value = ?1 WHERE key = 'kids.tries'", [format!("0,{rounds}")]).unwrap();
        let time: String = db.query_row("SELECT value FROM meta WHERE key = 'kids.time'", [], |r| r.get(0)).unwrap();
        let mut parts: Vec<String> = time.split(',').map(str::to_string).collect();
        parts[19] = reset.to_string();
        parts[20] = code.to_string();
        parts[21] = quiet.to_string();
        db.execute("UPDATE meta SET value = ?1 WHERE key = 'kids.time'", [parts.join(",")]).unwrap();
    };
    let wait_after_three_wrong = || {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 2 });
        assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 1 });
        let KidsLeave::Wait { until_ms } = core.leave_kids("DDDD".into()) else { panic!("no wait after three wrong codes") };
        until_ms - now_ms()
    };
    set_waits(4, "", 0, 2 * 3_600_000 + 1_000);
    assert!((wait_after_three_wrong() - 15 * 60_000).abs() < 10_000);
    set_waits(4, "", 0, 6 * 3_600_000);
    assert!((wait_after_three_wrong() - 60_000).abs() < 10_000, "after a quiet half day the waits start from a minute");
    // A wait that is over takes a code again.
    set_waits(2, "", 0, 0);
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        assert_eq!(core.kids_status().wait_until_ms, None);
        assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 2 });
    }
    // A reset an older Lounge kept as a moment on the clock runs a day from now at most.
    db.execute("UPDATE meta SET value = ?1 WHERE key = 'kids.reset_at'", [(now_ms() + 90 * 24 * 3_600_000).to_string()]).unwrap();
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        assert!(core.kids_status().reset_at_ms.is_some_and(|at| at - now_ms() <= 24 * 3_600_000));
    }
    drop(db);
    // A day on, the mode has ended and the code is gone, while the apps chosen are kept.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let time: String = db.query_row("SELECT value FROM meta WHERE key = 'kids.time'", [], |r| r.get(0)).unwrap();
    let mut parts: Vec<&str> = time.split(',').collect();
    parts[19] = "0";
    db.execute("UPDATE meta SET value = ?1 WHERE key = 'kids.time'", [parts.join(",")]).unwrap();
    drop(db);
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let status = core.kids_status();
    assert!(!status.on && !status.has_code && status.reset_at_ms.is_none() && status.apps == ["kids.app"]);
    core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
    wait_for("the whole home", || !core.snapshot().kids && core.snapshot().all_apps.len() == 2);
}

#[test]
fn kids_mode_rests_once_the_day_is_used_and_a_grown_up_gives_more() {
    use lounge_core::KidsLeave;
    let dir = tempfile::tempdir().unwrap();
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
        wait_for("the apps", || core.snapshot().all_apps.len() == 2);
        core.set_kids_apps(vec!["kids.app".into()]).unwrap();
        core.set_kids_code("UULR".into()).unwrap();
        assert!(core.set_kids_daily(Some(5000)).is_err());
        core.set_kids_daily(Some(30)).unwrap();
        core.start_kids().unwrap();
        wait_for("the kids home", || core.snapshot().kids);
        let status = core.kids_status();
        assert_eq!(status.daily_minutes, Some(30));
        assert!(status.left_ms.is_some_and(|left| left > 29 * 60_000) && status.rest.is_none());
        assert!(core.snapshot().kids_rest.is_none());
    }
    // Half an hour already watched today, as a power cut would have left it.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    db.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('kids.time', ?1)", [format!("1,{},0,,,,,,,0,,,,0,,,,,", 30 * 60_000)]).unwrap();
    drop(db);
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
    wait_for("the rest", || core.snapshot().kids_rest.is_some());
    let home = core.snapshot();
    assert!(home.kids && home.all_apps.is_empty() && home.rows.is_empty() && home.stage.strip.is_empty());
    assert_eq!(home.kids_rest.as_ref().map(|r| r.bedtime), Some(false));
    assert!(core.perform("open:app:kids.app".into()).unwrap_err().to_string().contains("time is up"));
    // The code is checked without leaving the mode, and a wrong one counts as when leaving.
    assert_eq!(core.check_kids_code("DDDD".into()), KidsLeave::Wrong { tries_left: 2 });
    // Someone reports the code forgotten, which starts a day's wait before Kids mode ends by itself.
    core.forgot_kids_code();
    assert!(core.kids_status().reset_at_ms.is_some());
    // The right code ends that wait, as the rest screen says it does, and leaves the mode on.
    assert_eq!(core.check_kids_code("UULR".into()), KidsLeave::Left);
    assert!(core.kids_status().on);
    assert!(core.kids_status().reset_at_ms.is_none());
    // More time ends the rest at once, and the apps come back.
    assert!(core.more_kids_time(0).is_err() && core.more_kids_time(24 * 60).is_err(), "out of range is refused");
    core.more_kids_time(15).unwrap();
    wait_for("the kids home again", || core.snapshot().kids_rest.is_none() && core.snapshot().all_apps.len() == 1);
    assert!(core.kids_status().left_ms.is_some_and(|left| (left - 15 * 60_000).abs() < 60_000));
    // A phone sees the time and changes it, and takes the limit away with nought.
    let phone = core.as_phone();
    let said: serde_json::Value = serde_json::from_str(&phone.kids()).unwrap();
    assert_eq!(said["dailyMinutes"], 30);
    assert!(said["leftMs"].as_i64().is_some() && said["clock24h"].is_boolean());
    let change = |json: &str| phone.set_kids(serde_json::from_str(json).unwrap());
    assert!(change(r#"{"bedtime":{"fromMinute":540,"toMinute":420}}"#).is_err(), "a bedtime in the morning");
    assert!(change(r#"{"moreMinutes":100000}"#).is_err(), "more time out of range");
    let said: serde_json::Value = serde_json::from_str(&change(r#"{"bedtime":{"fromMinute":1170,"toMinute":420},"dailyMinutes":0}"#).unwrap()).unwrap();
    assert_eq!((said["bedtime"]["fromMinute"].as_u64(), said["dailyMinutes"].is_null(), said["leftMs"].is_null()), (Some(1170), true, true));
    assert!(said["bedtimeStartsMs"].as_i64().is_some());
    change(r#"{"bedtime":null}"#).unwrap();
    assert!(core.kids_status().bedtime.is_none());
    // Leaving the mode lets everything go, and the time is kept for the day.
    core.end_kids();
    wait_for("the whole home", || !core.snapshot().kids && core.snapshot().all_apps.len() == 2);
    assert!(core.snapshot().kids_rest.is_none());
}

/// A stand-in for an address in the home: it takes each call and hands on what was said.
fn listening() -> (String, std::sync::mpsc::Receiver<serde_json::Value>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/api/webhook/lounge", listener.local_addr().unwrap());
    (address, heard_on(listener))
}

/// What is said to `listener`, call by call.
fn heard_on(listener: std::net::TcpListener) -> std::sync::mpsc::Receiver<serde_json::Value> {
    use std::io::{Read, Write};
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut request = Vec::new();
            let mut some = [0u8; 4096];
            let body = loop {
                let Ok(n) = stream.read(&mut some) else { break None };
                if n == 0 {
                    break None;
                }
                request.extend_from_slice(&some[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                let length: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                if body.len() >= length {
                    break Some(body.to_string());
                }
            };
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            if let Some(body) = body
                && said.send(serde_json::from_str(&body).unwrap()).is_err()
            {
                break;
            }
        }
    });
    heard
}

#[test]
fn an_event_whose_address_is_not_reached_yet_is_told_once_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    // An address nothing listens at yet, as while the TV's network is still coming up.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    core.as_phone().set_tell(Some(format!("http://127.0.0.1:{port}/api/webhook/lounge"))).unwrap();
    // A button pressed meanwhile is a command, which is not carried out late.
    core.tell_button("Red".into());
    core.set_device_state(false, false);
    core.set_device_state(true, false);
    std::thread::sleep(Duration::from_millis(500));
    let heard = heard_on(std::net::TcpListener::bind(("127.0.0.1", port)).unwrap());
    let told = heard.recv_timeout(Duration::from_secs(10)).expect("the TV waking was never told");
    assert_eq!(told["event"], "awake");
}

#[test]
fn a_button_pressed_while_an_event_waits_for_another_try_is_told_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    core.as_phone().set_tell(Some(format!("http://127.0.0.1:{port}/api/webhook/lounge"))).unwrap();
    core.set_device_state(false, false);
    core.set_device_state(true, false);
    // The TV waking has failed twice by now, and waits some seconds for its third try.
    std::thread::sleep(Duration::from_millis(2_600));
    let heard = heard_on(std::net::TcpListener::bind(("127.0.0.1", port)).unwrap());
    let pressed = Instant::now();
    core.tell_button("Red".into());
    let told = heard.recv_timeout(Duration::from_secs(2)).expect("the button was held up");
    assert_eq!((told["event"].as_str(), told["button"].as_str()), (Some("button"), Some("Red")));
    assert!(pressed.elapsed() < Duration::from_secs(1), "{:?}", pressed.elapsed());
    // The event that waited is still told when its turn comes.
    assert_eq!(heard.recv_timeout(Duration::from_secs(8)).expect("the TV waking was never told")["event"], "awake");
}

#[test]
fn an_address_that_takes_the_call_and_answers_late_hears_it_once() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    core.as_phone().set_tell(Some(format!("http://{}/api/webhook/lounge", listener.local_addr().unwrap()))).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    // It reads each call whole, and answers only after the TV has stopped waiting.
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let counted = counted.clone();
            std::thread::spawn(move || {
                let mut some = [0u8; 4096];
                if stream.read(&mut some).is_ok_and(|n| n > 0) {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_secs(7));
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            });
        }
    });
    core.set_device_state(false, false);
    core.set_device_state(true, false);
    std::thread::sleep(Duration::from_secs(9));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn the_home_is_told_what_happens_once_it_has_an_address() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let phone = core.as_phone();
    let (address, heard) = listening();
    let next = |what: &str| heard.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("nothing was told of {what}"));
    let quiet = |what: &str| assert!(heard.recv_timeout(Duration::from_millis(600)).is_err(), "{what} should not be told");
    core.ingest_apps(vec![app("films.app")]);
    wait_for("the app", || core.snapshot().all_apps.len() == 1);

    // With no address nothing leaves the TV, and what is not a web address is not taken.
    assert!(!core.tells_home());
    core.set_device_state(true, false);
    core.set_device_state(false, false);
    assert!(phone.set_tell(Some("homeassistant.local".into())).is_err());
    assert!(phone.test_tell().is_err());

    let status: serde_json::Value = serde_json::from_str(&phone.set_tell(Some(address.clone())).unwrap()).unwrap();
    assert_eq!(status["address"], address.as_str());
    assert!(status["events"].as_array().unwrap().iter().any(|e| e == "playing"));
    assert!(core.tells_home());
    phone.test_tell().unwrap();
    let test = next("the test");
    assert_eq!((test["event"].as_str(), test["tv"].as_str(), test["playback"].as_str()), (Some("test"), Some("TV"), Some("stopped")));
    let status: serde_json::Value = serde_json::from_str(&phone.tell()).unwrap();
    assert_eq!((status["last"]["event"].as_str(), status["last"]["ok"].as_bool()), (Some("test"), Some(true)));

    // How things stand at the first report is no change, and neither is a pause that does not last.
    core.tell_sessions(vec![]);
    core.tell_sessions(vec![playing("films.app", now_ms())]);
    let started = next("the film starting");
    assert_eq!((started["event"].as_str(), started["title"].as_str(), started["package"].as_str()), (Some("playing"), Some("A long film"), Some("films.app")));
    let mut paused = playing("films.app", now_ms());
    paused.status = PlaybackStatus::Paused;
    core.tell_sessions(vec![paused.clone()]);
    core.tell_sessions(vec![playing("films.app", now_ms())]);
    quiet("a pause of a moment");
    // The next title is told as playing again, with its name.
    let mut next_title = playing("films.app", now_ms());
    next_title.title = Some("Its sequel".into());
    next_title.subtitle = Some("Part two".into());
    core.tell_sessions(vec![next_title]);
    let sequel = next("the next title");
    assert_eq!((sequel["event"].as_str(), sequel["title"].as_str(), sequel["subtitle"].as_str()), (Some("playing"), Some("Its sequel"), Some("Part two")));
    core.tell_sessions(vec![paused.clone()]);
    assert_eq!(next("the pause")["event"], "paused");
    // Music that has sat paused all along is not what the film's ending is about.
    let mut music = playing("music.app", now_ms());
    music.status = PlaybackStatus::Paused;
    core.tell_sessions(vec![music.clone(), paused.clone()]);
    quiet("music that was paused before");
    core.tell_sessions(vec![music.clone()]);
    let stopped = next("the film ending");
    assert_eq!((stopped["event"].as_str(), stopped["title"].is_null(), stopped["package"].as_str()), (Some("stopped"), true, Some("films.app")));
    quiet("the music, which never played");
    // Once the ending is told, the TV is no longer said to be playing anything of that app.
    phone.test_tell().unwrap();
    assert!(next("the test")["package"].is_null());
    // One app giving way to another is told as the first stopping, then the second playing.
    core.tell_sessions(vec![playing("films.app", now_ms())]);
    assert_eq!(next("the film again")["event"], "playing");
    music.status = PlaybackStatus::Playing;
    core.tell_sessions(vec![music, paused]);
    let gave_way = next("the film giving way");
    assert_eq!((gave_way["event"].as_str(), gave_way["package"].as_str()), (Some("stopped"), Some("films.app")));
    let took_over = next("the music taking over");
    assert_eq!((took_over["event"].as_str(), took_over["package"].as_str()), (Some("playing"), Some("music.app")));
    core.tell_sessions(vec![]);
    assert_eq!(next("the music ending")["package"], "music.app");

    core.set_device_state(false, false);
    quiet("the TV being asleep still");
    core.set_device_state(true, true);
    assert_eq!(next("the screensaver")["event"], "screensaver_on");
    let awake = next("the TV waking");
    assert_eq!((awake["event"].as_str(), awake["awake"].as_bool(), awake["screensaver"].as_bool()), (Some("awake"), Some(true), Some(true)));

    core.perform("open:app:films.app".into()).unwrap();
    let opened = next("the app opening");
    assert_eq!((opened["event"].as_str(), opened["opened"].as_str(), opened["opened_package"].as_str()), (Some("opened"), Some("films.app"), Some("films.app")));
    core.tell_button("Red".into());
    assert_eq!(next("the button")["button"], "Red");
    core.set_screen_state(true);
    assert_eq!(next("the home screen")["event"], "home");
    // The home screen showing is itself word that the TV woke, whichever is heard of first.
    core.set_device_state(false, false);
    assert_eq!(next("the screensaver ending")["event"], "screensaver_off");
    assert_eq!(next("the TV sleeping")["event"], "asleep");
    core.set_screen_state(true);
    assert_eq!(next("the TV waking")["event"], "awake");
    let home = next("the home screen");
    assert_eq!((home["event"].as_str(), home["awake"].as_bool()), (Some("home"), Some(true)));
    core.set_device_state(true, false);
    quiet("a waking already told");

    core.set_kids_apps(vec!["films.app".into()]).unwrap();
    core.set_kids_code("UULR".into()).unwrap();
    core.start_kids().unwrap();
    let kids = next("Kids mode");
    assert_eq!((kids["event"].as_str(), kids["kids"].as_bool()), (Some("kids_on"), Some(true)));

    core.end_kids();
    assert_eq!(next("Kids mode ending")["event"], "kids_off");

    // An address that is not there is said so, and taking the address away ends it all.
    assert!(phone.set_tell(Some("http://127.0.0.1:9/gone".into())).is_ok());
    assert!(phone.test_tell().is_err());
    let status: serde_json::Value = serde_json::from_str(&phone.tell()).unwrap();
    assert_eq!(status["last"]["ok"], false);
    phone.set_tell(None).unwrap();
    assert!(!core.tells_home());
    // The address outlives a restart and stays out of a backup.
    phone.set_tell(Some(address.clone())).unwrap();
    assert!(!phone.export_json().contains("webhook"));
    drop(phone);
    drop(core);
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    assert!(core.tells_home());
}

#[test]
fn an_app_goes_by_the_name_it_is_given_until_it_is_given_its_own_back() {
    let dir = tempfile::tempdir().unwrap();
    let titles = |core: &Core| core.snapshot().all_apps.iter().map(|t| t.title.clone()).collect::<Vec<_>>();
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        core.ingest_apps(vec![app("films.app"), app("zoo.app")]);
        wait_for("the apps", || core.snapshot().all_apps.len() == 2);
        assert_eq!(core.own_app_name("films.app".into()), None);

        core.command(LayoutCommand::RenameApp { package: "films.app".into(), name: Some("  Zz   films ".into()) });
        wait_for("the new name", || titles(&core) == ["zoo.app", "Zz films"]);
        assert_eq!(core.own_app_name("films.app".into()).as_deref(), Some("films.app"));
        // The tile carries the maker's name too, which search still finds it by.
        let renamed = core.snapshot().all_apps.iter().find(|t| t.title == "Zz films").cloned().unwrap();
        assert_eq!(renamed.also_called.as_deref(), Some("films.app"));
        // The apps coming in again from the TV, under their own names, changes nothing.
        core.ingest_apps(vec![app("films.app"), app("zoo.app")]);
        core.command(LayoutCommand::HideItem { id: "app:nothing".into() });
        wait_for("the names to hold", || titles(&core) == ["zoo.app", "Zz films"]);
        // A backup carries the name, and the phone is told which apps go by another.
        let phone = core.as_phone();
        assert!(phone.export_json().contains("Zz films"));
        assert_eq!(phone.layout().renamed_apps.get("films.app").map(String::as_str), Some("films.app"));
        wait_for("the home to be stored", || stored_revision(dir.path()) > 0);
    }
    // The name outlives a restart, before the TV has listed its apps again.
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    assert!(titles(&core).contains(&"Zz films".to_string()));
    core.ingest_apps(vec![app("films.app"), app("zoo.app")]);
    wait_for("the apps to be read again", || core.own_app_name("films.app".into()).is_some());
    // A name that is the app's own, an empty one and none at all each give the own name back.
    let phone = core.as_phone();
    let patch: lounge_companion::LayoutPatch = serde_json::from_str(r#"{"appNames":{"films.app":"","zoo.app":"Aardvark"}}"#).unwrap();
    let doc = phone.set_layout(patch).unwrap();
    assert_eq!(doc.renamed_apps.keys().collect::<Vec<_>>(), ["zoo.app"]);
    wait_for("the names from the phone", || titles(&core) == ["Aardvark", "films.app"]);
    core.command(LayoutCommand::RenameApp { package: "zoo.app".into(), name: Some("zoo.app".into()) });
    wait_for("its own name back", || titles(&core) == ["films.app", "zoo.app"]);
    assert_eq!(core.own_app_name("zoo.app".into()), None);
    assert!(!core.as_phone().export_json().contains("Aardvark"));
}

/// An address that answers every call with one status line and no more.
fn answering(status_line: &'static str) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/hook", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut some = [0u8; 4096];
            let _ = stream.read(&mut some);
            let _ = stream.write_all(format!("HTTP/1.1 {status_line}\r\nLocation: http://127.0.0.1:9/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        }
    });
    address
}

#[test]
fn an_address_that_has_moved_or_refuses_is_said_so_and_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let phone = core.as_phone();
    phone.set_tell(Some(answering("308 Permanent Redirect"))).unwrap();
    let moved = phone.test_tell().unwrap_err();
    assert!(moved.contains("moved"), "{moved}");
    phone.set_tell(Some(answering("404 Not Found"))).unwrap();
    let refused = phone.test_tell().unwrap_err();
    assert!(refused.contains("404"), "{refused}");
    // A scheme typed in capitals is taken and kept as the request is made.
    let status: serde_json::Value = serde_json::from_str(&phone.set_tell(Some("HTTP://Example.org/hook".into())).unwrap()).unwrap();
    assert_eq!(status["address"], "http://Example.org/hook");
}

#[test]
fn a_dismissed_lite_offer_stays_answered_through_a_layout_reset_and_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let offered = |latest: &Latest| latest.0.lock().as_ref().is_some_and(|s| s.rows.iter().any(|r| r.id == "notice:lite"));
    let has_app = |latest: &Latest, p: &str| latest.0.lock().as_ref().is_some_and(|s| s.all_apps.iter().any(|t| t.id == format!("app:{p}")));
    core.ingest_apps(vec![app("a.tv")]);
    core.set_lite_offer(true);
    wait_for("the offer", || offered(&latest));

    core.command(LayoutCommand::DismissNotice { id: "notice:lite".into() });
    core.command(LayoutCommand::ResetLayout);
    core.set_lite_offer(true);
    // Jobs run in order, so once this app shows the ones before it have been taken.
    core.ingest_apps(vec![app("a.tv"), app("b.tv")]);
    wait_for("the second app", || has_app(&latest, "b.tv"));
    assert!(!offered(&latest));
    assert!(core.lite_offer_answered());
    drop(core);

    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    assert!(core.lite_offer_answered());
    core.set_lite_offer(true);
    core.ingest_apps(vec![app("a.tv"), app("b.tv"), app("c.tv")]);
    wait_for("the third app", || has_app(&latest, "c.tv"));
    assert!(!offered(&latest));
}

#[test]
fn songs_are_shown_as_playing_and_leave_the_film_to_continue() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    core.ingest_sessions(vec![playing("film.app", now - 60_000)]);
    let playing_now = |title: &str| latest.0.lock().as_ref().and_then(|s| s.now_playing.clone()).is_some_and(|np| np.title == title);
    wait_for("the film", || playing_now("A long film"));
    for i in 0..30 {
        core.ingest_sessions(vec![song("music.app", &format!("Song {i}"), now + i)]);
    }
    wait_for("the last song", || playing_now("Song 29"));

    let snapshot = latest.0.lock().clone().unwrap();
    let stage: Vec<&str> = snapshot.stage.spotlights.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(stage, ["A long film"]);
    assert_eq!(stored_sessions(dir.path()), ["A long film"]);
}

#[test]
fn a_track_is_known_by_its_album_and_an_audiobook_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    let named = |title: &str| latest.0.lock().as_ref().and_then(|s| s.now_playing.clone()).is_some_and(|np| np.title == title);
    let cover = dir.path().join("cover.png");
    image::RgbaImage::from_pixel(300, 300, image::Rgba([40, 80, 120, 255])).save(&cover).unwrap();
    // The app plays films too, and says the track's album only a moment after its title.
    let mut track = SessionRecord { audio_app: false, ..song("media.app", "Track one", now) };
    core.ingest_sessions(vec![track.clone()]);
    wait_for("the track", || named("Track one"));
    assert_eq!(stored_sessions(dir.path()), ["Track one"]);
    track.album = Some("The album".into());
    track.art_path = Some(cover.to_string_lossy().into_owned());
    core.ingest_sessions(vec![track]);
    let mut book = song("books.app", "A long book", now + 1);
    book.duration_ms = Some(9 * 3_600_000);
    book.album = Some("The series".into());
    core.ingest_sessions(vec![book]);
    wait_for("the book", || named("A long book"));
    assert_eq!(stored_sessions(dir.path()), ["A long book"]);
}

#[test]
fn of_the_tracks_played_in_a_player_that_names_no_album_only_the_last_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    core.ingest_sessions(vec![playing("film.app", now - 60_000)]);
    let playing_now = |title: &str| latest.0.lock().as_ref().and_then(|s| s.now_playing.clone()).is_some_and(|np| np.title == title);
    wait_for("the film", || playing_now("A long film"));
    // A player of films and music alike, which says no album, playing files that carry no cover.
    for i in 0..25 {
        core.ingest_sessions(vec![SessionRecord { audio_app: false, ..song("player.app", &format!("Track {i}"), now + i) }]);
    }
    wait_for("the last track", || playing_now("Track 24"));

    let snapshot = latest.0.lock().clone().unwrap();
    let mut stage: Vec<&str> = snapshot.stage.spotlights.iter().map(|s| s.title.as_str()).collect();
    stage.sort();
    assert_eq!(stage, ["A long film", "Track 24"]);
    assert_eq!(stored_sessions(dir.path()), ["A long film", "Track 24"]);
}

#[test]
fn of_the_live_channels_watched_in_a_player_only_the_last_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    // A film paused part way in the same player, and one in another app whose length never comes.
    let film = SessionRecord { status: PlaybackStatus::Paused, ..playing("tv.app", now - 120_000) };
    let other = SessionRecord { title: Some("Another film".into()), duration_ms: None, ..playing("other.app", now - 60_000) };
    core.ingest_sessions(vec![film, other]);
    let playing_now = |title: &str| latest.0.lock().as_ref().and_then(|s| s.now_playing.clone()).is_some_and(|np| np.title == title);
    wait_for("the films", || playing_now("Another film"));
    // The player gives a channel no time of its own, so every channel reads as used at the same moment.
    let channel = |i: i64| SessionRecord { title: Some(format!("Channel {i}")), duration_ms: None, position_ms: None, ..playing("tv.app", now) };
    for i in 0..12 {
        core.ingest_sessions(vec![channel(i)]);
    }
    wait_for("the last channel", || playing_now("Channel 11"));

    let mut stored = stored_sessions(dir.path());
    stored.sort();
    assert_eq!(stored, ["A long film", "Another film", "Channel 11"]);
    let snapshot = latest.0.lock().clone().unwrap();
    let mut stage: Vec<(&str, &str)> = snapshot.stage.spotlights.iter().map(|s| (s.title.as_str(), s.primary.label.as_str())).collect();
    stage.sort();
    // What has no length has no place to go on from.
    assert_eq!(stage, [("A long film", "Continue"), ("Another film", "Open"), ("Channel 11", "Open")]);
}

#[test]
fn a_channel_pinned_to_the_stage_stays_and_a_film_keeps_its_length_through_a_report_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    let playing_now = |title: &str| latest.0.lock().as_ref().and_then(|s| s.now_playing.clone()).is_some_and(|np| np.title == title);
    let channel = |title: &str, at: i64| SessionRecord { title: Some(title.into()), duration_ms: None, position_ms: None, ..playing("tv.app", at) };
    core.ingest_sessions(vec![playing("tv.app", now - 120_000)]);
    wait_for("the film", || playing_now("A long film"));
    // While it buffers the player reports the film with no length, and then a channel.
    core.ingest_sessions(vec![SessionRecord { duration_ms: None, ..playing("tv.app", now - 100_000) }]);
    core.ingest_sessions(vec![channel("The news", now - 50_000)]);
    wait_for("the news", || playing_now("The news"));
    core.command(LayoutCommand::PinToStage { id: "session:tv.app:the-news".into() });
    core.ingest_sessions(vec![channel("The sport", now)]);
    wait_for("the sport", || playing_now("The sport"));

    let mut stored = stored_sessions(dir.path());
    stored.sort();
    assert_eq!(stored, ["A long film", "The news", "The sport"]);
    let film = latest.0.lock().clone().unwrap().stage.spotlights.into_iter().find(|s| s.title == "A long film").unwrap();
    assert_eq!(film.primary.label, "Continue");
    assert!(film.progress.is_some_and(|at| at > 0.0));
}

#[test]
fn short_things_with_a_still_all_stay_and_of_those_with_a_square_cover_one_does() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let picture = |name: &str, width: u32, height: u32| {
        let path = dir.path().join(name);
        image::RgbaImage::from_pixel(width, height, image::Rgba([40, 80, 120, 255])).save(&path).unwrap();
        Some(path.to_string_lossy().into_owned())
    };
    let now = now_ms();
    let playing_now = |title: &str| latest.0.lock().as_ref().and_then(|s| s.now_playing.clone()).is_some_and(|np| np.title == title);
    let short = |package: &str, title: &str, art_path: Option<String>, at: i64| SessionRecord { title: Some(title.into()), duration_ms: Some(7 * 60_000), art_path, ..playing(package, at) };
    // Two short episodes with a wide still, one after the other, and then two tracks with a square cover and no album.
    core.ingest_sessions(vec![short("shows.app", "Episode one", picture("one.png", 640, 360), now)]);
    core.ingest_sessions(vec![short("shows.app", "Episode two", picture("two.png", 640, 360), now + 1)]);
    core.ingest_sessions(vec![short("player.app", "Track one", picture("a.png", 300, 300), now + 2)]);
    core.ingest_sessions(vec![short("player.app", "Track two", picture("b.png", 300, 300), now + 3)]);
    wait_for("the last track", || playing_now("Track two"));
    let mut stored = stored_sessions(dir.path());
    stored.sort();
    assert_eq!(stored, ["Episode one", "Episode two", "Track two"]);
}

#[test]
fn of_two_channels_an_app_reports_together_the_one_playing_is_kept_and_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let now = now_ms();
    let channel = |title: &str, status: PlaybackStatus, at: i64| SessionRecord { title: Some(title.into()), duration_ms: None, position_ms: None, status, ..playing("tv.app", at) };
    // The one left paused was touched last, and is not the one being watched.
    let report = || vec![channel("Playing", PlaybackStatus::Playing, now), channel("Paused", PlaybackStatus::Paused, now + 5)];
    core.ingest_sessions(report());
    wait_for("the channel", || latest.0.lock().as_ref().is_some_and(|s| s.now_playing.as_ref().is_some_and(|np| np.title == "Playing")));
    assert_eq!(stored_sessions(dir.path()), ["Playing"]);
    let written = |dir: &Path| -> i64 {
        let db = rusqlite::Connection::open(dir.join("data").join("lounge.db")).unwrap();
        db.query_row("SELECT updated_ms FROM items WHERE source = 'sessions'", [], |r| r.get(0)).unwrap()
    };
    let first = written(dir.path());
    for _ in 0..3 {
        let revision = core.diagnostics().revision;
        std::thread::sleep(Duration::from_millis(5));
        core.ingest_sessions(report());
        wait_for("a rebuild", || core.diagnostics().revision > revision);
    }
    assert_eq!(stored_sessions(dir.path()), ["Playing"]);
    assert_eq!(written(dir.path()), first);
}

#[test]
fn a_short_episode_whose_app_names_an_album_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let latest = Arc::new(Latest::default());
    core.add_listener(latest.clone());
    let picture = |name: &str, width: u32, height: u32| {
        let path = dir.path().join(name);
        image::RgbaImage::from_pixel(width, height, image::Rgba([40, 80, 120, 255])).save(&path).unwrap();
        Some(path.to_string_lossy().into_owned())
    };
    let now = now_ms();
    let show = |package: &str, title: &str, art_path: Option<String>| SessionRecord {
        title: Some(title.into()),
        album: Some("The series".into()),
        art_path,
        ..playing(package, now)
    };
    let short = Some(7 * 60_000);
    core.ingest_sessions(vec![
        SessionRecord { duration_ms: short, ..show("a.app", "A still", picture("still.png", 640, 360)) },
        SessionRecord { duration_ms: short, ..show("b.app", "B poster", picture("poster.png", 200, 300)) },
        SessionRecord { duration_ms: short, ..show("c.app", "C bare", None) },
        // Its length comes a moment after its title.
        SessionRecord { duration_ms: None, ..show("d.app", "D film", picture("square.png", 300, 300)) },
        SessionRecord { duration_ms: short, ..show("e.app", "E track", picture("cover.png", 300, 300)) },
    ]);
    wait_for("the sessions", || latest.0.lock().as_ref().is_some_and(|s| s.now_playing.is_some()));
    assert_eq!(stored_sessions(dir.path()), ["A still", "B poster", "C bare", "D film"]);
}

#[test]
fn the_kids_stage_is_filled_from_what_children_may_open() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
    core.ingest_programs((0..8).map(|i| watching(&format!("wn:grown{i}"), "grown.app")).collect());
    wait_for("the grown-ups' Stage", || core.snapshot().stage.spotlights.iter().filter(|s| s.id.starts_with("wn:grown")).count() >= 6);
    core.set_kids_apps(vec!["kids.app".into()]).unwrap();
    core.set_kids_code("UULR".into()).unwrap();
    core.start_kids().unwrap();
    wait_for("the kids home", || core.snapshot().kids);
    let stage = core.snapshot().stage;
    assert_eq!(stage.spotlights.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["app:kids.app"]);
    assert_eq!(stage.strip.len(), 1);
}
