use super::*;

const WATCHING: &str = r#"{"shows":[
      {"added_to_watchlist_at":"2025-02-24T23:55:13Z","last_watched_at":"2026-11-02T20:10:00Z","status":"watching","last_watched":"S02E03",
       "next_to_watch":"S02E04","next_to_watch_info":{"title":"Honeydew","season":2,"episode":4,"date":"2026-11-05T02:00:00Z"},
       "watched_episodes_count":11,"total_episodes_count":18,"not_aired_episodes_count":0,
       "show":{"title":"The Bear","poster":"24/24273cee77f9d9f","year":2022,"ids":{"simkl":1390,"slug":"the-bear","imdb":"tt14452776","tmdb":"136315"}}},
      {"status":"watching","last_watched_at":"2026-10-01T00:00:00Z","next_to_watch":null,"watched_episodes_count":73,"total_episodes_count":73,
       "show":{"title":"Game of Thrones","poster":"57/5742576cd8f59fcb0","year":2011,"ids":{"simkl":17465}}},
      {"status":"watching","next_to_watch":"S01E02","show":{"title":"  ","ids":{"simkl":5}}}
    ]}"#;

#[test]
fn a_watching_list_keeps_the_next_episode() {
    let page: ListPage = serde_json::from_str(WATCHING).unwrap();
    let bucket = Bucket { kind: TitleKind::Show, status: Status::Watching };
    let titles: Vec<Title> = page.shows.unwrap().iter().filter_map(|r| Title::from_row(r, bucket)).collect();
    assert_eq!(titles.len(), 2);
    let bear = &titles[0];
    assert_eq!((bear.id, bear.title.as_str()), (1390, "The Bear"));
    let next = bear.next.as_ref().unwrap();
    assert_eq!((next.season, next.episode, next.title.as_deref()), (Some(2), 4, Some("Honeydew")));
    assert_eq!(next.date_ms, parse_iso8601("2026-11-05T02:00:00Z"));
    assert_eq!(bear.last_watched_ms, parse_iso8601("2026-11-02T20:10:00Z"));
    assert!(titles[1].next.is_none());
    // Without the detail, the code alone names the episode.
    assert_eq!(parse_next("S02E04"), Some((Some(2), 4)));
    assert_eq!(parse_next("E12"), Some((None, 12)));
    assert_eq!(parse_next("s3e10"), Some((Some(3), 10)));
    assert_eq!(parse_next("soon"), None);
    let open = |t: &str| Action::search(t);
    let now = parse_iso8601("2026-11-10T00:00:00Z").unwrap();
    let item = up_next_item(bear, next, Art { fanart: Some("65/651708e80d87bb93".into()), ..Default::default() }, 12, now, &open);
    assert_eq!(item.id, "next:1390");
    assert_eq!(item.subtitle.as_deref(), Some("Honeydew"));
    assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("2"), Some("4")));
    assert!(item.is_new);
    assert_eq!(item.poster.as_deref(), Some("https://simkl.in/posters/24/24273cee77f9d9f_m.webp"));
    assert_eq!(item.thumbnail.as_deref(), Some("https://simkl.in/fanart/65/651708e80d87bb93_mobile.webp"));
    assert_eq!(item.action.search.as_deref(), Some("The Bear"));
}

