use super::*;

#[test]
fn facts_keep_what_is_usable_and_nothing_else() {
    assert_eq!(Facts::kept(None, &[], Some("   "), 4, 320), None);
    assert_eq!(Facts::kept(Some(12), &[" ".into()], None, 4, 320), None, "a year no film came out in");
    let genres: Vec<String> = ["Comedy", "comedy", " Science   fiction ", "Drama", "Crime", "War"].iter().map(|g| g.to_string()).collect();
    let kept = Facts::kept(Some(2019), &genres, Some("Two friends\n open a bakery."), 4, 320).unwrap();
    assert_eq!(kept.year, Some(2019));
    assert_eq!(kept.genres, ["Comedy", "Science fiction", "Drama", "Crime"]);
    assert_eq!(kept.summary.as_deref(), Some("Two friends open a bakery."));
    let genres: Vec<String> = ["Комедия", "комедия", "Драма"].iter().map(|g| g.to_string()).collect();
    assert_eq!(Facts::kept(None, &genres, None, 4, 320).unwrap().genres, ["Комедия", "Драма"]);
    // A long summary ends at a whole word, and says it was cut.
    let long = "A detective returns to the town she left, where nothing is as she remembers it.";
    assert_eq!(Facts::kept(None, &[], Some(long), 4, 40).unwrap().summary.as_deref(), Some("A detective returns to the town she…"));
    assert_eq!(Facts::kept(None, &[], Some("ééééééééééééééé"), 4, 10).unwrap().summary.as_deref(), Some("éééééééééé…"));
    // Chinese has no spaces to cut at, so an early one takes nothing with it.
    let film = "《流浪地球》讲述了 2075 年太阳即将毁灭，人类带着地球逃离太阳系的故事。";
    assert_eq!(Facts::kept(None, &[], Some(film), 4, 23).unwrap().summary.as_deref(), Some("《流浪地球》讲述了 2075 年太阳即将毁灭…"));
}

fn app(pkg: &str, label: &str, used: Option<i64>) -> Item {
    let mut it = Item::app(pkg, "Main", label);
    it.last_used_ms = used;
    it.flags.has_banner = true;
    it
}

#[test]
fn wallpapers_are_listed_by_weight_and_hidden_ones_skipped() {
    let mut g = Graph::new(Layout::default());
    for (id, weight) in [("plugin:x:a", 1), ("plugin:x:b", 5), ("plugin:x:c", 3)] {
        let mut it = Item::content(id, ItemKind::Wallpaper, "plugin:x", "Summer", DeepLink::None);
        it.weight = weight;
        g.upsert(it);
    }
    g.hide("plugin:x:c");
    let ids: Vec<&str> = g.wallpapers().iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, vec!["plugin:x:b", "plugin:x:a"]);
}

#[test]
fn wallpaper_sources_take_turns() {
    let mut g = Graph::new(Layout::default());
    for (source, n) in [("plugin:immich", 5), ("plugin:art", 2)] {
        for i in 0..n {
            let mut it = Item::content(&format!("{source}:{i}"), ItemKind::Wallpaper, source, "Picture", DeepLink::None);
            it.weight = 300 - i;
            g.upsert(it);
        }
    }
    let ids: Vec<&str> = g.wallpapers().iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, ["plugin:art:0", "plugin:immich:0", "plugin:art:1", "plugin:immich:1", "plugin:immich:2", "plugin:immich:3", "plugin:immich:4"]);
}

#[test]
fn a_layout_saved_before_row_visibility_still_loads() {
    let json = r#"{"hidden":[],"pinned_apps":["a"],"row_order":["apps"],"stage_pins":[]}"#;
    let l: Layout = serde_json::from_str(json).unwrap();
    assert!(l.row_visibility.is_empty());
    assert_eq!(l.pinned_apps, vec!["a"]);
}

#[test]
fn a_row_choice_is_remembered() {
    let mut g = Graph::default();
    assert_eq!(g.row_choice("games"), None);
    g.set_row_shown("games", false);
    assert_eq!(g.row_choice("games"), Some(false));
    g.set_row_shown("games", true);
    assert_eq!(g.row_choice("games"), Some(true));
}

#[test]
fn the_apps_are_in_the_order_of_their_alphabet() {
    let mut g = Graph::default();
    let labels = ["Яндекс Музыка", "Ёлка", "Жук", "Еда", "zoom", "Alpha"];
    g.replace_source("apps", labels.iter().map(|label| app(label, label, None)).collect());
    let titles = |shown: Vec<&Item>| shown.iter().map(|it| it.title.clone()).collect::<Vec<_>>();
    let order = ["Alpha", "zoom", "Еда", "Ёлка", "Жук", "Яндекс Музыка"];
    assert_eq!(titles(g.all_apps()), order);
    assert_eq!(titles(g.every_app()), order);
}

