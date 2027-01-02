use super::*;

fn config() -> CoreConfig {
    CoreConfig {
        data_dir: String::new(),
        cache_dir: String::new(),
        tier: crate::DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    }
}

pub(crate) fn state(graph: Graph, plugins: Vec<crate::plugins::PluginEntry>) -> State {
    State {
        graph,
        store: lounge_store::Store::open_in_memory().unwrap(),
        revision: 1,
        art_dir: std::path::PathBuf::new(),
        art_threads: 1,
        art_pool: None,
        permissions: crate::Permissions { tv_listings: true, notifications: true, usage: true },
        now_playing: None,
        update: None,
        lost: None,
        lite_offer: false,
        damage: None,
        loaded: true,
        plugins,
        habits: Default::default(),
        playing: Default::default(),
        pending_art: Default::default(),
        last_previews: Vec::new(),
        clock_24h: false,
        last_inputs: Vec::new(),
        stored_rows: Default::default(),
        published_rows: Default::default(),
        stored_sessions: Default::default(),
        kids: Default::default(),
        ahead_since: None,
    }
}

/// A resume point from `app`, watched `ago` before now.
fn resume(id: &str, app: &str, ago: i64) -> Item {
    let mut it = Item::content(id, ItemKind::Resume, "tvprovider", id, DeepLink::ViewUri(format!("app://{id}")));
    it.owner = Some(app.into());
    it.last_used_ms = Some(now_ms() - ago);
    it
}

/// A programme `app` put in its preview channel `channel`, which it calls `name`.
fn preview(id: &str, app: &str, channel: i64, name: &str) -> Item {
    let mut it = Item::content(id, ItemKind::Program, "tvprovider", id, DeepLink::ViewUri(format!("app://{id}")));
    it.owner = Some(app.into());
    it.channel_id = Some(channel);
    it.channel_name = Some(name.into());
    it
}

#[test]
fn a_chinese_name_says_its_app_without_spaces_around_it() {
    assert!(says("爱奇艺推荐", "爱奇艺") && says("来自爱奇艺的推荐", "爱奇艺") && says("TED演讲", "TED"));
    assert!(says("7PLUS: Featured", "7plus") && says("New on TED", "TED") && !says("Curated talks", "TED") && !says("推荐", "爱奇艺"));
}

#[test]
fn a_channel_is_named_with_the_app_it_comes_from() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("org.smarttube.stable", "Main", "SmartTube"), Item::app("tv.seven", "Main", "7plus"), Item::app("com.ted", "Main", "TED")]);
    g.replace_source(
        "tvprovider",
        vec![
            preview("preview:1", "org.smarttube.stable", 1, "Recommended"),
            preview("preview:2", "tv.seven", 2, "7PLUS: Featured Shows"),
            preview("preview:3", "tv.gone", 3, "Trending"),
            preview("preview:4", "org.smarttube.stable", 4, " "),
            // A name only says its app in words of their own.
            preview("preview:5", "com.ted", 5, "Curated talks"),
            preview("preview:6", "com.ted", 6, "New on TED"),
        ],
    );
    g.layout.enabled_channels.extend(1..=6);
    let s = state(g, Vec::new());
    let named = ["SmartTube: Recommended", "7PLUS: Featured Shows", "Trending", "SmartTube: Channel 4", "TED: Curated talks", "New on TED"];
    // The same name heads the row on the home and lists it in the row editor.
    let snap = build(&s, &config(), 0);
    let infos = row_infos(&s, &config());
    for (id, name) in (1..=6).zip(named) {
        let row = format!("channel:{id}");
        assert_eq!(snap.rows.iter().find(|r| r.id == row).map(|r| r.title.as_str()), Some(name));
        assert_eq!(infos.iter().find(|r| r.id == row).map(|r| r.title.as_str()), Some(name));
    }
}

#[test]
fn continue_watching_starts_after_what_the_stage_shows() {
    let mut g = Graph::default();
    let items = (0..9).map(|i| resume(&format!("wn:{i}"), &format!("tv.app{}", i % 3), i * 60_000)).collect();
    g.replace_source("tvprovider", items);
    let snap = build(&state(g, Vec::new()), &config(), 0);
    let strip: Vec<&str> = snap.stage.strip.iter().map(|t| t.id.as_str()).collect();
    let row = snap.rows.iter().find(|r| r.id == "continue").expect("a row for the rest");
    assert_eq!(strip.len() + row.tiles.len(), 9);
    assert!(row.tiles.iter().all(|t| !strip.contains(&t.id.as_str())), "{strip:?}");

    // With everything on the Stage there is no row at all, and the editor says why.
    let mut g = Graph::default();
    g.replace_source("tvprovider", vec![resume("wn:a", "tv.a", 0), resume("wn:b", "tv.b", 60_000)]);
    let s = state(g, Vec::new());
    assert!(build(&s, &config(), 0).rows.iter().all(|r| r.id != "continue"));
    let info = row_infos(&s, &config()).into_iter().find(|r| r.id == "continue").unwrap();
    assert_eq!((info.count, info.detail.as_str()), (0, "2 titles, all on the Stage"));
}

#[test]
fn continue_watching_holds_everything_on_a_tv_with_the_stage_off() {
    let mut g = Graph::default();
    g.replace_source("tvprovider", vec![resume("wn:a", "tv.a", 0), resume("wn:b", "tv.b", 60_000)]);
    g.layout.stage_off = true;
    let s = state(g, Vec::new());
    let snap = build(&s, &config(), 0);
    let row = snap.rows.iter().find(|r| r.id == "continue").expect("a row for what the Stage would have shown");
    let mut ids: Vec<&str> = row.tiles.iter().map(|t| t.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["wn:a", "wn:b"]);
    let info = row_infos(&s, &config()).into_iter().find(|r| r.id == "continue").unwrap();
    assert_eq!((info.count, info.detail.as_str()), (2, "2 titles"));
}

