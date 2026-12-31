use super::*;

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd" xmlns:atom="http://www.w3.org/2005/Atom">
 <channel>
  <title>Radiolab</title>
  <image><url>https://img.example/radiolab-small.jpg</url><title>Radiolab</title></image>
  <itunes:image href="https://img.example/radiolab.jpg"/>
  <description>Q&A about <br/> everything</description>
  <item>
   <title><![CDATA[The Other Latif &amp; Co]]></title>
   <guid isPermaLink="false">ep-2</guid>
   <pubDate>Fri, 06 November 2026 10:00:00 -0500</pubDate>
   <enclosure url="https://cdn.example/ep2.mp3" type="audio/mpeg" length="1234"></enclosure>
   <itunes:duration>2:25:12</itunes:duration>
   <itunes:image href="https://img.example/ep2.jpg"/>
   <itunes:season>3</itunes:season><itunes:episode>7</itunes:episode>
  </item>
  <item>
   <title>Older one</title>
   <guid>ep-1</guid>
   <pubDate>Mon, 02 Nov 2026 09:00:00 GMT</pubDate>
   <enclosure url="https://cdn.example/ep1-transcript.txt" type="text/plain"/>
   <enclosure url="https://cdn.example/ep1.mp3" type="audio/mpeg"/>
   <itunes:duration>3600</itunes:duration>
  </item>
  <item>
   <title>Bonus &#8217; newest</title>
   <guid>https://cdn.example/guid/ep-3</guid>
   <pubDate>Sun, 08 Nov 2026 20:30:00 +0000</pubDate>
   <enclosure url="https://cdn.example/ep3.m4a?a=1&amp;b=2&c=3" type="audio/x-m4a"/>
  </item>
  <item>
   <title>Coming soon</title>
   <guid>trailer-1</guid>
   <pubDate>Mon, 09 Nov 2026 08:00:00 +0000</pubDate>
   <itunes:episodeType>trailer</itunes:episodeType>
   <enclosure url="https://cdn.example/trailer.mp3" type="audio/mpeg"/>
  </item>
  <item>
   <title>No file</title>
   <guid>ep-4</guid>
   <pubDate>Sun, 08 Nov 2026 21:30:00 +0000</pubDate>
  </item>
  <item>
   <title>Older one</title>
   <guid>ep-1</guid>
   <enclosure url="https://cdn.example/ep1.mp3" type="audio/mpeg"/>
  </item>
 </channel>
</rss>"#;

#[test]
fn a_feed_becomes_a_show_with_its_episodes_newest_first() {
    let show = parse_feed(FEED, "https://feeds.example/radiolab");
    assert_eq!(show.title, "Radiolab");
    assert_eq!(show.image.as_deref(), Some("https://img.example/radiolab.jpg"), "the iTunes picture wins over the RSS one");
    let titles: Vec<&str> = show.episodes.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Coming soon", "Bonus \u{2019} newest", "The Other Latif & Co", "Older one"]);
    assert_eq!(show.latest().map(|e| e.title.as_str()), Some("Bonus \u{2019} newest"), "a trailer is not the latest episode");
    let latif = &show.episodes[2];
    assert_eq!(latif.url, "https://cdn.example/ep2.mp3", "an enclosure that is not self-closing still counts");
    assert_eq!(latif.published_ms, sdk::parse_iso8601("2026-11-06T15:00:00Z").unwrap(), "a month in full is read");
    assert_eq!(latif.duration_ms, Some(8_712_000));
    assert_eq!(latif.image.as_deref(), Some("https://img.example/ep2.jpg"));
    assert_eq!((latif.season, latif.number), (Some(3), Some(7)));
    assert_eq!(latif.id, episode_id("https://feeds.example/radiolab", "ep-2", ""));
    assert_ne!(latif.id, episode_id("https://feeds.example/other", "ep-2", ""), "short guids are one show's own");
    assert_eq!(show.episodes[1].id, fnv("https://cdn.example/guid/ep-3"), "a guid that is an address stands alone");
    assert_eq!(show.episodes[1].url, "https://cdn.example/ep3.m4a?a=1&b=2&c=3", "a bare ampersand in an address is kept");
    let older = &show.episodes[3];
    assert_eq!(older.url, "https://cdn.example/ep1.mp3", "the transcript is not the episode");
    assert_eq!(older.duration_ms, Some(3_600_000));
    assert_eq!(show.episodes.iter().filter(|e| e.title == "Older one").count(), 1);
}

#[test]
fn atom_feeds_and_text_images_are_read_too() {
    let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><title>Atomic</title><itunes:image>https://img.example/atomic.jpg</itunes:image>
          <entry><title>One</title><id>urn:uuid:12345678-1234-1234-1234-123456789abc</id><updated>2026-11-09T10:00Z</updated><link rel="enclosure" href="https://cdn.example/one.mp3" type="audio/mpeg"></link></entry></feed>"#;
    let show = parse_feed(atom, "https://feeds.example/atomic");
    assert_eq!(show.title, "Atomic");
    assert_eq!(show.image.as_deref(), Some("https://img.example/atomic.jpg"));
    assert_eq!(show.episodes.len(), 1);
    assert_eq!(show.episodes[0].url, "https://cdn.example/one.mp3");
    assert_eq!(show.episodes[0].published_ms, sdk::parse_iso8601("2026-11-09T10:00:00Z").unwrap());
    assert_eq!(parse_feed("<html>not a feed</html>", "https://x").episodes.len(), 0);
}

#[test]
fn episodes_and_shows_become_tiles() {
    let show = parse_feed(FEED, "https://feeds.example/radiolab");
    let item = episode_item(&show, &show.episodes[2], 3, true);
    assert_eq!(item.title, "The Other Latif & Co");
    assert_eq!(item.subtitle.as_deref(), Some("Radiolab, 2 hours 25 minutes"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("3"), Some("7")));
    assert_eq!(item.thumbnail.as_deref(), Some("https://img.example/ep2.jpg"));
    assert_eq!(item.action.play.as_deref(), Some("https://cdn.example/ep2.mp3"));
    assert_eq!(item.action.title.as_deref(), Some("The Other Latif & Co"));
    assert_eq!(item.action.media, sdk::Media::Audio);
    assert!(item.is_new);
    assert_eq!(item.row.as_deref(), Some("new"));
    let plain = episode_item(&show, &show.episodes[1], 1, false);
    assert_eq!(plain.subtitle.as_deref(), Some("Radiolab"));
    assert_eq!(plain.thumbnail.as_deref(), Some("https://img.example/radiolab.jpg"));
    assert_eq!((plain.season, plain.episode), (None, None));
    let tile = show_item(&show, 1).unwrap();
    assert_eq!((tile.title.as_str(), tile.subtitle.as_deref(), tile.row.as_deref()), ("Radiolab", Some("Latest: Bonus \u{2019} newest"), Some("shows")));
    assert_eq!(tile.action.play.as_deref(), Some("https://cdn.example/ep3.m4a?a=1&b=2&c=3"));
    assert_eq!(length_text(48 * 60_000), "48 minutes");
    assert_eq!(length_text(2 * 3_600_000), "2 hours");
    assert_eq!(length_text(20_000), "1 minute");
    assert_eq!(length_text(61 * 60_000), "1 hour 1 minute");
}