#[test]
fn things_of_one_name_keep_their_places_from_one_start_to_the_next() {
    // The items are held in no order of their own, so only the sort can give namesakes one.
    let mut g = Graph::default();
    let apps: Vec<Item> = (0..40).map(|n| app(&format!("player.{n:02}"), "Player", None)).collect();
    g.replace_source("apps", apps);
    let in_order = |shown: Vec<&Item>| shown.len() == 40 && shown.windows(2).all(|pair| pair[0].id < pair[1].id);
    assert!(in_order(g.all_apps()));
    assert!(in_order(g.every_app()));

    // The same holds for channels of one number and name, and for what a plugin puts in a row.
    let channels: Vec<Item> = (0..40)
        .map(|n| {
            let mut it = Item::content(&format!("chan:{n:02}"), ItemKind::Channel, "tvprovider", "News", DeepLink::Tune("t".into()));
            it.subtitle = Some("7".into());
            it
        })
        .collect();
    g.replace_source("tvprovider", channels);
    assert!(in_order(g.channels()));
    let tiles: Vec<Item> = (0..40)
        .map(|n| {
            let mut it = Item::content(&format!("plugin:h:{n:02}"), ItemKind::Program, "plugin:h", "Lamp", DeepLink::None);
            it.row = Some("here".into());
            it
        })
        .collect();
    g.replace_source("plugin:h", tiles);
    assert!(in_order(g.plugin_row("h", "here")));
}

#[test]
fn pinned_apps_come_first_then_recency() {
    let mut g = Graph::default();
    g.replace_source(
        "apps",
        vec![
            app("a", "Alpha", Some(10)),
            app("b", "Bravo", Some(30)),
            app("c", "Charlie", None),
        ],
    );
    g.pin_app("c");
    let ids: Vec<&str> = g.your_apps().iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, vec!["app:c", "app:b", "app:a"]);
}

#[test]
fn your_apps_holds_the_pins_and_then_the_recent_few() {
    let mut g = Graph::default();
    let mut apps: Vec<Item> = (0..6).map(|i| app(&format!("p{i}"), &format!("App {i}"), Some(100 - i as i64))).collect();
    let mut game = app("game", "A Game", Some(1000));
    game.flags.is_game = true;
    apps.push(game);
    let mut plain = Item::app("plain", "Main", "Aardvark");
    plain.last_used_ms = None;
    apps.push(plain);
    g.replace_source("apps", apps);
    g.layout.recent_apps = 3;
    g.pin_app("p5");
    let ids: Vec<&str> = g.your_apps().iter().map(|i| i.id.as_str()).collect();
    // The pin, then the three opened most recently; the game and the never-opened app wait.
    assert_eq!(ids, vec!["app:p5", "app:p0", "app:p1", "app:p2"]);
    assert_eq!(g.your_apps_counts(), (1, 3));
    g.layout.recent_apps = 0;
    assert_eq!(g.your_apps().len(), 1);
    // Never opened: a banner app comes before a bare one with an earlier name.
    g.layout.recent_apps = 10;
    for it in g.items.values_mut() {
        it.last_used_ms = None;
    }
    let ids: Vec<&str> = g.your_apps().iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids.last(), Some(&"app:plain"));
}

#[test]
fn hidden_items_never_appear() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![app("a", "Alpha", None)]);
    g.hide("app:a");
    assert!(g.your_apps().is_empty());
    assert!(g.all_apps().is_empty());
    // Every app keeps it, for the All apps screen and search.
    assert_eq!(g.every_app().len(), 1);
    g.unhide("app:a");
    assert_eq!(g.all_apps().len(), 1);
}

#[test]
fn something_marked_as_watched_stays_away_until_it_is_watched_again() {
    let mut g = Graph::default();
    let resume = |id: &str, title: &str, at: i64| {
        let mut it = Item::content(id, ItemKind::Resume, "plugin:jf", title, DeepLink::None);
        it.last_used_ms = Some(at);
        it
    };
    g.replace_source("plugin:jf", vec![resume("r1", "Severance", 100), resume("r2", "The Bear", 200)]);
    let titles = |g: &Graph| g.continue_watching().iter().map(|i| i.title.clone()).collect::<Vec<_>>();
    g.mark_watched("r2");
    g.mark_watched("gone");
    assert_eq!(titles(&g), vec!["Severance"]);
    // The same entry read again changes nothing. Watched some more, it is back.
    g.replace_source("plugin:jf", vec![resume("r1", "Severance", 100), resume("r2", "The Bear", 200)]);
    assert_eq!(titles(&g), vec!["Severance"]);
    g.replace_source("plugin:jf", vec![resume("r1", "Severance", 100), resume("r2", "The Bear", 300)]);
    assert_eq!(titles(&g), vec!["The Bear", "Severance"]);
    g.mark_watched("r1");
    g.unmark_watched("r1");
    assert_eq!(titles(&g).len(), 2);
}

#[test]
fn a_title_marked_as_watched_is_gone_from_every_source_and_from_the_stage() {
    let mut g = Graph::default();
    g.replace_source("tvprovider", vec![watching("wn:1", "tv.canal", "The Bear", 200), watching("wn:2", "tv.canal", "Severance", 100)]);
    let mut server = Item::content("jf:1", ItemKind::Resume, "plugin:jf", "the bear", DeepLink::None);
    server.last_used_ms = Some(150);
    g.replace_source("plugin:jf", vec![server.clone()]);
    g.layout.stage_pins = vec!["wn:1".into()];
    let titles = |g: &Graph| g.continue_watching().iter().map(|i| i.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&g), vec!["The Bear", "Severance"]);
    g.mark_watched("wn:1");
    // The other source's entry for it does not take its place.
    assert_eq!(titles(&g), vec!["Severance"]);
    assert!(g.stage_candidates(8).iter().all(|it| it.title != "The Bear"));
    assert_eq!(g.continue_providers().iter().map(|(_, count, _)| count).sum::<usize>(), 1);
    // Watched some more on the server, it is back from there.
    server.last_used_ms = Some(400);
    g.replace_source("plugin:jf", vec![server]);
    assert_eq!(titles(&g), vec!["the bear", "Severance"]);
    g.mark_watched("jf:1");
    g.unmark_watched("wn:1");
    assert_eq!(titles(&g).len(), 2);
}

