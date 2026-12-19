use super::*;
use sdk::Plugin;

#[test]
fn links_split_into_server_and_key() {
    assert_eq!(parse_link("https://photos.example.com/share/AbC-123_x/").unwrap(), ("https://photos.example.com".into(), "key=AbC-123_x".into()));
    assert_eq!(parse_link("https://photos.example.com/s/summer-2025").unwrap(), ("https://photos.example.com".into(), "slug=summer-2025".into()));
    assert!(parse_link("https://photos.example.com/albums/1").is_err());
    assert!(parse_link("photos.example.com/share/k").is_err());
}

#[test]
fn a_shared_album_reads_its_pictures() {
    let s: SharedLink = serde_json::from_str(r#"{"type": "ALBUM", "album": {"id": "al1", "albumName": "Summer", "assets": [
            {"id": "a1", "type": "IMAGE", "fileCreatedAt": "2025-10-03T10:00:00.000Z", "exifInfo": {"dateTimeOriginal": "2025-10-01T09:00:00.000Z", "make": "Canon", "description": "long"}},
            {"id": "v1", "type": "VIDEO", "fileCreatedAt": "2025-10-04T10:00:00.000Z"},
            {"id": "a2", "type": "IMAGE", "fileCreatedAt": "2025-12-24T10:00:00.000Z", "people": [{"name": "Ann"}]}
        ]}, "assets": []}"#).unwrap();
    let album = s.album.as_ref().unwrap();
    assert_eq!((album.id.as_str(), album.album_name.as_deref()), ("al1", Some("Summer")));
    let images = &album.assets.0;
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].taken_ms, sdk::parse_iso8601("2025-10-01T09:00:00.000Z"));
    assert_eq!(month_year(images[1].taken_ms.unwrap()), "December 2025");
}

