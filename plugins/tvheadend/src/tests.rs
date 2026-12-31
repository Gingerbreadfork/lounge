use super::*;

#[test]
fn a_long_synopsis_is_cut_between_words() {
    assert_eq!(first_sentence("Tonight. And more."), "Tonight.");
    assert_eq!(first_sentence(" A short one with no end "), "A short one with no end");
    let long = format!("{} unfinished", "word ".repeat(23));
    let cut = first_sentence(&long);
    assert_eq!(cut, format!("{}…", "word ".repeat(23).trim_end()));
    assert_eq!(first_sentence(&format!("{}\u{a0}éééééé tail", "é".repeat(115))), format!("{}…", "é".repeat(115)));
    assert_eq!(first_sentence(&"word\n".repeat(30)), format!("{}…", "word\n".repeat(24).trim_end()));
    assert_eq!(first_sentence(&"word\t".repeat(30)), format!("{}…", "word\t".repeat(24).trim_end()));
    // Letters are counted, however many bytes each takes.
    assert_eq!(first_sentence(&"é".repeat(120)), "é".repeat(120));
    assert_eq!(first_sentence("今晚播出。明天重播。"), "今晚播出。");
    assert_eq!(first_sentence(&format!("BBC {}", "地球".repeat(100))), format!("BBC {}地…", "地球".repeat(57)));
    assert_eq!(first_sentence(&"слово ".repeat(30)), format!("{}…", "слово ".repeat(20).trim_end()));
    assert_eq!(first_sentence(&format!("{}. Потом.", "слово ".repeat(15).trim_end())), format!("{}.", "слово ".repeat(15).trim_end()));
    let one_word = "x".repeat(119) + "éé";
    assert_eq!(first_sentence(&one_word), "x".repeat(119) + "…");
    assert_eq!(first_sentence(&"x".repeat(200)), "x".repeat(119) + "…");
    assert!(first_sentence(&"Long words ".repeat(20)).chars().count() <= 120);
    let late_end = format!("{}. After.", "word ".repeat(30).trim_end());
    assert!(first_sentence(&late_end).ends_with("word…"));
}

#[test]
fn search_keeps_each_programmes_first_airing_and_says_when() {
    let ev = |title: &str, channel: &str, start: i64| -> Event {
        serde_json::from_value(serde_json::json!({"channelUuid": channel, "channelName": "BBC One", "title": title, "start": start, "stop": start + 1800})).unwrap()
    };
    let kept = first_airings(vec![ev("News", "c1", 100), ev("news", "c1", 200), ev("News", "c2", 300), ev("Quiz", "c1", 400)], 10);
    assert_eq!(kept.iter().map(|e| (e.channel_uuid.as_str(), e.start)).collect::<Vec<_>>(), [("c1", 100), ("c2", 300), ("c1", 400)]);
    assert_eq!(airs(1_000, 5_000), "On now");
    assert_eq!(airs(20 * 60_000, 0), "Starts in 20 minutes");
    assert_eq!(airs(3_600_000, 0), "Starts in 1 hour");
    assert_eq!(airs(3 * 3_600_000 + 60_000, 0), "Starts in 3 hours");
    assert_eq!(airs(86_400_000, 0), "Starts in 1 day");
    assert_eq!(airs(3 * 86_400_000, 0), "Starts in 3 days");
    let item = server().search_item(&ev("News", "c1", 0), 0);
    assert_eq!(item.subtitle.as_deref(), Some("On now, BBC One"));
    assert_eq!(item.action.title.as_deref(), Some("News"));
}

#[test]
fn a_result_for_a_later_programme_says_that_a_press_opens_the_channel_now() {
    let ev = |channel: Option<&str>| -> Event { serde_json::from_value(serde_json::json!({"channelUuid": "c1", "channelName": channel, "title": "Quiz", "start": 1200, "stop": 3000})).unwrap() };
    let item = server().search_item(&ev(Some("BBC One")), 0);
    assert_eq!(item.subtitle.as_deref(), Some("Starts in 20 minutes, BBC One. Opens the channel now."));
    // What plays is the channel, so the player is told its name.
    assert_eq!((item.title.as_str(), item.action.title.as_deref()), ("Quiz", Some("BBC One")));
    assert_eq!(item.action.play.as_deref(), Some("http://tvh:9981/stream/channel/c1?profile=pass&auth=tok"));
    let unnamed = server().search_item(&ev(None), 0);
    assert_eq!((unnamed.subtitle.as_deref(), unnamed.action.title.as_deref()), (Some("Starts in 20 minutes. Opens the channel now."), Some("Quiz")));
    // Once it has started, a press opens the programme itself.
    let started = server().search_item(&ev(Some("BBC One")), 1_200_000);
    assert_eq!((started.subtitle.as_deref(), started.action.title.as_deref()), (Some("On now, BBC One"), Some("Quiz")));
}

