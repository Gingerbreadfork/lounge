use super::*;
use sdk::testing::Host;
use sdk::Plugin;

const NEWS: &str = "https://news.example.com/feed.xml";
const BLOG: &str = "https://blog.example.org/atom.xml";

/// Noon UTC on 16 December 2026.
const NOON: i64 = 1_797_422_400_000;

fn item(guid: &str, title: &str, hours_ago: i64, more: &str) -> String {
    // Hours counted from the start of the month, which every test stays inside.
    let hours = 16 * 24 + 12 - hours_ago;
    format!("<item><title>{title}</title><link>https://news.example.com/{guid}</link><guid>{guid}</guid><pubDate>{:02} Dec 2026 {:02}:00:00 GMT</pubDate>{more}</item>", hours / 24, hours % 24)
}

fn rss(title: &str, items: &[String]) -> String {
    format!("<?xml version=\"1.0\"?><rss version=\"2.0\" xmlns:media=\"http://search.yahoo.com/mrss/\"><channel><title>{title}</title><image><url>https://news.example.com/logo.png</url></image>{}</channel></rss>", items.concat())
}

fn news() -> String {
    rss(
        "Example News",
        &[
            item("bridge", "Council votes to close the old bridge", 2, "<description>The council voted on Tuesday to close the bridge.</description><media:thumbnail url=\"https://cdn.example.net/bridge.jpg\"/>"),
            item("storm", "Storm due Friday", 5, "<description>Forecasters say a storm is due.</description>"),
            item("shared", "Both feeds carry this", 30, ""),
        ],
    )
}

fn blog() -> String {
    "<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>The Blog</title><entry><title>Less is more</title><link href=\"https://blog.example.org/less\"/><id>less</id><updated>2026-12-16T11:15:00Z</updated><summary>A short post.</summary></entry><entry><title>Both feeds carry this</title><link href=\"https://news.example.com/shared\"/><id>shared</id><updated>2026-12-15T06:00:00Z</updated></entry></feed>".to_string()
}

fn tv() -> Host {
    let tv = Host::of::<Feeds>();
    tv.set("feeds", &format!("{NEWS}\n{BLOG}")).at(NOON);
    tv
}

fn refresh(tv: &Host) -> Result<Vec<Item>, String> {
    Feeds::refresh(&tv.context())
}

fn lines(items: &[Item]) -> Vec<(&str, &str)> {
    items.iter().filter(|i| i.kind != sdk::ItemKind::Row).map(|i| (i.title.as_str(), i.subtitle.as_deref().unwrap_or(""))).collect()
}

#[test]
fn the_feeds_share_one_row_newest_first() {
    let tv = tv();
    tv.answer(NEWS, &news()).answer(BLOG, &blog());
    let items = refresh(&tv).unwrap();
    assert_eq!(
        lines(&items),
        [
            ("Less is more", "The Blog, 45 minutes ago"),
            ("Council votes to close the old bridge", "Example News, 2 hours ago"),
            ("Storm due Friday", "Example News, 5 hours ago"),
            // What both feeds carry is shown once.
            ("Both feeds carry this", "Example News, 1 day ago"),
        ]
    );
    // A tile shows the article's picture, or the feed's own mark where it has none.
    assert_eq!((items[1].thumbnail.as_deref(), items[1].logo.as_deref()), (Some("https://cdn.example.net/bridge.jpg"), None));
    assert_eq!((items[2].thumbnail.as_deref(), items[2].logo.as_deref()), (None, Some("https://news.example.com/logo.png")));
    // In order, in the plugin's one row, and each opens the sheet that goes by its id.
    assert!(items.windows(2).all(|pair| pair[0].weight > pair[1].weight));
    assert!(items.iter().all(|i| i.row.as_deref() == Some(ROW) && i.id.starts_with("a:") && i.action == Action::sheet(&i.id)));
    // A headline is read whole, so its tile gives it a second line.
    assert!(items.iter().all(|i| i.wrap_title));
    assert_eq!(tv.requests().into_iter().map(|r| r.url).collect::<Vec<_>>(), [NEWS, BLOG]);
}

