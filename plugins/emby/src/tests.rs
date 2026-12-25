use super::*;
use lounge_mediabrowser::{auth_header, not_started, ItemsResponse, LIBRARIES_KEY, NEXT_LIBRARY_KEY};

#[test]
fn a_missing_address_says_where_to_add_it() {
    assert_eq!(<Emby as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
}

/// A TV that signed in to `http://emby:8096` before and kept token `kept` for user `u`.
fn signed_in_before() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Emby>();
    tv.set("server", "http://emby:8096").set("username", "ann").set("password", "pw");
    tv.keep("session_for", "http://emby:8096\nann").keep("token", "kept").keep("user_id", "u");
    tv
}

fn signed_in_anew(tv: &sdk::testing::Host) -> bool {
    tv.requests().iter().any(|r| r.url.ends_with("/AuthenticateByName"))
}

fn word(what: Deed, item: &str) -> Told {
    Told { what, item: item.into() }
}

fn played(status: u16) -> sdk::HttpResponse {
    sdk::HttpResponse { status, body: if status == 200 { r#"{"Played":true}"#.into() } else { String::new() }, ..Default::default() }
}

const LATEST: &str = "http://emby:8096/emby/Users/u/Items/Latest?Limit=20&IncludeItemTypes=Movie,Series&Fields=Overview,Genres,DateCreated,DateLastMediaAdded&EnableImageTypes=Primary,Backdrop";

/// The answers to a refresh with nothing in it but `resume` and `next_up`, all but the
/// libraries and what is new in them.
fn server_holds(tv: &sdk::testing::Host, resume: &str, next_up: &str) {
    let user = "http://emby:8096/emby/Users/u";
    tv.answer(user, "{}");
    tv.answer(&format!("{user}/Items/Resume?Limit=24&Recursive=true&MediaTypes=Video&Fields=Overview,Genres,ParentId,SeriesInfo,RunTimeTicks&EnableImageTypes=Primary,Backdrop,Thumb&EnableTotalRecordCount=false"), resume);
    tv.answer("http://emby:8096/emby/Shows/NextUp?UserId=u&Limit=24&EnableResumable=false&EnableImageTypes=Primary,Backdrop,Thumb&EnableTotalRecordCount=false", next_up);
    tv.answer(&format!("{user}/Items?Recursive=true&IncludeItemTypes=Episode&IsPlayed=true&SortBy=DatePlayed&SortOrder=Descending&Limit=200&EnableImages=false&EnableTotalRecordCount=false"), r#"{"Items":[]}"#);
    tv.answer(&format!("{user}/Items?Recursive=true&IsFavorite=true&IncludeItemTypes=Movie,Series&SortBy=SortName&Limit=60&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop"), r#"{"Items":[]}"#);
}

#[test]
fn a_mark_is_passed_on_as_played_and_the_next_refresh_brings_what_follows() {
    let tv = signed_in_before();
    tv.keep("device_id", "tv-1");
    let part_watched = r#"{"Items":[{"Id":"e1","Name":"One","Type":"Episode","SeriesName":"Show A","SeriesId":"sa","ParentIndexNumber":1,"IndexNumber":1,"UserData":{"PlaybackPositionTicks":9000000000}}]}"#;
    server_holds(&tv, part_watched, r#"{"Items":[{"Id":"f2","Name":"Two","Type":"Episode","SeriesName":"Show F","SeriesId":"sf"}]}"#);
    views(&tv, "");
    tv.answer(LATEST, "[]");
    let shown: Vec<String> = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap().into_iter().map(|item| item.id).collect();
    assert_eq!(shown, ["resume:e1", "next:f2"]);

    // Each mark is one request that carries the sign-in. A hide, a mark taken off and an
    // item that is not a thing to continue ask nothing.
    let before = tv.requests().len();
    tv.answer_with("POST", "http://emby:8096/emby/Users/u/PlayedItems/e1", played(200));
    tv.answer_with("POST", "http://emby:8096/emby/Users/u/PlayedItems/f2", played(200));
    let told = [word(Deed::Hidden, "resume:x1"), word(Deed::Watched, "resume:e1"), word(Deed::Unwatched, "resume:x2"), word(Deed::Watched, "latest:m3"), word(Deed::Shown, "fav:m4"), word(Deed::Watched, "next:f2")];
    assert_eq!(<Emby as sdk::Plugin>::told(&told), Ok(()));
    let sent = &tv.requests()[before..];
    assert_eq!(sent.iter().map(|r| (r.method.as_str(), r.url.as_str())).collect::<Vec<_>>(), [
        ("POST", "http://emby:8096/emby/Users/u/PlayedItems/e1"),
        ("POST", "http://emby:8096/emby/Users/u/PlayedItems/f2"),
    ]);
    for r in sent {
        assert_eq!(r.headers.get("X-Emby-Authorization").map(String::as_str), Some(format!("{}, Token=\"kept\"", auth_header("tv-1")).as_str()));
        assert_eq!(r.body, None);
    }
    assert!(tv.logs().iter().any(|line| line == "info: marked 2 of 2 as played at http://emby:8096"), "{:?}", tv.logs());

    // The server now has the episode after the one marked up next.
    drop(tv);
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[{"Id":"e2","Name":"Two","Type":"Episode","SeriesName":"Show A","SeriesId":"sa","ParentIndexNumber":1,"IndexNumber":2}]}"#);
    views(&tv, "");
    tv.answer(LATEST, "[]");
    let shown: Vec<String> = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap().into_iter().map(|item| item.id).collect();
    assert_eq!(shown, ["next:e2"]);
}

#[test]
fn a_mark_that_cannot_be_passed_on_says_why_and_leaves_the_sign_in_alone() {
    // With nothing to pass on, nothing is asked and no sign-in is needed.
    let tv = sdk::testing::Host::of::<Emby>();
    assert_eq!(<Emby as sdk::Plugin>::told(&[word(Deed::Hidden, "resume:e1"), word(Deed::Watched, "latest:m1")]), Ok(()));
    // With no sign-in kept for this server and user, none is made from here.
    tv.set("server", "http://emby:8096").set("username", "ann").set("password", "pw");
    assert!(<Emby as sdk::Plugin>::told(&[word(Deed::Watched, "resume:e1")]).unwrap_err().contains("no sign-in in use"));
    tv.keep("session_for", "http://emby:8096\nbob").keep("token", "kept").keep("user_id", "u").keep("device_id", "tv-1");
    assert!(<Emby as sdk::Plugin>::told(&[word(Deed::Watched, "resume:e1")]).unwrap_err().contains("no sign-in in use"));
    assert!(tv.requests().is_empty());
    drop(tv);

    // A refusal and a server out of reach are errors for the log. Every mark is tried, and
    // the kept sign-in is left as it was for the refresh.
    let tv = signed_in_before();
    tv.keep("device_id", "tv-1");
    tv.answer_with("POST", "http://emby:8096/emby/Users/u/PlayedItems/e1", played(401));
    tv.fail("POST", "http://emby:8096/emby/Users/u/PlayedItems/e2", "connection refused");
    tv.answer_with("POST", "http://emby:8096/emby/Users/u/PlayedItems/e3", played(200));
    let said = <Emby as sdk::Plugin>::told(&[word(Deed::Watched, "resume:e1"), word(Deed::Watched, "resume:e2"), word(Deed::Watched, "next:e3")]).unwrap_err();
    assert_eq!(said, "Emby did not mark everything as played: HTTP 401 for e1; e2 not sent: connection refused");
    assert!(!said.contains("kept"));
    assert_eq!(tv.requests().len(), 3);
    assert_eq!((tv.kept("token"), tv.kept("user_id")), (Some(b"kept".to_vec()), Some(b"u".to_vec())));
    assert!(!signed_in_anew(&tv));
}

fn views(tv: &sdk::testing::Host, libraries: &str) {
    tv.answer("http://emby:8096/emby/Users/u/Views?IncludeExternalContent=false", &format!(r#"{{"Items":[{libraries}]}}"#));
}

fn latest_asked(tv: &sdk::testing::Host) -> Vec<String> {
    tv.requests().into_iter().filter(|r| r.url.starts_with(LATEST)).map(|r| r.url[LATEST.len()..].to_string()).collect()
}

#[test]
fn each_library_of_films_or_shows_has_a_row_of_its_own() {
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    views(&tv, r#"{"Id":"lf","Name":"Films","CollectionType":"movies"},{"Id":"lm","Name":"Music","CollectionType":"music"},{"Id":"lk","Name":"Kids' shows","CollectionType":"tvshows"}"#);
    tv.answer(&format!("{LATEST}&ParentId=lf"), r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie","ImageTags":{"Primary":"x"},"DateCreated":"2026-10-18T00:00:00Z"}]"#);
    tv.answer(&format!("{LATEST}&ParentId=lk"), r#"[{"Id":"s1","Name":"Bluey","Type":"Series"}]"#);
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext { now_ms: parse_iso8601("2026-10-20T00:00:00Z").unwrap(), ..Default::default() }).unwrap();
    let rows: Vec<(&str, &str, Option<RowStyle>)> = shown.iter().filter(|it| it.kind == ItemKind::Row).map(|it| (it.id.as_str(), it.title.as_str(), it.row_style)).collect();
    assert_eq!(rows, [("library:lf", "Recently added in Films on Emby", Some(RowStyle::Poster)), ("library:lk", "Recently added in Kids' shows on Emby", Some(RowStyle::Poster))]);
    let placed: Vec<(&str, Option<&str>)> = shown.iter().filter(|it| it.kind == ItemKind::Program).map(|it| (it.id.as_str(), it.row.as_deref())).collect();
    assert_eq!(placed, [("latest:m1", Some("library:lf")), ("latest:s1", Some("library:lk"))]);
    let film = shown.iter().find(|it| it.id == "latest:m1").unwrap();
    assert!(film.is_new);
    assert_eq!(film.sent_with_pictures().get("X-Emby-Token").map(String::as_str), Some("kept"));
    // One call for each library, and none across all of them.
    assert_eq!(latest_asked(&tv), ["&ParentId=lf", "&ParentId=lk"]);
}

#[test]
fn with_one_library_recent_additions_stay_in_one_row() {
    for libraries in [r#"{"Id":"lf","Name":"Films","CollectionType":"movies"},{"Id":"lm","Name":"Music","CollectionType":"music"}"#, ""] {
        let tv = signed_in_before();
        server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
        views(&tv, libraries);
        tv.answer(LATEST, r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
        let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
        assert_eq!(shown.iter().map(|it| (it.id.as_str(), it.row.as_deref())).collect::<Vec<_>>(), [("latest:m1", Some("recent"))]);
        assert_eq!(latest_asked(&tv), [""]);
    }
}

#[test]
fn more_libraries_than_rows_left_show_the_first_and_say_so() {
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    let many: Vec<String> = (1..=20).map(|n| format!(r#"{{"Id":"l{n}","Name":"Shelf {n}","CollectionType":"movies"}}"#)).collect();
    views(&tv, &many.join(","));
    for n in 1..=20 {
        tv.answer(&format!("{LATEST}&ParentId=l{n}"), "[]");
    }
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    let rows: Vec<&str> = shown.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect();
    assert_eq!(rows.len(), 8);
    assert_eq!((rows[0], rows[7]), ("library:l1", "library:l8"));
    assert_eq!(latest_asked(&tv).len(), 8);
    assert!(tv.logs().iter().any(|line| line == "info: 20 libraries of films and shows; rows are made for the first 8"), "{:?}", tv.logs());
}

#[test]
fn a_long_library_name_is_shortened_to_keep_its_heading_whole() {
    assert_eq!(library_title(" Films "), "Recently added in Films on Emby");
    assert_eq!(library_title("Twenty characters!!!"), "Recently added in Twenty characters!!! on Emby");
    let long = "Documentaries about the sea and its creatures";
    assert_eq!(library_title(long), "Recently added in Documentaries about… on Emby");
    let tags: Vec<&str> = <Emby as sdk::Plugin>::locales().iter().map(|(tag, _)| *tag).collect();
    assert_eq!(tags.len(), 14);
    for tag in tags {
        let title = sdk::words::in_language(tag, &[<Emby as sdk::Plugin>::locales()], || library_title(long));
        assert!(title.chars().count() <= 60, "{tag}: {title}");
        assert!(title.contains("Documentaries about…") && title.trim_end_matches(')').ends_with("Emby") && !title.starts_with("Recently"), "{tag}: {title}");
    }
}

#[test]
fn a_mixed_library_gets_a_row_and_a_library_of_other_things_none() {
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    views(
        &tv,
        r#"{"Id":"lx","Name":"Everything","Type":"CollectionFolder"},{"Id":"lmx","Name":"Mixed","Type":"CollectionFolder","CollectionType":"mixed"},
               {"Id":"lch","Name":"A channel","Type":"Channel"},{"Id":"lm","Name":"Music","Type":"CollectionFolder","CollectionType":"music"},
               {"Id":"lb","Name":"Books","Type":"CollectionFolder","CollectionType":"books"},{"Id":"lf","Name":"Films","Type":"CollectionFolder","CollectionType":"movies"}"#,
    );
    tv.answer(&format!("{LATEST}&ParentId=lx"), r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
    tv.answer(&format!("{LATEST}&ParentId=lmx"), "[]").answer(&format!("{LATEST}&ParentId=lf"), "[]");
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    let rows: Vec<&str> = shown.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect();
    assert_eq!(rows, ["library:lx", "library:lmx", "library:lf"]);
    assert_eq!(latest_asked(&tv), ["&ParentId=lx", "&ParentId=lmx", "&ParentId=lf"]);
}

#[test]
fn a_library_that_fails_loses_its_row_and_nothing_else() {
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[{"Id":"e1","Name":"One","Type":"Episode","SeriesId":"sa","UserData":{"PlaybackPositionTicks":9000000000}}]}"#, r#"{"Items":[]}"#);
    views(&tv, r#"{"Id":"lf","Name":"Films","CollectionType":"movies"},{"Id":"lbad","Name":"Broken","CollectionType":"movies"},{"Id":"lk","Name":"Shows","CollectionType":"tvshows"}"#);
    tv.answer(&format!("{LATEST}&ParentId=lf"), r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
    tv.answer_with("GET", &format!("{LATEST}&ParentId=lbad"), sdk::HttpResponse { status: 500, ..Default::default() });
    tv.answer(&format!("{LATEST}&ParentId=lk"), r#"[{"Id":"s1","Name":"Bluey","Type":"Series"}]"#);
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    let ids: Vec<&str> = shown.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, ["resume:e1", "library:lf", "latest:m1", "library:lk", "latest:s1"]);
    assert!(tv.logs().iter().any(|line| line == "warn: no row for library lbad: its newest could not be read"), "{:?}", tv.logs());
}

#[test]
fn a_server_that_will_not_list_the_libraries_gets_the_one_row() {
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    tv.answer_with("GET", "http://emby:8096/emby/Users/u/Views?IncludeExternalContent=false", sdk::HttpResponse { status: 500, ..Default::default() });
    tv.answer(LATEST, r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(shown.iter().map(|it| (it.id.as_str(), it.row.as_deref())).collect::<Vec<_>>(), [("latest:m1", Some("recent"))]);
    assert_eq!(latest_asked(&tv), [""]);
}

const SPENT: &str = "fetch budget for this call is used up";
const VIEWS: &str = "http://emby:8096/emby/Users/u/Views?IncludeExternalContent=false";
const FAVOURITES: &str = "http://emby:8096/emby/Users/u/Items?Recursive=true&IsFavorite=true&IncludeItemTypes=Movie,Series&SortBy=SortName&Limit=60&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop";

fn rows_of(items: &[Item]) -> Vec<&str> {
    items.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect()
}

#[test]
fn when_the_fetches_run_out_the_libraries_wait_and_the_refresh_goes_on() {
    let shelves: Vec<String> = (1..=4).map(|n| format!(r#"{{"Id":"l{n}","Name":"Shelf {n}","CollectionType":"movies"}}"#)).collect();
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[{"Id":"e1","Name":"One","Type":"Episode","SeriesId":"sa","UserData":{"PlaybackPositionTicks":9000000000}}]}"#, r#"{"Items":[]}"#);
    views(&tv, &shelves.join(","));
    tv.answer(&format!("{LATEST}&ParentId=l1"), r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
    for n in 2..=4 {
        tv.fail("GET", &format!("{LATEST}&ParentId=l{n}"), SPENT);
    }
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(shown.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["resume:e1", "library:l1", "latest:m1"]);
    // Favourites are asked for before any library, and no library after the fetches ran out.
    let urls: Vec<String> = tv.requests().into_iter().map(|r| r.url).collect();
    let favourites = urls.iter().position(|url| url == FAVOURITES).unwrap();
    assert!(urls.iter().position(|url| url.starts_with(LATEST)).unwrap() > favourites);
    assert_eq!(latest_asked(&tv), ["&ParentId=l1", "&ParentId=l2"]);
    assert!(tv.logs().iter().any(|line| line == "info: the refresh's fetches ran out with 3 of 4 libraries unread; the next refresh reads them first"), "{:?}", tv.logs());
    assert_eq!(tv.kept(NEXT_LIBRARY_KEY).as_deref(), Some(&b"l2"[..]));
    drop(tv);

    // The next refresh reads those first, and the rows keep the server's order.
    let tv = signed_in_before();
    tv.keep(NEXT_LIBRARY_KEY, "l2");
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    views(&tv, &shelves.join(","));
    for n in 1..=4 {
        tv.answer(&format!("{LATEST}&ParentId=l{n}"), "[]");
    }
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(latest_asked(&tv), ["&ParentId=l2", "&ParentId=l3", "&ParentId=l4", "&ParentId=l1"]);
    assert_eq!(rows_of(&shown), ["library:l1", "library:l2", "library:l3", "library:l4"]);
    assert_eq!(tv.kept(NEXT_LIBRARY_KEY), None);
}

#[test]
fn a_list_of_libraries_that_fails_once_keeps_the_rows() {
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    views(&tv, r#"{"Id":"lf","Name":"Films","CollectionType":"movies"},{"Id":"ls","Name":"Shows","CollectionType":"tvshows"}"#);
    tv.answer_with("GET", VIEWS, sdk::HttpResponse { status: 500, ..Default::default() });
    tv.answer(&format!("{LATEST}&ParentId=lf"), "[]").answer(&format!("{LATEST}&ParentId=ls"), "[]");
    assert_eq!(rows_of(&<Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap()), ["library:lf", "library:ls"]);
    assert_eq!(rows_of(&<Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap()), ["library:lf", "library:ls"]);
    assert!(tv.logs().iter().any(|line| line == "info: the libraries could not be listed; the 2 listed before stand in"), "{:?}", tv.logs());
    let kept = tv.kept(LIBRARIES_KEY).unwrap();
    drop(tv);

    // A list kept for another server is not this one's.
    let tv = signed_in_before();
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    tv.keep(LIBRARIES_KEY, String::from_utf8(kept).unwrap().replace("http://emby:8096", "http://other:8096"));
    tv.answer_with("GET", VIEWS, sdk::HttpResponse { status: 500, ..Default::default() });
    tv.answer(LATEST, "[]");
    <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(latest_asked(&tv), [""]);
}

#[test]
fn a_library_left_out_of_the_newest_on_the_server_gets_no_row() {
    let tv = signed_in_before();
    tv.answer("http://emby:8096/emby/Users/u", r#"{"Id":"u","Configuration":{"LatestItemsExcludes":["lk"]}}"#);
    server_holds(&tv, r#"{"Items":[]}"#, r#"{"Items":[]}"#);
    views(&tv, r#"{"Id":"lf","Name":"Films","CollectionType":"movies"},{"Id":"lk","Name":"Kids","CollectionType":"movies"},{"Id":"ls","Name":"Shows","CollectionType":"tvshows"}"#);
    tv.answer(&format!("{LATEST}&ParentId=lf"), "[]").answer(&format!("{LATEST}&ParentId=ls"), "[]");
    let shown = <Emby as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(shown.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect::<Vec<_>>(), ["library:lf", "library:ls"]);
    assert_eq!(latest_asked(&tv), ["&ParentId=lf", "&ParentId=ls"]);

    // A fresh sign-in brings the same setting with the user.
    drop(tv);
    let tv = signed_in_before();
    tv.answer_with("GET", "http://emby:8096/emby/Users/u", sdk::HttpResponse { status: 401, ..Default::default() });
    tv.answer_with("POST", "http://emby:8096/emby/Users/AuthenticateByName", sdk::HttpResponse { status: 200, body: r#"{"AccessToken":"fresh","User":{"Id":"u","Configuration":{"LatestItemsExcludes":["lk"]}}}"#.into(), ..Default::default() });
    assert_eq!(Session::connect().unwrap().latest_excludes, ["lk"]);
}

#[test]
fn spaces_typed_around_the_username_are_left_out() {
    // An older Lounge kept the username as it was typed.
    let tv = sdk::testing::Host::of::<Emby>();
    tv.set("server", "http://emby:8096").set_as_typed("username", " ann ").set("password", "pw");
    tv.answer_with("POST", "http://emby:8096/emby/Users/AuthenticateByName", sdk::HttpResponse { status: 200, body: r#"{"AccessToken":"fresh","User":{"Id":"u"}}"#.into(), ..Default::default() });
    assert_eq!(Session::connect().unwrap().token, "fresh");
    let sent: serde_json::Value = serde_json::from_str(tv.requests()[0].body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["Username"], "ann");
    assert_eq!(tv.kept("session_for").as_deref(), Some(b"http://emby:8096\nann".as_slice()));
    assert_eq!(Session::kept().unwrap().token, "fresh");
    drop(tv);

    // A sign-in made with the spaces is still this user's, for a refresh and for a search.
    let tv = signed_in_before();
    tv.set_as_typed("username", " ann ").keep("session_for", "http://emby:8096\n ann ").keep("device_id", "tv-1").answer("http://emby:8096/emby/Users/u", "{}");
    assert_eq!(Session::connect().unwrap().token, "kept");
    assert_eq!(Session::kept().unwrap().token, "kept");
    assert!(!signed_in_anew(&tv));
    // Another user's is not.
    tv.keep("session_for", "http://emby:8096\nanna");
    assert!(Session::kept().is_err());
}

#[test]
fn a_server_having_a_bad_moment_keeps_the_token() {
    let tv = signed_in_before();
    tv.answer_with("GET", "http://emby:8096/emby/Users/u", sdk::HttpResponse { status: 503, ..Default::default() });
    tv.answer("http://emby:8096/emby/Users/u", "{}");
    assert!(Session::connect().is_err());
    let session = Session::connect().unwrap();
    assert_eq!(session.token, "kept");
    assert_eq!(tv.kept("token").as_deref(), Some(&b"kept"[..]));
    assert!(!signed_in_anew(&tv));
}

#[test]
fn a_refused_token_is_forgotten_and_the_plugin_signs_in_again() {
    let tv = signed_in_before();
    tv.answer_with("GET", "http://emby:8096/emby/Users/u", sdk::HttpResponse { status: 401, ..Default::default() });
    tv.answer_with("POST", "http://emby:8096/emby/Users/AuthenticateByName", sdk::HttpResponse { status: 200, body: r#"{"AccessToken":"fresh","User":{"Id":"u"}}"#.into(), ..Default::default() });
    assert_eq!(Session::connect().unwrap().token, "fresh");
    assert!(signed_in_anew(&tv));
}

#[test]
fn the_token_goes_with_the_pictures_and_not_in_their_addresses() {
    let s = Session { server: "http://emby:8096".into(), token: "secret-token".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new() };
    let film: MediaItem = serde_json::from_str(r#"{"Id":"m1","Name":"Static Bloom","Type":"Movie","ImageTags":{"Primary":"x"},"BackdropImageTags":["y"]}"#).unwrap();
    let episode: MediaItem = serde_json::from_str(r#"{"Id":"e1","Name":"Honeydew","Type":"Episode","SeriesId":"s1","ImageTags":{"Primary":"t"}}"#).unwrap();
    for item in [s.latest_item(&film), s.resume_item(&film), s.favourite_item(&film, 1), s.resume_item(&episode)] {
        let pictures = [item.poster.as_deref(), item.thumbnail.as_deref()];
        assert!(pictures.iter().all(Option::is_some), "{}", item.id);
        assert!(pictures.iter().flatten().all(|p| p.starts_with("http://emby:8096/emby/Items/") && !p.contains("secret-token")), "{pictures:?}");
        assert_eq!(item.sent_with_pictures().get("X-Emby-Token").map(String::as_str), Some("secret-token"), "{}", item.id);
    }
    let bare: MediaItem = serde_json::from_str(r#"{"Id":"m2","Name":"Bare","Type":"Movie"}"#).unwrap();
    let item = s.resume_item(&bare);
    assert_eq!((item.poster, item.thumbnail), (None, None));
    assert!(item.picture_headers.is_empty());
}

fn search_url(term: &str) -> String {
    format!("http://emby:8096/emby/Users/u/Items?searchTerm={term}&Recursive=true&IncludeItemTypes=Movie,Series,Episode&Limit=5&Fields=Overview,Genres,SeriesInfo&EnableTotalRecordCount=false")
}

#[test]
fn search_results_carry_the_token_for_their_pictures() {
    let tv = signed_in_before();
    tv.keep("device_id", "tv-1");
    tv.answer(&search_url("bloom"), r#"{"Items":[{"Id":"m1","Name":"Static Bloom","Type":"Movie","ImageTags":{"Primary":"x"}}]}"#);
    let found = <Emby as sdk::Plugin>::search("bloom", 5).unwrap();
    assert!(!found[0].poster.as_deref().unwrap().contains("kept"));
    assert_eq!(found[0].sent_with_pictures().get("X-Emby-Token").map(String::as_str), Some("kept"));
    // The search is made with the kept sign-in, and its word is looked for among the genres.
    let sent = tv.requests();
    assert_eq!(sent.iter().map(|r| r.url.clone()).collect::<Vec<_>>(), [search_url("bloom"), genres_url()]);
    assert_eq!(sent[0].headers.get("X-Emby-Authorization").map(String::as_str), Some(format!("{}, Token=\"kept\"", auth_header("tv-1")).as_str()));
}

fn kind_url(kind: &str) -> String {
    format!("http://emby:8096/emby/Users/u/Items?{kind}&Recursive=true&IncludeItemTypes=Movie,Series&SortBy=CommunityRating,SortName&SortOrder=Descending&Limit=5&Fields=Overview,Genres,SeriesInfo&EnableTotalRecordCount=false")
}

fn genres_url() -> String {
    "http://emby:8096/emby/Genres?userId=u&IncludeItemTypes=Movie,Series&EnableImages=false&EnableTotalRecordCount=false".into()
}

#[test]
fn a_genre_or_a_year_searched_for_brings_what_the_library_files_under_it() {
    let tv = signed_in_before();
    tv.keep("device_id", "tv-1");
    tv.answer(&genres_url(), r#"{"Items":[{"Name":"Comedy"},{"Name":"Horror"},{"Name":"Action & Adventure"}]}"#);
    tv.answer(&search_url("90s+comedies"), r#"{"Items":[]}"#);
    tv.answer(&kind_url("Genres=Comedy&Years=1990,1991,1992,1993,1994,1995,1996,1997,1998,1999"), r#"{"Items":[{"Id":"m1","Name":"Cinder Saints","Type":"Movie"}]}"#);
    let found = <Emby as sdk::Plugin>::search("90s comedies", 5).unwrap();
    assert_eq!(found.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["latest:m1"]);
    let sent = tv.requests();
    assert_eq!(sent.iter().map(|r| r.url.clone()).collect::<Vec<_>>(), [search_url("90s+comedies"), genres_url(), kind_url("Genres=Comedy&Years=1990,1991,1992,1993,1994,1995,1996,1997,1998,1999")]);
    for r in &sent {
        assert_eq!(r.headers.get("X-Emby-Authorization").map(String::as_str), Some(format!("{}, Token=\"kept\"", auth_header("tv-1")).as_str()));
    }
    // The genres are kept, and a year alone needs none of them.
    tv.answer(&search_url("horror"), r#"{"Items":[]}"#).answer(&kind_url("Genres=Horror"), r#"{"Items":[]}"#);
    tv.answer(&search_url("2020"), r#"{"Items":[]}"#).answer(&kind_url("Years=2020"), r#"{"Items":[]}"#);
    <Emby as sdk::Plugin>::search("horror", 5).unwrap();
    <Emby as sdk::Plugin>::search("2020", 5).unwrap();
    assert_eq!(tv.requests()[3..].iter().map(|r| r.url.clone()).collect::<Vec<_>>(), [search_url("horror"), kind_url("Genres=Horror"), search_url("2020"), kind_url("Years=2020")]);
}

#[test]
fn a_search_with_a_refused_sign_in_finds_nothing_and_leaves_the_sign_in_to_the_refresh() {
    let tv = signed_in_before();
    tv.keep("device_id", "tv-1");
    tv.answer_with("GET", &search_url("bloom"), sdk::HttpResponse { status: 401, ..Default::default() });
    assert_eq!(<Emby as sdk::Plugin>::search("bloom", 5).unwrap().len(), 0);
    assert_eq!(tv.requests().iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [search_url("bloom").as_str()]);
    assert_eq!((tv.kept("token"), tv.kept("user_id")), (Some(b"kept".to_vec()), Some(b"u".to_vec())));
    // A server having a bad moment is an error, and the sign-in is kept all the same.
    tv.answer_with("GET", &search_url("bear"), sdk::HttpResponse { status: 503, ..Default::default() });
    assert!(<Emby as sdk::Plugin>::search("bear", 5).is_err());
    assert_eq!(tv.kept("token"), Some(b"kept".to_vec()));
    assert!(!signed_in_anew(&tv));
    drop(tv);

    // Without a kept sign-in a search asks nothing and does not sign in.
    let tv = sdk::testing::Host::of::<Emby>();
    tv.set("server", "http://emby:8096").set("username", "ann").set("password", "pw");
    assert_eq!(<Emby as sdk::Plugin>::search("bloom", 5).unwrap().len(), 0);
    assert!(tv.requests().is_empty());
    assert_eq!(tv.kept("token"), None);
}

#[test]
fn an_item_has_no_picture_where_the_server_has_none() {
    let s = Session { server: "http://emby:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new() };
    let bare_film: MediaItem = serde_json::from_str(r#"{"Id":"m1","Name":"Bare","Type":"Movie","ImageTags":{}}"#).unwrap();
    let bare_episode: MediaItem = serde_json::from_str(r#"{"Id":"e1","Name":"Bare","Type":"Episode"}"#).unwrap();
    for item in [s.latest_item(&bare_film), s.favourite_item(&bare_film, 1), s.resume_item(&bare_film), s.latest_item(&bare_episode), s.resume_item(&bare_episode)] {
        assert_eq!((item.poster.as_deref(), item.thumbnail.as_deref()), (None, None), "{}", item.id);
        assert!(item.picture_headers.is_empty(), "{}", item.id);
    }
    let film: MediaItem = serde_json::from_str(r#"{"Id":"m1","Name":"Film","Type":"Movie","ImageTags":{"Primary":"x"}}"#).unwrap();
    let episode: MediaItem = serde_json::from_str(r#"{"Id":"e1","Name":"One","Type":"Episode","SeriesId":"s1","ImageTags":{"Primary":"z"}}"#).unwrap();
    for item in [s.latest_item(&film), s.favourite_item(&film, 1), s.resume_item(&film)] {
        assert_eq!(item.poster.as_deref(), Some("http://emby:8096/emby/Items/m1/Images/Primary?maxHeight=600&quality=90&format=jpg"), "{}", item.id);
    }
    for item in [s.latest_item(&episode), s.resume_item(&episode)] {
        assert_eq!(item.poster.as_deref(), Some("http://emby:8096/emby/Items/s1/Images/Primary?maxHeight=600&quality=90&format=jpg"), "{}", item.id);
    }
    assert_eq!(s.resume_item(&episode).thumbnail.as_deref(), Some("http://emby:8096/emby/Items/e1/Images/Primary?maxWidth=960&quality=90&format=jpg"));
    // An episode of a show has the show's poster without the server naming its tag, and a
    // still only where it has one of its own.
    let untagged: MediaItem = serde_json::from_str(r#"{"Id":"e2","Name":"Two","Type":"Episode","SeriesId":"s1"}"#).unwrap();
    for item in [s.latest_item(&untagged), s.resume_item(&untagged)] {
        assert_eq!(item.poster.as_deref(), Some("http://emby:8096/emby/Items/s1/Images/Primary?maxHeight=600&quality=90&format=jpg"), "{}", item.id);
    }
    assert_eq!(s.resume_item(&untagged).thumbnail, None);
}

#[test]
fn a_device_id_comes_from_the_tvs_chance_and_one_kept_stays() {
    let tv = sdk::testing::Host::of::<Emby>();
    tv.at(1_767_225_600_000);
    let id = device_id();
    let hex = id.strip_prefix("lounge-").unwrap();
    assert!(hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
    assert_eq!(tv.kept("device_id"), Some(id.clone().into_bytes()));
    assert_eq!(device_id(), id);
    drop(tv);

    // An id made before is used as it is, so the sign-in made with it stays good.
    let tv = sdk::testing::Host::of::<Emby>();
    tv.keep("device_id", "lounge-19b7a1c2d3e");
    assert_eq!(device_id(), "lounge-19b7a1c2d3e");
    drop(tv);

    // A Lounge with no chance to give still gets an id.
    let tv = sdk::testing::Host::of::<Emby>();
    tv.lounge(None).at(1_767_225_600_000);
    assert_eq!(device_id(), format!("lounge-{:x}", 1_767_225_600_000i64));
}

#[test]
fn what_the_server_knows_of_a_film_goes_with_it_undrawn() {
    let s = Session { server: "http://emby:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new() };
    let it: MediaItem = serde_json::from_str(
        r#"{"Id":"m1","Name":"Static Bloom","Type":"Movie","ProductionYear":2021,"Genres":["Comedy","Drama"],"RunTimeTicks":58800000000,"Overview":" Two friends open a bakery. It goes badly. "}"#,
    )
    .unwrap();
    let item = s.latest_item(&it);
    assert_eq!((item.year, item.duration_ms), (Some(2021), Some(5_880_000)));
    assert_eq!(item.genres, ["Comedy", "Drama"]);
    assert_eq!(item.summary.as_deref(), Some("Two friends open a bakery. It goes badly."));
    // What the tile draws is as it was.
    assert_eq!(item.subtitle.as_deref(), Some("2021"));
    let bare: MediaItem = serde_json::from_str(r#"{"Id":"m2","Name":"Bare","Type":"Movie","Overview":"  "}"#).unwrap();
    let item = s.resume_item(&bare);
    assert_eq!((item.year, item.genres.len(), item.summary), (None, 0, None));
}

#[test]
fn favourites_go_in_their_own_row() {
    let s = Session { server: "http://emby:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new() };
    let it: MediaItem = serde_json::from_str(r#"{"Id":"m1","Name":"Static Bloom","Type":"Movie","ProductionYear":2021,"DateCreated":"2024-03-01T00:00:00Z"}"#).unwrap();
    let item = s.favourite_item(&it, 7);
    assert_eq!((item.id.as_str(), item.row.as_deref(), item.weight, item.is_new), ("fav:m1", Some("favourites"), 7, false));
    assert!(<Emby as sdk::Plugin>::manifest().rows.iter().any(|r| r.id == "favourites"));
}

#[test]
fn next_episodes_take_the_time_their_series_was_last_finished() {
    let s = Session { server: "http://emby:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new() };
    let played: Vec<MediaItem> = serde_json::from_str(
        r#"[{"Id":"a2","SeriesId":"sa","UserData":{"Played":true,"LastPlayedDate":"2026-10-20T00:00:00Z"}},
                {"Id":"a1","SeriesId":"sa","UserData":{"Played":true,"LastPlayedDate":"2026-10-10T00:00:00Z"}}]"#,
    )
    .unwrap();
    let next: MediaItem = serde_json::from_str(
        r#"{"Id":"a3","Name":"Three","Type":"Episode","SeriesName":"Show A","SeriesId":"sa","ParentIndexNumber":1,"IndexNumber":3,"UserData":{"PlaybackPositionTicks":0}}"#,
    )
    .unwrap();
    let item = s.next_up_item(&next, &Finished::from_plays(&played));
    assert_eq!(item.id, "next:a3");
    assert_eq!(item.title, "Show A");
    assert_eq!(item.position_ms, None);
    assert_eq!(item.last_used_ms, parse_iso8601("2026-10-20T00:00:00Z"));
}

#[test]
fn a_started_episode_up_next_is_left_to_its_resume_tile() {
    let next_up: ItemsResponse = serde_json::from_str(
        r#"{"Items":[{"Id":"a3","Name":"Three","Type":"Episode","SeriesId":"sa","UserData":{"PlaybackPositionTicks":9000000000,"Played":false}},
                {"Id":"b2","Name":"Two","Type":"Episode","SeriesId":"sb","UserData":{"PlaybackPositionTicks":0,"Played":false}},
                {"Id":"c1","Name":"One","Type":"Episode","SeriesId":"sc"}]}"#,
    )
    .unwrap();
    let ids: Vec<String> = not_started(next_up.items).into_iter().map(|it| it.id).collect();
    assert_eq!(ids, ["b2", "c1"]);
}

#[test]
fn iso_dates() {
    assert_eq!(parse_iso8601("2026-10-19T00:15:00.0000000Z"), Some(1_792_368_900_000));
    assert_eq!(parse_iso8601("2026-10-19T10:15:00+10:00"), Some(1_792_368_900_000));
    assert_eq!(parse_iso8601("nope"), None);
    for odd in ["2026-1é-19T00:15:00Z", "2026-10-19T00:15:0ü", "2026-10-19T00:15:00+1€:00", "ＸＸＸＸＸＸＸＸＸＸＸ"] {
        assert_eq!(parse_iso8601(odd), None, "{odd:?}");
    }
    let it: MediaItem = serde_json::from_str(r#"{"Id": "m", "Name": "Film", "Type": "Movie", "UserData": {"LastPlayedDate": "2026-10-1é"}, "DateCreated": "２０２６"}"#).unwrap();
    assert_eq!(it.user_data.as_ref().and_then(|u| u.last_played.as_deref()).and_then(parse_iso8601), None);
    assert_eq!(it.date_created.as_deref().and_then(parse_iso8601), None);
}

#[test]
fn media_items_map_to_resume_tiles() {
    let s = Session { server: "http://jf:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new() };
    let it: MediaItem = serde_json::from_str(
        r#"{"Id":"e1","Name":"Honeydew","Type":"Episode","SeriesName":"The Bear","SeriesId":"s1","ParentIndexNumber":2,"IndexNumber":4,
                 "ImageTags":{"Primary":"t"},"RunTimeTicks":18000000000,"UserData":{"PlaybackPositionTicks":9000000000,"LastPlayedDate":"2026-10-18T12:00:00Z"}}"#,
    )
    .unwrap();
    let item = s.resume_item(&it);
    assert_eq!(item.title, "The Bear");
    assert_eq!(item.subtitle.as_deref(), Some("Honeydew"));
    assert_eq!(item.season.as_deref(), Some("2"));
    assert_eq!(item.progress, Some(0.5));
    assert_eq!(item.duration_ms, Some(1_800_000));
    assert!(item.thumbnail.unwrap().contains("/Items/e1/Images/Primary"));
    assert!(item.poster.unwrap().contains("/Items/s1/Images/Primary"));
    assert_eq!(item.action.launch.as_deref(), Some(APP_PACKAGE));
    assert_eq!(item.action.view, None);
    assert_eq!(sdk::url_encode_plus("the bear & co"), "the+bear+%26+co");
}

#[test]
fn the_newest_stand_in_the_servers_order() {
    let s = Session { server: "http://emby:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new() };
    let show: MediaItem = serde_json::from_str(r#"{"Id":"s1","Name":"Slow Horses","Type":"Series","DateCreated":"2022-04-01T00:00:00Z","DateLastMediaAdded":"2026-12-19T00:00:00Z"}"#).unwrap();
    let film: MediaItem = serde_json::from_str(r#"{"Id":"m1","Name":"Arrival","Type":"Movie","DateCreated":"2026-12-18T00:00:00Z"}"#).unwrap();
    let now = parse_iso8601("2026-12-20T00:00:00Z").unwrap();
    let (first, second) = (s.newest_item(&show, 0, now), s.newest_item(&film, 1, now));
    assert!(first.is_new && second.is_new && first.weight > second.weight);
}

#[test]
fn signed_out_the_kept_token_is_gone_and_only_the_settings_sign_in_again() {
    use sdk::Plugin;
    let tv = signed_in_before();
    tv.keep("device_id", "tv-1").keep(LIBRARIES_KEY, r#"{"owner":"http://emby:8096\nu","libraries":[]}"#).keep(NEXT_LIBRARY_KEY, "l2").keep(lounge_mediabrowser::GENRES_KEY, "{}");
    assert!(Session::kept().is_ok());
    assert!(tv.sign_out());
    for key in ["token", "user_id", "session_for", LIBRARIES_KEY, NEXT_LIBRARY_KEY, lounge_mediabrowser::GENRES_KEY] {
        assert_eq!(tv.kept(key), None, "{key}");
    }
    assert_eq!(tv.kept("device_id").as_deref(), Some(&b"tv-1"[..]));
    // A mark finds no sign-in and asks nothing.
    assert!(Emby::told(&[word(Deed::Watched, "resume:e4")]).unwrap_err().contains("no sign-in in use"));
    assert!(tv.requests().is_empty());
    // With the password taken out of the settings too, the server turns the sign-in down and the old token is sent nowhere.
    tv.set("password", "");
    let sign_in = "http://emby:8096/emby/Users/AuthenticateByName";
    tv.answer_with("POST", sign_in, sdk::HttpResponse { status: 401, ..Default::default() });
    assert_eq!(Session::connect().err().as_deref(), Some("Emby rejected the username or password. Check them in the plugin's settings."));
    assert!(tv.requests().iter().all(|r| !r.headers.values().any(|value| value.contains("kept"))));
    assert_eq!(tv.kept("token"), None);
    drop(tv);

    // With the password still there, the next refresh signs in with it.
    let tv = signed_in_before();
    assert!(tv.sign_out());
    tv.answer_with("POST", sign_in, sdk::HttpResponse { status: 200, body: r#"{"User":{"Name":"ann","Id":"u"},"AccessToken":"fresh","ServerId":"s1"}"#.into(), ..Default::default() });
    assert_eq!(Session::connect().map(|session| session.token).as_deref(), Ok("fresh"));
    assert!(signed_in_anew(&tv));
    assert_eq!(tv.kept("token").as_deref(), Some(&b"fresh"[..]));
}
