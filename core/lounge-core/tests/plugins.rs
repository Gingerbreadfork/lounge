//! The core end to end with a real signed plugin: a DVR-style guide, repeated ids, search, and
//! turning the plugin off.

use lounge_core::{Core, CoreConfig, DeviceTier, HomeSnapshot, Platform, PlatformError, SnapshotListener};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Recorder {
    calls: Mutex<Vec<String>>,
}

impl Recorder {
    fn note(&self, s: String) -> Result<(), PlatformError> {
        self.calls.lock().push(s);
        Ok(())
    }
}

impl Platform for Recorder {
    fn launch_app(&self, package: String, _: String) -> Result<(), PlatformError> {
        self.note(format!("launch {package}"))
    }
    fn view_uri(&self, uri: String) -> Result<(), PlatformError> {
        self.note(format!("view {uri}"))
    }
    fn switch_input(&self, id: String) -> Result<(), PlatformError> {
        self.note(format!("input {id}"))
    }
    fn tune(&self, uri: String) -> Result<(), PlatformError> {
        self.note(format!("tune {uri}"))
    }
    fn control(&self, c: String) -> Result<(), PlatformError> {
        self.note(format!("control {c}"))
    }
    fn open_app_info(&self, p: String) -> Result<(), PlatformError> {
        self.note(format!("info {p}"))
    }
    fn media_command(&self, p: String, c: String) -> Result<(), PlatformError> {
        self.note(format!("media {p} {c}"))
    }
    fn request_permission(&self, n: String) -> Result<(), PlatformError> {
        self.note(format!("permission {n}"))
    }
    fn play_stream(&self, url: String, title: String, start_ms: Option<i64>, headers: std::collections::HashMap<String, String>, audio: bool) -> Result<(), PlatformError> {
        let mut headers: Vec<String> = headers.iter().map(|(name, value)| format!(" with {name}: {value}")).collect();
        headers.sort();
        self.note(format!("play {url} {title}{}{}{}", start_ms.map(|s| format!(" from {s}")).unwrap_or_default(), if audio { " as audio" } else { "" }, headers.concat()))
    }
    fn send_key(&self, k: String) -> Result<(), PlatformError> {
        self.note(format!("key {k}"))
    }
    fn type_text(&self, t: String) -> Result<(), PlatformError> {
        self.note(format!("text {t}"))
    }
    fn preferences(&self) -> Result<std::collections::HashMap<String, String>, PlatformError> {
        Ok(Default::default())
    }
    fn restore_preferences(&self, _: std::collections::HashMap<String, String>) -> Result<(), PlatformError> {
        Ok(())
    }
    fn tv_controls(&self) -> Result<lounge_core::TvControls, PlatformError> { Ok(lounge_core::TvControls::default()) }
    fn run_tv_control(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn phone_view(&self, _: String) -> Result<String, PlatformError> { Ok("{}".into()) }
    fn zone_clock(&self, _: String, _: i64, _: i64) -> Result<Option<lounge_core::ZoneClock>, PlatformError> { Ok(None) }
}

struct Snapshots(Mutex<Option<HomeSnapshot>>);

impl SnapshotListener for Snapshots {
    fn on_snapshot(&self, s: HomeSnapshot) {
        *self.0.lock() = Some(s);
    }
}

const ID: &str = "tv.lounge.testdvr";

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

/// A module whose exports return constant JSON.
fn module(manifest: &str, items: &str, found: &str) -> Vec<u8> {
    module_refreshing(manifest, &format!(r#"{{"ok":{items}}}"#), found)
}

/// The same with `i` as the whole answer to a refresh, which may be an error or an ask.
fn module_refreshing(manifest: &str, i: &str, found: &str) -> Vec<u8> {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    let m = format!(r#"{{"ok":{manifest}}}"#);
    let f = format!(r#"{{"ok":{found}}}"#);
    let (mo, io, fo) = (65536, 65536 + m.len() + 16, 65536 + m.len() + i.len() + 32);
    wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const {mo}) "{me}")
          (data (i32.const {io}) "{ie}")
          (data (i32.const {fo}) "{fe}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const {mo}) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const {io}) (i64.const 32)) (i64.const {il})))
          (func (export "lg_search") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const {fo}) (i64.const 32)) (i64.const {fl}))))"#,
        me = esc(&m),
        ie = esc(i),
        fe = esc(&f),
        ml = m.len(),
        il = i.len(),
        fl = f.len(),
    ))
    .unwrap()
}

fn bundle(dir: &std::path::Path) -> std::path::PathBuf {
    let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","kinds":["epg","search"],"fetch_hosts":[]}}"#);
    let t = now();
    let items = format!(
        r#"[{{"id":"ch1","kind":"channel","title":"One","channel_id":"1","channel_number":"1","action":{{"play":"http://tuner/1"}}}},
            {{"id":"ch1","kind":"channel","title":"Repeat","channel_id":"1","action":{{"play":"http://tuner/dup"}}}},
            {{"id":"s1","kind":"schedule","title":"News","channel_id":"1","start_ms":{},"end_ms":{}}},
            {{"id":"s2","kind":"schedule","title":"Late film","channel_id":"1","start_ms":{},"end_ms":{},"year":1999,"genres":["Thriller"," thriller ","Drama"]}}]"#,
        t - 600_000,
        t + 3_000_000,
        t + 3_000_000,
        t + 9_000_000
    );
    let found = r#"[{"id":"s1","kind":"schedule","title":"News","channel_id":"1"},{"id":"m1","title":"A film","duration_ms":5880000,"year":2019,"genres":["Comedy"],"summary":"  Two friends\n open a bakery. ","action":{"play":"http://dvr/m1","start_ms":600000}}]"#;
    signed(dir, &manifest, &module(&manifest, &items, found))
}

fn signed(dir: &std::path::Path, manifest: &str, wasm: &[u8]) -> std::path::PathBuf {
    signed_by(7, dir, manifest, wasm)
}

/// As `signed`, by the publisher whose key is `seed` repeated.
fn signed_by(seed: u8, dir: &std::path::Path, manifest: &str, wasm: &[u8]) -> std::path::PathBuf {
    use ed25519_dalek::{Signer, SigningKey};
    let key = SigningKey::from_bytes(&[seed; 32]);
    let sig = key.sign(&lounge_plugins::bundle::Bundle::signed_bytes(manifest.as_bytes(), wasm));
    let path = dir.join("testdvr.lgp");
    lounge_plugins::bundle::Bundle::write(&path, manifest.as_bytes(), wasm, &key.verifying_key().to_bytes(), &sig.to_bytes()).unwrap();
    path
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ok() {
        assert!(started.elapsed() < Duration::from_secs(15), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_dvr_plugin_fills_the_guide_and_answers_search() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let platform = Arc::new(Recorder::default());
    let core = Core::open(config, platform.clone()).unwrap();
    let snapshots = Arc::new(Snapshots(Mutex::new(None)));
    core.add_listener(snapshots.clone());

    let info = core.install_plugin(bundle(dir.path()).to_string_lossy().into_owned(), false).unwrap();
    assert_eq!(info.id, ID);
    core.set_plugin_enabled(ID.into(), true);

    // The guide gets the channel once, under its first title, with both programmes.
    wait_for("the guide", || core.guide(now() - 3_600_000, 6).channels.iter().any(|c| c.programmes.len() == 2));
    let guide = core.guide(now() - 3_600_000, 6);
    assert_eq!(guide.channels.len(), 1);
    assert_eq!(guide.channels[0].name, "One");
    let titles: Vec<&str> = guide.channels[0].programmes.iter().map(|p| p.title.as_str()).collect();
    assert_eq!(titles, vec!["News", "Late film"]);
    assert!(guide.channels[0].programmes[0].is_now);
    assert!(core.plugin_log(ID.into()).iter().any(|l| l.contains("repeated an id")));

    // Live now shows what is airing; a programme with no action plays its channel.
    wait_for("Live now", || snapshots.0.lock().as_ref().is_some_and(|s| s.rows.iter().any(|r| r.id == "live")));
    core.perform(format!("open:plugin:{ID}:s1")).unwrap();
    assert_eq!(platform.calls.lock().last().map(String::as_str), Some("play http://tuner/1 One"));

    // Search: one row from the plugin, and its tiles open.
    let rows = core.search_plugins("news".into());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Test DVR");
    let tiles: Vec<&str> = rows[0].tiles.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(tiles, vec!["News", "A film"]);
    core.perform(rows[0].tiles[1].action.clone()).unwrap();
    assert_eq!(platform.calls.lock().last().map(String::as_str), Some("play http://dvr/m1 A film from 600000"));
    assert_eq!(core.guide(now(), 6).last_channel.as_deref(), Some(format!("plugin:{ID}:ch1").as_str()));
    core.perform(rows[0].tiles[0].action.clone()).unwrap();
    assert_eq!(platform.calls.lock().last().map(String::as_str), Some("play http://tuner/1 One"));
    assert!(core.search_plugins("x".into()).is_empty());

    // What is known of a thing beyond its tile is there to ask for, whether it is on the home
    // or was found by a search, and an id nothing is known of gets an empty answer.
    let facts = core.facts(vec![rows[0].tiles[1].id.clone(), format!("plugin:{ID}:s2"), "nothing".into()]);
    assert_eq!(facts[0], lounge_core::ItemFacts { year: Some(2019), genres: vec!["Comedy".into()], minutes: Some(98), summary: Some("Two friends open a bakery.".into()) });
    assert_eq!(facts[1], lounge_core::ItemFacts { year: Some(1999), genres: vec!["Thriller".into(), "Drama".into()], minutes: None, summary: None });
    assert_eq!(facts[2], lounge_core::ItemFacts::default());

    // Turned off, everything it published goes.
    core.set_plugin_enabled(ID.into(), false);
    wait_for("the guide to empty", || core.guide(now() - 3_600_000, 6).channels.is_empty());
    assert!(core.search_plugins("news".into()).is_empty());
}

#[test]
fn ask_ai_is_off_until_a_plugin_is_chosen_to_answer() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let manifest = format!(r#"{{"id":"{ID}","name":"Helper","version":"1","kinds":["content","assistant"],"fetch_hosts":[],"answers_alone":true}}"#);
    core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(ID.into(), true);
    // A plugin that could answer being on does not turn Ask AI on.
    assert_eq!(core.ask_status(), lounge_core::AskStatus { plugin: None, ready: false, alone: false });
    assert!(core.plugins()[0].answers_alone);

    core.set_ask_plugin(Some(ID.into()));
    assert_eq!(core.ask_status(), lounge_core::AskStatus { plugin: Some(ID.into()), ready: true, alone: true });
    core.set_plugin_enabled(ID.into(), false);
    assert_eq!(core.ask_status(), lounge_core::AskStatus { plugin: Some(ID.into()), ready: false, alone: false });
    core.set_plugin_enabled(ID.into(), true);
    core.set_ask_plugin(None);
    assert_eq!(core.ask_status(), lounge_core::AskStatus::default());
    let refused = core.chat(r#"{"messages":[{"role":"user","text":"hi"}]}"#.into()).unwrap_err().to_string();
    assert!(refused.contains("Ask AI"), "{refused}");
}

/// A module that answers a turn with a model: it says `words`, takes them back when `back`,
/// waits for its setting "go" to hold something, and then answers with `reply`.
fn answering_module(manifest: &str, words: &str, back: bool, reply: &str) -> Vec<u8> {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let m = format!(r#"{{"ok":{manifest}}}"#);
    let said = format!("$said:{words}");
    let r = format!(r#"{{"ok":{reply}}}"#);
    wat::parse_str(format!(
        r#"(module
          (import "lounge" "setting" (func $setting (param i32 i32) (result i64)))
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const 65536) "{me}")
          (data (i32.const 70000) "{se}")
          (data (i32.const 71000) "go")
          (data (i32.const 72000) "{re}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 65536) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0))
          (func (export "lg_chat") (param i32 i32) (result i64)
            (drop (call $setting (i32.const 70000) (i32.const {sl})))
            {back}
            (block $told
              (loop $wait
                (br_if $told (i64.ne (call $setting (i32.const 71000) (i32.const 2)) (i64.const 0)))
                (br $wait)))
            (i64.or (i64.shl (i64.const 72000) (i64.const 32)) (i64.const {rl}))))"#,
        me = esc(&m),
        se = esc(&said),
        re = esc(&r),
        ml = m.len(),
        sl = said.len(),
        rl = r.len(),
        back = if back { "(drop (call $setting (i32.const 70000) (i32.const 6)))" } else { "" },
    ))
    .unwrap()
}

#[test]
fn the_words_of_a_turn_can_be_read_while_it_runs_and_are_gone_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let manifest = format!(r#"{{"id":"{ID}","name":"Helper","version":"1","kinds":["content","assistant"],"fetch_hosts":[],"settings":[{{"key":"go","label":"Go"}}]}}"#);
    let install = |words: &str, back: bool| {
        let wasm = answering_module(&manifest, words, back, r#"{"text":"It is 14 degrees.","model":"small"}"#);
        core.install_plugin(signed(dir.path(), &manifest, &wasm).to_string_lossy().into_owned(), false).unwrap();
        core.set_plugin_enabled(ID.into(), true);
        core.set_ask_plugin(Some(ID.into()));
        core.set_plugin_setting(ID.into(), "go".into(), None).unwrap();
    };
    let request = || r#"{"messages":[{"role":"user","text":"How warm is it?"}]}"#.to_string();
    let go = || core.set_plugin_setting(ID.into(), "go".into(), Some("1".into())).unwrap();
    install("It is 14", false);
    std::thread::scope(|scope| {
        let turn = scope.spawn(|| core.chat_turn(request(), "t1".into()));
        wait_for("the words so far", || core.chat_said("t1".into()).is_some());
        // They are read under the turn's own name and no other.
        assert_eq!((core.chat_said("t1".into()).as_deref(), core.chat_said("t2".into())), (Some("It is 14"), None));
        go();
        let reply: serde_json::Value = serde_json::from_str(&turn.join().unwrap().unwrap()).unwrap();
        assert_eq!((reply["text"].as_str(), reply["model"].as_str()), (Some("It is 14 degrees."), Some("small")));
        // Once the turn is over nothing is left of it.
        assert_eq!(core.chat_said("t1".into()), None);
    });
    // A turn nobody follows answers the same and leaves nothing to read.
    assert!(core.chat(request()).unwrap().contains("14 degrees"));
    // Words the plugin took back read as empty while the turn still runs, which is told
    // apart from a turn that has said nothing yet.
    install("Let me look", true);
    std::thread::scope(|scope| {
        let turn = scope.spawn(|| core.chat_turn(request(), "t3".into()));
        wait_for("the words to be taken back", || core.chat_said("t3".into()).as_deref() == Some(""));
        go();
        assert!(turn.join().unwrap().is_ok());
        assert_eq!(core.chat_said("t3".into()), None);
    });
    // Taking back what was never said leaves nothing, as before any words.
    install("", false);
    std::thread::scope(|scope| {
        let turn = scope.spawn(|| core.chat_turn(request(), "t4".into()));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(core.chat_said("t4".into()), None);
        go();
        assert!(turn.join().unwrap().is_ok());
    });
}

#[test]
fn a_question_from_a_phone_waits_for_the_answer_the_tv_gives_it() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let platform = Arc::new(Recorder::default());
    let core = Core::open(config, platform.clone()).unwrap();
    let phone = core.as_phone();
    assert!(phone.ask("What is on?").unwrap_err().contains("Ask AI is off"));
    let manifest = format!(r#"{{"id":"{ID}","name":"Helper","version":"1","kinds":["content","assistant"],"fetch_hosts":[],"answers_alone":true}}"#);
    core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(ID.into(), true);
    core.set_ask_plugin(Some(ID.into()));
    assert!(phone.ask("  ").unwrap_err().contains("Type a question"));
    let asked_on_tv = |question: &str| platform.calls.lock().iter().filter(|call| **call == format!("control ask:{question}")).count();
    let answer = |question: &str, words: &str| serde_json::json!({ "question": question, "kind": "told", "words": words, "titles": [], "model": "small" }).to_string();

    std::thread::scope(|scope| {
        // The TV is given the question on one line, and the phone waits for what it answers.
        let waiting = scope.spawn(|| phone.ask("  What   is\non? "));
        wait_for("the question to reach the TV", || asked_on_tv("What is on?") == 1);
        // An answer to another question is not this phone's, and one that is no JSON is nobody's.
        core.ask_answered(answer("Something else", "No."));
        core.ask_answered("told you".into());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!waiting.is_finished());
        // The app may hand the question back as the person typed it.
        let said = answer(" What is  on? ", "The news.");
        core.ask_answered(said.clone());
        assert_eq!(waiting.join().unwrap(), Ok(lounge_companion::Asked { answer: Some(said), note: None }));
    });
    // A question cut where a space stands is the same text for the TV and for its answer.
    let long = format!("{} and the rest that is cut away", "a".repeat(299));
    let cut = "a".repeat(299);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| phone.ask(&long));
        wait_for("the long question to reach the TV", || asked_on_tv(&cut) == 1);
        let said = answer(&cut, "That is a long one.");
        core.ask_answered(said.clone());
        assert_eq!(waiting.join().unwrap().unwrap().answer, Some(said));
    });
    // With nobody waiting an answer goes nowhere, and is not kept for the next to ask.
    core.ask_answered(answer("What is on?", "Stale."));

    std::thread::scope(|scope| {
        // A newer question takes the place of one still waiting, which ends with no answer.
        let first = scope.spawn(|| phone.ask("First?"));
        wait_for("the first question to reach the TV", || asked_on_tv("First?") == 1);
        let second = scope.spawn(|| phone.ask("Second?"));
        assert_eq!(first.join().unwrap(), Ok(lounge_companion::Asked::default()));
        wait_for("the second question to reach the TV", || asked_on_tv("Second?") == 1);
        core.ask_answered(answer("First?", "Too late."));
        let said = answer("Second?", "Here.");
        core.ask_answered(said.clone());
        assert_eq!(second.join().unwrap().unwrap().answer, Some(said));
    });

    // With another app in front the answer still comes, and a note says where else it is.
    core.set_screen_state(false);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| phone.ask("Behind?"));
        wait_for("the question to reach the TV", || asked_on_tv("Behind?") == 1);
        let said = answer("Behind?", "Yes.");
        core.ask_answered(said.clone());
        let asked = waiting.join().unwrap().unwrap();
        assert_eq!(asked.answer, Some(said));
        assert!(asked.note.unwrap().contains("another app is still in front"));
    });
}