#[test]
fn each_feed_can_have_a_row_of_its_own() {
    let tv = tv();
    tv.set("rows", "each").answer(NEWS, &news()).answer(BLOG, &blog());
    let items = refresh(&tv).unwrap();
    let rows: Vec<(&str, &str)> = items.iter().filter(|i| i.kind == sdk::ItemKind::Row).map(|i| (i.id.as_str(), i.title.as_str())).collect();
    assert_eq!(rows, [("feed:0", "Example News"), ("feed:1", "The Blog")]);
    // Two parts of one site keep their own names over their rows.
    let (world, sport) = ("https://paper.example.com/world/rss", "https://paper.example.com/sport/rss");
    tv.set("feeds", &format!("{world} {sport}"));
    tv.answer(world, &rss("World news | The Paper", &[item("w1", "A treaty", 1, "")])).answer(sport, &rss("Sport | The Paper", &[item("s1", "A match", 2, "")]));
    let parts = refresh(&tv).unwrap();
    assert_eq!(parts.iter().filter(|i| i.kind == sdk::ItemKind::Row).map(|i| i.title.as_str()).collect::<Vec<_>>(), ["World news | The Paper", "Sport | The Paper"]);
    tv.set("rows", "one").answer(world, &rss("World news | The Paper", &[item("w1", "A treaty", 1, "")])).answer(sport, &rss("Sport | The Paper", &[item("s1", "A match", 2, "")]));
    assert_eq!(lines(&refresh(&tv).unwrap()), [("A treaty", "The Paper, 1 hour ago"), ("A match", "The Paper, 2 hours ago")]);
    assert!(items.iter().filter(|i| i.kind == sdk::ItemKind::Row).all(|i| i.row_style == Some(RowStyle::Landscape)));
    // Under a feed's own name a headline says only how long ago.
    let in_row = |row: &str| items.iter().filter(|i| i.row.as_deref() == Some(row)).map(|i| (i.title.as_str(), i.subtitle.as_deref().unwrap_or(""))).collect::<Vec<_>>();
    assert_eq!(in_row("feed:0"), [("Council votes to close the old bridge", "2 hours ago"), ("Storm due Friday", "5 hours ago"), ("Both feeds carry this", "1 day ago")]);
    assert_eq!(in_row("feed:1"), [("Less is more", "45 minutes ago")]);
}

/// The feeds' own rows, by their ids and titles.
fn rows(items: &[Item]) -> Vec<(&str, &str)> {
    items.iter().filter(|i| i.kind == sdk::ItemKind::Row).map(|i| (i.id.as_str(), i.title.as_str())).collect()
}

#[test]
fn a_row_stays_with_its_feed_whatever_becomes_of_the_others() {
    const THIRD: &str = "https://third.example.com/rss";
    const MOVED: &str = "https://blog.example.org/new.xml";
    let tv = tv();
    let gone = sdk::HttpResponse { status: 404, ..Default::default() };
    tv.set("rows", "each").answer_with("GET", NEWS, gone).answer(NEWS, &news()).answer(BLOG, &blog()).answer(MOVED, &blog()).answer(THIRD, &rss("Third", &[item("t", "Third time", 1, "")]));
    // The first feed is not there, and the second keeps its own row all the same.
    assert_eq!(rows(&refresh(&tv).unwrap()), [("feed:1", "The Blog")]);
    assert_eq!(rows(&refresh(&tv).unwrap()), [("feed:0", "Example News"), ("feed:1", "The Blog")]);
    // One put before them gets a row nobody has made a choice about.
    tv.set("feeds", &format!("{THIRD} {NEWS} {BLOG}"));
    assert_eq!(rows(&refresh(&tv).unwrap()), [("feed:2", "Third"), ("feed:0", "Example News"), ("feed:1", "The Blog")]);
    // Taking one away, or naming them in another order, moves no row to another feed.
    tv.set("feeds", &format!("{BLOG} {THIRD}"));
    assert_eq!(rows(&refresh(&tv).unwrap()), [("feed:1", "The Blog"), ("feed:2", "Third")]);
    // A feed whose address changes keeps its row.
    tv.set("feeds", &format!("{MOVED} {THIRD}"));
    assert_eq!(rows(&refresh(&tv).unwrap()), [("feed:1", "The Blog"), ("feed:2", "Third")]);
}

#[test]
fn a_tv_that_counts_only_the_feeds_it_read_keeps_the_rows_it_shows() {
    const DEAD: &str = "https://dead.example.com/rss";
    let old = tv();
    old.set("rows", "each").answer(NEWS, &news()).answer(BLOG, &blog());
    refresh(&old).unwrap();
    // Kept as version 1.0.6 keeps it when the first of three feeds cannot be read.
    let keys = [DEAD, NEWS, BLOG].map(kept_key);
    let kept: Vec<(String, Vec<u8>)> = [SHOWN_KEY, &keys[1], &keys[2]].iter().map(|key| (key.to_string(), old.kept(key).unwrap())).collect();
    drop(old);
    let tv = tv();
    tv.set("feeds", &format!("{DEAD} {NEWS} {BLOG}")).set("rows", "each").keep(KEPT_KEYS, serde_json::to_vec(&keys).unwrap());
    for (key, value) in kept {
        tv.keep(&key, value);
    }
    tv.answer(DEAD, &rss("Back again", &[item("d", "Alive", 1, "")])).answer(NEWS, &news()).answer(BLOG, &blog());
    assert_eq!(rows(&refresh(&tv).unwrap()), [("feed:3", "Back again"), ("feed:0", "Example News"), ("feed:1", "The Blog")]);
}

