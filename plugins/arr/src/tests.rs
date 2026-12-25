use super::*;

#[test]
fn each_key_goes_only_to_its_own_server() {
    let m = <Arr as sdk::Plugin>::manifest();
    assert!(m.validate().is_ok(), "{:?}", m.validate());
    assert_eq!(m.sent_to.get("sonarr_key").map(String::as_str), Some("sonarr"));
    assert_eq!(m.sent_to.get("radarr_key").map(String::as_str), Some("radarr"));
}

fn at(s: &str) -> i64 {
    parse_iso8601(s).unwrap()
}

/// A Monday evening in Sydney, which is still Monday morning in UTC.
fn sydney() -> Clock {
    Clock { now_ms: at("2026-11-09T09:00:00Z"), utc_offset_minutes: 600, next_offset: None }
}

#[test]
fn days_are_named_from_the_tvs_own_day() {
    let clock = sydney();
    assert_eq!(clock.when(clock.day_of(at("2026-11-09T12:00:00Z"))), "Today");
    assert_eq!(clock.when(clock.day_of(at("2026-11-09T14:30:00Z"))), "Tomorrow");
    assert_eq!(clock.when(clock.day_of(at("2026-11-08T12:00:00Z"))), "Yesterday");
    assert_eq!(clock.when(clock.day_of(at("2026-11-12T12:00:00Z"))), "Thursday");
    assert_eq!(clock.when(clock.day_of(at("2026-11-15T12:00:00Z"))), "Sunday");
    assert_eq!(clock.when(clock.day_of(at("2026-11-16T12:00:00Z"))), "16 November");
    assert_eq!(clock.when(clock.day_of(at("2026-11-01T12:00:00Z"))), "1 November");
    assert_eq!(civil(0), (1970, 1, 1));
    assert_eq!(civil(at("2000-03-01T00:00:00Z") / DAY_MS), (2000, 3, 1));
    assert_eq!(iso_utc(at("2026-11-09T09:05:07Z")), "2026-11-09T09:05:07Z");
    assert_eq!(weekday(0), "Thursday");
    assert_eq!(Release::Digital.on(clock.today(), &clock), "Out on digital today");
    assert_eq!(Release::Digital.on(clock.today() + 4, &clock), "Out on digital Friday");
}

#[test]
fn the_window_is_whole_days_of_the_tvs_time() {
    let clock = sydney();
    let w = Window::new(&clock, 7);
    // Local midnight on Sunday 8 Nov in Sydney is 14:00 UTC on the 7th.
    assert_eq!(iso_utc(w.start_ms), "2026-11-07T14:00:00Z");
    assert_eq!(iso_utc(w.end_ms), "2026-11-16T14:00:00Z");
    assert!(w.holds(clock.today() - 1) && w.holds(clock.today() + 7) && !w.holds(clock.today() + 8) && !w.holds(clock.today() - 2));
    // A date Radarr stores as midnight UTC, or as midnight in its own zone, is that date.
    assert_eq!(clock.day_of_date(at("2026-11-12T00:00:00Z")), clock.day_of_date(at("2026-11-11T19:00:00Z")));
    assert_eq!(civil(clock.day_of_date(at("2026-11-12T00:00:00Z"))), (2026, 11, 12));
}