#[test]
fn live_now_carries_a_row_of_tiles_and_the_guide_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let snapshots = Arc::new(Snapshots(Mutex::new(None)));
    core.add_listener(snapshots.clone());

    let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","kinds":["epg"],"fetch_hosts":[]}}"#);
    let channels: Vec<String> = (1..=80)
        .map(|n| format!(r#"{{"id":"ch{n}","kind":"channel","title":"Channel {n}","channel_id":"{n}","channel_number":"{n}","action":{{"play":"http://tuner/{n}"}}}}"#))
        .collect();
    let wasm = module(&manifest, &format!("[{}]", channels.join(",")), "[]");
    core.install_plugin(signed(dir.path(), &manifest, &wasm).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(ID.into(), true);

    wait_for("the guide", || core.guide(now(), 6).channels.len() == 80);
    wait_for("Live now", || snapshots.0.lock().as_ref().is_some_and(|s| s.rows.iter().any(|r| r.id == "live")));
    let live = snapshots.0.lock().as_ref().unwrap().rows.iter().find(|r| r.id == "live").unwrap().tiles.len();
    assert_eq!(live, 60);
}

#[test]
fn a_plugin_that_fell_due_while_closed_refreshes_on_opening() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config.clone(), Arc::new(Recorder::default())).unwrap();
    let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","kinds":["epg"],"fetch_hosts":[]}}"#);
    core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(ID.into(), true);
    wait_for("the first refresh", || core.plugins()[0].last_refresh_ms.is_some());
    drop(core);

    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    db.execute("UPDATE plugins SET last_refresh_ms = 1", []).unwrap();
    drop(db);
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    wait_for("a refresh on opening", || core.plugins()[0].last_refresh_ms.is_some_and(|ms| ms > 1));
}

#[test]
fn a_plugin_s_note_is_on_its_page_while_nothing_else_is_to_say() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","kinds":["epg"],"fetch_hosts":[]}}"#);
    core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(ID.into(), true);
    wait_for("the first refresh", || core.plugins()[0].last_refresh_ms.is_some());
    assert_eq!(core.plugins()[0].note, None);

    // As the plugin keeps it during a refresh, with an address that may hold an account.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let note = " Too many channels at http://me:secret@tv.example/list?user=me. ";
    db.execute("INSERT INTO plugin_kv(plugin, key, value) VALUES (?1, '$note', ?2)", rusqlite::params![ID, note.as_bytes()]).unwrap();
    let shown = core.plugins()[0].note.clone().unwrap();
    assert!(shown.starts_with("Too many channels at ") && !shown.contains("secret") && !shown.contains("user=me"), "{shown}");
    db.execute("UPDATE plugins SET last_error = 'The server did not answer.'", []).unwrap();
    assert_eq!(core.plugins()[0].note, None);
    db.execute("UPDATE plugins SET last_error = NULL", []).unwrap();
    assert!(core.plugins()[0].note.is_some());
    core.set_plugin_enabled(ID.into(), false);
    assert_eq!(core.plugins()[0].note, None);
}