#[test]
fn a_group_shows_its_apps_in_its_own_order() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![app("a", "Alpha", Some(10)), app("b", "Bravo", Some(30)), app("c", "Charlie", None)]);
    g.create_group("  Kids\n ", Some("b"));
    g.create_group("", Some("a"));
    assert_eq!(g.layout.groups.len(), 1);
    let id = g.layout.groups[0].id.clone();
    assert_eq!(g.layout.groups[0].name, "Kids");
    g.add_to_group(&id, "gone");
    g.add_to_group(&id, "a");
    g.add_to_group(&id, "a");
    g.add_to_group(&id, "c");
    let shown = |g: &Graph| g.group_apps(&id).iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    assert_eq!(shown(&g), vec!["app:b", "app:a", "app:c"]);
    // A move counts the apps as shown, and one not on the TV keeps to the end.
    g.move_in_group(&id, "c", 0);
    assert_eq!(g.layout.groups[0].apps, vec!["c", "b", "a", "gone"]);
    g.hide("app:b");
    assert_eq!(shown(&g), vec!["app:c", "app:a"]);
    g.remove_from_group(&id, "c");
    g.rename_group(&id, "Little ones");
    g.rename_group(&id, "   ");
    assert_eq!(g.group(&id).map(|x| (x.name.as_str(), x.apps.len())), Some(("Little ones", 3)));
}

#[test]
fn a_deleted_group_takes_its_row_s_place_and_choice_with_it() {
    let mut g = Graph::default();
    g.create_group("Kids", None);
    g.create_group("Sport", None);
    let (kids, sport) = (g.layout.groups[0].row_id(), g.layout.groups[1].row_id());
    g.set_row_order(vec!["apps".into(), sport.clone(), kids.clone()]);
    g.set_row_shown(&kids, false);
    g.delete_group(&g.layout.groups[0].id.clone());
    assert_eq!(g.layout.row_order, vec!["apps".to_string(), sport]);
    assert!(g.row_choice(&kids).is_none());
    // A new group never takes an id still in use.
    g.create_group("Music", None);
    assert_eq!(g.layout.groups.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["g2", "g3"]);
}

#[test]
fn groups_from_outside_are_held_to_the_limits() {
    let group = |id: &str, name: &str| AppGroup { id: id.into(), name: name.into(), apps: vec!["a".into(), "a".into()] };
    let mut layout = Layout { groups: vec![group("one", "Kids"), group("one", "Again"), group("two words", "Sport"), group("three", " ")], ..Layout::default() };
    layout.groups.extend((0..40).map(|i| group(&format!("n{i}"), &"x".repeat(90))));
    layout.normalise();
    assert_eq!(layout.groups.len(), AppGroup::MAX_GROUPS);
    assert_eq!((layout.groups[0].name.as_str(), layout.groups[0].apps.len()), ("Kids", 1));
    assert_eq!(layout.groups[1].id, "n0");
    assert_eq!(layout.groups[1].name.chars().count(), AppGroup::MAX_NAME);
}

#[test]
fn a_mark_names_the_very_thing_marked_and_not_its_namesakes() {
    let mut g = Graph::default();
    let resume = |id: &str, source: &str, title: &str, episode: Option<(&str, &str)>| {
        let mut it = Item::content(id, ItemKind::Resume, source, title, DeepLink::None);
        it.last_used_ms = Some(1_000);
        (it.season, it.episode) = (episode.map(|e| e.0.to_string()), episode.map(|e| e.1.to_string()));
        it
    };
    g.replace_source("plugin:a", vec![resume("plugin:a:s1e3", "plugin:a", "The Bear", Some(("1", "3"))), resume("plugin:a:film", "plugin:a", "Heat", None)]);
    g.replace_source(
        "plugin:b",
        vec![resume("plugin:b:same", "plugin:b", "the bear", Some(("1", "3"))), resume("plugin:b:later", "plugin:b", "The Bear", Some(("2", "5"))), resume("plugin:b:film", "plugin:b", "Heat", None)],
    );
    // Every entry for the title leaves Continue watching, and the same episode elsewhere is named with it.
    let mut named = g.mark_watched("plugin:a:s1e3");
    named.sort();
    assert_eq!(named, ["plugin:a:s1e3", "plugin:b:same"]);
    assert_eq!(g.layout.watched.len(), 3);
    // The same title and episode from two years apart are two shows.
    let aged = |id: &str, source: &str, year: i32| {
        let mut it = resume(id, source, "The Office", Some(("1", "3")));
        it.facts = Facts::kept(Some(year), &[], None, 4, 320);
        it
    };
    g.replace_source("plugin:c", vec![aged("plugin:c:uk", "plugin:c", 2001)]);
    g.replace_source("plugin:d", vec![aged("plugin:d:us", "plugin:d", 2005), resume("plugin:d:undated", "plugin:d", "The Office", Some(("1", "3")))]);
    let mut named = g.mark_watched("plugin:c:uk");
    named.sort();
    assert_eq!(named, ["plugin:c:uk", "plugin:d:undated"]);
    g.unmark_watched("plugin:c:uk");
    // Marked from the entry with no year, which of the two it is cannot be told.
    assert_eq!(g.mark_watched("plugin:d:undated"), ["plugin:d:undated"]);
    assert_eq!(g.unmark_watched("plugin:d:undated"), ["plugin:d:undated"]);
    // With only one year among them, it can.
    g.replace_source("plugin:d", vec![resume("plugin:d:undated", "plugin:d", "The Office", Some(("1", "3")))]);
    let mut named = g.mark_watched("plugin:d:undated");
    named.sort();
    assert_eq!(named, ["plugin:c:uk", "plugin:d:undated"]);
    g.unmark_watched("plugin:d:undated");
    // A mark that stands is not named again, and a film is only itself.
    assert!(g.mark_watched("plugin:a:s1e3").is_empty());
    assert_eq!(g.mark_watched("plugin:a:film"), ["plugin:a:film"]);
    let mut unmarked = g.unmark_watched("plugin:b:same");
    unmarked.sort();
    assert_eq!(unmarked, ["plugin:a:s1e3", "plugin:b:same"]);
    // One watched some more since has no mark left to take off.
    g.mark_watched("plugin:a:film");
    g.items.get_mut("plugin:a:film").unwrap().last_used_ms = Some(2_000);
    assert!(g.unmark_watched("plugin:a:film").is_empty());
    assert!(g.layout.watched.is_empty());
}

