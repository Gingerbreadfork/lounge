use super::*;

fn server() -> Server {
    Server { base: "http://plex:32400".into(), token: "tok".into(), client: "lounge-1".into(), machine: "abc".into(), version: "1.41.0".into(), name: "Den".into() }
}

/// A TV with the server's address and a pasted token, which needs no sign-in at plex.tv.
fn with_token() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Plex>();
    tv.set("server", "http://plex:32400").set("token", "tok").at(1_760_900_000_000);
    tv
}

#[test]
fn a_mark_is_passed_to_the_server_as_watched() {
    use sdk::Plugin;
    let tv = with_token();
    tv.keep(TILES_FROM_KEY, "http://plex:32400");
    let word = |what: Deed, item: &str| Told { what, item: item.into() };
    // A hide and a mark on a recently added tile ask nothing of the server.
    assert_eq!(Plex::told(&[word(Deed::Hidden, "resume:1201"), word(Deed::Watched, "recent:77"), word(Deed::Shown, "resume:1201")]), Ok(()));
    assert!(tv.requests().is_empty());

    let scrobble = |key: &str| format!("http://plex:32400/:/scrobble?key={key}&identifier=com.plexapp.plugins.library");
    tv.answer(&scrobble("1201"), "");
    tv.answer_with("GET", &scrobble("1300"), sdk::HttpResponse { status: 401, ..Default::default() });
    // Each is tried, and the one the server refuses is named.
    let said = Plex::told(&[word(Deed::Watched, "resume:1300"), word(Deed::Watched, "resume:1201")]).unwrap_err();
    assert_eq!(said, "Plex did not mark everything as watched: HTTP 401 for 1300");
    let asked = tv.requests();
    assert_eq!(asked.iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [scrobble("1300"), scrobble("1201")]);
    // The token goes in a header and in no address, and no other server is asked.
    assert!(asked.iter().all(|r| r.headers.get("X-Plex-Token").map(String::as_str) == Some("tok") && !r.url.contains("tok")));
    assert!(tv.logs().iter().any(|line| line == "info: marked 1 of 2 as watched on the server"), "{:?}", tv.logs());
    drop(tv);

    // With no sign-in settled by a refresh, nothing is sent and none is started.
    let tv = sdk::testing::Host::of::<Plex>();
    tv.set("server", "http://plex:32400");
    assert!(Plex::told(&[word(Deed::Watched, "resume:1201")]).unwrap_err().contains("no sign-in in use"));
    assert!(tv.requests().is_empty());
    drop(tv);

    // Tiles from the server the settings named before are not marked on the one named now.
    let tv = with_token();
    tv.keep(TILES_FROM_KEY, "http://old:32400");
    assert!(Plex::told(&[word(Deed::Watched, "resume:1201")]).unwrap_err().contains("not from the server"));
    assert!(tv.requests().is_empty());
    assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://old:32400".as_slice()));
    drop(tv);

    // Before any refresh has noted where the tiles are from, the log says the mark is dropped.
    let tv = with_token();
    let said = Plex::told(&[word(Deed::Watched, "resume:1201")]).unwrap_err();
    assert!(said.contains("before the first refresh is not passed on"), "{said}");
    assert!(tv.requests().is_empty());
}

