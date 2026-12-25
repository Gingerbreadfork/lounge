use super::*;
use std::io::Write;

const HOUR: i64 = 3_600_000;

fn channel(id: &str, name: &str) -> Channel {
    Channel { id: id.into(), tvg_id: Some(id.into()), name: name.into(), tvg_name: None, number: None, logo: None, group: None, url: format!("http://s/{id}"), headers: BTreeMap::new(), radio: false }
}

fn at(stamp: &str) -> i64 {
    parse_xmltv_time(stamp).unwrap()
}

fn read(xml: &str, channels: &[Channel], window: (i64, i64), budget: usize) -> Vec<Item> {
    let mut guide = Guide::new(channels, window, budget);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    guide.into_items()
}

#[test]
fn a_failed_playlist_names_only_its_server() {
    let url = "http://me:secret@iptv.example.com:8080/get.php?username=me&password=secret";
    assert_eq!(playlist_error(url, Some(403)), "The playlist server at iptv.example.com:8080 answered with error 403. Check the playlist address, then try again.");
    assert_eq!(playlist_error("https://lists.example.org/me.m3u", None), "The playlist server didn't answer at lists.example.org. Check the playlist address, then try again.");
    assert_eq!(playlist(url, None).err().as_deref(), Some("The playlist server didn't answer at iptv.example.com:8080. Check the playlist address, then try again."));
    let tv = sdk::testing::Host::of::<Iptv>();
    let own = "https://nas.example.com:8443/get.php?password=secret";
    tv.set("playlist_url", own).fail("GET", own, "Lounge couldn't trust the certificate of https://nas.example.com:8443/get.php?…: invalid peer certificate: UnknownIssuer.");
    assert_eq!(playlist(own, None).err(), Some(sdk::untrusted("nas.example.com:8443")));
}

#[test]
fn a_guide_or_playlist_that_fails_is_logged_by_its_server_alone() {
    assert_eq!(servers_only("Nothing answered at http://tv.example:8080/u1/p1/guide.xml. Check that it is on.", ""), "Nothing answered at http://tv.example:8080. Check that it is on.");
    assert_eq!(servers_only("no trust in https://u1:p1@tv.example/epg?…: UnknownIssuer, see (http://help.example/a)", ""), "no trust in https://tv.example: UnknownIssuer, see (http://help.example)");
    assert_eq!(servers_only("http://tv.example", "http://tv.example"), "http://tv.example");
    assert_eq!(servers_only("no address here: a://", "a://"), "no address here: a://");
    // An address typed with a space in it is cut whole, where the space would have ended it.
    let spaced = "http://me:pw@tv.example.invalid user/secretpass/list.m3u?token=1";
    assert_eq!(servers_only("Nothing answered at http://tv.example.invalid user/secretpass/list.m3u. Check that it is on.", spaced), "Nothing answered at http://tv.example.invalid user. Check that it is on.");

    // The guide moved to another path of the same server, which the TV's error then names.
    let tv = sdk::testing::Host::of::<Iptv>();
    let playlist = "http://tv.example:8080/get/u1/p1/list.m3u";
    tv.set("playlist_url", playlist).answer(playlist, "#EXTM3U url-tvg=\"http://tv.example:8080/guide.xml\"\n#EXTINF:-1 tvg-id=\"one\",One\nhttp://s/1\n");
    tv.fail("GET", "http://tv.example:8080/guide.xml", "The server at http://tv.example:8080/epg/u1/p1/guide.xml took too long to answer. Check that it is on, then try again.");
    assert_eq!(<Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap().len(), 1);
    assert!(tv.logs().iter().any(|line| line.starts_with("warn: guide unavailable, showing the channels without it: The server at http://tv.example:8080 took too long")), "{:?}", tv.logs());
    assert!(!tv.logs().iter().any(|line| line.contains("u1") || line.contains("p1")), "{:?}", tv.logs());
    drop(tv);

    let tv = sdk::testing::Host::of::<Iptv>();
    tv.set("playlist_url", playlist).fail("GET", playlist, "Nothing answered at http://tv.example:8080/moved/u1/p1/list.m3u. Check that it is on and reachable, then try again.");
    assert!(<Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap_err().contains("didn't answer at tv.example:8080."));
    assert_eq!(tv.logs(), ["warn: Nothing answered at http://tv.example:8080. Check that it is on and reachable, then try again."]);
}

#[test]
fn a_programme_without_a_stop_ends_where_the_next_one_starts() {
    let xml = r#"<tv>
<programme start="20260101180000 +0000" channel="abc"><title>News</title></programme>
<programme start="20260101190000 +0000" channel="abc"><title>Quiz</title></programme>
<programme start="20260101193000 +0000" channel="abc"><title>Late</title></programme>
<programme start="20260101120000 +0000" channel="abc"><title>Over</title></programme>
<programme start="20260101150000 +0000" channel="abc"><title>Afternoon</title></programme>
</tv>"#;
    let items = read(xml, &[channel("abc", "ABC")], (at("20260101170000 +0000"), at("20260102050000 +0000")), 100);
    let got: Vec<(&str, i64, i64)> = items.iter().map(|i| (i.title.as_str(), i.start_ms.unwrap(), i.end_ms.unwrap())).collect();
    assert_eq!(
        got,
        vec![
            ("Afternoon", at("20260101150000 +0000"), at("20260101180000 +0000")),
            ("News", at("20260101180000 +0000"), at("20260101190000 +0000")),
            ("Quiz", at("20260101190000 +0000"), at("20260101193000 +0000")),
        ]
    );
}

/// A guide with no stops: an hour-long programme on each of `channels` from the day before to
/// the day after, the channels in the order given, listed a channel at a time or an hour at a time.
fn guide_without_stops(channels: impl Iterator<Item = usize> + Clone, by_time: bool) -> String {
    let line = |c: usize, p: usize| format!("<programme start=\"202610{:02}{:02}0000 +0000\" channel=\"c{c}\"><title>P{p}</title></programme>\n", 18 + p / 24, p % 24);
    let mut xml = String::from("<tv>\n");
    if by_time {
        (0..60).for_each(|p| channels.clone().for_each(|c| xml.push_str(&line(c, p))));
    } else {
        channels.for_each(|c| (0..60).for_each(|p| xml.push_str(&line(c, p))));
    }
    xml + "</tv>\n"
}

#[test]
fn a_guide_that_gives_a_stop_to_some_programmes_only_still_says_what_is_on_now() {
    // Hours with no stop until the evening before, then hours with one, an hour at a time.
    let now = at("20261019121000 +0000");
    let mut xml = String::from("<tv>\n");
    for p in 0..60 {
        for c in 0..400 {
            let stop = if p >= 20 { format!(" stop=\"202610{:02}{:02}0000 +0000\"", 18 + (p + 1) / 24, (p + 1) % 24) } else { String::new() };
            xml.push_str(&format!("<programme start=\"202610{:02}{:02}0000 +0000\"{stop} channel=\"c{c}\"><title>P{p}</title></programme>\n", 18 + p / 24, p % 24));
        }
    }
    xml.push_str("</tv>\n");
    let channels: Vec<Channel> = (0..400).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let items = read(&xml, &channels, (now, now + 7 * HOUR), 400);
    let on = on_now(&items, now);
    assert_eq!((on.len(), on.iter().all(|(_, title)| title == "P36")), (400, true));
}

/// The channels that have a programme on at `now` in `items`, with its title.
fn on_now(items: &[Item], now: i64) -> Vec<(String, String)> {
    items.iter().filter(|i| i.start_ms.unwrap() <= now && i.end_ms.unwrap() > now).map(|i| (i.channel_id.clone().unwrap(), i.title.clone())).collect()
}

#[test]
fn a_large_guide_without_stops_still_says_what_is_on_now_on_every_channel() {
    // Ten past noon on the second day, so the thirty-seventh hour is on.
    let now = at("20261019121000 +0000");
    let channels: Vec<Channel> = (0..300).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let all: Vec<(String, String)> = channels.iter().map(|c| (c.id.clone(), "P36".to_string())).collect();
    for by_time in [false, true] {
        let items = read(&guide_without_stops(0..300, by_time), &channels, (now, now + 7 * HOUR), 1700);
        let mut on = on_now(&items, now);
        on.sort_by_key(|(id, _)| id[1..].parse::<usize>().unwrap());
        assert_eq!(on, all, "listed by time: {by_time}");
        // What is on now ends when the next hour begins.
        assert!(items.iter().filter(|i| i.title == "P36").all(|i| i.end_ms == Some(at("20261019130000 +0000"))));
    }
}

#[test]
fn a_guide_without_stops_gives_the_channels_listed_first_their_places_like_any_other() {
    // More channels than places for programmes, and the guide lists them the other way round.
    let channels: Vec<Channel> = (0..1_500).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let first_500 = |xml: &str, now: i64| {
        let items = read(xml, &channels, (now, now + 7 * HOUR), 500);
        let mut on: Vec<usize> = on_now(&items, now).into_iter().filter(|(_, title)| title == "P36").map(|(id, _)| id[1..].parse().unwrap()).collect();
        on.sort_unstable();
        assert_eq!(on, (0..500).collect::<Vec<_>>());
    };
    first_500(&guide_without_stops((0..1_500).rev(), false), at("20261019121000 +0000"));
    // The same an hour at a time, read at the moment a programme begins.
    first_500(&guide_without_stops(0..1_500, true), at("20261019120000 +0000"));
}

#[test]
fn parses_extended_m3u() {
    let m3u = r#"#EXTM3U
#EXTINF:-1 tvg-id="abc.au" tvg-name="ABC" tvg-logo="https://x/abc.png" group-title="News",ABC TV
https://example.com/abc.m3u8
#EXTINF:-1 group-title="Sport",Sport One
https://example.com/sport.m3u8
#EXTINF:-1 tvg-chno="7",Seven
https://example.com/seven.m3u8
"#;
    let (chans, total) = parse_m3u(m3u, None, 100);
    assert_eq!((chans.len(), total), (3, 3));
    assert_eq!(chans[0].id, "abc.au");
    assert_eq!(chans[0].logo.as_deref(), Some("https://x/abc.png"));
    assert_eq!(chans[0].number.as_deref(), Some("1"));
    assert_eq!(chans[1].id, "sport-one");
    assert_eq!(chans[1].tvg_id, None);
    assert_eq!(chans[2].number.as_deref(), Some("7"));
    assert_eq!(parse_m3u(m3u, Some("sport"), 100).0.len(), 1);
    let (first, total) = parse_m3u(m3u, None, 2);
    assert_eq!((first.len(), total), (2, 3));
}

#[test]
fn a_playlist_s_headers_and_radio_channels_reach_the_player() {
    let m3u = "#EXTM3U\n\
        #EXTINF:-1 tvg-id=\"one\",One\n\
        #EXTVLCOPT:http-user-agent=Mozilla/5.0 (TV)\n\
        #EXTVLCOPT:http-referrer=https://one.example/watch\n\
        #EXTVLCOPT:network-caching=1000\n\
        http://s/one.m3u8\n\
        #EXTINF:-1 tvg-id=\"two\",Two\n\
        http://s/two.m3u8|User-Agent=Player%2F2.0&Referer=https://two.example/\n\
        #EXTINF:-1 tvg-id=\"three\" radio=\"true\",Three\n\
        http://s/three.mp3\n\
        #EXTINF:-1 tvg-id=\"four\",Four\n\
        http://s/four?list=a|b\n";
    let (channels, _) = parse_m3u(m3u, None, 10);
    let headers = |c: &Channel| c.headers.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>();
    assert_eq!(headers(&channels[0]), ["Referer: https://one.example/watch", "User-Agent: Mozilla/5.0 (TV)"]);
    // The address is left clean for the player, and its headers go beside it.
    assert_eq!(channels[1].url, "http://s/two.m3u8");
    assert_eq!(headers(&channels[1]), ["Referer: https://two.example/", "User-Agent: Player/2.0"]);
    // One channel's headers are not carried to the next.
    assert!(channels[2].headers.is_empty() && channels[2].radio);
    // A bar that does not open a list of headers is part of the address.
    assert_eq!((channels[3].url.as_str(), channels[3].headers.len()), ("http://s/four?list=a|b", 0));
    // A header named on an option line and again after the address, in another case, is sent once.
    let (both, _) = parse_m3u("#EXTM3U\n#EXTINF:-1 tvg-id=\"five\",Five\n#EXTVLCOPT:http-user-agent=FromOption\nhttp://s/five.m3u8|user-agent=FromTail\n", None, 10);
    assert_eq!(headers(&both[0]), ["user-agent: FromTail"]);

    let action = channels[1].to_item().action;
    assert_eq!(action.play.as_deref(), Some("http://s/two.m3u8"));
    assert_eq!(action.headers.get("User-Agent").map(String::as_str), Some("Player/2.0"));
    assert_eq!(channels[2].to_item().action.media, sdk::Media::Audio);
    assert_eq!(channels[0].to_item().action.media, sdk::Media::Video);
}

#[test]
fn titles_run_from_the_first_comma_after_the_attributes() {
    let m3u = r#"#EXTINF:-1 tvg-id="sky1" group-title="Sport, UK",Sky Sports 1, HD
http://s/1
#EXTINF:-1,Plain, with a comma
http://s/2
#EXTINF:-1 tvg-name="Fallback name" group-title="x",
http://s/3
"#;
    let (chans, _) = parse_m3u(m3u, None, 10);
    assert_eq!(chans[0].name, "Sky Sports 1, HD");
    assert_eq!(chans[0].group.as_deref(), Some("Sport, UK"));
    assert_eq!(chans[1].name, "Plain, with a comma");
    assert_eq!(chans[2].name, "Fallback name");
    assert_eq!(parse_m3u(m3u, Some("sport, uk"), 10).0.len(), 1);
}

#[test]
fn a_playlist_can_name_its_own_guide() {
    assert_eq!(guide_in_header("#EXTM3U url-tvg=\"https://epg.example/a.xml.gz,https://epg.example/b.xml\"\n#EXTINF:-1,One\nhttp://s/1").as_deref(), Some("https://epg.example/a.xml.gz"));
    assert_eq!(guide_in_header("\u{feff}#EXTM3U x-tvg-url=\"http://g.example/epg.xml\"").as_deref(), Some("http://g.example/epg.xml"));
    assert_eq!(guide_in_header("#EXTM3U\n#EXTINF:-1 url-tvg=\"http://no\",One\n"), None);
    assert_eq!(xtream_guide("http://tv.example:8080/get.php?username=u1&password=p1&type=m3u_plus&output=ts").as_deref(), Some("http://tv.example:8080/xmltv.php?username=u1&password=p1"));
    assert_eq!(xtream_guide("http://tv.example/list.m3u"), None);
}

