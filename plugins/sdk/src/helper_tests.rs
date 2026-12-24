use super::*;

#[test]
fn new_means_this_week() {
    let now = 30 * 86_400_000;
    assert!(new_this_week(Some(now - 86_400_000), now));
    assert!(!new_this_week(Some(now - 8 * 86_400_000), now));
    assert!(!new_this_week(None, now));
}

/// A plugin with a number that has bounds and a password, for the stand-in to keep.
struct Limited;

impl Plugin for Limited {
    fn manifest() -> Manifest {
        use lounge_plugin_api::{SettingKind, SettingSpec};
        Manifest {
            id: "local.limited".into(),
            name: "Limited".into(),
            version: "1".into(),
            fetch_hosts: vec!["a.test".into()],
            settings: vec![
                SettingSpec { key: "most".into(), label: "Most".into(), kind: SettingKind::Number, min: Some(1.0), max: Some(10.0), ..Default::default() },
                SettingSpec { key: "password".into(), label: "Password".into(), kind: SettingKind::Password, ..Default::default() },
            ],
            ..Default::default()
        }
    }
    fn refresh(_: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(Vec::new())
    }
}

#[test]
fn a_note_and_the_failures_of_sources_stand_together_on_the_page() {
    let tv = testing::Host::of::<Limited>();
    let page = || tv.kept(NOTE_KEY).map(|said| String::from_utf8(said).unwrap());
    note(Some("Choose a group to see more."));
    note_failures(["One feed didn't answer."]);
    assert_eq!(page().as_deref(), Some("Choose a group to see more.\nOne feed didn't answer."));
    // Each is changed and taken away by its own call alone.
    note(None);
    assert_eq!(page().as_deref(), Some("One feed didn't answer."));
    note(Some("Another note."));
    note_failures([]);
    assert_eq!(page().as_deref(), Some("Another note."));
    note(None);
    assert_eq!(page(), None);
}

#[test]
fn the_stand_in_keeps_settings_and_the_store_as_the_tv_does() {
    let tv = testing::Host::of::<Limited>();
    // A number stays within its bounds, a value is trimmed and an empty one is none; a password is kept as typed.
    tv.set("most", " 50 ").set("password", " spaced ");
    assert_eq!(host::setting("most").as_deref(), Some("10"));
    assert_eq!(host::secret("password").as_deref(), Some(" spaced "));
    tv.set("most", "  ");
    assert_eq!(host::setting("most"), None);
    // An empty value is the same as none, and the store takes no key past the most it holds.
    host::kv_set("flag", b"");
    assert_eq!(host::kv_get("flag"), None);
    for n in 0..host::KV_KEYS + 20 {
        host::kv_set(&format!("key{n}"), b"x");
    }
    assert_eq!(host::kv_get("key3").as_deref(), Some(b"x".as_slice()));
    assert_eq!(host::kv_get(&format!("key{}", host::KV_KEYS + 5)), None);
    // A value too large to keep is turned away by the careful call and not by a stopped refresh.
    assert!(!host::kv_try_set("key3", &vec![0; host::KV_VALUE_BYTES + 1]));
    assert!(host::kv_try_set("key3", b"y"));
    // Header names come in lower case, and are found whatever case they are asked in.
    tv.answer_with("GET", "http://a.test/x", HttpResponse { status: 200, headers: [("ETag".to_string(), "v1".to_string())].into_iter().collect(), ..Default::default() });
    let answer = host::fetch(&HttpRequest::get("http://a.test/x")).unwrap();
    assert_eq!((answer.headers.get("etag").map(String::as_str), answer.header("ETag")), (Some("v1"), Some("v1")));
    // A host the manifest does not name is refused in words the plugin can tell, as a slow one is.
    let refused = host::fetch(&HttpRequest::get("http://elsewhere.test/x")).unwrap_err();
    assert!(host::is_off_the_list(&refused) && !host::is_slow(&refused), "{refused}");
    assert!(host::is_slow("The server at http://a.test took too long to answer. Check that it is on, then try again."));
    assert_eq!(redact("rtsp://user:pass@cam.lan/stream?key=1 and Http://me:pw@nas/x?token=2 at 10://"), "rtsp://cam.lan/stream?… and Http://nas/x?… at 10://");
}

