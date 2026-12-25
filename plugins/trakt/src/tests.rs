use super::*;
use sdk::Plugin;

const PLAYBACK: &str = r#"[
      {"progress": 25.5, "paused_at": "2026-10-20T22:01:32.000Z", "id": 13, "type": "movie",
       "movie": {"title": "Charade", "year": 1963, "runtime": 113, "ids": {"trakt": 100, "slug": "charade-1963"},
                 "images": {"fanart": ["walter.trakt.tv/images/movies/000/000/100/fanarts/medium/a.jpg"], "poster": ["walter.trakt.tv/images/movies/000/000/100/posters/thumb/p.jpg"]}}},
      {"progress": 60, "paused_at": "2026-10-21T20:00:00.000Z", "id": 14, "type": "episode",
       "episode": {"season": 2, "number": 4, "title": "Honeydew", "runtime": 30, "ids": {"trakt": 555}, "images": {"screenshot": ["walter.trakt.tv/images/episodes/000/000/555/screenshots/medium/s.jpg"]}},
       "show": {"title": "The Bear", "year": 2022, "ids": {"trakt": 1390}, "images": {"poster": ["walter.trakt.tv/images/shows/000/001/390/posters/thumb/p.jpg"]}}},
      {"progress": 10, "type": "podcast"}
    ]"#;

#[test]
fn paused_playback_becomes_resume_points() {
    let list: Vec<Playback> = serde_json::from_str(PLAYBACK).unwrap();
    let open = |t: &str| Action::search(t);
    let items: Vec<Item> = list.iter().filter_map(|p| resume_item(p, &open)).collect();
    assert_eq!(items.len(), 2);
    let movie = &items[0];
    assert_eq!(movie.id, "resume:movie:100");
    assert_eq!(movie.kind, ItemKind::Resume);
    assert_eq!(movie.progress, Some(0.255));
    assert_eq!(movie.duration_ms, Some(113 * 60_000));
    assert_eq!(movie.position_ms, Some((113.0 * 60_000.0 * 0.255) as i64));
    assert_eq!(movie.last_used_ms, parse_iso8601("2026-10-20T22:01:32.000Z"));
    assert_eq!(movie.thumbnail.as_deref(), Some("https://walter.trakt.tv/images/movies/000/000/100/fanarts/medium/a.jpg"));
    assert_eq!(movie.action.search.as_deref(), Some("Charade"));
    let ep = &items[1];
    assert_eq!(ep.title, "The Bear");
    assert_eq!(ep.subtitle.as_deref(), Some("Honeydew"));
    assert_eq!((ep.season.as_deref(), ep.episode.as_deref()), (Some("2"), Some("4")));
    assert!(ep.thumbnail.as_deref().unwrap().contains("screenshots"));
    assert!(ep.poster.as_deref().unwrap().contains("posters"));
}