#[test]
fn the_saved_order_keeps_places_for_only_so_many_rows() {
    let mut g = Graph::default();
    let rows: Vec<String> = (0..MAX_ROW_ORDER + 50).map(|n| format!("plugin:p:day:{n}")).collect();
    g.set_row_order(rows.clone());
    assert_eq!(g.layout.row_order, rows[..MAX_ROW_ORDER]);
}

#[test]
fn a_layout_saved_before_groups_still_reads() {
    let old = serde_json::to_value(Layout::default()).map(|mut v| {
        v.as_object_mut().unwrap().remove("groups");
        v
    });
    let layout: Layout = serde_json::from_value(old.unwrap()).unwrap();
    assert!(layout.groups.is_empty());
}

#[test]
fn move_app_reorders_pins() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![app("a", "A", None), app("b", "B", None), app("c", "C", None)]);
    g.pin_app("a");
    g.pin_app("b");
    g.move_app("c", 0);
    assert_eq!(g.layout.pinned_apps, vec!["c", "a", "b"]);
    g.move_app("a", 99);
    assert_eq!(g.layout.pinned_apps, vec!["c", "b", "a"]);
}

#[test]
fn a_move_follows_the_row_as_shown_past_pins_of_missing_apps() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![app("a", "A", None), app("b", "B", None), app("c", "C", None)]);
    g.layout.pinned_apps = vec!["gone".into(), "a".into(), "b".into()];
    g.move_app("a", 1);
    let shown: Vec<&str> = g.your_apps().iter().map(|it| it.id.as_str()).collect();
    assert_eq!(shown, vec!["app:b", "app:a", "app:c"]);
    assert_eq!(g.layout.pinned_apps, vec!["b", "a", "gone"]);
}

#[test]
fn continue_watching_includes_watch_next_and_dedupes() {
    let mut g = Graph::default();
    let mut a = Item::content("wn:1", ItemKind::Resume, "tvprovider", "The Bear", DeepLink::ViewUri("x".into()));
    a.last_used_ms = Some(20);
    let mut b = Item::content("session:1", ItemKind::MediaSession, "sessions", "The Bear", DeepLink::ViewUri("y".into()));
    b.last_used_ms = Some(10);
    let mut c = Item::content("wn:2", ItemKind::Program, "tvprovider", "Up Next Show", DeepLink::ViewUri("z".into()));
    c.flags.watch_next = true;
    let d = Item::content("prog:9", ItemKind::Program, "tvprovider", "Schedule only", DeepLink::ViewUri("w".into()));
    g.replace_source("tvprovider", vec![a, c, d]);
    g.replace_source("sessions", vec![b]);
    let ids: Vec<&str> = g.continue_watching().iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, vec!["wn:1", "wn:2"]);
}

/// A film to continue from `source`, last watched at `used`, with its year where the source gives one.
fn film(id: &str, source: &str, title: &str, year: Option<i32>, used: i64) -> Item {
    let mut it = Item::content(id, ItemKind::Resume, source, title, DeepLink::ViewUri(id.to_string()));
    it.last_used_ms = Some(used);
    it.facts = Facts::kept(year, &[], None, 4, 320);
    it
}

fn continued(g: &Graph) -> Vec<&str> {
    g.continue_watching().iter().map(|i| i.id.as_str()).collect()
}

#[test]
fn two_films_of_one_title_keep_a_tile_each() {
    let mut g = Graph::default();
    g.replace_source("plugin:jf", vec![film("jf:2021", "plugin:jf", "Dune", Some(2021), 50), film("jf:1984", "plugin:jf", "Dune", Some(1984), 40)]);
    assert_eq!(continued(&g), ["jf:2021", "jf:1984"]);
    // The same films from another service join their own, a year out or not.
    g.replace_source("plugin:trakt", vec![film("trakt:1984", "plugin:trakt", "Dune", Some(1984), 30), film("trakt:2021", "plugin:trakt", "DUNE", Some(2020), 20)]);
    assert_eq!(continued(&g), ["jf:2021", "jf:1984"]);
    // One with no year is one of the two, and never a third.
    g.replace_source("tvprovider", vec![film("wn:dune", "tvprovider", "Dune", None, 45)]);
    assert_eq!(continued(&g), ["jf:2021", "jf:1984"]);
}

