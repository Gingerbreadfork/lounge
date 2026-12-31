use super::*;

#[test]
fn rows_name_the_archive_and_settings_name_the_collection() {
    let m = <Archive as sdk::Plugin>::manifest();
    assert_eq!(m.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Feature films on the Internet Archive", "Classic cartoons on the Internet Archive", "Classic television on the Internet Archive"]);
    assert_eq!(m.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["films", "cartoons", "tv"]);
    assert_eq!((m.settings[0].key.as_str(), m.settings[0].label.as_str()), ("films_collection", "Feature films collection"));
}

#[test]
fn runtimes_parse() {
    assert_eq!(parse_runtime("1:31:44"), Some(5_504_000));
    assert_eq!(parse_runtime("20:33"), Some(1_233_000));
    assert_eq!(parse_runtime("72 min."), Some(4_320_000));
    assert_eq!(parse_runtime("soon"), None);
}

#[test]
fn the_mp4_wins() {
    let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "x.ogv", "format": "Ogg Video", "size": "390213679"},
            {"name": "x.mpeg", "format": "MPEG2", "size": "3292094468"},
            {"name": "x.mp4", "format": "h.264", "size": "575274912"},
            {"name": "__ia_thumb.jpg", "format": "Item Tile", "size": "12290"}
        ]"#).unwrap();
    assert_eq!(best_video(&files).unwrap().name, "x.mp4");
}

#[test]
fn search_keeps_to_the_rows_collections_and_their_filter() {
    let q = search_query("title:(girl*)", &["feature_films".into(), "classic_tv".into()]);
    assert!(q.starts_with("title:(girl*) AND collection:(feature_films OR classic_tv) AND mediatype:movies AND NOT ("), "{q}");
    assert!(q.contains("burlesque"));
    assert!(collection_query("feature_films", false).ends_with(&suitable()));
}

#[test]
fn a_series_plays_from_its_first_episode() {
    let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "Season 1 - 010 - The Fair.mp4", "format": "h.264", "size": "900"},
            {"name": "Season 1 - 002 - The Cow.mp4", "format": "h.264", "size": "300"},
            {"name": "Season 1 - 1 - Pilot.mp4", "format": "h.264", "size": "200"}
        ]"#).unwrap();
    assert_eq!(best_video(&files).unwrap().name, "Season 1 - 1 - Pilot.mp4");
}

#[test]
fn private_files_are_never_chosen() {
    let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "news.mp4", "format": "h.264", "private": "true"},
            {"name": "news.ogv", "format": "Ogg Video"}
        ]"#).unwrap();
    assert_eq!(best_video(&files).unwrap().name, "news.ogv");
    assert!(best_video(&files[..1]).is_none());
}

#[test]
fn an_odd_field_does_not_lose_the_answer() {
    let r: SearchResponse = serde_json::from_str(r#"{"response": {"docs": [
            {"identifier": "a", "title": "A", "year": [1925, 1926], "creator": {"name": "x"}},
            {"identifier": "b", "title": "B"}
        ]}}"#).unwrap();
    assert_eq!(item_for(&r.response.docs[0], None, 0).subtitle.as_deref(), Some("1925"));
    assert_eq!(r.response.docs.len(), 2);
}

#[test]
fn search_docs_read_mixed_field_shapes() {
    let r: SearchResponse = serde_json::from_str(r#"{"response": {"docs": [
            {"identifier": "his_girl_friday", "title": "His Girl Friday", "year": "1940", "runtime": "1:31:44", "description": ["Hilarious. Really."]},
            {"identifier": "two", "title": ["Two"], "year": 1925, "creator": "two"}
        ]}}"#).unwrap();
    let a = item_for(&r.response.docs[0], Some("films"), 2);
    assert_eq!(a.title, "His Girl Friday");
    assert_eq!(a.subtitle.as_deref(), Some("1940"));
    assert_eq!(a.duration_ms, Some(5_504_000));
    assert_eq!(a.action.resolve.as_deref(), Some("play:his_girl_friday"));
    let b = item_for(&r.response.docs[1], None, 0);
    assert_eq!(b.subtitle.as_deref(), Some("1925"));
    // A line that only repeats the title is left out, in any letters and any case.
    let repeats = Doc { identifier: "aelita".into(), title: Some(Text::One("Аэлита".into())), creator: Some(Text::One("АЭЛИТА".into())), ..Default::default() };
    assert_eq!(item_for(&repeats, None, 0).subtitle, None);
}

