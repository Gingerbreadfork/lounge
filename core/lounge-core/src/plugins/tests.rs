use super::*;
use crate::now_ms;
use lounge_plugin_api::{version_older, Deed, Told, Ask, ChatRequest, Item as ApiItem, ItemKind as ApiItemKind, Manifest};
use lounge_plugins::http::{host_permitted, reach, Fetcher};
use parking_lot::Mutex;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn an_assistant_that_answers_alone_is_given_only_what_was_said() {
    use lounge_plugin_api::{ChatCall, ChatMessage, ChatRole, ChatTool};
    let said = |role: ChatRole, text: &str| ChatMessage { role, text: text.into(), ..Default::default() };
    let request = ChatRequest {
        messages: vec![
            said(ChatRole::System, "On this TV: Netflix"),
            said(ChatRole::User, "lights on"),
            ChatMessage { role: ChatRole::Assistant, calls: vec![ChatCall { id: "c1".into(), name: "find".into(), arguments: "{}".into() }], ..Default::default() },
            ChatMessage { role: ChatRole::Tool, text: "Netflix".into(), call_id: Some("c1".into()), ..Default::default() },
            said(ChatRole::Assistant, "Done."),
            said(ChatRole::User, "and off again"),
        ],
        tools: vec![ChatTool { name: "find".into(), description: String::new(), parameters: serde_json::json!({}) }],
        language: Some("de".into()),
    };
    let given = words_only(request);
    assert_eq!(given.messages, vec![said(ChatRole::User, "lights on"), said(ChatRole::Assistant, "Done."), said(ChatRole::User, "and off again")]);
    assert!(given.tools.is_empty());
    assert_eq!(given.language.as_deref(), Some("de"));
}

#[test]
fn the_phone_waits_longer_than_a_plugin_may_take() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../companion/src/lib/api.ts");
    let page = std::fs::read_to_string(path).unwrap();
    // The wait each call of the page names last, or its usual one.
    let wait = |call: &str| {
        let body = page.split_once(&format!("\n  {call}: (")).unwrap_or_else(|| panic!("the page has no call {call}")).1.split("),\n").next().unwrap();
        let named = body.rsplit(", ").next().filter(|name| name.ends_with("_MS")).unwrap_or("WAIT_MS");
        let ms: u64 = page.split_once(&format!("\nconst {named} = ")).unwrap().1.split(';').next().unwrap().parse().unwrap();
        Duration::from_millis(ms)
    };
    let room = Duration::from_secs(2);
    for call in ["open", "press", "panel", "liveAgain", "liveOnTv"] {
        assert!(wait(call) >= jobs::ANSWER_WAIT + room, "{call} is given up on after {:?}", wait(call));
    }
    // A press in a panel may have to read the panel first.
    assert!(wait("panelPress") >= jobs::ANSWER_WAIT * 2 + room);
    assert!(wait("state") < jobs::ANSWER_WAIT);
}

#[test]
fn channel_keys_are_negative_and_stable() {
    let a = channel_key("tv.lounge.iptv", "abc.au");
    assert!(a < 0);
    assert_eq!(a, channel_key("tv.lounge.iptv", "abc.au"));
    assert_ne!(a, channel_key("tv.lounge.iptv", "sbs.au"));
}

#[test]
fn versions_compare_by_their_numbers() {
    assert!(version_older("1.2", "1.10"));
    assert!(version_older("0.9.9", "1"));
    assert!(!version_older("1", "1.0"));
    assert!(!version_older("2", "1.9"));
    assert!(!version_older("beta", "1"));
}

#[test]
fn what_an_update_asks_to_reach_waits_until_a_later_one_stops_asking() {
    let s = |v: &[&str]| v.iter().map(|h| h.to_string()).collect::<Vec<String>>();
    let manifest = Manifest { fetch_hosts: s(&["a.example", "b.example", "c.example"]), self_signed_servers: true, ..Default::default() };
    assert_eq!(still_held(&[], &s(&["b.example"]), &manifest), s(&["b.example"]));
    assert_eq!(still_held(&s(&["b.example"]), &s(&["c.example", "b.example"]), &manifest), s(&["b.example", "c.example"]));
    assert_eq!(still_held(&s(&["gone.example", SELF_SIGNED]), &[], &manifest), s(&[SELF_SIGNED]));
    let plain = Manifest { fetch_hosts: s(&["a.example"]), ..Default::default() };
    assert!(still_held(&s(&["b.example", SELF_SIGNED]), &[], &plain).is_empty());
}

#[test]
fn a_failed_refresh_is_tried_again_sooner() {
    let minute = 60_000;
    let failed = Some(Failing::default());
    assert!(refresh_due(None, None, 15 * minute, 0));
    assert!(!refresh_due(Some(0), None, 15 * minute, 14 * minute));
    assert!(refresh_due(Some(0), None, 15 * minute, 15 * minute));
    assert!(refresh_due(Some(0), failed, 15 * minute, 5 * minute));
    assert!(!refresh_due(Some(0), failed, 15 * minute, 4 * minute));
    assert!(!refresh_due(Some(0), failed, 60 * minute, 4 * minute));
    assert!(refresh_due(Some(0), failed, 5 * minute, 5 * minute));
}

#[test]
fn a_refresh_that_keeps_failing_waits_longer_each_time() {
    let minute = 60_000;
    let waits = |refused: bool, every: i64| -> Vec<i64> { (0..9).map(|again| due_in_ms(Some(0), Some(Failing { again, refused, unreached: false }), every * minute, 0) / minute).collect() };
    // A server that does not answer is never left longer than the plugin's own interval.
    assert_eq!(waits(false, 60), [5, 10, 20, 40, 60, 60, 60, 60, 60]);
    assert_eq!(waits(false, 1), [1; 9]);
    // One that refuses the sign-in is asked less and less.
    assert_eq!(waits(true, 15), [5, 10, 20, 40, 80, 160, 320, 360, 360]);
    assert_eq!(waits(true, 24 * 60)[8], 1280);
    assert_eq!(due_in_ms(Some(0), Some(Failing { again: u32::MAX, refused: true, unreached: false }), 15 * minute, 0), 360 * minute);
}

#[test]
fn only_a_failure_that_ends_on_a_refused_sign_in_counts_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let plugins = &core.inner.plugins;
    let failing = || plugins.failing.lock().get("p").map(|f| (f.again, f.refused));
    plugins.note_answer("p", Some(401));
    plugins.note_failure("p");
    assert_eq!(failing(), Some((0, true)));
    // The sign-in went through before the server went away.
    plugins.note_answer("p", Some(403));
    plugins.note_answer("p", None);
    plugins.note_failure("p");
    assert_eq!(failing(), Some((1, false)));
    // Refresh now, or a changed setting, starts over.
    plugins.refresh_now("p");
    assert_eq!(failing(), None);
}

#[test]
fn a_plugin_that_refreshes_by_the_second_waits_a_minute_after_a_failure() {
    let second = 1_000;
    let failed = Some(Failing::default());
    assert!(!refresh_due(Some(0), None, 30 * second, 29 * second));
    assert!(refresh_due(Some(0), None, 30 * second, 30 * second));
    assert!(!refresh_due(Some(0), failed, 30 * second, 59 * second));
    assert!(refresh_due(Some(0), failed, 30 * second, 60 * second));
    // The schedule sleeps exactly until then.
    assert_eq!(due_in_ms(Some(10 * second), None, 30 * second, 25 * second), 15 * second);
    assert_eq!(due_in_ms(None, None, 30 * second, 0), 0);
    // One refreshed while the clock was a day ahead is due once the clock is right again, where
    // the store could not be given the new time as well.
    let today = crate::kids::WRITTEN_MS + 86_400 * second;
    assert_eq!(last_refresh(Some(today + 86_400 * second), None, today), None);
    assert_eq!(last_refresh(None, Some(today + 86_400 * second), today), None);
    assert_eq!(last_refresh(Some(today + 86_400 * second), Some(today - second), today), Some(today - second));
    assert_eq!(last_refresh(Some(today - 5 * second), Some(today - second), today), Some(today - second));
    // A TV that has just started with no time set doubts nothing it holds.
    assert_eq!(last_refresh(Some(today), None, 12 * second), Some(today));
}

#[test]
fn only_what_switches_things_at_home_is_refreshed_over_another_app() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let inner = &core.inner;
    // The start looks for what is due as well, so it is let finish first.
    crate::engine::wait_for_graph(inner);
    inner.screen_on.store(false, Ordering::Relaxed);
    let entry = |id: &str, enabled: bool, refresh_seconds: u32| PluginEntry { id: id.into(), manifest: Manifest { refresh_seconds, ..Manifest::default() }, enabled };
    inner.state.lock().plugins = vec![entry("lamps", true, 30), entry("films", true, 0), entry("off", false, 30)];
    assert_eq!(schedule::switches_due(inner), ["lamps"]);
    // One already on its way is not asked for twice.
    let _running = refresh::Running::begin(&inner.plugins, "lamps", false).unwrap();
    assert!(schedule::switches_due(inner).is_empty());
}

#[test]
fn what_stopped_last_time_is_tried_again_when_lounge_opens() {
    let entry = |id: &str, enabled: bool| PluginEntry { id: id.into(), manifest: Manifest::default(), enabled };
    let row = |id: &str, last_error: Option<&str>| lounge_store::PluginRefresh { id: id.into(), enabled: true, last_refresh_ms: Some(1), last_error: last_error.map(str::to_string), last_success_ms: None };
    let entries = [entry("asking", true), entry("fine", true), entry("off", false), entry("new", true)];
    let rows = [row("asking", Some("Sign in: open plex.tv/link and enter 25Q4")), row("fine", None), row("off", Some("offline"))];
    assert_eq!(stopped_last_time(&entries, &rows), ["asking"]);
}

#[test]
fn the_server_a_plugin_is_given_may_be_on_the_home_network() {
    let m = Manifest { fetch_hosts: vec!["$server".into(), "*".into(), "localhost".into()], ..Default::default() };
    let r = reach(&m, &|k| (k == "server").then(|| "http://192.168.0.10:8096".to_string()));
    assert_eq!(r.home, vec!["192.168.0.10", "localhost"]);
    assert_eq!(r.this_device, vec!["localhost"]);
    assert!(!r.any_home_name);
    assert!(host_permitted(&m, "192.168.0.10", &|k| (k == "server").then(|| "http://192.168.0.10:8096".to_string())));
}

#[test]
fn a_password_does_not_follow_the_server_to_another_host() {
    let store = lounge_store::Store::open_in_memory().unwrap();
    let mut m = Manifest { fetch_hosts: vec!["$server".into()], ..Default::default() };
    m.settings.push(lounge_plugin_api::SettingSpec { key: "server".into(), label: "Server".into(), kind: lounge_plugin_api::SettingKind::Url, required: true, help: None, default: None, ..Default::default() });
    m.settings.push(lounge_plugin_api::SettingSpec { key: "password".into(), label: "Password".into(), kind: lounge_plugin_api::SettingKind::Password, required: false, help: None, default: None, ..Default::default() });
    let password = |store: &lounge_store::Store| store.plugin_setting("p", "password").unwrap();
    store_setting(&store, &m, "p", "server", Some("http://192.168.0.10:8096"));
    store_setting(&store, &m, "p", "password", Some("hunter2"));
    // The same host with a different path or port keeps it; another host does not.
    store_setting(&store, &m, "p", "server", Some("http://192.168.0.10:8920/jellyfin"));
    assert_eq!(password(&store).as_deref(), Some("hunter2"));
    store_setting(&store, &m, "p", "server", Some("http://attacker.example"));
    assert_eq!(password(&store), None);
    // In a list, taking a server away keeps the password; adding one does not.
    store_setting(&store, &m, "p", "server", Some("pc-a, pc-b"));
    store_setting(&store, &m, "p", "password", Some("hunter2"));
    store_setting(&store, &m, "p", "server", Some("pc-a"));
    assert_eq!(password(&store).as_deref(), Some("hunter2"));
    store_setting(&store, &m, "p", "server", Some("pc-a pc-c"));
    assert_eq!(password(&store), None);
    // Clearing the server forgets the password, so it cannot follow to the next one typed.
    store_setting(&store, &m, "p", "password", Some("hunter2"));
    store_setting(&store, &m, "p", "server", None);
    assert_eq!(password(&store), None);
    store_setting(&store, &m, "p", "password", Some("hunter2"));
    store_setting(&store, &m, "p", "server", Some("http://192.168.0.10:8096"));
    assert_eq!(password(&store).as_deref(), Some("hunter2"));
    // A password keeps its spaces; an address is tidied.
    store_setting(&store, &m, "p", "password", Some(" pass phrase "));
    assert_eq!(password(&store).as_deref(), Some(" pass phrase "));
    store_setting(&store, &m, "p", "server", Some("  http://192.168.0.10:8096 "));
    assert_eq!(store.plugin_setting("p", "server").unwrap().as_deref(), Some("http://192.168.0.10:8096"));
}