#[test]
fn a_film_is_one_tile_when_a_source_does_not_know_its_year() {
    for (first, second) in [(None, Some(2021)), (Some(2021), None), (None, None), (Some(2021), Some(2022)), (Some(2021), Some(2020))] {
        let mut g = Graph::default();
        g.replace_source("tvprovider", vec![film("wn:1", "tvprovider", "Dune", first, 50)]);
        g.replace_source("plugin:jf", vec![film("jf:1", "plugin:jf", "Dune", second, 40)]);
        assert_eq!(continued(&g), ["wn:1"], "{first:?} and {second:?}");
    }
}

#[test]
fn an_app_that_dates_an_episode_by_itself_does_not_split_its_show() {
    let mut g = Graph::default();
    let episode = |mut it: Item| {
        (it.season, it.episode) = (Some("4".into()), Some("2".into()));
        it
    };
    g.replace_source("tvprovider", vec![episode(film("wn:1", "tvprovider", "The Bear", Some(2025), 50))]);
    g.replace_source("plugin:jf", vec![episode(film("jf:1", "plugin:jf", "The Bear", Some(2022), 40))]);
    assert_eq!(continued(&g), ["wn:1"]);
    // A plugin gives a show's own year, which tells two shows of one name apart.
    g.replace_source("plugin:jf", vec![episode(film("jf:uk", "plugin:jf", "The Office", Some(2001), 40)), episode(film("jf:us", "plugin:jf", "The Office", Some(2005), 30))]);
    assert_eq!(continued(&g), ["wn:1", "jf:uk", "jf:us"]);
}

#[test]
fn a_tie_falls_the_same_way_every_time() {
    // Each graph keeps its items in an order of its own.
    for _ in 0..32 {
        let mut g = Graph::default();
        g.replace_source("plugin:jf", (1..=6).map(|n| film(&format!("jf:e{n}"), "plugin:jf", "The Bear", None, 50)).collect());
        assert_eq!(continued(&g), ["jf:e1"]);
        let games = (1..=6).map(|n| {
            let mut it = app(&format!("g{n}"), "Chess", None);
            it.flags.is_game = true;
            it
        });
        g.replace_source("apps", games.collect());
        assert_eq!(g.games().iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["app:g1", "app:g2", "app:g3", "app:g4", "app:g5", "app:g6"]);
    }
}

#[test]
fn a_mark_leaves_another_film_of_the_same_title() {
    let mut g = Graph::default();
    g.replace_source("plugin:jf", vec![film("jf:2021", "plugin:jf", "Dune", Some(2021), 50), film("jf:1984", "plugin:jf", "Dune", Some(1984), 40)]);
    g.replace_source("plugin:trakt", vec![film("trakt:1984", "plugin:trakt", "Dune", Some(1984), 30)]);
    g.mark_watched("jf:1984");
    assert_eq!(continued(&g), ["jf:2021"]);
    g.unmark_watched("jf:1984");
    assert_eq!(continued(&g), ["jf:2021", "jf:1984"]);
    // A tile that stood for an entry with no year takes that entry with it.
    g.replace_source("tvprovider", vec![film("wn:dune", "tvprovider", "Dune", None, 45)]);
    g.mark_watched("jf:2021");
    assert_eq!(continued(&g), ["jf:1984"]);
    g.unmark_watched("jf:2021");
    assert!(g.layout.watched.is_empty());
    // A film left out of the row does not claim the entry in its place.
    g.hide("jf:2021");
    assert_eq!(continued(&g), ["wn:dune"]);
    g.mark_watched("wn:dune");
    assert!(continued(&g).is_empty());
}

/// A resume point `title` from `provider`, last watched at `used`.
fn watching(id: &str, provider: &str, title: &str, used: i64) -> Item {
    let mut it = Item::content(id, ItemKind::Resume, "tvprovider", title, DeepLink::ViewUri(id.to_string()));
    it.owner = Some(provider.to_string());
    it.last_used_ms = Some(used);
    it
}

#[test]
fn a_provider_is_an_app_or_a_plugin_that_opens_in_none() {
    assert_eq!(watching("wn:1", "tv.canal", "A", 1).provider(), Some("tv.canal"));
    let mut server = Item::content("plugin:plex:1", ItemKind::Resume, "plugin:plex", "B", DeepLink::ViewOrLaunch { uri: "plex://1".into(), package: "com.plexapp.android".into() });
    assert_eq!(server.provider(), Some("com.plexapp.android"));
    server.deep_link = DeepLink::Control("search:B".into());
    assert_eq!(server.provider(), Some("plugin:plex"));
    // A Watch Next entry that names no app has no provider.
    assert_eq!(watching("wn:2", "", "C", 1).provider(), None);
}