#[test]
fn a_refresh_that_fails_after_reaching_a_new_server_leaves_marks_with_the_old_one() {
    use sdk::Plugin;
    let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
    let failed = sdk::HttpResponse { status: 500, ..Default::default() };
    // The address has just changed from the old server to this one.
    let moved = |deck: Result<&str, ()>, sections: Result<&str, ()>| {
        let tv = with_token();
        tv.keep(TILES_FROM_KEY, "http://old:32400");
        tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
        match deck {
            Ok(body) => tv.answer("http://plex:32400/library/onDeck", body),
            Err(()) => tv.answer_with("GET", "http://plex:32400/library/onDeck", failed.clone()),
        };
        match sections {
            Ok(body) => tv.answer("http://plex:32400/library/sections", body),
            Err(()) => tv.answer_with("GET", "http://plex:32400/library/sections", failed.clone()),
        };
        tv
    };

    let tv = moved(Err(()), Ok(r#"{"MediaContainer": {}}"#));
    assert!(Plex::refresh(&ctx).is_err());
    // The home still shows the old server's tiles, so a mark on one is not sent to the new server.
    assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://old:32400".as_slice()));
    assert!(Plex::told(&[Told { what: Deed::Watched, item: "resume:1201".into() }]).unwrap_err().contains("not from the server"));
    assert!(!tv.requests().iter().any(|r| r.url.contains("scrobble")));
    drop(tv);

    // The same holds when the list of libraries fails.
    let tv = moved(Ok(ON_DECK), Err(()));
    assert!(Plex::refresh(&ctx).is_err());
    assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://old:32400".as_slice()));
    drop(tv);

    // A refresh that returns its items names the new server.
    let tv = moved(Ok(ON_DECK), Ok(r#"{"MediaContainer": {}}"#));
    assert_eq!(Plex::refresh(&ctx).unwrap().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["resume:1201"]);
    assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://plex:32400".as_slice()));
}

const FOUND: &str = r#"{"MediaContainer": {"Hub": [{"type": "movie", "Metadata": [{"ratingKey": "9", "type": "movie", "title": "Nosferatu", "year": 1922}]}]}}"#;

fn search_at(query: &str) -> String {
    format!("http://plex:32400/hubs/search?query={query}&limit=10&includeCollections=0")
}

#[test]
fn what_was_searched_for_stays_out_of_the_log() {
    use sdk::Plugin;
    let tv = with_token();
    tv.answer_with("GET", &search_at("nosferatu"), sdk::HttpResponse { status: 500, ..Default::default() });
    tv.answer(&search_at("caligari"), "not what was asked for");
    assert!(Plex::search("nosferatu", 10).is_err() && Plex::search("caligari", 10).is_err());
    assert_eq!(tv.logs()[0], "warn: HTTP 500 for /hubs/search");
    assert!(tv.logs()[1].starts_with("warn: unexpected answer for /hubs/search: "), "{:?}", tv.logs());
    assert!(!tv.logs().iter().any(|line| line.contains("nosferatu") || line.contains("caligari")), "{:?}", tv.logs());
}

#[test]
fn a_search_is_one_request_with_the_kept_sign_in() {
    use sdk::Plugin;
    let tv = with_token();
    tv.answer(&search_at("nos"), FOUND);
    // Before any refresh the server's identity is unknown, so the result opens the app.
    let found = Plex::search("nos", 10).unwrap();
    assert_eq!(tv.requests().iter().map(|r| r.url.clone()).collect::<Vec<_>>(), [search_at("nos")]);
    assert_eq!((found[0].action.view.as_deref(), found[0].action.launch.as_deref()), (None, Some(APP_PACKAGE)));
    // After a refresh of this server the result opens the item on it.
    tv.keep(TILES_FROM_KEY, "http://plex:32400").keep(MACHINE_KEY, "abc");
    assert_eq!(Plex::search("nos", 10).unwrap()[0].action.view.as_deref(), Some("plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F9"));
    // A machine noted for another server is not used.
    tv.keep(TILES_FROM_KEY, "http://old:32400");
    assert_eq!(Plex::search("nos", 10).unwrap()[0].action.view, None);
    drop(tv);

    // A token from a sign-in that the server turns away is left for the refresh to deal with.
    let tv = sdk::testing::Host::of::<Plex>();
    tv.set("server", "http://192.168.0.10:32400").at(1_760_900_000_000);
    let servers = servers_in(RESOURCES).unwrap();
    tv.keep(SERVERS_KEY, serde_json::to_string(&servers).unwrap()).keep(ACCOUNT_KEY, "account-token");
    tv.answer_with("GET", "http://192.168.0.10:32400/hubs/search?query=nos&limit=10&includeCollections=0", sdk::HttpResponse { status: 401, ..Default::default() });
    assert!(Plex::search("nos", 10).is_err());
    assert_eq!(tv.requests().len(), 1);
    assert_eq!(tv.requests()[0].headers.get("X-Plex-Token").map(String::as_str), Some("nas-token"));
    assert!(tv.kept(SERVERS_KEY).is_some() && tv.kept(ACCOUNT_KEY).is_some() && tv.kept(CLIENT_KEY).is_none());
}

#[test]
fn the_server_is_told_this_tv_s_own_id() {
    use sdk::Plugin;
    let tv = with_token();
    tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
    tv.answer("http://plex:32400/library/onDeck", ON_DECK);
    tv.answer("http://plex:32400/library/sections", r#"{"MediaContainer": {}}"#);
    Plex::refresh(&RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() }).unwrap();
    let id = String::from_utf8(tv.kept(CLIENT_KEY).unwrap()).unwrap();
    assert_eq!(id, format!("lounge-{:x}", 1_760_900_000_000_i64));
    assert_eq!(tv.kept(MACHINE_KEY).as_deref(), Some(b"abc".as_slice()));
    // A mark and a search send the same id, and write nothing.
    tv.answer("http://plex:32400/:/scrobble?key=1201&identifier=com.plexapp.plugins.library", "");
    tv.answer(&search_at("nos"), FOUND);
    Plex::told(&[Told { what: Deed::Watched, item: "resume:1201".into() }]).unwrap();
    Plex::search("nos", 10).unwrap();
    // A picture is asked for as the TV asks, which sends no id.
    assert!(tv.requests().iter().filter(|r| !r.url.contains("/photo/")).all(|r| r.headers.get("X-Plex-Client-Identifier") == Some(&id)), "{:?}", tv.requests());
    assert_eq!(tv.kept(CLIENT_KEY).as_deref(), Some(id.as_bytes()));
}

#[test]
fn library_names_that_match_nothing_fall_back_and_say_so_in_the_log() {
    use sdk::Plugin;
    let recent = |key: &str| format!("http://plex:32400/library/sections/{key}/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={}", if key == "1" { RECENT_EPISODES } else { RECENT });
    let serve = |libraries: &str| {
        let tv = with_token();
        tv.set("libraries", libraries);
        tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
        tv.answer("http://plex:32400/library/onDeck", ON_DECK);
        tv.answer("http://plex:32400/library/sections", r#"{"MediaContainer": {"Directory": [{"key": "1", "title": "Émissions", "type": "show"}, {"key": "3", "title": "Films", "type": "movie"}, {"key": "4", "title": "Music", "type": "artist"}]}}"#);
        tv.answer(&recent("1"), r#"{"MediaContainer": {}}"#);
        tv.answer(&recent("3"), r#"{"MediaContainer": {}}"#);
        tv
    };
    let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
    let asked = |tv: &sdk::testing::Host| tv.requests().iter().filter(|r| r.url.contains("recentlyAdded")).count();
    let warned = |tv: &sdk::testing::Host| tv.logs().into_iter().filter(|l| l.starts_with("warn:")).collect::<Vec<_>>();

    // A name that matches nothing still brings the home up to date, from every library.
    let tv = serve("Movies");
    assert_eq!(Plex::refresh(&ctx).unwrap()[0].id, "resume:1201");
    assert_eq!(asked(&tv), 2);
    assert_eq!(warned(&tv), ["warn: no movie or TV library is called Movies, so every one is used; the server has Émissions, Films"]);
    drop(tv);

    // Case does not matter for any letter, and a name that matches nothing beside one that does is named.
    let tv = serve("émissions, Movies");
    Plex::refresh(&ctx).unwrap();
    assert_eq!(asked(&tv), 1);
    assert_eq!(warned(&tv), ["warn: no movie or TV library is called Movies, so those are left out; the server has Émissions, Films"]);
    drop(tv);

    let tv = serve("ÉMISSIONS");
    Plex::refresh(&ctx).unwrap();
    assert_eq!((asked(&tv), warned(&tv).len()), (1, 0));
}

#[test]
fn several_libraries_each_have_a_row_and_one_keeps_the_row_it_had() {
    use sdk::Plugin;
    let added = |key: u32, title: &str, at: i64| format!(r#"{{"ratingKey": "{key}", "type": "movie", "title": "{title}", "year": 1950, "addedAt": {at}, "thumb": "/library/metadata/{key}/thumb/1"}}"#);
    let listed = |films: &[String]| format!(r#"{{"MediaContainer": {{"Metadata": [{}]}}}}"#, films.join(","));
    let recent = |section: &str| format!("http://plex:32400/library/sections/{section}/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={RECENT}");
    let serve = |sections: &str| {
        let tv = with_token();
        tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
        tv.answer("http://plex:32400/library/onDeck", r#"{"MediaContainer": {}}"#);
        tv.answer("http://plex:32400/library/sections", sections);
        tv.answer(&recent("1"), &listed(&[added(10, "Laura", 1_760_800_000), added(11, "Gilda", 1_760_700_000)]));
        tv.answer(&recent("2"), &listed(&[added(20, "Bambi", 1_760_850_000)]));
        tv
    };
    let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
    let placed = |items: &[Item]| items.iter().map(|i| (i.id.clone(), i.title.clone(), i.row.clone())).collect::<Vec<_>>();
    let row = |id: &str| Some(id.to_string());

    // Music is no library of films or shows, so two are left and each has a row.
    let tv = serve(r#"{"MediaContainer": {"Directory": [{"key": "1", "title": "Films", "type": "movie"}, {"key": "2", "title": "Kids", "type": "movie"}, {"key": "3", "title": "Music", "type": "artist"}]}}"#);
    let items = Plex::refresh(&ctx).unwrap();
    assert_eq!(
        placed(&items),
        [
            ("library:1".into(), "Recently added in Films on Plex".into(), None),
            ("library:2".into(), "Recently added in Kids on Plex".into(), None),
            ("recent:10".into(), "Laura".into(), row("library:1")),
            ("recent:11".into(), "Gilda".into(), row("library:1")),
            ("recent:20".into(), "Bambi".into(), row("library:2")),
        ]
    );
    assert!(items[..2].iter().all(|i| i.kind == ItemKind::Row && i.row_style == Some(RowStyle::Poster)));
    // The five lists, and one picture asked for to learn how the server takes the token.
    assert_eq!(tv.requests().len(), 6);
    drop(tv);

    // One library of films is the row the manifest names, newest first.
    let tv = serve(r#"{"MediaContainer": {"Directory": [{"key": "1", "title": "Films", "type": "movie"}, {"key": "3", "title": "Music", "type": "artist"}]}}"#);
    assert_eq!(placed(&Plex::refresh(&ctx).unwrap()), [("recent:10".into(), "Laura".into(), row("recent")), ("recent:11".into(), "Gilda".into(), row("recent"))]);
    drop(tv);

    // A heading keeps to its length in every language whatever the library is called, and an id to its letters.
    for lang in ["en", "cs", "de", "es", "fil", "fr", "hu", "id", "it", "nl", "pl", "pt-BR", "pt-PT", "ro", "ru", "tr", "zh-CN", "zh-TW"] {
        let heading = sdk::words::in_language(lang, &[<Plex as sdk::Plugin>::locales()], || library_title(&"Extraordinarily long library name ".repeat(3)));
        assert!(heading.chars().count() <= 60 && heading.contains('…'), "{lang}: {heading}");
    }
    assert_eq!(library_row("12/..?x y"), "library:12xy");
}

/// The address of the poster of the episode on deck, as it is without a token.
const POSTER: &str = "http://plex:32400/photo/:/transcode?width=600&height=900&minSize=1&upscale=1&url=%2Flibrary%2Fmetadata%2F1100%2Fthumb%2F1";

/// A TV whose server has the one episode on deck and no library, and says its version.
fn with_one_on_deck() -> sdk::testing::Host {
    let tv = with_token();
    tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den", "version": "1.41.0"}}"#);
    tv.answer("http://plex:32400/library/onDeck", ON_DECK);
    tv.answer("http://plex:32400/library/sections", r#"{"MediaContainer": {}}"#);
    tv
}

fn picture(status: u16, kind: &str) -> sdk::HttpResponse {
    sdk::HttpResponse { status, headers: [("content-type".to_string(), kind.to_string())].into(), body_base64: Some("/9j/".into()), ..Default::default() }
}

const FOUND_WITH_POSTER: &str = r#"{"MediaContainer": {"Hub": [{"type": "movie", "Metadata": [{"ratingKey": "9", "type": "movie", "title": "Nosferatu", "thumb": "/library/metadata/9/thumb/1"}]}]}}"#;

/// How many times the poster was asked for, and with which headers the last time.
fn poster_asked(tv: &sdk::testing::Host) -> (usize, Vec<(String, String)>) {
    let asked: Vec<HttpRequest> = tv.requests().into_iter().filter(|r| r.url == POSTER).collect();
    (asked.len(), asked.last().map(|r| r.headers.clone().into_iter().collect()).unwrap_or_default())
}

#[test]
fn the_token_goes_with_pictures_in_a_header_once_the_server_has_taken_it_so() {
    use sdk::Plugin;
    let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
    let token = vec![("X-Plex-Token".to_string(), "tok".to_string())];
    let tv = with_one_on_deck();
    // The server gives no picture without the token, and gives it with the token in a header.
    tv.answer_with("GET", POSTER, picture(401, "text/html")).answer_with("GET", POSTER, picture(200, "image/jpeg"));
    let items = Plex::refresh(&ctx).unwrap();
    assert_eq!(items[0].poster.as_deref(), Some(POSTER));
    assert_eq!(items[0].picture_headers.clone().into_iter().collect::<Vec<_>>(), token);
    assert!(!serde_json::to_string(&Item { picture_headers: Default::default(), ..items[0].clone() }).unwrap().contains("tok"));
    // The picture was asked for bare, and then as the TV asks, with the token in a header and nothing else.
    assert_eq!(tv.requests().iter().filter(|r| r.url == POSTER).map(|r| r.headers.len()).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(poster_asked(&tv), (2, token.clone()));
    assert_eq!(tv.kept(HEADER_ART_KEY).as_deref(), Some(b"header abc 1.41.0".as_slice()));
    // The server is taken at its word from then on, and a search goes by the same.
    assert_eq!(Plex::refresh(&ctx).unwrap()[0].picture_headers.len(), 1);
    tv.answer(&search_at("nos"), FOUND_WITH_POSTER);
    let found = Plex::search("nos", 10).unwrap();
    assert!(!found[0].poster.as_deref().unwrap().contains("tok") && found[0].picture_headers.get("X-Plex-Token").map(String::as_str) == Some("tok"));
    assert_eq!(tv.requests().iter().filter(|r| r.url.contains("/photo/")).count(), 2);
    drop(tv);

    // After the server has changed version it is asked once more.
    let tv = with_one_on_deck();
    tv.keep(HEADER_ART_KEY, "header abc 1.40.0").answer_with("GET", POSTER, picture(401, "text/html")).answer_with("GET", POSTER, picture(200, "image/jpeg"));
    assert_eq!(Plex::refresh(&ctx).unwrap()[0].picture_headers.len(), 1);
    assert_eq!(poster_asked(&tv).0, 2);
    assert_eq!(tv.kept(HEADER_ART_KEY).as_deref(), Some(b"header abc 1.41.0".as_slice()));
    drop(tv);

    // An answer that does not come then decides nothing, to the first request or to the second,
    // and neither does a picture that is missing or a server in trouble: the pictures keep the
    // addresses they had.
    for second in [None, Some(Err(sdk::TOO_SLOW)), Some(Ok(404)), Some(Ok(500)), Some(Ok(503))] {
        let tv = with_one_on_deck();
        tv.keep(HEADER_ART_KEY, "header abc 1.40.0").keep(TILES_FROM_KEY, "http://plex:32400").keep(MACHINE_KEY, "abc");
        match second {
            None => drop(tv.fail("GET", POSTER, sdk::TOO_SLOW)),
            Some(Err(why)) => drop(tv.answer_with("GET", POSTER, picture(401, "text/html")).fail("GET", POSTER, why)),
            Some(Ok(status)) => drop(tv.answer_with("GET", POSTER, picture(401, "text/html")).answer_with("GET", POSTER, picture(status, "text/html"))),
        }
        let items = Plex::refresh(&ctx).unwrap();
        assert_eq!((items[0].poster.as_deref(), items[0].picture_headers.len()), (Some(POSTER), 1), "{second:?}");
        assert_eq!(poster_asked(&tv).0, if second.is_none() { 1 } else { 2 });
        assert_eq!(tv.kept(HEADER_ART_KEY).as_deref(), Some(b"header abc 1.40.0".as_slice()), "{second:?}");
        assert!(tv.logs().iter().any(|line| line.starts_with("info: the server was not heard on how it takes the token for pictures")), "{:?}", tv.logs());
    }

    // A version that refuses the header is believed, by the refresh and by a search after it.
    let tv = with_one_on_deck();
    tv.keep(HEADER_ART_KEY, "header abc 1.40.0").answer_with("GET", POSTER, picture(401, "text/html"));
    assert!(Plex::refresh(&ctx).unwrap()[0].poster.as_deref().unwrap().ends_with("&X-Plex-Token=tok"));
    assert_eq!(tv.kept(HEADER_ART_KEY).as_deref(), Some(b"address abc 1.41.0".as_slice()));
    tv.answer(&search_at("nos"), FOUND_WITH_POSTER);
    let found = Plex::search("nos", 10).unwrap();
    assert!(found[0].poster.as_deref().unwrap().ends_with("&X-Plex-Token=tok") && found[0].picture_headers.is_empty());
    // And is not asked again while it stays that version.
    Plex::refresh(&ctx).unwrap();
    assert_eq!(poster_asked(&tv).0, 2);
}

#[test]
fn the_token_stays_in_picture_addresses_where_a_header_brings_no_picture() {
    use sdk::Plugin;
    let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
    let as_before = format!("{POSTER}&X-Plex-Token=tok");
    // The server refuses the header, which is remembered, or has no picture to give, answers
    // with a page or does not answer at all, which is not.
    for (answers, kept, said) in [
        (vec![picture(401, "text/html")], Some("address abc 1.41.0"), "info: the server refused a request for a picture with the token in a header (error 401)"),
        (vec![picture(401, "text/html"), picture(403, "text/html")], Some("address abc 1.41.0"), "info: the server refused a request for a picture with the token in a header (error 403)"),
        (vec![picture(404, "text/html")], None, "info: the server was not heard on how it takes the token for pictures (it answered with error 404)"),
        (vec![picture(401, "text/html"), picture(200, "text/html")], None, "info: the server was not heard on how it takes the token for pictures (it answered with something that is no picture)"),
        (vec![], None, "info: the server was not heard on how it takes the token for pictures"),
    ] {
        let tv = with_one_on_deck();
        for answer in answers {
            tv.answer_with("GET", POSTER, answer);
        }
        let items = Plex::refresh(&ctx).unwrap();
        assert_eq!((items[0].poster.as_deref(), items[0].picture_headers.len()), (Some(as_before.as_str()), 0));
        assert!(items[0].thumbnail.as_deref().unwrap().ends_with("&X-Plex-Token=tok"));
        assert_eq!(tv.kept(HEADER_ART_KEY).map(|mark| String::from_utf8(mark).unwrap()).as_deref(), kept);
        assert!(tv.logs().iter().any(|line| line.starts_with(said)), "{:?}", tv.logs());
        assert!(!tv.logs().iter().any(|line| line.contains("=tok")), "{:?}", tv.logs());
        // A search before the server is known to take the header keeps to the address too.
        tv.answer(&search_at("nos"), FOUND_WITH_POSTER);
        let found = Plex::search("nos", 10).unwrap();
        assert!(found[0].poster.as_deref().unwrap().ends_with("&X-Plex-Token=tok") && found[0].picture_headers.is_empty());
    }

    // A server that gives pictures here to anyone says nothing of the header, so it is not relied on.
    let tv = with_one_on_deck();
    tv.answer_with("GET", POSTER, picture(200, "image/jpeg"));
    let items = Plex::refresh(&ctx).unwrap();
    assert_eq!((items[0].poster.as_deref(), items[0].picture_headers.len()), (Some(as_before.as_str()), 0));
    assert_eq!((poster_asked(&tv), tv.kept(HEADER_ART_KEY)), ((1, Vec::new()), Some(b"address abc 1.41.0".to_vec())));
    Plex::refresh(&ctx).unwrap();
    assert_eq!(poster_asked(&tv).0, 1);
    drop(tv);

    // A Lounge that sends no headers with pictures is not asked to, and neither is the server.
    let tv = with_one_on_deck();
    tv.lounge(None).answer_with("GET", POSTER, picture(200, "image/jpeg"));
    tv.keep(HEADER_ART_KEY, "header abc 1.41.0").keep(TILES_FROM_KEY, "http://plex:32400").keep(MACHINE_KEY, "abc");
    let items = Plex::refresh(&ctx).unwrap();
    assert_eq!((items[0].poster.as_deref(), items[0].picture_headers.len()), (Some(as_before.as_str()), 0));
    assert!(!tv.requests().iter().any(|r| r.url.contains("/photo/")));
    tv.answer(&search_at("nos"), FOUND_WITH_POSTER);
    assert!(Plex::search("nos", 10).unwrap()[0].picture_headers.is_empty());
    drop(tv);

    // What one server takes says nothing of another.
    let tv = with_one_on_deck();
    tv.keep(HEADER_ART_KEY, "header other 1.41.0").keep(TILES_FROM_KEY, "http://plex:32400").keep(MACHINE_KEY, "abc");
    tv.answer(&search_at("nos"), FOUND_WITH_POSTER);
    assert!(Plex::search("nos", 10).unwrap()[0].picture_headers.is_empty());
    assert_eq!(Plex::refresh(&ctx).unwrap()[0].poster.as_deref(), Some(as_before.as_str()));
}

const ON_DECK: &str = r#"{"MediaContainer": {"size": 1, "Metadata": [{
        "ratingKey": "1201", "type": "episode", "title": "Honeydew", "grandparentTitle": "The Bear", "parentIndex": 2, "index": 4,
        "duration": 1800000, "viewOffset": 900000, "lastViewedAt": 1760800000, "thumb": "/library/metadata/1201/thumb/1", "grandparentThumb": "/library/metadata/1100/thumb/1", "grandparentArt": "/library/metadata/1100/art/1"
    }]}}"#;

/// What plex.tv lists for an account: its own server, a friend's, and a player.
const RESOURCES: &str = r#"[
        {"name": "Living room TV", "product": "Plex for Android (TV)", "provides": "client,player", "accessToken": null, "owned": true, "connections": []},
        {"name": "Cabin", "product": "Plex Media Server", "provides": "server", "accessToken": "cabin-token", "owned": false, "httpsRequired": true, "connections": [
            {"protocol": "https", "address": "203.0.113.20", "port": 32400, "uri": "https://203-0-113-20.ffee0011.plex.direct:32400", "local": false, "relay": false, "IPv6": false}]},
        {"name": "Office NAS", "product": "Plex Media Server", "provides": "server", "publicAddress": "203.0.113.7", "accessToken": "nas-token", "owned": true, "httpsRequired": false, "connections": [
            {"protocol": "https", "address": "192.168.0.10", "port": 32400, "uri": "https://192-168-0-10.0123abcd.plex.direct:32400", "local": true, "relay": false, "IPv6": false},
            {"protocol": "https", "address": "203.0.113.7", "port": 32400, "uri": "https://203-0-113-7.0123abcd.plex.direct:32400", "local": false, "relay": false, "IPv6": false},
            {"protocol": "https", "address": "198.51.100.9", "port": 8443, "uri": "https://198-51-100-9.0123abcd.plex.direct:8443", "local": false, "relay": true, "IPv6": false}]}
    ]"#;

#[test]
fn a_sign_in_code_is_shown_until_it_is_entered() {
    let waiting: PinAnswer = serde_json::from_str(
        r#"{"id": 479540091, "code": "25Q4", "product": "Lounge", "trusted": false, "qr": "https://plex.tv/api/v2/pins/qr/25Q4", "clientIdentifier": "lounge-1", "location": {"code": "AU"},
                "expiresIn": 899, "createdAt": "2026-11-09T21:03:22Z", "expiresAt": "2026-11-09T21:18:22Z", "authToken": null, "newRegistration": null}"#,
    )
    .unwrap();
    assert_eq!((waiting.id, waiting.code.as_str(), waiting.expires_in, waiting.auth_token.as_deref()), (479540091, "25Q4", Some(899), None));
    let pin = Pin { id: waiting.id, code: waiting.code, expires_ms: 0 };
    assert_eq!(instruction(&pin), "Sign in: on your phone open plex.tv/link and enter 25Q4, then press Refresh now here.");
    let entered: PinAnswer = serde_json::from_str(r#"{"id": 479540091, "code": "25Q4", "authToken": "account-token"}"#).unwrap();
    assert_eq!(entered.auth_token.as_deref(), Some("account-token"));
}

#[test]
fn signed_out_it_asks_for_a_code_again_and_uses_nothing_of_the_old_account() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Plex>();
    let servers = servers_in(RESOURCES).unwrap();
    tv.set("server", "http://192.168.0.10:32400").at(1_760_900_000_000);
    // Nothing is kept before anyone has signed in, so there is nothing to sign out of.
    assert!(!tv.sign_out());
    tv.keep(ACCOUNT_KEY, "account-token").keep(SERVERS_KEY, serde_json::to_vec(&servers).unwrap()).keep(CLIENT_KEY, "lounge-1").keep(TILES_FROM_KEY, "http://192.168.0.10:32400");
    assert_eq!(Access::known().map(|access| access.token).as_deref(), Some("nas-token"));

    assert!(tv.sign_out());
    assert_eq!((tv.kept(ACCOUNT_KEY), tv.kept(SERVERS_KEY)), (None, None));
    // A search and a mark find no sign-in and ask no server.
    assert!(Plex::search("alien", 10).unwrap().is_empty());
    assert!(Plex::told(&[Told { what: Deed::Watched, item: "resume:/library/metadata/1".into() }]).is_err());
    assert!(tv.requests().is_empty());
    // The refresh asks plex.tv for a code under the name this TV already had.
    tv.answer_with("POST", "https://plex.tv/api/v2/pins", sdk::HttpResponse { status: 201, body: r#"{"id": 7, "code": "9XKP", "expiresIn": 900}"#.into(), ..Default::default() });
    let said = Plex::refresh(&tv.context()).unwrap_err();
    assert!(said.contains("plex.tv/link") && said.contains("9XKP"), "{said}");
    let asked = tv.requests();
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].headers.get("X-Plex-Client-Identifier").map(String::as_str), asked[0].headers.get("X-Plex-Token")), (Some("lounge-1"), None));
    assert!(tv.kept(PIN_KEY).is_some());
}

#[test]
fn the_account_s_servers_say_which_address_to_enter() {
    let servers = servers_in(RESOURCES).unwrap();
    // The account's own server first; the player is no server.
    assert_eq!(servers.iter().map(|s| (s.name.as_str(), s.owned)).collect::<Vec<_>>(), [("Office NAS", true), ("Cabin", false)]);
    assert_eq!(servers[0].connections.len(), 3);
    // At home the plain address is short enough to type; a server that insists on HTTPS, or
    // one elsewhere, is entered by its plex.direct name.
    assert_eq!(address_to_enter(&servers[0]).as_deref(), Some("http://192.168.0.10:32400"));
    assert_eq!(address_to_enter(&servers[1]).as_deref(), Some("https://203-0-113-20.ffee0011.plex.direct:32400"));
    let strict = Found { https_required: true, ..servers[0].clone() };
    assert_eq!(address_to_enter(&strict).as_deref(), Some("https://192-168-0-10.0123abcd.plex.direct:32400"));
    assert_eq!(
        where_servers_are(&servers),
        "Signed in to Plex. Now enter your server's address in the plugin's settings: Office NAS is at http://192.168.0.10:32400, Cabin is at https://203-0-113-20.ffee0011.plex.direct:32400."
    );
    assert!(where_servers_are(&[]).starts_with("Signed in to Plex, but this account has no server."));
    // Older answers give flags and ports as text.
    let texty = servers_in(r#"[{"name": "Den", "provides": "server", "accessToken": "t", "owned": "1", "connections": [{"address": "10.0.0.2", "port": "32400", "uri": "", "local": "1", "relay": "0"}]}]"#).unwrap();
    assert_eq!((texty[0].owned, texty[0].connections[0].port, texty[0].connections[0].local, texty[0].connections[0].relay), (true, 32400, true, false));
    assert!(servers_in("{}").is_err());
}

#[test]
fn a_server_s_token_only_goes_where_plex_says_that_server_is() {
    let servers = servers_in(RESOURCES).unwrap();
    assert_eq!(token_for(&servers, "http://192.168.0.10:32400").as_deref(), Some("nas-token"));
    assert_eq!(token_for(&servers, "https://192-168-0-10.0123ABCD.plex.direct:32400").as_deref(), Some("nas-token"));
    assert_eq!(token_for(&servers, "https://203-0-113-20.ffee0011.plex.direct:32400").as_deref(), Some("cabin-token"));
    // Another address or port gets nothing, and neither does a relay by its bare address.
    assert_eq!(token_for(&servers, "http://192.168.0.11:32400"), None);
    assert_eq!(token_for(&servers, "http://192.168.0.10:8080"), None);
    assert_eq!(token_for(&servers, "http://192.168.0.10"), None);
    assert_eq!(token_for(&servers, "https://192-168-0-10.0123abcd.plex.direct:8080"), None);
    assert_eq!(token_for(&servers, "http://198.51.100.9:8443"), None);
    // Someone else's server is known by its public address or its name, never by an address
    // on their home network, which this home has too.
    assert_eq!(token_for(&servers, "http://203.0.113.20:32400").as_deref(), Some("cabin-token"));
    let friend = Found { name: "Friend".into(), token: "friend-token".into(), owned: false, https_required: false, connections: vec![Connection { address: "192.168.1.10".into(), port: 32400, uri: "https://192-168-1-10.aa11.plex.direct:32400".into(), local: true, relay: false }] };
    assert_eq!(token_for(std::slice::from_ref(&friend), "http://192.168.1.10:32400"), None);
    assert_eq!(token_for(std::slice::from_ref(&friend), "https://192-168-1-10.aa11.plex.direct:32400").as_deref(), Some("friend-token"));
    assert_eq!(address_to_enter(&friend), None);
    assert_eq!((port_of("http://[fd00::5]/x"), port_of("https://[fd00::5]:32400"), port_of("https://plex.example"), port_of("plex.example")), (Some(80), Some(32400), Some(443), None));
    assert_eq!(token_for(&servers, "https://198-51-100-9.0123abcd.plex.direct:8443").as_deref(), Some("nas-token"));
    let said = unknown_address(&servers, "http://192.168.0.11:32400");
    assert!(said.starts_with("Plex knows no server of yours at 192.168.0.11:32400."), "{said}");
    assert!(said.ends_with("Office NAS is at http://192.168.0.10:32400, Cabin is at https://203-0-113-20.ffee0011.plex.direct:32400."), "{said}");
}

#[test]
fn the_plugin_can_be_turned_on_with_nothing_filled_in() {
    let m = <Plex as sdk::Plugin>::manifest();
    assert!(m.validate().is_ok());
    assert!(m.settings.iter().all(|s| !s.required));
    assert_eq!(m.fetch_hosts, ["$server", "plex.tv"]);
    assert_eq!(m.for_apps, [APP_PACKAGE]);
}

#[test]
fn a_show_s_new_episodes_share_one_tile() {
    use sdk::Plugin;
    let episode = |key: u32, show: (u32, &str), season: (u32, u32), number: u32, at: i64, seen: u32| {
        format!(
            r#"{{"ratingKey": "{key}", "type": "episode", "title": "Episode {number}", "grandparentTitle": "{}", "grandparentRatingKey": "{}", "parentTitle": "Season {}", "parentRatingKey": "{}",
                    "parentIndex": {}, "index": {number}, "addedAt": {at}, "viewCount": {seen}, "thumb": "/e{key}", "parentThumb": "/s{}", "grandparentThumb": "/g{}", "grandparentArt": "/a{}"}}"#,
            show.1, show.0, season.1, season.0, season.1, season.0, show.0, show.0
        )
    };
    let (arcane, bear, shogun) = ((100, "Arcane"), (200, "The Bear"), (300, "Shogun"));
    let listed = [
        episode(105, arcane, (120, 2), 5, 1_760_850_000, 0),
        episode(104, arcane, (120, 2), 4, 1_760_850_000, 0),
        episode(301, shogun, (310, 1), 1, 1_760_840_000, 0),
        episode(103, arcane, (120, 2), 3, 1_760_830_000, 0),
        episode(202, bear, (220, 2), 1, 1_760_820_000, 0),
        episode(201, bear, (210, 1), 8, 1_760_810_000, 1),
        r#"{"ratingKey": "410", "type": "season", "title": "Season 4", "parentTitle": "Slow Horses", "addedAt": 1760800000, "thumb": "/s410"}"#.to_string(),
    ];
    let tv = with_token();
    tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
    tv.answer("http://plex:32400/library/onDeck", r#"{"MediaContainer": {}}"#);
    tv.answer("http://plex:32400/library/sections", r#"{"MediaContainer": {"Directory": [{"key": "2", "title": "TV Shows", "type": "show"}]}}"#);
    // A library of shows is asked for more, since several of its answers become one tile.
    tv.answer(
        &format!("http://plex:32400/library/sections/2/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={RECENT_EPISODES}"),
        &format!(r#"{{"MediaContainer": {{"Metadata": [{}]}}}}"#, listed.join(",")),
    );
    let items = Plex::refresh(&RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() }).unwrap();
    let shown: Vec<(&str, &str, Option<&str>, bool)> = items.iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref(), i.is_new)).collect();
    // A season is given by its number, for Lounge to word, and one the server gives without a number by its name.
    assert_eq!(items.iter().map(|i| (i.season.as_deref(), i.episode.as_deref())).collect::<Vec<_>>(), [(Some("2"), None), (Some("1"), Some("1")), (None, None), (None, None)]);
    assert_eq!(
        shown,
        [
            // Three episodes of one season are that season, where the newest of them stood.
            ("recent:120", "Arcane", None, true),
            // One episode alone is itself.
            ("recent:301", "Shogun", Some("Episode 1"), true),
            // Episodes of two seasons are the show, and one of them watched takes the badge away.
            ("recent:200", "The Bear", None, false),
            ("recent:410", "Slow Horses", Some("Season 4"), true),
        ]
    );
    // The season's tile carries its poster and opens its show's page, as the show's tile does. An episode opens its own.
    let opens: Vec<&str> = items.iter().filter_map(|i| i.action.view.as_deref()).collect();
    assert_eq!(
        opens,
        [
            "plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F100",
            "plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F301",
            "plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F200",
            // A season that names no show is all there is to ask for.
            "plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F410",
        ]
    );
    assert!(items[0].poster.as_deref().is_some_and(|p| p.contains("%2Fs120")), "{:?}", items[0].poster);
    assert_eq!(items[0].added_ms, Some(1_760_850_000_000));
    assert!(items[2].poster.as_deref().is_some_and(|p| p.contains("%2Fg200")));
}

#[test]
fn episodes_that_name_no_show_to_open_leave_the_newest() {
    let c: Container = serde_json::from_str(
        r#"{"MediaContainer": {"Metadata": [
            {"ratingKey": "2", "type": "episode", "title": "Two", "grandparentTitle": "Patience", "addedAt": 1760000100},
            {"ratingKey": "1", "type": "episode", "title": "One", "grandparentTitle": "Patience", "addedAt": 1760000000},
            {"ratingKey": "9", "type": "movie", "title": "Charade"}
        ]}}"#,
    )
    .unwrap();
    let kept: Vec<String> = gathered(c.media_container.metadata).into_iter().map(|m| m.rating_key).collect();
    assert_eq!(kept, ["2", "9"]);
}

#[test]
fn recently_added_comes_from_the_movie_and_tv_libraries_named() {
    let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Directory": [
            {"key": "1", "title": "Films", "type": "movie"},
            {"key": "2", "title": "Music", "type": "artist"},
            {"key": "3", "title": "TV Shows", "type": "show"},
            {"key": "4", "title": "Photos", "type": "photo"}
        ]}}"#)
    .unwrap();
    let keys = |wanted: &[&str]| -> Vec<String> {
        let wanted: Vec<String> = wanted.iter().map(|w| w.to_string()).collect();
        video_sections(&c.media_container.directory, &wanted).iter().map(|s| s.key.clone()).collect()
    };
    assert_eq!(keys(&[]), vec!["1", "3"]);
    assert_eq!(keys(&["tv shows"]), vec!["3"]);
    assert!(keys(&["Music"]).is_empty());
}

