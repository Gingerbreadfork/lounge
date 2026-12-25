use super::*;
use sdk::Plugin;

fn session() -> Session {
    Session { server: "http://abs:13378".into(), bearer: "tok".into(), auth: Auth::Key, renews: true }
}

/// A book, a podcast with an episode in progress and a finished book, as the server lists what is in progress.
const IN_PROGRESS: &str = r#"{"libraryItems":[
        {"id":"b1","mediaType":"book","addedAt":1794392600000,"updatedAt":1794392700000,"progressLastUpdate":1794392948123,
         "media":{"coverPath":"/audiobooks/b1/cover.jpg","duration":6101.8,"metadata":{"title":"The Happy Prince","authorName":"Oscar Wilde","seriesName":null,"publishedYear":"1888"}}},
        {"id":"p1","mediaType":"podcast","updatedAt":5,"progressLastUpdate":1794393096398,
         "media":{"coverPath":"/podcasts/p1/cover.jpg","metadata":{"title":"The Daily","author":"The New York Times"}},
         "recentEpisode":{"id":"e1","title":"Election Day","publishedAt":1604400900000,"season":"","episode":"","audioFile":{"duration":39.2}}},
        {"id":"b2","mediaType":"book","media":{"duration":100,"metadata":{"title":"Done"}}}
    ]}"#;

const PROGRESS: &str = r#"[
        {"libraryItemId":"b1","episodeId":null,"duration":6102,"progress":0.098,"currentTime":600,"isFinished":false,"lastUpdate":1794392948123},
        {"libraryItemId":"p1","episodeId":"e1","duration":39,"progress":0.3,"currentTime":12,"isFinished":false,"lastUpdate":1794393096398},
        {"libraryItemId":"b2","episodeId":null,"duration":100,"currentTime":100,"isFinished":true,"lastUpdate":1}
    ]"#;

#[test]
fn books_and_episodes_in_progress_join_continue_watching() {
    let s = session();
    let progress = Progresses::new(serde_json::from_str(PROGRESS).unwrap());
    let listed: InProgress = serde_json::from_str(IN_PROGRESS).unwrap();
    let items: Vec<Item> = each::<LibraryItem>(listed.library_items).iter().filter_map(|it| s.resume_item(it, &progress)).collect();
    assert_eq!(items.len(), 2, "a finished book is left out");
    let book = &items[0];
    assert_eq!((book.id.as_str(), book.kind), ("resume:book:b1", ItemKind::Resume));
    assert_eq!((book.title.as_str(), book.subtitle.as_deref()), ("The Happy Prince", Some("Oscar Wilde")));
    assert_eq!((book.position_ms, book.duration_ms, book.last_used_ms), (Some(600_000), Some(6_102_000), Some(1_794_392_948_123)));
    assert_eq!(book.poster.as_deref(), Some("http://abs:13378/api/items/b1/cover?width=800&format=jpeg&ts=1794392700000"));
    assert_eq!(book.action.resolve.as_deref(), Some("book:b1"));
    assert_eq!(book.year, Some(1888));
    let episode = &items[1];
    assert_eq!(episode.id, "resume:episode:p1:e1");
    assert_eq!((episode.title.as_str(), episode.subtitle.as_deref()), ("Election Day", Some("The Daily")));
    assert_eq!((episode.position_ms, episode.duration_ms), (Some(12_000), Some(39_000)));
    assert_eq!(episode.action.resolve.as_deref(), Some("episode:p1:e1"));
}