#[test]
fn a_muted_provider_stays_out_of_continue_watching_and_the_stage() {
    let mut g = Graph::default();
    g.replace_source("tvprovider", vec![watching("wn:c1", "tv.canal", "News", 30), watching("wn:c2", "tv.canal", "Severance", 20), watching("wn:p1", "tv.plex", "Severance", 10)]);
    let ids = |g: &Graph| g.continue_watching().iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&g), ["wn:c1", "wn:c2"]);
    g.mute_provider("tv.canal");
    // The same title from another app takes the place the muted one held.
    assert_eq!(ids(&g), ["wn:p1"]);
    assert_eq!(g.stage_candidates(6).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["wn:p1"]);
    // A pin is the user's own choice, muted or not.
    g.layout.stage_pins = vec!["wn:c1".into()];
    assert_eq!(g.stage_candidates(6).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["wn:c1", "wn:p1"]);
    // What each app brings is counted whether it is left out or not.
    let mut bringing: Vec<(&str, usize)> = g.continue_providers().into_iter().map(|(provider, count, _)| (provider, count)).collect();
    bringing.sort();
    assert_eq!(bringing, [("tv.canal", 2), ("tv.plex", 1)]);
    g.unmute_provider("tv.canal");
    assert_eq!(ids(&g), ["wn:c1", "wn:c2"]);
}

#[test]
fn a_layout_saved_before_muting_still_loads() {
    let l: Layout = serde_json::from_str(r#"{"hidden":[],"pinned_apps":[],"row_order":[],"stage_pins":[]}"#).unwrap();
    assert!(l.muted_providers.is_empty());
}

#[test]
fn no_provider_takes_more_than_half_the_stage_while_another_waits() {
    let mut g = Graph::default();
    let mut items: Vec<Item> = (0..8).map(|i| watching(&format!("wn:c{i}"), "tv.canal", &format!("Canal {i}"), 100 - i)).collect();
    items.extend((0..2).map(|i| watching(&format!("wn:p{i}"), "tv.plex", &format!("Plex {i}"), 50 - i)));
    g.replace_source("tvprovider", items);
    let stage = |g: &Graph, cap| g.stage_candidates(cap).iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    // Three places each way, then the one passed over fills the place still free.
    assert_eq!(stage(&g, 6), ["wn:c0", "wn:c1", "wn:c2", "wn:p0", "wn:p1", "wn:c3"]);
    // Two pins leave four places, so two for each.
    g.replace_source("apps", vec![app("a", "A", None), app("b", "B", None)]);
    g.layout.stage_pins = vec!["app:a".into(), "app:b".into()];
    assert_eq!(stage(&g, 6), ["app:a", "app:b", "wn:c0", "wn:c1", "wn:p0", "wn:p1"]);
    // On its own, one provider has every place.
    g.layout.stage_pins.clear();
    g.mute_provider("tv.plex");
    assert_eq!(stage(&g, 6), ["wn:c0", "wn:c1", "wn:c2", "wn:c3", "wn:c4", "wn:c5"]);
}

#[test]
fn channels_sort_by_number_and_schedule_finds_now() {
    let mut g = Graph::default();
    let mut c10 = Item::content("chan:10", ItemKind::Channel, "tvprovider", "Ten", DeepLink::Tune("t".into()));
    c10.subtitle = Some("10".into());
    c10.channel_id = Some(10);
    let mut c2 = Item::content("chan:2", ItemKind::Channel, "tvprovider", "ABC", DeepLink::Tune("a".into()));
    c2.subtitle = Some("2".into());
    c2.channel_id = Some(2);
    let mut p = Item::content("prog:1", ItemKind::Program, "tvprovider", "News", DeepLink::Tune("a".into()));
    p.channel_id = Some(2);
    p.airing_start_ms = Some(100);
    p.airing_end_ms = Some(200);
    g.replace_source("tvprovider", vec![c10, c2, p]);
    let ids: Vec<&str> = g.channels().iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, vec!["chan:2", "chan:10"]);
    assert_eq!(g.airing_index(150).get(&2).map(|i| i.title.as_str()), Some("News"));
    assert!(!g.airing_index(250).contains_key(&2));
    assert_eq!(g.schedule_index(0, 1000).get(&2).map(Vec::len), Some(1));
}

fn numbered(source: &str, owner: Option<&str>, n: usize) -> Item {
    let id = if source == "tvprovider" { format!("chan:{n}") } else { format!("{source}:ch:{n}") };
    let mut ch = Item::content(&id, ItemKind::Channel, source, &format!("{n} on {source}"), DeepLink::Tune(id.clone()));
    ch.subtitle = Some(n.to_string());
    ch.channel_id = Some(n as i64);
    ch.owner = owner.map(str::to_string);
    ch
}

#[test]
fn a_channel_opened_from_lounge_leads_live_now_across_refreshes() {
    let day = 86_400_000;
    let mut g = Graph::default();
    let tuner = || (1..=200).map(|n| numbered("tvprovider", Some("tv.tuner"), n)).collect::<Vec<_>>();
    let streams = || (1001..=1080).map(|n| numbered("plugin:tw", None, n)).collect::<Vec<_>>();
    g.replace_source("tvprovider", tuner());
    g.replace_source("plugin:tw", streams());
    let ids = |g: &Graph, now: i64| g.live_now(60, now).iter().map(|it| it.id.clone()).collect::<Vec<_>>();
    g.note_opened("chan:150", 10 * day);
    g.note_opened("plugin:tw:ch:1070", 11 * day);
    // The clock was set back in between, and the newest still leads.
    g.note_opened("chan:9", day);
    g.replace_source("tvprovider", tuner());
    g.replace_source("plugin:tw", streams());
    let row = ids(&g, 12 * day);
    assert_eq!(row[..5], ["chan:9", "plugin:tw:ch:1070", "chan:150", "chan:1", "chan:2"]);
    assert_eq!(row.len(), 60);
    assert_eq!(row.iter().collect::<HashSet<_>>().len(), 60);
    // Months later they stand by their numbers again.
    assert_eq!(ids(&g, 100 * day)[..2], ["chan:1", "chan:2"]);
    // What is hidden stays hidden.
    g.hide("chan:9");
    assert!(!ids(&g, 12 * day).contains(&"chan:9".to_string()));
    // Many channels opened leave most of the row to the others.
    for n in 100..160 {
        g.note_opened(&format!("chan:{n}"), 12 * day + n);
    }
    let row = ids(&g, 13 * day);
    assert_eq!((row[0].as_str(), row[19].as_str(), row[20].as_str()), ("chan:159", "chan:140", "chan:1"));
    // A plugin that is gone takes what was opened with it.
    g.forget_opened("plugin:tw:");
    assert_eq!(g.opened_ms("plugin:tw:ch:1070"), None);
}