#[test]
fn a_long_field_is_cut_between_characters() {
    let text = "é".repeat(10);
    let out = decode(text.as_bytes(), 5, None);
    assert_eq!(out, "éé");
    assert!(!decode(&[0x80; 12], 5, None).is_empty());
    assert_eq!(decode("<![CDATA[ééééé]]>ééé".as_bytes(), 5, None), "éé");
    assert_eq!(decode("a<![CDATA[b<c]]>d".as_bytes(), 16, None), "ab<cd");
}

/// A guide in `encoding` with one channel and one programme, both named by `name`.
fn guide_in(declaration: &str, name: &[u8]) -> Vec<u8> {
    let mut xml = format!("{declaration}<tv><channel id=\"7\"><display-name>").into_bytes();
    xml.extend_from_slice(name);
    xml.extend_from_slice(b"</display-name></channel><programme start=\"20261019000000 +0000\" stop=\"20261019003000 +0000\" channel=\"7\"><title>");
    xml.extend_from_slice(name);
    xml.extend_from_slice(b" &amp; <![CDATA[");
    xml.extend_from_slice(name);
    xml.extend_from_slice(b"]]></title></programme></tv>");
    xml
}

#[test]
fn a_guide_in_an_older_encoding_keeps_its_letters() {
    for upper in [WINDOWS_1252, WINDOWS_1250, LATIN_2] {
        assert_eq!(upper.chars().count(), 128);
    }
    let shown = |channel: &str, xml: &[u8]| -> Vec<String> {
        let channels = titled(&[channel]);
        let mut guide = Guide::new(&channels, (at("20261018230000"), at("20261019060000")), 100);
        read_guide(xml, &mut guide, MAX_GUIDE_BYTES).unwrap();
        guide.into_items().into_iter().map(|i| i.title).collect()
    };
    // Latin-1 is read as Windows-1252, which also has the quotes and the euro such guides use.
    let western = [b'C', b'a', b'f', 0xe9, b' ', b'F', b'r', b'a', b'n', 0xe7, b'a', b'i', b's', b' ', 0x93, b'5', 0x80, 0x94];
    let name = "Café Français “5€”";
    let twice = format!("{name} & {name}");
    // The channel is found by the name the guide gives it, so that is read right as well.
    assert_eq!(shown(name, &guide_in("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>", &western)), [twice.as_str()]);
    assert_eq!(shown(name, &guide_in("<?xml version='1.0' encoding='windows-1252' ?>\n", &western)), [twice.as_str()]);
    // A guide that names no encoding and is not UTF-8 is read the same way.
    assert_eq!(shown(name, &guide_in("", &western)), [twice.as_str()]);
    let polish = [0xa3, 0xf3, b'd', 0xbc, b' ', b'T', b'V'];
    assert_eq!(shown("Łódź TV", &guide_in("<?xml version=\"1.0\" encoding=\"iso-8859-2\"?>", &polish)), ["Łódź TV & Łódź TV"]);
    // Turkish has six letters of its own where Windows-1252 has others.
    let turkish = [b'I', 0xfe, 0xfd, b'k', b' ', 0xd0, 0xdd, 0xde, 0xf0, b' ', 0xfc];
    for encoding in ["ISO-8859-9", "windows-1254"] {
        assert_eq!(shown("Işık ĞİŞğ ü", &guide_in(&format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?>"), &turkish)), ["Işık ĞİŞğ ü & Işık ĞİŞğ ü"]);
    }
    let central = [0xa3, 0xf3, b'd', 0x9f, b' ', b'T', b'V'];
    assert_eq!(shown("Łódź TV", &guide_in("<?xml version=\"1.0\" encoding=\"Windows-1250\"?>", &central)), ["Łódź TV & Łódź TV"]);

    // UTF-8 is read as it is, whatever the guide says it is, and what is wrong in it stays marked.
    for declaration in ["<?xml version=\"1.0\" encoding=\"UTF-8\"?>", "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>", ""] {
        assert_eq!(shown(name, &guide_in(declaration, name.as_bytes())), [twice.as_str()], "{declaration}");
    }
    assert_eq!(shown("Caf\u{fffd}", &guide_in("<?xml version=\"1.0\" encoding=\"utf-8\"?>", &western[..4])), ["Caf\u{fffd} & Caf\u{fffd}"]);
    // The same goes for a guide that is packed.
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&guide_in("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>", &western)).unwrap();
    assert_eq!(shown(name, &gz.finish().unwrap()), [twice.as_str()]);
}

#[test]
fn odd_playlists_still_parse() {
    let m3u = "\u{feff}#EXTINF:-1\ttvg-id='one.uk' group-title='News, UK',One\nhttp://s/1\n\
        #EXTINF:-1 tvg-id=\"two\",Two\nhttp://s/2\n";
    let (channels, _) = parse_m3u(m3u, Some("News, UK"), 10);
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].tvg_id.as_deref(), Some("one.uk"));
    assert_eq!(channels[0].name, "One");
}

#[test]
fn films_and_series_are_not_channels() {
    let m3u = "#EXTM3U\n\
        #EXTINF:-1 tvg-id=\"one\" group-title=\"News\",One\nhttp://x.tv:8080/live/u/p/1.ts\n\
        #EXTINF:-1 group-title=\"VOD | Drama\",A Film (2019)\nhttp://x.tv:8080/movie/u/p/77.mkv\n\
        #EXTINF:-1 group-title=\"Series\",A Show S01 E01\nhttp://x.tv:8080/series/u/p/78.mp4\n\
        #EXTINF:-1 group-title=\"News\",Two\nhttp://x.tv:8080/u/p/2\n";
    let (channels, total) = parse_m3u(m3u, None, 100);
    assert_eq!(channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
    assert_eq!(total, 2);
    assert_eq!(channels[1].number.as_deref(), Some("2"));
}

#[test]
fn channel_ids_are_unique_and_stable() {
    let m3u = r#"#EXTM3U
#EXTINF:-1 tvg-id="bbc1.uk" group-title="UK",BBC One
http://s/bbc1
#EXTINF:-1 tvg-id="bbc1.uk" group-title="HD",BBC One HD
http://s/bbc1hd
#EXTINF:-1 tvg-id="bbc1.uk~2" group-title="HD",Imposter
http://s/odd
#EXTINF:-1,!!!
http://s/a
#EXTINF:-1,???
http://s/b
#EXTINF:-1,★
http://s/a
#EXTINF:-1,News
http://s/n1
#EXTINF:-1,News
http://s/n2
"#;
    let (chans, _) = parse_m3u(m3u, None, 100);
    let ids: Vec<&str> = chans.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(&ids[..3], ["bbc1.uk", "bbc1.uk~2", "bbc1.uk~2~2"]);
    assert!(ids[3].starts_with("url-") && ids[4].starts_with("url-") && ids[3] != ids[4]);
    assert_eq!(ids[5], format!("{}~2", ids[3]));
    assert_eq!(&ids[6..], ["news", "news~2"]);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    assert_eq!(chans[1].tvg_id.as_deref(), Some("bbc1.uk"));
    let again: Vec<String> = parse_m3u(m3u, None, 100).0.into_iter().map(|c| c.id).collect();
    assert_eq!(ids, again);
    let hd: Vec<String> = parse_m3u(m3u, Some("HD"), 100).0.into_iter().map(|c| c.id).collect();
    assert_eq!(hd, ["bbc1.uk~2", "bbc1.uk~2~2"]);
    let items: Vec<Item> = chans.iter().map(Channel::to_item).collect();
    assert_eq!(items.iter().map(|i| &i.id).collect::<HashSet<_>>().len(), items.len());
}

#[test]
fn thousands_of_channels_sharing_an_id_are_numbered_quickly() {
    let mut m3u = String::from("#EXTM3U\n");
    for i in 0..8000 {
        m3u.push_str(&format!("#EXTINF:-1 tvg-id=\"none\",Channel {i}\nhttp://s/{i}\n"));
    }
    let started = std::time::Instant::now();
    let (chans, total) = parse_m3u(&m3u, None, usize::MAX);
    let took = started.elapsed();
    assert_eq!(total, 8000);
    assert_eq!(chans[0].id, "none");
    for (i, c) in chans.iter().enumerate().skip(1) {
        assert_eq!(c.id, format!("none~{}", i + 1));
    }
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}

#[test]
fn xmltv_times_take_every_offset_style() {
    let utc = 1_792_368_900_000;
    assert_eq!(parse_xmltv_time("20261019001500 +0000"), Some(utc));
    assert_eq!(parse_xmltv_time("20261019101500 +1000"), Some(utc));
    assert_eq!(parse_xmltv_time("20261019011500 +01:00"), Some(utc));
    assert_eq!(parse_xmltv_time("20261019011500+01:00"), Some(utc));
    assert_eq!(parse_xmltv_time("20261018191500 -05:00"), Some(utc));
    assert_eq!(parse_xmltv_time("20261019011500 +01"), Some(utc));
    assert_eq!(parse_xmltv_time("20261019001500"), Some(utc));
    assert_eq!(parse_xmltv_time("202610190015"), Some(utc));
    assert_eq!(parse_xmltv_time("20261019001500 UTC"), Some(utc));
    for bad in ["20261019001500 +1é00", "20261019001500 +", "2026101900", "20261319001500", "２０２６1019001500", ""] {
        assert_eq!(parse_xmltv_time(bad), None, "{bad:?}");
    }
}

#[test]
fn programmes_keep_entities_cdata_and_prefer_desc() {
    let abc = channel("abc.au", "ABC TV");
    let xml = r#"<?xml version="1.0"?><tv>
<channel id="abc.au"><display-name>ABC</display-name></channel>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au">
  <title lang="en">Law &amp; Order</title><title lang="fr">New York, police judiciaire</title>
  <sub-title>The &#8220;Pilot&#8221;</sub-title>
  <desc>Detectives &amp; <![CDATA[lawyers <in> court]]> take   on
     a case.</desc>
</programme>
<programme start="20261019003000 +01:00" stop="20261019010000 +0000" channel="abc.au"><title>Q&amp;A</title><sub-title>Only a sub-title</sub-title></programme>
<programme start="20261019010000 +0000" stop="20261019013000 +0000" channel="abc.au"><title><![CDATA[Tom & Jerry]]></title></programme>
<programme start="20261019013000 +0000" stop="20261019020000 +0000" channel="abc.au"><title>AT&T Presents</title></programme>
</tv>"#;
    let items = read(xml, std::slice::from_ref(&abc), (at("20261018230000"), at("20261019060000")), 100);
    let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["Q&A", "Law & Order", "Tom & Jerry", "AT&T Presents"]);
    assert_eq!(items[0].subtitle.as_deref(), Some("Only a sub-title"));
    assert_eq!(items[0].start_ms, Some(at("20261018233000")));
    assert_eq!(items[1].subtitle.as_deref(), Some("Detectives & lawyers <in> court take on a case."));
    assert_eq!(items[1].id, format!("prog:abc.au:{}", at("20261019000000")));
    assert_eq!(items[1].channel_id.as_deref(), Some("abc.au"));
    assert!(items[1].action.is_empty());
}

#[test]
fn only_programmes_in_the_window_are_kept() {
    let abc = channel("abc.au", "ABC TV");
    let xml = r#"<tv>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>Over</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="abc.au"><title>On now</title></programme>
<programme start="20261019010000 +0000" stop="20261019013000 +0000" channel="abc.au"><title>Next</title></programme>
<programme start="20261019070000 +0000" stop="20261019073000 +0000" channel="abc.au"><title>Tomorrow</title></programme>
<programme start="20261019013000 +0000" stop="20261019020000 +0000" channel="other"><title>Elsewhere</title></programme>
<programme start="20261019013000 +0000" channel="abc.au"><title>No stop</title></programme>
</tv>"#;
    let items = read(xml, std::slice::from_ref(&abc), (at("20261019004500"), at("20261019064500")), 100);
    assert_eq!(items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["On now", "Next"]);
}

#[test]
fn guide_ids_that_differ_are_matched_by_display_name() {
    let abc = channel("abc.au", "ABC TV");
    let xml = r#"<tv><channel id="guide-7"><display-name>ABC TV (1080p)</display-name></channel>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="guide-7"><title>Matched</title></programme></tv>"#;
    let channels = [abc];
    let mut guide = Guide::new(&channels, (at("20261018230000"), at("20261019060000")), 100);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    assert_eq!(guide.aliases.len(), 1);
    let items = guide.into_items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].channel_id.as_deref(), Some("abc.au"));
}

#[test]
fn the_guide_finds_a_channel_by_tvg_name_or_its_id_in_another_case() {
    let m3u = "#EXTINF:-1 tvg-name=\"BBC One\",UK: BBC One HD\nhttp://s/1\n#EXTINF:-1 tvg-id=\"ITV1.uk\",ITV\nhttp://s/2\n";
    let (chans, _) = parse_m3u(m3u, None, 10);
    let xml = r#"<tv><channel id="bbc1"><display-name>BBC One</display-name></channel><channel id="itv1.uk"><display-name>ITV1</display-name></channel>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="bbc1"><title>News</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="itv1.uk"><title>Quiz</title></programme></tv>"#;
    let mut guide = Guide::new(&chans, (at("20261018230000"), at("20261019060000")), 100);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    let titles: Vec<String> = guide.into_items().into_iter().map(|i| i.title).collect();
    assert_eq!(titles, ["News", "Quiz"]);
}

#[test]
fn a_guide_without_channel_elements_finds_an_id_in_another_case() {
    let channels = [channel("ITV1.uk", "ITV"), channel("bbc1.uk", "BBC One")];
    let xml = r#"<tv><programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="itv1.uk"><title>Quiz</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="itv1.uk"><title>Quiz again</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="BBC1.UK"><title>News</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="Other.uk"><title>Elsewhere</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="Other.uk"><title>Elsewhere again</title></programme></tv>"#;
    let mut guide = Guide::new(&channels, (at("20261018230000"), at("20261019060000")), 100);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    assert_eq!((guide.seen, guide.matched), (5, 3));
    let mut found: Vec<(String, String)> = guide.into_items().into_iter().map(|i| (i.channel_id.unwrap(), i.title)).collect();
    found.sort();
    let want = [("ITV1.uk", "Quiz"), ("ITV1.uk", "Quiz again"), ("bbc1.uk", "News")];
    assert_eq!(found, want.map(|(c, t)| (c.to_string(), t.to_string())));
}