#[test]
fn only_a_file_the_feed_calls_audio_goes_to_an_audio_player() {
    let feed = |kind: &str| format!(r#"<rss><channel><title>Show</title><item><title>One</title><guid>1</guid><enclosure url="https://cdn.example/1" {kind}/></item></channel></rss>"#);
    let media = |kind: &str| episode_item(&parse_feed(&feed(kind), "https://feeds.example/show"), &parse_feed(&feed(kind), "https://feeds.example/show").episodes[0], 1, false).action.media;
    assert_eq!(media(r#"type="audio/mpeg""#), sdk::Media::Audio);
    assert_eq!(media(r#"type="video/mp4""#), sdk::Media::Video);
    // A feed that does not say is offered as video.
    assert_eq!(media(""), sdk::Media::Video);
}

#[test]
fn dates_and_durations_come_in_every_shape() {
    let expect = sdk::parse_iso8601("2026-11-09T10:00:00Z").unwrap();
    assert_eq!(parse_date("Mon, 09 Nov 2026 10:00:00 +0000"), Some(expect));
    assert_eq!(parse_date("09 Nov 2026 10:00:00 GMT"), Some(expect));
    assert_eq!(parse_date("Mon, 9 Nov 2026 05:00:00 EST"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 20:00:00 +1000"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 20:00:00 GMT+1000"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 15:30:00 +05:30"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 21:00:00 AEDT"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 11:00:00 CET"), Some(expect));
    assert_eq!(parse_date("Wed, 04 Sept 2026 10:00:00 +0000"), sdk::parse_iso8601("2026-09-04T10:00:00Z"));
    assert_eq!(parse_date("Mon, 09 Nov 26 10:00 +0000"), Some(expect));
    assert_eq!(parse_date("2026-11-09T10:00:00Z"), Some(expect));
    assert_eq!(parse_date("2026-11-09T10:00Z"), Some(expect));
    assert_eq!(parse_date("2026-11-09T10:00+00:00"), Some(expect));
    assert_eq!(parse_date("2026-11-09"), sdk::parse_iso8601("2026-11-09T00:00:00Z"));
    assert_eq!(parse_date("Mon, 32 Nov 2026 10:00:00 +0000"), None);
    // A zone by a name nobody knows is read as UTC.
    assert_eq!(parse_date("Mon, 09 Nov 2026 10:00:00 XYZ"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 10:00:00 WET"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 12:00:00 MESZ"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 11:00:00 GMT+1"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 15:30:00 IST"), Some(expect));
    // A name for both of a zone's clocks goes by the day.
    assert_eq!(parse_date("Mon, 09 Nov 2026 02:00:00 PT"), Some(expect));
    assert_eq!(parse_date("Thu, 09 Jul 2026 03:00:00 PT"), sdk::parse_iso8601("2026-07-09T10:00:00Z"));
    assert_eq!(parse_date("Mon, 09 Nov 2026 21:00:00 AET"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 18:00:00 WITA"), Some(expect));
    // A clock of twelve hours is read as one, and its half of the day is never taken for a zone.
    assert_eq!(parse_date("Mon, 09 Nov 2026 5:00 AM EST"), Some(expect));
    assert_eq!(parse_date("Mon, 09 Nov 2026 10:00:00PM NZT"), sdk::parse_iso8601("2026-11-09T09:00:00Z"));
    assert_eq!((parse_date("Mon, 09 Nov 2026 12:00 AM GMT"), parse_date("Mon, 09 Nov 2026 10:00 AM GMT")), (sdk::parse_iso8601("2026-11-09T00:00:00Z"), Some(expect)));
    assert_eq!((parse_date("Mon, 09 Nov 2026 22:00 PM NZT"), parse_date("Mon, 09 Nov 2026 00:00 AM GMT"), parse_date("Mon, 09 Nov 2026 25:00 PM GMT")), (sdk::parse_iso8601("2026-11-09T09:00:00Z"), sdk::parse_iso8601("2026-11-09T00:00:00Z"), None));
    assert_eq!(parse_date("Mon, 09 Nov 2026 10:00:00 +12345"), None);
    assert_eq!(parse_date(""), None);
    // Text that is no date is refused wherever its letters fall.
    assert_eq!(parse_date("aaaaaaaaaaTaaaa\u{e9}"), None);
    assert_eq!(parse_duration("48:12"), Some(2_892_000));
    assert_eq!(parse_duration("1:02:03"), Some(3_723_000));
    assert_eq!(parse_duration("3723.5"), Some(3_723_000));
    assert_eq!(parse_duration("0"), None);
    assert_eq!(parse_duration("soon"), None);
    assert_eq!(fnv("ep-2").len(), 16);
}

#[test]
fn broken_entities_are_read_as_written() {
    assert_eq!(unescape_soft("Tom&nbsp;and Jerry &amp; friends &#8217; &#x2019; &unknown; Q&A"), "Tom and Jerry & friends \u{2019} \u{2019} &unknown; Q&A");
    assert_eq!(unescape_soft("plain &amp; simple"), "plain & simple");
    assert_eq!(unescape_soft("Caf&eacute; &Ouml;l &ndash; &ldquo;&euro;5&rdquo; &hellip; &eacute"), "Caf\u{e9} \u{d6}l \u{2013} \u{201c}\u{20ac}5\u{201d} \u{2026} &eacute");
    // In a feed's own text, in its escaped text and in an attribute alike.
    let feed = r#"<rss><channel><title>Caf&eacute; du matin</title><item><title><![CDATA[L&rsquo;&eacute;t&eacute; &agrave; Paris]]></title><guid>1</guid><enclosure url="https://cdn.example/1.mp3?a=1&amp;b=2" type="audio/mpeg"/></item><item><title>&Uuml;ber &laquo;uns&raquo;</title><guid>2</guid><enclosure url="https://cdn.example/2.mp3" type="audio/mpeg"/></item></channel></rss>"#;
    let show = parse_feed(feed, "https://feeds.example/cafe");
    assert_eq!((show.title.as_str(), show.episodes.iter().map(|e| e.title.as_str()).collect::<Vec<_>>()), ("Caf\u{e9} du matin", vec!["L\u{2019}\u{e9}t\u{e9} \u{e0} Paris", "\u{dc}ber \u{ab}uns\u{bb}"]));
    assert_eq!(unescape_soft("https://x/?a=1&b=2"), "https://x/?a=1&b=2");
}

#[test]
fn a_feed_link_with_feed_set_before_its_address_is_read() {
    let s = parse_sources("feed:https://feeds.example/a Feed:http://feeds.example/b feed://feeds.example/c").unwrap();
    assert_eq!(s, vec![Source::Feed("https://feeds.example/a".into()), Source::Feed("http://feeds.example/b".into()), Source::Feed("https://feeds.example/c".into())]);
}

#[test]
fn sources_are_feeds_apple_links_or_opml() {
    assert_eq!(parse_sources("https://a.example/x，https://b.example/y").unwrap(), vec![Source::Feed("https://a.example/x".into()), Source::Feed("https://b.example/y".into())]);
    let s = parse_sources("https://feeds.example/a\nhttps://podcasts.apple.com/au/podcast/radiolab/id152249110?uo=4, feed://feeds.example/b\nfeeds.example/c https://feeds.example/a HTTPS://Feeds.Example/D pcast://feeds.example/e https://overcast.fm/itunes394775318/99-invisible https://pod.link/152249110 https://files.example/subs.opml").unwrap();
    assert_eq!(
        s,
        vec![
            Source::Feed("https://feeds.example/a".into()),
            Source::Apple("152249110".into()),
            Source::Feed("https://feeds.example/b".into()),
            Source::Feed("https://feeds.example/c".into()),
            Source::Feed("https://Feeds.Example/D".into()),
            Source::Feed("https://feeds.example/e".into()),
            Source::Apple("394775318".into()),
            Source::Opml("https://files.example/subs.opml".into()),
        ]
    );
    assert!(parse_sources("https://podcasts.apple.com/us/browse").unwrap_err().contains("without a podcast id"));
    assert!(parse_sources("radiolab").unwrap_err().contains("not a feed link"));
    // Only Apple's own names are Apple links, and a comma inside an address stays in it.
    assert_eq!(parse_sources("https://pineapple.com/feed.xml").unwrap(), vec![Source::Feed("https://pineapple.com/feed.xml".into())]);
    assert!(parse_sources("https://music.apple.com/us/album/x").unwrap_err().contains("without a podcast id"));
    assert_eq!(parse_sources("https://feeds.example/show?tags=a,b;c").unwrap(), vec![Source::Feed("https://feeds.example/show?tags=a,b;c".into())]);
    assert_eq!(parse_sources("feeds.example/a,feeds.example/b;").unwrap(), vec![Source::Feed("https://feeds.example/a".into()), Source::Feed("https://feeds.example/b".into())]);
    assert!(parse_sources("ftp://x.example/feed").unwrap_err().contains("not a link Lounge can fetch"));
    // A link that cannot be read is named by its start alone, and a word that is no link not at all.
    assert_eq!(parse_sources("rss://user:pass@Members.example.com:8443/rss/SECRETKEY?t=1").unwrap_err(), "\"rss://Members.example.com:8443\" is not a link Lounge can fetch. Check the podcasts in the plugin's settings.");
    assert_eq!(parse_sources("nas.example.com/rss/SECRETKEY?url=https://a.example.com/x").unwrap(), vec![Source::Feed("https://nas.example.com/rss/SECRETKEY?url=https://a.example.com/x".into())]);
    assert_eq!(parse_sources("https://members.example.com/rss/ SECRETKEY").unwrap_err(), "One of the podcasts is not a feed link or an Apple Podcasts link. Check the podcasts in the plugin's settings.");
    assert_eq!(apple_id("https://podcasts.apple.com/gb/podcast/id152249110"), Some("152249110".into()));
    assert_eq!(apple_id("https://itunes.apple.com/lookup?id=152249110"), Some("152249110".into()));
    assert_eq!(apple_storefront("https://podcasts.apple.com/au/podcast/x/id1"), Some("au".into()));
    assert_eq!(apple_storefront("https://podcasts.apple.com/podcast/x/id1"), None);
    let opml = r#"<?xml version="1.0"?><opml version="2.0"><body><outline text="Tech"><outline type="rss" text="Syntax" xmlUrl="https://feed.syntax.fm/rss?a=1&amp;b=2" htmlUrl="https://syntax.fm"/><outline type="rss" text="Dup" xmlUrl='https://feed.syntax.fm/rss?a=1&amp;b=2'/></outline></body></opml>"#;
    assert_eq!(parse_sources(opml).unwrap(), vec![Source::Feed("https://feed.syntax.fm/rss?a=1&b=2".into())]);
    let d: Directory = serde_json::from_str(r#"{"resultCount":1,"results":[{"wrapperType":"track","collectionId":152249110,"collectionName":"Radiolab","artistName":"WNYC Studios","feedUrl":"https://feeds.simplecast.com/EmVW7VGp","artworkUrl600":"https://is1-ssl.mzstatic.com/x/600x600bb.jpg"}]}"#).unwrap();
    assert_eq!(d.results[0].feed_url, "https://feeds.simplecast.com/EmVW7VGp");
}

#[test]
fn feeds_are_asked_for_longest_ago_first_and_kept_when_they_fail() {
    let mut cache = FeedCache::default();
    let kept = parse_feed(FEED, "https://feeds.example/kept");
    cache.shows.insert("https://feeds.example/kept".into(), Show { fetched_ms: 500, attempted_ms: 500, ..kept });
    cache.shows.insert("https://feeds.example/gone".into(), Show { fetched_ms: 900, ..Default::default() });
    cache.shows.insert("https://feeds.example/huge".into(), Show { oversized_ms: 950, attempted_ms: 950, ..Default::default() });
    let feeds: Vec<FeedRef> = ["https://feeds.example/kept", "https://feeds.example/new", "https://feeds.example/huge"].iter().map(|u| FeedRef { url: u.to_string(), apple_id: None, art: None, from_tv: false, name: String::new() }).collect();
    let mut budget = Budget { fetches: FEEDS_PER_REFRESH - 1, ..Default::default() };
    let mut failures = Vec::new();
    // One fetch left: the never-asked feed goes first and, off the TV, fails; the kept one stays.
    let gone = cache.refresh(&feeds, 1_000, &mut budget, &mut failures, &mut Vec::new());
    assert!(gone.is_empty());
    assert_eq!(budget.fetches, FEEDS_PER_REFRESH);
    assert_eq!(failures.len(), 1);
    assert!(failures[0].starts_with("The feed at feeds.example didn't answer."), "{}", failures[0]);
    assert!(!cache.shows.contains_key("https://feeds.example/gone"));
    assert_eq!(cache.shows["https://feeds.example/kept"].episodes.len(), 4);
    assert_eq!(cache.shows["https://feeds.example/kept"].fetched_ms, 500);
    assert_eq!(cache.shows["https://feeds.example/new"].attempted_ms, 1_000, "a failed feed is not first in line again");
    // A feed found too big yesterday is left alone today, and still said to be.
    let mut budget = Budget::default();
    failures.clear();
    cache.refresh(&feeds[2..], 1_000 + DAY_MS / 2, &mut budget, &mut failures, &mut Vec::new());
    assert_eq!(budget.fetches, 0);
    assert_eq!(failures, [Named::of("https://feeds.example/huge", "").too_large()]);
}

/// A feed of `n` episodes a day apart, the newest on 9 November 2026, up to 31 of them.
fn feed_with(title: &str, n: usize) -> String {
    let items: String = (0..n)
        .map(|i| format!(r#"<item><title>{title} {i}</title><guid>{title}-{i}</guid><pubDate>{}</pubDate><enclosure url="https://cdn.example/{title}/{i}.mp3" type="audio/mpeg"/><itunes:duration>{}</itunes:duration></item>"#, if i < 9 { format!("{:02} Nov 2026 10:00:00 +0000", 9 - i) } else { format!("{:02} Oct 2026 10:00:00 +0000", 40 - i) }, 600 * (i + 1)))
        .collect();
    format!(r#"<rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel><title>{title}</title><itunes:image href="https://img.example/{title}.jpg"/>{items}</channel></rss>"#)
}

const NOW: i64 = 1_794_225_600_000;

/// A TV following a feed link, an Apple link and an OPML list from the settings alone.
fn settings_only_tv() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.set("feeds", "https://feeds.example/radiolab\nhttps://podcasts.apple.com/au/podcast/x/id152249110, https://files.example/subs.opml")
        .at(NOW)
        .answer("https://itunes.apple.com/lookup?id=152249110", r#"{"resultCount":1,"results":[{"collectionId":152249110,"collectionName":"Apple Show","artistName":"Someone","feedUrl":"https://feeds.example/apple","artworkUrl600":"https://is1-ssl.mzstatic.com/apple/600x600bb.jpg"}]}"#)
        .answer("https://files.example/subs.opml", r#"<opml><body><outline xmlUrl="https://feeds.example/listed"/></body></opml>"#)
        .answer_with("GET", "https://feeds.example/radiolab", HttpResponse { status: 200, body: FEED.into(), headers: [("ETag".to_string(), "\"r1\"".to_string())].into(), ..Default::default() })
        .answer("https://feeds.example/apple", &feed_with("Apple", 4))
        .answer("https://feeds.example/listed", &feed_with("Listed", 12));
    tv
}

/// What a refresh published and asked for, in a form to compare.
fn published(items: &[Item], tv: &sdk::testing::Host) -> String {
    let asked: Vec<String> = tv.requests().iter().map(|r| format!("{} {:?}", r.url, r.headers)).collect();
    format!("{}\n{}", serde_json::to_string_pretty(items).unwrap(), asked.join("\n"))
}

#[test]
fn with_nothing_followed_on_the_tv_a_refresh_matches_the_recorded_one() {
    let tv = settings_only_tv();
    let first = refresh_at(NOW).unwrap();
    let second = refresh_at(NOW + 1_800_000).unwrap();
    let got = format!("{}\n{}", published(&first, &tv), serde_json::to_string_pretty(&second).unwrap()).replace(concat!("Lounge/", env!("CARGO_PKG_VERSION"), " "), "Lounge/VERSION ");
    // What a TV with these settings alone publishes and asks for.
    assert!(got == include_str!("testdata/settings-only.txt"), "the refresh changed:\n{got}");
}

const SEARCH: &str = "https://itunes.apple.com/search?media=podcast&entity=podcast&limit=12&term=radio";
const RADIOLAB: &str = "https://feeds.example/radiolab";
const FOUND_RADIO: &str = r#"{"resultCount":2,"results":[{"collectionId":152249110,"collectionName":"Radiolab","artistName":"WNYC Studios","feedUrl":"https://feeds.example/radiolab","artworkUrl600":"https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"},{"collectionId":7,"collectionName":"Radio Nowhere","artistName":"","feedUrl":"","artworkUrl600":"https://is1-ssl.mzstatic.com/x.jpg"}]}"#;

#[test]
fn with_its_last_feed_taken_away_nothing_is_left_on_show() {
    let tv = settings_only_tv();
    let noted = || String::from_utf8(tv.kept(sdk::NOTE_KEY).unwrap_or_default()).unwrap();
    assert!(!refresh_at(NOW).unwrap().is_empty());
    assert_eq!(noted(), "");
    // An error here would leave the episodes on the home.
    tv.set("feeds", "");
    assert_eq!(refresh_at(NOW + 60_000), Ok(Vec::new()));
    assert!(noted().starts_with("No podcasts yet."), "{}", noted());
}

fn refresh_at(now_ms: i64) -> Result<Vec<Item>, String> {
    <Podcasts as sdk::Plugin>::refresh(&RefreshContext { now_ms, ..Default::default() })
}

fn sheet(id: &str) -> Sheet {
    <Podcasts as sdk::Plugin>::sheet(id).unwrap()
}

fn press(row: &SheetRow) -> Result<Action, String> {
    <Podcasts as sdk::Plugin>::resolve(row.resolve.as_deref().unwrap())
}

fn row<'a>(sheet: &'a Sheet, id: &str) -> &'a SheetRow {
    sheet.rows.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("no row {id} in {:?}", sheet.rows))
}

#[test]
fn a_show_found_in_search_is_followed_from_its_sheet_and_let_go_from_its_tile() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
    let noted = || String::from_utf8(tv.kept(sdk::NOTE_KEY).unwrap_or_default()).unwrap();
    assert_eq!(refresh_at(NOW), Ok(Vec::new()));
    assert!(noted().starts_with("No podcasts yet."));

    // A result opens the show's sheet; one without a feed is left out.
    let found = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap();
    assert_eq!(found.len(), 1);
    let id = found[0].action.sheet.clone().unwrap();
    assert_eq!((found[0].action.resolve.as_deref(), found[0].thumbnail.as_deref()), (None, Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg")));

    // The sheet reads only the start of the feed, with less time than a refresh.
    let first = sheet(&id);
    let read = tv.requests().last().cloned().unwrap();
    assert_eq!((read.url.as_str(), read.headers.get("Range").map(String::as_str), read.timeout_ms), (RADIOLAB, Some("bytes=0-262143"), SHEET_TIMEOUT_MS));
    assert_eq!((first.title.as_str(), first.subtitle.as_deref()), ("Radiolab", Some("WNYC Studios")));
    assert_eq!(first.rows[0].title, "Follow");
    let titles: Vec<&str> = first.rows[2..].iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Bonus \u{2019} newest", "The Other Latif & Co", "Older one"], "no trailer");
    assert_eq!(first.rows[3].subtitle.as_deref(), Some("2 hours 25 minutes"));
    // Read again every few seconds while it is open, it asks the feed nothing more.
    let asked = tv.requests().len();
    assert_eq!(sheet(&id), first);
    assert_eq!(tv.requests().len(), asked);
    assert_eq!(press(&first.rows[3]).unwrap().play.as_deref(), Some("https://cdn.example/ep2.mp3"));

    // Following does the work itself, so the TV refreshes at once, and the row turns round.
    let followed = press(row(&first, "follow")).unwrap();
    assert!(followed.did_the_work() && followed.say.is_none());
    assert_eq!(row(&sheet(&id), "follow").title, "Stop following");

    // The refresh reads it as it would a pasted feed, under Apple's cover, with a way back to the sheet.
    let items = refresh_at(NOW).unwrap();
    let tile = items.iter().find(|i| i.row.as_deref() == Some("shows")).unwrap();
    assert_eq!((tile.title.as_str(), tile.thumbnail.as_deref(), tile.more.as_deref()), ("Radiolab", Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"), Some(id.as_str())));
    assert_eq!(tile.action.play.as_deref(), Some("https://cdn.example/ep3.m4a?a=1&b=2&c=3"), "the tile still plays the latest");
    assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("new")).count(), 3);
    assert!(items.iter().all(|i| i.more.as_deref() == Some(id.as_str())));

    // From the tile the sheet is drawn from what the refresh kept, with nothing to fetch.
    let asked = tv.requests().len();
    let from_tile = sheet(&id);
    assert_eq!(tv.requests().len(), asked);
    let stop = row(&from_tile, "follow");
    assert_eq!(stop.title, "Stop following");
    assert!(press(stop).unwrap().did_the_work());

    // Let go, the show leaves the home and its sheet stays drawn, ready to follow again.
    assert_eq!(refresh_at(NOW + 60_000), Ok(Vec::new()));
    assert!(noted().starts_with("No podcasts yet."));
    assert_eq!(refresh_at(NOW + 120_000), Ok(Vec::new()));
    let after = sheet(&id);
    assert_eq!((after.title.as_str(), after.rows[0].title.as_str(), after.rows.len()), ("Radiolab", "Follow", 5));
    assert_eq!(tv.requests().len(), asked, "the sheet kept the episodes it showed");
}

#[test]
fn a_sheet_whose_feed_fails_still_follows_and_tries_again_a_minute_later() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).answer(SEARCH, FOUND_RADIO).fail("GET", RADIOLAB, "timed out").answer(RADIOLAB, FEED);
    let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
    let failed = sheet(&id);
    assert_eq!(failed.title, "Radiolab", "the name comes from the search");
    assert_eq!(failed.rows.len(), 2);
    assert_eq!(failed.rows[1].subtitle.as_deref(), Some("Its episodes can't be shown, but it can be followed all the same."));
    assert!(tv.logs().iter().any(|l| l.starts_with("warn: The feed of Radiolab didn't answer.")));
    // Read again within the minute, it does not wait on the feed again.
    let asked = tv.requests().len();
    assert_eq!(sheet(&id), failed);
    assert_eq!(tv.requests().len(), asked);
    tv.at(NOW + PEEK_RETRY_MS);
    assert_eq!(sheet(&id).rows.len(), 5);
    assert_eq!(tv.requests().len(), asked + 1);
    // Following needs no feed.
    tv.at(NOW);
    let ok = press(&failed.rows[0]).unwrap();
    assert!(ok.did_the_work());
    let kept: Vec<Followed> = serde_json::from_slice(&tv.kept(FOLLOWED_KEY).unwrap()).unwrap();
    assert_eq!(kept, [Followed { feed: RADIOLAB.into(), name: "Radiolab".into(), art: Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg".into()) }]);
}

#[test]
fn a_show_in_the_settings_under_another_spelling_is_one_show() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    let typed = "http://Feeds.Example/radiolab/";
    tv.at(NOW).set("feeds", typed).answer(SEARCH, FOUND_RADIO).answer(typed, FEED);
    let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
    // Only in the settings, the TV cannot follow it or let it go, and says where it is.
    let listed = sheet(&id);
    assert_eq!((listed.rows[0].title.as_str(), listed.rows[0].kind, listed.rows[0].resolve.as_deref()), ("Added in the plugin's settings", sdk::SheetRowKind::Text, None));
    assert!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).unwrap().did_the_work());
    assert_eq!(tv.kept(FOLLOWED_KEY), None);

    // Followed on the TV under Apple's spelling as well, it is one show, read once, and
    // its sheet lets the TV's following go and says it is in the settings too.
    tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#));
    let items = refresh_at(NOW).unwrap();
    let tiles: Vec<&Item> = items.iter().filter(|i| i.row.as_deref() == Some("shows")).collect();
    assert_eq!(tiles.len(), 1);
    assert_eq!(tiles[0].id, format!("show:{}", fnv(typed)), "ids follow the address as it was typed");
    assert_eq!(tv.requests().iter().filter(|r| r.url == typed).count(), 1);
    let both = sheet(&id);
    assert_eq!((both.rows[0].title.as_str(), both.rows[1].title.as_str(), both.rows[1].kind), ("Stop following", "Also added in the plugin's settings", sdk::SheetRowKind::Text));
    assert_eq!(sheet(tiles[0].more.as_deref().unwrap()).rows[0].title, "Stop following");
}

#[test]
fn an_apple_link_not_yet_looked_up_is_known_from_search() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).set("feeds", "https://podcasts.apple.com/us/podcast/radiolab/id152249110").answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
    let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
    assert_eq!(sheet(&id).rows[0].title, "Added in the plugin's settings");
    // Neither the sheet nor a press writes what only the refresh keeps.
    assert_eq!(tv.kept(STOREFRONT_KEY), None);
    tv.answer("https://itunes.apple.com/lookup?id=152249110", FOUND_RADIO);
    refresh_at(NOW).unwrap();
    assert_eq!(tv.kept(STOREFRONT_KEY).as_deref(), Some(b"us".as_slice()));
}

#[test]
fn a_feed_that_is_gone_is_not_offered_to_follow_but_a_slow_one_is() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    // The feed answers 404, then with a page that is no feed, then not at all.
    tv.at(NOW).answer(SEARCH, FOUND_RADIO).answer_with("GET", RADIOLAB, HttpResponse { status: 404, ..Default::default() }).answer(RADIOLAB, "<html><body>Moved</body></html>").fail("GET", RADIOLAB, "timed out");
    let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
    let gone = sheet(&id);
    assert_eq!(gone.rows.len(), 1);
    assert_eq!((gone.rows[0].title.as_str(), gone.rows[0].subtitle.as_deref(), gone.rows[0].kind), ("Can't be followed", Some("There is no podcast feed at its address."), sdk::SheetRowKind::Text));
    assert_eq!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).unwrap_err(), "There is no podcast feed at this podcast's address, so it can't be followed.");
    assert_eq!(tv.kept(FOLLOWED_KEY), None);
    // A page that is no feed is the same.
    tv.at(NOW + PEEK_RETRY_MS);
    assert_eq!(sheet(&id).rows[0].kind, sdk::SheetRowKind::Text);
    // One that is only slow can still be followed.
    tv.at(NOW + 2 * PEEK_RETRY_MS);
    assert_eq!(sheet(&id).rows[0].title, "Follow");
}

#[test]
fn a_followed_show_whose_feed_dies_keeps_a_tile_to_be_let_go_from() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED).answer_with("GET", RADIOLAB, HttpResponse { status: 404, ..Default::default() });
    let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
    press(&sheet(&id).rows[0]).unwrap();
    // Gone by the refresh that follows, the show alone does not fail it: its tile opens its sheet.
    let items = refresh_at(NOW).unwrap();
    assert_eq!(items.len(), 1);
    let tile = &items[0];
    assert_eq!((tile.title.as_str(), tile.subtitle.as_deref(), tile.action.sheet.as_deref(), tile.more.as_deref()), ("Radiolab", Some("No episodes to show"), Some(id.as_str()), Some(id.as_str())));
    assert!(tv.logs().contains(&"warn: The feed of Radiolab is gone. Stop following it from its tile on the home.".to_string()), "{:?}", tv.logs());
    tv.at(NOW + PEEK_KEPT_MS);
    let dead = sheet(&id);
    assert_eq!((dead.rows[0].title.as_str(), dead.rows[1].subtitle.as_deref()), ("Stop following", Some("There is no podcast feed at its address any more.")));
    assert!(press(&dead.rows[0]).unwrap().did_the_work());
    assert_eq!(refresh_at(NOW).unwrap(), Vec::new());
    // Let go, it is still known to be gone and is not offered to follow again.
    let after = sheet(&id);
    assert_eq!(after.rows[0].kind, sdk::SheetRowKind::Text);
    assert!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).is_err());

    // Beside a show that is fine, a followed one that does not answer is said with its way out.
    let tv2 = {
        drop(tv);
        sdk::testing::Host::of::<Podcasts>()
    };
    tv2.at(NOW).set("feeds", "https://feeds.example/fine").answer("https://feeds.example/fine", &feed_with("Fine", 2)).fail("GET", RADIOLAB, "timed out");
    tv2.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#));
    let items = refresh_at(NOW).unwrap();
    assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("shows")).count(), 2);
    assert!(tv2.logs().iter().any(|l| l.ends_with("didn't answer. Check the TV's connection, or stop following the podcast from its tile on the home.")), "{:?}", tv2.logs());
    let slow = sheet(&id);
    assert_eq!((slow.rows[1].title.as_str(), slow.rows[1].subtitle.as_deref()), ("The feed didn't answer", Some("Its episodes can't be shown. Try again later.")));
}