#[test]
fn tv_controls_turned_off_leave_the_inputs_and_the_stage() {
    let mut g = Graph::default();
    let hdmi = Item::content("input:hdmi1", ItemKind::Input, "inputs", "HDMI 1", DeepLink::SwitchInput("hdmi1".into()));
    g.replace_source("inputs", vec![hdmi]);
    let with_controls = CoreConfig { has_tv_controls: true, ..config() };
    let tiles = |s: &State| -> (String, Vec<String>, bool) {
        let snap = build(s, &with_controls, 0);
        let row = snap.rows.iter().find(|r| r.id == "tvcontrols").expect("a row for the inputs");
        let on_stage = snap.stage.strip.iter().any(|t| t.id == "device:tv") || snap.stage.spotlights.iter().any(|sp| sp.id == "device:tv");
        (row.title.clone(), row.tiles.iter().map(|t| t.id.clone()).collect(), on_stage)
    };
    let mut s = state(g, Vec::new());
    assert_eq!(tiles(&s), ("TV controls".to_string(), vec!["device:tv".to_string(), "input:hdmi1".to_string()], true));
    s.graph.layout.tv_controls_off = true;
    assert_eq!(tiles(&s), ("Inputs".to_string(), vec!["input:hdmi1".to_string()], false));
    let info = row_infos(&s, &with_controls).into_iter().find(|r| r.id == "tvcontrols").unwrap();
    assert_eq!(info.title, "Inputs");
    s.graph.reset_layout();
    assert!(s.graph.layout.tv_controls_off, "a reset keeps what the TV's setting says");
}

#[test]
fn a_hidden_app_stays_in_all_apps_and_says_so() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("tv.a", "Main", "Alpha"), Item::app("tv.b", "Main", "Beta")]);
    g.hide("app:tv.a");
    let snap = build(&state(g, Vec::new()), &config(), 0);
    let alpha = snap.all_apps.iter().find(|t| t.id == "app:tv.a").expect("still in All apps");
    assert!(alpha.hidden);
    assert_eq!(alpha.subtitle, None);
    assert!(!snap.all_apps.iter().find(|t| t.id == "app:tv.b").unwrap().hidden);
    let apps = snap.rows.iter().find(|r| r.id == "apps").unwrap();
    assert!(apps.tiles.iter().all(|t| t.id != "app:tv.a"));
    assert_eq!(apps.tiles.last().unwrap().subtitle.as_deref(), Some("2 apps"));
}

#[test]
fn the_stage_says_a_plugin_s_title_comes_from_it_with_its_icon() {
    let plugin = crate::plugins::PluginEntry {
        id: "tv.example.shelf".into(),
        manifest: lounge_plugin_api::Manifest { id: "tv.example.shelf".into(), name: "Shelf".into(), ..Default::default() },
        enabled: true,
    };
    let mut watching = Item::content("plugin:tv.example.shelf:ep", ItemKind::Resume, "plugin:tv.example.shelf", "An episode", DeepLink::None);
    watching.last_used_ms = Some(now_ms() - 1_000);
    let mut g = Graph::default();
    g.replace_source("plugin:tv.example.shelf", vec![watching]);
    let s = state(g, vec![plugin]);
    let chip = |snap: HomeSnapshot| snap.stage.spotlights.into_iter().find(|spot| spot.source.as_deref() == Some("Shelf")).map(|spot| spot.source_icon_path);
    let icon = |id: &str| (id == "tv.example.shelf").then(|| "/plugins/shelf/icon.png".to_string());
    assert_eq!(chip(build_with(&s, &config(), 0, &icon)), Some(Some("/plugins/shelf/icon.png".into())));
    // A plugin known by no picture is named alone.
    assert_eq!(chip(build(&s, &config(), 0)), Some(None));
}

#[test]
fn a_plugin_is_offered_for_what_its_app_does_not_bring() {
    let plugin = |rows: Vec<lounge_plugin_api::RowSpec>| crate::plugins::PluginEntry {
        id: "tv.lounge.jellyfin".into(),
        manifest: lounge_plugin_api::Manifest { id: "tv.lounge.jellyfin".into(), name: "Jellyfin".into(), for_apps: vec!["org.jellyfin".into()], rows, ..Default::default() },
        enabled: false,
    };
    let rows = vec![lounge_plugin_api::RowSpec { id: "recent".into(), title: "Recently added on Jellyfin".into(), style: lounge_plugin_api::RowStyle::Poster }];
    let offered = |g: Graph, rows: Vec<lounge_plugin_api::RowSpec>| {
        build(&state(g, vec![plugin(rows)]), &config(), 0).rows.into_iter().find(|r| r.id == NOTICE_PLUGINS).map(|r| r.tiles[0].clone())
    };
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("org.jellyfin", "Main", "Jellyfin")]);
    let tile = offered(g.clone(), rows.clone()).expect("offered while the app brings nothing");
    assert_eq!((tile.title.as_str(), tile.subtitle.as_deref()), ("Set up Jellyfin", Some("See what you were watching")));

    // Once the app fills Continue watching itself, the plugin is offered for its rows alone.
    g.replace_source("tvprovider", vec![resume("wn:1", "org.jellyfin", 0)]);
    let tile = offered(g.clone(), rows).expect("offered for its rows");
    assert_eq!(tile.subtitle.as_deref(), Some("Adds recently added"));
    assert!(offered(g, Vec::new()).is_none(), "a plugin with nothing more to add is not offered");
}

