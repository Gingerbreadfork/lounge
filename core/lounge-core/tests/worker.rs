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
    }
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
    core.set_kids_apps(vec!["kids.app".into(), "gone.app".into(), "kids.app".into()]);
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
    assert!(core.perform("info:app:kids.app".into()).is_err());

    // Three wrong codes, and the next has to wait even when it is right.
    assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 2 });
    assert_eq!(core.leave_kids("LLLL".into()), KidsLeave::Wrong { tries_left: 1 });
    assert!(matches!(core.leave_kids("RRRR".into()), KidsLeave::Wait { .. }));
    assert!(matches!(core.leave_kids("UULR".into()), KidsLeave::Wait { .. }));
    assert!(core.kids_status().wait_until_ms.is_some());
    assert!(core.snapshot().kids);
}

#[test]
fn kids_mode_is_left_by_its_code_and_a_forgotten_code_clears_itself_in_a_day() {
    use lounge_core::KidsLeave;
    let dir = tempfile::tempdir().unwrap();
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
        wait_for("the apps", || core.snapshot().all_apps.len() == 2);
        core.set_kids_apps(vec!["kids.app".into()]);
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
    // Many rounds of wrong codes hours ago are forgiven, so the next wait is the short one again.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let long_ago = now_ms() - 2 * 3_600_000;
    db.execute("UPDATE meta SET value = ?1 WHERE key = 'kids.tries'", [format!("0,4,{long_ago},{long_ago}")]).unwrap();
    drop(db);
    {
        let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
        assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 2 });
        assert_eq!(core.leave_kids("DDDD".into()), KidsLeave::Wrong { tries_left: 1 });
        let KidsLeave::Wait { until_ms } = core.leave_kids("DDDD".into()) else { panic!("no wait after three wrong codes") };
        assert!((until_ms - now_ms() - 60_000).abs() < 10_000, "the wait started over at a minute");
    }
    // A day on, the mode has ended and the code is gone, while the apps chosen are kept.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    db.execute("UPDATE meta SET value = ?1 WHERE key = 'kids.reset_at'", [(now_ms() - 1_000).to_string()]).unwrap();
    drop(db);
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    let status = core.kids_status();
    assert!(!status.on && !status.has_code && status.reset_at_ms.is_none() && status.apps == ["kids.app"]);
    core.ingest_apps(vec![app("kids.app"), app("grown.app")]);
    wait_for("the whole home", || !core.snapshot().kids && core.snapshot().all_apps.len() == 2);
}