#[test]
fn an_identifier_appears_once() {
    let r: SearchResponse = serde_json::from_str(r#"{"response": {"docs": [
            {"identifier": "a"}, {"identifier": ""}, {"identifier": "b"}, {"identifier": "a"}
        ]}}"#).unwrap();
    let ids: Vec<String> = unique_docs(r.response.docs).into_iter().map(|d| d.identifier).collect();
    assert_eq!(ids, ["a", "b"]);
}

#[test]
fn an_item_in_two_rows_shows_in_the_first() {
    let doc = |id: &str| Doc { identifier: id.into(), ..Default::default() };
    let mut shown = HashSet::new();
    let films = row_docs(vec![doc("a"), doc("b"), doc("c")], Vec::new, &mut shown, 24);
    let tv = row_docs(vec![doc("b"), doc("d")], || vec![doc("a"), doc("e"), doc("d")], &mut shown, 24);
    let ids = |docs: &[Doc]| docs.iter().map(|d| d.identifier.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&films), ["a", "b", "c"]);
    assert_eq!(ids(&tv), ["d", "e"]);
    let items: Vec<Item> = films.iter().chain(&tv).map(|d| item_for(d, Some("films"), 0)).collect();
    assert_eq!(items.iter().map(|i| &i.id).collect::<HashSet<_>>().len(), 5);
}

use sdk::testing::Host;
use sdk::{HttpResponse, ItemKind, Plugin};

const WANTED: usize = 12;

fn on_day(day: i64) -> RefreshContext {
    RefreshContext { now_ms: day * DAY_MS + 12 * 3_600_000, ..Default::default() }
}

