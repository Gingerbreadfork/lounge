use super::*;

#[test]
fn the_address_help_fits_the_tv_whole() {
    let manifest = <Kodi as sdk::Plugin>::manifest();
    let help = manifest.settings.iter().find(|s| s.key == "server").and_then(|s| s.help.clone()).unwrap();
    assert!(help.chars().count() <= 160, "{} characters", help.chars().count());
    assert!(help.contains("Allow remote control via HTTP"));
}

#[test]
fn kodi_on_this_tv_is_reached_through_localhost() {
    assert_eq!(on_localhost("http://192.168.0.30:8080"), "http://localhost:8080");
    assert_eq!(on_localhost("https://tv.home/kodi"), "https://localhost/kodi");
    assert!(Server::new("http://127.0.0.1:8080", None, "").on_this_tv());
    assert!(!Server::new("http://192.168.0.30:8080", None, "").on_this_tv());
    // The TV's own address on the home network is known from where its phone page is.
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.callback("http://192.168.0.30:8787/plugin/kodi");
    assert!(Server::new("http://192.168.0.30:8080", None, "").on_this_tv());
    assert!(!Server::new("http://192.168.0.31:8080", None, "").on_this_tv());
}

#[test]
fn search_results_take_turns() {
    assert_eq!(take_turns(["m1", "m2", "m3"], ["s1"]), ["m1", "s1", "m2", "m3"]);
    assert_eq!(take_turns(Vec::<&str>::new(), ["s1", "s2"]), ["s1", "s2"]);
}

/// The rule for titles that hold `text`.
fn holds(text: &str) -> Value {
    json!({"field": "title", "operator": "contains", "value": text})
}

/// Whether Kodi would find `title` by `filter`, telling capitals from small letters as its
/// database does.
fn finds(filter: &Value, title: &str) -> bool {
    let each = |how: &str| filter[how].as_array().map(|filters| filters.iter().map(|filter| finds(filter, title)).collect::<Vec<_>>());
    if let Some(all) = each("and") {
        return !all.is_empty() && all.into_iter().all(|found| found);
    }
    if let Some(any) = each("or") {
        return any.into_iter().any(|found| found);
    }
    assert_eq!((&filter["field"], &filter["operator"]), (&json!("title"), &json!("contains")));
    title.to_ascii_lowercase().contains(&filter["value"].as_str().unwrap().to_ascii_lowercase())
}

#[test]
fn a_title_beyond_plain_latin_is_found_however_its_words_are_capitalised() {
    for (query, title) in [
        ("гарри поттер и", "Гарри Поттер и узник Азкабана"),
        ("пираты карибского моря", "Пираты Карибского моря"),
        ("мастер и маргарита", "Мастер и Маргарита"),
        ("Мастер И Маргарита", "Мастер и Маргарита"),
        ("МАТРИЦА 2", "Матрица 2"),
        ("иван васильевич ме", "Иван Васильевич меняет профессию"),
        ("дмб", "ДМБ"),
        ("élite", "Élite"),
    ] {
        assert!(finds(&title_filter(query), title), "{query}");
    }
    for (query, title) in [("гарри поттер", "Гарри"), ("матрица", "Мастер и Маргарита")] {
        assert!(!finds(&title_filter(query), title), "{query}");
    }
    let forms = |forms: &[&str]| json!({"or": forms.iter().map(|form| holds(form)).collect::<Vec<_>>()});
    assert_eq!(title_filter("Матрица"), forms(&["Матрица", "МАТРИЦА", "матрица"]));
    assert_eq!(title_filter("матрица HD"), json!({"and": [forms(&["матрица", "Матрица", "МАТРИЦА"]), holds("HD")]}));
    assert_eq!(title_filter("千と千尋"), holds("千と千尋"));
}

#[test]
fn a_search_asks_kodi_for_films_and_shows_by_that_filter() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080");
    let nothing = [r#"{"movies":[]}"#, r#"{"tvshows":[]}"#];
    for (query, filter) in [("The mat", holds("The mat")), ("гарри поттер", title_filter("гарри поттер"))] {
        let before = calls(&tv).len();
        kodi_answers(&tv, &nothing);
        Kodi::search(query, 10).unwrap();
        let asked: Vec<(Value, Value)> = calls(&tv)[before..].iter().map(|call| (call["method"].clone(), call["params"]["filter"].clone())).collect();
        assert_eq!(asked, [(json!("VideoLibrary.GetMovies"), filter.clone()), (json!("VideoLibrary.GetTVShows"), filter)], "{query}");
    }
}