#[test]
fn channels_sharing_a_tvg_id_both_get_the_guide() {
    let m3u = "#EXTINF:-1 tvg-id=\"abc.au\",ABC\nhttp://s/sd\n#EXTINF:-1 tvg-id=\"abc.au\",ABC HD\nhttp://s/hd\n";
    let (chans, _) = parse_m3u(m3u, None, 10);
    let xml = r#"<tv><programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>News</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>News again</title></programme></tv>"#;
    let items = read(xml, &chans, (at("20261018230000"), at("20261019060000")), 100);
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    let start = at("20261019000000");
    assert_eq!(ids, [format!("prog:abc.au:{start}"), format!("prog:abc.au~2:{start}")]);
    assert_eq!(items[0].title, "News");
}

/// What each of these playlist entries shows when the guide names its channels by `guide`, each
/// with one programme titled after its id.
fn shown_for(m3u: &str, guide: &[(&str, &str)]) -> Vec<(String, String)> {
    let (channels, _) = parse_m3u(m3u, None, 20);
    let mut xml = String::from("<tv>");
    for (id, name) in guide.iter().filter(|(_, name)| !name.is_empty()) {
        xml.push_str(&format!("<channel id=\"{id}\"><display-name>{name}</display-name></channel>"));
    }
    // Each starts an hour after the one before, so that no two are taken for one.
    for (hour, (id, _)) in guide.iter().enumerate() {
        xml.push_str(&format!("<programme start=\"202610190{hour}0000 +0000\" stop=\"202610190{hour}3000 +0000\" channel=\"{id}\"><title>{id}</title></programme>"));
    }
    xml.push_str("</tv>");
    let mut shown: Vec<(String, String)> = read(&xml, &channels, (at("20261018230000"), at("20261019060000")), 100).into_iter().map(|i| (i.channel_name.unwrap(), i.title)).collect();
    shown.sort();
    shown
}

/// A playlist of these names, each with the group given after a bar, and no tvg-id.
fn entries(names: &[&str]) -> String {
    names.iter().enumerate().map(|(n, entry)| match entry.split_once('|') {
        Some((name, group)) => format!("#EXTINF:-1 group-title=\"{group}\",{name}\nhttp://s/{n}\n"),
        None => format!("#EXTINF:-1,{entry}\nhttp://s/{n}\n"),
    }).collect()
}

#[test]
fn an_entry_written_as_an_earlier_one_with_no_tvg_id_gets_its_guide() {
    let both = |name: &str| pairs(&[(name, "g"), (name, "g")]);
    // The same name twice, with no group or in one group, and however it is cased.
    assert_eq!(shown_for(&entries(&["News", "News"]), &[("g", "News")]), both("News"));
    assert_eq!(shown_for(&entries(&["News|UK", "News|UK"]), &[("g", "News")]), both("News"));
    assert_eq!(shown_for(&entries(&["News|UK", " NEWS |uk"]), &[("g", "News")]), pairs(&[("NEWS", "g"), ("News", "g")]));
    assert_eq!(shown_for(&entries(&["[UK] Gold", "[UK] Gold", "[US] Gold"]), &[("g", "Gold (UK)")]), both("[UK] Gold"));
    // The first has a tvg-id the guide knows, and the second none.
    let with_id = "#EXTINF:-1 tvg-id=\"one.uk\" group-title=\"UK\",One\nhttp://s/1\n#EXTINF:-1 group-title=\"UK\",One\nhttp://s/2\n";
    assert_eq!(shown_for(with_id, &[("one.uk", "")]), pairs(&[("One", "one.uk"), ("One", "one.uk")]));
    // Both say the same tvg-name.
    let named = "#EXTINF:-1 tvg-name=\"CC UK\",Comedy Central\nhttp://s/1\n#EXTINF:-1 tvg-name=\"CC UK\",Comedy Central\nhttp://s/2\n";
    assert_eq!(shown_for(named, &[("g", "CC UK")]), both("Comedy Central"));
    // A guide that has the second entry by the id made from its name gives each its own.
    assert_eq!(shown_for(&entries(&["News", "News"]), &[("news", ""), ("news~2", "")]), pairs(&[("News", "news"), ("News", "news~2")]));
    assert_eq!(shown_for(&entries(&["News", "News"]), &[("news~2", "")]), pairs(&[("News", "news~2")]));
    assert_eq!(shown_for(&entries(&["News", "News"]), &[("news", "")]), pairs(&[("News", "news"), ("News", "news")]));
}

#[test]
fn entries_that_are_not_written_the_same_do_not_share_a_guide() {
    // The guide names the first of each pair, and the second shows nothing.
    for (first, second) in [
        ("Channel 5", "Channel 5 (+1)"),
        ("BBC One (London)", "BBC One (Scotland)"),
        ("Antena 3 (Romania)", "Antena 3 (Spain)"),
        ("Gold (UK)", "Gold (US)"),
        ("Canal", "Canal+"),
        ("BBC One", "BBC One HD"),
        ("BBC One", "BBC One (backup)"),
        ("ESPN", "ESPN (2)"),
        ("Gold", "[HD] Gold"),
        ("Comedy Central|UK", "Comedy Central|US"),
        ("Comedy Central|UK", "Comedy Central|UK Sports"),
        ("Comedy Central|UK", "Comedy Central"),
        ("Comedy Central", "Comedy Central|UK"),
        ("News|UK", "News|Backup"),
        ("News", "News|4K"),
        ("News|HD", "News"),
    ] {
        let name = |entry: &str| entry.split('|').next().unwrap().to_string();
        let found = shown_for(&entries(&[first, second]), &[("g", &name(first))]);
        assert_eq!(found, [(name(first), "g".to_string())], "{first} and {second}");
    }
    // A numbered copy is not taken for the channel of that number.
    for copy in ["ESPN Backup 2", "ESPN (2)", "ESPN HD 2", "ESPN (Backup 2)", "ESPN [Backup] 2"] {
        let found = shown_for(&entries(&["ESPN", "ESPN 2", copy]), &[("e", "ESPN"), ("e2", "ESPN 2")]);
        assert_eq!(found, pairs(&[("ESPN", "e"), ("ESPN 2", "e2")]), "{copy}");
    }
    // Where one name is in two groups, an entry in neither goes with neither, in any order.
    for list in [["Comedy Central|UK", "Comedy Central|US", "Comedy Central"], ["Comedy Central", "Comedy Central|US", "Comedy Central|UK"], ["Comedy Central|US", "Comedy Central", "Comedy Central|UK"]] {
        assert_eq!(shown_for(&entries(&list), &[("g", "Comedy Central")]).len(), 1, "{list:?}");
    }
    // Two entries of one name that say different tvg-names are different channels.
    let named = "#EXTINF:-1 tvg-name=\"CC UK\",Comedy Central\nhttp://s/1\n#EXTINF:-1 tvg-name=\"CC US\",Comedy Central\nhttp://s/2\n#EXTINF:-1,Comedy Central\nhttp://s/3\n";
    assert_eq!(shown_for(named, &[("g", "CC UK")]), pairs(&[("Comedy Central", "g")]));
    // An entry with a tvg-id of its own that the guide does not have shows nothing.
    let own_id = "#EXTINF:-1,News\nhttp://s/1\n#EXTINF:-1 tvg-id=\"news.other\",News\nhttp://s/2\n";
    assert_eq!(shown_for(own_id, &[("g", "News")]), pairs(&[("News", "g")]));
    // Each keeps its own where the guide has both by the ids made from their names, in either order.
    let each = pairs(&[("Channel 5", "channel-5"), ("Channel 5 (+1)", "channel-5-1")]);
    assert_eq!(shown_for(&entries(&["Channel 5", "Channel 5 (+1)"]), &[("channel-5", ""), ("channel-5-1", "")]), each);
    assert_eq!(shown_for(&entries(&["Channel 5", "Channel 5 (+1)"]), &[("channel-5-1", ""), ("channel-5", "")]), each);
}

#[test]
fn a_name_that_carries_two_tvg_ids_is_not_one_channel() {
    let regions = |first: &str, second: &str| format!("#EXTINF:-1 tvg-id=\"{first}\" group-title=\"UK\",BBC One\nhttp://s/1\n#EXTINF:-1 tvg-id=\"{second}\" group-title=\"UK\",BBC One\nhttp://s/2\n");
    let plain = "#EXTINF:-1 group-title=\"UK\",BBC One\nhttp://s/3\n";
    let guide = [("bbc1.london", ""), ("bbc1.scotland", "")];
    let two = pairs(&[("BBC One", "bbc1.london"), ("BBC One", "bbc1.scotland")]);
    // The entry with no id shows neither region's programmes, wherever it stands in the list.
    assert_eq!(shown_for(&format!("{}{plain}", regions("bbc1.london", "bbc1.scotland")), &guide), two);
    assert_eq!(shown_for(&format!("{}{plain}", regions("bbc1.scotland", "bbc1.london")), &guide), two);
    let between = format!("#EXTINF:-1 tvg-id=\"bbc1.london\" group-title=\"UK\",BBC One\nhttp://s/1\n{plain}#EXTINF:-1 tvg-id=\"bbc1.scotland\" group-title=\"UK\",BBC One\nhttp://s/2\n");
    assert_eq!(shown_for(&between, &guide), two);
    // One id written in two ways is one channel, so the entry with no id goes with the first.
    assert_eq!(shown_for(&format!("{}{plain}", regions("bbc1.london", "BBC1.London")), &guide[..1]), pairs(&[("BBC One", "bbc1.london"), ("BBC One", "bbc1.london")]));
}

#[test]
fn a_tvg_name_is_part_of_how_an_entry_is_written() {
    // An entry with no tvg-name says its own name by it, so it goes with one that says the same.
    let said = "#EXTINF:-1 tvg-name=\"cc\",CC\nhttp://s/1\n#EXTINF:-1,CC\nhttp://s/2\n";
    assert_eq!(shown_for(said, &[("g", "CC")]), pairs(&[("CC", "g"), ("CC", "g")]));
    // And not with one that says another.
    let other = "#EXTINF:-1 tvg-name=\"Comedy Central\",CC\nhttp://s/1\n#EXTINF:-1,CC\nhttp://s/2\n";
    assert_eq!(shown_for(other, &[("g", "Comedy Central")]), pairs(&[("CC", "g")]));
    // Two names with one tvg-name are two entries, of which the guide finds the first.
    let shared = "#EXTINF:-1 tvg-name=\"Comedy Central\",CC\nhttp://s/1\n#EXTINF:-1 tvg-name=\"Comedy Central\",Comedy\nhttp://s/2\n";
    assert_eq!(shown_for(shared, &[("g", "Comedy Central")]), pairs(&[("CC", "g")]));
}

#[test]
fn repeated_entries_take_no_place_from_a_channel_with_programmes_of_its_own() {
    // Four channels, the first of them listed three times, and a guide with one programme for each.
    let names = ["A", "A", "A", "B", "C", "D"];
    let guide = [("a", ""), ("b", ""), ("c", ""), ("d", "")];
    let (channels, _) = parse_m3u(&entries(&names), None, 20);
    let xml: String = guide.iter().map(|(id, _)| format!("<programme start=\"20261019000000 +0000\" stop=\"20261019003000 +0000\" channel=\"{id}\"><title>{id}</title></programme>")).collect();
    let shown = |places: usize| -> Vec<String> { read(&format!("<tv>{xml}</tv>"), &channels, (at("20261018230000"), at("20261019060000")), places).into_iter().map(|i| i.channel_id.unwrap()).collect() };
    // With four places every channel has its programme, and the repeats wait.
    assert_eq!(shown(4), ["a", "b", "c", "d"]);
    assert_eq!(shown(5), ["a", "b", "c", "d", "a~2"]);
    assert_eq!(shown(6), ["a", "b", "c", "d", "a~2", "a~3"]);
}

#[test]
fn an_entry_the_guide_finds_by_its_own_name_keeps_that_guide() {
    // The guide has only the HD channel, which is the second entry and no other.
    assert_eq!(shown_for(&entries(&["BBC One", "BBC One HD", "[UK] BBC One HD"]), &[("g", "BBC One HD")]), pairs(&[("BBC One HD", "g")]));
    // A repeated entry goes with the first only where the first has something to show.
    assert_eq!(shown_for(&entries(&["BBC One", "BBC One", "BBC One HD"]), &[("g", "BBC One HD")]), pairs(&[("BBC One HD", "g")]));
    // The first of a name found through its country takes its repeat along.
    assert_eq!(shown_for(&entries(&["Gold", "Gold", "[UK] Gold"]), &[("Gold.uk", "Gold")]), pairs(&[("Gold", "Gold.uk"), ("Gold", "Gold.uk"), ("[UK] Gold", "Gold.uk")]));
}

/// What each channel shows when the guide has these channels, by id and name, each with one
/// programme titled after its id.
fn matched(channels: &[Channel], guide: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut xml = String::from("<tv>");
    for (id, name) in guide {
        xml.push_str(&format!("<channel id=\"{id}\"><display-name>{name}</display-name></channel>"));
    }
    for (n, (id, _)) in guide.iter().enumerate() {
        xml.push_str(&format!("<programme start=\"2026101900{n:02}00 +0000\" stop=\"20261019013000 +0000\" channel=\"{id}\"><title>{id}</title></programme>"));
    }
    xml.push_str("</tv>");
    let items = read(&xml, channels, (at("20261018230000"), at("20261019060000")), 100);
    items.into_iter().map(|i| (i.channel_name.unwrap(), i.title)).collect()
}

/// A playlist's channels with these names and no tvg-id.
fn titled(names: &[&str]) -> Vec<Channel> {
    let m3u: String = names.iter().enumerate().map(|(n, name)| format!("#EXTINF:-1,{name}\nhttp://s/{n}\n")).collect();
    parse_m3u(&m3u, None, 100).0
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(c, t)| (c.to_string(), t.to_string())).collect()
}

#[test]
fn a_name_after_a_bracket_is_matched_by_what_is_left() {
    let channels = titled(&["[UK] BBC One", "(UK) [HD] ITV", "[VIP] Dave", "[Germany] RTL", "[adult swim]"]);
    let guide = [("1", "BBC One"), ("2", "ITV (1080p)"), ("Dave.uk", "Dave"), ("RTL.de", "RTL"), ("5", "Adult")];
    assert_eq!(matched(&channels, &guide), pairs(&[("[UK] BBC One", "1"), ("(UK) [HD] ITV", "2"), ("[VIP] Dave", "Dave.uk"), ("[Germany] RTL", "RTL.de")]));
}