#[test]
fn a_panic_is_one_line_that_names_its_file_from_the_crate_on() {
    assert_eq!(panic_line(Some(("src/lib.rs", 31, 52)), "index out of bounds: the len is 0\nbut the index is 3"), "panicked at src/lib.rs:31:52: index out of bounds: the len is 0 but the index is 3");
    let elsewhere = "/home/someone/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/serde_json-1.0.157/src/value/index.rs";
    assert_eq!(panic_line(Some((elsewhere, 102, 18)), "cannot access key"), "panicked at serde_json-1.0.157/src/value/index.rs:102:18: cannot access key");
    assert_eq!(panic_line(Some(("/rustc/abc/library/core/src/option.rs", 2, 5)), ""), "panicked at core/src/option.rs:2:5: ");
    assert_eq!(panic_line(None, "no place"), "panicked: no place");
}

#[test]
fn the_last_guide_counts_while_it_reaches_into_the_window() {
    let ctx = RefreshContext { now_ms: 100 * 3_600_000, window_hours: 12, ..Default::default() };
    assert!(guide_reaches(Some(95 * 3_600_000), &ctx));
    assert!(!guide_reaches(Some(88 * 3_600_000), &ctx));
    assert!(!guide_reaches(None, &ctx));
}

#[test]
fn server_addresses_are_tidied() {
    assert_eq!(server_address(" 192.168.0.10:8096/ "), "http://192.168.0.10:8096");
    assert_eq!(server_address("https://jf.example.org/"), "https://jf.example.org");
    assert_eq!(server_address("http://kodi.lan:8080"), "http://kodi.lan:8080");
}

#[test]
fn a_name_out_on_the_internet_typed_with_no_scheme_is_reached_over_https() {
    for public in ["api.openai.com", " ha.example.org/ ", "API.OpenAI.com/v1", "openrouter.ai/api/v1", "user@plex.example.net", "abc123.ui.nabu.casa", "home.example.de", "example.org.", "user:p.w@example.org", "example.org/a:b"] {
        let address = server_address(public);
        assert!(address.starts_with("https://"), "{address}");
    }
    assert_eq!(server_address("ha.example.org/"), "https://ha.example.org");
    // Port 443 only speaks https, whatever the name.
    assert_eq!(server_address("ha.example.org:443/lovelace"), "https://ha.example.org:443/lovelace");
    assert_eq!(server_address("192.168.0.10:443"), "https://192.168.0.10:443");
    // What the person wrote is kept, and so is every address that a home server may have.
    assert_eq!(server_address("http://api.example.com"), "http://api.example.com");
    for home in [
        "192.168.0.10",
        "192.168.0.10:8123",
        "8.8.8.8",
        "nas",
        "nas:8096",
        "localhost:11434",
        "kodi.lan",
        "homeassistant.local:8123",
        "server.fritz.box",
        "fritz.box",
        "media.home.arpa",
        "jellyfin.homelab",
        "plex.nas",
        "x.internal",
        "jf.example.org:8096",
        "[fd00::1]:8096",
        "10.0.0.5/jellyfin",
        "",
        "/",
    ] {
        let address = server_address(home);
        assert!(address.starts_with("http://"), "{address}");
    }
}

#[test]
fn text_is_encoded_for_an_address() {
    assert_eq!(url_encode("AZaz09-_.~"), "AZaz09-_.~");
    assert_eq!(url_encode("the bear & co"), "the%20bear%20%26%20co");
    assert_eq!(url_encode("a/b?c=d#e+f%:@"), "a%2Fb%3Fc%3Dd%23e%2Bf%25%3A%40");
    assert_eq!(url_encode("Amélie 日本"), "Am%C3%A9lie%20%E6%97%A5%E6%9C%AC");
    assert_eq!(url_encode("\n\u{7f}"), "%0A%7F");
    assert_eq!(url_encode(""), "");
    assert_eq!(url_encode_plus("the bear & co"), "the+bear+%26+co");
    assert_eq!(url_encode_plus("1+1 é"), "1%2B1+%C3%A9");
    assert_eq!(url_encode_plus("a/b~c"), url_encode("a/b~c"));
}