#[test]
fn the_plugins_that_failed_are_found_without_reading_a_manifest() {
    let manifest = format!(r#"{{"id":"p","name":"P","about":"{}"}}"#, "a".repeat(200_000));
    let ids = ["one", "two", "three"];
    let s = state(Graph::default(), ids.iter().map(|id| crate::plugins::PluginEntry { id: id.to_string(), manifest: Default::default(), enabled: true }).collect());
    for (at, id) in ids.iter().enumerate() {
        let row = lounge_store::PluginRow {
            id: id.to_string(),
            manifest_json: manifest.clone(),
            publisher: String::new(),
            enabled: true,
            built_in: true,
            installed_ms: at as i64,
            last_refresh_ms: None,
            last_error: None,
            last_success_ms: None,
        };
        s.store.plugin_upsert(&row).unwrap();
    }
    s.store.plugin_set_refresh("two", 1, Some("The server didn't answer")).unwrap();
    let (failed, _, bytes) = crate::counted::taken(|| plugin_refreshes(&s, now_ms()).0);
    assert_eq!(failed, HashSet::from(["two".to_string()]));
    assert!(bytes < 4_000, "{bytes} bytes were read to learn which of three plugins failed");
}

#[test]
fn a_plugin_row_whose_refresh_failed_says_it_shows_what_was_kept() {
    let id = "tv.lounge.jellyfin";
    let manifest = lounge_plugin_api::Manifest {
        id: id.into(),
        name: "Jellyfin".into(),
        rows: vec![lounge_plugin_api::RowSpec { id: "recent".into(), title: "Recently added".into(), style: lounge_plugin_api::RowStyle::Poster }],
        ..Default::default()
    };
    let mut g = Graph::default();
    let mut film = Item::content("plugin:tv.lounge.jellyfin:recent:1", ItemKind::Program, "plugin:tv.lounge.jellyfin", "Static Bloom", DeepLink::None);
    film.row = Some("recent".into());
    g.upsert(film);
    let s = state(g, vec![crate::plugins::PluginEntry { id: id.into(), manifest: manifest.clone(), enabled: true }]);
    let row = lounge_store::PluginRow {
        id: id.into(),
        manifest_json: serde_json::to_string(&manifest).unwrap(),
        publisher: String::new(),
        enabled: true,
        built_in: true,
        installed_ms: 0,
        last_refresh_ms: None,
        last_error: None,
        last_success_ms: None,
    };
    s.store.plugin_upsert(&row).unwrap();
    let note = |s: &State| build(s, &config(), 0).rows.into_iter().find(|r| r.id.starts_with("plugin:")).unwrap().note;
    assert_eq!(note(&s), None);
    s.store.plugin_set_refresh(id, 1, Some("Jellyfin didn't answer")).unwrap();
    assert_eq!(note(&s).as_deref(), Some(OFFLINE_NOTE));
}

#[test]
fn a_session_without_pictures_wears_its_apps_banner() {
    let mut g = Graph::default();
    let mut app = Item::app("au.com.seven", "Main", "7plus");
    app.artwork.landscape = Some("/art/seven-land.jpg".into());
    app.artwork.logo = Some("/art/seven-icon.png".into());
    g.upsert(app);
    let mut live = Item::content("session:au.com.seven:racing", ItemKind::MediaSession, "sessions", "Racing.com", DeepLink::None);
    live.owner = Some("au.com.seven".into());
    let mut own = Item::content("session:au.com.seven:news", ItemKind::MediaSession, "sessions", "News", DeepLink::None);
    own.owner = Some("au.com.seven".into());
    own.artwork.landscape = Some("/art/news-land.jpg".into());

    let tile = tile_for(&g, &live, TileKind::Landscape);
    assert_eq!(tile.artwork_path.as_deref(), Some("/art/seven-land.jpg"));
    assert_eq!(tile.icon_path.as_deref(), Some("/art/seven-icon.png"));
    assert!(tile.borrowed_art);
    // A session with pictures of its own keeps them, and the app's own tile is not borrowed.
    let tile = tile_for(&g, &own, TileKind::Landscape);
    assert_eq!(tile.artwork_path.as_deref(), Some("/art/news-land.jpg"));
    assert!(!tile.borrowed_art);
    assert!(!tile_for(&g, g.get("app:au.com.seven").unwrap(), TileKind::AppBanner).borrowed_art);
    // Nothing to borrow when the app is gone.
    let mut orphan = live.clone();
    orphan.owner = Some("au.com.gone".into());
    assert!(tile_for(&g, &orphan, TileKind::Landscape).artwork_path.is_none());
}

#[test]
fn an_item_that_has_gone_is_named_by_where_it_was() {
    let mut g = Graph::default();
    let mut app = Item::app("org.jellyfin.androidtv", "Main", "Jellyfin");
    app.artwork.logo = Some("/art/jellyfin.png".into());
    g.upsert(app);
    let gone = item_ref(&g, "wn:org.jellyfin.androidtv:bca47bff-35a3-b7dc-505d-b96791278d6b");
    assert_eq!((gone.title.as_str(), gone.icon_path.as_deref()), ("A title Jellyfin no longer lists", Some("/art/jellyfin.png")));
    assert_eq!(item_ref(&g, "plugin:tv.lounge.plex:deck:41").title, "A title that is no longer listed");
    assert_eq!(item_ref(&g, "app:com.example.removed").title, "com.example.removed");
    assert_eq!(item_ref(&g, "app:org.jellyfin.androidtv").title, "Jellyfin");
}

#[test]
fn a_home_of_apps_alone_shows_only_apps_and_search_still_reaches_the_rest() {
    let mut g = Graph::default();
    let mut used = Item::app("tv.a", "Main", "Alpha");
    used.last_used_ms = Some(now_ms() - 60_000);
    g.replace_source("apps", vec![used, Item::app("tv.b", "Main", "Beta")]);
    g.replace_source("tvprovider", (1..=9).map(|i| resume(&format!("r{i}"), if i % 2 == 0 { "tv.a" } else { "tv.b" }, i)).collect());
    g.create_group("Kids", Some("tv.b"));
    let mut s = state(g, Vec::new());
    let shown = |s: &State| build(s, &config(), 0);
    assert!(shown(&s).rows.iter().any(|r| r.id == "continue"));
    s.graph.layout.apps_only = true;
    let snap = shown(&s);
    assert_eq!(snap.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["apps", "group:g1"]);
    assert!(snap.hidden_rows.iter().any(|r| r.id == "continue"));
    assert!(snap.stage.strip.iter().all(|t| t.id.starts_with("app:")), "{:?}", snap.stage.strip.iter().map(|t| &t.id).collect::<Vec<_>>());
    assert!(!snap.stage.strip.is_empty());
}

#[test]
fn notifications_not_shown_are_said_under_the_apps_until_dismissed_or_allowed() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("tv.a", "Main", "Alpha")]);
    g.create_group("Kids", Some("tv.a"));
    let mut s = state(g, Vec::new());
    let ids = |s: &State| build(s, &config(), 0).rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert!(!ids(&s).contains(&NOTICE_NOTIFICATIONS.to_string()));
    s.permissions.notifications = false;
    assert_eq!(ids(&s), ["apps", "group:g1", NOTICE_NOTIFICATIONS]);
    let tile = build(&s, &config(), 0).rows.into_iter().find(|r| r.id == NOTICE_NOTIFICATIONS).unwrap().tiles.remove(0);
    assert_eq!((tile.title.as_str(), tile.action.as_str()), ("Turn on notifications", "permission:notifications"));
    s.graph.layout.dismissed_notices.insert(NOTICE_NOTIFICATIONS.to_string());
    assert!(!ids(&s).contains(&NOTICE_NOTIFICATIONS.to_string()));
}