#[test]
fn a_refresh_fails_only_when_no_show_from_either_place_has_episodes() {
    const DEAD: &str = "https://feeds.example/dead";
    const SETTINGS_SAY: &str = "There is no feed at feeds.example any more. Check the link in the plugin's settings.";
    let tv_says = |name: &str| format!("warn: The feed of {name} is gone. Stop following it from its tile on the home.");
    let gone = HttpResponse { status: 404, ..Default::default() };
    let tiles = |items: &[Item]| items.iter().filter(|i| i.row.as_deref() == Some("shows")).map(|i| (i.title.clone(), i.subtitle.clone().unwrap_or_default())).collect::<Vec<_>>();
    let follow = |tv: &sdk::testing::Host, url: &str, name: &str| {
        tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{url}","name":"{name}"}}]"#));
    };

    // The settings' feed is dead and a followed show is fine: the home goes on, the log says why.
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).set("feeds", DEAD).answer_with("GET", DEAD, gone.clone()).answer(RADIOLAB, FEED);
    assert_eq!(refresh_at(NOW).unwrap_err(), SETTINGS_SAY, "alone it fails the refresh");
    follow(&tv, RADIOLAB, "Radiolab");
    let items = refresh_at(NOW + DAY_MS).unwrap();
    assert_eq!(tiles(&items), [("Radiolab".to_string(), "Latest: Bonus \u{2019} newest".to_string())]);
    assert!(tv.logs().contains(&format!("warn: {SETTINGS_SAY}")));
    assert_eq!(tv.kept(sdk::NOTE_KEY).as_deref(), Some(SETTINGS_SAY.as_bytes()));
    drop(tv);

    // The settings' feed is fine and a followed show is dead: its tile stays, its log line points to it.
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).set("feeds", RADIOLAB).answer(RADIOLAB, FEED).answer_with("GET", DEAD, gone.clone());
    follow(&tv, DEAD, "Dead");
    let items = refresh_at(NOW).unwrap();
    assert_eq!(tiles(&items).len(), 2);
    assert!(tiles(&items).contains(&("Dead".to_string(), "No episodes to show".to_string())));
    assert!(tv.logs().contains(&tv_says("Dead")));
    drop(tv);

    // Both dead: the settings' own sentence, as ever.
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).set("feeds", DEAD).answer_with("GET", DEAD, gone.clone()).answer_with("GET", RADIOLAB, gone.clone());
    follow(&tv, RADIOLAB, "Radiolab");
    assert_eq!(refresh_at(NOW).unwrap_err(), SETTINGS_SAY);
    drop(tv);

    // Nothing in the settings and every followed show dead: no failure, and a tile to let each go.
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).answer_with("GET", DEAD, gone);
    follow(&tv, DEAD, "Dead");
    let items = refresh_at(NOW).unwrap();
    assert_eq!(tiles(&items), [("Dead".to_string(), "No episodes to show".to_string())]);
    assert!(tv.logs().contains(&tv_says("Dead")));
}