#[test]
fn a_tile_opens_the_summary_and_a_browser_only_when_asked() {
    let tv = tv();
    let long = "A headline that runs on and on past what the top of a sheet has room for, as some do";
    tv.set("feeds", NEWS).answer(NEWS, &rss("Example News", &[item("bridge", "Council votes to close the old bridge", 2, "<description>The council voted on Tuesday to close the bridge.</description>"), item("long", long, 3, ""), item("bare", "No address", 4, "").replace("<link>https://news.example.com/bare</link>", "")]));
    let items = refresh(&tv).unwrap();
    let rows = |sheet: &Sheet| sheet.rows.iter().map(|row| format!("{}: {}", row.title, row.subtitle.as_deref().unwrap_or(""))).collect::<Vec<_>>();
    let bridge = Feeds::sheet(&items[0].id).unwrap();
    assert_eq!((bridge.title.as_str(), rows(&bridge)), ("Council votes to close the old bridge", vec!["Example News: 2 hours ago".to_string(), "Summary: The council voted on Tuesday to close the bridge.".to_string()]));
    // A headline too long for the top of the sheet is given whole below it.
    let cut = Feeds::sheet(&items[1].id).unwrap();
    assert!(cut.title.chars().count() <= 80 && cut.title.ends_with('…'), "{}", cut.title);
    assert_eq!(rows(&cut), ["Example News: 3 hours ago".to_string(), format!("Headline: {long}")]);
    // With a browser on the TV, the sheet has a row that opens the page.
    tv.set("browser", "true");
    let bridge = Feeds::sheet(&items[0].id).unwrap();
    let open = bridge.rows.last().unwrap();
    assert_eq!((open.title.as_str(), open.kind), ("Open the article", sdk::SheetRowKind::Press));
    assert_eq!(Feeds::resolve(open.resolve.as_deref().unwrap()).unwrap(), Action::view("https://news.example.com/bridge"));
    // An article with no address has nothing to open.
    assert_eq!(Feeds::sheet(&items[2].id).unwrap().rows.len(), 1);
    assert_eq!(Feeds::sheet("a:0000000000000000").unwrap_err(), "That headline has left the feed.");
    assert_eq!(Feeds::resolve("open:a:0000000000000000").unwrap_err(), "That headline has left the feed.");
}

#[test]
fn a_site_s_own_address_leads_to_its_feed() {
    let tv = tv();
    let site = "https://news.example.com/";
    tv.set("feeds", "news.example.com");
    tv.answer(site, "<html><head><link rel=\"alternate\" type=\"application/rss+xml\" href=\"/feed.xml\"></head><body></body></html>").answer(NEWS, &news());
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    // From then on the feed itself is asked for.
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    assert_eq!(tv.requests().into_iter().map(|r| r.url).collect::<Vec<_>>(), [site, NEWS, NEWS]);
    // A page that names no feed is tried at the places most sites keep one.
    let quiet = "https://quiet.example.com/";
    tv.set("feeds", "quiet.example.com").answer(quiet, "<!DOCTYPE html><html><head><title>Quiet</title></head></html>");
    tv.answer_with("GET", "https://quiet.example.com/feed", sdk::HttpResponse { status: 404, ..Default::default() }).answer("https://quiet.example.com/rss", &news());
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    assert_eq!(tv.requests().into_iter().skip(3).map(|r| r.url).collect::<Vec<_>>(), [quiet, "https://quiet.example.com/feed", "https://quiet.example.com/rss"]);
    refresh(&tv).unwrap();
    assert_eq!(tv.requests().last().unwrap().url, "https://quiet.example.com/rss");
    let none = "https://nofeed.example.com/";
    tv.set("feeds", none).answer(none, "<html><head><title>Nothing</title></head></html>");
    for place in USUAL_PLACES {
        tv.answer(&format!("https://nofeed.example.com{place}"), "<html><head><title>Not found</title></head></html>");
    }
    assert_eq!(refresh(&tv).unwrap_err(), "nofeed.example.com gave no feed at that address. Use the address of the site's RSS or Atom feed.");
    let shut = "https://shut.example.com/feed";
    tv.set("feeds", shut).answer_with("GET", shut, sdk::HttpResponse { status: 403, ..Default::default() });
    assert_eq!(refresh(&tv).unwrap_err(), "shut.example.com would not give its feed to the TV. Some sites give theirs only to a web browser.");
}