#[test]
fn channels_that_share_a_name_are_told_apart_by_country_or_not_matched() {
    let both = titled(&["[UK] Gold", "[US] Gold"]);
    let own = pairs(&[("[UK] Gold", "Gold.uk"), ("[US] Gold", "Gold.us2")]);
    assert_eq!(matched(&both, &[("Gold.us2", "Gold"), ("Gold.uk", "Gold")]), own);
    let by_name = pairs(&[("[UK] Gold", "a"), ("[US] Gold", "b")]);
    assert_eq!(matched(&both, &[("a", "[GB] Gold"), ("b", "Gold (USA)")]), by_name);
    // The guide has one Gold and does not say whose, or says it is another country's.
    assert_eq!(matched(&both, &[("gold", "Gold")]), []);
    assert_eq!(matched(&both[..1], &[("Gold.us", "Gold")]), []);
    assert_eq!(matched(&both[..1], &[("gold", "Gold")]), pairs(&[("[UK] Gold", "gold")]));
}

#[test]
fn a_channel_written_without_a_country_keeps_its_guide() {
    let channels = titled(&["[HD] Gold", "[UK] Gold", "Gold"]);
    assert_eq!(matched(&channels, &[("gold", "Gold")]), pairs(&[("Gold", "gold")]));
    assert_eq!(matched(&channels, &[("Gold.uk", "Gold")]), pairs(&[("[UK] Gold", "Gold.uk"), ("Gold", "Gold.uk")]));
    assert_eq!(matched(&channels, &[("Gold.uk", "Gold"), ("Gold.us", "Gold")]), pairs(&[("[UK] Gold", "Gold.uk"), ("Gold", "Gold.us")]));
}

#[test]
fn an_id_match_wins_over_a_name_whichever_the_guide_has_first() {
    let channels = [channel("one", "[UK] BBC One")];
    for guide in [[("one", "BBC One"), ("BBCOne.uk", "BBC One")], [("BBCOne.uk", "BBC One"), ("one", "BBC One")], [("BBCOne.uk", "BBC One"), ("ONE", "BBC One")]] {
        let shown = matched(&channels, &guide);
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert_eq!(shown[0].1.to_lowercase(), "one");
    }
}

/// A guide written channel by channel, as most are, with far more than fits.
fn big_guide(channels: usize, per_channel: usize) -> String {
    let mut xml = String::from("<tv>\n");
    let base = at("20261019000000");
    for c in 0..channels {
        for p in 0..per_channel {
            let start = base + p as i64 * HOUR / 2;
            let stamp = |ms: i64| {
                let mins = (ms - base) / 60_000;
                format!("20261019{:02}{:02}00 +0000", mins / 60, mins % 60)
            };
            xml.push_str(&format!("<programme start=\"{}\" stop=\"{}\" channel=\"c{c}\"><title>P{p}</title><desc>About programme {p}.</desc></programme>\n", stamp(start), stamp(start + HOUR / 2)));
        }
    }
    xml.push_str("</tv>\n");
    xml
}

#[test]
fn the_budget_is_spread_over_every_channel_by_start_time() {
    let channels: Vec<Channel> = (0..50).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let xml = big_guide(50, 40);
    let items = read(&xml, &channels, (at("20261019000000"), at("20261019235900")), 120);
    assert_eq!(items.len(), 120);
    let expected = [at("20261019000000"), at("20261019003000"), at("20261019010000")];
    for c in &channels {
        let starts: Vec<i64> = items.iter().filter(|i| i.channel_id.as_deref() == Some(&c.id)).map(|i| i.start_ms.unwrap()).collect();
        assert!(starts == expected[..2] || starts == expected, "{}: {starts:?}", c.id);
    }
    let mut uneven = Guide::new(&channels, (at("20261019000000"), at("20261019235900")), 1000);
    read_guide(xml.as_bytes(), &mut uneven, MAX_GUIDE_BYTES).unwrap();
    assert!(uneven.stored <= 2 * 1000 + 50 + 256);
    assert_eq!(uneven.into_items().len(), 1000);
}

/// A refresh with `channels` channels and a guide that has four hours of `known` of them. Gives
/// the ids of the channels with something on, and what the plugin's page says.
fn refreshed(channels: usize, known: usize) -> (Vec<String>, Option<String>) {
    let tv = sdk::testing::Host::of::<Iptv>();
    let m3u: String = (0..channels).map(|c| format!("#EXTINF:-1 tvg-id=\"c{c}\",Channel {c}\nhttp://s/{c}\n")).collect();
    tv.at(at("20261019000000")).set("playlist_url", "http://s/list.m3u").set("epg_url", "http://s/guide.xml");
    tv.answer("http://s/list.m3u", &m3u).answer("http://s/guide.xml", &big_guide(known, 8));
    let items = <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert!(items.len() <= sdk::MAX_ITEMS);
    let mut on: Vec<String> = items.into_iter().filter(|it| it.kind == ItemKind::Schedule).filter_map(|it| it.channel_id).collect();
    on.dedup();
    (on, tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap()))
}

#[test]
fn a_guide_that_fails_keeps_the_last_one_but_does_not_hold_back_a_changed_setting() {
    let tv = sdk::testing::Host::of::<Iptv>();
    let m3u = "#EXTINF:-1 tvg-id=\"c0\" group-title=\"News\",Channel 0\nhttp://s/0\n#EXTINF:-1 tvg-id=\"c1\" group-title=\"Sport\",Channel 1\nhttp://s/1\n";
    tv.at(at("20261019000000")).set("playlist_url", "http://s/list.m3u").set("epg_url", "http://s/guide.xml");
    // The guide comes once, and then its server goes away for a while.
    tv.answer("http://s/list.m3u", m3u).answer("http://s/guide.xml", &big_guide(2, 8)).fail("GET", "http://s/guide.xml", "Nothing answered at http://s/guide.xml.");
    let refresh = || <Iptv as sdk::Plugin>::refresh(&tv.context());
    assert!(refresh().is_ok());
    // The TV keeps the guide it has.
    assert_eq!(refresh().err().as_deref(), Some(sdk::GUIDE_KEPT));
    // A group chosen meanwhile is shown all the same, without the guide.
    tv.set("group", "Sport");
    let channels = || -> Vec<String> { refresh().unwrap().into_iter().filter(|it| it.kind == ItemKind::Channel).map(|it| it.title).collect() };
    assert_eq!(channels(), ["Channel 1"]);
    // The guide that was kept is on show no longer, so going back is not held up by it either.
    tv.set("group", "");
    assert_eq!(channels(), ["Channel 0", "Channel 1"]);
}

#[test]
fn channels_that_leave_no_room_for_the_guide_are_said_on_the_plugin_s_page() {
    let (on, note) = refreshed(2_000, 100);
    assert!(on.is_empty());
    assert_eq!(note.as_deref(), Some("So many channels leave no room for the guide. Choose a group with fewer channels in the plugin's settings."));
    // A playlist with more channels than the TV shows says that, which names the same way out.
    let (on, note) = refreshed(2_100, 100);
    assert!(on.is_empty());
    assert_eq!(note.as_deref(), Some("The playlist has 2100 channels and the TV shows the first 2000. Choose a group in the plugin's settings to see others."));
    // With room for some of it, the channels the playlist lists first have what is on now.
    let (on, note) = refreshed(1_500, 1_500);
    assert_eq!((on.len(), on[0].as_str(), on[499].as_str()), (500, "c0", "c499"));
    assert_eq!(note.as_deref(), Some("So many channels leave room for only part of the guide. Choose a group with fewer channels in the plugin's settings."));
    assert!(refreshed(1_000, 1_000).1.is_some());
    // A guide that fits, or that is only wanted for a few channels, is nothing to speak of.
    for (channels, known) in [(300, 300), (500, 500), (1_500, 60), (1_990, 0)] {
        assert_eq!(refreshed(channels, known).1, None, "{channels} channels");
    }
}

#[test]
fn a_guide_that_does_not_come_or_names_other_channels_is_said_on_the_plugin_s_page() {
    let m3u = "#EXTINF:-1 tvg-id=\"one\",One\nhttp://s/1\n";
    let said = |guide: Option<&str>| {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.at(at("20261019000000")).set("playlist_url", "http://s/list.m3u").set("epg_url", "http://s/guide.xml").answer("http://s/list.m3u", m3u);
        match guide {
            Some(xml) => tv.answer("http://s/guide.xml", xml),
            None => tv.fail("GET", "http://s/guide.xml", "Nothing answered at http://s/guide.xml."),
        };
        let channels = <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap().len();
        (channels, tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap()))
    };
    assert_eq!(said(None), (1, Some("The guide didn't come through, so the channels show without it.".into())));
    // Channels c0 and c1 are not in the playlist.
    assert_eq!(said(Some(&big_guide(2, 8))), (1, Some("The guide names none of the playlist's channels, so they show without it.".into())));
}

#[test]
fn a_guide_too_large_to_read_says_so_and_what_to_do() {
    let m3u = "#EXTINF:-1 tvg-id=\"c0\",Channel 0\nhttp://s/0\n";
    let too_large = "The server at http://s/guide sent too much: the body is larger than 8 MB.";
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.at(at("20261019000000")).set("playlist_url", "http://s/list.m3u").set("epg_url", "http://s/guide.xml").answer("http://s/list.m3u", m3u);
    // The guide comes once and has grown too large by the next refresh.
    tv.answer("http://s/guide.xml", &big_guide(1, 8)).fail("GET", "http://s/guide.xml", too_large);
    let refresh = || <Iptv as sdk::Plugin>::refresh(&tv.context()).map(|items| items.len());
    let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    assert_eq!((refresh(), note()), (Ok(9), None));
    // The channels go on without it, and the page says why and what would work.
    assert_eq!(refresh(), Ok(1));
    assert_eq!(
        note().as_deref(),
        Some("The guide is larger than the 8 MB a plugin may read, so the channels show without it. A guide packed as a .gz file may be larger: if your provider has one, put its address in the plugin's settings.")
    );
    // A guide that is packed already has no such way out.
    tv.set("epg_url", "http://s/guide.xml.GZ?token=1").fail("GET", "http://s/guide.xml.GZ?token=1", too_large);
    assert_eq!(refresh(), Ok(1));
    assert_eq!(note().as_deref(), Some("The guide is larger than the 8 MB a plugin may read, so the channels show without it. Ask your provider for a smaller guide, such as one that covers fewer days."));
    assert!(<Iptv as sdk::Plugin>::manifest().settings[1].help.as_deref().unwrap().ends_with("A plain XMLTV guide may be up to 8 MB, and one packed as a .gz file may be larger."));
}

/// An answer with the playlist and what its server calls this version of it.
fn versioned(m3u: &str, headers: &[(&str, &str)]) -> sdk::HttpResponse {
    sdk::HttpResponse { status: 200, body: m3u.into(), headers: headers.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(), ..Default::default() }
}

fn unchanged() -> sdk::HttpResponse {
    sdk::HttpResponse { status: 304, ..Default::default() }
}

fn channel_titles(tv: &sdk::testing::Host) -> Result<Vec<String>, String> {
    <Iptv as sdk::Plugin>::refresh(&tv.context()).map(|items| items.into_iter().filter(|it| it.kind == ItemKind::Channel).map(|it| it.title).collect())
}

#[test]
fn a_playlist_that_has_not_changed_is_not_downloaded_again() {
    let list = "http://s/list.m3u";
    let first = "#EXTM3U url-tvg=\"http://s/guide.xml\"\n#EXTINF:-1 tvg-id=\"c0\" group-title=\"News\",Channel 0\nhttp://s/0|User-Agent=Player\n#EXTINF:-1 tvg-id=\"c1\" group-title=\"Sport\",Channel 1\nhttp://s/1\n";
    let second = "#EXTM3U\n#EXTINF:-1 group-title=\"News\",Only one\nhttp://s/9\n";
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.at(at("20261019000000")).set("playlist_url", list).answer("http://s/guide.xml", &big_guide(2, 8));
    // The server names a version, says that it still has it, sends it again unasked, and then has another.
    tv.answer_with("GET", list, versioned(first, &[("ETag", "\"v1\""), ("Last-Modified", "Mon, 19 Oct 2026 00:00:00 GMT")])).answer_with("GET", list, unchanged()).answer_with("GET", list, versioned(first, &[])).answer_with("GET", list, versioned(second, &[("ETag", "\"v2\"")]));
    let asked = |n: usize| -> (Option<String>, Option<String>) {
        let sent: Vec<HttpRequest> = tv.requests().into_iter().filter(|r| r.url == list).collect();
        (sent[n].headers.get("If-None-Match").cloned(), sent[n].headers.get("If-Modified-Since").cloned())
    };
    let whole = <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert_eq!(asked(0), (None, None));
    // What the kept channels give is what the playlist gave, with the guide its header names.
    assert_eq!(<Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap(), whole);
    assert_eq!(asked(1), (Some("\"v1\"".into()), Some("Mon, 19 Oct 2026 00:00:00 GMT".into())));
    assert_eq!(whole.iter().filter(|it| it.kind == ItemKind::Schedule).count(), 16);
    assert_eq!(whole[0].action.headers.get("User-Agent").map(String::as_str), Some("Player"));
    assert_eq!(tv.requests().iter().filter(|r| r.url == "http://s/guide.xml").count(), 2);

    // A group chosen meanwhile is read from the playlist itself, so the server is asked for all of it.
    tv.set("group", "Sport").answer_with("GET", "http://s/sport.m3u", versioned(first, &[]));
    tv.set("playlist_url", "http://s/sport.m3u");
    assert_eq!(channel_titles(&tv).unwrap(), ["Channel 1"]);
    assert!(tv.requests().iter().find(|r| r.url == "http://s/sport.m3u").unwrap().headers.is_empty());
    // That server named no version, so nothing is kept, and the first playlist is asked for whole.
    assert_eq!(tv.kept(PLAYLIST_KEY), None);
    tv.set("group", "").set("playlist_url", list);
    assert_eq!(channel_titles(&tv).unwrap(), ["Channel 0", "Channel 1"]);
    assert_eq!(asked(2), (None, None));
    // This time it named none either, so the next refresh asks for it whole again.
    assert_eq!(channel_titles(&tv).unwrap(), ["Only one"]);
    assert_eq!(asked(3), (None, None));
    // And that one has a version to ask after.
    channel_titles(&tv).unwrap();
    assert_eq!(asked(4), (Some("\"v2\"".into()), None));
}

