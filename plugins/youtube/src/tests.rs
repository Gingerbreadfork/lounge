use super::*;

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns:media="http://search.yahoo.com/mrss/" xmlns="http://www.w3.org/2005/Atom">
 <title>Marques Brownlee</title>
 <author><name>Marques Brownlee</name><uri>https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ</uri></author>
 <entry>
  <id>yt:video:scwlR0QHGOk</id>
  <yt:videoId>scwlR0QHGOk</yt:videoId>
  <title>The NEW Tesla Roadster: My Honest Reaction</title>
  <author><name>Marques Brownlee</name></author>
  <published>2026-10-17T02:09:23+00:00</published>
  <media:group><media:title>The NEW Tesla Roadster: My Honest Reaction</media:title><media:thumbnail url="https://i4.ytimg.com/vi/scwlR0QHGOk/hqdefault.jpg" width="480" height="360"/></media:group>
 </entry>
 <entry>
  <yt:videoId>sh0rtsVid01</yt:videoId>
  <title>One minute on the new phone</title>
  <link rel="alternate" href="https://www.youtube.com/shorts/sh0rtsVid01"/>
  <published>2026-10-12T10:00:00+00:00</published>
 </entry>
 <entry>
  <yt:videoId>abc123DEF45</yt:videoId>
  <link rel="alternate" href="https://www.youtube.com/watch?v=abc123DEF45"/>
  <title>Second &amp; last, it&#8217;s here</title>
  <author><name>Marques Brownlee</name></author>
  <published>2026-10-10T10:00:00+00:00</published>
 </entry>
</feed>"#;

#[test]
fn feed_entries_are_read_in_order() {
    let v = parse_feed(FEED);
    assert_eq!(v.len(), 3);
    assert_eq!(v[0].id, "scwlR0QHGOk");
    assert_eq!(v[0].title, "The NEW Tesla Roadster: My Honest Reaction");
    assert_eq!(v[0].channel, "Marques Brownlee");
    assert_eq!(v[0].published_ms, 1792202963000);
    assert_eq!(v.iter().map(|v| v.short).collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(v[2].title, "Second & last, it\u{2019}s here");
}

#[test]
fn sources_come_in_every_shape() {
    let s = parse_sources("UCBJycsmduvYEL83R_U4JriQ, https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ/videos\nhttps://www.youtube.com/playlist?list=PLx1234567890abc\nPLx1234567890abc").unwrap();
    assert_eq!(s, vec![Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()), Source::Playlist("PLx1234567890abc".into())]);
    assert_eq!(parse_sources("PLx1234567890abc?si=Zx9").unwrap(), vec![Source::Playlist("PLx1234567890abc".into())]);
    assert_eq!(parse_sources("@one，@two").unwrap(), vec![Source::Named("@one".into()), Source::Named("@two".into())]);
    assert_eq!(parse_sources("not a thing").unwrap_err(), "\"not a thing\" is not a channel or playlist id or link. Check the channels in the plugin's settings.");
    // A line that names a channel may carry other words, as an export's title column does.
    assert_eq!(parse_sources("UCBJycsmduvYEL83R_U4JriQ, not a thing").unwrap(), vec![Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into())]);
}

#[test]
fn handles_and_old_links_are_channels_to_look_up() {
    let s = parse_sources("https://www.youtube.com/@mkbhd/videos\n@Veritasium\nhttps://youtube.com/c/SomeName?si=1\nhttps://www.youtube.com/user/oldname").unwrap();
    assert_eq!(s, vec![Source::Named("@mkbhd".into()), Source::Named("@Veritasium".into()), Source::Named("c/SomeName".into()), Source::Named("user/oldname".into())]);
    assert_eq!(Source::Named("@mkbhd".into()).feed_url(), "https://www.youtube.com/@mkbhd");
    assert_eq!(page_url("@a b"), "https://www.youtube.com/@a%20b");
    assert_eq!(Source::Named("c/x".into()).label(), "channel c/x");
    assert!(parse_sources("@").is_err());
    // Line breaks pasted into a one-line field arrive as spaces.
    let spaced = parse_sources("@one @two https://www.youtube.com/@three").unwrap();
    assert_eq!(spaced, vec![Source::Named("@one".into()), Source::Named("@two".into()), Source::Named("@three".into())]);
}

#[test]
fn a_handle_may_be_in_any_script_typed_or_as_a_link_spells_it() {
    let named = |typed: &str| parse_sources(typed).unwrap();
    let one = |name: &str| vec![Source::Named(name.into())];
    assert_eq!(named("@Müller"), one("@Müller"));
    assert_eq!(named("https://www.youtube.com/@M%C3%BCller/videos?si=1"), one("@Müller"));
    assert_eq!(named("https://www.youtube.com/%40M%c3%bcller"), one("@Müller"));
    assert_eq!(named("https://www.youtube.com/c/%E6%97%A5%E6%9C%AC%E8%AA%9E"), one("c/日本語"));
    assert_eq!(named("@हिन्दी @แม่"), vec![Source::Named("@हिन्दी".into()), Source::Named("@แม่".into())]);
    assert_eq!(named("@日本語、"), one("@日本語"));
    assert_eq!(named("@mkbhd”"), one("@mkbhd"));
    // Bytes that are no letter stay in the name, so it is never read as the shorter one before them.
    assert_eq!(named("https://www.youtube.com/@M%FCller"), one("@M\u{FFFD}ller"));
    assert_eq!(page_url("@日本語"), "https://www.youtube.com/@%E6%97%A5%E6%9C%AC%E8%AA%9E");
}

#[test]
fn a_handle_youtube_does_not_know_leaves_the_other_channels() {
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.set("channels", "@日本語\n@Müller\nUCHnyfMqiRRG1u-2MsSQLbXA").set("days", "0").at(START_MS);
    tv.answer_with("GET", "https://www.youtube.com/@%E6%97%A5%E6%9C%AC%E8%AA%9E", sdk::HttpResponse { status: 404, ..Default::default() });
    tv.answer("https://www.youtube.com/@M%C3%BCller", r#"{"externalId":"UCBJycsmduvYEL83R_U4JriQ"}"#);
    tv.answer("https://www.youtube.com/feeds/videos.xml?channel_id=UCBJycsmduvYEL83R_U4JriQ", FEED);
    tv.answer("https://www.youtube.com/feeds/videos.xml?channel_id=UCHnyfMqiRRG1u-2MsSQLbXA", &FEED.replace("scwlR0QHGOk", "otherVideo1"));
    let items = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap();
    let shown = tiles_of(&items, "new");
    assert!(["video:scwlR0QHGOk", "video:otherVideo1"].iter().all(|id| shown.iter().any(|tile| tile == id)), "{shown:?}");
    assert!(tv.logs().iter().any(|line| line.contains("YouTube has no channel @日本語.")), "{:?}", tv.logs());
    assert_eq!(noted(&tv).as_deref(), Some("YouTube has no channel @日本語. Check the channels in the plugin's settings."));
}

#[test]
fn with_its_last_channel_taken_away_nothing_is_left_on_show() {
    const NOTHING: &str = "Nothing to show yet. Add a channel link or id, or a Google Client ID, in the plugin's settings.";
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.at(START_MS).set("days", "0");
    let refresh = || <YouTube as sdk::Plugin>::refresh(&tv.context());
    assert_eq!((refresh(), noted(&tv).as_deref()), (Ok(Vec::new()), Some(NOTHING)));
    tv.set("channels", "UCBJycsmduvYEL83R_U4JriQ").answer("https://www.youtube.com/feeds/videos.xml?channel_id=UCBJycsmduvYEL83R_U4JriQ", FEED);
    assert!(!refresh().unwrap().is_empty());
    assert_eq!(noted(&tv), None);
    // An error here would leave the channel's videos on the home.
    tv.set("channels", "");
    assert_eq!((refresh(), noted(&tv).as_deref()), (Ok(Vec::new()), Some(NOTHING)));
}

/// What the plugin's page says beside the rows.
fn noted(tv: &sdk::testing::Host) -> Option<String> {
    tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap())
}

#[test]
fn a_channel_with_no_feed_is_named_on_the_plugin_s_page_until_it_comes() {
    let at = |n: i64| <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * 3_600_000, ..Default::default() }).unwrap();
    let gone = || sdk::HttpResponse { status: 404, ..Default::default() };
    let tv = sdk::testing::Host::of::<YouTube>();
    let (mkbhd, other) = (Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()).feed_url(), Source::Channel("UCHnyfMqiRRG1u-2MsSQLbXA".into()).feed_url());
    tv.set("channels", "@mkbhd\nUCHnyfMqiRRG1u-2MsSQLbXA").set("days", "0").at(START_MS);
    tv.answer("https://www.youtube.com/@mkbhd", r#"{"externalId":"UCBJycsmduvYEL83R_U4JriQ"}"#);
    tv.answer_with("GET", &mkbhd, gone()).answer(&mkbhd, FEED).answer(&other, FEED);
    // It is named as the setting has it, not by the id that was looked up.
    assert!(!at(0).is_empty());
    assert_eq!(noted(&tv).as_deref(), Some("YouTube gave no feed for channel @mkbhd. If the id is right, it comes with a later refresh."));
    at(1);
    assert_eq!(noted(&tv), None);
    drop(tv);

    // One far down a long list is told of between its turns as well.
    let tv = sdk::testing::Host::of::<YouTube>();
    let ids: Vec<String> = (0..MAX_FEEDS + 30).map(|n| format!("UC{n:022}")).collect();
    tv.set("channels", &ids.join("\n")).set("days", "0").at(START_MS);
    for (n, id) in ids.iter().enumerate() {
        let url = Source::Channel(id.clone()).feed_url();
        if n == MAX_FEEDS { tv.answer_with("GET", &url, gone()) } else { tv.answer(&url, FEED) };
    }
    let last = Source::Channel(ids[MAX_FEEDS].clone()).feed_url();
    let asked = || tv.requests().iter().filter(|r| r.url == last).count();
    at(0);
    let said = noted(&tv).unwrap();
    assert!(said.contains(&ids[MAX_FEEDS]), "{said}");
    at(1);
    assert_eq!((asked(), noted(&tv)), (1, Some(said)));
}