#[test]
fn undated_next_episodes_keep_their_place_on_deck() {
    let mut deck: Vec<Item> = [None, Some(900), None, None, Some(500), None].into_iter().map(|t| Item { last_used_ms: t, ..Default::default() }).collect();
    date_in_order(&mut deck);
    assert_eq!(deck.iter().map(|i| i.last_used_ms).collect::<Vec<_>>(), [Some(901), Some(900), Some(899), Some(898), Some(500), Some(499)]);
    let mut none = vec![Item::default()];
    date_in_order(&mut none);
    assert_eq!(none[0].last_used_ms, None);
}

#[test]
fn on_deck_becomes_a_resume_point() {
    let c: Container = serde_json::from_str(ON_DECK).unwrap();
    let item = server().resume_item(&c.media_container.metadata[0]);
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!(item.title, "The Bear");
    assert_eq!(item.subtitle.as_deref(), Some("Honeydew"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("2"), Some("4")));
    assert_eq!(item.progress, Some(0.5));
    assert_eq!(item.last_used_ms, Some(1760800000000));
    assert_eq!(item.poster.as_deref(), Some(POSTER));
    assert!(item.thumbnail.unwrap().contains("width=1280"));
    assert_eq!(item.action.view.as_deref(), Some("plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F1201"));
    assert_eq!(item.action.fallback_launch.as_deref(), Some(APP_PACKAGE));
}

