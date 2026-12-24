use super::*;

fn session() -> Session {
    Session { server: "http://seerr:5055".into(), key: "k".into() }
}

/// Requests as the server lists them: waiting, approved, and a show with one season.
const TO_COME: &str = r#"{"pageInfo":{"pages":1,"pageSize":20,"results":3,"page":1},"results":[
        {"id":5,"status":1,"type":"movie","is4k":false,"media":{"downloadStatus":[],"downloadStatus4k":[],"id":5,"mediaType":"movie","tmdbId":10098,"status":2,"status4k":1,"mediaAddedAt":null,"updatedAt":"2026-11-11T11:11:15.000Z"},
         "requestedBy":{"id":2,"displayName":"sam"},"seasons":[]},
        {"id":1,"status":2,"type":"movie","is4k":false,"media":{"downloadStatus":[],"downloadStatus4k":[],"id":1,"mediaType":"movie","tmdbId":10378,"status":3,"status4k":1},
         "requestedBy":{"id":1,"displayName":"admin"},"seasons":[]},
        {"id":2,"status":2,"type":"tv","is4k":false,"media":{"downloadStatus":[],"downloadStatus4k":[],"id":2,"mediaType":"tv","tmdbId":136315,"tvdbId":403294,"status":3,"status4k":1},
         "requestedBy":{"id":1,"displayName":"admin"},"seasons":[{"id":1,"seasonNumber":1,"status":2}]}
    ]}"#;

fn title(name: &str) -> Title {
    Title { name: name.into(), poster: Some("/p.jpg".into()), backdrop: Some("/b.jpg".into()), year: Some("2008".into()), at: 0 }
}

#[test]
fn requests_say_where_they_stand() {
    let page: Page = serde_json::from_str(TO_COME).unwrap();
    let [waiting, approved, show] = &page.results[..] else { panic!("three requests") };
    assert_eq!(sentence([seasons_text(&[waiting]), Some(waiting.state(true)), waiting.requester(false)]), "Waiting for approval, requested by sam");
    assert_eq!(sentence([seasons_text(&[approved]), Some(approved.state(true)), None]), "On its way");
    assert_eq!(sentence([seasons_text(&[show]), Some(show.state(false)), None]), "Season 1, on its way");
    let item = requested_item(&[show], "tv:136315", &title("The Bear"), false, 3);
    assert_eq!((item.id.as_str(), item.row.as_deref(), item.weight), ("requested:tv:136315", Some("requested"), 3));
    assert_eq!(item.subtitle.as_deref(), Some("Season 1, on its way"));
    assert_eq!(item.poster.as_deref(), Some("https://image.tmdb.org/t/p/w500/p.jpg"));
    assert_eq!(item.thumbnail.as_deref(), Some("https://image.tmdb.org/t/p/w1280/b.jpg"));
    assert_eq!((item.action.search.as_deref(), item.action.resolve.as_deref()), (Some("The Bear"), None));
}

