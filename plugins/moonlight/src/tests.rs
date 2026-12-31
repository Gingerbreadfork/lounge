use super::*;
use sdk::Plugin;

#[test]
fn addresses_are_read_as_typed() {
    let pcs = parse_hosts("gaming-pc, 192.168.0.50:47989 http://[fd00::5]/ Den-PC:48000; gaming-pc");
    assert_eq!(pcs.iter().map(Address::key).collect::<Vec<_>>(), ["gaming-pc:47989", "192.168.0.50:47989", "fd00::5:47989", "den-pc:48000"]);
    assert_eq!(pcs[2].status_url(), "http://[fd00::5]:47989/serverinfo?uniqueid=0123456789ABCDEF");
    assert_eq!(pcs[3].web_url("/api/apps"), "https://den-pc:48001/api/apps");
    assert_eq!(pcs[2].web_url("/api/covers/2"), "https://[fd00::5]:47990/api/covers/2");
    let login = Login { username: "me".into(), password: "p@ss word".into() };
    assert_eq!(login.header(), "Basic bWU6cEBzcyB3b3Jk");
    assert_eq!(parse_hosts("pc:notaport")[0].port, GAMESTREAM_PORT);
    assert_eq!(parse_hosts("gaming-pc，192.168.0.50").len(), 2);
    assert!(parse_hosts(" , ").is_empty());
    // The web page's address names the PC too.
    assert_eq!(parse_hosts("https://gaming-pc:47990/")[0].key(), "gaming-pc:47989");
    assert_eq!(parse_hosts("gaming-pc:47990")[0].key(), "gaming-pc:47989");
    assert_eq!(parse_hosts("https://gaming-pc")[0].key(), "gaming-pc:47989");
    assert_eq!(parse_hosts("https://den:48001")[0].key(), "den:48000");
}

#[test]
fn the_status_names_the_pc_and_what_runs() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><hostname>GAMING &amp; PC</hostname><appversion>2025.628.4510</appversion><GfeVersion>3.23.0.74</GfeVersion><uniqueid>0F3A7E5C-9F4D-4B6E-8A9A-1C2D3E4F5A6B</uniqueid><HttpsPort>47984</HttpsPort><ExternalPort>47989</ExternalPort><mac>00:00:00:00:00:00</mac><PairStatus>0</PairStatus><currentgame>1178646165</currentgame><state>SUNSHINE_SERVER_BUSY</state></root>"#;
    let info = parse_server_info(xml).unwrap();
    assert_eq!(info.hostname, "GAMING & PC");
    assert_eq!(info.unique_id, "0F3A7E5C-9F4D-4B6E-8A9A-1C2D3E4F5A6B");
    assert_eq!(info.running, Some(1178646165));
    let idle = parse_server_info(&xml.replace("SUNSHINE_SERVER_BUSY", "SUNSHINE_SERVER_FREE").replace("1178646165", "0")).unwrap();
    assert_eq!(idle.running, None);
    // A GameStream PC says busy without naming the app id.
    let gfe = parse_server_info("<root status_code=\"200\"><hostname>DEN</hostname><uniqueid>abc</uniqueid><state>MJOLNIR_SERVER_BUSY</state></root>").unwrap();
    assert_eq!(gfe.running, None);
    assert!(parse_server_info("<html>router</html>").is_none());
}

#[test]
fn app_ids_follow_sunshines_hashing() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    // Boost's checksum cast to a signed int and made positive.
    assert_eq!(app_ids("123456789", None, 0)[0], 873_187_034);
    let with_cover = app_ids("Desktop", Some(b"png bytes"), 3);
    let digest = hex(&Sha256::digest(b"png bytes"));
    assert_eq!(with_cover[0], (crc32(format!("Desktop{digest}").as_bytes()) as i32).unsigned_abs());
    assert_eq!(with_cover[1], (crc32(format!("Desktop{digest}3").as_bytes()) as i32).unsigned_abs());
    assert_eq!(with_cover[2], 4);
    assert_ne!(app_ids("Desktop", None, 0)[0], with_cover[0]);
    // A name keeps its spaces, since Sunshine hashed them.
    assert_ne!(app_ids(" Desktop", None, 0)[0], app_ids("Desktop", None, 0)[0]);
}

#[test]
fn a_cover_address_changes_with_the_app_at_its_position() {
    let app = |name: &str, image: &str| App { name: name.into(), image_path: image.into(), index: 1, ids: Vec::new() };
    let path = cover_path(&app("Hades", "hades.png"));
    assert!(path.starts_with("/api/covers/1#") && path.len() == "/api/covers/1#".len() + 8, "{path}");
    assert_eq!(path, cover_path(&app("Hades", "hades.png")));
    assert_ne!(path, cover_path(&app("Celeste", "celeste.png")));
    assert_ne!(path, cover_path(&app("Hades", "hades-2.png")));
}