fn docs_json(ids: &[String], total: usize) -> String {
    let docs: Vec<String> = ids.iter().map(|id| format!(r#"{{"identifier": "{id}", "title": "{id}", "year": "1950"}}"#)).collect();
    format!(r#"{{"responseHeader": {{"status": 0}}, "response": {{"numFound": {total}, "start": 0, "docs": [{}]}}}}"#, docs.join(","))
}

/// A collection of `total` well-rated items as archive.org pages it, with an empty page past
/// its end, and its other items for the top-up.
fn shelf(tv: &Host, collection: &str, total: usize) {
    for page in 1..=50 {
        let ids: Vec<String> = ((page - 1) * WANTED..(page * WANTED).min(total)).map(|i| format!("{collection}-{i}")).collect();
        tv.answer(&search_url(&collection_query(collection, true), WANTED, page), &docs_json(&ids, total));
    }
    let more: Vec<String> = (0..WANTED).map(|i| format!("{collection}-more-{i}")).collect();
    tv.answer(&search_url(&collection_query(collection, false), WANTED, 1), &docs_json(&more, 5000));
}

fn archive(tv: &Host) {
    tv.set("per_row", "4");
    shelf(tv, "feature_films", 1092);
    shelf(tv, "classic_cartoons", 400);
    shelf(tv, "classic_tv", 790);
}

/// The other rows as `archive` answers them, and only the films row's top-up.
fn all_but_films(tv: &Host) {
    tv.set("per_row", "4");
    shelf(tv, "classic_cartoons", 400);
    shelf(tv, "classic_tv", 790);
    let more: Vec<String> = (0..WANTED).map(|i| format!("feature_films-more-{i}")).collect();
    tv.answer(&search_url(&collection_query("feature_films", false), WANTED, 1), &docs_json(&more, 5000));
}

fn row(items: &[Item], row: &str) -> Vec<String> {
    items.iter().filter(|i| i.row.as_deref() == Some(row)).map(|i| i.id.trim_start_matches("item:").to_string()).collect()
}

/// The page each id came from, by its place in the collection.
fn pages(ids: &[String]) -> HashSet<usize> {
    ids.iter().filter_map(|id| id.rsplit('-').next()?.parse::<usize>().ok()).map(|i| i / WANTED + 1).collect()
}

fn page_of(url: &str) -> usize {
    url.split("&page=").nth(1).and_then(|p| p.split('&').next()).and_then(|p| p.parse().ok()).unwrap()
}

#[test]
fn a_row_is_drawn_once_a_day() {
    let tv = Host::of::<Archive>();
    archive(&tv);
    let first = Archive::refresh(&on_day(20_000)).unwrap();
    assert_eq!(tv.requests().len(), 3, "one page for each row");
    let films = row(&first, "films");
    assert_eq!(films.len(), 4);
    let page = pages(&films);
    assert_eq!(page.len(), 1, "{films:?}");
    assert!(page.iter().all(|p| (1..=480 / WANTED).contains(p)), "{page:?}");
    assert!(tv.kept("draw:films").is_some());

    // A later refresh the same day shows the same tiles and asks archive.org nothing.
    let again = Archive::refresh(&RefreshContext { now_ms: 20_000 * DAY_MS + 23 * 3_600_000, ..Default::default() }).unwrap();
    assert_eq!(tv.requests().len(), 3);
    assert_eq!(again.iter().map(|i| &i.id).collect::<Vec<_>>(), first.iter().map(|i| &i.id).collect::<Vec<_>>());

    // Each new day draws again, and over a week the row shows more than one part of the collection.
    let mut seen = page;
    for day in 20_001..20_008 {
        let before = tv.requests().len();
        let items = Archive::refresh(&on_day(day)).unwrap();
        assert_eq!(tv.requests().len(), before + 3);
        seen.extend(pages(&row(&items, "films")));
    }
    assert!(seen.len() > 3, "{seen:?}");
}

#[test]
fn a_day_starts_at_midnight_on_the_tv() {
    let tv = Host::of::<Archive>();
    archive(&tv);
    Archive::refresh(&RefreshContext { now_ms: 20_000 * DAY_MS + 22 * 3_600_000, utc_offset_minutes: 0, ..Default::default() }).unwrap();
    // 23:00 UTC is already the next day two hours east of it.
    Archive::refresh(&RefreshContext { now_ms: 20_000 * DAY_MS + 23 * 3_600_000, utc_offset_minutes: 120, ..Default::default() }).unwrap();
    assert_eq!(tv.requests().len(), 6);
}

#[test]
fn a_failed_draw_keeps_the_last_one_until_the_next_refresh() {
    let kept: Vec<(String, Vec<u8>)>;
    let shown;
    {
        let tv = Host::of::<Archive>();
        archive(&tv);
        shown = Archive::refresh(&on_day(20_000)).unwrap();
        kept = ["draw:films", "draw:cartoons", "draw:tv"].iter().map(|k| (k.to_string(), tv.kept(k).unwrap())).collect();
    }
    let tv = Host::of::<Archive>();
    tv.set("per_row", "4");
    for (k, v) in &kept {
        tv.keep(k, v);
    }
    for (collection, slow) in [("feature_films", true), ("classic_cartoons", false), ("classic_tv", true)] {
        for page in 1..=50 {
            let url = search_url(&collection_query(collection, true), WANTED, page);
            if slow {
                tv.fail("GET", &url, "archive.org did not answer in time");
            } else {
                tv.answer_with("GET", &url, HttpResponse { status: 503, body: "Service Unavailable".into(), ..Default::default() });
            }
        }
    }
    let next_day = Archive::refresh(&on_day(20_001)).unwrap();
    assert_eq!(next_day.iter().map(|i| &i.id).collect::<Vec<_>>(), shown.iter().map(|i| &i.id).collect::<Vec<_>>());
    assert_eq!(tv.kept("draw:films").unwrap(), kept[0].1, "the failed day is not kept as drawn");

    // Once archive.org answers again, the next refresh that day draws anew.
    drop(tv);
    let tv = Host::of::<Archive>();
    for (k, v) in &kept {
        tv.keep(k, v);
    }
    archive(&tv);
    Archive::refresh(&on_day(20_001)).unwrap();
    assert_eq!(tv.requests().len(), 3);
    let draw: Draw = serde_json::from_slice(&tv.kept("draw:films").unwrap()).unwrap();
    assert_eq!(draw.day, 20_001);
}

#[test]
fn with_nothing_drawn_a_failure_is_said() {
    let tv = Host::of::<Archive>();
    for (_, _, _, collection, _) in ROWS {
        for page in 1..=50 {
            tv.answer_with("GET", &search_url(&collection_query(collection, true), 32, page), HttpResponse { status: 503, ..Default::default() });
        }
    }
    let e = Archive::refresh(&on_day(20_000)).unwrap_err();
    assert!(e.contains("Internet Archive"), "{e}");
    assert!(tv.kept("draw:films").is_none());
}

#[test]
fn an_older_lounge_draws_by_the_day() {
    let draw_on = |day: i64| {
        let tv = Host::of::<Archive>();
        tv.lounge(None);
        archive(&tv);
        row(&Archive::refresh(&on_day(day)).unwrap(), "films")
    };
    assert_eq!(draw_on(20_000), draw_on(20_000));
    let week: HashSet<usize> = (20_000..20_007).flat_map(|d| pages(&draw_on(d))).collect();
    assert!(week.len() > 3, "{week:?}");
}

#[test]
fn a_small_collection_shows_its_one_page_topped_up() {
    let tv = Host::of::<Archive>();
    archive(&tv);
    tv.set("cartoons_collection", "fleischer");
    shelf(&tv, "fleischer", 5);
    tv.answer("https://archive.org/metadata/fleischer", r#"{"metadata": {"identifier": "fleischer", "title": "Fleischer Studios"}}"#);
    let items = Archive::refresh(&on_day(20_000)).unwrap();
    let cartoons = row(&items, "cartoons");
    assert_eq!(cartoons.len(), 4);
    assert!(cartoons.iter().all(|id| id.starts_with("fleischer-")));
    let asked: Vec<usize> = tv.requests().iter().filter(|r| r.url.contains("fleischer") && r.url.contains("avg_rating")).map(|r| page_of(&r.url)).collect();
    // Not knowing its size, the first draw may guess a page past its end, then takes page 1.
    assert!(asked.len() <= 2 && asked.last() == Some(&1), "{asked:?}");
    assert!(tv.requests().iter().any(|r| r.url.contains("fleischer") && !r.url.contains("avg_rating") && r.url.contains("advancedsearch")), "the short row is topped up");

    // The next day it already knows the collection has one page.
    let before = tv.requests().len();
    Archive::refresh(&on_day(20_001)).unwrap();
    let asked: Vec<usize> = tv.requests()[before..].iter().filter(|r| r.url.contains("fleischer") && r.url.contains("avg_rating")).map(|r| page_of(&r.url)).collect();
    assert_eq!(asked, [1]);
}

#[test]
fn a_row_pointed_elsewhere_is_named_after_its_collection() {
    let tv = Host::of::<Archive>();
    archive(&tv);
    tv.set("films_collection", "silent_films");
    shelf(&tv, "silent_films", 300);
    tv.fail("GET", "https://archive.org/metadata/silent_films", "archive.org did not answer in time");
    tv.answer("https://archive.org/metadata/silent_films", r#"{"files": [], "metadata": {"identifier": "silent_films", "title": "Silent Films", "mediatype": "collection"}}"#);
    let titled = |items: &[Item]| items.iter().filter(|i| i.kind == ItemKind::Row).map(|i| (i.id.clone(), i.title.clone())).collect::<Vec<_>>();

    // Without an answer the manifest's title stands, and the next refresh asks again.
    assert!(titled(&Archive::refresh(&on_day(20_000)).unwrap()).is_empty());
    let items = Archive::refresh(&on_day(20_000)).unwrap();
    assert_eq!(titled(&items), [("films".to_string(), "Silent Films".to_string())]);
    assert_eq!(items[0].kind, ItemKind::Row);
    let asked = |tv: &Host| tv.requests().iter().filter(|r| r.url.contains("/metadata/")).count();
    assert_eq!(asked(&tv), 2);

    // Kept, it costs no fetch, even on a new day.
    let items = Archive::refresh(&on_day(20_001)).unwrap();
    assert_eq!(titled(&items).len(), 1);
    assert_eq!(asked(&tv), 2);

    // Back on the default collection, the manifest's title is the row's again.
    tv.set("films_collection", "feature_films");
    assert!(titled(&Archive::refresh(&on_day(20_001)).unwrap()).is_empty());
}

#[test]
fn items_carry_their_year_genres_and_summary() {
    let r: SearchResponse = serde_json::from_str(r#"{"response": {"numFound": 1, "docs": [
            {"identifier": "Pygmalion", "title": "Pygmalion", "year": "1938", "subject": ["Comedy", "Drama", "Romance", "Wendy Hiller", "Leslie Howard", "comedy"],
             "description": "Loosely based on the Greek myth &quot;Pygmalion&quot;. The snobbish &amp; intellectual Professor Higgins makes a bet."},
            {"identifier": "his_girl_friday", "title": "His Girl Friday", "year": "1940-01-18", "subject": "romance;comedy"},
            {"identifier": "odd", "title": "Odd", "year": "c. 1930", "subject": "Leslie Howard"}
        ]}}"#).unwrap();
    let a = item_for(&r.response.docs[0], None, 0);
    assert_eq!(a.year, Some(1938));
    assert_eq!(a.genres, ["Comedy", "Drama", "Romance"]);
    assert_eq!(a.summary.as_deref(), Some("Loosely based on the Greek myth \"Pygmalion\". The snobbish & intellectual Professor Higgins makes a bet."));
    assert_eq!(a.subtitle.as_deref(), Some("1938"));
    let b = item_for(&r.response.docs[1], None, 0);
    assert_eq!((b.year, b.genres.as_slice(), b.summary.as_deref()), (Some(1940), &["Romance".to_string(), "Comedy".to_string()][..], None));
    let c = item_for(&r.response.docs[2], None, 0);
    assert_eq!((c.year, c.genres.len()), (None, 0));
}

#[test]
fn a_draw_fits_in_one_value() {
    let tv = Host::of::<Archive>();
    tv.set("per_row", "60");
    let long = format!("<p>{}</p>", "A very long description of a film that goes on. ".repeat(400));
    for (_, _, _, collection, _) in ROWS {
        for page in 1..=50 {
            let docs: Vec<String> = (0..68).map(|i| format!(r#"{{"identifier": "{collection}-{page}-{i}", "description": {long:?}, "subject": {:?}}}"#, vec!["drama"; 200])).collect();
            tv.answer(&search_url(&collection_query(collection, true), 68, page), &format!(r#"{{"response": {{"numFound": 3400, "docs": [{}]}}}}"#, docs.join(",")));
        }
    }
    let items = Archive::refresh(&on_day(20_000)).unwrap();
    assert_eq!(row(&items, "films").len(), 60);
    assert!(tv.kept("draw:films").unwrap().len() < STORED_VALUE);
    let again = Archive::refresh(&on_day(20_000)).unwrap();
    assert_eq!(again, items);
}

#[test]
fn every_stored_field_is_cut_to_what_tiles_use() {
    let tv = Host::of::<Archive>();
    all_but_films(&tv);
    let crowd = serde_json::to_string(&vec!["Somebody Else Entirely"; 15_000]).unwrap();
    let years = serde_json::to_string(&vec![1950; 20_000]).unwrap();
    let odd = format!(
        r#"{{"identifier": "odd", "title": {:?}, "creator": {crowd}, "year": {years}, "runtime": {:?}, "description": "Short."}}"#,
        "Title ".repeat(20_000),
        "9".repeat(50_000)
    );
    for page in 1..=50 {
        tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &format!(r#"{{"response": {{"numFound": 1092, "docs": [{odd}]}}}}"#));
    }
    let items = Archive::refresh(&on_day(20_000)).unwrap();
    let kept = tv.kept("draw:films").expect("the draw is kept");
    assert!(kept.len() < 2_000, "{}", kept.len());
    let film = items.iter().find(|i| i.id == "item:odd").unwrap();
    assert_eq!(film.year, Some(1950));
    assert_eq!(film.subtitle.as_deref(), Some("1950, Somebody Else Entirely"));
    assert_eq!(Archive::refresh(&on_day(20_000)).unwrap(), items);
}

#[test]
fn a_draw_too_big_to_keep_is_not_kept() {
    let tv = Host::of::<Archive>();
    let huge = Doc { identifier: "x".into(), description: Some(Text::One("x".repeat(STORED_VALUE))), ..Default::default() };
    let draw = Draw { day: 1, collection: "feature_films".into(), wanted: 32, total: 1, docs: vec![huge] };
    assert!(!keep_draw("draw:films", &draw));
    assert!(tv.kept("draw:films").is_none());
    assert!(tv.logs().iter().any(|l| l.contains("too big to keep")), "{:?}", tv.logs());
}

#[test]
fn an_empty_answer_keeps_the_last_draw() {
    let kept;
    let shown;
    {
        let tv = Host::of::<Archive>();
        archive(&tv);
        shown = row(&Archive::refresh(&on_day(20_000)).unwrap(), "films");
        kept = tv.kept("draw:films").unwrap();
    }
    let tv = Host::of::<Archive>();
    all_but_films(&tv);
    tv.keep("draw:films", &kept);
    for page in 1..=50 {
        tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &docs_json(&[], 0));
    }
    let items = Archive::refresh(&on_day(20_001)).unwrap();
    assert_eq!(row(&items, "films"), shown);
    assert_eq!(tv.kept("draw:films").unwrap(), kept);
}

#[test]
fn an_empty_first_draw_is_not_kept() {
    let tv = Host::of::<Archive>();
    all_but_films(&tv);
    for page in 1..=50 {
        tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &docs_json(&[], 0));
    }
    let items = Archive::refresh(&on_day(20_000)).unwrap();
    assert!(row(&items, "films").iter().all(|id| id.starts_with("feature_films-more-")));
    assert!(tv.kept("draw:films").is_none());
    let before = tv.requests().len();
    Archive::refresh(&on_day(20_000)).unwrap();
    assert!(tv.requests()[before..].iter().any(|r| r.url.contains("feature_films") && r.url.contains("avg_rating")), "the next refresh draws again");
}

#[test]
fn a_stored_description_is_read_as_markup_once() {
    let tv = Host::of::<Archive>();
    all_but_films(&tv);
    let doc = r#"{"identifier": "night", "title": "Night", "description": "&amp;lt;b&amp;gt; falls &lt;i&gt;slowly&lt;/i&gt;."}"#;
    for page in 1..=50 {
        tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &format!(r#"{{"response": {{"numFound": 1092, "docs": [{doc}]}}}}"#));
    }
    let summary = |items: Vec<Item>| items.into_iter().find(|i| i.id == "item:night").and_then(|i| i.summary);
    let first = summary(Archive::refresh(&on_day(20_000)).unwrap());
    assert_eq!(first.as_deref(), Some("&lt;b&gt; falls <i>slowly</i>."));
    assert_eq!(summary(Archive::refresh(&on_day(20_000)).unwrap()), first);
}

#[test]
fn a_long_text_is_cut_between_words() {
    let long = "An extraordinarily long opening without any sentence end that runs well past the room a tile has for it";
    let cut = first_sentence(long);
    assert!(cut.ends_with('…'), "{cut}");
    assert!(long.starts_with(cut.trim_end_matches('…')));
    assert!(long[cut.trim_end_matches('…').len()..].starts_with(' '), "{cut}");
    assert_eq!(first_sentence("Short and whole"), "Short and whole");
    assert_eq!(first_sentence("One sentence. And another."), "One sentence.");
    // Letters are counted, however many bytes each takes.
    assert_eq!(first_sentence(&"é".repeat(80)), "é".repeat(80));
    assert_eq!(first_sentence(&"é".repeat(81)), "é".repeat(80) + "…");
    assert_eq!(first_sentence(&"слово ".repeat(20)), format!("{}…", "слово ".repeat(13).trim_end()));
    assert_eq!(clip("one two\u{a0}three", 12), "one two…");
    assert_eq!(clip("one two\nthree", 11), "one two…");
    assert_eq!(clip("one\ttwo", 7), "one\ttwo");
    assert_eq!(first_sentence("一部老电影。黑白片。"), "一部老电影。");
    assert_eq!(clip("1937 年的老电影马路天使", 9), "1937 年的老电…");
}

#[test]
fn markup_never_reaches_a_tile() {
    let d = Doc { identifier: "x".into(), title: Some(Text::One("X".into())), description: Some(Text::One("<p>Four <b>Chaplin</b> shorts &amp; more.</p>\n<p>On <a href=\"http://imdb.com/\">its IMDb page</a>.</p>".into())), ..Default::default() };
    let item = item_for(&d, None, 0);
    assert_eq!(item.subtitle.as_deref(), Some("Four Chaplin shorts & more."));
    assert_eq!(item.summary.as_deref(), Some("Four Chaplin shorts & more. On its IMDb page."));
}

#[test]
fn plain_text_keeps_only_what_a_person_should_read() {
    let cases = [
        ("<p>Four <b>Chaplin</b> shorts &amp; more.</p><p>Fine.</p>", "Four Chaplin shorts & more. Fine."),
        ("x<y and b>c", "x<y and b>c"),
        ("a < b and c > d", "a < b and c > d"),
        ("<a", "<a"),
        ("a&#0;b&#7;c&#27;d", "abcd"),
        ("raw\u{7}bell\u{1b}[31m", "rawbell[31m"),
        ("left&#8238;right\u{202e}x\u{2066}y&#x2069;z", "leftrightxyz"),
        ("<script>alert('x')</script>Film<style>p { color: red }</style> night", "Film night"),
        ("<SCRIPT type=\"text/javascript\">a > b</SCRIPT>after", "after"),
        ("before<script>never closed", "before"),
        ("<!-- a > b -->text", "text"),
        ("<!-- never closed", "<!-- never closed"),
        ("<!DOCTYPE html><html><body>Hi</body></html>", "Hi"),
        ("&lt;b&gt;bold&lt;/b&gt;", "<b>bold</b>"),
        ("&amp;lt;b&amp;gt;", "&lt;b&gt;"),
        ("Amos & Andy; and &bogus; &#xZZ;", "Amos & Andy; and &bogus; &#xZZ;"),
        ("tab\there\u{a0}nbsp\r\nline", "tab here nbsp line"),
        ("<br/>Line<br />two", "Line two"),
        ("<p class=MsoNormal>In <st1:place>Paris</st1:place>.<o:p></o:p></p>", "In Paris."),
        ("<custom-tag>Inside</custom-tag> out", "Inside out"),
        ("<section><article>A</article></section><wbr>B<nobr>C</nobr><label>D</label>", "A BCD"),
        ("<noscript>E</noscript><figure>F</figure><video><source src=x>G</video>", "E F G"),
        ("<a title=\"a > b\" href=x>t</a>", "t"),
        ("<a title='it\"s > here' href=x>t</a>", "t"),
        ("<user> wrote to <john@example.com>", "<user> wrote to <john@example.com>"),
        ("<a title=\"never closed>t</a> and <b>bold</b>", "t and bold"),
    ];
    for (input, want) in cases {
        assert_eq!(plain_text(input), want, "{input:?}");
    }
}

#[test]
fn plain_text_takes_linear_time() {
    for unit in ["<a", "<a ", "&", "<!--", "<p", "<script>", "<a title=\"", "<a title=\"x\" "] {
        let text = unit.repeat((1 << 20) / unit.len());
        let started = std::time::Instant::now();
        let _ = plain_text(&text);
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "{unit:?} took {:?}", started.elapsed());
    }
}

#[test]
fn items_per_row_has_bounds() {
    let m = <Archive as sdk::Plugin>::manifest();
    let s = m.settings.iter().find(|s| s.key == "per_row").unwrap();
    assert_eq!((s.min, s.max), (Some(4.0), Some(60.0)));
}

#[test]
fn the_web_copy_beats_the_upload() {
    // An uploaded MP4 of any codec, and archive.org's own h.264 copy of it.
    let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "Planet.ia.mp4", "format": "h.264 IA", "source": "derivative"},
            {"name": "Planet.mp4", "format": "MPEG4", "source": "original"}
        ]"#).unwrap();
    assert_eq!(best_video(&files).unwrap().name, "Planet.ia.mp4");
    let parts: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "Part 2.mp4", "format": "h.264 MPEG4"},
            {"name": "Part 1.mp4", "format": "h.264 MPEG4"},
            {"name": "Part 1.ogv", "format": "Ogg Video"}
        ]"#).unwrap();
    assert_eq!(best_video(&parts).unwrap().name, "Part 1.mp4");
}

#[test]
fn queries_are_quoted_and_encoded() {
    let q = collection_query("feature_films", true);
    assert!(q.starts_with("collection:feature_films AND mediatype:movies AND NOT (subject:(sex OR "));
    assert!(q.ends_with(") AND avg_rating:[4 TO 5] AND num_reviews:[3 TO 100000]"));
    assert_eq!(quote("night of the living dead"), "\"night of the living dead\"");
    assert_eq!(title_query("Night of the Liv").as_deref(), Some("title:(night AND of AND the AND liv*)"));
    assert_eq!(title_query("Alien: (1979) OR x").as_deref(), Some("title:(alien AND 1979 AND or AND x)"));
    assert_eq!(title_query(" ( ) "), None);
    assert_eq!(sdk::url_encode_plus("a b:c"), "a+b%3Ac");
    assert_eq!(encode_path("his girl friday.mp4"), "his%20girl%20friday.mp4");
}