#[test]
fn a_key_sent_to_one_server_stays_when_the_other_moves() {
    let store = lounge_store::Store::open_in_memory().unwrap();
    let setting = |key: &str, kind| lounge_plugin_api::SettingSpec { key: key.into(), label: key.into(), kind, required: false, help: None, default: None, ..Default::default() };
    let url = lounge_plugin_api::SettingKind::Url;
    let password = lounge_plugin_api::SettingKind::Password;
    let mut m = Manifest {
        fetch_hosts: vec!["$sonarr".into(), "$radarr".into()],
        settings: vec![setting("sonarr", url), setting("sonarr_key", password), setting("radarr", url), setting("radarr_key", password), setting("shared", password)],
        sent_to: [("sonarr_key".to_string(), "sonarr".to_string()), ("radarr_key".to_string(), "radarr".to_string())].into_iter().collect(),
        ..Default::default()
    };
    assert!(m.validate().is_err());
    (m.id, m.name, m.version) = ("tv.example.arr".into(), "Arr".into(), "1".into());
    assert!(m.validate().is_ok());
    let get = |key: &str| store.plugin_setting("p", key).unwrap();
    for (key, value) in [("sonarr", "http://192.168.0.10:8989"), ("radarr", "http://192.168.0.10:7878"), ("sonarr_key", "s"), ("radarr_key", "r"), ("shared", "x")] {
        store_setting(&store, &m, "p", key, Some(value));
    }
    // Radarr moves: its own key goes, and so does a secret tied to no address; Sonarr's stays.
    store_setting(&store, &m, "p", "radarr", Some("http://192.168.0.20:7878"));
    assert_eq!((get("sonarr_key").as_deref(), get("radarr_key"), get("shared")), (Some("s"), None, None));
    store_setting(&store, &m, "p", "sonarr", None);
    assert_eq!(get("sonarr_key"), None);
}

#[test]
fn a_secret_address_stays_when_another_address_moves() {
    let store = lounge_store::Store::open_in_memory().unwrap();
    let mut m = Manifest { fetch_hosts: vec!["$playlist_url".into(), "$epg_url".into()], ..Default::default() };
    for key in ["playlist_url", "epg_url"] {
        m.settings.push(lounge_plugin_api::SettingSpec { key: key.into(), label: key.into(), kind: lounge_plugin_api::SettingKind::SecretUrl, required: false, help: None, default: None, ..Default::default() });
    }
    store_setting(&store, &m, "p", "playlist_url", Some("http://iptv.example/get.php?username=u&password=p"));
    store_setting(&store, &m, "p", "epg_url", Some("http://iptv.example/xmltv.php"));
    store_setting(&store, &m, "p", "epg_url", Some("https://guide.example/epg.xml.gz"));
    assert_eq!(store.plugin_setting("p", "playlist_url").unwrap().as_deref(), Some("http://iptv.example/get.php?username=u&password=p"));
    assert_eq!(store.plugin_setting("p", "epg_url").unwrap().as_deref(), Some("https://guide.example/epg.xml.gz"));
}

#[test]
fn an_ask_is_shown_with_its_link_whole_and_a_picture_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let ask = Ask { say: "Sign in: on your phone open plex.tv/link and enter 25Q4, then press Refresh now here.".into(), link: Some("plex.tv/link".into()), code: Some("25Q4".into()), after: None, watch: true, code_key: Some("pin".into()) };
    let shown = shown_ask("tv.lounge.plex", &ask, dir.path());
    assert_eq!((shown.link.as_deref(), shown.link_text.as_deref(), shown.code.as_deref()), (Some("https://plex.tv/link"), Some("plex.tv/link"), Some("25Q4")));
    assert!(shown.new_code && shown.watched);
    let png = shown.qr_png_path.unwrap();
    assert!(std::fs::metadata(&png).unwrap().len() > 0);
    // The same link keeps its picture; another link's takes its place.
    assert_eq!(shown_ask("tv.lounge.plex", &ask, dir.path()).qr_png_path.as_deref(), Some(png.as_str()));
    // One left empty by a power cut is drawn again.
    std::fs::write(&png, b"").unwrap();
    assert_eq!(shown_ask("tv.lounge.plex", &ask, dir.path()).qr_png_path.as_deref(), Some(png.as_str()));
    assert!(std::fs::metadata(&png).unwrap().len() > 0);
    let long = Ask { link: Some(format!("https://accounts.spotify.com/authorize?client_id={}", "a".repeat(60))), code: None, ..ask.clone() };
    let shown = shown_ask("tv.lounge.plex", &long, dir.path());
    assert_eq!(shown.link_text, None);
    assert!(shown.link.as_deref().is_some_and(|l| l.starts_with("https://accounts.spotify.com/authorize?client_id=aaa")));
    assert!(!Path::new(&png).exists());
    // Each plugin's pictures are its own, whatever another's id begins with.
    let other = shown_ask("tv.lounge.plex-two", &ask, dir.path()).qr_png_path.unwrap();
    assert_eq!(std::fs::read_dir(dir.path().join("tv.lounge.plex")).unwrap().count(), 1);
    assert!(Path::new(&other).starts_with(dir.path().join("tv.lounge.plex-two")));
    // With no link there is nothing to draw.
    let plain = shown_ask("tv.lounge.plex", &Ask { say: "Enter your server's address.".into(), ..Default::default() }, dir.path());
    assert_eq!((plain.link, plain.qr_png_path, plain.say.as_str()), (None, None, "Enter your server's address."));
    assert!(!plain.new_code && !plain.watched);
}

#[test]
fn only_a_web_address_is_shown_as_an_ask_s_link() {
    assert_eq!(web_link(" plex.tv/link ").as_deref(), Some("https://plex.tv/link"));
    assert_eq!(web_link("HTTP://192.168.0.10:8096/web/").as_deref(), Some("HTTP://192.168.0.10:8096/web/"));
    assert_eq!(web_link("plex.tv/link?next=https://app.plex.tv/x").as_deref(), Some("https://plex.tv/link?next=https://app.plex.tv/x"));
    assert_eq!(web_link("https://[fd00::5]:47990/pin").as_deref(), Some("https://[fd00::5]:47990/pin"));
    // Nothing a phone would run or that hides where it leads.
    for bad in ["javascript:alert(1)//://plex.tv/link", "javascript:alert(1)", "data:text/html,<script>", "intent://x#Intent;end", "https://user:pw@plex.tv/link", "plex.tv/link then more", ""] {
        assert_eq!(web_link(bad), None, "{bad}");
    }
    let dir = tempfile::tempdir().unwrap();
    let shown = shown_ask("tv.lounge.plex", &Ask { say: "Sign in".into(), link: Some("javascript:alert(1)//://plex.tv/link".into()), code: Some("25Q4".into()), ..Default::default() }, dir.path());
    assert_eq!((shown.link, shown.link_text, shown.qr_png_path, shown.code.as_deref()), (None, None, None, Some("25Q4")));
}

#[test]
fn the_person_s_own_refresh_starts_the_watch_over() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let ask = Ask { say: "Sign in".into(), code: Some("25Q4".into()), watch: true, ..Default::default() };
    plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: 0, first_ms: now_ms(), watch: None });
    assert!(!PendingAsk::carried_on(plugins.asks.lock().get("p"), &ask, now_ms()).1);
    plugins.refresh_asking();
    assert!(PendingAsk::carried_on(plugins.asks.lock().get("p"), &ask, now_ms()).1);
    assert!(plugins.refreshes.lock().queued.contains("p"));
    // A return to the home does not make what the plugin asks next a new ask.
    assert_eq!(plugins.ask_first.lock().get("p"), None);

    // An ask left for more than a day is looked at once on a return, and not watched again.
    let long_ago = now_ms() - WATCH_ON_RETURN_FOR_MS - 1;
    plugins.asks.lock().insert("old".into(), PendingAsk { ask: ask.clone(), since_ms: 0, first_ms: long_ago, watch: None });
    plugins.refresh_asking();
    assert!(!PendingAsk::carried_on(plugins.asks.lock().get("old"), &ask, now_ms()).1);
    assert!(plugins.refreshes.lock().queued.contains("old"));
    assert_eq!(plugins.ask_first.lock().get("old"), None);
    // The person's own refresh watches it again, and has what it asks next count as new.
    plugins.refresh_now("old");
    assert!(PendingAsk::carried_on(plugins.asks.lock().get("old"), &ask, now_ms()).1);
    assert_eq!(plugins.ask_first.lock().get("old"), Some(&0));
}

#[test]
fn when_a_plugin_first_asked_outlives_a_failed_refresh_and_a_restart() {
    let (day, now) = (86_400_000, 10 * 86_400_000);
    // Remembered through a refresh that failed, which took the ask itself away.
    assert_eq!(first_asked(Some(now - 3 * day), None, None, now), now - 3 * day);
    // After a restart the store has it, unless a full refresh has been made since.
    assert_eq!(first_asked(None, Some(now - 3 * day), None, now), now - 3 * day);
    assert_eq!(first_asked(None, Some(now - 3 * day), Some(now - 4 * day), now), now - 3 * day);
    assert_eq!(first_asked(None, Some(now - 3 * day), Some(now - day), now), now);
    // The person's own refresh makes it a new ask, and so does a time the clock cannot have given.
    assert_eq!(first_asked(Some(0), Some(now - 3 * day), None, now), now);
    assert_eq!(first_asked(None, Some(now + day), None, now), now);
    assert_eq!(first_asked(None, None, None, now), now);
}

#[test]
fn an_open_page_keeps_the_watch_and_starts_one_that_lapsed() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let ask = Ask { say: "Sign in".into(), code: Some("25Q4".into()), watch: true, ..Default::default() };
    let watched = |plugins: &PluginManager| PendingAsk::carried_on(plugins.asks.lock().get("p"), &ask, now_ms()).1;
    // A watch still running is carried on with no refresh of the page's own.
    plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: now_ms() - ASK_AGAIN_FOR_MS + 60_000, first_ms: now_ms(), watch: Some(1) });
    plugins.keep_watching("p");
    assert!(plugins.asks.lock().get("p").is_some_and(|p| now_ms() - p.since_ms < 1_000));
    assert!(plugins.refreshes.lock().queued.is_empty());
    // One that lapsed while its last check still sleeps is carried on the same way.
    plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: 0, first_ms: now_ms(), watch: Some(1) });
    plugins.keep_watching("p");
    assert!(watched(&plugins) && plugins.refreshes.lock().queued.is_empty());
    // One that lapsed with nothing sleeping starts again.
    plugins.asks.lock().insert("p".into(), PendingAsk { ask: ask.clone(), since_ms: 0, first_ms: now_ms(), watch: None });
    assert!(!watched(&plugins));
    plugins.keep_watching("p");
    assert!(watched(&plugins) && plugins.refreshes.lock().queued.contains("p"));
    // A page open longer than the limit no longer keeps the watch up.
    plugins.refreshes.lock().queued.clear();
    plugins.ask_pages.lock().insert("p".into(), (now_ms() - ASK_AGAIN_WHILE_SHOWN_MS, now_ms()));
    plugins.asks.lock().get_mut("p").unwrap().since_ms = 0;
    plugins.keep_watching("p");
    assert!(!watched(&plugins) && plugins.refreshes.lock().queued.is_empty());
    // Closed and opened again, or after the person's own refresh, it does.
    plugins.ask_pages.lock().insert("p".into(), (now_ms() - ASK_AGAIN_WHILE_SHOWN_MS, now_ms() - PAGE_GONE_MS - 1));
    plugins.keep_watching("p");
    assert!(watched(&plugins) && plugins.refreshes.lock().queued.contains("p"));
    plugins.ask_pages.lock().insert("p".into(), (now_ms() - ASK_AGAIN_WHILE_SHOWN_MS, now_ms()));
    plugins.refresh_now("p");
    plugins.asks.lock().get_mut("p").unwrap().since_ms = 0;
    plugins.keep_watching("p");
    assert!(watched(&plugins));
    // A step the person takes on the TV itself is not watched, page open or not.
    let typed = Ask { say: "Enter your server's address.".into(), ..Default::default() };
    plugins.asks.lock().insert("q".into(), PendingAsk { ask: typed, since_ms: 0, first_ms: now_ms(), watch: None });
    plugins.keep_watching("q");
    plugins.keep_watching("nobody");
    assert!(plugins.asks.lock().get("q").is_some_and(|p| p.since_ms == 0) && !plugins.refreshes.lock().queued.contains("q"));
    assert_eq!(plugins.ask_pages.lock().keys().collect::<Vec<_>>(), ["p"]);
}