#[test]
fn a_takeout_export_can_be_pasted_whole() {
    let csv = "Channel Id,Channel Url,Channel Title\nUCBJycsmduvYEL83R_U4JriQ,http://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ,Marques Brownlee\nUCHnyfMqiRRG1u-2MsSQLbXA,http://www.youtube.com/channel/UCHnyfMqiRRG1u-2MsSQLbXA,\"Smith, John\"\n";
    let s = parse_sources(csv).unwrap();
    assert_eq!(s, vec![Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()), Source::Channel("UCHnyfMqiRRG1u-2MsSQLbXA".into())]);
    // A one-line field turns the line breaks into spaces, or drops them.
    assert_eq!(parse_sources(&csv.replace('\n', " ")).unwrap(), s);
    assert_eq!(parse_sources(&csv.replace('\n', "")).unwrap(), s);
    // The export may sit under or above other entries, which are read as well.
    let mixed = vec![Source::Named("@veritasium".into()), Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()), Source::Channel("UCHnyfMqiRRG1u-2MsSQLbXA".into()), Source::Named("@mkbhd".into())];
    assert_eq!(parse_sources(&format!("@veritasium\n{csv}@mkbhd")).unwrap(), mixed);
    assert_eq!(parse_sources(&format!("@veritasium {} @mkbhd", csv.replace('\n', " ").trim())).unwrap(), mixed);
    // Rows without the heading still name their channels, and a title's words name none.
    let rows = "UCBJycsmduvYEL83R_U4JriQ,http://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ,Me@Work UCHnyfMqiRRG1u-2MsSQLbXA,http://www.youtube.com/channel/UCHnyfMqiRRG1u-2MsSQLbXA,Other";
    assert_eq!(parse_sources(rows).unwrap(), s);
}

