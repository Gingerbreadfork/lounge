use super::*;

fn library(json: &str) -> Vec<LibraryItem> {
    parse_items(serde_json::from_str(json).unwrap())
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
    let library = r#"{"result":[{"_id":"tt1","name":"Show","type":"series","removed":false,"temp":false,"_mtime":"2026-10-10T00:00:00Z","state":{"lastWatched":"2026-10-10T00:00:00Z"}}]}"#;
    tv.answer_with("POST", &format!("{API}/datastoreGet"), sdk::HttpResponse { status: 200, body: library.into(), ..Default::default() });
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
    assert!(tv.requests().iter().all(|r| r.url.ends_with("/datastoreGet") || r.url.contains("last-videos")));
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
    let library = format!(r#"{{"result":[{},{}]}}"#, show("tt1"), show("tt2"));
    tv.answer_with("POST", &format!("{API}/datastoreGet"), sdk::HttpResponse { status: 200, body: library, ..Default::default() });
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
