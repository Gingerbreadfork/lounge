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
fn a_missing_address_says_where_to_add_it() {
    assert_eq!(<NextPvr as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
}

#[test]
fn the_tv_keeps_the_recordings_setting_within_what_the_plugin_reads() {
    let m = <NextPvr as sdk::Plugin>::manifest();
    let s = m.settings.iter().find(|s| s.key == "recordings").unwrap();
    assert_eq!([s.read(Some("500")), s.read(Some("0")), s.read(Some("12")), s.read(None)].map(Option::unwrap), ["100", "1", "12", "30"]);
}

#[test]
fn part_watched_recordings_stay_past_the_rows_limit() {
    let rec = |id: i64, position: i64| -> Recording {
        serde_json::from_value(serde_json::json!({"id": id, "name": "R", "durationSeconds": 1800, "playbackPosition": position})).unwrap()
    };
    let kept = keep_newest(vec![rec(5, 0), rec(4, 0), rec(3, 0), rec(2, 600), rec(1, 0)], 2);
    assert_eq!(kept.iter().map(|r| r.id).collect::<Vec<_>>(), [5, 4, 2]);
}

#[test]
fn the_channels_due_first_are_read_first() {
    assert_eq!(soonest_due(&[10, 5, 5, 20, 0], 2, 2), [4, 2]);
    assert_eq!(soonest_due(&[7, 7, 7, 7], 3, 3), [3, 0, 1]);
    assert!(soonest_due(&[], 0, 4).is_empty());
}

#[test]
fn a_channel_is_due_by_when_it_was_asked_or_when_its_guide_falls_short() {
    let hour = 3_600_000;
    let ends = |end: i64| Cached { name: "News".into(), subtitle: None, season: None, episode: None, start: end - hour, end };
    assert_eq!(due(None, &[], 12 * hour), i64::MIN);
    // An empty answer waits its turn like any other.
    assert_eq!(due(Some(100 * hour), &[], 12 * hour), 106 * hour);
    // A guide reaching well past the window waits as long.
    assert_eq!(due(Some(100 * hour), &[ends(200 * hour)], 12 * hour), 106 * hour);
    // One that covers only four hours of a twelve-hour window is due before either.
    assert_eq!(due(Some(100 * hour), &[ends(103 * hour), ends(104 * hour)], 12 * hour), 92 * hour);
}

#[test]
fn the_asked_times_fit_one_key_for_every_channel_shown() {
    let asked: BTreeMap<i64, i64> = (0..sdk::MAX_ITEMS as i64).map(|n| (i64::MIN + n, 9_999_999_999)).collect();
    assert!(serde_json::to_vec(&asked).unwrap().len() < 256 * 1024);
}

#[test]
fn old_guide_keys_go_a_slice_at_a_time() {
    assert_eq!(move_span(0, 120), (0..120, true));
    assert_eq!(move_span(0, 1_200), (0..500, false));
    assert_eq!(move_span(500, 1_200), (500..1_000, false));
    assert_eq!(move_span(1_000, 1_200), (1_000..1_200, true));
    assert_eq!(move_span(1_500, 1_200), (1_200..1_200, true));
}

fn server() -> Server {
    Server { base: "http://npvr:8866".into(), sid: "S1".into() }
}

#[test]
fn the_login_digest_matches_nextpvr() {
    assert_eq!(md5_hex("0000"), "4a7d1ed414474e4033ac29ccb8653d9b");
    assert_eq!(md5_hex(&format!(":{}:abc", md5_hex("0000"))), md5_hex(":4a7d1ed414474e4033ac29ccb8653d9b:abc"));
}

#[test]
fn channels_resolve_to_live_streams() {
    let list: ChannelList = serde_json::from_str(r#"{"stat": "ok", "channels": [{"channelId": 3, "channelNumber": 7, "channelMinor": 1, "channelName": "ABC", "channelIcon": true}]}"#).unwrap();
    let item = server().channel_item(&list.channels[0]);
    assert_eq!(item.channel_number.as_deref(), Some("7.1"));
    assert_eq!(item.logo.as_deref(), Some("http://npvr:8866/service?method=channel.icon&channel_id=3&sid=S1"));
    assert_eq!(item.action.resolve.as_deref(), Some("live:7.1|ABC"));
}

#[test]
fn listings_land_in_milliseconds_either_way() {
    assert_eq!(ms_from_any(1760800000), 1760800000000);
    assert_eq!(ms_from_any(1760800000000), 1760800000000);
    let l: ListingList = serde_json::from_str(r#"{"listings": [{"id": 1, "name": "News", "start": 1760800000000, "end": 1760803600000, "season": 2, "episode": 5, "description": "Tonight. More."}]}"#).unwrap();
    assert_eq!(l.listings[0].season, Some(2));
}

#[test]
fn recordings_split_into_resume_and_row() {
    let list: RecordingList = serde_json::from_str(r#"{"recordings": [
            {"id": 10, "name": "Film", "status": "ready", "startTimeTicks": 1760700000, "durationSeconds": 7200, "playbackPosition": 1800, "channel": "BBC One"},
            {"id": 11, "name": "Show", "subtitle": "Pilot", "status": "ready", "startTime": "2026-10-17T20:00:00Z", "durationSeconds": 1800, "playbackPosition": 0}
        ]}"#).unwrap();
    let s = server();
    let a = s.recording_item(&list.recordings[0], 2);
    assert_eq!(a.kind, ItemKind::Resume);
    assert_eq!(a.progress, Some(0.25));
    assert_eq!(a.action.resolve.as_deref(), Some("rec:10@1800000|Film"));
    assert_eq!(a.last_used_ms, None);
    let b = s.recording_item(&list.recordings[1], 1);
    assert_eq!(b.kind, ItemKind::Program);
    assert_eq!(b.added_ms, sdk::parse_iso8601("2026-10-17T20:00:00Z"));
    assert!(b.is_new);
}

#[test]
fn watching_is_dated_when_the_position_moves() {
    let mut w = Watched { first: true, ..Default::default() };
    assert_eq!(w.observe(10, 1800, 1_000, 500), Some(500));
    let mut w = Watched { seen: w.now, ..Default::default() };
    assert_eq!(w.observe(10, 1800, 2_000, 500), Some(500));
    let mut w = Watched { seen: w.now, ..Default::default() };
    assert_eq!(w.observe(10, 2400, 3_000, 500), Some(3_000));
    let mut w = Watched { seen: w.now, ..Default::default() };
    assert_eq!(w.observe(10, 2400, 4_000, 500), Some(3_000));
    assert_eq!(w.observe(11, 60, 4_000, 700), None);
    // A later refresh with nothing part-watched before still dates a new one by now, not by when it was recorded.
    assert_eq!(Watched::default().observe(12, 60, 5_000, 700), None);
    let json = serde_json::to_string(&Watched { seen: w.now, ..Default::default() }).unwrap();
    let back: Watched = serde_json::from_str(&json).unwrap();
    assert_eq!(back.seen[&10], (2400, Some(3_000)));
}

fn listing(start_s: i64, description: &str) -> Cached {
    Cached::from_listing(&Listing { id: 1, name: "News".into(), subtitle: None, description: Some(description.into()), start: start_s, end: start_s + 1800, season: Some(2), episode: None }).unwrap()
}

#[test]
fn the_guide_lives_in_a_fixed_number_of_keys() {
    let channels: Vec<Channel> = (0..600).map(|i| Channel { channel_id: i, channel_number: i, channel_name: format!("C{i}"), ..Default::default() }).collect();
    let mut cache = GuideCache::empty();
    for c in &channels {
        cache.put(c.channel_id, (0..60).map(|n| listing(1_760_800_000 + n * 1800, &format!("{} Tonight. Later.", "Long words ".repeat(20)))).collect());
    }
    cache.put(-5, vec![listing(1_760_800_000, "x")]);
    assert_eq!(cache.parts.len(), GUIDE_KEYS as usize);
    assert!(cache.get(7)[0].subtitle.as_ref().is_some_and(|s| s.chars().count() <= 120));
    assert_eq!(cache.get(7)[0].to_item(7).id, "prog:7:1760800000000");
    let now = 1_760_800_000_000 + 3_600_000;
    for n in 0..GUIDE_KEYS as usize {
        let bytes = cache.encode(n, &channels, now);
        assert!(bytes.len() <= GUIDE_KEY_BYTES, "part {n}: {}", bytes.len());
        let back: BTreeMap<i64, Vec<Cached>> = serde_json::from_slice(&bytes).unwrap();
        assert!(back.values().all(|l| !l.is_empty() && l.iter().all(|x| x.end > now)));
        assert!(!back.contains_key(&-5));
    }
}

const BASE: &str = "http://npvr:8866";
const T0: i64 = 1_765_000_800_000;
const HALF_HOUR: i64 = 1_800_000;

fn service(method: &str, params: &str) -> String {
    format!("{BASE}/service?method={method}&sid=S1{params}&format=json")
}

/// A signed-in server with these channels.
fn stand_in(ids: &[i64]) -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<NextPvr>();
    let channels: Vec<_> = ids.iter().map(|id| serde_json::json!({"channelId": id, "channelNumber": id, "channelName": format!("C{id}")})).collect();
    tv.set("server", BASE)
        .keep(SESSION_KEY, format!(r#"{{"base":"{BASE}","sid":"S1"}}"#))
        .answer(&service("session.verify", ""), r#"{"stat":"ok"}"#)
        .answer(&service("channel.list", ""), &serde_json::json!({"channels": channels}).to_string())
        .answer(&service("recording.list", "&filter=ready"), r#"{"recordings":[]}"#);
    tv
}

/// The address of one channel's guide asked for at `now` with a twelve-hour window.
fn guide_url(id: i64, now: i64) -> String {
    let start_s = (now - 3_600_000) / 1000 / 300 * 300;
    let end_s = (now + 12 * 3_600_000) / 1000 / 300 * 300;
    service("channel.listings", &format!("&channel_id={id}&start={start_s}&end={end_s}"))
}

/// A guide of `halves` half-hour programmes from an hour before `now`.
fn guide(now: i64, halves: i64) -> String {
    let start_s = (now - 3_600_000) / 1000 / 300 * 300;
    let listings: Vec<_> = (0..halves).map(|n| serde_json::json!({"id": n, "name": "News", "start": start_s + n * 1800, "end": start_s + (n + 1) * 1800})).collect();
    serde_json::json!({"listings": listings}).to_string()
}

/// Answers every channel's guide at `now`: four hours of programmes for `listed`, nothing for the rest.
fn answer_guides(tv: &sdk::testing::Host, ids: &[i64], listed: &[i64], now: i64) {
    for id in ids {
        tv.answer(&guide_url(*id, now), &guide(now, if listed.contains(id) { 10 } else { 0 }));
    }
}

fn on_now(items: &[Item], id: i64, now: i64) -> bool {
    items.iter().any(|i| i.kind == ItemKind::Schedule && i.channel_id == Some(id.to_string()) && i.start_ms <= Some(now) && i.end_ms > Some(now))
}

fn asked_for(tv: &sdk::testing::Host, from: usize) -> Vec<i64> {
    tv.requests()[from..]
        .iter()
        .filter_map(|r| r.url.split("&channel_id=").nth(1))
        .filter_map(|rest| rest.split('&').next()?.parse().ok())
        .collect()
}

fn refresh_at(tv: &sdk::testing::Host, now: i64) -> Vec<Item> {
    tv.at(now);
    <NextPvr as sdk::Plugin>::refresh(&RefreshContext { now_ms: now, window_hours: 12, ..Default::default() }).unwrap()
}

#[test]
fn a_recordings_setting_with_a_fraction_counts_its_whole_part() {
    let tv = stand_in(&[1]);
    let recs: Vec<_> = (1..=3).map(|i| serde_json::json!({"id": i, "name": format!("R{i}"), "status": "ready", "startTimeTicks": 1_760_000_000 + i, "durationSeconds": 1800})).collect();
    tv.set("recordings", "2.5").answer(&service("recording.list", "&filter=ready"), &serde_json::json!({"recordings": recs}).to_string());
    answer_guides(&tv, &[1], &[], T0);
    // The stand-in gives its empty list once more first.
    refresh_at(&tv, T0);
    let items = refresh_at(&tv, T0);
    assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("recordings")).count(), 2);
}

#[test]
fn channels_with_a_guide_keep_being_read_past_many_empty_ones() {
    let empty: Vec<i64> = (1..=60).collect();
    let listed: Vec<i64> = (101..=110).collect();
    let mut ids: Vec<i64> = empty.iter().chain(&listed).copied().collect();
    let tv = stand_in(&ids);
    let mut times_asked: BTreeMap<i64, usize> = BTreeMap::new();
    for r in 0..20 {
        let now = T0 + r * HALF_HOUR;
        if r == 9 {
            // A channel added on the server is read at the next refresh. The stand-in gives the
            // old list once more first, so it reaches the plugin at refresh 10.
            ids.push(200);
            tv.answer(&service("channel.list", ""), &serde_json::json!({"channels": ids.iter().map(|id| serde_json::json!({"channelId": id, "channelNumber": id, "channelName": format!("C{id}")})).collect::<Vec<_>>()}).to_string());
        }
        answer_guides(&tv, &ids, &listed, now);
        let before = tv.requests().len();
        let items = refresh_at(&tv, now);
        let asked = asked_for(&tv, before);
        assert!(asked.len() <= LISTING_FETCHES, "refresh {r} asked for {} guides", asked.len());
        if r == 10 {
            assert!(asked.contains(&200), "the new channel waited");
        }
        for id in &asked {
            *times_asked.entry(*id).or_default() += 1;
        }
        if r == 0 {
            continue;
        }
        for id in &listed {
            assert!(on_now(&items, *id, now), "refresh {r}: channel {id} has a gap in its guide");
        }
    }
    // Empty channels still take their turn.
    assert!(empty.iter().all(|id| times_asked.get(id).copied().unwrap_or(0) >= 3), "{times_asked:?}");
    assert!(tv.kept(ASKED_KEY).is_some_and(|v| v.len() < 256 * 1024));
}

#[test]
fn a_store_from_before_the_asked_times_still_refreshes() {
    let empty: Vec<i64> = (1..=60).collect();
    let listed: Vec<i64> = (101..=110).collect();
    let ids: Vec<i64> = empty.iter().chain(&listed).copied().collect();
    let tv = stand_in(&ids);
    // A store with every channel's guide kept, empty ones as [], and no asked times.
    let mut cache = GuideCache::empty();
    for id in &empty {
        cache.put(*id, Vec::new());
    }
    for id in &listed {
        cache.put(*id, vec![Cached { name: "News".into(), subtitle: None, season: None, episode: None, start: T0 - HALF_HOUR, end: T0 + 2 * HALF_HOUR }]);
    }
    let channels: Vec<Channel> = ids.iter().map(|&id| Channel { channel_id: id, ..Default::default() }).collect();
    for n in 0..GUIDE_KEYS as usize {
        tv.keep(&GuideCache::key(n), cache.encode(n, &channels, T0));
    }
    tv.keep(GUIDE_MOVED_KEY, "1").keep(CURSOR_KEY, "0");
    for (r, asked) in [None, Some("not json")].into_iter().enumerate() {
        let now = T0 + r as i64 * HALF_HOUR;
        if let Some(v) = asked {
            tv.keep(ASKED_KEY, v);
        }
        answer_guides(&tv, &ids, &listed, now);
        let before = tv.requests().len();
        refresh_at(&tv, now);
        let asked = asked_for(&tv, before);
        assert!(listed.iter().all(|id| asked.contains(id)), "refresh {r}: {asked:?}");
    }
}

#[test]
fn every_guide_is_read_again_once_the_clock_comes_back() {
    let ids: Vec<i64> = (1..=120).collect();
    let tv = stand_in(&ids);
    // One refresh at the right time, then one with the clock a day ahead.
    for now in [T0, T0 + 24 * 3_600_000] {
        answer_guides(&tv, &ids, &ids, now);
        refresh_at(&tv, now);
    }
    let mut read = std::collections::BTreeSet::new();
    for r in 1..=3 {
        let now = T0 + r * HALF_HOUR;
        answer_guides(&tv, &ids, &ids, now);
        let before = tv.requests().len();
        let items = refresh_at(&tv, now);
        read.extend(asked_for(&tv, before));
        if r == 3 {
            let gaps: Vec<_> = ids.iter().filter(|id| !on_now(&items, **id, now)).collect();
            assert!(gaps.is_empty(), "nothing on now for {} channels: {gaps:?}", gaps.len());
        }
    }
    assert_eq!(read.len(), ids.len());
}

/// Sixty channels with a day's guide, where 41 to 48 answer with `fail` at the first refresh.
/// Gives the channels whose guide was asked for at the second refresh.
fn asked_after_failing(fail: impl Fn(&sdk::testing::Host, &str)) -> Vec<i64> {
    let ids: Vec<i64> = (1..=60).collect();
    let tv = stand_in(&ids);
    for id in &ids {
        if (41..=48).contains(id) {
            fail(&tv, &guide_url(*id, T0));
        } else {
            tv.answer(&guide_url(*id, T0), &guide(T0, 48));
        }
    }
    refresh_at(&tv, T0);
    assert_eq!(asked_for(&tv, 0), (1..=48).collect::<Vec<_>>());
    for id in &ids {
        tv.answer(&guide_url(*id, T0 + HALF_HOUR), &guide(T0 + HALF_HOUR, 48));
    }
    let before = tv.requests().len();
    refresh_at(&tv, T0 + HALF_HOUR);
    asked_for(&tv, before)
}

#[test]
fn a_channel_the_refresh_had_no_fetch_left_for_is_read_at_the_next() {
    let asked = asked_after_failing(|tv, url| {
        tv.fail("GET", url, host::BUDGET_SPENT);
    });
    assert!((41..=48).all(|id| asked.contains(&id)), "{asked:?}");
}

#[test]
fn a_guide_that_did_not_come_is_asked_for_at_the_next_refresh() {
    let failures: [(&str, &dyn Fn(&sdk::testing::Host, &str)); 3] = [
        ("an error", &|tv, url| {
            tv.answer_with("GET", url, sdk::HttpResponse { status: 500, ..Default::default() });
        }),
        ("an unreadable answer", &|tv, url| {
            tv.answer(url, "<html>");
        }),
        ("no answer", &|tv, url| {
            tv.fail("GET", url, "timed out");
        }),
    ];
    for (what, fail) in failures {
        let asked = asked_after_failing(fail);
        assert!((41..=48).all(|id| asked.contains(&id)), "after {what}: {asked:?}");
    }
}

#[test]
fn channels_that_always_fail_leave_room_for_the_rest() {
    let failing: Vec<i64> = (1..=60).collect();
    let listed: Vec<i64> = (61..=100).collect();
    let ids: Vec<i64> = failing.iter().chain(&listed).copied().collect();
    let tv = stand_in(&ids);
    let mut times_asked: BTreeMap<i64, usize> = BTreeMap::new();
    for r in 0..32 {
        let now = T0 + r * HALF_HOUR;
        for id in &failing {
            tv.answer_with("GET", &guide_url(*id, now), sdk::HttpResponse { status: 500, ..Default::default() });
        }
        for id in &listed {
            tv.answer(&guide_url(*id, now), &guide(now, 48));
        }
        let before = tv.requests().len();
        let items = refresh_at(&tv, now);
        for id in asked_for(&tv, before) {
            *times_asked.entry(id).or_default() += 1;
        }
        if r >= 2 {
            assert!(listed.iter().all(|id| on_now(&items, *id, now)), "refresh {r}");
        }
    }
    // Sixteen hours in, each guide that comes was read again after six hours.
    assert!(listed.iter().all(|id| times_asked.get(id).copied().unwrap_or(0) >= 2), "{times_asked:?}");
    assert!(failing.iter().all(|id| times_asked.get(id).copied().unwrap_or(0) >= 10), "{times_asked:?}");
}