#[test]
fn a_feed_the_server_calls_unchanged_is_not_read_again_and_one_out_of_reach_still_shows() {
    let tv = tv();
    let versioned = |body: &str| sdk::HttpResponse { status: 200, body: body.into(), headers: [("ETag".to_string(), "\"v1\"".to_string())].into(), ..Default::default() };
    tv.set("feeds", NEWS);
    tv.answer_with("GET", NEWS, versioned(&news())).answer_with("GET", NEWS, sdk::HttpResponse { status: 304, ..Default::default() }).answer_with("GET", NEWS, sdk::HttpResponse { status: 429, ..Default::default() });
    let first = refresh(&tv).unwrap();
    tv.at(NOON + 60 * MINUTE_MS);
    let second = refresh(&tv).unwrap();
    assert_eq!(tv.requests()[1].headers["If-None-Match"], "\"v1\"");
    // The same headlines, an hour older.
    assert_eq!(lines(&second).iter().map(|(title, age)| (*title, age.replace("Example News, ", ""))).collect::<Vec<_>>()[..2], [("Council votes to close the old bridge", "3 hours ago".to_string()), ("Storm due Friday", "6 hours ago".to_string())]);
    assert_eq!(first.iter().map(|i| &i.id).collect::<Vec<_>>(), second.iter().map(|i| &i.id).collect::<Vec<_>>());
    // A busy server leaves what was read before on show for a day after it last answered.
    tv.at(NOON + 60 * MINUTE_MS + DAY_MS - 1);
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    assert!(tv.logs().iter().any(|line| line.contains("Showing the feed as it was read before")), "{:?}", tv.logs());
    tv.at(NOON + 60 * MINUTE_MS + DAY_MS);
    assert_eq!(refresh(&tv).unwrap_err(), "news.example.com answered with error 429. Try again later.");
}

#[test]
fn what_goes_wrong_names_the_host_alone_and_one_feed_s_trouble_leaves_the_rest() {
    let tv = tv();
    let private = "https://private.example.com/feeds/key-0123abcd/all.rss";
    tv.set("feeds", &format!("{private} {BLOG}"));
    tv.fail("GET", private, &format!("The server at {private} took too long to answer. Check it, then try again.")).answer(BLOG, &blog());
    assert_eq!(lines(&refresh(&tv).unwrap()).len(), 2);
    let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    assert!(note().unwrap().starts_with("private.example.com didn't answer"), "{:?}", note());
    assert!(tv.logs().iter().any(|line| line.contains("private.example.com didn't answer")) && tv.logs().iter().all(|line| !line.contains("key-0123abcd")), "{:?}", tv.logs());
    // The plugin's page stops saying so once every feed is read.
    tv.set("feeds", BLOG);
    refresh(&tv).unwrap();
    assert_eq!(note(), None);
    // A feed on a server of one's own may show a certificate no authority signed.
    let own = "https://nas.example.com/feeds/key-0123abcd/own.rss";
    tv.set("feeds", own).fail("GET", own, &format!("Lounge couldn't trust the certificate of {own}: invalid peer certificate: UnknownIssuer."));
    assert_eq!(refresh(&tv).unwrap_err(), sdk::untrusted("nas.example.com"));
    // A feed that passes the TV on to a host the plugin may not open says so.
    let moved = "https://moved.example.com/feed";
    tv.set("feeds", moved).fail("GET", moved, &format!("This plugin may not reach elsewhere.example.net, which {}. Check the addresses in its settings.", sdk::OFF_THE_LIST));
    assert_eq!(refresh(&tv).unwrap_err(), "moved.example.com passes the TV on to an address this plugin may not open. Use the address of the feed itself.");
    // With no feed read, the first one's trouble is what the person is told.
    let gone = "https://gone.example.com/feed";
    tv.set("feeds", gone).answer_with("GET", gone, sdk::HttpResponse { status: 404, ..Default::default() });
    assert_eq!(refresh(&tv).unwrap_err(), "gone.example.com no longer gives a feed at that address. Check the address in the plugin's settings.");
    tv.set("feeds", "ftp://old.example.com/feed");
    assert_eq!(refresh(&tv).unwrap_err(), "One of the feed addresses is not a web address. A feed's address opens with https://.");
}

#[test]
fn clearing_the_addresses_leaves_nothing_kept() {
    let tv = tv();
    tv.set("feeds", NEWS).answer(NEWS, &news());
    refresh(&tv).unwrap();
    let kept = [format!("feed:{:016x}", hash(NEWS)), SHOWN_KEY.to_string(), KEPT_KEYS.to_string()];
    assert!(kept.iter().all(|key| tv.kept(key).is_some()));
    // Another address takes the first one's place in what is kept.
    tv.set("feeds", BLOG).answer(BLOG, &blog());
    refresh(&tv).unwrap();
    assert!(tv.kept(&kept[0]).is_none() && tv.kept(&format!("feed:{:016x}", hash(BLOG))).is_some());
    tv.set("feeds", "  ");
    assert_eq!(refresh(&tv).unwrap_err(), "Add the feed address in the plugin's settings.");
    assert!(tv.kept(&format!("feed:{:016x}", hash(BLOG))).is_none() && tv.kept(SHOWN_KEY).is_none());
}

#[test]
fn a_feed_too_large_to_read_whole_is_read_by_its_start() {
    let tv = tv();
    tv.set("feeds", NEWS);
    let start = |etag: &str| sdk::HttpResponse { status: 206, body: news(), headers: [("etag".to_string(), etag.to_string())].into(), ..Default::default() };
    tv.fail("GET", NEWS, host::TOO_LARGE).answer_with("GET", NEWS, start("\"part\"")).answer_with("GET", NEWS, sdk::HttpResponse { status: 304, ..Default::default() }).answer(NEWS, &news());
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    assert_eq!(tv.requests()[1].headers["Range"], format!("bytes=0-{}", START_BYTES - 1));
    // From then on only its start is asked for, and only if it is not the version kept.
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    let sent = |at: usize, name: &str| tv.requests()[at].headers.get(name).cloned();
    assert_eq!((tv.requests().len(), sent(2, "Range"), sent(2, "If-None-Match")), (3, Some(format!("bytes=0-{}", START_BYTES - 1)), Some("\"part\"".to_string())));
    // A server that sends the feed whole after all has it read whole again.
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    refresh(&tv).unwrap();
    assert_eq!((tv.requests().len(), sent(4, "Range")), (5, None));
}