/// The lists a guide read to be kept at `from` gives for `channels`.
fn kept_lists(xml: &str, channels: &[Channel], from: i64) -> Vec<KeptList> {
    let mut guide = Guide::new(channels, (from, from + 12 * HOUR + GUIDE_KEPT_FOR_MS), MOST_KEPT_PROGRAMMES);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    guide.into_lists(12 * HOUR).0
}

/// A guide in which each channel named has `count` programmes of `minutes` each, the first so
/// many minutes after the midnight the tests start at: (channel, first, minutes, count). The
/// programmes say when they stop only with `stops`, and are all about `about`.
fn guide_by(channels: &[(usize, i64, i64, usize)], stops: bool, about: &str) -> String {
    let stamp = |minute: i64| format!("202610{:02}{:02}{:02}00 +0000", 19 + minute / 1440, minute % 1440 / 60, minute % 60);
    let mut xml = String::from("<tv>\n");
    for &(channel, first, minutes, count) in channels {
        for n in 0..count as i64 {
            let start = first + n * minutes;
            let stop = if stops { format!(" stop=\"{}\"", stamp(start + minutes)) } else { String::new() };
            xml.push_str(&format!("<programme start=\"{}\"{stop} channel=\"c{channel}\"><title>P{n}: {about}</title><desc>{about}</desc></programme>\n", stamp(start)));
        }
    }
    xml + "</tv>\n"
}

/// A TV with a playlist of `channels` channels and a guide at http://s/guide.xml, at the
/// midnight the tests start at.
fn tv_with_guide(channels: usize) -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Iptv>();
    let m3u: String = (0..channels).map(|c| format!("#EXTINF:-1 tvg-id=\"c{c}\",Channel {c}\nhttp://s/{c}\n")).collect();
    tv.at(at("20261019000000")).set("playlist_url", "http://s/list.m3u").set("epg_url", "http://s/guide.xml").answer("http://s/list.m3u", &m3u);
    tv
}

/// A refresh's programmes on channel `c`, and whether the guide was asked for only if changed.
fn programmes_on(tv: &sdk::testing::Host, c: usize) -> (usize, bool) {
    let items = <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    let asked = tv.requests().into_iter().filter(|r| r.url.contains("guide")).last().unwrap();
    (items.iter().filter(|it| it.kind == ItemKind::Schedule && it.channel_id.as_deref() == Some(&format!("c{c}"))).count(), asked.headers.contains_key("If-None-Match"))
}

#[test]
fn a_list_that_was_cut_is_known_as_cut_however_many_programmes_are_left() {
    let midnight = at("20261019000000");
    // A day without stops: 149 channels with forty programmes and one with ninety.
    let mut day: Vec<(usize, i64, i64, usize)> = (0..149).map(|c| (c, 0, 36, 40)).collect();
    day.push((149, 0, 16, 90));
    let xml = guide_by(&day, false, "About it.");
    let channels: Vec<Channel> = (0..150).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let lists = kept_lists(&xml, &channels, midnight);
    assert_eq!(lists.iter().filter(|list| list.more).map(|list| list.channel).collect::<Vec<_>>(), [149]);
    // Eleven hours on its list has run out, and what is kept does not pass for the whole guide.
    let window = (midnight + 11 * HOUR, midnight + 23 * HOUR);
    assert!(!fitted(&lists, &channels, window, sdk::MAX_ITEMS - 150).1);
    // So the server is asked for all of it, and the channel has its programmes.
    let tv = tv_with_guide(150);
    tv.answer_with("GET", "http://s/guide.xml", versioned(&xml, &[("ETag", "v1")]));
    assert!(programmes_on(&tv, 149).0 > 0 && tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_some());
    tv.at(midnight + HOUR);
    assert_eq!(programmes_on(&tv, 149).1, true);
    tv.at(midnight + 11 * HOUR);
    let fresh = read(&xml, &channels, window, sdk::MAX_ITEMS - 150).iter().filter(|it| it.channel_id.as_deref() == Some("c149")).count();
    assert_eq!((programmes_on(&tv, 149), fresh > 0), ((fresh, false), true));
}

#[test]
fn a_guide_that_reading_further_ahead_would_change_is_read_for_the_window_alone() {
    let midnight = at("20261019000000");
    let alone = |tv: &sdk::testing::Host| tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_none() && tv.kept(GUIDE_KEY).is_some_and(|kept| String::from_utf8(kept).unwrap().contains(&format!("\"alone_until_ms\":{}", tv.context().now_ms + ALONE_FOR_MS)));
    // A channel the guide has under its own id from two in the afternoon, and under its name today.
    let named = "<tv><channel id=\"c0\"><display-name>Channel 0</display-name></channel><channel id=\"other\"><display-name>Channel 0</display-name></channel>\n";
    let today: String = (0..24).map(|h| format!("<programme start=\"20261019{h:02}0000 +0000\" stop=\"20261019{h:02}5900 +0000\" channel=\"other\"><title>Today {h}</title></programme>\n")).collect();
    let later = guide_by(&[(0, 14 * 60, 60, 10)], true, "Later.");
    let xml = format!("{named}{today}{}", later.trim_start_matches("<tv>\n"));
    let channels = [channel("c0", "Channel 0")];
    let window_alone = read(&xml, &channels, (midnight, midnight + 12 * HOUR), 100).len();
    assert_eq!(window_alone, 12);
    let tv = tv_with_guide(1);
    tv.answer_with("GET", "http://s/guide.xml", versioned(&xml, &[("ETag", "v1")]));
    assert_eq!(programmes_on(&tv, 0), (12, false));
    assert!(alone(&tv));
    // For a day it is read as it was before guides were kept.
    tv.at(midnight + HOUR);
    assert_eq!(programmes_on(&tv, 0), (12, false));
    drop(tv);

    // A long channel whose list was cut inside the window, where the window has room for all of it.
    let mut day: Vec<(usize, i64, i64, usize)> = (0..149).flat_map(|c| [(c, 0, 360, 2), (c, 720, 15, 46)]).collect();
    day.push((149, 0, 10, 144));
    let xml = guide_by(&day, true, "About it.");
    let tv = tv_with_guide(150);
    tv.answer_with("GET", "http://s/guide.xml", versioned(&xml, &[("ETag", "v1")]));
    assert_eq!(programmes_on(&tv, 149), (72, false));
    assert!(alone(&tv));
    drop(tv);

    // A guide whose programmes are more than the store should hold.
    let wordy = guide_by(&(0..150).map(|c| (c, 0, 30, 48)).collect::<Vec<_>>(), true, &"Очень длинное описание передачи. ".repeat(5));
    let tv = tv_with_guide(150);
    tv.answer_with("GET", "http://s/guide.xml", versioned(&wordy, &[("ETag", "v1")]));
    assert_eq!(programmes_on(&tv, 7), (13, false));
    assert!(alone(&tv));
    tv.at(midnight + HOUR);
    assert_eq!(programmes_on(&tv, 7), (13, false));
    // A day on, keeping it is tried once more, and the note of that day is gone.
    tv.at(midnight + 25 * HOUR);
    programmes_on(&tv, 7);
    assert!(!String::from_utf8(tv.kept(GUIDE_KEY).unwrap()).unwrap().contains(&format!("\"alone_until_ms\":{}", midnight + ALONE_FOR_MS)));
}

#[test]
fn a_namesake_in_the_guide_does_not_stop_it_being_kept_while_the_channel_has_its_own_programmes() {
    let midnight = at("20261019000000");
    // Three channels the guide has under their own ids, and another channel in it with the name of one of them.
    let named: String = (0..3).map(|c| format!("<channel id=\"c{c}\"><display-name>Channel {c}</display-name></channel>")).collect();
    let abroad: String = (0..48).map(|n| format!("<programme start=\"202610{:02}{:02}{:02}00 +0000\" channel=\"abroad\"><title>Abroad {n}</title></programme>\n", 19 + n / 48, n % 48 / 2, n % 2 * 30)).collect();
    let guide = |own: &[(usize, i64, i64, usize)]| format!("<tv>{named}<channel id=\"abroad\"><display-name>Channel 1</display-name></channel>\n{abroad}{}", guide_by(own, true, "Own.").trim_start_matches("<tv>\n"));
    let kept = |tv: &sdk::testing::Host| tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_some();
    // Its own programmes run all day, so however far ahead the guide is read they are the ones shown.
    let tv = tv_with_guide(3);
    tv.answer_with("GET", "http://s/guide.xml", versioned(&guide(&[(0, 0, 60, 24), (1, 0, 60, 24), (2, 0, 60, 24)]), &[("ETag", "v1")]));
    assert_eq!((programmes_on(&tv, 1), kept(&tv)), ((12, false), true));
    assert_eq!(programmes_on(tv.at(midnight + HOUR), 1), (12, true));
    drop(tv);
    // With half a day and more between its own, a guide read for those hours alone would show the namesake's.
    for own in [[(0, 0, 60, 24), (1, 0, 60, 2), (2, 0, 60, 24)], [(0, 0, 60, 24), (1, 13 * 60, 60, 11), (2, 0, 60, 24)], [(0, 0, 60, 24), (1, 0, 60, 5), (1, 18 * 60, 60, 6)]] {
        let tv = tv_with_guide(3);
        tv.answer_with("GET", "http://s/guide.xml", versioned(&guide(&own), &[("ETag", "v1")]));
        programmes_on(&tv, 1);
        assert!(!kept(&tv), "{own:?}");
        assert!(!programmes_on(tv.at(midnight + HOUR), 1).1);
    }
}

#[test]
fn a_guide_is_not_kept_where_two_programmes_start_together_and_the_longer_is_let_go() {
    let midnight = at("20261019000000");
    // A channel with no tvg-id that two channels of the guide are named as.
    let two = |first: (&str, &str), second: (&str, &str)| {
        let named = "<tv><channel id=\"a\"><display-name>Channel 0</display-name></channel><channel id=\"b\"><display-name>Channel 0</display-name></channel>\n";
        let programme = |(channel, stop): (&str, &str)| format!("<programme start=\"20261019000000 +0000\" stop=\"20261019{stop}00 +0000\" channel=\"{channel}\"><title>{channel}</title></programme>\n");
        format!("{named}{}{}<programme start=\"20261019060000 +0000\" stop=\"20261019070000 +0000\" channel=\"a\"><title>Later</title></programme></tv>", programme(first), programme(second))
    };
    let channels = [Channel { tvg_id: None, ..channel("channel-0", "Channel 0") }];
    let on_at_two = |xml: &str| read(xml, &channels, (midnight + 2 * HOUR, midnight + 14 * HOUR), 100).iter().map(|it| it.title.clone()).collect::<Vec<_>>();
    let kept = |xml: &str| {
        let mut guide = Guide::new(&channels, (midnight, midnight + 24 * HOUR), MOST_KEPT_PROGRAMMES);
        read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
        let (lists, same) = guide.into_lists(12 * HOUR);
        (same, fitted(&lists, &channels, (midnight + 2 * HOUR, midnight + 14 * HOUR), 100).0.iter().map(|it| it.title.clone()).collect::<Vec<_>>())
    };
    // The shorter is listed first and kept. At two it is over, and a guide read then shows the longer.
    let shorter_first = two(("a", "0100"), ("b", "0300"));
    assert_eq!(on_at_two(&shorter_first), ["b", "Later"]);
    assert_eq!(kept(&shorter_first), (false, vec!["Later".to_string()]));
    // The longer listed first is the one kept either way, and so is one of two that end together.
    for xml in [two(("b", "0300"), ("a", "0100")), two(("a", "0300"), ("b", "0300"))] {
        assert_eq!(kept(&xml), (true, on_at_two(&xml)));
    }
}

/// Whether a guide read a day ahead at midnight may be kept, with the titles it gives `later`
/// for the twelve hours from then, channel by channel, and those a guide read then gives.
fn kept_and_read_again(xml: &str, channels: &[Channel], later: i64) -> (bool, Vec<String>, Vec<String>) {
    let midnight = at("20261019000000");
    let window = (midnight + later, midnight + later + 12 * HOUR);
    let mut guide = Guide::new(channels, (midnight, midnight + 24 * HOUR), MOST_KEPT_PROGRAMMES);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    let (lists, same) = guide.into_lists(12 * HOUR);
    let titles = |items: Vec<Item>| items.into_iter().map(|it| format!("{}: {}", it.channel_name.unwrap(), it.title)).collect::<Vec<_>>();
    (same, titles(fitted(&lists, channels, window, 100).0), titles(read(xml, channels, window, 100)))
}

/// A programme of one hour on `channel` of the guide, `hour` hours after midnight.
fn hour_on(channel: &str, hour: usize) -> String {
    format!("<programme start=\"202610{:02}{:02}0000 +0000\" stop=\"202610{:02}{:02}0000 +0000\" channel=\"{channel}\"><title>{channel} {hour}</title></programme>\n", 19 + hour / 24, hour % 24, 19 + (hour + 1) / 24, (hour + 1) % 24)
}

#[test]
fn a_guide_is_not_kept_where_a_channel_would_borrow_programmes_in_some_hours_and_not_in_others() {
    // A channel written with no place follows the one from the place the guide names, while it has nothing of its own.
    let m3u = "#EXTINF:-1 tvg-id=\"plain\",Gold\nhttp://s/0\n#EXTINF:-1,[UK] Gold\nhttp://s/1\n";
    let followed = parse_m3u(m3u, None, 100).0;
    let guide = |own: &[usize]| {
        let uk: String = (0..24).map(|hour| hour_on("Gold.uk", hour)).collect();
        let own: String = own.iter().map(|hour| hour_on("plain", *hour)).collect();
        format!("<tv><channel id=\"Gold.uk\"><display-name>Gold</display-name></channel>\n{uk}{own}</tv>")
    };
    // With nothing of its own it borrows at every hour, and with its own all day it never does.
    for own in [vec![], (0..24).collect::<Vec<_>>()] {
        let (same, kept, again) = kept_and_read_again(&guide(&own), &followed, 2 * HOUR);
        assert!(same && kept == again && kept.iter().any(|title| title.starts_with("Gold: ")), "{own:?}: {kept:?}");
    }
    // With its own from two in the afternoon, a guide read at midnight for twelve hours has it borrow.
    let (same, kept, again) = kept_and_read_again(&guide(&(14..24).collect::<Vec<_>>()), &followed, 0);
    assert!(!same && kept != again && again.contains(&"Gold: Gold.uk 0".to_string()), "{kept:?} {again:?}");

    // An entry with no tvg-id written as an earlier one shows that one's programmes while it has none of its own.
    let m3u = "#EXTINF:-1 tvg-id=\"news\",News\nhttp://s/0\n#EXTINF:-1,News\nhttp://s/1\n";
    let repeated = parse_m3u(m3u, None, 100).0;
    let second = repeated[1].id.clone();
    let guide = |own: &[usize]| {
        let first: String = (0..24).map(|hour| hour_on("news", hour)).collect();
        let own: String = own.iter().map(|hour| hour_on(&second, *hour)).collect();
        format!("<tv>{first}{own}</tv>")
    };
    for own in [vec![], (0..24).collect::<Vec<_>>()] {
        let (same, kept, again) = kept_and_read_again(&guide(&own), &repeated, 2 * HOUR);
        assert!(same && kept == again && kept.len() == 24, "{own:?}: {kept:?}");
    }
    let (same, kept, again) = kept_and_read_again(&guide(&(14..24).collect::<Vec<_>>()), &repeated, 0);
    assert!(!same && kept != again && again.len() == 24, "{kept:?} {again:?}");
}