fn kodi() -> Server {
    Server::new("http://kodi.lan:8080", Some("kodi"), "s3cret")
}

const RPC: &str = "http://kodi.lan:8080/jsonrpc";

fn reply(result: &str) -> sdk::HttpResponse {
    sdk::HttpResponse { status: 200, body: format!(r#"{{"id":1,"jsonrpc":"2.0","result":{result}}}"#), ..Default::default() }
}

/// Kodi's answers to the coming calls, in turn.
fn kodi_answers(tv: &sdk::testing::Host, results: &[&str]) {
    for result in results {
        tv.answer_with("POST", RPC, reply(result));
    }
}

/// The TV after another call, with the store of `tv` and the settings of these tests, and
/// no answers or requests yet.
fn anew(tv: sdk::testing::Host) -> sdk::testing::Host {
    let kept: Vec<(&str, Option<Vec<u8>>)> = [MARKED_KEY, SETTLED_KEY, PUBLISHED_KEY].into_iter().map(|key| (key, tv.kept(key))).collect();
    drop(tv);
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080").set("pvr", "false");
    for (key, value) in kept.into_iter().filter_map(|(key, value)| Some((key, value?))) {
        tv.keep(key, value);
    }
    tv
}

/// Every JSON-RPC call made.
fn calls(tv: &sdk::testing::Host) -> Vec<Value> {
    tv.requests().iter().map(|r| serde_json::from_str(r.body.as_deref().unwrap()).unwrap()).collect()
}

fn sets(tv: &sdk::testing::Host) -> Vec<Value> {
    calls(tv).into_iter().filter(|call| call["method"].as_str().is_some_and(|m| m.starts_with("VideoLibrary.Set"))).collect()
}

fn film(id: u64, last: &str, position: f64) -> Movie {
    serde_json::from_str(&format!(r#"{{"movieid":{id},"title":"Film {id}","playcount":0,"lastplayed":"{last}","resume":{{"position":{position},"total":5000}}}}"#)).unwrap()
}

/// A mark made an hour past midnight on the TV's clock.
fn mark(id: u64, last: &str, position: f64, server: &str) -> Mark {
    Mark { item: format!("movie:{id}"), at_ms: 3_600_000, server: server.into(), lastplayed: Some(last.into()), position }
}

fn settled(tv: &sdk::testing::Host) -> Vec<String> {
    serde_json::from_slice::<Vec<Mark>>(&tv.kept(SETTLED_KEY).unwrap_or_default()).unwrap_or_default().into_iter().map(|mark| mark.item).collect()
}

#[test]
fn a_mark_is_noted_at_once_and_set_in_kodi_by_the_next_refresh() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080").set("pvr", "false").at(1_000_000);
    let word = |what: Deed, item: &str| Told { what, item: item.into() };
    // Before any refresh there is no tile it could have come from, so nothing is noted.
    assert!(Kodi::told(&[word(Deed::Watched, "movie:12")]).is_err());
    assert_eq!(tv.kept(MARKED_KEY), None);

    let movies = r#"{"movies":[{"movieid":12,"title":"Charade","playcount":2,"lastplayed":"2026-12-01 21:00:00","resume":{"position":1700,"total":6780}},
            {"movieid":13,"title":"Laura","playcount":0,"lastplayed":"2026-12-01 20:00:00","resume":{"position":60,"total":5000}}]}"#;
    let episodes = r#"{"episodes":[{"episodeid":500,"title":"Pilot","showtitle":"Fargo","lastplayed":"2026-12-01 19:00:00","resume":{"position":300,"total":3000}}]}"#;
    kodi_answers(&tv, &[movies, episodes, r#"{"tvshows":[]}"#, r#"{"movies":[]}"#, r#"{"episodes":[]}"#]);
    Kodi::refresh(&RefreshContext { now_ms: 1_000_000, ..Default::default() }).unwrap();

    // A refresh that fails part-way publishes nothing, so the tiles on screen are still those
    // of the one before, and so is what a mark keeps.
    let tv = anew(tv);
    let published = tv.kept(PUBLISHED_KEY);
    kodi_answers(&tv, &[r#"{"movies":[{"movieid":12,"lastplayed":"2026-12-02 08:00:00","resume":{"position":2500,"total":6780}}]}"#, episodes]);
    tv.fail("POST", RPC, "connection refused");
    assert!(Kodi::refresh(&RefreshContext { now_ms: 1_000_000, ..Default::default() }).is_err());
    assert_eq!(tv.kept(PUBLISHED_KEY), published);

    let tv = anew(tv);
    tv.at(1_000_000);
    // A hide, an up-next tile, a newly added one and a channel are not marks on the library.
    assert_eq!(Kodi::told(&[word(Deed::Hidden, "movie:12"), word(Deed::Watched, "next:episode:77"), word(Deed::Watched, "recent:movie:12"), word(Deed::Watched, "channel:3")]), Ok(()));
    assert_eq!(tv.kept(MARKED_KEY), None);
    // A mark is noted without asking Kodi anything, since Kodi is seldom awake to answer.
    assert_eq!(Kodi::told(&[word(Deed::Watched, "movie:12"), word(Deed::Watched, "episode:500")]), Ok(()));
    assert!(tv.requests().is_empty());
    let marks: Vec<Mark> = serde_json::from_slice(&tv.kept(MARKED_KEY).unwrap()).unwrap();
    assert_eq!(marks[0], Mark { item: "movie:12".into(), at_ms: 1_000_000, server: "http://kodi.lan:8080".into(), lastplayed: Some("2026-12-01 21:00:00".into()), position: 1700.0 });

    // The next refresh finds the film as it was, with two plays behind it, and sets a third
    // with no place to resume from. The episode is not part-way through any more.
    let tv = anew(tv);
    kodi_answers(&tv, &[movies, r#"{"episodes":[]}"#, "[]", r#""OK""#, r#"{"tvshows":[]}"#, r#"{"movies":[]}"#, r#"{"episodes":[]}"#]);
    let shown = Kodi::refresh(&RefreshContext { now_ms: 2_000_000, ..Default::default() }).unwrap();
    assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["movie:13"]);
    let set = sets(&tv);
    assert_eq!(set.len(), 1);
    assert_eq!((set[0]["method"].as_str(), &set[0]["params"]), (Some("VideoLibrary.SetMovieDetails"), &json!({"movieid": 12, "playcount": 3, "resume": {"position": 0, "total": 0}})));
    // Both marks are dealt with, so the refresh after sets nothing again.
    assert_eq!(settled(&tv), ["movie:12", "episode:500"]);
    let tv = anew(tv);
    kodi_answers(&tv, &[movies, r#"{"episodes":[]}"#, r#"{"tvshows":[]}"#, r#"{"movies":[]}"#, r#"{"episodes":[]}"#]);
    Kodi::refresh(&RefreshContext { now_ms: 3_000_000, ..Default::default() }).unwrap();
    assert!(sets(&tv).is_empty());
}

#[test]
fn a_mark_is_set_only_when_kodi_says_what_it_said_when_the_tile_was_published() {
    let kodi = kodi();
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080");
    let here = "http://kodi.lan:8080";
    // Kodi's clock reads hours ahead of the TV's for the first two, and behind for the third.
    let marks = vec![
        mark(1, "1970-01-01 05:00:00", 600.0, here),
        mark(2, "1970-01-01 05:00:00", 600.0, "http://other:8080"),
        mark(3, "1970-01-01 00:10:00", 600.0, here),
        mark(4, "1970-01-01 00:10:00", 600.0, here),
        mark(5, "1970-01-01 00:10:00", 600.0, here),
    ];
    tv.keep(MARKED_KEY, serde_json::to_string(&marks).unwrap());
    kodi_answers(&tv, &["[]", r#""OK""#]);
    // Film 3 was played on since the mark, though Kodi's time for it is before the mark's,
    // film 4 resumes elsewhere, and film 5 is not listed as part-way through.
    let mut movies = vec![film(1, "1970-01-01 05:00:00", 600.0), film(2, "1970-01-01 05:00:00", 600.0), film(3, "1970-01-01 00:20:00", 900.0), film(4, "1970-01-01 00:10:00", 900.0)];
    kodi.set_marks(&mut movies, &mut Vec::new());
    let set = sets(&tv);
    assert_eq!(set.iter().map(|call| call["params"]["movieid"].as_u64().unwrap()).collect::<Vec<_>>(), [1]);
    assert_eq!(movies.iter().map(|m| m.movieid).collect::<Vec<_>>(), [2, 3, 4]);
    assert_eq!(settled(&tv), ["movie:1", "movie:2", "movie:3", "movie:4", "movie:5"]);
    // The list of marks is for `told` alone to write, and is as it was.
    assert_eq!(tv.kept(MARKED_KEY).as_deref(), Some(serde_json::to_string(&marks).unwrap().as_bytes()));
}

#[test]
fn a_mark_names_the_kodi_its_tile_came_from() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Kodi>();
    // The address was changed after the last refresh, whose tiles are still on screen.
    tv.set("server", "http://other:8080");
    let places = (0..MARKS_KEPT as u64 + 5).map(|n| Place { item: format!("movie:{n}"), lastplayed: Some("2026-12-01 21:00:00".into()), position: 60.0 }).collect();
    tv.keep(PUBLISHED_KEY, serde_json::to_string(&Published { server: "http://kodi.lan:8080".into(), places }).unwrap());
    let watched = |item: &str| Told { what: Deed::Watched, item: item.into() };
    let err = Kodi::told(&[watched("movie:1"), watched("movie:999")]).unwrap_err();
    assert!(err.contains("movie:999") && !err.contains("movie:1,"), "{err}");
    let kept: Vec<Mark> = serde_json::from_slice(&tv.kept(MARKED_KEY).unwrap()).unwrap();
    assert_eq!((kept.len(), kept[0].server.as_str()), (1, "http://kodi.lan:8080"));
    // So the refresh against the new address sets nothing.
    Server::new("http://other:8080", None, "").set_marks(&mut vec![film(1, "2026-12-01 21:00:00", 60.0)], &mut Vec::new());
    assert!(tv.requests().is_empty());
    assert_eq!(settled(&tv), ["movie:1"]);

    // Only so many marks are kept, the latest of them.
    let many: Vec<Told> = (0..MARKS_KEPT as u64 + 5).map(|n| watched(&format!("movie:{n}"))).collect();
    Kodi::told(&many).unwrap();
    let kept: Vec<Mark> = serde_json::from_slice(&tv.kept(MARKED_KEY).unwrap()).unwrap();
    assert_eq!((kept.len(), kept[0].item.as_str()), (MARKS_KEPT, "movie:5"));
}

#[test]
fn a_mark_kodi_turns_down_is_dropped_and_one_it_cannot_take_waits() {
    let kodi = kodi();
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080");
    let last = "2026-12-01 21:00:00";
    let marks: Vec<Mark> = (1..=8).map(|id| mark(id, last, 60.0, "http://kodi.lan:8080")).collect();
    tv.keep(MARKED_KEY, serde_json::to_string(&marks).unwrap());
    let mut movies: Vec<Movie> = (1..=8).map(|id| film(id, last, 60.0)).collect();
    tv.answer_with("POST", RPC, reply("[]"));
    tv.answer_with("POST", RPC, sdk::HttpResponse { status: 200, body: r#"{"id":1,"jsonrpc":"2.0","error":{"code":-32602,"message":"Invalid params."}}"#.into(), ..Default::default() });
    tv.answer_with("POST", RPC, reply(r#""OK""#));
    // Only so many are sent in one refresh. The one turned down is not tried again.
    kodi.set_marks(&mut movies, &mut Vec::new());
    assert_eq!(sets(&tv).len(), MARKS_SENT);
    assert_eq!(settled(&tv), ["movie:1", "movie:2", "movie:3", "movie:4", "movie:5"]);
    assert!(tv.logs().iter().any(|line| line.contains("turned down marking movie 1")), "{:?}", tv.logs());
    let tv = anew(tv);
    kodi_answers(&tv, &["[]", r#""OK""#]);
    kodi.set_marks(&mut movies, &mut Vec::new());
    assert_eq!(sets(&tv).iter().map(|call| call["params"]["movieid"].as_u64().unwrap()).collect::<Vec<_>>(), [6, 7, 8]);
    assert_eq!(movies.iter().map(|m| m.movieid).collect::<Vec<_>>(), [1]);
    drop(tv);

    // A Kodi that stops answering keeps the marks for later and is not asked again.
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080");
    tv.keep(MARKED_KEY, serde_json::to_string(&marks[..3]).unwrap());
    tv.answer_with("POST", RPC, reply("[]"));
    tv.fail("POST", RPC, "connection refused");
    kodi.set_marks(&mut (1..=3).map(|id| film(id, last, 60.0)).collect(), &mut Vec::new());
    assert_eq!(sets(&tv).len(), 1);
    assert!(settled(&tv).is_empty());
}

#[test]
fn a_mark_on_what_kodi_is_playing_is_left_to_kodi() {
    let kodi = kodi();
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080");
    let last = "2026-12-01 21:00:00";
    tv.keep(MARKED_KEY, serde_json::to_string(&[mark(12, last, 60.0, "http://kodi.lan:8080"), mark(13, last, 60.0, "http://kodi.lan:8080")]).unwrap());
    kodi_answers(&tv, &[r#"[{"playerid":1,"type":"video","playertype":"internal"}]"#, r#"{"item":{"id":12,"type":"movie","label":"Film 12"}}"#, r#""OK""#]);
    kodi.set_marks(&mut vec![film(12, last, 60.0), film(13, last, 60.0)], &mut Vec::new());
    let methods: Vec<String> = calls(&tv).iter().map(|call| call["method"].as_str().unwrap().to_string()).collect();
    assert_eq!(methods, ["Player.GetActivePlayers", "Player.GetItem", "VideoLibrary.SetMovieDetails"]);
    assert_eq!(calls(&tv)[1]["params"], json!({"playerid": 1}));
    assert_eq!(sets(&tv)[0]["params"]["movieid"], 13);
    assert_eq!(settled(&tv), ["movie:12", "movie:13"]);
}

#[test]
fn a_paused_movie_is_a_resume_point_with_its_art_through_kodi() {
    let reply: Reply<Movies> = serde_json::from_str(r#"{"id":1,"jsonrpc":"2.0","result":{"limits":{"end":1,"start":0,"total":1},"movies":[
            {"movieid":12,"label":"Charade","title":"Charade","year":1963,"runtime":6780,"playcount":0,"lastplayed":"2026-10-20 21:14:33","dateadded":"2026-09-01 10:00:00",
             "genre":["Comedy","Mystery"],"plot":" A widow is chased through Paris for a fortune she knows nothing of. ",
             "resume":{"position":1700.5,"total":6780},
             "art":{"poster":"image://http%3a%2f%2fimage.tmdb.org%2ft%2fp%2foriginal%2fabc.jpg/","fanart":"image://smb%3a%2f%2fnas%2fmovies%2fCharade%2ffanart.jpg/"}}]}}"#).unwrap();
    let m = &reply.result.unwrap().movies[0];
    let item = kodi().movie_item(m, true, 600);
    assert_eq!(item.id, "movie:12");
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!(item.duration_ms, Some(6_780_000));
    assert_eq!((item.year, item.genres.as_slice()), (Some(1963), ["Comedy".to_string(), "Mystery".to_string()].as_slice()));
    assert_eq!(item.summary.as_deref(), Some("A widow is chased through Paris for a fortune she knows nothing of."));
    assert_eq!(item.position_ms, Some(1_700_500));
    assert!((item.progress.unwrap() - 0.2508).abs() < 0.001);
    assert_eq!(item.last_used_ms, Some(sdk::epoch_ms(2026, 10, 20, 21, 14, 33, 600)));
    assert_eq!(item.poster.as_deref(), Some("http://kodi.lan:8080/image/image%3A%2F%2Fhttp%253a%252f%252fimage.tmdb.org%252ft%252fp%252foriginal%252fabc.jpg%2F"));
    assert_eq!(item.sent_with_pictures().get("Authorization").map(String::as_str), Some("Basic a29kaTpzM2NyZXQ="));
    assert!(item.thumbnail.as_deref().unwrap().contains("fanart.jpg"));
    assert_eq!(item.action.resolve.as_deref(), Some("movie:12"));
    let plain = kodi().movie_item(m, false, 0);
    assert_eq!(plain.kind, ItemKind::Program);
    assert_eq!(plain.progress, None);
    let open = Server::new("http://kodi.lan:8080", None, "");
    assert_eq!(open.art(Some(&Value::String("image://x/".into()))).as_deref(), Some("http://kodi.lan:8080/image/image%3A%2F%2Fx%2F"));
    assert!(open.movie_item(m, true, 0).picture_headers.is_empty());
}

#[test]
fn the_password_goes_with_the_pictures_and_never_in_an_address() {
    let k = Server::new("http://kodi.lan:8080", Some("kodi"), "p@ss:word");
    let basic = format!("Basic {}", base64(b"kodi:p@ss:word"));
    let movies: Movies = serde_json::from_str(r#"{"movies":[{"movieid":12,"title":"Charade","art":{"poster":"image://p/","fanart":"image://f/"}}]}"#).unwrap();
    let shows: Shows = serde_json::from_str(r#"{"tvshows":[{"tvshowid":5,"title":"The Bear","art":{"poster":"image://sp/"}}]}"#).unwrap();
    let episodes: Episodes = serde_json::from_str(r#"{"episodes":[{"episodeid":77,"title":"Honeydew","showtitle":"The Bear","tvshowid":5}]}"#).unwrap();
    let channels: Channels = serde_json::from_str(r#"{"channels":[{"channelid":3,"channel":"BBC One","thumbnail":"image://pvr/bbc.png/",
            "broadcastnow":{"broadcastid":900,"title":"The One Show","starttime":"2026-10-22 19:00:00","endtime":"2026-10-22 19:30:00","thumbnail":"image://b/"}}]}"#).unwrap();
    let mut items = vec![k.movie_item(&movies.movies[0], true, 0), k.show_item(&shows.tvshows[0]), k.up_next_item(&episodes.episodes[0], &shows.tvshows[0], 0)];
    items.extend(k.channel_items(&channels.channels[0]));
    for item in &items {
        let pictures: Vec<&str> = [&item.poster, &item.thumbnail, &item.logo].into_iter().flatten().map(String::as_str).collect();
        assert!(!pictures.is_empty(), "{}", item.id);
        assert!(pictures.iter().all(|p| p.starts_with("http://kodi.lan:8080/image/") && !p.contains("kodi@") && !p.contains("p%40ss")), "{pictures:?}");
        assert_eq!(item.sent_with_pictures().get("Authorization"), Some(&basic), "{}", item.id);
    }
    // An item with no picture carries no sign-in.
    let bare = k.episode_item(&episodes.episodes[0], false, 0);
    assert_eq!((bare.poster.as_ref(), bare.thumbnail.as_ref()), (None, None));
    assert!(bare.picture_headers.is_empty());
}

#[test]
fn an_episode_names_its_show_and_takes_the_shows_poster() {
    let list: Episodes = serde_json::from_str(r#"{"episodes":[{"episodeid":77,"label":"2x04. Honeydew","title":"Honeydew","showtitle":"The Bear","season":2,"episode":4,"runtime":1800,"playcount":0,"tvshowid":5,
            "resume":{"position":0,"total":0},"dateadded":"2026-10-21 08:00:00","art":{"thumb":"image://a/","tvshow.poster":"image://p/","tvshow.fanart":"image://f/"}}]}"#).unwrap();
    let item = kodi().episode_item(&list.episodes[0], false, 0);
    assert_eq!(item.title, "The Bear");
    assert_eq!(item.subtitle.as_deref(), Some("Honeydew"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("2"), Some("4")));
    assert!(item.poster.as_deref().unwrap().ends_with("/image/image%3A%2F%2Fp%2F"));
    assert!(item.thumbnail.as_deref().unwrap().ends_with("/image/image%3A%2F%2Fa%2F"));
    assert_eq!(item.added_ms, Some(sdk::epoch_ms(2026, 10, 21, 8, 0, 0, 0)));
    assert_eq!(item.progress, None);
}

#[test]
fn a_new_film_part_watched_keeps_its_tile_in_the_new_row() {
    let movies: Movies = serde_json::from_str(r#"{"movies":[{"movieid":12,"title":"Charade","runtime":6780,"playcount":0,"dateadded":"2026-10-20 10:00:00",
            "resume":{"position":1700,"total":6780}}]}"#).unwrap();
    let episodes: Episodes = serde_json::from_str(r#"{"episodes":[{"episodeid":77,"title":"Honeydew","showtitle":"The Bear","season":2,"episode":4,"playcount":0,
            "dateadded":"2026-10-21 08:00:00","tvshowid":5}]}"#).unwrap();
    let show: Show = serde_json::from_str(r#"{"tvshowid":5,"title":"The Bear","lastplayed":"2026-10-19 20:00:00"}"#).unwrap();
    let now = sdk::epoch_ms(2026, 10, 22, 0, 0, 0, 0);
    let k = kodi();
    let mut items = vec![k.movie_item(&movies.movies[0], true, 0), k.up_next_item(&episodes.episodes[0], &show, 0)];
    items.extend(k.recent_items(&movies.movies, &episodes.episodes, 0, now));
    assert_eq!(sdk::dedup_ids(&mut items), 0);
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["movie:12", "next:episode:77", "recent:episode:77", "recent:movie:12"]);
    assert_eq!(items[1].row.as_deref(), Some("upnext"));
    assert!(items[2..].iter().all(|i| i.row.as_deref() == Some("recent") && i.is_new));
    assert_eq!(items[3].action.resolve.as_deref(), Some("movie:12"));
}

#[test]
fn a_film_dated_ahead_of_the_tv_s_clock_is_not_new() {
    let movies: Movies = serde_json::from_str(r#"{"movies":[{"movieid":12,"title":"Charade","playcount":0,"dateadded":"2026-10-23 10:00:00"},
            {"movieid":13,"title":"Laura","playcount":0,"dateadded":"2026-10-21 10:00:00"}]}"#).unwrap();
    let now = sdk::epoch_ms(2026, 10, 22, 0, 0, 0, 0);
    let new: Vec<(String, bool)> = kodi().recent_items(&movies.movies, &[], 0, now).into_iter().map(|i| (i.id, i.is_new)).collect();
    assert_eq!(new, [("recent:movie:12".into(), false), ("recent:movie:13".into(), true)]);
}

#[test]
fn a_search_reads_kodi_s_dates_in_the_tv_s_own_time() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080").utc_offset(600);
    kodi_answers(&tv, &[r#"{"movies":[{"movieid":12,"title":"Charade","dateadded":"2026-10-21 08:00:00","lastplayed":"2026-10-21 20:00:00"}]}"#, r#"{"tvshows":[]}"#]);
    let found = Kodi::search("char", 10).unwrap();
    assert_eq!((found[0].added_ms, found[0].last_used_ms), (Some(sdk::epoch_ms(2026, 10, 21, 8, 0, 0, 600)), Some(sdk::epoch_ms(2026, 10, 21, 20, 0, 0, 600))));
    drop(tv);
    // A Lounge that does not say its zone is taken to be on UTC.
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://kodi.lan:8080").utc_offset(600).lounge(None);
    kodi_answers(&tv, &[r#"{"movies":[{"movieid":12,"title":"Charade","dateadded":"2026-10-21 08:00:00"}]}"#, r#"{"tvshows":[]}"#]);
    assert_eq!(Kodi::search("char", 10).unwrap()[0].added_ms, Some(sdk::epoch_ms(2026, 10, 21, 8, 0, 0, 0)));
}

#[test]
fn a_pvr_channel_brings_now_and_next() {
    let list: Channels = serde_json::from_str(r#"{"channels":[{"channelid":3,"label":"BBC One","channel":"BBC One","channelnumber":1,"hidden":false,"thumbnail":"image://pvr/bbc.png/",
            "broadcastnow":{"broadcastid":900,"title":"The One Show","starttime":"2026-10-22 19:00:00","endtime":"2026-10-22 19:30:00","thumbnail":""},
            "broadcastnext":{"broadcastid":901,"title":"EastEnders","starttime":"2026-10-22 19:30:00","endtime":"2026-10-22 20:00:00","thumbnail":""}},
            {"channelid":4,"label":"Hidden","channel":"Hidden","channelnumber":99,"hidden":true}]}"#).unwrap();
    let items = kodi().channel_items(&list.channels[0]);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].kind, ItemKind::Channel);
    assert_eq!(items[0].channel_number.as_deref(), Some("1"));
    assert_eq!(items[0].action.resolve.as_deref(), Some("channel:3"));
    assert!(items[0].logo.as_deref().unwrap().contains("bbc.png"));
    assert_eq!(items[1].title, "The One Show");
    assert_eq!(items[1].start_ms, Some(sdk::epoch_ms(2026, 10, 22, 19, 0, 0, 0)));
    assert_eq!(items[1].end_ms, Some(sdk::epoch_ms(2026, 10, 22, 19, 30, 0, 0)));
    assert_eq!(items[2].title, "EastEnders");
    assert!(items[2].thumbnail.is_none());
    assert!(list.channels[1].hidden);
}

#[test]
fn errors_from_kodi_are_read() {
    let reply: Reply<Channels> = serde_json::from_str(r#"{"id":1,"jsonrpc":"2.0","error":{"code":-32100,"message":"Failed to execute method."}}"#).unwrap();
    assert_eq!(reply.error.unwrap().code, -32100);
    assert!(reply.result.is_none());
    assert_eq!(parse_local("", 0), None);
    assert_eq!(parse_local("0000-00-00 00:00:00", 0), None);
    assert_eq!(base64(b"kodi:s3cret"), "a29kaTpzM2NyZXQ=");
}

#[test]
fn a_missing_address_says_where_to_add_it() {
    assert_eq!(<Kodi as sdk::Plugin>::resolve("movie:12").err().as_deref(), Some("Add the Kodi address in the plugin's settings."));
}

#[test]
fn a_certificate_that_is_not_trusted_is_named_as_the_trouble() {
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "https://kodi.lan:8443").fail("POST", "https://kodi.lan:8443/jsonrpc", "Lounge couldn't trust the certificate of https://kodi.lan:8443/jsonrpc: invalid peer certificate: UnknownIssuer.");
    assert_eq!(<Kodi as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap_err(), sdk::untrusted("https://kodi.lan:8443"));
}

#[test]
fn a_kodi_on_this_tv_that_is_not_open_is_not_called_a_wrong_address() {
    use sdk::Plugin;
    let local = "http://localhost:8080/jsonrpc";
    let check = "Kodi didn't answer at localhost:8080. Check that it is running and allows remote control over HTTP, then try again.";
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://localhost:8080").set("pvr", "false");
    // It lists its library once, and is closed from then on.
    for result in [r#"{"movies":[]}"#, r#"{"episodes":[]}"#, r#"{"tvshows":[]}"#, r#"{"movies":[]}"#, r#"{"episodes":[]}"#] {
        tv.answer_with("POST", local, reply(result));
    }
    tv.fail("POST", local, "Nothing answered at http://localhost:8080/jsonrpc. Check that it is on and reachable, then try again.");
    assert!(Kodi::refresh(&tv.context()).is_ok());
    assert_eq!(Kodi::refresh(&tv.context()).unwrap_err(), "Kodi on this TV answers only while it is open, so its tiles are from the last time it was.");
    // A search is not about the tiles, so it says what is wrong as before.
    assert_eq!(Kodi::search("charade", 5).unwrap_err(), check);
    drop(tv);

    // A Kodi on this TV that has never listed anything may be set up wrongly, and so may one elsewhere.
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://localhost:8080").fail("POST", local, "Nothing answered.");
    assert_eq!(Kodi::refresh(&tv.context()).unwrap_err(), check);
    tv.keep(PUBLISHED_KEY, r#"{"server":"http://kodi.lan:8080","places":[]}"#);
    assert_eq!(Kodi::refresh(&tv.context()).unwrap_err(), check);
    tv.set("server", "http://kodi.lan:8080").fail("POST", RPC, "Nothing answered.");
    assert_eq!(Kodi::refresh(&tv.context()).unwrap_err(), "Kodi didn't answer at kodi.lan:8080. Check that it is running and allows remote control over HTTP, then try again.");
}

#[test]
fn a_press_gives_a_kodi_on_this_tv_a_moment_to_answer_and_then_opens_it() {
    use sdk::Plugin;
    let local = "http://localhost:8080/jsonrpc";
    let tv = sdk::testing::Host::of::<Kodi>();
    // Kodi holds the connection and says nothing, which the TV ends as a server too slow.
    tv.set("server", "http://localhost:8080").fail("POST", local, "The server at http://localhost:8080/jsonrpc took too long to answer. Check that it is on, then try again.");
    let action = Kodi::resolve("movie:12").unwrap();
    assert_eq!(action.launch.as_deref(), Some(DEFAULT_APP));
    let asked = tv.requests();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].body.as_deref().unwrap().contains("JSONRPC.Ping"));
    assert_eq!(asked[0].timeout_ms, 2_500);
    drop(tv);

    // One that answers is told to play, with the usual time for that.
    let tv = sdk::testing::Host::of::<Kodi>();
    tv.set("server", "http://localhost:8080").answer_with("POST", local, reply(r#""pong""#)).answer_with("POST", local, reply(r#""OK""#));
    assert_eq!(Kodi::resolve("movie:12").unwrap().launch.as_deref(), Some(DEFAULT_APP));
    assert_eq!(tv.requests().iter().map(|r| r.timeout_ms).collect::<Vec<_>>(), [2_500, 0]);
}

#[test]
fn kodi_on_this_tv_is_within_reach() {
    let hosts = <Kodi as sdk::Plugin>::manifest().fetch_hosts;
    assert!(hosts.iter().any(|h| h == "localhost") && hosts.iter().any(|h| h == "127.0.0.1"));
}