#[test]
fn the_next_episode_and_the_watchlist_fill_their_rows() {
    let w: Watched = serde_json::from_str(r#"{"plays": 56, "last_watched_at": "2026-10-19T09:00:00.000Z", "show": {"title": "Severance", "year": 2022, "ids": {"trakt": 7}, "images": {"fanart": ["walter.trakt.tv/f.jpg"]}}}"#).unwrap();
    let p: Progress = serde_json::from_str(r#"{"aired": 19, "completed": 12, "next_episode": {"season": 2, "number": 3, "title": "Who Is Alive?", "ids": {"trakt": 9}}}"#).unwrap();
    let open = |t: &str| tv_search_action(t);
    let item = up_next_item(&w, p.next_episode.as_ref(), 5, &open).unwrap();
    assert_eq!(item.row.as_deref(), Some("upnext"));
    assert_eq!(item.subtitle.as_deref(), Some("Who Is Alive?"));
    assert_eq!(item.thumbnail.as_deref(), Some("https://walter.trakt.tv/f.jpg"));
    assert_eq!(item.action.view.as_deref(), Some("intent:#Intent;action=android.search.action.GLOBAL_SEARCH;S.query=Severance;end"));
    let done: Progress = serde_json::from_str(r#"{"aired": 19, "completed": 19, "next_episode": null}"#).unwrap();
    assert!(up_next_item(&w, done.next_episode.as_ref(), 5, &open).is_none());

    let l: Vec<Listed> = serde_json::from_str(r#"[{"rank": 1, "listed_at": "2026-10-21T10:00:00.000Z", "type": "movie", "movie": {"title": "Metropolis", "year": 1927, "ids": {"trakt": 3}}},
            {"rank": 2, "listed_at": "2026-01-01T10:00:00.000Z", "type": "show", "show": {"title": "Patience", "year": 2024, "ids": {"trakt": 4}}}]"#).unwrap();
    let now = parse_iso8601("2026-10-22T00:00:00Z").unwrap();
    let a = watchlist_item(&l[0], now, 2, &open).unwrap();
    assert_eq!(a.id, "list:movie:3");
    assert!(a.is_new);
    assert_eq!(a.row.as_deref(), Some("watchlist"));
    let b = watchlist_item(&l[1], now, 1, &open).unwrap();
    assert_eq!(b.id, "list:show:4");
    assert!(!b.is_new);
    assert_eq!(sdk::url_encode("The Bear & co"), "The%20Bear%20%26%20co");
}

#[test]
fn the_sign_in_instruction_names_the_code() {
    let d = Device { device_code: "x".into(), user_code: "5055CC52".into(), verification_url: "https://auth.trakt.tv/activate".into(), expires_ms: 0, interval_ms: 0, asked_ms: 0, client_id: String::new(), refused: None };
    assert_eq!(instruction(&d), "Sign in: on your phone open auth.trakt.tv/activate and enter 5055CC52, then press Refresh now here.");
    // Off the TV no setting is filled in, so the first one asked for is named.
    assert_eq!(Client::connect(0).err().as_deref(), Some("Add the client ID in the plugin's settings."));
}

#[test]
fn an_app_trakt_turns_away_is_told_to_check_its_id_and_its_github_link() {
    let said = "Trakt refused this Client ID. Check it against your app at developer.trakt.tv/apps, and link your GitHub account there: Trakt refuses an app without one.";
    // A new sign-in is refused before any code is given.
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").at(1_000).answer_with("POST", &format!("{AUTH}/oauth/device/code"), answer(403, ""));
    assert_eq!(<Trakt as sdk::Plugin>::refresh(&tv.context()).unwrap_err(), said);
    drop(tv);
    // An app that loses its approval is refused with the sign-in it has, which is kept.
    let tv = signed_in();
    tv.answer_with("GET", &format!("{API}/sync/playback?extended=full,images&limit=50"), answer(403, ""));
    assert_eq!(<Trakt as sdk::Plugin>::refresh(&tv.context()).unwrap_err(), said);
    assert!(tv.kept(TOKEN_KEY).is_some());
    assert!(<Trakt as sdk::Plugin>::manifest().settings[0].help.as_deref().unwrap().starts_with("At developer.trakt.tv/apps link your GitHub account, create an app"));
}

#[test]
fn what_is_up_next_comes_in_one_request_and_show_by_show_where_trakt_will_not_list_it() {
    let listed = format!("{API}/sync/progress/up_next?extended=images&page=1&limit=36&sort_by=activity&sort_how=desc");
    let playback = format!("{API}/sync/playback?extended=full,images&limit=50");
    let serve = |tv: &sdk::testing::Host| {
        tv.set("watchlist", "false");
        // The second episode of show 8 is paused part-way, so it is among the things to continue.
        tv.answer(&playback, r#"[{"id":1,"progress":40.0,"paused_at":"2026-10-19T09:00:00.000Z","type":"episode","episode":{"season":1,"number":2,"title":"Paused","ids":{"trakt":82}},"show":{"title":"Half","ids":{"trakt":8}}}]"#);
    };
    let show = |id: u32, title: &str, at: &str| format!(r#"{{"title":"{title}","year":2022,"ids":{{"trakt":{id}}}}}, "last_watched_at":"{at}""#);
    let next_of = |items: &[Item]| -> Vec<(String, String)> { items.iter().filter(|it| it.row.as_deref() == Some("upnext")).map(|it| (it.id.clone(), it.subtitle.clone().unwrap_or_default())).collect() };
    let wanted = [("next:7".to_string(), "Who Is Alive?".to_string()), ("next:9".to_string(), "Later".to_string())];

    let tv = signed_in();
    serve(&tv);
    tv.answer(
        &listed,
        r#"[{"show":{"title":"Older","year":2020,"ids":{"trakt":9}},"progress":{"aired":8,"completed":2,"last_watched_at":"2026-10-01T09:00:00.000Z","next_episode":{"season":1,"number":3,"title":"Later","ids":{"trakt":93}}}},
            {"show":{"title":"Severance","year":2022,"ids":{"trakt":7}},"progress":{"aired":19,"completed":12,"last_watched_at":"2026-10-19T09:00:00.000Z","next_episode":{"season":2,"number":3,"title":"Who Is Alive?","ids":{"trakt":73}}}},
            {"show":{"title":"Done","ids":{"trakt":6}},"progress":{"aired":8,"completed":8,"last_watched_at":"2026-10-20T09:00:00.000Z","next_episode":null}},
            {"show":{"title":"Half","ids":{"trakt":8}},"progress":{"aired":8,"completed":1,"last_watched_at":"2026-10-21T09:00:00.000Z","next_episode":{"season":1,"number":2,"title":"Paused","ids":{"trakt":82}}}}]"#,
    );
    // The show watched last comes first, one that is finished has nothing next, and a paused episode is not shown twice.
    assert_eq!(next_of(&<Trakt as sdk::Plugin>::refresh(&tv.context()).unwrap()), wanted);
    assert_eq!(tv.requests().iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [playback.as_str(), listed.as_str()]);
    drop(tv);

    // Where Trakt refuses the list, the sign-in is kept and each show is asked about.
    // So are they where it does not come in time, or is a list of something else.
    for refusal in [Ok(answer(404, "")), Ok(answer(401, "")), Ok(answer(403, "")), Ok(answer(200, r#"{"not":"a list"}"#)), Ok(answer(200, r#"[{"movie":{"title":"Charade"}}]"#)), Ok(answer(200, r#"[{"show":{"title":"Severance","ids":{"trakt":7}},"progress":{"aired":19,"completed":12}},{"show":{"title":"Older","ids":{"trakt":9}}}]"#)), Err("The server at https://api.trakt.tv/sync/progress/up_next?… took too long to answer.")] {
        let tv = signed_in();
        serve(&tv);
        match refusal {
            Ok(refusal) => tv.answer_with("GET", &listed, refusal),
            Err(failure) => tv.fail("GET", &listed, failure),
        };
        tv.answer(&format!("{API}/sync/watched/shows?extended=noseasons,images"), &format!(r#"[{{"show":{}}},{{"show":{}}},{{"show":{}}}]"#, show(9, "Older", "2026-10-01T09:00:00.000Z"), show(7, "Severance", "2026-10-19T09:00:00.000Z"), show(6, "Done", "2026-10-20T09:00:00.000Z")));
        let progress = |id: u32| format!("{API}/shows/{id}/progress/watched?hidden=false&specials=false&count_specials=false");
        tv.answer(&progress(6), r#"{"next_episode":null}"#).answer(&progress(7), r#"{"next_episode":{"season":2,"number":3,"title":"Who Is Alive?","ids":{"trakt":73}}}"#).answer(&progress(9), r#"{"next_episode":{"season":1,"number":3,"title":"Later","ids":{"trakt":93}}}"#);
        assert_eq!(next_of(&<Trakt as sdk::Plugin>::refresh(&tv.context()).unwrap()), wanted);
        assert_eq!(tv.requests().len(), 6);
        assert!(tv.logs().iter().any(|line| line.ends_with("asking show by show")), "{:?}", tv.logs());
        assert!(tv.kept(TOKEN_KEY).is_some_and(|token| String::from_utf8(token).unwrap().contains("9000000000000")));
    }

    // A list with nothing in it is taken at its word.
    let tv = signed_in();
    serve(&tv);
    tv.answer(&listed, "[]");
    assert!(next_of(&<Trakt as sdk::Plugin>::refresh(&tv.context()).unwrap()).is_empty());
    assert_eq!(tv.requests().len(), 2);
    drop(tv);

    // A pause asked for at the list ends the refresh, as it does anywhere.
    let tv = signed_in();
    serve(&tv);
    tv.answer_with("GET", &listed, answer(429, ""));
    assert_eq!(<Trakt as sdk::Plugin>::refresh(&tv.context()).unwrap_err(), PAUSE);
}

/// A TV signed in to Trakt, with the settings filled in.
fn signed_in() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
    tv.keep(TOKEN_KEY, r#"{"access":"tok","refresh":"r","expires_ms":9000000000000,"lifetime_ms":7776000000}"#);
    tv
}

fn answer(status: u16, body: &str) -> sdk::HttpResponse {
    sdk::HttpResponse { status, body: body.into(), ..Default::default() }
}

fn word(what: Deed, item: &str) -> Told {
    Told { what, item: item.into() }
}

#[test]
fn a_mark_is_added_to_the_history_and_its_pause_cleared_at_the_next_refresh() {
    let tv = signed_in();
    tv.set("upnext", "false").set("watchlist", "false");
    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), PLAYBACK);
    let shown = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap();
    assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100", "resume:episode:555"]);
    // A show's year is what tells it from another of the same name.
    assert_eq!(shown.iter().map(|item| item.year).collect::<Vec<_>>(), [Some(1963), Some(2022)]);

    // The mark on the episode goes to the history in one request that carries the sign-in.
    // A hide, and a mark on something that is not a pause, ask nothing of Trakt.
    tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":0,"episodes":1},"not_found":{"movies":[],"episodes":[]}}"#));
    Trakt::told(&[word(Deed::Hidden, "resume:movie:100"), word(Deed::Watched, "resume:episode:555"), word(Deed::Watched, "next:1390"), word(Deed::Shown, "list:movie:3")]).unwrap();
    let sent = tv.requests().into_iter().filter(|r| r.method == "POST").collect::<Vec<_>>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].url, format!("{API}/sync/history"));
    assert_eq!(sent[0].headers.get("Authorization").map(String::as_str), Some("Bearer tok"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(sent[0].body.as_deref().unwrap()).unwrap(), serde_json::json!({ "movies": [], "episodes": [{ "ids": { "trakt": 555 } }] }));
    assert!(tv.logs().iter().any(|line| line == "info: added 1 of 1 to the history at Trakt"), "{:?}", tv.logs());

    // The next refresh clears that pause at Trakt and no longer shows it. The film's stays.
    tv.answer_with("DELETE", &format!("{API}/sync/playback/14"), answer(204, ""));
    let shown = Trakt::refresh(&RefreshContext { now_ms: 2_000, ..Default::default() }).unwrap();
    assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100"]);
    let cleared: Vec<String> = tv.requests().into_iter().filter(|r| r.method == "DELETE").map(|r| r.url).collect();
    assert_eq!(cleared, [format!("{API}/sync/playback/14")]);
}

#[test]
fn only_the_newest_of_the_watchlist_is_asked_for() {
    let tv = signed_in();
    tv.set("upnext", "false");
    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), "[]");
    tv.answer(
        &format!("{API}/sync/watchlist/movies/added/desc?extended=images&page=1&limit=24"),
        r#"[{"listed_at": "2026-10-21T10:00:00.000Z", "type": "movie", "movie": {"title": "Metropolis", "year": 1927, "ids": {"trakt": 3}}}]"#,
    );
    tv.answer(
        &format!("{API}/sync/watchlist/shows/added/desc?extended=images&page=1&limit=24"),
        r#"[{"listed_at": "2026-10-22T10:00:00.000Z", "type": "show", "show": {"title": "Patience", "year": 2024, "ids": {"trakt": 4}}}]"#,
    );
    let shown = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap();
    assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["list:show:4", "list:movie:3"]);
    assert_eq!(tv.requests().len(), 3);
}

#[test]
fn a_mark_that_cannot_be_passed_on_says_why_and_leaves_the_sign_in_alone() {
    // With nothing told that Trakt keeps, nothing is asked and no sign-in is needed.
    let tv = sdk::testing::Host::of::<Trakt>();
    assert_eq!(Trakt::told(&[word(Deed::Hidden, "resume:episode:555"), word(Deed::Watched, "list:show:4")]), Ok(()));
    assert!(tv.requests().is_empty());
    // With no sign-in in use the mark is not sent, and none is started from here.
    tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
    assert!(Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap_err().contains("no sign-in in use"));
    tv.keep(TOKEN_KEY, r#"{"access":"tok","refresh":"r","expires_ms":500,"lifetime_ms":100}"#);
    assert!(Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap_err().contains("no sign-in in use"));
    assert!(tv.requests().is_empty());
    drop(tv);

    // A refusal is an error for the log, and the kept sign-in is as it was for the refresh.
    let tv = signed_in();
    let before = tv.kept(TOKEN_KEY);
    tv.answer_with("POST", &format!("{API}/sync/history"), answer(401, ""));
    assert_eq!(Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap_err(), "Trakt answered HTTP 401 when asked to add 1 to the history");
    assert_eq!(tv.kept(TOKEN_KEY), before);
    assert_eq!(tv.kept(CLEARED_KEY), None);
}

#[test]
fn only_so_many_cleared_pauses_are_remembered_and_a_new_pause_of_the_same_thing_is_kept() {
    let tv = signed_in();
    tv.set("upnext", "false").set("watchlist", "false");
    let earlier: Vec<u64> = (101..=100 + CLEARED_KEPT as u64).collect();
    tv.keep(CLEARED_KEY, serde_json::to_string(&earlier).unwrap());
    // Pauses as the version before kept them, one number for each item.
    tv.keep(PAUSES_KEY, r#"{"resume:episode:555":14}"#);
    tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":0,"episodes":1}}"#));
    Trakt::told(&[word(Deed::Watched, "resume:episode:555")]).unwrap();
    let kept: Vec<u64> = serde_json::from_slice(&tv.kept(CLEARED_KEY).unwrap()).unwrap();
    assert_eq!((kept.len(), kept[0], *kept.last().unwrap()), (CLEARED_KEPT, 102, 14));

    // The same episode paused again is another pause to Trakt, and is shown.
    let again = PLAYBACK.replace(r#""id": 14"#, r#""id": 15"#);
    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), &again);
    let shown = Trakt::refresh(&RefreshContext { now_ms: 2_000, ..Default::default() }).unwrap();
    assert!(shown.iter().any(|item| item.id == "resume:episode:555"));
    assert!(tv.requests().iter().all(|r| r.method != "DELETE"));
    // A pause that could not be cleared is left out all the same, and tried again.
    tv.keep(CLEARED_KEY, "[15]");
    tv.answer_with("DELETE", &format!("{API}/sync/playback/15"), answer(429, ""));
    let shown = Trakt::refresh(&RefreshContext { now_ms: 3_000, ..Default::default() }).unwrap();
    assert!(shown.iter().all(|item| item.id != "resume:episode:555"));
    assert!(tv.logs().iter().any(|line| line.contains("HTTP 429 when clearing a pause")), "{:?}", tv.logs());
}

#[test]
fn cleared_pauses_take_turns_so_one_that_keeps_failing_holds_up_none() {
    let tv = signed_in();
    tv.set("upnext", "false").set("watchlist", "false");
    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), PLAYBACK);
    tv.keep(CLEARED_KEY, "[13,14]");
    tv.answer_with("DELETE", &format!("{API}/sync/playback/13"), answer(500, ""));
    tv.answer_with("DELETE", &format!("{API}/sync/playback/14"), answer(500, ""));
    let deleted = || tv.requests().into_iter().filter(|r| r.method == "DELETE").map(|r| r.url.rsplit('/').next().unwrap().to_string()).collect::<Vec<_>>();
    for now_ms in [2_000, 3_000, 4_000] {
        let shown = Trakt::refresh(&RefreshContext { now_ms, ..Default::default() }).unwrap();
        assert!(shown.is_empty());
    }
    assert_eq!(deleted(), ["13", "14", "13"]);
}

#[test]
fn a_mark_clears_every_pause_of_the_thing() {
    let tv = signed_in();
    tv.set("upnext", "false").set("watchlist", "false");
    // Trakt lists two pauses of the same episode.
    let twice = PLAYBACK.replacen(r#"{"progress": 10, "type": "podcast"}"#, r#"{"progress": 30, "paused_at": "2026-10-19T20:00:00.000Z", "id": 16, "type": "episode", "episode": {"season": 2, "number": 4, "ids": {"trakt": 555}}, "show": {"title": "The Bear", "year": 2022, "ids": {"trakt": 1390}}}"#, 1);
    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), &twice);
    let shown = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap();
    assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100", "resume:episode:555"]);

    tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":0,"episodes":1}}"#));
    Trakt::told(&[word(Deed::Watched, "resume:episode:555")]).unwrap();
    assert_eq!(serde_json::from_slice::<Vec<u64>>(&tv.kept(CLEARED_KEY).unwrap()).unwrap(), [14, 16]);

    // Neither pause comes back under the tile, and each is cleared at a refresh of its own.
    tv.answer_with("DELETE", &format!("{API}/sync/playback/14"), answer(204, ""));
    tv.answer_with("DELETE", &format!("{API}/sync/playback/16"), answer(204, ""));
    for now_ms in [2_000, 3_000] {
        let shown = Trakt::refresh(&RefreshContext { now_ms, ..Default::default() }).unwrap();
        assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100"]);
    }
    let deleted: Vec<String> = tv.requests().into_iter().filter(|r| r.method == "DELETE").map(|r| r.url).collect();
    assert_eq!(deleted, [format!("{API}/sync/playback/14"), format!("{API}/sync/playback/16")]);
}

#[test]
fn a_mark_before_any_refresh_has_listed_the_pauses_says_its_pause_stays() {
    let tv = signed_in();
    tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":1,"episodes":0}}"#));
    Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap();
    assert!(tv.requests().iter().any(|r| r.url == format!("{API}/sync/history")));
    assert!(tv.logs().iter().any(|line| line.starts_with("info: no pause of resume:movie:100 is known, so it stays paused at Trakt")), "{:?}", tv.logs());
    assert_eq!(serde_json::from_slice::<Vec<u64>>(&tv.kept(CLEARED_KEY).unwrap()).unwrap(), Vec::<u64>::new());
}

#[test]
fn a_sign_in_code_outlives_a_bad_answer_from_trakt() {
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
    tv.keep(DEVICE_KEY, r#"{"device_code":"dev","user_code":"5055CC52","verification_url":"https://auth.trakt.tv/activate","expires_ms":600000}"#);
    // A fault at Trakt while the code is being typed in leaves the same code on the page.
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/token"), answer(502, ""));
    let said = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap_err();
    assert!(said.contains("5055CC52"), "{said}");
    assert!(tv.kept(DEVICE_KEY).is_some());
    assert_eq!(tv.requests().len(), 1);
    drop(tv);

    // A code that has run out at Trakt is let go, and a new one asked for.
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
    tv.keep(DEVICE_KEY, r#"{"device_code":"dev","user_code":"5055CC52","verification_url":"https://auth.trakt.tv/activate","expires_ms":600000}"#);
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/token"), answer(410, ""));
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/code"), answer(200, r#"{"device_code":"new","user_code":"A1B2C3D4","verification_url":"https://auth.trakt.tv/activate","expires_in":600,"interval":5}"#));
    let said = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap_err();
    assert!(said.contains("A1B2C3D4") && !said.contains("5055CC52"), "{said}");
}

#[test]
fn a_client_secret_trakt_refuses_is_said_and_the_code_still_works_once_it_is_right() {
    const CODE: &str = r#"{"device_code":"dev","user_code":"5055CC52","verification_url":"https://auth.trakt.tv/activate","expires_ms":600000,"interval_ms":6000,"client_id":"id"}"#;
    const REFUSED: &str = r#"{"error":"invalid_client","error_description":"client not found"}"#;
    let poll = format!("{AUTH}/oauth/device/token");
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").set("client_secret", "wrong").set("upnext", "false").set("watchlist", "false").at(10_000);
    tv.keep(DEVICE_KEY, CODE);
    let refresh = |now_ms: i64| Trakt::refresh(&RefreshContext { now_ms, ..Default::default() });
    tv.answer_with("POST", &poll, answer(401, REFUSED));
    tv.answer_with("POST", &poll, answer(200, SIGNED_IN));
    let said = refresh(10_000).unwrap_err();
    assert!(said.contains("refused the client secret") && !said.contains("5055CC52"), "{said}");
    // A refresh too soon for another poll says the same, and asks Trakt nothing.
    assert_eq!(refresh(12_000).unwrap_err(), said);
    assert_eq!(tv.requests().len(), 1);

    // A secret put right has not been refused, so the code shows until it can be tried.
    tv.set("client_secret", "right");
    assert!(refresh(13_000).unwrap_err().contains("5055CC52"));
    assert_eq!(tv.requests().len(), 1);
    // Then the code the person has already entered signs the TV in.
    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), "[]");
    assert_eq!(refresh(17_000).map(|items| items.len()), Ok(0));
    assert_eq!(sent_to(&tv, "/oauth/device/token")["code"], "dev");
    assert!(tv.requests().iter().all(|r| !r.url.ends_with("/oauth/device/code")));
    drop(tv);

    // An app with no secret typed is told that it may have one.
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").at(10_000);
    tv.keep(DEVICE_KEY, CODE);
    tv.answer_with("POST", &poll, answer(403, REFUSED));
    tv.answer_with("POST", &poll, answer(400, ""));
    assert!(refresh(10_000).unwrap_err().contains("has a client secret"));
    // Once Trakt takes the poll again the code is back on the page, and stays there.
    assert!(refresh(17_000).unwrap_err().contains("5055CC52"));
    assert!(refresh(19_000).unwrap_err().contains("5055CC52"));
    drop(tv);

    // A 403 that is not Trakt's own, as from a firewall in front of it, leaves the code on the page.
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").set("client_secret", "right").at(10_000);
    tv.keep(DEVICE_KEY, CODE);
    tv.answer_with("POST", &poll, answer(403, "<html>Access denied</html>"));
    assert!(refresh(10_000).unwrap_err().contains("5055CC52"));
    assert!(refresh(12_000).unwrap_err().contains("5055CC52"));
    drop(tv);

    // A code asked for with another Client ID is let go, and a new one asked for.
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "other").at(10_000);
    tv.keep(DEVICE_KEY, CODE);
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/code"), answer(200, r#"{"device_code":"new","user_code":"A1B2C3D4","verification_url":"https://auth.trakt.tv/activate","expires_in":600,"interval":5}"#));
    assert!(refresh(10_000).unwrap_err().contains("A1B2C3D4"));
    assert!(tv.requests().iter().all(|r| !r.url.ends_with("/oauth/device/token")));
}