#[test]
fn anime_count_episodes_straight_through() {
    let anime: ListPage = serde_json::from_str(r#"{"anime":[{"added_to_watchlist_at":"2026-11-08T00:13:09Z","last_watched_at":"2026-11-09T00:13:09Z","status":"watching","next_to_watch":"E05",
            "next_to_watch_info":{"title":"Ballad of Fallen Angels","episode":5,"date":"1998-05-01T00:00:00Z"},
            "watched_episodes_count":4,"total_episodes_count":26,"show":{"title":"Cowboy Bebop","poster":"36/36842f1bceb6b39","year":1998,"ids":{"simkl":37089,"mal":"1"}},"anime_type":"tv"}]}"#).unwrap();
    let t = Title::from_row(&anime.anime.unwrap()[0], Bucket { kind: TitleKind::Anime, status: Status::Watching }).unwrap();
    assert_eq!(t.anime_type.as_deref(), Some("tv"));
    let next = t.next.as_ref().unwrap();
    assert_eq!((next.season, next.episode), (None, 5));
    let open = |t: &str| tv_search_action(t);
    let item = up_next_item(&t, next, Art::default(), 3, 0, &open);
    assert_eq!((item.season, item.episode.as_deref()), (None, Some("5")));
    assert_eq!(item.subtitle.as_deref(), Some("Episode 5, Ballad of Fallen Angels"));
    assert!(!item.is_new);
    // A season Simkl still sends for an anime is left out all the same.
    let with_season: ListPage = serde_json::from_str(r#"{"anime":[{"status":"watching","next_to_watch":"S01E1100","next_to_watch_info":{"season":1,"episode":1100},"show":{"title":"One Piece","ids":{"simkl":40}}}]}"#).unwrap();
    let op = Title::from_row(&with_season.anime.unwrap()[0], Bucket { kind: TitleKind::Anime, status: Status::Watching }).unwrap();
    assert_eq!(op.next.as_ref().map(|n| (n.season, n.episode)), Some((None, 1100)));
}

#[test]
fn films_and_plans() {
    let now = parse_iso8601("2026-11-10T00:00:00Z").unwrap();
    let open = |t: &str| tv_search_action(t);
    let anime: ListPage = serde_json::from_str(r#"{"anime":[{"added_to_watchlist_at":"2026-11-08T00:13:09Z","status":"plantowatch","next_to_watch":"E01",
            "show":{"title":"Cowboy Bebop","poster":"36/36842f1bceb6b39","year":1998,"ids":{"simkl":37089}},"anime_type":"tv"}]}"#).unwrap();
    let t = Title::from_row(&anime.anime.unwrap()[0], Bucket { kind: TitleKind::Anime, status: Status::PlanToWatch }).unwrap();
    let item = planned_item(&t, now, 3, &open);
    assert_eq!(item.id, "plan:37089");
    assert_eq!(item.subtitle.as_deref(), Some("1998, Anime"));
    assert!(item.is_new);
    assert_eq!(item.action.view.as_deref(), Some("intent:#Intent;action=android.search.action.GLOBAL_SEARCH;S.query=Cowboy%20Bebop;end"));
    assert_eq!(listed_item(&t, &open).id, "found:37089");

    let movies: ListPage = serde_json::from_str(r#"{"movies":[{"added_to_watchlist_at":"2026-04-10T20:13:02Z","status":"plantowatch","watched_episodes_count":0,"total_episodes_count":0,
            "movie":{"title":"The Godfather","poster":"10/102447562f6b49ff3a","year":1972,"ids":{"simkl":53434,"imdb":"tt0068646"}}}]}"#).unwrap();
    let m = Title::from_row(&movies.movies.unwrap()[0], Bucket { kind: TitleKind::Movie, status: Status::PlanToWatch }).unwrap();
    assert_eq!((m.kind, m.next.is_none()), (TitleKind::Movie, true));
    assert!(!planned_item(&m, now, 1, &open).is_new);
    // An empty list may come as null.
    let empty: ListPage = serde_json::from_str(r#"{"movies":null}"#).unwrap();
    assert!(empty.movies.is_none());
}

#[test]
fn paused_playback_becomes_resume_points() {
    let list: Vec<Playback> = serde_json::from_str(r#"[
          {"id":1,"progress":22.25,"paused_at":"2026-11-09T21:00:00Z","type":"movie","movie":{"title":"Charade","year":1963,"ids":{"simkl":100,"slug":"charade"}}},
          {"id":2,"progress":60,"paused_at":"2026-11-08T20:00:00Z","type":"episode","episode":{"season":2,"number":4,"title":"Honeydew"},"show":{"title":"The Bear","year":2022,"ids":{"simkl":1390}}},
          {"id":3,"progress":10,"paused_at":"2026-11-07T20:00:00Z","type":"episode","episode":{"season":1,"number":5,"title":"Episode 5","tvdb_season":1,"tvdb_number":5},"anime":{"title":"Cowboy Bebop","year":1998,"anime_type":"tv","ids":{"simkl":37089}}}
        ]"#).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].title_kind(), TitleKind::Movie);
    assert_eq!(list[2].title_kind(), TitleKind::Anime);
    assert_eq!(list[1].episode.as_ref().map(|e| (e.season, e.number)), Some((2, 4)));
    // Kept between refreshes as it came.
    let again: Vec<Playback> = serde_json::from_slice(&serde_json::to_vec(&list).unwrap()).unwrap();
    assert_eq!(again[0].title().unwrap().ids.simkl, Some(100));
    let mut facts = Vec::new();
    assert_eq!(numbering(TitleKind::Anime, Some(1), 5, &mut facts), (None, Some("5".into())));
    assert_eq!(facts, ["Episode 5"]);
}

