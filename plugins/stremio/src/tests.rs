use super::*;

fn library(json: &str) -> Vec<LibraryItem> {
    parse_items(&serde_json::from_str::<Vec<&RawValue>>(json).unwrap())
}

fn ok(body: String) -> sdk::HttpResponse {
    sdk::HttpResponse { status: 200, body, ..Default::default() }
}

/// Stremio's list of these library entries, each with when it last changed.
fn listing(entries: &[String]) -> sdk::HttpResponse {
    let listed: Vec<String> = library(&format!("[{}]", entries.join(","))).iter().map(|it| format!(r#"["{}",{}]"#, it.id, it.modified_ms().unwrap_or(0))).collect();
    ok(format!(r#"{{"result":[{}]}}"#, listed.join(",")))
}

fn handed_over(entries: &[String]) -> sdk::HttpResponse {
    ok(format!(r#"{{"result":[{}]}}"#, entries.join(",")))
}

/// Has Stremio list `entries` as the library and hand over all of them whatever is asked for.
fn serve(tv: &sdk::testing::Host, entries: &[String]) {
    tv.answer_with("POST", &format!("{API}/datastoreMeta"), listing(entries)).answer_with("POST", &format!("{API}/datastoreGet"), handed_over(entries));
}

/// The ids each request for library items asked for, in the order the requests were made.
fn asked_for(tv: &sdk::testing::Host) -> Vec<Vec<String>> {
    let ids = |r: &HttpRequest| serde_json::from_str::<serde_json::Value>(r.body.as_deref().unwrap()).unwrap()["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect();
    tv.requests().iter().filter(|r| r.url.ends_with("/datastoreGet")).map(ids).collect()
}

fn signed_in() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Stremio>();
    tv.at(parse_iso8601("2026-10-20T00:00:00Z").unwrap()).set("new_episodes", "false");
    tv.keep(OWNER_KEY, LINKED).keep(KEY_KEY, "k");
    tv
}

fn refreshed() -> Vec<Item> {
    <Stremio as sdk::Plugin>::refresh(&RefreshContext { now_ms: host::now_ms(), ..Default::default() }).unwrap()
}

/// A film in the library, last changed `minutes` after midnight on 1 October, and paused when `paused`.
fn film(n: usize, minutes: usize, paused: bool) -> String {
    let at = format!("2026-10-01T{:02}:{:02}:00Z", minutes / 60, minutes % 60);
    format!(r#"{{"_id":"tt{n}","name":"Film {n}","type":"movie","removed":false,"temp":false,"_ctime":"2026-01-01T00:00:00Z","_mtime":"{at}","state":{{"timeOffset":{},"duration":6000000}}}}"#, if paused { 600_000 } else { 0 })
}

fn ids(items: &[Item], prefix: &str) -> Vec<String> {
    items.iter().filter_map(|it| it.id.strip_prefix(prefix)).map(str::to_string).collect()
}

#[test]
fn a_library_that_has_not_changed_is_not_read_again() {
    let tv = signed_in();
    let entries: Vec<String> = (0..5).map(|n| film(n, n, n % 2 == 0)).collect();
    serve(&tv, &entries);
    let first = refreshed();
    assert_eq!((ids(&first, "resume:"), ids(&first, "lib:")), (vec!["tt4", "tt2", "tt0"].into_iter().map(String::from).collect(), vec!["tt4", "tt3", "tt2", "tt1", "tt0"].into_iter().map(String::from).collect::<Vec<_>>()));
    assert_eq!(asked_for(&tv), [["tt0", "tt1", "tt2", "tt3", "tt4"]]);
    // The next refresh asks what has changed, and nothing has.
    assert_eq!(refreshed(), first);
    let of_stremio: Vec<String> = tv.requests().iter().filter_map(|r| r.url.strip_prefix(API).map(str::to_string)).collect();
    assert_eq!(of_stremio, ["/datastoreMeta", "/datastoreGet", "/datastoreMeta"]);
    assert!(tv.logs().iter().any(|line| line == "info: 5 items in the library, 3 to continue, 0 with a new episode, 5 listed"), "{:?}", tv.logs());
}

#[test]
fn only_what_changed_in_the_library_is_asked_for() {
    let tv = signed_in();
    let mut entries: Vec<String> = (0..5).map(|n| film(n, n, n % 2 == 0)).collect();
    let before = entries.clone();
    // Film 1 is paused later that day, and film 4 is finished.
    entries[1] = film(1, 600, true);
    entries[4] = film(4, 601, false);
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&before)).answer_with("POST", &api("datastoreMeta"), listing(&entries));
    tv.answer_with("POST", &api("datastoreGet"), handed_over(&before)).answer_with("POST", &api("datastoreGet"), handed_over(&[entries[1].clone(), entries[4].clone()]));
    refreshed();
    let second = refreshed();
    assert_eq!(asked_for(&tv)[1], ["tt1", "tt4"]);
    assert_eq!(ids(&second, "resume:"), ["tt1", "tt2", "tt0"]);
    assert_eq!(ids(&second, "lib:"), ["tt4", "tt1", "tt3", "tt2", "tt0"]);
}

/// The library's lists as they are when every item is read at once.
fn lists_of(entries: &[String]) -> (Vec<String>, Vec<String>) {
    let items = library(&format!("[{}]", entries.join(",")));
    let list = |list: List, most: usize| {
        let mut of: Vec<&LibraryItem> = items.iter().filter(|it| list.holds(it)).collect();
        of.sort_by(|a, b| list.place(b).cmp(&list.place(a)).then_with(|| a.id.cmp(&b.id)));
        of.iter().take(most).map(|it| it.id.clone()).collect::<Vec<_>>()
    };
    (list(List::Watching, RESUME_ITEMS), list(List::Saved, LIBRARY_ITEMS))
}

#[test]
fn a_long_library_is_read_in_parts_and_little_of_it_is_kept() {
    let tv = signed_in();
    // Most of it arrived at one moment, as an import leaves it, and every seventh film is paused.
    let entries: Vec<String> = (0..2_500).map(|n| film(n, if n % 3 == 0 { n % 1_440 } else { 7 }, n % 7 == 0)).collect();
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&entries));
    for part in entries.chunks(READ_AT_ONCE) {
        tv.answer_with("POST", &api("datastoreGet"), handed_over(part));
    }
    let items = refreshed();
    assert_eq!(asked_for(&tv).iter().map(Vec::len).collect::<Vec<_>>(), [1_000, 1_000, 500]);
    assert_eq!((ids(&items, "resume:"), ids(&items, "lib:")), lists_of(&entries));
    let kept: KeptLibrary = serde_json::from_slice(&tv.kept(LIBRARY_KEY).unwrap()).unwrap();
    assert!(kept.items.len() <= List::ALL.into_iter().map(List::kept).sum::<usize>(), "{}", kept.items.len());
    assert_eq!(tv.kept(&seen_key(0)).unwrap().len(), 2_500 * 8);
    // Nothing has changed, so nothing is read again.
    assert_eq!(refreshed(), items);
    assert_eq!(asked_for(&tv).len(), 3);
}

#[test]
fn a_list_that_runs_short_has_the_library_read_from_the_start() {
    let tv = signed_in();
    tv.set("library", "false");
    // Forty films are paused, more than are kept of them.
    let mut entries: Vec<String> = (0..40).map(|n| film(n, n, true)).collect();
    let before = entries.clone();
    // The fourteen paused last are finished, which leaves fewer of those kept than the home shows.
    for n in 26..40 {
        entries[n] = film(n, 700 + n, false);
    }
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&before)).answer_with("POST", &api("datastoreMeta"), listing(&entries));
    tv.answer_with("POST", &api("datastoreGet"), handed_over(&before)).answer_with("POST", &api("datastoreGet"), handed_over(&entries[26..])).answer_with("POST", &api("datastoreGet"), handed_over(&entries));
    assert_eq!(ids(&refreshed(), "resume:"), lists_of(&before).0);
    let second = refreshed();
    assert_eq!(asked_for(&tv).iter().map(Vec::len).collect::<Vec<_>>(), [40, 14, 40]);
    assert_eq!(ids(&second, "resume:"), lists_of(&entries).0);
    assert_eq!(ids(&second, "resume:").len(), 24);
}

#[test]
fn a_library_emptied_or_handed_over_oddly_is_still_read_right() {
    let tv = signed_in();
    let entries: Vec<String> = (0..40).map(|n| film(n, n, true)).collect();
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&entries)).answer_with("POST", &api("datastoreMeta"), listing(&entries[..2])).answer_with("POST", &api("datastoreMeta"), listing(&[]));
    // The first answer holds an item twice, and the second one that was not asked for.
    let twice: Vec<String> = entries.iter().chain(&entries[..1]).cloned().collect();
    tv.answer_with("POST", &api("datastoreGet"), handed_over(&twice)).answer_with("POST", &api("datastoreGet"), handed_over(&entries[..3]));
    assert_eq!(ids(&refreshed(), "lib:").len(), 40);
    // All but two have gone from the library, so it is read from the start.
    assert_eq!(ids(&refreshed(), "lib:"), ["tt1", "tt0"]);
    assert_eq!(asked_for(&tv).iter().map(Vec::len).collect::<Vec<_>>(), [40, 2]);
    assert!(refreshed().is_empty());
    assert_eq!(tv.kept(&seen_key(0)), None);
    assert!(refreshed().is_empty());
    assert_eq!(tv.logs().iter().filter(|line| line.contains("from the start")).count(), 1, "{:?}", tv.logs());
}

