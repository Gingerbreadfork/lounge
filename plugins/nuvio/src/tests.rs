use super::*;

fn progress(json: &str) -> Vec<Progress> {
    serde_json::from_str(json).unwrap()
}

fn watched(json: &str) -> Vec<Watched> {
    serde_json::from_str(json).unwrap()
}

const NOW: i64 = 1_765_000_000_000;

/// A TV signed in to Nuvio's own backend, whose sync answers `answers` by function name.
fn signed_in(answers: &[(&str, &str)]) -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Nuvio>();
    tv.at(NOW).set("email", "a@b.c").set("password", "pw");
    tv.keep(BACKEND_KEY, serde_json::to_vec(&Backend { server: OFFICIAL.into(), url: OFFICIAL.into(), key: "k".into() }).unwrap());
    tv.keep(SESSION_KEY, serde_json::to_vec(&Session { access: "a".into(), refresh: "r".into(), expires_ms: NOW + 7 * 86_400_000, owner: format!("{OFFICIAL}\na@b.c") }).unwrap());
    for (name, body) in answers {
        tv.answer_with("POST", &format!("{OFFICIAL}/rest/v1/rpc/{name}"), sdk::HttpResponse { status: 200, body: body.to_string(), ..Default::default() });
    }
    tv
}

fn refresh() -> Result<Vec<Item>, String> {
    refresh_at(NOW)
}

fn refresh_at(now_ms: i64) -> Result<Vec<Item>, String> {
    <Nuvio as sdk::Plugin>::refresh(&RefreshContext { now_ms, ..Default::default() })
}

fn tmdb_401(status_code: i64) -> sdk::HttpResponse {
    sdk::HttpResponse { status: 401, body: format!(r#"{{"success":false,"status_code":{status_code},"status_message":"x"}}"#), ..Default::default() }
}

#[test]
fn a_row_that_cannot_be_read_costs_only_itself() {
    let tv = signed_in(&[
        (
            "sync_pull_watch_progress",
            r#"[{"content_id":"kitsu:1","content_type":"movie","video_id":"kitsu:1","position":600000,"duration":6000000,"last_watched":100},
                    {"content_id":"kitsu:2","content_type":"movie","video_id":"kitsu:2","position":null,"duration":6000000,"last_watched":200}]"#,
        ),
        (
            "sync_pull_watched_items",
            r#"[{"content_id":"kitsu:3","content_type":"series","title":null,"season":1,"episode":1,"watched_at":50},
                    {"content_id":"kitsu:3","content_type":"series","title":"Show","season":1,"episode":2,"watched_at":60}]"#,
        ),
        ("sync_pull_library", "[]"),
    ]);
    let items = refresh().unwrap();
    assert_eq!(items.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["resume:kitsu:1"]);
    let logs = tv.logs();
    assert!(logs.iter().any(|l| l.contains("sync_pull_watch_progress: 1 rows could not be read")), "{logs:?}");
    assert!(logs.iter().any(|l| l.contains("sync_pull_watched_items: 1 rows could not be read")), "{logs:?}");
}