#[test]
fn a_show_let_go_because_its_feed_died_is_not_offered_again() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).answer(RADIOLAB, FEED).answer_with("GET", RADIOLAB, HttpResponse { status: 404, ..Default::default() });
    tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#));
    refresh_at(NOW).unwrap();
    // Dead at the next refresh, it keeps its old episodes, and its sheet reads no feed.
    let items = refresh_at(NOW + DAY_MS).unwrap();
    let tile = items.iter().find(|i| i.row.as_deref() == Some("shows")).unwrap();
    let open = sheet(tile.more.as_deref().unwrap());
    let asked = tv.requests().len();
    assert_eq!((open.rows[0].title.as_str(), open.rows[1].title.as_str()), ("Stop following", "No podcast feed"));
    assert!(press(&open.rows[0]).unwrap().did_the_work());
    assert_eq!(refresh_at(NOW + DAY_MS).unwrap(), Vec::new());
    let after = sheet(tile.more.as_deref().unwrap());
    assert_eq!(after.rows[0].title, "Can't be followed");
    assert!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).is_err());
    assert_eq!(tv.requests().len(), asked, "the refresh's note was enough");
}

#[test]
fn a_show_followed_but_not_yet_read_says_its_episodes_are_coming() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    let listed: Vec<String> = (0..FEEDS_PER_REFRESH).map(|i| format!("https://feeds.example/{i}")).collect();
    tv.at(NOW).set("feeds", &listed.join(" "));
    for url in &listed {
        tv.answer(url, &feed_with("Listed", 1));
    }
    tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#)).fail("GET", RADIOLAB, "timed out");
    // The forty pasted feeds use the refresh's reads; the new show waits for the next.
    let first = refresh_at(NOW).unwrap();
    let waiting = first.iter().find(|i| i.title == "Radiolab").unwrap();
    assert_eq!(waiting.subtitle.as_deref(), Some("Episodes on their way"));
    assert!(tv.requests().iter().all(|r| r.url != RADIOLAB));
    // Read and found wanting, it says so.
    let second = refresh_at(NOW + 1_800_000).unwrap();
    assert_eq!(second.iter().find(|i| i.title == "Radiolab").unwrap().subtitle.as_deref(), Some("No episodes to show"));
}

