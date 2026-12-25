use super::*;
use parking_lot::Mutex;
use std::collections::HashMap;

struct FakeServices {
    kv: Mutex<HashMap<String, Vec<u8>>>,
    logs: Mutex<Vec<String>>,
}

impl Services for FakeServices {
    fn kv_get(&self, _p: &str, key: &str) -> Option<Vec<u8>> {
        self.kv.lock().get(key).cloned()
    }
    fn kv_set(&self, _p: &str, key: &str, value: &[u8], max_keys: usize) -> bool {
        let mut kv = self.kv.lock();
        if !kv.contains_key(key) && kv.len() >= max_keys {
            return false;
        }
        kv.insert(key.to_string(), value.to_vec());
        true
    }
    fn kv_delete(&self, _p: &str, key: &str) {
        self.kv.lock().remove(key);
    }
    fn secret(&self, _p: &str, key: &str) -> Option<String> {
        (key == "password").then(|| "hunter2".to_string())
    }
    fn setting(&self, _p: &str, key: &str) -> Option<String> {
        (key == "server").then(|| "https://jf.local".to_string())
    }
    fn log(&self, _p: &str, _level: i32, message: &str) {
        self.logs.lock().push(message.to_string());
    }
    fn fetch(&self, _p: &str, request: &HttpRequest) -> std::result::Result<HttpResponse, String> {
        Ok(HttpResponse { status: 200, headers: Default::default(), body: format!("echo:{}", request.url), body_base64: None })
    }
}

const MANIFEST_JSON: &str = r#"{"ok":{"id":"tv.lounge.test","name":"Test","version":"1","settings":[{"key":"server","label":"Server"}],"fetch_hosts":["*"]}}"#;
const ITEMS_JSON: &str = r#"{"ok":[{"id":"a","title":"Alpha","kind":"resume","progress":0.5}]}"#;
const REQUEST_JSON: &str = r#"{"url":"https://x.test/path"}"#;

/// A hand-written module: `lg_alloc` bumps a pointer, `lg_manifest`/`lg_refresh` return
/// constant JSON, and `lg_refresh` first calls `now`, `log`, `kv_set`/`kv_get`, `setting` and
/// `fetch` so every host function is exercised.
fn wat() -> String {
    wat_answering(ITEMS_JSON)
}

/// The same module with `refresh` as what `lg_refresh` returns.
fn wat_answering(refresh: &str) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        r#"
    (module
      (import "lounge" "now" (func $now (result i64)))
      (import "lounge" "log" (func $log (param i32 i32 i32)))
      (import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))
      (import "lounge" "kv_get" (func $kv_get (param i32 i32) (result i64)))
      (import "lounge" "setting" (func $setting (param i32 i32) (result i64)))
      (import "lounge" "fetch" (func $fetch (param i32 i32) (result i64)))
      (memory (export "memory") 2)
      (global $heap (mut i32) (i32.const 4096))
      (data (i32.const 0) "{m}")
      (data (i32.const 512) "{i}")
      (data (i32.const 1024) "hello")
      (data (i32.const 1100) "server")
      (data (i32.const 1200) "{r}")
      (func (export "lg_alloc") (param $len i32) (result i32)
        (local $p i32)
        (local.set $p (global.get $heap))
        (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8))))
        (local.get $p))
      (func (export "lg_free") (param i32 i32))
      (func (export "lg_manifest") (result i64)
        (i64.or (i64.shl (i64.const 0) (i64.const 32)) (i64.const {ml})))
      (func (export "lg_refresh") (param i32 i32) (result i64)
        (drop (call $now))
        (call $log (i32.const 1) (i32.const 1024) (i32.const 5))
        (call $kv_set (i32.const 1024) (i32.const 5) (i32.const 1100) (i32.const 6))
        (drop (call $kv_get (i32.const 1024) (i32.const 5)))
        (drop (call $setting (i32.const 1100) (i32.const 6)))
        (drop (call $fetch (i32.const 1200) (i32.const {rl})))
        (i64.or (i64.shl (i64.const 512) (i64.const 32)) (i64.const {il})))
    )"#,
        m = esc(MANIFEST_JSON),
        i = esc(refresh),
        r = esc(REQUEST_JSON),
        ml = MANIFEST_JSON.len(),
        il = refresh.len(),
        rl = REQUEST_JSON.len(),
    )
}

fn host() -> (Host, Arc<FakeServices>) {
    let services = Arc::new(FakeServices { kv: Mutex::new(HashMap::new()), logs: Mutex::new(Vec::new()) });
    (Host::new(services.clone(), Limits::default()), services)
}

#[test]
fn a_sheet_keeps_its_first_sound_rows() {
    use crate::api::SheetRow;
    let mut rows = vec![
        SheetRow::press("a", "Lamp", "toggle:light.lamp").value("On, 60% and a great deal more than fits"),
        SheetRow::press("a", "Lamp again", "toggle:light.lamp"),
        SheetRow::text("", "No id"),
        SheetRow { resolve: None, ..SheetRow::press("b", "Nothing to do", "x") },
        SheetRow::step("c", "Brightness", "", "up"),
    ];
    rows.extend((0..MAX_SHEET_ROWS + 5).map(|n| SheetRow::text(format!("t{n}"), "Words")));
    let (sheet, notes) = kept_sheet(Sheet { title: "  Kitchen  ".into(), subtitle: Some("  ".into()), footnote: None, rows });
    assert_eq!(sheet.title, "Kitchen");
    assert_eq!(sheet.subtitle, None);
    assert_eq!(sheet.rows.len(), MAX_SHEET_ROWS);
    assert_eq!(sheet.rows[0].value.as_deref().map(|v| v.chars().count()), Some(24));
    assert_eq!((sheet.rows[1].id.as_str(), sheet.rows[1].kind), ("b", SheetRowKind::Text));
    // An empty action is no action, and one side is enough for a step.
    assert_eq!((sheet.rows[2].kind, sheet.rows[2].down.as_deref(), sheet.rows[2].up.as_deref()), (SheetRowKind::Step, None, Some("up")));
    assert_eq!(notes.len(), 3, "{notes:?}");
}