#[test]
fn many_feeds_and_many_headlines_are_held_to_what_a_row_shows() {
    let tv = tv();
    let links: Vec<String> = (0..15).map(|n| format!("https://f{n}.example.com/feed")).collect();
    tv.set("feeds", &links.join(" "));
    for (n, link) in links.iter().enumerate() {
        let items: Vec<String> = (0..25).map(|i| item(&format!("f{n}-{i}"), &format!("Feed {n} item {i}"), i + 1, "")).collect();
        tv.answer(link, &rss(&format!("Feed {n}"), &items));
    }
    let items = refresh(&tv).unwrap();
    assert_eq!((tv.requests().len(), items.len()), (MOST_FEEDS, MOST_TILES));
    // The plugin's page says that the addresses past the twelfth were left out, for as long as they are.
    assert_eq!(tv.kept(sdk::NOTE_KEY).as_deref(), Some(b"Only the first 12 feed addresses are read. The rest are left out.".as_slice()));
    // No feed takes more than its share of the one row.
    assert!((0..MOST_FEEDS).all(|n| items.iter().filter(|i| i.title.starts_with(&format!("Feed {n} "))).count() <= MOST_FROM_ONE));
    tv.set("rows", "each");
    let items = refresh(&tv).unwrap();
    assert_eq!(items.iter().filter(|i| i.kind == sdk::ItemKind::Row).count(), MOST_FEEDS);
    assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("feed:3")).count(), MOST_IN_A_ROW);
    tv.set("feeds", &links[..MOST_FEEDS].join(" "));
    refresh(&tv).unwrap();
    assert_eq!(tv.kept(sdk::NOTE_KEY), None);
}

#[test]
fn ages_are_said_in_words_in_every_language() {
    assert_eq!((ago(0), ago(59_000), ago(MINUTE_MS), ago(59 * MINUTE_MS), ago(60 * MINUTE_MS), ago(23 * 60 * MINUTE_MS), ago(DAY_MS), ago(9 * DAY_MS), ago(-5 * MINUTE_MS)), ("just now".into(), "just now".into(), "1 minute ago".into(), "59 minutes ago".into(), "1 hour ago".into(), "23 hours ago".into(), "1 day ago".into(), "9 days ago".into(), "just now".into()));
    for (tag, _) in Feeds::locales() {
        let shipped = [Feeds::locales()];
        for ms in [0, MINUTE_MS, 2 * MINUTE_MS, 5 * MINUTE_MS, 21 * MINUTE_MS, 60 * MINUTE_MS, 2 * 60 * MINUTE_MS, 5 * 60 * MINUTE_MS, DAY_MS, 3 * DAY_MS, 25 * DAY_MS] {
            let said = sdk::words::in_language(tag, &shipped, || ago(ms));
            assert!(!said.is_empty() && !said.contains("{n}") && said.chars().count() <= 32, "{tag}: {said}");
        }
    }
}

#[test]
fn a_date_still_to_come_counts_as_no_date() {
    let tv = tv();
    // Eight in the evening in Fiji, which is eight in the morning on UTC, under a name not known.
    let ahead = "<item><title>From Fiji</title><guid>fj</guid><pubDate>Wed, 16 Dec 2026 20:00:00 FJT</pubDate></item>".to_string();
    tv.set("feeds", NEWS).answer(NEWS, &rss("Example News", &[ahead.clone(), item("old", "Earlier", 3, "")])).answer(NEWS, &rss("Example News", &[ahead, item("new", "Later", -5, ""), item("old", "Earlier", 3, "")]));
    // It says no age it cannot know, and has the place of the time it was first read.
    assert_eq!(lines(&refresh(&tv).unwrap()), [("From Fiji", "Example News"), ("Earlier", "Example News, 3 hours ago")]);
    tv.at(NOON + 6 * 60 * MINUTE_MS);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Later", "Example News, 1 hour ago"), ("From Fiji", "Example News"), ("Earlier", "Example News, 9 hours ago")]);
    // A few minutes ahead is a server's clock and the TV's not agreeing, and the date stands.
    let soon = |minutes: i64| format!("<item><title>In {minutes}</title><guid>{minutes}</guid><pubDate>Wed, 16 Dec 2026 12:{minutes:02}:00 GMT</pubDate></item>");
    tv.at(NOON).set("feeds", BLOG).answer(BLOG, &rss("Blog", &[soon(16), soon(15)]));
    assert_eq!(lines(&refresh(&tv).unwrap()), [("In 15", "Blog, just now"), ("In 16", "Blog")]);
    // Read again once its time has come, the other has its date too.
    tv.at(NOON + 20 * MINUTE_MS);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("In 16", "Blog, 4 minutes ago"), ("In 15", "Blog, 5 minutes ago")]);
}