#[test]
fn the_network_coming_back_brings_a_try_for_what_reached_no_server_and_for_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let inner = &core.inner;
    crate::engine::wait_for_graph(inner);
    let ids = ["offline", "refused", "erring", "off"];
    // Refreshed a moment ago, so none is due by the schedule's own count.
    let last = now_ms() - 1_000;
    {
        let mut state = inner.state.lock();
        state.plugins = ids.iter().map(|id| PluginEntry { id: (*id).into(), manifest: Manifest::default(), enabled: *id != "off" }).collect();
        for id in ids {
            let row = lounge_store::PluginRow {
                id: id.into(),
                manifest_json: "{}".into(),
                publisher: String::new(),
                enabled: id != "off",
                built_in: true,
                installed_ms: 0,
                last_refresh_ms: Some(last),
                last_error: Some("Radio didn't answer.".into()),
                last_success_ms: None,
            };
            state.store.plugin_upsert(&row).unwrap();
        }
    }
    // Each has failed a few times: for want of an answer, on a refused sign-in, and on a server's own error.
    let failing = |unreached: bool, refused: bool| Failing { again: 3, refused, unreached };
    inner.plugins.failing.lock().extend([("offline".to_string(), failing(true, false)), ("refused".to_string(), failing(false, true)), ("erring".to_string(), failing(false, false)), ("off".to_string(), failing(true, false))]);
    let refreshed = |id: &str| inner.state.lock().store.plugins().unwrap().into_iter().find(|r| r.id == id).and_then(|r| r.last_refresh_ms) != Some(last);

    // With the home out of sight nothing is refreshed; it is done once the home is back.
    inner.screen_on.store(false, Ordering::Relaxed);
    core.network_back();
    std::thread::sleep(Duration::from_millis(200));
    assert!(ids.iter().all(|id| !refreshed(id)));
    core.set_screen_state(true);
    let waited = std::time::Instant::now();
    while !refreshed("offline") {
        assert!(waited.elapsed() < Duration::from_secs(10), "the plugin that reached no server was never tried");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));
    assert!(!refreshed("refused") && !refreshed("erring") && !refreshed("off"));
    // The others keep the waits they have built up.
    assert_eq!(inner.plugins.failing.lock().get("erring").map(|f| f.again), Some(3));
}

#[test]
fn a_fetch_that_reaches_no_server_is_tried_when_the_network_returns_and_then_fails_as_a_first_time() {
    use lounge_plugin_api::HttpRequest;
    use lounge_plugins::host::Services;
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let inner = &core.inner;
    crate::engine::wait_for_graph(inner);
    let last = now_ms() - 1_000;
    {
        let mut state = inner.state.lock();
        let manifest = Manifest { fetch_hosts: vec!["nothing-here.invalid".into()], ..Default::default() };
        state.plugins = vec![PluginEntry { id: "p".into(), manifest, enabled: true }];
        let row = lounge_store::PluginRow {
            id: "p".into(),
            manifest_json: "{}".into(),
            publisher: String::new(),
            enabled: true,
            built_in: true,
            installed_ms: 0,
            last_refresh_ms: Some(last),
            last_error: Some("Nothing answered.".into()),
            last_success_ms: None,
        };
        state.store.plugin_upsert(&row).unwrap();
    }
    // Three refreshes in a row fail on a name that cannot be looked up.
    for _ in 0..3 {
        inner.plugins.forget_answers("p");
        assert!(inner.plugins.services.fetch_worded("p", &HttpRequest::get("http://nothing-here.invalid/x")).unwrap_err().unreached);
        inner.plugins.note_failure("p");
    }
    let failing = || inner.plugins.failing.lock().get("p").copied();
    assert_eq!(failing().map(|f| (f.again, f.unreached)), Some((2, true)));

    core.network_back();
    let refreshed = || inner.state.lock().store.plugins().unwrap().into_iter().find(|r| r.id == "p").and_then(|r| r.last_refresh_ms) != Some(last);
    let waited = Instant::now();
    while !refreshed() || inner.plugins.refreshing().contains("p") {
        assert!(waited.elapsed() < Duration::from_secs(10), "the plugin was never tried");
        std::thread::sleep(Duration::from_millis(10));
    }
    // That try failed too, on something else, and waits no longer than a first failure does.
    assert_eq!(failing().map(|f| (f.again, f.unreached)), Some((0, false)));
}

#[test]
fn a_refused_sign_in_keeps_its_long_wait_through_a_time_with_no_network() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    plugins.failing.lock().insert("p".into(), Failing { again: 7, refused: true, unreached: false });
    // A refresh with no network says nothing new of the sign-in.
    plugins.forget_answers("p");
    plugins.note_unreached("p");
    plugins.note_failure("p");
    assert_eq!(plugins.failing.lock().get("p").map(|f| (f.again, f.refused, f.unreached)), Some((8, true, true)));
    // The network's return brings one try, and the count stands.
    plugins.try_after_network_back("p", false);
    assert!(plugins.refreshes.lock().queued.contains("p"));
    assert_eq!(plugins.failing.lock().get("p").map(|f| (f.again, f.refused)), Some((8, true)));
    // A sign-in refused in the same refresh as an address that was not reached counts as refused.
    plugins.forget_answers("q");
    plugins.note_unreached("q");
    plugins.note_answer("q", Some(401));
    plugins.note_failure("q");
    assert_eq!(plugins.failing.lock().get("q").map(|f| (f.refused, f.unreached)), Some((true, false)));
}

#[test]
fn a_refresh_that_fails_for_want_of_a_network_that_came_meanwhile_is_followed_by_one_more() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let started = Instant::now();
    let running = Running::begin(&plugins, "p", false).unwrap();
    plugins.note_unreached("p");
    *plugins.network_back.lock() = (Some(Instant::now()), false);
    plugins.note_failed_refresh("p", started);
    drop(running);
    assert!(plugins.refreshes.lock().queued.contains("p"));
    // The one that follows began after the network came, so its failure brings no third.
    let running = Running::from_queue(&plugins, "p").unwrap();
    plugins.forget_answers("p");
    plugins.note_unreached("p");
    plugins.note_failed_refresh("p", Instant::now());
    drop(running);
    assert!(plugins.refreshing().is_empty());
    assert_eq!(plugins.failing.lock().get("p").map(|f| f.again), Some(0));

    // A refused sign-in that is running when the network comes is not followed by another.
    plugins.failing.lock().insert("r".into(), Failing { again: 2, refused: true, unreached: true });
    let running = Running::begin(&plugins, "r", false).unwrap();
    plugins.try_after_network_back("r", false);
    // Nor is it when that refresh was answered with a refusal.
    plugins.forget_answers("r");
    plugins.note_answer("r", Some(401));
    plugins.note_failed_refresh("r", started);
    drop(running);
    assert!(plugins.refreshing().is_empty());
    // One that reached nothing while the network came is followed, and keeps its count.
    let running = Running::begin(&plugins, "r", false).unwrap();
    plugins.forget_answers("r");
    plugins.note_unreached("r");
    plugins.note_failed_refresh("r", started);
    drop(running);
    assert!(plugins.refreshes.lock().queued.contains("r"));
    assert_eq!(plugins.failing.lock().get("r").map(|f| (f.again, f.refused)), Some((4, true)));
}

#[test]
fn a_plugin_never_has_two_refreshes_running_and_one_asked_for_meanwhile_follows() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let queued = |id: &str| plugins.refreshes.lock().queued.contains(id);
    plugins.refresh_soon("p");
    assert!(queued("p"));
    let running = Running::begin(&plugins, "p", false).expect("the first to take it runs it");
    assert!(!queued("p"));
    assert!(plugins.refreshing().contains("p"));
    // Nothing asked for meanwhile: the plugin is free once the refresh ends.
    drop(running);
    assert!(plugins.refreshing().is_empty());

    // Asked for while it runs, another follows rather than joining it.
    let running = Running::begin(&plugins, "p", false).unwrap();
    plugins.refresh_soon("p");
    assert!(!queued("p"));
    assert!(Running::begin(&plugins, "p", false).is_none(), "a second worker must not start it too");
    // A different plugin is not held up.
    assert!(Running::begin(&plugins, "q", false).is_some());
    drop(running);
    assert!(queued("p"));
}

#[test]
fn a_refresh_the_person_asked_for_is_queued_apart_and_marked() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let job = |rx: &crossbeam_channel::Receiver<PluginJob>| match rx.try_recv() {
        Ok(PluginJob::Refresh(id)) => Some(id),
        _ => None,
    };
    // Already waiting among the others, it is queued again ahead of them.
    plugins.refresh_soon("p");
    plugins.refresh_now("p");
    assert_eq!(job(&jobs.asked).as_deref(), Some("p"));
    assert!(Running::from_queue(&plugins, "p").unwrap().asked_for);
    assert_eq!(job(&jobs.refresh).as_deref(), Some("p"));
    assert!(Running::from_queue(&plugins, "p").is_none(), "the copy left behind does not run it again");

    // One asked for while another runs follows it, ahead of the others.
    let running = Running::begin(&plugins, "p", false).unwrap();
    plugins.refresh_now("p");
    assert!(!running.asked_for);
    drop(running);
    assert!(job(&jobs.refresh).is_none());
    assert_eq!(job(&jobs.asked).as_deref(), Some("p"));
    assert!(Running::from_queue(&plugins, "p").unwrap().asked_for);

    // So does one the press thread asked for while another ran.
    let running = Running::begin(&plugins, "p", false).unwrap();
    assert!(Running::begin(&plugins, "p", true).is_none());
    drop(running);
    assert_eq!(job(&jobs.asked).as_deref(), Some("p"));
    assert!(Running::from_queue(&plugins, "p").unwrap().asked_for);

    // A refresh the schedule brings afterwards is not marked.
    plugins.refresh_soon("p");
    assert_eq!(job(&jobs.refresh).as_deref(), Some("p"));
    assert!(!Running::from_queue(&plugins, "p").unwrap().asked_for);
}

#[test]
fn a_module_is_let_go_once_no_call_has_used_it_for_a_while() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let wasm = wat::parse_str(
        r#"(module (memory (export "memory") 1)
              (func (export "lg_alloc") (param i32) (result i32) (i32.const 8))
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_manifest") (result i64) (i64.const 0))
              (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0)))"#,
    )
    .unwrap();
    let id = "tv.example.idle";
    std::fs::create_dir_all(plugins.plugin_dir(id).unwrap()).unwrap();
    std::fs::write(plugins.plugin_dir(id).unwrap().join("plugin.wasm"), wasm).unwrap();
    let first = plugins.loaded(id, &Manifest::default()).unwrap();
    // A call soon after finds the same module, and using it keeps it.
    assert!(Arc::ptr_eq(&first, &plugins.loaded(id, &Manifest::default()).unwrap()));
    plugins.forget_idle_modules();
    assert_eq!(plugins.loaded.lock().len(), 1);
    // One kept from before an update is not used under the new version's manifest.
    let updated = Manifest { version: "9.9.9".into(), ..Manifest::default() };
    let reloaded = plugins.loaded(id, &updated).unwrap();
    assert!(!Arc::ptr_eq(&first, &reloaded));
    assert_eq!(reloaded.manifest.version, "9.9.9");
    assert!(Arc::ptr_eq(&reloaded, &plugins.loaded(id, &updated).unwrap()));
    plugins.forget_modules_idle_for(Duration::ZERO);
    assert!(plugins.loaded.lock().is_empty());
    // The next call loads it again from its file.
    assert!(!Arc::ptr_eq(&first, &plugins.loaded(id, &Manifest::default()).unwrap()));
}

#[test]
fn a_wait_is_watched_from_its_first_ask_however_the_code_changes() {
    let ask = |code: &str, watch: bool| Ask { say: "Sign in".into(), code: Some(code.into()), watch, ..Default::default() };
    assert_eq!(PendingAsk::carried_on(None, &ask("A", true), 1_000), (1_000, true));
    assert_eq!(PendingAsk::carried_on(None, &ask("A", false), 1_000), (1_000, false));
    // An ask made again with none before it is watched while it is young, and not once it is old.
    let day = WATCH_ON_RETURN_FOR_MS;
    assert_eq!(PendingAsk::begun(None, &ask("A", true), 5 * day, 5 * day), (5 * day, true));
    assert_eq!(PendingAsk::begun(None, &ask("A", true), 5 * day, 6 * day - 1), (6 * day - 1, true));
    assert_eq!(PendingAsk::begun(None, &ask("A", true), 5 * day, 6 * day), (5 * day, false));
    let earlier = PendingAsk { ask: ask("A", true), since_ms: 1_000, first_ms: 1_000, watch: Some(7) };
    assert_eq!(PendingAsk::carried_on(Some(&earlier), &ask("B", true), 1_000 + ASK_AGAIN_FOR_MS - 1), (1_000, true));
    assert_eq!(PendingAsk::carried_on(Some(&earlier), &ask("B", true), 1_000 + ASK_AGAIN_FOR_MS), (1_000, false));
}