#[test]
fn more_podcasts_can_be_followed_than_one_refresh_reads() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    let listed: Vec<String> = (0..FEEDS_PER_REFRESH).map(|i| format!("https://feeds.example/{i}")).collect();
    tv.at(NOW).set("feeds", &listed.join("\n")).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
    for url in &listed {
        tv.answer(url, &feed_with("Listed", 1));
    }
    // With forty in the settings a forty-first is followed all the same, and read at its turn.
    let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
    assert!(press(&sheet(&id).rows[0]).unwrap().did_the_work());
    assert_eq!(sheet(&id).rows[0].title, "Stop following");
    refresh_at(NOW).unwrap();
    let second = refresh_at(NOW + 1_800_000).unwrap();
    assert_eq!(second.iter().filter(|i| i.row.as_deref() == Some("shows")).count(), FEEDS_PER_REFRESH + 1);
    // Only what the TV itself keeps has an end.
    let many: Vec<Followed> = (0..MOST_FOLLOWED).map(|i| Followed { feed: format!("https://tv.example/{i}"), name: format!("Show {i}"), art: None }).collect();
    tv.keep(FOLLOWED_KEY, serde_json::to_vec(&many).unwrap());
    assert_eq!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).unwrap_err(), "You follow 200 podcasts from the TV, and it keeps no more than that. Stop following one, then try again.");
    assert!(tv.kept(FOLLOWED_KEY).unwrap().len() < sdk::testing::KV_VALUE_BYTES / 4);
}