#[test]
fn what_a_plugin_says_has_the_same_room_in_any_letters() {
    let letters = |text: Option<String>| text.map(|text| text.chars().count());
    let page = |core: &Core, id: &str| core.plugins().into_iter().find(|p| p.id == id).unwrap();
    for letter in ["a", "ж"] {
        let dir = tempfile::tempdir().unwrap();
        let bundle = lamp_bundle_answering(dir.path(), &format!(r#"{{"ok":{{"say":"{}"}}}}"#, letter.repeat(300)), "");
        let (core, _platform) = lamp_core_from(dir.path(), &bundle);
        assert_eq!(letters(core.perform(lamp(&core).unwrap().action).unwrap().say), Some(200), "{letter}");

        let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
        db.execute("INSERT INTO plugin_kv(plugin, key, value) VALUES (?1, '$note', ?2)", rusqlite::params![LAMP_ID, letter.repeat(1_200).as_bytes()]).unwrap();
        assert_eq!(letters(page(&core, LAMP_ID).note), Some(1_000), "{letter}");

        let words = letter.repeat(1_200);
        for (id, answer) in [("tv.lounge.fails", format!(r#"{{"err":"{words}"}}"#)), ("tv.lounge.asks", format!(r#"{{"ask":{{"say":"{words}"}}}}"#))] {
            let manifest = format!(r#"{{"id":"{id}","name":"Test","version":"1","kinds":["epg"],"fetch_hosts":[]}}"#);
            core.install_plugin(signed(dir.path(), &manifest, &module_refreshing(&manifest, &answer, "[]")).to_string_lossy().into_owned(), false).unwrap();
            core.set_plugin_enabled(id.into(), true);
        }
        wait_for("the error", || page(&core, "tv.lounge.fails").last_error.is_some());
        assert_eq!(letters(page(&core, "tv.lounge.fails").last_error), Some(1_000), "{letter}");
        wait_for("the ask", || page(&core, "tv.lounge.asks").ask.is_some());
        assert_eq!(letters(page(&core, "tv.lounge.asks").ask.map(|ask| ask.say)), Some(1_000), "{letter}");
    }
}

#[test]
fn an_update_never_rolls_back_and_is_turned_off_when_it_asks_for_more() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let version = |v: &str, hosts: &str| {
        let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"{v}","kinds":["epg"],"fetch_hosts":[{hosts}]}}"#);
        let wasm = module(&manifest, "[]", "[]");
        signed(dir.path(), &manifest, &wasm).to_string_lossy().into_owned()
    };
    core.install_plugin(version("2", r#""a.example""#), false).unwrap();
    core.set_plugin_enabled(ID.into(), true);
    assert!(core.install_plugin(version("1.9", r#""a.example""#), false).is_err());
    // The older copy Lounge carries leaves the newer one in place and is not a failure.
    let kept = core.install_plugin(version("1.9", r#""a.example""#), true).unwrap();
    assert_eq!((kept.version.as_str(), kept.enabled), ("2", true));
    assert!(core.install_plugin(version("2.1", r#""a.example""#), false).unwrap().enabled);
    let wider = core.install_plugin(version("3", r#""a.example","b.example""#), false).unwrap();
    assert!(!wider.enabled);
    assert!(core.plugin_log(ID.into()).iter().any(|l| l.contains("b.example")));
    // The screens are told why, through further updates, until the person turns it on.
    assert_eq!(wider.update_asks_to_reach, vec!["b.example"]);
    let further = core.install_plugin(version("4", r#""a.example","b.example","c.example""#), false).unwrap();
    assert_eq!(further.update_asks_to_reach, vec!["b.example", "c.example"]);
    assert_eq!(core.plugins()[0].update_asks_to_reach, vec!["b.example", "c.example"]);
    core.set_plugin_enabled(ID.into(), true);
    assert!(core.plugins()[0].enabled && core.plugins()[0].update_asks_to_reach.is_empty());
    // One the person turned off takes a wider update without being held back.
    core.set_plugin_enabled(ID.into(), false);
    assert!(core.install_plugin(version("5", r#""a.example","b.example","c.example","d.example""#), false).unwrap().update_asks_to_reach.is_empty());
    // One turned off by an update goes back on when a later update asks for nothing more.
    core.set_plugin_enabled(ID.into(), true);
    let held = core.install_plugin(version("6", r#""a.example","b.example","c.example","d.example","e.example""#), false).unwrap();
    assert!(!held.enabled);
    assert_eq!(held.update_asks_to_reach, vec!["e.example"]);
    let back = core.install_plugin(version("7", r#""a.example","b.example","c.example","d.example""#), false).unwrap();
    assert!(back.enabled && back.update_asks_to_reach.is_empty());
    assert!(core.plugins()[0].enabled && core.plugins()[0].update_asks_to_reach.is_empty());
    assert!(core.plugin_log(ID.into()).iter().any(|l| l.contains("turned back on")));
}

#[test]
fn only_a_built_in_plugin_follows_a_new_apk_to_another_key() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let bundle = |id: &str, version: &str, seed: u8| {
        let manifest = format!(r#"{{"id":"{id}","name":"Test DVR","version":"{version}","kinds":["epg"],"fetch_hosts":[]}}"#);
        signed_by(seed, dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned()
    };

    // One that came with Lounge takes the next APK's copy, signed elsewhere, and stays on.
    let first = core.install_plugin(bundle(ID, "1", 7), true).unwrap();
    core.set_plugin_enabled(ID.into(), true);
    let moved = core.install_plugin(bundle(ID, "1.1", 8), true).unwrap();
    assert_ne!(moved.publisher, first.publisher);
    assert_eq!(moved.version, "1.1");
    assert!(moved.enabled && moved.built_in);
    // Nobody else's copy replaces it.
    assert!(core.install_plugin(bundle(ID, "2", 9), false).is_err());

    // One the person installed is never replaced by a copy signed by someone else.
    let theirs = "tv.lounge.theirs";
    core.install_plugin(bundle(theirs, "1", 7), false).unwrap();
    assert!(core.install_plugin(bundle(theirs, "2", 8), true).is_err());
    assert!(core.install_plugin(bundle(theirs, "2", 8), false).is_err());
    assert!(core.install_plugin(bundle(theirs, "2", 7), false).is_ok());
}

#[test]
fn a_built_in_plugin_that_comes_again_unchanged_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let bundle = |name: &str| {
        let manifest = format!(r#"{{"id":"{ID}","name":"{name}","version":"1","kinds":["epg"],"fetch_hosts":[]}}"#);
        signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned()
    };
    let installed = || core.plugins().into_iter().find(|p| p.id == ID).unwrap();

    core.install_plugin(bundle("Test DVR"), true).unwrap();
    core.set_plugin_enabled(ID.into(), true);
    wait_for("the first refresh", || installed().last_refresh_ms.is_some());

    // The same copy again keeps its last refresh, since nothing about it was installed again.
    let again = core.install_plugin(bundle("Test DVR"), true).unwrap();
    assert!(again.enabled && again.last_refresh_ms.is_some());
    // A changed copy under the same version is installed.
    let changed = core.install_plugin(bundle("Changed DVR"), true).unwrap();
    assert_eq!(changed.name, "Changed DVR");
    assert!(changed.enabled && changed.last_refresh_ms.is_none());
    // One the person gives is always installed, even unchanged.
    wait_for("the changed copy's refresh", || installed().last_refresh_ms.is_some());
    assert!(core.install_plugin(bundle("Changed DVR"), false).unwrap().last_refresh_ms.is_none());
}

const SLOW_ID: &str = "tv.lounge.testslow";

/// A plugin with one tile that resolves at the press, and a search that spins for a long while
/// when the query is a long one and answers at once when it is short.
fn slow_search_bundle(dir: &std::path::Path) -> std::path::PathBuf {
    let manifest = format!(r#"{{"id":"{SLOW_ID}","name":"Slow","version":"1","kinds":["content","search"],"fetch_hosts":[],"rows":[{{"id":"r","title":"Films on Slow"}}]}}"#);
    let items = r#"[{"id":"p1","title":"A film","row":"r","action":{"resolve":"p1"}}]"#;
    let found = r#"[{"id":"f1","title":"Found","action":{"play":"http://slow/f1"}}]"#;
    let opened = r#"{"ok":{"play":"http://slow/p1","title":"A film"}}"#;
    resolving(dir, &manifest, items, found, opened)
}

/// A signed plugin that answers every press with `opened`, and a search as `slow_search_bundle` says.
fn resolving(dir: &std::path::Path, manifest: &str, items: &str, found: &str, opened: &str) -> std::path::PathBuf {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    let m = format!(r#"{{"ok":{manifest}}}"#);
    let i = format!(r#"{{"ok":{items}}}"#);
    let f = format!(r#"{{"ok":{found}}}"#);
    let (mo, io, fo, oo) = (65536, 70000, 75000, 80000);
    let wasm = wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const {mo}) "{me}")
          (data (i32.const {io}) "{ie}")
          (data (i32.const {fo}) "{fe}")
          (data (i32.const {oo}) "{oe}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const {mo}) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const {io}) (i64.const 32)) (i64.const {il})))
          (func (export "lg_resolve") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const {oo}) (i64.const 32)) (i64.const {ol})))
          (func (export "lg_search") (param $ptr i32) (param $len i32) (result i64)
            (local $n i64)
            (if (i32.gt_u (local.get $len) (i32.const 50))
              (then (loop $spin
                (local.set $n (i64.add (local.get $n) (i64.const 1)))
                (br_if $spin (i64.lt_u (local.get $n) (i64.const 4000000000))))))
            (i64.or (i64.shl (i64.const {fo}) (i64.const 32)) (i64.const {fl}))))"#,
        me = esc(&m),
        ie = esc(&i),
        fe = esc(&f),
        oe = esc(opened),
        ml = m.len(),
        il = i.len(),
        fl = f.len(),
        ol = opened.len(),
    ))
    .unwrap();
    signed(dir, manifest, &wasm)
}

/// A query long enough for the slow plugin's search to spin on.
const LONG_QUERY: &str = "a query long enough to keep the slow plugin busy";

fn slow_core(dir: &std::path::Path) -> (Arc<Core>, Arc<Recorder>) {
    let config = CoreConfig {
        data_dir: dir.join("data").to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let platform = Arc::new(Recorder::default());
    let core = Core::open(config, platform.clone()).unwrap();
    core.install_plugin(slow_search_bundle(dir).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(SLOW_ID.into(), true);
    let tile = format!("plugin:{SLOW_ID}:p1");
    wait_for("the slow plugin's tile", || core.snapshot().rows.iter().any(|r| r.tiles.iter().any(|t| t.id == tile)));
    (core, platform)
}

#[test]
fn a_press_does_not_wait_for_a_search() {
    let dir = tempfile::tempdir().unwrap();
    let (core, platform) = slow_core(dir.path());
    let searched = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            core.search_plugins(LONG_QUERY.into());
            searched.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(300));
        let pressed = Instant::now();
        core.perform(format!("open:plugin:{SLOW_ID}:p1")).unwrap();
        assert!(pressed.elapsed() < Duration::from_secs(3), "the press took {:?}", pressed.elapsed());
        assert!(!searched.load(std::sync::atomic::Ordering::SeqCst), "the search was meant to be still running");
        assert_eq!(platform.calls.lock().as_slice(), ["play http://slow/p1 A film"]);
        // A short search replaces the long one, which lets the thread above finish.
        core.search_plugins("go".into());
    });
}

#[test]
fn a_newer_search_stops_the_one_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = slow_core(dir.path());
    std::thread::scope(|scope| {
        let first = scope.spawn(|| core.search_plugins(LONG_QUERY.into()));
        std::thread::sleep(Duration::from_millis(300));
        let asked = Instant::now();
        let rows = core.search_plugins("go".into());
        assert!(asked.elapsed() < Duration::from_secs(3), "the newer search waited {:?} for the older one", asked.elapsed());
        assert_eq!(rows.iter().flat_map(|r| &r.tiles).map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Found"]);
        assert!(first.join().unwrap().is_empty(), "a search that was replaced has nothing to show");
    });
}

#[test]
fn a_stream_reaches_the_player_with_its_headers_and_its_kind() {
    let dir = tempfile::tempdir().unwrap();
    let id = "tv.lounge.teststreams";
    let manifest = format!(r#"{{"id":"{id}","name":"Streams","version":"1","kinds":["content"],"fetch_hosts":[],"rows":[{{"id":"r","title":"Stations on Streams"}}]}}"#);
    let items = r#"[{"id":"radio","title":"A station","row":"r","action":{"play":"http://radio/live","media":"audio","headers":{"User-Agent":"Lounge","Bad name":"x"}}},
        {"id":"film","title":"A film","row":"r","action":{"play":"http://films/1"}}]"#;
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
    let platform = Arc::new(Recorder::default());
    let core = Core::open(config, platform.clone()).unwrap();
    core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, items, "[]")).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(id.into(), true);
    wait_for("the streams", || core.snapshot().rows.iter().any(|r| r.tiles.len() == 2));

    core.perform(format!("open:plugin:{id}:radio")).unwrap();
    core.perform(format!("open:plugin:{id}:film")).unwrap();
    // A header that is not well formed is left behind, and a stream with nothing said is video.
    assert_eq!(platform.calls.lock().as_slice(), ["play http://radio/live A station as audio with User-Agent: Lounge", "play http://films/1 A film"]);
    assert!(core.plugin_log(id.into()).iter().any(|line| line.contains("1 headers on play actions were left out")), "{:?}", core.plugin_log(id.into()));
}


#[test]
fn a_plugin_s_reading_stands_beside_the_clock_until_its_refresh_fails() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let id = "tv.lounge.testsky";
    let manifest = format!(r#"{{"id":"{id}","name":"Sky","version":"1","kinds":["content"],"fetch_hosts":[],"rows":[{{"id":"sky","title":"Sky","style":"compact"}}]}}"#);
    let items = r#"[{"id":"now","title":"18°C now","subtitle":"Light rain","row":"sky","glyph":"sun","beside_clock":" 18°C "},
        {"id":"long","title":"Pressure","row":"sky","beside_clock":"1013 hPa just now"}]"#;
    let install = |wasm: Vec<u8>| core.install_plugin(signed(dir.path(), &manifest, &wasm).to_string_lossy().into_owned(), false).unwrap();
    install(module(&manifest, items, "[]"));
    core.set_plugin_enabled(id.into(), true);
    wait_for("the reading", || core.snapshot().beside_clock.is_some());
    let note = core.snapshot().beside_clock.unwrap();
    assert_eq!((note.text.as_str(), note.glyph.as_deref(), note.spoken.as_str()), ("18°C", Some("sun"), "18°C now, Light rain"));
    // One too long to stand there is left out, and the plugin's log says so.
    assert!(core.plugin_log(id.into()).iter().any(|line| line.contains("1 readings for beside the clock are not shown")), "{:?}", core.plugin_log(id.into()));
    // The row hidden, the reading stays.
    core.command(lounge_core::LayoutCommand::HideRow { row_id: format!("plugin:{id}:sky") });
    wait_for("the row to go", || core.snapshot().rows.iter().all(|r| !r.id.starts_with("plugin:")));
    assert!(core.snapshot().beside_clock.is_some());
    // The tiles are kept when a refresh fails. The reading is not, since it says how things are now.
    install(module_refreshing(&manifest, r#"{"err":"The service didn't answer."}"#, "[]"));
    core.refresh_plugin(id.into());
    wait_for("the reading to go", || core.snapshot().beside_clock.is_none());
    assert!(core.snapshot().hidden_rows.iter().any(|r| r.tiles.iter().any(|t| t.title == "18°C now")));
}

const LAMP_ID: &str = "tv.lounge.testlamp";

/// A plugin for one lamp. Its state lives in the plugin's own storage: a press flips it and says
/// so, a refresh reads it, and a sheet describes the room.
fn lamp_bundle(dir: &std::path::Path) -> std::path::PathBuf {
    lamp_bundle_answering(dir, r#"{"ok":{"say":"Lamp switched, as asked. See http://den.local/lamp?token=secret for more"}}"#, "")
}

/// The lamp plugin with another answer to every press, and more items after its own.
fn lamp_bundle_answering(dir: &std::path::Path, said: &str, more_items: &str) -> std::path::PathBuf {
    let manifest = format!(r#"{{"id":"{LAMP_ID}","name":"Lamps","version":"1","kinds":["content"],"fetch_hosts":[],"rows":[{{"id":"here","title":"This room","style":"compact"}}]}}"#);
    let items = |on: bool| {
        format!(
            r##"[{{"id":"here","kind":"row","title":"Den"}},
                {{"id":"lamp","title":"Lamp","subtitle":"{}","row":"here","glyph":"light","on":{on},"tint":"#3366ff","more":"lamp","weight":3,"action":{{"resolve":"toggle"}}}},
                {{"id":"room","title":"Den","row":"here","glyph":"home","weight":2,"action":{{"sheet":"room"}}}},
                {{"id":"door","title":"Door","subtitle":"Closed","row":"here","glyph":"door","weight":1,"on":false}}{more_items}]"##,
            if on { "On" } else { "Off" }
        )
    };
    let sheet = r#"{"ok":{"title":"Den","subtitle":"1 light","rows":[
        {"id":"lamp","kind":"press","title":"Lamp","glyph":"light","value":"Off","on":false,"resolve":"toggle"},
        {"id":"level","kind":"step","title":"Brightness","value":"40%","down":"dim","up":"brighten"},
        {"id":"more","kind":"open","title":"More","sheet":"more"},
        {"id":"unlock","kind":"confirm","title":"Unlock the door","resolve":"unlock","ask":"Unlock the door?"},
        {"id":"lamp","kind":"press","title":"Lamp again","resolve":"toggle"},
        {"id":"dial","kind":"dial","title":"Something newer"}]}}"#;
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    let m = format!(r#"{{"ok":{manifest}}}"#);
    let off = format!(r#"{{"ok":{}}}"#, items(false));
    let on = format!(r#"{{"ok":{}}}"#, items(true));
    let (mo, fo, no, so, sho) = (65536, 70000, 75000, 80000, 85000);
    let wasm = wat::parse_str(format!(
        r#"(module
          (import "lounge" "kv_get" (func $kv_get (param i32 i32) (result i64)))
          (import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))
          (import "lounge" "kv_delete" (func $kv_delete (param i32 i32)))
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const 60000) "on")
          (data (i32.const {mo}) "{me}")
          (data (i32.const {fo}) "{fe}")
          (data (i32.const {no}) "{ne}")
          (data (i32.const {so}) "{se}")
          (data (i32.const {sho}) "{she}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const {mo}) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64)
            (if (result i64) (i64.eqz (call $kv_get (i32.const 60000) (i32.const 2)))
              (then (i64.or (i64.shl (i64.const {fo}) (i64.const 32)) (i64.const {fl})))
              (else (i64.or (i64.shl (i64.const {no}) (i64.const 32)) (i64.const {nl})))))
          (func (export "lg_resolve") (param i32 i32) (result i64)
            (if (i64.eqz (call $kv_get (i32.const 60000) (i32.const 2)))
              (then (call $kv_set (i32.const 60000) (i32.const 2) (i32.const 60000) (i32.const 2)))
              (else (call $kv_delete (i32.const 60000) (i32.const 2))))
            (i64.or (i64.shl (i64.const {so}) (i64.const 32)) (i64.const {sl})))
          (func (export "lg_sheet") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const {sho}) (i64.const 32)) (i64.const {shl}))))"#,
        me = esc(&m),
        fe = esc(&off),
        ne = esc(&on),
        se = esc(said),
        she = esc(sheet),
        ml = m.len(),
        fl = off.len(),
        nl = on.len(),
        sl = said.len(),
        shl = sheet.replace('\n', " ").len(),
    ))
    .unwrap();
    signed(dir, &manifest, &wasm)
}

fn lamp_core(dir: &std::path::Path) -> (Arc<Core>, Arc<Recorder>) {
    let bundle = lamp_bundle(dir);
    lamp_core_from(dir, &bundle)
}

fn lamp_core_from(dir: &std::path::Path, bundle: &std::path::Path) -> (Arc<Core>, Arc<Recorder>) {
    let config = CoreConfig {
        data_dir: dir.join("data").to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let platform = Arc::new(Recorder::default());
    let core = Core::open(config, platform.clone()).unwrap();
    core.install_plugin(bundle.to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(LAMP_ID.into(), true);
    wait_for("the lamp", || lamp(&core).is_some());
    (core, platform)
}

fn lamp_row(core: &Core) -> Option<lounge_core::Row> {
    core.snapshot().rows.into_iter().find(|r| r.tiles.iter().any(|t| t.id == format!("plugin:{LAMP_ID}:lamp")))
}

fn lamp(core: &Core) -> Option<lounge_core::Tile> {
    lamp_row(core)?.tiles.into_iter().find(|t| t.id == format!("plugin:{LAMP_ID}:lamp"))
}

#[test]
fn a_sheet_row_that_opens_an_app_brings_a_refresh_on_the_way_back() {
    let dir = tempfile::tempdir().unwrap();
    let id = "tv.lounge.testvpn";
    let manifest = format!(r#"{{"id":"{id}","name":"Tunnel","version":"1","kinds":["content"],"fetch_hosts":[],"rows":[{{"id":"r","title":"Tunnel"}}]}}"#);
    let items = r#"[{"id":"state","title":"Not protected","row":"r","action":{"resolve":"connect"}}]"#;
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
    let platform = Arc::new(Recorder::default());
    let core = Core::open(config, platform.clone()).unwrap();
    core.install_plugin(resolving(dir.path(), &manifest, items, "[]", r#"{"ok":{"view":"tunnel://connect"}}"#).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(id.into(), true);
    let refreshed = || core.plugin_log(id.into()).iter().filter(|line| line.contains("refreshed:")).count();
    wait_for("the first refresh", || refreshed() == 1);
    // Coming back to the home with nothing opened asks nothing of the plugin.
    let away_and_back = || {
        core.set_screen_state(false);
        core.set_screen_state(true);
    };
    away_and_back();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(refreshed(), 1);

    // A row of the plugin's sheet opens another app, where what the plugin shows may change.
    core.plugin_sheet_press(id.into(), "connect".into()).unwrap();
    assert_eq!(platform.calls.lock().as_slice(), ["view tunnel://connect"]);
    away_and_back();
    wait_for("the refresh on the way back", || refreshed() == 2);
    // Once is enough: the next return brings none.
    away_and_back();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(refreshed(), 2);
}

fn refreshes(core: &Core) -> usize {
    core.plugin_log(LAMP_ID.into()).iter().filter(|line| line.contains("refreshed:")).count()
}

#[test]
fn a_control_shows_its_state_and_a_press_brings_the_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let (core, platform) = lamp_core(dir.path());

    // The row takes the name the refresh gave it.
    let row = lamp_row(&core).unwrap();
    assert_eq!(row.title, "Den");
    assert_eq!(row.kind, lounge_core::TileKind::Compact);
    assert_eq!(row.tiles.iter().map(|t| (t.title.as_str(), t.glyph.as_deref(), t.on)).collect::<Vec<_>>(), [("Lamp", Some("light"), Some(false)), ("Den", Some("home"), None), ("Door", Some("door"), Some(false))]);
    let off = lamp(&core).unwrap();
    assert_eq!(off.more.as_deref(), Some(format!("{LAMP_ID}:lamp").as_str()));
    // A tile to read opens nothing, and one that opens a sheet says so in its action.
    assert_eq!(row.tiles[2].action, "");
    assert_eq!(row.tiles[1].action, format!("control:sheet:{LAMP_ID}:room"));
    // None of them is put forward for the Stage.
    assert!(core.snapshot().stage.strip.iter().all(|t| !t.id.starts_with(&format!("plugin:{LAMP_ID}:"))));

    // A press says what the plugin said, less anything secret in an address, and the tile follows by itself.
    let pressed = Instant::now();
    let done = core.perform(off.action.clone()).unwrap();
    assert_eq!(done.say.as_deref(), Some("Lamp switched, as asked. See http://den.local/lamp for more"));
    wait_for("the lamp to come on", || lamp(&core).is_some_and(|t| t.on == Some(true)));
    assert!(pressed.elapsed() < Duration::from_millis(1500), "the tile took {:?} to follow the press", pressed.elapsed());
    let on = lamp(&core).unwrap();
    assert_eq!(on.subtitle.as_deref(), Some("On"));
    // Lit, it takes its own colour; resting, it has none of its own.
    assert_ne!(on.light_argb, off.light_argb);
    assert!(platform.calls.lock().is_empty(), "{:?}", platform.calls.lock());

    // Opening the room's sheet is handed to the screen.
    core.perform(row.tiles[1].action.clone()).unwrap();
    assert_eq!(platform.calls.lock().as_slice(), [format!("control sheet:{LAMP_ID}:room")]);
}

#[test]
fn presses_in_quick_succession_bring_one_refresh_and_a_second_look() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = lamp_core(dir.path());
    let before = refreshes(&core);
    let action = lamp(&core).unwrap().action;
    for _ in 0..5 {
        core.perform(action.clone()).unwrap();
    }
    wait_for("the lamp to come on", || lamp(&core).is_some_and(|t| t.on == Some(true)));
    std::thread::sleep(Duration::from_millis(3200));
    assert_eq!(refreshes(&core) - before, 2, "{:?}", core.plugin_log(LAMP_ID.into()));
}

#[test]
fn a_sheet_is_read_row_by_row_and_its_presses_reach_the_plugin() {
    use lounge_core::PluginSheetRowKind as Kind;
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = lamp_core(dir.path());

    let sheet = core.plugin_sheet(LAMP_ID.into(), "room".into()).unwrap();
    assert_eq!((sheet.title.as_str(), sheet.subtitle.as_deref()), ("Den", Some("1 light")));
    // A second row under one id is left out, and a kind this TV does not know is a row to read.
    assert_eq!(
        sheet.rows.iter().map(|r| (r.id.as_str(), r.kind.clone())).collect::<Vec<_>>(),
        [
            ("lamp", Kind::Press { action: "toggle".into() }),
            ("level", Kind::Step { down: Some("dim".into()), up: Some("brighten".into()), press: None }),
            ("more", Kind::Open { sheet: "more".into() }),
            ("unlock", Kind::Confirm { action: "unlock".into(), ask: "Unlock the door?".into() }),
            ("dial", Kind::Text),
        ]
    );
    assert_eq!((sheet.rows[0].glyph.as_deref(), sheet.rows[0].value.as_deref(), sheet.rows[0].on), (Some("light"), Some("Off"), Some(false)));

    // A row's press does what a tile's does, and the home follows it.
    let done = core.plugin_sheet_press(LAMP_ID.into(), "toggle".into()).unwrap();
    assert!(done.say.is_some_and(|say| say.starts_with("Lamp switched")));
    wait_for("the lamp to come on", || lamp(&core).is_some_and(|t| t.on == Some(true)));
}

#[test]
fn a_phone_shows_a_sheet_itself_and_presses_its_rows_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let (core, platform) = lamp_core(dir.path());
    let phone = core.as_phone();
    let room = lamp_row(&core).unwrap().tiles[1].action.clone();

    // The room's sheet is handed to the phone, and the TV's screen is left as it is.
    let opened = phone.perform_here(&room).unwrap();
    assert_eq!(opened.sheet.map(|s| (s.plugin, s.id)), Some((LAMP_ID.to_string(), "room".to_string())));
    assert!(platform.calls.lock().is_empty(), "{:?}", platform.calls.lock());

    // The phone is told what each row can do, and none of the actions behind them.
    let sheet: serde_json::Value = serde_json::from_str(&phone.sheet_json(LAMP_ID, "room").unwrap()).unwrap();
    assert_eq!((sheet["title"].as_str(), sheet["subtitle"].as_str()), (Some("Den"), Some("1 light")));
    assert_eq!(sheet["rows"][0], serde_json::json!({ "id": "lamp", "kind": "press", "title": "Lamp", "glyph": "light", "subtitle": null, "value": "Off", "on": false }));
    assert_eq!(sheet["rows"][1], serde_json::json!({ "id": "level", "kind": "step", "title": "Brightness", "glyph": null, "subtitle": null, "value": "40%", "on": null, "down": true, "up": true, "press": false }));
    assert_eq!((sheet["rows"][2]["kind"].as_str(), sheet["rows"][2]["sheet"].as_str()), (Some("open"), Some("more")));
    assert_eq!((sheet["rows"][3]["kind"].as_str(), sheet["rows"][3]["ask"].as_str()), (Some("confirm"), Some("Unlock the door?")));
    assert_eq!(sheet["rows"][4]["kind"].as_str(), Some("text"));
    for action in ["toggle", "dim", "brighten", "resolve", "action"] {
        assert!(!sheet.to_string().contains(action), "{action} reached the phone in {sheet}");
    }

    // A row is pressed by its name, and the home follows.
    let done = phone.sheet_press(LAMP_ID, "room", "lamp", "press", None).unwrap();
    assert!(done.say.is_some_and(|say| say.starts_with("Lamp switched")));
    wait_for("the lamp to come on", || lamp(&core).is_some_and(|t| t.on == Some(true)));
    assert!(phone.sheet_press(LAMP_ID, "room", "level", "up", None).is_ok());

    // A row that has no such press, or an action in place of a row, reaches no plugin.
    let changed = "That has changed since it was shown. Close this and open it again.";
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "level", "press", None).unwrap_err(), changed);
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "toggle", "press", None).unwrap_err(), changed);
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "dial", "press", None).unwrap_err(), changed);
    // A row that asks first is run only by a yes that hands back the mark it was shown with,
    // which stands for its action and its question and gives neither away.
    let mark = sheet["rows"][3]["mark"].as_str().unwrap().to_string();
    assert!(mark.len() == 16 && !mark.contains("unlock"), "{mark}");
    let reload = "This page is out of date. Reload it on this phone, then try again.";
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "unlock", "press", None).unwrap_err(), reload);
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "unlock", "press", Some("")).unwrap_err(), changed);
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "unlock", "confirmed", None).unwrap_err(), changed);
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "unlock", "confirmed", Some("Unlock the door?")).unwrap_err(), changed);
    assert_eq!(phone.sheet_press(LAMP_ID, "room", "lamp", "confirmed", Some(&mark)).unwrap_err(), changed);
    let said_yes = phone.sheet_press(LAMP_ID, "room", "unlock", "confirmed", Some(&mark));
    assert!(!matches!(said_yes.as_ref().map_err(String::as_str), Err(e) if e == changed || e == reload), "{said_yes:?}");

    // A picture no press handed out is not fetched, shown on the TV or asked about.
    assert!(phone.live_picture(LAMP_ID, "http://camera.local/1.jpg").is_err());
    assert!(phone.live_on_tv(LAMP_ID, "http://camera.local/1.jpg", "Door").is_err());
    assert!(phone.live_again(LAMP_ID, "http://camera.local/1.jpg").is_err());
    assert!(platform.calls.lock().is_empty(), "{:?}", platform.calls.lock());
}

#[test]
fn a_live_picture_reaches_the_phone_with_what_opened_it_behind_it() {
    let dir = tempfile::tempdir().unwrap();
    // Every press answers with a camera's picture, and one more tile names a picture outright.
    let door = r#"{"ok":{"live":"http://camera.local/door.jpg","title":"Door camera"}}"#;
    let yard = r#",{"id":"yard","title":"Yard","row":"here","weight":0,"action":{"live":"http://camera.local/yard.jpg"}}"#;
    let (core, platform) = lamp_core_from(dir.path(), &lamp_bundle_answering(dir.path(), door, yard));
    let phone = core.as_phone();
    let not_shown = "not a picture that is being shown";

    // The picture a press answered with is the phone's to show, and the TV's screen is left alone.
    let shown = phone.perform_here(&lamp(&core).unwrap().action).unwrap().live.unwrap();
    assert_eq!((shown.plugin.as_str(), shown.title.as_str(), shown.url.as_str()), (LAMP_ID, "Door camera", "http://camera.local/door.jpg"));
    assert!(platform.calls.lock().is_empty(), "{:?}", platform.calls.lock());
    // It may be fetched: what stops it here is the plugin's own list of hosts, not the phone's leave.
    assert_ne!(phone.live_picture(LAMP_ID, &shown.url).unwrap_err(), not_shown);
    // A new address is asked of the action that opened it, and the TV opens it by that action too.
    assert_eq!(phone.live_again(LAMP_ID, &shown.url).unwrap(), shown.url);
    phone.live_on_tv(LAMP_ID, &shown.url, "Anything").unwrap();
    assert_eq!(platform.calls.lock().as_slice(), [format!("control live:{LAMP_ID}\nDoor camera\nhttp://camera.local/door.jpg")]);
    platform.calls.lock().clear();

    // A picture a tile names outright is shown the same, though no action can renew it.
    let tile = lamp_row(&core).unwrap().tiles.into_iter().find(|t| t.title == "Yard").unwrap();
    let named = phone.perform_here(&tile.action).unwrap().live.unwrap();
    assert_eq!((named.title.as_str(), named.url.as_str()), ("Yard", "http://camera.local/yard.jpg"));
    assert!(platform.calls.lock().is_empty(), "{:?}", platform.calls.lock());
    assert_ne!(phone.live_picture(LAMP_ID, &named.url).unwrap_err(), not_shown);
    assert!(phone.live_again(LAMP_ID, &named.url).is_err());
    phone.live_on_tv(LAMP_ID, &named.url, "Yard").unwrap();
    assert_eq!(platform.calls.lock().as_slice(), [format!("control live:{LAMP_ID}\nYard\nhttp://camera.local/yard.jpg")]);

    // An address neither of them gave stays out of reach.
    assert_eq!(phone.live_picture(LAMP_ID, "http://camera.local/other.jpg").unwrap_err(), not_shown);
}

#[test]
fn a_plugin_without_sheets_says_it_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = slow_core(dir.path());
    let refused = core.plugin_sheet(SLOW_ID.into(), "anything".into()).unwrap_err();
    assert_eq!(refused.to_string(), "plugin: Slow has nothing more to show here.");
}

