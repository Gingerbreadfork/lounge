use super::*;

#[test]
fn a_long_synopsis_is_cut_between_words() {
    assert_eq!(first_sentence("Tonight. And more."), "Tonight.");
    assert_eq!(first_sentence(" A short one with no end "), "A short one with no end");
    let long = format!("{} unfinished", "word ".repeat(23));
    let cut = first_sentence(&long);
    assert_eq!(cut, format!("{}…", "word ".repeat(23).trim_end()));
    assert_eq!(first_sentence(&format!("{}\u{a0}éééééé tail", "é".repeat(115))), format!("{}…", "é".repeat(115)));
    assert_eq!(first_sentence(&"word\n".repeat(30)), format!("{}…", "word\n".repeat(24).trim_end()));
    assert_eq!(first_sentence(&"word\t".repeat(30)), format!("{}…", "word\t".repeat(24).trim_end()));
    // Letters are counted, however many bytes each takes.
    assert_eq!(first_sentence(&"é".repeat(120)), "é".repeat(120));
    assert_eq!(first_sentence("今晚播出。明天重播。"), "今晚播出。");
    assert_eq!(first_sentence(&format!("BBC {}", "地球".repeat(100))), format!("BBC {}地…", "地球".repeat(57)));
    assert_eq!(first_sentence(&"слово ".repeat(30)), format!("{}…", "слово ".repeat(20).trim_end()));
    assert_eq!(first_sentence(&format!("{}. Потом.", "слово ".repeat(15).trim_end())), format!("{}.", "слово ".repeat(15).trim_end()));
    let one_word = "x".repeat(119) + "éé";
    assert_eq!(first_sentence(&one_word), "x".repeat(119) + "…");
    assert_eq!(first_sentence(&"x".repeat(200)), "x".repeat(119) + "…");
    assert!(first_sentence(&"Long words ".repeat(20)).chars().count() <= 120);
    let late_end = format!("{}. After.", "word ".repeat(30).trim_end());
    assert!(first_sentence(&late_end).ends_with("word…"));
}