#[test]
fn newer_servers_send_an_album_without_its_pictures() {
    let s: SharedLink = serde_json::from_str(r#"{"type": "ALBUM", "assets": [], "album": {"id": "al1", "albumName": "Summer", "assetCount": 3000}}"#).unwrap();
    assert!(s.assets.0.is_empty() && s.album.unwrap().assets.0.is_empty());
}

#[test]
fn timeline_months_come_in_columns_or_as_assets() {
    let columns = r#"{"id": ["p1", "v1", "p2"], "ownerId": ["o", "o", "o"], "ratio": [1.5, 1.7, 0.75], "isFavorite": [false, false, true],
            "visibility": ["timeline", "timeline", "timeline"], "isTrashed": [false, false, false], "isImage": [true, false, true],
            "thumbhash": [null, null, null], "createdAt": ["2025-10-02T00:00:00.000Z", "2025-10-02T00:00:00.000Z", "2025-10-02T00:00:00.000Z"],
            "fileCreatedAt": ["2025-10-31T23:30:00.000Z", "2025-10-02T00:00:00.000Z", null], "localOffsetHours": [2, 0, null],
            "duration": [null, "0:00:05.000", null], "projectionType": [null, null, null], "livePhotoVideoId": [null, null, null]}"#;
    let pictures = month_pictures(columns).unwrap();
    assert_eq!(pictures.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["p1", "p2"]);
    assert_eq!(pictures.iter().map(|p| p.framed).collect::<Vec<_>>(), [false, true]);
    assert_eq!(month_year(pictures[0].taken_ms.unwrap() + pictures[0].local_offset_ms), "November 2025");
    assert_eq!(pictures[1].taken_ms, None);
    let assets = r#"[{"id": "a1", "type": "IMAGE", "fileCreatedAt": "2024-02-29T12:00:00.000Z"}, {"id": "v", "type": "VIDEO"}]"#;
    assert_eq!(month_pictures(assets).unwrap(), [Picture { id: "a1".into(), taken_ms: sdk::parse_iso8601("2024-02-29T12:00:00.000Z"), local_offset_ms: 0, framed: false }]);
    let turned = r#"[{"id": "t", "type": "IMAGE", "exifInfo": {"exifImageWidth": 4000, "exifImageHeight": 3000, "orientation": "6"}},
            {"id": "w", "type": "IMAGE", "exifInfo": {"exifImageWidth": 4000, "exifImageHeight": 3000, "orientation": "1"}},
            {"id": "n", "type": "IMAGE", "exifInfo": {"exifImageWidth": 4000, "exifImageHeight": 3000, "orientation": 8}}]"#;
    assert_eq!(month_pictures(turned).unwrap().iter().map(|p| p.framed).collect::<Vec<_>>(), [true, false, true]);
    assert!(month_pictures(r#"{"message": "Forbidden"}"#).is_err());
}

#[test]
fn the_newest_pictures_are_kept_once_each() {
    let p = |id: &str, t: i64| Picture { id: id.into(), taken_ms: Some(t), local_offset_ms: 0, framed: false };
    let kept = newest(vec![p("a", 1), p("b", 3), p("a", 1), p("c", 2), Picture { id: "d".into(), taken_ms: None, local_offset_ms: 0, framed: false }], 3);
    assert_eq!(kept.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
}

#[test]
fn months_come_out_right_across_years() {
    assert_eq!(month_year(0), "January 1970");
    assert_eq!(month_year(sdk::parse_iso8601("2024-02-29T00:00:00Z").unwrap()), "February 2024");
    assert_eq!(month_year(sdk::parse_iso8601("2026-10-19T23:59:59Z").unwrap()), "October 2026");
}

#[test]
fn refusals_say_whether_the_link_or_the_password_is_wrong() {
    assert!(refusal(r#"{"message":"Invalid password","error":"Unauthorized","statusCode":401}"#).starts_with("Immich turned down the link's password"));
    assert!(refusal(r#"{"message":"Password required","statusCode":401}"#).starts_with("This link has a password"));
    assert!(refusal(r#"{"message":"Invalid share key","statusCode":401}"#).starts_with("Immich does not know this link"));
    assert!(refusal("<html>").starts_with("Immich refused the link"));
    assert_eq!(answer("https://photos.example.com", 502, String::new()).unwrap_err(), "Immich at photos.example.com answered with error 502. Check the server, then try again.");
}

const LINK: &str = r#"{"album": {"id": "al1", "albumName": "Summer", "assets": [{"id": "a1", "type": "IMAGE", "fileCreatedAt": "2025-10-03T10:00:00.000Z"}]}, "assets": []}"#;

#[test]
fn a_wallpapers_address_names_the_link_and_never_its_password() {
    let tv = sdk::testing::Host::of::<Immich>();
    tv.set("link", "https://photos.example.com/share/AbC123").set("password", "p w");
    tv.answer_with("POST", "https://photos.example.com/api/shared-links/login?key=AbC123", sdk::HttpResponse { status: 201, body: LINK.into(), ..Default::default() });
    let items = Immich::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.len(), 1);
    // The key is in the address, so it goes along when the server sends the TV elsewhere.
    assert_eq!(items[0].thumbnail.as_deref(), Some("https://photos.example.com/api/assets/a1/thumbnail?size=preview&key=AbC123"));
    assert!(items[0].picture_headers.is_empty());
    // The password went once, in the body of the sign-in, and in no address.
    let requests = tv.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].body.as_deref(), Some(r#"{"password":"p w"}"#));
}

#[test]
fn a_custom_address_names_its_slug_in_each_picture_s_address() {
    let tv = sdk::testing::Host::of::<Immich>();
    tv.set("link", "https://photos.example.com/s/summer-2025");
    tv.answer("https://photos.example.com/api/shared-links/me?slug=summer-2025", LINK);
    let items = Immich::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items[0].thumbnail.as_deref(), Some("https://photos.example.com/api/assets/a1/thumbnail?size=preview&slug=summer-2025"));
}

#[test]
fn the_key_and_password_travel_as_query() {
    assert_eq!(query("key=k", None), "key=k");
    assert_eq!(query("slug=s", Some("p w")), "slug=s&password=p%20w");
}

#[test]
fn an_album_read_by_month_sends_no_password() {
    let tv = sdk::testing::Host::of::<Immich>();
    tv.set("link", "https://photos.example.com/share/AbC123").set("password", "secret");
    let link = r#"{"album": {"id": "al1", "albumName": "Summer"}, "assets": []}"#;
    tv.answer_with("POST", "https://photos.example.com/api/shared-links/login?key=AbC123", sdk::HttpResponse { status: 201, body: link.into(), ..Default::default() });
    tv.answer("https://photos.example.com/api/timeline/buckets?albumId=al1&order=desc&size=MONTH&key=AbC123", r#"[{"timeBucket": "2025-10-01", "count": 1}]"#);
    tv.answer(
        "https://photos.example.com/api/timeline/bucket?albumId=al1&timeBucket=2025-10-01T00%3A00%3A00.000Z&order=desc&size=MONTH&key=AbC123",
        r#"{"id": ["p1"], "isImage": [true], "fileCreatedAt": ["2025-10-03T10:00:00.000Z"]}"#,
    );
    let items = Immich::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["asset:p1"]);
    assert!(tv.requests().iter().all(|r| !r.url.contains("password")), "{:?}", tv.requests().iter().map(|r| &r.url).collect::<Vec<_>>());
}

const SHARE: &str = "https://photos.example.com/share/AbC123";
const ME: &str = "https://photos.example.com/api/shared-links/me?key=AbC123";
const BUCKETS: &str = "https://photos.example.com/api/timeline/buckets?albumId=al1&order=desc&size=MONTH&key=AbC123";

fn bucket_url(month: &str) -> String {
    format!("https://photos.example.com/api/timeline/bucket?albumId=al1&timeBucket={month}T00%3A00%3A00.000Z&order=desc&size=MONTH&key=AbC123")
}

/// An album of `months` months from January 2016 with `each` pictures a month, ids like a server's.
fn by_month(months: usize, each: usize) -> Vec<(String, Vec<String>)> {
    (0..months).map(|m| (format!("{}-{:02}-01", 2016 + m / 12, 1 + m % 12), (0..each).map(|i| format!("{m:08x}-0000-4000-8000-{i:012x}")).collect())).collect()
}

/// Serves `album` month by month as a current Immich does, newest month first in the list.
fn serve(tv: &sdk::testing::Host, album: &[(String, Vec<String>)]) {
    serve_with(tv, album, 0);
}

/// Serves `album` with `videos` more assets counted in each month, which the plugin skips.
fn serve_with(tv: &sdk::testing::Host, album: &[(String, Vec<String>)], videos: usize) {
    tv.set("link", SHARE);
    tv.answer(ME, r#"{"album": {"id": "al1", "albumName": "Summer"}, "assets": []}"#);
    let list: Vec<String> = album.iter().rev().map(|(m, ids)| format!(r#"{{"timeBucket": "{m}", "count": {}}}"#, ids.len() + videos)).collect();
    tv.answer(BUCKETS, &format!("[{}]", list.join(", ")));
    for (month, ids) in album {
        let quoted = |f: &dyn Fn(usize, &String) -> String| ids.iter().enumerate().map(|(i, id)| f(i, id)).collect::<Vec<_>>().join(", ");
        let body = format!(
            r#"{{"id": [{}], "isImage": [{}], "fileCreatedAt": [{}], "ratio": [{}]}}"#,
            quoted(&|_, id| format!("\"{id}\"")),
            quoted(&|_, _| "true".into()),
            quoted(&|i, _| format!("\"{}T{:02}:{:02}:00.000Z\"", &month[..10], 23 - (i / 60) % 24, 59 - i % 60)),
            quoted(&|_, _| "1.5".into()),
        );
        tv.answer(&bucket_url(month), &body);
    }
}

/// An album whose `n` pictures all come with the link, one a day from 2020, oldest first.
fn whole(n: usize, without: &[usize]) -> String {
    let assets: Vec<String> = (0..n)
        .filter(|i| !without.contains(i))
        .map(|i| format!(r#"{{"id": "w{i}", "type": "IMAGE", "fileCreatedAt": "{}"}}"#, iso(sdk::parse_iso8601("2020-01-01T12:00:00Z").unwrap() + i as i64 * 86_400_000)))
        .collect();
    format!(r#"{{"album": {{"id": "al1", "albumName": "Summer", "assets": [{}]}}, "assets": []}}"#, assets.join(", "))
}

fn iso(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let (y, m) = civil_from_days(days);
    let first = sdk::epoch_ms(y, m, 1, 0, 0, 0, 0).div_euclid(86_400_000);
    format!("{y}-{m:02}-{:02}T12:00:00.000Z", days - first + 1)
}

/// Noon UTC on day `day` of 2026.
fn on(day: i64) -> RefreshContext {
    RefreshContext { now_ms: sdk::parse_iso8601("2026-01-01T12:00:00Z").unwrap() + day * 86_400_000, ..Default::default() }
}

fn ids(items: &[Item]) -> Vec<String> {
    items.iter().map(|i| i.id.trim_start_matches("asset:").to_string()).collect()
}

#[test]
fn leaving_the_choice_alone_publishes_what_the_newest_did() {
    let album = by_month(5, 3);
    let mut shown = Vec::new();
    for pick in [None, Some("newest")] {
        let tv = sdk::testing::Host::of::<Immich>();
        serve(&tv, &album);
        tv.set("max", "7");
        if let Some(pick) = pick {
            tv.set("pick", pick);
        }
        let items = Immich::refresh(&on(0)).unwrap();
        assert!(tv.kept(MIX_KEY).is_none());
        assert_eq!(tv.requests().len(), 2 + 3);
        shown.push(items);
    }
    assert_eq!(shown[0], shown[1]);
    // The newest month's three, the month before's three, and the newest of the third.
    let want: Vec<String> = [&album[4].1[..], &album[3].1[..], &album[2].1[..1]].concat();
    assert_eq!(ids(&shown[0]), want);
    assert_eq!(shown[0].iter().map(|i| i.weight).collect::<Vec<_>>(), [7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(shown[0][0].subtitle.as_deref(), Some("May 2016"));

    let mut shown = Vec::new();
    for pick in [None, Some("newest")] {
        let tv = sdk::testing::Host::of::<Immich>();
        tv.set("link", SHARE).set("max", "3");
        tv.answer(ME, &whole(5, &[]));
        if let Some(pick) = pick {
            tv.set("pick", pick);
        }
        shown.push(Immich::refresh(&on(0)).unwrap());
        assert!(tv.kept(MIX_KEY).is_none());
    }
    assert_eq!(shown[0], shown[1]);
    assert_eq!(ids(&shown[0]), ["w4", "w3", "w2"]);
}

#[test]
fn the_newest_are_read_from_as_many_months_as_max_asks_for() {
    let tv = sdk::testing::Host::of::<Immich>();
    let album = by_month(120, 2);
    serve(&tv, &album);
    let items = Immich::refresh(&on(0)).unwrap();
    assert_eq!(items.len(), 60);
    assert_eq!(items[0].subtitle.as_deref(), Some("December 2025"));
    assert_eq!(items[59].subtitle.as_deref(), Some("July 2023"));
    assert_eq!(tv.requests().len(), 1 + 1 + 30);
}

#[test]
fn reading_by_month_stops_at_the_end_of_the_fetches_with_what_it_has() {
    let tv = sdk::testing::Host::of::<Immich>();
    let album = by_month(120, 2);
    // A fetch is answered first with the first answer given for its address.
    tv.fail("GET", &bucket_url(&album[117].0), host::BUDGET_SPENT);
    serve(&tv, &album);
    let items = Immich::refresh(&on(0)).unwrap();
    assert_eq!(ids(&items), [&album[119].1[..], &album[118].1[..]].concat());
}

#[test]
fn the_number_of_pictures_has_bounds_the_plugin_keeps_too() {
    let spec = Immich::manifest().settings.into_iter().find(|s| s.key == "max").unwrap();
    assert_eq!((spec.min, spec.max), (Some(1.0), Some(300.0)));
    assert_eq!(spec.kept("1000").as_deref(), Some("300"));
    // A Lounge that does not know the bounds hands the plugin what was typed.
    for (typed, shown) in [("1000", 300), ("0", 1)] {
        let tv = sdk::testing::Host::of::<Immich>();
        tv.set("link", SHARE).set("max", typed);
        tv.answer(ME, &whole(400, &[]));
        assert_eq!(Immich::refresh(&on(0)).unwrap().len(), shown);
    }
}

#[test]
fn a_mix_of_an_album_read_whole_is_drawn_once_a_day() {
    let refresh = |day: i64, max: &str, without: &[usize], kept: Option<Vec<u8>>| {
        let tv = sdk::testing::Host::of::<Immich>();
        tv.set("link", SHARE).set("pick", "mix").set("max", max);
        tv.answer(ME, &whole(100, without));
        if let Some(kept) = kept {
            tv.keep(MIX_KEY, kept);
        }
        let items = Immich::refresh(&on(day)).unwrap();
        assert_eq!(tv.requests().len(), 1);
        (ids(&items), tv.kept(MIX_KEY))
    };
    let (first, kept) = refresh(0, "10", &[], None);
    assert_eq!(first.len(), 10);
    assert_eq!(first.iter().collect::<HashSet<_>>().len(), 10);
    assert_ne!(first, (90..100).rev().map(|i| format!("w{i}")).collect::<Vec<_>>());
    // Later the same day the same pictures come in the same order.
    let (again, kept) = refresh(0, "10", &[], kept);
    assert_eq!(again, first);
    // One that leaves the album is replaced where it was, by one not shown before.
    let gone: usize = first[3][1..].parse().unwrap();
    let (mended, kept) = refresh(0, "10", &[gone], kept);
    assert_eq!([&mended[..3], &mended[4..]], [&first[..3], &first[4..]]);
    assert!(!first.contains(&mended[3]));
    // Another number is drawn anew at once, and the next day brings another mix.
    assert_eq!(refresh(0, "12", &[], kept.clone()).0.len(), 12);
    let (next, _) = refresh(1, "10", &[], kept);
    assert_ne!(next, mended);
}

#[test]
fn a_mix_by_month_reaches_the_whole_album_within_the_fetches() {
    let album = by_month(120, 20);
    let tv = sdk::testing::Host::of::<Immich>();
    serve(&tv, &album);
    tv.set("pick", "mix");
    let first = ids(&Immich::refresh(&on(0)).unwrap());
    assert_eq!(first.len(), 60);
    assert_eq!(first.iter().collect::<HashSet<_>>().len(), 60);
    let month_of = |id: &str| album.iter().position(|(_, ids)| ids.iter().any(|i| i == id)).unwrap();
    let months: Vec<usize> = first.iter().map(|id| month_of(id)).collect();
    assert!(months.iter().collect::<HashSet<_>>().len() >= 25, "{months:?}");
    // Drawn order, not the album's: the months do not run in either direction.
    assert!(months.windows(2).any(|w| w[0] < w[1]) && months.windows(2).any(|w| w[0] > w[1]));
    let reads = tv.requests().len();
    assert!(reads <= 1 + 1 + MIX_MONTHS, "{reads}");
    // Later the same day the link and the list of months are read, and nothing else.
    let again = ids(&Immich::refresh(&on(0)).unwrap());
    assert_eq!(again, first);
    assert_eq!(tv.requests().len(), reads + 2);
}

#[test]
fn a_month_that_changed_is_read_again_and_its_lost_picture_replaced_in_place() {
    let mut album = by_month(120, 20);
    let (first, kept) = {
        let tv = sdk::testing::Host::of::<Immich>();
        serve(&tv, &album);
        tv.set("pick", "mix");
        (ids(&Immich::refresh(&on(0)).unwrap()), tv.kept(MIX_KEY).unwrap())
    };
    let gone = first[5].clone();
    let month = album.iter().position(|(_, ids)| ids.contains(&gone)).unwrap();
    album[month].1.retain(|id| *id != gone);
    let tv = sdk::testing::Host::of::<Immich>();
    serve(&tv, &album);
    tv.set("pick", "mix").keep(MIX_KEY, kept);
    let mended = ids(&Immich::refresh(&on(0)).unwrap());
    assert_eq!([&mended[..5], &mended[6..]], [&first[..5], &first[6..]]);
    assert!(!first.contains(&mended[5]));
    let urls: Vec<String> = tv.requests().into_iter().map(|r| r.url).collect();
    assert_eq!(urls[..3], [ME.to_string(), BUCKETS.to_string(), bucket_url(&album[month].0)]);
    assert!(urls.len() <= 4, "{urls:?}");
}

#[test]
fn a_month_that_left_the_album_takes_its_pictures_with_it() {
    let mut album = by_month(12, 20);
    let (first, kept) = {
        let tv = sdk::testing::Host::of::<Immich>();
        serve(&tv, &album);
        tv.set("pick", "mix").set("max", "10");
        (ids(&Immich::refresh(&on(0)).unwrap()), tv.kept(MIX_KEY).unwrap())
    };
    let month = album.iter().position(|(_, ids)| ids.contains(&first[0])).unwrap();
    let removed = album.remove(month).1;
    let tv = sdk::testing::Host::of::<Immich>();
    serve(&tv, &album);
    tv.set("pick", "mix").set("max", "10").keep(MIX_KEY, kept);
    let mended = ids(&Immich::refresh(&on(0)).unwrap());
    assert_eq!(mended.len(), 10);
    assert!(mended.iter().all(|id| !removed.contains(id)));
    for (before, after) in first.iter().zip(&mended) {
        assert!(removed.contains(before) || before == after);
    }
}

#[test]
fn a_mix_of_the_most_pictures_fits_the_store_and_the_fetches() {
    let tv = sdk::testing::Host::of::<Immich>();
    serve(&tv, &by_month(600, 20));
    tv.set("pick", "mix").set("max", "300");
    assert_eq!(Immich::refresh(&on(0)).unwrap().len(), 300);
    assert!(tv.requests().len() <= 2 + MIX_MONTHS);
    assert!(tv.kept(MIX_KEY).unwrap().len() < 256 * 1024 / 4);
}

#[test]
fn a_lounge_with_no_chance_to_give_draws_the_same_mix_all_day() {
    let album = by_month(24, 20);
    let mut shown = Vec::new();
    for day in [3, 3, 4] {
        let tv = sdk::testing::Host::of::<Immich>();
        tv.lounge(None);
        serve(&tv, &album);
        tv.set("pick", "mix").set("max", "10");
        shown.push(ids(&Immich::refresh(&on(day)).unwrap()));
    }
    assert_eq!(shown[0].len(), 10);
    assert_eq!(shown[0], shown[1]);
    assert_ne!(shown[1], shown[2]);
}

#[test]
fn a_mix_that_cannot_be_read_fails_and_keeps_nothing() {
    let album = by_month(3, 2);
    let tv = sdk::testing::Host::of::<Immich>();
    for (month, _) in &album {
        tv.answer_with("GET", &bucket_url(month), sdk::HttpResponse { status: 500, ..Default::default() });
    }
    serve(&tv, &album);
    tv.set("pick", "mix");
    assert_eq!(Immich::refresh(&on(0)).unwrap_err(), "Immich at photos.example.com answered with error 500. Check the server, then try again.");
    assert!(tv.kept(MIX_KEY).is_none());
    drop(tv);

    let tv = sdk::testing::Host::of::<Immich>();
    tv.set("link", SHARE).set("pick", "mix");
    tv.answer(ME, r#"{"album": {"id": "al1", "albumName": "Summer"}, "assets": []}"#);
    tv.answer_with("GET", BUCKETS, sdk::HttpResponse { status: 401, body: r#"{"message": "Invalid share key"}"#.into(), ..Default::default() });
    assert!(Immich::refresh(&on(0)).unwrap_err().starts_with("Immich does not know this link"));
}

/// Draws `n` from `months` `runs` times, each month given as (kind, how many such months,
/// assets in each, images in each), checking that every draw holds `n` and reads within the
/// fetches. Gives each kind's rate and each month's as a share of fair, with its band.
fn rates(months: &[(&str, usize, u64, usize)], n: usize, runs: u64) -> (Vec<(String, f64, f64)>, Vec<(String, f64, f64)>) {
    let list: Vec<(String, u64)> = months.iter().flat_map(|&(kind, many, count, _)| (0..many).map(move |m| (format!("{kind}{m}"), count))).collect();
    let images = |month: &str| months.iter().find(|(kind, ..)| month.trim_end_matches(|c: char| c.is_ascii_digit()) == *kind).unwrap().3;
    let all: usize = list.iter().map(|(m, _)| images(m)).sum();
    let kind_of = |month: &str| month.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
    // For each month and each kind, the sum over draws of how many it gave, and of its square.
    let mut drawn: HashMap<String, (f64, f64)> = HashMap::new();
    for run in 0..runs {
        let mut reads = HashSet::new();
        // A hashed run number, so each draw's seed is spread over the whole range as the TV's is.
        let mut chance = Chance(Chance(run).next());
        let mix = draw(&list, n, MAX_MONTHS, &HashSet::new(), &mut chance, |month| {
            reads.insert(month.to_string());
            Ok(Some((0..images(month)).map(|i| Picture { id: format!("{month}/{i}"), taken_ms: None, local_offset_ms: 0, framed: false }).collect()))
        })
        .unwrap();
        assert!(reads.len() <= MAX_MONTHS);
        assert_eq!(mix.len(), n, "run {run} of {months:?}");
        assert_eq!(mix.iter().map(|d| &d.picture.id).collect::<HashSet<_>>().len(), n);
        let mut this: HashMap<String, f64> = HashMap::new();
        for d in mix {
            *this.entry(kind_of(&d.month)).or_default() += 1.0;
            *this.entry(d.month).or_default() += 1.0;
        }
        for (key, got) in this {
            let e = drawn.entry(key).or_default();
            e.0 += got;
            e.1 += got * got;
        }
    }
    // A rate's band is four standard errors of its mean over the draws, measured from how much
    // the draws differ, since a month gives its pictures together and not one by one.
    let p = n as f64 / all as f64;
    let rate = |key: &str, pictures: usize| {
        let (sum, squares) = drawn.get(key).copied().unwrap_or_default();
        let (mean, fair) = (sum / runs as f64, pictures as f64 * p);
        let spread = (squares / runs as f64 - mean * mean).max(0.0).sqrt();
        (key.to_string(), mean / fair, 4.0 * spread / (runs as f64).sqrt() / fair)
    };
    let kinds = months.iter().filter(|k| k.3 > 0).map(|&(kind, many, _, each)| rate(kind, many * each)).collect();
    let each = list.iter().filter(|(m, _)| images(m) > 0).map(|(m, _)| rate(m, images(m))).collect();
    (kinds, each)
}

#[test]
fn a_draw_gives_every_picture_the_same_chance_whatever_the_album_s_shape() {
    for (months, n, runs) in [
        (&[("busy", 4, 300, 300), ("lone", 300, 1, 1)][..], 60, 3000),
        (&[("busy", 1, 3000, 3000), ("pair", 200, 2, 2)][..], 300, 1000),
        (&[("five", 100, 5, 5), ("ten", 100, 10, 10)][..], 300, 400),
        (&[("big", 12, 400, 400), ("mid", 48, 40, 40), ("small", 60, 4, 4)][..], 60, 2000),
        (&[("films", 20, 100, 10), ("stills", 20, 100, 100)][..], 60, 3000),
    ] {
        let (kinds, each) = rates(months, n, runs);
        for (what, rate, band) in kinds.iter().chain(&each) {
            assert!((rate - 1.0).abs() <= *band, "{what}: {rate:.3} of fair, band {band:.3}, in {months:?}");
        }
    }
}

#[test]
fn a_draw_fills_whenever_the_months_it_may_read_hold_enough() {
    // In each album the months a draw may read hold the number asked for, though not by the
    // fair share of every month; `rates` checks that every draw is full.
    for (months, n, runs) in [
        (&[("few", 100, 20, 2)][..], 60, 1000),
        (&[("some", 120, 50, 5)][..], 300, 1000),
        (&[("films", 50, 20, 0), ("stills", 5, 20, 20)][..], 100, 1000),
        (&[("lone", 200, 1, 1), ("busy", 20, 40, 40)][..], 300, 1000),
        (&[("busy", 4, 300, 300), ("lone", 300, 1, 1)][..], 300, 1000),
    ] {
        rates(months, n, runs);
    }
}

#[test]
fn an_ordinary_album_with_some_videos_is_drawn_about_evenly() {
    // Ten years of busy, usual and quiet months, a tenth of each month videos. Videos are
    // evened out only roughly, so each kind may be off by a third; counting a month's size
    // wrongly halves or doubles a kind's rate, which this still catches.
    let (kinds, _) = rates(&[("busy", 24, 200, 180), ("usual", 48, 50, 45), ("quiet", 48, 10, 9)], 60, 3000);
    for (kind, rate, _) in &kinds {
        assert!((rate - 1.0).abs() < 1.0 / 3.0, "{kind}: {rate:.3} of fair");
    }
}

#[test]
fn a_mix_stops_reading_once_its_months_are_used_up() {
    // A hundred pictures, one a month, with 150 asked for.
    let tv = sdk::testing::Host::of::<Immich>();
    serve(&tv, &by_month(100, 1));
    tv.set("pick", "mix").set("max", "150");
    let mut shown = Vec::new();
    for _ in 0..4 {
        shown = ids(&Immich::refresh(&on(0)).unwrap());
    }
    assert_eq!(shown.len(), 100);
    let kept: Mix = serde_json::from_slice(&tv.kept(MIX_KEY).unwrap()).unwrap();
    assert!(!kept.short);
    let before = tv.requests().len();
    assert_eq!(ids(&Immich::refresh(&on(0)).unwrap()), shown);
    assert_eq!(tv.requests().len(), before + 2);
}

thread_local! {
    static SECONDS: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// A clock that moves on a second each time it is read.
fn slow() -> i64 {
    SECONDS.with(|s| {
        s.set(s.get() + 1);
        s.get() * 1000
    })
}

#[test]
fn no_month_is_started_once_most_of_the_time_is_gone() {
    let tv = sdk::testing::Host::of::<Immich>();
    serve(&tv, &by_month(120, 1));
    let mut months = Months::new("https://photos.example.com", "al1", "key=AbC123", 0);
    months.clock = slow;
    let pictures = timeline(&mut months, 60).unwrap();
    // The first month is read whatever the clock says, and each after it reads the clock.
    assert_eq!(pictures.len(), (SPEND_MS / 1000) as usize + 1);
    assert_eq!(tv.requests().len(), 1 + pictures.len());
    assert!(tv.logs().iter().any(|l| l.contains("most of the time")), "{:?}", tv.logs());
}

/// A clock that has jumped far ahead, as a TV's can just after it starts.
fn jumped() -> i64 {
    1_000_000_000
}

#[test]
fn a_clock_that_jumped_still_lets_a_month_be_read() {
    let tv = sdk::testing::Host::of::<Immich>();
    let album = by_month(120, 2);
    serve(&tv, &album);
    let mut months = Months::new("https://photos.example.com", "al1", "key=AbC123", 0);
    months.clock = jumped;
    assert_eq!(timeline(&mut months, 60).unwrap().iter().map(|p| p.id.clone()).collect::<Vec<_>>(), album[119].1);
}

#[test]
fn a_month_that_does_not_answer_after_others_were_read_keeps_what_was_read() {
    let album = by_month(120, 2);
    for cause in ["timed out", host::BUDGET_SPENT] {
        let tv = sdk::testing::Host::of::<Immich>();
        tv.fail("GET", &bucket_url(&album[117].0), cause);
        serve(&tv, &album);
        let items = Immich::refresh(&on(0)).unwrap();
        assert_eq!(ids(&items), [&album[119].1[..], &album[118].1[..]].concat());
        assert!(tv.logs().iter().any(|l| l.contains("keeping what was read")), "{:?}", tv.logs());
    }
}

#[test]
fn a_month_that_fails_the_same_way_every_time_fails_the_refresh() {
    let album = by_month(120, 2);
    let unreadable = sdk::HttpResponse { status: 200, body: "<html>".into(), ..Default::default() };
    let broken = sdk::HttpResponse { status: 500, ..Default::default() };
    for (answer, error) in [
        (Ok(unreadable), "Immich at photos.example.com sent a reply this plugin can't read."),
        (Ok(broken), "Immich at photos.example.com answered with error 500."),
        (Err(host::TOO_LARGE), "The album is too big to read"),
    ] {
        let tv = sdk::testing::Host::of::<Immich>();
        match answer.clone() {
            Ok(response) => drop(tv.answer_with("GET", &bucket_url(&album[117].0), response)),
            Err(e) => drop(tv.fail("GET", &bucket_url(&album[117].0), e)),
        }
        serve(&tv, &album);
        let got = Immich::refresh(&on(0)).unwrap_err();
        assert!(got.starts_with(error), "{got}");
    }
}

#[test]
fn a_refresh_that_reads_no_month_fails_and_keeps_the_wall() {
    let album = by_month(3, 2);
    for (cause, error) in [("timed out", "Immich didn't answer at photos.example.com."), (host::BUDGET_SPENT, host::BUDGET_SPENT)] {
        for pick in ["newest", "mix"] {
            let tv = sdk::testing::Host::of::<Immich>();
            for (month, _) in &album {
                tv.fail("GET", &bucket_url(month), cause);
            }
            serve(&tv, &album);
            tv.set("pick", pick);
            assert!(Immich::refresh(&on(0)).unwrap_err().starts_with(error), "{pick}, {cause}");
            assert!(tv.kept(MIX_KEY).is_none());
        }
    }
}

#[test]
fn a_mix_with_empty_places_is_filled_further_at_the_next_refresh() {
    // Two pictures and eighteen videos a month: the 60 months one refresh may read hold 120.
    let tv = sdk::testing::Host::of::<Immich>();
    serve_with(&tv, &by_month(100, 2), 18);
    tv.set("pick", "mix").set("max", "150");
    let first = ids(&Immich::refresh(&on(0)).unwrap());
    assert!(first.len() < 150);
    let kept: Mix = serde_json::from_slice(&tv.kept(MIX_KEY).unwrap()).unwrap();
    assert!(kept.short);
    let second = ids(&Immich::refresh(&on(0)).unwrap());
    assert!(second.len() > first.len(), "{} then {}", first.len(), second.len());
    assert_eq!(second[..first.len()], first[..]);
    assert!(tv.requests().len() <= 2 * (2 + MAX_MONTHS));
}