#[test]
fn a_pasted_feed_takes_the_cover_search_found_and_keeps_it() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).set("feeds", RADIOLAB).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
    let cover = |items: Vec<Item>| items.into_iter().find(|i| i.row.as_deref() == Some("shows")).and_then(|i| i.thumbnail);
    assert_eq!(cover(refresh_at(NOW).unwrap()).as_deref(), Some("https://img.example/radiolab.jpg"));
    <Podcasts as sdk::Plugin>::search("radio", 12).unwrap();
    // Unchanged since, the feed is not read again, and the cover changes all the same.
    tv.answer_with("GET", RADIOLAB, HttpResponse { status: 304, ..Default::default() });
    assert_eq!(cover(refresh_at(NOW + DAY_MS).unwrap()).as_deref(), Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"));
    // Kept with the show, it outlasts what search found.
    tv.keep(FOUND_KEY, "[]").answer(RADIOLAB, FEED);
    assert_eq!(cover(refresh_at(NOW + 2 * DAY_MS).unwrap()).as_deref(), Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"));
    assert_eq!(tv.requests().iter().filter(|r| r.url.starts_with(ITUNES)).count(), 1, "only the search asked Apple");
}

#[test]
fn opml_pasted_among_links_leaves_the_links_in_place() {
    let opml = r#"<?xml version="1.0"?><opml version="2.0"><body><outline type="rss" text="Syntax" xmlUrl="https://feed.syntax.fm/rss"/></body></opml>"#;
    let feed = |u: &str| Source::Feed(u.into());
    assert_eq!(parse_sources(&format!("https://feeds.example/before\n{opml}\nhttps://feeds.example/after, https://feeds.example/also")).unwrap(), [feed("https://feeds.example/before"), feed("https://feed.syntax.fm/rss"), feed("https://feeds.example/after"), feed("https://feeds.example/also")]);
    // A line of words that came with the file is passed over whole, its own link too.
    let exported = format!("\u{feff}Exported from https://pocketcasts.com, 1 November 2026\n{opml}\nfeeds.example/mine podcasts.apple.com/us/podcast/x/id152249110\nthat was all");
    assert_eq!(parse_sources(&exported).unwrap(), [feed("https://feed.syntax.fm/rss"), feed("https://feeds.example/mine"), Source::Apple("152249110".into())]);
    // What looks like a link is read as it would be without the OPML, mistakes included.
    assert_eq!(parse_sources(&format!("{opml}\nhttps//feeds.example/x")).unwrap()[1..], parse_sources("https//feeds.example/x").unwrap());
    assert!(parse_sources(&format!("{opml}\nftp://x.example/feed")).unwrap_err().contains("not a link Lounge can fetch"));
    assert!(parse_sources("radiolab").unwrap_err().contains("not a feed link"));
}

#[test]
fn the_start_of_a_feed_cut_inside_a_character_weighs_what_it_holds() {
    let text = "<rss><channel><title>Новости</title>".repeat(1_000);
    let bytes = text.as_bytes();
    // A range ending one byte into a two-byte letter is not UTF-8, so it comes as base64.
    let cut = bytes.len() - "</title>".len() - 1;
    let body = |b: &[u8]| HttpResponse { status: 206, body_base64: HttpRequest::get("").with_bytes(b).body_base64, ..Default::default() };
    let (read, weight) = feed_text(body(&bytes[..cut]));
    assert_eq!(read, text[..cut - 1]);
    assert_eq!(weight, (cut - 1) * UTF8_FROM_BYTES);
    // Latin-1 is still read as Latin-1, at its weight.
    let (latin, weight) = feed_text(body(b"<rss><title>Caf\xe9</title>"));
    assert_eq!((latin.as_str(), weight), ("<rss><title>Caf\u{e9}</title>", 24 * 6));
}

#[test]
fn feeds_in_older_encodings_keep_their_letters() {
    let answer = |bytes: &[u8], kind: &str| HttpResponse { status: 200, headers: [("content-type".to_string(), kind.to_string())].into(), body_base64: HttpRequest::get("").with_bytes(bytes).body_base64, ..Default::default() };
    let feed = |declared: &str, title: &[u8]| [format!("<?xml version=\"1.0\"{declared}?><rss><channel><title>").as_bytes(), title, b"</title></channel></rss>"].concat();
    let title = |bytes: &[u8], kind: &str| parse_feed(&feed_text(answer(bytes, kind)).0, RADIOLAB).title;
    // Windows-1252, which a feed that says Latin-1 or nothing almost always is.
    assert_eq!(title(&feed(" encoding=\"ISO-8859-1\"", &[b'C', b'a', b'f', 0xe9, b' ', 0x93, b'5', 0x80, 0x94, b' ', 0x96, b' ', b'd', b'o', b'n', 0x92, b't']), "text/xml"), "Caf\u{e9} \u{201c}5\u{20ac}\u{201d} \u{2013} don\u{2019}t");
    // The same bytes mean other letters in central Europe, by the feed's word or its server's.
    let polish = [0xa3, 0xf3, b'd', 0xbc, b':', b' ', 0xbf, 0xf3, 0xb3, 0xe6];
    assert_eq!(title(&feed(" encoding='iso-8859-2'", &polish), "text/xml"), "\u{141}\u{f3}d\u{17a}: \u{17c}\u{f3}\u{142}\u{107}");
    assert_eq!(title(&feed("", &[0xa3, 0xf3, b'd', 0x9f]), "text/xml; charset=windows-1250"), "\u{141}\u{f3}d\u{17a}");
    assert_eq!(title(&feed(" encoding=\"windows-1250\"", &[0x8a, 0x9d, 0xe8]), "text/xml; charset=utf-8"), "\u{160}\u{165}\u{10d}");
}

#[test]
fn a_country_search_cannot_use_is_said_on_the_plugins_page() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).set("feeds", RADIOLAB).set("country", "Australia").answer(RADIOLAB, FEED);
    refresh_at(NOW).unwrap();
    assert!(tv.logs().iter().any(|l| l.starts_with("warn: the country for search, \"Australia\", is not a two-letter code")), "{:?}", tv.logs());
    tv.set("country", " AU ");
    let before = tv.logs().len();
    refresh_at(NOW).unwrap();
    assert!(tv.logs()[before..].iter().all(|l| !l.contains("country")));
    tv.answer("https://itunes.apple.com/search?media=podcast&entity=podcast&limit=12&term=radio&country=au", FOUND_RADIO);
    assert_eq!(<Podcasts as sdk::Plugin>::search("radio", 12).unwrap().len(), 1);
}