#[test]
fn every_source_gets_its_share_of_live_now() {
    let mut g = Graph::default();
    let many = |source: &str, owner: Option<&str>, from: usize, n: usize| (from..from + n).map(|n| numbered(source, owner, n)).collect::<Vec<_>>();
    let of = |g: &Graph, id: &str| g.live_now(60, 0).iter().filter(|it| it.id.starts_with(id)).count();
    // Two apps listing channels with the TV count as two sources.
    let tuners: Vec<Item> = many("tvprovider", Some("tv.tuner"), 1, 300).into_iter().chain(many("tvprovider", Some("tv.free"), 1000, 200)).collect();
    g.replace_source("tvprovider", tuners);
    g.replace_source("plugin:tw", many("plugin:tw", None, 5000, 8));
    assert_eq!(g.live_now(60, 0).len(), 60);
    assert_eq!(of(&g, "plugin:tw"), 8);
    assert_eq!((of(&g, "chan:1000"), g.live_now(60, 0).iter().filter(|it| it.owner.as_deref() == Some("tv.free")).count()), (1, 26));
    // The order is still by number.
    let numbers: Vec<i64> = g.live_now(60, 0).iter().filter_map(|it| it.channel_id).collect();
    assert!(numbers.is_sorted());
    // More sources than places: the first ones get one each.
    assert_eq!(g.live_now(2, 0).len(), 2);
    // Where everything fits, everything shows.
    assert_eq!(g.live_now(508, 0).len(), 508);
}

#[test]
fn whatever_plays_a_channel_counts_as_opening_it() {
    let play = |url: &str, title: &str| DeepLink::Play { url: url.into(), title: title.into(), start_ms: None, headers: Default::default(), audio: false };
    let mut g = Graph::default();
    let mut one = Item::content("plugin:p:ch:1", ItemKind::Channel, "plugin:p", "One", play("http://tuner/1", "One"));
    one.channel_id = Some(1);
    let app = DeepLink::LaunchApp { package: "tv.app".into(), activity: String::new() };
    let mut two = Item::content("plugin:p:ch:2", ItemKind::Channel, "plugin:p", "Two", app.clone());
    two.channel_id = Some(2);
    let on = |id: &str, channel: i64, link: DeepLink| {
        let mut it = Item::content(id, ItemKind::Program, "plugin:p", id, link);
        it.channel_id = Some(channel);
        it
    };
    g.replace_source("plugin:p", vec![one, two, on("news", 1, DeepLink::None), on("film", 2, app.clone()), on("recording", 1, play("http://tuner/rec", "News"))]);
    let opened = |id: &str, link: &DeepLink| g.channel_opened(id, link).map(|ch| ch.title.clone());
    assert_eq!(opened("plugin:p:ch:1", &DeepLink::None).as_deref(), Some("One"));
    assert_eq!(opened("news", &play("http://tuner/1", "One")).as_deref(), Some("One"));
    assert_eq!(opened("film", &app).as_deref(), Some("Two"));
    // A search result is no item of the home, and is titled after the programme.
    assert_eq!(opened("search:p:x", &play("http://tuner/1", "News at ten")).as_deref(), Some("One"));
    // A recording of a channel is not the channel, and an app opened by itself says nothing of one.
    assert_eq!(opened("recording", &play("http://tuner/rec", "News")), None);
    assert_eq!(opened("app:tv.app", &app), None);
    assert_eq!(opened("search:p:y", &DeepLink::None), None);
}

#[test]
fn a_stream_with_no_end_is_on_from_its_start() {
    let mut g = Graph::default();
    let mut ch = Item::content("chan:tw", ItemKind::Channel, "plugin:tw", "Someone", DeepLink::None);
    ch.channel_id = Some(7);
    let mut live = Item::content("prog:tw", ItemKind::Program, "plugin:tw", "Speedruns", DeepLink::None);
    live.channel_id = Some(7);
    live.airing_start_ms = Some(100);
    g.replace_source("plugin:tw", vec![ch, live]);
    assert!(!g.airing_index(50).contains_key(&7));
    assert_eq!(g.airing_index(5_000_000).get(&7).map(|i| i.title.as_str()), Some("Speedruns"));
    assert_eq!(g.live_now(60, 5_000_000).len(), 1);
    assert_eq!(g.schedule_index(1_000, 2_000).get(&7).map(Vec::len), Some(1));
    assert_eq!(g.next_airing_change(50), Some(100));
    assert_eq!(g.next_airing_change(200), None);
}