#[test]
fn the_calendar_keeps_only_followed_titles_this_week() {
    let json = r#"{"calendar":[
          {"simkl_id":3437,"date":"2026-11-12T04:00:00Z","finale_type":null,"episode":{"season":15,"episode":1,"title":"Failure to Hard Launch","runtime":24,"url":"https://simkl.com/tv/3437/king-of-the-hill/season-15/episode-1/"}},
          {"simkl_id":3437,"date":"2026-11-13T04:00:00Z","episode":{"season":15,"episode":2,"title":"TBA","runtime":24}},
          {"simkl_id":3437,"date":"2026-12-19T04:00:00Z","episode":{"season":15,"episode":9,"title":"Far off"}},
          {"simkl_id":99,"date":"2026-11-12T04:00:00Z","episode":{"season":1,"episode":1,"title":"Not followed"}},
          {"simkl_id":3437,"date":null,"episode":{"season":15,"episode":3}},
          {"simkl_id":777,"date":"2026-11-14T15:00:00+09:00","episode":{"episode":1101,"title":"Episode 1101"}}
        ],"metadata":{"3437":{"title":"King of the Hill","poster":"12/12634613c2b41dc5a1","fanart":"23/23782f1e28e9ca2","network":"Hulu","ids":{"simkl_id":3437},"rank":1820},
                      "777":{"title":"One Piece","poster":"77/77","network":""},
                      "99":{"title":"Other"}}}"#;
    let followed: HashSet<u64> = [3437, 777].into_iter().collect();
    let now = parse_iso8601("2026-11-11T12:00:00Z").unwrap();
    let (airings, shows) = parse_calendar(json, &followed, now).unwrap();
    assert_eq!(airings.iter().map(|a| (a.id, a.season, a.episode)).collect::<Vec<_>>(), [(3437, Some(15), 1), (3437, Some(15), 2), (777, None, 1101)]);
    assert_eq!(airings[1].title, None);
    assert_eq!(shows.len(), 2);
    assert_eq!(shows[&3437].network.as_deref(), Some("Hulu"));
    assert_eq!(shows[&777].network, None);
    let open = |t: &str| Action::search(t);
    let item = airing_item(&airings[0], &shows[&3437], now, 0, 5, &open);
    assert_eq!(item.id, "air:3437:15:1");
    assert_eq!(item.subtitle.as_deref(), Some("Tomorrow, Failure to Hard Launch, Hulu"));
    assert_eq!(item.start_ms, parse_iso8601("2026-11-12T04:00:00Z"));
    assert_eq!(item.thumbnail.as_deref(), Some("https://simkl.in/fanart/23/23782f1e28e9ca2_mobile.webp"));
    let anime = airing_item(&airings[2], &shows[&777], now, 0, 1, &open);
    assert_eq!(anime.id, "air:777:1101");
    assert_eq!((anime.season, anime.episode.as_deref()), (None, Some("1101")));
    assert_eq!(anime.subtitle.as_deref(), Some("Saturday, Episode 1101"));
    // West of Greenwich the same moment is still today; two days off, the weekday is named.
    assert_eq!(day_word(airings[0].date_ms, now, -300), "Today");
    assert_eq!(day_word(airings[0].date_ms, now - DAY_MS, 0), "Thursday");
    assert_eq!(day_word(now, now, 0), "Today");
    assert_eq!(day_word(now - DAY_MS, now, 0), "Yesterday");
    assert_eq!(day_word(now + 7 * DAY_MS, now, 0), "Next Wednesday");
    assert_ne!(followed_hash(&followed), followed_hash(&HashSet::new()));
    // Fewer airings leave fewer titles to keep.
    let mut feed = Feed { entries: airings.clone(), shows: shows.clone(), ..Feed::default() };
    feed.entries.truncate(2);
    feed.prune_shows();
    assert_eq!(feed.shows.len(), 1);
}

