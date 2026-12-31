use super::*;

#[test]
fn plays_are_grouped_by_what_they_came_from_newest_first() {
    let page: Page<Play> = serde_json::from_str(
        r#"{"items":[
                {"played_at":"2026-11-09T08:00:00Z","context":{"type":"playlist","uri":"spotify:playlist:p1"},"track":{"name":"A","album":{"id":"a1","name":"Album One","uri":"spotify:album:a1","images":[{"url":"https://i.scdn.co/a1-300","width":300},{"url":"https://i.scdn.co/a1","width":640}],"artists":[{"name":"Band"}]}}},
                {"played_at":"2026-11-09T07:00:00Z","context":{"type":"album","uri":"spotify:album:a1"},"track":{"name":"B","album":{"id":"a1","name":"Album One","uri":"spotify:album:a1","images":[{"url":"https://i.scdn.co/a1","width":640}],"artists":[{"name":"Band"},{"name":"Guest"}]}}},
                {"played_at":"2026-11-09T09:00:00Z","context":{"type":"playlist","uri":"spotify:playlist:p1"},"track":{"name":"C","album":{"uri":"spotify:album:a2","name":"Two"}}},
                {"played_at":"2026-11-08T09:00:00Z","context":null,"track":{"name":"D","album":{"id":"a3","name":"Alone","uri":"spotify:album:a3","artists":null,"images":null}}},
                {"played_at":"2026-11-08T10:00:00Z","context":{"type":"artist","uri":"spotify:artist:x1"},"track":{"name":"E","album":{"uri":"spotify:album:a4"}}},
                {"played_at":"2026-11-08T11:00:00Z","context":{"type":"collection","uri":"spotify:user:me:collection"},"track":null},
                null]}"#,
    )
    .unwrap();
    let listened = listened_to(page.present());
    let uris: Vec<&str> = listened.iter().map(|l| l.uri.as_str()).collect();
    assert_eq!(uris, ["spotify:playlist:p1", "spotify:album:a1", "spotify:user:me:collection", "spotify:artist:x1", "spotify:album:a3"]);
    assert_eq!(listened[0].last_played_ms, parse_iso8601("2026-11-09T09:00:00Z").unwrap());
    assert!(listened[0].album.is_none());
    assert_eq!(listened[1].album.as_ref().map(|a| a.artist_names()), Some("Band, Guest".into()));

    let mut contexts = Contexts::default();
    contexts.known.insert("spotify:playlist:p1".into(), KnownContext { name: "Morning".into(), subtitle: Some("Me, 42 songs".into()), image: Some("https://mosaic.scdn.co/p1".into()), fetched_ms: 1, refused: false });
    contexts.known.insert("spotify:artist:x1".into(), KnownContext { fetched_ms: 1, refused: true, ..Default::default() });
    let playlist = contexts.item_for(&listened[0], 5).unwrap();
    assert_eq!((playlist.id.as_str(), playlist.title.as_str(), playlist.subtitle.as_deref()), ("recent:spotify:playlist:p1", "Morning", Some("Me, 42 songs")));
    assert_eq!(playlist.action.view.as_deref(), Some("spotify:playlist:p1"));
    assert_eq!(playlist.action.fallback_launch.as_deref(), Some(APP_PACKAGE));
    assert_eq!(playlist.logo.as_deref(), Some("https://mosaic.scdn.co/p1"));
    let album = contexts.item_for(&listened[1], 4).unwrap();
    assert_eq!((album.title.as_str(), album.subtitle.as_deref(), album.thumbnail.as_deref()), ("Album One", Some("Band, Guest"), Some("https://i.scdn.co/a1")));
    assert!(contexts.item_for(&listened[2], 3).is_none(), "liked songs wait for their count");
    assert!(contexts.item_for(&listened[3], 2).is_none(), "an artist Spotify refused has no tile");
    assert_eq!(contexts.item_for(&listened[4], 1).unwrap().title, "Alone");
}