#[test]
fn recently_added_handles_every_type() {
    let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Metadata": [
            {"ratingKey": "1", "type": "movie", "title": "Charade", "year": 1963, "thumb": "/t1", "art": "/a1", "addedAt": 1760000000, "duration": 6780000,
             "summary": "A widow is chased through Paris.", "Genre": [{"tag": "Comedy"}, {"tag": "Mystery"}]},
            {"ratingKey": "2", "type": "season", "title": "Season 2", "parentTitle": "The Bear", "parentRatingKey": "20", "thumb": "/t2", "parentThumb": "/pt2"},
            {"ratingKey": "3", "type": "artist", "title": "Someone"}
        ]}}"#).unwrap();
    let s = server();
    let items: Vec<Item> = c.media_container.metadata.iter().filter_map(|m| s.recent_item(m)).collect();
    assert_eq!(items.len(), 2);
    assert_eq!((items[0].title.as_str(), items[0].subtitle.as_deref()), ("Charade", Some("1963")));
    assert_eq!(items[0].added_ms, Some(1760000000000));
    // What no tile draws goes with it, for questions about it.
    assert_eq!((items[0].year, items[0].duration_ms, items[0].summary.as_deref()), (Some(1963), Some(6_780_000), Some("A widow is chased through Paris.")));
    assert_eq!(items[0].genres, ["Comedy", "Mystery"]);
    assert_eq!((items[1].year, items[1].genres.len(), items[1].summary.as_deref()), (None, 0, None));
    // The line under a title being watched has the same room in any letters.
    assert_eq!(first_sentence("A widow is chased. Through Paris."), "A widow is chased.");
    assert_eq!(first_sentence(&"a".repeat(200)), "a".repeat(160));
    assert_eq!(first_sentence(&"ж".repeat(200)), "ж".repeat(160));
    assert_eq!(first_sentence("她被人追赶。整个巴黎都在找她。"), "她被人追赶。");
    assert_eq!((items[1].title.as_str(), items[1].subtitle.as_deref()), ("The Bear", Some("Season 2")));
    assert!(items[1].poster.is_some());
    assert_eq!(items[0].action.view.as_deref(), Some("plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F1"));
    assert_eq!(items[1].action.view.as_deref(), Some("plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F20"));
}