#[test]
fn a_very_long_library_is_read_over_more_than_one_refresh() {
    let tv = signed_in();
    let entries: Vec<String> = (0..MOST_READS * READ_AT_ONCE + 500).map(|n| film(n, n % 1_440, n % 97 == 0)).collect();
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&entries));
    for part in entries.chunks(READ_AT_ONCE) {
        tv.answer_with("POST", &api("datastoreGet"), handed_over(part));
    }
    let refresh = || <Stremio as sdk::Plugin>::refresh(&RefreshContext { now_ms: host::now_ms(), ..Default::default() });
    assert_eq!(refresh().unwrap_err(), host::BUDGET_SPENT);
    assert_eq!(asked_for(&tv).len(), MOST_READS);
    let items = refresh().unwrap();
    assert_eq!(asked_for(&tv).last().unwrap().len(), 500);
    assert_eq!((ids(&items, "resume:"), ids(&items, "lib:")), lists_of(&entries));
}

#[test]
fn an_item_an_answer_leaves_out_is_asked_for_again_and_what_was_kept_of_it_stays() {
    let tv = signed_in();
    let mut entries: Vec<String> = (0..3).map(|n| film(n, n, true)).collect();
    let before = entries.clone();
    entries[0] = film(0, 600, true);
    entries[1] = film(1, 601, true);
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&before)).answer_with("POST", &api("datastoreMeta"), listing(&entries));
    // The second answer is empty, and the third holds one of the two and an entry that cannot be read.
    tv.answer_with("POST", &api("datastoreGet"), handed_over(&before))
        .answer_with("POST", &api("datastoreGet"), handed_over(&[]))
        .answer_with("POST", &api("datastoreGet"), handed_over(&[entries[1].clone(), r#"{"_id":"tt0","name":7}"#.to_string()]));
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2", "tt1", "tt0"]);
    // Nothing came, so the rows stay as they were and both are asked for again.
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2", "tt1", "tt0"]);
    // An entry that came and cannot be read is left out, and is not asked for at every refresh.
    assert_eq!(ids(&refreshed(), "resume:"), ["tt1", "tt2"]);
    assert_eq!(ids(&refreshed(), "resume:"), ["tt1", "tt2"]);
    assert_eq!(asked_for(&tv), [vec!["tt0", "tt1", "tt2"], vec!["tt0", "tt1"], vec!["tt0", "tt1"]]);
    assert!(tv.logs().iter().any(|line| line == "warn: 0 library entries could not be read, and 2 that were asked for did not come and are asked for again"), "{:?}", tv.logs());
}

#[test]
fn the_library_is_read_whole_where_stremio_will_not_list_it() {
    let entries: Vec<String> = (0..5).map(|n| film(n, n, n % 2 == 0)).collect();
    let api = |path: &str| format!("{API}/{path}");
    for refusal in [sdk::HttpResponse { status: 500, ..Default::default() }, ok(r#"{"error":{"code":7,"message":"no such method"}}"#.into()), ok("not what was asked for".into())] {
        let tv = signed_in();
        tv.answer_with("POST", &api("datastoreMeta"), refusal).answer_with("POST", &api("datastoreGet"), handed_over(&entries));
        let items = refreshed();
        assert_eq!((ids(&items, "resume:"), ids(&items, "lib:")), lists_of(&entries));
        let whole: serde_json::Value = serde_json::from_str(tv.requests().iter().find(|r| r.url.ends_with("/datastoreGet")).unwrap().body.as_deref().unwrap()).unwrap();
        assert_eq!((&whole["all"], whole["ids"].as_array().map(Vec::len)), (&serde_json::json!(true), Some(0)));
        // Nothing of it is kept, so the next refresh asks for the list again.
        assert_eq!(tv.kept(LIBRARY_KEY), None);
        assert!(tv.logs().iter().any(|line| line.contains("reading it whole")), "{:?}", tv.logs());
    }
    // With no connection the one request would fare no better.
    let tv = signed_in();
    tv.fail("POST", &api("datastoreMeta"), "Nothing answered at https://api.strem.io/api/datastoreMeta.");
    assert_eq!(<Stremio as sdk::Plugin>::refresh(&tv.context()).unwrap_err(), "Stremio didn't answer. Check the TV's internet connection, then try again.");
    assert_eq!(tv.requests().len(), 1);
}

#[test]
fn a_read_that_stops_part_way_goes_on_from_there() {
    let tv = signed_in();
    let entries: Vec<String> = (0..1_200).map(|n| film(n, n, n % 7 == 0)).collect();
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&entries));
    tv.answer_with("POST", &api("datastoreGet"), handed_over(&entries[..1_000])).fail("POST", &api("datastoreGet"), "Nothing answered at https://api.strem.io/api/datastoreGet.").answer_with("POST", &api("datastoreGet"), handed_over(&entries[1_000..]));
    let refresh = || <Stremio as sdk::Plugin>::refresh(&RefreshContext { now_ms: host::now_ms(), ..Default::default() });
    assert_eq!(refresh().unwrap_err(), "Stremio didn't answer. Check the TV's internet connection, then try again.");
    let items = refresh().unwrap();
    assert_eq!(asked_for(&tv).iter().map(Vec::len).collect::<Vec<_>>(), [1_000, 200, 200]);
    assert_eq!((ids(&items, "resume:"), ids(&items, "lib:")), lists_of(&entries));
}

#[test]
fn an_answer_too_large_is_asked_for_in_halves() {
    let tv = signed_in();
    let entries: Vec<String> = (0..4).map(|n| film(n, n, true)).collect();
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&entries));
    tv.fail("POST", &api("datastoreGet"), "The server at https://api.strem.io/api/datastoreGet sent too much: the body is larger than 8 MB.").answer_with("POST", &api("datastoreGet"), handed_over(&entries[..2])).answer_with("POST", &api("datastoreGet"), handed_over(&entries[2..]));
    assert_eq!(ids(&refreshed(), "resume:"), ["tt3", "tt2", "tt1", "tt0"]);
    assert_eq!(asked_for(&tv).iter().map(Vec::len).collect::<Vec<_>>(), [4, 2, 2]);
}