#[test]
fn layouts_never_repeat_an_entry() {
    let mut l = Layout { row_order: vec!["apps".into(), "live".into(), "apps".into()], pinned_apps: vec!["a".into(), "a".into()], stage_pins: vec!["x".into(), "y".into(), "x".into()], ..Default::default() };
    l.normalise();
    assert_eq!(l.row_order, vec!["apps", "live"]);
    assert_eq!(l.pinned_apps, vec!["a"]);
    assert_eq!(l.stage_pins, vec!["x", "y"]);
    let mut g = Graph::new(Layout::default());
    g.set_row_order(vec!["a".into(), "a".into()]);
    assert_eq!(g.layout.row_order, vec!["a"]);
}

#[test]
fn stage_pins_respect_the_cap() {
    let mut g = Graph::default();
    let apps: Vec<Item> = (0..5).map(|i| app(&format!("p{i}"), "A", None)).collect();
    g.replace_source("apps", apps);
    g.layout.stage_pins = (0..5).map(|i| format!("app:p{i}")).collect();
    assert_eq!(g.stage_candidates(3).len(), 3);
}

#[test]
fn a_control_is_lit_by_its_own_light_and_kept_off_the_stage() {
    let mut lamp = Item::content("plugin:h:lamp", ItemKind::Program, "plugin:h", "Lamp", DeepLink::None);
    assert!(!lamp.is_control());
    lamp.glyph = Some("light".into());
    lamp.on = Some(true);
    lamp.tint = Some(0xFF5599FF);
    assert!(lamp.is_control());
    assert_eq!(lamp.light(), 0xFF5599FF);
    // Off, it gives off no colour of its own.
    lamp.on = Some(false);
    assert_eq!(lamp.light(), color::HOUSELIGHT);
    // A scene has no state, and keeps the colour it was given.
    lamp.on = None;
    assert_eq!(lamp.light(), 0xFF5599FF);

    let mut g = Graph::default();
    g.replace_source("plugin:h", vec![lamp]);
    g.replace_source("apps", vec![app("p", "A", None)]);
    g.layout.stage_pins = vec!["plugin:h:lamp".into(), "app:p".into()];
    assert_eq!(g.stage_candidates(6).iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["app:p"]);
}

#[test]
fn an_item_stored_before_controls_still_loads() {
    let stored = serde_json::to_value(Item::content("plugin:h:film", ItemKind::Program, "plugin:h", "Film", DeepLink::None)).unwrap();
    let mut old = stored.as_object().unwrap().clone();
    for field in ["glyph", "on", "tint", "more"] {
        old.remove(field);
    }
    let item: Item = serde_json::from_value(old.into()).unwrap();
    assert_eq!((item.glyph, item.on, item.tint, item.more), (None, None, None, None));
}

#[test]
fn a_plugin_s_row_holds_what_it_put_there_and_nothing_hidden() {
    let mut g = Graph::default();
    let tile = |id: &str, row: &str| {
        let mut it = Item::content(id, ItemKind::Program, "plugin:h", id, DeepLink::None);
        it.row = Some(row.into());
        it
    };
    g.replace_source("plugin:h", vec![tile("plugin:h:a", "here"), tile("plugin:h:b", "here"), tile("plugin:h:c", "rooms")]);
    g.layout.hidden.insert("plugin:h:b".into());
    assert_eq!(g.plugin_row("h", "here").iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["plugin:h:a"]);
    assert_eq!(g.plugin_row("h", "rooms").len(), 1);
    assert!(g.plugin_row("h", "nowhere").is_empty());
}

#[test]
fn overlapping_entries_give_the_same_programme_every_time() {
    let mut g = Graph::default();
    let programme = |id: &str, start: i64| {
        let mut p = Item::content(id, ItemKind::Program, "t", id, DeepLink::None);
        p.channel_id = Some(1);
        p.airing_start_ms = Some(start);
        p.airing_end_ms = Some(1000);
        p
    };
    g.replace_source("t", vec![programme("p:a", 0), programme("p:b", 100), programme("p:c", 100)]);
    assert_eq!(g.airing_index(500).get(&1).map(|i| i.id.as_str()), Some("p:c"));
}

#[test]
fn the_next_change_is_the_nearest_boundary() {
    let mut g = Graph::default();
    let mut a = Item::content("p:1", ItemKind::Program, "t", "A", DeepLink::None);
    a.airing_start_ms = Some(100);
    a.airing_end_ms = Some(200);
    let mut b = Item::content("p:2", ItemKind::Program, "t", "B", DeepLink::None);
    b.airing_start_ms = Some(200);
    b.airing_end_ms = Some(400);
    g.replace_source("t", vec![a, b]);
    assert_eq!(g.next_airing_change(150), Some(200));
    assert_eq!(g.next_airing_change(250), Some(400));
    assert_eq!(g.next_airing_change(400), None);
}

#[test]
fn replace_source_keeps_other_sources() {
    let mut g = Graph::default();
    g.replace_source("apps", vec![app("a", "A", None)]);
    let mut ch = Item::app("x", "y", "Channel");
    ch.id = "chan:1".into();
    ch.kind = ItemKind::Channel;
    ch.source = "tif".into();
    g.replace_source("tif", vec![ch]);
    g.replace_source("apps", vec![]);
    assert_eq!(g.len(), 1);
    assert!(g.get("chan:1").is_some());
}