#[test]
fn a_channel_page_names_its_channel() {
    let page = r#"<html><link rel="canonical" href="https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ"><meta itemprop="identifier" content="UCother000000000000000x">"#;
    assert_eq!(channel_id_in(page).as_deref(), Some("UCBJycsmduvYEL83R_U4JriQ"));
    assert_eq!(channel_id_in(r#"<link rel="canonical" href="https://m.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ/videos">"#).as_deref(), Some("UCBJycsmduvYEL83R_U4JriQ"));
    assert_eq!(channel_id_in(r#"<link rel="canonical" href="https://www.youtube.com/@mkbhd"><meta itemprop="identifier" content="UCBJycsmduvYEL83R_U4JriQ">"#).as_deref(), Some("UCBJycsmduvYEL83R_U4JriQ"));
    assert_eq!(channel_id_in(r#"<link rel="canonical" href="https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ"#), None);
    assert_eq!(channel_id_in(r#"<meta itemprop="identifier" content="UCHnyfMqiRRG1u-2MsSQLbXA">"#).as_deref(), Some("UCHnyfMqiRRG1u-2MsSQLbXA"));
    assert_eq!(channel_id_in(r#"{"externalId":"UCHnyfMqiRRG1u-2MsSQLbXA","channelId":"UCBJycsmduvYEL83R_U4JriQ"}"#).as_deref(), Some("UCHnyfMqiRRG1u-2MsSQLbXA"));
    assert_eq!(channel_id_in(r#"{"channelId":"UCBJycsmduvYEL83R_U4JriQ"}"#), None);
    assert_eq!(channel_id_in("nothing here"), None);
    // A page cut short at its canonical link, or with other letters there, names nothing.
    for cut in ["<link rel=\"canonical\" href=\"", "<link rel=\"canonical\" href=\"\u{e9}\u{e9}\">", "<link rel=\"canonical\" href=\"h", "<link rel=\"canonical\" href=\"\">"] {
        assert_eq!(channel_id_in(cut), None, "{cut}");
    }
}

#[test]
fn a_handle_that_cannot_be_looked_up_is_reported_not_fatal() {
    let mut budget = Budget::new(1);
    let mut failures = Vec::new();
    let sources = resolve_named(vec![Source::Named("@one".into()), Source::Channel("UCx".into()), Source::Named("@two".into())], 0, &mut budget, &mut failures);
    assert_eq!(sources, vec![Source::Channel("UCx".into())]);
    assert_eq!(budget.left(), 0);
    assert_eq!(failures.len(), 2);
    assert_eq!(failures[0].0, "channel @one");
    assert_eq!(failures[1].1, host::BUDGET_SPENT);
}

#[test]
fn feed_urls_point_at_youtube() {
    assert_eq!(Source::Channel("UCx".into()).feed_url(), "https://www.youtube.com/feeds/videos.xml?channel_id=UCx");
    assert_eq!(Source::Playlist("PLy".into()).feed_url(), "https://www.youtube.com/feeds/videos.xml?playlist_id=PLy");
}

#[test]
fn the_apis_pages_are_read() {
    let page: Page<Subscription> = serde_json::from_str(
        r#"{"kind":"youtube#subscriptionListResponse","nextPageToken":"CDIQAA","items":[
                {"id":"s1","snippet":{"title":"Marques Brownlee","resourceId":{"kind":"youtube#channel","channelId":"UCBJycsmduvYEL83R_U4JriQ"},"thumbnails":{"default":{"url":"https://yt3.ggpht.com/a"}}}},
                {"id":"s2","snippet":{"title":"Odd","resourceId":{"kind":"youtube#channel"}}}]}"#,
    )
    .unwrap();
    assert_eq!(page.next.as_deref(), Some("CDIQAA"));
    let subs: Vec<Subscribed> = page.items.into_iter().filter_map(|s| Some(Subscribed { channel_id: s.snippet.resource.channel_id.filter(|c| !c.is_empty())?, title: s.snippet.title })).collect();
    assert_eq!(subs, vec![Subscribed { channel_id: "UCBJycsmduvYEL83R_U4JriQ".into(), title: "Marques Brownlee".into() }]);

    let playlists: Page<Playlist> = serde_json::from_str(
        r#"{"items":[{"id":"PLabc","snippet":{"title":"Cooking","thumbnails":{"default":{"url":"d"},"high":{"url":"h"},"maxres":{"url":"m"}}},"contentDetails":{"itemCount":12}},
                        {"id":"PLone","snippet":{"title":"One","thumbnails":{"default":{"url":"d"}}},"contentDetails":{"itemCount":1}}]}"#,
    )
    .unwrap();
    assert_eq!(playlists.items[0].snippet.thumbnails.best().as_deref(), Some("m"));
    assert_eq!(playlists.items[1].snippet.thumbnails.best().as_deref(), Some("d"));
    assert_eq!(playlists.items[0].details.item_count, Some(12));

    let liked: Page<LikedVideo> = serde_json::from_str(r#"{"items":[{"id":"abc123DEF45","snippet":{"title":"Liked one","channelTitle":"Someone","publishedAt":"2026-10-10T10:00:00Z","thumbnails":{"high":{"url":"h"}}}}]}"#).unwrap();
    assert_eq!((liked.items[0].id.as_str(), liked.items[0].snippet.channel.as_str()), ("abc123DEF45", "Someone"));
    assert_eq!(liked.items[0].snippet.published.as_deref().and_then(sdk::parse_iso8601), sdk::parse_iso8601("2026-10-10T10:00:00Z"));

    let e: ApiError = serde_json::from_str(r#"{"error":{"code":403,"message":"The request cannot be completed because you have exceeded your quota.","errors":[{"message":"…","domain":"youtube.quota","reason":"quotaExceeded"}]}}"#).unwrap();
    assert_eq!(e.error.errors[0].reason, "quotaExceeded");
}

#[test]
fn googles_sign_in_answers_are_read() {
    let d: DeviceAnswer = serde_json::from_str(r#"{"device_code":"AH-1Ng","user_code":"GQVQ-JKEC","expires_in":1800,"interval":5,"verification_url":"https://www.google.com/device"}"#).unwrap();
    let device = Device { device_code: d.device_code, user_code: d.user_code, verification_url: d.verification_url, expires_ms: 0 };
    assert_eq!(instruction(&device), "Sign in: on your phone open www.google.com/device and enter GQVQ-JKEC, then press Refresh now here.");
    let t: TokenAnswer = serde_json::from_str(r#"{"access_token":"ya29.a","expires_in":3599,"refresh_token":"1//0g","scope":"https://www.googleapis.com/auth/youtube.readonly","token_type":"Bearer"}"#).unwrap();
    assert_eq!((t.access_token.as_str(), t.refresh_token.as_deref(), t.expires_in), ("ya29.a", Some("1//0g"), 3599));
    let e = oauth_error(r#"{"error":"authorization_pending","error_description":"Precondition Required"}"#);
    assert_eq!(e.error, "authorization_pending");
    assert_eq!(oauth_error("nope").error, "");
    assert_eq!(sdk::url_encode("urn:ietf:params:oauth:grant-type:device_code"), "urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code");
}

#[test]
fn subscriptions_are_read_longest_ago_first_within_the_budget() {
    const HOUR: i64 = 60 * MINUTE_MS;
    let asked = Asked { shorts: false, per_channel: 4 };
    let subs: Vec<Followed> = (1..=5).map(|i| Followed::subscribed(Subscribed { channel_id: format!("UC{i}"), title: format!("Channel {i}") })).collect();
    let mut cache = SubsCache::default();
    cache.channels.insert("UC1".into(), CachedChannel { title: "Channel 1".into(), fetched_ms: 5 * HOUR, ..Default::default() });
    cache.channels.insert("UC2".into(), CachedChannel { title: "Channel 2".into(), fetched_ms: HOUR, ..Default::default() });
    cache.channels.insert("UCgone".into(), CachedChannel { title: "Unsubscribed".into(), fetched_ms: 9 * HOUR, ..Default::default() });
    // Two fetches above the reserve: the three never-read channels come before the two read ones.
    let mut budget = Budget::new(ART_RESERVE + 2);
    cache.refresh(&subs, 10 * HOUR, asked, &|_| false, ART_RESERVE, &mut budget);
    assert_eq!(budget.left(), ART_RESERVE);
    assert!(!cache.channels.contains_key("UCgone"));
    // Off the TV the feeds fail, so the entries exist with their titles but no read time.
    let read: Vec<&str> = cache.channels.iter().filter(|(_, c)| c.fetched_ms == 0).map(|(id, _)| id.as_str()).collect();
    assert_eq!(read.len(), 2);
    assert!(read.iter().all(|id| ["UC3", "UC4", "UC5"].contains(id)));
    assert_eq!(cache.channels["UC2"].fetched_ms, HOUR);
    // A feed that did not come waits its turn: next the channel never asked, then the oldest read.
    let mut budget = Budget::new(ART_RESERVE + 2);
    cache.refresh(&subs, 20 * HOUR, asked, &|_| false, ART_RESERVE, &mut budget);
    assert_eq!(cache.channels.values().filter(|c| c.attempted_ms == 10 * HOUR).count(), 2);
    assert_eq!(cache.channels["UC2"].attempted_ms, 20 * HOUR);
    assert_eq!(cache.channels["UC1"].attempted_ms, 0);
    // One asked for a short while ago is left alone, however many fetches there are.
    let mut budget = Budget::new(ART_RESERVE + 9);
    cache.refresh(&subs, 20 * HOUR + FEED_REST_MS - 1, asked, &|_| false, ART_RESERVE, &mut budget);
    assert_eq!(budget.left(), ART_RESERVE + 6);
    assert_eq!(cache.channels.values().filter(|c| c.attempted_ms == 20 * HOUR).count(), 2);
    cache.refresh(&subs, 20 * HOUR + FEED_REST_MS, asked, &|_| false, ART_RESERVE, &mut budget);
    assert_eq!(cache.channels.values().filter(|c| c.attempted_ms == 20 * HOUR + FEED_REST_MS).count(), 2);
}

#[test]
fn a_long_list_s_later_entries_take_turns_like_subscriptions() {
    let listed: Vec<Followed> = [Source::Channel("UCa".into()), Source::Playlist("PLb".into()), Source::Named("@gone".into())].iter().filter_map(Followed::listed).collect();
    assert_eq!(listed.iter().map(|f| (f.key.as_str(), f.title.as_str())).collect::<Vec<_>>(), [("UCa", "channel UCa"), ("list:PLb", "playlist PLb")]);
    assert_eq!(listed[0].source(), Source::Channel("UCa".into()));
    assert_eq!(listed[1].source(), Source::Playlist("PLb".into()));

    // What was kept for subscriptions stands in when their list cannot be read.
    let mut cache = SubsCache::default();
    cache.channels.insert("UCa".into(), CachedChannel { title: "channel UCa".into(), ..Default::default() });
    cache.channels.insert("UCsub".into(), CachedChannel { title: "Subscribed".into(), ..Default::default() });
    let kept = cache.others(&listed);
    assert_eq!(kept, [Followed { key: "UCsub".into(), title: "Subscribed".into() }]);

    // A feed dropped from both lists is forgotten.
    let mut budget = Budget::new(ART_RESERVE);
    cache.refresh(&listed, 1_000, Asked { shorts: false, per_channel: 4 }, &|_| false, ART_RESERVE, &mut budget);
    assert_eq!(cache.channels.keys().map(String::as_str).collect::<Vec<_>>(), ["UCa"]);
}

#[test]
fn a_cache_too_big_to_keep_sheds_videos_not_feeds() {
    let video = |n: usize| Video { id: format!("vid{n:08}"), title: "A video with a title of ordinary length, as most have".into(), channel: format!("Channel number {n}"), published_ms: 1_794_000_000_000, short: false };
    let mut cache = SubsCache::default();
    for n in 0..1_200usize {
        cache.channels.insert(format!("UC{n:022}"), CachedChannel { title: format!("channel UC{n:022}"), fetched_ms: n as i64, attempted_ms: n as i64, videos: vec![video(n); 3] });
    }
    let json = cache.fitted(1_200).unwrap();
    assert!(json.len() <= CACHE_BYTES);
    let kept: SubsCache = serde_json::from_slice(&json).unwrap();
    // Every feed keeps its place in the turn; the ones read last keep their videos.
    assert_eq!(kept.channels.len(), 1_200);
    assert_eq!(kept.channels[&format!("UC{:022}", 1_199)].videos.len(), 1);
    assert!(kept.channels[&format!("UC{:022}", 0)].videos.is_empty());
    assert_eq!(kept.channels[&format!("UC{:022}", 0)].attempted_ms, 0);
    assert!(kept.channels.values().filter(|c| !c.videos.is_empty()).count() >= 300);
}

#[test]
fn a_budget_runs_out_quietly() {
    let mut b = Budget::new(2);
    assert!(b.spend());
    assert!(b.spend());
    assert!(!b.spend());
    assert_eq!(b.left(), 0);
    let client = Client { token: "t".into() };
    assert_eq!(client.get_json::<Page<Playlist>>("playlists?mine=true", &mut b).err().as_deref(), Some(host::BUDGET_SPENT));
}

#[test]
fn without_a_client_id_there_is_no_account() {
    let mut budget = Budget::new(FETCH_BUDGET);
    assert!(Account::connect(0, &mut budget).unwrap().is_none());
    assert_eq!(budget.left(), FETCH_BUDGET);
    assert_eq!(<YouTube as sdk::Plugin>::refresh(&RefreshContext::default()), Ok(Vec::new()));
    assert!(<YouTube as sdk::Plugin>::manifest().settings.iter().all(|s| !s.required));
}

#[test]
fn the_setup_help_is_a_sentence_and_numbered_steps() {
    let manifest = <YouTube as sdk::Plugin>::manifest();
    let help = manifest.settings.iter().find(|s| s.key == "client_id").and_then(|s| s.help.clone()).unwrap();
    let lines: Vec<&str> = help.lines().collect();
    // The TV shows the first line alone; the phone lists the rest as steps with links.
    assert!(lines[0].ends_with("Client secret here."));
    assert_eq!(lines.len(), 7);
    for (n, step) in lines[1..].iter().enumerate() {
        assert!(step.starts_with(&format!("{}. ", n + 1)), "{step}");
    }
    assert_eq!(lines[1..6].iter().filter(|step| step.contains("google.com/")).count(), 5);
}

#[test]
fn a_feed_full_of_shorts_is_read_past_only_when_it_leaves_too_few() {
    // Seven videos among fifteen entries are enough for four, and not for ten.
    assert!(!crowded(FEED_SIZE, 7, 4));
    assert!(crowded(FEED_SIZE, 7, 10));
    assert!(crowded(FEED_SIZE, 0, 1));
    // A feed that is not full is the whole channel, and one with no Shorts lost nothing.
    assert!(!crowded(9, 2, 4));
    assert!(!crowded(FEED_SIZE, FEED_SIZE, 20));
    assert_eq!(WITHOUT_SHORTS.map(|prefix| Source::Playlist(format!("{prefix}x")).feed_url()), [
        "https://www.youtube.com/feeds/videos.xml?playlist_id=UULFx",
        "https://www.youtube.com/feeds/videos.xml?playlist_id=UULVx"
    ]);
}

#[test]
fn videos_yet_to_start_take_no_place_among_a_channel_s_newest() {
    let video = |id: &str| Video { id: id.into(), title: id.into(), channel: "c".into(), published_ms: 1, short: false };
    let soon = |v: &Video| v.id.starts_with("soon");
    let mut videos: Vec<Video> = ["soon1", "a", "soon2", "b", "c", "d"].map(video).into();
    keep_ready(&mut videos, 2, &soon);
    assert_eq!(videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["soon1", "a", "soon2", "b"]);
    // With nothing yet to start it is a plain cut, and a short list is kept whole.
    let mut plain: Vec<Video> = ["a", "b", "c"].map(video).into();
    keep_ready(&mut plain, 2, &|_| false);
    assert_eq!(plain.len(), 2);
    keep_ready(&mut plain, 5, &|_| false);
    assert_eq!(plain.len(), 2);
    // A feed of nothing but announcements does not grow without end.
    let mut announced: Vec<Video> = (0..15).map(|n| video(&format!("soon{n}"))).collect();
    keep_ready(&mut announced, 5, &soon);
    assert_eq!(announced.len(), 10);
}

#[test]
fn feeds_read_together_come_newest_first_and_once() {
    let video = |id: &str, published_ms: i64| Video { id: id.into(), title: id.into(), channel: "c".into(), published_ms, short: false };
    let merged = newest_first(vec![video("b", 2), video("d", 4), video("a", 1), video("d", 4), video("c", 3)]);
    assert_eq!(merged.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["d", "c", "b", "a"]);
}

#[test]
fn a_length_is_read_and_said_in_words() {
    assert_eq!(iso_duration_seconds("PT1H2M3S"), 3_723);
    assert_eq!(iso_duration_seconds("PT15M"), 900);
    assert_eq!(iso_duration_seconds("PT45S"), 45);
    assert_eq!(iso_duration_seconds("P1DT30M"), 88_200);
    assert_eq!(iso_duration_seconds("P0D"), 0);
    assert_eq!(iso_duration_seconds(""), 0);
    assert_eq!(length_text(48 * 60_000), "48 minutes");
    assert_eq!(length_text(2 * 3_600_000 + 25 * 60_000), "2 hours 25 minutes");
    assert_eq!(length_text(20_000), "1 minute");
    let long = Detail { seconds: 754, ..Default::default() };
    assert_eq!(subtitle("Veritasium", Some(&long)), "Veritasium, 13 minutes");
    assert_eq!(subtitle("", Some(&long)), "13 minutes");
    assert_eq!(subtitle("NASA", Some(&Detail { live: true, ..Default::default() })), "NASA, live now");
    assert_eq!(subtitle("NASA", Some(&Detail::default())), "NASA");
    assert_eq!(subtitle("NASA", None), "NASA");
    assert_eq!((long.length_ms(), Detail::default().length_ms()), (Some(754_000), None));
}

#[test]
fn the_api_says_which_videos_have_yet_to_start() {
    let page: Page<VideoDetails> = serde_json::from_str(
        r#"{"items":[
                {"id":"done","snippet":{"liveBroadcastContent":"none"},"contentDetails":{"duration":"PT12M34S"}},
                {"id":"onair","snippet":{"liveBroadcastContent":"live"},"contentDetails":{"duration":"P0D"}},
                {"id":"soon","snippet":{"liveBroadcastContent":"upcoming"},"contentDetails":{"duration":"P0D"}}]}"#,
    )
    .unwrap();
    let read: Vec<Detail> = page.items.iter().map(Detail::of).collect();
    assert_eq!(read[0], Detail { seconds: 754, live: false, upcoming: false });
    assert_eq!((read[1].live, read[1].upcoming, read[1].length_ms()), (true, false, None));
    assert!(read[2].upcoming);
    // Only a video that is over reads the same next time.
    assert_eq!(read.iter().map(Detail::settled).collect::<Vec<_>>(), [true, false, false]);
}

#[test]
fn a_playlist_is_named_by_its_id_or_a_link() {
    assert_eq!(parse_playlist(" PLx1234567890abc ").as_deref(), Ok("PLx1234567890abc"));
    assert_eq!(parse_playlist("https://www.youtube.com/playlist?list=PLx1234567890abc&si=Zx9").as_deref(), Ok("PLx1234567890abc"));
    assert_eq!(parse_playlist("https://www.youtube.com/watch?v=scwlR0QHGOk&list=PLx1234567890abc").as_deref(), Ok("PLx1234567890abc"));
    assert_eq!(parse_playlist("@mkbhd").unwrap_err(), "\"@mkbhd\" is not a playlist's id or link. Check the playlist in the plugin's settings.");
    assert!(parse_playlist("UCBJycsmduvYEL83R_U4JriQ").is_err());
    assert_eq!(parse_playlist("https://www.youtube.com/playlist?list=WL").unwrap_err(), "YouTube does not hand out Watch later. Name a playlist of your own in the plugin's settings.");
    assert_eq!(watch_in("abc", "PLx").view.as_deref(), Some("https://www.youtube.com/watch?v=abc&list=PLx"));
    assert_eq!(queue_title("For the TV"), "For the TV on YouTube");
    assert_eq!(queue_title(&"long ".repeat(20)), "long long long long long long long long on YouTube");
}

#[test]
fn a_playlist_s_feed_and_its_api_page_give_its_videos() {
    assert_eq!(feed_title(FEED).as_deref(), Some("Marques Brownlee"));
    assert_eq!(feed_title("<feed><title>Tom &amp; Jerry</title><entry><title>One</title></entry></feed>").as_deref(), Some("Tom & Jerry"));
    assert_eq!(feed_title("<feed><entry><title>One</title></entry></feed>"), None);
    let page: Page<PlaylistItem> = serde_json::from_str(
        r#"{"items":[
                {"snippet":{"title":"A talk","videoOwnerChannelTitle":"Strange Loop","thumbnails":{"high":{"url":"https://i.ytimg.com/vi/abc/hqdefault.jpg"}}},"contentDetails":{"videoId":"abc","videoPublishedAt":"2026-10-17T02:09:23Z"}},
                {"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#,
    )
    .unwrap();
    let queued: Vec<Queued> = page.items.into_iter().filter_map(Queued::listed).collect();
    assert_eq!(queued.len(), 1);
    assert_eq!((queued[0].video.id.as_str(), queued[0].video.channel.as_str(), queued[0].video.published_ms), ("abc", "Strange Loop", 1792202963000));
    assert_eq!(queued[0].picture.as_deref(), Some("https://i.ytimg.com/vi/abc/hqdefault.jpg"));
}

const LISTING: &str = "https://www.googleapis.com/youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=50";
const START_MS: i64 = 1_800_000_000_000;

/// A TV signed in to an account whose subscriptions are not followed.
fn signed_in() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret").set("subscriptions", "false");
    tv.keep(TOKEN_KEY, r#"{"access":"a","refresh":"r","expires_ms":9000000000000}"#);
    tv
}

/// The same, with a row per playlist turned on.
fn rows_on() -> sdk::testing::Host {
    let tv = signed_in();
    tv.set("playlist_rows", "true");
    tv
}

/// The account's list of playlists: each an id, a name and its count of videos.
fn listing(lists: &[(&str, u32)]) -> String {
    let items: Vec<String> = lists.iter().map(|(id, n)| format!(r#"{{"id":"{id}","snippet":{{"title":"Name {id}","thumbnails":{{}}}},"contentDetails":{{"itemCount":{n}}}}}"#)).collect();
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

fn items_url(list: &str) -> String {
    format!("{API}/playlistItems?part=snippet,contentDetails&maxResults=50&playlistId={list}")
}

/// A page of a playlist's entries, videos `{list}-0` onwards.
fn entries(list: &str, n: usize) -> String {
    let items: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"snippet":{{"title":"Video {i} of {list}","videoOwnerChannelTitle":"Maker","thumbnails":{{"high":{{"url":"https://i.ytimg.com/vi/{list}-{i}/hqdefault.jpg"}}}}}},"contentDetails":{{"videoId":"{list}-{i}","videoPublishedAt":"2026-10-17T02:09:23Z"}}}}"#))
        .collect();
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

fn refresh_at(n: i64) -> Vec<Item> {
    <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * 15 * MINUTE_MS, ..Default::default() }).unwrap()
}

fn rows(items: &[Item]) -> Vec<(String, String)> {
    items.iter().filter(|i| i.kind == sdk::ItemKind::Row).map(|i| (i.id.clone(), i.title.clone())).collect()
}

fn tiles_of(items: &[Item], row: &str) -> Vec<String> {
    let mut tiles: Vec<&Item> = items.iter().filter(|i| i.kind != sdk::ItemKind::Row && i.row.as_deref() == Some(row)).collect();
    tiles.sort_by_key(|i| std::cmp::Reverse(i.weight));
    tiles.iter().map(|i| i.id.clone()).collect()
}

fn reads(tv: &sdk::testing::Host) -> usize {
    tv.requests().iter().filter(|r| r.url.contains("/playlistItems?")).count()
}

#[test]
fn the_first_playlists_get_rows_read_in_turn() {
    let tv = rows_on();
    let names: Vec<String> = (1..=9).map(|n| format!("PL{n}")).collect();
    let lists: Vec<(&str, u32)> = names.iter().map(|id| (id.as_str(), 3)).collect();
    let mut changed = lists.clone();
    changed[4].1 = 4;
    // Four refreshes see the same playlists; then the fifth's count of videos changes.
    for _ in 0..4 {
        tv.answer(LISTING, &listing(&lists));
    }
    tv.answer(LISTING, &listing(&changed));
    // The first playlist loses a video between its first read and its second.
    tv.answer(&items_url("PL1"), &entries("PL1", 3)).answer(&items_url("PL1"), &entries("PL1", 2));
    for id in &names[1..] {
        tv.answer(&items_url(id), &entries(id, 3));
    }

    let items = refresh_at(0);
    assert_eq!(reads(&tv), PLAYLIST_READS);
    assert_eq!(rows(&items), [("list:PL1".to_string(), "Name PL1 on YouTube".to_string()), ("list:PL2".into(), "Name PL2 on YouTube".into())]);
    assert_eq!(tiles_of(&items, "list:PL1"), ["list:PL1:PL1-0", "list:PL1:PL1-1", "list:PL1:PL1-2"]);
    let first = items.iter().find(|i| i.id == "list:PL1:PL1-0").unwrap();
    assert_eq!(first.title, "Video 0 of PL1");
    assert_eq!(first.action.view.as_deref(), Some("https://www.youtube.com/watch?v=PL1-0&list=PL1"));
    assert_eq!(first.thumbnail.as_deref(), Some("https://i.ytimg.com/vi/PL1-0/hqdefault.jpg"));
    // Playlists not yet read stay as tiles meanwhile.
    assert_eq!(tiles_of(&items, "playlists"), names[2..].iter().map(|id| format!("playlist:{id}")).collect::<Vec<_>>());

    // Each refresh reads two more, and the rows read before keep their videos.
    for n in 1..3 {
        let before = reads(&tv);
        let items = refresh_at(n);
        assert_eq!(reads(&tv) - before, PLAYLIST_READS);
        assert_eq!(tiles_of(&items, "list:PL1").len(), 3);
    }
    let items = refresh_at(3);
    let ids: Vec<String> = rows(&items).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, names[..PLAYLIST_ROWS].iter().map(|id| row_id(id)).collect::<Vec<_>>());
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL7", "playlist:PL8", "playlist:PL9"]);
    // The fourth refresh comes round to the first playlist again.
    assert_eq!(tiles_of(&items, "list:PL1"), ["list:PL1:PL1-0", "list:PL1:PL1-1"]);
    assert_eq!(reads(&tv), 4 * PLAYLIST_READS);

    // A playlist whose count changed is read before its turn.
    let before = tv.requests().len();
    refresh_at(4);
    let read: Vec<String> = tv.requests()[before..].iter().filter(|r| r.url.contains("/playlistItems?")).map(|r| r.url.clone()).collect();
    assert_eq!(read, [items_url("PL5"), items_url("PL3")]);
}

const LIKED: &str = "https://www.googleapis.com/youtube/v3/videos?part=snippet,contentDetails&myRating=like&maxResults=50";

/// What a refresh kept of one playlist's row.
fn kept_row(list: &str) -> String {
    format!(r#"{{"{list}":{{"read_ms":1,"count":3,"title":"Name {list}","place":0,"videos":[{{"video":{{"id":"{list}-0","title":"Old","channel":"Maker","published_ms":1}}}}]}}}}"#)
}

#[test]
fn turned_off_the_playlists_are_tiles_in_one_row_and_read_no_further() {
    assert_eq!(<YouTube as sdk::Plugin>::manifest().settings.iter().find(|s| s.key == "playlist_rows").and_then(|s| s.default.clone()).as_deref(), Some("false"));
    for set in [None, Some("false")] {
        let tv = signed_in();
        if let Some(value) = set {
            tv.set("playlist_rows", value);
        }
        tv.keep(OWN_ROWS_KEY, kept_row("PL1"));
        tv.set("liked", "true");
        tv.answer(LISTING, &listing(&[("PL1", 3), ("PL2", 0), ("PL3", 5)]));
        tv.answer(LIKED, r#"{"items":[{"id":"lk1","snippet":{"title":"Liked one","channelTitle":"Someone","publishedAt":"2026-10-10T10:00:00Z","thumbnails":{}},"contentDetails":{"duration":"PT4M"}}]}"#);
        let items = refresh_at(0);
        // The same fetches as without the feature, and the playlists' tiles ahead of the liked ones.
        assert_eq!(tv.requests().iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [LISTING, LIKED]);
        assert!(rows(&items).is_empty());
        assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["playlist:PL1", "playlist:PL2", "playlist:PL3", "liked:lk1"]);
        // What was kept for the rows is gone.
        assert_eq!(tv.kept(OWN_ROWS_KEY), None);
    }
}

#[test]
fn a_list_of_playlists_not_read_leaves_the_rows_as_they_were() {
    let tv = rows_on();
    tv.answer(LISTING, &listing(&[("PL1", 2), ("PL2", 2), ("PL3", 2)])).fail("GET", LISTING, "no answer");
    for id in ["PL1", "PL2", "PL3"] {
        tv.answer(&items_url(id), &entries(id, 2));
    }
    let first = refresh_at(0);
    let kept = tv.kept(OWN_ROWS_KEY);
    assert!(kept.is_some());
    let again = refresh_at(1);
    assert_eq!(rows(&again), rows(&first));
    assert_eq!(rows(&again)[0], ("list:PL1".to_string(), "Name PL1 on YouTube".to_string()));
    assert_eq!(tiles_of(&again, "list:PL2"), tiles_of(&first, "list:PL2"));
    assert_eq!(reads(&tv), PLAYLIST_READS);
    assert_eq!(tv.kept(OWN_ROWS_KEY), kept);
    assert!(tv.logs().iter().any(|line| line.contains("shown as last read")), "{:?}", tv.logs());
}

#[test]
fn playlists_that_change_at_every_refresh_leave_the_others_their_turn() {
    let tv = rows_on();
    let names: Vec<String> = (1..=PLAYLIST_ROWS).map(|n| format!("PL{n}")).collect();
    // Three refreshes read all six; from then on the first two change every time.
    for n in 0..8 {
        let lists: Vec<(&str, u32)> = names.iter().enumerate().map(|(i, id)| (id.as_str(), if i < 2 { 3 + n.max(2) } else { 3 })).collect();
        tv.answer(LISTING, &listing(&lists));
    }
    for id in &names {
        tv.answer(&items_url(id), &entries(id, 3));
    }
    for n in 0..3 {
        refresh_at(n);
    }
    let before = tv.requests().len();
    for n in 3..8 {
        refresh_at(n);
    }
    let read: std::collections::BTreeSet<String> = tv.requests()[before..].iter().filter(|r| r.url.contains("/playlistItems?")).map(|r| r.url.clone()).collect();
    assert_eq!(read, names.iter().map(|id| items_url(id)).collect());
}

#[test]
fn the_playlists_rows_are_asked_about_after_the_streams_yet_to_start() {
    let tv = rows_on();
    tv.set("channels", "UCBJycsmduvYEL83R_U4JriQ").set("days", "0");
    tv.keep(DETAILS_KEY, r#"{"soon1":{"upcoming":true}}"#);
    tv.answer(
        "https://www.youtube.com/feeds/videos.xml?channel_id=UCBJycsmduvYEL83R_U4JriQ",
        r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom"><author><name>Maker</name></author>
            <entry><yt:videoId>soon1</yt:videoId><title>Soon</title><published>2026-10-18T02:09:23+00:00</published></entry>
            <entry><yt:videoId>new1</yt:videoId><title>New</title><published>2026-10-17T02:09:23+00:00</published></entry></feed>"#,
    );
    tv.answer(LISTING, &listing(&[("PL1", 2)]));
    let entry = |id: &str| format!(r#"{{"snippet":{{"title":"Video {id}","thumbnails":{{}}}},"contentDetails":{{"videoId":"{id}","videoPublishedAt":"2026-10-17T02:09:23Z"}}}}"#);
    tv.answer(&items_url("PL1"), &format!(r#"{{"items":[{},{}]}}"#, entry("PL1-0"), entry("new1")));
    refresh_at(0);
    let asked: Vec<String> = tv.requests().iter().filter_map(|r| r.url.split_once("/videos?")?.1.split_once("&id=").map(|(_, ids)| ids.to_string())).collect();
    // The new video, then the stream yet to start, then the playlist's own, each once.
    assert_eq!(asked, ["new1,soon1,PL1-0"]);
}

#[test]
fn a_sign_out_or_a_new_sign_in_forgets_the_rows() {
    {
        let tv = rows_on();
        tv.answer(LISTING, &listing(&[("PL1", 2)])).answer(&items_url("PL1"), &entries("PL1", 2));
        refresh_at(0);
        assert!(tv.kept(OWN_ROWS_KEY).is_some());
        tv.set("client_id", "");
        assert_eq!(<YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }), Ok(Vec::new()));
        assert_eq!(tv.kept(OWN_ROWS_KEY), None);
    }
    // A code entered on the phone signs in an account that may not be the one before.
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret").set("subscriptions", "false").set("playlist_rows", "true");
    tv.keep(DEVICE_KEY, r#"{"device_code":"dc","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
    tv.keep(OWN_ROWS_KEY, kept_row("PL1"));
    tv.answer_with("POST", TOKEN_URL, sdk::HttpResponse { status: 200, body: r#"{"access_token":"b","expires_in":3600,"refresh_token":"r2"}"#.into(), ..Default::default() });
    // With the list of playlists unread, rows kept from before would be shown.
    tv.fail("GET", LISTING, "no answer");
    let _ = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() });
    assert!(tv.requests().iter().any(|r| r.url == LISTING));
    assert_eq!(tv.kept(OWN_ROWS_KEY), None);
}

#[test]
fn a_new_sign_in_keeps_the_feeds_still_followed_and_shows_none_of_another_account_s() {
    const SUBSCRIPTIONS: &str = "https://www.googleapis.com/youtube/v3/subscriptions?part=snippet&mine=true&maxResults=50&order=alphabetical";
    let video = |channel: &str| Video { id: format!("v-{channel}"), title: format!("A video of {channel}"), channel: channel.into(), published_ms: START_MS, short: false };
    // A code has just been entered. The sign-in before followed two channels, whose feeds were read a moment ago.
    let entered = || {
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret").set("playlists", "false").set("days", "0").at(START_MS);
        tv.keep(DEVICE_KEY, r#"{"device_code":"dc","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
        tv.keep(SUBS_LIST_KEY, serde_json::json!({ "fetched_ms": START_MS, "channels": [{ "channel_id": "UCsame", "title": "Same" }, { "channel_id": "UCold", "title": "Old" }] }).to_string());
        let kept = |channel: &str| serde_json::json!({ "title": channel, "fetched_ms": START_MS, "attempted_ms": START_MS, "videos": [video(channel)] });
        tv.keep(SUBS_KEY, serde_json::json!({ "channels": { "UCsame": kept("UCsame"), "UCold": kept("UCold") }, "asked": "4 false", "asked_ms": 0 }).to_string());
        tv.answer_with("POST", TOKEN_URL, sdk::HttpResponse { status: 200, body: r#"{"access_token":"b","expires_in":3600,"refresh_token":"r2"}"#.into(), ..Default::default() });
        tv
    };
    let shown = || tiles_of(&<YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + MINUTE_MS, ..Default::default() }).unwrap_or_default(), "new");
    let feeds_asked = |tv: &sdk::testing::Host| tv.requests().iter().filter(|r| r.url.contains("/feeds/videos.xml")).count();

    // The same account, signed in again: what it still follows is shown from what was kept.
    let tv = entered();
    tv.answer(SUBSCRIPTIONS, r#"{"items":[{"snippet":{"title":"Same","resourceId":{"channelId":"UCsame"}}}]}"#);
    assert_eq!(shown(), ["video:v-UCsame"]);
    assert_eq!(feeds_asked(&tv), 0);
    assert_eq!(SubsCache::load().channels.keys().collect::<Vec<_>>(), ["UCsame"]);
    drop(tv);

    // Another account whose list cannot be read yet is shown nothing of the one before.
    let tv = entered();
    tv.fail("GET", SUBSCRIPTIONS, "no answer");
    assert!(shown().is_empty());
    assert_eq!((feeds_asked(&tv), tv.kept(SUBS_LIST_KEY)), (0, None));
    drop(tv);

    // With no new sign-in, a list that has grown old and cannot be read leaves its channels standing in.
    let tv = entered();
    tv.keep(DEVICE_KEY, "").keep(TOKEN_KEY, r#"{"access":"a","refresh":"r","expires_ms":9000000000000}"#);
    tv.keep(SUBS_LIST_KEY, serde_json::json!({ "fetched_ms": 0, "channels": [{ "channel_id": "UCsame", "title": "Same" }, { "channel_id": "UCold", "title": "Old" }] }).to_string());
    tv.fail("GET", SUBSCRIPTIONS, "no answer");
    let mut still = shown();
    still.sort();
    assert_eq!(still, ["video:v-UCold", "video:v-UCsame"]);
}

#[test]
fn a_playlist_with_nothing_to_show_gives_its_place_up() {
    let tv = rows_on();
    let names: Vec<String> = (1..=PLAYLIST_ROWS + 1).map(|n| format!("PL{n}")).collect();
    let lists: Vec<(&str, u32)> = names.iter().map(|id| (id.as_str(), 2)).collect();
    tv.answer(LISTING, &listing(&lists));
    tv.answer(&items_url("PL1"), r#"{"items":[{"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#);
    for id in &names[1..] {
        tv.answer(&items_url(id), &entries(id, 2));
    }
    for n in 0..3 {
        refresh_at(n);
    }
    let items = refresh_at(3);
    assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), names[1..].iter().map(|id| row_id(id)).collect::<Vec<_>>());
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"]);
    assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 1);
}

#[test]
fn the_playlist_named_as_a_row_is_shown_once() {
    let tv = rows_on();
    tv.set("queue", "https://www.youtube.com/playlist?list=PL2");
    tv.answer(LISTING, &listing(&[("PL1", 2), ("PL2", 2), ("PL3", 2)]));
    for id in ["PL1", "PL2", "PL3"] {
        tv.answer(&items_url(id), &entries(id, 2));
    }
    tv.answer(&format!("{API}/playlists?part=snippet&fields={}&id=PL2", sdk::url_encode("items(snippet/title)")), r#"{"items":[{"snippet":{"title":"Name PL2"}}]}"#);
    let items = refresh_at(0);
    // The setting's row and the two others, with no tiles left over.
    assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["queue", "list:PL1", "list:PL3"]);
    assert_eq!(tiles_of(&items, "queue"), ["queue:PL2-0", "queue:PL2-1"]);
    assert!(tiles_of(&items, "playlists").is_empty());
    assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL2")).count(), 1);

    // Turned off, the playlist is a tile as well as the setting's row.
    tv.set("playlist_rows", "false");
    let items = refresh_at(1);
    assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["queue"]);
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1", "playlist:PL2", "playlist:PL3"]);
}

#[test]
fn an_empty_playlist_has_no_row() {
    let tv = rows_on();
    // The first is empty by its count, the second holds only videos no longer there.
    tv.answer(LISTING, &listing(&[("PL1", 0), ("PL2", 1), ("PL3", 2)]));
    tv.answer(&items_url("PL2"), r#"{"items":[{"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#);
    tv.answer(&items_url("PL3"), &entries("PL3", 2));
    let items = refresh_at(0);
    assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 0);
    assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["list:PL3"]);
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1", "playlist:PL2"]);
}

#[test]
fn the_playlists_rows_fit_the_store() {
    // Titles and names as long as YouTube allows, in scripts that take three and four bytes a letter.
    let long = |n: usize| "日本語のタイトル🎵𝄞한국어".chars().cycle().take(n).collect::<String>();
    let video = |n: usize| Queued {
        video: Video { id: format!("v{n:010}"), title: long(100), channel: long(100), published_ms: 1, short: false },
        picture: Some(format!("https://i.ytimg.com/vi/v{n:010}/maxresdefault.jpg")),
    };
    let list = |place: usize| KeptList { read_ms: 1, count: Some(50), title: long(150), place, videos: (0..50).map(video).collect(), ..Default::default() };
    let mut kept: BTreeMap<String, KeptList> = (0..PLAYLIST_ROWS).map(|n| (format!("PL{n:032}"), list(n))).collect();
    assert!(serde_json::to_vec(&kept).unwrap().len() > CACHE_BYTES);
    let json = fitted_lists(&mut kept).unwrap();
    assert!(json.len() <= CACHE_BYTES);
    let back: BTreeMap<String, KeptList> = serde_json::from_slice(&json).unwrap();
    assert_eq!(back.len(), PLAYLIST_ROWS);
    assert!(back.values().all(|k| !k.videos.is_empty() && k.title == long(150)));
    assert!(row_id(&format!("PL{:032}", 0)).len() <= ROW_ID_BYTES);
}

/// A page of a playlist whose entries are all private.
const PRIVATE: &str = r#"{"items":[{"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#;

fn row_ids(items: &[Item]) -> Vec<String> {
    rows(items).into_iter().map(|(id, _)| id).collect()
}

#[test]
fn a_read_that_fails_leaves_a_playlist_found_empty_to_be_read_again() {
    let tv = rows_on();
    // The first playlist holds only a private video, then gains one that can be played.
    tv.answer(LISTING, &listing(&[("PL1", 1), ("PL2", 2)])).answer(LISTING, &listing(&[("PL1", 2), ("PL2", 2)]));
    tv.answer(&items_url("PL1"), PRIVATE).fail("GET", &items_url("PL1"), "no answer").answer(&items_url("PL1"), &entries("PL1", 1));
    tv.answer(&items_url("PL2"), &entries("PL2", 2));
    assert_eq!(row_ids(&refresh_at(0)), ["list:PL2"]);
    // Its count changed, and the read that would show it fails.
    let items = refresh_at(1);
    assert_eq!(row_ids(&items), ["list:PL2"]);
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"]);
    // The next refresh reads it again and finds the video.
    let items = refresh_at(2);
    assert_eq!(row_ids(&items), ["list:PL1", "list:PL2"]);
    assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 3);
}

#[test]
fn a_playlist_found_empty_takes_a_place_only_once_it_has_videos() {
    let tv = rows_on();
    let names: Vec<String> = (1..=PLAYLIST_ROWS + 1).map(|n| format!("PL{n}")).collect();
    let lists = |first: u32| -> String { listing(&names.iter().enumerate().map(|(i, id)| (id.as_str(), if i == 0 { first } else { 2 })).collect::<Vec<_>>()) };
    for _ in 0..4 {
        tv.answer(LISTING, &lists(1));
    }
    tv.answer(LISTING, &lists(2)).answer(LISTING, &lists(3));
    // The first holds only private videos until the last refresh.
    tv.answer(&items_url("PL1"), PRIVATE).answer(&items_url("PL1"), PRIVATE).answer(&items_url("PL1"), &entries("PL1", 1));
    for id in &names[1..] {
        tv.answer(&items_url(id), &entries(id, 2));
    }
    for n in 0..3 {
        refresh_at(n);
    }
    let others: Vec<String> = names[1..].iter().map(|id| row_id(id)).collect();
    assert_eq!(row_ids(&refresh_at(3)), others);
    // Its count changes and it still has nothing to show: the six rows stay.
    let items = refresh_at(4);
    assert_eq!(row_ids(&items), others);
    assert_eq!(tiles_of(&items, "list:PL7").len(), 2);
    assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 2);
    // Once a read finds a video it has its row, and the seventh is a tile again.
    let items = refresh_at(5);
    assert_eq!(row_ids(&items), names[..PLAYLIST_ROWS].iter().map(|id| row_id(id)).collect::<Vec<_>>());
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL7"]);
    assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL7")).count(), 1);
}

#[test]
fn a_clock_put_back_still_reads_every_playlist_in_turn() {
    let tv = rows_on();
    let names: Vec<String> = (1..=PLAYLIST_ROWS).map(|n| format!("PL{n}")).collect();
    tv.answer(LISTING, &listing(&names.iter().map(|id| (id.as_str(), 2)).collect::<Vec<_>>()));
    for id in &names {
        tv.answer(&items_url(id), &entries(id, 2));
    }
    for n in 1_000..1_003 {
        refresh_at(n);
    }
    let before = tv.requests().len();
    for n in 0..3 {
        refresh_at(n);
    }
    let read: std::collections::BTreeSet<String> = tv.requests()[before..].iter().filter(|r| r.url.contains("/playlistItems?")).map(|r| r.url.clone()).collect();
    assert_eq!(read, names.iter().map(|id| items_url(id)).collect());
}

#[test]
fn a_clock_put_back_still_reads_every_feed_in_turn() {
    let subs: Vec<Followed> = (1..=4).map(|i| Followed::subscribed(Subscribed { channel_id: format!("UC{i}"), title: format!("Channel {i}") })).collect();
    let mut cache = SubsCache::default();
    for f in &subs {
        cache.channels.insert(f.key.clone(), CachedChannel { title: f.title.clone(), fetched_ms: 10_000, attempted_ms: 10_000, ..Default::default() });
    }
    for now in [1_000, 2_000] {
        let mut budget = Budget::new(ART_RESERVE + 2);
        cache.refresh(&subs, now, Asked { shorts: false, per_channel: 4 }, &|_| false, ART_RESERVE, &mut budget);
    }
    assert_eq!(cache.channels.values().map(|c| c.attempted_ms).collect::<Vec<_>>(), [1_000, 1_000, 2_000, 2_000]);
}

#[test]
fn a_playlist_of_streams_yet_to_start_stays_a_tile() {
    let tv = rows_on();
    tv.set("queue", "https://www.youtube.com/playlist?list=PL2");
    tv.keep(DETAILS_KEY, r#"{"soon1":{"upcoming":true},"soon2":{"upcoming":true}}"#);
    tv.answer(LISTING, &listing(&[("PL1", 1), ("PL2", 1)]));
    let only = |id: &str| format!(r#"{{"items":[{{"snippet":{{"title":"Soon","thumbnails":{{}}}},"contentDetails":{{"videoId":"{id}","videoPublishedAt":"2026-10-17T02:09:23Z"}}}}]}}"#);
    tv.answer(&items_url("PL1"), &only("soon1")).answer(&items_url("PL2"), &only("soon2"));
    let items = refresh_at(0);
    assert!(rows(&items).is_empty());
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1", "playlist:PL2"]);
}

#[test]
fn a_refresh_keeps_within_its_fetches_with_the_rows_on_or_off() {
    for on in [false, true] {
        let tv = signed_in();
        tv.set("playlist_rows", if on { "true" } else { "false" }).set("liked", "true").set("days", "0");
        let channels: Vec<String> = (0..60).map(|n| format!("UC{n:022}")).collect();
        tv.set("channels", &channels.join("\n"));
        for id in &channels {
            tv.answer(&Source::Channel(id.clone()).feed_url(), FEED);
        }
        let names: Vec<String> = (1..=9).map(|n| format!("PL{n}")).collect();
        tv.answer(LISTING, &listing(&names.iter().map(|id| (id.as_str(), 3)).collect::<Vec<_>>()));
        for id in &names {
            tv.answer(&items_url(id), &entries(id, 3));
        }
        for n in 0..3 {
            let before = tv.requests().len();
            refresh_at(n);
            let made = &tv.requests()[before..];
            assert!(made.len() <= FETCH_BUDGET, "{} fetches", made.len());
            assert_eq!(made.iter().filter(|r| r.url.contains("/playlistItems?")).count(), if on { PLAYLIST_READS } else { 0 });
        }
    }
}

fn google(status: u16, body: &str) -> sdk::HttpResponse {
    sdk::HttpResponse { status, body: body.into(), ..Default::default() }
}

const NEW_CODE: &str = r#"{"device_code":"dc","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_in":1800,"interval":5}"#;

#[test]
fn a_passing_error_while_the_code_is_typed_keeps_the_code() {
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret").set("subscriptions", "false");
    tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
    tv.answer_with("POST", TOKEN_URL, google(428, r#"{"error":"authorization_pending","error_description":"Precondition Required"}"#))
        .answer_with("POST", TOKEN_URL, google(503, "Service Unavailable"))
        .answer_with("POST", TOKEN_URL, google(200, r#"{"access_token":"ya29.a","expires_in":3599,"refresh_token":"1//0g"}"#));
    tv.answer(LISTING, &listing(&[("PL1", 2)]));
    let refresh = |n: i64| <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * MINUTE_MS, ..Default::default() });
    let code = "Sign in: on your phone open www.google.com/device and enter ABCD-EFGH, then press Refresh now here.";
    // A code, then Google waiting for it, then a server error: the same code each time.
    for n in 0..3 {
        assert_eq!(refresh(n).err().as_deref(), Some(code));
    }
    assert_eq!(tv.requests().iter().filter(|r| r.url == DEVICE_CODE_URL).count(), 1);
    // The code entered, the refresh goes on signed in.
    let items = refresh(3).unwrap();
    assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"]);
    assert_eq!(tv.requests().iter().filter(|r| r.url == DEVICE_CODE_URL).count(), 1);
    assert_eq!(tv.kept(DEVICE_KEY), None);
    assert!(tv.kept(TOKEN_KEY).is_some());
}

#[test]
fn a_code_google_no_longer_takes_is_replaced() {
    for (status, error) in [(400, "expired_token"), (400, "invalid_grant"), (403, "access_denied")] {
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret");
        tv.keep(DEVICE_KEY, r#"{"device_code":"old","user_code":"OLD-CODE","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
        tv.answer_with("POST", TOKEN_URL, google(status, &format!(r#"{{"error":"{error}"}}"#)));
        tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
        let said = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap_err();
        assert!(!said.contains("OLD-CODE"), "{error}: {said}");
        assert!(tv.kept(DEVICE_KEY).is_none_or(|kept| !String::from_utf8_lossy(&kept).contains("OLD-CODE")), "{error}");
    }
}

#[test]
fn many_handles_to_look_up_keep_the_refresh_within_its_fetches() {
    let tv = sdk::testing::Host::of::<YouTube>();
    let handles: Vec<String> = (0..50).map(|n| format!("@maker{n}")).collect();
    let channels: Vec<String> = (0..30).map(|n| format!("UC{n:022}")).collect();
    tv.set("channels", &handles.iter().chain(&channels).cloned().collect::<Vec<_>>().join("\n")).set("days", "0");
    for (n, handle) in handles.iter().enumerate() {
        let id = format!("UCh{n:021}");
        tv.answer(&page_url(handle), &format!(r#"<link rel="canonical" href="https://www.youtube.com/channel/{id}">"#));
        tv.answer(&Source::Channel(id).feed_url(), FEED);
    }
    for id in &channels {
        tv.answer(&Source::Channel(id.clone()).feed_url(), FEED);
    }
    for n in 0..3 {
        let before = tv.requests().len();
        let _ = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * 15 * MINUTE_MS, ..Default::default() });
        let made = tv.requests().len() - before;
        assert!(made <= FETCH_BUDGET, "refresh {n}: {made} fetches");
    }
    let learned: BTreeMap<String, String> = serde_json::from_slice(&tv.kept(HANDLES_KEY).unwrap()).unwrap();
    assert_eq!(learned.len(), handles.len());
}

#[test]
fn handles_to_look_up_leave_the_account_its_lists() {
    let tv = signed_in();
    let handles: Vec<String> = (0..80).map(|n| format!("@maker{n}")).collect();
    tv.set("channels", &handles.join("\n")).set("days", "0");
    for (n, handle) in handles.iter().enumerate() {
        let id = format!("UCh{n:021}");
        tv.answer(&page_url(handle), &format!(r#"<link rel="canonical" href="https://www.youtube.com/channel/{id}">"#));
        tv.answer(&Source::Channel(id).feed_url(), FEED);
    }
    tv.answer(LISTING, &listing(&[("PL1", 2)]));
    for n in 0..4 {
        let before = tv.requests().len();
        let items = refresh_at(n);
        let made = &tv.requests()[before..];
        assert!(made.len() <= FETCH_BUDGET, "refresh {n}: {} fetches", made.len());
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"], "refresh {n}");
        assert!(tiles_of(&items, "new").len() > 0, "refresh {n}");
    }
    let learned: BTreeMap<String, String> = serde_json::from_slice(&tv.kept(HANDLES_KEY).unwrap()).unwrap();
    assert_eq!(learned.len(), handles.len());
    // What was not read is said once, not once a feed.
    assert!(tv.logs().iter().filter(|line| line.contains(host::BUDGET_SPENT)).count() <= 2 * 4, "{:?}", tv.logs());
}

#[test]
fn an_account_its_organisation_keeps_out_waits_for_another() {
    for error in ["admin_policy_enforced", "org_internal"] {
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret");
        tv.keep(DEVICE_KEY, r#"{"device_code":"old","user_code":"OLD-CODE","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
        tv.answer_with("POST", TOKEN_URL, google(403, &format!(r#"{{"error":"{error}"}}"#)));
        tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
        let refresh = |n: i64| <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * MINUTE_MS, ..Default::default() }).unwrap_err();
        let refused = if error == "org_internal" {
            "This Google Cloud project lets only accounts of its own organisation sign in. Set its audience to External or use such an account, then press Get a new code."
        } else {
            "This Google account's organisation does not allow this sign-in. Press Get a new code and sign in with another Google account."
        };
        // Refused, and said so on every refresh after without asking Google again.
        for n in 0..3 {
            assert_eq!(refresh(n), refused, "{error}");
        }
        assert_eq!(tv.requests().len(), 1, "{error}");
        // The page's "Get a new code" deletes the code's key, and a code comes for another account.
        host::kv_delete(DEVICE_KEY);
        assert!(refresh(3).contains("ABCD-EFGH"), "{error}");
        assert_eq!(tv.requests().iter().filter(|r| r.url == DEVICE_CODE_URL).count(), 1, "{error}");
    }
}

#[test]
fn another_client_id_after_a_refusal_asks_for_a_code() {
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret");
    tv.keep(DEVICE_KEY, r#"{"device_code":"old","user_code":"OLD-CODE","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
    tv.answer_with("POST", TOKEN_URL, google(403, r#"{"error":"org_internal"}"#));
    tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
    assert!(<YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap_err().contains("organisation"));
    tv.set("client_id", "other.apps.googleusercontent.com");
    assert!(<YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap_err().contains("ABCD-EFGH"));
}

#[test]
fn the_numbers_are_bounded_where_they_are_typed() {
    let manifest = <YouTube as sdk::Plugin>::manifest();
    let bounds = |key: &str| manifest.settings.iter().find(|s| s.key == key).map(|s| (s.min, s.max, s.default.clone()));
    assert_eq!(bounds("per_source"), Some((Some(1.0), Some(15.0), Some("4".into()))));
    assert_eq!(bounds("days"), Some((Some(0.0), Some(3_650.0), Some("30".into()))));
    // A Lounge that does not know the bounds hands the number over as typed.
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.set("channels", "UCBJycsmduvYEL83R_U4JriQ").set("per_source", "99").set("days", "-5");
    tv.answer("https://www.youtube.com/feeds/videos.xml?channel_id=UCBJycsmduvYEL83R_U4JriQ", FEED);
    let items = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap();
    // Days below 0 read as 0, every age, and the two long videos are shown.
    assert_eq!(tiles_of(&items, "new"), ["video:scwlR0QHGOk", "video:abc123DEF45"]);
}

#[test]
fn a_feed_noted_while_the_clock_was_ahead_sheds_its_videos_first() {
    let video = |n: usize| Video { id: format!("vid{n:08}"), title: "A video with a title of ordinary length, as most have".into(), channel: format!("Channel number {n}"), published_ms: 1_794_000_000_000, short: false };
    let mut cache = SubsCache::default();
    for n in 0..1_200usize {
        cache.channels.insert(format!("UC{n:022}"), CachedChannel { title: format!("channel UC{n:022}"), fetched_ms: 1_000 + n as i64, attempted_ms: 1_000 + n as i64, videos: vec![video(n); 3] });
    }
    let ahead = format!("UC{:022}", 1_100);
    cache.channels.get_mut(&ahead).unwrap().fetched_ms = 9_000_000_000_000;
    let kept: SubsCache = serde_json::from_slice(&cache.fitted(1_000_000).unwrap()).unwrap();
    assert!(kept.channels[&ahead].videos.is_empty());
    assert_eq!(kept.channels[&format!("UC{:022}", 1_101)].videos.len(), 1);
}

#[test]
fn the_rows_help_fits_the_tv_whole_in_every_language() {
    let manifest = <YouTube as sdk::Plugin>::manifest();
    let help = manifest.settings.iter().find(|s| s.key == "playlist_rows").and_then(|s| s.help.clone()).unwrap();
    assert!(help.chars().count() <= 160, "{} characters", help.chars().count());
    // The help names the setting to turn on by its own label.
    let label = manifest.settings.iter().find(|s| s.key == "playlists").map(|s| s.label.clone()).unwrap();
    assert!(help.contains(&format!("the {label} setting")), "{help}");
    // A catalog's translation of `english`, which words.py writes on one line.
    let said = |po: &str, english: &str| -> String {
        let at = po.find(&format!("msgid \"{english}\"\n")).unwrap_or_else(|| panic!("{english} is not in the catalog"));
        let line = po[at..].lines().nth(1).unwrap();
        line.strip_prefix("msgstr \"").and_then(|l| l.strip_suffix('"')).unwrap().replace("\\\"", "\"")
    };
    let catalogs = [
        include_str!("../locales/cs.po"),
        include_str!("../locales/de.po"),
        include_str!("../locales/es.po"),
        include_str!("../locales/fil.po"),
        include_str!("../locales/fr.po"),
        include_str!("../locales/hu.po"),
        include_str!("../locales/id.po"),
        include_str!("../locales/it.po"),
        include_str!("../locales/nl.po"),
        include_str!("../locales/pl.po"),
        include_str!("../locales/pt-BR.po"),
        include_str!("../locales/pt-PT.po"),
        include_str!("../locales/ro.po"),
        include_str!("../locales/tr.po"),
    ];
    for po in catalogs {
        let (text, label) = (said(po, &help), said(po, &label));
        assert!(text.chars().count() <= 160, "{text}: {} characters", text.chars().count());
        assert!(text.contains(&label), "{text} does not name {label}");
    }
}

#[test]
fn a_listed_channel_whose_feed_does_not_come_keeps_its_videos_for_a_day() {
    let at = |n: i64| <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * 3_600_000, ..Default::default() });
    let gone = || sdk::HttpResponse { status: 404, ..Default::default() };
    let tv = sdk::testing::Host::of::<YouTube>();
    let (mkbhd, other) = (Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()).feed_url(), Source::Channel("UCHnyfMqiRRG1u-2MsSQLbXA".into()).feed_url());
    tv.set("channels", "UCBJycsmduvYEL83R_U4JriQ\nUCHnyfMqiRRG1u-2MsSQLbXA").set("days", "0").at(START_MS);
    tv.answer(&mkbhd, FEED).answer_with("GET", &mkbhd, gone());
    tv.answer(&other, &FEED.replace("scwlR0QHGOk", "otherVideo1").replace("abc123DEF45", "otherVideo2"));
    let first = tiles_of(&at(0).unwrap(), "new");
    assert_eq!(first.len(), 4);
    // With no feed an hour later its videos stay, and the plugin's page has nothing to say.
    assert_eq!(tiles_of(&at(1).unwrap(), "new"), first);
    assert_eq!(noted(&tv), None);
    assert!(tv.logs().iter().any(|line| line.contains("Showing what was read before")), "{:?}", tv.logs());
    // Nothing is written again while nothing has changed.
    let written = tv.kept(LISTED_KEY).unwrap();
    assert_eq!(tiles_of(&at(2).unwrap(), "new"), first);
    assert_eq!(tv.kept(LISTED_KEY).unwrap(), written);
    // Gone for more than a day, it is told of and leaves the row.
    assert_eq!(tiles_of(&at(25).unwrap(), "new").len(), 2);
    assert_eq!(noted(&tv).as_deref(), Some("YouTube gave no feed for channel UCBJycsmduvYEL83R_U4JriQ. If the id is right, it comes with a later refresh."));
    // A channel taken out of the setting is forgotten.
    tv.set("channels", "UCHnyfMqiRRG1u-2MsSQLbXA");
    at(26).unwrap();
    assert!(!String::from_utf8(tv.kept(LISTED_KEY).unwrap()).unwrap().contains("UCBJycsmduvYEL83R_U4JriQ"));
}

#[test]
fn a_high_count_of_videos_does_not_slow_a_long_list_s_turns() {
    let tv = sdk::testing::Host::of::<YouTube>();
    // Every channel's feed is full and holds one Short, so a full count needs its other feeds.
    let entries: String = (0..FEED_SIZE).map(|n| format!("<entry><yt:videoId>video{n:06}</yt:videoId><title>Video {n}</title><link rel=\"alternate\" href=\"https://www.youtube.com/{}\"/><published>2026-10-{:02}T10:00:00+00:00</published></entry>", if n == 0 { "shorts/x" } else { "watch?v=x" }, 28 - n)).collect();
    let subs: Vec<Followed> = (0..100).map(|n| Followed::subscribed(Subscribed { channel_id: format!("UC{n:03}"), title: format!("Channel {n}") })).collect();
    for sub in &subs {
        tv.answer(&sub.source().feed_url(), &format!("<feed xmlns:yt=\"http://www.youtube.com/xml/schemas/2015\">{entries}</feed>"));
    }
    let read = |followed: &[Followed]| {
        let before = tv.requests().len();
        SubsCache::default().refresh(followed, 1_000, Asked { shorts: false, per_channel: FEED_SIZE }, &|_| false, ART_RESERVE, &mut Budget::new(FETCH_BUDGET));
        let asked: Vec<String> = tv.requests()[before..].iter().map(|r| r.url.clone()).collect();
        (asked.iter().filter(|url| url.contains("channel_id=")).count(), asked.iter().filter(|url| url.contains("playlist_id=")).count())
    };
    // A hundred channels are read as many a refresh as there are fetches for.
    assert_eq!(read(&subs), (FETCH_BUDGET - ART_RESERVE, 0));
    // A few have their other feeds read as well, for the count asked for.
    assert_eq!(read(&subs[..3]), (3, 3 * WITHOUT_SHORTS.len()));
}

#[test]
fn a_subscribed_channel_keeps_as_many_videos_as_are_asked_for() {
    let tv = sdk::testing::Host::of::<YouTube>();
    let entries: String = (0..12).map(|n| format!("<entry><yt:videoId>video{n:06}</yt:videoId><title>Video {n}</title><published>2026-10-{:02}T10:00:00+00:00</published></entry>", 28 - n)).collect();
    tv.answer(&Source::Channel("UC1".into()).feed_url(), &format!("<feed xmlns:yt=\"http://www.youtube.com/xml/schemas/2015\"><author><name>One</name></author>{entries}</feed>"));
    let subs = [Followed::subscribed(Subscribed { channel_id: "UC1".into(), title: "One".into() })];
    let kept = |per_channel: usize, now_ms: i64| {
        let mut cache = SubsCache::load();
        cache.refresh(&subs, now_ms, Asked { shorts: false, per_channel }, &|_| false, 0, &mut Budget::new(4));
        cache.save(now_ms);
        SubsCache::load().channels["UC1"].videos.len()
    };
    // A feed read a minute ago is read again at once when the setting has changed.
    assert_eq!((kept(4, FEED_REST_MS), kept(10, FEED_REST_MS + MINUTE_MS), kept(15, FEED_REST_MS + 2 * MINUTE_MS)), (STORED_PER_CHANNEL, 10, 12));
    assert_eq!((kept(15, FEED_REST_MS + 3 * MINUTE_MS), tv.requests().len()), (12, 3));
}

#[test]
fn after_a_changed_setting_no_feed_rests_for_a_read_made_before_it() {
    const HOUR: i64 = 60 * MINUTE_MS;
    let tv = sdk::testing::Host::of::<YouTube>();
    // More subscriptions than one refresh reads, all read an hour in, under four videos and no Shorts.
    let subs: Vec<Followed> = (0..60).map(|n| Followed::subscribed(Subscribed { channel_id: format!("UC{n:03}"), title: format!("Channel {n}") })).collect();
    let channels: serde_json::Map<String, serde_json::Value> = subs.iter().map(|sub| (sub.key.clone(), serde_json::json!({ "title": sub.title, "fetched_ms": HOUR, "attempted_ms": HOUR }))).collect();
    tv.keep(SUBS_KEY, serde_json::json!({ "channels": channels, "asked": "4 false", "asked_ms": 0 }).to_string());
    for sub in &subs {
        tv.answer(&sub.source().feed_url(), FEED);
    }
    let read = |minute: i64, shorts: bool| {
        let (before, now_ms) = (tv.requests().len(), HOUR + minute * MINUTE_MS);
        let mut cache = SubsCache::load();
        if cache.refresh(&subs, now_ms, Asked { shorts, per_channel: 4 }, &|_| false, ART_RESERVE, &mut Budget::new(FETCH_BUDGET)) {
            cache.save(now_ms);
        }
        tv.requests().len() - before
    };
    assert_eq!(read(1, false), 0);
    // With Shorts turned on, as many are read as there are fetches for, and the rest at the next
    // refresh, however lately they were read without.
    assert_eq!((read(2, true), read(3, true), read(4, true)), (FETCH_BUDGET - ART_RESERVE, 60 - (FETCH_BUDGET - ART_RESERVE), 0));
    assert!(SubsCache::load().channels.values().all(|channel| channel.videos.iter().any(|video| video.short)));
    // Each then rests from its own read.
    assert_eq!((read(2 + 24, true), read(2 + 25, true), read(3 + 25, true)), (0, FETCH_BUDGET - ART_RESERVE, 60 - (FETCH_BUDGET - ART_RESERVE)));
}

#[test]
fn a_listed_feed_read_a_short_while_ago_is_not_read_again() {
    let tv = sdk::testing::Host::of::<YouTube>();
    let feed = Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()).feed_url();
    tv.set("channels", "UCBJycsmduvYEL83R_U4JriQ").set("days", "0").at(START_MS).answer(&feed, FEED);
    let asked = || tv.requests().iter().filter(|r| r.url == feed).count();
    let first = tiles_of(&refresh_at(0), "new");
    // A quarter of an hour on the row is as it was, with no feed fetched; at the half hour it is read.
    assert_eq!((tiles_of(&refresh_at(1), "new"), asked()), (first.clone(), 1));
    assert_eq!((tiles_of(&refresh_at(2), "new"), asked()), (first.clone(), 2));
    // A changed setting does not wait: the feed is read at the next refresh, under the new one.
    let at = |minutes: i64| <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + (30 + minutes) * MINUTE_MS, ..Default::default() }).unwrap();
    for (minute, (setting, value, shown)) in [("shorts", "true", 3), ("per_source", "1", 1), ("days", "3650", 1)].into_iter().enumerate() {
        let before = asked();
        tv.set(setting, value);
        assert_eq!((tiles_of(&at(1 + minute as i64), "new").len(), asked()), (shown, before + 1), "{setting}");
        assert_eq!((tiles_of(&at(1 + minute as i64), "new").len(), asked()), (shown, before + 1), "{setting}");
    }
    tv.set("shorts", "false").set("per_source", "4").set("days", "0");
    assert_eq!(tiles_of(&at(4), "new"), first);
}

#[test]
fn signed_out_it_asks_for_a_code_again_and_keeps_nothing_of_the_old_account() {
    let tv = signed_in();
    tv.keep(SUBS_LIST_KEY, r#"{"fetched_ms":0,"channels":[]}"#).keep(SUBS_KEY, "{}").keep(OWN_ROWS_KEY, kept_row("PL1")).keep(DETAILS_KEY, "{}").keep(HANDLES_KEY, "{}");
    assert!(tv.sign_out());
    assert_eq!((tv.kept(TOKEN_KEY), tv.kept(SUBS_LIST_KEY), tv.kept(OWN_ROWS_KEY)), (None, None, None));
    // What is known of videos and channels is not the account's, and stays. So do the feeds
    // kept, which hold channels from the settings too.
    assert!(tv.kept(DETAILS_KEY).is_some() && tv.kept(HANDLES_KEY).is_some() && tv.kept(SUBS_KEY).is_some());
    // The refresh asks Google for a code with the app's details, which are settings and stay.
    tv.answer_with("POST", DEVICE_CODE_URL, sdk::HttpResponse { status: 200, body: r#"{"device_code":"dc","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_in":1800}"#.into(), ..Default::default() });
    let said = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap_err();
    assert!(said.contains("ABCD-EFGH"), "{said}");
    assert_eq!(tv.requests().len(), 1);
    assert!(!tv.requests()[0].headers.contains_key("Authorization") && !tv.requests()[0].body.as_deref().unwrap_or_default().contains("refresh_token"));
    assert!(tv.kept(DEVICE_KEY).is_some() && tv.kept(TOKEN_KEY).is_none());
    drop(tv);

    // Feeds kept for a long list of channels, with no account, are nothing to sign out of.
    let tv = sdk::testing::Host::of::<YouTube>();
    tv.keep(SUBS_KEY, "{}").keep(LISTED_KEY, "{}");
    assert!(!tv.sign_out());
}
