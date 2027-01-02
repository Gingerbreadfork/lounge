use super::*;
use lounge_mediabrowser::{kind_filter, not_started, GENRES_KEPT_MS, GENRES_RETRY_MS, LIBRARIES_KEY, NEXT_LIBRARY_KEY};
use sdk::Plugin;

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
    let s = Session { server: "http://jf:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
    let it: MediaItem = serde_json::from_str(
        r#"{"Id":"e1","Name":"Honeydew","Type":"Episode","SeriesName":"The Bear","SeriesId":"s1","ParentIndexNumber":2,"IndexNumber":4,
                 "SeriesPrimaryImageTag":"p","ImageTags":{"Primary":"t"},"RunTimeTicks":18000000000,"UserData":{"PlaybackPositionTicks":9000000000,"LastPlayedDate":"2026-10-18T12:00:00Z"}}"#,
    )
    .unwrap();
    let item = s.resume_item(&it);
    assert_eq!(item.title, "The Bear");
    assert_eq!(item.subtitle.as_deref(), Some("Honeydew"));
    assert_eq!(item.season.as_deref(), Some("2"));
    assert_eq!(item.progress, Some(0.5));
    assert_eq!(item.duration_ms, Some(1_800_000));
    assert_eq!(item.thumbnail.as_deref(), Some("http://jf:8096/Items/e1/Images/Primary?maxWidth=960&quality=90&format=jpg"));
    assert!(item.poster.unwrap().contains("/Items/s1/Images/Primary"));
    assert_eq!(
        item.action.view.as_deref(),
        Some("intent:#Intent;component=org.jellyfin.androidtv/org.jellyfin.androidtv.ui.startup.StartupActivity;S.ItemId=e1;end")
    );
    assert_eq!(item.action.fallback_launch.as_deref(), Some(APP_PACKAGE));
    assert_eq!(sdk::url_encode_plus("the bear & co"), "the+bear+%26+co");
}

#[test]
fn a_title_opens_in_wholphin_by_its_own_address_with_the_id_as_a_uuid() {
    let it = MediaItem { id: "0123456789abcdef0123456789ABCDEF".into(), name: "Arrival".into(), ..Default::default() };
    let action = open(&it, App::Wholphin);
    assert_eq!(
        action.view.as_deref(),
        Some("intent://view?itemId=01234567-89ab-cdef-0123-456789ABCDEF#Intent;scheme=wholphin;package=com.github.damontecres.wholphin;end")
    );
    assert_eq!(action.fallback_launch.as_deref(), Some("com.github.damontecres.wholphin"));
    // An id that is no bare UUID goes as it came, and cannot add to the intent either.
    assert_eq!(dashed("01234567-89ab-cdef-0123-456789abcdef"), "01234567-89ab-cdef-0123-456789abcdef");
    let odd = MediaItem { id: "e1;package=x;end".into(), ..Default::default() };
    assert!(open(&odd, App::Wholphin).view.unwrap().starts_with("intent://view?itemId=e1%3Bpackage%3Dx%3Bend#Intent;"));
}

#[test]
fn each_other_app_gets_the_address_it_reads() {
    let film = MediaItem { id: "f1".into(), name: "Arrival".into(), kind: "Movie".into(), ..Default::default() };
    let view = |it: &MediaItem, app| open(it, app).view.unwrap();
    assert_eq!(view(&film, App::Moonfin), "intent://item?id=f1#Intent;scheme=moonfin;package=org.moonfin.androidtv;end");
    assert_eq!(view(&film, App::Fladder), "intent://details?id=f1#Intent;scheme=fladder;package=nl.jknaapen.fladder;end");
    assert_eq!(view(&film, App::Streamyfin), "intent://topshelf/item?id=f1&type=Movie#Intent;scheme=streamyfin;package=com.fredrikburmester.streamyfin;end");
    // Streamyfin opens a season on its show's page, so the link carries the show and the season's number.
    let season = MediaItem { id: "s2".into(), kind: "Season".into(), series_id: Some("show".into()), episode: Some(2), ..Default::default() };
    assert_eq!(
        view(&season, App::Streamyfin),
        "intent://topshelf/item?id=s2&type=Season&seriesId=show&seasonIndex=2#Intent;scheme=streamyfin;package=com.fredrikburmester.streamyfin;end"
    );
    // Nor can a kind or a show's id that came from the server.
    let hostile = MediaItem { id: "s".into(), kind: "Season&x=1#Intent;end".into(), series_id: Some("a&b;end#".into()), episode: Some(1), ..Default::default() };
    let view_of_hostile = view(&hostile, App::Streamyfin);
    assert_eq!(view_of_hostile.matches('#').count(), 1, "{view_of_hostile}");
    assert!(view_of_hostile.ends_with("#Intent;scheme=streamyfin;package=com.fredrikburmester.streamyfin;end"), "{view_of_hostile}");
    for app in App::ALL.into_iter().filter(|app| *app != App::CrustyFin) {
        let action = open(&film, app);
        assert_eq!(action.fallback_launch.as_deref(), Some(app.package()));
        assert_eq!(action.launch, None);
        // No id can close the address early and add to the intent.
        let odd = MediaItem { id: "x#Intent;package=evil;end".into(), kind: "Movie".into(), ..Default::default() };
        assert_eq!(open(&odd, app).view.unwrap().matches("package=").count(), usize::from(app != App::Jellyfin), "{app:?}");
    }
}

#[test]
fn a_title_opens_in_calypso_by_its_id_in_the_path() {
    let film = MediaItem { id: "0123456789abcdef0123456789abcdef".into(), name: "Arrival".into(), kind: "Movie".into(), ..Default::default() };
    let action = open(&film, App::Calypso);
    assert_eq!(action.view.as_deref(), Some("intent://title/0123456789abcdef0123456789abcdef#Intent;scheme=calypso;package=tv.calypso.app;end"));
    assert_eq!(action.fallback_launch.as_deref(), Some("tv.calypso.app"));
    // Nothing in an id can start another part of the path, a query or the intent's own part.
    let odd = MediaItem { id: "a/b?c d+e#Intent;end".into(), ..Default::default() };
    assert_eq!(open(&odd, App::Calypso).view.unwrap(), "intent://title/a%2Fb%3Fc%20d%2Be%23Intent%3Bend#Intent;scheme=calypso;package=tv.calypso.app;end");
}

#[test]
fn crustyfin_is_started_since_it_takes_no_title() {
    let film = MediaItem { id: "f1".into(), name: "Arrival".into(), kind: "Movie".into(), ..Default::default() };
    let action = open(&film, App::CrustyFin);
    assert_eq!(action.launch.as_deref(), Some("io.github.denindavis01.crustyfin"));
    assert_eq!(action.view, None);
    assert_eq!(action.fallback_launch, None);
    assert_eq!(action.title.as_deref(), Some("Arrival"));
}

#[test]
fn the_app_is_the_one_chosen_or_the_first_one_on_the_tv() {
    let has = |apps: &[App]| apps.iter().map(|app| app.package().to_string()).collect::<Vec<_>>();
    // A choice stands while its app is on the TV, with the others there or not.
    assert_eq!(App::of(Some("wholphin"), Some(&has(&[App::Jellyfin, App::Wholphin]))), App::Wholphin);
    assert_eq!(App::of(Some(" Streamyfin "), Some(&has(&[App::Streamyfin]))), App::Streamyfin);
    // Once its app has gone, another that is there is taken; with none there the choice stands.
    assert_eq!(App::of(Some("wholphin"), Some(&has(&[App::Jellyfin]))), App::Jellyfin);
    assert_eq!(App::of(Some("jellyfin"), Some(&has(&[App::Fladder]))), App::Fladder);
    assert_eq!(App::of(Some("moonfin"), Some(&[])), App::Moonfin);
    // A Lounge that does not say what is on the TV takes the choice as it is.
    assert_eq!(App::of(Some("wholphin"), None), App::Wholphin);
    // A value no app goes by, or none at all, leaves it to Lounge.
    assert_eq!(App::of(Some("findroid"), Some(&has(&[App::Wholphin]))), App::Wholphin);
    assert_eq!(App::of(Some(""), Some(&has(&[App::Moonfin]))), App::Moonfin);
    // Left to Lounge: the first of them that is there, Jellyfin's own app before the rest.
    assert_eq!(App::of(Some("auto"), Some(&has(&[App::Wholphin]))), App::Wholphin);
    assert_eq!(App::of(None, Some(&has(&[App::Fladder, App::Moonfin]))), App::Moonfin);
    assert_eq!(App::of(Some("auto"), Some(&has(&[App::Streamyfin, App::Jellyfin]))), App::Jellyfin);
    // CrustyFin is taken only when named, or when it is the only one there.
    assert_eq!(App::of(Some("auto"), Some(&has(&[App::CrustyFin, App::Calypso]))), App::Calypso);
    assert_eq!(App::of(Some("crustyfin"), Some(&has(&[App::CrustyFin, App::Calypso]))), App::CrustyFin);
    assert_eq!(App::of(Some("calypso"), Some(&has(&[App::Jellyfin, App::Calypso]))), App::Calypso);
    assert_eq!(App::of(None, Some(&has(&[App::CrustyFin]))), App::CrustyFin);
    // None of them there, or a Lounge that does not say what is on the TV.
    assert_eq!(App::of(Some("auto"), Some(&[])), App::Jellyfin);
    assert_eq!(App::of(Some("auto"), None), App::Jellyfin);
}