#[test]
fn a_later_programme_turned_away_marks_the_list_as_cut() {
    let midnight = at("20261019000000");
    // So many programmes that their number is settled while the last channel is being read:
    // its list then fills to that number, and its later programmes are not taken in at all.
    let mut day: Vec<(usize, i64, i64, usize)> = (0..149).map(|c| (c, 0, 17, 83)).collect();
    day.push((149, 0, 16, 90));
    let xml = guide_by(&day, true, "About it.");
    let channels: Vec<Channel> = (0..150).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let lists = kept_lists(&xml, &channels, midnight);
    let last = lists.iter().find(|list| list.channel == 149).unwrap();
    assert!(last.more && last.programmes.len() < 90, "{} programmes", last.programmes.len());
    // Once its list has run out, what is kept does not pass for the whole guide.
    assert!(!fitted(&lists, &channels, (midnight + 11 * HOUR, midnight + 23 * HOUR), sdk::MAX_ITEMS - 150).1);
}

#[test]
fn a_kept_guide_is_let_go_when_the_channels_leave_no_room_for_a_guide() {
    let tv = tv_with_guide(2);
    tv.answer_with("GET", "http://s/guide.xml", guide_named(2, "v1"));
    <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert!(tv.kept(GUIDE_KEY).is_some() && tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_some());
    drop(tv);
    let tv = tv_with_guide(sdk::MAX_ITEMS);
    let kept = KeptGuide { from: "other".into(), etag: Some("v1".into()), modified: None, read_ms: 0, until_ms: 0, matched_none: false, changed: 0, alone_until_ms: 0, parts: 1, sum: String::new() };
    tv.keep(GUIDE_KEY, serde_json::to_string(&kept).unwrap()).keep(&format!("{PROGRAMMES_KEY}_0"), "[]");
    <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert!(tv.kept(GUIDE_KEY).is_none() && tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_none());
    assert!(!tv.requests().iter().any(|r| r.url.contains("guide")));
}

/// The same run of numbers for the same seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % sides
    }

    fn one_in(&mut self, sides: u64) -> bool {
        self.roll(sides) == 0
    }

    fn of<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.roll(choices.len() as u64) as usize]
    }
}

/// A playlist and a guide for it made by chance from `seed`: channels with ids of their own
/// and without, written twice, sharing an id, with and without a place, and a guide that has
/// them under their ids, their names, a place or the name of a channel abroad, with and
/// without stops or with a stop on all but each channel's last programme, with hours left
/// empty and programmes that start together. One in twelve is
/// a long playlist with a plain guide of more programmes than are kept, so that lists are cut.
fn chanced(seed: u64) -> (Vec<Channel>, String, bool) {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let many = dice.one_in(12);
    let stations = if many { 100 + dice.roll(41) } else { 2 + dice.roll(10) } as usize;
    let (mut m3u, mut named) = (String::new(), Vec::new());
    let entry = |m3u: &mut String, id: Option<String>, name: String| {
        let id = id.map(|id| format!(" tvg-id=\"{id}\"")).unwrap_or_default();
        m3u.push_str(&format!("#EXTINF:-1{id},{name}\nhttp://s/{}\n", m3u.len()));
    };
    for k in 0..stations {
        let name = format!("Station {k}");
        let own = if dice.one_in(5) { format!("ID{k}") } else { format!("id{k}") };
        match if many { dice.roll(6) } else { dice.roll(10) } {
            0..=4 => {
                entry(&mut m3u, Some(format!("id{k}")), name.clone());
                named.push((own, name.clone()));
            }
            5 => {
                entry(&mut m3u, None, name.clone());
                named.push((format!("g.{k}"), name.clone()));
                if !many && dice.one_in(3) {
                    named.push((format!("h.{k}"), name.clone()));
                }
            }
            6 => {
                let plain = dice.one_in(2).then(|| format!("plain{k}"));
                entry(&mut m3u, plain.clone(), name.clone());
                entry(&mut m3u, None, format!("[UK] {name}"));
                named.push((format!("Station{k}.uk"), name.clone()));
                named.extend(plain.map(|id| (id, name.clone())));
            }
            7 => {
                entry(&mut m3u, Some(format!("id{k}")), name.clone());
                entry(&mut m3u, None, name.clone());
                named.push((own, name.clone()));
            }
            8 => {
                entry(&mut m3u, Some(format!("id{k}")), name.clone());
                entry(&mut m3u, Some(format!("id{k}")), format!("{name} HD"));
                named.push((own, name.clone()));
            }
            _ => {
                entry(&mut m3u, None, name.clone());
                entry(&mut m3u, None, name.clone());
                named.push((format!("g.{k}"), name.clone()));
            }
        }
        // A channel abroad with the same name.
        if !many && dice.one_in(4) {
            named.push((format!("Station{k}.us"), name));
        }
    }
    let channels = parse_m3u(&m3u, None, sdk::MAX_ITEMS).0;
    // An entry written twice may have programmes under its own id as well.
    for c in channels.iter().filter(|c| c.tvg_id.is_none()) {
        if !many && dice.one_in(6) {
            named.push((c.id.clone(), c.name.clone()));
        }
    }
    // Every programme with a stop, none with one, all but each channel's last, or as each channel has it.
    let (all, none, but_last) = (0, 1, 2);
    let stops = if many { dice.of(&[Some(all), Some(none), Some(but_last)]) } else { dice.of(&[Some(all), Some(all), Some(none), Some(but_last), Some(but_last), None]) };
    let stamp = |minute: i64| format!("202610{:02}{:02}{:02}00 +0000", 19 + minute.div_euclid(1440), minute.rem_euclid(1440) / 60, minute.rem_euclid(60));
    let mut programmes: Vec<(i64, String)> = Vec::new();
    let mut all_stop = true;
    for (id, _) in &named {
        let stop = stops.unwrap_or_else(|| dice.of(&[all, none, but_last]));
        all_stop &= stop == all;
        let mut own: Vec<(i64, i64, u64)> = Vec::new();
        let minutes = if many { dice.of(&[10, 15, 30, 30]) } else { dice.of(&[10, 15, 30, 45, 60, 120, 180]) };
        let mut start = if many { dice.of(&[-45, 0, 0, 30]) } else { dice.of(&[-180, -45, 0, 0, 0, 0, 30, 14 * 60, 20 * 60]) };
        let count = if many { dice.of(&[48, 60, 100, 144]) } else { dice.of(&[0, 2, 5, 20, 48, 100]) };
        // Half a day and more with nothing on, part of the way through.
        let hole = (!many && dice.one_in(6)).then(|| dice.roll(count.max(1)));
        for n in 0..count {
            if start >= 34 * 60 {
                break;
            }
            let length = if !many && dice.one_in(40) { minutes / 2 } else { minutes };
            own.push((start, length, n));
            // Now and then the next one starts with this one.
            if many || !dice.one_in(40) {
                start += minutes;
            }
            if hole == Some(n) {
                start += 13 * 60;
            }
        }
        for (at, &(start, length, n)) in own.iter().enumerate() {
            let ends = if stop == all || (stop == but_last && at + 1 < own.len()) { format!(" stop=\"{}\"", stamp(start + length)) } else { String::new() };
            programmes.push((start, format!("<programme start=\"{}\"{ends} channel=\"{id}\"><title>{id} {n}</title></programme>\n", stamp(start))));
        }
    }
    if dice.one_in(4) {
        programmes.sort_by_key(|(start, _)| *start);
    }
    let mut xml = String::from("<tv>\n");
    if !dice.one_in(6) {
        named.iter().for_each(|(id, name)| xml.push_str(&format!("<channel id=\"{id}\"><display-name>{name}</display-name></channel>\n")));
    }
    programmes.iter().for_each(|(_, line)| xml.push_str(line));
    (channels, xml + "</tv>\n", all_stop)
}

/// The channels for which a guide made from `seed`, read a day ahead at midnight and kept,
/// shows something else at some later moment than the guide read again then, and whether the
/// guide could be kept at all. Where every programme has a stop the whole schedule is
/// compared, and otherwise what is on now and the two programmes after it, since only a
/// guide read further ahead knows when a channel's last programme in the window ends.
fn kept_differs(seed: u64) -> (bool, Vec<String>) {
    let midnight = at("20261019000000");
    let (channels, xml, all_stop) = chanced(seed);
    let mut guide = Guide::new(&channels, (midnight, midnight + 12 * HOUR + GUIDE_KEPT_FOR_MS), MOST_KEPT_PROGRAMMES);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    let (lists, same) = guide.into_lists(12 * HOUR);
    if !same {
        return (false, Vec::new());
    }
    let budget = sdk::MAX_ITEMS - channels.len();
    let shown = |items: &[Item], channel: &Channel| -> Vec<(i64, i64, String)> {
        let of_it = items.iter().filter(|it| it.channel_id.as_deref() == Some(channel.id.as_str()));
        of_it.map(|it| (it.start_ms.unwrap(), it.end_ms.unwrap(), it.title.clone())).take(if all_stop { usize::MAX } else { 3 }).collect()
    };
    let mut differs = Vec::new();
    for later in [0, HOUR, 3 * HOUR + 10 * 60_000, 5 * HOUR + HOUR / 2, 8 * HOUR, 12 * HOUR - 60_000] {
        let window = (midnight + later, midnight + later + 12 * HOUR);
        let (kept, whole) = fitted(&lists, &channels, window, budget);
        if !whole {
            continue;
        }
        let again = read(&xml, &channels, window, budget);
        for channel in &channels {
            let (kept, again) = (shown(&kept, channel), shown(&again, channel));
            // The end of the last programme read is all a kept guide may know more of.
            let one_more = !all_stop && kept.len() == again.len() + 1 && kept.starts_with(&again);
            if kept != again && !one_more {
                differs.push(format!("seed {seed}, {} ({}) at {} minutes: kept {kept:?}, read again {again:?}", channel.name, channel.id, later / 60_000));
            }
        }
    }
    (true, differs)
}

#[test]
fn guides_made_by_chance_show_the_same_kept_as_read_again() {
    // A seed named in a failure can be run alone with `kept_differs(seed)`.
    let (mut kept, mut differs) = (0, Vec::new());
    for seed in 0..240 {
        let (was_kept, differing) = kept_differs(seed);
        kept += usize::from(was_kept);
        differs.extend(differing);
    }
    assert!(differs.is_empty(), "{} channels differ, the first of them:\n{}", differs.len(), differs[..differs.len().min(8)].join("\n"));
    // Most guides can be kept, so the comparison is of something.
    assert!(kept > 100, "{kept} of 240 guides could be kept");
}

#[test]
fn a_guide_is_not_kept_where_a_programme_with_a_stop_comes_after_one_without() {
    let midnight = at("20261019000000");
    // A channel with no tvg-id that two channels of the guide are named as: one gives no stops, the other does.
    let named = "<tv><channel id=\"a\"><display-name>Channel 0</display-name></channel><channel id=\"b\"><display-name>Channel 0</display-name></channel>\n";
    let open = |hour: usize| format!("<programme start=\"20261019{hour:02}0000 +0000\" channel=\"a\"><title>a {hour}</title></programme>\n");
    let xml = format!("{named}{}{}<programme start=\"20261019003000 +0000\" stop=\"20261019010000 +0000\" channel=\"b\"><title>b</title></programme>\n</tv>", open(0), [open(13), open(15)].concat());
    let channels = [Channel { tvg_id: None, ..channel("channel-0", "Channel 0") }];
    // Read at midnight, the first programme ends where the half hour with a stop begins.
    let mut guide = Guide::new(&channels, (midnight, midnight + 24 * HOUR), MOST_KEPT_PROGRAMMES);
    read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
    let (lists, same) = guide.into_lists(12 * HOUR);
    let at_two = (midnight + 2 * HOUR, midnight + 14 * HOUR);
    let titles = |items: Vec<Item>| items.into_iter().map(|it| it.title).collect::<Vec<_>>();
    assert_eq!(titles(fitted(&lists, &channels, at_two, 100).0), ["a 13"]);
    // Read at two, that half hour is over and is not read, so the first programme runs until one.
    assert_eq!(titles(read(&xml, &channels, at_two, 100)), ["a 0"]);
    assert!(!same);
    // All with stops or all without, there is nothing of the kind.
    for xml in [xml.replace(" stop=\"20261019010000 +0000\"", ""), xml.replace("+0000\" channel=\"a\"", "+0000\" stop=\"20261019235900 +0000\" channel=\"a\"")] {
        let mut guide = Guide::new(&channels, (midnight, midnight + 24 * HOUR), MOST_KEPT_PROGRAMMES);
        read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
        assert!(guide.into_lists(12 * HOUR).1, "{xml}");
    }
}

#[test]
fn a_guide_whose_last_programmes_have_no_stop_is_kept() {
    let midnight = at("20261019000000");
    // A day of hours on two channels, each with a stop but the channel's last, which has none to give.
    let day = |channel: &str| (0..20).map(|hour| hour_on(channel, hour)).collect::<String>() + &format!("<programme start=\"20261019200000 +0000\" channel=\"{channel}\"><title>{channel} last</title></programme>\n");
    let xml = format!("<tv>\n{}{}</tv>\n", day("c0"), day("c1"));
    let channels = [channel("c0", "Channel 0"), channel("c1", "Channel 1")];
    for later in [0, 2 * HOUR, 9 * HOUR + HOUR / 2, 12 * HOUR - 60_000] {
        let (same, kept, again) = kept_and_read_again(&xml, &channels, later);
        assert!(same && kept == again && !kept.is_empty(), "{later}: {kept:?} {again:?}");
        // The last one has no known end, so neither shows it.
        assert!(!kept.iter().any(|title| title.ends_with("last")), "{kept:?}");
    }
    // So the server is only asked whether such a guide has changed.
    let tv = tv_with_guide(2);
    tv.answer_with("GET", "http://s/guide.xml", versioned(&xml, &[("ETag", "v1")]));
    assert_eq!((programmes_on(&tv, 1), tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_some()), ((12, false), true));
    assert_eq!(programmes_on(tv.at(midnight + 9 * HOUR), 1), (11, true));
}