#[test]
fn another_sign_in_reads_its_own_library_and_a_forgotten_one_is_made_again() {
    let tv = signed_in();
    tv.set("email", "a@b.c").set("password", "pw").keep(OWNER_KEY, "a@b.c");
    let (mine, theirs) = ([film(1, 1, true)], [film(2, 1, true)]);
    let api = |path: &str| format!("{API}/{path}");
    // Stremio has forgotten the sign-in by the second refresh, and takes the new one.
    tv.answer_with("POST", &api("datastoreMeta"), listing(&mine)).answer_with("POST", &api("datastoreMeta"), ok(r#"{"error":{"code":1,"message":"Session does not exist"}}"#.into())).answer_with("POST", &api("datastoreMeta"), listing(&theirs));
    tv.answer_with("POST", &api("datastoreGet"), handed_over(&mine)).answer_with("POST", &api("datastoreGet"), handed_over(&theirs));
    tv.answer_with("POST", &api("login"), ok(r#"{"result":{"authKey":"k2"}}"#.into()));
    assert_eq!(ids(&refreshed(), "resume:"), ["tt1"]);
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2"]);
    assert_eq!(tv.kept(KEY_KEY).as_deref(), Some(b"k2".as_slice()));
    // What was kept of the first library is gone with its sign-in.
    let kept: KeptLibrary = serde_json::from_slice(&tv.kept(LIBRARY_KEY).unwrap()).unwrap();
    assert_eq!(kept.items.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["tt2"]);
}

#[test]
fn marks_written_without_the_items_they_stand_for_are_not_believed() {
    let tv = signed_in();
    let before: Vec<String> = (0..3).map(|n| film(n, n, true)).collect();
    let mut entries = before.clone();
    entries[0] = film(0, 600, false);
    let api = |path: &str| format!("{API}/{path}");
    tv.answer_with("POST", &api("datastoreMeta"), listing(&before)).answer_with("POST", &api("datastoreMeta"), listing(&entries));
    tv.answer_with("POST", &api("datastoreGet"), handed_over(&before)).answer_with("POST", &api("datastoreGet"), handed_over(&entries[..1])).answer_with("POST", &api("datastoreGet"), handed_over(&entries));
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2", "tt1", "tt0"]);
    let first_read = tv.kept(LIBRARY_KEY).unwrap();
    // The first film is finished, and the write of what was read is cut off after the marks.
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2", "tt1"]);
    tv.keep(LIBRARY_KEY, first_read);
    // The marks say that every item was read as it is now, and the items kept are the old ones.
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2", "tt1"]);
    assert_eq!(asked_for(&tv).iter().map(Vec::len).collect::<Vec<_>>(), [3, 1, 3]);
}

#[test]
fn what_is_kept_of_the_library_must_fit_the_marks_kept_with_it() {
    let tv = signed_in();
    let entries: Vec<String> = (0..3).map(|n| film(n, n, true)).collect();
    serve(&tv, &entries);
    refreshed();
    // The marks say every item was read, and what was read is gone.
    host::kv_delete(LIBRARY_KEY);
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2", "tt1", "tt0"]);
    // Marks that are not the ones written with the rest count for nothing.
    host::kv_set(&seen_key(0), &[0u8; 24]);
    assert_eq!(ids(&refreshed(), "resume:"), ["tt2", "tt1", "tt0"]);
    assert_eq!(asked_for(&tv).len(), 3);
}

#[test]
fn the_title_asked_for_comes_first() {
    let items: Vec<Item> = ["Breaking Bad Wolf", "Bad Breaking", "Breaking Bad", "Breaking Bad: Minisodes"].into_iter().map(|t| Item { title: t.into(), ..Default::default() }).collect();
    let items = rank_matches(vec![items], "Breaking bad");
    let titles: Vec<&str> = items.iter().map(|it| it.title.as_str()).collect();
    assert_eq!(titles, ["Breaking Bad", "Breaking Bad Wolf", "Breaking Bad: Minisodes", "Bad Breaking"]);
}

#[test]
fn what_was_searched_for_stays_out_of_the_log() {
    let tv = sdk::testing::Host::of::<Stremio>();
    // The words are in the address itself, which the TV's own sentence for a failure names.
    let films = format!("{CINEMETA}/catalog/movie/top/search=nosferatu.json");
    tv.fail("GET", &films, &format!("Nothing answered at {films}. Check that it is on and reachable, then try again."));
    assert_eq!(<Stremio as sdk::Plugin>::search("nosferatu", 6).unwrap_err(), "Cinemeta didn't answer. Check the TV's internet connection, then try again.");
    assert_eq!(tv.logs(), ["warn: a search for movie got no answer from Cinemeta"]);
}

#[test]
fn a_show_that_matches_as_well_as_the_films_is_not_cut_off() {
    let tv = sdk::testing::Host::of::<Stremio>();
    let films: Vec<String> = (1..=8).map(|n| format!(r#"{{"id":"tt10{n}","type":"movie","name":"Mother Bear {n}"}}"#)).collect();
    tv.answer(&format!("{CINEMETA}/catalog/movie/top/search=bear.json"), &format!(r#"{{"metas":[{}]}}"#, films.join(",")));
    tv.answer(&format!("{CINEMETA}/catalog/series/top/search=bear.json"), r#"{"metas":[{"id":"tt201","type":"series","name":"Polar Bear Town"},{"id":"tt202","type":"series","name":"The Bear"}]}"#);
    let found = <Stremio as sdk::Plugin>::search("bear", 6).unwrap();
    let titles: Vec<&str> = found.iter().map(|it| it.title.as_str()).collect();
    assert_eq!(titles, ["The Bear", "Mother Bear 1", "Polar Bear Town", "Mother Bear 2", "Mother Bear 3", "Mother Bear 4"]);
    assert_eq!(found[0].id, "found:series:tt202");
}

#[test]
fn an_article_lifts_a_title_but_never_above_the_exact_one() {
    let titles = |query: &str, names: &[&str]| -> Vec<String> {
        let items = names.iter().map(|t| Item { title: t.to_string(), ..Default::default() }).collect();
        rank_matches(vec![items], query).into_iter().map(|it| it.title).collect()
    };
    assert_eq!(titles("bear", &["Bearing", "The Bear", "Bear"]), ["Bear", "The Bear", "Bearing"]);
    assert_eq!(titles("bea", &["Grizzly Bear", "The Beach", "A Beautiful Mind"]), ["The Beach", "A Beautiful Mind", "Grizzly Bear"]);
    // Only a whole leading word is taken for an article.
    assert_eq!(titles("atre", &["Theatre", "Atrebates"]), ["Atrebates", "Theatre"]);
    // Russian writes е for ё or not, and either finds the other.
    assert_eq!(titles("елки", &["Елки лохматые", "Снег", "Ёлки"]), ["Ёлки", "Елки лохматые", "Снег"]);
    assert_eq!(titles("Тёмный", &["Самый темный", "Темный рыцарь"]), ["Темный рыцарь", "Самый темный"]);
}

#[test]
fn stremios_continue_watching_rule_is_followed() {
    let items = library(
        r#"[{"_id":"tt1","name":"Paused film","type":"movie","removed":false,"temp":false,"_mtime":"2026-10-20T00:00:00Z","state":{"timeOffset":600000,"duration":6000000}},
                {"_id":"tt2","name":"Removed but temp","type":"movie","removed":true,"temp":true,"_mtime":"2026-10-19T00:00:00Z","state":{"timeOffset":1}},
                {"_id":"tt3","name":"Removed","type":"movie","removed":true,"temp":false,"_mtime":"2026-10-19T00:00:00Z","state":{"timeOffset":1}},
                {"_id":"tt4","name":"Never started","type":"series","removed":false,"temp":false,"_mtime":"2026-10-19T00:00:00Z","state":{"timeOffset":0}},
                {"_id":"ch1","name":"A channel","type":"tv","removed":false,"temp":false,"_mtime":"2026-10-19T00:00:00Z","state":{"timeOffset":5}},
                {"_id":"x1","name":"Other","type":"other","removed":false,"temp":false,"state":{"timeOffset":5}},
                {"_id":"bad","name":42}]"#,
    );
    assert_eq!(items.len(), 6);
    let watching: Vec<&str> = items.iter().filter(|it| it.in_continue_watching()).map(|it| it.id.as_str()).collect();
    assert_eq!(watching, ["tt1", "tt2"]);
    let saved: Vec<&str> = items.iter().filter(|it| it.in_library()).map(|it| it.id.as_str()).collect();
    assert_eq!(saved, ["tt1", "tt4", "ch1"]);
}

#[test]
fn a_paused_episode_becomes_a_resume_tile() {
    let it = &library(
        r#"[{"_id":"tt0903747","name":"Breaking Bad","type":"series","removed":false,"temp":false,"_ctime":"2026-01-01T00:00:00Z","_mtime":"2026-10-20T00:00:00Z",
                 "poster":"https://images.metahub.space/poster/small/tt0903747/img",
                 "state":{"lastWatched":"2026-10-21T10:00:00Z","timeOffset":900000,"duration":1800000,"video_id":"tt0903747:2:4"}}]"#,
    )[0];
    let mut meta = MetaCache::default();
    meta.known.insert(
        "tt0903747".into(),
        KnownMeta {
            poster: None,
            background: Some("https://images.metahub.space/background/medium/tt0903747/img".into()),
            videos: [("tt0903747:2:4".to_string(), KnownVideo { title: "Down".into(), thumbnail: Some("https://episodes.metahub.space/tt0903747/2/4/w780.jpg".into()) })].into_iter().collect(),
        },
    );
    let item = resume_item(it, &meta);
    assert_eq!(item.id, "resume:tt0903747");
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!(item.title, "Breaking Bad");
    assert_eq!(item.subtitle.as_deref(), Some("Down"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("2"), Some("4")));
    assert_eq!(item.progress, Some(0.5));
    assert_eq!(item.position_ms, Some(900_000));
    assert_eq!(item.last_used_ms, parse_iso8601("2026-10-21T10:00:00Z"));
    assert_eq!(item.poster.as_deref(), Some("https://images.metahub.space/poster/medium/tt0903747/img"));
    assert_eq!(item.thumbnail.as_deref(), Some("https://episodes.metahub.space/tt0903747/2/4/w780.jpg"));
    assert_eq!(item.action.view.as_deref(), Some("intent:///detail/series/tt0903747/tt0903747%3A2%3A4#Intent;scheme=stremio;package=com.stremio.one;end"));
    assert_eq!(item.action.fallback_launch.as_deref(), Some(APP_PACKAGE));
}

#[test]
fn an_episode_only_moved_on_to_is_up_next_not_half_watched() {
    let it = &library(r#"[{"_id":"tt1","name":"Show","type":"series","removed":false,"temp":false,"_mtime":"2026-10-20T00:00:00Z","state":{"timeOffset":1,"duration":2820000,"video_id":"tt1:1:8","lastWatched":"2026-10-20T00:00:00Z"}}]"#)[0];
    assert!(it.in_continue_watching());
    let item = resume_item(it, &MetaCache::default());
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!((item.position_ms, item.duration_ms, item.progress), (None, None, None));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("1"), Some("8")));
    assert!(item.action.view.unwrap().contains("/tt1/tt1%3A1%3A8#"));
}

#[test]
fn a_paused_film_opens_on_its_streams_and_an_empty_video_id_is_none() {
    let items = library(
        r#"[{"_id":"tt0133093","name":"The Matrix","type":"movie","removed":false,"temp":false,"_mtime":"2026-10-20T00:00:00Z","poster":"https://example.com/matrix.jpg","state":{"timeOffset":100,"duration":0,"video_id":"tt0133093"}},
                {"_id":"tt9","name":"Blank","type":"series","removed":false,"temp":false,"state":{"timeOffset":100,"video_id":""}}]"#,
    );
    let item = resume_item(&items[0], &MetaCache::default());
    assert_eq!(item.season, None);
    assert_eq!(item.subtitle, None);
    assert_eq!(item.duration_ms, None);
    assert_eq!(item.progress, None);
    assert_eq!(item.position_ms, Some(100));
    assert_eq!(item.poster.as_deref(), Some("https://example.com/matrix.jpg"));
    assert_eq!(item.thumbnail, None);
    assert_eq!(item.last_used_ms, parse_iso8601("2026-10-20T00:00:00Z"));
    assert_eq!(item.action.view.as_deref(), Some("intent:///detail/movie/tt0133093/tt0133093#Intent;scheme=stremio;package=com.stremio.one;end"));
    assert_eq!(items[1].video_id(), None);
    assert_eq!(resume_item(&items[1], &MetaCache::default()).action.view.as_deref(), Some("intent:///detail/series/tt9#Intent;scheme=stremio;package=com.stremio.one;end"));
}

#[test]
fn library_tiles_are_most_recently_watched_first() {
    let items = library(
        r#"[{"_id":"tt5","name":"Old favourite","type":"movie","removed":false,"temp":false,"_ctime":"2025-01-01T00:00:00Z","_mtime":"2026-10-01T00:00:00Z","state":{"lastWatched":"2026-10-19T00:00:00Z"}},
                {"_id":"tt6","name":"Just saved","type":"movie","removed":false,"temp":false,"_ctime":"2026-10-18T00:00:00Z","_mtime":"2026-10-18T00:00:00Z","state":{}}]"#,
    );
    let mut saved: Vec<&LibraryItem> = items.iter().collect();
    saved.sort_by_key(|it| std::cmp::Reverse(it.last_used_ms().or_else(|| it.added_ms())));
    assert_eq!(saved[0].id, "tt5");
    let item = library_item(saved[0], 7);
    assert_eq!(item.id, "lib:tt5");
    assert_eq!(item.row.as_deref(), Some("library"));
    assert_eq!(item.weight, 7);
    assert!(!item.is_new);
    assert_eq!(item.added_ms, parse_iso8601("2025-01-01T00:00:00Z"));
    assert!(<Stremio as sdk::Plugin>::manifest().rows.iter().any(|r| r.id == "library"));
}

#[test]
fn only_shows_watched_once_and_not_muted_are_watched_for_new_episodes() {
    let items = library(
        r#"[{"_id":"tt1","name":"Watched","type":"series","removed":false,"temp":false,"state":{"lastWatched":"2026-10-01T00:00:00Z"}},
                {"_id":"tt2","name":"Never watched","type":"series","removed":false,"temp":false,"state":{}},
                {"_id":"tt3","name":"Muted","type":"series","removed":false,"temp":false,"state":{"lastWatched":"2026-10-01T00:00:00Z","noNotif":true}},
                {"_id":"tt4","name":"Film","type":"movie","removed":false,"temp":false,"state":{"lastWatched":"2026-10-01T00:00:00Z"}},
                {"_id":"tt5","name":"Removed","type":"series","removed":true,"temp":false,"state":{"lastWatched":"2026-10-01T00:00:00Z"}},
                {"_id":"tt6","name":"One video","type":"series","removed":false,"temp":false,"state":{"lastWatched":"2026-10-01T00:00:00Z"},"behaviorHints":{"defaultVideoId":"tt6"}}]"#,
    );
    let wanted: Vec<&str> = items.iter().filter(|it| it.wants_new_episodes()).map(|it| it.id.as_str()).collect();
    assert_eq!(wanted, ["tt1"]);
}

#[test]
fn a_new_episode_since_the_last_watch_is_up_next() {
    let it = &library(r#"[{"_id":"tt1","name":"Show","type":"series","removed":false,"temp":false,"poster":"https://p/1.jpg","state":{"lastWatched":"2026-10-10T00:00:00Z"}}]"#)[0];
    let a: LastVideosAnswer = serde_json::from_str(
        r#"{"metasDetailed":[{"id":"tt1","name":"Show","videos":[
                {"id":"tt1:1:1","name":"Old","season":1,"number":1,"episode":1,"released":"2026-10-01T00:00:00Z"},
                {"id":"tt1:1:2","name":"Fresh","season":1,"number":2,"episode":2,"released":"2026-10-15T00:00:00Z","thumbnail":"https://t/2.jpg"},
                {"id":"tt1:1:3","name":"Soon","season":1,"number":3,"episode":3,"released":"2026-12-01T00:00:00Z"},
                {"id":"tt1:0:1","name":"Special","season":0,"number":1,"episode":1,"released":"2026-10-16T00:00:00Z"}]}]}"#,
    )
    .unwrap();
    let now = parse_iso8601("2026-10-20T00:00:00Z").unwrap();
    let since = it.last_watched_ms().unwrap();
    let mut latest = NewEpisodes::default();
    for m in a.metas_detailed {
        latest.latest.insert(m.id, latest_videos(m.videos, since, None, now + NEW_EPISODES_EVERY_MS));
    }
    assert_eq!(latest.latest["tt1"].iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["tt1:1:2"]);
    let item = latest.item_for(it, &BTreeMap::new(), now).unwrap().0;
    assert_eq!(item.id, "new:tt1");
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!(item.subtitle.as_deref(), Some("Fresh"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("1"), Some("2")));
    assert_eq!((item.position_ms, item.progress), (None, None));
    let released = parse_iso8601("2026-10-15T00:00:00Z").unwrap();
    assert_eq!(item.added_ms, Some(released));
    assert!(item.last_used_ms.is_some_and(|at| (released..released + 1_000_000).contains(&at)));
    assert!(item.is_new);
    assert_eq!(item.thumbnail.as_deref(), Some("https://t/2.jpg"));
    assert!(item.action.view.unwrap().contains("/tt1/tt1%3A1%3A2#"));
    let caught_up = &library(r#"[{"_id":"tt1","name":"Show","type":"series","removed":false,"temp":false,"state":{"lastWatched":"2026-10-16T00:00:00Z"}}]"#)[0];
    assert!(latest.item_for(caught_up, &BTreeMap::new(), now).is_none());

    // Mid-season, the weeks already scheduled do not push out the episode that is out.
    let weekly: Vec<String> = ["2026-10-15", "2026-10-22", "2026-10-29", "2026-11-05", "2026-11-12", "2026-11-19", "2026-11-26"]
        .iter()
        .enumerate()
        .map(|(i, day)| format!(r#"{{"id":"tt1:1:{n}","season":1,"episode":{n},"released":"{day}T00:00:00Z"}}"#, n = i + 2))
        .collect();
    let videos: Vec<CinemetaVideo> = serde_json::from_str(&format!("[{}]", weekly.join(","))).unwrap();
    let kept = latest_videos(videos, since, None, now + NEW_EPISODES_EVERY_MS);
    assert_eq!(kept.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["tt1:1:2"]);
}

fn show(id: &str, last_watched: &str) -> LibraryItem {
    library(&format!(r#"[{{"_id":"{id}","name":"Show {id}","type":"series","removed":false,"temp":false,"state":{{"lastWatched":"{last_watched}"}}}}]"#)).remove(0)
}

#[test]
fn the_shows_asked_about_are_compared_in_a_fixed_order() {
    let tv = sdk::testing::Host::of::<Stremio>();
    let now = parse_iso8601("2026-10-20T00:00:00Z").unwrap();
    tv.at(now);
    tv.answer(&format!("{CINEMETA}/catalog/series/last-videos/lastVideosIds=tt1,tt2.json"), r#"{"metasDetailed":[]}"#);
    let (a, b) = (show("tt1", "2026-10-01T00:00:00Z"), show("tt2", "2026-10-02T00:00:00Z"));
    NewEpisodes::for_shows(&[&b, &a], &BTreeMap::new(), now).unwrap();
    NewEpisodes::for_shows(&[&a, &b], &BTreeMap::new(), now + 60_000).unwrap();
    assert_eq!(tv.requests().len(), 1);
}

/// A TV signed in to Stremio with one show, last watched on 10 October, whose episodes
/// Cinemeta lists as `videos`. It is 20 October.
fn one_show(videos: &str) -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Stremio>();
    tv.at(parse_iso8601("2026-10-20T00:00:00Z").unwrap()).set("library", "false");
    tv.keep(OWNER_KEY, LINKED).keep(KEY_KEY, "k");
    serve(&tv, &[r#"{"_id":"tt1","name":"Show","type":"series","removed":false,"temp":false,"_mtime":"2026-10-10T00:00:00Z","state":{"lastWatched":"2026-10-10T00:00:00Z"}}"#.to_string()]);
    tv.answer(&format!("{CINEMETA}/catalog/series/last-videos/lastVideosIds=tt1.json"), &format!(r#"{{"metasDetailed":[{{"id":"tt1","videos":{videos}}}]}}"#));
    tv
}

fn new_tile() -> Option<Item> {
    <Stremio as sdk::Plugin>::refresh(&RefreshContext { now_ms: host::now_ms(), ..Default::default() }).unwrap().into_iter().find(|it| it.id == "new:tt1")
}

fn mark_new_tile() {
    <Stremio as sdk::Plugin>::told(&[Told { what: Deed::Watched, item: "new:tt1".into() }]).unwrap();
}

#[test]
fn a_new_episode_marked_as_watched_gives_way_to_the_next() {
    let tv = one_show(
        r#"[{"id":"tt1:1:2","name":"Two","season":1,"episode":2,"released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:1:3","name":"Three","season":1,"episode":3,"released":"2026-10-17T00:00:00Z"}]"#,
    );
    let (tile, marked) = (new_tile, mark_new_tile);

    let first = tile().unwrap();
    assert_eq!(first.subtitle.as_deref(), Some("Two"));
    marked();
    let second = tile().unwrap();
    assert_eq!(second.subtitle.as_deref(), Some("Three"));
    // Lounge's own mark stands for the same id and time only, so this tile is shown.
    assert_ne!(second.last_used_ms, first.last_used_ms);
    marked();
    assert!(tile().is_none());
    // Only the episodes' list was asked for; nothing was sent to Stremio.
    assert!(tv.requests().iter().all(|r| r.url.ends_with("/datastoreMeta") || r.url.ends_with("/datastoreGet") || r.url.contains("last-videos")));
}

#[test]
fn a_season_out_at_once_is_marked_one_episode_at_a_time() {
    let _tv = one_show(
        r#"[{"id":"tt1:1:3","name":"Three","season":1,"episode":3,"released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:1:1","name":"One","season":1,"episode":1,"released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:1:2","name":"Two","season":1,"episode":2,"released":"2026-10-15T00:00:00Z"}]"#,
    );
    let mut shown = Vec::new();
    while let Some(tile) = new_tile() {
        assert!(shown.len() < 3, "{shown:?}");
        // Lounge's own mark on the one before would hide a tile of the same time.
        assert!(shown.iter().all(|(_, at)| *at != tile.last_used_ms));
        shown.push((tile.subtitle.unwrap(), tile.last_used_ms));
        mark_new_tile();
    }
    assert_eq!(shown.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["One", "Two", "Three"]);
}

#[test]
fn a_refetch_after_a_mark_that_fails_keeps_the_other_shows() {
    let tv = sdk::testing::Host::of::<Stremio>();
    tv.at(parse_iso8601("2026-10-20T00:00:00Z").unwrap()).set("library", "false");
    tv.keep(OWNER_KEY, LINKED).keep(KEY_KEY, "k");
    let show = |id: &str| format!(r#"{{"_id":"{id}","name":"Show {id}","type":"series","removed":false,"temp":false,"_mtime":"2026-10-10T00:00:00Z","state":{{"lastWatched":"2026-10-10T00:00:00Z"}}}}"#);
    serve(&tv, &[show("tt1"), show("tt2")]);
    let six: Vec<String> = (1..=6).map(|n| format!(r#"{{"id":"tt1:1:{n}","name":"E{n}","season":1,"episode":{n},"released":"2026-10-1{n}T00:00:00Z"}}"#)).collect();
    let url = format!("{CINEMETA}/catalog/series/last-videos/lastVideosIds=tt1,tt2.json");
    // The first answer is good; every one after it fails.
    tv.answer(&url, &format!(r#"{{"metasDetailed":[{{"id":"tt1","videos":[{}]}},{{"id":"tt2","videos":[{{"id":"tt2:1:1","name":"Other","season":1,"episode":1,"released":"2026-10-12T00:00:00Z"}}]}}]}}"#, six.join(",")));
    tv.fail("GET", &url, "no answer");
    let tiles = || <Stremio as sdk::Plugin>::refresh(&RefreshContext { now_ms: host::now_ms(), ..Default::default() }).unwrap().into_iter().filter(|it| it.id.starts_with("new:")).map(|it| (it.id, it.subtitle.unwrap_or_default())).collect::<Vec<_>>();
    for n in 1..=5 {
        assert!(tiles().contains(&("new:tt1".to_string(), format!("E{n}"))));
        <Stremio as sdk::Plugin>::told(&[Told { what: Deed::Watched, item: "new:tt1".into() }]).unwrap();
    }
    assert_eq!(tiles(), [("new:tt2".to_string(), "Other".to_string())]);
    assert_eq!(tv.requests().iter().filter(|r| r.url == url).count(), 2);
}

#[test]
fn episodes_of_one_place_are_told_apart_by_their_ids() {
    let _tv = one_show(
        r#"[{"id":"tt1:b","name":"B","released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:a","name":"A","released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:c","name":"C","season":1,"episode":1,"released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:d","name":"D","season":1,"episode":1,"released":"2026-10-15T00:00:00Z"}]"#,
    );
    let mut shown = Vec::new();
    while let Some(tile) = new_tile() {
        assert!(shown.len() < 4, "{shown:?}");
        assert!(shown.iter().all(|(_, at)| *at != tile.last_used_ms));
        shown.push((tile.subtitle.unwrap(), tile.last_used_ms));
        mark_new_tile();
    }
    assert_eq!(shown.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["A", "B", "C", "D"]);
}

#[test]
fn a_mark_on_a_tile_kept_as_a_bare_time_waits_for_a_refresh() {
    let tv = sdk::testing::Host::of::<Stremio>();
    tv.keep(NEW_SHOWN_KEY, format!(r#"{{"tt1":{}}}"#, parse_iso8601("2026-10-15T00:00:00Z").unwrap()));
    mark_new_tile();
    assert!(tv.kept(NEW_SEEN_KEY).is_none());
    assert!(tv.logs().iter().any(|l| l.contains("new:tt1 was marked, but the episode it showed is not known")), "{:?}", tv.logs());
}

#[test]
fn a_mark_kept_as_a_release_time_still_reads() {
    let _tv = one_show(
        r#"[{"id":"tt1:1:1","name":"One","season":1,"episode":1,"released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:1:2","name":"Two","season":1,"episode":2,"released":"2026-10-15T00:00:00Z"},
                {"id":"tt1:1:3","name":"Three","season":1,"episode":3,"released":"2026-10-16T00:00:00Z"}]"#,
    );
    host::kv_set(NEW_SEEN_KEY, format!(r#"{{"tt1":{}}}"#, parse_iso8601("2026-10-15T00:00:00Z").unwrap()).as_bytes());
    assert_eq!(new_tile().unwrap().subtitle.as_deref(), Some("Three"));
}

#[test]
fn marks_past_every_episode_kept_ask_cinemeta_again() {
    let videos: Vec<String> = (1..=7).map(|n| format!(r#"{{"id":"tt1:1:{n}","name":"E{n}","season":1,"episode":{n},"released":"2026-10-1{n}T00:00:00Z"}}"#)).collect();
    let tv = one_show(&format!("[{}]", videos.join(",")));
    let asked = || tv.requests().iter().filter(|r| r.url.contains("last-videos")).count();
    for n in 1..=5 {
        assert_eq!(new_tile().unwrap().subtitle, Some(format!("E{n}")));
        mark_new_tile();
    }
    assert_eq!(asked(), 1);
    assert_eq!(new_tile().unwrap().subtitle.as_deref(), Some("E6"));
    assert_eq!(asked(), 2);
}

#[test]
fn cinemetas_videos_are_read_with_both_their_episode_fields() {
    let a: MetaAnswer = serde_json::from_str(r#"{"meta":{"id":"tt1","poster":"p","videos":[{"id":"tt1:1:1","name":"Pilot","season":1,"number":1,"episode":1,"thumbnail":"t","released":"2008-01-21T05:00:00.000Z"}]}}"#).unwrap();
    let v = &a.meta.unwrap().videos[0];
    assert_eq!((v.title().as_str(), v.season, v.episode), ("Pilot", Some(1), Some(1)));
    assert_eq!(v.released_ms(), parse_iso8601("2008-01-21T05:00:00Z"));
    let other: CinemetaVideo = serde_json::from_str(r#"{"id":"x","title":"Named otherwise"}"#).unwrap();
    assert_eq!(other.title(), "Named otherwise");
}

#[test]
fn video_ids_give_season_and_episode() {
    assert_eq!(episode_of("tt0903747:2:4"), Some((2, 4)));
    assert_eq!(episode_of("kitsu:1234:1:12"), Some((1, 12)));
    assert_eq!(episode_of("tt0133093"), None);
    assert_eq!(episode_of("2:4"), None);
    assert_eq!(episode_of("tt1:a:4"), None);
}

#[test]
fn an_id_cannot_add_to_the_intent() {
    let view = open("movie", "tt1;component=x/.Y;end", None, "x").view.unwrap();
    assert_eq!(view, "intent:///detail/movie/tt1%3Bcomponent%3Dx%2F.Y%3Bend#Intent;scheme=stremio;package=com.stremio.one;end");
    assert_eq!(encode_component("a b#c?d"), "a%20b%23c%3Fd");
}

#[test]
fn the_cache_asks_once_per_title_and_once_per_new_episode() {
    let mut cache = MetaCache::default();
    assert!(cache.needs("tt1", Some("tt1:1:1")));
    assert!(!cache.needs("kitsu:1", Some("kitsu:1:1:1")));
    cache.known.insert("tt1".into(), KnownMeta { videos: [("tt1:1:1".to_string(), KnownVideo::default())].into_iter().collect(), ..Default::default() });
    assert!(!cache.needs("tt1", Some("tt1:1:1")));
    assert!(cache.needs("tt1", Some("tt1:1:2")));
    assert!(!cache.needs("tt1", None));
    cache.known.insert("tt2".into(), KnownMeta::default());
    cache.keep(["tt1"].into_iter());
    assert!(cache.get("tt2").is_none());
    assert!(cache.get("tt1").is_some());
    // Off the TV every fetch fails, and a failed lookup is not remembered as an answer.
    assert_eq!(cache.fetch("series", "tt3", Some("tt3:1:1")), 1);
    assert!(cache.get("tt3").is_none());
}

#[test]
fn stremios_envelope_is_read_either_way() {
    let ok: Result<AuthResult, ApiError> = answer(r#"{"result":{"authKey":"k","user":{}}}"#, "login").unwrap();
    assert_eq!(ok.unwrap().auth_key, "k");
    let refused: Result<AuthResult, ApiError> = answer(r#"{"error":{"code":2,"message":"User not found","wrongEmail":true}}"#, "login").unwrap();
    let e = refused.err().unwrap();
    assert_eq!((e.code, e.message.as_str()), (2, "User not found"));
    let code: Result<LinkCode, ApiError> = answer(r#"{"result":{"success":true,"code":"47X0","link":"https://link.stremio.com/47X0","qrcode":"https://link.stremio.com/qr"}}"#, "create").unwrap();
    assert_eq!(code.unwrap().code, "47X0");
    assert!(answer::<AuthResult>("{}", "login").is_err());
    assert!(answer::<AuthResult>("not json", "login").is_err());
}

#[test]
fn metahub_posters_are_asked_for_in_medium() {
    assert_eq!(larger_metahub_poster("https://images.metahub.space/poster/small/tt1/img"), "https://images.metahub.space/poster/medium/tt1/img");
    assert_eq!(larger_metahub_poster("https://example.com/p.jpg"), "https://example.com/p.jpg");
}

#[test]
fn errors_say_what_to_check() {
    // Off the TV there is no host, so a fetch fails as an unreachable service would.
    assert_eq!(post("login", serde_json::json!({})).err().as_deref(), Some("Stremio didn't answer. Check the TV's internet connection, then try again."));
    assert_eq!(cinemeta_search("  ", 12, &|_| Action::default()).unwrap().len(), 0);
    assert_eq!(instruction("47X0"), "Sign in: on your phone open link.stremio.com/47X0 and sign in to Stremio, then press Refresh now here.");
    assert!(matches!(sign_in_method(), SignIn::Code));
    assert_eq!(sign_in_with_password("a@b.c").err().as_deref(), Some("Add the password in the plugin's settings. To sign in with a code instead, leave the email empty too."));
}

#[test]
fn signed_out_it_asks_for_a_sign_in_again_and_keeps_nothing_of_the_library() {
    let tv = signed_in();
    let entries: Vec<String> = (0..3).map(|n| film(n, n, true)).collect();
    serve(&tv, &entries);
    assert_eq!(ids(&refreshed(), "resume:").len(), 3);
    tv.keep(NEW_SHOWN_KEY, "{}").keep(NEW_SEEN_KEY, "{}").keep(NEW_EPISODES_KEY, "{}").keep(META_KEY, "{}");
    // A longer library keeps its marks under more keys than this one needs.
    for n in 1..SEEN_KEYS {
        tv.keep(&seen_key(n), [0u8; 8]);
    }
    assert!(tv.kept(LIBRARY_KEY).is_some() && tv.kept(&seen_key(0)).is_some());
    let asked = tv.requests().len();

    assert!(tv.sign_out());
    for key in [KEY_KEY, OWNER_KEY, LIBRARY_KEY, NEW_EPISODES_KEY, NEW_SHOWN_KEY, NEW_SEEN_KEY].into_iter().map(String::from).chain((0..SEEN_KEYS).map(seen_key)) {
        assert_eq!(tv.kept(&key), None, "{key}");
    }
    // What is known of titles is not the account's, and stays.
    assert!(tv.kept(META_KEY).is_some());
    // With no email in the settings the refresh asks for a sign-in by code, with nothing of the old one.
    tv.answer(&format!("{LINK_API}/create?type=Create"), r#"{"result":{"code":"AbC123"}}"#);
    let said = <Stremio as sdk::Plugin>::refresh(&tv.context()).unwrap_err();
    assert!(said.contains("link.stremio.com/AbC123"), "{said}");
    let since: Vec<HttpRequest> = tv.requests().split_off(asked);
    assert_eq!(since.len(), 1);
    assert!(!since[0].url.contains("authKey") && since[0].body.is_none());
    assert!(tv.kept(LINK_KEY).is_some() && tv.kept(KEY_KEY).is_none());
}