fn pc() -> Pc {
    Pc {
        address: Address { host: "gaming-pc".into(), port: 47989 },
        unique_id: Some("0F3A7E5C-9F4D-4B6E-8A9A-1C2D3E4F5A6B".into()),
        hostname: Some("GAMING-PC".into()),
        online: true,
        running: Some(77),
        running_since_ms: Some(500),
        web: Web::Fine,
        apps: vec![
            App { name: "Desktop".into(), image_path: "desktop.png".into(), index: 0, ids: vec![5, 1] },
            App { name: "Elden Ring ".into(), image_path: "".into(), index: 1, ids: vec![77, 2] },
            App { name: "Steam Big Picture".into(), image_path: "steam.png".into(), index: 2, ids: Vec::new() },
        ],
        ..Pc::default()
    }
}

#[test]
fn a_running_game_resumes_and_the_rest_launch_by_name() {
    let items = items(&[pc()], "com.limelight", 1_000);
    assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["running:gaming-pc:47989", "pc:gaming-pc:47989", "game:gaming-pc:47989:Desktop", "game:gaming-pc:47989:Elden Ring ", "game:gaming-pc:47989:Steam Big Picture"]);
    assert_eq!(items[0].kind, ItemKind::Resume);
    assert_eq!(items[0].title, "Elden Ring");
    assert_eq!(items[0].subtitle.as_deref(), Some("Running on GAMING-PC"));
    assert_eq!((items[0].position_ms, items[0].last_used_ms), (Some(0), Some(500)));
    assert_eq!(items[0].action.view.as_deref(), Some("intent:#Intent;component=com.limelight/com.limelight.ShortcutTrampoline;S.UUID=0F3A7E5C-9F4D-4B6E-8A9A-1C2D3E4F5A6B;end"));
    assert_eq!(items[1].subtitle.as_deref(), Some("Elden Ring running"));
    assert_eq!(items[1].row.as_deref(), Some("pcs"));
    // The name goes to Moonlight exactly as Sunshine has it, trailing space and all.
    assert_eq!(items[3].title, "Elden Ring");
    assert_eq!(items[3].action.view.as_deref(), Some("intent:#Intent;component=com.limelight/com.limelight.ShortcutTrampoline;S.UUID=0F3A7E5C-9F4D-4B6E-8A9A-1C2D3E4F5A6B;S.AppName=Elden%20Ring%20;end"));
    assert_eq!(items[4].action.fallback_launch.as_deref(), Some("com.limelight"));
    assert_eq!(items[2].weight, 3);
    assert_eq!(items[4].weight, 1);
    // One PC's games stay in the manifest's row, with no name under each.
    assert_eq!(items[3].subtitle, None);
    assert_eq!(items[3].row.as_deref(), Some("games"));
    assert!(items.iter().all(|i| i.kind != ItemKind::Row));
    let mut other = pc();
    other.address.host = "den".into();
    other.running = None;
    other.unique_id = None;
    other.hostname = None;
    other.online = false;
    let two = super::items(&[pc(), other], "com.limelight.noir", 0);
    let den = two.iter().find(|i| i.id == "pc:den:47989").unwrap();
    assert_eq!(den.subtitle.as_deref(), Some("Not answering"));
    assert_eq!(den.weight, 1);
    // A PC Moonlight cannot yet be pointed at just opens Moonlight.
    assert_eq!((den.action.view.as_deref(), den.action.launch.as_deref()), (None, Some("com.limelight.noir")));
    let den_game = two.iter().find(|i| i.id == "game:den:47989:Desktop").unwrap();
    assert_eq!(den_game.weight, 3);
    assert_eq!(two.iter().find(|i| i.id == "game:gaming-pc:47989:Desktop").unwrap().weight, 6);
}