#[test]
fn a_guide_is_not_kept_where_a_programme_with_no_stop_is_let_go_for_one_with_a_stop() {
    // A channel with no tvg-id that two channels of the guide are named as: a gives stops, b gives none.
    let channels = [Channel { tvg_id: None, ..channel("channel-0", "Channel 0") }];
    let named = "<tv><channel id=\"a\"><display-name>Channel 0</display-name></channel><channel id=\"b\"><display-name>Channel 0</display-name></channel>\n";
    let ten_minutes = |channel: &str, start: &str, stop: &str| format!("<programme start=\"20261019{start}00 +0000\" stop=\"20261019{stop}00 +0000\" channel=\"{channel}\"><title>{channel} {start}</title></programme>\n");
    let open = |channel: &str, day: u32, start: &str| format!("<programme start=\"202610{day}{start}00 +0000\" channel=\"{channel}\"><title>{channel} {start}</title></programme>\n");
    let on = |title: &str| vec![format!("Channel 0: {title}")];
    // Both start at midnight, and the one with no stop is turned away for the ten minutes listed
    // before it. Read at one, those ten minutes are over and it is on until two.
    let turned_away = format!("{named}{}{}{}{}</tv>", ten_minutes("a", "0000", "0010"), open("b", 19, "0000"), open("b", 19, "0200"), open("b", 19, "0400"));
    let (same, kept, again) = kept_and_read_again(&turned_away, &channels, HOUR);
    assert_eq!((same, kept, again), (false, on("b 0200"), [on("b 0000"), on("b 0200")].concat()));
    // One from before midnight is dropped for ten minutes that start at midnight. Read at half
    // past five, it runs until one in the afternoon.
    let dropped = format!("{named}{}{}{}{}</tv>", open("b", 18, "2315"), ten_minutes("a", "0000", "0010"), open("b", 19, "1300"), open("b", 19, "1500"));
    let (same, kept, again) = kept_and_read_again(&dropped, &channels, 5 * HOUR + HOUR / 2);
    assert_eq!((same, kept, again), (false, on("b 1300"), [on("b 2315"), on("b 1300")].concat()));
    // Two start together at one, and the one with no stop is listed first and kept. Read at half
    // past two, the next has taken its place and the two hours with a stop are still on.
    let together = format!("{named}{}{}{}{}</tv>", open("b", 19, "0100"), ten_minutes("a", "0100", "0300"), open("b", 19, "0200"), open("b", 19, "0500"));
    let (same, kept, again) = kept_and_read_again(&together, &channels, 2 * HOUR + HOUR / 2);
    assert_eq!((same, kept, again), (false, on("b 0200"), [on("a 0100"), on("b 0200")].concat()));
}

#[test]
fn a_guide_that_changes_at_every_asking_is_no_longer_kept() {
    let midnight = at("20261019000000");
    let tv = tv_with_guide(2);
    // The server has another version each hour, four times, and then keeps to one.
    for version in ["v1", "v2", "v3", "v4", "v5"] {
        tv.answer_with("GET", "http://s/guide.xml", guide_named(2, version));
    }
    let asked: Vec<bool> = (0..6).map(|hour| programmes_on(tv.at(midnight + hour * HOUR), 0).1).collect();
    // It is asked about three times, and after the third change read for the window alone.
    assert_eq!(asked, [false, true, true, true, false, false]);
    assert!(tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_none() && tv.kept(GUIDE_KEY).is_some());
    drop(tv);

    // One that has changed and then not is counted from nothing again.
    let tv = tv_with_guide(2);
    for answer in [guide_named(2, "v1"), guide_named(2, "v2"), guide_named(2, "v3"), unchanged(), guide_named(2, "v4"), guide_named(2, "v5"), unchanged()] {
        tv.answer_with("GET", "http://s/guide.xml", answer);
    }
    let asked: Vec<bool> = (0..7).map(|hour| programmes_on(tv.at(midnight + hour * HOUR), 0).1).collect();
    assert_eq!(asked, [false, true, true, true, true, true, true]);
    assert!(tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_some());
}

#[test]
fn a_kept_guide_outlives_stream_addresses_that_change_at_every_asking() {
    let midnight = at("20261019000000");
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.at(midnight).set("playlist_url", "http://s/list.m3u").set("epg_url", "http://s/guide.xml");
    // The provider writes a new key into each stream's address every time, and one day renames a channel.
    let m3u = |key: usize, name: &str| format!("#EXTINF:-1 tvg-id=\"c0\",{name}\nhttp://s/0?key={key}\n#EXTINF:-1 tvg-id=\"c1\",Channel 1\nhttp://s/1?key={key}\n");
    for (key, name) in [(1, "Channel 0"), (2, "Channel 0"), (3, "Channel 0"), (4, "Channel Zero"), (5, "Channel Zero")] {
        tv.answer("http://s/list.m3u", &m3u(key, name));
    }
    tv.answer_with("GET", "http://s/guide.xml", guide_named(2, "v1"));
    let asked: Vec<bool> = (0..5).map(|hour| programmes_on(tv.at(midnight + hour * HOUR), 0).1).collect();
    assert_eq!(asked, [false, true, true, false, true]);
    // The streams are the ones the playlist names now.
    let items = <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert_eq!(items[0].action.play.as_deref(), Some("http://s/0?key=5"));
}

#[test]
fn a_kept_guide_goes_with_the_address_it_was_read_from() {
    let midnight = at("20261019000000");
    let tv = tv_with_guide(2);
    tv.answer_with("GET", "http://s/guide.xml", guide_named(2, "v1")).answer_with("GET", "http://s/guide2.xml", guide_named(1, "v1"));
    assert_eq!(programmes_on(&tv, 1), (24, false));
    // Another address is another guide, whatever version its server calls it.
    tv.at(midnight + HOUR).set("epg_url", "http://s/guide2.xml");
    assert_eq!(programmes_on(&tv, 1), (0, false));
    assert_eq!(programmes_on(tv.at(midnight + 2 * HOUR), 0), (24, true));
    // With no guide address, what was kept is let go.
    tv.set("epg_url", "");
    <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert!(tv.kept(GUIDE_KEY).is_none() && tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_none());
}

#[test]
fn a_kept_guide_shows_what_reading_it_again_would() {
    let midnight = at("20261019000000");
    let ids = |items: &[Item]| items.iter().map(|it| it.id.clone()).collect::<Vec<_>>();
    // A day of half hours on fifty channels is kept whole, and on a hundred and fifty it is cut.
    for (count, cut) in [(50, false), (150, true)] {
        let channels: Vec<Channel> = (0..count).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
        let xml = big_guide(count, 48);
        let lists = kept_lists(&xml, &channels, midnight);
        assert_eq!(lists.iter().any(|list| list.more), cut);
        for later in [0, HOUR, 5 * HOUR + HOUR / 2, 12 * HOUR - 60_000] {
            let window = (midnight + later, midnight + later + 12 * HOUR);
            for budget in [count / 2, 3 * count, sdk::MAX_ITEMS - count] {
                let (schedule, whole) = fitted(&lists, &channels, window, budget);
                assert!(whole, "{count} channels, {later} later, {budget} places");
                assert_eq!(ids(&schedule), ids(&read(&xml, &channels, window, budget)), "{count} channels, {later} later, {budget} places");
            }
        }
        // Past what was read for, a channel whose list was cut cannot be answered for.
        let (schedule, whole) = fitted(&lists, &channels, (midnight + 11 * HOUR, midnight + 23 * HOUR), 100 * count);
        assert_eq!((whole, schedule.len() < read(&xml, &channels, (midnight + 11 * HOUR, midnight + 23 * HOUR), 100 * count).len()), (!cut, cut));
    }
    // A programme with no stop ends where the next begins, kept or read again.
    let channels: Vec<Channel> = (0..3).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let xml = guide_without_stops(0..3, true);
    let lists = kept_lists(&xml, &channels, midnight);
    let (schedule, whole) = fitted(&lists, &channels, (midnight + HOUR, midnight + 13 * HOUR), 100);
    let again = read(&xml, &channels, (midnight + HOUR, midnight + 13 * HOUR), 100);
    assert!(whole && !again.is_empty());
    assert!(again.iter().all(|it| schedule.contains(it)), "{:?}", ids(&again));
}

/// A guide of `channels` channels as its server sends it, under the name `etag` for this version of it.
fn guide_named(channels: usize, etag: &str) -> sdk::HttpResponse {
    versioned(&big_guide(channels, 40), &[("ETag", etag)])
}

#[test]
fn a_guide_that_has_not_changed_is_not_downloaded_again() {
    let (list, guide) = ("http://s/list.m3u", "http://s/guide.xml");
    let m3u = "#EXTINF:-1 tvg-id=\"c0\",Channel 0\nhttp://s/0\n#EXTINF:-1 tvg-id=\"c1\",Channel 1\nhttp://s/1\n";
    let midnight = at("20261019000000");
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.at(midnight).set("playlist_url", list).set("epg_url", guide).answer(list, m3u);
    // The server names a version, says twice that it still has it, sends it whole when asked
    // to, and then has another.
    tv.answer_with("GET", guide, guide_named(2, "\"v1\"")).answer_with("GET", guide, unchanged()).answer_with("GET", guide, unchanged()).answer_with("GET", guide, guide_named(2, "\"v1\"")).answer_with("GET", guide, guide_named(1, "\"v2\"")).answer_with("GET", guide, unchanged());
    let asked = || -> Vec<Option<String>> { tv.requests().into_iter().filter(|r| r.url == guide).map(|r| r.headers.get("If-None-Match").cloned()).collect() };
    let programmes = |tv: &sdk::testing::Host| -> Vec<(String, i64)> {
        let items = <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
        items.into_iter().filter(|it| it.kind == ItemKind::Schedule).map(|it| (it.channel_id.unwrap(), it.start_ms.unwrap())).collect()
    };
    let half_hours = |from: i64, count: i64| -> Vec<(String, i64)> { ["c0", "c1"].iter().flat_map(|c| (0..count).map(move |n| (c.to_string(), from + n * HOUR / 2))).collect() };
    // Read whole, it shows the twelve hours ahead.
    assert_eq!(programmes(&tv), half_hours(midnight, 24));
    assert_eq!(asked(), [None]);
    // An hour on the server is asked only whether it has changed, and the hour that has
    // passed is gone and the next one there, as in a guide read again.
    tv.at(midnight + HOUR);
    assert_eq!(programmes(&tv), half_hours(midnight + HOUR, 24));
    assert_eq!(asked(), [None, Some("\"v1\"".into())]);
    assert!(tv.logs().iter().any(|line| line == "info: the guide has not changed, so the programmes read before are shown"), "{:?}", tv.logs());
    // The guide ends at eight in the evening, and what is kept knows that too.
    tv.at(midnight + 11 * HOUR);
    assert_eq!(programmes(&tv), half_hours(midnight + 11 * HOUR, 18));
    // After half a day the server is believed no longer, and the guide is asked for whole.
    tv.at(midnight + 12 * HOUR);
    assert_eq!(programmes(&tv), half_hours(midnight + 12 * HOUR, 16));
    assert_eq!(asked(), [None, Some("\"v1\"".into()), Some("\"v1\"".into()), None]);
    // Another version is read in place of the one asked about, and asked about in its turn.
    tv.at(midnight + 13 * HOUR);
    assert_eq!(programmes(&tv), (0..14).map(|n| ("c0".to_string(), midnight + 13 * HOUR + n * HOUR / 2)).collect::<Vec<_>>());
    tv.at(midnight + 14 * HOUR);
    assert_eq!(programmes(&tv).len(), 12);
    assert_eq!(asked()[4..], [Some("\"v1\"".into()), Some("\"v2\"".into())]);
}

#[test]
fn a_guide_is_asked_for_whole_where_what_was_kept_may_not_be_all_of_it() {
    let (list, guide) = ("http://s/list.m3u", "http://s/guide.xml");
    let m3u = |channels: usize| -> String { (0..channels).map(|c| format!("#EXTINF:-1 tvg-id=\"c{c}\",Channel {c}\nhttp://s/{c}\n")).collect() };
    let midnight = at("20261019000000");
    let asked_whether_changed = |tv: &sdk::testing::Host| tv.requests().iter().filter(|r| r.url == guide).last().unwrap().headers.contains_key("If-None-Match");
    let refresh = |tv: &sdk::testing::Host| <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    let serve = |channels: usize, answers: Vec<sdk::HttpResponse>| {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.at(midnight).set("playlist_url", list).set("epg_url", guide).answer(list, &m3u(channels));
        for answer in answers {
            tv.answer_with("GET", guide, answer);
        }
        refresh(&tv);
        tv.at(midnight + HOUR);
        tv
    };
    // A server that names no version is asked for the whole guide each time, and nothing is kept.
    let tv = serve(2, vec![versioned(&big_guide(2, 40), &[])]);
    refresh(&tv);
    assert!(!asked_whether_changed(&tv) && tv.kept(GUIDE_KEY).is_none());
    drop(tv);
    // So is one whose playlist has more channels than a guide is kept for.
    let tv = serve(MOST_KEPT_CHANNELS + 1, vec![guide_named(3, "v1")]);
    refresh(&tv);
    assert!(!asked_whether_changed(&tv) && tv.kept(GUIDE_KEY).is_none());
    drop(tv);
    // A playlist that has changed has another guide to show.
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.at(midnight).set("playlist_url", list).set("epg_url", guide).answer(list, &m3u(2)).answer(list, &m3u(3)).answer_with("GET", guide, guide_named(3, "v1"));
    assert_eq!(refresh(&tv).iter().filter(|it| it.kind == ItemKind::Schedule).count(), 48);
    assert!(tv.kept(GUIDE_KEY).is_some());
    tv.at(midnight + HOUR);
    assert_eq!(refresh(&tv).iter().filter(|it| it.kind == ItemKind::Schedule).count(), 72);
    assert!(!asked_whether_changed(&tv));
    drop(tv);
    // A guide that stops at a fault shows what came before it and is not kept.
    let broken = format!("{}<programme start=\"2026", big_guide(2, 40).trim_end_matches("</tv>\n"));
    let tv = serve(2, vec![versioned(&broken, &[("ETag", "v1")])]);
    assert_eq!(refresh(&tv).iter().filter(|it| it.kind == ItemKind::Schedule).count(), 48);
    assert!(!asked_whether_changed(&tv) && tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_none());
    drop(tv);
    // A server that sends the version asked about whole all the same has its guide shown from what is kept.
    let tv = serve(2, vec![guide_named(2, "v1")]);
    let kept = tv.kept(&format!("{PROGRAMMES_KEY}_0"));
    assert_eq!(refresh(&tv).iter().filter(|it| it.kind == ItemKind::Schedule).count(), 48);
    assert!(asked_whether_changed(&tv) && tv.kept(&format!("{PROGRAMMES_KEY}_0")) == kept);
    assert!(tv.logs().iter().any(|line| line == "info: the guide has not changed, so the programmes read before are shown"));
    drop(tv);
    // A guide kept and then served without a version is let go, with its programmes.
    let tv = serve(2, vec![guide_named(2, "v1"), versioned(&big_guide(2, 40), &[])]);
    tv.at(midnight + 13 * HOUR);
    refresh(&tv);
    assert!(tv.kept(GUIDE_KEY).is_none() && tv.kept(&format!("{PROGRAMMES_KEY}_0")).is_none());
}