#[test]
fn a_live_picture_can_only_be_asked_about_by_what_opened_it() {
    let dir = tempfile::tempdir().unwrap();
    let (core, platform) = lamp_core(dir.path());
    // A control from outside cannot open one, so it cannot name an action to run either.
    let crafted = format!("control:live:{LAMP_ID}\nDoor\nhttp://camera.local/1.jpg\ntoggle");
    assert!(matches!(core.perform(crafted), Err(lounge_core::CoreError::UnknownAction { .. })));
    assert!(platform.calls.lock().is_empty(), "{:?}", platform.calls.lock());
    // A picture the core never opened has no action behind it, and the plugin is not asked.
    let refused = core.plugin_live(LAMP_ID.into(), "http://camera.local/1.jpg".into()).unwrap_err();
    assert_eq!(refused.to_string(), "plugin: The picture has no address now.");
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(lamp(&core).unwrap().on, Some(false));
}

#[test]
fn a_plugin_built_for_a_later_lounge_is_refused_in_words_and_what_it_can_do_without_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let install = |rest: &str| {
        let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","fetch_hosts":[]{rest}}}"#);
        core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned(), false)
    };
    let said = |e: lounge_core::CoreError| e.to_string();

    let refused = said(install(r#","min_lounge":"999.1""#).unwrap_err());
    assert!(refused.contains("Test DVR needs Lounge 999.1 or newer, and this TV has ") && refused.contains("Update Lounge"), "{refused}");
    let refused = said(install(r#","settings":[{"key":"shade","label":"Shade","kind":"colour"}]"#).unwrap_err());
    assert!(refused.contains("Test DVR needs a newer Lounge than this TV has."), "{refused}");
    assert!(core.plugins().is_empty());

    // A bundle whose manifest left the version out is still held to what its module says.
    let said_by_module = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","fetch_hosts":[],"min_lounge":"999.1"}}"#);
    let left_out = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","fetch_hosts":[]}}"#);
    let bundle = signed(dir.path(), &left_out, &module(&said_by_module, "[]", "[]"));
    let refused = said(core.install_plugin(bundle.to_string_lossy().into_owned(), false).unwrap_err());
    assert!(refused.contains("needs Lounge 999.1 or newer"), "{refused}");
    assert!(core.plugins().is_empty());

    // One that asks for this Lounge or an older one installs, and a kind it does not know brings nothing.
    let here = lounge_plugins::LOUNGE_VERSION;
    let info = install(&format!(r#","min_lounge":"{here}","kinds":["epg","hologram"],"rows":[{{"id":"r","title":"Row","style":"carousel"}}]"#)).unwrap();
    assert_eq!(info.kinds, ["epg"]);
    assert_eq!(info.icon_path, None);
}

#[test]
fn a_plugin_s_own_icon_is_kept_beside_it_and_follows_its_updates() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    // The opening of a PNG file of this size, which is as far as the installer reads.
    let png = |side: u32, last: u8| {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        bytes.extend(side.to_be_bytes());
        bytes.extend(side.to_be_bytes());
        bytes.extend([8, 6, 0, 0, last]);
        bytes
    };
    let install = |icon: Option<&[u8]>| {
        let icon = icon.map(|png| format!(r#","icon":"{}""#, lounge_plugins::api::base64_encode(png))).unwrap_or_default();
        let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","fetch_hosts":[]{icon}}}"#);
        core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned(), false)
    };

    let first = install(Some(&png(128, 1))).unwrap().icon_path.expect("an icon");
    assert_eq!(std::fs::read(&first).unwrap(), png(128, 1));
    assert_eq!(core.plugins()[0].icon_path.as_deref(), Some(first.as_str()));
    // The picture is a file of its own and is not carried in the manifest the TV keeps.
    let stored: String = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap().query_row("SELECT manifest FROM plugins", [], |row| row.get(0)).unwrap();
    assert!(stored.contains("Test DVR") && !stored.contains("icon"), "{stored}");

    // A new icon has a path of its own, and the old file goes.
    let second = install(Some(&png(128, 2))).unwrap().icon_path.expect("an icon");
    assert_ne!(first, second);
    assert_eq!(std::fs::read(&second).unwrap(), png(128, 2));
    assert!(!std::path::Path::new(&first).exists());

    // One that is not a small square PNG stops the install, and what was there stays.
    let refused = install(Some(&png(2048, 1))).unwrap_err().to_string();
    assert!(refused.contains("icon is 2048 by 2048 pixels"), "{refused}");
    assert!(std::path::Path::new(&second).exists());

    assert_eq!(install(None).unwrap().icon_path, None);
    assert!(!std::path::Path::new(&second).exists());
}

#[test]
fn a_plugin_s_icon_is_found_again_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let config = || CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    png.extend([0, 0, 0, 96, 0, 0, 0, 96, 8, 6, 0, 0, 0]);
    let manifest = format!(r#"{{"id":"{ID}","name":"Test DVR","version":"1","fetch_hosts":[],"icon":"{}"}}"#, lounge_plugins::api::base64_encode(&png));
    let bundle = signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned();

    let core = Core::open(config(), Arc::new(Recorder::default())).unwrap();
    let installed = core.install_plugin(bundle, false).unwrap().icon_path.expect("an icon");
    drop(core);
    let core = Core::open(config(), Arc::new(Recorder::default())).unwrap();
    assert_eq!(core.plugins()[0].icon_path.as_deref(), Some(installed.as_str()));
    core.remove_plugin(ID.into());
    assert!(!std::path::Path::new(&installed).exists());
}

#[test]
fn a_refresh_makes_rows_of_its_own_and_a_later_one_may_drop_them() {
    let dir = tempfile::tempdir().unwrap();
    let config = || CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let bundle = |version: &str, items: &str| {
        let manifest = format!(r#"{{"id":"{ID}","name":"Lists","version":"{version}","kinds":["content"],"fetch_hosts":[],"rows":[{{"id":"new","title":"New on Lists"}}]}}"#);
        signed(dir.path(), &manifest, &module(&manifest, items, "[]")).to_string_lossy().into_owned()
    };
    let row = |core: &Core, id: &str| core.snapshot().rows.into_iter().find(|r| r.id == format!("plugin:{ID}:{id}"));
    let listed = |core: &Core| core.home_rows().into_iter().filter(|r| r.id.starts_with("plugin:")).map(|r| (r.id.rsplit_once(':').unwrap().1.to_string(), r.title, r.count)).collect::<Vec<_>>();

    let core = Core::open(config(), Arc::new(Recorder::default())).unwrap();
    let first = r#"[{"id":"list:7","kind":"row","title":"Noir","row_style":"poster"},
        {"id":"new","kind":"row","title":"Fresh this week"},
        {"id":"empty","kind":"row","title":"Nothing in it"},
        {"id":"a","title":"Laura","row":"list:7","action":{"view":"x://a"}},
        {"id":"b","title":"Gilda","row":"new","action":{"view":"x://b"}},
        {"id":"c","title":"Lost","row":"gone","action":{"view":"x://c"}}]"#;
    let installed = core.install_plugin(bundle("1", first), false).unwrap();
    assert!(!installed.refreshing);
    core.set_plugin_enabled(ID.into(), true);
    wait_for("the row of its own", || row(&core, "list:7").is_some());
    // While a refresh waits or runs the plugin says so, and it has a time once none does.
    wait_for("the refresh to end", || !core.plugins()[0].refreshing);
    assert!(core.plugins()[0].last_refresh_ms.is_some());

    // A row made at the refresh is a row like any other, drawn as it asked.
    let noir = row(&core, "list:7").unwrap();
    assert_eq!((noir.title.as_str(), format!("{:?}", noir.kind), noir.tiles.len()), ("Noir", "Poster".to_string(), 1));
    // A row of the manifest takes the title the refresh gave it and keeps its own style.
    let new = row(&core, "new").unwrap();
    assert_eq!((new.title.as_str(), format!("{:?}", new.kind)), ("Fresh this week", "Landscape".to_string()));
    // The manifest's rows come first, then the refresh's in the order it published them. One
    // with nothing in it is listed and not drawn.
    let entry = |id: &str, title: &str, count: u32| (id.to_string(), title.to_string(), count);
    assert_eq!(listed(&core), [entry("new", "Fresh this week", 1), entry("7", "Noir", 1), entry("empty", "Nothing in it", 0)]);
    assert!(row(&core, "empty").is_none() && row(&core, "gone").is_none());
    assert!(core.plugin_log(ID.into()).iter().any(|line| line.contains("1 items name a row") && line.contains("\"gone\"")), "{:?}", core.plugin_log(ID.into()));

    // The person hides it as they hide any row, and it stays hidden.
    core.command(lounge_core::LayoutCommand::HideRow { row_id: format!("plugin:{ID}:list:7") });
    wait_for("the row to be hidden", || row(&core, "list:7").is_none());

    // A new start has the rows before the plugin has refreshed again.
    drop(core);
    let core = Core::open(config(), Arc::new(Recorder::default())).unwrap();
    assert_eq!(listed(&core), [entry("new", "Fresh this week", 1), entry("7", "Noir", 1), entry("empty", "Nothing in it", 0)]);
    assert!(core.home_rows().iter().any(|r| r.id == format!("plugin:{ID}:list:7") && !r.shown));

    // The next version publishes none: its own rows go and the manifest's has its title back.
    let updated = core.install_plugin(bundle("2", r#"[{"id":"b","title":"Gilda","row":"new","action":{"view":"x://b"}},{"id":"a","title":"Laura","row":"list:7","action":{"view":"x://a"}}]"#), false).unwrap();
    assert!(updated.refreshing);
    wait_for("the rows to go", || listed(&core) == [entry("new", "New on Lists", 1)]);
    assert_eq!(row(&core, "new").unwrap().title, "New on Lists");

    // Turned off, nothing of its rows is kept for the next time it is on.
    core.install_plugin(bundle("3", first), false).unwrap();
    wait_for("the rows to come back", || listed(&core).len() == 3);
    core.set_plugin_enabled(ID.into(), false);
    assert!(listed(&core).is_empty());
    let kept: Option<String> = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap().query_row("SELECT value FROM meta WHERE key = ?1", [format!("rows:{ID}")], |r| r.get(0)).ok();
    assert_eq!(kept.as_deref(), Some("[]"));
}

#[test]
fn a_choice_keeps_one_of_its_options_and_a_number_stays_within_its_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let manifest = format!(
        r#"{{"id":"{ID}","name":"Weather","version":"1","fetch_hosts":[],"settings":[
            {{"key":"units","label":"Units","kind":"choice","default":"c","options":[{{"value":"c","label":"Celsius"}},{{"value":"f","label":"Fahrenheit"}}]}},
            {{"key":"days","label":"Days ahead","kind":"number","min":1,"max":14,"default":"7"}}]}}"#
    );
    core.install_plugin(signed(dir.path(), &manifest, &module(&manifest, "[]", "[]")).to_string_lossy().into_owned(), false).unwrap();
    let setting = |key: &str| core.plugins()[0].settings.iter().find(|s| s.key == key).unwrap().clone();

    // The screens are told what a choice offers and where a number's bounds lie.
    let units = setting("units");
    assert_eq!((units.kind.as_str(), units.value.as_deref(), units.default_value.as_deref()), ("choice", None, Some("c")));
    assert_eq!(units.options.iter().map(|o| (o.value.as_str(), o.label.as_str())).collect::<Vec<_>>(), [("c", "Celsius"), ("f", "Fahrenheit")]);
    assert_eq!((setting("days").min, setting("days").max), (Some(1.0), Some(14.0)));

    core.set_plugin_setting(ID.into(), "units".into(), Some("f".into())).unwrap();
    assert_eq!(setting("units").value.as_deref(), Some("f"));
    // What is not one of the options is left unsaved and said, and what was chosen stays.
    assert!(core.set_plugin_setting(ID.into(), "units".into(), Some("kelvin".into())).unwrap_err().to_string().contains("can't take that value"));
    assert_eq!(setting("units").value.as_deref(), Some("f"));
    core.set_plugin_setting(ID.into(), "units".into(), None).unwrap();
    assert_eq!(setting("units").value, None);

    for (typed, kept) in [("10", "10"), ("99", "14"), ("0", "1"), ("soon", "1"), ("7.0", "7")] {
        // A number that is none at all is the one thing the setting does not take.
        assert_eq!(core.set_plugin_setting(ID.into(), "days".into(), Some(typed.into())).is_ok(), typed != "soon", "{typed}");
        assert_eq!(setting("days").value.as_deref(), Some(kept), "{typed}");
    }

    // A sound value that the TV cannot keep is said too, and what was chosen stays.
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db.execute_batch("CREATE TRIGGER full BEFORE INSERT ON plugin_settings BEGIN SELECT RAISE(FAIL, 'full'); END;").unwrap();
    let not_kept = core.set_plugin_setting(ID.into(), "units".into(), Some("c".into())).unwrap_err().to_string();
    assert!(not_kept.contains("The TV couldn't save that. Check it has free space, then try again."), "{not_kept}");
    assert_eq!(setting("units").value, None);
    db.execute_batch("DROP TRIGGER full").unwrap();

    // An update that drops an option or tightens a bound leaves no value on show that it would not keep.
    core.set_plugin_setting(ID.into(), "units".into(), Some("f".into())).unwrap();
    let narrower = manifest.replace(r#""version":"1""#, r#""version":"2""#).replace(r#"{"value":"f","label":"Fahrenheit"}"#, r#"{"value":"k","label":"Kelvin"}"#).replace(r#""max":14"#, r#""max":5"#).replace(r#""default":"7""#, r#""default":"3""#);
    core.install_plugin(signed(dir.path(), &narrower, &module(&narrower, "[]", "[]")).to_string_lossy().into_owned(), false).unwrap();
    assert_eq!((setting("units").value, setting("days").value.as_deref()), (None, Some("5")));
}

/// What `told_module` is given in place of an answer for a plugin that spins a long while first.
const SLOW_TO_HEAR: &str = r#"{"ok":"slow"}"#;

/// A module that publishes `items` and answers `lg_told` with `told`.
fn told_module(manifest: &str, items: &str, told: &str) -> Vec<u8> {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    let (m, i) = (format!(r#"{{"ok":{manifest}}}"#), format!(r#"{{"ok":{items}}}"#));
    let (mo, io, to) = (65536, 65536 + m.len() + 16, 65536 + m.len() + i.len() + 32);
    wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const {mo}) "{me}")
          (data (i32.const {io}) "{ie}")
          (data (i32.const {to}) "{te}")
          (func (export "lg_alloc") (param $len i32) (result i32)
            (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const {mo}) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const {io}) (i64.const 32)) (i64.const {il})))
          (func (export "lg_told") (param i32 i32) (result i64)
            (local $n i64)
            (if (i32.const {slow})
              (then (loop $spin
                (local.set $n (i64.add (local.get $n) (i64.const 1)))
                (br_if $spin (i64.lt_u (local.get $n) (i64.const 4000000000))))))
            (i64.or (i64.shl (i64.const {to}) (i64.const 32)) (i64.const {tl}))))"#,
        slow = (told == SLOW_TO_HEAR) as i32,
        me = esc(&m),
        ie = esc(&i),
        te = esc(told),
        ml = m.len(),
        il = i.len(),
        tl = told.len(),
    ))
    .unwrap()
}