#[test]
fn a_download_says_how_far_it_has_got() {
    let r: Request = serde_json::from_str(
        r#"{"id":7,"status":2,"media":{"mediaType":"movie","tmdbId":1,"status":3,
                "downloadStatus":[{"mediaType":"movie","externalId":1,"size":1000,"sizeLeft":600,"status":"downloading","timeLeft":"00:10:00","title":"x","downloadId":"d"}]}}"#,
    )
    .unwrap();
    assert_eq!((r.state(false), r.state(true)), ("downloading, 40%".to_string(), "Downloading, 40%".to_string()));
    // A 4K request reads its own downloads.
    let four_k: Request = serde_json::from_str(r#"{"id":8,"status":2,"is4k":true,"media":{"mediaType":"movie","tmdbId":1,"status":5,"status4k":4,"downloadStatus":[{"size":10,"sizeLeft":5}]}}"#).unwrap();
    assert_eq!(four_k.state(false), "partly available");
    let failed: Request = serde_json::from_str(r#"{"id":9,"status":4,"media":{"mediaType":"tv","tmdbId":2,"status":2}}"#).unwrap();
    assert_eq!(failed.state(false), "the request failed");
    let seasons: Request = serde_json::from_str(r#"{"id":10,"status":2,"seasons":[{"seasonNumber":1},{"seasonNumber":2}],"media":{"mediaType":"tv","tmdbId":2,"status":3}}"#).unwrap();
    assert_eq!(seasons_text(&[&seasons]).as_deref(), Some("2 seasons"));
}

#[test]
fn what_arrived_is_dated_and_fades_after_a_month() {
    let now = parse_iso8601("2026-11-11T12:00:00Z").unwrap();
    let r: Request = serde_json::from_str(r#"{"id":3,"status":5,"media":{"mediaType":"movie","tmdbId":133701,"status":5,"mediaAddedAt":"2026-11-10T11:11:04.000Z","updatedAt":"2026-11-11T11:11:04.000Z"},"requestedBy":{"id":1,"displayName":"admin"}}"#).unwrap();
    let item = available_item(&r, "movie:133701", &title("Tears of Steel"), false, 1, now);
    assert_eq!((item.id.as_str(), item.row.as_deref(), item.subtitle.as_deref()), ("available:movie:133701", Some("available"), Some("2008")));
    assert_eq!((item.added_ms, item.is_new), (parse_iso8601("2026-11-11T11:11:04.000Z"), true));
    // Seerr wrote mediaAddedAt when this was requested in October; it arrived in November.
    let late: Request = serde_json::from_str(r#"{"id":6,"status":5,"media":{"mediaType":"movie","tmdbId":7,"status":5,"mediaAddedAt":"2026-10-01T09:00:00.000Z","updatedAt":"2026-11-10T20:00:00.000Z"}}"#).unwrap();
    assert_eq!(late.arrived_ms(), parse_iso8601("2026-11-10T20:00:00.000Z"));
    assert!(recent(&late, now));
    assert!(recent(&r, now));
    let old: Request = serde_json::from_str(r#"{"id":4,"status":5,"media":{"mediaType":"movie","tmdbId":1,"status":5,"mediaAddedAt":"2026-09-01T00:00:00.000Z"}}"#).unwrap();
    assert!(!recent(&old, now));
    // A request whose arrival is unknown stays rather than vanishing.
    assert!(recent(&Request::default(), now));
}

#[test]
fn titles_are_read_from_films_and_shows_alike() {
    let film: Details = serde_json::from_str(r#"{"id":10378,"title":"Big Buck Bunny","releaseDate":"2008-04-10","posterPath":"/i9j.jpg","backdropPath":"/xtd.jpg","runtime":8}"#).unwrap();
    assert_eq!((film.title.as_deref(), film.release_date.as_deref()), (Some("Big Buck Bunny"), Some("2008-04-10")));
    let show: Details = serde_json::from_str(r#"{"id":136315,"name":"The Bear","firstAirDate":"2022-06-23","posterPath":"/eKf.jpg","backdropPath":null}"#).unwrap();
    assert_eq!((show.name.as_deref(), show.backdrop_path), (Some("The Bear"), None));
    let kept = serde_json::to_string(&title("A")).unwrap();
    assert_eq!(serde_json::from_str::<Title>(&kept).unwrap(), title("A"));
    // An entry kept before titles were dated is due at once.
    let undated: Title = serde_json::from_str(r#"{"name":"A","poster":"/p.jpg","backdrop":null,"year":null}"#).unwrap();
    assert!(undated.stale(DAY_MS * 400));
    let now = DAY_MS * 400;
    let fresh = Title { at: now - DAY_MS * 2, ..title("A") };
    assert!(!fresh.stale(now), "a title with a poster waits a week");
    assert!(Title { poster: None, ..fresh.clone() }.stale(now), "one without a poster is asked for again after a day");
    assert!(Title { at: now - DAY_MS * 8, ..fresh }.stale(now));
    let r: Request = serde_json::from_str(r#"{"id":1,"media":{"mediaType":"tv","tmdbId":5}}"#).unwrap();
    assert_eq!(r.media.key().as_deref(), Some("tv:5"));
    assert_eq!(Request::default().media.key(), None);
}

#[test]
fn sentences_start_with_a_capital() {
    let r: Request = serde_json::from_str(r#"{"id":1,"status":2,"media":{"mediaType":"movie","tmdbId":1,"status":3},"requestedBy":{"id":2,"displayName":" sam "}}"#).unwrap();
    assert_eq!(sentence([None, Some(r.state(true))]), "On its way");
    assert_eq!(sentence([Some("2008".into()), r.requester(false)]), "2008, requested by sam");
    assert_eq!(sentence([None, r.requester(true)]), "Requested by sam");
    assert_eq!(sentence([Some(String::new()), None]), "");
    // A title is asked for in the language in use, and each language keeps its own.
    assert_eq!((language_query('?'), titles_key()), (String::new(), "titles".to_string()));
    let shipped = [<Seerr as sdk::Plugin>::locales()];
    assert_eq!(sdk::words::in_language("pt-PT", &shipped, || (language_query('?'), titles_key())), ("?language=pt-PT".to_string(), "titles:pt-PT".to_string()));
}

#[test]
fn the_manifest_asks_for_the_server_and_its_key() {
    let m = <Seerr as sdk::Plugin>::manifest();
    assert!(m.validate().is_ok(), "{:?}", m.validate());
    assert_eq!(m.settings.iter().filter(|s| s.required).map(|s| s.key.as_str()).collect::<Vec<_>>(), ["server", "api_key"]);
    assert!(m.fetch_hosts.iter().any(|h| h == "image.tmdb.org"), "posters come from TMDB");
    assert_eq!(<Seerr as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
    let req = session().request("/api/v1/request");
    assert_eq!(req.headers.get("X-Api-Key").map(String::as_str), Some("k"));
    let requests = m.settings.iter().find(|s| s.key == "requests").expect("a switch for requests");
    assert_eq!((requests.kind, requests.required, requests.default.as_deref()), (SettingKind::Toggle, false, Some("false")));
    assert!(m.kinds.contains(&Kind::Search));
}

use sdk::testing::Host;
use sdk::{HttpResponse, Plugin, SheetRowKind};

const NOW: i64 = 1_794_000_000_000;
const SERVER: &str = "http://seerr:5055";
const TO_COME_URL: &str = "http://seerr:5055/api/v1/request?take=20&filter=unavailable&sort=added";
const ARRIVED_URL: &str = "http://seerr:5055/api/v1/request?take=20&filter=available&sort=modified";
const SEARCH_URL: &str = "http://seerr:5055/api/v1/search?query=big%20buck&page=1";
const REQUEST_URL: &str = "http://seerr:5055/api/v1/request";

/// A TV with the plugin set up and requesting on, and the title the refresh already knows of the show.
fn tv() -> Host {
    let tv = Host::of::<Seerr>();
    tv.set("server", SERVER).set("api_key", "k").set("requests", "true").at(NOW);
    let kept = HashMap::from([("tv:136315".to_string(), Title { at: NOW, ..title("The Bear") })]);
    tv.keep(TITLES_KEY, serde_json::to_vec(&kept).unwrap());
    tv
}

/// A search as the server answers it: a film nobody asked for, a show partly there, and a person.
const FOUND: &str = r#"{"page":1,"totalPages":1,"totalResults":3,"results":[
        {"id":10378,"mediaType":"movie","popularity":12.5,"posterPath":"/i9j.jpg","backdropPath":"/xtd.jpg","voteCount":4000,"voteAverage":6.4,"genreIds":[16,35],"overview":"A rabbit.","originalLanguage":"en","title":"Big Buck Bunny","originalTitle":"Big Buck Bunny","releaseDate":"2008-04-10","adult":false,"video":false},
        {"id":136315,"mediaType":"tv","popularity":80.1,"posterPath":"/other.jpg","backdropPath":null,"voteCount":900,"voteAverage":8.2,"genreIds":[18],"overview":"A kitchen.","originalLanguage":"en","name":"Big Buck Bear","originalName":"Big Buck Bear","originCountry":["US"],"firstAirDate":"2022-06-23",
         "mediaInfo":{"id":2,"tmdbId":136315,"tvdbId":403294,"status":4,"status4k":1,"mediaType":"tv","createdAt":"2026-11-01T10:00:00.000Z","updatedAt":"2026-11-02T10:00:00.000Z","seasons":[{"id":1,"seasonNumber":1,"status":5,"status4k":1}]}},
        {"id":51329,"mediaType":"person","name":"Big Buck","popularity":3.2,"profilePath":null,"adult":false,"knownFor":[]}
    ]}"#;

fn answer(status: u16, body: &str) -> HttpResponse {
    HttpResponse { status, body: body.to_string(), ..Default::default() }
}

fn posts(tv: &Host) -> Vec<HttpRequest> {
    tv.requests().into_iter().filter(|r| r.method == "POST").collect()
}

fn request_row(sheet: &Sheet) -> Option<&SheetRow> {
    sheet.rows.iter().find(|r| r.kind == SheetRowKind::Confirm)
}

#[test]
fn requests_for_one_show_share_a_tile_that_names_them_all() {
    let tv = tv();
    tv.answer(
        TO_COME_URL,
        r#"{"pageInfo":{"pages":1,"pageSize":20,"results":2,"page":1},"results":[
            {"id":12,"status":1,"type":"tv","is4k":false,"media":{"downloadStatus":[],"downloadStatus4k":[],"id":2,"mediaType":"tv","tmdbId":136315,"status":3,"status4k":1},
             "requestedBy":{"id":3,"displayName":"alex"},"seasons":[{"id":4,"seasonNumber":2,"status":1}]},
            {"id":11,"status":2,"type":"tv","is4k":false,"media":{"downloadStatus":[],"downloadStatus4k":[],"id":2,"mediaType":"tv","tmdbId":136315,"status":3,"status4k":1},
             "requestedBy":{"id":2,"displayName":"sam"},"seasons":[{"id":3,"seasonNumber":1,"status":2}]}
        ]}"#,
    )
    .answer(ARRIVED_URL, r#"{"pageInfo":{"pages":0,"pageSize":20,"results":0,"page":1},"results":[]}"#);
    let items = Seerr::refresh(&RefreshContext { now_ms: NOW, ..Default::default() }).unwrap();
    let [show] = &items[..] else { panic!("one tile, not {}", items.len()) };
    assert_eq!(show.id, "requested:tv:136315");
    assert_eq!(show.subtitle.as_deref(), Some("2 seasons, waiting for approval, requested by alex and sam"));
    assert!(tv.requests().iter().all(|r| r.method == "GET"), "a refresh never sends a request");
    assert_eq!(tv.requests().len(), 2);
}

#[test]
fn a_search_finds_films_and_shows_that_open_a_sheet() {
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND);
    let items = Seerr::search(" big buck ", 12).unwrap();
    assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["found:movie:10378", "found:tv:136315"]);
    let [film, show] = &items[..] else { unreachable!() };
    assert_eq!((film.title.as_str(), film.subtitle.as_deref(), film.year), ("Big Buck Bunny", Some("2008"), Some(2008)));
    assert_eq!(film.poster.as_deref(), Some("https://image.tmdb.org/t/p/w500/i9j.jpg"));
    assert_eq!(film.action.sheet.as_deref(), Some("title:movie:10378"));
    // The show the refresh already names reads as it does on the home.
    assert_eq!((show.title.as_str(), show.subtitle.as_deref(), show.poster.as_deref()), ("The Bear", Some("2008, partly available"), Some("https://image.tmdb.org/t/p/w500/p.jpg")));
    assert_eq!(tv.requests().len(), 1);
    assert!(posts(&tv).is_empty(), "a search never sends a request");
    // One result asked for is all that comes back.
    assert_eq!(Seerr::search("big buck", 1).unwrap().len(), 1);
}

#[test]
fn what_was_searched_for_stays_out_of_the_log() {
    let tv = tv();
    let search = |query: &str| format!("http://seerr:5055/api/v1/search?query={query}&page=1");
    tv.answer_with("GET", &search("nosferatu"), HttpResponse { status: 500, ..Default::default() });
    tv.answer(&search("caligari"), "not what was asked for");
    assert!(Seerr::search("nosferatu", 12).is_err() && Seerr::search("caligari", 12).is_err());
    assert_eq!(tv.logs()[0], "warn: HTTP 500 for /api/v1/search");
    assert!(tv.logs()[1].starts_with("warn: unexpected answer for /api/v1/search: "), "{:?}", tv.logs());
    assert!(!tv.logs().iter().any(|line| line.contains("nosferatu") || line.contains("caligari")), "{:?}", tv.logs());
}

#[test]
fn a_search_asks_in_the_language_in_use_and_escapes_the_query() {
    assert_eq!(sdk::url_encode("Amélie (2001)! & co"), "Am%C3%A9lie%20%282001%29%21%20%26%20co");
    let tv = tv();
    tv.answer("http://seerr:5055/api/v1/search?query=b%C3%A4r&page=1&language=de", r#"{"page":1,"totalPages":0,"totalResults":0,"results":[]}"#);
    let shipped = [<Seerr as sdk::Plugin>::locales()];
    assert!(sdk::words::in_language("de", &shipped, || Seerr::search("bär", 12)).unwrap().is_empty());
    assert_eq!(tv.requests().len(), 1);
}

#[test]
fn a_film_is_requested_on_the_second_press_and_the_sheet_shows_it() {
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND);
    Seerr::search("big buck", 12).unwrap();
    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!((sheet.title.as_str(), sheet.subtitle.as_deref()), ("Big Buck Bunny", Some("2008")));
    assert_eq!(sheet.rows[0].title, "Not requested yet");
    let row = request_row(&sheet).expect("a row to request it");
    assert_eq!((row.title.as_str(), row.ask.as_deref(), row.resolve.as_deref()), ("Request this film", Some("Yes, request this film"), Some("request:movie:10378")));
    assert_eq!(tv.requests().len(), 1, "the sheet reads what the search kept");

    // The API key acts as the administrator, so Seerr approves the request at once.
    tv.answer_with("POST", REQUEST_URL, answer(201, r#"{"id":21,"status":2,"type":"movie","is4k":false,"media":{"id":9,"tmdbId":10378,"mediaType":"movie","status":2,"status4k":1},"seasons":[]}"#));
    let done = Seerr::resolve("request:movie:10378").unwrap();
    assert!(done.did_the_work() && done.say.is_none());
    let [sent] = &posts(&tv)[..] else { panic!("one request sent") };
    let body: serde_json::Value = serde_json::from_str(sent.body.as_deref().unwrap()).unwrap();
    assert_eq!(body, serde_json::json!({ "mediaType": "movie", "mediaId": 10378, "is4k": false }));
    assert_eq!((sent.headers.get("X-Api-Key").map(String::as_str), sent.headers.get("Content-Type").map(String::as_str)), (Some("k"), Some("application/json")));

    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!(sheet.rows[0].title, "On its way");
    assert!(request_row(&sheet).is_none());
    // A second press that comes late sends nothing more.
    assert!(Seerr::resolve("request:movie:10378").unwrap().did_the_work());
    assert_eq!(posts(&tv).len(), 1);
}

#[test]
fn a_show_is_requested_with_every_season() {
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND);
    Seerr::search("big buck", 12).unwrap();
    let sheet = Seerr::sheet("title:tv:136315").unwrap();
    assert_eq!(sheet.rows[0].title, "Partly available");
    let row = request_row(&sheet).expect("the missing seasons can be asked for");
    assert_eq!((row.title.as_str(), row.ask.as_deref()), ("Request this show", Some("Yes, request every season")));
    // A user who needs approval gets a request that waits for it.
    tv.answer_with("POST", REQUEST_URL, answer(201, r#"{"id":22,"status":1,"type":"tv","is4k":false,"media":{"id":2,"tmdbId":136315,"mediaType":"tv","status":4},"seasons":[{"seasonNumber":2,"status":1}]}"#));
    Seerr::resolve("request:tv:136315").unwrap();
    let body: serde_json::Value = serde_json::from_str(posts(&tv)[0].body.as_deref().unwrap()).unwrap();
    assert_eq!(body, serde_json::json!({ "mediaType": "tv", "mediaId": 136315, "seasons": "all", "is4k": false }));
    let sheet = Seerr::sheet("title:tv:136315").unwrap();
    assert_eq!(sheet.rows[0].title, "Waiting for approval");
    assert!(request_row(&sheet).is_none());
}

#[test]
fn a_refusal_is_said_as_the_server_meant_it_and_not_sent_again() {
    let cases = [
        // CSRF Protection refuses every POST that carries no token, the API key's too.
        (403, r#"{"message":"invalid csrf token"}"#, "Seerr refuses requests from the TV while \"Enable CSRF Protection\" is on. Turn it off under Settings, Network, or Settings, General where there is no Network."),
        (403, r#"{"message":"Movie Quota exceeded."}"#, "Seerr's limit on requests has been reached. Raise it under Users in Seerr, or try again later."),
        (403, r#"{"message":"You do not have permission to make movie requests."}"#, "The Seerr user behind the API key may not request this. Allow it under Users in Seerr."),
        // A key Seerr does not know finds no user, and the answer has no message.
        (403, r#"{"status":403,"error":"You do not have permission to access this endpoint"}"#, KEY_REFUSED),
        (500, r#"{"message":"Request failed."}"#, "Seerr at seerr:5055 answered with error 500. Check the server, then try again."),
    ];
    for (status, body, said) in cases {
        let tv = tv();
        tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(status, body));
        Seerr::search("big buck", 12).unwrap();
        assert_eq!(Seerr::resolve("request:movie:10378").unwrap_err(), said);
        assert_eq!(posts(&tv).len(), 1, "one press sends one request");
        assert!(request_row(&Seerr::sheet("title:movie:10378").unwrap()).is_some(), "the row stays to be pressed again");
    }
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND).fail("POST", REQUEST_URL, "connection refused");
    Seerr::search("big buck", 12).unwrap();
    assert_eq!(Seerr::resolve("request:movie:10378").unwrap_err(), "Seerr didn't answer at seerr:5055. Check the server, then try again.");
    assert_eq!(posts(&tv).len(), 1);
}

#[test]
fn a_title_refused_as_blocklisted_is_not_offered_again() {
    for said in ["This media is blocklisted.", "This media is blacklisted."] {
        let tv = tv();
        tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(403, &format!(r#"{{"message":"{said}"}}"#)));
        Seerr::search("big buck", 12).unwrap();
        assert_eq!(Seerr::resolve("request:movie:10378").unwrap().say.as_deref(), Some("This title is on Seerr's blocklist, so it can't be requested."));
        let sheet = Seerr::sheet("title:movie:10378").unwrap();
        assert!(sheet.rows.is_empty(), "no state is guessed and no row is offered");
        assert_eq!(sheet.footnote.as_deref(), Some("This title is on Seerr's blocklist, so it can't be requested."));
        assert!(Seerr::resolve("request:movie:10378").unwrap().did_the_work());
        assert_eq!(posts(&tv).len(), 1);
    }
}

#[test]
fn a_deleted_or_blocklisted_status_says_nothing_of_where_it_stands() {
    // 6 is deleted on Overseerr and blocklisted on Jellyseerr and Seerr; 7 is deleted on Seerr.
    for status in [6, 7] {
        let tv = tv();
        tv.answer("http://seerr:5055/api/v1/movie/10378", &format!(r#"{{"id":10378,"title":"Big Buck Bunny","releaseDate":"2008-04-10","mediaInfo":{{"id":9,"tmdbId":10378,"status":{status}}}}}"#));
        let sheet = Seerr::sheet("title:movie:10378").unwrap();
        assert_eq!(sheet.rows.iter().map(|r| r.kind).collect::<Vec<_>>(), [SheetRowKind::Confirm]);
    }
}

#[test]
fn a_search_cannot_undo_what_a_press_learned() {
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(201, r#"{"id":21,"status":2}"#));
    Seerr::search("big buck", 12).unwrap();
    // A search that read the store before the press saves its older copy after it.
    let before = Kept::load();
    Seerr::resolve("request:movie:10378").unwrap();
    before.save();
    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!((sheet.rows[0].title.as_str(), request_row(&sheet).is_none()), ("On its way", true));
    // A later answer from the server wins over what the press learned.
    tv.at(NOW + 60_000).answer("http://seerr:5055/api/v1/search?query=bunny&page=1", &FOUND.replace(r#""releaseDate":"2008-04-10","#, r#""releaseDate":"2008-04-10","mediaInfo":{"id":9,"tmdbId":10378,"status":5},"#));
    Seerr::search("bunny", 12).unwrap();
    assert_eq!(Seerr::sheet("title:movie:10378").unwrap().rows[0].title, "Available to watch");
}

const LATER_URL: &str = "http://seerr:5055/api/v1/search?query=bunny&page=1";

/// A sheet's state line and whether it offers the request.
fn standing(key: &str) -> (String, bool) {
    let sheet = Seerr::sheet(&format!("title:{key}")).unwrap();
    (sheet.rows.first().map(|r| r.title.clone()).unwrap_or_default(), request_row(&sheet).is_some())
}

#[test]
fn what_a_press_learned_yields_to_a_newer_search() {
    {
        // Refused as blocklisted, then searched for a day later, when the server says nothing of it.
        let tv = tv();
        tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(403, r#"{"message":"This media is blocklisted."}"#));
        Seerr::search("big buck", 12).unwrap();
        Seerr::resolve("request:movie:10378").unwrap();
        tv.at(NOW + DAY_MS).answer(LATER_URL, FOUND);
        Seerr::search("bunny", 12).unwrap();
        assert_eq!(standing("movie:10378"), ("Not requested yet".to_string(), true));
        assert_eq!(Seerr::sheet("title:movie:10378").unwrap().footnote, None);
    }
    {
        // Already asked for, then that request deleted on the server.
        let tv = tv();
        tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(409, r#"{"message":"Request for this media already exists."}"#));
        tv.answer("http://seerr:5055/api/v1/movie/10378", r#"{"id":10378,"title":"Big Buck Bunny","mediaInfo":{"id":9,"tmdbId":10378,"status":2}}"#);
        Seerr::search("big buck", 12).unwrap();
        Seerr::resolve("request:movie:10378").unwrap();
        assert_eq!(standing("movie:10378"), ("Waiting for approval".to_string(), false));
        tv.at(NOW + 60_000).answer(LATER_URL, FOUND);
        Seerr::search("bunny", 12).unwrap();
        assert_eq!(standing("movie:10378"), ("Not requested yet".to_string(), true));
    }
    {
        // Nothing left to ask of a show, then a new season that search says is missing.
        let tv = tv();
        tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(202, r#"{"message":"No seasons available to request"}"#));
        tv.answer("http://seerr:5055/api/v1/tv/136315", r#"{"id":136315,"name":"The Bear","mediaInfo":{"id":2,"tmdbId":136315,"status":5}}"#);
        Seerr::search("big buck", 12).unwrap();
        Seerr::resolve("request:tv:136315").unwrap();
        assert_eq!(standing("tv:136315"), ("Available to watch".to_string(), false));
        tv.at(NOW + 60_000).answer(LATER_URL, FOUND);
        Seerr::search("bunny", 12).unwrap();
        assert_eq!(standing("tv:136315"), ("Partly available".to_string(), true));
    }
}

#[test]
fn a_press_keeps_only_what_still_matters() {
    let tv = tv();
    let press = |key: &str, at: i64| Press { key: key.into(), status: Some(PROCESSING), asked: false, blocked: false, at };
    // One older than a day, one older than the search that follows it, and one still newer.
    tv.keep(PRESSED_KEY, serde_json::to_vec(&[press("movie:1", NOW - 2 * DAY_MS), press("tv:136315", NOW - 1_000), press("movie:2", NOW - 1_000)]).unwrap());
    tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(201, r#"{"id":21,"status":2}"#));
    Seerr::search("big buck", 12).unwrap();
    Seerr::resolve("request:movie:10378").unwrap();
    let kept: Vec<Press> = serde_json::from_slice(&tv.kept(PRESSED_KEY).unwrap()).unwrap();
    assert_eq!(kept.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["movie:10378", "movie:2"]);
}

#[test]
fn a_title_seerr_cannot_read_does_not_hold_up_the_rest() {
    // Seerr answers 500 for any title TMDB fails on, never 404.
    let tv = tv();
    tv.keep(TITLES_KEY, b"{}");
    tv.answer(TO_COME_URL, r#"{"results":[
            {"id":5,"status":2,"media":{"mediaType":"movie","tmdbId":1,"status":3},"requestedBy":{"id":2,"displayName":"sam"},"seasons":[]},
            {"id":6,"status":2,"media":{"mediaType":"movie","tmdbId":10378,"status":3},"requestedBy":{"id":2,"displayName":"sam"},"seasons":[]}
        ]}"#)
    .answer(ARRIVED_URL, r#"{"results":[]}"#)
    .answer_with("GET", "http://seerr:5055/api/v1/movie/1", answer(500, r#"{"message":"Unable to retrieve movie."}"#))
    .answer("http://seerr:5055/api/v1/movie/10378", r#"{"id":10378,"title":"Big Buck Bunny","releaseDate":"2008-04-10","posterPath":"/i9j.jpg"}"#);
    for day in 0..3 {
        let now = NOW + day * DAY_MS;
        tv.at(now);
        let items = Seerr::refresh(&RefreshContext { now_ms: now, ..Default::default() }).unwrap();
        assert_eq!(items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Big Buck Bunny"], "day {day}");
    }
    // A server that does not answer at all stops the lookups and keeps what was known.
    tv.fail("GET", "http://seerr:5055/api/v1/movie/1", "connection reset");
    assert!(Seerr::refresh(&RefreshContext { now_ms: NOW, ..Default::default() }).is_ok());
}

#[test]
fn a_search_answered_after_a_press_does_not_undo_it() {
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(201, r#"{"id":21,"status":2}"#));
    Seerr::search("big buck", 12).unwrap();
    // A second search is sent, the request is sent while it waits, then its answer arrives.
    let sent = host::now_ms();
    let page: SearchPage = serde_json::from_str(FOUND).unwrap();
    tv.at(NOW + 1_000);
    Seerr::resolve("request:movie:10378").unwrap();
    tv.at(NOW + 2_000);
    found_in(page, sent, 12);
    assert_eq!(standing("movie:10378"), ("On its way".to_string(), false));
}

#[test]
fn a_press_stamped_ahead_of_a_clock_put_right_lapses() {
    let tv = tv();
    let ahead = Press { key: "movie:10378".into(), status: None, asked: false, blocked: true, at: NOW + 2 * DAY_MS };
    tv.keep(PRESSED_KEY, serde_json::to_vec(&[ahead]).unwrap());
    tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(201, r#"{"id":21,"status":2}"#));
    Seerr::search("big buck", 12).unwrap();
    assert_eq!(standing("movie:10378"), ("Not requested yet".to_string(), true));
    let other = Press { key: "tv:1".into(), status: None, asked: true, blocked: false, at: NOW + 2 * DAY_MS };
    tv.keep(PRESSED_KEY, serde_json::to_vec(&[other]).unwrap());
    Seerr::resolve("request:movie:10378").unwrap();
    let kept: Vec<Press> = serde_json::from_slice(&tv.kept(PRESSED_KEY).unwrap()).unwrap();
    assert_eq!(kept.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["movie:10378"]);
}

#[test]
fn something_already_asked_for_that_cannot_be_read_says_so() {
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND).answer_with("POST", REQUEST_URL, answer(409, r#"{"message":"Request for this media already exists."}"#));
    tv.fail("GET", "http://seerr:5055/api/v1/movie/10378", "connection reset");
    Seerr::search("big buck", 12).unwrap();
    assert!(Seerr::resolve("request:movie:10378").unwrap().say.is_some());
    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!((sheet.rows[0].title.as_str(), request_row(&sheet).is_none()), ("Already requested", true));
}

#[test]
fn something_already_asked_for_shows_where_it_stands() {
    let tv = tv();
    tv.answer(SEARCH_URL, FOUND);
    Seerr::search("big buck", 12).unwrap();
    // Someone asked for the film since the search, so Seerr refuses a second request for it,
    // and every season still missing of the show is already asked for, which it answers with 202.
    tv.answer_with("POST", REQUEST_URL, answer(409, r#"{"message":"Request for this media already exists."}"#));
    tv.answer_with("POST", REQUEST_URL, answer(202, r#"{"message":"No seasons available to request"}"#));
    tv.answer("http://seerr:5055/api/v1/movie/10378", r#"{"id":10378,"title":"Big Buck Bunny","releaseDate":"2008-04-10","posterPath":"/i9j.jpg","mediaInfo":{"id":9,"tmdbId":10378,"status":3,"status4k":1,"requests":[]}}"#);
    assert_eq!(Seerr::resolve("request:movie:10378").unwrap().say.as_deref(), Some("Someone has already asked for this film."));
    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!((sheet.rows[0].title.as_str(), request_row(&sheet).is_none()), ("On its way", true));
    tv.answer("http://seerr:5055/api/v1/tv/136315", r#"{"id":136315,"name":"The Bear","firstAirDate":"2022-06-23","mediaInfo":{"id":2,"tmdbId":136315,"status":4,"status4k":1}}"#);
    assert_eq!(Seerr::resolve("request:tv:136315").unwrap().say.as_deref(), Some("Every season of this show is already there or asked for."));
    let sheet = Seerr::sheet("title:tv:136315").unwrap();
    assert_eq!((sheet.rows[0].title.as_str(), request_row(&sheet).is_none()), ("Partly available", true));
    assert_eq!(posts(&tv).len(), 2);
}

#[test]
fn a_sheet_not_kept_is_read_from_the_server() {
    let tv = tv();
    tv.answer("http://seerr:5055/api/v1/movie/10378", r#"{"id":10378,"title":"Big Buck Bunny","releaseDate":"2008-04-10","posterPath":"/i9j.jpg","mediaInfo":{"id":9,"tmdbId":10378,"status":5,"status4k":1}}"#);
    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!((sheet.title.as_str(), sheet.rows[0].title.as_str()), ("Big Buck Bunny", "Available to watch"));
    assert!(request_row(&sheet).is_none(), "a title already there offers no request");
    Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!(tv.requests().len(), 1, "read once, then kept");
    tv.answer_with("GET", "http://seerr:5055/api/v1/movie/1", answer(404, r#"{"message":"Unable to retrieve movie."}"#));
    assert_eq!(Seerr::sheet("title:movie:1").unwrap_err(), "Seerr no longer knows this title.");
    // A server that is failing says so rather than losing the title.
    tv.answer_with("GET", "http://seerr:5055/api/v1/movie/2", answer(500, r#"{"message":"Unable to retrieve movie."}"#));
    assert_eq!(Seerr::sheet("title:movie:2").unwrap_err(), "Seerr at seerr:5055 answered with error 500. Check the server, then try again.");
    assert_eq!(Seerr::sheet("title:person:1").unwrap_err(), "Seerr no longer knows this title.");
}

#[test]
fn with_requesting_off_search_still_reads_and_nothing_is_sent() {
    const OFF: &str = "To request from here, turn on \"Request titles from the TV\" in the plugin's settings.";
    let label = <Seerr as sdk::Plugin>::manifest().settings.into_iter().find(|s| s.key == "requests").unwrap().label;
    assert!(OFF.contains(&format!("\"{label}\"")), "the pointer names the setting by its label");
    // A server whose owner never turned requesting on, as an update finds it.
    let tv = Host::of::<Seerr>();
    tv.set("server", SERVER).set("api_key", "k").at(NOW).answer(SEARCH_URL, FOUND);
    assert_eq!(Seerr::search("big buck", 12).unwrap().len(), 2);
    assert_eq!(tv.requests().len(), 1);
    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!(sheet.rows.iter().map(|r| (r.kind, r.title.as_str())).collect::<Vec<_>>(), [(SheetRowKind::Text, "Not requested yet")]);
    assert_eq!(sheet.footnote.as_deref(), Some(OFF));
    // A sheet read before the switch went off may still hold the row, and its press sends nothing.
    tv.answer_with("POST", REQUEST_URL, answer(201, r#"{"id":21,"status":2}"#));
    for press in ["request:movie:10378", "request:tv:136315", "request:movie:1"] {
        assert_eq!(Seerr::resolve(press).unwrap_err(), OFF);
    }
    tv.set("requests", "false");
    assert!(Seerr::resolve("request:movie:10378").is_err());
    assert!(posts(&tv).is_empty());
    assert_eq!(tv.requests().len(), 1, "only the search's GET");
    // Turning it on brings the row.
    tv.set("requests", "true");
    let sheet = Seerr::sheet("title:movie:10378").unwrap();
    assert_eq!(request_row(&sheet).and_then(|r| r.resolve.as_deref()), Some("request:movie:10378"));
    assert_eq!(sheet.rows.len(), 2);
}

#[test]
fn kept_results_stay_few_and_newest_first() {
    let mut kept = Kept(Vec::new());
    let found = |n: usize| Found { key: format!("movie:{n}"), name: n.to_string(), year: None, poster: None, backdrop: None, status: None, asked: false, blocked: false, at: 0 };
    for n in 1..=FOUND_KEPT + 5 {
        kept.put(found(n));
    }
    kept.put(found(10));
    assert_eq!(kept.0.len(), FOUND_KEPT);
    assert_eq!((kept.0[0].key.as_str(), kept.0[1].key.as_str()), ("movie:10", "movie:53"));
    assert!(kept.get("movie:5").is_none());
}