#[test]
fn clipping_respects_characters() {
    assert_eq!(clip_bytes("héllo", 2), "h");
    assert_eq!(clip_bytes("héllo", 3), "hé");
    assert_eq!(clip_bytes("abc", 10), "abc");
    assert_eq!(clip_chars("Готово", 6), "Готово");
    assert_eq!(clip_chars("Готово", 3), "Гот");
    assert_eq!(clip_chars("abc", 2), "ab");
}

#[test]
fn a_plugin_s_log_shows_where_an_address_leads_and_nothing_more() {
    let logs = Logs::default();
    push_log(&logs, "p", 1, "GET https://user:pw@host/path?token=x failed");
    let line = logs.lines.lock()["p"][0].clone();
    assert!(line.ends_with(" info: GET https://host/path failed"), "{line}");
    assert_eq!(redact_urls("→http://u:p@a.tv/x?k=v and \"ftp://b.tv/y#z\""), "→http://a.tv/x and \"ftp://b.tv/y\"");
    assert_eq!(redact_urls("odd :// text, no address"), "odd :// text, no address");
    // Any mark may be part of a password, so an address goes on to the next space, even where a
    // Chinese sentence after it goes too.
    for mark in ["，", "。", "；", "：", "！", "？", "、", "（", "）", "”", "密", "の", "ท"] {
        for (address, kept) in [
            ("http://a.tv/x?password=abc@SECRET", "http://a.tv/x"),
            ("http://a.tv/x?k=v&password=P@SECRET", "http://a.tv/x"),
            ("http://a.tv/x#t@SECRET", "http://a.tv/x"),
            ("http://a.tv?@SECRET", "http://a.tv"),
        ] {
            let address = address.replace('@', mark);
            assert_eq!(redact_urls(&format!("读取{address} failed")), format!("读取{kept} failed"), "{address}");
        }
        let signed = format!("http://bob:P{mark}SECRET@a.tv/x failed");
        assert_eq!(redact_urls(&signed), "http://a.tv/x failed");
    }
    // Right after the server nothing is cut, so the sentence stays.
    assert_eq!(redact_urls("无法连接http://nas:8096，请检查服务器。"), "无法连接http://nas:8096，请检查服务器。");
    // A sign-in link is written without its scheme, so it reaches the phone whole.
    let sign_in = "open accounts.example.com/authorize?client_id=abc&code_challenge=xyz.";
    assert_eq!(redact_urls(sign_in), sign_in);
}

#[test]
fn an_address_kept_as_a_secret_is_only_ever_told_by_its_server() {
    let logs = Logs::default();
    logs.note_secret("tv", "http://TV.example.com:8080/playlist/alice/s3cret/m3u_plus");
    logs.note_secret("tv", "hunter2/with.a.slash");
    logs.note_secret("tv", "cal.example.org/ical/private-abc/basic.ics");
    let cut = |text: &str| logs.cut("tv", text);
    assert_eq!(cut("http://tv.example.com:8080/playlist/alice/s3cret/m3u_plus took too long"), "http://tv.example.com:8080 took too long");
    assert_eq!(cut("tv.example.com:8080/live/alice/s3cret/1.ts and \"https://tv.example.com/x\" fail"), "tv.example.com:8080 and \"https://tv.example.com\" fail");
    assert_eq!(cut("https://Cal.example.org/ical/private-abc/basic.ics: 404"), "https://Cal.example.org 404");
    assert_eq!(cut("the server at tv.example.com:8080 is away"), "the server at tv.example.com:8080 is away");
    assert_eq!(cut("https://other.example/path é"), "https://other.example/path é");
    for mark in ["，", "。", "；", "：", "！", "？", "、", "（", "）", "”", "张伟", "の", "ท"] {
        for rest in ["/get/bob/pa@ss99", "/ical/@-SECRET", "/x?k=@SECRET", "?k=@SECRET", "#@SECRET"] {
            let rest = rest.replace('@', mark);
            assert_eq!(cut(&format!("无法读取http://tv.example.com{rest} failed")), "无法读取http://tv.example.com failed", "{rest}");
            assert_eq!(cut(&format!("tv.example.com:8080{rest} failed")), "tv.example.com:8080 failed", "{rest}");
        }
    }
    assert_eq!(logs.cut("other", "http://tv.example.com/path"), "http://tv.example.com/path");
    // A secret that is no address is left out wherever a plugin, or a panic in it, repeats it.
    logs.note_secret("tv", " S3CR3Tkey ");
    logs.note_secret("tv", "1234");
    assert_eq!(cut("panicked at src/lib.rs:9:5: bad S3CR3Tkey at 1234"), "panicked at src/lib.rs:9:5: bad … at 1234");
    assert_eq!(logs.cut("other", "bad S3CR3Tkey"), "bad S3CR3Tkey");
    // A password that looks like addresses once split at a Chinese comma is still a password.
    logs.note_secret("other", "a/b，c.d/e");
    assert_eq!(logs.cut("other", "sign-in a/b，c.d/e refused"), "sign-in … refused");
    logs.note_secret("semi", "https://one.example/private-a;https://two.example/private-b");
    assert_eq!(logs.cut("semi", "https://two.example/private-b and https://one.example/private-a"), "https://two.example and https://one.example");
    logs.note_secret("word", "a/b;c.d/e");
    assert_eq!(logs.cut("word", "sign-in a/b;c.d/e refused"), "sign-in … refused");
    logs.note_secret("zh", "https://one.example/private-a，https://two.example/private-b");
    assert_eq!(logs.cut("zh", "https://two.example/private-b and https://one.example/private-a"), "https://two.example and https://one.example");
    logs.note_secret("cal", "https://one.example/private-a/basic.ics\nhttps://two.example/private-b/basic.ics, three.example/private-c");
    let said = logs.cut("cal", "https://two.example/private-b/basic.ics and https://three.example/private-c and https://one.example/private-a/x");
    assert_eq!(said, "https://two.example and https://three.example and https://one.example");
    for not_an_address in ["hunter2", "a/b", "correct horse.battery/staple", ""] {
        assert_eq!(server_of(not_an_address), None);
    }
    assert_eq!(server_of("http://u:p@[fe80::1]:80/x").as_deref(), Some("[fe80::1]"));
}

#[test]
fn pruning_keeps_what_the_refresh_names_and_what_arrived_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("a.img");
    let stale = dir.path().join("b.img");
    let searched = dir.path().join("c.img");
    for p in [&keep, &stale, &searched] {
        std::fs::write(p, b"x").unwrap();
    }
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    for p in [&keep, &stale] {
        std::fs::File::options().write(true).open(p).unwrap().set_modified(hour_ago).unwrap();
    }
    let ready = vec![ReadyItem { item: ApiItem::default(), poster: Some(keep.to_string_lossy().into_owned()), thumbnail: None, logo: None }];
    prune_art_dir(dir.path(), &ready, hour_ago + Duration::from_secs(60));
    assert!(keep.exists());
    assert!(!stale.exists());
    assert!(searched.exists(), "a search's picture saved during the refresh stays");
}

#[test]
fn a_wallpaper_may_bring_a_larger_picture_than_a_tile() {
    // Every request gets the same 5 MB picture.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let body = vec![0u8; 5 * 1024 * 1024];
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut s, &mut buf);
            let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
            let _ = std::io::Write::write_all(&mut s, head.as_bytes());
            let _ = std::io::Write::write_all(&mut s, &body);
        }
    });
    let manifest = Manifest { fetch_hosts: vec!["127.0.0.1".into()], ..Default::default() };
    let fetcher = Fetcher::guarded(reach(&manifest, &|_| None));
    let dir = tempfile::tempdir().unwrap();
    let item = |id: &str, kind: ApiItemKind| ApiItem { id: id.into(), title: id.into(), kind, thumbnail: Some(format!("http://127.0.0.1:{port}/{id}.jpg")), ..Default::default() };
    let budget = ArtBudget { downloads: 10, bytes: 64 * 1024 * 1024, deadline: Instant::now() + Duration::from_secs(20) };
    let (ready, _) = with_artwork(&fetcher, &|h| host_permitted(&manifest, h, &|_| None), dir.path(), vec![item("painting", ApiItemKind::Wallpaper), item("tile", ApiItemKind::Program)], &budget);
    assert!(ready[0].thumbnail.is_some(), "the wallpaper's picture is kept");
    assert!(ready[1].thumbnail.is_none(), "a tile's picture over 4 MB is not");
}

#[test]
fn word_kept_for_a_plugin_says_how_things_stand_and_is_only_so_much() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let word = |what: Deed, item: &str| Told { what, item: item.into() };
    for told in [word(Deed::Watched, "a"), word(Deed::Hidden, "a"), word(Deed::Hidden, "b"), word(Deed::Unwatched, "a"), word(Deed::Shown, "b"), word(Deed::Watched, "c")] {
        plugins.keep_word("p", told);
    }
    // The mark on one and the hiding of another were taken back before anyone was told, so
    // neither is told. Hiding and marking are two matters, so the hiding of the first stands.
    let waiting = plugins.untold.lock().get("p").cloned().unwrap();
    assert_eq!(waiting.told, [word(Deed::Hidden, "a"), word(Deed::Watched, "c")]);
    // The same thing said twice waits once, at the end.
    plugins.keep_word("p", word(Deed::Hidden, "a"));
    assert_eq!(plugins.untold.lock().get("p").unwrap().told, [word(Deed::Watched, "c"), word(Deed::Hidden, "a")]);
    // Each plugin's word is its own.
    plugins.keep_word("q", word(Deed::Hidden, "a"));
    assert_eq!(plugins.untold.lock().get("q").map(|word| word.told.len()), Some(1));
    // Past the most that waits, the rest is counted and not kept.
    for n in 0..MAX_UNTOLD + 5 {
        plugins.keep_word("p", word(Deed::Hidden, &format!("many{n}")));
    }
    let waiting = plugins.untold.lock().get("p").cloned().unwrap();
    assert_eq!((waiting.told.len(), waiting.left_out), (MAX_UNTOLD, 7));
    plugins.forget_word("p");
    assert!(plugins.untold.lock().get("p").is_none());
}

#[test]
fn word_that_takes_back_what_was_left_out_is_left_out_too() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let word = |what: Deed, item: &str| Told { what, item: item.into() };
    for n in 0..MAX_UNTOLD {
        plugins.keep_word("p", word(Deed::Hidden, &format!("many{n}")));
    }
    // With no room the hiding of x is left out. Taking back another hiding makes room, and
    // the showing of x would then tell the plugin of a hiding it never heard of.
    plugins.keep_word("p", word(Deed::Hidden, "x"));
    plugins.keep_word("p", word(Deed::Shown, "many0"));
    plugins.keep_word("p", word(Deed::Shown, "x"));
    let waiting = plugins.untold.lock().get("p").cloned().unwrap();
    assert!(!waiting.told.iter().any(|told| told.item == "x"), "{:?}", waiting.told.last());
    assert_eq!((waiting.told.len(), waiting.left_out), (MAX_UNTOLD - 1, 1));
    // A mark is another matter, and is kept.
    plugins.keep_word("p", word(Deed::Watched, "x"));
    assert_eq!(plugins.untold.lock().get("p").unwrap().told.last(), Some(&word(Deed::Watched, "x")));

    // Past what can be remembered, everything after is left out.
    plugins.forget_word("p");
    for n in 0..=MAX_UNTOLD * 2 {
        plugins.keep_word("p", word(Deed::Hidden, &format!("many{n}")));
    }
    plugins.keep_word("p", word(Deed::Shown, "many0"));
    plugins.keep_word("p", word(Deed::Shown, &format!("many{}", MAX_UNTOLD * 2)));
    let waiting = plugins.untold.lock().get("p").cloned().unwrap();
    assert_eq!((waiting.told.len(), waiting.unsaid.len(), waiting.left_out), (MAX_UNTOLD - 1, MAX_UNTOLD, MAX_UNTOLD + 2));
}