#[test]
fn several_pcs_each_get_a_row_of_their_own() {
    let mut den = pc();
    den.address.host = "den".into();
    den.hostname = Some("DEN".into());
    den.running = None;
    let mut empty = pc();
    empty.address.host = "attic".into();
    empty.apps.clear();
    let made = items(&[pc(), den.clone(), empty], "com.limelight", 0);
    let rows: Vec<(&str, &str, Option<RowStyle>)> = made.iter().filter(|i| i.kind == ItemKind::Row).map(|i| (i.id.as_str(), i.title.as_str(), i.row_style)).collect();
    assert_eq!(rows, [("games:gaming-pc:47989", "Games on GAMING-PC", Some(RowStyle::Poster)), ("games:den:47989", "Games on DEN", Some(RowStyle::Poster))]);
    for game in made.iter().filter(|i| i.id.starts_with("game:")) {
        let pc = if game.id.starts_with("game:den:") { "den" } else { "gaming-pc" };
        assert_eq!(game.row.as_deref(), Some(format!("games:{pc}:47989").as_str()), "{}", game.id);
        // The row's title names the PC, so the tile need not.
        assert_eq!(game.subtitle, None, "{}", game.id);
    }
    // The same PC keeps its row's id when its name changes or it stops answering.
    let renamed = Pc { hostname: None, online: false, ..den.clone() };
    let again = items(&[pc(), renamed], "com.limelight", 0);
    let den_row = again.iter().find(|i| i.kind == ItemKind::Row && i.title == "Games on den").unwrap();
    assert_eq!(den_row.id, "games:den:47989");

    // A long name is cut to fit a row's title, and a long address gives a short id.
    let mut long = pc();
    long.address.host = format!("{}.lan", "x".repeat(80));
    long.hostname = Some("N".repeat(100));
    let made = items(&[pc(), long.clone()], "com.limelight", 0);
    let row = made.iter().find(|i| i.kind == ItemKind::Row && i.id != "games:gaming-pc:47989").unwrap();
    assert!(row.id.len() <= MAX_ROW_ID && row.title.chars().count() <= 60, "{} {}", row.id, row.title);
    assert_eq!(row.id, items(&[pc(), long], "com.limelight", 0).iter().find(|i| i.id == row.id).unwrap().id);
    assert!(made.iter().any(|i| i.row.as_deref() == Some(row.id.as_str())));

    // Past the limit on rows, the rest share the manifest's row with their name under each game.
    let many: Vec<Pc> = (0..MAX_ROWS + 2).map(|n| Pc { address: Address { host: format!("pc{n}"), port: 47989 }, hostname: Some(format!("PC{n}")), ..pc() }).collect();
    let made = items(&many, "com.limelight", 0);
    assert_eq!(made.iter().filter(|i| i.kind == ItemKind::Row).count(), MAX_ROWS);
    let last = made.iter().find(|i| i.id == format!("game:pc{}:47989:Desktop", MAX_ROWS + 1)).unwrap();
    assert_eq!((last.row.as_deref(), last.subtitle.as_deref()), (Some("games"), Some(format!("PC{}", MAX_ROWS + 1).as_str())));
}

const STATUS: &str = "<root status_code=\"200\"><hostname>GAMING-PC</hostname><uniqueid>abc</uniqueid><state>SUNSHINE_SERVER_FREE</state></root>";
const APPS: &str = r#"{"apps":[{"name":"Desktop","image-path":"desktop.png"},{"name":"Steam","image-path":null}]}"#;

#[test]
fn covers_carry_the_sign_in_as_a_header_and_never_in_the_address() {
    let tv = sdk::testing::Host::of::<Moonlight>();
    tv.set("hosts", "gaming-pc").set("username", "me").set("password", "p@ss word");
    tv.answer("http://gaming-pc:47989/serverinfo?uniqueid=0123456789ABCDEF", STATUS).answer("https://gaming-pc:47990/api/apps", APPS);
    let items = Moonlight::refresh(&RefreshContext::default()).unwrap();
    let basic = format!("Basic {}", sdk::base64_encode(b"me:p@ss word"));
    assert!(tv.requests().iter().all(|r| !r.url.contains("p%40ss")), "{:?}", tv.requests());
    assert_eq!(tv.requests()[1].headers.get("Authorization"), Some(&basic));

    let desktop = items.iter().find(|i| i.id == "game:gaming-pc:47989:Desktop").unwrap();
    let poster = desktop.poster.as_deref().unwrap();
    assert!(poster.starts_with("https://gaming-pc:47990/api/covers/0#"), "{poster}");
    assert_eq!(desktop.sent_with_pictures().get("Authorization"), Some(&basic));
    // Nothing in any address names the sign-in, and only a cover on Sunshine carries it.
    for item in &items {
        for address in [&item.poster, &item.thumbnail, &item.logo].into_iter().flatten() {
            assert!(!address.contains("me:") && !address.contains("p%40ss") && !address.contains('@'), "{address}");
        }
        assert_eq!(item.picture_headers.is_empty(), item.poster.is_none(), "{}", item.id);
    }
    let resumed = running_item(&Pc { running: Some(5), ..pc() }, "com.limelight", 0);
    assert!(resumed.poster.as_deref().is_some_and(|p| p.starts_with("https://gaming-pc:47990/api/covers/0#")), "{:?}", resumed.poster);
    assert_eq!(resumed.sent_with_pictures().get("Authorization"), Some(&basic));
    // A changed password leaves the address the same, so the kept picture still stands.
    drop(tv);
    let tv = sdk::testing::Host::of::<Moonlight>();
    tv.set("hosts", "gaming-pc").set("username", "me").set("password", "another");
    tv.answer("http://gaming-pc:47989/serverinfo?uniqueid=0123456789ABCDEF", STATUS).answer("https://gaming-pc:47990/api/apps", APPS);
    let again = Moonlight::refresh(&RefreshContext::default()).unwrap();
    let desktop_again = again.iter().find(|i| i.id == desktop.id).unwrap();
    assert_eq!(desktop_again.poster, desktop.poster);
    assert_ne!(desktop_again.picture_headers, desktop.picture_headers);
}