#[test]
fn a_plugin_that_asks_is_told_what_the_person_did_to_its_own_items() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let episode = |id: &str, season: u8, episode: u8| {
        format!(r#"{{"id":"{id}","kind":"resume","title":"The Bear","season":"{season}","episode":"{episode}","position_ms":600000,"duration_ms":1800000,"last_used_ms":{},"action":{{"view":"x://{id}"}}}}"#, now() - 60_000)
    };
    let film = r#"{"id":"film","title":"Laura","row":"films","action":{"view":"x://2"}}"#;
    let manifest = |id: &str, told: bool| format!(r#"{{"id":"{id}","name":"Tracker","version":"1","kinds":["content"],"fetch_hosts":[],"told":{told},"rows":[{{"id":"films","title":"Films on Tracker"}}]}}"#);
    let install = |id: &str, told: bool, wasm: &dyn Fn(&str) -> Vec<u8>| {
        core.install_plugin(signed(dir.path(), &manifest(id, told), &wasm(&manifest(id, told))).to_string_lossy().into_owned(), false).unwrap();
        core.set_plugin_enabled(id.into(), true);
    };
    let (takes, refuses, unasked, deaf) = ("tv.lounge.takes", "tv.lounge.refuses", "tv.lounge.unasked", "tv.lounge.deaf");
    let its_own = format!("[{},{film}]", episode("ep:1", 1, 3));
    // Another source's entries for the same show: the same episode, a later one, and a film of that name.
    let others = format!(r#"[{},{},{{"id":"movie","kind":"resume","title":"the bear","position_ms":1,"duration_ms":9,"action":{{"view":"x://m"}}}},{film}]"#, episode("ep:9", 1, 3), episode("ep:10", 2, 5));
    install(takes, true, &|m| told_module(m, &its_own, r#"{"ok":null}"#));
    install(refuses, true, &|m| told_module(m, &others, r#"{"err":"The service at http://tracker.example/sync?token=abc didn't take it."}"#));
    // One whose manifest does not ask, though its module could hear, and one that asks with nothing to hear with.
    install(unasked, false, &|m| told_module(m, &its_own, r#"{"ok":null}"#));
    install(deaf, true, &|m| module(m, &its_own, "[]"));
    wait_for("their rows", || core.snapshot().rows.iter().filter(|r| r.title == "Films on Tracker").count() == 4);
    assert!(core.plugins().iter().all(|p| p.told == (p.id != unasked)));
    let told = |id: &str| core.plugin_log(id.into()).into_iter().filter(|line| line.contains("told: ")).map(|line| line.split_once("told: ").unwrap().1.to_string()).collect::<Vec<_>>();
    let command = |cmd: lounge_core::LayoutCommand, heard: &dyn Fn() -> bool| {
        core.command(cmd);
        wait_for("word of it", heard);
    };
    let home = |plugin: &str, item: &str| format!("plugin:{plugin}:{item}");

    // The mark takes the title out of Continue watching wherever it comes from. Word of it goes
    // to the plugin whose tile it was, and to another only for the very same episode.
    command(lounge_core::LayoutCommand::MarkWatched { id: home(takes, "ep:1") }, &|| !told(takes).is_empty() && !told(refuses).is_empty());
    assert_eq!(told(takes), ["ep:1 watched"]);
    // A plugin whose service refuses says so in its log, with no address left whole.
    assert_eq!(told(refuses), ["ep:9 watched, and passing it on failed: The service at http://tracker.example/sync didn't take it."]);

    command(lounge_core::LayoutCommand::HideItem { id: home(takes, "film") }, &|| told(takes).len() == 2);
    command(lounge_core::LayoutCommand::UnhideItem { id: home(takes, "film") }, &|| told(takes).len() == 3);
    command(lounge_core::LayoutCommand::UnmarkWatched { id: home(takes, "ep:1") }, &|| told(takes).len() == 4 && told(refuses).len() == 2);
    assert_eq!(told(takes)[1..], ["film hidden", "film shown", "ep:1 unwatched"]);

    // Nothing is told of what changed nothing, of an app's tile, of something never published, or of a row.
    for cmd in [
        lounge_core::LayoutCommand::UnhideItem { id: home(takes, "film") },
        lounge_core::LayoutCommand::UnmarkWatched { id: home(takes, "ep:1") },
        lounge_core::LayoutCommand::HideItem { id: "app:tv.example".into() },
        lounge_core::LayoutCommand::HideItem { id: home(takes, "never") },
        lounge_core::LayoutCommand::HideItem { id: home(takes, "") },
        lounge_core::LayoutCommand::HideItem { id: home(takes, "films") },
    ] {
        core.command(cmd);
    }
    // A plugin turned off hears nothing, while one still on does.
    core.set_plugin_enabled(takes.into(), false);
    core.command(lounge_core::LayoutCommand::HideItem { id: home(takes, "film") });
    command(lounge_core::LayoutCommand::HideItem { id: home(refuses, "film") }, &|| told(refuses).len() == 3);
    assert_eq!(told(takes).len(), 4, "{:?}", told(takes));
    assert_eq!(told(refuses)[1..].iter().map(|line| line.split(',').next().unwrap()).collect::<Vec<_>>(), ["ep:9 unwatched", "film hidden"]);
    // Neither the one that did not ask nor the one with nothing to hear with has a line for it.
    assert!(told(unasked).is_empty() && told(deaf).is_empty());
}

#[test]
fn a_plugin_slow_to_take_word_holds_up_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    let items = r#"[{"id":"film","title":"Laura","row":"films","action":{"view":"x://2"}},{"id":"other","title":"Gilda","row":"films","action":{"view":"x://3"}}]"#;
    let (slow, quick) = ("tv.lounge.slow", "tv.lounge.quick");
    for (id, answer) in [(slow, SLOW_TO_HEAR), (quick, r#"{"ok":null}"#)] {
        let manifest = format!(r#"{{"id":"{id}","name":"Tracker","version":"1","kinds":["content"],"fetch_hosts":[],"told":true,"rows":[{{"id":"films","title":"Films on Tracker"}}]}}"#);
        core.install_plugin(signed(dir.path(), &manifest, &told_module(&manifest, items, answer)).to_string_lossy().into_owned(), false).unwrap();
        core.set_plugin_enabled(id.into(), true);
    }
    wait_for("their rows", || core.snapshot().rows.iter().filter(|r| r.title == "Films on Tracker").count() == 2);
    let told = |id: &str| core.plugin_log(id.into()).into_iter().filter(|line| line.contains("told: ")).count();

    // The slow one is told first and is still at it when the quick one has heard twice.
    let started = Instant::now();
    core.command(lounge_core::LayoutCommand::HideItem { id: format!("plugin:{slow}:film") });
    core.command(lounge_core::LayoutCommand::HideItem { id: format!("plugin:{quick}:film") });
    wait_for("word to the quick one", || told(quick) == 1);
    core.command(lounge_core::LayoutCommand::HideItem { id: format!("plugin:{quick}:other") });
    wait_for("more word to the quick one", || told(quick) == 2);
    assert!(started.elapsed() < Duration::from_secs(6), "{:?}", started.elapsed());
    assert_eq!(told(slow), 0);
}

#[test]
fn a_picture_the_bundle_carries_is_shown_with_no_address_to_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        data_dir: dir.path().join("data").to_string_lossy().into_owned(),
        cache_dir: dir.path().join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::A,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    };
    let core = Core::open(config, Arc::new(Recorder::default())).unwrap();
    // A small picture of one colour, as a PNG file.
    let png = |shade: u8| {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(64, 64, image::Rgba([shade, 120, 40, 255])).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        bytes
    };
    let hash = |bytes: &[u8]| {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(bytes))
    };
    let items = r#"[{"id":"today","title":"5° today","row":"sky","logo":"asset:sun.png"},
        {"id":"later","title":"3° later","row":"sky","logo":"asset:cloud.png"}]"#;
    let install = |version: &str, sun: &[u8]| {
        let manifest = format!(
            r#"{{"id":"{ID}","name":"Sky","version":"{version}","kinds":["content"],"fetch_hosts":[],"rows":[{{"id":"sky","title":"Sky","style":"compact"}}],"assets":{{"sun.png":"{}"}}}}"#,
            hash(sun)
        );
        let wasm = module(&manifest, items, "[]");
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(&[7; 32]);
        let sig = key.sign(&lounge_plugins::bundle::Bundle::signed_bytes(manifest.as_bytes(), &wasm));
        let path = dir.path().join("sky.lgp");
        lounge_plugins::bundle::Bundle::write_with(&path, manifest.as_bytes(), &wasm, &[("sun.png".to_string(), sun.to_vec())], &key.verifying_key().to_bytes(), &sig.to_bytes()).unwrap();
        core.install_plugin(path.to_string_lossy().into_owned(), false).unwrap();
    };
    let carried = dir.path().join("data").join("plugins").join(ID).join("assets");
    let kept = || std::fs::read_dir(&carried).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let tiles = || core.snapshot().rows.into_iter().find(|r| r.title == "Sky").map(|r| r.tiles).unwrap_or_default();

    install("1", &png(200));
    assert_eq!(kept(), [hash(&png(200))]);
    core.set_plugin_enabled(ID.into(), true);
    // The picture the bundle carries is drawn, and one it does not carry is a tile without one.
    wait_for("the picture", || tiles().iter().any(|t| t.icon_path.is_some()));
    let shown = tiles();
    assert!(shown.iter().any(|t| t.title == "5° today" && t.icon_path.is_some()) && shown.iter().any(|t| t.title == "3° later" && t.icon_path.is_none()), "{shown:?}");

    let log = core.plugin_log(ID.into());
    assert!(log.iter().any(|line| line.contains("1 pictures named with asset: are not among those the bundle carries")), "{log:?}");

    // An update with another picture under the same name shows the new one. The one before
    // stays for the tiles that still name it, and goes at the update after.
    let icon_of = || tiles().into_iter().find(|t| t.title == "5° today").and_then(|t| t.icon_path);
    let first = icon_of();
    install("2", &png(10));
    let mut both = kept();
    both.sort();
    let mut expected = [hash(&png(200)), hash(&png(10))];
    expected.sort();
    assert_eq!(both, expected);
    wait_for("the new picture", || icon_of().is_some_and(|icon| Some(&icon) != first.as_ref()));
    install("3", &png(10));
    assert_eq!(kept(), [hash(&png(10))]);
}

#[test]
fn a_live_picture_is_fetched_with_the_headers_its_action_gave() {
    // The camera gives a picture only to a request that carries the right key for it.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
            let asked = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            let key = if asked.starts_with("get /door.jpg") { "authorization: bearer door" } else { "x-key: yard" };
            let keyed = asked.contains(key) && asked.contains(&format!("host: 127.0.0.1:{port}"));
            let reply = if keyed { "HTTP/1.1 200 OK\r\ncontent-length: 7\r\nconnection: close\r\n\r\npicture" } else { "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n" };
            let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let id = "tv.lounge.testcameras";
    let (door, yard) = (format!("http://127.0.0.1:{port}/door.jpg"), format!("http://127.0.0.1:{port}/yard.jpg"));
    let manifest = format!(r#"{{"id":"{id}","name":"Cameras","version":"1","kinds":["content"],"fetch_hosts":["127.0.0.1"],"rows":[{{"id":"r","title":"Cameras"}}]}}"#);
    let items = format!(
        r#"[{{"id":"door","title":"Door","row":"r","action":{{"resolve":"door"}}}},
        {{"id":"yard","title":"Yard","row":"r","action":{{"live":"{yard}","headers":{{"X-Key":"yard"}}}}}}]"#
    );
    // A header that says where the request goes is the TV's own, and is left out.
    let opened = format!(r#"{{"ok":{{"live":"{door}","title":"Door","headers":{{"Authorization":"Bearer door","Host":"elsewhere"}}}}}}"#);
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
    let platform = Arc::new(Recorder::default());
    let core = Core::open(config, platform.clone()).unwrap();
    core.install_plugin(resolving(dir.path(), &manifest, &items, "[]", &opened).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(id.into(), true);
    wait_for("the cameras", || core.snapshot().rows.iter().any(|r| r.tiles.len() == 2));

    // The picture a tile names outright comes with the headers the tile gave.
    assert_eq!(core.plugin_picture(id.into(), yard.clone()).unwrap(), b"picture");
    // One a press opens has its headers from the action the plugin answered with.
    assert!(core.plugin_picture(id.into(), door.clone()).is_err());
    core.perform(format!("open:plugin:{id}:door")).unwrap();
    assert_eq!(platform.calls.lock().as_slice(), [format!("control live:{id}\nDoor\n{door}")]);
    assert_eq!(core.plugin_picture(id.into(), door.clone()).unwrap(), b"picture");
    // Asking for the address anew keeps the headers of the new answer.
    assert_eq!(core.plugin_live(id.into(), door.clone()).unwrap(), door);
    assert_eq!(core.plugin_picture(id.into(), door).unwrap(), b"picture");
}

const STUCK_ID: &str = "tv.lounge.stuck";

/// Turns on a plugin with one tile whose presses and searches never come to an end by themselves.
fn add_stuck_plugin(core: &Core, dir: &std::path::Path) {
    let manifest = format!(r#"{{"id":"{STUCK_ID}","name":"Stuck","version":"1","kinds":["content","search"],"fetch_hosts":[],"rows":[{{"id":"r","title":"Films on Stuck"}}]}}"#);
    let (m, i) = (format!(r#"{{"ok":{manifest}}}"#), r#"{"ok":[{"id":"p1","title":"A film","row":"r","action":{"resolve":"p1"}}]}"#);
    let esc = |s: &str| s.replace('"', "\\\"");
    let wasm = wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const 65536) "{}")
          (data (i32.const 70000) "{}")
          (func (export "lg_alloc") (param $len i32) (result i32) (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 65536) (i64.const 32)) (i64.const {})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const 70000) (i64.const 32)) (i64.const {})))
          (func (export "lg_resolve") (param i32 i32) (result i64) (loop $spin (br $spin)) (unreachable))
          (func (export "lg_search") (param i32 i32) (result i64) (loop $spin (br $spin)) (unreachable)))"#,
        esc(&m), esc(i), m.len(), i.len()
    ))
    .unwrap();
    core.install_plugin(signed(dir, &manifest, &wasm).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(STUCK_ID.into(), true);
    wait_for("the stuck plugin's tile", || core.snapshot().rows.iter().any(|r| r.title == "Films on Stuck"));
}

#[test]
fn a_press_does_not_wait_for_another_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = lamp_core(dir.path());
    add_stuck_plugin(&core, dir.path());
    for _ in 0..2 {
        let core = Arc::clone(&core);
        std::thread::spawn(move || core.perform(format!("open:plugin:{STUCK_ID}:p1")));
    }
    std::thread::sleep(Duration::from_millis(300));
    let pressed = Instant::now();
    core.perform(format!("open:plugin:{LAMP_ID}:lamp")).unwrap();
    assert!(pressed.elapsed() < Duration::from_secs(3), "the lamp took {:?}", pressed.elapsed());
}

#[derive(Default)]
struct Batches(Mutex<Vec<(Duration, Vec<String>)>>, Mutex<Option<Instant>>);

impl lounge_core::SearchListener for Batches {
    fn on_found(&self, rows: Vec<lounge_core::Row>) {
        let began = self.1.lock().unwrap();
        self.0.lock().push((began.elapsed(), rows.into_iter().map(|r| r.title).collect()));
    }
}

#[test]
fn a_search_shows_what_is_found_while_a_slow_plugin_is_still_looking() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = slow_core(dir.path());
    add_stuck_plugin(&core, dir.path());
    let seen = Arc::new(Batches::default());
    *seen.1.lock() = Some(Instant::now());
    let searching = {
        let (core, seen) = (Arc::clone(&core), seen.clone());
        std::thread::spawn(move || core.search_plugins_as_found("go".into(), seen))
    };
    wait_for("the quick plugin's row", || !seen.0.lock().is_empty());
    let (after, rows) = seen.0.lock()[0].clone();
    assert!(after < Duration::from_secs(3), "{after:?}");
    assert_eq!(rows, ["Slow"]);
    assert!(!searching.is_finished(), "the stuck plugin is still being waited for");

    // One who can use only a whole answer goes without the plugin that is stuck, and leaves the
    // screen's search as it was.
    let asked = Instant::now();
    let rows = core.search_plugins("gone".into());
    assert!(asked.elapsed() < Duration::from_secs(9), "{:?}", asked.elapsed());
    assert_eq!(rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Slow"]);
    assert!(!searching.is_finished(), "a question's search ended the screen's");

    // The screen's next search ends the one before it.
    let next = Arc::new(Batches::default());
    *next.1.lock() = Some(Instant::now());
    let asked = Instant::now();
    let after = {
        let (core, next) = (Arc::clone(&core), next.clone());
        std::thread::spawn(move || core.search_plugins_as_found("good".into(), next))
    };
    searching.join().unwrap();
    assert!(asked.elapsed() < Duration::from_secs(3), "{:?}", asked.elapsed());
    assert_eq!(seen.0.lock().len(), 1);
    wait_for("the next search's row", || !next.0.lock().is_empty());
    assert!(!after.is_finished());
}

/// A server that answers each request once the test lets it go, and says which search asked.
fn held_server() -> (u16, crossbeam_channel::Receiver<(String, std::net::TcpStream)>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (asked, requests) = crossbeam_channel::unbounded();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
            let path = String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1).unwrap_or_default().to_string();
            let _ = asked.send((path, s));
        }
    });
    (port, requests)
}