#[test]
fn calendar_episodes_become_tiles_with_the_day_first() {
    let episodes: Vec<Episode> = serde_json::from_str(
        r#"[{"id":12,"title":"Honeydew","seasonNumber":2,"episodeNumber":4,"airDateUtc":"2026-11-11T01:00:00Z","hasFile":false,"monitored":true,
                 "series":{"id":1,"title":"The Bear","year":2022,"images":[{"coverType":"poster","url":"/MediaCover/1/poster.jpg","remoteUrl":"https://artworks.thetvdb.com/p.jpg"},{"coverType":"fanart","remoteUrl":"https://artworks.thetvdb.com/f.jpg"}]},
                 "images":[{"coverType":"screenshot","remoteUrl":"https://artworks.thetvdb.com/e.jpg"}]},
                {"id":7,"title":"TBA","seasonNumber":1,"episodeNumber":1,"airDateUtc":"2026-11-08T20:00:00Z","hasFile":true,"series":{"title":"Older","images":[]}},
                {"id":8,"title":"Pilot","seasonNumber":1,"episodeNumber":1,"airDateUtc":"2026-11-08T20:00:00Z","hasFile":false,"series":{"title":"Missed","images":[]}},
                {"id":10,"title":"Last","seasonNumber":3,"episodeNumber":9,"airDateUtc":"2026-11-10T01:00:00Z","finaleType":"season","series":{"title":"Ending"}},
                {"id":11,"title":"TBA","seasonNumber":4,"episodeNumber":1,"airDateUtc":"2026-11-10T02:00:00Z","series":{"title":"Returning"}},
                {"id":9,"title":"No date","seasonNumber":1,"episodeNumber":2,"series":{"title":"Dateless"}},
                {"id":13,"title":"Far","seasonNumber":1,"episodeNumber":3,"airDateUtc":"2026-12-01T01:00:00Z","series":{"title":"Later"}}]"#,
    )
    .unwrap();
    let clock = Clock { now_ms: at("2026-11-09T09:00:00Z"), utc_offset_minutes: 0, next_offset: None };
    let window = Window::new(&clock, 7);
    let mut items = upcoming_episodes(episodes, &window, &clock, &|t| Action::search(t));
    items.sort_by_key(|(at, _)| *at);
    let got: Vec<(&str, Option<&str>)> = items.iter().map(|(_, it)| (it.id.as_str(), it.subtitle.as_deref())).collect();
    assert_eq!(got, [("ep:8", Some("Aired yesterday, Series premiere")), ("ep:10", Some("Tomorrow, Season finale")), ("ep:11", Some("Tomorrow, Season premiere")), ("ep:12", Some("Wednesday, Honeydew"))]);
    let bear = &items[3].1;
    assert_eq!(bear.title, "The Bear");
    assert_eq!((bear.season.as_deref(), bear.episode.as_deref()), (Some("2"), Some("4")));
    assert_eq!(bear.thumbnail.as_deref(), Some("https://artworks.thetvdb.com/e.jpg"));
    assert_eq!(bear.poster.as_deref(), Some("https://artworks.thetvdb.com/p.jpg"));
    assert_eq!(bear.row.as_deref(), Some("upcoming"));
    assert_eq!(bear.action.search.as_deref(), Some("The Bear"));
}

#[test]
fn a_films_home_release_in_the_window_is_the_one_named_on_the_right_day() {
    let movies: Vec<Movie> = serde_json::from_str(
        r#"[{"id":1,"title":"Soon","year":2026,"inCinemas":"2026-10-01T00:00:00Z","digitalRelease":"2026-11-12T00:00:00Z","physicalRelease":"2026-12-20T00:00:00Z","hasFile":false,
                 "images":[{"coverType":"poster","remoteUrl":"https://image.tmdb.org/t/p/original/p.jpg"},{"coverType":"fanart","remoteUrl":"https://image.tmdb.org/t/p/original/f.jpg"}]},
                {"id":2,"title":"Cinema","inCinemas":"2026-11-09T00:00:00Z","hasFile":false},
                {"id":3,"title":"Got","digitalRelease":"2026-11-10T00:00:00Z","hasFile":true},
                {"id":5,"title":"Both","inCinemas":"2026-11-08T00:00:00Z","digitalRelease":"2026-11-13T00:00:00Z"},
                {"id":6,"title":"Seen","digitalRelease":"2026-11-08T00:00:00Z","hasFile":true},
                {"id":4,"title":"Far off","digitalRelease":"2027-01-01T00:00:00Z"}]"#,
    )
    .unwrap();
    // Monday evening in New York: Radarr's midnight-UTC dates must still read as their date.
    let clock = Clock { now_ms: at("2026-11-10T01:00:00Z"), utc_offset_minutes: -300, next_offset: None };
    let window = Window::new(&clock, 7);
    let mut items = upcoming_movies(movies, &window, &clock, &|t| tv_search_action(t));
    items.sort_by_key(|(at, _)| *at);
    let got: Vec<(&str, Option<&str>)> = items.iter().map(|(_, it)| (it.title.as_str(), it.subtitle.as_deref())).collect();
    assert_eq!(got, [("Cinema", Some("In cinemas today")), ("Got", Some("Ready to watch")), ("Soon", Some("Out on digital Thursday")), ("Both", Some("Out on digital Friday"))]);
    let soon = &items[2].1;
    assert_eq!(soon.poster.as_deref(), Some("https://image.tmdb.org/t/p/w500/p.jpg"));
    assert_eq!(soon.thumbnail.as_deref(), Some("https://image.tmdb.org/t/p/w1280/f.jpg"));
    assert_eq!(items[0].1.action.view.as_deref(), Some("intent:#Intent;action=android.search.action.GLOBAL_SEARCH;S.query=Cinema;end"));
}