#[test]
fn a_date_read_while_the_clock_was_behind_stands_once_the_clock_is_right() {
    let tv = tv();
    let versioned = |body: &str| sdk::HttpResponse { status: 200, body: body.into(), headers: [("ETag".to_string(), "\"v1\"".to_string())].into(), ..Default::default() };
    tv.set("feeds", NEWS);
    tv.answer_with("GET", NEWS, versioned(&rss("Example News", &[item("new", "Later", 1, ""), item("old", "Earlier", 3, "")]))).answer_with("GET", NEWS, sdk::HttpResponse { status: 304, ..Default::default() });
    // The TV's clock is two hours behind, so the newer article's date is still to come.
    tv.at(NOON - 2 * 60 * MINUTE_MS);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Later", "Example News"), ("Earlier", "Example News, 1 hour ago")]);
    // A quarter of an hour short of the date it stands already, and a minute sooner it does not.
    tv.at(NOON - 76 * MINUTE_MS);
    assert_eq!(lines(&refresh(&tv).unwrap())[0], ("Later", "Example News"));
    tv.at(NOON - 75 * MINUTE_MS);
    assert_eq!(lines(&refresh(&tv).unwrap())[0], ("Later", "Example News, just now"));
    // With the clock right the server says nothing has changed, and the date stands all the same.
    tv.at(NOON);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Later", "Example News, 1 hour ago"), ("Earlier", "Example News, 3 hours ago")]);
}

#[test]
fn the_manifest_is_sound() {
    let manifest = Feeds::manifest();
    manifest.validate().unwrap();
    assert!(manifest.allows_host("cdn.example.net"));
    let setting = |key: &str| (key == "feeds").then(|| "http://nas.local/feed.xml https://news.example.com/feed".to_string());
    assert!(manifest.allows_host_with("nas.local", &setting));
    assert_eq!(links("feed://a.example/rss, HTTP://b.example/x a.example/rss").unwrap(), ["https://a.example/rss", "http://b.example/x"]);
    // A host alone gets its slash before what follows it, and a comma inside an address stays.
    assert_eq!(links("https://a.example/rss，b.example/x").unwrap(), ["https://a.example/rss", "https://b.example/x"]);
    assert_eq!(links("q.example.com?key=abc;\nhttps://c.example/feed?tags=a,b").unwrap(), ["https://q.example.com/?key=abc", "https://c.example/feed?tags=a,b"]);
}

#[test]
fn a_feed_in_latin_1_keeps_its_letters() {
    let tv = tv();
    let mut bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss><channel><title>Le Journal</title><item><title>Caf".to_vec();
    bytes.extend([0xe9, b' ', 0xe0, b' ', 0xf1]);
    bytes.extend(b"</title><guid>1</guid></item></channel></rss>");
    tv.set("feeds", NEWS).answer_with("GET", NEWS, sdk::HttpResponse { status: 200, body_base64: HttpRequest::get("").with_bytes(&bytes).body_base64, ..Default::default() });
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Caf\u{e9} \u{e0} \u{f1}", "Le Journal")]);
}

#[test]
fn a_feed_s_name_is_kept_short() {
    for (title, host, name) in [
        ("World news | The Guardian", "www.theguardian.com", "The Guardian"),
        ("tagesschau.de - die erste Adresse f\u{fc}r Nachrichten und Information", "www.tagesschau.de", "tagesschau.de"),
        ("Le Monde.fr - Actualit\u{e9}s et Infos en France et dans le monde", "www.lemonde.fr", "Le Monde.fr"),
        ("Sydney Morning Herald - Latest News", "www.smh.com.au", "Sydney Morning Herald"),
        ("NYT > World News", "rss.nytimes.com", "NYT > World News"),
        ("Just In", "www.abc.net.au", "Just In"),
        ("", "www.example.com", "example.com"),
        ("A blog with a name that runs on for rather a long while", "blog.example.com", "A blog with a name that\u{2026}"),
    ] {
        assert_eq!(source_name(title, host), name);
    }
}