#[test]
fn a_list_mostly_unreadable_fails_rather_than_empties_the_home() {
    let progress = |rows: &str| {
        let tv = signed_in(&[("sync_pull_watch_progress", rows), ("sync_pull_watched_items", "[]"), ("sync_pull_library", "[]")]);
        (refresh(), tv.logs())
    };
    let row = |id: &str, position: &str| format!(r#"{{"content_id":"{id}","content_type":"movie","video_id":"{id}","position":{position},"duration":6000000,"last_watched":100}}"#);

    let (all_bad, logs) = progress(&format!("[{},{}]", row("kitsu:1", r#""10""#), row("kitsu:2", r#""20""#)));
    assert!(all_bad.is_err(), "{all_bad:?}");
    assert!(logs.iter().any(|l| l.contains("sync_pull_watch_progress: 2 of 2 rows could not be read")), "{logs:?}");
    let (most_bad, _) = progress(&format!("[{},{},{}]", row("kitsu:1", "10"), row("kitsu:2", "null"), row("kitsu:3", "null")));
    assert!(most_bad.is_err());
    let (half_bad, _) = progress(&format!("[{},{}]", row("kitsu:1", "10"), row("kitsu:2", "null")));
    assert_eq!(half_bad.unwrap().len(), 1);

    let tv = signed_in(&[("sync_pull_profiles", r#"[{"profile_index":"one","name":"Main"}]"#)]);
    tv.set("profile", "Main");
    assert!(resolve_profile(&mut Client::connect(NOW).unwrap()).is_err());
}

#[test]
fn a_tmdb_key_refused_is_said_once_and_not_tried_again_for_a_day_or_until_it_changes() {
    let tv = signed_in(&[
        ("sync_pull_watch_progress", r#"[{"content_id":"tmdb:603","content_type":"movie","video_id":"tmdb:603","position":100,"duration":1000,"last_watched":5}]"#),
        ("sync_pull_watched_items", "[]"),
        ("sync_pull_library", "[]"),
    ]);
    let refused = "TMDB didn't accept the API key. Check the TMDB API key in the plugin's settings, or leave it empty.";
    let asked_tmdb = || tv.requests().iter().filter(|r| r.url.starts_with(TMDB)).count();
    tv.set("tmdb_key", "bad").answer_with("GET", &format!("{TMDB}/movie/603?api_key=bad"), tmdb_401(7));
    assert_eq!(refresh().unwrap_err(), refused);
    assert_eq!(asked_tmdb(), 1);

    // Said once; after that the tiles come as they would with no key, and TMDB is not asked.
    let items = refresh().unwrap();
    assert_eq!(items[0].title, "tmdb:603");
    assert_eq!(asked_tmdb(), 1);
    assert_eq!(tv.logs().iter().filter(|l| l.contains("TMDB refused the API key less than a day ago")).count(), 1);
    // The key itself is not kept.
    assert!(!String::from_utf8(tv.kept(TMDB_REFUSED_KEY).unwrap()).unwrap().contains("bad"));

    // A day on, the same key is tried again.
    assert_eq!(refresh_at(NOW + TMDB_REFUSED_FOR_MS).unwrap_err(), refused);
    assert_eq!(asked_tmdb(), 2);

    tv.set("tmdb_key", "good").answer(&format!("{TMDB}/movie/603?api_key=good"), r#"{"title":"The Matrix"}"#);
    assert_eq!(refresh().unwrap()[0].title, "The Matrix");
    assert_eq!(asked_tmdb(), 3);
}

#[test]
fn only_a_401_about_the_key_counts_as_a_refused_key() {
    let tv = signed_in(&[
        ("sync_pull_watch_progress", r#"[{"content_id":"tmdb:603","content_type":"movie","video_id":"tmdb:603","position":100,"duration":1000,"last_watched":5}]"#),
        ("sync_pull_watched_items", "[]"),
        ("sync_pull_library", "[]"),
    ]);
    tv.set("tmdb_key", "k").answer_with("GET", &format!("{TMDB}/movie/603?api_key=k"), tmdb_401(3));
    assert_eq!(refresh().unwrap()[0].title, "tmdb:603");
    assert_eq!(refresh().unwrap()[0].title, "tmdb:603");
    assert_eq!(tv.requests().iter().filter(|r| r.url.starts_with(TMDB)).count(), 2);
    assert!(tv.kept(TMDB_REFUSED_KEY).is_none());
}

#[test]
fn a_profile_is_found_by_its_name_in_any_case() {
    let tv = signed_in(&[("sync_pull_profiles", r#"[{"profile_index":1,"name":"Main"},{"profile_index":3,"name":"Élodie"}]"#)]);
    tv.set("profile", "élodie");
    let mut client = Client::connect(NOW).unwrap();
    assert_eq!(resolve_profile(&mut client), Ok(3));
}

#[test]
fn a_resume_tile_is_named_from_the_watched_rows_before_its_id() {
    let _tv = signed_in(&[
        ("sync_pull_watch_progress", r#"[{"content_id":"tmdb:1396","content_type":"series","video_id":"tmdb:1396:1:2","season":1,"episode":2,"position":100,"duration":1000,"last_watched":5}]"#),
        ("sync_pull_watched_items", r#"[{"content_id":"tmdb:1396","content_type":"series","title":"Breaking Bad","season":1,"episode":1,"watched_at":4}]"#),
        ("sync_pull_library", "[]"),
    ]);
    let items = refresh().unwrap();
    let resume = items.iter().find(|it| it.id == "resume:tmdb:1396").unwrap();
    assert_eq!(resume.title, "Breaking Bad");
    assert_eq!(resume.action.title.as_deref(), Some("Breaking Bad"));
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
    let tv = sdk::testing::Host::of::<Nuvio>();
    // The words are in the address itself, which the TV's own sentence for a failure names.
    let films = format!("{CINEMETA}/catalog/movie/top/search=nosferatu.json");
    tv.fail("GET", &films, &format!("Nothing answered at {films}. Check that it is on and reachable, then try again."));
    assert_eq!(<Nuvio as sdk::Plugin>::search("nosferatu", 6).unwrap_err(), "Cinemeta didn't answer. Check the TV's internet connection, then try again.");
    assert_eq!(tv.logs(), ["warn: a search for movie got no answer from Cinemeta"]);
}

#[test]
fn a_show_that_matches_as_well_as_the_films_is_not_cut_off() {
    let tv = sdk::testing::Host::of::<Nuvio>();
    let films: Vec<String> = (1..=8).map(|n| format!(r#"{{"id":"tt10{n}","type":"movie","name":"Mother Bear {n}"}}"#)).collect();
    tv.answer(&format!("{CINEMETA}/catalog/movie/top/search=bear.json"), &format!(r#"{{"metas":[{}]}}"#, films.join(",")));
    tv.answer(&format!("{CINEMETA}/catalog/series/top/search=bear.json"), r#"{"metas":[{"id":"tt201","type":"series","name":"Polar Bear Town"},{"id":"tt202","type":"series","name":"The Bear"}]}"#);
    let found = <Nuvio as sdk::Plugin>::search("bear", 6).unwrap();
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
fn only_titles_part_way_through_are_continued_once_each() {
    let rows = progress(
        r#"[{"content_id":"tt1","content_type":"movie","video_id":"tt1","position":600000,"duration":6000000,"last_watched":100},
                {"content_id":"tt2","content_type":"series","video_id":"tt2:1:1","season":1,"episode":1,"position":1700000,"duration":1800000,"last_watched":300},
                {"content_id":"tt3","content_type":"series","video_id":"tt3:1:1","season":1,"episode":1,"position":100000,"duration":1800000,"last_watched":200},
                {"content_id":"tt3","content_type":"series","video_id":"tt3:1:2","season":1,"episode":2,"position":200000,"duration":1800000,"last_watched":400},
                {"content_id":"tt4","content_type":"movie","video_id":"tt4","position":0,"duration":6000000,"last_watched":500},
                {"content_id":"tt5","content_type":"movie","video_id":"tt5","position":1,"duration":1,"last_watched":600},
                {"content_id":"tt6","content_type":"movie","video_id":"tt6","position":120000,"duration":0,"last_watched":50},
                {"content_id":"","content_type":"movie","video_id":"","position":10,"duration":100,"last_watched":700}]"#,
    );
    let watching: Vec<(&str, &str)> = continue_watching(&rows).into_iter().map(|p| (p.content_id.as_str(), p.video_id.as_str())).collect();
    assert_eq!(watching, [("tt5", "tt5"), ("tt3", "tt3:1:2"), ("tt1", "tt1"), ("tt6", "tt6")]);
    let unknown_length = resume_item(&rows[6], None, None, None, GITHUB_PACKAGE);
    assert_eq!((unknown_length.duration_ms, unknown_length.progress, unknown_length.position_ms), (None, None, Some(120_000)));
}

#[test]
fn an_episode_left_before_later_ones_were_finished_is_not_continued() {
    let rows = progress(
        r#"[{"content_id":"tt1","content_type":"series","video_id":"tt1:1:2","season":1,"episode":2,"position":1500000,"duration":1800000,"last_watched":100},
                {"content_id":"tt1","content_type":"series","video_id":"tt1:1:4","season":1,"episode":4,"position":1790000,"duration":1800000,"last_watched":300}]"#,
    );
    let watching = continue_watching(&rows);
    assert!(watching.is_empty());
    let seen = watched(r#"[{"content_id":"tt1","content_type":"series","title":"Show","season":1,"episode":4,"watched_at":300}]"#);
    assert_eq!(last_finished(&seen, &watching).len(), 1);
}

#[test]
fn a_paused_episode_becomes_a_resume_tile() {
    let p = &progress(r#"[{"content_id":"tt0903747","content_type":"series","video_id":"tt0903747:2:4","season":2,"episode":4,"position":900000,"duration":1800000,"last_watched":1761040800000}]"#)[0];
    let known = KnownMeta {
        name: Some("Breaking Bad".into()),
        poster: Some("https://images.metahub.space/poster/medium/tt0903747/img".into()),
        background: Some("https://images.metahub.space/background/medium/tt0903747/img".into()),
        videos: [("2:4".to_string(), KnownVideo { title: "Down".into(), thumbnail: Some("https://episodes.metahub.space/tt0903747/2/4/w780.jpg".into()) })].into_iter().collect(),
        next: None,
    };
    let item = resume_item(p, None, Some(&known), None, GITHUB_PACKAGE);
    assert_eq!(item.id, "resume:tt0903747");
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!(item.title, "Breaking Bad");
    assert_eq!(item.subtitle.as_deref(), Some("Down"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("2"), Some("4")));
    assert_eq!(item.progress, Some(0.5));
    assert_eq!(item.duration_ms, Some(1_800_000));
    assert_eq!(item.last_used_ms, Some(1_761_040_800_000));
    assert_eq!(item.thumbnail.as_deref(), Some("https://episodes.metahub.space/tt0903747/2/4/w780.jpg"));
    assert_eq!(item.action.view.as_deref(), Some("nuvio://detail/series/tt0903747"));
    assert_eq!(item.action.fallback_launch.as_deref(), Some("com.nuvio.tv"));
}

#[test]
fn the_library_names_a_title_before_anything_else() {
    let p = &progress(r#"[{"content_id":"tmdb:603","content_type":"movie","video_id":"tmdb:603","position":100,"duration":1000,"last_watched":5}]"#)[0];
    let saved: Saved = serde_json::from_str(r#"{"content_id":"tmdb:603","content_type":"movie","name":"The Matrix","poster":"https://images.metahub.space/poster/small/tt0133093/img","background":" https://example.com/bg.jpg ","release_info":"1999","added_at":1760000000000}"#).unwrap();
    let item = resume_item(p, Some(&saved), None, None, PLAY_PACKAGE);
    assert_eq!(item.title, "The Matrix");
    assert_eq!(item.poster.as_deref(), Some("https://images.metahub.space/poster/medium/tt0133093/img"));
    assert_eq!(item.thumbnail.as_deref(), Some("https://example.com/bg.jpg"));
    assert_eq!(item.season, None);
    assert_eq!(item.action.view.as_deref(), Some("nuvio://detail/movie/tmdb:603"));
    assert_eq!(item.action.fallback_launch.as_deref(), Some("com.nuvio.app"));

    let unnamed = resume_item(p, None, None, None, PLAY_PACKAGE);
    assert_eq!(unnamed.title, "tmdb:603");
    assert_eq!(unnamed.poster, None);

    let lib = library_item(&saved, 3, 1_760_300_000_000, GITHUB_PACKAGE);
    assert_eq!(lib.id, "lib:tmdb:603");
    assert_eq!(lib.row.as_deref(), Some("library"));
    assert_eq!(lib.subtitle.as_deref(), Some("1999"));
    assert!(lib.is_new);
    assert_eq!(lib.weight, 3);
    assert!(<Nuvio as sdk::Plugin>::manifest().rows.iter().any(|r| r.id == "library"));
}

#[test]
fn episodes_come_from_the_columns_or_the_video_id_for_series_and_tv() {
    let rows = progress(
        r#"[{"content_id":"tt1","content_type":"series","video_id":"tt1:3:7","position":1,"duration":10},
                {"content_id":"tt2","content_type":"tv","video_id":"tt2:3:7","season":1,"episode":2,"position":1,"duration":10},
                {"content_id":"tt3","content_type":"movie","video_id":"tt3:3:7","season":3,"episode":7,"position":1,"duration":10}]"#,
    );
    assert_eq!(rows[0].episode(), Some((3, 7)));
    assert_eq!(rows[1].episode(), Some((1, 2)));
    assert_eq!(rows[2].episode(), None);
    assert_eq!(episode_of("tmdb:1396:5:14"), Some((5, 14)));
    assert_eq!(episode_of("tt1"), None);
}

#[test]
fn the_cache_asks_only_where_the_library_cannot_answer() {
    let mut cache = MetaCache::default();
    assert!(!cache.needs("tt1", None, true));
    assert!(cache.needs("tt1", None, false));
    assert!(cache.needs("tt1", Some((1, 1)), true));
    cache.known.insert("tt1".into(), KnownMeta { videos: [("1:1".to_string(), KnownVideo::default())].into_iter().collect(), ..Default::default() });
    assert!(!cache.needs("tt1", Some((1, 1)), false));
    assert!(cache.needs("tt1", Some((1, 2)), false));
    assert!(!cache.needs("tt1", None, false));
    assert!(cache.needs_next("tt1", (1, 1), 1_000));
    cache.known.get_mut("tt1").unwrap().next = Some(NextEpisode { after: "1:1".into(), episode: None, asked_ms: 1_000 });
    assert!(!cache.needs_next("tt1", (1, 1), 1_000 + NOTHING_NEXT_FOR_MS - 1));
    assert!(cache.needs_next("tt1", (1, 2), 1_000));
    // Nothing out yet is asked again later, for when the next episode comes; an answer is not.
    assert!(cache.needs_next("tt1", (1, 1), 1_000 + NOTHING_NEXT_FOR_MS));
    cache.known.get_mut("tt1").unwrap().next = Some(NextEpisode { after: "1:1".into(), episode: Some(NextKnown::default()), asked_ms: 1_000 });
    assert!(!cache.needs_next("tt1", (1, 1), 1_000 + NOTHING_NEXT_FOR_MS));
    cache.known.insert("tt2".into(), KnownMeta::default());
    cache.keep(["tt1"].into_iter());
    assert!(cache.get("tt2").is_none() && cache.get("tt1").is_some());
}

#[test]
fn a_failed_lookup_is_not_remembered_but_an_unknowable_id_is() {
    let mut cache = MetaCache::default();
    // Off the TV every fetch fails; nothing is kept, so it is asked again next time.
    assert_eq!(cache.fetch("tt1", "series", Some((1, 1)), None), 1);
    assert!(cache.get("tt1").is_none());
    assert_eq!(cache.fetch("tmdb:1396", "series", Some((1, 1)), None), 0);
    assert!(cache.get("tmdb:1396").is_none());
    assert_eq!(cache.fetch("tmdb:1396", "series", Some((1, 1)), Some("k")), 1);
    assert!(cache.get("tmdb:1396").is_none());
    assert_eq!(cache.fetch("kitsu:1", "series", Some((1, 1)), None), 0);
    assert!(cache.get("kitsu:1").is_some());
    assert!(!cache.needs("kitsu:1", None, false));
}

#[test]
fn the_episode_after_the_last_finished_is_up_next() {
    let rows = watched(
        r#"[{"content_id":"tt1","content_type":"series","title":"Show","season":1,"episode":2,"watched_at":300},
                {"content_id":"tt1","content_type":"series","title":"Show","season":1,"episode":1,"watched_at":200},
                {"content_id":"tt2","content_type":"series","title":"Paused show","season":2,"episode":1,"watched_at":400},
                {"content_id":"tt3","content_type":"series","title":"Special","season":0,"episode":1,"watched_at":500},
                {"content_id":"tt4","content_type":"movie","title":"Film","watched_at":600},
                {"content_id":"tmdb:5","content_type":"tv","title":"TMDB show","season":3,"episode":3,"watched_at":100}]"#,
    );
    let paused = progress(r#"[{"content_id":"tt2","content_type":"series","video_id":"tt2:2:2","season":2,"episode":2,"position":5,"duration":10,"last_watched":450}]"#);
    let watching = continue_watching(&paused);
    let finished: Vec<&str> = last_finished(&rows, &watching).iter().map(|w| w.content_id.as_str()).collect();
    assert_eq!(finished, ["tt1", "tmdb:5"]);

    let w = &rows[0];
    assert!(up_next_item(w, None, None, GITHUB_PACKAGE).is_none());
    let known = KnownMeta {
        name: Some("Show".into()),
        poster: Some("https://p/1.jpg".into()),
        next: Some(NextEpisode { after: "1:2".into(), episode: Some(NextKnown { season: 1, episode: 3, title: "Third".into(), thumbnail: Some("https://t/3.jpg".into()) }), asked_ms: 0 }),
        ..Default::default()
    };
    let item = up_next_item(w, None, Some(&known), GITHUB_PACKAGE).unwrap();
    assert_eq!(item.id, "next:tt1");
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!(item.title, "Show");
    assert_eq!(item.subtitle.as_deref(), Some("Third"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("1"), Some("3")));
    assert_eq!((item.position_ms, item.progress), (None, None));
    assert_eq!(item.last_used_ms, Some(300));
    assert_eq!(item.thumbnail.as_deref(), Some("https://t/3.jpg"));
    let stale = KnownMeta { next: Some(NextEpisode { after: "1:1".into(), episode: Some(NextKnown::default()), asked_ms: 0 }), ..Default::default() };
    assert!(up_next_item(w, None, Some(&stale), GITHUB_PACKAGE).is_none());
    let nothing_more = KnownMeta { next: Some(NextEpisode { after: "1:2".into(), episode: None, asked_ms: 0 }), ..Default::default() };
    assert!(up_next_item(w, None, Some(&nothing_more), GITHUB_PACKAGE).is_none());
    let unnamed = KnownMeta { next: known.next.clone(), ..Default::default() };
    assert_eq!(up_next_item(w, None, Some(&unnamed), GITHUB_PACKAGE).unwrap().title, "Show");
}

#[test]
fn cinemeta_names_the_next_episode_out() {
    let meta: MetaAnswer = serde_json::from_str(
        r#"{"meta":{"id":"tt1","name":"Show","videos":[
                {"id":"tt1:1:1","name":"One","season":1,"number":1,"episode":1,"released":"2026-01-01T00:00:00Z"},
                {"id":"tt1:1:3","name":"Three","season":1,"number":3,"episode":3,"released":"2026-03-01T00:00:00Z"},
                {"id":"tt1:1:2","name":"Two","season":1,"number":2,"episode":2,"released":"2026-02-01T00:00:00Z","thumbnail":"t2"},
                {"id":"tt1:2:1","name":"Later","season":2,"number":1,"episode":1,"released":"2027-01-01T00:00:00Z"},
                {"id":"tt1:0:1","name":"Special","season":0,"number":1,"episode":1}]}}"#,
    )
    .unwrap();
    let meta = meta.meta.unwrap();
    let now = sdk::parse_iso8601("2026-06-01T00:00:00Z").unwrap();
    let after = |a: (u32, u32)| {
        let mut later: Vec<&CinemetaVideo> = meta.videos.iter().filter(|v| v.number().is_some_and(|(s, e)| s > 0 && (s, e) > a) && v.out_by(now)).collect();
        later.sort_by_key(|v| v.number());
        later.first().map(|v| (v.number().unwrap(), v.title()))
    };
    assert_eq!(after((1, 1)), Some(((1, 2), "Two".to_string())));
    assert_eq!(after((1, 3)), None);
    assert_eq!(meta.videos[2].thumbnail.as_deref(), Some("t2"));
}

#[test]
fn tmdb_counts_the_next_episode_from_its_season_lengths() {
    let t: TmdbTitle = serde_json::from_str(r#"{"name":"Show","seasons":[{"season_number":0,"episode_count":3},{"season_number":1,"episode_count":2},{"season_number":2,"episode_count":8}],"last_episode_to_air":{"season_number":2,"episode_number":3}}"#).unwrap();
    assert_eq!(t.next_after((1, 1)), Some((1, 2)));
    assert_eq!(t.next_after((1, 2)), Some((2, 1)));
    assert_eq!(t.next_after((2, 3)), None);
    assert_eq!(t.next_after((2, 8)), None);
    assert_eq!(t.title.as_deref(), Some("Show"));
    let open_ended: TmdbTitle = serde_json::from_str(r#"{"title":"Film","seasons":[{"season_number":1,"episode_count":2}]}"#).unwrap();
    assert_eq!(open_ended.next_after((1, 1)), Some((1, 2)));
    assert_eq!(open_ended.next_after((3, 1)), None);
}

#[test]
fn tmdb_is_asked_in_the_language_in_use_and_each_keeps_its_own_names() {
    assert_eq!((tmdb_language(), meta_key()), (String::new(), "meta_v2".to_string()));
    let shipped = [<Nuvio as sdk::Plugin>::locales()];
    assert_eq!(sdk::words::in_language("pt-BR", &shipped, || (tmdb_language(), meta_key())), ("&language=pt-BR".to_string(), "meta_v2:pt-BR".to_string()));
    assert_eq!(sdk::words::in_language("de-AT", &shipped, tmdb_language), "&language=de");
}

#[test]
fn links_keep_ids_readable_and_harmless() {
    assert_eq!(open("series", "tmdb:1396", "x", GITHUB_PACKAGE).view.as_deref(), Some("nuvio://detail/series/tmdb:1396"));
    assert_eq!(encode_segment("a b/c?d#e"), "a%20b%2Fc%3Fd%23e");
    assert_eq!(picture(&Some("javascript:alert(1)".into())), None);
    assert_eq!(picture(&Some("".into())), None);
}

#[test]
fn the_server_setting_falls_back_to_nuvios_own() {
    assert_eq!(server_setting(), OFFICIAL);
    let official = Backend { server: OFFICIAL.into(), url: OFFICIAL.into(), key: "k".into() };
    assert_eq!(error_status(&official, 500), "Nuvio answered with error 500. Try again later.");
    let own = Backend { server: "https://nuvio.example.com".into(), url: "https://nuvio.example.com".into(), key: "k".into() };
    assert_eq!(error_status(&own, 500), "Nuvio at nuvio.example.com answered with error 500. Check the server, then try again.");
    // Off the TV there is no host, so a fetch fails as an unreachable server would.
    assert_eq!(backend_for("https://nuvio.example.com").err().as_deref(), Some("Nuvio didn't answer at nuvio.example.com. Check the server, then try again."));
    assert_eq!(backend_for(OFFICIAL).err().as_deref(), Some("Nuvio didn't answer. Check the TV's internet connection, then try again."));
}

#[test]
fn the_discovery_document_and_tokens_are_read_as_nuvio_sends_them() {
    let d: Discovery = serde_json::from_str(r#"{"version":1,"service":"nuvio","self_hosted":true,"backend_url":"https://api.nuvio.tv","publishable_key":"eyJ","capabilities":{"email_password_auth":true,"tv_login":true,"watch_party":true}}"#).unwrap();
    assert_eq!((d.service.as_str(), d.backend_url.as_str(), d.publishable_key.as_str(), d.capabilities.email_password_auth), ("nuvio", "https://api.nuvio.tv", "eyJ", true));
    let t: TokenAnswer = serde_json::from_str(r#"{"access_token":"a","token_type":"bearer","expires_in":3600,"refresh_token":"r","user":{}}"#).unwrap();
    assert_eq!((t.access_token.as_str(), t.refresh_token.as_str(), t.expires_in), ("a", "r", 3600));
    let e: AuthError = serde_json::from_str(r#"{"code":400,"error_code":"invalid_credentials","msg":"Invalid login credentials"}"#).unwrap();
    assert_eq!(e.msg.as_deref(), Some("Invalid login credentials"));
    let e: AuthError = serde_json::from_str(r#"{"error":"invalid_grant","error_description":"Invalid login credentials"}"#).unwrap();
    assert_eq!(e.error_description.as_deref(), Some("Invalid login credentials"));
    let profiles: Vec<Profile> = serde_json::from_str(r#"[{"id":"x","user_id":"u","profile_index":2,"name":"Kids","avatar_color_hex":"fff"}]"#).unwrap();
    assert_eq!((profiles[0].profile_index, profiles[0].name.as_str()), (2, "Kids"));
}

#[test]
fn signed_out_the_kept_session_is_gone_and_only_the_settings_sign_in_again() {
    let tv = signed_in(&[]);
    assert!(tv.sign_out());
    assert_eq!(tv.kept(SESSION_KEY), None);
    // Which server it is was not learned from the account, and stays.
    assert!(tv.kept(BACKEND_KEY).is_some());
    // A refresh signs in with the email and password, which are settings and stay.
    let token = format!("{OFFICIAL}/auth/v1/token?grant_type=password");
    tv.answer_with("POST", &token, sdk::HttpResponse { status: 200, body: r#"{"access_token":"a2","refresh_token":"r2","expires_in":3600}"#.into(), ..Default::default() });
    let client = Client::connect(NOW).unwrap();
    assert_eq!((client.session.access.as_str(), tv.requests().len()), ("a2", 1));
    assert!(!tv.requests()[0].body.as_deref().unwrap_or_default().contains("refresh_token"));
    let kept: Session = serde_json::from_slice(&tv.kept(SESSION_KEY).unwrap()).unwrap();
    assert_eq!(kept.refresh, "r2");
}