#[test]
fn channels_read_either_naming() {
    let a: Vec<Channel> = serde_json::from_str(r#"[{"GuideNumber": "2.1", "GuideName": "KTVU", "Logo": "http://l/2.png", "Favorite": true, "Hidden": false, "HD": true}]"#).unwrap();
    let b: Vec<Channel> = serde_json::from_str(r#"[{"Number": "6000", "Name": "Pluto Kids", "Hidden": true}]"#).unwrap();
    let item = channel_item("http://dvr:8089", &a[0]);
    assert_eq!(item.channel_number.as_deref(), Some("2.1"));
    assert_eq!(item.action.play.as_deref(), Some("http://dvr:8089/devices/ANY/channels/2.1/stream.mpg"));
    assert_eq!(item.weight, 10);
    assert_eq!(b[0].name, "Pluto Kids");
    assert!(b[0].hidden);
}

#[test]
fn a_flag_is_read_as_a_number_or_as_true_and_false() {
    // The list of channels gives 1 and 0 where the guide gives true and false.
    let listed: Vec<Channel> = serde_json::from_str(
        r#"[{"ID": "WESH", "GuideNumber": "2", "GuideName": "WESH", "HD": 1, "Favorite": 1, "Station": "21647", "Categories": ["Locals"]},
            {"GuideNumber": "3", "GuideName": "Shop", "HD": 0, "Favorite": 0, "Hidden": 1},
            {"GuideNumber": "4", "GuideName": "News", "HD": null, "Favorite": "1", "Hidden": false}]"#,
    )
    .unwrap();
    assert_eq!(listed.iter().map(|c| (c.hd, c.favorite, c.hidden)).collect::<Vec<_>>(), [(true, true, false), (false, false, true), (false, true, false)]);
    let recorded: Recording = serde_json::from_str(r#"{"ID": "9", "Completed": 1, "Cancelled": 0, "Watched": true}"#).unwrap();
    assert!(recorded.completed && !recorded.cancelled && !recorded.delete && recorded.watched);
}

#[test]
fn channels_listed_with_numbers_for_flags_reach_the_home() {
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "http://dvr:8089")
        .set("favorites_only", "true")
        .answer(
            "http://dvr:8089/devices/ANY/channels",
            r#"[{"GuideNumber": "2", "GuideName": "WESH", "HD": 1, "Favorite": 1}, {"GuideNumber": "3", "GuideName": "Shop", "Favorite": 0}, {"GuideNumber": "4", "GuideName": "Gone", "Favorite": 1, "Hidden": 1}]"#,
        )
        .answer("http://dvr:8089/dvr/files", "[]");
    let items = <Channels as sdk::Plugin>::refresh(&RefreshContext { now_ms: 1_765_000_800_000, window_hours: 12, ..Default::default() }).unwrap();
    let channels: Vec<&str> = items.iter().filter(|i| i.kind == ItemKind::Channel).map(|i| i.title.as_str()).collect();
    assert_eq!(channels, ["WESH"]);
}

/// What the page says when the newer and the older list of channels answer as given: a body,
/// a status to fail with, or nothing at all.
fn said_of(newer: Option<Result<&str, u16>>, older: Option<Result<&str, u16>>) -> Result<usize, String> {
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "http://dvr:8089").answer("http://dvr:8089/dvr/files", "[]");
    for (path, answer) in [("/devices/ANY/channels", newer), ("/api/channels", older)] {
        match answer {
            Some(Ok(body)) => tv.answer(&format!("http://dvr:8089{path}"), body),
            Some(Err(status)) => tv.answer_with("GET", &format!("http://dvr:8089{path}"), sdk::HttpResponse { status, ..Default::default() }),
            None => &tv,
        };
    }
    let read = <Channels as sdk::Plugin>::refresh(&RefreshContext { now_ms: 1_765_000_800_000, window_hours: 12, ..Default::default() });
    read.map(|items| items.iter().filter(|i| i.kind == ItemKind::Channel).count())
}