#[test]
fn a_season_pack_arrives_as_one_tile() {
    let page: HistoryPage<EpisodeHistory> = serde_json::from_str(
        r#"{"page":1,"records":[
                {"episodeId":12,"seriesId":1,"date":"2026-11-08T22:00:00Z","eventType":"downloadFolderImported","episode":{"id":12,"title":"Honeydew","seasonNumber":2,"episodeNumber":4},"series":{"id":1,"title":"The Bear","images":[{"coverType":"poster","remoteUrl":"https://a/p.jpg"}]}},
                {"episodeId":31,"seriesId":3,"date":"2026-11-08T23:00:00Z","episode":{"id":31,"title":"One","seasonNumber":1,"episodeNumber":1},"series":{"id":3,"title":"Pack"}},
                {"episodeId":32,"seriesId":3,"date":"2026-11-08T23:00:01Z","episode":{"id":32,"title":"Two","seasonNumber":1,"episodeNumber":2},"series":{"id":3,"title":"Pack"}},
                {"episodeId":33,"seriesId":3,"date":"2026-11-08T23:00:02Z","episode":{"id":33,"title":"Three","seasonNumber":1,"episodeNumber":3},"series":{"id":3,"title":"Pack"}},
                {"episodeId":13,"date":"2026-11-08T22:00:00Z"}]}"#,
    )
    .unwrap();
    let mut items = arrived_episodes(page.records, &|t| Action::search(t));
    items.sort_by_key(|it| it.id.clone());
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, "got:series:1");
    assert_eq!(items[0].subtitle.as_deref(), Some("Honeydew"));
    assert_eq!((items[0].season.as_deref(), items[0].episode.as_deref()), (Some("2"), Some("4")));
    assert_eq!(items[0].added_ms, parse_iso8601("2026-11-08T22:00:00Z"));
    assert_eq!(items[0].row.as_deref(), Some("recent"));
    assert_eq!(items[1].id, "got:series:3");
    assert_eq!(items[1].subtitle.as_deref(), Some("3 new episodes"));
    assert_eq!((items[1].season.as_deref(), items[1].episode.as_deref()), (None, None));
    assert_eq!(items[1].added_ms, parse_iso8601("2026-11-08T23:00:02Z"));
    let films: HistoryPage<MovieHistory> = serde_json::from_str(
        r#"{"records":[{"movieId":5,"date":"2026-11-07T10:00:00Z","movie":{"id":5,"title":"Static Bloom","year":2021,"images":[]}},
                            {"movieId":5,"date":"2026-11-06T10:00:00Z","movie":{"id":5,"title":"Static Bloom","year":2021,"images":[]}}]}"#,
    )
    .unwrap();
    let films = arrived_movies(films.records, &|t| Action::search(t));
    assert_eq!(films.len(), 1);
    assert_eq!((films[0].id.as_str(), films[0].subtitle.as_deref(), films[0].added_ms), ("got:film:5", Some("2021"), parse_iso8601("2026-11-07T10:00:00Z")));
    assert!(<Arr as sdk::Plugin>::manifest().rows.iter().any(|r| r.id == "recent"));
}