#[test]
fn what_lounge_lost_is_said_at_the_top_until_dismissed_and_again_in_a_new_round() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("tv.a", "Main", "Alpha")]);
    let mut s = state(g, Vec::new());
    let first = |s: &State| build(s, &config(), 0).rows.into_iter().next().unwrap();
    assert_eq!(first(&s).id, "apps");
    s.update = Some(UpdateNotice::Ready { version: "9.9.9".into() });
    s.lost = Some(("home".into(), 1));
    let row = first(&s);
    assert_eq!(row.id, "notice:lost:home:1");
    assert_eq!((row.tiles[0].title.as_str(), row.tiles[0].action.as_str()), ("Not the home screen now", "control:access"));
    s.graph.layout.dismissed_notices.insert("notice:lost:home:1".to_string());
    assert_eq!(first(&s).id, "notice:update:9.9.9");
    s.lost = Some(("buttons".into(), 1));
    assert_eq!(first(&s).tiles[0].title, "Button presses has stopped");
    s.lost = Some(("home_back_on".into(), 1));
    assert_eq!(first(&s).tiles[0].title, "Another home screen is back");
    s.lost = Some(("home".into(), 2));
    assert_eq!(first(&s).id, "notice:lost:home:2");
    s.lost = None;
    assert_eq!(first(&s).id, "notice:update:9.9.9");
}

#[test]
fn a_new_version_is_said_at_each_step_until_that_step_is_dismissed() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("tv.a", "Main", "Alpha")]);
    let mut s = state(g, Vec::new());
    let version = || "9.9.9".to_string();
    for (notice, id, title, action) in [
        (UpdateNotice::Available { version: version() }, "notice:available:9.9.9", "Lounge 9.9.9 is out", "control:updates"),
        (UpdateNotice::Ready { version: version() }, "notice:update:9.9.9", "Lounge 9.9.9 is ready", "control:update"),
        (UpdateNotice::Installed { version: version() }, "notice:updated:9.9.9", "Updated to 9.9.9", "control:whatsnew"),
    ] {
        s.update = Some(notice);
        let row = build(&s, &config(), 0).rows.remove(0);
        assert_eq!((row.id.as_str(), row.tiles[0].title.as_str(), row.tiles[0].action.as_str()), (id, title, action));
        s.graph.layout.dismissed_notices.insert(id.to_string());
        assert_eq!(build(&s, &config(), 0).rows[0].id, "apps");
    }
}

#[test]
fn a_phone_or_a_backup_never_hides_a_loss_this_tv_has_not_shown() {
    let mut s = state(Graph::default(), Vec::new());
    s.graph.layout.dismissed_notices.insert("notice:lost:buttons:4".into());
    s.lost = Some(("home".into(), 1));
    let incoming = vec!["notice:plugins".to_string(), "notice:lost:home:1".to_string(), "notice:lost:home:2".to_string()];
    let merged = merged_dismissals(&s, incoming.clone());
    // The one on show may be dismissed from the phone; an old id from elsewhere is dropped, and this TV's own are kept.
    let want: HashSet<String> = ["notice:plugins", "notice:lost:home:1", "notice:lost:buttons:4"].iter().map(|s| s.to_string()).collect();
    assert_eq!(merged, want);
    s.lost = None;
    assert!(!merged_dismissals(&s, incoming).contains("notice:lost:home:1"));
    assert!(is_tv_notice("notice:lost:home:1") && is_tv_notice(NOTICE_LITE) && !is_tv_notice("notice:plugins"));
}

#[test]
fn a_backup_or_another_tv_never_hides_a_new_version_unseen() {
    let mut s = state(Graph::default(), Vec::new());
    s.graph.layout.dismissed_notices.insert("notice:updated:1.0.0".into());
    let incoming = vec!["notice:available:9.9.9".to_string(), "notice:updated:9.9.9".to_string()];
    let kept = |s: &State| merged_dismissals(s, incoming.clone());
    assert_eq!(kept(&s), HashSet::from(["notice:updated:1.0.0".to_string()]));
    // The one on show may be dismissed from the phone.
    s.update = Some(UpdateNotice::Available { version: "9.9.9".into() });
    assert_eq!(kept(&s), HashSet::from(["notice:updated:1.0.0".to_string(), "notice:available:9.9.9".to_string()]));
}

#[test]
fn the_offer_of_lite_mode_sits_under_the_other_notices_until_dismissed() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("tv.a", "Main", "Alpha")]);
    let mut s = state(g, Vec::new());
    let ids = |s: &State| build(s, &config(), 0).rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert!(!ids(&s).contains(&NOTICE_LITE.to_string()));
    s.lite_offer = true;
    let row = build(&s, &config(), 0).rows.into_iter().next().unwrap();
    assert_eq!(row.id, NOTICE_LITE);
    assert_eq!((row.tiles[0].title.as_str(), row.tiles[0].action.as_str()), ("Lounge feels slow?", "control:lite"));
    s.update = Some(UpdateNotice::Ready { version: "9.9.9".into() });
    s.lost = Some(("home".into(), 1));
    assert_eq!(ids(&s)[..3], ["notice:lost:home:1", "notice:update:9.9.9", NOTICE_LITE]);
    s.graph.layout.dismissed_notices.insert(NOTICE_LITE.to_string());
    assert!(!ids(&s).contains(&NOTICE_LITE.to_string()));
}