#[test]
fn a_book_without_its_place_is_up_next() {
    let s = session();
    // The continue-series shelf gives the series as an object and leaves its name empty.
    let it: LibraryItem = serde_json::from_str(
        r#"{"id":"b3","mediaType":"book","media":{"duration":3600,"metadata":{"title":"Book Two","authorName":"A. Writer","seriesName":"","series":{"id":"s","name":"Wilde Tales","sequence":"2"}}}}"#,
    )
    .unwrap();
    let item = s.next_item(&it).unwrap();
    assert_eq!((item.id.as_str(), item.kind, item.position_ms), ("next:book:b3", ItemKind::Resume, None));
    assert_eq!(item.subtitle.as_deref(), Some("Wilde Tales, book 2"));
    let listed: Metadata = serde_json::from_str(r#"{"title":"T","seriesName":"Wilde Tales #1"}"#).unwrap();
    assert_eq!(listed.series().as_deref(), Some("Wilde Tales, book 1"));
    let two: Metadata = serde_json::from_str(r#"{"title":"T","seriesName":"One #1, Two #3"}"#).unwrap();
    assert_eq!(two.series().as_deref(), Some("One #1, Two #3"), "several series are left as written");
    let found: Metadata = serde_json::from_str(r#"{"title":"T","series":[{"id":"s","name":"Wilde Tales","sequence":null}]}"#).unwrap();
    assert_eq!(found.series().as_deref(), Some("Wilde Tales"));
    let none: Metadata = serde_json::from_str(r#"{"title":"T","authorName":"A"}"#).unwrap();
    assert_eq!((none.series(), none.author().as_deref()), (None, Some("A")));
    assert_eq!(item.poster, None, "a book without a cover gets no picture address");
    // With no position and no progress the TV takes it as up next, not as something to continue.
    assert_eq!(item.progress, None);
}

#[test]
fn new_books_and_episodes_get_rows_of_their_own() {
    let s = session();
    let now = 1_794_400_000_000;
    let listed: Vec<LibraryItem> = each(serde_json::from_str::<InProgress>(IN_PROGRESS).unwrap().library_items);
    let book = s.recent_item(&listed[0], now).unwrap();
    assert_eq!((book.id.as_str(), book.row.as_deref(), book.kind, book.is_new), ("new:book:b1", Some("recent"), ItemKind::Program, true));
    let episode = s.episode_item(&listed[1], now).unwrap();
    assert_eq!((episode.row.as_deref(), episode.subtitle.as_deref()), (Some("episodes"), Some("The Daily, 1 minute")));
    assert!(!episode.is_new, "an episode from years ago is not new");
    assert_eq!(s.episode_item(&listed[0], now).map(|i| i.id), None, "a book has no episode");
    // Search gives authors one by one rather than as one name.
    let found: Found = serde_json::from_str(r#"{"book":[{"libraryItem":{"id":"b4","media":{"metadata":{"title":"Two Hands","authors":[{"id":"a","name":"Ann"},{"id":"b","name":"Bo"}]}}}}],"authors":[]}"#).unwrap();
    assert_eq!(s.recent_item(&found.book[0].library_item, now).unwrap().subtitle.as_deref(), Some("Ann, Bo"));
}

#[test]
fn only_books_with_audio_become_tiles() {
    let s = session();
    let item = |json: &str| serde_json::from_str::<LibraryItem>(json).unwrap();
    let ebook = item(r#"{"id":"e","mediaType":"book","media":{"numTracks":0,"numAudioFiles":0,"metadata":{"title":"Text only"}}}"#);
    let missing = item(r#"{"id":"m","mediaType":"book","isMissing":true,"media":{"numTracks":3,"metadata":{"title":"Gone from disk"}}}"#);
    let found_ebook = item(r#"{"id":"f","mediaType":"book","media":{"audioFiles":[],"metadata":{"title":"Found as text"}}}"#);
    let audio = item(r#"{"id":"a","mediaType":"book","media":{"numTracks":5,"metadata":{"title":"Heard"}}}"#);
    let unknown = item(r#"{"id":"u","mediaType":"book","media":{"metadata":{"title":"Untold"}}}"#);
    for it in [&ebook, &missing, &found_ebook] {
        assert!(s.recent_item(it, 0).is_none() && s.next_item(it).is_none(), "{}", it.id);
    }
    assert!(s.recent_item(&audio, 0).is_some() && s.recent_item(&unknown, 0).is_some());
    let progress = Progresses::new(vec![]);
    assert!(s.resume_item(&ebook, &progress).is_none());
    // A podcast listed without the episode to play has nothing to press.
    assert!(s.resume_item(&item(r#"{"id":"p","mediaType":"podcast","media":{"metadata":{"title":"Show"}}}"#), &progress).is_none());
}

#[test]
fn hidden_and_read_only_books_stay_out_of_continue_watching() {
    let s = session();
    let book = serde_json::from_str::<LibraryItem>(r#"{"id":"b","mediaType":"book","media":{"numTracks":1,"metadata":{"title":"T"}}}"#).unwrap();
    let with = |p: &str| Progresses::new(each(serde_json::from_str::<Vec<serde_json::Value>>(p).unwrap()));
    assert!(s.resume_item(&book, &with(r#"[{"libraryItemId":"b","currentTime":60,"hideFromContinueListening":true}]"#)).is_none());
    assert!(s.resume_item(&book, &with(r#"[{"libraryItemId":"b","currentTime":0,"ebookProgress":0.4}]"#)).is_none());
    assert!(s.resume_item(&book, &with(r#"[{"libraryItemId":"b","currentTime":60,"ebookProgress":0.4}]"#)).is_some());
    // An entry the server writes for an item that is gone neither fails the rest nor counts.
    let odd = with(r#"[{"libraryItemId":null,"currentTime":5},{"libraryItemId":"b","currentTime":60},"not an entry"]"#);
    assert_eq!(odd.0.len(), 1);
    assert_eq!(s.resume_item(&book, &odd).and_then(|i| i.position_ms), Some(60_000));
    assert_eq!(without_query("/api/libraries/l/search?q=private"), "/api/libraries/l/search");
}

#[test]
fn shelves_of_other_things_are_passed_over() {
    let shelves: Vec<Shelf> = serde_json::from_str(
        r#"[{"id":"newest-authors","type":"authors","entities":[{"id":"a1","name":"Oscar Wilde","numBooks":2,"addedAt":"not a number"}]},
                {"id":"recently-added","type":"book","entities":[{"id":"b1","mediaType":"book","media":{"metadata":{"title":"T"}}}]}]"#,
    )
    .unwrap();
    let read = |shelf: &Shelf| shelf.entities.iter().filter_map(|e| serde_json::from_value::<LibraryItem>(e.clone()).ok()).count();
    assert_eq!((read(&shelves[0]), read(&shelves[1])), (0, 1));
}

#[test]
fn only_this_plugins_actions_start_a_stream() {
    assert_eq!(play_path("book:75080997-7463").as_deref(), Some("/api/items/75080997-7463/play"));
    assert_eq!(play_path("episode:p1:e1").as_deref(), Some("/api/items/p1/play/e1"));
    for odd in ["book:", "book:a:b", "episode:p1", "episode::e1", "film:x", ""] {
        assert_eq!(play_path(odd), None, "{odd:?}");
    }
    assert_eq!(play_path("book:a/../users").as_deref(), Some("/api/items/a%2F..%2Fusers/play"));
}

#[test]
fn a_stream_starts_where_the_server_left_off() {
    let session: PlaySession = serde_json::from_str(
        r#"{"id":"s1","currentTime":1800.4,"displayTitle":"The Happy Prince","playMethod":2,
                "audioTracks":[{"index":1,"startOffset":0,"duration":6101.8,"contentUrl":"/hls/s1/output.m3u8","mimeType":"application/vnd.apple.mpegurl"}]}"#,
    )
    .unwrap();
    assert_eq!(session.audio_tracks[0].content_url, "/hls/s1/output.m3u8");
    assert_eq!(session.current_time.map(seconds_ms), Some(1_800_400));
    assert_eq!((seconds_ms(f64::NAN), seconds_ms(-3.0)), (0, 0));
}

#[test]
fn a_sign_in_prefers_the_access_token_over_the_old_one() {
    let new: SignedIn = serde_json::from_str(r#"{"user":{"id":"u","token":"old","accessToken":"acc","refreshToken":"ref"}}"#).unwrap();
    assert_eq!((new.user.access_token.as_deref(), new.user.refresh_token.as_deref()), (Some("acc"), Some("ref")));
    let old: SignedIn = serde_json::from_str(r#"{"user":{"id":"u","token":"old"}}"#).unwrap();
    assert_eq!(old.user.access_token.or(old.user.token).as_deref(), Some("old"));
    let r = request("GET", "http://abs:13378/api/me".into(), Some("tok"), None);
    assert_eq!(r.headers.get("Authorization").map(String::as_str), Some("Bearer tok"));
    assert!(!r.headers.contains_key("Content-Type"));
}

#[test]
fn the_manifest_asks_only_for_the_server() {
    let m = <Audiobookshelf as sdk::Plugin>::manifest();
    assert!(m.validate().is_ok(), "{:?}", m.validate());
    assert_eq!(m.settings.iter().filter(|s| s.required).map(|s| s.key.as_str()).collect::<Vec<_>>(), ["server"]);
    assert_eq!(m.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["recent", "episodes"]);
    assert!(m.told);
    assert_eq!(<Audiobookshelf as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
    assert_eq!(<Audiobookshelf as sdk::Plugin>::resolve("film:x").err().as_deref(), Some(GONE));
}

const SERVER: &str = "http://abs:13378";

/// A TV signed in as a user, with the tokens a refresh left.
fn signed_in() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Audiobookshelf>();
    tv.set("server", SERVER).set("username", "ann").set("password", "pw");
    tv.keep("session_for", format!("{SERVER}\nann")).keep("access", "acc-1").keep("refresh", "ref-1").keep(ACCESS_AT_KEY, "0");
    tv
}

#[test]
fn a_refresh_renews_a_token_that_is_getting_old_so_a_mark_finds_it_good() {
    let tv = signed_in();
    tv.answer(&format!("{SERVER}/api/me"), r#"{"mediaProgress":[]}"#);
    tv.answer(&format!("{SERVER}/api/me/items-in-progress?limit={LIMIT}"), r#"{"libraryItems":[]}"#);
    tv.answer(&format!("{SERVER}/api/libraries"), r#"{"libraries":[]}"#);
    let renewals = |tv: &sdk::testing::Host| tv.requests().iter().filter(|r| r.url.ends_with("/auth/refresh")).count();
    // A young token is used as it is.
    tv.at(RENEW_AFTER_MS - 1);
    let _ = Audiobookshelf::refresh(&RefreshContext::default());
    assert_eq!((renewals(&tv), tv.kept("access").as_deref()), (0, Some(b"acc-1".as_slice())));
    // An older one is renewed before anything else is asked, and the new one is kept with its time.
    tv.at(RENEW_AFTER_MS);
    tv.answer_with("POST", &format!("{SERVER}/auth/refresh"), answer(200, r#"{"user":{"accessToken":"acc-2","refreshToken":"ref-2"}}"#));
    let _ = Audiobookshelf::refresh(&RefreshContext::default());
    assert_eq!(renewals(&tv), 1);
    assert_eq!(tv.kept("access").as_deref(), Some(b"acc-2".as_slice()));
    assert_eq!(tv.kept(ACCESS_AT_KEY).as_deref(), Some(RENEW_AFTER_MS.to_string().as_bytes()));
    // So a mark passed on between refreshes carries the renewed one.
    tv.answer_with("PATCH", &format!("{SERVER}/api/me/progress/b1"), answer(200, "OK"));
    Audiobookshelf::told(&[word(Deed::Watched, "resume:book:b1")]).unwrap();
    assert_eq!(tv.requests().last().unwrap().headers.get("Authorization").map(String::as_str), Some("Bearer acc-2"));
    // With no refresh token kept, the token is one that lasts and is left alone, however old.
    let before = tv.requests().len();
    tv.keep("access", "lasting");
    host::kv_delete("refresh");
    tv.at(2 * RENEW_AFTER_MS);
    assert!(Audiobookshelf::refresh(&RefreshContext::default()).is_ok());
    let asked = &tv.requests()[before..];
    assert!(asked.iter().all(|r| r.method == "GET" && r.headers.get("Authorization").map(String::as_str) == Some("Bearer lasting")), "{asked:?}");
    assert_eq!(tv.kept("access").as_deref(), Some(b"lasting".as_slice()));
    drop(tv);

    // A renewal that fails leaves the kept token in use.
    let tv = signed_in();
    tv.answer(&format!("{SERVER}/api/me"), r#"{"mediaProgress":[]}"#);
    tv.answer(&format!("{SERVER}/api/me/items-in-progress?limit={LIMIT}"), r#"{"libraryItems":[]}"#);
    tv.answer(&format!("{SERVER}/api/libraries"), r#"{"libraries":[]}"#);
    tv.at(3 * RENEW_AFTER_MS);
    tv.fail("POST", &format!("{SERVER}/auth/refresh"), "connection refused");
    assert!(Audiobookshelf::refresh(&RefreshContext::default()).is_ok());
    let asked = tv.requests();
    assert_eq!((asked[0].url.as_str(), asked[0].headers.get("x-refresh-token").map(String::as_str)), (format!("{SERVER}/auth/refresh").as_str(), Some("ref-1")));
    assert!(asked[1..].iter().all(|r| r.method == "GET" && r.headers.get("Authorization").map(String::as_str) == Some("Bearer acc-1")), "{asked:?}");
    assert_eq!(asked.len(), 4);
    assert_eq!(tv.kept("access").as_deref(), Some(b"acc-1".as_slice()));
}

fn answer(status: u16, body: &str) -> HttpResponse {
    HttpResponse { status, body: body.into(), ..Default::default() }
}

fn word(what: Deed, item: &str) -> Told {
    Told { what, item: item.into() }
}

fn patches(tv: &sdk::testing::Host) -> Vec<HttpRequest> {
    tv.requests().into_iter().filter(|r| r.method == "PATCH").collect()
}

fn refresh_ids() -> Vec<String> {
    Audiobookshelf::refresh(&RefreshContext::default()).unwrap().into_iter().map(|i| i.id).collect()
}

#[test]
fn a_mark_finishes_the_book_on_the_server_and_the_next_refresh_leaves_it_out() {
    let tv = signed_in();
    // The server's progress before the mark, then after it with the book finished.
    let after = PROGRESS.replace(r#""currentTime":600,"isFinished":false"#, r#""currentTime":600,"isFinished":true"#);
    for progress in [PROGRESS, after.as_str()] {
        tv.answer(&format!("{SERVER}/api/me"), &format!(r#"{{"mediaProgress":{progress}}}"#));
    }
    tv.answer(&format!("{SERVER}/api/me/items-in-progress?limit={LIMIT}"), IN_PROGRESS);
    tv.answer(&format!("{SERVER}/api/libraries"), r#"{"libraries":[]}"#);
    assert_eq!(refresh_ids(), ["resume:book:b1", "resume:episode:p1:e1"]);

    // Each mark is one request with the kept sign-in. A hide, and an id of another kind, ask nothing.
    tv.answer_with("PATCH", &format!("{SERVER}/api/me/progress/b1"), answer(200, "OK"));
    tv.answer_with("PATCH", &format!("{SERVER}/api/me/progress/p1/e1"), answer(200, "OK"));
    let told = [
        word(Deed::Hidden, "resume:book:b1"),
        word(Deed::Watched, "resume:book:b1"),
        word(Deed::Watched, "resume:episode:p1:e1"),
        word(Deed::Watched, "new:book:b4"),
        word(Deed::Shown, "resume:episode:p1:e1"),
        word(Deed::Watched, "resume:film:x"),
    ];
    Audiobookshelf::told(&told).unwrap();
    let sent = patches(&tv);
    assert_eq!(sent.iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [format!("{SERVER}/api/me/progress/b1"), format!("{SERVER}/api/me/progress/p1/e1")]);
    for r in &sent {
        assert_eq!(r.headers.get("Authorization").map(String::as_str), Some("Bearer acc-1"));
        assert_eq!(serde_json::from_str::<serde_json::Value>(r.body.as_deref().unwrap()).unwrap(), serde_json::json!({ "isFinished": true }));
    }
    assert!(tv.logs().iter().any(|line| line == "info: marked 2 of 2 finished on the server"), "{:?}", tv.logs());

    // The next refresh leaves the book out because the server has it finished.
    assert_eq!(refresh_ids(), ["resume:episode:p1:e1"]);
}

#[test]
fn a_mark_with_an_api_key_and_the_next_book_of_a_series_go_to_the_server() {
    let tv = sdk::testing::Host::of::<Audiobookshelf>();
    tv.set("server", SERVER).set("api_key", " key ");
    tv.answer_with("PATCH", &format!("{SERVER}/api/me/progress/b3"), answer(200, "OK"));
    tv.answer_with("PATCH", &format!("{SERVER}/api/me/progress/b3"), answer(401, "Unauthorized"));
    Audiobookshelf::told(&[word(Deed::Watched, "next:book:b3")]).unwrap();
    let sent = patches(&tv);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].headers.get("Authorization").map(String::as_str), Some("Bearer key"));
    assert_eq!(progress_path("resume:book:a/b").as_deref(), Some("/api/me/progress/a%2Fb"));
    for odd in ["resume:book:", "resume:episode:p1", "resume:episode::e1", "next:episode", "book:b1", "resume:book:b1:x"] {
        assert_eq!(progress_path(odd), None, "{odd:?}");
    }
    assert_eq!(Audiobookshelf::told(&[word(Deed::Watched, "next:book:b3")]).unwrap_err(), "next:book:b3: the server turned the API key away");
}

#[test]
fn a_mark_that_cannot_be_passed_on_says_why_and_leaves_the_sign_in_alone() {
    // With nothing to pass on, nothing is asked and no sign-in is needed.
    let tv = sdk::testing::Host::of::<Audiobookshelf>();
    assert_eq!(Audiobookshelf::told(&[word(Deed::Hidden, "resume:book:b1"), word(Deed::Watched, "new:book:b1")]), Ok(()));
    // Without a kept sign-in, or with one kept for another user, nothing is sent and no sign-in is made.
    tv.set("server", SERVER).set("username", "ann").set("password", "pw");
    assert_eq!(Audiobookshelf::told(&[word(Deed::Watched, "resume:book:b1")]).unwrap_err(), "there is no sign-in in use; the next refresh makes one");
    tv.keep("session_for", format!("{SERVER}\nbo")).keep("access", "acc");
    assert!(Audiobookshelf::told(&[word(Deed::Watched, "resume:book:b1")]).is_err());
    assert!(tv.requests().is_empty());
    drop(tv);

    // A run-out token is not renewed, every mark is still tried, and the store is as it was.
    let tv = signed_in();
    let kept = |tv: &sdk::testing::Host| ["access", "refresh", "session_for"].map(|key| tv.kept(key));
    let before = kept(&tv);
    tv.answer_with("PATCH", &format!("{SERVER}/api/me/progress/b1"), answer(401, "Unauthorized"));
    tv.answer_with("PATCH", &format!("{SERVER}/api/me/progress/p1/e1"), answer(404, "Episode not found"));
    let said = Audiobookshelf::told(&[word(Deed::Watched, "resume:book:b1"), word(Deed::Watched, "resume:episode:p1:e1")]).unwrap_err();
    assert_eq!(said, "resume:book:b1: the server turned the kept sign-in away; the next refresh renews it; resume:episode:p1:e1: HTTP 404, Episode not found");
    assert!(!said.contains("acc-1") && !said.contains("ref-1"));
    assert_eq!(tv.requests().iter().map(|r| r.method.as_str()).collect::<Vec<_>>(), ["PATCH", "PATCH"]);
    assert_eq!(kept(&tv), before);
}

#[test]
fn a_library_that_fails_loses_only_its_own_shelves() {
    let shelf = |id: &str| format!(r#"[{{"id":"recently-added","entities":[{{"id":"{id}","mediaType":"book","media":{{"numTracks":1,"metadata":{{"title":"T {id}"}}}}}}]}}]"#);
    let serve = |first: HttpResponse, second: HttpResponse| {
        let tv = signed_in();
        tv.at(1);
        tv.answer(&format!("{SERVER}/api/me"), &format!(r#"{{"mediaProgress":{PROGRESS}}}"#));
        tv.answer(&format!("{SERVER}/api/me/items-in-progress?limit={LIMIT}"), IN_PROGRESS);
        tv.answer(&format!("{SERVER}/api/libraries"), r#"{"libraries":[{"id":"l1","mediaType":"book"},{"id":"l2","mediaType":"book"}]}"#);
        tv.answer_with("GET", &format!("{SERVER}/api/libraries/l1/personalized?limit={LIMIT}"), first);
        tv.answer_with("GET", &format!("{SERVER}/api/libraries/l2/personalized?limit={LIMIT}"), second);
        tv
    };
    let tv = serve(answer(200, &shelf("b8")), answer(500, "Internal Server Error"));
    assert_eq!(refresh_ids(), ["resume:book:b1", "resume:episode:p1:e1", "new:book:b8"]);
    assert!(tv.logs().iter().any(|line| line.starts_with("warn: no shelves from library l2:")), "{:?}", tv.logs());
    drop(tv);

    // When every library fails, the refresh fails.
    let _tv = serve(answer(503, ""), answer(500, "Internal Server Error"));
    assert_eq!(Audiobookshelf::refresh(&RefreshContext::default()).unwrap_err(), sdk::answered_error(SERVICE, SERVER, 503));
}

#[test]
fn a_search_turned_away_leaves_the_sign_in_to_the_refresh() {
    let tv = signed_in();
    let kept = |tv: &sdk::testing::Host| ["access", "refresh", "session_for", ACCESS_AT_KEY].map(|key| tv.kept(key));
    let before = kept(&tv);
    tv.answer_with("GET", &format!("{SERVER}/api/libraries"), answer(401, "Unauthorized"));
    tv.answer_with("POST", &format!("{SERVER}/auth/refresh"), answer(200, r#"{"user":{"accessToken":"acc-2","refreshToken":"ref-2"}}"#));
    let said = Audiobookshelf::search("prince", 10).unwrap_err();
    assert_eq!(said, "the server turned the kept sign-in away; the next refresh renews it");
    // Nothing was renewed or signed in, and the store is as it was.
    assert_eq!(tv.requests().iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [format!("{SERVER}/api/libraries")]);
    assert_eq!(kept(&tv), before);
}

#[test]
fn a_renewal_another_call_made_meanwhile_is_used_rather_than_a_new_sign_in() {
    let tv = signed_in();
    tv.answer_with("GET", &format!("{SERVER}/api/me"), answer(401, "Unauthorized"));
    tv.answer_with("GET", &format!("{SERVER}/api/me"), answer(200, "{}"));
    tv.answer_with("POST", &format!("{SERVER}/auth/refresh"), answer(401, "Invalid refresh token"));
    let user = Auth::User { username: "ann".into(), owner: format!("{SERVER}\nann") };
    // This call read acc-1, then a refresh renewed to acc-2 and used up ref-1.
    tv.keep("access", "acc-2").keep("refresh", "ref-2");
    let mut s = Session { server: SERVER.into(), bearer: "acc-1".into(), auth: user, renews: true };
    assert!(s.call("GET", "/api/me", None).unwrap().ok());
    let asked = tv.requests();
    assert_eq!(asked.iter().map(|r| r.url.rsplit('/').next().unwrap()).collect::<Vec<_>>(), ["me", "refresh", "me"]);
    assert_eq!(asked[2].headers.get("Authorization").map(String::as_str), Some("Bearer acc-2"));
    assert_eq!(tv.kept("access").as_deref(), Some(b"acc-2".as_slice()));
    drop(tv);

    // With nothing renewed meanwhile, the password is tried.
    let tv = signed_in();
    tv.answer_with("GET", &format!("{SERVER}/api/me"), answer(401, "Unauthorized"));
    tv.answer_with("POST", &format!("{SERVER}/auth/refresh"), answer(401, "Invalid refresh token"));
    tv.answer_with("POST", &format!("{SERVER}/login"), answer(401, "Unauthorized"));
    let user = Auth::User { username: "ann".into(), owner: format!("{SERVER}\nann") };
    let mut s = Session { server: SERVER.into(), bearer: "acc-1".into(), auth: user, renews: true };
    assert_eq!(s.call("GET", "/api/me", None).unwrap_err(), sdk::tr(REJECTED));
    assert!(tv.requests().iter().any(|r| r.url.ends_with("/login")));
}

#[test]
fn lengths_read_as_words() {
    assert_eq!(length_text(39_000), "1 minute");
    assert_eq!(length_text(3_600_000), "1 hour");
    assert_eq!(length_text(6_102_000), "1 hour 42 minutes");
    assert_eq!(sdk::url_encode("the bear & co"), "the%20bear%20%26%20co");
}

#[test]
fn signed_out_the_kept_tokens_are_gone_and_only_the_settings_sign_in_again() {
    let tv = signed_in();
    tv.keep("device_id", "lounge-1");
    assert!(Session::kept().is_ok());
    assert!(tv.sign_out());
    assert_eq!(["access", "refresh", "session_for", ACCESS_AT_KEY].map(|key| tv.kept(key)), [None, None, None, None]);
    assert_eq!(tv.kept("device_id").as_deref(), Some(&b"lounge-1"[..]));
    // A mark and a search find no sign-in and ask nothing.
    assert_eq!(Audiobookshelf::told(&[word(Deed::Watched, "resume:book:b1")]).unwrap_err(), "there is no sign-in in use; the next refresh makes one");
    assert!(matches!(Session::connect(false), Ok(None)));
    assert!(tv.requests().is_empty());
    // A refresh signs in with the username and password, which are settings and stay.
    tv.answer_with("POST", &format!("{SERVER}/login"), answer(200, r#"{"user":{"accessToken":"acc-2","refreshToken":"ref-2"}}"#));
    let session = Session::connect(true).unwrap().unwrap();
    assert_eq!((session.bearer.as_str(), tv.kept("access").as_deref(), tv.kept("refresh").as_deref()), ("acc-2", Some(&b"acc-2"[..]), Some(&b"ref-2"[..])));
    assert_eq!(tv.requests().len(), 1);
    assert!(!tv.requests()[0].headers.values().any(|value| value.contains("acc-1") || value.contains("ref-1")));
}