#[test]
fn urls_lose_queries_and_passwords() {
    assert_eq!(redact_url("http://npvr:8866/service?method=session.login&sid=S&md5=abc"), "http://npvr:8866/service?…");
    assert_eq!(redact_url("https://me:secret@iptv.example.com:8080/get.php?username=me&password=secret"), "https://iptv.example.com:8080/get.php?…");
    assert_eq!(redact_url("https://api.hdhomerun.com/api/guide?DeviceAuth=XyZ"), "https://api.hdhomerun.com/api/guide?…");
    assert_eq!(redact_url("http://tvh:9981/api/epg"), "http://tvh:9981/api/epg");
    assert_eq!(redact_url("http://user@host"), "http://host");
    assert_eq!(redact_url("http://host/a#token=1"), "http://host/a?…");
    assert_eq!(
        redact("request to http://x.tv/live?user=u&pass=p failed, then https://a:b@y.tv/z?k=1 timed out"),
        "request to http://x.tv/live?… failed, then https://y.tv/z?… timed out"
    );
    assert_eq!(redact("host not found"), "host not found");
}

#[test]
fn the_page_says_what_brought_nothing_beside_what_came() {
    struct Bare;
    impl Plugin for Bare {
        fn manifest() -> Manifest {
            Manifest { id: "tv.example.bare".into(), name: "Bare".into(), version: "1".into(), ..Default::default() }
        }
        fn refresh(_: &RefreshContext) -> Result<Vec<Item>, String> {
            Ok(Vec::new())
        }
    }
    let tv = testing::Host::of::<Bare>();
    let note = || tv.kept(NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    // Each is said once, the first three alone, and not what a later refresh reads anyway.
    note_failures(["a.example is gone.", host::BUDGET_SPENT, "b.example is gone.", "a.example is gone.", "c.example is gone.", "d.example is gone."]);
    assert_eq!(note().as_deref(), Some("a.example is gone.\nb.example is gone.\nc.example is gone."));
    note_failures([host::BUDGET_SPENT]);
    assert_eq!(note(), None);
}

#[test]
fn errors_name_the_service_and_what_to_check() {
    assert_eq!(address("https://user:pw@jf.home/jellyfin/"), "jf.home/jellyfin");
    assert_eq!(address("http://192.168.0.20:8096?api_key=k"), "192.168.0.20:8096?…");
    assert_eq!(didnt_answer("Jellyfin", "http://192.168.0.20:8096"), "Jellyfin didn't answer at 192.168.0.20:8096. Check the server, then try again.");
    assert_eq!(answered_error("Jellyfin", "http://192.168.0.20:8096/", 503), "Jellyfin at 192.168.0.20:8096 answered with error 503. Check the server, then try again.");
    assert_eq!(wrong_server("Jellyfin", "http://nas:8096"), "The server at nas:8096 didn't answer like a Jellyfin server. Check the server address in the plugin's settings.");
    assert_eq!(wrong_server("Emby", "http://nas:8096"), "The server at nas:8096 didn't answer like an Emby server. Check the server address in the plugin's settings.");
    assert_eq!(unreadable("Plex", "http://nas:32400"), "Plex at nas:32400 sent a reply this plugin can't read.");
    assert_eq!(offline("Trakt"), "Trakt didn't answer. Check the TV's internet connection, then try again.");
    assert_eq!(online_error("Twitch", 502), "Twitch answered with error 502. Try again later.");
    assert_eq!(not_set("server address"), "Add the server address in the plugin's settings.");
    assert_eq!(host::refusal("fetch budget for this call is used up".into()), host::BUDGET_SPENT);
    assert_eq!(host::refusal("the body is larger than a plugin may read once encoded".into()), host::TOO_LARGE);
    assert_eq!(host::refusal("http://x.tv/live?user=u didn't answer".into()), "http://x.tv/live?… didn't answer");
    // Off the TV there is no host, so every fetch fails as an unreachable server would.
    assert_eq!(
        fetch_from("Emby", "http://192.168.0.20:8096", &HttpRequest::get("http://192.168.0.20:8096/emby/Users/u")).err().as_deref(),
        Some("Emby didn't answer at 192.168.0.20:8096. Check the server, then try again.")
    );
    assert_eq!(fetch_online("Trakt", &HttpRequest::get("https://api.trakt.tv/sync/playback")).err().as_deref(), Some(offline("Trakt").as_str()));
}

#[test]
fn base64_bodies_decode_where_they_lie() {
    let original: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    let r = HttpResponse { status: 200, body_base64: Some(base64_encode(&original)), ..Default::default() };
    assert_eq!(body_bytes(r), original);
    let text = HttpResponse { status: 200, body: "plain".into(), ..Default::default() };
    assert_eq!(body_bytes(text), b"plain");
}

#[test]
fn host_answers_are_unescaped_in_place() {
    let body = "line one\nquote \" back \\ slash / tab\t é 😀 \u{1}";
    let answer = serde_json::to_vec(&Outcome::Ok(HttpResponse { status: 200, headers: [("x-a".to_string(), "1".to_string())].into(), body: body.into(), body_base64: None })).unwrap();
    let r = wire::read_response(answer).unwrap();
    assert_eq!(r.body, body);
    assert_eq!(r.headers["x-a"], "1");

    let escaped = br#"{"ok":{"status":201,"body":"\u00e9\ud83d\ude00\ud800x\/","body_base64":null}}"#.to_vec();
    let r = wire::read_response(escaped).unwrap();
    assert_eq!((r.status, r.body.as_str()), (201, "é😀\u{FFFD}x/"));

    let b64 = serde_json::to_vec(&Outcome::Ok(HttpResponse { status: 200, body_base64: Some(base64_encode(&[0x1f, 0x8b, 0, 255])), ..Default::default() })).unwrap();
    let r = wire::read_response(b64).unwrap();
    assert_eq!(body_bytes(r), [0x1f, 0x8b, 0, 255]);

    let refusal = "This plugin may not reach evil.com, which isn't on its allow list. Check the addresses in its settings.";
    let err = wire::read_response(format!(r#"{{"err":"{refusal}"}}"#).into_bytes()).unwrap_err();
    assert_eq!(err, refusal);
    assert!(wire::read_response(br#"{"ok":{"status":200,"body":"\x"}}"#.to_vec()).is_err());
}

#[test]
fn arrays_are_read_one_element_at_a_time() {
    let mut seen = Vec::new();
    for_each_in_array::<u32>("[3, 1, 2]", |n| seen.push(n)).unwrap();
    assert_eq!(seen, [3, 1, 2]);
    assert!(for_each_in_array::<u32>("{\"a\": 1}", |_| {}).is_err());
}

fn programme(channel: &str, start: i64) -> Item {
    Item { id: format!("{channel}:{start}"), kind: ItemKind::Schedule, channel_id: Some(channel.into()), start_ms: Some(start), ..Default::default() }
}

#[test]
fn the_schedule_budget_is_shared_between_channels() {
    let mut items = Vec::new();
    for start in (0..100).rev() {
        items.push(programme("busy", start));
    }
    for start in 0..3 {
        items.push(programme("quiet", start * 10));
        items.push(programme("quiet", start * 10));
    }
    items.push(programme("other", 50));
    let kept = fit_schedule(items, 10);
    assert_eq!(kept.len(), 10);
    let starts = |c: &str| kept.iter().filter(|i| i.channel_id.as_deref() == Some(c)).map(|i| i.start_ms.unwrap()).collect::<Vec<_>>();
    assert_eq!(starts("quiet"), [0, 10, 20]);
    assert_eq!(starts("other"), [50]);
    assert_eq!(starts("busy"), [0, 1, 2, 3, 4, 5]);
    assert_eq!(fair_share(&[100, 3, 1], 10), 6);
    assert_eq!(fair_share(&[5, 5], 100), 5);
    assert_eq!(fair_share(&[], 10), 0);
    assert!(fit_schedule(vec![programme("a", 1)], 0).is_empty());
}

#[test]
fn leftover_places_go_to_the_earliest_programmes() {
    let items = vec![programme("a", 30), programme("a", 0), programme("b", 5), programme("b", 10), programme("c", 7), programme("c", 20)];
    let kept = fit_schedule(items, 5);
    let mut ids: Vec<String> = kept.into_iter().map(|i| i.id).collect();
    ids.sort();
    assert_eq!(ids, ["a:0", "b:10", "b:5", "c:20", "c:7"]);
}

#[test]
fn with_fewer_places_than_channels_the_first_channels_get_them() {
    let items = vec![programme("a", 30), programme("a", 40), programme("b", 20), programme("c", 0)];
    let ids: Vec<String> = fit_schedule(items, 2).into_iter().map(|i| i.id).collect();
    assert_eq!(ids, ["a:30", "b:20"]);
}

#[test]
fn a_long_schedule_is_trimmed_as_it_arrives() {
    let mut budget = ScheduleBudget::new(30);
    for start in 0..1000 {
        for channel in ["a", "b", "c"] {
            budget.push(programme(channel, 1000 - start));
        }
        assert!(budget.held <= 2 * 30 + 3 + 256);
    }
    budget.push(programme("d", 5));
    let kept = budget.finish();
    assert_eq!(kept.len(), 30);
    let starts = |c: &str| kept.iter().filter(|i| i.channel_id.as_deref() == Some(c)).map(|i| i.start_ms.unwrap()).collect::<Vec<_>>();
    assert_eq!(starts("d"), [5]);
    assert_eq!(starts("a"), (1..=10).collect::<Vec<_>>()[..starts("a").len()]);
    assert!(starts("a").len() >= 9 && starts("b").len() >= 9);
}

#[test]
fn a_word_at_a_time_finds_what_a_byte_at_a_time_does() {
    let slow = |hay: &[u8], bytes: &[u8]| hay.iter().position(|b| bytes.contains(b));
    // Every length across two words, with the wanted byte at every place and nowhere.
    for len in 0..20 {
        for at in 0..=len {
            let mut hay = vec![b'a'; len];
            if at < len {
                hay[at] = b'<';
            }
            assert_eq!(find_first_of(&hay, b"<"), slow(&hay, b"<"), "{hay:?}");
            assert_eq!(find_first_of(&hay, b">\"<"), slow(&hay, b">\"<"), "{hay:?}");
        }
    }
    // The byte below a wanted one borrows from it and must not be taken for one.
    assert_eq!(find_first_of(&[0x3D, 0x3C, 0x3C, 0x3D, 0x3D, 0x3D, 0x3D, 0x3D], b"<"), Some(1));
    assert_eq!(find_first_of(&[0x3B, 0x3D, 0x3B, 0x3D, 0x3B, 0x3D, 0x3B, 0x3D, 0x3C], b"<"), Some(8));
    // High bytes, zero bytes and several wanted bytes together.
    let text = "naïve — \u{0} \"quoted\" 'single' <tag attr=\"v\">text</tag>\\".as_bytes();
    for from in 0..text.len() {
        for bytes in [&b"<"[..], b">", b"\\", b"\"", b">\"'", b"\0", &[0xC3], &[0xEF, 0x80]] {
            assert_eq!(find_first_of(&text[from..], bytes), slow(&text[from..], bytes), "from {from} for {bytes:?}");
        }
    }
    assert_eq!(find_first_of(b"anything", b""), None);
}

#[test]
fn repeated_ids_are_dropped() {
    let mut items = vec![programme("a", 1), programme("b", 1), programme("a", 1)];
    assert_eq!(dedup_ids(&mut items), 1);
    assert_eq!(items.len(), 2);
}

#[test]
fn a_row_keeps_its_title_beside_an_item_of_the_same_id() {
    let mut items = vec![programme("here", 1), Item::new_row("here", "Kitchen"), Item::new_row("here", "Hall")];
    assert_eq!(dedup_ids(&mut items), 1);
    assert_eq!(items.iter().map(|i| (i.kind == ItemKind::Row, i.title.as_str())).collect::<Vec<_>>().len(), 2);
    assert!(items.iter().any(|i| i.kind == ItemKind::Row && i.title == "Kitchen"));
}