fn let_go(mut request: std::net::TcpStream) {
    std::io::Write::write_all(&mut request, b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").unwrap();
}

#[test]
fn a_question_and_the_search_screen_each_get_their_answer_from_one_plugin() {
    let (port, requests) = held_server();
    let dir = tempfile::tempdir().unwrap();
    let id = "tv.lounge.testfetches";
    let manifest = format!(r#"{{"ok":{{"id":"{id}","name":"Library","version":"1","kinds":["search"],"fetch_hosts":["127.0.0.1"]}}}}"#);
    let found = r#"{"ok":[{"id":"f1","title":"Found","action":{"play":"http://library/f1"}}]}"#;
    let request = format!(r#"{{"method":"GET","url":"http://127.0.0.1:{port}/looks","headers":{{}}}}"#);
    let esc = |s: &str| s.replace('"', "\\\"");
    // The search asks its server before it answers.
    let wasm = wat::parse_str(format!(
        r#"(module
          (import "lounge" "fetch" (func $fetch (param i32 i32) (result i64)))
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 100000))
          (data (i32.const 65536) "{}")
          (data (i32.const 70000) "{}")
          (data (i32.const 75000) "{}")
          (func (export "lg_alloc") (param $len i32) (result i32) (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 65536) (i64.const 32)) (i64.const {})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0))
          (func (export "lg_search") (param i32 i32) (result i64)
            (drop (call $fetch (i32.const 75000) (i32.const {})))
            (i64.or (i64.shl (i64.const 70000) (i64.const 32)) (i64.const {}))))"#,
        esc(&manifest), esc(found), esc(&request), manifest.len(), request.len(), found.len()
    ))
    .unwrap();
    let (core, _platform) = slow_core(dir.path());
    let bare = manifest.strip_prefix(r#"{"ok":"#).unwrap().strip_suffix('}').unwrap();
    core.install_plugin(signed(dir.path(), bare, &wasm).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(id.into(), true);

    let next_request = || requests.recv_timeout(Duration::from_secs(5)).expect("the plugin asked its server").1;
    let seen = Arc::new(Batches::default());
    *seen.1.lock() = Some(Instant::now());
    let screen = {
        let (core, seen) = (Arc::clone(&core), seen.clone());
        std::thread::spawn(move || core.search_plugins_as_found("go".into(), seen))
    };
    let for_screen = next_request();
    // A question is asked while the screen still waits, and is answered first.
    let question = {
        let core = Arc::clone(&core);
        std::thread::spawn(move || core.search_plugins("gone".into()))
    };
    let_go(next_request());
    let titles: Vec<String> = question.join().unwrap().into_iter().map(|r| r.title).collect();
    assert!(titles.contains(&"Library".to_string()), "{titles:?}");
    let_go(for_screen);
    screen.join().unwrap();
    let shown: Vec<String> = seen.0.lock().iter().flat_map(|(_, rows)| rows.clone()).collect();
    assert!(shown.contains(&"Library".to_string()), "the screen's search lost its answer: {shown:?}");
}

const SIGNED_ID: &str = "tv.lounge.testsignin";

/// A plugin that keeps a token. Without one its refresh asks for a sign-in. With one it asks
/// its server at `port`, writes the token again as a renewal would, and brings a tile.
fn sign_in_bundle(dir: &std::path::Path, port: u16) -> std::path::PathBuf {
    let manifest = format!(
        r#"{{"id":"{SIGNED_ID}","name":"Films","version":"1","kinds":["content"],"fetch_hosts":["127.0.0.1"],"rows":[{{"id":"r","title":"Films on Test"}}],"settings":[{{"key":"quality","label":"Quality"}}],"sign_in_keys":["token","servers"]}}"#
    );
    let m = format!(r#"{{"ok":{manifest}}}"#);
    let ask = r#"{"ask":{"say":"Sign in: on your phone open example.com/link and enter ABCD.","link":"https://example.com/link","code":"ABCD"}}"#;
    let items = r#"{"ok":[{"id":"f1","title":"A film","row":"r","action":{"play":"http://films/f1"}}]}"#;
    let request = format!(r#"{{"method":"GET","url":"http://127.0.0.1:{port}/films","headers":{{}}}}"#);
    let esc = |s: &str| s.replace('"', "\\\"");
    let wasm = wat::parse_str(format!(
        r#"(module
          (import "lounge" "kv_get" (func $kv_get (param i32 i32) (result i64)))
          (import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))
          (import "lounge" "fetch" (func $fetch (param i32 i32) (result i64)))
          (memory (export "memory") 4)
          (global $heap (mut i32) (i32.const 200000))
          (data (i32.const 60000) "token")
          (data (i32.const 60010) "renewed")
          (data (i32.const 65536) "{me}")
          (data (i32.const 70000) "{ae}")
          (data (i32.const 75000) "{ie}")
          (data (i32.const 80000) "{re}")
          (func (export "lg_alloc") (param $len i32) (result i32) (local $p i32)
            (local.set $p (global.get $heap))
            (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
            (local.get $p))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 65536) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64)
            (if (result i64) (i64.eqz (call $kv_get (i32.const 60000) (i32.const 5)))
              (then (i64.or (i64.shl (i64.const 70000) (i64.const 32)) (i64.const {al})))
              (else
                (drop (call $fetch (i32.const 80000) (i32.const {rl})))
                (call $kv_set (i32.const 60000) (i32.const 5) (i32.const 60010) (i32.const 7))
                (i64.or (i64.shl (i64.const 75000) (i64.const 32)) (i64.const {il}))))))"#,
        me = esc(&m),
        ae = esc(ask),
        ie = esc(items),
        re = esc(&request),
        ml = m.len(),
        al = ask.len(),
        il = items.len(),
        rl = request.len(),
    ))
    .unwrap();
    signed(dir, &manifest, &wasm)
}