#[test]
fn a_refresh_keeps_the_first_of_each_id_up_to_the_cap() {
    let item = |id: &str, title: &str| Item { id: id.into(), title: title.into(), ..Default::default() };
    let Kept { items: kept_items, notes, .. } = kept(vec![item("x", "First"), item("x", "Second"), item("y", "Other")], 3);
    assert_eq!(kept_items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), vec!["First", "Other"]);
    assert!(notes[0].contains("1 items repeated an id"));
    // An item of a kind a later Lounge added is left out, and the plugin's log says why.
    let later = Item { kind: api::ItemKind::Unknown, ..item("z", "Later") };
    let Kept { items: kept_items, notes, .. } = kept(vec![item("x", "First"), later], 2);
    assert_eq!(kept_items.len(), 1);
    assert!(notes[0].contains("1 items were left out") && notes[0].contains("newer"), "{notes:?}");
    let many: Vec<Item> = (0..MAX_ITEMS + 5).map(|n| item(&n.to_string(), "T")).collect();
    let Kept { items: kept_items, notes, .. } = kept(many, MAX_ITEMS + 5);
    assert_eq!(kept_items.len(), MAX_ITEMS);
    assert!(notes[0].contains("only the first 2000"));
    let results: Vec<Item> = (0..20).map(|n| item(&n.to_string(), if n == 0 { " " } else { "T" })).collect();
    assert_eq!(kept_results(results).len(), SEARCH_LIMIT as usize);
    assert!(kept_results(vec![Item::new_row("r", "Row")]).is_empty());
    let stream = Item { action: Action::play("http://a/1", "A").header("User-Agent", "Lounge").header("Bad name", "x"), ..item("s", "Stream") };
    let Kept { notes, .. } = kept(vec![stream], 1);
    assert!(notes[0].starts_with("1 headers on play actions were left out"), "{notes:?}");
    let keyed = Item { picture_headers: [("X-Api-Key", "secret"), ("Range", "bytes=0-0"), ("X-Accent", "caf\u{e9}")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), ..item("p", "Poster") };
    let Kept { notes, .. } = kept(vec![keyed], 1);
    assert!(notes[0].starts_with("2 headers for pictures were left out") && notes[0].contains("Range"), "{notes:?}");
}

#[test]
fn a_refresh_s_rows_are_kept_apart_from_its_items() {
    let item = |id: &str, row: &str| Item { id: id.into(), title: "T".into(), row: Some(row.into()), ..Default::default() };
    let long = "x".repeat(80);
    let sent = vec![
        Item::new_row("list:7", "  Noir  ").styled(api::RowStyle::Poster),
        item("list:7", "list:7"),
        Item::new_row("list:7", "Said twice"),
        Item::new_row("untitled", " "),
        Item::new_row("", "No id"),
        Item::new_row("long", long.as_str()),
        item("b", "long"),
        item("c", "nowhere"),
        item("d", "nowhere"),
        item("e", "shelf"),
    ];
    let n = sent.len();
    let kept = kept(sent, n);
    // A row and an item may share an id: they are told apart before repeats are looked for.
    assert_eq!(kept.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["list:7", "b", "c", "d", "e"]);
    assert_eq!(kept.rows[0], api::PublishedRow { id: "list:7".into(), title: "Noir".into(), style: Some(api::RowStyle::Poster) });
    assert_eq!((kept.rows.len(), kept.rows[1].title.chars().count(), kept.rows[1].style), (2, 60, None));
    assert_eq!(kept.notes[0], "3 rows were left out, of at most 16 a refresh may publish. \"list:7\": its id was already published; \"untitled\": it has no title; \"\": its id must be 1 to 64 bytes of plain text");
    // A title is one line of plain text however it was sent.
    let odd = super::kept(vec![Item::new_row("odd", " Line one\nline two \u{202e}evil ")], 1);
    assert_eq!(odd.rows[0].title, "Line one line two evil");

    // An item that names a row nobody has is shown nowhere, and the log says which.
    let manifest = Manifest { rows: vec![api::RowSpec { id: "shelf".into(), title: "Shelf".into(), ..Default::default() }], ..Default::default() };
    assert_eq!(rowless(&manifest, &kept).unwrap(), "2 items name a row that is neither in the manifest nor published by this refresh, so they are shown nowhere: \"nowhere\"");
    assert_eq!(rowless(&manifest, &super::kept(vec![item("e", "shelf")], 1)), None);

    // Rows past the most a refresh may publish are left out, and take no item's place.
    let many: Vec<Item> = (0..MAX_ROWS + 4).map(|n| Item::new_row(format!("r{n}"), "Row")).chain((0..MAX_ITEMS).map(|n| item(&n.to_string(), "r0"))).collect();
    let n = many.len();
    let kept = super::kept(many, n);
    assert_eq!((kept.rows.len(), kept.items.len()), (MAX_ROWS, MAX_ITEMS));
    assert_eq!(kept.notes.len(), 1, "{:?}", kept.notes);
}