#[test]
fn a_phone_or_a_backup_dismisses_the_lite_offer_only_while_it_shows() {
    let mut s = state(Graph::default(), Vec::new());
    let incoming = vec![NOTICE_LITE.to_string()];
    assert!(merged_dismissals(&s, incoming.clone()).is_empty());
    s.lite_offer = true;
    assert!(merged_dismissals(&s, incoming).contains(NOTICE_LITE));
    s.lite_offer = false;
    s.graph.layout.dismissed_notices.insert(NOTICE_LITE.to_string());
    assert!(merged_dismissals(&s, Vec::new()).contains(NOTICE_LITE));
}

#[test]
fn a_group_of_apps_is_a_row_under_your_apps_until_it_is_moved() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("tv.a", "Main", "Alpha"), Item::app("tv.b", "Main", "Beta")]);
    g.create_group("Kids", Some("tv.b"));
    g.create_group("Sport", None);
    g.create_group("Music", Some("tv.a"));
    let mut s = state(g, Vec::new());
    assert_eq!(effective_row_order(&s)[..5], ["continue", "apps", "group:g1", "group:g2", "group:g3"]);
    let snap = build(&s, &config(), 0);
    // A group with nothing to show has no row, and the editor still lists it.
    let rows: Vec<(&str, &str)> = snap.rows.iter().filter(|r| r.id.starts_with("group:")).map(|r| (r.id.as_str(), r.title.as_str())).collect();
    assert_eq!(rows, vec![("group:g1", "Kids"), ("group:g3", "Music")]);
    let kids = snap.rows.iter().find(|r| r.id == "group:g1").unwrap();
    assert_eq!(kids.tiles.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), vec!["app:tv.b"]);
    let infos = row_infos(&s, &config());
    let sport = infos.iter().find(|r| r.id == "group:g2").unwrap();
    assert_eq!((sport.title.as_str(), sport.count), ("Sport", 0));
    // Once moved, a group stays where it was put and later ones still start under Your apps.
    let order = moved_row_order(&s, "group:g1", 0);
    s.graph.set_row_order(order);
    s.graph.create_group("News", None);
    assert_eq!(effective_row_order(&s)[..6], ["group:g1", "continue", "apps", "group:g2", "group:g3", "group:g4"]);
}

#[test]
fn a_move_places_the_row_and_clamps_to_the_ends() {
    let order: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    assert_eq!(moved(order.clone(), "c", 0), vec!["c", "a", "b"]);
    assert_eq!(moved(order.clone(), "a", 99), vec!["b", "c", "a"]);
    assert_eq!(moved(order.clone(), "new", 1), vec!["a", "new", "b", "c"]);
    assert_eq!(moved(order, "b", 1), vec!["a", "b", "c"]);
}

#[test]
fn counts_read_as_sentences() {
    assert_eq!(apps_counted(0), "Nothing yet");
    assert_eq!(apps_counted(1), "1 app");
    assert_eq!(apps_counted(14), "14 apps");
}

#[test]
fn local_hour_wraps() {
    let midnight_utc = 1_700_000_000_000i64 - (1_700_000_000_000i64 % 86_400_000);
    assert_eq!(local_hour(midnight_utc, 0), 0);
    assert_eq!(local_hour(midnight_utc, 600), 10);
    assert_eq!(local_hour(midnight_utc, -60), 23);
}

#[test]
fn ago_text_voice() {
    assert_eq!(ago_text(30_000), "Opened just now");
    assert_eq!(ago_text(5 * 60_000), "Opened 5 minutes ago");
    assert_eq!(ago_text(90 * 60_000), "Opened an hour ago");
    assert_eq!(ago_text(3 * 3_600_000), "Opened 3 hours ago");
    assert_eq!(ago_text(30 * 3_600_000), "Opened yesterday");
}

#[test]
fn left_text_voice() {
    assert_eq!(left_text(20_000), "Almost finished");
    assert_eq!(left_text(60_000), "1 minute left");
    assert_eq!(left_text(23 * 60_000), "23 minutes left");
    assert_eq!(left_text(95 * 60_000), "1 hour 35 minutes left");
    assert_eq!(left_text(120 * 60_000), "2 hours left");
    assert_eq!(left_text(61 * 60_000), "1 hour 1 minute left");
}

#[test]
fn a_plugin_s_rows_read_as_what_it_adds() {
    let row = |title: &str| lounge_plugin_api::RowSpec { id: title.to_lowercase(), title: title.into(), style: lounge_plugin_api::RowStyle::Poster };
    let mut m = lounge_plugin_api::Manifest { name: "Jellyfin".into(), ..Default::default() };
    assert_eq!(what_it_adds(&m), None);
    m.rows = vec![row("Recently added on Jellyfin"), row("Favourites on Jellyfin")];
    assert_eq!(what_it_adds(&m).as_deref(), Some("Adds recently added and favourites"));
    m.rows.push(row("YouTube picks"));
    assert_eq!(what_it_adds(&m).as_deref(), Some("Adds recently added, favourites and YouTube picks"));
    assert_eq!(row_words("Jellyfin", "Jellyfin"), "jellyfin");
}

#[test]
fn another_language_names_a_plugin_s_rows_as_it_writes_them() {
    const GERMAN: &str = r#"
msgid "Adds {rows}"
msgstr "Bringt: {rows}"

msgid "{row} on {plugin}"
msgstr "{row} auf {plugin}"

msgid "{first} and {last}"
msgstr "{first} und {last}"
"#;
    let row = |title: &str| lounge_plugin_api::RowSpec { id: title.to_lowercase(), title: title.into(), style: lounge_plugin_api::RowStyle::Poster };
    let m = lounge_plugin_api::Manifest { name: "Jellyfin".into(), rows: vec![row("Zuletzt hinzugefügt auf Jellyfin"), row("Favoriten auf Jellyfin")], ..Default::default() };
    let said = lounge_words::in_language("de", &[&[("de", GERMAN)]], || what_it_adds(&m));
    assert_eq!(said.as_deref(), Some("Bringt: Zuletzt hinzugefügt und Favoriten"));

    const RUSSIAN: &str = r#"
msgid "{row} on {plugin}"
msgstr "{row} на {plugin}"
"#;
    let words = |title: &str| lounge_words::in_language("ru", &[&[("ru", RUSSIAN)]], || row_words(title, "Плёнка"));
    assert_eq!(words("Избранное на Плёнка"), "Избранное");
    assert_eq!(words("Избранное НА ПЛЁНКА"), "Избранное");
}

