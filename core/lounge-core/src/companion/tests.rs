use super::*;

#[test]
fn what_a_press_left_reaches_the_phone_as_a_sheet_or_a_live_picture() {
    let did = |shows: &str| engine::Did { say: Some("Done".into()), shows: Some(shows.into()) };
    // A sheet's own id may hold colons; the plugin's never does.
    let sheet = pressed(did("sheet:tv.lounge.homeassistant:room:living_room"));
    assert_eq!(sheet.sheet, Some(SheetRef { plugin: "tv.lounge.homeassistant".into(), id: "room:living_room".into() }));
    assert_eq!((sheet.say.as_deref(), sheet.live), (Some("Done"), None));
    let live = pressed(did("live:tv.lounge.homeassistant\nFront door\nhttp://ha.local:8123/api/camera_proxy/camera.door?token=abc"));
    assert_eq!(live.live, Some(LiveRef { plugin: "tv.lounge.homeassistant".into(), title: "Front door".into(), url: "http://ha.local:8123/api/camera_proxy/camera.door?token=abc".into() }));
    // Anything else was opened on the TV, so the phone has only the words.
    assert_eq!(pressed(did("search:lamps")), Pressed { say: Some("Done".into()), sheet: None, live: None });
    assert_eq!(pressed(engine::Did::default()), Pressed::default());
}

#[test]
fn a_link_to_install_from_never_reaches_the_tv_itself() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let actions = CoreActions { inner: Weak::new() };
    for url in [format!("http://127.0.0.1:{port}/a.lgp"), format!("http://localhost:{port}/a.lgp")] {
        let err = actions.download(&url, &dir.path().join("a.lgp")).unwrap_err();
        assert!(err.contains("the TV itself"), "{url}: {err}");
    }
    assert!(listener.accept().is_err(), "a request reached the TV");
}

pub(crate) struct Quiet;