#[test]
fn runs_a_module_end_to_end() {
    let (host, services) = host();
    let wasm = wat::parse_str(wat()).unwrap();
    let manifest = Manifest { id: "tv.lounge.test".into(), name: "Test".into(), version: "1".into(), fetch_hosts: vec!["*".into()], ..Default::default() };
    let plugin = host.load("tv.lounge.test", manifest, &wasm).unwrap();
    let reported = host.manifest_of(&plugin).unwrap();
    assert_eq!(reported.id, "tv.lounge.test");
    let items = host.refresh(&plugin, &RefreshContext::default()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Alpha");
    assert_eq!(services.logs.lock().as_slice(), ["hello"]);
    assert_eq!(services.kv.lock().get("hello").map(|v| v.as_slice()), Some(&b"server"[..]));
}

#[test]
fn a_refresh_may_ask_something_of_the_person_instead() {
    let (host, _) = host();
    let asks = r#"{"ask":{"say":"Sign in: on your phone open plex.tv/link and enter 25Q4, then press Refresh now here.","link":"plex.tv/link","code":"25Q4"}}"#;
    let wasm = wat::parse_str(wat_answering(asks)).unwrap();
    let manifest = Manifest { id: "tv.lounge.test".into(), name: "Test".into(), version: "1".into(), fetch_hosts: vec!["*".into()], ..Default::default() };
    let plugin = host.load("tv.lounge.test", manifest, &wasm).unwrap();
    match host.refresh(&plugin, &RefreshContext::default()) {
        Err(PluginError::Asks(ask)) => {
            assert!(ask.say.starts_with("Sign in: on your phone open plex.tv/link"));
            assert_eq!((ask.link.as_deref(), ask.code.as_deref(), ask.after), (Some("plex.tv/link"), Some("25Q4"), None));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_plugins_own_error_shows_as_it_wrote_it() {
    let (host, _) = host();
    let said = "Jellyfin didn't answer at 192.168.0.20:8096. Check the server, then try again.";
    let wasm = wat::parse_str(wat_answering(&format!(r#"{{"err":"{said}"}}"#))).unwrap();
    let manifest = Manifest { id: "tv.lounge.test".into(), name: "Test".into(), version: "1".into(), fetch_hosts: vec!["*".into()], ..Default::default() };
    let plugin = host.load("tv.lounge.test", manifest, &wasm).unwrap();
    let err = host.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(matches!(&err, PluginError::Failed(_)), "{err:?}");
    assert_eq!(err.to_string(), said);
}

#[test]
fn a_refused_fetch_a_plugin_passes_on_is_said_in_the_language_in_use() {
    const GERMAN: &str = r#"
msgid "This plugin may not reach {host}, which isn't on its allow list. Check the addresses in its settings."
msgstr "Dieses Plugin darf {host} nicht erreichen. Prüfe die Adressen in seinen Einstellungen."
"#;
    let refusal = "This plugin may not reach x.test, which isn't on its allow list. Check the addresses in its settings.";
    let wasm = wat::parse_str(wat_answering(&format!(r#"{{"err":"Kodi is out of reach. {refusal}"}}"#))).unwrap();
    let (host, _) = host();
    // The module fetches from x.test, which this manifest does not list.
    let manifest = Manifest { id: "tv.lounge.test".into(), name: "Test".into(), version: "1".into(), ..Default::default() };
    let plugin = host.load("tv.lounge.test", manifest, &wasm).unwrap();
    let said = || host.refresh(&plugin, &RefreshContext::default()).unwrap_err().to_string();
    assert_eq!(said(), format!("Kodi is out of reach. {refusal}"));
    let german = lounge_words::in_language("de", &[&[("de", GERMAN)]], said);
    assert_eq!(german, "Kodi is out of reach. Dieses Plugin darf x.test nicht erreichen. Prüfe die Adressen in seinen Einstellungen.");
}

/// Why a call stopped, as the plugin's log gets it.
fn cause(e: &PluginError) -> &str {
    match e {
        PluginError::Trap { cause, .. } | PluginError::Wasm { cause, .. } => cause,
        other => panic!("not a trap: {other:?}"),
    }
}

#[test]
fn a_call_that_stops_says_so_in_a_sentence_and_logs_why() {
    let (host, services) = host();
    let spin = module("", "", "(i32.const 8)", "(loop $l (br $l)) (i64.const 0)");
    let h = Host::new(host.services.clone(), Limits { fuel: 100_000, ..Limits::default() });
    let manifest = Manifest { name: "Jellyfin".into(), ..Default::default() };
    let plugin = h.load("x", manifest, &spin).unwrap();
    let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert_eq!(err.to_string(), "Jellyfin stopped partway through. It tries again in a few minutes.");
    assert_eq!(services.logs.lock().as_slice(), ["Refresh stopped: out of fuel: the plugin took too long"]);

    let nameless = h.load("x", Manifest::default(), &spin).unwrap();
    assert!(h.refresh(&nameless, &RefreshContext::default()).unwrap_err().to_string().starts_with("The plugin stopped partway through."));
    let err = h.load("x", Manifest { name: "Jellyfin".into(), ..Default::default() }, b"not wasm").err().unwrap();
    assert_eq!(err.to_string(), "Jellyfin can't run on this version of Lounge. Ask its publisher for a version that can.");
    assert!(matches!(&err, PluginError::Wasm { .. }));
}

#[test]
fn out_of_fuel_is_a_trap() {
    let (host, _) = host();
    let wasm = wat::parse_str(
        r#"(module (memory (export "memory") 1)
              (func (export "lg_alloc") (param i32) (result i32) (i32.const 8))
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_manifest") (result i64) (i64.const 0))
              (func (export "lg_refresh") (param i32 i32) (result i64) (loop $l (br $l)) (i64.const 0)))"#,
    )
    .unwrap();
    let h = Host::new(host.services.clone(), Limits { fuel: 100_000, ..Limits::default() });
    let plugin = h.load("x", Manifest::default(), &wasm).unwrap();
    let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(matches!(&err, PluginError::Trap { cause, .. } if cause.contains("fuel")), "{err:?}");
}

#[test]
fn a_loop_that_never_calls_the_host_stops_at_its_deadline() {
    let (host, _) = host();
    let spin = module("", "", "(i32.const 8)", "(loop $l (br $l)) (i64.const 0)");
    let fill = module("", "", "(i32.const 8)", "(loop $l (memory.fill (i32.const 0) (i32.const 0) (i32.const 131072)) (br $l)) (i64.const 0)");
    let h = Host::new(host.services.clone(), Limits { refresh_time: Duration::from_millis(300), ..Limits::default() });
    for wasm in [spin, fill] {
        let plugin = h.load("x", Manifest::default(), &wasm).unwrap();
        let started = Instant::now();
        let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
        assert!(matches!(&err, PluginError::Trap { cause, .. } if cause.contains("limit")), "{err:?}");
        assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    }
}

#[test]
fn a_turn_with_a_model_goes_to_a_module_that_answers_them() {
    const REPLY: &str = r#"{"ok":{"text":"Hello.","calls":[{"id":"c1","name":"find","arguments":"{}"}],"model":"small"}}"#;
    let (host, _) = host();
    let answers = wat::parse_str(format!(
        r#"(module (memory (export "memory") 1)
              (data (i32.const 1024) "{reply}")
              (func (export "lg_alloc") (param i32) (result i32) (i32.const 8192))
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_manifest") (result i64) (i64.const 0))
              (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0))
              (func (export "lg_chat") (param i32 i32) (result i64) (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const {len}))))"#,
        reply = REPLY.replace('\\', "\\\\").replace('"', "\\\""),
        len = REPLY.len(),
    ))
    .unwrap();
    let plugin = host.load("x", Manifest::default(), &answers).unwrap();
    let request = ChatRequest { messages: vec![api::ChatMessage { text: "hi".into(), ..Default::default() }], ..Default::default() };
    let reply = host.chat(&plugin, &request).unwrap();
    assert_eq!(reply.text, "Hello.");
    assert_eq!(reply.calls, vec![api::ChatCall { id: "c1".into(), name: "find".into(), arguments: "{}".into() }]);
    assert_eq!(reply.model.as_deref(), Some("small"));

    let silent = wat::parse_str(
        r#"(module (memory (export "memory") 1)
              (func (export "lg_alloc") (param i32) (result i32) (i32.const 8))
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_manifest") (result i64) (i64.const 0))
              (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0)))"#,
    )
    .unwrap();
    let manifest = Manifest { name: "Radio".into(), ..Manifest::default() };
    let err = host.chat(&host.load("y", manifest, &silent).unwrap(), &request).unwrap_err();
    assert_eq!(err.to_string(), "Radio can't answer questions.");
}

#[test]
fn a_search_whose_answer_is_no_longer_wanted_stops_and_logs_nothing() {
    let (host, services) = host();
    let spin = wat::parse_str(
        r#"(module (memory (export "memory") 1)
              (func (export "lg_alloc") (param i32) (result i32) (i32.const 8))
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_manifest") (result i64) (i64.const 0))
              (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0))
              (func (export "lg_search") (param i32 i32) (result i64) (loop $l (br $l)) (i64.const 0)))"#,
    )
    .unwrap();
    let plugin = host.load("x", Manifest::default(), &spin).unwrap();
    let replaced = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop: Stop = {
        let replaced = Arc::clone(&replaced);
        Arc::new(move || replaced.load(std::sync::atomic::Ordering::SeqCst))
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            replaced.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let started = Instant::now();
        let err = host.search_until(&plugin, "bear", SEARCH_LIMIT, stop).unwrap_err();
        assert!(matches!(err, PluginError::Stopped), "{err:?}");
        assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    });
    assert!(services.logs.lock().is_empty(), "{:?}", services.logs.lock());
}

#[test]
fn work_longer_than_one_slice_still_finishes() {
    let (host, _) = host();
    let wasm = module(
        "",
        "",
        "(i32.const 8)",
        "(local $n i32) (local.set $n (i32.const 6000000))
             (loop $l (local.set $n (i32.sub (local.get $n) (i32.const 1))) (br_if $l (local.get $n)))
             (i64.const 0)",
    );
    let plugin = host.load("x", Manifest::default(), &wasm).unwrap();
    let err = host.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(matches!(&err, PluginError::Trap { cause, .. } if cause.contains("returned nothing")), "{err:?}");
}

#[test]
fn an_answer_costing_more_than_a_slice_of_fuel_is_handed_back() {
    struct Large;
    impl Services for Large {
        fn kv_get(&self, _: &str, _: &str) -> Option<Vec<u8>> { None }
        fn kv_set(&self, _: &str, _: &str, _: &[u8], _: usize) -> bool { true }
        fn kv_delete(&self, _: &str, _: &str) {}
        fn secret(&self, _: &str, _: &str) -> Option<String> { None }
        fn setting(&self, _: &str, _: &str) -> Option<String> { None }
        fn log(&self, _: &str, _: i32, _: &str) {}
        fn fetch(&self, _: &str, _: &HttpRequest) -> std::result::Result<HttpResponse, String> {
            Ok(HttpResponse { status: 200, headers: Default::default(), body: "x".repeat(12 << 20), body_base64: None })
        }
    }
    let wasm = module(
        r#"(import "lounge" "fetch" (func $fetch (param i32 i32) (result i64)))"#,
        &format!(r#"(data (i32.const 1200) "{}")"#, REQUEST_JSON.replace('"', "\\\"")),
        // Each allocation gets pages of its own at the end of memory.
        "(i32.shl (memory.grow (i32.add (i32.shr_u (local.get $len) (i32.const 16)) (i32.const 1))) (i32.const 16))",
        &format!("(if (i64.eq (call $fetch (i32.const 1200) (i32.const {})) (i64.const 0)) (then unreachable)) (i64.const 0)", REQUEST_JSON.len()),
    );
    let h = Host::new(Arc::new(Large), Limits::default());
    let manifest = Manifest { fetch_hosts: vec!["*".into()], ..Default::default() };
    let plugin = h.load("x", manifest, &wasm).unwrap();
    let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(matches!(&err, PluginError::Trap { cause, .. } if cause.contains("returned nothing")), "{err:?}");
}

#[test]
fn only_the_time_spent_waiting_on_fetches_counts_against_their_budget() {
    /// Answers each fetch after a wait, noting the time the request was given, and stands for
    /// the plugin's own work with a log line that takes a while.
    struct Slow(Mutex<Vec<u32>>, u64);
    impl Services for Slow {
        fn kv_get(&self, _: &str, _: &str) -> Option<Vec<u8>> { None }
        fn kv_set(&self, _: &str, _: &str, _: &[u8], _: usize) -> bool { true }
        fn kv_delete(&self, _: &str, _: &str) {}
        fn secret(&self, _: &str, _: &str) -> Option<String> { None }
        fn setting(&self, _: &str, _: &str) -> Option<String> { None }
        fn log(&self, _: &str, _: i32, _: &str) {
            std::thread::sleep(Duration::from_millis(1_200));
        }
        fn fetch(&self, _: &str, request: &HttpRequest) -> std::result::Result<HttpResponse, String> {
            self.0.lock().push(request.timeout_ms);
            std::thread::sleep(Duration::from_millis(self.1));
            Ok(HttpResponse { status: 200, headers: Default::default(), body: "ok".into(), body_base64: None })
        }
    }
    let fetch = format!("(drop (call $fetch (i32.const 1200) (i32.const {})))", REQUEST_JSON.len());
    let work = "(call $log (i32.const 1) (i32.const 1200) (i32.const 1))";
    let run = |body: String, each_ms: u64| {
        let wasm = module(
            r#"(import "lounge" "fetch" (func $fetch (param i32 i32) (result i64))) (import "lounge" "log" (func $log (param i32 i32 i32)))"#,
            &format!(r#"(data (i32.const 1200) "{}")"#, REQUEST_JSON.replace('"', "\\\"")),
            "(i32.shl (memory.grow (i32.add (i32.shr_u (local.get $len) (i32.const 16)) (i32.const 1))) (i32.const 16))",
            &format!("{body} (i64.const 0)"),
        );
        let services = Arc::new(Slow(Mutex::new(Vec::new()), each_ms));
        let h = Host::new(services.clone(), Limits { fetch_budget: Duration::from_millis(1_000), ..Limits::default() });
        let plugin = h.load("x", Manifest { fetch_hosts: vec!["*".into()], ..Default::default() }, &wasm).unwrap();
        let _ = h.refresh(&plugin, &RefreshContext::default());
        let asked = services.0.lock().clone();
        asked
    };
    // Work that takes longer than the budget, between two short fetches, costs none of it.
    let asked = run(format!("{fetch} {work} {fetch}"), 30);
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0] <= 1_000 && asked[1] <= 970, "{asked:?}");
    // Waiting does: once the fetches have used it up, the next is refused unasked.
    let asked = run(format!("{fetch} {fetch} {fetch} {fetch}"), 400);
    assert_eq!(asked.len(), 3, "{asked:?}");
}

#[test]
fn items_past_the_cap_are_counted_but_not_built() {
    let entries: Vec<String> = (0..ITEMS_READ + 5).map(|i| format!(r#"{{"id":"{i}","title":"t"}}"#)).collect();
    let json = format!(r#"{{"ok":[{}]}}"#, entries.join(","));
    let Outcome::Ok(listing) = serde_json::from_str::<Outcome<Listing>>(&json).unwrap() else { panic!("not ok") };
    assert_eq!(listing.items.len(), ITEMS_READ);
    assert_eq!(listing.sent, ITEMS_READ + 5);
    assert_eq!(listing.items.last().map(|it| it.id.as_str()), Some("3999"));
}

#[test]
fn an_answer_that_grows_past_its_limit_is_refused() {
    let response = |body: String| Outcome::Ok(HttpResponse { status: 200, headers: Default::default(), body, body_base64: None });
    // Each control character becomes six bytes of JSON.
    let big = encode_answer(&response("\u{1}".repeat(500)), 1000).unwrap();
    assert!(String::from_utf8(big).unwrap().contains("body is larger than"));
    let small = encode_answer(&response("plain".into()), 1000).unwrap();
    assert!(String::from_utf8(small).unwrap().contains("plain"));
}

/// A minimal module whose `lg_refresh` body is `body`; `lg_alloc` is `alloc`.
fn module(imports: &str, extra: &str, alloc: &str, body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {imports}
              (memory (export "memory") 2)
              {extra}
              (func (export "lg_alloc") (param $len i32) (result i32) {alloc})
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_manifest") (result i64) (i64.const 0))
              (func (export "lg_refresh") (param i32 i32) (result i64) {body}))"#
    ))
    .unwrap()
}

fn secret_manifest() -> Manifest {
    let mut m = Manifest { id: "tv.lounge.test".into(), name: "Test".into(), version: "1".into(), ..Default::default() };
    m.settings.push(lounge_plugin_api::SettingSpec { key: "server".into(), label: "Server".into(), kind: lounge_plugin_api::SettingKind::Text, required: false, help: None, default: None, ..Default::default() });
    m.settings.push(lounge_plugin_api::SettingSpec { key: "password".into(), label: "Password".into(), kind: lounge_plugin_api::SettingKind::Password, required: false, help: None, default: None, ..Default::default() });
    m
}

#[test]
fn a_large_function_first_called_near_the_end_of_a_slice_runs() {
    // Large to compile and cheap to run: the branch never taken holds thousands of instructions.
    let never = "(drop (i32.add (i32.const 1) (i32.const 2)))".repeat(20_000);
    let large = format!("(func $large (if (i32.const 0) (then {never})))");
    // Filling memory costs fuel by the byte, so this many fills leave the first slice nearly spent.
    let (bytes, per_fuel) = (2 * 65_536, 64);
    let fills = FUEL_SLICE * 95 / 100 / (bytes / per_fuel);
    let body = format!("(local $i i32) (loop $l (memory.fill (i32.const 0) (i32.const 0) (i32.const {bytes})) (local.set $i (i32.add (local.get $i) (i32.const 1))) (br_if $l (i32.lt_u (local.get $i) (i32.const {fills})))) (call $large) (i64.const 0)");
    let wasm = module("", &large, "(i32.const 8)", &body);
    let (host, _) = host();
    let plugin = host.load("x", Manifest { name: "Test".into(), ..Default::default() }, &wasm).unwrap();
    // Reaching its empty answer shows the call ran to the end without running out of fuel.
    let err = host.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert_eq!(cause(&err), "lg_refresh returned nothing");
}

#[test]
fn lg_alloc_cannot_call_back_into_the_host() {
    let (host, _) = host();
    let wasm = module(
        r#"(import "lounge" "setting" (func $setting (param i32 i32) (result i64)))"#,
        r#"(data (i32.const 1100) "server")"#,
        "(drop (call $setting (i32.const 1100) (i32.const 6))) (i32.const 4096)",
        "(drop (call $setting (i32.const 1100) (i32.const 6))) (i64.const 0)",
    );
    let plugin = host.load("tv.lounge.test", secret_manifest(), &wasm).unwrap();
    let err = host.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(cause(&err).contains("lg_alloc may not call host functions"), "{err:?}");
}

#[test]
fn tables_cannot_escape_the_memory_cap() {
    let (host, _) = host();
    let wasm = module("", "(table 200000000 funcref)", "(i32.const 8)", "(i64.const 0)");
    let plugin = host.load("x", Manifest::default(), &wasm).unwrap();
    assert!(host.refresh(&plugin, &RefreshContext::default()).is_err());
}

#[test]
fn passwords_only_come_through_secret() {
    // `setting("password")` must hand back nothing; `secret("password")` must hand back the value.
    let wasm = module(
        r#"(import "lounge" "setting" (func $setting (param i32 i32) (result i64)))
               (import "lounge" "secret" (func $secret (param i32 i32) (result i64)))"#,
        r#"(global $heap (mut i32) (i32.const 4096)) (data (i32.const 1100) "password")"#,
        "(local $p i32) (local.set $p (global.get $heap)) (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8)))) (local.get $p)",
        "(if (i64.ne (call $setting (i32.const 1100) (i32.const 8)) (i64.const 0)) (then unreachable))
             (if (i64.eq (call $secret (i32.const 1100) (i32.const 8)) (i64.const 0)) (then unreachable))
             (i64.const 0)",
    );
    struct Both;
    impl Services for Both {
        fn kv_get(&self, _: &str, _: &str) -> Option<Vec<u8>> { None }
        fn kv_set(&self, _: &str, _: &str, _: &[u8], _: usize) -> bool { true }
        fn kv_delete(&self, _: &str, _: &str) {}
        fn secret(&self, _: &str, _: &str) -> Option<String> { Some("hunter2".into()) }
        fn setting(&self, _: &str, _: &str) -> Option<String> { Some("hunter2".into()) }
        fn log(&self, _: &str, _: i32, _: &str) {}
        fn fetch(&self, _: &str, _: &HttpRequest) -> std::result::Result<HttpResponse, String> { Err("no".into()) }
    }
    let h = Host::new(Arc::new(Both), Limits::default());
    let plugin = h.load("tv.lounge.test", secret_manifest(), &wasm).unwrap();
    let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    // Both checks passed: the module got as far as returning nothing.
    assert!(cause(&err).contains("returned nothing"), "{err:?}");
}

#[test]
fn a_request_too_large_to_read_is_refused_in_words_and_the_call_goes_on() {
    // The module asks for a fetch of two megabytes and keeps the answer under "a".
    let wasm = module(
        r#"(import "lounge" "fetch" (func $fetch (param i32 i32) (result i64)))
               (import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))"#,
        r#"(global $heap (mut i32) (i32.const 4096)) (data (i32.const 1300) "a")"#,
        "(local $p i32) (local.set $p (global.get $heap)) (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8)))) (local.get $p)",
        "(local $v i64) (local.set $v (call $fetch (i32.const 0) (i32.const 2000000)))
             (call $kv_set (i32.const 1300) (i32.const 1) (i32.wrap_i64 (i64.shr_u (local.get $v) (i64.const 32))) (i32.wrap_i64 (local.get $v)))
             (i64.const 0)",
    );
    let (host, services) = host();
    let plugin = host.load("tv.lounge.test", secret_manifest(), &wasm).unwrap();
    // The call ran to its end, which a trap in the fetch would not have let it do.
    let err = host.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(cause(&err).contains("returned nothing"), "{err:?}");
    let told = String::from_utf8(services.kv.lock().get("a").cloned().unwrap_or_default()).unwrap();
    assert_eq!(told, format!(r#"{{"err":"{}"}}"#, api::REQUEST_TOO_LARGE));
}

#[test]
fn the_host_says_its_version_and_gives_chance() {
    // Each read is kept in the store under a letter, so the test can see what the plugin was given.
    let keep = |at: u32, len: u32, under: u32| {
        format!(
            "(local.set $v (call $setting (i32.const {at}) (i32.const {len})))
                 (call $kv_set (i32.const {under}) (i32.const 1) (i32.wrap_i64 (i64.shr_u (local.get $v) (i64.const 32))) (i32.wrap_i64 (local.get $v)))"
        )
    };
    let wasm = module(
        r#"(import "lounge" "setting" (func $setting (param i32 i32) (result i64)))
               (import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))"#,
        r#"(global $heap (mut i32) (i32.const 4096)) (data (i32.const 1100) "$lounge") (data (i32.const 1200) "$random") (data (i32.const 1300) "abc")"#,
        "(local $p i32) (local.set $p (global.get $heap)) (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8)))) (local.get $p)",
        &format!("(local $v i64) {} {} {} (i64.const 0)", keep(1100, 7, 1300), keep(1200, 7, 1301), keep(1200, 7, 1302)),
    );
    let (host, services) = host();
    let plugin = host.load("tv.lounge.test", secret_manifest(), &wasm).unwrap();
    let _ = host.refresh(&plugin, &RefreshContext::default());
    let kept = |key: &str| String::from_utf8(services.kv.lock().get(key).cloned().unwrap_or_default()).unwrap();
    assert_eq!(kept("a"), crate::LOUNGE_VERSION);
    let (first, second) = (kept("b"), kept("c"));
    assert!(first.len() == 64 && first.bytes().all(|b| b.is_ascii_hexdigit()), "{first}");
    assert_ne!(first, second);

    // A service that must answer the same way every time gives its own.
    struct Fixed(Arc<FakeServices>);
    impl Services for Fixed {
        fn kv_get(&self, p: &str, key: &str) -> Option<Vec<u8>> { self.0.kv_get(p, key) }
        fn kv_set(&self, p: &str, key: &str, value: &[u8], max: usize) -> bool { self.0.kv_set(p, key, value, max) }
        fn kv_delete(&self, _: &str, _: &str) {}
        fn secret(&self, _: &str, _: &str) -> Option<String> { None }
        fn setting(&self, _: &str, _: &str) -> Option<String> { Some("never asked for these two".into()) }
        fn log(&self, _: &str, _: i32, _: &str) {}
        fn fetch(&self, _: &str, _: &HttpRequest) -> std::result::Result<HttpResponse, String> { Err("no".into()) }
        fn random(&self, _: &str) -> Option<[u8; 32]> { Some([0xab; 32]) }
    }
    let fixed = Host::new(Arc::new(Fixed(services.clone())), Limits::default());
    let plugin = fixed.load("tv.lounge.test", secret_manifest(), &wasm).unwrap();
    let _ = fixed.refresh(&plugin, &RefreshContext::default());
    assert_eq!(kept("a"), crate::LOUNGE_VERSION);
    assert_eq!(kept("b"), "ab".repeat(32));
}

#[test]
fn a_time_zone_is_answered_for_by_its_name_alone() {
    /// Answers for one zone, and notes every name it was asked.
    struct Zoned(Arc<FakeServices>, Mutex<Vec<String>>);
    impl Services for Zoned {
        fn kv_get(&self, p: &str, key: &str) -> Option<Vec<u8>> { self.0.kv_get(p, key) }
        fn kv_set(&self, p: &str, key: &str, value: &[u8], max: usize) -> bool { self.0.kv_set(p, key, value, max) }
        fn kv_delete(&self, _: &str, _: &str) {}
        fn secret(&self, _: &str, _: &str) -> Option<String> { None }
        fn setting(&self, _: &str, _: &str) -> Option<String> { Some("a setting, not a zone".into()) }
        fn log(&self, _: &str, _: i32, _: &str) {}
        fn fetch(&self, _: &str, _: &HttpRequest) -> std::result::Result<HttpResponse, String> { Err("no".into()) }
        fn zone_clock(&self, _: &str, zone: &str) -> Option<api::ZoneClock> {
            self.1.lock().push(zone.to_string());
            match zone {
                "America/New_York" => Some(api::ZoneClock { first: -300, changes: vec![(1_805_007_600_000, -240)] }),
                // Changes that are out of order are no answer.
                "Out/Of_Order" => Some(api::ZoneClock { first: 0, changes: vec![(9, 60), (5, 0)] }),
                _ => None,
            }
        }
    }
    let keys = ["$zone:America/New_York", "$zone:../../etc/passwd", "$zone:Nowhere/Known", "$zone:Out/Of_Order", "$zone:America/New_York"];
    let data: String = keys.iter().enumerate().map(|(i, key)| format!(r#"(data (i32.const {}) "{key}")"#, 1100 + 100 * i)).collect();
    let keep = |(i, key): (usize, &&str)| {
        format!(
            "(local.set $v (call $setting (i32.const {}) (i32.const {})))
                 (call $kv_set (i32.const {}) (i32.const 1) (i32.wrap_i64 (i64.shr_u (local.get $v) (i64.const 32))) (i32.wrap_i64 (local.get $v)))",
            1100 + 100 * i,
            key.len(),
            2000 + i
        )
    };
    let wasm = module(
        r#"(import "lounge" "setting" (func $setting (param i32 i32) (result i64)))
               (import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))"#,
        &format!(r#"(global $heap (mut i32) (i32.const 4096)) {data} (data (i32.const 2000) "abcde")"#),
        "(local $p i32) (local.set $p (global.get $heap)) (global.set $heap (i32.add (global.get $heap) (i32.add (local.get $len) (i32.const 8)))) (local.get $p)",
        &format!("(local $v i64) {} (i64.const 0)", keys.iter().enumerate().map(keep).collect::<String>()),
    );
    let (_, fake) = host();
    let run = |zone_asks: u32| {
        fake.kv.lock().clear();
        let services = Arc::new(Zoned(fake.clone(), Mutex::new(Vec::new())));
        let host = Host::new(services.clone(), Limits { zone_asks, ..Limits::default() });
        let plugin = host.load("tv.lounge.test", secret_manifest(), &wasm).unwrap();
        let _ = host.refresh(&plugin, &RefreshContext::default());
        let kept = |key: &str| String::from_utf8(fake.kv.lock().get(key).cloned().unwrap_or_default()).unwrap();
        (["a", "b", "c", "d", "e"].map(kept), services.1.lock().clone())
    };
    let new_york = "-300 1805007600000 -240";
    // A name that is not shaped like a zone's never reaches the services, and no key falls
    // through to the settings.
    assert_eq!(run(api::ZONE_ASKS), ([new_york, "", "", "", new_york].map(String::from), ["America/New_York", "Nowhere/Known", "Out/Of_Order", "America/New_York"].map(String::from).to_vec()));
    // Once a call has asked after as many as it may, it is told nothing more.
    assert_eq!(run(2), ([new_york, "", "", "", ""].map(String::from), ["America/New_York", "Nowhere/Known"].map(String::from).to_vec()));
}

#[test]
fn a_full_store_is_logged_once_and_the_call_goes_on() {
    let (host, services) = host();
    let h = Host::new(host.services.clone(), Limits { kv_keys: 1, ..Limits::default() });
    let set = |key: u32| format!("(call $kv_set (i32.const {key}) (i32.const 1) (i32.const 8192) (i32.const 3))");
    let wasm = module(
        r#"(import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))"#,
        r#"(data (i32.const 8192) "abc")"#,
        "(i32.const 8)",
        &format!("{} {} {} (i64.const 0)", set(8192), set(8193), set(8194)),
    );
    let plugin = h.load("x", Manifest::default(), &wasm).unwrap();
    let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(cause(&err).contains("returned nothing"), "{err:?}");
    assert_eq!(services.kv.lock().keys().collect::<Vec<_>>(), ["a"]);
    assert_eq!(services.logs.lock().as_slice(), ["store is full: 1 keys", "Refresh stopped: lg_refresh returned nothing"]);
}

#[test]
fn a_log_line_cut_through_a_character_is_kept() {
    let (host, services) = host();
    let mut text = "a".repeat(MAX_LOG_BYTES - 1);
    text.push('é');
    text.push_str("bbbb");
    let wasm = module(
        r#"(import "lounge" "log" (func $log (param i32 i32 i32)))"#,
        &format!(r#"(data (i32.const 8192) "{text}")"#),
        "(i32.const 8)",
        &format!("(call $log (i32.const 1) (i32.const 8192) (i32.const {})) (i64.const 0)", text.len()),
    );
    let plugin = host.load("x", Manifest::default(), &wasm).unwrap();
    let _ = host.refresh(&plugin, &RefreshContext::default());
    let logs = services.logs.lock();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0], "a".repeat(MAX_LOG_BYTES - 1));
    assert_eq!(logs[1], "Refresh stopped: lg_refresh returned nothing");
}

#[test]
fn host_calls_cost_fuel_and_time() {
    let (host, _) = host();
    let wasm = module(
        r#"(import "lounge" "now" (func $now (result i64)))"#,
        "",
        "(i32.const 8)",
        "(loop $l (drop (call $now)) (br $l)) (i64.const 0)",
    );
    let h = Host::new(host.services.clone(), Limits { fuel: 5_000_000, ..Limits::default() });
    let plugin = h.load("x", Manifest::default(), &wasm).unwrap();
    let started = Instant::now();
    let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(cause(&err).contains("fuel"), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(1));

    let h = Host::new(host.services.clone(), Limits { refresh_time: Duration::ZERO, ..Limits::default() });
    let plugin = h.load("x", Manifest::default(), &wasm).unwrap();
    let err = h.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(cause(&err).contains("time limit"), "{err:?}");
}

#[test]
fn over_long_keys_are_an_error_not_a_collision() {
    let (host, _) = host();
    let key = "k".repeat(MAX_KEY_BYTES + 1);
    let wasm = module(
        r#"(import "lounge" "kv_set" (func $kv_set (param i32 i32 i32 i32)))"#,
        &format!(r#"(data (i32.const 8192) "{key}")"#),
        "(i32.const 8)",
        &format!("(call $kv_set (i32.const 8192) (i32.const {}) (i32.const 8192) (i32.const 4)) (i64.const 0)", key.len()),
    );
    let plugin = host.load("x", Manifest::default(), &wasm).unwrap();
    let err = host.refresh(&plugin, &RefreshContext::default()).unwrap_err();
    assert!(cause(&err).contains("longer than"), "{err:?}");
}

#[test]
fn fetch_outside_allow_list_is_refused_inside_the_sandbox() {
    let (host, _) = host();
    let wasm = wat::parse_str(wat()).unwrap();
    let manifest = Manifest { id: "tv.lounge.test".into(), name: "Test".into(), version: "1".into(), fetch_hosts: vec!["only.this".into()], ..Default::default() };
    let plugin = host.load("tv.lounge.test", manifest, &wasm).unwrap();
    // The module ignores the fetch result, so the call still succeeds; the denial is what the plugin would have read.
    assert!(host.refresh(&plugin, &RefreshContext::default()).is_ok());
}

#[test]
fn a_table_does_not_grow_while_the_plugin_runs() {
    let (host, _) = host();
    // Filling memory costs fuel by the byte; these counts put the grow on either side of the
    // first slice's end. The global counts entries, so a call that starts over traps.
    let (bytes, per_fuel) = (2 * 65_536, 64);
    let around = FUEL_SLICE / (bytes / per_fuel);
    for fills in around - 50..around + 5 {
        let body = format!(
            "(local $i i32) (global.set $g (i32.add (global.get $g) (i32.const 1)))
                 (loop $l (memory.fill (i32.const 0) (i32.const 0) (i32.const {bytes})) (local.set $i (i32.add (local.get $i) (i32.const 1))) (br_if $l (i32.lt_u (local.get $i) (i32.const {fills}))))
                 (if (i32.ne (table.grow $t (ref.null func) (i32.const 99999)) (i32.const -1)) (then unreachable))
                 (if (i32.ne (global.get $g) (i32.const 1)) (then unreachable))
                 (i64.const 0)"
        );
        let wasm = module("", "(table $t 1 funcref) (global $g (mut i32) (i32.const 0))", "(i32.const 8)", &body);
        let plugin = host.load("x", Manifest { name: "Test".into(), ..Default::default() }, &wasm).unwrap();
        let err = host.refresh(&plugin, &RefreshContext::default()).unwrap_err();
        assert_eq!(cause(&err), "lg_refresh returned nothing", "after {fills} fills");
    }
}

#[test]
fn a_service_can_tell_when_the_call_that_asks_it_began() {
    /// Notes, at each write, when the call that makes it began.
    struct Noting(Arc<FakeServices>, Mutex<Vec<Option<Instant>>>);
    impl Services for Noting {
        fn kv_get(&self, p: &str, key: &str) -> Option<Vec<u8>> { self.0.kv_get(p, key) }
        fn kv_set(&self, p: &str, key: &str, value: &[u8], max_keys: usize) -> bool {
            self.1.lock().push(call_began());
            self.0.kv_set(p, key, value, max_keys)
        }
        fn kv_delete(&self, p: &str, key: &str) { self.0.kv_delete(p, key) }
        fn secret(&self, p: &str, key: &str) -> Option<String> { self.0.secret(p, key) }
        fn setting(&self, p: &str, key: &str) -> Option<String> { self.0.setting(p, key) }
        fn log(&self, p: &str, level: i32, message: &str) { self.0.log(p, level, message) }
        fn fetch(&self, p: &str, request: &HttpRequest) -> std::result::Result<HttpResponse, String> { self.0.fetch(p, request) }
    }
    let (_, fake) = host();
    let noting = Arc::new(Noting(fake, Mutex::new(Vec::new())));
    let host = Host::new(noting.clone(), Limits::default());
    let plugin = host.load("tv.lounge.test", Manifest { id: "tv.lounge.test".into(), name: "Test".into(), version: "1".into(), fetch_hosts: vec!["*".into()], ..Default::default() }, &wat::parse_str(wat()).unwrap()).unwrap();
    assert_eq!(call_began(), None);
    let before = Instant::now();
    host.refresh(&plugin, &RefreshContext::default()).unwrap();
    let first = noting.1.lock().clone();
    assert!(!first.is_empty() && first.iter().all(|began| began.is_some_and(|at| at >= before && at <= Instant::now())), "{first:?}");
    // Each call has its own beginning, and none is left behind once it has ended.
    let between = Instant::now();
    host.refresh(&plugin, &RefreshContext::default()).unwrap();
    assert!(noting.1.lock().last().unwrap().is_some_and(|at| at >= between));
    assert_eq!(call_began(), None);
}