#[test]
fn an_episode_imported_again_counts_once() {
    let page: HistoryPage<EpisodeHistory> = serde_json::from_str(
        r#"{"records":[
                {"episodeId":12,"seriesId":1,"date":"2026-11-09T08:00:00Z","episode":{"id":12,"title":"Honeydew","seasonNumber":2,"episodeNumber":4},"series":{"id":1,"title":"The Bear"}},
                {"episodeId":12,"seriesId":1,"date":"2026-11-08T22:00:00Z","episode":{"id":12,"title":"Honeydew","seasonNumber":2,"episodeNumber":4},"series":{"id":1,"title":"The Bear"}},
                {"episodeId":31,"seriesId":3,"date":"2026-11-08T23:00:00Z","episode":{"id":31,"seasonNumber":1,"episodeNumber":1},"series":{"id":3,"title":"Pack"}},
                {"episodeId":32,"seriesId":3,"date":"2026-11-08T23:00:01Z","episode":{"id":32,"seasonNumber":1,"episodeNumber":2},"series":{"id":3,"title":"Pack"}},
                {"episodeId":32,"seriesId":3,"date":"2026-11-09T01:00:00Z","episode":{"id":32,"seasonNumber":1,"episodeNumber":2},"series":{"id":3,"title":"Pack"}}]}"#,
    )
    .unwrap();
    let items = arrived_episodes(page.records, &|t| Action::search(t));
    let got: Vec<(&str, Option<&str>, Option<&str>, Option<i64>)> = items.iter().map(|it| (it.id.as_str(), it.subtitle.as_deref(), it.episode.as_deref(), it.added_ms)).collect();
    assert_eq!(
        got,
        [("got:series:1", Some("Honeydew"), Some("4"), parse_iso8601("2026-11-09T08:00:00Z")), ("got:series:3", Some("2 new episodes"), None, parse_iso8601("2026-11-09T01:00:00Z"))]
    );
}

#[test]
fn a_shows_episodes_of_one_day_are_one_tile() {
    let episodes: Vec<Episode> = serde_json::from_str(
        r#"[{"id":1,"title":"One","seasonNumber":2,"episodeNumber":1,"airDateUtc":"2026-11-10T08:00:00Z","series":{"id":5,"title":"Binge","images":[{"coverType":"fanart","remoteUrl":"https://a/f.jpg"}]}},
                {"id":2,"title":"Two","seasonNumber":2,"episodeNumber":2,"airDateUtc":"2026-11-10T08:00:00Z","series":{"id":5,"title":"Binge"}},
                {"id":3,"title":"Three","seasonNumber":2,"episodeNumber":3,"airDateUtc":"2026-11-10T08:00:00Z","series":{"id":5,"title":"Binge"}},
                {"id":4,"title":"Later","seasonNumber":2,"episodeNumber":4,"airDateUtc":"2026-11-11T08:00:00Z","series":{"id":5,"title":"Binge"}},
                {"id":6,"title":"Other","seasonNumber":1,"episodeNumber":5,"airDateUtc":"2026-11-10T09:00:00Z","series":{"id":6,"title":"Weekly"}}]"#,
    )
    .unwrap();
    let clock = Clock { now_ms: at("2026-11-09T09:00:00Z"), utc_offset_minutes: 0, next_offset: None };
    let window = Window::new(&clock, 7);
    let mut items = upcoming_episodes(episodes, &window, &clock, &|t| Action::search(t));
    items.sort_by_key(|(at, it)| (*at, it.id.clone()));
    let got: Vec<(&str, Option<&str>, Option<&str>)> = items.iter().map(|(_, it)| (it.title.as_str(), it.subtitle.as_deref(), it.episode.as_deref())).collect();
    assert_eq!(got, [("Binge", Some("Tomorrow, 3 episodes"), None), ("Weekly", Some("Tomorrow, Other"), Some("5")), ("Binge", Some("Wednesday, Later"), Some("4"))]);
    assert_eq!(items[0].0, at("2026-11-10T08:00:00Z"));
    assert_eq!(items[0].1.thumbnail.as_deref(), Some("https://a/f.jpg"));
    assert_eq!(items[0].1.action.search.as_deref(), Some("Binge"));
}