#[test]
fn number_fields_carry_their_bounds() {
    let manifest = <Podcasts as sdk::Plugin>::manifest();
    let field = |key: &str| manifest.settings.iter().find(|s| s.key == key).unwrap().clone();
    let per_feed = field("per_feed");
    assert_eq!((per_feed.min, per_feed.max, per_feed.help), (Some(1.0), Some(10.0), None));
    assert_eq!((field("days").min, field("days").max), (Some(0.0), Some(3_650.0)));
    // The code holds to them too, for a Lounge that does not know them.
    let tv = sdk::testing::Host::of::<Podcasts>();
    tv.at(NOW).set("feeds", "https://feeds.example/long").set("per_feed", "50").set("days", "0").answer("https://feeds.example/long", &feed_with("Long", 20));
    assert_eq!(refresh_at(NOW).unwrap().iter().filter(|i| i.row.as_deref() == Some("new")).count(), 10);
}

#[test]
fn every_text_a_sheet_shows_fits_its_field_in_every_language() {
    let long = format!("https://feeds.example/{}rss", "a-rather-long-path-segment/".repeat(10));
    let empty = "<rss><channel><title>Quiet</title></channel></rss>";
    let languages = ["en", "cs", "de", "es", "fil", "fr", "hu", "id", "it", "nl", "pl", "pt-BR", "pt-PT", "ro", "ru", "tr", "zh-CN", "zh-TW"];
    let shipped = [<Podcasts as sdk::Plugin>::locales()];
    for listed in [false, true] {
        for followed in [false, true] {
            for answer in ["fine", "slow", "gone", "empty"] {
                let tv = sdk::testing::Host::of::<Podcasts>();
                tv.at(NOW).keep(FOUND_KEY, serde_json::to_vec(&[Found { feed: long.clone(), name: "N".repeat(120), artist: "A".repeat(300), art: None, id: 1 }]).unwrap());
                if listed {
                    tv.set("feeds", &long);
                }
                if followed {
                    tv.keep(FOLLOWED_KEY, serde_json::to_vec(&[Followed { feed: long.clone(), name: "N".repeat(120), art: None }]).unwrap());
                }
                match answer {
                    "fine" => {
                        tv.answer(&long, FEED);
                    }
                    "slow" => {
                        tv.fail("GET", &long, "timed out");
                    }
                    "gone" => {
                        tv.answer_with("GET", &long, HttpResponse { status: 404, ..Default::default() });
                    }
                    _ => {
                        tv.answer(&long, empty);
                    }
                }
                for lang in languages {
                    let shown = sdk::words::in_language(lang, &shipped, || sheet(&show_sheet_id(&long)));
                    let case = format!("{lang}, listed {listed}, followed {followed}, {answer}");
                    let fits = |text: &str, most: usize| assert!(text.chars().count() <= most, "{case}: {text:?} is over {most}");
                    if lang == "de" && !listed && !followed && answer == "fine" {
                        assert_eq!(shown.rows[0].title, "Folgen", "the sheet is drawn in the language asked for");
                    }
                    fits(&shown.title, 80);
                    shown.subtitle.iter().for_each(|t| fits(t, 200));
                    shown.footnote.iter().for_each(|t| fits(t, 300));
                    for row in &shown.rows {
                        fits(&row.title, 80);
                        row.subtitle.iter().for_each(|t| fits(t, 200));
                        row.value.iter().for_each(|t| fits(t, 24));
                    }
                    // What a press on the sheet answers is shown whole up to 400 characters.
                    if let Some(follow) = shown.rows.iter().find(|r| r.resolve.as_deref().is_some_and(|a| a.starts_with("follow:"))) {
                        let pressed = sdk::words::in_language(lang, &shipped, || <Podcasts as sdk::Plugin>::resolve(follow.resolve.as_deref().unwrap()));
                        if let Err(e) = pressed {
                            fits(&e, 400);
                        }
                        tv.keep(FOLLOWED_KEY, if followed { serde_json::to_vec(&[Followed { feed: long.clone(), name: String::new(), art: None }]).unwrap() } else { b"[]".to_vec() });
                    }
                }
                let refused = |lang: &str| sdk::words::in_language(lang, &shipped, cannot_follow);
                languages.iter().for_each(|lang| assert!(refused(lang).chars().count() <= 400));
            }
        }
    }
}

#[test]
fn errors_say_what_to_check() {
    assert_eq!(<Podcasts as sdk::Plugin>::resolve("latest:https://feeds.example/x").err().as_deref(), Some("The feed at feeds.example didn't answer. Check the link in the plugin's settings and the TV's connection."));
    assert_eq!(<Podcasts as sdk::Plugin>::resolve("other").err().as_deref(), Some(OUT_OF_DATE));
    assert_eq!(<Podcasts as sdk::Plugin>::search("  ", 12).unwrap().len(), 0);
    let tv = sdk::testing::Host::of::<Podcasts>();
    let own = "https://nas.example/own.xml";
    tv.set("feeds", own).fail("GET", own, &format!("Lounge couldn't trust the certificate of {own}: invalid peer certificate: UnknownIssuer."));
    assert_eq!(<Podcasts as sdk::Plugin>::resolve(&format!("latest:{own}")).err(), Some(sdk::untrusted("nas.example")));
    assert!(<Podcasts as sdk::Plugin>::manifest().settings.iter().all(|s| !s.required));
    let day = (2026, 11, 9);
    assert_eq!(zone_offset("PDT", day), Some(-420));
    assert_eq!(zone_offset("+0530", day), Some(330));
    assert_eq!(zone_offset("-03", day), Some(-180));
    assert_eq!((zone_offset("nope", day), zone_offset("no-pe", day)), (Some(0), None));
}