#[test]
fn an_episode_in_a_row_says_which_one() {
    let g = Graph::default();
    let mut it = Item::content("plugin:trakt:next:1", ItemKind::Program, "plugin:trakt", "The Bear", DeepLink::None);
    it.subtitle = Some("Honeydew".into());
    it.season = Some("2".into());
    it.episode = Some("4".into());
    assert_eq!(tile_for(&g, &it, TileKind::Landscape).subtitle.as_deref(), Some("S2 E4, Honeydew"));
    it.season = None;
    assert_eq!(tile_for(&g, &it, TileKind::Landscape).subtitle.as_deref(), Some("Honeydew"));
}

#[test]
fn a_season_or_an_episode_is_marked_as_part_of_its_title() {
    let g = Graph::default();
    let mut it = Item::content("plugin:plex:recent:1", ItemKind::Program, "plugin:plex", "Arcane", DeepLink::None);
    it.subtitle = Some("1963".into());
    let film = tile_for(&g, &it, TileKind::Poster);
    assert_eq!((film.part, film.subtitle.as_deref()), (false, Some("1963")));

    // A season given by its number alone is worded here, in the TV's language.
    it.subtitle = None;
    it.season = Some("2".into());
    let season = tile_for(&g, &it, TileKind::Poster);
    assert_eq!((season.part, season.subtitle.as_deref()), (true, Some("Season 2")));
    // One with a name of its own keeps it.
    it.subtitle = Some("Book Two".into());
    assert_eq!(tile_for(&g, &it, TileKind::Poster).subtitle.as_deref(), Some("Book Two"));

    it.subtitle = Some("Honeydew".into());
    it.episode = Some("4".into());
    let episode = tile_for(&g, &it, TileKind::Poster);
    assert_eq!((episode.part, episode.subtitle.as_deref()), (true, Some("S2 E4, Honeydew")));
}

#[test]
fn a_line_that_only_repeats_the_title_is_left_out() {
    let g = Graph::default();
    let mut it = Item::content("plugin:trakt:next:1", ItemKind::Program, "plugin:trakt", "Sunrise Early News", DeepLink::None);
    it.subtitle = Some(" sunrise early news ".into());
    assert_eq!(tile_for(&g, &it, TileKind::Landscape).subtitle, None);
    it.subtitle = Some("  ".into());
    assert_eq!(tile_for(&g, &it, TileKind::Landscape).subtitle, None);
    it.subtitle = Some("Tuesday".into());
    assert_eq!(tile_for(&g, &it, TileKind::Landscape).subtitle.as_deref(), Some("Tuesday"));
    assert!(says_more("Élan", "elan") && !says_more("ÉLAN", "élan"));
}

#[test]
fn an_opened_item_names_its_plugin() {
    assert_eq!(plugin_of("plugin:jellyfin:resume:1", Some("plugin:jellyfin")).as_deref(), Some("jellyfin"));
    assert_eq!(plugin_of("search:plex:latest:9", None).as_deref(), Some("plex"));
    assert_eq!(plugin_of("app:com.netflix.ninja", Some("apps")), None);
}

#[test]
fn a_tile_that_only_searches_says_so() {
    let g = Graph::default();
    let trakt = Item::content("plugin:trakt:next:1", ItemKind::Program, "plugin:trakt", "Severance", DeepLink::Control("search:Severance".into()));
    assert_eq!(tile_for(&g, &trakt, TileKind::Landscape).action, "control:search:Severance");
    let film = Item::content("plugin:jellyfin:latest:1", ItemKind::Program, "plugin:jellyfin", "Static Bloom", DeepLink::ViewUri("intent:#Intent;end".into()));
    assert_eq!(tile_for(&g, &film, TileKind::Poster).action, "open:plugin:jellyfin:latest:1");
}

#[test]
fn a_tile_to_read_has_no_action() {
    let g = Graph::default();
    let today = Item::content("plugin:weather:day:0", ItemKind::Program, "plugin:weather", "17° today", DeepLink::None);
    assert_eq!(tile_for(&g, &today, TileKind::Compact).action, "");
    // A programme on a channel plays through it, and a session is still opened by its id.
    let mut airing = Item::content("plugin:tw:prog", ItemKind::Program, "plugin:tw", "Speedruns", DeepLink::None);
    airing.channel_id = Some(-7);
    assert_eq!(tile_for(&g, &airing, TileKind::Landscape).action, "open:plugin:tw:prog");
    let session = Item::content("session:au.com.seven:news", ItemKind::MediaSession, "sessions", "News", DeepLink::None);
    assert_eq!(tile_for(&g, &session, TileKind::Landscape).action, "open:session:au.com.seven:news");
}

#[test]
fn a_title_to_be_read_whole_is_marked_on_its_tile() {
    let g = Graph::default();
    let mut headline = Item::content("plugin:feeds:a", ItemKind::Program, "plugin:feeds", "Council votes to close the old bridge", DeepLink::None);
    assert!(!tile_for(&g, &headline, TileKind::Landscape).wrap_title);
    headline.flags.wrap_title = true;
    assert!(tile_for(&g, &headline, TileKind::Landscape).wrap_title);
}

/// A state with `plugins` turned on, each with a refresh that worked a moment ago.
fn with_plugins(graph: Graph, plugins: &[&str]) -> State {
    let entry = |id: &&str| crate::plugins::PluginEntry { id: id.to_string(), manifest: lounge_plugin_api::Manifest { refresh_minutes: 30, ..Default::default() }, enabled: true };
    let s = state(graph, plugins.iter().map(entry).collect());
    for id in plugins {
        let row = lounge_store::PluginRow {
            id: id.to_string(),
            manifest_json: "{}".into(),
            publisher: String::new(),
            enabled: true,
            built_in: true,
            installed_ms: 0,
            last_refresh_ms: None,
            last_error: None,
            last_success_ms: None,
        };
        s.store.plugin_upsert(&row).unwrap();
        s.store.plugin_set_refresh(id, now_ms(), None).unwrap();
    }
    s
}