#[test]
fn two_feeds_that_number_their_articles_alike_both_show_theirs() {
    let tv = tv();
    let numbered = |name: &str, site: &str| format!("<rss><channel><title>{name}</title><item><title>{name} first</title><guid>101</guid><link>https://{site}/101</link></item><item><title>{name} second</title><guid>102</guid><link>https://{site}/102</link></item><item><title>{name} second</title><guid>102</guid><link>https://{site}/102</link></item></channel></rss>");
    tv.answer(NEWS, &numbered("Alpha", "a.example")).answer(BLOG, &numbered("Beta", "b.example"));
    let items = refresh(&tv).unwrap();
    // An article a feed lists twice is still shown once.
    assert_eq!(items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Alpha first", "Alpha second", "Beta first", "Beta second"]);
    let mut ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    ids.dedup();
    assert_eq!(ids.len(), 4);
    assert_eq!(Feeds::sheet(&items[3].id).unwrap().title, "Beta second");
}

#[test]
fn a_feed_that_moved_is_found_again_through_its_site() {
    let tv = tv();
    let (site, old, new) = ("https://moved.example.com/", "https://moved.example.com/old.xml", "https://moved.example.com/new.xml");
    let names = |feed: &str| format!("<html><head><link rel=\"alternate\" type=\"application/rss+xml\" href=\"{feed}\"></head></html>");
    tv.set("feeds", "moved.example.com").answer(site, &names("/old.xml")).answer(site, &names("/new.xml"));
    tv.answer(old, &news()).answer_with("GET", old, sdk::HttpResponse { status: 404, ..Default::default() }).answer(new, &news());
    for _ in 0..3 {
        assert_eq!(refresh(&tv).unwrap().len(), 3);
    }
    assert_eq!(tv.requests().into_iter().map(|r| r.url).collect::<Vec<_>>(), [site, old, old, site, new, new]);
}

#[test]
fn a_feed_there_were_no_fetches_left_for_shows_as_it_was() {
    let tv = tv();
    tv.answer(NEWS, &news()).answer(BLOG, &blog());
    assert_eq!(refresh(&tv).unwrap().len(), 4);
    tv.at(NOON + 20 * MINUTE_MS).answer(NEWS, &news()).fail("GET", BLOG, host::BUDGET_SPENT);
    assert_eq!(refresh(&tv).unwrap().len(), 4);
}

#[test]
fn feeds_in_older_encodings_keep_their_letters() {
    let tv = tv();
    let answer = |bytes: &[u8], kind: &str| sdk::HttpResponse { status: 200, headers: [("Content-Type".to_string(), kind.to_string())].into(), body_base64: HttpRequest::get("").with_bytes(bytes).body_base64, ..Default::default() };
    let feed = |declared: &str, title: &[u8]| [format!("<?xml version=\"1.0\"{declared}?><rss><channel><title>T</title><item><title>").as_bytes(), title, b"</title><guid>1</guid></item></channel></rss>"].concat();
    // Windows-1252, which a feed that says Latin-1 or nothing almost always is.
    let western = feed(" encoding=\"ISO-8859-1\"", &[b'C', b'a', b'f', 0xe9, b' ', 0x93, b'5', 0x80, 0x94, b' ', 0x96, b' ', b'd', b'o', b'n', 0x92, b't']);
    // The same bytes mean other letters in central Europe.
    let polish = [0xa3, 0xf3, b'd', 0xbc, b':', b' ', 0xbf, 0xf3, 0xb3, 0xe6];
    tv.set("feeds", NEWS);
    tv.answer_with("GET", NEWS, answer(&western, "text/xml")).answer_with("GET", NEWS, answer(&feed(" encoding='iso-8859-2'", &polish), "text/xml")).answer_with("GET", NEWS, answer(&feed("", &[0xa3, 0xf3, b'd', 0x9f]), "text/xml; charset=windows-1250"));
    assert_eq!(refresh(&tv).unwrap()[0].title, "Caf\u{e9} \u{201c}5\u{20ac}\u{201d} \u{2013} don\u{2019}t");
    assert_eq!(refresh(&tv).unwrap()[0].title, "\u{141}\u{f3}d\u{17a}: \u{17c}\u{f3}\u{142}\u{107}");
    assert_eq!(refresh(&tv).unwrap()[0].title, "\u{141}\u{f3}d\u{17a}");
}

#[test]
fn what_is_kept_for_the_sheets_fits_however_much_the_feeds_say() {
    let tv = tv();
    let links: Vec<String> = (0..12).map(|n| format!("https://ru{n}.example.com/feed")).collect();
    tv.set("feeds", &links.join(" ")).set("rows", "each");
    let long = "\u{43d}\u{43e}\u{432}\u{43e}\u{441}\u{442}\u{44c} ".repeat(60);
    for (n, link) in links.iter().enumerate() {
        let items: Vec<String> = (0..25).map(|i| item(&format!("ru{n}-{i}?utm={}", "x".repeat(600)), &format!("{n}.{i} {long}"), i + 1, &format!("<description>{long}</description>"))).collect();
        tv.answer(link, &rss(&format!("Feed {n}"), &items));
    }
    let items = refresh(&tv).unwrap();
    let kept = tv.kept(SHOWN_KEY).unwrap();
    assert!(kept.len() <= MOST_KEPT_BYTES, "{}", kept.len());
    // Every row still has tiles, and every tile shown has its sheet.
    let tiles: Vec<&Item> = items.iter().filter(|i| i.kind != sdk::ItemKind::Row).collect();
    assert!((0..12).all(|n| tiles.iter().filter(|i| i.row.as_deref() == Some(format!("feed:{n}").as_str())).count() >= 5));
    assert!(tiles.iter().all(|i| Feeds::sheet(&i.id).is_ok()));
    assert!(tiles.len() < 12 * MOST_IN_A_ROW);
}

#[test]
fn a_feed_that_gives_no_dates_has_its_place_in_the_one_row() {
    let tv = tv();
    let dated: Vec<String> = (0..4).map(|n| format!("https://d{n}.example.com/feed")).collect();
    let undated = "https://undated.example.com/feed";
    let plain = |n: usize| format!("<item><title>Undated {n}</title><guid>u{n}</guid></item>");
    tv.set("feeds", &format!("{} {undated}", dated.join(" ")));
    for (n, link) in dated.iter().enumerate() {
        let items: Vec<String> = (0..12).map(|i| item(&format!("d{n}-{i}"), &format!("Dated {n}.{i}"), i + 1, "")).collect();
        tv.answer(link, &rss(&format!("Dated {n}"), &items));
    }
    tv.answer(undated, &rss("Undated", &[plain(1), plain(0)])).answer(undated, &rss("Undated", &[plain(2), plain(1), plain(0)]));
    // Read for the first time, its articles are as new as the read, in the feed's own order.
    let first = refresh(&tv).unwrap();
    assert_eq!(lines(&first)[..3], [("Undated 1", "Undated"), ("Undated 0", "Undated"), ("Dated 0.0", "Dated 0, 1 hour ago")]);
    assert_eq!((first.len(), first[0].added_ms), (MOST_TILES, None));
    // One that comes later goes before them, and they keep the place they had.
    tv.at(NOON + 30 * MINUTE_MS);
    let later = refresh(&tv).unwrap();
    assert_eq!(lines(&later).iter().map(|(title, _)| *title).filter(|title| title.starts_with("Undated")).collect::<Vec<_>>(), ["Undated 2", "Undated 1", "Undated 0"]);
    assert_eq!(first[0].id, later[1].id);
}

#[test]
fn undated_articles_kept_before_they_were_given_a_time_get_one() {
    let tv = tv();
    let old = Kept { address: NEWS.into(), etag: Some("\"v1\"".into()), seen_ms: NOON - 5 * MINUTE_MS, title: "Old".into(), articles: vec![Article { key: "1".into(), title: "Kept undated".into(), ..Default::default() }], ..Default::default() };
    tv.set("feeds", NEWS).keep(&kept_key(NEWS), serde_json::to_vec(&old).unwrap()).answer_with("GET", NEWS, sdk::HttpResponse { status: 304, ..Default::default() });
    refresh(&tv).unwrap();
    let kept: Kept = serde_json::from_slice(&tv.kept(&kept_key(NEWS)).unwrap()).unwrap();
    assert_eq!(kept.articles[0].seen_ms, Some(NOON));
}

#[test]
fn feeds_whose_servers_did_not_answer_are_asked_after_the_others() {
    let tv = tv();
    let links: Vec<String> = ["a", "b", "c", "d"].iter().map(|name| format!("https://{name}.example.com/feed")).collect();
    let slow = |link: &str| format!("The server at {link} took too long to answer. Check it, then try again.");
    tv.set("feeds", &links.join(" ")).set("rows", "each");
    tv.fail("GET", &links[0], &slow(&links[0])).fail("GET", &links[0], &slow(&links[0])).answer(&links[0], &rss("A", &[item("a1", "From A", 1, "")]));
    tv.answer(&links[1], &rss("B", &[item("b1", "From B", 2, "")]));
    tv.answer(&links[2], &rss("C", &[item("c1", "From C", 3, "")])).fail("GET", &links[2], host::BUDGET_SPENT);
    tv.fail("GET", &links[3], &slow(&links[3])).fail("GET", &links[3], host::BUDGET_SPENT).answer(&links[3], &rss("D", &[item("d1", "From D", 4, "")]));
    let asked = |from: usize| tv.requests()[from..].iter().map(|r| r.url[8..9].to_string()).collect::<String>();
    // Asked in the order they are named until two of their servers keep the TV waiting.
    assert_eq!((rows(&refresh(&tv).unwrap()).len(), asked(0)), (2, "abcd".to_string()));
    // Those two go last from then on, so the time they take is not the others' to lose.
    assert_eq!((rows(&refresh(&tv).unwrap()), asked(4)), (vec![("feed:1", "B"), ("feed:2", "C")], "bcad".to_string()));
    // One there was no time left to ask keeps the place it had: the last of them stays last,
    // and the third is not taken for one that keeps the TV waiting.
    assert_eq!((rows(&refresh(&tv).unwrap()), asked(8)), (vec![("feed:0", "A"), ("feed:1", "B"), ("feed:2", "C"), ("feed:3", "D")], "bcad".to_string()));
    // Once they answer they take their places again, and the rows keep the order the feeds are named in.
    assert_eq!(asked(12), "");
    refresh(&tv).unwrap();
    assert_eq!(asked(12), "abcd");
}