#[test]
fn each_way_the_list_of_channels_can_fail_is_said_as_what_it_is() {
    let one = r#"[{"GuideNumber": "2", "GuideName": "WESH"}]"#;
    let silent = "No Channels DVR answered at dvr:8089. Check the server and its address, then try again.";
    let unread = |path: &str| format!("Channels DVR at dvr:8089{path} sent a reply this plugin can't read.");
    let other = "The server at dvr:8089 didn't answer like a Channels DVR server. Check the server address in the plugin's settings.";
    // Either list will do, and the older one stands in when the newer cannot be read.
    assert_eq!(said_of(Some(Ok(one)), None), Ok(1));
    assert_eq!(said_of(Some(Err(404)), Some(Ok(one))), Ok(1));
    assert_eq!(said_of(Some(Ok(r#"{"channels": "moved"}"#)), Some(Ok(one))), Ok(1));
    // A server that answered and was not understood is not said to be silent.
    assert_eq!(said_of(Some(Ok(r#"{"channels": "moved"}"#)), Some(Err(404))), Err(unread("/devices/ANY/channels")));
    assert_eq!(said_of(Some(Err(404)), Some(Ok("[1, 2]"))), Err(unread("/api/channels")));
    assert_eq!(said_of(Some(Err(500)), Some(Err(404))), Err("Channels DVR at dvr:8089 answered with error 500. Check the server, then try again.".to_string()));
    // Another server at the address answers with a page, or knows neither list.
    assert_eq!(said_of(Some(Ok("<!doctype html><title>Router</title>")), Some(Err(404))), Err(other.to_string()));
    assert_eq!(said_of(Some(Err(404)), Some(Err(404))), Err(other.to_string()));
    // With no answer at all, the address is what to check.
    assert_eq!(said_of(None, None), Err(silent.to_string()));
}

#[test]
fn a_server_that_is_there_and_not_understood_or_slow_is_not_called_silent() {
    let refresh = || <Channels as sdk::Plugin>::refresh(&RefreshContext { now_ms: 1_765_000_800_000, window_hours: 12, ..Default::default() });
    // A certificate Lounge does not trust is said as that, with what to do about it.
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "https://dvr:8089");
    for path in ["/devices/ANY/channels", "/api/channels"] {
        tv.fail("GET", &format!("https://dvr:8089{path}"), sdk::UNTRUSTED_CERTIFICATE);
    }
    assert!(refresh().unwrap_err().starts_with("Lounge couldn't trust the certificate of the server at dvr:8089."));
    drop(tv);
    // The older list is not there on a current server, so a slow answer to the newer one is a slow server.
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "http://dvr:8089").fail("GET", "http://dvr:8089/devices/ANY/channels", sdk::TOO_SLOW);
    tv.answer_with("GET", "http://dvr:8089/api/channels", sdk::HttpResponse { status: 404, ..Default::default() });
    assert_eq!(refresh().unwrap_err(), "Channels DVR didn't answer at dvr:8089. Check the server, then try again.");
    drop(tv);
    // The same holds with the two the other way round.
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "http://dvr:8089").fail("GET", "http://dvr:8089/api/channels", sdk::TOO_SLOW);
    tv.answer_with("GET", "http://dvr:8089/devices/ANY/channels", sdk::HttpResponse { status: 404, ..Default::default() });
    assert_eq!(refresh().unwrap_err(), "Channels DVR didn't answer at dvr:8089. Check the server, then try again.");
    drop(tv);
    // A list of channels too large to read is said as that, with what makes it smaller.
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "http://dvr:8089");
    for path in ["/devices/ANY/channels", "/api/channels"] {
        tv.fail("GET", &format!("http://dvr:8089{path}"), sdk::host::TOO_LARGE);
    }
    assert_eq!(refresh().unwrap_err(), "Channels DVR's list of channels is larger than the 8 MB a plugin may read. In Channels DVR, remove a source with very many channels, then try again.");
    drop(tv);
    // So is one where the server's older list is not there.
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "http://dvr:8089").fail("GET", "http://dvr:8089/devices/ANY/channels", sdk::host::TOO_LARGE);
    tv.answer_with("GET", "http://dvr:8089/api/channels", sdk::HttpResponse { status: 404, ..Default::default() });
    assert!(refresh().unwrap_err().starts_with("Channels DVR's list of channels is larger than the 8 MB a plugin may read."));
    drop(tv);
    // A list written as null is an empty one.
    let tv = sdk::testing::Host::of::<Channels>();
    tv.set("server", "http://dvr:8089").answer("http://dvr:8089/devices/ANY/channels", "null");
    assert!(refresh().unwrap_err().starts_with("Channels DVR has no channels to show."));
}

#[test]
fn a_name_or_a_list_written_as_null_reads_as_empty() {
    let guide: Vec<GuideEntry> = serde_json::from_str(r#"[{"Channel": {"Number": "2", "Name": null}, "Airings": null}, {"Channel": {"Number": "3"}, "Airings": [{"Time": 1, "Duration": 60, "Title": null, "Genres": null}]}]"#).unwrap();
    assert!(guide[0].airings.is_empty() && guide[0].channel.name.is_empty());
    assert!(guide[1].airings[0].title.is_empty() && guide[1].airings[0].genres.is_empty());
    // A channel's number and the channel an airing names may be null too.
    let guide: Vec<GuideEntry> = serde_json::from_str(r#"[{"Channel": {"Number": null, "Name": "KTVU"}, "Airings": [{"Time": 1, "Duration": 60, "Title": "News", "Channel": null}]}]"#).unwrap();
    assert!(guide[0].channel.number().is_empty() && guide[0].airings[0].channel.is_empty());
}

#[test]
fn the_guide_turns_into_schedule_items() {
    let g: Vec<GuideEntry> = serde_json::from_str(r#"[{"Channel": {"Number": "2.1", "Name": "KTVU"}, "Airings": [
            {"Time": 1760800000, "Duration": 1800, "Title": "News", "EpisodeTitle": "", "Summary": "Tonight. Later.", "SeasonNumber": 12, "EpisodeNumber": 3, "Image": "http://i/n.jpg", "Channel": "2.1"}
        ]}]"#).unwrap();
    let a = &g[0].airings[0];
    let s = schedule_item(&g[0].channel.number(), a, a.time * 1000, (a.time + a.duration) * 1000);
    assert_eq!(s.kind, ItemKind::Schedule);
    assert_eq!(s.subtitle.as_deref(), Some("Tonight."));
    assert_eq!((s.season.as_deref(), s.episode.as_deref()), (Some("12"), Some("3")));
    assert_eq!(s.end_ms, Some(1760801800000));
}

#[test]
fn recordings_split_into_resume_and_row() {
    let files: Vec<Recording> = serde_json::from_str(r#"[
            {"ID": "1", "Airing": {"Time": 1760700000, "Duration": 3600, "Title": "Film", "Image": "http://i/f.jpg"}, "Completed": true, "Duration": 3590.5, "PlaybackTime": 1200, "Watched": false, "CreatedAt": 1760703600123, "UpdatedAt": 1760790000456},
            {"ID": "2", "Airing": {"Time": 1760600000, "Duration": 1800, "Title": "Show", "EpisodeTitle": "Pilot"}, "Completed": true, "Duration": 1790, "PlaybackTime": 0, "Watched": false},
            {"ID": "3", "Airing": {"Time": 1760500000, "Duration": 1800, "Title": "Gone"}, "Completed": true, "Duration": 1790, "Delete": true}
        ]"#).unwrap();
    let a = recording_item("http://dvr:8089", &files[0], 2);
    assert_eq!(a.kind, ItemKind::Resume);
    assert_eq!(a.position_ms, Some(1_200_000));
    assert!((a.progress.unwrap() - 0.334).abs() < 0.01);
    assert_eq!(a.last_used_ms, Some(1760790000456));
    assert_eq!(a.added_ms, Some(1760703600123));
    assert_eq!(a.action.play.as_deref(), Some("http://dvr:8089/dvr/files/1/stream.mpg"));
    assert_eq!(a.action.start_ms, Some(1_200_000));
    let b = recording_item("http://dvr:8089", &files[1], 1);
    assert_eq!(b.kind, ItemKind::Program);
    assert_eq!(b.row.as_deref(), Some("recordings"));
    assert_eq!(b.subtitle.as_deref(), Some("Pilot"));
    assert!(b.is_new);
    assert_eq!(b.added_ms, Some(1760600000000));
    assert!(files[2].delete);
}

#[test]
fn stamps_in_seconds_or_milliseconds_land_in_milliseconds() {
    assert_eq!(epoch_ms(1760790000456), Some(1760790000456));
    assert_eq!(epoch_ms(1760790000), Some(1760790000000));
    assert_eq!(epoch_ms(0), None);
    let r: Recording = serde_json::from_str(r#"{"ID": "9", "Airing": {"Time": 1760700000, "Title": "F"}, "Completed": true, "Duration": 3600, "PlaybackTime": 600, "UpdatedAt": 0}"#).unwrap();
    assert_eq!(recording_item("http://dvr:8089", &r, 1).last_used_ms, None);
}

#[test]
fn only_the_newest_finished_recordings_are_kept() {
    let mut json = String::from("[");
    for i in 0..500 {
        let done = i % 7 != 0;
        json.push_str(&format!(r#"{{"ID": "{i}", "Airing": {{"Time": {}, "Title": "R{i}", "Summary": "{}"}}, "Completed": {done}, "Duration": 1800}},"#, 1_760_000_000 + i * 3600, "x".repeat(200)));
    }
    json.push_str(r#"{"ID": "short", "Airing": {"Time": 1790000000}, "Completed": true, "Duration": 30}]"#);
    let kept = newest_recordings(&json, 5).unwrap();
    let ids: Vec<&str> = kept.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["499", "498", "496", "495", "494"]);
    assert!(newest_recordings("{\"error\": \"nope\"}", 5).is_err());
}

#[test]
fn recordings_carry_their_genres_and_summary() {
    let r: Recording = serde_json::from_str(r#"{"ID": "1", "Airing": {"Time": 1760700000, "Title": "Film", "Summary": "  A heist. It goes wrong.  ",
            "Categories": ["Movie"], "Genres": ["Comedy", " ", "Crime", "Drama", "Heist", "Thriller"]}, "Completed": true, "Duration": 3600}"#).unwrap();
    let item = recording_item("http://dvr:8089", &r, 1);
    assert_eq!(item.genres, ["Comedy", "Crime", "Drama", "Heist"]);
    assert_eq!(item.summary.as_deref(), Some("A heist. It goes wrong."));
    let bare: Recording = serde_json::from_str(r#"{"ID": "2", "Airing": {"Title": "Show", "Summary": ""}}"#).unwrap();
    let item = recording_item("http://dvr:8089", &bare, 1);
    assert!(item.genres.is_empty() && item.summary.is_none());
}

#[test]
fn the_guide_is_asked_for_the_window_the_tv_shows() {
    let tv = sdk::testing::Host::of::<Channels>();
    let now = 1_765_000_800_000;
    let at = now / 1000;
    tv.set("server", "http://dvr:8089")
        .answer("http://dvr:8089/devices/ANY/channels", r#"[{"GuideNumber": "2.1", "GuideName": "KTVU"}]"#)
        .answer("http://dvr:8089/dvr/files", "[]")
        .answer(
            &format!("http://dvr:8089/devices/ANY/guide?time={}&duration={}", at - 3600, 13 * 3600),
            &serde_json::json!([{"Channel": {"Number": "2.1"}, "Airings": [{"Time": at - 600, "Duration": 1800, "Title": "News"}]}]).to_string(),
        );
    tv.at(now);
    let items = <Channels as sdk::Plugin>::refresh(&RefreshContext { now_ms: now, window_hours: 12, ..Default::default() }).unwrap();
    assert!(items.iter().any(|i| i.kind == ItemKind::Schedule && i.title == "News"));
}

#[test]
fn a_recordings_setting_with_a_fraction_counts_its_whole_part() {
    let tv = sdk::testing::Host::of::<Channels>();
    let files: Vec<_> = (1..=3).map(|i| serde_json::json!({"ID": i.to_string(), "Airing": {"Time": 1_760_000_000 + i, "Title": format!("R{i}")}, "Completed": true, "Duration": 1800})).collect();
    tv.set("server", "http://dvr:8089")
        .set("recordings", "2.5")
        .answer("http://dvr:8089/devices/ANY/channels", r#"[{"GuideNumber": "2.1", "GuideName": "KTVU"}]"#)
        .answer("http://dvr:8089/dvr/files", &serde_json::Value::from(files).to_string());
    let items = <Channels as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("recordings")).count(), 2);
}

#[test]
fn the_tv_keeps_the_recordings_setting_within_what_the_plugin_reads() {
    let m = <Channels as sdk::Plugin>::manifest();
    let s = m.settings.iter().find(|s| s.key == "recordings").unwrap();
    assert_eq!([s.read(Some("500")), s.read(Some("0")), s.read(Some("12")), s.read(None)].map(Option::unwrap), ["100", "1", "12", "30"]);
}

#[test]
fn a_missing_address_says_where_to_add_it() {
    assert_eq!(<Channels as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
}

#[test]
fn part_watched_recordings_stay_past_the_rows_limit() {
    let json = r#"[{"ID": "new", "Airing": {"Time": 1760003600}, "Completed": true, "Duration": 1800},
            {"ID": "newer", "Airing": {"Time": 1760007200}, "Completed": true, "Duration": 1800},
            {"ID": "old", "Airing": {"Time": 1760000000}, "Completed": true, "Duration": 1800, "PlaybackTime": 600}]"#;
    let ids: Vec<String> = newest_recordings(json, 1).unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(ids, ["old", "newer"]);
}