#[test]
fn a_search_finds_games_and_pcs_in_any_case_and_with_or_without_yo() {
    let tv = sdk::testing::Host::of::<Moonlight>();
    let game = |name: &str| App { name: name.into(), ..Default::default() };
    let pc = Pc { hostname: Some("Зелёный".into()), apps: vec![game("Elden Ring"), game("Тёмные души"), game("Черная книга")], ..pc() };
    tv.keep(PCS_KEY, serde_json::to_vec(&Cache { pcs: [("a".to_string(), pc)].into() }).unwrap());
    let found = |query: &str| Moonlight::search(query, 10).unwrap().into_iter().map(|i| i.title).collect::<Vec<_>>();
    assert_eq!(found("ELDEN"), ["Elden Ring"]);
    assert_eq!(found("темные"), ["Тёмные души"]);
    assert_eq!(found("Чёрная"), ["Черная книга"]);
    assert_eq!(found("зеленый"), ["Зелёный"]);
}

#[test]
fn a_fresh_app_list_keeps_what_was_learnt() {
    let mut pc = pc();
    pc.take_apps(vec![
        App { name: "Elden Ring ".into(), image_path: "".into(), index: 1, ids: Vec::new() },
        App { name: "Desktop".into(), image_path: "desktop.png".into(), index: 0, ids: Vec::new() },
        App { name: "Moved".into(), image_path: "".into(), index: 2, ids: Vec::new() },
    ]);
    assert_eq!(pc.apps[0].ids, [77, 2]);
    assert_eq!(pc.apps[1].ids, [5, 1]);
    assert!(pc.apps[2].ids.is_empty());
    assert_eq!(pc.running_app().map(App::title), Some("Elden Ring"));
    // An app that moved to another place is learnt again, since its ids may include it.
    let mut moved = pc.clone();
    moved.take_apps(vec![App { name: "Desktop".into(), image_path: "desktop.png".into(), index: 4, ids: Vec::new() }]);
    assert!(moved.apps[0].ids.is_empty());
    let idle = Pc { running: None, ..pc.clone() };
    assert_eq!(pc_item(&idle, "com.limelight", 0).subtitle.as_deref(), Some("Online, 3 games"));
    for (web, text) in [(Web::Refused, "Online, sign-in refused"), (Web::NoBasic, "Online, Apollo lists no games"), (Web::Forbidden, "Online, web page refused this TV"), (Web::Welcome, "Online, Sunshine has no sign-in yet")] {
        let pc = Pc { running: None, web, apps: Vec::new(), ..pc.clone() };
        assert_eq!(pc_item(&pc, "com.limelight", 0).subtitle.as_deref(), Some(text), "{web:?}");
    }
    let refused_name = Pc { online: false, reach: Reach::NotAllowed, ..pc.clone() };
    assert_eq!(pc_item(&refused_name, "com.limelight", 0).subtitle.as_deref(), Some("Not reachable by this name"));
    assert!(refused_name.unreachable_error().contains("IP address"));
}

#[test]
fn the_web_interface_answer_is_read() {
    let list: WebApps = serde_json::from_str(r#"{"env":{"PATH":"$(PATH)"},"apps":[{"name":"Desktop","image-path":"desktop.png","output":"","cmd":"","exclude-global-prep-cmd":false,"elevated":false,"auto-detach":true,"wait-all":true,"exit-timeout":5,"prep-cmd":[]},{"name":"Steam Big Picture","image-path":null,"detached":["steam://open/bigpicture"]},{"name":"  "}]}"#).unwrap();
    assert_eq!(list.apps.len(), 3);
    assert_eq!(list.apps[0].image_path.as_deref(), Some("desktop.png"));
    assert_eq!(list.apps[1].image_path, None);
    // A body without the list is not an empty list.
    assert!(serde_json::from_str::<WebApps>(r#"{"error":"Not Found"}"#).is_err());
    assert!(App { name: "a".into(), image_path: "Cover.PNG".into(), ..Default::default() }.has_cover());
    assert!(!App { name: "a".into(), image_path: "cover.jpg".into(), ..Default::default() }.has_cover());
    assert!(!App { name: "a".into(), ..Default::default() }.has_cover());
}