#[test]
fn a_plugin_whose_telling_panics_still_hears_what_came_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let word = |what: Deed, item: &str| Told { what, item: item.into() };
    plugins.telling.lock().insert("p".to_string());
    plugins.keep_word("p", word(Deed::Hidden, "a"));
    // Each call takes its batch as telling does, then panics. Word comes during the first.
    let batches = Mutex::new(Vec::new());
    tell_in_turn(&plugins, "p", || {
        let batch = plugins.untold.lock().remove("p").unwrap().told;
        let first = batches.lock().is_empty();
        batches.lock().push(batch);
        if first {
            plugins.keep_word("p", word(Deed::Hidden, "b"));
        }
        panic!("the module fell over");
    });
    // The word that came was told, the batch that panicked was not tried again, and the
    // plugin is free for the next.
    assert_eq!(*batches.lock(), [vec![word(Deed::Hidden, "a")], vec![word(Deed::Hidden, "b")]]);
    assert!(plugins.untold.lock().is_empty() && plugins.telling.lock().is_empty());
}

#[test]
fn a_tile_s_live_picture_keeps_its_headers_over_a_restart_and_a_search() {
    let dir = tempfile::tempdir().unwrap();
    let open = || PluginManager::new(&dir.path().join("data"), &dir.path().join("cache")).0;
    let tile = |url: &str, key: &str| ReadyItem {
        item: ApiItem { id: url.into(), action: lounge_plugin_api::Action::live(url, "Camera").header("X-Key", key), ..Default::default() },
        poster: None,
        thumbnail: None,
        logo: None,
    };
    let key = |plugins: &PluginManager, url: &str| plugins.live_headers("tv.example.cams", url).get("X-Key").cloned();
    let plugins = open();
    std::fs::create_dir_all(plugins.plugin_dir("tv.example.cams").unwrap()).unwrap();
    plugins.note_tile_live("tv.example.cams", &[tile("http://cam/yard", "yard")], false);
    plugins.note_tile_live("tv.example.cams", &[tile("http://cam/found", "found")], true);
    // A refresh leaves what the search named, and a search what the refresh named.
    plugins.note_tile_live("tv.example.cams", &[tile("http://cam/yard", "yard"), tile("http://cam/door", "door")], false);
    plugins.note_tile_live("tv.example.cams", &[tile("http://cam/found", "found")], true);
    assert_eq!([key(&plugins, "http://cam/yard"), key(&plugins, "http://cam/found")], [Some("yard".into()), Some("found".into())]);
    // A picture a press opened follows the tile that names its address now.
    plugins.note_live("tv.example.cams", "http://cam/door", "open", [("X-Key".to_string(), "old".to_string())].into());
    plugins.note_tile_live("tv.example.cams", &[tile("http://cam/door", "new")], false);
    assert_eq!([key(&plugins, "http://cam/door"), key(&plugins, "http://cam/yard")], [Some("new".into()), None]);

    // After a restart the refresh's are known before it runs again, and the search's are not.
    let restarted = open();
    assert_eq!([key(&restarted, "http://cam/door"), key(&restarted, "http://cam/found")], [Some("new".into()), None]);
    // A plugin turned off or removed leaves none behind.
    restarted.forget_live("tv.example.cams");
    assert_eq!(key(&open(), "http://cam/door"), None);
    // One with no such tiles keeps no file.
    plugins.note_tile_live("tv.example.cams", &[tile("http://cam/door", "new")], false);
    plugins.note_tile_live("tv.example.cams", &[], false);
    assert!(!plugins.plugin_dir("tv.example.cams").unwrap().join(TILE_LIVE_FILE).exists());
}

#[test]
fn a_carried_picture_is_only_ever_a_file_in_the_plugin_s_own_folder() {
    let dir = tempfile::tempdir().unwrap();
    let carried = dir.path().join("p").join("assets");
    std::fs::create_dir_all(&carried).unwrap();
    let (sun, gone) = ("a".repeat(64), "b".repeat(64));
    std::fs::write(carried.join(&sun), b"picture").unwrap();
    let outside = dir.path().join("private.img");
    std::fs::write(&outside, b"another plugin's picture").unwrap();
    let listed = |pairs: &[(&str, &str)]| Manifest { assets: pairs.iter().map(|(name, hash)| (name.to_string(), hash.to_string())).collect(), ..Default::default() };
    let named = |logo: &str| ReadyItem { item: ApiItem { id: logo.into(), logo: Some(logo.into()), ..Default::default() }, poster: None, thumbnail: None, logo: None };
    let items = || vec![named("asset:sun.png"), named("asset:gone.png"), named("asset:away.png"), named("asset:up.png"), named("asset:unknown.png"), named("asset:unknown.png")];
    // A manifest kept by a Lounge that did not check it may list a path where a hash goes.
    let manifest = listed(&[("sun.png", &sun), ("gone.png", &gone), ("away.png", &outside.to_string_lossy()), ("up.png", "../../private.img")]);
    let art = dir.path().join("art");
    let (ready, unlisted, missing, undrawn) = with_carried(Some(dir.path().join("p")), &art, &manifest, items());
    assert_eq!(ready.iter().map(|r| r.logo.clone()).collect::<Vec<_>>(), [Some(carried.join(&sun).to_string_lossy().into_owned()), None, None, None, None, None]);
    assert_eq!((unlisted, missing, undrawn), (3, 1, 0));
    // A bundle that carries nothing shows nothing for the name.
    assert_eq!(with_carried(Some(dir.path().join("p")), &art, &Manifest::default(), items()).1, 5);
}

#[test]
fn a_carried_svg_is_kept_under_its_own_name_and_one_that_is_not_drawn_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let carried = dir.path().join("p").join("assets");
    let art = dir.path().join("art");
    std::fs::create_dir_all(&carried).unwrap();
    let svg = br#"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"><circle cx="5" cy="5" r="4"/></svg>"#;
    let growing = br#"<!DOCTYPE svg [<!ENTITY a "aaaa">]><svg xmlns="http://www.w3.org/2000/svg"><text>&a;</text></svg>"#;
    let large = [svg.as_slice(), &vec![b' '; lounge_plugin_api::MAX_VECTOR_BYTES]].concat();
    let page = b"<html><body>not a picture</body></html>";
    let files: [(&str, &[u8]); 5] = [("sun.svg", svg), ("grow.svg", growing), ("large.svg", &large), ("page.svg", page), ("photo.png", b"\x89PNG picture")];
    let hashes: Vec<String> = (0..files.len()).map(|i| char::from(b'a' + i as u8).to_string().repeat(64)).collect();
    for ((_, bytes), hash) in files.iter().zip(&hashes) {
        std::fs::write(carried.join(hash), bytes).unwrap();
    }
    let manifest = Manifest { assets: files.iter().zip(&hashes).map(|((name, _), hash)| (name.to_string(), hash.clone())).collect(), ..Default::default() };
    let items = files.iter().map(|(name, _)| ReadyItem { item: ApiItem { id: name.to_string(), logo: Some(format!("asset:{name}")), ..Default::default() }, poster: None, thumbnail: None, logo: None }).collect();
    let (ready, unlisted, missing, undrawn) = with_carried(Some(dir.path().join("p")), &art, &manifest, items);
    let kept = art.join(format!("{}.svg", hashes[0]));
    assert_eq!(ready[0].logo.as_deref(), Some(kept.to_str().unwrap()));
    assert_eq!(std::fs::read(&kept).unwrap(), svg);
    // One with a document type, one too large and a page that is no SVG show nothing.
    assert_eq!(ready[1..4].iter().filter(|r| r.logo.is_some()).count(), 0);
    assert_eq!((unlisted, missing, undrawn), (0, 0, 3));
    // Any other picture stays where it was installed, to be read and resized.
    assert_eq!(ready[4].logo.as_deref(), Some(carried.join(&hashes[4]).to_str().unwrap()));
    assert_eq!(std::fs::read_dir(&art).unwrap().count(), 1);
}

#[test]
fn a_picture_behind_a_key_is_fetched_with_its_item_s_headers() {
    // The server gives a picture only to a request that carries the key.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
            let keyed = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase().contains("x-api-key: secret");
            let reply = if keyed { "HTTP/1.1 200 OK\r\ncontent-length: 7\r\nconnection: close\r\n\r\npicture" } else { "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n" };
            let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
        }
    });
    let manifest = Manifest { fetch_hosts: vec!["127.0.0.1".into()], ..Default::default() };
    let fetcher = Fetcher::guarded(reach(&manifest, &|_| None));
    let dir = tempfile::tempdir().unwrap();
    let item = |id: &str, headers: &[(&str, &str)]| ApiItem {
        id: id.into(),
        title: id.into(),
        poster: Some(format!("http://127.0.0.1:{port}/{id}/poster.jpg")),
        thumbnail: Some(format!("http://127.0.0.1:{port}/{id}/wide.jpg")),
        picture_headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        ..Default::default()
    };
    let budget = ArtBudget { downloads: 10, bytes: 64 * 1024 * 1024, deadline: Instant::now() + Duration::from_secs(20) };
    // A header whose value is not one line is left out, and the rest still go.
    let mut shared = item("shared", &[]);
    shared.poster = Some(format!("http://127.0.0.1:{port}/keyed/poster.jpg"));
    let items = vec![item("keyed", &[("X-Api-Key", "secret"), ("X-Note", "two\nlines")]), item("bare", &[]), item("wrong", &[("X-Api-Key", "guess")]), shared];
    let (ready, _) = with_artwork(&fetcher, &|h| host_permitted(&manifest, h, &|_| None), dir.path(), items, &budget);
    assert!(ready[0].poster.is_some() && ready[0].thumbnail.is_some(), "both of the keyed item's pictures came");
    assert!(ready[1].poster.is_none() && ready[2].thumbnail.is_none(), "a picture asked for without the key did not");
    // A picture two items name is fetched once, with the headers of the first.
    assert_eq!((ready[3].poster.as_ref(), ready[3].thumbnail.is_none()), (ready[0].poster.as_ref(), true));
}

const BUILT_IN: &str = "tv.lounge.testbuiltin";

/// A signed bundle of a plugin named `name` at version 1, whose refreshes bring nothing.
fn built_in_bundle(dir: &Path, name: &str) -> String {
    bundle_reaching(dir, name, "[]")
}

/// As [built_in_bundle], for a plugin that may reach `hosts`, written as its manifest lists them.
fn bundle_reaching(dir: &Path, name: &str, hosts: &str) -> String {
    use ed25519_dalek::{Signer, SigningKey};
    let manifest = format!(r#"{{"id":"{BUILT_IN}","name":"{name}","version":"1","kinds":["content"],"fetch_hosts":{hosts}}}"#);
    let ok = format!(r#"{{"ok":{manifest}}}"#);
    let empty = r#"{"ok":[]}"#;
    let wasm = wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 2)
          (global $heap (mut i32) (i32.const 32768))
          (data (i32.const 1024) "{m}")
          (data (i32.const 16384) "{e}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const 16384) (i64.const 32)) (i64.const {el}))))"#,
        m = ok.replace('"', "\\\""),
        e = empty.replace('"', "\\\""),
        ml = ok.len(),
        el = empty.len(),
    ))
    .unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    let sig = key.sign(&lounge_plugins::bundle::Bundle::signed_bytes(manifest.as_bytes(), &wasm));
    let path = dir.join(format!("{name}.lgp"));
    lounge_plugins::bundle::Bundle::write(&path, manifest.as_bytes(), &wasm, &key.verifying_key().to_bytes(), &sig.to_bytes()).unwrap();
    path.to_string_lossy().into_owned()
}

fn until(what: &str, done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(15), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_built_in_plugin_an_update_brings_refreshes_in_its_turn() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let inner = &core.inner;
    let install = |name: &str, built_in: bool| inner.plugin_install(Path::new(&built_in_bundle(dir.path(), name)), built_in).unwrap();
    install("Test", true);
    inner.plugin_switch(BUILT_IN, true);
    until("the first refresh", || !inner.plugins.refreshing().contains(BUILT_IN));
    // A refresh held running keeps what an install asks for in view: one more to follow, and
    // whether the person asked for it.
    let followed = |name: &str, built_in: bool| {
        let running = refresh::Running::begin(&inner.plugins, BUILT_IN, false).unwrap();
        let info = install(name, built_in);
        let refreshes = inner.plugins.refreshes.lock();
        let asked = (refreshes.running.get(BUILT_IN) == Some(&true), refreshes.asked_for.contains(BUILT_IN));
        drop(refreshes);
        drop(running);
        until("the refresh that follows", || !inner.plugins.refreshing().contains(BUILT_IN));
        assert!(info.enabled);
        asked
    };
    // The same copy again, the update's changed copy, and then one the person gives.
    assert_eq!(followed("Test", true), (true, false));
    assert_eq!(followed("Changed", true), (true, false));
    assert_eq!(followed("Given", false), (true, true));
}