#[test]
fn a_new_season_with_episodes_watched_loses_its_new_badge() {
    let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Metadata": [
            {"ratingKey": "2", "type": "season", "title": "Season 2", "parentTitle": "The Bear", "addedAt": 1760000000, "leafCount": 10, "viewedLeafCount": 10},
            {"ratingKey": "5", "type": "season", "title": "Season 1", "parentTitle": "Shogun", "addedAt": 1760000000, "leafCount": 10, "viewedLeafCount": 0},
            {"ratingKey": "1", "type": "movie", "title": "Charade", "addedAt": 1760000000, "viewCount": 1},
            {"ratingKey": "6", "type": "movie", "title": "Nosferatu", "addedAt": 1760000000}
        ]}}"#).unwrap();
    let now = 1_760_000_000_000 + 86_400_000;
    let new: Vec<bool> = c.media_container.metadata.iter().map(|m| m.is_new(now)).collect();
    assert_eq!(new, [false, true, false, true]);
    assert!(!c.media_container.metadata[3].is_new(now + 7 * 86_400_000));
}

#[test]
fn the_name_comes_from_the_root_not_identity() {
    let root = r#"{"MediaContainer": {"size": 25, "allowSync": true, "friendlyName": "Den", "machineIdentifier": "abc123", "version": "1.41.0", "Directory": [{"key": "library", "title": "library"}]}}"#;
    assert_eq!(identity(root).unwrap(), ("abc123".to_string(), "Den".to_string(), "1.41.0".to_string()));
    let identity_only = r#"{"MediaContainer": {"size": 0, "claimed": true, "machineIdentifier": "abc123", "version": "1.41.0"}}"#;
    assert_eq!(identity(identity_only).unwrap().1, "Plex");
    assert!(identity("<html>").is_err());
}

#[test]
fn hubs_search_flattens_the_useful_hubs() {
    let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Hub": [
            {"type": "movie", "Metadata": [{"ratingKey": "9", "type": "movie", "title": "Nosferatu", "year": 1922}]},
            {"type": "actor", "Metadata": [{"ratingKey": "10", "type": "person", "title": "Max"}]}
        ]}}"#).unwrap();
    let s = server();
    let found: Vec<Item> = c.media_container.hub.iter().filter(|h| matches!(h.kind.as_str(), "movie" | "show" | "episode")).flat_map(|h| h.metadata.iter().filter_map(|m| s.recent_item(m))).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "Nosferatu");
}

#[test]
fn library_names_are_set_apart_by_a_comma_in_either_width() {
    let tv = with_token();
    tv.set("libraries", "Films, TV Shows");
    assert_eq!(libraries_setting(), ["Films", "TV Shows"]);
    tv.set("libraries", "电影，电视剧、动画");
    assert_eq!(libraries_setting(), ["电影", "电视剧", "动画"]);
}