#[test]
fn the_setting_offers_every_app_and_the_manifest_is_for_each() {
    let manifest = <Jellyfin as sdk::Plugin>::manifest();
    let choice = manifest.settings.iter().find(|s| s.key == "open_with").unwrap();
    let values: Vec<&str> = choice.options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, ["auto", "jellyfin", "wholphin", "moonfin", "fladder", "streamyfin", "calypso", "crustyfin"]);
    let help = choice.help.as_deref().unwrap();
    assert!(help.starts_with("The app titles open in.") && help.ends_with("a PIN. CrustyFin opens at its start, not at the title."), "{help}");
    assert_eq!(followed("一句。".into(), "又一句。"), "一句。又一句。");
    assert_eq!(manifest.for_apps.len(), App::ALL.len());
    assert_eq!(manifest.for_apps[0], APP_PACKAGE);
}

#[test]
fn an_item_id_cannot_add_to_the_intent() {
    let it = MediaItem { id: "e1;component=x/.Y;end".into(), ..Default::default() };
    let view = open(&it, App::Jellyfin).view.unwrap();
    assert!(view.ends_with(";S.ItemId=e1%3Bcomponent%3Dx%2F.Y%3Bend;end"), "{view}");
}

#[test]
fn next_episodes_take_the_time_their_series_was_last_finished() {
    let s = Session { server: "http://jf:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
    let played: Vec<MediaItem> = serde_json::from_str(
        r#"[{"Id":"a2","SeriesId":"sa","UserData":{"Played":true,"LastPlayedDate":"2026-10-20T00:00:00Z"}},
                {"Id":"b1","SeriesId":"sb","UserData":{"Played":true,"LastPlayedDate":"2026-10-18T00:00:00Z"}},
                {"Id":"a1","SeriesId":"sa","UserData":{"Played":true,"LastPlayedDate":"2026-10-10T00:00:00Z"}},
                {"Id":"m1","UserData":{"Played":true}}]"#,
    )
    .unwrap();
    let finished = Finished::from_plays(&played);
    let next: MediaItem = serde_json::from_str(
        r#"{"Id":"a3","Name":"Three","Type":"Episode","SeriesName":"Show A","SeriesId":"sa","ParentIndexNumber":1,"IndexNumber":3,"RunTimeTicks":18000000000,
                 "UserData":{"PlaybackPositionTicks":0,"Played":false}}"#,
    )
    .unwrap();
    let item = s.next_up_item(&next, &finished);
    assert_eq!(item.id, "next:a3");
    assert_eq!(item.kind, ItemKind::Resume);
    assert_eq!(item.title, "Show A");
    assert_eq!(item.progress, None);
    assert_eq!(item.position_ms, None);
    assert_eq!(item.last_used_ms, parse_iso8601("2026-10-20T00:00:00Z"));
    assert_eq!(finished.at(Some("sb")), parse_iso8601("2026-10-18T00:00:00Z"));
    assert_eq!(finished.at(Some("older")), parse_iso8601("2026-10-10T00:00:00Z"));
    assert_eq!(Finished::from_plays(&[]).at(Some("sa")), None);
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
fn what_the_server_knows_of_a_film_goes_with_it_undrawn() {
    let s = Session { server: "http://jf:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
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
    // The line under a title being watched has the same room in any letters.
    assert_eq!(first_sentence("Two friends open a bakery. It goes badly."), "Two friends open a bakery.");
    assert_eq!(first_sentence(&"a".repeat(200)), "a".repeat(160));
    assert_eq!(first_sentence(&"ж".repeat(200)), "ж".repeat(160));
    assert_eq!(first_sentence("两个朋友开了一家面包店。结果不太好。"), "两个朋友开了一家面包店。");
    let bare: MediaItem = serde_json::from_str(r#"{"Id":"m2","Name":"Bare","Type":"Movie","Overview":"  "}"#).unwrap();
    let item = s.resume_item(&bare);
    assert_eq!((item.year, item.genres.len(), item.summary), (None, 0, None));
}

#[test]
fn favourites_go_in_their_own_row_without_the_new_badge() {
    let s = Session { server: "http://jf:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
    let it: MediaItem = serde_json::from_str(
        r#"{"Id":"m1","Name":"Static Bloom","Type":"Movie","ProductionYear":2021,"DateCreated":"2024-03-01T00:00:00Z","ImageTags":{"Primary":"x"}}"#,
    )
    .unwrap();
    let item = s.favourite_item(&it, 7);
    assert_eq!(item.id, "fav:m1");
    assert_eq!(item.row.as_deref(), Some("favourites"));
    assert!(!item.is_new);
    assert_eq!(item.weight, 7);
    assert_eq!(item.added_ms, parse_iso8601("2024-03-01T00:00:00Z"));
    assert_eq!(item.subtitle.as_deref(), Some("2021"));
    assert!(<Jellyfin as sdk::Plugin>::manifest().rows.iter().any(|r| r.id == "favourites"));
}

#[test]
fn quick_connect_shows_a_code_until_it_is_approved() {
    let waiting: QuickAnswer = serde_json::from_str(
        r#"{"Authenticated":false,"Secret":"0123abcd","Code":"482913","DeviceId":"lounge-1","DeviceName":"Android TV","AppName":"Lounge","AppVersion":"0.1","DateAdded":"2026-11-09T21:03:22Z"}"#,
    )
    .unwrap();
    assert_eq!((waiting.authenticated, waiting.secret.as_str(), waiting.code.as_str()), (false, "0123abcd", "482913"));
    assert!(serde_json::from_str::<QuickAnswer>(r#"{"Authenticated":true,"Secret":"0123abcd","Code":"482913"}"#).unwrap().authenticated);
    assert_eq!(
        instruction("482913"),
        "Sign in: on a phone or computer signed in to Jellyfin, open Settings, then Quick Connect, and enter 482913, then press Refresh now here."
    );
    let request = quick_request("POST", "http://jf:8096/Users/AuthenticateWithQuickConnect".into(), "tv-1", Some(r#"{"Secret":"0123abcd"}"#.into()));
    assert_eq!(request.headers.get("Authorization").map(String::as_str), Some(auth_header("tv-1").as_str()));
    // The server lists this TV under Lounge's own version, not a number fixed long ago.
    assert_eq!(auth_header("tv-1"), format!("MediaBrowser Client=\"Lounge\", Device=\"Android TV\", DeviceId=\"tv-1\", Version=\"{}\"", env!("CARGO_PKG_VERSION")));
    assert!(!auth_header("tv-1").contains("Version=\"0.1\""));
    assert_eq!(request.headers.get("Content-Type").map(String::as_str), Some("application/json"));
    let auth: AuthResponse = serde_json::from_str(r#"{"User":{"Name":"me","Id":"u1"},"AccessToken":"tok","ServerId":"s1"}"#).unwrap();
    assert_eq!((auth.access_token.as_str(), auth.user.id.as_str()), ("tok", "u1"));
    // Only the server address is needed to turn the plugin on.
    let m = <Jellyfin as sdk::Plugin>::manifest();
    assert!(m.validate().is_ok());
    assert_eq!(m.settings.iter().filter(|s| s.required).map(|s| s.key.as_str()).collect::<Vec<_>>(), ["server"]);
}

#[test]
fn the_token_goes_in_the_authorization_header() {
    let s = Session { server: "http://jf:8096".into(), token: "secret".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
    let req = s.request("/Users/u");
    assert_eq!(req.headers.get("Authorization").map(String::as_str), Some(format!("{}, Token=\"secret\"", auth_header("tv-1")).as_str()));
    assert!(!req.headers.contains_key("X-Emby-Authorization"));
}

#[test]
fn errors_name_the_server_and_what_to_check() {
    let s = Session { server: "http://192.168.0.20:8096".into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
    // Off the TV there is no host, so every fetch fails as an unreachable server would.
    assert_eq!(
        s.get_json::<serde_json::Value>("/Users/u").err().as_deref(),
        Some("Jellyfin didn't answer at 192.168.0.20:8096. Check the server, then try again.")
    );
    assert_eq!(<Jellyfin as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
}

const JF: &str = "http://jf:8096";

/// A TV that a refresh has signed in to the server as user u1.
fn signed_in() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<Jellyfin>();
    tv.set("server", JF).keep("session_for", format!("{JF}\n")).keep("token", "tok").keep("user_id", "u1").keep("device_id", "tv-1");
    tv
}

fn answer(status: u16, body: &str) -> sdk::HttpResponse {
    sdk::HttpResponse { status, body: body.into(), ..Default::default() }
}

fn word(what: Deed, item: &str) -> Told {
    Told { what, item: item.into() }
}

/// Answers every request of a refresh but those for libraries, with `resume` and `next_up`
/// as the server's lists.
fn serve_refresh(tv: &sdk::testing::Host, resume: &str, next_up: &str) {
    tv.answer(&format!("{JF}/Users/u1"), "{}")
        .answer(
            &format!("{JF}/Users/u1/Items/Resume?Limit=24&Recursive=true&MediaTypes=Video&Fields=Overview,Genres,ParentId,SeriesInfo,RunTimeTicks&EnableImageTypes=Primary,Backdrop,Thumb&EnableTotalRecordCount=false"),
            &format!(r#"{{"Items":[{resume}]}}"#),
        )
        .answer(&format!("{JF}/Shows/NextUp?UserId=u1&Limit=24&EnableResumable=false&EnableImageTypes=Primary,Backdrop,Thumb&EnableTotalRecordCount=false"), &format!(r#"{{"Items":[{next_up}]}}"#))
        .answer(&format!("{JF}/Users/u1/Items?Ids=s1&EnableImages=false&EnableUserData=false&EnableTotalRecordCount=false"), r#"{"Items":[{"Id":"s1","Name":"The Bear","Type":"Series","ProductionYear":2022}]}"#)
        .answer(
            &format!("{JF}/Users/u1/Items?Recursive=true&IncludeItemTypes=Episode&IsPlayed=true&SortBy=DatePlayed&SortOrder=Descending&Limit=200&EnableImages=false&EnableTotalRecordCount=false"),
            r#"{"Items":[]}"#,
        )
        .answer(
            &format!("{JF}/Users/u1/Items?Recursive=true&IsFavorite=true&IncludeItemTypes=Movie,Series&SortBy=SortName&Limit=60&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop"),
            r#"{"Items":[]}"#,
        );
}

const FOURTH: &str = r#"{"Id":"e4","Name":"Honeydew","Type":"Episode","SeriesName":"The Bear","SeriesId":"s1","ParentIndexNumber":2,"IndexNumber":4,"ProductionYear":2023,
        "RunTimeTicks":18000000000,"UserData":{"PlaybackPositionTicks":9000000000}}"#;
const FIFTH: &str = r#"{"Id":"e5","Name":"Pop","Type":"Episode","SeriesName":"The Bear","SeriesId":"s1","ParentIndexNumber":2,"IndexNumber":5,"ProductionYear":2023}"#;

#[test]
fn a_mark_is_passed_on_as_played_and_the_next_refresh_brings_what_follows() {
    let tv = signed_in();
    // The server's answers before the mark and after it, given in turn.
    serve_refresh(&tv, FOURTH, "");
    serve_refresh(&tv, "", FIFTH);
    tv.answer(&format!("{JF}/Users/u1/Views"), r#"{"Items":[{"Id":"lm","Name":"Movies","CollectionType":"movies"}]}"#).answer(&latest_in(""), "[]");
    let shown = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:e4"]);
    // An episode carries its show's year, not its own.
    assert_eq!(shown[0].year, Some(2022));

    // The mark goes to the server for the signed-in user; a hide, and marks on what is not a
    // thing to continue, ask nothing.
    let played = |id: &str| format!("{JF}/Users/u1/PlayedItems/{id}");
    tv.answer_with("POST", &played("e4"), answer(200, r#"{"Played":true}"#));
    let before = tv.requests().len();
    Jellyfin::told(&[word(Deed::Hidden, "resume:e4"), word(Deed::Watched, "resume:e4"), word(Deed::Watched, "latest:m1"), word(Deed::Shown, "fav:m1"), word(Deed::Unknown, "next:e5")]).unwrap();
    let sent = tv.requests().split_off(before);
    assert_eq!(sent.iter().map(|r| (r.method.as_str(), r.url.as_str())).collect::<Vec<_>>(), [("POST", played("e4").as_str())]);
    assert_eq!(sent[0].headers.get("Authorization").map(String::as_str), Some(format!("{}, Token=\"tok\"", auth_header("tv-1")).as_str()));
    assert_eq!(sent[0].body, None);
    assert!(tv.logs().iter().any(|line| line == &format!("info: marked 1 of 1 as played on {JF}")), "{:?}", tv.logs());

    // The server then has the next episode up, and the refresh shows it.
    let shown = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["next:e5"]);
    assert_eq!((shown[0].episode.as_deref(), shown[0].year), (Some("5"), Some(2022)));
}

#[test]
fn a_server_without_the_older_address_is_asked_at_the_newer_one() {
    let tv = signed_in();
    tv.answer_with("POST", &format!("{JF}/Users/u1/PlayedItems/e5"), answer(404, ""));
    tv.answer_with("POST", &format!("{JF}/UserPlayedItems/e5?userId=u1"), answer(200, "{}"));
    Jellyfin::told(&[word(Deed::Watched, "next:e5")]).unwrap();
    let urls: Vec<String> = tv.requests().into_iter().map(|r| r.url).collect();
    assert_eq!(urls, [format!("{JF}/Users/u1/PlayedItems/e5"), format!("{JF}/UserPlayedItems/e5?userId=u1")]);
}

#[test]
fn a_mark_that_cannot_be_passed_on_says_why_and_leaves_the_sign_in_alone() {
    // With nothing told that the server keeps, nothing is asked and no sign-in is needed.
    let tv = sdk::testing::Host::of::<Jellyfin>();
    assert_eq!(Jellyfin::told(&[word(Deed::Hidden, "resume:e4"), word(Deed::Watched, "latest:m1")]), Ok(()));
    // With no sign-in in use the mark is not sent, and none is started from here.
    tv.set("server", JF);
    assert!(Jellyfin::told(&[word(Deed::Watched, "resume:e4")]).unwrap_err().contains("no sign-in in use"));
    assert_eq!(tv.kept("device_id"), None);
    // A sign-in kept for another user is not this one's.
    tv.keep("session_for", format!("{JF}\nbob")).keep("token", "tok").keep("user_id", "u1").keep("device_id", "tv-1");
    assert!(Jellyfin::told(&[word(Deed::Watched, "resume:e4")]).unwrap_err().contains("no sign-in in use"));
    assert!(tv.requests().is_empty());
    drop(tv);

    // Every mark is tried; a refusal is an error for the log, and the kept sign-in is as it was.
    let tv = signed_in();
    tv.answer_with("POST", &format!("{JF}/Users/u1/PlayedItems/e4"), answer(401, ""));
    tv.answer_with("POST", &format!("{JF}/Users/u1/PlayedItems/e5"), answer(200, "{}"));
    let said = Jellyfin::told(&[word(Deed::Watched, "resume:e4"), word(Deed::Watched, "next:e5"), word(Deed::Watched, "resume:e6")]).unwrap_err();
    assert_eq!(said, "Jellyfin answered HTTP 401 when asked to mark e4 as played; Jellyfin did not answer when asked to mark e6 as played");
    assert!(!said.contains("tok"));
    assert_eq!(tv.requests().len(), 3);
    for (key, value) in [("token", "tok"), ("user_id", "u1"), ("device_id", "tv-1")] {
        assert_eq!(tv.kept(key).as_deref(), Some(value.as_bytes()));
    }
    assert_eq!(tv.kept("session_for"), Some(format!("{JF}\n").into_bytes()));
}

fn library(id: &str, name: &str, kind: &str) -> String {
    format!(r#"{{"Id":"{id}","Name":"{name}","CollectionType":"{kind}"}}"#)
}

/// The request for the newest in one library, as `ParentId=lm&`, or in all of them, as nothing.
fn latest_in(parent: &str) -> String {
    let of = if parent.is_empty() { ALL_LIBRARIES } else { parent };
    format!("{JF}/Users/u1/Items/Latest?{of}Limit=20&Fields=Overview,Genres,DateCreated,DateLastMediaAdded&EnableImageTypes=Primary,Backdrop")
}

/// A refresh against a server whose user has the libraries `views`, each holding `latest`.
fn refresh_with_libraries(views: &[String], latest: &[(&str, &str)]) -> (sdk::testing::Host, Vec<Item>) {
    let tv = signed_in();
    serve_refresh(&tv, "", "");
    tv.answer(&format!("{JF}/Users/u1/Views"), &format!(r#"{{"Items":[{}],"TotalRecordCount":{}}}"#, views.join(","), views.len()));
    for (parent, body) in latest {
        tv.answer(&latest_in(parent), body);
    }
    let items = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    (tv, items)
}

fn latest_asked(tv: &sdk::testing::Host) -> Vec<String> {
    tv.requests().into_iter().map(|r| r.url).filter(|url| url.contains("/Items/Latest")).collect()
}

#[test]
fn each_library_of_films_and_shows_gets_a_row_of_its_newest() {
    let views = [library("lm", "Movies", "movies"), library("lmu", "Music", "music"), library("ltv", "Shows", "tvshows")];
    let (tv, items) = refresh_with_libraries(
        &views,
        &[
            ("ParentId=lm&", r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#),
            // New episodes come back as their show, as their season when they share one, or one alone as itself.
            (
                "ParentId=ltv&",
                r#"[{"Id":"s1","Name":"The Bear","Type":"Series","ChildCount":3},
                        {"Id":"e9","Name":"Pilot","Type":"Episode","SeriesName":"Patience","SeriesId":"s2","SeriesPrimaryImageTag":"p","ParentIndexNumber":1,"IndexNumber":1},
                        {"Id":"se4","Name":"Season 4","Type":"Season","SeriesName":"Slow Horses","SeriesId":"s3","SeriesPrimaryImageTag":"p","IndexNumber":4,"ProductionYear":2024,"ImageTags":{"Primary":"q"}},
                        {"Id":"se2","Name":"Season 2","Type":"Season","SeriesName":"Severance","SeriesId":"s4","SeriesPrimaryImageTag":"p","IndexNumber":2},
                        {"Id":"ph1","Name":"A holiday photo","Type":"Photo"}]"#,
            ),
        ],
    );
    let rows: Vec<(&str, &str)> = items.iter().filter(|it| it.kind == ItemKind::Row).map(|it| (it.id.as_str(), it.title.as_str())).collect();
    assert_eq!(rows, [("lm", "Recently added in Movies on Jellyfin"), ("ltv", "Recently added in Shows on Jellyfin")]);
    assert!(items.iter().filter(|it| it.kind == ItemKind::Row).all(|row| row.row_style == Some(RowStyle::Poster)));
    let placed: Vec<(&str, Option<&str>)> = items.iter().filter(|it| it.kind == ItemKind::Program).map(|it| (it.id.as_str(), it.row.as_deref())).collect();
    assert_eq!(placed, [("latest:m1", Some("lm")), ("latest:s1", Some("ltv")), ("latest:e9", Some("ltv")), ("latest:se4", Some("ltv")), ("latest:se2", Some("ltv"))]);
    let episode = items.iter().find(|it| it.id == "latest:e9").unwrap();
    assert_eq!((episode.title.as_str(), episode.subtitle.as_deref()), ("Patience", Some("Pilot")));
    // The episode wears its show's poster.
    assert!(episode.poster.as_deref().is_some_and(|url| url.contains("/Items/s2/Images/Primary")), "{:?}", episode.poster);
    // A season goes under its show's name with its own poster, or its show's where it has none.
    // Its number is its season's, for Lounge to word, and is not taken for an episode's.
    let seasons: Vec<&Item> = items.iter().filter(|it| it.id.starts_with("latest:se")).collect();
    assert_eq!(seasons.iter().map(|it| (it.title.as_str(), it.subtitle.as_deref(), it.season.as_deref(), it.episode.as_deref(), it.year)).collect::<Vec<_>>(), [
        ("Slow Horses", None, Some("4"), None, None),
        ("Severance", None, Some("2"), None, None),
    ]);
    assert!(seasons[0].poster.as_deref().is_some_and(|url| url.contains("/Items/se4/Images/Primary")), "{:?}", seasons[0].poster);
    assert!(seasons[1].poster.as_deref().is_some_and(|url| url.contains("/Items/s4/Images/Primary")), "{:?}", seasons[1].poster);
    // One call for each library, and none across all of them. Naming kinds would get
    // nothing back from a library of shows, so none is named.
    assert_eq!(latest_asked(&tv), [latest_in("ParentId=lm&"), latest_in("ParentId=ltv&")]);
    assert!(latest_asked(&tv).iter().all(|url| !url.contains("IncludeItemTypes")));
    assert_eq!(tv.requests().iter().filter(|r| r.url.ends_with("/Views")).count(), 1);
}

#[test]
fn with_one_library_or_none_listed_the_newest_share_one_row() {
    for views in [vec![library("lm", "Movies", "movies"), library("lmu", "Music", "music")], vec![]] {
        let (tv, items) = refresh_with_libraries(&views, &[("", r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#)]);
        assert!(items.iter().all(|it| it.kind != ItemKind::Row));
        assert_eq!(items.iter().map(|it| (it.id.as_str(), it.row.as_deref())).collect::<Vec<_>>(), [("latest:m1", Some("recent"))]);
        assert_eq!(latest_asked(&tv), [latest_in("")]);
        // Films and episodes are named, since naming series gets nothing from a server of shows alone.
        assert!(latest_asked(&tv)[0].contains("/Items/Latest?IncludeItemTypes=Movie,Episode&Limit=20&"));
    }
    // A server that will not list the libraries is left to the one row too.
    let tv = signed_in();
    serve_refresh(&tv, "", "");
    tv.answer_with("GET", &format!("{JF}/Users/u1/Views"), answer(500, ""));
    tv.answer(&latest_in(""), "[]");
    Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(latest_asked(&tv), [latest_in("")]);
}

#[test]
fn more_libraries_than_rows_left_show_the_first_and_say_so() {
    let views: Vec<String> = (1..=20).map(|n| library(&format!("l{n}"), &format!("Films {n}"), "movies")).collect();
    let latest: Vec<(String, &str)> = (1..=20).map(|n| (format!("ParentId=l{n}&"), "[]")).collect();
    let latest: Vec<(&str, &str)> = latest.iter().map(|(p, b)| (p.as_str(), *b)).collect();
    let (tv, items) = refresh_with_libraries(&views, &latest);
    let rows: Vec<&str> = items.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect();
    assert_eq!(rows, (1..=8).map(|n| format!("l{n}")).collect::<Vec<_>>());
    assert_eq!(latest_asked(&tv).len(), 8);
    assert!(tv.logs().iter().any(|line| line == "info: 20 libraries of films and shows; rows for the first 8"), "{:?}", tv.logs());
}

#[test]
fn a_mixed_library_gets_a_row_and_a_library_of_other_things_none() {
    let views = [
        r#"{"Id":"lx","Name":"Everything","Type":"CollectionFolder"}"#.to_string(),
        r#"{"Id":"lmx","Name":"Mixed","Type":"CollectionFolder","CollectionType":"mixed"}"#.to_string(),
        r#"{"Id":"lch","Name":"A channel","Type":"Channel"}"#.to_string(),
        library("lmu", "Music", "music"),
        library("lb", "Books", "books"),
        library("lh", "Home videos", "homevideos"),
        library("lm", "Movies", "movies"),
    ];
    let (tv, items) = refresh_with_libraries(&views, &[("ParentId=lx&", r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#), ("ParentId=lmx&", "[]"), ("ParentId=lm&", "[]")]);
    let rows: Vec<&str> = items.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect();
    assert_eq!(rows, ["lx", "lmx", "lm"]);
    assert_eq!(latest_asked(&tv), [latest_in("ParentId=lx&"), latest_in("ParentId=lmx&"), latest_in("ParentId=lm&")]);
}

#[test]
fn a_library_that_fails_loses_its_row_and_nothing_else() {
    let tv = signed_in();
    serve_refresh(&tv, FOURTH, "");
    tv.answer(
        &format!("{JF}/Users/u1/Views"),
        &format!(r#"{{"Items":[{},{},{}]}}"#, library("lm", "Movies", "movies"), library("lbad", "Broken", "movies"), library("ltv", "Shows", "tvshows")),
    );
    tv.answer(&latest_in("ParentId=lm&"), r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
    tv.answer_with("GET", &latest_in("ParentId=lbad&"), answer(500, ""));
    tv.answer(&latest_in("ParentId=ltv&"), r#"[{"Id":"s2","Name":"Patience","Type":"Series"}]"#);
    let items = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    let ids: Vec<&str> = items.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, ["resume:e4", "lm", "latest:m1", "ltv", "latest:s2"]);
    assert!(tv.logs().iter().any(|line| line == "warn: no row for library lbad: its newest could not be read"), "{:?}", tv.logs());
}

#[test]
fn a_library_left_out_of_the_newest_on_the_server_gets_no_row() {
    let views = [library("lm", "Movies", "movies"), library("4f1c2a3b-0000-4000-8000-00000000abcd", "Kids", "movies"), library("ltv", "Shows", "tvshows")];
    let tv = signed_in();
    tv.answer(&format!("{JF}/Users/u1"), r#"{"Id":"u1","Configuration":{"LatestItemsExcludes":["4f1c2a3b00004000800000000000ABCD"]}}"#);
    serve_refresh(&tv, "", "");
    tv.answer(&format!("{JF}/Users/u1/Views"), &format!(r#"{{"Items":[{}]}}"#, views.join(",")));
    tv.answer(&latest_in("ParentId=lm&"), "[]").answer(&latest_in("ParentId=ltv&"), "[]");
    let items = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect::<Vec<_>>(), ["lm", "ltv"]);
    assert_eq!(latest_asked(&tv), [latest_in("ParentId=lm&"), latest_in("ParentId=ltv&")]);

    // A sign-in brings the same setting with the user.
    let auth: AuthResponse = serde_json::from_str(r#"{"AccessToken":"tok","User":{"Id":"u1","Configuration":{"LatestItemsExcludes":["lk"]}}}"#).unwrap();
    assert_eq!(Session::keep(JF.into(), auth, "", "tv-1".into()).latest_excludes, ["lk"]);
}

const SPENT: &str = "fetch budget for this call is used up";

fn favourites_url() -> String {
    format!("{JF}/Users/u1/Items?Recursive=true&IsFavorite=true&IncludeItemTypes=Movie,Series&SortBy=SortName&Limit=60&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop")
}

#[test]
fn more_favourites_than_the_row_holds_are_the_newest_and_fewer_stay_in_order_of_name() {
    let newest_url = favourites_url().replace("SortBy=SortName", "SortBy=DateCreated,SortName&SortOrder=Descending&EnableTotalRecordCount=false");
    let listed = |total: usize, ids: &[&str]| format!(r#"{{"Items":[{}],"TotalRecordCount":{total}}}"#, ids.iter().map(|id| format!(r#"{{"Id":"{id}","Name":"Film {id}","Type":"Movie"}}"#)).collect::<Vec<_>>().join(","));
    let session = Session { server: JF.into(), token: "t".into(), user_id: "u1".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
    let shown = || session.favourites().unwrap().into_iter().map(|it| it.id).collect::<Vec<_>>();

    // Sixty or fewer are every one of them, by name, in one request.
    let tv = signed_in();
    tv.answer(&favourites_url(), &listed(60, &["a", "b"]));
    assert_eq!(shown(), ["a", "b"]);
    assert_eq!(tv.requests().len(), 1);
    drop(tv);

    // With more, the newest are asked for, and a server that will not say leaves the first by name.
    let tv = signed_in();
    tv.answer(&favourites_url(), &listed(61, &["a", "b"])).answer(&newest_url, &listed(0, &["z", "a"])).answer_with("GET", &newest_url, answer(500, ""));
    assert_eq!(shown(), ["z", "a"]);
    assert_eq!(shown(), ["a", "b"]);
    drop(tv);

    // A server that gives no count is taken at its word.
    let tv = signed_in();
    tv.answer(&favourites_url(), r#"{"Items":[{"Id":"a","Name":"A","Type":"Movie"}]}"#);
    assert_eq!(shown(), ["a"]);
}

fn rows_of(items: &[Item]) -> Vec<&str> {
    items.iter().filter(|it| it.kind == ItemKind::Row).map(|it| it.id.as_str()).collect()
}

#[test]
fn when_the_fetches_run_out_the_libraries_wait_and_the_refresh_goes_on() {
    let views: Vec<String> = (1..=4).map(|n| library(&format!("l{n}"), &format!("Films {n}"), "movies")).collect();
    let tv = signed_in();
    serve_refresh(&tv, FOURTH, "");
    tv.answer(&format!("{JF}/Users/u1/Views"), &format!(r#"{{"Items":[{}]}}"#, views.join(",")));
    tv.answer(&latest_in("ParentId=l1&"), r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
    for n in 2..=4 {
        tv.fail("GET", &latest_in(&format!("ParentId=l{n}&")), SPENT);
    }
    let items = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["resume:e4", "l1", "latest:m1"]);
    // Favourites are asked for before any library, and no library after the fetches ran out.
    let urls: Vec<String> = tv.requests().into_iter().map(|r| r.url).collect();
    let favourites = urls.iter().position(|url| *url == favourites_url()).unwrap();
    assert!(urls.iter().position(|url| url.contains("/Items/Latest")).unwrap() > favourites);
    assert_eq!(latest_asked(&tv), [latest_in("ParentId=l1&"), latest_in("ParentId=l2&")]);
    assert!(tv.logs().iter().any(|line| line == "info: the refresh's fetches ran out with 3 of 4 libraries unread; the next refresh reads them first"), "{:?}", tv.logs());
    assert_eq!(tv.kept(NEXT_LIBRARY_KEY).as_deref(), Some(&b"l2"[..]));
    drop(tv);

    // The next refresh reads those first, and the rows keep the server's order.
    let tv = signed_in();
    tv.keep(NEXT_LIBRARY_KEY, "l2");
    serve_refresh(&tv, "", "");
    tv.answer(&format!("{JF}/Users/u1/Views"), &format!(r#"{{"Items":[{}]}}"#, views.join(",")));
    for n in 1..=4 {
        tv.answer(&latest_in(&format!("ParentId=l{n}&")), "[]");
    }
    let items = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(latest_asked(&tv), [2, 3, 4, 1].map(|n| latest_in(&format!("ParentId=l{n}&"))));
    assert_eq!(rows_of(&items), ["l1", "l2", "l3", "l4"]);
    assert_eq!(tv.kept(NEXT_LIBRARY_KEY), None);
}

#[test]
fn a_list_of_libraries_that_fails_once_keeps_the_rows() {
    let tv = signed_in();
    serve_refresh(&tv, "", "");
    let views = format!(r#"{{"Items":[{},{}]}}"#, library("lm", "Movies", "movies"), library("ltv", "Shows", "tvshows"));
    tv.answer(&format!("{JF}/Users/u1/Views"), &views).answer_with("GET", &format!("{JF}/Users/u1/Views"), answer(500, ""));
    tv.answer(&latest_in("ParentId=lm&"), "[]").answer(&latest_in("ParentId=ltv&"), "[]");
    assert_eq!(rows_of(&Jellyfin::refresh(&RefreshContext::default()).unwrap()), ["lm", "ltv"]);
    assert_eq!(rows_of(&Jellyfin::refresh(&RefreshContext::default()).unwrap()), ["lm", "ltv"]);
    assert!(tv.logs().iter().any(|line| line == "info: the libraries could not be listed; the 2 listed before stand in"), "{:?}", tv.logs());
    let kept = tv.kept(LIBRARIES_KEY).unwrap();
    drop(tv);

    // A list kept for another server is not this one's.
    let tv = signed_in();
    serve_refresh(&tv, "", "");
    tv.keep(LIBRARIES_KEY, String::from_utf8(kept).unwrap().replace(JF, "http://other:8096"));
    tv.answer_with("GET", &format!("{JF}/Users/u1/Views"), answer(500, ""));
    tv.answer(&latest_in(""), "[]");
    Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(latest_asked(&tv), [latest_in("")]);
}

#[test]
fn a_view_that_groups_libraries_gets_no_row_when_one_may_be_left_out() {
    let grouped = r#"{"Id":"gv","Name":"Movies","Type":"UserView","CollectionType":"movies"}"#.to_string();
    let views = [grouped, library("ltv", "Shows", "tvshows")];
    let tv = signed_in();
    tv.answer(&format!("{JF}/Users/u1"), r#"{"Id":"u1","Configuration":{"LatestItemsExcludes":["lkids"]}}"#);
    serve_refresh(&tv, "", "");
    tv.answer(&format!("{JF}/Users/u1/Views"), &format!(r#"{{"Items":[{}]}}"#, views.join(",")));
    tv.answer(&latest_in(""), r#"[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]"#);
    let items = Jellyfin::refresh(&RefreshContext::default()).unwrap();
    assert!(rows_of(&items).is_empty());
    assert_eq!(latest_asked(&tv), [latest_in("")]);
    drop(tv);

    // With nothing left out, the grouped view has its row.
    let (tv, items) = refresh_with_libraries(&views, &[("ParentId=gv&", "[]"), ("ParentId=ltv&", "[]")]);
    assert_eq!(rows_of(&items), ["gv", "ltv"]);
    assert_eq!(latest_asked(&tv).len(), 2);
}

#[test]
fn a_library_heading_fits_the_line_in_every_language() {
    assert_eq!(library_title(" Movies "), "Recently added in Movies on Jellyfin");
    assert_eq!(library_title("Twenty characters!!!"), "Recently added in Twenty characters!!! on Jellyfin");
    let long = "Documentaries about the sea and its creatures";
    assert_eq!(library_title(long), "Recently added in Documentaries about… on Jellyfin");
    let tags: Vec<&str> = <Jellyfin as sdk::Plugin>::locales().iter().map(|(tag, _)| *tag).collect();
    assert_eq!(tags.len(), 17);
    for tag in tags {
        let title = sdk::words::in_language(tag, &[<Jellyfin as sdk::Plugin>::locales()], || library_title(long));
        assert!(title.chars().count() <= 60, "{tag}: {title}");
        // Turkish closes a bracket after the plugin's name.
        assert!(title.contains("Documentaries about…") && title.trim_end_matches(')').ends_with("Jellyfin") && !title.starts_with("Recently"), "{tag}: {title}");
    }
}

fn search_url(term: &str) -> String {
    format!("{JF}/Users/u1/Items?searchTerm={term}&Recursive=true&IncludeItemTypes=Movie,Series,Episode&Limit=5&Fields=Overview,Genres,SeriesInfo&EnableTotalRecordCount=false")
}

#[test]
fn a_search_by_name_uses_the_kept_sign_in() {
    let tv = signed_in();
    tv.answer(&search_url("bloom"), r#"{"Items":[{"Id":"m1","Name":"Static Bloom","Type":"Movie"}]}"#);
    let found = Jellyfin::search("bloom", 5).unwrap();
    assert_eq!(found.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["latest:m1"]);
    let sent = tv.requests();
    assert_eq!(sent.iter().map(|r| r.url.clone()).collect::<Vec<_>>(), [search_url("bloom"), genres_url()]);
    assert_eq!(sent[0].headers.get("Authorization").map(String::as_str), Some(format!("{}, Token=\"tok\"", auth_header("tv-1")).as_str()));
}

fn kind_url(kind: &str) -> String {
    format!("{JF}/Users/u1/Items?{kind}&Recursive=true&IncludeItemTypes=Movie,Series&SortBy=CommunityRating,SortName&SortOrder=Descending&Limit=5&Fields=Overview,Genres,SeriesInfo&EnableTotalRecordCount=false")
}

fn genres_url() -> String {
    format!("{JF}/Genres?userId=u1&IncludeItemTypes=Movie,Series&EnableImages=false&EnableTotalRecordCount=false")
}

const GENRES: &str = r#"{"Items":[{"Name":"Comedy"},{"Name":"Horror"},{"Name":"Action & Adventure"},{"Name":"Science Fiction"}]}"#;

#[test]
fn a_genre_or_a_year_searched_for_brings_what_the_library_files_under_it() {
    let tv = signed_in();
    tv.at(1_000_000).answer(&genres_url(), GENRES);
    tv.answer(&search_url("horror+films"), r#"{"Items":[{"Id":"m1","Name":"Horror Films of the 80s","Type":"Movie"}]}"#);
    tv.answer(&kind_url("Genres=Horror"), r#"{"Items":[{"Id":"m2","Name":"Carrion Bloom","Type":"Movie"},{"Id":"m1","Name":"Horror Films of the 80s","Type":"Movie"},{"Id":"m3","Name":"Neon Vigil","Type":"Movie"}]}"#);
    // What is so named leads, and nothing is listed twice.
    assert_eq!(Jellyfin::search("horror films", 5).unwrap().iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["latest:m1", "latest:m2", "latest:m3"]);
    assert_eq!(tv.requests().iter().map(|r| r.url.clone()).collect::<Vec<_>>(), [search_url("horror+films"), genres_url(), kind_url("Genres=Horror")]);

    // The genres are kept for a day, and a search that names none of them asks by name alone.
    tv.answer(&search_url("bloom"), r#"{"Items":[{"Id":"m2","Name":"Carrion Bloom","Type":"Movie"}]}"#);
    assert_eq!(Jellyfin::search("bloom", 5).unwrap().len(), 1);
    assert_eq!(tv.requests().len(), 4);

    // A year needs no list of genres, and with words that name no genre it is asked for alone.
    tv.answer(&search_url("films+from+2020"), r#"{"Items":[]}"#);
    tv.answer(&kind_url("Years=2020"), r#"{"Items":[{"Id":"m4","Name":"Static Bloom","Type":"Movie"}]}"#);
    assert_eq!(Jellyfin::search("films from 2020", 5).unwrap().len(), 1);
    tv.answer(&search_url("comedies+90%27s"), r#"{"Items":[]}"#);
    tv.answer(&kind_url("Genres=Comedy&Years=1990,1991,1992,1993,1994,1995,1996,1997,1998,1999"), r#"{"Items":[{"Id":"m5","Name":"Cinder Saints","Type":"Movie"}]}"#);
    assert_eq!(Jellyfin::search("comedies 90's", 5).unwrap().len(), 1);

    // Names that fill the answer leave nothing to ask by kind.
    tv.answer(&search_url("horror").replace("Limit=5", "Limit=2"), r#"{"Items":[{"Id":"a","Name":"Horror A","Type":"Movie"},{"Id":"b","Name":"Horror B","Type":"Movie"}]}"#);
    let asked = tv.requests().len();
    assert_eq!(Jellyfin::search("horror", 2).unwrap().len(), 2);
    assert_eq!(tv.requests().len(), asked + 1);

    // A search by kind that fails leaves what the names found.
    tv.answer(&search_url("2021"), r#"{"Items":[{"Id":"m6","Name":"2021 Vision","Type":"Movie"}]}"#);
    tv.answer_with("GET", &kind_url("Years=2021"), answer(503, ""));
    assert_eq!(Jellyfin::search("2021", 5).unwrap().len(), 1);

    // A day on the genres are read again, and a read that fails leaves the ones kept.
    tv.at(1_000_000 + GENRES_KEPT_MS).answer_with("GET", &genres_url(), answer(503, ""));
    tv.answer(&search_url("comedy"), r#"{"Items":[]}"#);
    tv.answer(&kind_url("Genres=Comedy"), r#"{"Items":[{"Id":"m5","Name":"Cinder Saints","Type":"Movie"}]}"#);
    assert_eq!(Jellyfin::search("comedy", 5).unwrap().len(), 1);
}

#[test]
fn a_server_that_lists_no_genres_yet_is_asked_again_soon() {
    let tv = signed_in();
    let asked = || tv.requests().iter().filter(|r| r.url == genres_url()).count();
    // A library still being read lists none, later it lists them, and a day on it lists none again.
    tv.at(1_000_000).answer(&genres_url(), r#"{"Items":[]}"#).answer(&genres_url(), GENRES).answer(&genres_url(), r#"{"Items":[]}"#);
    tv.answer(&search_url("horror"), r#"{"Items":[]}"#).answer(&kind_url("Genres=Horror"), r#"{"Items":[{"Id":"m2","Name":"Carrion Bloom","Type":"Movie"}]}"#);
    let found = || Jellyfin::search("horror", 5).unwrap().len();
    assert_eq!((found(), found(), asked()), (0, 0, 1));
    // Not a day later but a quarter of an hour, they are asked for again.
    tv.at(1_000_000 + GENRES_RETRY_MS);
    assert_eq!((found(), found(), asked()), (1, 1, 2));
    // The names kept before still serve, and the server is asked again soon.
    tv.at(1_000_000 + GENRES_RETRY_MS + GENRES_KEPT_MS);
    assert_eq!((found(), found(), asked()), (1, 1, 3));
    tv.at(1_000_000 + 2 * GENRES_RETRY_MS + GENRES_KEPT_MS);
    assert_eq!((found(), asked()), (1, 4));
}

#[test]
fn genres_that_cannot_be_read_are_not_asked_for_at_every_search() {
    let tv = signed_in();
    let asked = || tv.requests().iter().filter(|r| r.url == genres_url()).count();
    // The server fails three times, then lists them, then fails again.
    tv.at(1_000_000);
    for _ in 0..3 {
        tv.answer_with("GET", &genres_url(), answer(503, ""));
    }
    tv.answer(&genres_url(), GENRES).answer_with("GET", &genres_url(), answer(503, ""));
    tv.answer(&search_url("horror"), r#"{"Items":[]}"#).answer(&kind_url("Genres=Horror"), r#"{"Items":[{"Id":"m2","Name":"Carrion Bloom","Type":"Movie"}]}"#);
    let found = || Jellyfin::search("horror", 5).unwrap().len();
    // One failure may pass, so the next search asks again. After the second they are let be.
    assert_eq!((found(), asked()), (0, 1));
    assert_eq!((found(), found(), asked()), (0, 0, 2));
    // A quarter of an hour on they are asked for once more, and then again until the server answers.
    tv.at(1_000_000 + GENRES_RETRY_MS);
    assert_eq!((found(), found(), asked()), (0, 0, 3));
    tv.at(1_000_000 + 2 * GENRES_RETRY_MS);
    assert_eq!((found(), found(), asked()), (1, 1, 4));
    // A day later the read fails twice, and the names kept go on serving between tries.
    tv.at(1_000_000 + 2 * GENRES_RETRY_MS + GENRES_KEPT_MS);
    assert_eq!((found(), asked()), (1, 5));
    assert_eq!((found(), found(), asked()), (1, 1, 6));
    tv.at(1_000_000 + 3 * GENRES_RETRY_MS + GENRES_KEPT_MS);
    assert_eq!((found(), found(), asked()), (1, 1, 7));
}

#[test]
fn a_search_names_its_years_decades_and_genres() {
    let genres = || ["Comedy", "Horror", "Action & Adventure", "Sci-Fi & Fantasy", "Science Fiction", "TV Movie", "Music"].map(String::from).to_vec();
    let kind = |query: &str| kind_filter(query, genres);
    assert_eq!(kind("horror").as_deref(), Some("Genres=Horror"));
    assert_eq!(kind("best comedies").as_deref(), Some("Genres=Comedy"));
    assert_eq!(kind("action").as_deref(), Some("Genres=Action+%26+Adventure"));
    assert_eq!(kind("sci-fi").as_deref(), Some("Genres=Sci-Fi+%26+Fantasy%7CScience+Fiction"));
    assert_eq!(kind("science fiction").as_deref(), Some("Genres=Sci-Fi+%26+Fantasy%7CScience+Fiction"));
    assert_eq!(kind("horror movies").as_deref(), Some("Genres=Horror"));
    assert_eq!(kind("2020").as_deref(), Some("Years=2020"));
    assert_eq!(kind("horror 2020").as_deref(), Some("Genres=Horror&Years=2020"));
    assert_eq!(kind("movies from 2020").as_deref(), Some("Years=2020"));
    assert_eq!(kind("90s").as_deref(), Some("Years=1990,1991,1992,1993,1994,1995,1996,1997,1998,1999"));
    assert_eq!(kind("'90s"), kind("90s"));
    assert_eq!(kind("2010s horror").as_deref(), Some("Genres=Horror&Years=2010,2011,2012,2013,2014,2015,2016,2017,2018,2019"));
    assert_eq!(kind("20s").as_deref(), Some("Years=2020,2021,2022,2023,2024,2025,2026,2027,2028,2029"));
    // A title, half a genre's name, a number that is no year and a word that only looks like a decade name no kind.
    for query in ["static bloom", "fiction", "movies 1080", "musicals", "95s", "  "] {
        assert_eq!(kind(query), None, "{query}");
    }
    let genres = || ["Комедия", "Боевик и приключения", "НФ и Фэнтези", "Ужасы", "Драма"].map(String::from).to_vec();
    let kind = |query: &str| kind_filter(query, genres);
    let named = |genre: &str| Some(format!("Genres={}", sdk::url_encode_plus(genre)));
    assert_eq!(kind("комедии"), named("Комедия"));
    assert_eq!(kind("Боевики"), named("Боевик и приключения"));
    assert_eq!(kind("приключения"), named("Боевик и приключения"));
    assert_eq!(kind("фэнтези"), named("НФ и Фэнтези"));
    assert_eq!(kind("ужас"), named("Ужасы"));
    assert_eq!(kind("драмы"), named("Драма"));
    assert_eq!(kind("комедии и драмы").as_deref(), Some(format!("Genres={}%7C{}", sdk::url_encode_plus("Комедия"), sdk::url_encode_plus("Драма")).as_str()));
    // A year or a decade goes with a genre as Russian writes it.
    let dated = |genre: &str, years: &str| Some(format!("Genres={}&Years={years}", sdk::url_encode_plus(genre)));
    const NINETIES: &str = "1990,1991,1992,1993,1994,1995,1996,1997,1998,1999";
    for query in ["боевики 90-х", "боевики 1990-х годов", "Боевик 90-е", "боевики 90х", "боевики 90s"] {
        assert_eq!(kind(query), dated("Боевик и приключения", NINETIES), "{query}");
    }
    assert_eq!(kind("комедии 2020"), dated("Комедия", "2020"));
    assert_eq!(kind("комедия 2020 года"), dated("Комедия", "2020"));
    assert_eq!(kind("фильмы 90-х"), Some(format!("Years={NINETIES}")));
    // A title is no genre for a word it has in common with one.
    let genres = || ["Война", "История", "Приключения", "Фантастика", "Музыка", "Боевик и приключения", "War"].map(String::from).to_vec();
    let kind = |query: &str| kind_filter(query, genres);
    for title in ["звёздные войны", "Война миров", "Война и мир", "истории игрушек", "История игрушек", "приключения Электроника", "Чёрное зеркало"] {
        assert_eq!(kind(title), None, "{title}");
    }
    assert_eq!(kind("война"), named("Война"));
    assert_eq!(kind("истории"), named("История"));
    assert_eq!(kind("the war room"), named("War"));
    // Chinese writes a genre and a year together, with a word for a film after them.
    let genres = || ["科幻", "喜剧", "纪录", "动画"].map(String::from).to_vec();
    let kind = |query: &str| kind_filter(query, genres);
    for query in ["科幻", "科幻片", "科幻电影"] {
        assert_eq!(kind(query), named("科幻"), "{query}");
    }
    assert_eq!(kind("2020年的喜剧片"), dated("喜剧", "2020"));
    assert_eq!(kind("90年代喜剧"), dated("喜剧", NINETIES));
    assert_eq!(kind("1990年代的动画片"), dated("动画", NINETIES));
    let traditional = || ["動作", "恐怖", "紀錄"].map(String::from).to_vec();
    for (query, meant) in [("動作片", named("動作")), ("動作電影", named("動作")), ("紀錄片", named("紀錄")), ("90年代的恐怖片", dated("恐怖", NINETIES)), ("2020年恐怖電影", dated("恐怖", "2020"))] {
        assert_eq!(kind_filter(query, traditional), meant, "{query}");
    }
    assert_eq!((kind("图片"), kind("流浪地球"), kind("那些年")), (None, None, None));
    // Without other words the list of genres is not asked for.
    assert_eq!(kind_filter("1994", || panic!("not needed")).as_deref(), Some("Years=1994"));
}

#[test]
fn a_search_with_a_refused_sign_in_finds_nothing_and_leaves_the_sign_in_to_the_refresh() {
    let tv = signed_in();
    tv.set("username", "ann").set("password", "pw").keep("session_for", format!("{JF}\nann"));
    tv.answer_with("GET", &search_url("bloom"), answer(401, ""));
    assert_eq!(Jellyfin::search("bloom", 5).unwrap().len(), 0);
    assert_eq!(tv.requests().iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [search_url("bloom").as_str()]);
    for (key, value) in [("token", "tok"), ("user_id", "u1"), ("device_id", "tv-1")] {
        assert_eq!(tv.kept(key).as_deref(), Some(value.as_bytes()));
    }
    // A server having a bad moment is an error, and the sign-in is kept all the same.
    tv.answer_with("GET", &search_url("bear"), answer(503, ""));
    assert!(Jellyfin::search("bear", 5).is_err());
    assert_eq!(tv.kept("token").as_deref(), Some(&b"tok"[..]));
    drop(tv);

    // Without a kept sign-in a search asks nothing, and signs in neither way.
    for username in ["", "ann"] {
        let tv = sdk::testing::Host::of::<Jellyfin>();
        tv.set("server", JF).set("username", username).set("password", "pw");
        assert_eq!(Jellyfin::search("bloom", 5).unwrap().len(), 0);
        assert!(tv.requests().is_empty());
        assert_eq!((tv.kept("token"), tv.kept(QUICK_KEY)), (None, None));
    }
}

#[test]
fn what_was_searched_for_stays_out_of_the_log() {
    let tv = signed_in();
    tv.at(1_000_000).answer(&genres_url(), GENRES);
    tv.answer_with("GET", &search_url("bloom"), answer(503, ""));
    assert!(Jellyfin::search("bloom", 5).is_err());
    tv.answer(&search_url("horror+1987"), "not what was asked for");
    assert!(Jellyfin::search("horror 1987", 5).is_err());
    tv.answer(&search_url("comedy+1994"), r#"{"Items":[]}"#);
    tv.answer_with("GET", &kind_url("Genres=Comedy&Years=1994"), answer(503, ""));
    assert!(Jellyfin::search("comedy 1994", 5).unwrap().is_empty());
    let logs = tv.logs();
    assert_eq!(logs.iter().filter(|line| line.starts_with("warn: HTTP 503 for a search by")).count(), 2, "{logs:?}");
    assert!(logs.iter().any(|line| line.starts_with("warn: unexpected response for a search by name")), "{logs:?}");
    for word in ["bloom", "horror", "1987", "omedy", "1994"] {
        assert!(!logs.iter().any(|line| line.contains(word)), "{word} in {logs:?}");
    }
}

#[test]
fn an_item_has_no_picture_where_the_server_has_none() {
    let s = Session { server: JF.into(), token: "t".into(), user_id: "u".into(), device_id: "tv-1".into(), latest_excludes: Vec::new(), app: App::Jellyfin };
    let bare_film: MediaItem = serde_json::from_str(r#"{"Id":"m1","Name":"Bare","Type":"Movie","ImageTags":{}}"#).unwrap();
    let bare_episode: MediaItem = serde_json::from_str(r#"{"Id":"e1","Name":"Bare","Type":"Episode","SeriesId":"s1"}"#).unwrap();
    for item in [s.latest_item(&bare_film), s.favourite_item(&bare_film, 1), s.resume_item(&bare_film), s.latest_item(&bare_episode), s.resume_item(&bare_episode)] {
        assert_eq!((item.poster.as_deref(), item.thumbnail.as_deref()), (None, None), "{}", item.id);
    }
    let film: MediaItem = serde_json::from_str(r#"{"Id":"m1","Name":"Film","Type":"Movie","ImageTags":{"Primary":"x"}}"#).unwrap();
    let episode: MediaItem = serde_json::from_str(r#"{"Id":"e1","Name":"One","Type":"Episode","SeriesId":"s1","SeriesPrimaryImageTag":"y","ImageTags":{"Primary":"z"}}"#).unwrap();
    for item in [s.latest_item(&film), s.favourite_item(&film, 1), s.resume_item(&film)] {
        assert_eq!(item.poster.as_deref(), Some(format!("{JF}/Items/m1/Images/Primary?maxHeight=600&quality=90&format=jpg").as_str()), "{}", item.id);
    }
    for item in [s.latest_item(&episode), s.resume_item(&episode)] {
        assert_eq!(item.poster.as_deref(), Some(format!("{JF}/Items/s1/Images/Primary?maxHeight=600&quality=90&format=jpg").as_str()), "{}", item.id);
    }
    assert_eq!(s.resume_item(&episode).thumbnail.as_deref(), Some(format!("{JF}/Items/e1/Images/Primary?maxWidth=960&quality=90&format=jpg").as_str()));
    // An episode with no show has its own picture as its poster.
    let alone: MediaItem = serde_json::from_str(r#"{"Id":"e2","Name":"Two","Type":"Episode","ImageTags":{"Primary":"z"}}"#).unwrap();
    assert_eq!(s.latest_item(&alone).poster.as_deref(), Some(format!("{JF}/Items/e2/Images/Primary?maxHeight=600&quality=90&format=jpg").as_str()));
}

#[test]
fn a_device_id_comes_from_the_tvs_chance_and_one_kept_stays() {
    let tv = sdk::testing::Host::of::<Jellyfin>();
    tv.at(1_767_225_600_000);
    let id = device_id();
    let hex = id.strip_prefix("lounge-").unwrap();
    assert!(hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
    assert_eq!(tv.kept("device_id"), Some(id.clone().into_bytes()));
    assert_eq!(device_id(), id);
    drop(tv);

    // An id made before is used as it is, so the sign-in made with it stays good.
    let tv = sdk::testing::Host::of::<Jellyfin>();
    tv.keep("device_id", "lounge-19b7a1c2d3e");
    assert_eq!(device_id(), "lounge-19b7a1c2d3e");
    drop(tv);

    // A Lounge with no chance to give still gets an id.
    let tv = sdk::testing::Host::of::<Jellyfin>();
    tv.lounge(None).at(1_767_225_600_000);
    assert_eq!(device_id(), format!("lounge-{:x}", 1_767_225_600_000i64));
}

#[test]
fn an_episode_found_by_search_has_no_year_of_its_own() {
    let tv = signed_in();
    tv.answer(
        &format!("{JF}/Users/u1/Items?searchTerm=bear&Recursive=true&IncludeItemTypes=Movie,Series,Episode&Limit=5&Fields=Overview,Genres,SeriesInfo&EnableTotalRecordCount=false"),
        &format!(r#"{{"Items":[{FIFTH},{{"Id":"s1","Name":"The Bear","Type":"Series","ProductionYear":2022}}]}}"#),
    );
    let found = Jellyfin::search("bear", 5).unwrap();
    assert_eq!(found.iter().map(|it| (it.id.as_str(), it.year)).collect::<Vec<_>>(), [("latest:e5", None), ("latest:s1", Some(2022))]);
}

#[test]
fn a_quick_connect_sign_in_outlives_a_server_that_is_being_updated() {
    let (user, info) = (format!("{JF}/Users/u1"), format!("{JF}/System/Info/Public"));
    let kept_after = |said: sdk::HttpResponse, about_itself: sdk::HttpResponse| {
        let tv = signed_in();
        tv.answer_with("GET", &user, said).answer_with("GET", &info, about_itself);
        let connected = Session::connect(false);
        (connected.is_err(), tv.kept("token").is_some())
    };
    let jellyfin = || answer(200, r#"{"Id":"s1","Version":"10.11.0"}"#);
    // A proxy with nothing behind it, a page of the proxy's own, and a firewall.
    assert_eq!(kept_after(answer(404, "404 page not found"), answer(404, "404 page not found")), (true, true));
    assert_eq!(kept_after(answer(404, ""), answer(200, "<html>Back soon</html>")), (true, true));
    assert_eq!(kept_after(answer(403, ""), jellyfin()), (true, true));
    // Jellyfin itself says the user is gone, or turns the token down.
    assert_eq!(kept_after(answer(404, r#""User not found""#), jellyfin()), (false, false));
    assert_eq!(kept_after(answer(401, ""), jellyfin()), (false, false));
}

#[test]
fn the_newest_stand_in_the_servers_order_and_a_show_is_as_new_as_its_newest_episode() {
    let tv = signed_in();
    serve_refresh(&tv, "", "");
    let now = parse_iso8601("2026-12-20T00:00:00Z").unwrap();
    tv.answer(&format!("{JF}/Users/u1/Views"), r#"{"Items":[{"Id":"lm","Name":"Movies","CollectionType":"movies"}]}"#).answer(
        &latest_in(""),
        r#"[{"Id":"s1","Name":"Slow Horses","Type":"Series","DateCreated":"2022-04-01T00:00:00Z","DateLastMediaAdded":"2026-12-19T00:00:00Z"},
            {"Id":"m1","Name":"Arrival","Type":"Movie","DateCreated":"2026-12-18T00:00:00Z"},
            {"Id":"m2","Name":"Brazil","Type":"Movie","DateCreated":"2026-10-01T00:00:00Z"}]"#,
    );
    let shown = Jellyfin::refresh(&RefreshContext { now_ms: now, ..Default::default() }).unwrap();
    assert_eq!(shown.iter().map(|it| (it.title.as_str(), it.is_new)).collect::<Vec<_>>(), [("Slow Horses", true), ("Arrival", true), ("Brazil", false)]);
    assert!(shown.is_sorted_by(|a, b| a.weight > b.weight), "{:?}", shown.iter().map(|it| it.weight).collect::<Vec<_>>());
}

#[test]
fn signed_out_it_asks_for_a_quick_connect_code_and_sends_the_old_token_nowhere() {
    let tv = signed_in();
    tv.keep(LIBRARIES_KEY, r#"{"owner":"http://jf:8096\nu1","libraries":[]}"#).keep(NEXT_LIBRARY_KEY, "l2").keep(lounge_mediabrowser::GENRES_KEY, "{}");
    assert!(Session::kept().is_ok());
    assert!(tv.sign_out());
    for key in ["token", "user_id", "session_for", LIBRARIES_KEY, NEXT_LIBRARY_KEY, lounge_mediabrowser::GENRES_KEY] {
        assert_eq!(tv.kept(key), None, "{key}");
    }
    // This TV keeps the name the server knows it by.
    assert_eq!(tv.kept("device_id").as_deref(), Some(&b"tv-1"[..]));
    // A mark and a search find no sign-in and ask nothing.
    assert!(Jellyfin::told(&[word(Deed::Watched, "resume:e4")]).unwrap_err().contains("no sign-in in use"));
    assert!(Jellyfin::search("alien", 10).unwrap().is_empty());
    assert!(tv.requests().is_empty());
    // With no username in the settings the refresh starts Quick Connect over.
    tv.answer_with("POST", &format!("{JF}/QuickConnect/Initiate"), answer(200, r#"{"Authenticated":false,"Secret":"0123abcd","Code":"482913"}"#));
    let said = Jellyfin::refresh(&tv.context()).unwrap_err();
    assert!(said.contains("482913"), "{said}");
    assert_eq!(tv.requests().len(), 1);
    assert!(!tv.requests()[0].headers.values().any(|value| value.contains("tok")));
    assert!(tv.kept(QUICK_KEY).is_some() && tv.kept("token").is_none());
}

#[test]
fn signed_out_with_a_username_and_password_in_the_settings_it_signs_in_with_them_again() {
    let tv = sdk::testing::Host::of::<Jellyfin>();
    tv.set("server", JF).set("username", "ann").set("password", "pw").keep("session_for", format!("{JF}\nann")).keep("token", "tok").keep("user_id", "u1").keep("device_id", "tv-1");
    assert!(tv.sign_out());
    tv.answer_with("POST", &format!("{JF}/Users/AuthenticateByName"), answer(200, r#"{"User":{"Name":"ann","Id":"u1"},"AccessToken":"fresh","ServerId":"s1"}"#));
    let session = Session::connect(true).unwrap().unwrap();
    assert_eq!((session.token.as_str(), tv.kept("token").as_deref(), tv.requests().len()), ("fresh", Some(&b"fresh"[..]), 1));
    assert_eq!(tv.kept("session_for"), Some(format!("{JF}\nann").into_bytes()));
}