#[test]
fn a_feed_is_named_by_its_title_or_its_host_and_never_by_its_path() {
    const PRIVATE: &str = "https://members.example/feeds/key-0123abcd/show.rss";
    const PAID: &str = "https://paid.example/private/key-4567efab";
    let tv = sdk::testing::Host::of::<Podcasts>();
    let slow = |url: &str| format!("The server at {url} took too long to answer. Check it, then try again.");
    tv.at(NOW).set("feeds", &format!("{PRIVATE} {RADIOLAB}")).answer(RADIOLAB, FEED);
    tv.answer(PRIVATE, &feed_with("Members", 2)).fail("GET", PRIVATE, &slow(PRIVATE)).answer_with("GET", PRIVATE, HttpResponse { status: 404, ..Default::default() }).answer_with("GET", PRIVATE, HttpResponse { status: 503, ..Default::default() });
    tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{PAID}","name":""}}]"#)).fail("GET", PAID, &slow(PAID));
    let note = || String::from_utf8(tv.kept(sdk::NOTE_KEY).unwrap_or_default()).unwrap();
    // Read once, the feed has a title to go by; one never read has only its host.
    let items = refresh_at(NOW).unwrap();
    assert_eq!(note(), "The feed at paid.example didn't answer. Check the TV's connection, or stop following the podcast from its tile on the home.");
    assert_eq!(items.iter().find(|i| i.subtitle.as_deref() == Some("No episodes to show")).map(|i| i.title.as_str()), Some("paid.example"));
    refresh_at(NOW + DAY_MS).unwrap();
    assert!(note().starts_with("The feed of Members didn't answer. Check the link in the plugin's settings and the TV's connection."), "{}", note());
    refresh_at(NOW + 2 * DAY_MS).unwrap();
    assert!(note().starts_with("The feed of Members is gone. Check the link in the plugin's settings."), "{}", note());
    refresh_at(NOW + 3 * DAY_MS).unwrap();
    assert!(note().starts_with("The feed of Members answered with error 503. Try again later."), "{}", note());
    // A press and a sheet say no more than the refresh does.
    assert_eq!(<Podcasts as sdk::Plugin>::resolve(&format!("latest:{PRIVATE}")).unwrap_err(), "The feed of Members answered with error 503. Try again later.");
    sheet(&show_sheet_id(PAID));
    <Podcasts as sdk::Plugin>::resolve(&format!("unfollow:{}", fnv(PAID))).unwrap();
    assert!(tv.logs().iter().all(|l| !l.contains("key-")), "{:?}", tv.logs());
    assert!(tv.logs().iter().any(|l| l == "warn: members.example took too long to answer"), "{:?}", tv.logs());
}

#[test]
fn hundreds_of_podcasts_are_all_kept_between_refreshes() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    let listed: Vec<String> = (0..400).map(|i| format!("https://feeds.example/a-podcast-with-a-rather-long-address-as-many-have/{i}/feed.xml")).collect();
    tv.at(NOW).set("feeds", &listed.join("\n"));
    for (i, url) in listed.iter().enumerate() {
        tv.answer_with("GET", url, HttpResponse { status: 200, body: feed_with(&format!("Show{i}"), 12), headers: [("etag".to_string(), format!("\"v{i}\""))].into(), ..Default::default() });
    }
    // Forty are read a refresh, and none read before is lost on the way to all of them.
    for round in 0..10 {
        refresh_at(NOW + round * 1_800_000).unwrap();
        assert_eq!(FeedCache::load().shows.values().filter(|s| !s.episodes.is_empty()).count(), 40 * (round as usize + 1));
    }
    let items = refresh_at(NOW + 10 * 1_800_000).unwrap();
    assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("shows")).count(), 400);
    assert!(tv.requests().iter().skip(400).all(|r| r.headers.contains_key("If-None-Match")), "a feed kept is asked only whether it changed");
    assert!((0..CACHE_KEYS).all(|part| tv.kept(&if part == 0 { FEEDS_KEY.to_string() } else { format!("{FEEDS_KEY}:{part}") }).is_none_or(|v| v.len() <= PART_BYTES)));
    assert!(tv.kept("feeds:1").is_some());
    // Fewer podcasts need fewer keys, and none is left behind.
    tv.set("feeds", &listed[..3].join("\n"));
    refresh_at(NOW + 11 * 1_800_000).unwrap();
    assert_eq!((FeedCache::load().shows.len(), tv.kept("feeds:1")), (3, None));
    // A show too large for a key even with one episode gives way and leaves the others kept.
    let mut cache = FeedCache::load();
    cache.shows.insert("https://feeds.example/vast".into(), Show { url: "https://feeds.example/vast".into(), title: "x".repeat(PART_BYTES), ..Default::default() });
    cache.save();
    assert_eq!(FeedCache::load().shows.len(), 3);
    // More shows than every key holds: the ones asked for longest ago give way, and each key keeps to its size.
    let mut crowded = FeedCache::default();
    for n in 0..2_400i64 {
        let url = format!("https://feeds.example/crowd/{:04}", (n * 7) % 2_400);
        crowded.shows.insert(url.clone(), Show { url, title: "t".repeat(900), attempted_ms: n, episodes: vec![Episode::default(); 3], ..Default::default() });
    }
    crowded.save();
    let kept = FeedCache::load();
    let oldest_kept = kept.shows.values().map(|show| show.attempted_ms).min().unwrap();
    assert!(kept.shows.len() > 1_000 && kept.shows.len() < 2_400, "{}", kept.shows.len());
    assert_eq!(kept.shows.len() as i64, 2_400 - oldest_kept, "none asked for before the oldest one kept is kept");
    assert!(kept.shows.values().all(|show| show.episodes.len() == 1));
    assert!((1..CACHE_KEYS).all(|part| tv.kept(&format!("{FEEDS_KEY}:{part}")).is_some_and(|v| v.len() <= PART_BYTES)) && tv.kept(&format!("{FEEDS_KEY}:{CACHE_KEYS}")).is_none());
    assert!(tv.logs().iter().any(|line| line.contains("too many podcasts to remember them all")));
    // With the last podcast let go, every key of the cache goes.
    tv.set("feeds", "").keep(FOLLOWED_KEY, "[]");
    assert_eq!(refresh_at(NOW + 12 * 1_800_000).unwrap(), Vec::new());
    assert!((0..CACHE_KEYS).all(|part| tv.kept(&if part == 0 { FEEDS_KEY.to_string() } else { format!("{FEEDS_KEY}:{part}") }).is_none()));
    // A cache kept before it had parts still reads.
    let old = serde_json::json!({ "shows": { RADIOLAB: parse_feed(FEED, RADIOLAB) } });
    tv.keep(FEEDS_KEY, old.to_string());
    assert_eq!(FeedCache::load().shows[RADIOLAB].episodes.len(), 4);
}

#[test]
fn a_feed_too_big_to_read_whole_is_asked_only_whether_it_changed() {
    let tv = sdk::testing::Host::of::<Podcasts>();
    let start = HttpResponse { status: 206, body: feed_with("Huge", 3), headers: [("etag".to_string(), "\"h1\"".to_string()), ("last-modified".to_string(), "Mon, 09 Nov 2026 10:00:00 GMT".to_string())].into(), ..Default::default() };
    tv.at(NOW).set("feeds", RADIOLAB).fail("GET", RADIOLAB, host::TOO_LARGE).answer_with("GET", RADIOLAB, start).answer_with("GET", RADIOLAB, HttpResponse { status: 304, ..Default::default() });
    let first = refresh_at(NOW).unwrap();
    // The next refresh asks for the start again, and only if it is not the one kept.
    assert_eq!(refresh_at(NOW + 1_800_000).unwrap(), first);
    let asked = tv.requests().last().cloned().unwrap();
    let sent = |name: &str| asked.headers.get(name).map(String::as_str);
    assert_eq!((sent("Range"), sent("If-None-Match"), sent("If-Modified-Since")), (Some("bytes=0-3145727"), Some("\"h1\""), Some("Mon, 09 Nov 2026 10:00:00 GMT")));
    assert_eq!(tv.requests().len(), 3);
}