#[test]
fn a_built_in_plugin_that_is_off_stays_off_through_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let inner = &core.inner;
    let install = |name: &str| inner.plugin_install(Path::new(&built_in_bundle(dir.path(), name)), true).unwrap();
    install("Test");
    for name in ["Test", "Changed"] {
        let info = install(name);
        assert!(!info.enabled && !info.refreshing, "{name}");
        assert!(!inner.plugins.refreshing().contains(BUILT_IN), "{name}");
    }
}

#[test]
fn a_built_in_plugin_damaged_on_disk_is_installed_again() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let inner = &core.inner;
    let bundle = built_in_bundle(dir.path(), "Test");
    inner.plugin_install(Path::new(&bundle), true).unwrap();
    let module = inner.plugins.plugin_dir(BUILT_IN).unwrap().join("plugin.wasm");
    let whole = std::fs::read(&module).unwrap();
    std::fs::write(&module, &whole[..whole.len() / 2]).unwrap();
    inner.plugin_install(Path::new(&bundle), true).unwrap();
    assert_eq!(std::fs::read(&module).unwrap(), whole);
}

#[test]
fn a_press_nobody_waits_for_any_more_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let press = |asked: Instant| {
        let (reply, answer) = crossbeam_channel::bounded(1);
        core.inner.plugins.call(PluginJob::Resolve { plugin: "gone".into(), action: "a".into(), reply, asked }).unwrap();
        answer.recv_timeout(Duration::from_secs(5))
    };
    assert!(press(Instant::now()).unwrap().is_err(), "a press in time is answered, if only to say no");
    let long_ago = Instant::now().checked_sub(Duration::from_secs(16)).unwrap();
    assert_eq!(press(long_ago).map(|_| ()), Err(crossbeam_channel::RecvTimeoutError::Disconnected));
}

/// A plugin that asks for a sign-in, fails or refreshes in full, as its store says.
fn asking_bundle(dir: &Path) -> String {
    use ed25519_dalek::{Signer, SigningKey};
    let manifest = format!(r#"{{"id":"{BUILT_IN}","name":"Asker","version":"1","kinds":["content"],"fetch_hosts":[]}}"#);
    let ok = format!(r#"{{"ok":{manifest}}}"#);
    let (empty, ask, err) = (r#"{"ok":[]}"#, r#"{"ask":{"say":"Sign in","code":"25Q4","watch":true}}"#, r#"{"err":"The server is down."}"#);
    let q = |s: &str| s.replace('"', "\\\"");
    let wasm = wat::parse_str(format!(
        r#"(module
          (import "lounge" "kv_get" (func $kv_get (param i32 i32) (result i64)))
          (memory (export "memory") 2)
          (global $heap (mut i32) (i32.const 32768))
          (data (i32.const 1024) "{m}")
          (data (i32.const 16384) "{e}")
          (data (i32.const 17384) "{a}")
          (data (i32.const 18384) "{f}")
          (data (i32.const 19384) "af")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64)
            (if (result i64) (i64.ne (call $kv_get (i32.const 19384) (i32.const 1)) (i64.const 0))
              (then (i64.or (i64.shl (i64.const 17384) (i64.const 32)) (i64.const {al})))
              (else (if (result i64) (i64.ne (call $kv_get (i32.const 19385) (i32.const 1)) (i64.const 0))
                (then (i64.or (i64.shl (i64.const 18384) (i64.const 32)) (i64.const {fl})))
                (else (i64.or (i64.shl (i64.const 16384) (i64.const 32)) (i64.const {el}))))))))"#,
        m = q(&ok), e = q(empty), a = q(ask), f = q(err), ml = ok.len(), el = empty.len(), al = ask.len(), fl = err.len(),
    ))
    .unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    let sig = key.sign(&lounge_plugins::bundle::Bundle::signed_bytes(manifest.as_bytes(), &wasm));
    let path = dir.join("asker.lgp");
    lounge_plugins::bundle::Bundle::write(&path, manifest.as_bytes(), &wasm, &key.verifying_key().to_bytes(), &sig.to_bytes()).unwrap();
    path.to_string_lossy().into_owned()
}

/// Has the asking plugin ask (`a`), fail (`f`) or refresh in full (nothing) from now on.
fn asker_set_to(inner: &Arc<crate::Inner>, mode: &str) {
    let state = inner.state.lock();
    for k in ["a", "f"] {
        state.store.plugin_kv_delete(BUILT_IN, k).unwrap();
    }
    if !mode.is_empty() {
        state.store.plugin_kv_set(BUILT_IN, mode, b"1", 8).unwrap();
    }
}

#[test]
fn when_a_plugin_first_asked_is_kept_through_failures_restarts_and_no_further() {
    let dir = tempfile::tempdir().unwrap();
    let open = || crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let idle = |inner: &Arc<crate::Inner>| until("idle", || inner.plugins.refreshing().is_empty());
    let first = |inner: &Arc<crate::Inner>| inner.plugins.asks.lock().get(BUILT_IN).map(|p| p.first_ms);
    let stored = |inner: &Arc<crate::Inner>| inner.state.lock().store.meta(&first_asked_key(BUILT_IN)).unwrap();
    let old = now_ms() - 3 * 86_400_000;
    {
        let core = open();
        let inner = &core.inner;
        inner.plugin_install(Path::new(&asking_bundle(dir.path())), true).unwrap();
        asker_set_to(inner, "a");
        inner.plugin_switch(BUILT_IN, true);
        until("the ask", || first(inner).is_some());
        idle(inner);
        assert_eq!(stored(inner), first(inner).map(|f| f.to_string()));
        // Make it three days old.
        inner.plugins.ask_first.lock().insert(BUILT_IN.into(), old);
        inner.state.lock().store.set_meta(&first_asked_key(BUILT_IN), &old.to_string()).unwrap();
        refresh::run_refresh(inner, BUILT_IN);
        assert_eq!(first(inner), Some(old));
        asker_set_to(inner, "f");
        refresh::run_refresh(inner, BUILT_IN);
        assert_eq!((first(inner), inner.plugins.ask_first.lock().get(BUILT_IN).copied()), (None, Some(old)));
        asker_set_to(inner, "a");
        refresh::run_refresh(inner, BUILT_IN);
        assert_eq!(first(inner), Some(old));
        // Made again after the failure, an ask this old starts no watch.
        assert_eq!(inner.plugins.asks.lock().get(BUILT_IN).map(|p| p.watch), Some(None));
    }
    {
        let core = open();
        let inner = &core.inner;
        crate::engine::wait_for_graph(inner);
        idle(inner);
        refresh::run_refresh(inner, BUILT_IN);
        assert_eq!(first(inner), Some(old), "after a restart");
        assert_eq!(inner.plugins.asks.lock().get(BUILT_IN).map(|p| p.watch), Some(None));
        // The person's refresh fails, then Lounge restarts.
        asker_set_to(inner, "f");
        inner.plugins.refresh_now(BUILT_IN);
        idle(inner);
        assert_eq!(inner.plugins.ask_first.lock().get(BUILT_IN), Some(&0));
    }
    {
        let core = open();
        let inner = &core.inner;
        crate::engine::wait_for_graph(inner);
        idle(inner);
        asker_set_to(inner, "a");
        refresh::run_refresh(inner, BUILT_IN);
        // The person's refresh was noted in memory alone, so after the restart the ask is the old one.
        assert_eq!(first(inner), Some(old));
        // Worked in full, then asks again.
        asker_set_to(inner, "");
        refresh::run_refresh(inner, BUILT_IN);
        assert_eq!(inner.plugins.ask_first.lock().get(BUILT_IN), None);
        std::thread::sleep(Duration::from_millis(5));
        asker_set_to(inner, "a");
        refresh::run_refresh(inner, BUILT_IN);
        assert!(first(inner).unwrap() > now_ms() - 60_000);
        // Off and on.
        inner.plugins.ask_first.lock().insert(BUILT_IN.into(), old);
        inner.state.lock().store.set_meta(&first_asked_key(BUILT_IN), &old.to_string()).unwrap();
        refresh::run_refresh(inner, BUILT_IN);
        assert_eq!(first(inner), Some(old));
        inner.plugin_switch(BUILT_IN, false);
        assert_eq!(first(inner), None);
        inner.plugin_switch(BUILT_IN, true);
        until("the ask", || first(inner).is_some());
        assert!(first(inner).unwrap() > now_ms() - 60_000, "off and on");
    }
}

/// A core with the plugins `ids` turned on, each naming `token` as the key of its sign-in. None
/// has a module, so a refresh of one fails and brings nothing.
fn core_with_signed_in(dir: &Path, ids: &[&str]) -> Arc<crate::Core> {
    let core = crate::Core::open(crate::companion::tests::test_config(dir), Arc::new(crate::companion::tests::Quiet)).unwrap();
    crate::engine::wait_for_graph(&core.inner);
    let mut state = core.inner.state.lock();
    for id in ids {
        let manifest = Manifest { id: id.to_string(), name: "Films".into(), version: "1".into(), sign_in_keys: vec!["token".into()], ..Default::default() };
        state.plugins.push(PluginEntry { id: id.to_string(), manifest, enabled: true });
        state.store.plugin_kv_set(id, "token", b"t", 8).unwrap();
    }
    drop(state);
    core
}

fn film(id: &str) -> ReadyItem {
    let action = lounge_plugin_api::Action { view: Some(format!("app://{id}")), ..Default::default() };
    ReadyItem { item: ApiItem { id: id.into(), title: "A film".into(), action, ..Default::default() }, poster: None, thumbnail: None, logo: None }
}

#[test]
fn signing_out_forgets_what_the_plugin_showed_asked_and_fetched_with() {
    use lounge_graph::{DeepLink, Item, ItemKind};
    let dir = tempfile::tempdir().unwrap();
    let id = "tv.example.films";
    let source = format!("plugin:{id}");
    let core = core_with_signed_in(dir.path(), &[id]);
    let (inner, plugins) = (&core.inner, &core.inner.plugins);
    {
        let mut state = inner.state.lock();
        let tile = Item::content(&format!("{source}:f1"), ItemKind::Program, &source, "A film", DeepLink::ViewUri("app://f1".into()));
        state.store.replace_items(&source, std::slice::from_ref(&tile), now_ms()).unwrap();
        state.graph.replace_source(&source, vec![tile]);
        keep_published_rows(&mut state, id, vec![lounge_plugin_api::PublishedRow { id: "new".into(), title: "New films".into(), style: None }]);
        let scene = crate::ShaderScreensaver { id: format!("{source}:s1"), name: "Rain".into(), description: None, source: "void main() {}".into(), plugin_name: "Films".into(), uniforms: Vec::new() };
        crate::screensavers::save(&state.store, id, &[scene]);
    }
    let folder = plugins.plugin_dir(id).unwrap();
    let art = plugins.plugin_art_dir(id).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&art).unwrap();
    std::fs::write(art.join("poster.img"), b"a picture").unwrap();
    // A sign-out cut short before now left the pictures it had moved out of the way.
    let aside = art.with_file_name(format!("{SET_ASIDE}{id}"));
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::write(aside.join("older.img"), b"a picture").unwrap();
    let with_key = |url: &str| ReadyItem { item: ApiItem { id: url.into(), action: lounge_plugin_api::Action::live(url, "Camera").header("X-Key", "theirs"), ..Default::default() }, ..film(url) };
    plugins.note_tile_live(id, &[with_key("http://cam/yard")], false);
    plugins.note_tile_live(id, &[with_key("http://cam/found")], true);
    plugins.note_live(id, "http://cam/door", "open", [("X-Key".to_string(), "theirs".to_string())].into());
    assert!(folder.join(TILE_LIVE_FILE).exists());
    let landing = plugins.landing_key(id).unwrap();
    let ask = Ask { say: "Sign in".into(), link: Some("example.com/link".into()), code: Some("25Q4".into()), watch: true, ..Default::default() };
    shown_ask(id, &ask, &plugins.ask_dir);
    plugins.asks.lock().insert(id.into(), PendingAsk { ask, since_ms: now_ms(), first_ms: now_ms() - 60_000, watch: None });
    plugins.ask_first.lock().insert(id.into(), now_ms() - 60_000);
    plugins.ask_pages.lock().insert(id.into(), (now_ms(), now_ms()));
    assert!(plugins.ask_dir.join(id).exists());

    inner.plugin_sign_out(id).unwrap();
    let state = inner.state.lock();
    // What it showed, on the home and for the next start.
    assert_eq!(state.graph.count_source(&source), 0);
    assert!(state.store.load_items().unwrap().iter().all(|item| item.source != source));
    assert!(!state.published_rows.contains_key(id) && stored_published_rows(&state.store, id).is_empty());
    assert!(crate::screensavers::load(&state.store, id).is_empty());
    assert!(!art.exists() && !aside.exists());
    // What its pictures were fetched with.
    assert!(!folder.join(TILE_LIVE_FILE).exists());
    assert!(["http://cam/yard", "http://cam/found", "http://cam/door"].iter().all(|url| plugins.live_headers(id, url).is_empty()));
    assert_eq!(plugins.live_action(id, "http://cam/door"), None);
    // What it asked, and where a sign-in started before could have landed.
    assert!(!plugins.asks.lock().contains_key(id) && !plugins.ask_pages.lock().contains_key(id) && !plugins.ask_dir.join(id).exists());
    assert_eq!(plugins.ask_first.lock().get(id), Some(&0));
    assert!(!plugins.landing_is(id, &landing));
    assert_eq!(state.store.plugin_kv_get(id, "token").unwrap(), None);
}