#[test]
fn activities_decide_what_is_read() {
    let a: Activities = serde_json::from_str(r#"{"all":"2026-11-09T10:00:00Z","settings":{"all":null},
            "tv_shows":{"all":"2026-11-09T10:00:00Z","rated_at":null,"playback":"2026-11-09T09:00:00Z","plantowatch":"2026-10-01T00:00:00Z","watching":"2026-11-09T10:00:00Z","completed":null,"hold":null,"dropped":null,"removed_from_list":null},
            "anime":{"all":null,"watching":null,"plantowatch":null,"playback":null},
            "movies":{"all":"2026-11-01T00:00:00Z","plantowatch":"2026-11-01T00:00:00Z","playback":null,"completed":null,"dropped":null},
            "custom_lists":{"lists":{"all":null}}}"#).unwrap();
    let shows_watching = Bucket { kind: TitleKind::Show, status: Status::Watching };
    assert_eq!(shows_watching.stamp(&a).map(String::as_str), Some("2026-11-09T10:00:00Z"));
    assert_eq!(Bucket { kind: TitleKind::Anime, status: Status::Watching }.stamp(&a), None);
    assert_eq!(Bucket { kind: TitleKind::Movie, status: Status::PlanToWatch }.stamp(&a).map(String::as_str), Some("2026-11-01T00:00:00Z"));
    let b: Activities = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
    assert_eq!(a, b);
    // A list skipped while it changed differs from any later stamp, even none.
    let mut skipped: Activities = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
    let anime_watching = Bucket { kind: TitleKind::Anime, status: Status::Watching };
    shows_watching.forget_stamp(&mut skipped);
    anime_watching.forget_stamp(&mut skipped);
    assert_ne!(shows_watching.stamp(&skipped), shows_watching.stamp(&a));
    assert_ne!(anime_watching.stamp(&skipped), anime_watching.stamp(&a));
    assert_eq!(Bucket { kind: TitleKind::Show, status: Status::PlanToWatch }.stamp(&skipped), Bucket { kind: TitleKind::Show, status: Status::PlanToWatch }.stamp(&a));
    assert_eq!(Domain::playback_stamps(&a)[0].map(String::as_str), Some("2026-11-09T09:00:00Z"));
    assert_eq!(shows_watching.key(), "list:shows:watching");
}