#[test]
fn the_cache_asks_again_after_a_week_or_a_day_when_refused() {
    let mut c = Contexts { now_ms: 10 * DAY_MS, ..Default::default() };
    assert!(c.is_due("spotify:playlist:x"));
    c.known.insert("spotify:playlist:x".into(), KnownContext { fetched_ms: 4 * DAY_MS, ..Default::default() });
    assert!(!c.is_due("spotify:playlist:x"));
    c.known.insert("spotify:playlist:x".into(), KnownContext { fetched_ms: 2 * DAY_MS, ..Default::default() });
    assert!(c.is_due("spotify:playlist:x"));
    c.known.insert("spotify:playlist:y".into(), KnownContext { fetched_ms: 9 * DAY_MS + 1, refused: true, ..Default::default() });
    assert!(!c.is_due("spotify:playlist:y"));
    c.known.insert("spotify:playlist:y".into(), KnownContext { fetched_ms: 8 * DAY_MS, refused: true, ..Default::default() });
    assert!(c.is_due("spotify:playlist:y"));
    let page: Page<Playlist> = serde_json::from_str(r#"{"items":[{"id":"p1","name":"Morning","uri":"spotify:playlist:p1","images":null,"owner":{"display_name":"Me"},"items":{"total":42}}]}"#).unwrap();
    c.learn_playlists(&page.present(), 10 * DAY_MS);
    assert_eq!(c.known["spotify:playlist:p1"].subtitle.as_deref(), Some("Me, 42 songs"));
}

#[test]
fn playlists_albums_and_shows_become_tiles_despite_nulls() {
    let page: Page<Playlist> = serde_json::from_str(
        r#"{"items":[{"id":"p1","name":"Morning","uri":"spotify:playlist:p1","images":[{"url":"https://mosaic.scdn.co/640/p1","width":640}],"owner":{"display_name":"Me"},"tracks":{"total":1}},null,{"id":"","name":"","uri":""}]}"#,
    )
    .unwrap();
    let items: Vec<Item> = page.present().into_iter().enumerate().filter_map(|(i, p)| playlist_item(p, 2 - i as i32)).collect();
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].id.as_str(), items[0].subtitle.as_deref(), items[0].row.as_deref()), ("playlist:p1", Some("Me, 1 song"), Some("playlists")));
    assert_eq!(playlist_subtitle(None, None), "Playlist");
    assert_eq!(playlist_subtitle(None, Some(2)), "2 songs");

    let saved: Page<SavedAlbum> = serde_json::from_str(r#"{"items":[{"added_at":"2026-11-08T10:00:00Z","album":{"id":"a1","name":"Album One","uri":"spotify:album:a1","images":[{"url":"https://i.scdn.co/a1","width":640}],"artists":[{"name":"Band"}]}}]}"#).unwrap();
    let album = album_item(saved.present().into_iter().next().unwrap(), 1).unwrap();
    assert_eq!((album.id.as_str(), album.subtitle.as_deref(), album.is_new, album.row.as_deref()), ("album:a1", Some("Band"), false, Some("albums")));
    assert_eq!(album.added_ms, parse_iso8601("2026-11-08T10:00:00Z"));

    let shows: Page<SavedShow> = serde_json::from_str(r#"{"items":[{"added_at":"2026-01-01T00:00:00Z","show":{"id":"s1","name":"A Show","uri":"spotify:show:s1","total_episodes":120,"images":[{"url":"https://i.scdn.co/s1","width":640}]}}]}"#).unwrap();
    let show = show_item(shows.present().into_iter().next().unwrap(), 1).unwrap();
    assert_eq!((show.id.as_str(), show.subtitle.as_deref(), show.action.view.as_deref()), ("show:s1", Some("120 episodes"), Some("spotify:show:s1")));
    assert_eq!(largest(&[ImageRef { url: "https://first".into(), width: None }, ImageRef { url: "https://second".into(), width: None }]).as_deref(), Some("https://first"));
    assert_eq!(largest(&[ImageRef { url: "http://insecure".into(), width: Some(900) }, ImageRef { url: "https://ok".into(), width: Some(64) }]).as_deref(), Some("https://ok"));
    let nothing: Page<Playlist> = serde_json::from_str(r#"{"items":null}"#).unwrap();
    assert!(nothing.present().is_empty());
}

#[test]
fn the_pasted_address_gives_up_its_code() {
    assert_eq!(pasted_code("http://127.0.0.1:8888/callback?code=AQB-xyz_123&state=s"), Pasted::Code("AQB-xyz_123".into()));
    assert_eq!(pasted_code("  127.0.0.1:8888/callback?code=AQB\n"), Pasted::Code("AQB".into()));
    assert_eq!(pasted_code("AQB-xyz_123"), Pasted::Code("AQB-xyz_123".into()));
    assert_eq!(pasted_code("http://127.0.0.1:8888/callback?error=access_denied"), Pasted::Declined);
    assert_eq!(pasted_code("http://127.0.0.1:8888/callback"), Pasted::Nothing);
    assert_eq!(pasted_code("   "), Pasted::Nothing);
}

#[test]
fn the_sign_in_link_carries_a_pkce_challenge() {
    // RFC 7636's own example.
    assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    assert_eq!(base64url(b"a"), "YQ");
    let url = authorize_url("abc123", "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
    assert!(url.starts_with("https://accounts.spotify.com/authorize?response_type=code&client_id=abc123&scope=user-read-recently-played%20"));
    assert!(url.contains("&redirect_uri=http%3A%2F%2F127.0.0.1%3A8888%2Fcallback&code_challenge_method=S256&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&show_dialog=true"));
    assert!(instruction("abc123", "v", true).starts_with("Spotify ends every sign-in after six months, so it is time to sign in again. Sign in on your phone: in the phone companion open Plugins"));
    // The host cuts an address with a scheme down to its path and keeps 1000 bytes of an error.
    let said = instruction("0123456789abcdef0123456789abcdef", "v", true);
    assert!(!said.contains("://"), "{said}");
    assert!(said.contains(" or open accounts.spotify.com/authorize?response_type=code&client_id=0123456789abcdef0123456789abcdef&scope="), "{said}");
    assert!(said.contains("&show_dialog=true. After you agree"), "{said}");
    assert!(said.len() + "That sign-in address did not work; a code is good for a few minutes and once. ".len() < 1000);
    let t: TokenAnswer = serde_json::from_str(r#"{"access_token":"BQ","token_type":"Bearer","scope":"user-read-recently-played","expires_in":3600,"refresh_token":"AQ"}"#).unwrap();
    assert_eq!((t.access_token.as_str(), t.refresh_token.as_deref(), t.expires_in), ("BQ", Some("AQ"), 3600));
    let token = Token { access: "a".into(), refresh: "r".into(), expires_ms: 0, client_id: "c".into(), signed_in_ms: 0 };
    assert_eq!(token.days_left(100 * DAY_MS), None);
    let token = Token { signed_in_ms: 10 * DAY_MS, ..token };
    assert_eq!(token.days_left(100 * DAY_MS), Some(92));
}

#[test]
fn spotifys_refusals_are_read_as_text_or_json() {
    assert_eq!(refused_why("Check settings on https://developer.spotify.com/dashboard, the user may not be registered."), "Spotify's app is in development mode and this account is not on its list. Add the account under User Management in the app's dashboard.");
    assert_eq!(refused_why("Active premium subscription required for the owner of the app"), "Spotify needs the account that made the app to have Premium. Make the app with a Premium account, then paste its Client ID in the plugin's settings.");
    assert_eq!(refused_why(r#"{"error":{"status":403,"message":"Forbidden"}}"#), "Spotify refused the request. Check the app in the developer dashboard.");
    assert_eq!(refused_why(""), "Spotify refused the request. Check the app in the developer dashboard.");
    assert_eq!(refused_why(r#"{"error":{"status":403,"message":"Insufficient client scope"}}"#), NARROW_SIGN_IN);
}

#[test]
fn pasted_links_become_uris_in_order() {
    let links = parse_links("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc\nspotify:album:4aawyAB9vmqN3uQ7FjRGTy, https://open.spotify.com/intl-de/artist/0OdUWJ0sBjDrqHygGUXeCF\nhttps://open.spotify.com/show/5CfCWKI5pZ28U0uOzXkDHe https://example.com/x spotify:track:11dFghVXANMlKmJXsNCbNl spotify:playlist:37i9dQZF1DXcBWIGoYBM5M");
    assert_eq!(links, ["spotify:playlist:37i9dQZF1DXcBWIGoYBM5M", "spotify:album:4aawyAB9vmqN3uQ7FjRGTy", "spotify:artist:0OdUWJ0sBjDrqHygGUXeCF", "spotify:show:5CfCWKI5pZ28U0uOzXkDHe", "spotify:track:11dFghVXANMlKmJXsNCbNl"]);
    assert_eq!(kind_word("spotify:show:x"), "Podcast");
    assert_eq!(parse_links("spotify:album:a1，spotify:show:b2"), ["spotify:album:a1", "spotify:show:b2"]);
    let mut picks = Picks::default();
    picks.known.insert("spotify:album:a".into(), KnownPick { title: "An Album".into(), image: Some("https://i.scdn.co/a".into()), fetched_ms: 5, refused: false });
    picks.known.insert("spotify:album:gone".into(), KnownPick { title: "Old".into(), image: None, fetched_ms: 5, refused: false });
    // Off the TV every fetch fails, so only what is already known becomes a tile.
    let items = picks.items_for(&["spotify:playlist:new".to_string(), "spotify:album:a".to_string()], 6);
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].id.as_str(), items[0].title.as_str(), items[0].subtitle.as_deref(), items[0].weight), ("pick:spotify:album:a", "An Album", Some("Album"), 1));
    assert!(!picks.known.contains_key("spotify:album:gone"));
}

#[test]
fn a_pause_says_how_long_it_may_be_before_the_plugin_asks_again() {
    let minutes = |n: i64| n * 60_000;
    assert_eq!((pause_of(0), pause_of(minutes(14))), (PAUSE, PAUSE));
    assert_eq!((pause_of(minutes(15)), pause_of(minutes(44))), (PAUSE_OF_AN_HOUR, PAUSE_OF_AN_HOUR));
    assert_eq!((pause_of(minutes(45)), pause_of(minutes(24 * 60))), (LONG_PAUSE, LONG_PAUSE));

    // Spotify asks for six hours, and the refreshes after that say how the wait stands.
    let tv = sdk::testing::Host::of::<Spotify>();
    let now = 1_767_225_600_000;
    let token = Token { access: "t".into(), refresh: "r".into(), expires_ms: i64::MAX, client_id: "c".into(), signed_in_ms: now };
    tv.at(now).set("client_id", "c").keep(TOKEN_KEY, serde_json::to_string(&token).unwrap());
    let wait = sdk::HttpResponse { status: 429, headers: [("Retry-After".to_string(), (6 * 3600).to_string())].into(), ..Default::default() };
    tv.answer_with("GET", &format!("{API}/me/playlists?limit=50"), wait);
    let refresh = || <Spotify as sdk::Plugin>::refresh(&tv.context()).unwrap_err();
    assert_eq!(refresh(), LONG_PAUSE);
    assert_eq!(tv.requests().len(), 1);
    tv.at(now + minutes(5 * 60 + 30));
    assert_eq!(refresh(), PAUSE_OF_AN_HOUR);
    tv.at(now + minutes(5 * 60 + 50));
    assert_eq!(refresh(), PAUSE);
    // Nothing is asked of Spotify while the pause lasts.
    assert_eq!(tv.requests().len(), 1);
    tv.at(now + minutes(6 * 60));
    assert_eq!(refresh(), LONG_PAUSE);
    assert_eq!(tv.requests().len(), 2);
}

#[test]
fn errors_say_what_to_do() {
    // Off the TV there is no host, so a fetch fails as an unreachable service would.
    let mut client = Client { client_id: "c".into(), token: Token { access: "t".into(), refresh: "r".into(), expires_ms: i64::MAX, client_id: "c".into(), signed_in_ms: 0 }, now_ms: 0, paused: false };
    assert_eq!(client.get_json::<Page<Playlist>>("/me/playlists").err().as_deref(), Some("Spotify didn't answer. Check the TV's internet connection, then try again."));
    client.paused = true;
    assert_eq!(client.get_json::<Page<Playlist>>("/me/playlists").err().as_deref(), Some(PAUSE));
    assert!(Account::connect(0).unwrap().is_none());
    assert_eq!(<Spotify as sdk::Plugin>::refresh(&RefreshContext::default()), Ok(Vec::new()));
    let manifest = <Spotify as sdk::Plugin>::manifest();
    assert!(manifest.settings.iter().all(|s| !s.required));
    assert!(manifest.fetch_hosts.iter().any(|h| h == "open.spotify.com"));
}

#[test]
fn with_nothing_pasted_and_no_account_nothing_is_left_on_show() {
    let tv = sdk::testing::Host::of::<Spotify>();
    let noted = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    // An error here would leave what the links brought on the home.
    assert_eq!(<Spotify as sdk::Plugin>::refresh(&tv.context()), Ok(Vec::new()));
    assert_eq!(noted().as_deref(), Some("Nothing to show yet. Paste some Spotify links, or a Client ID for your account, in the plugin's settings."));
    tv.set("links", "https://open.spotify.com/album/4aawyAB9vmqN3uQ7FjRGTy");
    let _ = <Spotify as sdk::Plugin>::refresh(&tv.context());
    assert_eq!(noted(), None);
}

#[test]
fn signed_out_it_offers_the_sign_in_link_and_does_not_try_the_address_pasted_before() {
    let tv = sdk::testing::Host::of::<Spotify>();
    let now = 1_767_225_600_000;
    tv.at(now).set("client_id", "c").set("code", "http://127.0.0.1:8888/callback?code=AQB-old");
    assert!(!tv.sign_out());
    let token = Token { access: "t".into(), refresh: "r".into(), expires_ms: i64::MAX, client_id: "c".into(), signed_in_ms: now };
    tv.keep(TOKEN_KEY, serde_json::to_string(&token).unwrap()).keep(USED_CODE_KEY, "AQB-old").keep(PICKS_KEY, "{}");
    assert!(tv.sign_out());
    assert_eq!(tv.kept(TOKEN_KEY), None);
    assert!(tv.kept(USED_CODE_KEY).is_some() && tv.kept(PICKS_KEY).is_some());
    // The code that made the old sign-in is spent, so nothing is asked of Spotify with it.
    let said = <Spotify as sdk::Plugin>::refresh(&tv.context()).unwrap_err();
    assert!(said.contains("accounts.spotify.com/authorize") && !said.contains("six months"), "{said}");
    assert!(tv.requests().is_empty());
    // A pause Spotify asked for does not hide the link, which asks it nothing. It still holds
    // back the new code, which does.
    tv.keep(PAUSE_KEY, (now + 3_600_000).to_string());
    assert!(<Spotify as sdk::Plugin>::refresh(&tv.context()).unwrap_err().contains("accounts.spotify.com/authorize"));
    tv.set("code", "http://127.0.0.1:8888/callback?code=AQB-new");
    assert_eq!(<Spotify as sdk::Plugin>::refresh(&tv.context()).unwrap_err(), pause_of(3_600_000));
    assert!(tv.requests().is_empty());
    tv.keep(PAUSE_KEY, "0");
    // An address pasted after signing in again is a new code, and is taken.
    tv.set("code", "http://127.0.0.1:8888/callback?code=AQB-new");
    tv.answer_with("POST", &format!("{ACCOUNTS}/api/token"), sdk::HttpResponse { status: 200, body: r#"{"access_token":"t2","refresh_token":"r2","expires_in":3600}"#.into(), ..Default::default() });
    let client = Account::connect(now).unwrap().unwrap();
    assert_eq!((client.token.access.as_str(), tv.kept(USED_CODE_KEY).as_deref()), ("t2", Some(&b"AQB-new"[..])));
}