/// A TV whose playlist names a version, read once, and whose server then says each time that
/// nothing has changed.
fn read_once(m3u: &str) -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.at(at("20261019000000")).set("playlist_url", "http://s/list.m3u");
    tv.answer_with("GET", "http://s/list.m3u", versioned(m3u, &[("ETag", "v1")])).answer_with("GET", "http://s/list.m3u", unchanged());
    channel_titles(&tv).unwrap();
    tv
}

/// Whether the last request asked only if the playlist had changed.
fn asked_whether_changed(tv: &sdk::testing::Host) -> bool {
    tv.requests().last().unwrap().headers.contains_key("If-None-Match")
}

#[test]
fn each_thing_the_kept_channels_were_read_with_has_them_read_afresh() {
    let m3u = "#EXTINF:-1 group-title=\"News\",One\nhttp://s/1\n#EXTINF:-1 group-title=\"Sport\",\nhttp://s/2\n";
    // With nothing changed the server is only asked whether the playlist has.
    let tv = read_once(m3u);
    assert_eq!(channel_titles(&tv).unwrap(), ["One", "Channel 2"]);
    assert!(asked_whether_changed(&tv));
    drop(tv);

    // A group chosen for the same address needs the playlist itself, which the stand-in has no more to give.
    let tv = read_once(m3u);
    tv.set("group", "Sport");
    assert!(channel_titles(&tv).unwrap_err().contains("answered with error 304"));
    assert!(!asked_whether_changed(&tv));
    drop(tv);

    // So does another language, in which a channel with no name is called otherwise.
    let tv = read_once(m3u);
    let shipped = [<Iptv as sdk::Plugin>::locales()];
    assert!(sdk::words::in_language("de", &shipped, || channel_titles(&tv)).unwrap_err().contains("304"));
    assert!(!asked_whether_changed(&tv));
    drop(tv);

    // Channels that are not the ones written with the rest count for nothing, though as long.
    let tv = read_once(m3u);
    let part = tv.kept(&format!("{CHANNELS_KEY}_0")).unwrap();
    tv.keep(&format!("{CHANNELS_KEY}_0"), String::from_utf8(part).unwrap().replace("One", "Two"));
    assert!(channel_titles(&tv).is_err());
    assert!(!asked_whether_changed(&tv));
}

#[test]
fn a_kept_playlist_keeps_how_many_channels_it_had() {
    let m3u: String = (0..2_001).map(|c| format!("#EXTINF:-1,Channel {c}\nhttp://s/{c}\n")).collect();
    let tv = read_once(&m3u);
    let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    let said = note().unwrap();
    assert!(said.starts_with("The playlist has 2001 channels and the TV shows the first 2000."), "{said}");
    host::kv_delete(sdk::NOTE_KEY);
    assert_eq!(channel_titles(&tv).unwrap().len(), 2_000);
    assert!(asked_whether_changed(&tv));
    assert_eq!(note(), Some(said));
}

#[test]
fn a_server_is_not_believed_for_more_than_a_day_that_nothing_has_changed() {
    let first = "#EXTINF:-1,One\nhttp://s/1\n";
    let second = "#EXTINF:-1,Two\nhttp://s/2\n";
    let tv = sdk::testing::Host::of::<Iptv>();
    let start = at("20261019000000");
    // The server keeps saying that nothing has changed, and when asked for the whole has another playlist.
    tv.at(start).set("playlist_url", "http://s/list.m3u");
    tv.answer_with("GET", "http://s/list.m3u", versioned(first, &[("ETag", "v1")])).answer_with("GET", "http://s/list.m3u", unchanged()).answer_with("GET", "http://s/list.m3u", unchanged()).answer_with("GET", "http://s/list.m3u", versioned(second, &[("ETag", "v1")]));
    assert_eq!(channel_titles(&tv).unwrap(), ["One"]);
    tv.at(start + HOUR);
    assert_eq!(channel_titles(&tv).unwrap(), ["One"]);
    tv.at(start + 23 * HOUR);
    assert_eq!(channel_titles(&tv).unwrap(), ["One"]);
    assert!(asked_whether_changed(&tv));
    tv.at(start + 24 * HOUR);
    assert_eq!(channel_titles(&tv).unwrap(), ["Two"]);
    assert!(!asked_whether_changed(&tv));
    // The day starts again at the whole read.
    let kept: KeptPlaylist = serde_json::from_slice(&tv.kept(PLAYLIST_KEY).unwrap()).unwrap();
    assert_eq!(kept.read_ms, start + 24 * HOUR);
    tv.at(start + 25 * HOUR);
    channel_titles(&tv).unwrap();
    assert!(asked_whether_changed(&tv));
}

#[test]
fn kept_channels_are_used_only_when_all_of_them_are_there() {
    let list = "http://s/list.m3u";
    let m3u: String = (0..1_500).map(|c| format!("#EXTINF:-1 tvg-id=\"c{c}\" tvg-logo=\"https://logos.example/a/long/path/to/the/logo/of/channel/{c}.png\" group-title=\"Some group\",Channel {c} é\nhttp://provider.example:8080/live/user/password/{c}.ts?token=0123456789abcdef0123456789abcdef\n")).collect();
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.set("playlist_url", list).answer_with("GET", list, versioned(&m3u, &[("etag", "v1")])).answer_with("GET", list, unchanged()).answer_with("GET", list, versioned(&m3u, &[("etag", "v1")])).answer_with("GET", list, unchanged());
    let whole = <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    let kept: KeptPlaylist = serde_json::from_slice(&tv.kept(PLAYLIST_KEY).unwrap()).unwrap();
    assert!(kept.parts > 1 && kept.total == 1_500, "{}", kept.parts);
    assert_eq!(<Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap(), whole);
    // With a part gone the playlist is asked for whole, and kept again.
    host::kv_delete(&format!("{CHANNELS_KEY}_1"));
    assert_eq!(<Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap(), whole);
    let sent = tv.requests();
    assert_eq!(sent.iter().map(|r| r.headers.contains_key("If-None-Match")).collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(<Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap(), whole);

    // A playlist with more channels than the store should hold is not kept.
    let long: String = (0..2_000).map(|c| format!("#EXTINF:-1 tvg-logo=\"https://logos.example/{}/{c}.png\",Channel {c}\nhttp://provider.example/{}/{c}.ts\n", "l".repeat(500), "s".repeat(500))).collect();
    tv.set("playlist_url", "http://s/long.m3u").answer_with("GET", "http://s/long.m3u", versioned(&long, &[("etag", "v1")]));
    assert_eq!(<Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap().len(), 2_000);
    assert_eq!((tv.kept(PLAYLIST_KEY), tv.kept(&format!("{CHANNELS_KEY}_0"))), (None, None));
    <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert!(tv.requests().last().unwrap().headers.is_empty());
}

#[test]
fn a_group_is_found_by_part_of_its_name_and_one_that_is_not_there_names_the_largest() {
    let m3u = "#EXTINF:-1 group-title=\"UK | Sports HD\",Sport One\nhttp://s/1\n#EXTINF:-1 group-title=\"UK | Sports HD\",Sport Two\nhttp://s/2\n#EXTINF:-1 group-title=\"UK | News\",News\nhttp://s/3\n#EXTINF:-1 group-title=\"Sports extra\",Extra\nhttp://s/4\n#EXTINF:-1 group-title=\"UK | News\",News two\nhttp://s/5\n#EXTINF:-1 group-title=\" News\",Only news\nhttp://s/6\n";
    let refreshed = |group: &str| {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", "http://s/list.m3u").set("group", group).answer("http://s/list.m3u", m3u);
        <Iptv as sdk::Plugin>::refresh(&tv.context()).map(|items| items.into_iter().map(|it| it.title).collect::<Vec<_>>())
    };
    // The whole name still wins, and part of one finds the largest group that holds it.
    assert_eq!(refreshed("uk | news").unwrap(), ["News", "News two"]);
    assert_eq!(refreshed(" sports ").unwrap(), ["Sport One", "Sport Two"]);
    // Spaces around a name, typed or in the playlist, do not send it to a larger group that holds it.
    assert_eq!(refreshed(" News ").unwrap(), ["Only news"]);
    assert_eq!(
        refreshed("Films").unwrap_err(),
        "The playlist has no channels in the group \"Films\". Check the group's name in the plugin's settings. The playlist's groups with the most channels are: UK | News, UK | Sports HD, News, Sports extra."
    );
}

#[test]
fn the_note_goes_once_the_guide_fits() {
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.keep(sdk::NOTE_KEY, "So many channels").set("playlist_url", "http://s/list.m3u").answer("http://s/list.m3u", "#EXTINF:-1,One\nhttp://s/1\n");
    <Iptv as sdk::Plugin>::refresh(&tv.context()).unwrap();
    assert_eq!(tv.kept(sdk::NOTE_KEY), None);
}

#[test]
fn gzipped_guides_are_read_as_they_unpack() {
    let channels: Vec<Channel> = (0..5).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let xml = big_guide(5, 40);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(xml.as_bytes()).unwrap();
    let gz = gz.finish().unwrap();
    let window = (at("20261019000000"), at("20261019235900"));
    let mut guide = Guide::new(&channels, window, 1000);
    read_guide(&gz, &mut guide, MAX_GUIDE_BYTES).unwrap();
    assert_eq!(guide.into_items().len(), 200);

    let mut capped = Guide::new(&channels, window, 1000);
    let err = read_guide(&gz, &mut capped, xml.len() / 2).unwrap_err();
    assert!(err.contains("unpacks to more than"), "{err}");
    let kept = capped.into_items().len();
    assert!(kept > 50 && kept < 200, "{kept}");

    let mut broken = Guide::new(&channels, window, 1000);
    assert!(read_guide(&gz[..gz.len() / 2], &mut broken, MAX_GUIDE_BYTES).is_err());
    assert!(!broken.into_items().is_empty());
}

#[test]
fn reading_stops_at_the_deadline_with_what_came_before() {
    let channels: Vec<Channel> = (0..50).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
    let mut guide = Guide::new(&channels, (at("20261019000000"), at("20261019235900")), 500);
    guide.deadline_ms = -1;
    let err = read_guide(big_guide(50, 40).as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap_err();
    assert!(err.contains("seconds"), "{err}");
    assert_eq!(guide.seen, 1023);
    assert!(!guide.into_items().is_empty());
}

#[test]
fn a_malformed_guide_keeps_what_came_before_the_fault() {
    let abc = channel("abc.au", "ABC TV");
    let xml = r#"<tv><programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>Fine</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="abc.au"><title>Cut off</title></programme><!-- never closed"#;
    let channels = [abc];
    let mut guide = Guide::new(&channels, (at("20261018230000"), at("20261019060000")), 100);
    assert!(read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).is_err());
    assert_eq!(guide.into_items().iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Fine", "Cut off"]);
}

#[test]
fn an_extgrp_line_names_the_group_until_the_next_one() {
    let m3u = "#EXTM3U\n\
        #EXTGRP:News\n\
        #EXTINF:-1,One\nhttp://s/1\n\
        #EXTINF:-1 group-title=\"Kids\",Two\nhttp://s/2\n\
        #EXTINF:-1,Three\nhttp://s/3\n\
        #EXTINF:-1,Four\n#EXTGRP:Sport\nhttp://s/4\n\
        #EXTINF:-1,Five\nhttp://s/5\n";
    let (channels, _) = parse_m3u(m3u, None, 10);
    let groups: Vec<_> = channels.iter().map(|c| (c.name.as_str(), c.group.as_deref())).collect();
    assert_eq!(groups, [("One", Some("News")), ("Two", Some("Kids")), ("Three", Some("News")), ("Four", Some("Sport")), ("Five", Some("Sport"))]);
    let (news, total) = parse_m3u(m3u, Some("news"), 10);
    assert_eq!((news.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), total), (vec!["One", "Three"], 2));
}

#[test]
fn the_group_matches_in_any_case_of_any_letter() {
    let m3u = "#EXTM3U\n#EXTINF:-1 group-title=\"Événements\",One\nhttp://s/1\n#EXTINF:-1 group-title=\"Autres\",Two\nhttp://s/2\n";
    let (channels, total) = parse_m3u(m3u, Some("ÉVÉNEMENTS"), 10);
    assert_eq!((channels.len(), total), (1, 1));
    assert_eq!(channels[0].name, "One");
}

#[test]
fn the_playlist_and_guide_may_take_longer_than_one_usual_fetch() {
    let tv = sdk::testing::Host::of::<Iptv>();
    tv.set("playlist_url", "http://lists.example/me.m3u")
        .set("epg_url", "http://lists.example/guide.xml")
        .answer("http://lists.example/me.m3u", "#EXTM3U\n#EXTINF:-1 tvg-id=\"one\",One\nhttp://s/1\n")
        .answer("http://lists.example/guide.xml", "<tv></tv>");
    <Iptv as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    let requests = tv.requests();
    assert_eq!(requests.iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), ["http://lists.example/me.m3u", "http://lists.example/guide.xml"]);
    let (playlist, guide) = (requests[0].timeout_ms, requests[1].timeout_ms);
    // Each may take longer than a usual fetch, and the playlist leaves the guide its share.
    assert!(playlist > 20_000 && playlist <= 30_000, "{playlist}");
    assert!(guide > 20_000 && guide <= 60_000, "{guide}");
}