#[test]
fn what_a_call_from_before_a_sign_out_brings_is_not_taken() {
    let dir = tempfile::tempdir().unwrap();
    let (signed, other) = ("tv.example.films", "tv.example.shows");
    let core = core_with_signed_in(dir.path(), &[signed, other]);
    let (inner, plugins) = (&core.inner, &core.inner.plugins);
    let shown = |id: &str| inner.state.lock().graph.count_source(&format!("plugin:{id}"));
    let wait_for = |what: &str, done: &dyn Fn() -> bool| {
        let began = Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let stored = |id: &str| inner.state.lock().store.load_items().unwrap().iter().filter(|item| item.source == format!("plugin:{id}")).count();
    // A tile that is the same to the last byte each time it comes.
    let same = || ReadyItem { item: ApiItem { added_ms: Some(1_000), ..film("f0").item }, ..film("f0") };
    std::fs::create_dir_all(plugins.plugin_dir(signed).unwrap()).unwrap();
    inner.enqueue_job(crate::worker::Job::PluginItems { plugin: signed.into(), items: vec![same()], rows: Vec::new(), began: Instant::now() });
    wait_for("the tile from before the sign-out", &|| shown(signed) == 1);
    assert_eq!(stored(signed), 1);
    let before = Instant::now();
    inner.plugin_sign_out(signed).unwrap();
    assert_eq!((shown(signed), stored(signed)), (0, 0));

    // Tiles a refresh from before the sign-out hands over are dropped by the worker itself.
    inner.enqueue_job(crate::worker::Job::PluginItems { plugin: signed.into(), items: vec![film("f1")], rows: Vec::new(), began: before });
    inner.enqueue_job(crate::worker::Job::PluginItems { plugin: other.into(), items: vec![film("s1")], rows: Vec::new(), began: before });
    wait_for("the other plugin's tile", &|| shown(other) == 1);
    assert_eq!(shown(signed), 0);
    // So are the headers a press or a search from before it gave for a live picture.
    let camera = ReadyItem { item: ApiItem { id: "cam".into(), action: lounge_plugin_api::Action::live("http://cam/yard", "Camera").header("X-Key", "theirs"), ..Default::default() }, ..film("cam") };
    let found = |id: &str| SearchGroup { place: 0, plugin: id.into(), plugin_name: "Films".into(), items: vec![camera.clone()] };
    note_live(inner, signed, "http://cam/door", "open", [("X-Key".to_string(), "theirs".to_string())].into(), before);
    note_found_live(inner, &[found(signed), found(other)], before);
    assert!(plugins.live_headers(signed, "http://cam/door").is_empty() && plugins.live_headers(signed, "http://cam/yard").is_empty());
    assert!(!plugins.live_headers(other, "http://cam/yard").is_empty());

    // What begins after the sign-out is taken as ever.
    let after = Instant::now();
    inner.enqueue_job(crate::worker::Job::PluginItems { plugin: signed.into(), items: vec![same()], rows: Vec::new(), began: after });
    wait_for("the tile of a refresh made since", &|| shown(signed) == 1);
    // It is stored again too, though it is the tile that was stored before.
    assert_eq!(stored(signed), 1);
    note_live(inner, signed, "http://cam/door", "open", [("X-Key".to_string(), "new".to_string())].into(), after);
    assert_eq!(plugins.live_headers(signed, "http://cam/door").get("X-Key").map(String::as_str), Some("new"));
}

/// A server on this machine that hands each request to the test, to answer when it chooses.
fn held_server() -> (u16, crossbeam_channel::Receiver<std::net::TcpStream>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (asked, requests) = crossbeam_channel::unbounded();
    std::thread::spawn(move || {
        for mut request in listener.incoming().flatten() {
            let mut read = [0u8; 4096];
            let _ = std::io::Read::read(&mut request, &mut read);
            if asked.send(request).is_err() {
                break;
            }
        }
    });
    (port, requests)
}

fn let_go(mut request: std::net::TcpStream) {
    std::io::Write::write_all(&mut request, b"HTTP/1.1 200 OK\r\ncontent-length: 9\r\nconnection: close\r\n\r\na picture").unwrap();
}

const KEEPER: &str = "tv.example.keeper";

/// What a keeper's refresh does once it has found its token, before it answers.
#[derive(Clone, Copy, PartialEq)]
enum First {
    Nothing,
    /// Asks the server at this port.
    Fetch(u16),
    /// Asks that server, then deletes its token and another key of its own.
    FetchThenDelete(u16),
}

/// Turns on a plugin in `core` that names `token` as the key of its sign-in and holds one. With
/// the token its refresh does `first` and answers `answer`, and without it asks for a sign-in.
/// No refresh of it is made but those a test runs itself, for as long as what this answers lives.
fn keeper<'a>(core: &'a Arc<crate::Core>, refresh_seconds: u32, first: First, answer: &str) -> Running<'a> {
    let plugins = &core.inner.plugins;
    let held = Running::begin(plugins, KEEPER, false).unwrap();
    let manifest = Manifest { id: KEEPER.into(), name: "Keeper".into(), version: "1".into(), fetch_hosts: vec!["127.0.0.1".into()], refresh_seconds, sign_in_keys: vec!["token".into()], ..Default::default() };
    let own = format!(r#"{{"ok":{}}}"#, serde_json::to_string(&manifest).unwrap());
    let ask = r#"{"ask":{"say":"Sign in","code":"25Q4"}}"#;
    let port = match first {
        First::Fetch(port) | First::FetchThenDelete(port) => port,
        First::Nothing => 0,
    };
    let request = format!(r#"{{"method":"GET","url":"http://127.0.0.1:{port}/library","headers":{{}}}}"#);
    let fetch = if first == First::Nothing { String::new() } else { format!("(drop (call $fetch (i32.const 120000) (i32.const {})))", request.len()) };
    let delete = if matches!(first, First::FetchThenDelete(_)) { "(call $kv_delete (i32.const 60000) (i32.const 5)) (call $kv_delete (i32.const 60010) (i32.const 5))" } else { "" };
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let wasm = wat::parse_str(format!(
        r#"(module
          (import "lounge" "kv_get" (func $kv_get (param i32 i32) (result i64)))
          (import "lounge" "kv_delete" (func $kv_delete (param i32 i32)))
          (import "lounge" "fetch" (func $fetch (param i32 i32) (result i64)))
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const 60000) "token")
          (data (i32.const 60010) "other")
          (data (i32.const 65536) "{m}")
          (data (i32.const 80000) "{a}")
          (data (i32.const 90000) "{w}")
          (data (i32.const 120000) "{r}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 65536) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64)
            (if (result i64) (i64.eqz (call $kv_get (i32.const 60000) (i32.const 5)))
              (then (i64.or (i64.shl (i64.const 80000) (i64.const 32)) (i64.const {al})))
              (else {fetch} {delete} (i64.or (i64.shl (i64.const 90000) (i64.const 32)) (i64.const {wl}))))))"#,
        m = q(&own),
        a = q(ask),
        w = q(answer),
        r = q(&request),
        ml = own.len(),
        al = ask.len(),
        wl = answer.len(),
    ))
    .unwrap();
    assert!(answer.len() < 30_000);
    std::fs::create_dir_all(plugins.plugin_dir(KEEPER).unwrap()).unwrap();
    std::fs::write(plugins.plugin_dir(KEEPER).unwrap().join("plugin.wasm"), wasm).unwrap();
    crate::engine::wait_for_graph(&core.inner);
    let mut state = core.inner.state.lock();
    state.plugins.push(PluginEntry { id: KEEPER.into(), manifest, enabled: true });
    state.store.plugin_kv_set(KEEPER, "token", b"theirs", 8).unwrap();
    state.store.plugin_kv_set(KEEPER, "other", b"1", 8).unwrap();
    // Left by a refresh that failed. It goes once a refresh has been looked at and is to be kept.
    plugins.failing.lock().insert(KEEPER.into(), Failing::default());
    held
}

fn open_core(dir: &Path) -> Arc<crate::Core> {
    crate::Core::open(crate::companion::tests::test_config(dir), Arc::new(crate::companion::tests::Quiet)).unwrap()
}

/// Runs the keeper's refresh on a thread of its own.
fn refresh_keeper(core: &Arc<crate::Core>) -> std::thread::JoinHandle<()> {
    let inner = Arc::clone(&core.inner);
    std::thread::spawn(move || refresh::run_refresh(&inner, KEEPER))
}

#[test]
fn an_ask_is_not_kept_when_the_sign_out_comes_as_it_is_written_down() {
    let (port, requests) = held_server();
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let (inner, plugins) = (&core.inner, &core.inner.plugins);
    // Its service has ended the sign-in, so with its token it asks for another.
    let _held = keeper(&core, 0, First::Fetch(port), r#"{"ask":{"say":"Sign in again","code":"9XKP"}}"#);
    let refreshing = refresh_keeper(&core);
    let request = requests.recv_timeout(Duration::from_secs(10)).expect("the refresh asked its server");
    // With the state held the refresh stops where it would write the ask down.
    let state = inner.state.lock();
    let_go(request);
    until("the refresh to be looked at and kept", || !plugins.failing.lock().contains_key(KEEPER));
    plugins.services.signed_out.lock().insert(KEEPER.into(), (Instant::now(), vec!["token".into()]));
    drop(state);
    refreshing.join().unwrap();
    assert!(!plugins.asks.lock().contains_key(KEEPER));
    assert_eq!(inner.plugins_info().iter().find(|p| p.id == KEEPER).and_then(|p| p.ask.clone()), None);
}

#[test]
fn what_a_refresh_brought_is_not_kept_when_the_sign_out_comes_as_it_is_written_down() {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let (inner, plugins) = (&core.inner, &core.inner.plugins);
    let scene = ApiItem { id: "rain".into(), kind: ApiItemKind::Screensaver, title: "Rain".into(), shader: Some(lounge_plugin_api::Shader { source: "half4 main(float2 at) { return half4(0); }".into(), uniforms: Default::default() }), ..Default::default() };
    let camera = ApiItem { id: "cam".into(), title: "Camera".into(), action: lounge_plugin_api::Action::live("http://cam/yard", "Camera").header("X-Key", "theirs"), ..Default::default() };
    let answer = format!(r#"{{"ok":{}}}"#, serde_json::to_string(&[scene, camera]).unwrap());
    // A plugin that refreshes by the second looks at its log's last line before it writes anything down.
    let _held = keeper(&core, 1, First::Nothing, &answer);
    let quiet = plugins.quiet_log.lock();
    let refreshing = refresh_keeper(&core);
    until("the refresh to be looked at and kept", || !plugins.failing.lock().contains_key(KEEPER));
    inner.plugin_sign_out(KEEPER).unwrap();
    drop(quiet);
    refreshing.join().unwrap();
    assert!(crate::screensavers::load(&inner.state.lock().store, KEEPER).is_empty());
    assert!(!plugins.plugin_dir(KEEPER).unwrap().join(TILE_LIVE_FILE).exists());
    assert!(plugins.live_headers(KEEPER, "http://cam/yard").is_empty());
    assert_eq!(inner.state.lock().graph.count_source(&format!("plugin:{KEEPER}")), 0);
}

const DIARY: &str = "tv.example.diary";

/// Turns on a plugin in `core` with a link it needs, whose refresh only ever answers `answer`,
/// and puts a tile, a row of its own and a screensaver scene on show for it. No refresh of it
/// is made but those a test runs itself, for as long as what this answers lives.
fn diary<'a>(core: &'a Arc<crate::Core>, link: lounge_plugin_api::SettingSpec, answer: &str) -> Running<'a> {
    use lounge_graph::{DeepLink, Item, ItemKind};
    let plugins = &core.inner.plugins;
    let source = format!("plugin:{DIARY}");
    let held = Running::begin(plugins, DIARY, false).unwrap();
    let manifest = Manifest { id: DIARY.into(), name: "Diary".into(), version: "1".into(), settings: vec![link], ..Default::default() };
    let own = format!(r#"{{"ok":{}}}"#, serde_json::to_string(&manifest).unwrap());
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let wasm = wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const 65536) "{m}")
          (data (i32.const 80000) "{a}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 65536) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const 80000) (i64.const 32)) (i64.const {al}))))"#,
        m = q(&own),
        a = q(answer),
        ml = own.len(),
        al = answer.len(),
    ))
    .unwrap();
    std::fs::create_dir_all(plugins.plugin_dir(DIARY).unwrap()).unwrap();
    std::fs::write(plugins.plugin_dir(DIARY).unwrap().join("plugin.wasm"), wasm).unwrap();
    crate::engine::wait_for_graph(&core.inner);
    let mut state = core.inner.state.lock();
    state.plugins.push(PluginEntry { id: DIARY.into(), manifest, enabled: true });
    state.store.plugin_setting_set(DIARY, "link", Some("https://example.com/diary.ics")).unwrap();
    let tile = Item::content(&format!("{source}:d1"), ItemKind::Program, &source, "Dentist", DeepLink::ViewUri("app://d1".into()));
    state.store.replace_items(&source, std::slice::from_ref(&tile), now_ms()).unwrap();
    state.graph.replace_source(&source, vec![tile]);
    keep_published_rows(&mut state, DIARY, vec![lounge_plugin_api::PublishedRow { id: "soon".into(), title: "Soon".into(), style: None }]);
    let scene = crate::ShaderScreensaver { id: format!("{source}:s1"), name: "Rain".into(), description: None, source: "void main() {}".into(), plugin_name: "Diary".into(), uniforms: Vec::new() };
    crate::screensavers::save(&state.store, DIARY, &[scene]);
    drop(state);
    let camera = ReadyItem { item: ApiItem { id: "cam".into(), action: lounge_plugin_api::Action::live("http://cam/yard", "Camera").header("X-Key", "theirs"), ..Default::default() }, ..film("cam") };
    plugins.note_tile_live(DIARY, &[camera], false);
    held
}