/// The Weather plugin's tiles, the one for now with `reading` beside the clock.
fn weather(reading: Option<&str>) -> Vec<Item> {
    let mut now = Item::content("plugin:weather:now", ItemKind::Program, "plugin:weather", "18°C now", DeepLink::None);
    now.subtitle = Some("Light rain".into());
    now.artwork.logo = Some("/art/rain.png".into());
    now.row = Some("forecast".into());
    now.beside_clock = reading.map(str::to_string);
    vec![now, Item::content("plugin:weather:day:0", ItemKind::Program, "plugin:weather", "19° today", DeepLink::None)]
}

#[test]
fn a_reading_stands_beside_the_clock_whether_or_not_its_row_shows() {
    let mut g = Graph::default();
    g.replace_source("plugin:weather", weather(None));
    let mut s = with_plugins(g, &["weather", "crypto"]);
    assert_eq!(build(&s, &config(), 0).beside_clock, None);

    s.graph.replace_source("plugin:weather", weather(Some("18°C")));
    let note = crate::ClockNote { text: "18°C".into(), icon_path: Some("/art/rain.png".into()), glyph: None, spoken: "18°C now, Light rain".into() };
    assert_eq!(build(&s, &config(), 0).beside_clock, Some(note.clone()));
    // The row and the tile are the person's to hide, and the reading is the plugin's own switch.
    s.graph.layout.row_visibility.insert("plugin:weather:forecast".into(), false);
    assert_eq!(build(&s, &config(), 0).beside_clock, Some(note.clone()));
    s.graph.hide("plugin:weather:now");
    assert!(s.graph.is_hidden("plugin:weather:now"));
    assert_eq!(build(&s, &config(), 0).beside_clock, Some(note.clone()));
    s.graph.layout.apps_only = true;
    assert_eq!(build(&s, &config(), 0).beside_clock, Some(note));

    // Of two, one, and the same one from one refresh to the next.
    let mut price = Item::content("plugin:crypto:btc", ItemKind::Program, "plugin:crypto", "Bitcoin", DeepLink::None);
    price.beside_clock = Some("97.2k".into());
    price.glyph = Some("chart".into());
    s.graph.replace_source("plugin:crypto", vec![price]);
    let shown = build(&s, &config(), 0).beside_clock.unwrap();
    assert_eq!((shown.text.as_str(), shown.glyph.as_deref(), shown.spoken.as_str()), ("97.2k", Some("chart"), "Bitcoin"));

    // Kids mode's bar keeps to search and the clock.
    let clock = crate::kids::Clock { now_ms: now_ms(), offset_minutes: 0, next: None, elapsed_ms: 0 };
    assert_eq!(crate::kids::home(build(&s, &config(), 0), &s, &clock).beside_clock, None);
}

#[test]
fn a_reading_is_taken_down_while_its_plugin_fails_or_has_gone_quiet() {
    let mut g = Graph::default();
    g.replace_source("plugin:weather", weather(Some("18°C")));
    let s = with_plugins(g, &["weather"]);
    let shown = |s: &State| build(s, &config(), 0).beside_clock.map(|note| note.text);
    assert_eq!(shown(&s).as_deref(), Some("18°C"));
    // What the plugin showed before a refresh failed is kept, and may no longer be so.
    s.store.plugin_set_refresh("weather", now_ms(), Some("Open-Meteo didn't answer")).unwrap();
    assert_eq!(shown(&s), None);
    s.store.plugin_set_refresh("weather", now_ms(), None).unwrap();
    assert_eq!(shown(&s).as_deref(), Some("18°C"));
    // A refresh every half hour: an hour without one, as after a night asleep, is too long.
    s.store.plugin_set_refresh("weather", now_ms() - 59 * 60_000, None).unwrap();
    assert_eq!(shown(&s).as_deref(), Some("18°C"));
    s.store.plugin_set_refresh("weather", now_ms() - 61 * 60_000, None).unwrap();
    assert_eq!(shown(&s), None);
    // Nor does a plugin that is turned off keep one.
    s.store.plugin_set_refresh("weather", now_ms(), None).unwrap();
    let mut off = s;
    off.plugins[0].enabled = false;
    assert_eq!(shown(&off), None);
}

#[test]
fn a_reading_is_said_as_the_language_joins_a_title_and_its_line() {
    let mut g = Graph::default();
    g.replace_source("plugin:weather", weather(Some("18°C")));
    let s = with_plugins(g, &["weather"]);
    const CHINESE: &str = "msgid \"Weather\"\nmsgstr \"天气\"\n";
    let spoken = lounge_words::in_language("zh-CN", &[&[("zh-CN", CHINESE)]], || build(&s, &config(), 0).beside_clock.unwrap().spoken);
    assert_eq!(spoken, "18°C now，Light rain");
}

#[test]
fn content_meta_reads_like_the_design() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![Item::app("com.netflix.ninja", "Main", "Netflix")]);
    let mut it = Item::content("wn:1", ItemKind::Resume, "tvprovider", "The Bear", DeepLink::ViewUri("x".into()));
    it.owner = Some("com.netflix.ninja".into());
    it.season = Some("2".into());
    it.episode = Some("4".into());
    assert_eq!(content_meta(&g, &it), "S2 E4, Netflix");
    it.season = None;
    it.episode = None;
    assert_eq!(content_meta(&g, &it), "Netflix");
}