#[test]
fn signing_out_forgets_the_sign_in_and_the_plugin_asks_again() {
    let (port, requests) = held_server();
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = slow_core(dir.path());
    core.install_plugin(sign_in_bundle(dir.path(), port).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(SIGNED_ID.into(), true);
    let page = || core.plugins().into_iter().find(|p| p.id == SIGNED_ID).unwrap();
    let tile = || core.snapshot().rows.iter().any(|r| r.title == "Films on Test");
    let db = rusqlite::Connection::open(dir.path().join("data").join("lounge.db")).unwrap();
    let keep = |key: &str, value: &str| db.execute("INSERT OR REPLACE INTO plugin_kv(plugin, key, value) VALUES (?1, ?2, ?3)", rusqlite::params![SIGNED_ID, key, value.as_bytes()]).unwrap();
    let kept = |key: &str| db.query_row("SELECT value FROM plugin_kv WHERE plugin = ?1 AND key = ?2", rusqlite::params![SIGNED_ID, key], |row| row.get::<_, Vec<u8>>(0)).ok().map(|value| String::from_utf8(value).unwrap());
    let next_request = || requests.recv_timeout(Duration::from_secs(10)).expect("the plugin asked its server").1;
    let stored = || db.query_row("SELECT COUNT(*) FROM items WHERE source = ?1", [format!("plugin:{SIGNED_ID}")], |row| row.get::<_, i64>(0)).unwrap();

    // With no one signed in it asks, and there is nothing to sign out of.
    wait_for("the sign-in step", || page().ask.is_some());
    assert!(!page().can_sign_out);
    core.set_plugin_setting(SIGNED_ID.into(), "quality".into(), Some("high".into())).unwrap();
    wait_for("the refresh a setting brings", || !page().refreshing);

    // What is left of a sign-in is not offered for signing out while the step shows, and is while the plugin is off.
    keep("servers", "den");
    assert!(page().ask.is_some() && !page().can_sign_out);
    core.set_plugin_enabled(SIGNED_ID.into(), false);
    assert!(page().can_sign_out);
    core.set_plugin_enabled(SIGNED_ID.into(), true);
    wait_for("the sign-in step again", || page().ask.is_some() && !page().refreshing);

    // Signed in, it shows its tile and can be signed out.
    keep("token", "first");
    keep("cache", "posters");
    core.refresh_plugin(SIGNED_ID.into());
    let_go(next_request());
    wait_for("the tile", tile);
    assert!(page().can_sign_out && page().ask.is_none());
    assert_eq!(kept("token").as_deref(), Some("renewed"));
    wait_for("the tile to be stored", || stored() == 1);

    // Signed out while a refresh is waiting on the server.
    core.refresh_plugin(SIGNED_ID.into());
    let in_flight = next_request();
    core.sign_out_plugin(SIGNED_ID.into()).unwrap();
    assert_eq!((kept("token"), kept("servers"), kept("cache").as_deref()), (None, None, Some("posters")));
    assert!(!page().can_sign_out);
    wait_for("the tile to leave the home", || !tile());
    // Nothing of it is stored for the next start either.
    assert_eq!(stored(), 0);
    // That refresh goes on to write its token and bring its tile. Neither is taken.
    let_go(in_flight);
    wait_for("the sign-in step after signing out", || page().ask.is_some() && !page().refreshing);
    assert_eq!((kept("token"), kept("servers"), kept("cache").as_deref()), (None, None, Some("posters")));
    assert!(!tile() && !page().can_sign_out && page().items == 0);
    assert!(requests.try_recv().is_err(), "the refresh after signing out had no token to ask with");
    // The refresh that was running is not written down as one that brought anything.
    let log = core.plugin_log(SIGNED_ID.into());
    let signed_out_at = log.iter().position(|line| line.contains("signed out")).unwrap();
    assert!(log[signed_out_at..].iter().all(|line| !line.contains("refreshed:")), "{log:?}");
    assert_eq!(stored(), 0);
    // What the person typed is as it was.
    assert_eq!(page().settings[0].value.as_deref(), Some("high"));
    assert!(core.plugin_log(SIGNED_ID.into()).iter().any(|line| line.contains("signed out")));

    // Signing in again works as the first time.
    keep("token", "second");
    core.refresh_plugin(SIGNED_ID.into());
    let_go(next_request());
    wait_for("the tile of the second sign-in", tile);
    assert_eq!(kept("token").as_deref(), Some("renewed"));
    assert!(page().can_sign_out);
    // It is stored again for the next start.
    wait_for("the tile to be stored again", || stored() == 1);
    // A token cleared by writing nothing under its key is no sign-in.
    keep("token", "");
    assert!(!page().can_sign_out);
    keep("token", "renewed");

    // Turned off, a plugin is signed out without a refresh.
    core.set_plugin_enabled(SIGNED_ID.into(), false);
    core.sign_out_plugin(SIGNED_ID.into()).unwrap();
    assert_eq!(kept("token"), None);
    assert!(!page().can_sign_out && !page().refreshing);

    // A plugin that names no keys has nothing to sign out of, and neither has one that is not there.
    core.install_plugin(bundle(dir.path()).to_string_lossy().into_owned(), false).unwrap();
    let refused = |id: &str| match core.sign_out_plugin(id.into()) {
        Err(lounge_core::CoreError::Plugin { detail }) => detail,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused(ID), "Test DVR keeps no sign-in on this TV.");
    assert_eq!(refused("tv.lounge.nowhere"), "That plugin isn't installed any more.");
}

#[test]
fn a_write_that_waits_for_a_sign_out_does_not_put_the_token_back() {
    let (port, requests) = held_server();
    let dir = tempfile::tempdir().unwrap();
    let (core, _platform) = slow_core(dir.path());
    core.install_plugin(sign_in_bundle(dir.path(), port).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(SIGNED_ID.into(), true);
    let page = || core.plugins().into_iter().find(|p| p.id == SIGNED_ID).unwrap();
    let tile = || core.snapshot().rows.iter().any(|r| r.title == "Films on Test");
    let path = dir.path().join("data").join("lounge.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    let kept = |key: &str| db.query_row("SELECT value FROM plugin_kv WHERE plugin = ?1 AND key = ?2", rusqlite::params![SIGNED_ID, key], |row| row.get::<_, Vec<u8>>(0)).ok();
    let next_request = || requests.recv_timeout(Duration::from_secs(10)).expect("the plugin asked its server").1;
    wait_for("the sign-in step", || page().ask.is_some() && !page().refreshing);
    db.execute("INSERT INTO plugin_kv(plugin, key, value) VALUES (?1, 'token', ?2)", rusqlite::params![SIGNED_ID, b"first".as_slice()]).unwrap();
    core.refresh_plugin(SIGNED_ID.into());
    let_go(next_request());
    wait_for("the tile", tile);

    // A refresh is waiting on the server when the person signs out, and the store is busy, so
    // the sign-out waits at its delete with the state held.
    core.refresh_plugin(SIGNED_ID.into());
    let in_flight = next_request();
    let busy = rusqlite::Connection::open(&path).unwrap();
    busy.execute_batch("BEGIN IMMEDIATE").unwrap();
    let signing_out = {
        let core = Arc::clone(&core);
        std::thread::spawn(move || core.sign_out_plugin(SIGNED_ID.into()))
    };
    std::thread::sleep(Duration::from_millis(300));
    // The refresh goes on to write its token, which waits for the state behind the sign-out.
    let_go(in_flight);
    std::thread::sleep(Duration::from_millis(500));
    busy.execute_batch("COMMIT").unwrap();
    signing_out.join().unwrap().unwrap();
    wait_for("the sign-in step after signing out", || page().ask.is_some() && !page().refreshing);
    assert_eq!(kept("token"), None);
    assert!(!tile() && !page().can_sign_out);
    assert!(requests.try_recv().is_err(), "the refresh after signing out had no token to ask with");
}

#[test]
fn a_plugin_reads_an_answer_larger_than_a_fetch_may_return_in_pieces() {
    use std::io::Write;
    // The server sends 24 MB and says once the last byte has been taken.
    const BODY: usize = 24 * 1024 * 1024;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sent, all_sent) = crossbeam_channel::unbounded();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut stream, &mut buf);
            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {BODY}\r\nconnection: close\r\n\r\n").as_bytes());
            let whole = stream.write_all(&vec![b'x'; BODY]).is_ok();
            let _ = sent.send(whole);
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let id = "tv.lounge.testpieces";
    let manifest = format!(r#"{{"id":"{id}","name":"Guide","version":"1","kinds":["content"],"fetch_hosts":["127.0.0.1"]}}"#);
    let m = format!(r#"{{"ok":{manifest}}}"#);
    let request = format!(r#"{{"url":"http://127.0.0.1:{port}/guide.xml","in_pieces":true}}"#);
    let esc = |s: &str| s.replace('"', "\\\"");
    // The refresh asks, takes pieces until one is not a piece, and logs that last answer.
    // Everything the TV hands it lands in one buffer.
    let wasm = wat::parse_str(format!(
        r#"(module
          (import "lounge" "fetch" (func $fetch (param i32 i32) (result i64)))
          (import "lounge" "setting" (func $setting (param i32 i32) (result i64)))
          (import "lounge" "log" (func $log (param i32 i32 i32)))
          (memory (export "memory") 8)
          (data (i32.const 1000) "{me}")
          (data (i32.const 3000) "{re}")
          (data (i32.const 4000) "$piece")
          (data (i32.const 4100) "{{\"ok\":[]}}")
          (func (export "lg_alloc") (param $len i32) (result i32) (i32.const 131072))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 1000) (i64.const 32)) (i64.const {ml})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (local $v i64)
            (drop (call $fetch (i32.const 3000) (i32.const {rl})))
            (loop $more
              (local.set $v (call $setting (i32.const 4000) (i32.const 6)))
              (br_if $more (i32.eq (i32.load8_u (i32.const 131072)) (i32.const 43))))
            (call $log (i32.const 1) (i32.const 131072) (i32.wrap_i64 (local.get $v)))
            (i64.or (i64.shl (i64.const 4100) (i64.const 32)) (i64.const 9))))"#,
        me = esc(&m),
        re = esc(&request),
        ml = m.len(),
        rl = request.len(),
    ))
    .unwrap();
    let (core, _platform) = slow_core(dir.path());
    core.install_plugin(signed(dir.path(), &manifest, &wasm).to_string_lossy().into_owned(), false).unwrap();
    core.set_plugin_enabled(id.into(), true);
    assert_eq!(all_sent.recv_timeout(Duration::from_secs(30)), Ok(true), "the plugin took the whole body");
    wait_for("the refresh to end", || core.plugin(id.into()).is_some_and(|p| p.last_refresh_ms.is_some() && !p.refreshing));
    let log = core.plugin_log(id.into());
    assert!(log.iter().any(|line| line.ends_with(" info: .")), "{log:?}");
}