/// How many tiles, stored items, rows of its own, scenes and live headers the diary has on show.
fn diary_shows(core: &Arc<crate::Core>) -> (usize, usize, usize, usize, usize) {
    let source = format!("plugin:{DIARY}");
    let state = core.inner.state.lock();
    let stored = state.store.load_items().unwrap().iter().filter(|i| i.source == source).count();
    let rows = state.published_rows.get(DIARY).map_or(0, Vec::len);
    (state.graph.count_source(&source), stored, rows, crate::screensavers::load(&state.store, DIARY).len(), core.inner.plugins.live_headers(DIARY, "http://cam/yard").len())
}

fn needed_link() -> lounge_plugin_api::SettingSpec {
    lounge_plugin_api::SettingSpec { key: "link".into(), label: "Link".into(), required: true, ..Default::default() }
}

#[test]
fn what_a_plugin_showed_goes_once_a_setting_it_needs_is_taken_away() {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let _held = diary(&core, needed_link(), r#"{"err":"The diary could not be read."}"#);
    // A refresh that fails with the link in place keeps what was read before.
    refresh::run_refresh(&core.inner, DIARY);
    assert_eq!(diary_shows(&core), (1, 1, 1, 1, 1));
    core.inner.state.lock().store.plugin_setting_set(DIARY, "link", None).unwrap();
    refresh::run_refresh(&core.inner, DIARY);
    assert_eq!(diary_shows(&core), (0, 0, 0, 0, 0));
}

#[test]
fn a_plugin_that_asks_with_a_setting_it_needs_gone_shows_nothing_either() {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let _held = diary(&core, needed_link(), r#"{"ask":{"say":"Sign in","code":"25Q4"}}"#);
    refresh::run_refresh(&core.inner, DIARY);
    assert_eq!(diary_shows(&core), (1, 1, 1, 1, 1));
    core.inner.state.lock().store.plugin_setting_set(DIARY, "link", None).unwrap();
    refresh::run_refresh(&core.inner, DIARY);
    assert_eq!(diary_shows(&core), (0, 0, 0, 0, 0));
}

#[test]
fn a_needed_setting_left_at_its_default_keeps_what_was_shown() {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let link = lounge_plugin_api::SettingSpec { default: Some("https://example.com/everyone.ics".into()), ..needed_link() };
    let _held = diary(&core, link, r#"{"err":"The diary could not be read."}"#);
    core.inner.state.lock().store.plugin_setting_set(DIARY, "link", None).unwrap();
    refresh::run_refresh(&core.inner, DIARY);
    assert_eq!(diary_shows(&core), (1, 1, 1, 1, 1));
}

#[test]
fn a_call_from_before_a_sign_out_cannot_delete_the_sign_in_made_since() {
    let (port, requests) = held_server();
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let inner = &core.inner;
    // Its service turns the old token down, so the refresh forgets it, and tidies a key of its own.
    let _held = keeper(&core, 0, First::FetchThenDelete(port), r#"{"ok":[]}"#);
    let kept = |key: &str| inner.state.lock().store.plugin_kv_get(KEEPER, key).unwrap();
    let refreshing = refresh_keeper(&core);
    let request = requests.recv_timeout(Duration::from_secs(10)).expect("the refresh asked its server");
    inner.plugin_sign_out(KEEPER).unwrap();
    assert_eq!(kept("token"), None);
    // Someone else signs in while that refresh is still waiting on the server.
    inner.state.lock().store.plugin_kv_set(KEEPER, "token", b"new", 8).unwrap();
    let_go(request);
    refreshing.join().unwrap();
    assert_eq!((kept("token"), kept("other")), (Some(b"new".to_vec()), None));
}

#[test]
fn the_pictures_of_a_refresh_stop_coming_once_its_plugin_is_signed_out() {
    let (port, requests) = held_server();
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let (inner, plugins) = (&core.inner, &core.inner.plugins);
    let films: Vec<ApiItem> = (0..12).map(|n| ApiItem { poster: Some(format!("http://127.0.0.1:{port}/poster{n}.jpg")), ..film(&format!("f{n}")).item }).collect();
    let _held = keeper(&core, 0, First::Nothing, &format!(r#"{{"ok":{}}}"#, serde_json::to_string(&films).unwrap()));
    let art = plugins.plugin_art_dir(KEEPER).unwrap();
    let refreshing = refresh_keeper(&core);
    // As many pictures as are fetched at once are on their way.
    let on_their_way: Vec<_> = (0..4).map(|_| requests.recv_timeout(Duration::from_secs(10)).expect("a picture was asked for")).collect();
    assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
    inner.plugin_sign_out(KEEPER).unwrap();
    on_their_way.into_iter().for_each(let_go);
    // The eight still to come are not asked for, and the refresh ends without waiting for them.
    assert!(requests.recv_timeout(Duration::from_millis(700)).is_err(), "a picture was asked for after the sign-out");
    refreshing.join().unwrap();
    assert!(requests.try_recv().is_err());
    let left: Vec<_> = std::fs::read_dir(&art).into_iter().flatten().flatten().map(|file| file.file_name()).collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(inner.state.lock().graph.count_source(&format!("plugin:{KEEPER}")), 0);
}

#[test]
fn a_plugin_read_alone_is_as_the_list_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path());
    let inner = &core.inner;
    let row = |id: &str, at: i64| {
        let manifest = Manifest { id: id.into(), name: id.into(), version: "2".into(), sign_in_keys: vec!["token".into()], ..Default::default() };
        lounge_store::PluginRow { id: id.into(), manifest_json: serde_json::to_string(&manifest).unwrap(), publisher: String::new(), enabled: true, built_in: false, installed_ms: at, last_refresh_ms: None, last_error: None, last_success_ms: None }
    };
    {
        let state = inner.state.lock();
        // One that failed, one waiting with a code, and one signed in and turned off.
        state.store.plugin_upsert(&row("tv.example.failed", 1)).unwrap();
        state.store.plugin_set_refresh("tv.example.failed", 7, Some("no answer")).unwrap();
        state.store.plugin_upsert(&row("tv.example.asking", 2)).unwrap();
        state.store.plugin_upsert(&row("tv.example.off", 3)).unwrap();
        state.store.plugin_set_enabled("tv.example.off", false).unwrap();
        state.store.plugin_kv_set("tv.example.off", "token", b"t", 8).unwrap();
    }
    let ask = Ask { say: "Sign in".into(), code: Some("25Q4".into()), ..Default::default() };
    inner.plugins.asks.lock().insert("tv.example.asking".into(), PendingAsk { ask, since_ms: now_ms(), first_ms: now_ms(), watch: None });
    let listed = inner.plugins_info();
    assert_eq!(listed.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["tv.example.failed", "tv.example.asking", "tv.example.off"]);
    assert!(listed[0].last_error.is_some() && listed[1].ask.is_some() && listed[2].can_sign_out);
    for one in &listed {
        assert_eq!(core.plugin(one.id.clone()).as_ref(), Some(one));
    }
    assert_eq!(core.plugin("tv.example.none".into()), None);
}

#[test]
fn pictures_a_sign_out_moved_aside_and_left_go_with_the_orphans() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, _jobs, _services) = PluginManager::new(&dir.path().join("data"), &dir.path().join("cache"));
    let kept = plugins.plugin_art_dir("tv.example.films").unwrap();
    let orphan = plugins.plugin_art_dir("tv.example.removed").unwrap();
    let aside = kept.with_file_name(format!("{SET_ASIDE}tv.example.films"));
    for folder in [&kept, &orphan, &aside] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("poster.img"), b"a picture").unwrap();
    }
    plugins.prune_orphan_art(&["tv.example.films".to_string()]);
    assert_eq!([kept.exists(), orphan.exists(), aside.exists()], [true, false, false]);
    // No plugin's own folder can have such a name.
    assert!(!valid_plugin_id(&format!("{SET_ASIDE}tv.example.films")));
}

#[test]
fn an_answer_opened_for_reading_in_pieces_keeps_to_the_plugin_s_rules_and_is_noted() {
    use lounge_plugin_api::HttpRequest;
    use lounge_plugins::host::Services;
    use std::io::Write;
    // The server sends /moved to another name for this device, refuses /locked and answers the rest.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 2048];
            let n = std::io::Read::read(&mut stream, &mut buf).unwrap_or(0);
            let asked = String::from_utf8_lossy(&buf[..n]).into_owned();
            let answer = if asked.starts_with("GET /moved") {
                format!("HTTP/1.1 302 Found\r\nlocation: http://localhost:{port}/guide\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            } else if asked.starts_with("GET /locked") {
                "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string()
            } else {
                "HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nguide".to_string()
            };
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let core = crate::Core::open(crate::companion::tests::test_config(dir.path()), Arc::new(crate::companion::tests::Quiet)).unwrap();
    let inner = &core.inner;
    // The plugin lists this device by its address, and any name besides.
    inner.plugin_install(Path::new(&bundle_reaching(dir.path(), "Test", r#"["127.0.0.1","*"]"#)), false).unwrap();
    let plugins = &inner.plugins;
    let open = |address: String| {
        let request = HttpRequest { timeout_ms: 3_000, ..HttpRequest::get(address) };
        plugins.services.fetch_open(BUILT_IN, &request, Instant::now() + Duration::from_secs(10), 1 << 20).unwrap()
    };
    let noted = || (plugins.refused.lock().contains(BUILT_IN), plugins.unreached.lock().contains(BUILT_IN));
    let mut body = String::new();
    std::io::Read::read_to_string(&mut open(format!("http://127.0.0.1:{port}/guide")).ok().unwrap().body, &mut body).unwrap();
    assert_eq!((body.as_str(), noted()), ("guide", (false, false)));
    // A redirect is held against the allow list, which a name for this device is never on.
    let refused = open(format!("http://127.0.0.1:{port}/moved")).err().unwrap();
    assert!(refused.english.contains("localhost, which isn't on its allow list"), "{}", refused.english);
    // A name the allow list lets through is still not followed to this device.
    let refused = open(format!("http://2130706433:{port}/guide")).err().unwrap();
    assert!(refused.english.contains("leads to this device itself"), "{}", refused.english);
    // What the server answers and whether it was reached are noted as for any fetch.
    assert_eq!((open(format!("http://127.0.0.1:{port}/locked")).ok().unwrap().status, noted()), (401, (true, false)));
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert!(open(format!("http://127.0.0.1:{closed}/guide")).err().unwrap().unreached);
    assert!(noted().1);
    assert_eq!((open(format!("http://127.0.0.1:{port}/guide")).ok().unwrap().status, noted().0), (200, false));
}