/// The body of the last request to the sign-in endpoint at `path`.
fn sent_to(tv: &sdk::testing::Host, path: &str) -> serde_json::Value {
    let request = tv.requests().into_iter().rfind(|r| r.url == format!("{AUTH}{path}")).unwrap();
    serde_json::from_str(request.body.as_deref().unwrap()).unwrap()
}

const SIGNED_IN: &str = r#"{"access_token":"new","token_type":"bearer","expires_in":604800,"refresh_token":"r2","scope":"public","created_at":1}"#;

#[test]
fn an_app_without_a_client_secret_signs_in_and_renews() {
    let tv = sdk::testing::Host::of::<Trakt>();
    tv.set("client_id", "id").set("upnext", "false").set("watchlist", "false").at(1_000);
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/code"), answer(200, r#"{"device_code":"dev","user_code":"A1B2C3D4","verification_url":"https://auth.trakt.tv/activate","expires_in":600,"interval":6}"#));
    let refresh = |now_ms: i64| Trakt::refresh(&RefreshContext { now_ms, ..Default::default() });
    assert!(refresh(1_000).unwrap_err().contains("A1B2C3D4"));
    assert_eq!(sent_to(&tv, "/oauth/device/code"), serde_json::json!({ "client_id": "id" }));

    // The page refreshes sooner than Trakt lets the code be polled, so that one asks nothing.
    assert!(refresh(6_000).unwrap_err().contains("A1B2C3D4"));
    assert_eq!(tv.requests().len(), 1);
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/token"), answer(400, ""));
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/token"), answer(200, SIGNED_IN));
    assert!(refresh(11_000).unwrap_err().contains("A1B2C3D4"));
    assert!(refresh(16_000).unwrap_err().contains("A1B2C3D4"));
    assert_eq!(tv.requests().len(), 2);

    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), "[]");
    assert_eq!(refresh(21_000).map(|items| items.len()), Ok(0));
    assert_eq!(sent_to(&tv, "/oauth/device/token"), serde_json::json!({ "code": "dev", "client_id": "id" }));
    assert_eq!(tv.kept(DEVICE_KEY), None);

    // A week on the sign-in is renewed, still with no secret.
    tv.answer_with("POST", &format!("{AUTH}/oauth/token"), answer(200, SIGNED_IN));
    refresh(21_000 + WEEK_MS).unwrap();
    let sent = sent_to(&tv, "/oauth/token");
    assert_eq!((sent["refresh_token"].as_str(), sent["client_id"].as_str(), sent.get("client_secret")), (Some("r2"), Some("id"), None));
}