#[test]
fn live_tile_shows_the_programme() {
    let mut g = Graph::default();
    let mut ch = Item::content("chan:2", ItemKind::Channel, "tvprovider", "ABC", DeepLink::Tune("a".into()));
    ch.subtitle = Some("2".into());
    ch.channel_id = Some(2);
    ch.flags.is_live = true;
    let mut p = Item::content("prog:1", ItemKind::Program, "tvprovider", "News", DeepLink::Tune("a".into()));
    p.channel_id = Some(2);
    p.airing_start_ms = Some(0);
    p.airing_end_ms = Some(60 * 60_000);
    g.replace_source("tvprovider", vec![ch.clone(), p]);
    let ch = g.get("chan:2").unwrap();
    let tile = live_tile(&g, g.airing_index(30 * 60_000).get(&2).copied(), ch, 30 * 60_000);
    assert_eq!(tile.title, "News");
    assert_eq!(tile.subtitle.as_deref(), Some("30 minutes left"));
    assert_eq!(tile.progress, Some(0.5));
    assert_eq!(tile.badge, Some(Badge::Live));
}

#[test]
fn a_channel_s_card_fills_its_tile_instead_of_a_corner() {
    let channel = |card: Option<&str>| {
        let mut ch = Item::content("chan:2", ItemKind::Channel, "tvprovider", "Nosey", DeepLink::Tune("a".into()));
        ch.flags.is_live = true;
        ch.artwork.logo = Some("/art/nosey-logo.jpg".into());
        ch.artwork.landscape = card.map(str::to_string);
        ch
    };
    let g = Graph::default();
    // A small mark stays in the corner of a tile with no picture.
    let tile = live_tile(&g, None, &channel(None), 0);
    assert_eq!((tile.artwork_path.as_deref(), tile.icon_path.as_deref()), (None, Some("/art/nosey-logo.jpg")));
    // A card is the picture, lent to whatever is on, and is not repeated in the corner. With
    // nothing known to be on, the tile's title is the channel's name, which the card says.
    let tile = live_tile(&g, None, &channel(Some("/art/nosey-land.jpg")), 0);
    assert_eq!((tile.artwork_path.as_deref(), tile.icon_path.as_deref(), tile.borrowed_art), (Some("/art/nosey-land.jpg"), None, true));
    assert_eq!((tile.title.as_str(), tile.art_title.as_deref()), ("Nosey", Some("")));
    // The title stays whole; over the card the tile says only what the card does not.
    let on_now = |title: &str| {
        let prog = Item::content("prog:2", ItemKind::Program, "tvprovider", title, DeepLink::Tune("a".into()));
        let tile = live_tile(&g, Some(&prog), &channel(Some("/art/nosey-land.jpg")), 0);
        assert_eq!(tile.title, title);
        tile.art_title
    };
    assert_eq!(on_now("Nosey: Lie Detector Drama").as_deref(), Some("Lie Detector Drama"));
    assert_eq!(on_now("NOSEY - S2 E5").as_deref(), Some("S2 E5"));
    assert_eq!(on_now("nosey").as_deref(), Some(""));
    assert_eq!(on_now("Nosey:").as_deref(), Some(""));
    // A programme of another name is said in full, and so is one that only begins alike.
    for other in ["Lie Detector Drama", "Nosey Presents", "Nosey's Best", "Noseybonk", "No"] {
        assert_eq!(on_now(other), None, "{other}");
    }
    // A name of several words is its own, so a space is enough to set what follows apart.
    assert_eq!(past_the_name("The Osbournes Season 2", "The Osbournes"), Some("Season 2"));
    assert_eq!(past_the_name("Wild Kratts", "Wild"), None);
    // After a name of one word, a space sets apart only an episode's number.
    assert_eq!(past_the_name("MythBusters S5 E3", "MythBusters"), Some("S5 E3"));
    assert_eq!(past_the_name("Jail Season 2", "Jail"), Some("Season 2"));
    assert_eq!(past_the_name("Arthur 12", "Arthur"), Some("12"));
    assert_eq!(past_the_name("Arthur Ep. 4", "Arthur"), Some("Ep. 4"));
    for own in ["Survivor Stories", "Evil Lives Here", "Storage Wars"] {
        assert_eq!(past_the_name(own, own.split(' ').next().unwrap()), None, "{own}");
    }
    assert_eq!(past_the_name("МАТЧ ТВ: Футбол", "Матч ТВ"), Some("Футбол"));
    assert_eq!(past_the_name("Матчи недели", "Матч"), None);
    assert_eq!(past_the_name("湖南卫视：快乐大本营", "湖南卫视"), Some("快乐大本营"));
    // A programme's own picture takes the tile, with the channel's logo over it.
    let mut prog = Item::content("prog:1", ItemKind::Program, "tvprovider", "Judge Nosey", DeepLink::Tune("a".into()));
    prog.artwork.landscape = Some("/art/judge-land.jpg".into());
    prog.title = "Nosey: Judge Nosey".into();
    let tile = live_tile(&g, Some(&prog), &channel(Some("/art/nosey-land.jpg")), 0);
    assert_eq!((tile.artwork_path.as_deref(), tile.icon_path.as_deref(), tile.borrowed_art), (Some("/art/judge-land.jpg"), Some("/art/nosey-logo.jpg"), false));
    assert_eq!((tile.title.as_str(), tile.art_title), ("Nosey: Judge Nosey", None));
}

#[test]
fn the_screensaver_is_handed_every_picture_the_built_in_plugins_can_publish() {
    let mut g = Graph::default();
    for (plugin, count) in [("tv.lounge.immich", 300), ("tv.lounge.art", 200), ("tv.example.more", 700)] {
        let source = format!("plugin:{plugin}");
        let pictures = (0..count)
            .map(|n| {
                let mut it = Item::content(&format!("{source}:{n}"), ItemKind::Wallpaper, &source, "A picture", DeepLink::None);
                it.artwork.wallpaper = Some(format!("/art/{plugin}-{n}.jpg"));
                it
            })
            .collect();
        g.replace_source(&source, pictures);
    }
    let walls = build(&state(g, Vec::new()), &config(), 0).wallpapers;
    assert_eq!(walls.len(), SNAPSHOT_WALLPAPERS);
    // The sources take turns, so the two that fit whole are all there and the third fills the rest.
    let from = |plugin: &str| walls.iter().filter(|w| w.artwork_path.starts_with(&format!("/art/{plugin}-"))).count();
    assert_eq!((from("tv.lounge.immich"), from("tv.lounge.art"), from("tv.example.more")), (300, 200, 500));
}