#[test]
fn search_results_and_sign_in_words() {
    let found: Vec<Found> = serde_json::from_str(r#"[{"title":"John Wick","year":2014,"endpoint_type":"movies","poster":"30/3002370dbc564e5d8","ids":{"simkl_id":342994,"slug":"john-wick","tmdb":"245891"}},
            {"title":"Cowboy Bebop","title_romaji":"Cowboy Bebop","year":1998,"endpoint_type":"anime","type":"tv","poster":"36/36842f1bceb6b39","ids":{"simkl_id":37089}},
            {"title":"Breaking Bad","year":2008,"endpoint_type":"tv","poster":null,"ids":{"simkl_id":11121}}]"#).unwrap();
    let open = |t: &str| tv_search_action(t);
    let items: Vec<Item> = found.iter().filter_map(|f| found_item(f, &open)).collect();
    assert_eq!(items[0].subtitle.as_deref(), Some("2014, Film"));
    assert_eq!(items[1].subtitle.as_deref(), Some("1998, Anime"));
    assert_eq!(items[2].subtitle.as_deref(), Some("2008"));
    assert!(items[2].poster.is_none());
    assert!(items[0].action.view.is_some());
    let d = Device { device_code: "x".into(), user_code: "BDWP-HQPK".into(), verification_uri: "https://simkl.com/pin".into(), expires_ms: 0 };
    assert_eq!(instruction(&d), "Sign in: on your phone open simkl.com/pin and enter BDWP-HQPK, then press Refresh now here.");
    // Off the TV no setting is filled in, so the first one asked for is named.
    assert_eq!(Client::connect(0).err().as_deref(), Some("Add the client ID in the plugin's settings."));
    let e = error_of(r#"{"error":"invalid_token","code":401,"message":"Access token has expired"}"#);
    assert_eq!(e.error, "invalid_token");
    let token = |expires_ms| Token { access: "a".into(), refresh: "r".into(), expires_ms, client_id: String::new() };
    assert!(token(7 * DAY_MS).due(6 * DAY_MS + 1));
    assert!(!token(7 * DAY_MS).due(5 * DAY_MS));
    assert!(matches!(renew("cid", &Token { refresh: String::new(), ..token(0) }, 0), Err(Renew::Refused)));
    assert_eq!(app_query("a b"), format!("client_id=a%20b&app-name=lounge&app-version={}", env!("CARGO_PKG_VERSION")));
    assert_eq!(sdk::url_encode("The Bear & co"), "The%20Bear%20%26%20co");
    assert_eq!(episode_title(Some("Honeydew")).as_deref(), Some("Honeydew"));
    for dull in [Some("TBA"), Some("tbd"), Some("Episode 96"), Some("  "), None] {
        assert_eq!(episode_title(dull), None, "{dull:?}");
    }
    assert_eq!(episode_title(Some("Episode One")).as_deref(), Some("Episode One"));
}

#[test]
fn a_kept_title_is_found_in_any_case_and_with_or_without_yo() {
    let tv = sdk::testing::Host::of::<Simkl>();
    tv.keep(&Bucket::ALL[0].key(), r#"[{"id":1,"kind":"Show","title":"The Bear"},{"id":2,"kind":"Show","title":"Чёрное зеркало"},{"id":3,"kind":"Show","title":"Зеленая миля"}]"#);
    let found = |query: &str| <Simkl as sdk::Plugin>::search(query, 10).unwrap().into_iter().map(|i| i.title).collect::<Vec<_>>();
    assert_eq!(found("the bear"), ["The Bear"]);
    assert_eq!(found("Черное"), ["Чёрное зеркало"]);
    assert_eq!(found("зелёная"), ["Зеленая миля"]);
}

#[test]
fn signed_out_it_asks_for_a_code_again_and_keeps_nothing_of_the_old_account() {
    let tv = sdk::testing::Host::of::<Simkl>();
    tv.set("client_id", "cid").at(1_000);
    assert!(!tv.sign_out());
    let token = Token { access: "tok".into(), refresh: "r".into(), expires_ms: 30 * DAY_MS, client_id: "cid".into() };
    tv.keep(TOKEN_KEY, serde_json::to_vec(&token).unwrap()).keep(ACTIVITIES_KEY, "{}").keep(PLAYBACK_KEY, "[]").keep(PAUSE_KEY, "5000").keep(ART_KEY, "{}");
    for bucket in Bucket::ALL {
        tv.keep(&bucket.key(), "[]");
    }
    assert!(Client::signed_in().is_some());

    assert!(tv.sign_out());
    assert_eq!((tv.kept(TOKEN_KEY), tv.kept(ACTIVITIES_KEY), tv.kept(PLAYBACK_KEY)), (None, None, None));
    assert!(Bucket::ALL.into_iter().all(|bucket| tv.kept(&bucket.key()).is_none()));
    // The wait Simkl asked for and the pictures of titles are not the account's, and stay.
    assert!(tv.kept(PAUSE_KEY).is_some() && tv.kept(ART_KEY).is_some());
    assert!(Client::signed_in().is_none());
    // The refresh asks for a code with the Client ID, which is a setting and stays.
    let device = format!("{API}/oauth2/device?{}", app_query("cid"));
    tv.answer_with("POST", &device, sdk::HttpResponse { status: 200, body: r#"{"device_code":"new","user_code":"BDWP-HQPK","verification_uri":"https://simkl.com/pin","expires_in":900}"#.into(), ..Default::default() });
    let said = <Simkl as sdk::Plugin>::refresh(&tv.context()).unwrap_err();
    assert!(said.contains("BDWP-HQPK"), "{said}");
    assert_eq!(tv.requests().len(), 1);
    assert!(!tv.requests()[0].headers.contains_key("Authorization"));
    assert!(tv.kept(DEVICE_KEY).is_some() && tv.kept(TOKEN_KEY).is_none());
}