#[test]
fn an_older_app_still_sends_its_client_secret() {
    let tv = signed_in();
    tv.set("upnext", "false").set("watchlist", "false");
    tv.keep(TOKEN_KEY, r#"{"access":"tok","refresh":"r","expires_ms":0,"lifetime_ms":100}"#);
    tv.answer_with("POST", &format!("{AUTH}/oauth/token"), answer(200, SIGNED_IN));
    tv.answer_with("POST", &format!("{AUTH}/oauth/token"), answer(400, r#"{"error":"invalid_grant","error_description":"session not found"}"#));
    tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), "[]");
    Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap();
    assert_eq!(sent_to(&tv, "/oauth/token")["client_secret"], "secret");

    // A refused renewal goes on to a new code, and the poll for it carries the secret too.
    tv.keep(TOKEN_KEY, r#"{"access":"tok","refresh":"r","expires_ms":0,"lifetime_ms":100}"#);
    tv.keep(DEVICE_KEY, r#"{"device_code":"dev","user_code":"5055CC52","verification_url":"https://auth.trakt.tv/activate","expires_ms":600000}"#);
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/token"), answer(400, ""));
    assert!(Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap_err().contains("5055CC52"));
    assert_eq!(sent_to(&tv, "/oauth/device/token"), serde_json::json!({ "code": "dev", "client_id": "id", "client_secret": "secret" }));
}

fn token(expires_ms: i64, lifetime_ms: i64) -> Token {
    Token { access: "old".into(), refresh: "r".into(), expires_ms, lifetime_ms }
}

#[test]
fn renewal_is_due_when_a_fifth_of_the_life_is_left() {
    let day = 86_400_000;
    assert!(!token(day, day).due(0));
    assert!(!token(day, day).due(day - 5 * HOUR_MS));
    assert!(token(day, day).due(day - 4 * HOUR_MS));
    assert!(!token(90 * day, 90 * day).due(60 * day));
    assert!(token(90 * day, 90 * day).due(75 * day));
    // A token saved before its lifetime was kept renews a week ahead, as it did.
    let old: Token = serde_json::from_str(r#"{"access": "a", "refresh": "r", "expires_ms": 1000000000}"#).unwrap();
    assert!(old.due(1_000_000_000 - WEEK_MS + 1));
    assert!(!old.due(1_000_000_000 - WEEK_MS - 1));
}

#[test]
fn only_a_refused_renewal_asks_for_a_new_sign_in() {
    assert!(matches!(after_renewal(token(10, 10), Err(RenewError::Refused(401)), 0), Renewed::SignInAgain));
    assert!(matches!(after_renewal(token(10, 10), Err(RenewError::Failed("HTTP 503".into())), 0), Renewed::Use(t) if t.access == "old"));
    assert!(matches!(after_renewal(token(10, 10), Err(RenewError::Failed("timed out".into())), 20), Renewed::TryLater(e) if e == "Could not renew the Trakt sign-in. It tries again on the next refresh."));
    assert!(matches!(after_renewal(token(10, 10), Ok(token(99, 99)), 0), Renewed::Use(t) if t.expires_ms == 99));
}

#[test]
fn signed_out_it_asks_for_a_code_again_and_keeps_nothing_of_the_old_account() {
    let tv = signed_in();
    tv.keep(PAUSES_KEY, r#"{"resume:movie:100":[7]}"#).keep(CLEARED_KEY, "[7]").keep(TRIED_KEY, "7");
    assert!(tv.sign_out());
    assert_eq!((tv.kept(TOKEN_KEY), tv.kept(PAUSES_KEY), tv.kept(CLEARED_KEY), tv.kept(TRIED_KEY)), (None, None, None, None));
    // A mark finds no sign-in and asks nothing.
    assert!(Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap_err().contains("no sign-in in use"));
    assert!(tv.requests().is_empty());
    // The refresh asks for a code with the app's details, which are settings and stay.
    tv.answer_with("POST", &format!("{AUTH}/oauth/device/code"), answer(200, r#"{"device_code":"new","user_code":"A1B2C3D4","verification_url":"https://auth.trakt.tv/activate","expires_in":600,"interval":5}"#));
    let said = Trakt::refresh(&tv.context()).unwrap_err();
    assert!(said.contains("A1B2C3D4"), "{said}");
    assert_eq!(tv.requests().len(), 1);
    assert!(!tv.requests()[0].headers.contains_key("Authorization"));
    assert!(tv.kept(DEVICE_KEY).is_some() && tv.kept(TOKEN_KEY).is_none());
}