#[test]
fn an_episode_after_the_clocks_change_falls_on_the_day_it_airs() {
    let episodes = |json: &str| serde_json::from_str::<Vec<Episode>>(json).unwrap();
    let said = |clock: &Clock, json: &str| -> Vec<String> {
        let mut items = upcoming_episodes(episodes(json), &Window::new(clock, 7), clock, &|t| Action::search(t));
        items.sort_by_key(|(at, _)| *at);
        items.into_iter().map(|(_, it)| it.subtitle.unwrap_or_default()).collect()
    };
    // Friday noon in London, two days before the clocks go back an hour.
    let london = Clock { now_ms: at("2026-10-23T11:00:00Z"), utc_offset_minutes: 60, next_offset: Some((at("2026-10-25T01:00:00Z"), 0)) };
    let late = r#"[{"id":1,"title":"Before","seasonNumber":1,"episodeNumber":4,"airDateUtc":"2026-10-24T22:30:00Z","series":{"id":1,"title":"A"}},
        {"id":2,"title":"After","seasonNumber":1,"episodeNumber":5,"airDateUtc":"2026-10-26T23:30:00Z","series":{"id":2,"title":"B"}}]"#;
    // Half past eleven on Saturday night, and half past eleven on Monday night.
    assert_eq!(said(&london, late), ["Tomorrow, Before", "Monday, After"]);
    // Sunday evening in New York, a week before the clocks go forward an hour.
    let new_york = Clock { now_ms: at("2027-03-08T00:00:00Z"), utc_offset_minutes: -300, next_offset: Some((at("2027-03-14T07:00:00Z"), -240)) };
    let early = r#"[{"id":3,"title":"Past midnight","seasonNumber":1,"episodeNumber":6,"airDateUtc":"2027-03-14T04:30:00Z","series":{"id":3,"title":"C"}}]"#;
    assert_eq!(said(&new_york, early), ["Saturday, Past midnight"]);
    let early = r#"[{"id":3,"title":"Past midnight","seasonNumber":1,"episodeNumber":6,"airDateUtc":"2027-03-15T04:30:00Z","series":{"id":3,"title":"C"}}]"#;
    assert_eq!(said(&Clock { now_ms: at("2027-03-10T00:00:00Z"), ..new_york }, early), ["Monday, Past midnight"]);
    // The days asked for end at a midnight after the change.
    assert_eq!(Window::new(&london, 7).end_ms, at("2026-10-31T00:00:00Z"));
    assert_eq!(Window::new(&london, 1).end_ms, at("2026-10-24T23:00:00Z"));

    // A refresh takes the change from the TV.
    let tv = sdk::testing::Host::of::<Arr>();
    tv.next_utc_offset(at("2026-10-25T01:00:00Z"), 0);
    let window = Window::new(&london, 7);
    tv.set("sonarr", "http://nas:8989").set("sonarr_key", "k").answer("http://nas:8989/api/v3/system/status", r#"{"appName":"Sonarr"}"#);
    tv.answer(&format!("http://nas:8989/api/v3/calendar?start={}&end={}&includeSeries=true&includeEpisodeImages=true", iso_utc(window.start_ms), iso_utc(window.end_ms)), late);
    tv.answer("http://nas:8989/api/v3/queue?page=1&pageSize=50&includeSeries=true&includeEpisode=true", r#"{"records":[]}"#);
    tv.answer("http://nas:8989/api/v3/history?page=1&pageSize=60&sortKey=date&sortDirection=descending&eventType=3&includeSeries=true&includeEpisode=true", r#"{"records":[]}"#);
    let items = refresh_at(&london).unwrap();
    assert_eq!(items.iter().find(|it| it.id == "ep:2").and_then(|it| it.subtitle.as_deref()), Some("Monday, After"));
}

fn sonarr_only(tv: &sdk::testing::Host, clock: &Clock, days: i64) {
    let window = Window::new(clock, days);
    tv.set("sonarr", "http://nas:8989").set("sonarr_key", "k");
    tv.answer("http://nas:8989/api/v3/system/status", r#"{"appName":"Sonarr"}"#);
    tv.answer(
        &format!("http://nas:8989/api/v3/calendar?start={}&end={}&includeSeries=true&includeEpisodeImages=true", iso_utc(window.start_ms), iso_utc(window.end_ms)),
        r#"[{"id":12,"title":"Honeydew","seasonNumber":2,"episodeNumber":4,"airDateUtc":"2026-11-10T01:00:00Z","series":{"id":1,"title":"The Bear"}}]"#,
    );
    tv.answer("http://nas:8989/api/v3/queue?page=1&pageSize=50&includeSeries=true&includeEpisode=true", r#"{"records":[]}"#);
    tv.answer("http://nas:8989/api/v3/history?page=1&pageSize=60&sortKey=date&sortDirection=descending&eventType=3&includeSeries=true&includeEpisode=true", r#"{"records":[]}"#);
}

fn refresh_at(clock: &Clock) -> Result<Vec<Item>, String> {
    <Arr as sdk::Plugin>::refresh(&RefreshContext { now_ms: clock.now_ms, utc_offset_minutes: clock.utc_offset_minutes, ..Default::default() })
}

#[test]
fn the_rows_are_named_for_the_one_server_set_up() {
    let clock = Clock { now_ms: at("2026-11-09T09:00:00Z"), utc_offset_minutes: 0, next_offset: None };
    let tv = sdk::testing::Host::of::<Arr>();
    sonarr_only(&tv, &clock, 7);
    let items = refresh_at(&clock).unwrap();
    let rows: Vec<(&str, &str)> = items.iter().filter(|it| it.kind == ItemKind::Row).map(|it| (it.id.as_str(), it.title.as_str())).collect();
    assert_eq!(rows, [("upcoming", "Coming up on Sonarr"), ("downloading", "Downloading on Sonarr"), ("recent", "New on Sonarr")]);
    assert!(items.iter().any(|it| it.id == "ep:12"));
}

#[test]
fn with_both_addresses_taken_away_nothing_is_left_on_show() {
    const NOTHING: &str = "Nothing to show yet. Add a Sonarr or Radarr address and API key in the plugin's settings.";
    let clock = Clock { now_ms: at("2026-11-09T09:00:00Z"), utc_offset_minutes: 0, next_offset: None };
    let tv = sdk::testing::Host::of::<Arr>();
    let noted = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    assert_eq!((refresh_at(&clock), noted().as_deref()), (Ok(Vec::new()), Some(NOTHING)));
    sonarr_only(&tv, &clock, 7);
    assert!(refresh_at(&clock).unwrap().iter().any(|it| it.id == "ep:12"));
    assert_eq!(noted(), None);
    // An error here would leave the episodes on the home.
    tv.set("sonarr", "").set("sonarr_key", "");
    assert_eq!((refresh_at(&clock), noted().as_deref()), (Ok(Vec::new()), Some(NOTHING)));
}

#[test]
fn a_server_that_refuses_its_key_is_logged_while_the_other_is_shown() {
    let clock = Clock { now_ms: at("2026-11-09T09:00:00Z"), utc_offset_minutes: 0, next_offset: None };
    let tv = sdk::testing::Host::of::<Arr>();
    sonarr_only(&tv, &clock, 7);
    tv.set("radarr", "http://nas:7878").set("radarr_key", "wrong");
    tv.answer_with("GET", "http://nas:7878/api/v3/system/status", sdk::HttpResponse { status: 401, ..Default::default() });
    let items = refresh_at(&clock).unwrap();
    assert!(items.iter().any(|it| it.id == "ep:12"));
    assert!(!items.iter().any(|it| it.kind == ItemKind::Row), "both are set up, so the manifest's titles stand");
    assert!(tv.logs().iter().any(|l| l == "warn: Radarr rejected the API key. Check it in the plugin's settings."), "{:?}", tv.logs());
}

#[test]
fn days_past_the_bounds_are_read_as_the_bound() {
    let days = <Arr as sdk::Plugin>::manifest().settings.into_iter().find(|s| s.key == "days").unwrap();
    assert_eq!((days.min, days.max), (Some(1.0), Some(60.0)));
    let clock = Clock { now_ms: at("2026-11-09T09:00:00Z"), utc_offset_minutes: 0, next_offset: None };
    let tv = sdk::testing::Host::of::<Arr>();
    sonarr_only(&tv, &clock, 60);
    tv.set("days", "90");
    assert!(refresh_at(&clock).unwrap().iter().any(|it| it.id == "ep:12"));
}

#[test]
fn the_queue_is_one_tile_per_download() {
    let page: QueuePage<QueueRecord> = serde_json::from_str(
        r#"{"records":[
                {"downloadId":"ABC","title":"Pack.S01","status":"downloading","trackedDownloadState":"downloading","series":{"id":3,"title":"Pack","images":[{"coverType":"poster","remoteUrl":"https://a/p.jpg"}]},"episode":{"id":31,"title":"One","seasonNumber":1,"episodeNumber":1}},
                {"downloadId":"ABC","title":"Pack.S01","status":"downloading","trackedDownloadState":"downloading","series":{"id":3,"title":"Pack"},"episode":{"id":32,"title":"Two","seasonNumber":1,"episodeNumber":2}},
                {"downloadId":"DEF","status":"completed","trackedDownloadState":"importPending","series":{"id":1,"title":"The Bear"},"episode":{"id":12,"title":"Honeydew","seasonNumber":2,"episodeNumber":4}},
                {"downloadId":"GHI","status":"paused","movie":{"id":5,"title":"Static Bloom","images":[]}},
                {"downloadId":"JKL","status":"queued","title":"Nameless.Release"},
                {"status":"downloading"}]}"#,
    )
    .unwrap();
    let items = downloading_items(page.records, &|t| Action::search(t));
    let got: Vec<(&str, &str, Option<&str>)> = items.iter().map(|it| (it.id.as_str(), it.title.as_str(), it.subtitle.as_deref())).collect();
    assert_eq!(got, [("dl:ABC", "Pack", Some("Downloading, 2 episodes")), ("dl:DEF", "The Bear", Some("Arriving, Honeydew")), ("dl:GHI", "Static Bloom", Some("Paused")), ("dl:JKL", "Nameless.Release", Some("Waiting"))]);
    assert_eq!(items[0].poster.as_deref(), Some("https://a/p.jpg"));
    assert_eq!((items[1].season.as_deref(), items[1].episode.as_deref()), (Some("2"), Some("4")));
    assert_eq!(items[0].row.as_deref(), Some("downloading"));
}

#[test]
fn pictures_come_from_public_addresses_only() {
    let images: Vec<Image> = serde_json::from_str(r#"[{"coverType":"poster","url":"/MediaCover/1/poster.jpg"},{"coverType":"fanart","remoteUrl":" https://a/f.jpg "},{"coverType":"banner","remoteUrl":"javascript:x"}]"#).unwrap();
    assert_eq!(picture(&images, "poster"), None);
    assert_eq!(picture(&images, "fanart").as_deref(), Some("https://a/f.jpg"));
    assert_eq!(picture(&images, "banner"), None);
    assert_eq!(sdk::url_encode("The Bear & co"), "The%20Bear%20%26%20co");
}

#[test]
fn errors_name_the_server_and_what_to_check() {
    let s = Server { name: "Sonarr", url: "http://192.168.0.20:8989".into(), key: "k".into() };
    // Off the TV there is no host, so every fetch fails as an unreachable server would.
    assert_eq!(s.get_json::<Vec<Episode>>("/api/v3/calendar").err().as_deref(), Some("Sonarr didn't answer at 192.168.0.20:8989. Check the server, then try again."));
    assert_eq!(s.check_identity().err().as_deref(), Some("Sonarr didn't answer at 192.168.0.20:8989. Check the server, then try again."));
    assert!(Server::from_settings("Radarr", "radarr", "radarr_key").unwrap().is_none());
    assert!(<Arr as sdk::Plugin>::manifest().settings.iter().all(|s| !s.required));
    let status: Status = serde_json::from_str(r#"{"appName":"Radarr","version":"5.0"}"#).unwrap();
    assert_eq!(status.app_name, "Radarr");
}