fn server() -> Server {
    Server { base: "http://tvh:9981".into(), login: Some(("me".into(), "pw".into())), auth: RefCell::new(None), url_auth: "auth=tok".into(), profile: "pass".into(), tag: None }
}

#[test]
fn base64_matches_the_standard() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"me:pw"), "bWU6cHc=");
}

#[test]
fn subchannel_numbers_keep_their_minor_part() {
    let grid: Grid<Channel> = serde_json::from_str(
        r#"{"entries": [
                {"uuid": "a", "name": "KQED", "number": "7.1"},
                {"uuid": "b", "name": "Two", "number": 2},
                {"uuid": "c", "name": "Unnumbered", "number": 0},
                {"uuid": "d", "name": "Missing"},
                {"uuid": "e", "name": "Odd", "number": true}]}"#,
    )
    .unwrap();
    let numbers: Vec<Option<&str>> = grid.entries.iter().map(|c| c.number.as_deref()).collect();
    assert_eq!(numbers, vec![Some("7.1"), Some("2"), None, None, None]);
}

#[test]
fn channels_and_events_turn_into_items() {
    let grid: Grid<Channel> = serde_json::from_str(r#"{"entries": [{"uuid": "u1", "name": "BBC One", "number": 1, "enabled": true, "icon_public_url": "imagecache/5", "tags": ["t1"]}], "total": 1}"#).unwrap();
    let s = server();
    let ch = s.channel_item(&grid.entries[0]);
    assert_eq!(ch.kind, ItemKind::Channel);
    assert_eq!(ch.channel_number.as_deref(), Some("1"));
    assert_eq!(ch.logo.as_deref(), Some("http://tvh:9981/imagecache/5?auth=tok"));
    assert_eq!(ch.action.play.as_deref(), Some("http://tvh:9981/stream/channel/u1?profile=pass&auth=tok"));
    let events: Grid<Event> = serde_json::from_str(r#"{"entries": [{"eventId": 7, "channelUuid": "u1", "channelName": "BBC One", "channelNumber": "1", "start": 1760800000, "stop": 1760803600, "title": "News", "summary": "Tonight.", "seasonNumber": 3, "episodeNumber": 9, "image": "https://img/news.jpg"}]}"#).unwrap();
    let e = s.event_item(&events.entries[0], None);
    assert_eq!(e.kind, ItemKind::Schedule);
    assert_eq!((e.start_ms, e.end_ms), (Some(1760800000000), Some(1760803600000)));
    assert_eq!((e.season.as_deref(), e.episode.as_deref()), (Some("3"), Some("9")));
    assert_eq!(e.subtitle.as_deref(), Some("Tonight."));
    assert!(e.action.is_empty());
    let found = s.event_item(&events.entries[0], Some(ItemKind::Program));
    assert_eq!(found.kind, ItemKind::Program);
    assert!(found.action.play.is_some());
}

#[test]
fn recordings_play_the_dvr_file() {
    let grid: Grid<Recording> = serde_json::from_str(r#"{"entries": [{"uuid": "r1", "disp_title": "Film", "disp_subtitle": "", "start": 1760800000, "stop": 1760807200, "channelname": "BBC Two", "url": "dvrfile/r1"}]}"#).unwrap();
    let r = server().recording_item(&grid.entries[0], 1);
    assert_eq!(r.subtitle.as_deref(), Some("BBC Two"));
    assert_eq!(r.duration_ms, Some(7_200_000));
    assert_eq!(r.action.play.as_deref(), Some("http://tvh:9981/dvrfile/r1?auth=tok"));
    assert_eq!(r.row.as_deref(), Some("recordings"));
}

fn digest(header: &str) -> Challenge {
    match read_challenge(header) {
        Ok(Some(Auth::Digest(c))) => c,
        other => panic!("{header}: {other:?}"),
    }
}

#[test]
fn digest_answers_match_the_rfc_examples() {
    let mut c = digest(r#"Digest realm="testrealm@host.com", qop="auth,auth-int", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#);
    c.count = 1;
    let answer = c.answer("Mufasa", "Circle Of Life", "GET", "/dir/index.html", "0a4f113b");
    assert!(answer.contains(r#"response="6629fae49393a05397450978507c4ef1""#), "{answer}");
    assert!(answer.contains(r#"qop=auth, nc=00000001, cnonce="0a4f113b""#));
    assert!(answer.ends_with(r#"opaque="5ccc069c403ebaf9f0171e9517f40e41""#));

    let mut c = digest(r#"Digest realm="http-auth@example.org", qop="auth, auth-int", algorithm=SHA-256, nonce="7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v", opaque="FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS", Digest realm="http-auth@example.org", qop="auth, auth-int", algorithm=MD5, nonce="7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v", opaque="FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS""#);
    c.count = 1;
    let answer = c.answer("Mufasa", "Circle of Life", "GET", "/dir/index.html", "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ");
    assert!(answer.contains(r#"response="8ca523f5e9506fed4657c9700eebdbec""#), "{answer}");
}

#[test]
fn challenges_in_every_shape_tvheadend_sends() {
    let c = digest(r#"Digest realm="tvheadend", qop=auth, nonce="0123abcd", opaque="ffee""#);
    assert_eq!((c.realm.as_str(), c.nonce.as_str(), c.opaque.as_deref(), c.qop_auth, c.sess), ("tvheadend", "0123abcd", Some("ffee"), true, false));
    let legacy = digest(r#"Digest realm="tvheadend", nonce="n""#);
    assert!(!legacy.qop_auth);
    assert!(!legacy.answer("me", "pw", "GET", "/api", "c").contains("qop="));
    assert!(digest(r#"Digest realm="r", nonce="n", algorithm=MD5-sess, qop="auth""#).sess);
    assert_eq!(read_challenge(r#"Basic realm="tvheadend""#), Ok(Some(Auth::Basic)));
    assert!(matches!(read_challenge(r#"Basic realm="x", Digest realm="x", nonce="n""#), Ok(Some(Auth::Digest(_)))));
    assert_eq!(read_challenge(""), Ok(None));
    assert!(read_challenge(r#"Digest realm="tvheadend", qop=auth, algorithm=SHA-256, nonce="n""#).unwrap_err().contains("SHA-256"));
    assert_eq!(read_challenge(r#"Digest realm="x", algorithm=SHA-256, nonce="n", Basic realm="x""#), Ok(Some(Auth::Basic)));
    assert_eq!(digest(r#"Digest realm="a \"b\" c", nonce="n,1""#).realm, r#"a "b" c"#);
}

#[test]
fn requests_answer_the_last_challenge() {
    let s = server();
    assert!(!s.request("http://tvh:9981/api/x").headers.contains_key("Authorization"));
    *s.auth.borrow_mut() = Some(Auth::Basic);
    assert_eq!(s.request("http://tvh:9981/api/x").headers["Authorization"], format!("Basic {}", base64(b"me:pw")));
    *s.auth.borrow_mut() = read_challenge(r#"Digest realm="tvheadend", qop=auth, nonce="abc""#).unwrap();
    let first = s.request("http://tvh:9981/tvh/api/epg/events/grid?start=0&limit=1000").headers["Authorization"].clone();
    let second = s.request("http://tvh:9981/api/x").headers["Authorization"].clone();
    assert!(first.contains(r#"uri="/tvh/api/epg/events/grid?start=0&limit=1000""#) && first.contains("nc=00000001"), "{first}");
    assert!(second.contains("nc=00000002"));
    assert_eq!(s.rejected(), "Tvheadend rejected the username or password. Check them in the plugin's settings.");
    *s.auth.borrow_mut() = None;
    assert_eq!(s.rejected(), "Tvheadend refused the request without saying how to sign in. In Tvheadend's general settings, check the authentication type.");
    assert_eq!(request_target("http://host"), "/");
    let anonymous = Server { login: None, ..server() };
    assert_eq!(anonymous.rejected(), "Tvheadend wants a username and password. Enter them in the plugin's settings.");
}

#[test]
fn a_missing_address_says_where_to_add_it() {
    assert_eq!(<Tvheadend as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
}

const BASE: &str = "http://tvh:9981";
const GUIDE: &str = "/api/epg/events/grid?start=0&limit=1000&sort=start&dir=ASC";

/// A server with one channel tagged TV, and the plugin set to that tag.
fn tagged() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Tvheadend>();
    tv.set("server", BASE)
        .set("tag", "tv")
        .answer(&format!("{BASE}/api/channeltag/grid?limit=500"), r#"{"entries": [{"uuid": "t1", "name": "TV"}]}"#)
        .answer(&format!("{BASE}/api/channel/grid?limit=2000&sort=number&dir=asc"), r#"{"entries": [{"uuid": "u1", "name": "BBC One", "tags": ["t1"]}]}"#)
        .answer(&format!("{BASE}{GUIDE}&channelTag=t1"), r#"{"entries": []}"#);
    tv
}

fn searched(tv: &sdk::testing::Host, query: &str) -> Vec<String> {
    let before = tv.requests().len();
    let _ = <Tvheadend as sdk::Plugin>::search(query, 10);
    tv.requests()[before..].iter().map(|r| r.url.trim_start_matches(BASE).to_string()).collect()
}

#[test]
fn a_search_with_a_tag_is_one_request_naming_it() {
    let tv = tagged();
    assert_eq!(searched(&tv, "News"), ["/api/epg/events/grid?title=News&limit=200&sort=start&dir=ASC&channelTag=tv"]);
    tv.set("tag", "Kids TV");
    assert_eq!(searched(&tv, "News"), ["/api/epg/events/grid?title=News&limit=200&sort=start&dir=ASC&channelTag=Kids%20TV"]);
    tv.set("tag", "");
    assert_eq!(searched(&tv, "News"), ["/api/epg/events/grid?title=News&limit=200&sort=start&dir=ASC"]);
}

#[test]
fn a_tag_is_found_in_any_case() {
    let tv = sdk::testing::Host::of::<Tvheadend>();
    tv.set("server", BASE)
        .answer(&format!("{BASE}/api/channeltag/grid?limit=500"), r#"{"entries": [{"uuid": "t1", "name": "Kids TV"}, {"uuid": "t2", "name": "Фильмы"}]}"#)
        .answer(&format!("{BASE}/api/channel/grid?limit=2000&sort=number&dir=asc"), r#"{"entries": [{"uuid": "u1", "name": "CBBC", "tags": ["t1"]}, {"uuid": "u2", "name": "Кинопоказ", "tags": ["t2"]}]}"#)
        .answer(&format!("{BASE}{GUIDE}&channelTag=t1"), r#"{"entries": []}"#)
        .answer(&format!("{BASE}{GUIDE}&channelTag=t2"), r#"{"entries": []}"#);
    for (typed, channel) in [("kids tv", "CBBC"), ("фильмы", "Кинопоказ")] {
        tv.set("tag", typed);
        let items = <Tvheadend as sdk::Plugin>::refresh(&RefreshContext { now_ms: 360_000_000, window_hours: 12, ..Default::default() }).unwrap();
        assert_eq!(items.iter().filter(|i| i.kind == ItemKind::Channel).map(|i| i.title.as_str()).collect::<Vec<_>>(), [channel], "{typed}");
    }
    // The server itself would not find the tag by this name, so a search gives its id.
    assert_eq!(searched(&tv, "News"), ["/api/channeltag/grid?limit=500", "/api/epg/events/grid?title=News&limit=200&sort=start&dir=ASC&channelTag=t2"]);
}

#[test]
fn search_matches_what_was_typed_literally() {
    let tv = tagged();
    tv.set("tag", "");
    assert_eq!(searched(&tv, "C++"), ["/api/epg/events/grid?title=C%5C%2B%5C%2B&limit=200&sort=start&dir=ASC"]);
    assert_eq!(literal("(500) Days of Summer"), r"\(500\) Days of Summer");
    assert_eq!(literal(r"a.b*c?d^e$f|g[h]i{j}k\l-m/n"), r"a\.b\*c\?d\^e\$f\|g\[h\]i\{j\}k\\l\-m\/n");
    assert_eq!(literal("Café"), "Café");
}

#[test]
fn a_guide_that_fails_keeps_the_last_one_but_does_not_hold_back_a_changed_setting() {
    let tv = sdk::testing::Host::of::<Tvheadend>();
    let hour = 3_600_000;
    // The guide comes once, and then fails while the channels still come.
    tv.set("server", BASE)
        .answer(&format!("{BASE}/api/channel/grid?limit=2000&sort=number&dir=asc"), r#"{"entries": [{"uuid": "u1", "name": "BBC One"}]}"#)
        .answer(&format!("{BASE}{GUIDE}"), r#"{"entries": []}"#)
        .fail("GET", &format!("{BASE}{GUIDE}"), "Nothing answered.");
    let refresh = || <Tvheadend as sdk::Plugin>::refresh(&RefreshContext { now_ms: 100 * hour, window_hours: 12, ..Default::default() });
    let plays = || refresh().map(|items| format!("{:?}", items[0].action));
    assert!(plays().unwrap().contains("profile=pass"));
    assert_eq!(refresh().err().as_deref(), Some(sdk::GUIDE_KEPT));
    // A stream profile chosen meanwhile reaches the channels all the same.
    tv.set("profile", "webtv-h264");
    assert!(plays().unwrap().contains("profile=webtv-h264"));
    // And so does going back, since the kept guide is on show no longer.
    tv.set("profile", "");
    assert!(plays().unwrap().contains("profile=pass"));
}

#[test]
fn a_username_without_a_token_is_said_on_the_plugin_s_page() {
    let channels = format!("{BASE}/api/channel/grid?limit=2000&sort=number&dir=asc");
    // A server that asks who is there when `locked`, and one that lets anyone in.
    let server = |locked: bool| {
        let tv = sdk::testing::Host::of::<Tvheadend>();
        tv.set("server", BASE).set("username", "me").set("password", "pw");
        if locked {
            tv.answer_with("GET", &channels, sdk::HttpResponse { status: 401, headers: [("WWW-Authenticate".to_string(), "Basic realm=\"tvheadend\"".to_string())].into(), ..Default::default() });
        }
        tv.answer(&channels, r#"{"entries": [{"uuid": "u1", "name": "BBC One"}]}"#).answer(&format!("{BASE}{GUIDE}"), r#"{"entries": []}"#);
        tv
    };
    let refresh = || <Tvheadend as sdk::Plugin>::refresh(&RefreshContext { window_hours: 12, ..Default::default() }).map(|items| items.len());
    let note = |tv: &sdk::testing::Host| tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());

    let tv = server(true);
    assert_eq!(refresh(), Ok(1));
    assert_eq!(note(&tv).as_deref(), Some("Without a persistent auth token, Tvheadend may refuse the streams and pictures the TV asks for. Add the token in the plugin's settings."));
    // A search says nothing of it in the log.
    let _ = <Tvheadend as sdk::Plugin>::search("News", 10);
    assert!(!tv.logs().iter().any(|line| line.contains("token")), "{:?}", tv.logs());
    drop(tv);

    // The token takes the note away.
    let tv = server(true);
    tv.keep(sdk::NOTE_KEY, "Without a persistent auth token").set("token", "tok");
    assert_eq!((refresh(), note(&tv)), (Ok(1), None));
    drop(tv);

    // A server that asks for no password lets the TV in as well, so there is nothing to say.
    let tv = server(false);
    assert_eq!((refresh(), note(&tv)), (Ok(1), None));
}

#[test]
fn the_recordings_shown_follow_the_setting() {
    let tv = tagged();
    let recordings = |n: &str| format!("{BASE}/api/dvr/entry/grid_finished?limit={n}&sort=start&dir=desc");
    tv.answer(&recordings("40"), r#"{"entries": [{"uuid": "r1", "disp_title": "Film"}]}"#).answer(&recordings("5"), r#"{"entries": [{"uuid": "r2", "disp_title": "Show"}]}"#).answer(&recordings("100"), r#"{"entries": [{"uuid": "r3", "disp_title": "Quiz"}]}"#);
    let shown = || -> Vec<String> {
        let items = <Tvheadend as sdk::Plugin>::refresh(&RefreshContext { window_hours: 12, ..Default::default() }).unwrap();
        items.into_iter().filter(|i| i.row.as_deref() == Some("recordings")).map(|i| i.title).collect()
    };
    assert_eq!(shown(), ["Film"]);
    tv.set("recordings", "5");
    assert_eq!(shown(), ["Show"]);
    tv.set("recordings", "5.7");
    assert_eq!(shown(), ["Show"]);
    tv.set("recordings", "5000");
    assert_eq!(shown(), ["Quiz"]);
}

#[test]
fn public_urls_work_without_a_token() {
    let s = Server { url_auth: String::new(), ..server() };
    assert_eq!(s.public_url("/dvrfile/r1"), "http://tvh:9981/dvrfile/r1");
}