impl crate::Platform for Quiet {
    fn launch_app(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn view_uri(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn switch_input(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn tune(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn control(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn open_app_info(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn media_command(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn request_permission(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn play_stream(&self, _: String, _: String, _: Option<i64>, _: std::collections::HashMap<String, String>, _: bool) -> Result<(), crate::PlatformError> { Ok(()) }
    fn send_key(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn type_text(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn preferences(&self) -> Result<std::collections::HashMap<String, String>, crate::PlatformError> { Ok(Default::default()) }
    fn restore_preferences(&self, _: std::collections::HashMap<String, String>) -> Result<(), crate::PlatformError> { Ok(()) }
    fn tv_controls(&self) -> Result<crate::TvControls, crate::PlatformError> { Ok(crate::TvControls::default()) }
    fn run_tv_control(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn phone_view(&self, _: String) -> Result<String, crate::PlatformError> { Ok("{}".into()) }
    fn zone_clock(&self, _: String, _: i64, _: i64) -> Result<Option<crate::ZoneClock>, crate::PlatformError> { Ok(None) }
}

/// Remembers the keys and controls it is sent, in order.
#[derive(Default)]
struct Recorder(parking_lot::Mutex<Vec<String>>);

impl crate::Platform for Recorder {
    fn launch_app(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn view_uri(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn switch_input(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn tune(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn control(&self, command: String) -> Result<(), crate::PlatformError> {
        self.0.lock().push(format!("control {command}"));
        Ok(())
    }
    fn open_app_info(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn media_command(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn request_permission(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn play_stream(&self, _: String, _: String, _: Option<i64>, _: std::collections::HashMap<String, String>, _: bool) -> Result<(), crate::PlatformError> { Ok(()) }
    fn send_key(&self, key: String) -> Result<(), crate::PlatformError> {
        self.0.lock().push(format!("key {key}"));
        Ok(())
    }
    fn type_text(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn preferences(&self) -> Result<std::collections::HashMap<String, String>, crate::PlatformError> { Ok(Default::default()) }
    fn restore_preferences(&self, _: std::collections::HashMap<String, String>) -> Result<(), crate::PlatformError> { Ok(()) }
    fn tv_controls(&self) -> Result<crate::TvControls, crate::PlatformError> { Ok(crate::TvControls::default()) }
    fn run_tv_control(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn phone_view(&self, _: String) -> Result<String, crate::PlatformError> { Ok("{}".into()) }
    fn zone_clock(&self, zone: String, from_ms: i64, until_ms: i64) -> Result<Option<crate::ZoneClock>, crate::PlatformError> {
        self.0.lock().push(format!("zone {zone} from {from_ms} for {} days", (until_ms - crate::now_ms() + 3_600_000) / 86_400_000));
        let change = |at_ms: i64, offset_minutes: i32| crate::ZoneChange { at_ms, offset_minutes };
        match zone.as_str() {
            "America/New_York" => Ok(Some(crate::ZoneClock { first_offset_minutes: -300, changes: vec![change(1_805_007_600_000, -240), change(1_825_567_200_000, -300)] })),
            "Out/Of_Order" => Ok(Some(crate::ZoneClock { first_offset_minutes: 0, changes: vec![change(9, 60), change(5, 0)] })),
            "Broken/Zone" => Err(crate::PlatformError::Failed { detail: format!("no rules for {zone}") }),
            _ => Ok(None),
        }
    }
}

#[test]
fn a_plugin_that_asks_is_told_how_a_time_zone_s_clock_runs() {
    let dir = tempfile::tempdir().unwrap();
    let tv = Arc::new(Recorder::default());
    let core = crate::Core::open(test_config(dir.path()), tv.clone()).unwrap();
    let told = |zone: &str| core.inner.plugins.zone_answered(zone);
    let asked = || std::mem::take(&mut *tv.0.lock());
    let new_york = lounge_plugin_api::ZoneClock { first: -300, changes: vec![(1_805_007_600_000, -240), (1_825_567_200_000, -300)] };
    // The TV is asked once for the span from 1970 to ten years on, and its answer is remembered.
    assert_eq!((told("America/New_York"), told("America/New_York")), (Some(new_york.clone()), Some(new_york.clone())));
    assert_eq!(asked(), ["zone America/New_York from 0 for 3652 days"]);
    // So is a zone it does not know, and an answer that makes no sense is taken as none.
    assert_eq!((told("Nowhere/Known"), told("Nowhere/Known"), told("Out/Of_Order"), told("Out/Of_Order")), (None, None, None, None));
    assert_eq!(asked().len(), 2);
    // A zone the TV failed to answer for is asked after again.
    assert_eq!((told("Broken/Zone"), told("Broken/Zone")), (None, None));
    assert_eq!(asked().len(), 2);
    // After a day the TV is asked again.
    core.inner.plugins.age_zones(std::time::Duration::from_secs(25 * 3600), 0);
    assert_eq!(told("America/New_York"), Some(new_york.clone()));
    assert_eq!(asked().len(), 1);
    // An answer from when the TV's clock was a day behind still reaches far enough, and one
    // from when it was a month behind does not, so the TV is asked again.
    core.inner.plugins.age_zones(std::time::Duration::ZERO, 24 * 3_600_000);
    assert_eq!((told("America/New_York"), asked().len()), (Some(new_york.clone()), 0));
    core.inner.plugins.age_zones(std::time::Duration::ZERO, 30 * 24 * 3_600_000);
    assert_eq!((told("America/New_York"), told("America/New_York"), asked().len()), (Some(new_york.clone()), Some(new_york.clone()), 1));
    // Only so many zones are remembered, so a plugin cannot fill the memory with names.
    for n in 0..200 {
        told(&format!("Made/Up_{n}"));
    }
    assert!(core.inner.plugins.zones_remembered() <= 64);
    assert_eq!(told("America/New_York"), Some(new_york));
}

#[test]
fn a_plugin_that_asks_is_told_the_tv_s_clock_and_tier() {
    let dir = tempfile::tempdir().unwrap();
    let config = crate::CoreConfig { tier: crate::DeviceTier::B, utc_offset_minutes: 600, ..test_config(dir.path()) };
    let core = crate::Core::open(config, Arc::new(Quiet)).unwrap();
    let told = |key: &str| core.inner.plugins.answered("tv.example.any", key);
    assert_eq!((told(lounge_plugin_api::UTC_OFFSET_SETTING).as_deref(), told(lounge_plugin_api::TIER_SETTING).as_deref()), (Some("600"), Some("b")));
    // The offset follows the TV's clock as it changes, as at the turn of daylight saving.
    core.set_utc_offset_minutes(-210);
    assert_eq!(told(lounge_plugin_api::UTC_OFFSET_SETTING).as_deref(), Some("-210"));
    // The next change is told once the TV has said when it is, and not where there is none.
    assert_eq!(told(lounge_plugin_api::NEXT_UTC_OFFSET_SETTING), None);
    core.set_next_utc_offset(1_767_456_000_000, 660);
    assert_eq!(told(lounge_plugin_api::NEXT_UTC_OFFSET_SETTING).as_deref(), Some("1767456000000 660"));
    core.set_next_utc_offset(0, 0);
    assert_eq!(told(lounge_plugin_api::NEXT_UTC_OFFSET_SETTING), None);
    // The clock is the TV's own choice of twelve hours or twenty-four, and unknown until told.
    assert_eq!(told(lounge_plugin_api::CLOCK_SETTING), None);
    core.set_clock_24h(false);
    assert_eq!(told(lounge_plugin_api::CLOCK_SETTING).as_deref(), Some("12"));
    core.set_clock_24h(true);
    assert_eq!(told(lounge_plugin_api::CLOCK_SETTING).as_deref(), Some("24"));
}

#[test]
fn a_plugin_is_told_which_of_its_own_apps_are_on_the_tv_and_refreshed_when_that_changes() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let (media, other) = ("tv.example.media", "tv.example.other");
    {
        let mut state = core.inner.state.lock();
        for (id, for_apps) in [(media, vec!["tv.first", "tv.second"]), (other, vec![])] {
            let manifest = lounge_plugin_api::Manifest { id: id.into(), name: id.into(), version: "1".into(), for_apps: for_apps.into_iter().map(String::from).collect(), ..Default::default() };
            let row = lounge_store::PluginRow { id: id.into(), manifest_json: serde_json::to_string(&manifest).unwrap(), publisher: String::new(), enabled: true, built_in: false, installed_ms: 0, last_refresh_ms: Some(now_ms() - 60_000), last_error: None, last_success_ms: None };
            state.store.plugin_upsert(&row).unwrap();
        }
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
    }
    let app = |package: &str| crate::AppRecord { package: package.into(), activity: ".Main".into(), label: package.into(), banner_path: None, icon_path: None, is_game: false, is_leanback: true, installed_ms: 0, last_used_ms: None };
    let told = |plugin: &str| -> Vec<String> { serde_json::from_str(&core.inner.plugins.answered(plugin, lounge_plugin_api::APPS_SETTING).unwrap()).unwrap() };
    let arrives = |apps: Vec<crate::AppRecord>| crate::worker::ingest_apps(&core.inner, apps).unwrap();
    // Only the apps its manifest is for, in the manifest's order, and nothing of any other.
    arrives(vec![app("tv.unrelated"), app("tv.second"), app("tv.first")]);
    assert_eq!(told(media), ["tv.first", "tv.second"]);
    assert_eq!(told(other), Vec::<String>::new());
    // A plugin the TV does not have is told of none.
    assert_eq!(told("tv.example.unknown"), Vec::<String>::new());
    // Each refresh of these plugins fails, as they have no module, and logs a line.
    let refreshes = |plugin: &str| core.inner.plugins.logs(plugin).len();
    let wait_until = |done: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    // One of its apps going is a reason to refresh it; an unrelated app coming is not.
    let (before, quiet) = (refreshes(media), refreshes(other));
    arrives(vec![app("tv.unrelated"), app("tv.newcomer"), app("tv.second")]);
    assert_eq!(told(media), ["tv.second"]);
    wait_until(&|| refreshes(media) > before);
    assert!(refreshes(media) > before);
    let settled = refreshes(media);
    arrives(vec![app("tv.second"), app("tv.another")]);
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert_eq!((refreshes(media), refreshes(other)), (settled, quiet));
}

#[test]
fn a_plugin_is_told_which_of_its_own_rows_the_person_hid() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    // The second id begins with the first, so a row of one must never be read as the other's.
    // The third never reads its hidden rows.
    let (lights, more, quiet) = ("tv.example.lights", "tv.example.lights.more", "tv.example.quiet");
    let earlier = now_ms() - 60_000;
    {
        let mut state = core.inner.state.lock();
        for id in [lights, more, quiet] {
            let rows = ["scenes", "rooms"].map(|r| lounge_plugin_api::RowSpec { id: r.into(), title: r.into(), style: Default::default() }).to_vec();
            let manifest = lounge_plugin_api::Manifest { id: id.into(), name: id.into(), version: "1".into(), rows, ..Default::default() };
            let row = lounge_store::PluginRow { id: id.into(), manifest_json: serde_json::to_string(&manifest).unwrap(), publisher: String::new(), enabled: true, built_in: false, installed_ms: 0, last_refresh_ms: Some(earlier), last_error: None, last_success_ms: Some(earlier) };
            state.store.plugin_upsert(&row).unwrap();
        }
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
        // A row made at a refresh, whose id holds a comma and a colon.
        let kitchen = lounge_plugin_api::PublishedRow { id: "room:kitchen, hall".into(), title: "Kitchen".into(), style: None };
        plugins::keep_published_rows(&mut state, lights, vec![kitchen]);
    }
    let told = |plugin: &str| -> Vec<String> { serde_json::from_str(&core.inner.plugins.answered(plugin, lounge_plugin_api::HIDDEN_ROWS_SETTING).unwrap()).unwrap() };
    let row = |plugin: &str, id: &str| format!("plugin:{plugin}:{id}");
    let wait_until = |done: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    let settles = |plugin: &str, want: &[&str]| {
        wait_until(&|| told(plugin) == want);
        assert_eq!(told(plugin), want, "{plugin}");
    };
    // Each refresh of these plugins fails, as they have no module, and logs a line.
    let refreshes = |plugin: &str| core.inner.plugins.logs(plugin).len();
    // A plugin that has read the key is refreshed once for a burst of changes, and the one that never read it is not.
    let refreshed_once = |path: &str, before: usize| {
        wait_until(&|| refreshes(lights) > before);
        std::thread::sleep(plugins::ROWS_SETTLE + std::time::Duration::from_millis(500));
        assert_eq!((refreshes(lights), refreshes(quiet)), (before + 1, 0), "{path}");
    };
    assert!(told(lights).is_empty() && told(more).is_empty());

    // From the TV's row menu or Settings, a row made at a refresh as well as a declared one.
    for (id, shown) in [("room:kitchen, hall", false), ("scenes", false), ("scenes", true), ("scenes", false)] {
        core.command(if shown { crate::LayoutCommand::ShowRow { row_id: row(lights, id) } } else { crate::LayoutCommand::HideRow { row_id: row(lights, id) } });
    }
    core.command(crate::LayoutCommand::HideRow { row_id: row(quiet, "scenes") });
    core.command(crate::LayoutCommand::HideRow { row_id: row(more, "rooms") });
    settles(lights, &["room:kitchen, hall", "scenes"]);
    settles(more, &["rooms"]);
    refreshed_once("the TV", 0);
    core.command(crate::LayoutCommand::ShowRow { row_id: row(more, "rooms") });
    settles(more, &[]);
    core.command(crate::LayoutCommand::ShowRow { row_id: row(lights, "scenes") });
    settles(lights, &["room:kitchen, hall"]);

    // A home of apps alone keeps every one of the plugin's rows off it.
    core.command(crate::LayoutCommand::SetAppsOnly { on: true });
    settles(lights, &["room:kitchen, hall", "rooms", "scenes"]);
    settles(more, &["rooms", "scenes"]);
    core.command(crate::LayoutCommand::SetAppsOnly { on: false });
    settles(more, &[]);
    core.command(crate::LayoutCommand::ResetLayout);
    settles(lights, &[]);
    wait_until(&|| refreshes(lights) > 1);
    std::thread::sleep(plugins::ROWS_SETTLE + std::time::Duration::from_millis(500));

    // From the phone, which sends the whole of the rows' visibility.
    let before = refreshes(lights);
    let visibility = [(row(lights, "rooms"), false), (row(lights, "scenes"), true), (row(more, "scenes"), false), (row(quiet, "rooms"), false)].into_iter().collect();
    actions.set_layout(LayoutPatch { row_visibility: Some(visibility), ..LayoutPatch::default() }).unwrap();
    assert_eq!((told(lights), told(more)), (vec!["rooms".to_string()], vec!["scenes".to_string()]));
    refreshed_once("the phone", before);

    // From a restored backup.
    let before = refreshes(lights);
    let mut backup: serde_json::Value = serde_json::from_str(&actions.export_json()).unwrap();
    backup["plugins"] = serde_json::json!([]);
    backup["layout"]["row_visibility"] = serde_json::json!({ row(lights, "scenes"): false, row(quiet, "scenes"): false });
    actions.import_json(&backup.to_string()).unwrap();
    assert_eq!((told(lights), told(more)), (vec!["scenes".to_string()], Vec::new()));
    refreshed_once("a backup", before);
}

#[test]
fn a_backup_carries_no_notice_of_what_this_tv_lost() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    {
        let mut state = core.inner.state.lock();
        state.graph.layout.dismissed_notices.insert("notice:lost:home:1".into());
        state.graph.layout.dismissed_notices.insert("notice:tv_listings".into());
    }
    let backup: serde_json::Value = serde_json::from_str(&actions.export_json()).unwrap();
    assert_eq!(backup["layout"]["dismissed_notices"], serde_json::json!(["notice:tv_listings"]));

    // A backup from elsewhere that names one is restored without it, and this TV keeps its own.
    let mut other = backup.clone();
    other["layout"]["dismissed_notices"] = serde_json::json!(["notice:lost:buttons:1", "notice:plugins"]);
    actions.import_json(&other.to_string()).unwrap();
    let kept = core.inner.state.lock().graph.layout.dismissed_notices.clone();
    let want: std::collections::HashSet<String> = ["notice:lost:home:1", "notice:plugins"].iter().map(|s| s.to_string()).collect();
    assert_eq!(kept, want);
}

#[test]
fn the_lite_offer_s_dismissal_stays_on_this_tv() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    {
        let mut state = core.inner.state.lock();
        state.graph.layout.dismissed_notices.insert(crate::engine::NOTICE_LITE.into());
        state.graph.layout.dismissed_notices.insert("notice:tv_listings".into());
    }
    // Neither the phone's layout nor a backup is told of it.
    assert_eq!(layout_doc(&core.inner).dismissed_notices, vec!["notice:tv_listings".to_string()]);
    let backup: serde_json::Value = serde_json::from_str(&actions.export_json()).unwrap();
    assert_eq!(backup["layout"]["dismissed_notices"], serde_json::json!(["notice:tv_listings"]));

    // A backup that names it hides nothing here, and this TV keeps its own.
    let mut other = backup.clone();
    other["layout"]["dismissed_notices"] = serde_json::json!([crate::engine::NOTICE_LITE]);
    core.inner.state.lock().graph.layout.dismissed_notices.clear();
    actions.import_json(&other.to_string()).unwrap();
    assert!(core.inner.state.lock().graph.layout.dismissed_notices.is_empty());
}

#[test]
fn dismissing_the_lite_offer_on_the_phone_answers_it_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let until = |what: &str, ok: &dyn Fn(&crate::State) -> bool| {
        let started = std::time::Instant::now();
        while !ok(&core.inner.state.lock()) {
            assert!(started.elapsed() < std::time::Duration::from_secs(15), "timed out waiting for {what}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    core.set_lite_offer(true);
    until("the offer", &|s| s.lite_offer);

    let patch = LayoutPatch { dismissed_notices: Some(vec![engine::NOTICE_LITE.to_string()]), ..Default::default() };
    actions.set_layout(patch).unwrap();
    assert!(core.lite_offer_answered());

    core.command(crate::LayoutCommand::ResetLayout);
    core.set_lite_offer(true);
    // Jobs run in order, so once this app is in the graph the ones before it have been taken.
    core.ingest_apps(vec![crate::AppRecord {
        package: "tv.after".into(),
        activity: "tv.after.Main".into(),
        label: "After".into(),
        banner_path: None,
        icon_path: None,
        last_used_ms: None,
        installed_ms: 1,
        is_game: false,
        is_leanback: true,
    }]);
    until("the app after the reset", &|s| s.graph.get("app:tv.after").is_some());
    let state = core.inner.state.lock();
    assert!(state.graph.layout.dismissed_notices.is_empty());
    assert!(!state.lite_offer);
}

#[test]
fn a_phone_is_not_sent_the_screensaver_s_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let mut picture = lounge_graph::Item::content("plugin:tv.example.art:1", lounge_graph::ItemKind::Wallpaper, "plugin:tv.example.art", "A painting", lounge_graph::DeepLink::None);
    picture.artwork.wallpaper = Some("/art/painting.jpg".into());
    core.inner.state.lock().graph.replace_source("plugin:tv.example.art", vec![picture]);
    put_apps(&core, &[("tv.a", true)]);
    rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    assert_eq!(core.snapshot().wallpapers.len(), 1);
    let served: serde_json::Value = serde_json::from_str(&actions.snapshot_json()).unwrap();
    assert_eq!(served["wallpapers"], serde_json::json!([]));
    assert!(served["rows"].as_array().is_some_and(|rows| !rows.is_empty()));
    // The stored snapshot keeps them, for a screensaver that starts with the app.
    let (_, stored) = core.inner.state.lock().store.load_snapshot().unwrap().unwrap();
    assert!(stored.contains("/art/painting.jpg"));
}

#[test]
fn a_search_from_the_phone_brings_lounge_forward_first() {
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(Recorder::default());
    let core = crate::Core::open(test_config(dir.path()), platform.clone()).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };

    actions.search("bear").unwrap();
    assert_eq!(*platform.0.lock(), ["control search:bear"]);

    // Behind another app: Home first, and the search once Lounge is in front.
    platform.0.lock().clear();
    core.set_screen_state(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            assert_eq!(*platform.0.lock(), ["key home"]);
            core.set_screen_state(true);
        });
        actions.search("bear").unwrap();
    });
    assert_eq!(*platform.0.lock(), ["key home", "control search:bear"]);

    // When Lounge does not come forward, the phone is told where the search is.
    platform.0.lock().clear();
    core.set_screen_state(false);
    let err = actions.search("bear").unwrap_err();
    assert!(err.starts_with("The search is open in Lounge"), "{err}");
    assert_eq!(*platform.0.lock(), ["key home", "control search:bear"]);
}

/// A shell with settings of its own, which remembers what a restore handed it.
#[derive(Default)]
struct Settings {
    now: parking_lot::Mutex<std::collections::HashMap<String, String>>,
    restored: parking_lot::Mutex<Vec<std::collections::HashMap<String, String>>>,
}

impl crate::Platform for Settings {
    fn launch_app(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn view_uri(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn switch_input(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn tune(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn control(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn open_app_info(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn media_command(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn request_permission(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn play_stream(&self, _: String, _: String, _: Option<i64>, _: std::collections::HashMap<String, String>, _: bool) -> Result<(), crate::PlatformError> { Ok(()) }
    fn send_key(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn type_text(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn preferences(&self) -> Result<std::collections::HashMap<String, String>, crate::PlatformError> {
        Ok(self.now.lock().clone())
    }
    fn restore_preferences(&self, preferences: std::collections::HashMap<String, String>) -> Result<(), crate::PlatformError> {
        self.restored.lock().push(preferences);
        Ok(())
    }
    fn tv_controls(&self) -> Result<crate::TvControls, crate::PlatformError> { Ok(crate::TvControls::default()) }
    fn run_tv_control(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
    fn phone_view(&self, _: String) -> Result<String, crate::PlatformError> { Ok("{}".into()) }
    fn zone_clock(&self, _: String, _: i64, _: i64) -> Result<Option<crate::ZoneClock>, crate::PlatformError> { Ok(None) }
}

#[test]
fn a_backup_carries_the_tv_s_own_settings_and_a_restore_hands_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(Settings::default());
    platform.now.lock().extend([("theme".to_string(), "Opera".to_string()), ("sounds".to_string(), "false".to_string())]);
    let core = crate::Core::open(test_config(dir.path()), platform.clone()).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };

    let backup = actions.export_json();
    let read: serde_json::Value = serde_json::from_str(&backup).unwrap();
    assert_eq!(read["preferences"], serde_json::json!({"sounds": "false", "theme": "Opera"}));
    actions.import_json(&backup).unwrap();
    assert_eq!(platform.restored.lock().len(), 1);
    assert_eq!(platform.restored.lock()[0].get("theme").map(String::as_str), Some("Opera"));

    // A backup from before the settings were kept restores the layout and leaves them alone.
    let old = r#"{"version":1,"layout":{"hidden":[],"pinned_apps":["tv.a"],"row_order":[],"stage_pins":[]},"plugins":[]}"#;
    actions.import_json(old).unwrap();
    assert_eq!(platform.restored.lock().len(), 1);
    assert_eq!(core.inner.state.lock().graph.layout.pinned_apps, ["tv.a"]);

    // A value too long to be a setting never reaches the shell.
    let long = format!(r#"{{"version":1,"layout":{{"hidden":[],"pinned_apps":[],"row_order":[],"stage_pins":[]}},"plugins":[],"preferences":{{"theme":"Dusk","backdrop":"{}"}}}}"#, "x".repeat(backups::MAX_PREFERENCE_BYTES + 1));
    actions.import_json(&long).unwrap();
    let last = platform.restored.lock().last().cloned().unwrap();
    assert_eq!(last.keys().collect::<Vec<_>>(), ["theme"]);

    // A long list of apps is a setting like any other.
    let apps = (0..200).map(|n| format!("tv.example.some.long.package.name.app{n:03}")).collect::<Vec<_>>().join(",");
    let listed = format!(r#"{{"version":1,"layout":{{"hidden":[],"pinned_apps":[],"row_order":[],"stage_pins":[]}},"plugins":[],"preferences":{{"notifications_hidden":"{apps}"}}}}"#);
    actions.import_json(&listed).unwrap();
    assert_eq!(platform.restored.lock().last().unwrap().get("notifications_hidden"), Some(&apps));
}

#[test]
fn the_tv_reads_the_code_that_pairs_now_with_its_picture() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    start(&core.inner, 0).unwrap();
    assert_eq!(status(&core.inner).pairing, None);

    let made = |core: &crate::Core| core.inner.companion.lock().as_ref().unwrap().new_pairing("http://tv:8787", now_ms()).unwrap();
    let first = made(&core);
    let shown = status(&core.inner).pairing.unwrap();
    assert_eq!((shown.code.as_str(), shown.url.as_str()), (first.code.as_str(), first.url.as_str()));
    assert!(Path::new(&shown.qr_png_path).exists());
    // Read again, the same picture is kept rather than drawn anew.
    assert_eq!(status(&core.inner).pairing.unwrap().qr_png_path, shown.qr_png_path);

    // A new code's picture replaces the old one.
    made(&core);
    let next = status(&core.inner).pairing.unwrap();
    assert_ne!(next.qr_png_path, shown.qr_png_path);
    assert!(Path::new(&next.qr_png_path).exists() && !Path::new(&shown.qr_png_path).exists());
}

#[test]
fn a_plugin_that_will_not_install_says_why_in_the_host_s_own_words() {
    let no_room = lounge_plugins::PluginError::Io(std::io::Error::other("No space left on device (os error 28)")).to_string();
    assert_eq!(not_installed(no_room.clone()), no_room);
    let not_a_bundle = lounge_plugins::PluginError::Bundle("no manifest.json inside".into()).to_string();
    assert_eq!(not_installed(not_a_bundle.clone()), not_a_bundle);
    assert!(not_installed(lounge_plugins::PluginError::Signature.to_string()).starts_with("That plugin's signature doesn't check out"));
    // Text nobody worded never reaches the phone.
    for raw in ["No space left on device (os error 28)", "database is locked", "UNIQUE constraint failed: plugins.id"] {
        assert!(not_installed(raw.into()).starts_with("That file isn't a Lounge plugin"), "{raw}");
    }
}

#[test]
fn a_failed_tile_is_explained_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let platform_said = |detail: &str| CoreError::Platform { detail: detail.into() };
    assert_eq!(failed_to(&core.inner, "open:app:com.netflix.ninja", platform_said("No launch intent for com.netflix.ninja")), "Couldn't open that. Is its app still installed?");
    assert_eq!(failed_to(&core.inner, "media:tv.a:next", platform_said("That app is not playing anything")), "That app is not playing anything.");
    // What the TV says when Android would drop the start reaches the phone as written.
    let behind = "Lounge isn't on the TV's screen, and it can only open things from behind another app when it is the TV's home screen. Open Lounge on the TV, then try again.";
    assert_eq!(failed_to(&core.inner, "open:app:com.netflix.ninja", platform_said(behind)), behind);
    assert_eq!(
        failed_to(&core.inner, "open:wn:1", CoreError::UnknownAction { action: "open:wn:1".into() }),
        "That isn't on the TV's home screen any more. Choose it again from what the TV shows now."
    );
    // A title with a colon in it still makes a sentence the phone shows.
    let alien = lounge_graph::Item::content("wn:9", lounge_graph::ItemKind::Resume, "tvprovider", "Alien: Earth", lounge_graph::DeepLink::ViewUri("wn:9".into()));
    core.inner.state.lock().graph.replace_source("tvprovider", vec![alien]);
    let said = failed_to(&core.inner, "open:wn:9", platform_said("No Activity found to handle Intent { act=android.intent.action.VIEW }"));
    assert_eq!(said, "Couldn't open Alien: Earth. Is its app still installed?");
    assert!(reads_as_sentence(&said));
    let plugin_said = |detail: &str| CoreError::Plugin { detail: detail.into() };
    let jellyfin = "Jellyfin didn't answer at 192.168.0.20:8096. Check the server, then try again.";
    assert_eq!(failed_to(&core.inner, "open:plugin:jf:1", plugin_said(jellyfin)), jellyfin);
    assert_eq!(failed_to(&core.inner, "open:plugin:jf:1", plugin_said(plugins::NOT_RUNNING)), plugins::NOT_RUNNING);
    assert_eq!(failed_to(&core.inner, "open:plugin:jf:1", plugin_said("plugin thread is gone")), "The TV couldn't do that. Try it from the TV.");
}

pub(crate) fn test_config(dir: &std::path::Path) -> crate::CoreConfig {
    crate::CoreConfig {
        data_dir: dir.join("data").to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
        tier: crate::DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    }
}

/// Apps straight into the graph, with or without banners, then a rebuild.
fn put_apps(core: &crate::Core, apps: &[(&str, bool)]) {
    let items = apps
        .iter()
        .map(|(pkg, banner)| {
            let mut it = lounge_graph::Item::app(pkg, "Main", &pkg.to_uppercase());
            it.flags.has_banner = *banner;
            it
        })
        .collect();
    core.inner.state.lock().graph.replace_source("apps", items);
    core.inner.enqueue_job(worker::Job::Rebuild);
}

/// The row ids on the home once `pred` holds for them, or the last seen if it never does.
fn rows_when(core: &crate::Core, pred: impl Fn(&[String]) -> bool) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let ids: Vec<String> = core.snapshot().rows.iter().map(|r| r.id.clone()).collect();
        if pred(&ids) || std::time::Instant::now() > deadline {
            return ids;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

#[test]
fn a_hidden_row_leaves_the_home_and_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.a", true), ("tv.b", false)]);
    let rows = rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    assert!(rows.contains(&"apps".to_string()), "{rows:?}");

    core.command(crate::LayoutCommand::HideRow { row_id: "apps".into() });
    let rows = rows_when(&core, |ids| !ids.iter().any(|r| r == "apps"));
    assert!(!rows.contains(&"apps".to_string()), "{rows:?}");
    // Built all the same, so search still reaches its tiles.
    let aside: Vec<String> = core.snapshot().hidden_rows.iter().map(|r| r.id.clone()).collect();
    assert_eq!(aside, ["apps"]);
    let info = core.home_rows().into_iter().find(|r| r.id == "apps").unwrap();
    assert!(!info.shown && info.chosen);
    // Without usage access the row cannot follow what is opened, and says so.
    assert_eq!((info.count, info.detail.as_str()), (2, "Allow usage access in Settings to follow what you open"));
    let doc = CoreActions { inner: Arc::downgrade(&core.inner) }.layout();
    assert_eq!(doc.row_visibility.get("apps"), Some(&false));
    assert_eq!(doc.row_order.first().map(String::as_str), Some("continue"));

    core.command(crate::LayoutCommand::ShowRow { row_id: "apps".into() });
    let rows = rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    assert!(rows.contains(&"apps".to_string()), "{rows:?}");
}

#[test]
fn every_app_reaches_the_all_apps_screen() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.b", false), ("tv.a", true)]);
    rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    let snap = core.snapshot();
    // A to Z, with and without banners, and no row of them on the home.
    let all: Vec<&str> = snap.all_apps.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(all, ["app:tv.a", "app:tv.b"]);
    assert!(snap.rows.iter().all(|r| r.id != "allapps"));
    // Your apps holds the recent few, banner apps first while nothing has been opened, and
    // ends with the way to the rest.
    let apps = snap.rows.iter().find(|r| r.id == "apps").unwrap();
    let ids: Vec<&str> = apps.tiles.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["app:tv.a", "app:tv.b", "control:allapps"]);
    let last = apps.tiles.last().unwrap();
    assert_eq!((last.title.as_str(), last.subtitle.as_deref(), last.action.as_str()), ("All apps", Some("2 apps"), "control:allapps"));

    // A hidden app leaves Your apps but stays on the screen's list, marked hidden.
    core.command(crate::LayoutCommand::HideItem { id: "app:tv.b".into() });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !core.snapshot().all_apps.iter().any(|t| t.hidden) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    let snap = core.snapshot();
    assert_eq!(snap.all_apps.iter().map(|t| (t.id.as_str(), t.hidden)).collect::<Vec<_>>(), [("app:tv.a", false), ("app:tv.b", true)]);
    assert!(snap.rows.iter().find(|r| r.id == "apps").unwrap().tiles.iter().all(|t| t.id != "app:tv.b"));
    assert!(core.home_rows().iter().all(|r| r.id != "allapps"));
}

#[test]
fn a_muted_app_leaves_continue_watching_until_it_is_shown_again() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.canal", true)]);
    let watching = |id: &str, package: &str, title: &str, used: i64| {
        let mut it = lounge_graph::Item::content(id, lounge_graph::ItemKind::Resume, "tvprovider", title, lounge_graph::DeepLink::ViewUri(id.into()));
        it.owner = Some(package.into());
        it.last_used_ms = Some(used);
        it
    };
    core.inner.state.lock().graph.replace_source("tvprovider", vec![watching("wn:1", "tv.canal", "News", 20), watching("wn:2", "tv.plex", "Severance", 10)]);
    core.inner.enqueue_job(worker::Job::Rebuild);
    // What there is to continue, on the Stage strip and then in the row after it, once there
    // are `count` of them, or as last seen.
    let tiles_when = |count: usize| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let snap = core.snapshot();
            let row = snap.rows.iter().find(|r| r.id == "continue").map(|r| r.tiles.clone()).unwrap_or_default();
            let tiles: Vec<crate::Tile> = snap.stage.strip.iter().filter(|t| t.provider.is_some()).cloned().chain(row).collect();
            if tiles.len() == count || std::time::Instant::now() > deadline {
                return tiles;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    // Each tile names where it comes from: the app by its label, or by its package when it is gone.
    let tiles = tiles_when(2);
    let from: Vec<(Option<&str>, Option<&str>)> = tiles.iter().map(|t| (t.provider.as_deref(), t.provider_name.as_deref())).collect();
    assert_eq!(from, [(Some("tv.canal"), Some("TV.CANAL")), (Some("tv.plex"), Some("plex"))]);
    assert!(core.snapshot().stage.strip.iter().any(|t| t.provider.as_deref() == Some("tv.canal")));

    core.command(crate::LayoutCommand::MuteProvider { provider: "tv.canal".into() });
    assert_eq!(tiles_when(1).iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["wn:2"]);
    assert!(core.snapshot().stage.strip.iter().all(|t| t.provider.as_deref() != Some("tv.canal")));
    // Both stay listed, with what each brings and which is shown.
    let listed = |core: &crate::Core| core.continue_sources().into_iter().map(|s| (s.title, s.count, s.shown)).collect::<Vec<_>>();
    assert_eq!(listed(&core), [("plex".to_string(), 1, true), ("TV.CANAL".to_string(), 1, false)]);

    // The phone reads the same list and can empty it.
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let doc = actions.layout();
    assert_eq!(doc.muted_providers, ["tv.canal"]);
    assert_eq!(doc.continue_sources.iter().map(|s| (s.title.as_str(), s.shown)).collect::<Vec<_>>(), [("plex", true), ("TV.CANAL", false)]);
    // By the names the phone's page reads them under.
    let sent = serde_json::to_string(&doc).unwrap();
    assert!(sent.contains(r#""mutedProviders":["tv.canal"]"#) && sent.contains(r#""continueSources":[{"id":"tv.plex","title":"plex","iconPath":null,"count":1,"shown":true}"#), "{sent}");
    let tile = serde_json::to_string(&tiles_when(1)[0]).unwrap();
    assert!(tile.contains(r#""provider":"tv.plex","providerName":"plex""#), "{tile}");
    let doc = actions.set_layout(LayoutPatch { muted_providers: Some(Vec::new()), ..LayoutPatch::default() }).unwrap();
    assert!(doc.muted_providers.is_empty());
    assert_eq!(tiles_when(2).len(), 2);
    assert_eq!(listed(&core), [("plex".to_string(), 1, true), ("TV.CANAL".to_string(), 1, true)]);

    // An app left out stays listed while it brings nothing, so it can be shown again.
    core.command(crate::LayoutCommand::MuteProvider { provider: "tv.gone".into() });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while core.continue_sources().len() < 3 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert!(core.continue_sources().contains(&crate::SourceInfo { id: "tv.gone".into(), title: "gone".into(), icon_path: None, count: 0, shown: false }));
}

#[test]
fn a_plugin_is_known_by_its_icon_on_the_phone_and_as_a_source() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    put_apps(&core, &[("tv.plex", true)]);
    // One plugin with an icon of its own, one for an app on the TV, and one with neither.
    let own_dir = core.inner.plugins.plugin_dir("tv.example.own").unwrap();
    std::fs::create_dir_all(&own_dir).unwrap();
    let own_icon = own_dir.join("icon-0123456789abcdef.png");
    std::fs::write(&own_icon, b"\x89PNG a picture").unwrap();
    std::fs::write(own_dir.join("plugin.wasm"), b"a module").unwrap();
    {
        let mut state = core.inner.state.lock();
        let plex = state.graph.get("app:tv.plex").cloned().unwrap();
        state.graph.replace_source(&plex.source.clone(), vec![lounge_graph::Item { artwork: lounge_graph::Artwork { logo: Some("/art/plex.png".into()), ..plex.artwork.clone() }, ..plex }]);
        for (id, for_apps) in [("tv.example.own", vec![]), ("tv.example.forplex", vec!["tv.absent".to_string(), "tv.plex".to_string()]), ("tv.example.bare", vec![])] {
            let manifest = lounge_plugin_api::Manifest { id: id.into(), name: id.rsplit('.').next().unwrap().into(), version: "1".into(), for_apps, ..Default::default() };
            let row = lounge_store::PluginRow { id: id.into(), manifest_json: serde_json::to_string(&manifest).unwrap(), publisher: String::new(), enabled: true, built_in: false, installed_ms: 0, last_refresh_ms: None, last_error: None, last_success_ms: None };
            state.store.plugin_upsert(&row).unwrap();
            let source = format!("plugin:{id}");
            let mut watching = lounge_graph::Item::content(&format!("{source}:ep"), lounge_graph::ItemKind::Resume, &source, "An episode", lounge_graph::DeepLink::None);
            watching.last_used_ms = Some(10);
            state.graph.replace_source(&source, vec![watching]);
        }
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
    }
    let own = own_icon.to_string_lossy().into_owned();
    let expected = [("bare", None), ("forplex", Some("/art/plex.png")), ("own", Some(own.as_str()))];
    let mut listed: Vec<(String, Option<String>)> = core.plugins().into_iter().map(|p| (p.name, p.icon_path)).collect();
    listed.sort();
    assert_eq!(listed.iter().map(|(name, icon)| (name.as_str(), icon.as_deref())).collect::<Vec<_>>(), expected);
    let mut sources: Vec<(String, Option<String>)> = core.continue_sources().into_iter().map(|s| (s.title, s.icon_path)).collect();
    sources.sort();
    assert_eq!(sources.iter().map(|(name, icon)| (name.as_str(), icon.as_deref())).collect::<Vec<_>>(), expected);

    // The phone is told where the icon is and may fetch that file, and no other in the folder.
    let sent: serde_json::Value = serde_json::from_str(&actions.plugins_json()).unwrap();
    assert!(sent.as_array().unwrap().iter().any(|p| p["id"] == "tv.example.own" && p["iconPath"] == own.as_str()), "{sent}");
    let real = |file: &Path| std::fs::canonicalize(file).unwrap();
    assert!(actions.is_plugin_icon(&real(&own_icon)));
    assert!(!actions.is_plugin_icon(&real(&own_dir.join("plugin.wasm"))));
    assert!(!actions.is_plugin_icon(&real(dir.path())));
    // An icon in the folder of a plugin that is not installed is not served.
    let stray = core.inner.plugins.plugin_dir("tv.example.stray").unwrap();
    std::fs::create_dir_all(&stray).unwrap();
    std::fs::write(stray.join("icon-0123456789abcdef.png"), b"\x89PNG a picture").unwrap();
    assert!(!actions.is_plugin_icon(&real(&stray.join("icon-0123456789abcdef.png"))));
}

#[test]
fn a_phone_signs_a_plugin_out_and_is_told_when_it_can() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let signed = lounge_plugin_api::Manifest { id: "tv.example.plex".into(), name: "Plex".into(), version: "1".into(), sign_in_keys: vec!["account".into(), "servers".into()], ..Default::default() };
    let plain = lounge_plugin_api::Manifest { id: "tv.example.radio".into(), name: "Radio".into(), version: "1".into(), ..Default::default() };
    engine::wait_for_graph(&core.inner);
    {
        let mut state = core.inner.state.lock();
        for manifest in [&signed, &plain] {
            let row = lounge_store::PluginRow {
                id: manifest.id.clone(),
                manifest_json: serde_json::to_string(manifest).unwrap(),
                publisher: String::new(),
                enabled: false,
                built_in: true,
                installed_ms: 0,
                last_refresh_ms: None,
                last_error: None,
                last_success_ms: None,
            };
            state.store.plugin_upsert(&row).unwrap();
        }
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
        state.store.plugin_setting_set(&signed.id, "server", Some("http://192.168.0.10:32400")).unwrap();
        state.store.plugin_kv_set(&signed.id, "client", b"lounge-1", 8).unwrap();
    }
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let told = |id: &str| serde_json::from_str::<serde_json::Value>(&actions.plugins_json()).unwrap().as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["canSignOut"].clone();
    // A key that is not among the sign-in's says nothing of one.
    assert_eq!((told(&signed.id), told(&plain.id)), (serde_json::json!(false), serde_json::json!(false)));
    {
        let state = core.inner.state.lock();
        state.store.plugin_kv_set(&signed.id, "account", b"token", 8).unwrap();
        state.store.plugin_kv_set(&signed.id, "servers", b"[]", 8).unwrap();
        state.store.plugin_kv_set(&signed.id, lounge_plugin_api::CALLBACK_KEY, b"code=1", 8).unwrap();
    }
    assert_eq!(told(&signed.id), serde_json::json!(true));

    actions.plugin_command(&signed.id, "sign-out").unwrap();
    {
        let state = core.inner.state.lock();
        let kept = |key: &str| state.store.plugin_kv_get(&signed.id, key).unwrap();
        assert_eq!((kept("account"), kept("servers"), kept(lounge_plugin_api::CALLBACK_KEY)), (None, None, None));
        assert_eq!(kept("client"), Some(b"lounge-1".to_vec()));
        assert_eq!(state.store.plugin_setting(&signed.id, "server").unwrap().as_deref(), Some("http://192.168.0.10:32400"));
    }
    assert_eq!(told(&signed.id), serde_json::json!(false));
    // Asked again with nothing kept, it does the same and says nothing.
    actions.plugin_command(&signed.id, "sign-out").unwrap();

    assert_eq!(actions.plugin_command(&plain.id, "sign-out").unwrap_err(), "Radio keeps no sign-in on this TV.");
    assert_eq!(actions.plugin_command("tv.example.gone", "sign-out").unwrap_err(), "That plugin isn't installed any more.");
}

#[test]
fn a_plugin_waiting_on_the_person_shows_its_ask_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let manifest = lounge_plugin_api::Manifest { id: "tv.example.plex".into(), name: "Plex".into(), version: "1".into(), ..Default::default() };
    let said = "Sign in: on your phone open plex.tv/link and enter 25Q4, then press Refresh now here.";
    // Past the refreshes queued as Lounge opens, which would try this plugin again.
    engine::wait_for_graph(&core.inner);
    {
        let mut state = core.inner.state.lock();
        let row = lounge_store::PluginRow {
            id: manifest.id.clone(),
            manifest_json: serde_json::to_string(&manifest).unwrap(),
            publisher: String::new(),
            enabled: true,
            built_in: true,
            installed_ms: 0,
            last_refresh_ms: Some(1),
            last_error: Some(said.into()),
            last_success_ms: None,
        };
        state.store.plugin_upsert(&row).unwrap();
        // Refreshed just now, so the refresh thread leaves it alone for the length of the test.
        state.store.plugin_set_refresh(&row.id, now_ms(), Some(said)).unwrap();
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
    }
    // Until a plugin is refreshed again only the sentence is left.
    let info = core.plugins().remove(0);
    assert_eq!((info.last_error.as_deref(), info.ask), (Some(said), None));

    let ask = lounge_plugin_api::Ask { say: said.into(), link: Some("plex.tv/link".into()), code: Some("25Q4".into()), after: None, watch: true, code_key: Some("pin".into()) };
    core.inner.plugins.asks.lock().insert(manifest.id.clone(), plugins::PendingAsk { ask, since_ms: 0, first_ms: now_ms(), watch: None });
    let info = core.plugins().remove(0);
    assert_eq!(info.last_error, None);
    let shown = info.ask.unwrap();
    assert_eq!((shown.link.as_deref(), shown.code.as_deref()), (Some("https://plex.tv/link"), Some("25Q4")));
    assert!(shown.qr_png_path.is_some_and(|p| std::path::Path::new(&p).exists()));
    // The phone is told the same, under the names its page reads.
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let sent = actions.plugins_json();
    assert!(sent.contains(r#""ask":{"say":"Sign in: on your phone open plex.tv/link"#) && sent.contains(r#""linkText":"plex.tv/link","code":"25Q4""#), "{sent}");
    assert!(sent.contains(r#""newCode":true,"watched":true"#), "{sent}");

    // A page open on the phone keeps the watch from lapsing.
    {
        let mut asks = core.inner.plugins.asks.lock();
        let pending = asks.get_mut(&manifest.id).unwrap();
        pending.since_ms = now_ms() - 60_000;
        pending.watch = Some(9);
    }
    actions.plugin_command(&manifest.id, "watch").unwrap();
    assert!(core.inner.plugins.asks.lock().get(&manifest.id).is_some_and(|p| now_ms() - p.since_ms < 30_000));

    // Asked for a new code, the TV drops the one the plugin keeps and nothing else of its.
    {
        let state = core.inner.state.lock();
        state.store.plugin_kv_set(&manifest.id, "pin", b"25Q4", 8).unwrap();
        state.store.plugin_kv_set(&manifest.id, "account", b"token", 8).unwrap();
    }
    actions.plugin_command(&manifest.id, "new-code").unwrap();
    {
        let state = core.inner.state.lock();
        assert_eq!(state.store.plugin_kv_get(&manifest.id, "pin").unwrap(), None);
        assert_eq!(state.store.plugin_kv_get(&manifest.id, "account").unwrap().as_deref(), Some(&b"token"[..]));
    }

    // Turned off, it waits on no one.
    core.set_plugin_enabled(manifest.id.clone(), false);
    assert_eq!(core.plugins().remove(0).ask, None);
}

#[test]
fn what_the_phone_hides_or_shows_is_passed_to_the_plugin_whose_item_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    // A plugin that asks to be told, with two items and no module on disk: word to it
    // fails, and its log says what the word was.
    let manifest = lounge_plugin_api::Manifest { id: "tv.example.tracker".into(), name: "Tracker".into(), version: "1".into(), told: true, ..Default::default() };
    {
        let mut state = core.inner.state.lock();
        let row = lounge_store::PluginRow { id: manifest.id.clone(), manifest_json: serde_json::to_string(&manifest).unwrap(), publisher: String::new(), enabled: true, built_in: false, installed_ms: 0, last_refresh_ms: None, last_error: None, last_success_ms: None };
        state.store.plugin_upsert(&row).unwrap();
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
        let item = |id: &str| lounge_graph::Item::content(&format!("plugin:tv.example.tracker:{id}"), lounge_graph::ItemKind::Program, "plugin:tv.example.tracker", id, lounge_graph::DeepLink::None);
        state.graph.replace_source("plugin:tv.example.tracker", vec![item("film"), item("show")]);
    }
    let told = || core.plugin_log("tv.example.tracker".into()).into_iter().filter(|line| line.contains("told: ")).map(|line| line.split_once("told: ").unwrap().1.split(',').next().unwrap().to_string()).collect::<Vec<_>>();
    let patch = |hide: &[&str], show: &[&str]| {
        let ids = |ids: &[&str]| Some(ids.iter().map(|id| id.to_string()).collect());
        actions.set_layout(LayoutPatch { hide: ids(hide), show: ids(show), ..LayoutPatch::default() }).unwrap()
    };
    let wait = |lines: usize| {
        let started = std::time::Instant::now();
        while told().len() < lines && started.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    patch(&["plugin:tv.example.tracker:film", "app:tv.other"], &[]);
    wait(1);
    assert_eq!(told(), ["film hidden"]);
    // Meanwhile the TV hides another, which the phone's page has not read.
    core.command(crate::LayoutCommand::HideItem { id: "plugin:tv.example.tracker:show".into() });
    wait(2);
    // The phone shows the first again. It names that item alone, so the other stays hidden
    // and nobody is told it was shown. Hiding what is hidden already tells nobody either.
    let doc = patch(&["plugin:tv.example.tracker:show"], &["plugin:tv.example.tracker:film"]);
    wait(3);
    assert_eq!(told(), ["film hidden", "show hidden", "film shown"]);
    let mut hidden = doc.hidden.clone();
    hidden.sort();
    assert_eq!(hidden, ["app:tv.other", "plugin:tv.example.tracker:show"]);

    // An item the plugin never published cannot be hidden from the phone, so showing it
    // again tells nobody.
    let doc = patch(&["plugin:tv.example.tracker:made-up"], &[]);
    assert!(!doc.hidden.iter().any(|id| id.ends_with(":made-up")), "{:?}", doc.hidden);
    patch(&[], &["plugin:tv.example.tracker:made-up"]);
    // A hidden item named both ways is left hidden.
    patch(&["plugin:tv.example.tracker:film"], &[]);
    wait(4);
    let doc = patch(&["plugin:tv.example.tracker:film"], &["plugin:tv.example.tracker:film"]);
    assert!(doc.hidden.contains(&"plugin:tv.example.tracker:film".to_string()), "{:?}", doc.hidden);
    // A page from before sends its whole list, and is asked to load again.
    let stale = actions.set_layout(LayoutPatch { hidden: Some(Vec::new()), ..LayoutPatch::default() }).unwrap_err();
    assert!(stale.contains("Reload it"), "{stale}");
    assert!(actions.layout().hidden.contains(&"plugin:tv.example.tracker:show".to_string()));
    // Word of one more press arrives, and none of the steps above came before it.
    patch(&[], &["plugin:tv.example.tracker:film"]);
    wait(5);
    assert_eq!(told(), ["film hidden", "show hidden", "film shown", "film hidden", "film shown"]);
}

#[test]
fn a_live_picture_s_headers_are_kept_only_for_a_plugin_that_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let id = "tv.example.cams";
    let manifest = lounge_plugin_api::Manifest { id: id.into(), name: "Cameras".into(), version: "1".into(), ..Default::default() };
    {
        let mut state = core.inner.state.lock();
        let row = lounge_store::PluginRow { id: id.into(), manifest_json: serde_json::to_string(&manifest).unwrap(), publisher: String::new(), enabled: true, built_in: false, installed_ms: 0, last_refresh_ms: None, last_error: None, last_success_ms: None };
        state.store.plugin_upsert(&row).unwrap();
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
    }
    // A press that hands a phone a live picture, and a search that found one behind a key.
    let press = |url: &str| engine::dispatch_for(&core.inner, lounge_graph::DeepLink::Control(worker::live_control(id, "Door", url)), true).unwrap();
    let search = |url: &str| {
        let item = lounge_plugin_api::Item { id: url.into(), action: lounge_plugin_api::Action::live(url, "Yard").header("X-Key", "yard"), ..Default::default() };
        let found = plugins::SearchGroup { place: 0, plugin: id.into(), plugin_name: "Cameras".into(), items: vec![plugins::ReadyItem { item, poster: None, thumbnail: None, logo: None }] };
        plugins::note_found_live(&core.inner, &[found], std::time::Instant::now());
    };
    let key = |url: &str| core.inner.plugins.live_headers(id, url).get("X-Key").cloned();
    press("http://cam/door");
    search("http://cam/yard");
    assert_eq!(core.inner.plugins.live_action(id, "http://cam/door").as_deref(), Some(""));
    assert_eq!(key("http://cam/yard").as_deref(), Some("yard"));
    // Once it is turned off, a press or a search that ends afterwards leaves nothing behind.
    core.set_plugin_enabled(id.into(), false);
    press("http://cam/porch");
    search("http://cam/gate");
    assert_eq!(core.inner.plugins.live_action(id, "http://cam/porch"), None);
    assert_eq!(key("http://cam/gate"), None);
}

#[test]
fn a_plugin_is_suggested_while_its_app_is_on_the_tv_and_it_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let manifest = lounge_plugin_api::Manifest { id: "tv.example.plex".into(), name: "Plex".into(), version: "1".into(), for_apps: vec!["tv.plex".into()], ..Default::default() };
    {
        let mut state = core.inner.state.lock();
        let row = lounge_store::PluginRow {
            id: manifest.id.clone(),
            manifest_json: serde_json::to_string(&manifest).unwrap(),
            publisher: String::new(),
            enabled: false,
            built_in: true,
            installed_ms: 0,
            last_refresh_ms: None,
            last_error: None,
            last_success_ms: None,
        };
        state.store.plugin_upsert(&row).unwrap();
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
    }
    let suggested = |ids: &[String]| ids.iter().any(|r| r == "notice:plugins");
    // Nothing is suggested while the app is not on the TV.
    put_apps(&core, &[("tv.other", true)]);
    assert!(!suggested(&rows_when(&core, |ids| ids.iter().any(|r| r == "apps"))));

    put_apps(&core, &[("tv.other", true), ("tv.plex", true)]);
    assert!(suggested(&rows_when(&core, suggested)));
    let tile = core.snapshot().rows.iter().find(|r| r.id == "notice:plugins").unwrap().tiles[0].clone();
    assert_eq!((tile.id.as_str(), tile.title.as_str(), tile.action.as_str()), ("notice:plugin:tv.example.plex", "Set up Plex", "control:plugin:tv.example.plex"));
    assert_eq!(tile.subtitle.as_deref(), Some("See what you were watching"));

    // Dismissed, it stays away; so does one the person turns off themselves.
    core.command(crate::LayoutCommand::DismissNotice { id: tile.id.clone() });
    assert!(!suggested(&rows_when(&core, |ids| !suggested(ids))));
    core.command(crate::LayoutCommand::ResetLayout);
    assert!(suggested(&rows_when(&core, suggested)));
    core.set_plugin_enabled("tv.example.plex".into(), false);
    assert!(!suggested(&rows_when(&core, |ids| !suggested(ids))));
    assert!(core.inner.state.lock().graph.layout.dismissed_notices.contains("notice:plugin:tv.example.plex"));

    // The phone can dismiss it as well.
    core.command(crate::LayoutCommand::ResetLayout);
    assert!(suggested(&rows_when(&core, suggested)));
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let doc = actions.set_layout(LayoutPatch { dismissed_notices: Some(vec![tile.id.clone()]), ..LayoutPatch::default() }).unwrap();
    assert_eq!(doc.dismissed_notices, [tile.id.as_str()]);
    assert!(!suggested(&rows_when(&core, |ids| !suggested(ids))));

    // Turned on, it needs no suggesting.
    core.command(crate::LayoutCommand::ResetLayout);
    assert!(suggested(&rows_when(&core, suggested)));
    core.inner.state.lock().plugins[0].enabled = true;
    core.inner.enqueue_job(worker::Job::Rebuild);
    assert!(!suggested(&rows_when(&core, |ids| !suggested(ids))));
}

#[test]
fn the_way_to_all_apps_survives_an_empty_or_hidden_your_apps() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.a", true), ("tv.b", false)]);
    rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    // Pins only, with nothing pinned: the row stands with just the All apps tile.
    core.command(crate::LayoutCommand::SetRecentApps { count: 0 });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let snap = core.snapshot();
        let apps = snap.rows.iter().find(|r| r.id == "apps");
        if apps.is_some_and(|r| r.tiles.len() == 1) || std::time::Instant::now() > deadline {
            let row = apps.expect("Your apps row");
            assert_eq!(row.tiles.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["control:allapps"]);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    // Hidden altogether: the Stage strip ends with the tile instead.
    core.command(crate::LayoutCommand::HideRow { row_id: "apps".into() });
    rows_when(&core, |ids| !ids.iter().any(|r| r == "apps"));
    let snap = core.snapshot();
    assert_eq!(snap.stage.strip.last().map(|t| t.id.as_str()), Some("control:allapps"));
    assert_eq!(snap.stage.spotlights.last().map(|s| s.title.as_str()), Some("All apps"));
}

#[test]
fn a_playing_app_does_not_republish_the_home_every_tick() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.a", true), ("tv.b", true)]);
    rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    core.report_usage(vec![crate::AppUsage { package: "tv.a".into(), last_used_ms: 1_000 }]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while core.snapshot().all_apps.iter().find(|t| t.id == "app:tv.a").and_then(|t| t.opened_rank) != Some(0) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    let before = core.snapshot();
    assert_eq!(before.all_apps.iter().find(|t| t.id == "app:tv.a").and_then(|t| t.opened_rank), Some(0));
    // The same app, used again a moment later: the order is unchanged, so the tiles are too.
    core.report_usage(vec![crate::AppUsage { package: "tv.a".into(), last_used_ms: 2_000 }]);
    std::thread::sleep(std::time::Duration::from_millis(600));
    let after = core.snapshot();
    assert_eq!(after.all_apps, before.all_apps);
    assert_eq!(after.rows, before.rows);
}

#[test]
fn a_moved_row_gets_an_order_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.a", true), ("tv.b", false)]);
    rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    core.command(crate::LayoutCommand::MoveRow { row_id: "apps".into(), to_index: 0 });
    let rows = rows_when(&core, |ids| ids.first().is_some_and(|r| r == "apps"));
    assert_eq!(rows.first().map(String::as_str), Some("apps"), "{rows:?}");
    let order = core.home_rows().into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(order[..3], ["apps", "continue", "games"]);

    // A row that cannot be built now is neither listed nor forgotten.
    core.command(crate::LayoutCommand::SetRowOrder { row_ids: vec!["plugin:gone:recent".into(), "games".into(), "continue".into()] });
    // Continue watching stands in as its notice tile while TV listings are off.
    let rows = rows_when(&core, |ids| ids.first().is_some_and(|r| r == "notice:tv_listings"));
    assert_eq!(rows.first().map(String::as_str), Some("notice:tv_listings"), "{rows:?}");
    assert!(core.home_rows().iter().all(|r| r.id != "plugin:gone:recent"));
    core.command(crate::LayoutCommand::MoveRow { row_id: "apps".into(), to_index: 0 });
    rows_when(&core, |ids| ids.first().is_some_and(|r| r == "apps"));
    let saved = core.inner.state.lock().graph.layout.row_order.clone();
    assert_eq!(saved.first().map(String::as_str), Some("apps"));
    assert!(saved.contains(&"plugin:gone:recent".to_string()), "{saved:?}");
}

#[test]
fn the_phone_changes_one_group_and_leaves_those_it_has_not_heard_of() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.a", true), ("tv.b", true)]);
    rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let group = |id: &str, name: &str, apps: &[&str]| GroupRef { id: id.into(), name: name.into(), apps: apps.iter().map(|a| a.to_string()).collect() };
    let send = |groups: Vec<GroupRef>, gone: Vec<&str>| {
        let patch = LayoutPatch { groups: Some(groups), deleted_groups: Some(gone.into_iter().map(String::from).collect()), ..LayoutPatch::default() };
        actions.set_layout(patch).unwrap().groups
    };
    let made = LayoutPatch { new_groups: Some(vec![group("p1", "Sport", &["tv.a"])]), ..LayoutPatch::default() };
    assert_eq!(actions.set_layout(made).unwrap().groups, vec![group("p1", "Sport", &["tv.a"])]);
    // One made on the TV since the phone last read the layout.
    core.inner.state.lock().graph.create_group("Kids", None);
    let after = send(vec![group("p1", " ", &["tv.a", "tv.b"])], vec![]);
    assert_eq!(after, vec![group("p1", "Sport", &["tv.a", "tv.b"]), group("g1", "Kids", &[])]);
    // Its row is listed for the phone's own editor, and deleting takes it away.
    assert!(actions.layout().available_rows.iter().any(|r| r.id == "group:p1" && r.title == "Sport"));
    assert_eq!(send(vec![], vec!["p1"]), vec![group("g1", "Kids", &[])]);
    assert!(!actions.layout().row_order.contains(&"group:p1".to_string()));
    // A page that is behind changes a group deleted on the TV, and it stays deleted.
    assert_eq!(send(vec![group("p1", "Sport", &["tv.b"])], vec![]), vec![group("g1", "Kids", &[])]);
}

#[test]
fn the_phone_can_hide_a_row_and_sees_every_app() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    put_apps(&core, &[("tv.a", true), ("tv.b", false)]);
    rows_when(&core, |ids| ids.iter().any(|r| r == "apps"));
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let mut visibility = std::collections::HashMap::new();
    visibility.insert("games".to_string(), false);
    let doc = actions.set_layout(LayoutPatch { row_visibility: Some(visibility), ..LayoutPatch::default() }).unwrap();
    assert_eq!(doc.row_visibility.get("games"), Some(&false));
    assert!(!doc.available_rows.iter().find(|r| r.id == "games").unwrap().shown);
    let mut apps: Vec<&str> = doc.apps.iter().map(|a| a.package.as_str()).collect();
    apps.sort();
    assert_eq!(apps, ["tv.a", "tv.b"]);
    assert!(doc.apps.iter().all(|a| !a.pinned));
}

#[test]
fn a_plugin_with_a_setting_still_to_fill_in_is_not_turned_on_from_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let mut manifest = lounge_plugin_api::Manifest { id: "tv.example.media".into(), name: "Media".into(), version: "1".into(), ..Default::default() };
    manifest.settings.push(lounge_plugin_api::SettingSpec { key: "server".into(), label: "Server".into(), kind: lounge_plugin_api::SettingKind::Url, required: true, ..Default::default() });
    {
        let mut state = core.inner.state.lock();
        let row = lounge_store::PluginRow {
            id: manifest.id.clone(),
            manifest_json: serde_json::to_string(&manifest).unwrap(),
            publisher: String::new(),
            enabled: false,
            built_in: true,
            installed_ms: 0,
            last_refresh_ms: None,
            last_error: None,
            last_success_ms: None,
        };
        state.store.plugin_upsert(&row).unwrap();
        let rows = state.store.plugins().unwrap();
        state.plugins = plugins::entries_from_rows(&rows);
    }
    let on = |core: &crate::Core| core.plugins().iter().any(|p| p.id == "tv.example.media" && p.enabled);
    assert_eq!(actions.plugin_command("tv.example.media", "enable").unwrap_err(), "Fill in the settings, then turn it on.");
    assert!(!on(&core));
    actions.set_plugin_setting("tv.example.media", "server", Some("http://192.168.0.10:8096".into())).unwrap();
    actions.plugin_command("tv.example.media", "enable").unwrap();
    assert!(on(&core));
}

#[test]
fn a_yes_runs_only_the_action_and_question_it_was_given_for() {
    use crate::PluginSheetRowKind as Kind;
    let sheet = |action: &str, ask: &str| crate::PluginSheet {
        title: "Garage".into(),
        subtitle: None,
        footnote: None,
        rows: vec![crate::PluginSheetRow { id: "door".into(), title: "Door".into(), glyph: None, subtitle: None, value: None, on: None, kind: Kind::Confirm { action: action.into(), ask: ask.into() } }],
    };
    let closing = sheet("close", "Are you sure?");
    let mark = phone_sheet(&closing)["rows"][0]["mark"].as_str().unwrap().to_string();
    assert_eq!(row_action(&closing, "door", "confirmed", Some(&mark)).as_deref(), Some("close"));
    // The row comes to open the door with the same words, or to close it with other words.
    assert_eq!(row_action(&sheet("open", "Are you sure?"), "door", "confirmed", Some(&mark)), None);
    assert_eq!(row_action(&sheet("close", "Close it now?"), "door", "confirmed", Some(&mark)), None);
    assert_eq!(row_action(&closing, "door", "press", Some(&mark)), None);
}

#[test]
fn a_layout_that_cannot_be_saved_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let backup = actions.export_json();

    let db = rusqlite::Connection::open(data_dir.join(crate::DB_FILE)).unwrap();
    db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse_insert BEFORE INSERT ON layout BEGIN SELECT RAISE(FAIL, 'refused'); END;
             CREATE TRIGGER refuse_update BEFORE UPDATE ON layout BEGIN SELECT RAISE(FAIL, 'refused'); END;",
    )
    .unwrap();

    let patch = LayoutPatch { hide: Some(vec!["apps".into()]), pinned_apps: Some(vec!["tv.example".into()]), ..LayoutPatch::default() };
    assert!(actions.set_layout(patch).is_err());
    let after = actions.layout();
    assert!(after.hidden.is_empty() && after.pinned_apps.is_empty(), "{after:?}");

    let mut restored: serde_json::Value = serde_json::from_str(&backup).unwrap();
    restored["layout"]["pinned_apps"] = serde_json::json!(["tv.example"]);
    assert!(actions.import_json(&restored.to_string()).is_err());
    assert!(actions.layout().pinned_apps.is_empty());
}

#[test]
fn the_apps_of_kids_mode_are_changed_one_at_a_time_and_not_at_all_when_they_cannot_be_kept() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    core.set_kids_apps(vec!["tv.a".into()]).unwrap();
    // One app goes in and comes out of the list as it stands, whatever else changed it meanwhile.
    core.allow_kids_app("tv.b".into(), true).unwrap();
    core.set_kids_apps(vec!["tv.a".into(), "tv.b".into(), "tv.phone".into()]).unwrap();
    core.allow_kids_app("tv.a".into(), false).unwrap();
    core.allow_kids_app("tv.b".into(), true).unwrap();
    assert_eq!(core.kids_status().apps, ["tv.phone", "tv.b"]);

    let db = rusqlite::Connection::open(data_dir.join(crate::DB_FILE)).unwrap();
    db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse_insert BEFORE INSERT ON layout BEGIN SELECT RAISE(FAIL, 'refused'); END;
             CREATE TRIGGER refuse_update BEFORE UPDATE ON layout BEGIN SELECT RAISE(FAIL, 'refused'); END;",
    )
    .unwrap();
    // A list the TV cannot keep is said so, by each way of changing it, and the one it holds stays.
    let not_saved = "The TV couldn't save that. Check it has free space, then try again.";
    assert!(core.allow_kids_app("tv.c".into(), true).unwrap_err().to_string().contains(not_saved));
    assert!(core.set_kids_apps(vec!["tv.c".into()]).unwrap_err().to_string().contains(not_saved));
    let change: lounge_companion::KidsChange = serde_json::from_str(r#"{"apps":["tv.c"]}"#).unwrap();
    assert_eq!(actions.set_kids(change).unwrap_err(), not_saved);
    assert_eq!(core.kids_status().apps, ["tv.phone", "tv.b"]);
}

#[test]
fn a_restore_leaves_a_plugin_off_while_its_update_asks_for_more() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(test_config(dir.path()), Arc::new(Quiet)).unwrap();
    let actions = CoreActions { inner: Arc::downgrade(&core.inner) };
    let id = "tv.example.media";
    let manifest = lounge_plugin_api::Manifest { id: id.into(), name: "Media".into(), version: "1".into(), ..Default::default() };
    let hold = |reach: &[String]| plugins::set_held_back(&core.inner.state.lock().store, id, reach);
    {
        let mut state = core.inner.state.lock();
        let row = lounge_store::PluginRow { id: id.into(), manifest_json: serde_json::to_string(&manifest).unwrap(), publisher: String::new(), enabled: true, built_in: false, installed_ms: 0, last_refresh_ms: Some(now_ms()), last_error: None, last_success_ms: None };
        state.store.plugin_upsert(&row).unwrap();
        state.plugins = plugins::entries_from_rows(&state.store.plugins().unwrap());
    }
    let backup = actions.export_json();
    core.inner.plugin_set_enabled(id, false);
    hold(&["new.example".into()]);
    actions.import_json(&backup).unwrap();
    let plugin = core.plugins().remove(0);
    assert!(!plugin.enabled && !plugin.update_asks_to_reach.is_empty(), "{plugin:?}");
    // With nothing left to ask, a restore turns it on as it was.
    hold(&[]);
    actions.import_json(&backup).unwrap();
    assert!(core.plugins().remove(0).enabled);
}
