use super::*;
use super::search::matches_words;
use super::sheets::hue;

#[test]
fn an_agent_s_answer_is_read_with_whether_it_managed() {
    let done = r#"{"response":{"speech":{"plain":{"speech":" Turned on the light ","extra_data":null}},"card":{},"language":"en","response_type":"action_done","data":{"success":[],"failed":[]}},"conversation_id":"01ABC","continue_conversation":false}"#;
    assert_eq!(read_answer(done).unwrap(), Answer { speech: "Turned on the light".into(), failed: false, code: None, conversation: Some("01ABC".into()) });
    let lost = r#"{"response":{"speech":{"plain":{"speech":"Sorry, I am not aware of any device called netflix"}},"response_type":"error","data":{"code":"no_valid_targets"}},"conversation_id":null}"#;
    assert_eq!(read_answer(lost).unwrap(), Answer { speech: "Sorry, I am not aware of any device called netflix".into(), failed: true, code: Some("no_valid_targets".into()), conversation: None });
    assert!(read_answer(r#"{"response":{"speech":{},"response_type":"action_done"}}"#).is_err());
    assert!(read_answer("<html>").is_err());
}

#[test]
fn the_agents_are_found_among_the_states_with_home_assistant_s_own_first() {
    let states = r#"[
            {"entity_id":"light.kitchen","state":"on","attributes":{"friendly_name":"Kitchen"}},
            {"entity_id":"conversation.claude","state":"unknown","attributes":{"friendly_name":"Claude"}},
            {"entity_id":"conversation.home_assistant","state":"unknown","attributes":{"friendly_name":"Home Assistant","supported_features":1}},
            {"entity_id":"conversation.local_model","state":"unknown","attributes":{}}
        ]"#;
    let mut read = Found::default();
    assert_eq!(read.take(states), Ok(4));
    let (things, found) = (read.entities, read.agents);
    assert_eq!(things.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["light.kitchen"]);
    let _tv = sdk::testing::Host::of::<HomeAssistant>();
    Agents::keep(found);
    let list = Agents::load().list;
    let names: Vec<(&str, &str)> = list.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
    assert_eq!(names, [("conversation.home_assistant", "Home Assistant"), ("conversation.claude", "Claude"), ("conversation.local_model", "Local model")]);

    // Its own answers until another is picked, and again once the picked one has gone.
    let mut agents = Agents { list, picked: None };
    assert_eq!(agents.chosen().id, OWN_AGENT);
    agents.picked = Some("conversation.claude".into());
    assert_eq!(agents.chosen().name, "Claude");
    agents.picked = Some("conversation.gone".into());
    assert_eq!(agents.chosen().id, OWN_AGENT);
    assert_eq!(Agents::default().chosen(), Agent { id: OWN_AGENT.into(), name: "Home Assistant".into() });

    agents.picked = Some("conversation.claude".into());
    let sheet = agent_sheet(&agents);
    assert_eq!(sheet.subtitle.as_deref(), Some("Answers come from Claude"));
    let rows: Vec<(&str, Option<&str>, Option<bool>)> = sheet.rows.iter().map(|r| (r.title.as_str(), r.resolve.as_deref(), r.on)).collect();
    assert_eq!(
        rows,
        [
            ("In Home Assistant", None, None),
            ("Home Assistant", Some("agent:conversation.home_assistant"), None),
            ("Claude", Some("agent:conversation.claude"), Some(true)),
            ("Local model", Some("agent:conversation.local_model"), None),
        ]
    );
}
use lounge_plugin_sdk::SheetRowKind;

/// A home as Home Assistant lists it, with kinds the plugin does not show and one thing that is gone.
const HOME: &str = r#"[
        {"entity_id":"sun.sun","state":"below_horizon","attributes":{"elevation":-6.74,"rising":false,"friendly_name":"Sun"},"last_changed":"2026-11-20T12:00:00.634546+00:00","last_reported":"2026-11-20T12:00:00.634546+00:00","last_updated":"2026-11-20T12:00:00.634546+00:00","context":{"id":"01M7WTEV82JPMHHH4VW4Q5PM17","parent_id":null,"user_id":null}},
        {"entity_id":"update.demo_add_on","state":"on","attributes":{"installed_version":"1.0.0","friendly_name":"Demo add-on"}},
        {"entity_id":"sensor.power_consumption","state":"100","attributes":{"device_class":"power","unit_of_measurement":"W","friendly_name":"Power consumption"}},
        {"entity_id":"binary_sensor.movement_backyard","state":"on","attributes":{"device_class":"motion","friendly_name":"Movement Backyard"}},
        {"entity_id":"light.ghost_lamp","state":"unavailable","attributes":{"restored":true,"supported_color_modes":["onoff"],"friendly_name":"Ghost Lamp","supported_features":0}},
        {"entity_id":"light.ceiling_lights","state":"on","attributes":{"min_color_temp_kelvin":2000,"max_color_temp_kelvin":6535,"supported_color_modes":["color_temp","hs"],"color_mode":"color_temp","brightness":180,"color_temp_kelvin":2631,"hs_color":[28.55,67.974],"rgb_color":[255,164,82],"friendly_name":"Ceiling Lights","supported_features":0},"last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T15:00:00+00:00"},
        {"entity_id":"light.living_room_lamp","state":"on","attributes":{"supported_color_modes":["hs"],"color_mode":"hs","brightness":153,"rgb_color":[255,64,112],"friendly_name":"Living Room Lamp","supported_features":0}},
        {"entity_id":"light.living_room","state":"on","attributes":{"min_color_temp_kelvin":2000,"max_color_temp_kelvin":6535,"supported_color_modes":["color_temp","hs"],"brightness":166,"color_temp_kelvin":null,"rgb_color":[255,114,97],"entity_id":["light.ceiling_lights","light.living_room_lamp"],"friendly_name":"Living Room","supported_features":0}},
        {"entity_id":"cover.living_room_window","state":"open","attributes":{"current_position":70,"current_tilt_position":50,"friendly_name":"Living Room Window","supported_features":255}},
        {"entity_id":"climate.heatpump","state":"heat","attributes":{"hvac_modes":["heat","off"],"min_temp":7.0,"max_temp":35.0,"current_temperature":19.5,"temperature_unit":"°C","temperature":21.0,"hvac_action":"heating","friendly_name":"HeatPump","supported_features":385}},
        {"entity_id":"fan.living_room_fan","state":"off","attributes":{"preset_modes":["auto","smart","sleep","on"],"direction":"forward","oscillating":false,"percentage":null,"percentage_step":33.333333333333336,"preset_mode":null,"friendly_name":"Living Room Fan","supported_features":55}},
        {"entity_id":"media_player.living_room","state":"playing","attributes":{"volume_level":0.4,"is_volume_muted":false,"media_title":"Kind of Blue","source_list":["dvd","youtube"],"source":"dvd","friendly_name":"Living Room","supported_features":152509}},
        {"entity_id":"switch.living_room_child_lock","state":"off","attributes":{"friendly_name":"Living Room Child lock"}},
        {"entity_id":"switch.decorative_lights","state":"on","attributes":{"assumed_state":true,"friendly_name":"Decorative Lights"}},
        {"entity_id":"scene.movie_time","state":"unknown","attributes":{"entity_id":["light.ceiling_lights","light.living_room_lamp"],"id":"lounge_movie_time","friendly_name":"Movie time"}},
        {"entity_id":"scene.living_room_relax","state":"2026-11-19T20:00:00+00:00","attributes":{"group_name":"Living Room","is_dynamic":false,"friendly_name":"Living Room Relax"}},
        {"entity_id":"light.kitchen_lights","state":"off","attributes":{"supported_color_modes":["onoff"],"color_mode":null,"friendly_name":"Kitchen Lights","supported_features":0}},
        {"entity_id":"switch.kitchen_plug","state":"on","attributes":{"device_class":"outlet","friendly_name":"Kitchen Plug"}},
        {"entity_id":"sensor.kitchen_plug_temperature","state":"35.2","attributes":{"device_class":"temperature","unit_of_measurement":"°C","friendly_name":"Kitchen Plug Temperature"}},
        {"entity_id":"sensor.kitchen_temperature","state":"21.4","attributes":{"device_class":"temperature","unit_of_measurement":"°C","friendly_name":"Kitchen Temperature"}},
        {"entity_id":"sensor.kitchen_humidity","state":"48","attributes":{"device_class":"humidity","unit_of_measurement":"%","friendly_name":"Kitchen Humidity"}},
        {"entity_id":"lock.kitchen_door","state":"unlocked","attributes":{"friendly_name":"Kitchen Door","supported_features":0},"last_changed":"2026-11-20T14:03:00+00:00","last_updated":"2026-11-20T14:03:00+00:00"},
        {"entity_id":"vacuum.robo","state":"docked","attributes":{"fan_speed_list":["min","medium","high","max"],"fan_speed":"medium","cleaned_area":0,"friendly_name":"Robo","supported_features":32700}},
        {"entity_id":"binary_sensor.kitchen_window","state":"off","attributes":{"device_class":"window","friendly_name":"Kitchen Window"}},
        {"entity_id":"binary_sensor.kitchen_leak","state":"off","attributes":{"device_class":"moisture","friendly_name":"Kitchen Leak"}},
        {"entity_id":"light.office_lamp","state":"unavailable","attributes":{"supported_color_modes":["brightness"],"friendly_name":"Office Lamp","supported_features":0}},
        {"entity_id":"climate.ecobee","state":"heat_cool","attributes":{"hvac_modes":["off","cool","heat_cool","auto","dry","fan_only"],"min_temp":7,"max_temp":35,"fan_modes":["on_low","on_high","auto_low","auto_high","off"],"preset_modes":["home","eco","away"],"current_temperature":23,"temperature_unit":"°C","target_temp_high":24,"target_temp_low":21,"fan_mode":"auto_low","preset_mode":"home","friendly_name":"Ecobee","supported_features":442}},
        {"entity_id":"lock.front_door","state":"locked","attributes":{"friendly_name":"Front Door","supported_features":0}},
        {"entity_id":"binary_sensor.front_door","state":"on","attributes":{"device_class":"door","friendly_name":"Front door Door"},"last_changed":"2026-11-20T15:50:30.123456+00:00","last_updated":"2026-11-20T15:50:30.123456+00:00"},
        {"entity_id":"binary_sensor.hall_smoke","state":"off","attributes":{"device_class":"smoke","friendly_name":"Hall Smoke"}},
        {"entity_id":"sensor.hall_sensor_battery","state":"9","attributes":{"device_class":"battery","unit_of_measurement":"%","friendly_name":"Hall Sensor Battery"}},
        {"entity_id":"alarm_control_panel.house_alarm","state":"disarmed","attributes":{"code_format":null,"changed_by":null,"code_arm_required":false,"friendly_name":"House Alarm","supported_features":7}},
        {"entity_id":"camera.porch","state":"idle","attributes":{"access_token":"0123abcd","entity_picture":"/api/camera_proxy/camera.porch?token=0123abcd","friendly_name":"Porch","supported_features":0}},
        {"entity_id":"cover.garage_door","state":"closed","attributes":{"is_closed":true,"device_class":"garage","friendly_name":"Garage Door","supported_features":3}},
        {"entity_id":"lock.cellar_door","state":"locked","attributes":{"code_format":"\\d{4}","friendly_name":"Cellar Door","supported_features":0}},
        {"entity_id":"scene.good_night","state":"unknown","attributes":{"entity_id":["light.ceiling_lights","light.kitchen_lights"],"id":"lounge_good_night","friendly_name":"Good night"}},
        {"entity_id":"script.welcome_home","state":"off","attributes":{"last_triggered":null,"mode":"single","current":0,"friendly_name":"Welcome home"}},
        {"entity_id":"camera.drive","state":"streaming","attributes":{"access_token":"feed5678","entity_picture":"/api/camera_proxy/camera.drive?token=feed5678","friendly_name":"Drive","supported_features":3}},
        {"entity_id":"fan.hidden_fan","state":"off","attributes":{"friendly_name":"Hidden Fan","supported_features":0}},
        {"entity_id":"input_boolean.guest_mode","state":"off","attributes":{"editable":false,"friendly_name":"Guest mode"}},
        {"entity_id":"person.ana","state":"home","attributes":{"editable":false,"id":"ana","friendly_name":"Ana"}},
        {"entity_id":"person.ben","state":"home","attributes":{"editable":false,"id":"ben","friendly_name":"Ben"}},
        {"entity_id":"person.dee","state":"not_home","attributes":{"editable":false,"id":"dee","friendly_name":"Dee"}},
        {"entity_id":"weather.home","state":"cloudy","attributes":{"temperature":11.6,"temperature_unit":"°C","humidity":82,"friendly_name":"Home","supported_features":3}},
        {"entity_id":"sensor.ana_s_phone_battery_level","state":"7","attributes":{"device_class":"battery","unit_of_measurement":"%","friendly_name":"Ana's Phone Battery Level"}},
        {"entity_id":"sensor.outside_temperature_battery","state":"62","attributes":{"device_class":"battery","unit_of_measurement":"%","friendly_name":"Outside Temperature Battery"}}
    ]"#;

/// What the rooms template answers for that home, as Home Assistant writes it.
const ROOMS_ANSWER: &str = r#"{"areas": [
        {"d": [["media_player.living_room", "switch.living_room_child_lock"]], "e": ["fan.living_room_fan", "media_player.living_room", "switch.living_room_child_lock", "scene.living_room_relax", "light.ceiling_lights", "light.living_room_lamp", "light.living_room", "climate.heatpump", "switch.decorative_lights", "cover.living_room_window"], "id": "living_room", "name": "Living Room"},
        {"d": [["sensor.kitchen_temperature", "sensor.kitchen_humidity"], ["switch.kitchen_plug", "sensor.kitchen_plug_temperature"]], "e": ["binary_sensor.kitchen_window", "binary_sensor.kitchen_leak", "light.kitchen_lights", "switch.kitchen_plug", "sensor.kitchen_plug_temperature", "sensor.kitchen_temperature", "sensor.kitchen_humidity", "lock.kitchen_door", "vacuum.robo"], "id": "kitchen", "name": "Kitchen"},
        {"d": [], "e": ["light.office_lamp", "climate.ecobee"], "id": "buro_cafe", "name": "Büro & Café"},
        {"d": [], "e": ["lock.front_door", "binary_sensor.front_door", "binary_sensor.hall_smoke", "sensor.hall_sensor_battery", "alarm_control_panel.house_alarm", "camera.porch"], "id": "hall", "name": "Hall"},
        {"d": [], "e": ["lock.cellar_door", "cover.garage_door"], "id": "garage", "name": "Garage"},
        {"d": [], "e": [], "id": "attic", "name": "Attic"}],
        "hidden": ["fan.hidden_fan"], "label": ["light.ceiling_lights", "cover.living_room_window", "light.office_lamp", "climate.ecobee"], "label_found": true, "labels": true, "phones": ["sensor.ana_s_phone_battery_level"]}"#;

const BASE: &str = "http://192.168.0.20:8123";
const TOKEN: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.long.lived";

/// Three minutes past four that afternoon, a little over twelve minutes after the front door opened.
fn now() -> i64 {
    sdk::epoch_ms(2026, 11, 20, 16, 3, 0, 0)
}

fn states() -> Vec<Entity> {
    read_states(HOME).unwrap()
}

fn registry() -> Registry {
    let mut registry = Registry { sig: "s".into(), at_ms: now(), home_name: Some("Home".into()), ..Default::default() };
    registry.take(serde_json::from_str(ROOMS_ANSWER).unwrap());
    registry
}

/// The home with this TV in `here`, as a refresh would sort it out.
fn home_in(here: Option<&str>) -> Home {
    Home::build(states(), &registry(), here, &Options::default(), now())
}

/// The same home after `change` has been made to one thing's state.
fn home_after(here: Option<&str>, changes: &[(&str, &str)]) -> Home {
    let mut states = states();
    for (id, state) in changes {
        states.iter_mut().find(|e| e.id == *id).unwrap_or_else(|| panic!("no {id}")).state = state.to_string();
    }
    Home::build(states, &registry(), here, &Options::default(), now())
}

fn thing(id: &str) -> Entity {
    states().into_iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no {id}"))
}

fn one(state: &str) -> Entity {
    Entity::read(serde_json::from_str(state).unwrap(), false).unwrap()
}

fn lines(items: &[Item]) -> Vec<(&str, &str, &str)> {
    items.iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref().unwrap_or(""))).collect()
}

fn row<'a>(items: &'a [Item], row: &str) -> Vec<&'a Item> {
    items.iter().filter(|i| i.row.as_deref() == Some(row)).collect()
}

/// The title the refresh gives a row, if it gives one.
fn titled<'a>(items: &'a [Item], row: &str) -> Option<&'a str> {
    items.iter().find(|i| i.kind == sdk::ItemKind::Row && i.id == row).map(|i| i.title.as_str())
}

/// What a tile does: the press it sends, or the sheet it opens.
fn does(item: &Item) -> String {
    match (&item.action.resolve, &item.action.sheet) {
        (Some(press), _) => press.clone(),
        (None, Some(sheet)) => format!("opens {sheet}"),
        (None, None) => String::new(),
    }
}

/// A sheet's rows, one line each: the kind, the title, the value, then what the keys do. The
/// rows every device's sheet ends on, which put it among the favourites, are left to
/// [favourite_rows].
fn rows(sheet: &Sheet) -> Vec<String> {
    let own = sheet.rows.iter().position(|r| r.id == "g:home").unwrap_or(sheet.rows.len());
    described(&sheet.rows[..own])
}

/// The rows a device's sheet ends on, described as [rows] does.
fn favourite_rows(sheet: &Sheet) -> Vec<String> {
    let own = sheet.rows.iter().position(|r| r.id == "g:home").unwrap_or(sheet.rows.len());
    described(&sheet.rows[own..])
}

fn described(rows: &[SheetRow]) -> Vec<String> {
    rows.iter()
        .map(|r| {
            let keys = [("ok", &r.resolve), ("left", &r.down), ("right", &r.up), ("opens", &r.sheet), ("asks", &r.ask)];
            let does: Vec<String> = keys.into_iter().filter_map(|(key, action)| action.as_ref().map(|a| format!("{key} {a}"))).collect();
            format!("{:?} | {} | {} | {}", r.kind, r.title, r.value.as_deref().unwrap_or(""), does.join(", ")).trim_end_matches([' ', '|']).to_string()
        })
        .collect()
}

/// The TV's own rule for an error it shows as written.
fn reads_as_sentence(text: &str) -> bool {
    text.chars().next().is_some_and(char::is_uppercase) && text.ends_with(['.', '?']) && text.len() <= 400
}

// Manifest and reading

#[test]
fn a_sign_in_keeps_its_link_and_takes_only_its_own_answer() {
    let landing = "http://192.168.0.30:8787/signin/tv.lounge.homeassistant";
    let started = Started::offer(None, BASE, landing, 1_000);
    assert_eq!(started.client, "http://192.168.0.30:8787/");
    assert_eq!(
        started.link(),
        format!("{BASE}/auth/authorize?client_id=http%3A%2F%2F192.168.0.30%3A8787%2F&redirect_uri=http%3A%2F%2F192.168.0.30%3A8787%2Fsignin%2Ftv.lounge.homeassistant&state={}", started.state)
    );
    // The link stays the same while someone may be using it, and changes with the server or the TV's address.
    assert_eq!(Started::offer(Some(started.clone()), BASE, landing, 9_000), started);
    assert_ne!(Started::offer(Some(started.clone()), "http://192.168.0.21:8123", landing, 9_000).state, started.state);
    assert_ne!(Started::offer(Some(started.clone()), BASE, "http://192.168.0.31:8787/signin/tv.lounge.homeassistant", 9_000).client, started.client);

    assert_eq!(started.code(&format!("code=abc%2F123&state={}", started.state)).as_deref(), Some("abc/123"));
    assert_eq!(started.code(&format!("state={}&code=abc", started.state)).as_deref(), Some("abc"));
    // An answer to some other sign-in, or one with no code, is not taken.
    assert_eq!(started.code("code=abc&state=0000000000000000"), None);
    assert_eq!(started.code("code=abc"), None);
    assert_eq!(started.code(&format!("state={}", started.state)), None);
    assert_eq!(started.code(&format!("code=&state={}", started.state)), None);
}

#[test]
fn a_list_is_written_again_only_when_it_has_changed() {
    let sums = |lists: &[&str]| lists.iter().map(|list| fnv_of(list.as_bytes())).collect::<Vec<_>>();
    let stored = sums(&["one", "two"]);
    assert!(unchanged(&stored, &sums(&["one", "two"]), 0) && unchanged(&stored, &sums(&["one", "two"]), 1));
    assert!(unchanged(&stored, &sums(&["one", "three"]), 0) && !unchanged(&stored, &sums(&["one", "three"]), 1));
    // A list there was none of before is new, and a store from before sums were kept is all new.
    assert!(!unchanged(&stored, &sums(&["one", "two", "more"]), 2));
    assert!(!unchanged(&[], &sums(&["one"]), 0));
    assert_eq!(fnv("abc"), fnv_of(b"abc"));
}

#[test]
fn a_sign_in_is_renewed_a_minute_before_it_runs_out() {
    assert_eq!(Session::expiry(1_000, 1800), 1_000 + 1_740_000);
    // An answer with no lifetime, or an absurd one, still leaves time to use the token.
    assert_eq!(Session::expiry(0, 0), 60_000);
    assert_eq!(Session::expiry(0, 10_000_000), 86_340_000);
    assert_eq!(Auth::Session("abc".into(), "one".into()).header(), "Bearer abc");
    // What a sign-in was refused stays refused when its token is renewed, and a new sign-in starts afresh.
    let signed_in = |access: &str, sign_in: &str| Server { base: BASE.into(), auth: Auth::Session(access.into(), sign_in.into()) };
    assert_eq!(signed_in("first.token", "one").mark(), signed_in("renewed.token", "one").mark());
    assert_ne!(signed_in("first.token", "one").mark(), signed_in("first.token", "two").mark());
    let session = Session { base: BASE.into(), client: "http://192.168.0.30:8787/".into(), access: "a".into(), expires_ms: 0, refresh: "r".into() };
    assert_eq!(session.name(), Session { access: "b".into(), expires_ms: 9, ..session.clone() }.name());
    assert_ne!(session.name(), Session { refresh: "other".into(), ..session.clone() }.name());
    assert_eq!((sdk::url_encode("a b&c=d/é"), decoded("a+b%26c%3Dd%2F%C3%A9"), decoded("100%")), ("a%20b%26c%3Dd%2F%C3%A9".to_string(), "a b&c=d/é".to_string(), "100%".to_string()));
}

#[test]
fn the_manifest_is_sound() {
    let manifest = <HomeAssistant as sdk::Plugin>::manifest();
    manifest.validate().unwrap();
    assert_eq!(manifest.settings.iter().filter(|s| s.required).map(|s| s.key.as_str()).collect::<Vec<_>>(), ["server"]);
    for setting in &manifest.settings {
        let help = setting.help.as_deref().unwrap_or("");
        assert!(help.chars().count() <= 160, "the TV shows the help for {} whole only up to 160 characters", setting.key);
    }
    assert_eq!(manifest.rows.iter().map(|r| (r.id.as_str(), r.title.as_str())).collect::<Vec<_>>(), [("picks", "Favourites"), ("here", "This room"), ("rooms", "Rooms"), ("scenes", "Scenes"), ("cameras", "Cameras"), ("around", "Around the home")]);
    // A server on the home network is asked every half minute, and may show its own certificate.
    let at = |key: &str| (key == "server").then(|| "http://192.168.0.20:8123".to_string());
    assert_eq!((manifest.refresh_every_ms(&at), manifest.self_signed_servers), (30_000, true));
    assert!(manifest.allows_host_with("192.168.0.20", &at) && !manifest.allows_host("192.168.0.20"));
    assert_eq!(<HomeAssistant as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the Home Assistant address in the plugin's settings."));
    assert_eq!(<HomeAssistant as sdk::Plugin>::resolve("toggle:light.bed_light").err().as_deref(), Some("Add the Home Assistant address in the plugin's settings."));
}

#[test]
fn states_are_read_one_at_a_time_and_only_the_kinds_shown_are_kept() {
    let states = states();
    let ids: Vec<&str> = states.iter().map(|e| e.id.as_str()).collect();
    // The sun, an update, a power meter and a motion sensor pass by, and so does a lamp Home Assistant only remembers.
    for left_out in ["sun.sun", "update.demo_add_on", "sensor.power_consumption", "binary_sensor.movement_backyard", "light.ghost_lamp"] {
        assert!(!ids.contains(&left_out), "{left_out}");
    }
    assert_eq!(ids.len(), 41);
    let ceiling = thing("light.ceiling_lights");
    assert_eq!((ceiling.state.as_str(), ceiling.a.brightness, ceiling.a.rgb_color, ceiling.a.color_temp_kelvin), ("on", Some(180.0), Some([255, 164, 82]), Some(2631.0)));
    assert_eq!((ceiling.changed_ms, ceiling.updated_ms), (Some(sdk::epoch_ms(2026, 11, 20, 12, 0, 0, 0)), Some(sdk::epoch_ms(2026, 11, 20, 15, 0, 0, 0))));
    // An attribute of an unexpected shape is left out, and the rest of the thing still reads.
    let odd = one(r#"{"entity_id":"light.odd","state":"on","attributes":{"brightness":"bright","rgb_color":[300,0,0],"supported_color_modes":"hs","friendly_name":"Odd"}}"#);
    assert_eq!((odd.name().as_str(), odd.a.brightness, odd.a.rgb_color, odd.a.supported_color_modes.clone()), ("Odd", None, None, None));
    assert!(one(r#"{"entity_id":"switch.bare","state":"on"}"#).a == Attributes::default());
    // A page that is not Home Assistant's, or an answer cut short, is no list of states.
    assert!(read_states("<html>").is_err() && read_states(r#"[{"entity_id":"light.a","state":"on"}"#).is_err());
    assert!(read_states("[]").unwrap().is_empty());
}

#[test]
fn the_registry_answer_becomes_rooms() {
    let registry = registry();
    assert_eq!(registry.mode, Mode::Rooms);
    assert_eq!(registry.areas.iter().map(|a| (a.id.as_str(), a.shown_name())).collect::<Vec<_>>()[2], ("buro_cafe", "Büro & Café".to_string()));
    assert!(registry.has("attic") && !registry.has("cellar") && !registry.has(""));
    let home = home_in(None);
    assert_eq!(home.rooms.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Attic", "Büro & Café", "Garage", "Hall", "Kitchen", "Living Room"]);
    // A hidden fan is nowhere, and a helper nobody gave a room is not shown.
    assert!(home.find("fan.hidden_fan").is_none() && home.find("input_boolean.guest_mode").is_none());
    assert_eq!(home.find("light.office_lamp").and_then(|t| home.room_name(t)), Some("Büro & Café"));
    // With a label set, only what carries it is left, with the people and the weather.
    let labelled = Home::build(states(), &registry, None, &Options { label: Some("TV".into()), ..Default::default() }, now());
    assert_eq!(labelled.things.iter().map(|t| t.e.id.as_str()).collect::<Vec<_>>(), ["light.office_lamp", "light.ceiling_lights", "cover.living_room_window", "climate.ecobee", "person.ana", "person.ben", "person.dee", "weather.home"]);
    // A Home Assistant with no areas answers with none.
    let mut bare = Registry::default();
    bare.take(serde_json::from_str(r#"{"areas": [], "hidden": [], "labels": true, "label_found": false, "label": [], "phones": []}"#).unwrap());
    assert_eq!(bare.mode, Mode::Flat);
    // The plainer template's answer reads too.
    let plain: Rendered = serde_json::from_str(r#"{"areas": [{"id": "den", "name": null, "e": ["light.den"]}]}"#).unwrap();
    assert_eq!((plain.areas[0].shown_name().as_str(), plain.labels, plain.hidden.len()), ("Den", false, 0));
}

#[test]
fn rooms_things_and_agents_are_in_the_order_of_their_alphabet() {
    let mut registry = Registry::default();
    registry.take(serde_json::from_str(r#"{"areas": [{"id": "a", "name": "Яна", "e": []}, {"id": "b", "name": "Ёлка", "e": []}, {"id": "c", "name": "Жук", "e": []}, {"id": "d", "name": "Еда", "e": ["light.a", "light.b", "light.c"]}, {"id": "e", "name": "attic", "e": []}], "hidden": [], "labels": true, "label_found": false, "label": [], "phones": []}"#).unwrap());
    let lamp = |id: &str, name: &str| one(&format!(r#"{{"entity_id":"{id}","state":"on","attributes":{{"friendly_name":"{name}"}}}}"#));
    let home = Home::build(vec![lamp("light.a", "Ночник"), lamp("light.b", "ёлочный свет"), lamp("light.c", "Дальний свет")], &registry, None, &Options::default(), now());
    assert_eq!(home.rooms.iter().map(|room| room.name.as_str()).collect::<Vec<_>>(), ["attic", "Еда", "Ёлка", "Жук", "Яна"]);
    assert_eq!(home.things.iter().map(|thing| thing.name.as_str()).collect::<Vec<_>>(), ["Дальний свет", "ёлочный свет", "Ночник"]);
    let _tv = sdk::testing::Host::of::<HomeAssistant>();
    Agents::keep(["Яна", "Ёж", "Zed", "Ева"].iter().map(|name| Agent { id: format!("conversation.{name}"), name: name.to_string() }).collect());
    assert_eq!(Agents::load().list.iter().map(|agent| agent.name.as_str()).collect::<Vec<_>>(), ["Zed", "Ева", "Ёж", "Яна"]);
}

#[test]
fn the_registry_is_trimmed_to_fit_one_entry() {
    let small = registry();
    let read: HashSet<&str> = HashSet::new();
    assert_eq!(serde_json::from_slice::<Registry>(&small.stored(&read).unwrap()).unwrap(), small);
    // Rooms of a hundred lights and a hundred sensors the plugin does not read, each light on a
    // device with one other thing, which for every fourth is a switch.
    let room = |n: usize| {
        let e = (0..200).map(|i| format!("{}.room_{n}_thing_number_{i}", if i % 2 == 0 { "light" } else { "sensor" })).collect();
        let d = (0..200).map(|i| vec![format!("light.room_{n}_thing_number_{i}"), format!("{}.room_{n}_other_{i}", if i % 4 == 0 { "switch" } else { "light" })]).collect();
        Area { id: format!("room_{n}"), name: Some(format!("Room {n}")), e, d }
    };
    let kept = |rooms: usize| {
        let home = Registry { areas: (0..rooms).map(room).collect(), mode: Mode::Rooms, ..small.clone() };
        assert!(serde_json::to_vec(&home).unwrap().len() > KV_ROOM, "{rooms} rooms fit as they are");
        let stored = home.stored(&read).unwrap();
        assert!(stored.len() <= KV_ROOM);
        let kept: Registry = serde_json::from_slice(&stored).unwrap();
        assert_eq!((kept.areas.len(), kept.mode), (rooms, Mode::Rooms));
        kept.areas
    };
    // The sensors nobody reads go first.
    assert!(kept(13).iter().all(|a| a.e.len() == 100 && a.e.iter().all(|id| id.starts_with("light.")) && a.d.len() == 200));
    // Then the devices that group no switch, then all of them.
    assert!(kept(20).iter().all(|a| a.e.len() == 100 && a.d.len() == 50 && a.d.iter().all(|device| device[1].starts_with("switch."))));
    assert!(kept(40).iter().all(|a| a.e.len() == 100 && a.d.is_empty()));
    // Last, each room keeps the front of its list, and every room is still there.
    let most = kept(80);
    assert!(most.iter().all(|a| a.d.is_empty() && a.e.len() == most[0].e.len() && (50..100).contains(&a.e.len())));
    // A sensor the plugin does read stays when the others go.
    let read: HashSet<&str> = ["sensor.room_0_thing_number_1"].into();
    let home = Registry { areas: (0..13).map(room).collect(), ..small.clone() };
    let kept: Registry = serde_json::from_slice(&home.stored(&read).unwrap()).unwrap();
    assert_eq!((kept.areas[0].e.len(), kept.areas[1].e.len()), (101, 100));
}

#[test]
fn a_changed_setting_or_an_old_answer_asks_for_the_rooms_again() {
    let registry = registry();
    assert!(registry.stands("s", now()) && registry.stands("s", now() + 4 * 60_000));
    assert!(!registry.stands("s", now() + 5 * 60_000));
    // A clock set back does not keep an answer for ever.
    assert!(!registry.stands("s", now() - 1));
    assert!(!registry.stands("another server, token or label", now()));
    // The mark of a server and token changes with either, and gives neither away.
    let server = |address: &str, token: &str| Server::open(address, Some(token)).unwrap();
    let mark = server(BASE, TOKEN).mark();
    assert_eq!(mark.len(), 16);
    assert!(mark != server("http://192.168.0.21:8123", TOKEN).mark() && mark != server(BASE, "another.token").mark());
    assert!(!mark.contains("eyJ") && !TOKEN.contains(&mark));
    assert_eq!(fnv(""), "cbf29ce484222325");
}

#[test]
fn what_is_kept_comes_back_as_it_went() {
    let snap = Snap::renewed(states(), Vec::new(), now());
    let lists = snap.lists();
    assert_eq!(lists.len(), 1);
    let back = Snap::read(snap.at_ms, lists.into_iter());
    assert_eq!((back.at_ms, back.entities.len(), back.parts), (now(), 41, 1));
    assert_eq!(back.entities, snap.entities);
    // Scenes and lights lead and sensors trail.
    assert_eq!((back.entities[0].id.as_str(), back.entities[40].id.as_str()), ("scene.good_night", "sensor.outside_temperature_battery"));
    // A home too large for one stored value is kept as several, and comes back whole and in order.
    let thing = |n: usize| Entity { id: format!("light.thing_{n:05}"), state: "on".into(), a: Attributes { friendly_name: Some(format!("A thing with a long name, number {n}")), ..Default::default() }, ..Default::default() };
    let large = Snap { at_ms: 1, entities: (0..5000).map(thing).collect(), ..Default::default() };
    let lists = large.lists();
    assert!(lists.len() > 1 && lists.iter().all(|list| list.len() <= KV_ROOM), "{} lists", lists.len());
    let back = Snap::read(1, lists.clone().into_iter());
    assert_eq!((back.entities.len(), back.parts, &back.entities), (5000, lists.len(), &large.entities));
    // With a list gone missing nothing is trusted, and the next reading starts afresh.
    let torn = Snap::read(1, [lists[0].clone(), Vec::new()].into_iter());
    assert_eq!(torn, Snap::default());
    // There is an end to it: the front of an enormous home is kept, and the rest left out.
    let enormous = Snap { at_ms: 1, entities: (0..30_000).map(thing).collect(), ..Default::default() };
    let lists = enormous.lists();
    let back = Snap::read(1, lists.clone().into_iter());
    assert_eq!(lists.len(), SNAP_PARTS);
    assert!(back.entities.len() < 30_000 && back.entities.len() > 10_000 && back.entities[..] == enormous.entities[..back.entities.len()]);
    assert_eq!(Snap::default().lists(), [b"[]".to_vec()]);
    assert_eq!((part_key(0), part_key(7)), ("snap:0".to_string(), "snap:7".to_string()));
    // What is absent is not written, so a switch takes a line and not a page.
    assert_eq!(serde_json::to_string(&one(r#"{"entity_id":"switch.ac","state":"off","attributes":{"friendly_name":"AC"}}"#)).unwrap(), r#"{"id":"switch.ac","state":"off","a":{"friendly_name":"AC"}}"#);
    // A thing stored with nothing but its state reads back with nothing else.
    assert_eq!(Snap::read(5, [br#"[{"id": "light.a", "state": "on"}]"#.to_vec()].into_iter()).entities[0].a, Attributes::default());
}

// Rows

#[test]
fn this_room_comes_first_with_its_scenes_then_lights() {
    let items = home_in(Some("living_room")).items(BASE);
    let here = row(&items, HERE);
    assert_eq!(
        lines(&here.iter().map(|i| (*i).clone()).collect::<Vec<_>>()),
        [
            ("here", "Whole room", "2 lights on, 19.5°"),
            ("e:scene.movie_time", "Movie time", "Scene"),
            ("e:scene.living_room_relax", "Relax", "Scene"),
            ("e:light.living_room", "Lights", "On, 65%"),
            ("e:light.ceiling_lights", "Ceiling Lights", "On, 71%"),
            ("e:light.living_room_lamp", "Lamp", "On, 60%"),
            ("e:cover.living_room_window", "Window", "70% open"),
            ("e:climate.heatpump", "HeatPump", "19.5°, heating to 21°"),
            ("e:fan.living_room_fan", "Fan", "Off"),
            ("e:media_player.living_room", "Speaker", "Playing, Kind of Blue"),
            ("e:switch.decorative_lights", "Decorative Lights", "On"),
        ]
    );
    assert_eq!(here.iter().map(|i| i.glyph.as_deref().unwrap_or("")).collect::<Vec<_>>(), ["home", "scene", "scene", "light", "light", "light", "blind", "thermostat", "fan", "speaker", "plug"]);
    assert_eq!(here.iter().map(|i| i.on).collect::<Vec<_>>(), [Some(true), None, None, Some(true), Some(true), Some(true), Some(true), Some(true), Some(false), Some(true), Some(true)]);
    // The room names its row, its tile opens the room, and the weights keep the order.
    assert_eq!((titled(&items, HERE), does(here[0]).as_str()), (Some("Living Room"), "opens room:living_room"));
    assert!(here.windows(2).all(|pair| pair[0].weight > pair[1].weight));
    // Every tile sits in a row the manifest declares, and every glyph is one Lounge draws.
    let declared: Vec<String> = <HomeAssistant as sdk::Plugin>::manifest().rows.into_iter().map(|r| r.id).collect();
    assert!(items.iter().all(|i| if i.kind == sdk::ItemKind::Row { declared.contains(&i.id) } else { i.row.as_ref().is_some_and(|r| declared.contains(r)) }));
    assert!(items.iter().filter_map(|i| i.glyph.as_deref()).all(|g| sdk::GLYPHS.contains(&g)));
    // A row is told apart from the tiles, so the room's row and its first tile may share an id.
    let mut ids: Vec<&str> = items.iter().filter(|i| i.kind != sdk::ItemKind::Row).map(|i| i.id.as_str()).collect();
    let tiles = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), tiles);
}

#[test]
fn a_tile_toggles_and_keeps_its_sheet_a_menu_away() {
    let items = home_in(Some("living_room")).items(BASE);
    let offers = |id: &str| items.iter().find(|i| i.id == id).map(|i| (does(i), i.more.clone().unwrap_or_default())).unwrap_or_else(|| panic!("no {id}"));
    let sheet = |entity: &str| format!("dev:{entity}");
    assert_eq!(offers("e:light.ceiling_lights"), ("toggle:light.ceiling_lights".to_string(), sheet("light.ceiling_lights")));
    assert_eq!(offers("e:fan.living_room_fan"), ("toggle:fan.living_room_fan".to_string(), sheet("fan.living_room_fan")));
    assert_eq!(offers("e:cover.living_room_window"), ("cover:cover.living_room_window:toggle".to_string(), sheet("cover.living_room_window")));
    assert_eq!(offers("e:media_player.living_room"), ("media:media_player.living_room:play_pause".to_string(), sheet("media_player.living_room")));
    // A switch and a scene have a sheet too, which is where they are put among the favourites.
    assert_eq!(offers("e:switch.decorative_lights"), ("toggle:switch.decorative_lights".to_string(), sheet("switch.decorative_lights")));
    assert_eq!(offers("e:scene.movie_time"), ("scene:scene.movie_time".to_string(), sheet("scene.movie_time")));
    // A thermostat and an alarm have no one thing a press could mean.
    assert_eq!(offers("e:climate.heatpump"), ("opens dev:climate.heatpump".to_string(), String::new()));
    assert_eq!(offers("e:alarm_control_panel.house_alarm"), ("opens dev:alarm_control_panel.house_alarm".to_string(), String::new()));
    let kitchen = home_in(Some("kitchen")).items(BASE);
    let robo = kitchen.iter().find(|i| i.id == "e:vacuum.robo").unwrap();
    assert_eq!((does(robo), robo.more.as_deref(), robo.subtitle.as_deref()), ("vacuum:vacuum.robo:start".to_string(), Some("dev:vacuum.robo"), Some("Docked")));
    // A light that only switches has a sheet too, for its place among the favourites.
    assert_eq!(kitchen.iter().find(|i| i.id == "e:light.kitchen_lights").map(|i| (does(i), i.more.clone())), Some(("toggle:light.kitchen_lights".to_string(), Some("dev:light.kitchen_lights".to_string()))));
    assert_eq!(rows(&home_in(Some("kitchen")).sheet("dev:light.kitchen_lights").unwrap()), ["Press | Power | Off | ok toggle:light.kitchen_lights"]);
}

#[test]
fn the_order_holds_when_states_change() {
    let before = home_in(Some("living_room")).items(BASE);
    let flipped = [
        ("light.ceiling_lights", "off"),
        ("light.living_room_lamp", "unavailable"),
        ("light.living_room", "off"),
        ("cover.living_room_window", "closed"),
        ("fan.living_room_fan", "on"),
        ("media_player.living_room", "off"),
        ("switch.decorative_lights", "off"),
        ("lock.front_door", "unlocked"),
        ("binary_sensor.kitchen_window", "on"),
        ("person.ana", "not_home"),
        ("alarm_control_panel.house_alarm", "armed_away"),
    ];
    let after = home_after(Some("living_room"), &flipped).items(BASE);
    let places = |items: &[Item]| items.iter().map(|i| (i.id.clone(), i.row.clone())).collect::<Vec<_>>();
    assert_eq!(places(&before), places(&after));
    // The words did change.
    assert_eq!(lines(&after)[3..6], [("e:light.living_room", "Lights", "Off"), ("e:light.ceiling_lights", "Ceiling Lights", "Off"), ("e:light.living_room_lamp", "Lamp", "Not responding")]);
    assert_eq!(lines(&after)[0], ("here", "Whole room", "Lights off, 19.5°"));
}

#[test]
fn rooms_leave_this_one_out_and_end_with_what_has_no_room() {
    let items = home_in(Some("living_room")).items(BASE);
    let rooms = row(&items, ROOMS);
    assert_eq!(
        lines(&rooms.iter().map(|i| (*i).clone()).collect::<Vec<_>>()),
        [
            ("room:buro_cafe", "Büro & Café", "Lights off, 23°"),
            ("room:garage", "Garage", "2 devices"),
            ("room:hall", "Hall", "3 devices"),
            ("room:kitchen", "Kitchen", "Lights off, 21.4°"),
            ("room:", "Not in a room", "1 device"),
        ]
    );
    assert_eq!(rooms.iter().map(|i| does(i)).collect::<Vec<_>>(), ["opens room:buro_cafe", "opens room:garage", "opens room:hall", "opens room:kitchen", "opens room:"]);
    // A room is lit while a lamp in it is, and one without lamps is neither lit nor dark.
    assert_eq!(rooms.iter().map(|i| i.on).collect::<Vec<_>>(), [Some(false), None, None, Some(false), None]);
    assert_eq!(titled(&items, ROOMS), Some("Other rooms"));
    // From the kitchen, the living room is one of the others. The attic holds nothing and stays out.
    let from_kitchen = home_in(Some("kitchen")).items(BASE);
    assert_eq!(row(&from_kitchen, ROOMS).iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Büro & Café", "Garage", "Hall", "Living Room", "Not in a room"]);
    assert_eq!(row(&from_kitchen, ROOMS)[3].subtitle.as_deref(), Some("2 lights on, 19.5°"));
}

#[test]
fn with_no_room_chosen_the_first_tile_asks_for_one() {
    let items = home_in(None).items(BASE);
    let here = row(&items, HERE);
    assert_eq!(lines(&[here[0].clone()]), [("here", "Choose this room", "See its lights here")]);
    assert_eq!((here.len(), does(here[0]).as_str(), titled(&items, HERE)), (1, "opens rooms", None));
    // Every room is one of the rooms, under the row's own title.
    let rooms = row(&items, ROOMS);
    assert_eq!(rooms.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Büro & Café", "Garage", "Hall", "Kitchen", "Living Room", "Not in a room"]);
    assert_eq!(titled(&items, ROOMS), None);
    // A room that has since gone from Home Assistant is no room to be in.
    assert_eq!(lines(&home_in(Some("conservatory")).items(BASE))[0], ("here", "Choose this room", "See its lights here"));
}

#[test]
fn the_rooms_sheet_chooses_with_one_press() {
    let sheet = home_in(Some("kitchen")).sheet(ROOMS).unwrap();
    assert_eq!((sheet.title.as_str(), sheet.subtitle.as_deref()), ("This TV's room", Some("Choose the room this TV is in")));
    assert_eq!(
        rows(&sheet),
        [
            "Press | Attic |  | ok here:attic",
            "Press | Büro & Café |  | ok here:buro_cafe",
            "Press | Garage |  | ok here:garage",
            "Press | Hall |  | ok here:hall",
            "Press | Kitchen | This TV | ok here:kitchen",
            "Press | Living Room |  | ok here:living_room",
            "Press | None of these |  | ok here:",
        ]
    );
    assert_eq!(sheet.rows.iter().filter(|r| r.on == Some(true)).map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Kitchen"]);
    // Before a room is chosen there is nothing to take back.
    assert_eq!(home_in(None).sheet(ROOMS).unwrap().rows.len(), 6);
    // The press itself is kept by the TV, so it is only checked here that it reads.
    assert_eq!(Press::parse("here:buro_cafe"), Some(Press::Here("buro_cafe")));
    assert_eq!(Press::parse("here:"), Some(Press::Here("")));
}

#[test]
fn a_home_without_areas_is_one_row() {
    let flat = Registry { mode: Mode::Flat, ..Default::default() };
    let home = Home::build(states(), &flat, Some("living_room"), &Options::default(), now());
    let items = home.items(BASE);
    let here = row(&items, HERE);
    // Everything that has a tile, by kind and then by name, and last a tile that says why there are no rooms.
    assert_eq!(here.iter().map(|i| i.title.as_str()).collect::<Vec<_>>()[..6], ["Living Room", "Ceiling Lights", "Kitchen Lights", "Living Room Lamp", "Office Lamp", "Garage Door"]);
    assert_eq!(lines(&[(*here.last().unwrap()).clone()]), [("norooms", "No rooms yet", "Areas show as rooms")]);
    assert_eq!((titled(&items, HERE), does(here.last().unwrap()).as_str()), (Some("Home"), ""));
    assert_eq!(here.len(), 20);
    assert!(row(&items, ROOMS).is_empty());
    // The scenes are all the home's, and nothing is hidden since nothing said what is.
    assert_eq!(row(&items, SCENES).iter().map(|i| (i.title.as_str(), i.subtitle.as_deref().unwrap_or(""))).collect::<Vec<_>>(), [("Good night", "Scene"), ("Movie time", "Scene"), ("Living Room Relax", "Scene")]);
    assert!(here.iter().any(|i| i.id == "e:fan.hidden_fan"));
    // A home of a hundred lights still ends with the tile that explains.
    let lights = (0..100).map(|n| one(&format!(r#"{{"entity_id":"light.l{n:03}","state":"off","attributes":{{"friendly_name":"Light {n:03}"}}}}"#))).collect();
    let many = Home::build(lights, &flat, None, &Options::default(), now()).items(BASE);
    assert_eq!((row(&many, HERE).len(), row(&many, HERE)[59].id.as_str()), (60, "norooms"));
}

#[test]
fn a_token_that_cannot_read_rooms_still_shows_the_home() {
    let no_admin = Registry { mode: Mode::NoAdmin, ..Default::default() };
    let home = Home::build(states(), &no_admin, None, &Options::default(), now());
    let items = home.items(BASE);
    let here = row(&items, HERE);
    assert_eq!(lines(&[(*here.last().unwrap()).clone()]), [("norooms", "No rooms shown", "Needs an admin token")]);
    assert_eq!(titled(&items, HERE), Some("Home"));
    assert!(here.len() > 10 && row(&items, ROOMS).is_empty());
    // The row around the home needs no rooms.
    assert_eq!(row(&items, AROUND).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["e:alarm_control_panel.house_alarm", "locks", "openings", "batteries", "people", "weather", "lights"]);
    assert_eq!(home.log_line(), "No rooms, which only an administrator may list, 22 devices, 2 lights on");
    // Someone who signed in on a phone has no token, and is told what is true for them.
    let by_phone = home.clone().signed_in(&Auth::Session("access".into(), "name".into()));
    assert_eq!(by_phone.items(BASE).iter().find(|i| i.id == "norooms").and_then(|i| i.subtitle.as_deref()), Some("Needs an admin user"));
    assert_eq!(home.clone().signed_in(&Auth::Token(TOKEN.into())).items(BASE).iter().find(|i| i.id == "norooms").and_then(|i| i.subtitle.as_deref()), Some("Needs an admin token"));
    assert_eq!(home_in(None).log_line(), "6 rooms, 21 devices, 2 lights on");
    // A refresh says so of the sign-in it was made with.
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).at(now());
    tv.keep(SESSION_KEY, serde_json::to_vec(&Session { base: BASE.into(), client: "http://192.168.0.30:8787/".into(), access: "good".into(), expires_ms: now() + 60_000, refresh: "kept".into() }).unwrap());
    tv.answer(&format!("{BASE}/api/states"), HOME).answer(&format!("{BASE}/api/config"), CONFIG);
    tv.answer_with("POST", &format!("{BASE}/api/template"), HttpResponse { status: 401, body: "401: Unauthorized".into(), ..Default::default() });
    assert_eq!(refresh_at(now()).iter().find(|i| i.id == "norooms").and_then(|i| i.subtitle.as_deref()), Some("Needs an admin user"));
}

#[test]
fn scenes_find_their_room_and_scripts_wait_to_be_asked() {
    // Movie time sets two lamps of the living room, so that is its room. Good night sets lamps in two rooms.
    let home = home_in(Some("kitchen"));
    assert_eq!(home.find("scene.movie_time").and_then(|t| home.room_name(t)), Some("Living Room"));
    assert_eq!(home.find("scene.good_night").and_then(|t| t.room), None);
    let items = home.items(BASE);
    let scenes = row(&items, SCENES);
    assert_eq!(
        lines(&scenes.iter().map(|i| (*i).clone()).collect::<Vec<_>>()),
        [("e:scene.good_night", "Good night", "Scene"), ("e:scene.movie_time", "Movie time", "Living Room"), ("e:scene.living_room_relax", "Living Room Relax", "Living Room")]
    );
    assert!(scenes.iter().all(|i| i.on.is_none() && i.glyph.as_deref() == Some("scene") && does(i).starts_with("scene:scene.")));
    // In the living room its own scenes are in its row, and only the home's are left here.
    let items = home_in(Some("living_room")).items(BASE);
    assert_eq!(row(&items, SCENES).iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Good night"]);
    // Scripts join once the setting is on.
    let with_scripts = Home::build(states(), &registry(), Some("living_room"), &Options { scripts: true, ..Default::default() }, now()).items(BASE);
    let scenes = row(&with_scripts, SCENES);
    assert_eq!(scenes.iter().map(|i| (i.title.as_str(), i.subtitle.as_deref().unwrap_or(""), does(i))).collect::<Vec<_>>(), [("Good night", "Scene", "scene:scene.good_night".to_string()), ("Welcome home", "Script", "script:script.welcome_home".to_string())]);
    assert_eq!((scenes[1].glyph.as_deref(), scenes[1].on), (Some("script"), Some(false)));
    // A room with a dozen scenes from its lamps puts eight ahead of the lamps themselves.
    let mut states = states();
    states.extend((0..12).map(|n| one(&format!(r#"{{"entity_id":"scene.living_room_mood_{n:02}","state":"unknown","attributes":{{"friendly_name":"Living Room Mood {n:02}"}}}}"#))));
    let mut registry = registry();
    registry.areas[0].e.extend((0..12).map(|n| format!("scene.living_room_mood_{n:02}")));
    let items = Home::build(states, &registry, Some("living_room"), &Options::default(), now()).items(BASE);
    let here = row(&items, HERE);
    assert_eq!(here.iter().map(|i| i.title.as_str()).collect::<Vec<_>>()[..10], ["Whole room", "Movie time", "Mood 00", "Mood 01", "Mood 02", "Mood 03", "Mood 04", "Mood 05", "Mood 06", "Lights"]);
}

#[test]
fn a_camera_tile_carries_a_snapshot_and_never_the_token() {
    let home = home_in(Some("hall"));
    let items = home.items(BASE);
    let cameras = row(&items, CAMERAS);
    // The hall's own camera comes first, and one without a room has no second line.
    assert_eq!(lines(&cameras.iter().map(|i| (*i).clone()).collect::<Vec<_>>()), [("e:camera.porch", "Porch", "Hall"), ("e:camera.drive", "Drive", "")]);
    assert_eq!(cameras[0].thumbnail.as_deref(), Some("http://192.168.0.20:8123/api/camera_proxy/camera.porch?token=0123abcd&width=960&height=540"));
    assert_eq!((does(cameras[0]).as_str(), cameras[0].action.title.as_deref(), cameras[0].glyph.as_deref()), ("camera:camera.porch", Some("Porch"), None));
    // Opened, it is the same picture at its full size, to be fetched again and again.
    let porch = thing("camera.porch");
    assert_eq!(camera_picture(BASE, &porch, false).as_deref(), Some("http://192.168.0.20:8123/api/camera_proxy/camera.porch?token=0123abcd"));
    // A camera that does not answer says so and shows no picture, and one with no token has none to show.
    let dark = home_after(Some("hall"), &[("camera.porch", "unavailable")]).items(BASE);
    assert_eq!(row(&dark, CAMERAS)[0].subtitle.as_deref(), Some("Not responding"));
    assert_eq!(row(&dark, CAMERAS)[0].thumbnail, None);
    assert_eq!(camera_picture(BASE, &one(r#"{"entity_id":"camera.old","state":"idle","attributes":{"friendly_name":"Old"}}"#), true), None);
    assert_eq!(camera_picture(BASE, &one(r#"{"entity_id":"camera.odd","state":"idle","attributes":{"access_token":"a&b=c"}}"#), true), None);
    // No more than twenty are shown.
    let many = (0..30).map(|n| one(&format!(r#"{{"entity_id":"camera.c{n}","state":"idle","attributes":{{"access_token":"t{n}"}}}}"#))).collect();
    assert_eq!(row(&Home::build(many, &Registry::default(), None, &Options::default(), now()).items(BASE), CAMERAS).len(), 20);
    // The access token is in the request's header and in nothing the TV is handed.
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    assert_eq!(server.request("GET", "/api/states", None, 0).headers.get("Authorization").map(String::as_str), Some("Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.long.lived"));
    let written = serde_json::to_string(&home.items(&server.base)).unwrap();
    assert!(!written.contains(TOKEN) && !written.contains("Bearer") && written.contains("token=0123abcd"));
    let sheets = ["rooms", "room:hall", "room:", "lights", "open", "locks", "people", "batteries", "dev:camera.porch"];
    assert!(sheets.iter().all(|id| !serde_json::to_string(&home.sheet(id).unwrap()).unwrap().contains(TOKEN)));
}

#[test]
fn the_glance_row_puts_problems_first_and_keeps_its_order() {
    let items = home_in(Some("living_room")).items(BASE);
    let around = row(&items, AROUND);
    assert_eq!(
        lines(&around.iter().map(|i| (*i).clone()).collect::<Vec<_>>()),
        [
            ("e:alarm_control_panel.house_alarm", "House Alarm", "Disarmed"),
            ("locks", "Kitchen Door unlocked", "For 2 hours"),
            ("openings", "Front door open", "For 12 minutes"),
            ("batteries", "Battery low", "Hall Sensor, 9%"),
            ("people", "Ana and Ben home", "Dee away"),
            ("weather", "12°C outside", "Cloudy"),
            ("lights", "2 lights on", "Living Room"),
        ]
    );
    assert_eq!(around.iter().map(|i| i.glyph.as_deref().unwrap_or("")).collect::<Vec<_>>(), ["shield", "lock", "door", "battery", "person", "sun", "light"]);
    assert_eq!(around.iter().map(|i| does(i)).collect::<Vec<_>>(), ["opens dev:alarm_control_panel.house_alarm", "opens locks", "opens open", "opens batteries", "opens people", "", "opens lights"]);
    assert_eq!(around.iter().map(|i| i.on).collect::<Vec<_>>(), [Some(false), Some(true), Some(true), Some(true), Some(true), None, Some(true)]);
    // Trouble comes in at the front, and nothing that was there moves.
    let trouble = [
        ("binary_sensor.hall_smoke", "on"),
        ("binary_sensor.kitchen_leak", "on"),
        ("lock.front_door", "unlocked"),
        ("binary_sensor.kitchen_window", "on"),
        ("cover.garage_door", "open"),
        ("sensor.outside_temperature_battery", "4"),
        ("person.dee", "home"),
        ("alarm_control_panel.house_alarm", "triggered"),
    ];
    let items = home_after(Some("living_room"), &trouble).items(BASE);
    assert_eq!(
        lines(&row(&items, AROUND).iter().map(|i| (*i).clone()).collect::<Vec<_>>()),
        [
            ("smoke", "Smoke detected", "Hall"),
            ("leak", "Water leak", "Kitchen"),
            ("e:alarm_control_panel.house_alarm", "House Alarm", "Triggered"),
            ("locks", "2 locks unlocked", "Front Door and Kitchen Door"),
            ("openings", "3 left open", "Garage Door, Front door, Kitchen Window"),
            ("batteries", "2 batteries low", "Outside Temperature and Hall Sensor"),
            ("people", "3 people home", "Ana, Ben, Dee"),
            ("weather", "12°C outside", "Cloudy"),
            ("lights", "2 lights on", "Living Room"),
        ]
    );
    // With everything shut, off and gone out, the tiles rest and the alerts are away.
    let calm = [
        ("lock.kitchen_door", "locked"),
        ("binary_sensor.front_door", "off"),
        ("sensor.hall_sensor_battery", "80"),
        ("person.ana", "not_home"),
        ("person.ben", "Work"),
        ("light.ceiling_lights", "off"),
        ("light.living_room_lamp", "off"),
        ("light.living_room", "off"),
    ];
    let items = home_after(Some("living_room"), &calm).items(BASE);
    let around = row(&items, AROUND);
    assert_eq!(
        lines(&around.iter().map(|i| (*i).clone()).collect::<Vec<_>>()),
        [
            ("e:alarm_control_panel.house_alarm", "House Alarm", "Disarmed"),
            ("locks", "All locked", "3 locks"),
            ("openings", "All closed", "3 doors and windows"),
            ("people", "Nobody home", ""),
            ("weather", "12°C outside", "Cloudy"),
            ("lights", "All lights off", ""),
        ]
    );
    assert_eq!(around.iter().map(|i| i.on).collect::<Vec<_>>(), [Some(false), Some(false), Some(false), Some(false), None, Some(false)]);
    // With no light on there is no list of them to open.
    assert_eq!(does(around[5]), "");
    // The sheets behind the tiles say the same.
    let home = home_in(Some("living_room"));
    assert_eq!(rows(&home.sheet("open").unwrap()), ["Text | Front door | Open", "Text | Garage Door | Closed", "Text | Kitchen Window | Closed"]);
    assert_eq!(home.sheet("open").unwrap().rows[0].subtitle.as_deref(), Some("For 12 minutes"));
    assert_eq!(rows(&home.sheet("people").unwrap()), ["Text | Ana | Home", "Text | Ben | Home", "Text | Dee | Away"]);
    assert_eq!(rows(&home.sheet("batteries").unwrap()), ["Text | Hall Sensor | 9%", "Text | Outside Temperature | 62%"]);
}

#[test]
fn a_door_whose_state_is_not_known_is_not_called_closed() {
    let shut = ("binary_sensor.front_door", "off");
    let openings = |changes: &[(&str, &str)]| {
        let items = home_after(Some("living_room"), changes).items(BASE);
        let tile = items.into_iter().find(|i| i.id == "openings").unwrap();
        (tile.title, tile.subtitle.unwrap_or_default(), tile.on)
    };
    // A sensor that has not reported since Home Assistant started says neither open nor closed.
    assert_eq!(openings(&[shut, ("binary_sensor.kitchen_window", "unknown")]), ("1 unknown".into(), "Kitchen Window".into(), Some(false)));
    assert_eq!(openings(&[shut, ("binary_sensor.kitchen_window", "unknown"), ("cover.garage_door", "unknown")]), ("2 unknown".into(), "Garage Door and Kitchen Window".into(), Some(false)));
    // Nor does one that does not answer, as with a flat battery, and the tile stays when none does.
    assert_eq!(openings(&[shut, ("binary_sensor.kitchen_window", "unavailable")]), ("1 unknown".into(), "Kitchen Window".into(), Some(false)));
    let none = [("binary_sensor.front_door", "unavailable"), ("binary_sensor.kitchen_window", "unavailable"), ("cover.garage_door", "unavailable")];
    assert_eq!(openings(&none), ("3 unknown".into(), "Garage Door, Front door, Kitchen Window".into(), Some(false)));
    // One that stands open is the first thing said.
    assert_eq!(openings(&[("cover.garage_door", "unknown")]), ("Front door open".into(), "For 12 minutes".into(), Some(true)));
    assert_eq!(openings(&[("cover.garage_door", "unavailable")]), ("Front door open".into(), "For 12 minutes".into(), Some(true)));
    // The sheet lists them after the open ones, each as it stands.
    let home = home_after(Some("living_room"), &[("cover.garage_door", "unknown")]);
    assert_eq!(rows(&home.sheet("open").unwrap()), ["Text | Front door | Open", "Text | Garage Door | Unknown", "Text | Kitchen Window | Closed"]);
    let home = home_after(Some("living_room"), &[("binary_sensor.kitchen_window", "unavailable")]);
    assert_eq!(rows(&home.sheet("open").unwrap()), ["Text | Front door | Open", "Text | Kitchen Window | Not responding", "Text | Garage Door | Closed"]);
    assert_eq!(home.sheet("open").unwrap().rows.iter().map(|r| r.on).collect::<Vec<_>>(), [Some(true), Some(false), Some(false)]);
}

#[test]
fn a_lock_whose_state_is_not_known_is_not_called_locked() {
    let locked = [("lock.kitchen_door", "locked"), ("lock.front_door", "locked"), ("lock.cellar_door", "locked")];
    let locks = |changes: &[(&str, &str)]| {
        let all: Vec<(&str, &str)> = locked.iter().chain(changes).copied().collect();
        let items = home_after(Some("living_room"), &all).items(BASE);
        items.into_iter().find(|i| i.id == "locks").map(|tile| (tile.title, tile.subtitle.unwrap_or_default(), tile.on))
    };
    assert_eq!(locks(&[]), Some(("All locked".into(), "3 locks".into(), Some(false))));
    // One that has not reported, or does not answer, may stand unlocked.
    assert_eq!(locks(&[("lock.front_door", "unknown")]), Some(("1 lock unknown".into(), "Front Door".into(), Some(false))));
    assert_eq!(locks(&[("lock.front_door", "unavailable")]), Some(("1 lock unknown".into(), "Front Door".into(), Some(false))));
    // The tile stays when none of them answers.
    let none = [("lock.kitchen_door", "unavailable"), ("lock.front_door", "unknown"), ("lock.cellar_door", "unavailable")];
    assert_eq!(locks(&none), Some(("3 locks unknown".into(), "Cellar Door, Front Door, Kitchen Door".into(), Some(false))));
    // One that is known to be unlocked is the first thing said.
    assert_eq!(locks(&[("lock.front_door", "unknown"), ("lock.kitchen_door", "unlocked")]), Some(("Kitchen Door unlocked".into(), "For 2 hours".into(), Some(true))));
    assert_eq!(locks(&[("lock.front_door", "unavailable"), ("lock.kitchen_door", "jammed"), ("lock.cellar_door", "unlocked")]), Some(("2 locks unlocked".into(), "Cellar Door and Kitchen Door".into(), Some(true))));
}

#[test]
fn a_phones_battery_is_nobodys_problem() {
    let home = home_in(None);
    let phone = home.find("sensor.ana_s_phone_battery_level").unwrap();
    assert!(phone.phone && phone.e.number() == Some(7.0));
    assert_eq!(home.batteries().iter().map(|(t, level)| (t.e.id.as_str(), *level)).collect::<Vec<_>>(), [("sensor.hall_sensor_battery", 9.0), ("sensor.outside_temperature_battery", 62.0)]);
    // With the hall sensor's battery changed, nothing is low, though the phone is at 7%.
    let items = home_after(None, &[("sensor.hall_sensor_battery", "100")]).items(BASE);
    assert!(!items.iter().any(|i| i.id == "batteries"));
    // A battery that reports no number is not a low one.
    let items = home_after(None, &[("sensor.hall_sensor_battery", "unknown")]).items(BASE);
    assert!(!items.iter().any(|i| i.id == "batteries"));
    assert_eq!(battery_name(&thing("sensor.ana_s_phone_battery_level")), "Ana's Phone");
    assert_eq!(battery_name(&one(r#"{"entity_id":"sensor.battery","state":"50","attributes":{"device_class":"battery","friendly_name":"Battery"}}"#)), "Battery");
}

// Words

#[test]
fn every_second_line_fits_a_compact_tile() {
    let said = |state: &str| line(&one(state), false);
    let cases = [
        (r#"{"entity_id":"light.a","state":"on","attributes":{"supported_color_modes":["brightness"],"brightness":153}}"#, "On, 60%"),
        (r#"{"entity_id":"light.a","state":"on","attributes":{"supported_color_modes":["onoff"]}}"#, "On"),
        (r#"{"entity_id":"light.a","state":"off","attributes":{"supported_color_modes":["brightness"],"brightness":null}}"#, "Off"),
        (r#"{"entity_id":"light.a","state":"unavailable"}"#, "Not responding"),
        (r#"{"entity_id":"switch.a","state":"unknown"}"#, "Unknown"),
        (r#"{"entity_id":"fan.a","state":"on","attributes":{"percentage":50,"percentage_step":25,"preset_mode":null}}"#, "On, 50%"),
        (r#"{"entity_id":"fan.a","state":"on","attributes":{"percentage":null,"preset_mode":"auto"}}"#, "On, auto"),
        (r#"{"entity_id":"cover.a","state":"open","attributes":{"current_position":40}}"#, "40% open"),
        (r#"{"entity_id":"cover.a","state":"open","attributes":{"current_position":100}}"#, "Open"),
        (r#"{"entity_id":"cover.a","state":"closed","attributes":{"current_position":0}}"#, "Closed"),
        (r#"{"entity_id":"cover.a","state":"opening","attributes":{"current_position":40}}"#, "Opening"),
        (r#"{"entity_id":"cover.a","state":"closing"}"#, "Closing"),
        (r#"{"entity_id":"lock.a","state":"locked"}"#, "Locked"),
        (r#"{"entity_id":"lock.a","state":"unlocking"}"#, "Unlocking"),
        (r#"{"entity_id":"lock.a","state":"jammed"}"#, "Jammed"),
        (r#"{"entity_id":"climate.a","state":"heat","attributes":{"current_temperature":19,"temperature":21,"hvac_action":"heating"}}"#, "19°, heating to 21°"),
        (r#"{"entity_id":"climate.a","state":"cool","attributes":{"current_temperature":24,"temperature":22,"hvac_action":"cooling"}}"#, "24°, cooling to 22°"),
        (r#"{"entity_id":"climate.a","state":"heat","attributes":{"current_temperature":19,"temperature":21,"hvac_action":"idle"}}"#, "19°, set to 21°"),
        (r#"{"entity_id":"climate.a","state":"off","attributes":{"current_temperature":19,"temperature":null}}"#, "Off, 19°"),
        (r#"{"entity_id":"climate.a","state":"heat_cool","attributes":{"current_temperature":21,"target_temp_low":19,"target_temp_high":23}}"#, "21°, 19° to 23°"),
        (r#"{"entity_id":"climate.a","state":"heat","attributes":{"temperature":21}}"#, "Set to 21°"),
        (r#"{"entity_id":"media_player.a","state":"idle"}"#, "Idle"),
        (r#"{"entity_id":"media_player.a","state":"paused","attributes":{"media_title":"Blue"}}"#, "Paused, Blue"),
        (r#"{"entity_id":"vacuum.a","state":"returning"}"#, "Going home"),
        (r#"{"entity_id":"vacuum.a","state":"error"}"#, "Needs attention"),
        (r#"{"entity_id":"vacuum.a","state":"cleaning"}"#, "Cleaning"),
        (r#"{"entity_id":"script.a","state":"on"}"#, "Running"),
        (r#"{"entity_id":"humidifier.a","state":"on","attributes":{"current_humidity":45,"humidity":50}}"#, "45%, set to 50%"),
        (r#"{"entity_id":"humidifier.a","state":"off","attributes":{"humidity":50}}"#, "Off"),
        (r#"{"entity_id":"water_heater.a","state":"eco","attributes":{"current_temperature":50,"temperature":55}}"#, "50°, set to 55°"),
        (r#"{"entity_id":"water_heater.a","state":"eco","attributes":{"current_temperature":null,"temperature":48.3}}"#, "Set to 48.3°"),
        (r#"{"entity_id":"alarm_control_panel.a","state":"armed_home"}"#, "Armed, home"),
        (r#"{"entity_id":"alarm_control_panel.a","state":"armed_vacation"}"#, "Armed, vacation"),
        (r#"{"entity_id":"alarm_control_panel.a","state":"pending"}"#, "Entry delay"),
        (r#"{"entity_id":"alarm_control_panel.a","state":"arming"}"#, "Arming"),
        (r#"{"entity_id":"person.a","state":"not_home"}"#, "Away"),
    ];
    for (state, words) in cases {
        assert_eq!(said(state), words, "{state}");
        // A compact tile's second line fits about this much.
        assert!(words.chars().count() <= 20, "{words}");
    }
    for fixed in ["See its lights here", "Areas show as rooms", "Needs an admin token", "Needs an admin user", "Too many devices", "Not responding"] {
        assert!(fixed.chars().count() <= 20, "{fixed}");
    }
    // The sky is a word or two, and a condition without one says nothing.
    for condition in ["clear-night", "cloudy", "fog", "hail", "lightning", "lightning-rainy", "partlycloudy", "pouring", "rainy", "snowy", "snowy-rainy", "sunny", "windy", "windy-variant"] {
        assert!(sky(condition).is_some_and(|words| words.chars().count() <= 20), "{condition}");
    }
    assert_eq!((sky("exceptional"), sky("unavailable")), (None, None));
}

#[test]
fn temperatures_follow_the_homes_unit_and_wear_a_true_minus() {
    assert_eq!((degrees(21.0, false), degrees(19.5, false), degrees(19.96, false), degrees(21.44, false)), ("21°".into(), "19.5°".into(), "20°".into(), "21.4°".into()));
    assert_eq!((degrees(-4.0, false), degrees(-0.5, false), degrees(-0.04, false)), ("\u{2212}4°".into(), "\u{2212}0.5°".into(), "0°".into()));
    // Fahrenheit is whole degrees.
    assert_eq!((degrees(68.5, true), degrees(-3.4, true), degrees(-0.4, true)), ("69°".into(), "\u{2212}3°".into(), "0°".into()));
    let fahrenheit = Registry { fahrenheit: true, ..registry() };
    let home = Home::build(states(), &fahrenheit, Some("living_room"), &Options::default(), now());
    let sheet = home.sheet("dev:climate.heatpump").unwrap();
    // A step is one degree there, and half of one in Celsius.
    assert_eq!(rows(&sheet)[1], "Step | Temperature | 21° | left set:climate.heatpump:temperature:20.0, right set:climate.heatpump:temperature:22.0");
    // Only the reading from outside names its scale, by the forecast's own unit.
    let outside = |unit: &str, reading: f64| {
        let weather = one(&format!(r#"{{"entity_id":"weather.home","state":"snowy","attributes":{{"temperature":{reading},"temperature_unit":"{unit}","friendly_name":"Home"}}}}"#));
        let items = Home::build(vec![weather], &Registry::default(), None, &Options::default(), now()).items(BASE);
        items.iter().find(|i| i.id == "weather").map(|i| format!("{}, {}", i.title, i.subtitle.as_deref().unwrap_or(""))).unwrap()
    };
    assert_eq!((outside("°C", -3.6), outside("°F", 25.2)), ("\u{2212}4°C outside, Snow".to_string(), "25°F outside, Snow".to_string()));
    // The forecast named after the home is the one for where it stands.
    let two = vec![one(r#"{"entity_id":"weather.a_far_place","state":"sunny","attributes":{"temperature":30,"friendly_name":"Far"}}"#), one(r#"{"entity_id":"weather.forecast_home","state":"rainy","attributes":{"temperature":8,"friendly_name":"Home"}}"#)];
    let named = Registry { home_name: Some("Home".into()), ..Default::default() };
    assert_eq!(Home::build(two.clone(), &named, None, &Options::default(), now()).weather().map(|t| t.e.id.as_str()), Some("weather.forecast_home"));
    assert_eq!(Home::build(two, &Registry::default(), None, &Options::default(), now()).weather().map(|t| t.e.id.as_str()), Some("weather.a_far_place"));
}

#[test]
fn a_lamp_lends_the_tile_its_colour() {
    let items = home_in(Some("living_room")).items(BASE);
    let tint = |id: &str| items.iter().find(|i| i.id == id).and_then(|i| i.tint.clone());
    // A lamp set to a white has a colour too, which is the warmth of its light.
    assert_eq!(tint("e:light.ceiling_lights").as_deref(), Some("#FFA452"));
    assert_eq!(tint("e:light.living_room_lamp").as_deref(), Some("#FF4070"));
    assert_eq!((tint("e:switch.decorative_lights"), tint("e:media_player.living_room"), tint("here")), (None, None, None));
    // Off, it lends nothing, whatever colour it last had.
    let off = one(r#"{"entity_id":"light.a","state":"off","attributes":{"rgb_color":[255,0,0]}}"#);
    assert_eq!(super::tint(&off), None);
    assert_eq!(super::tint(&one(r#"{"entity_id":"light.a","state":"on","attributes":{"rgb_color":[0,8,255]}}"#)).as_deref(), Some("#0008FF"));
    assert_eq!(super::tint(&one(r#"{"entity_id":"light.a","state":"on","attributes":{"rgb_color":null}}"#)), None);
}

#[test]
fn a_room_is_summed_up_in_a_line() {
    let home = home_in(None);
    let said = |room: &str| home.summary(home.rooms.iter().position(|r| r.id == room));
    // The group stands for the two lamps, so it is not counted with them.
    assert_eq!(said("living_room"), "2 lights on, 19.5°");
    // The plug's own thermometer reads 35°. The room's is the sensor that reads humidity too.
    assert_eq!(said("kitchen"), "Lights off, 21.4°");
    assert_eq!(said("buro_cafe"), "Lights off, 23°");
    assert_eq!((said("garage"), said("hall"), said("attic")), ("2 devices".to_string(), "3 devices".to_string(), "0 devices".to_string()));
    let one_on = home_after(None, &[("light.living_room_lamp", "off")]);
    assert_eq!(one_on.summary(one_on.rooms.iter().position(|r| r.id == "living_room")), "1 light on, 19.5°");
    // A room whose only light is a group counts the group.
    let hue = vec![one(r#"{"entity_id":"light.den","state":"on","attributes":{"is_hue_group":true,"friendly_name":"Den"}}"#), one(r#"{"entity_id":"sensor.den_temperature","state":"20","attributes":{"device_class":"temperature","friendly_name":"Den Temperature"}}"#)];
    let mut den = Registry::default();
    den.take(serde_json::from_str(r#"{"areas": [{"id": "den", "name": "Den", "e": ["light.den", "sensor.den_temperature"], "d": []}]}"#).unwrap());
    let home = Home::build(hue, &den, Some("den"), &Options::default(), now());
    // Its thermometer is on a device that reads nothing else, so it is not taken for the room's.
    assert_eq!(lines(&home.items(BASE))[..2], [("here", "Whole room", "1 light on"), ("e:light.den", "Lights", "On")]);
}

#[test]
fn names_lose_their_room_and_keep_their_sense() {
    let named = |name: &str, room: &str, id: &str| short_name(&tidy_name(name), Some(room), &one(&format!(r#"{{"entity_id":"{id}","state":"on"}}"#)));
    assert_eq!(named("Kitchen Ceiling", "Kitchen", "light.a"), "Ceiling");
    assert_eq!(named("kitchen: ceiling spots", "Kitchen", "light.a"), "Ceiling spots");
    assert_eq!(named("Kitchen - iPad dock", "Kitchen", "switch.a"), "IPad dock");
    assert_eq!(named("Kitchenette Lamp", "Kitchen", "light.a"), "Kitchenette Lamp");
    assert_eq!(named("Lamp in the Kitchen", "Kitchen", "light.a"), "Lamp in the Kitchen");
    assert_eq!(named("Büro & Café Lampe", "Büro & Café", "light.a"), "Lampe");
    assert_eq!(named("кухня лампа", "Кухня", "light.a"), "Лампа");
    assert_eq!(named("Темная комната: свет", "Тёмная комната", "light.a"), "Свет");
    assert_eq!(named("Кухонный свет", "Кухня", "light.a"), "Кухонный свет");
    assert_eq!(named("客厅主灯", "客厅", "light.a"), "主灯");
    assert_eq!(named("主卧室灯", "主卧", "light.a"), "主卧室灯");
    assert_eq!((named("主臥室燈", "主臥", "light.a"), named("客廳主燈", "客廳", "light.a")), ("主臥室燈".to_string(), "主燈".to_string()));
    assert_eq!(named("子供部屋ライト", "子供", "light.a"), "子供部屋ライト");
    assert_eq!(named("子供部屋ライト", "子供部屋", "light.a"), "ライト");
    assert_eq!(named("ห้องน้ำ", "ห้อง", "light.a"), "ห้องน้ำ");
    assert_eq!(named("バスケット", "バス", "light.a"), "バスケット");
    // A name that is only the room's becomes the kind's own word.
    for (id, noun) in [("light.a", "Light"), ("cover.a", "Blind"), ("climate.a", "Thermostat"), ("fan.a", "Fan"), ("media_player.a", "Speaker"), ("switch.a", "Switch"), ("lock.a", "Lock"), ("vacuum.a", "Vacuum")] {
        assert_eq!(named("Kitchen", "Kitchen", id), noun);
    }
    let tv = one(r#"{"entity_id":"media_player.den","state":"on","attributes":{"device_class":"tv","friendly_name":"Den"}}"#);
    assert_eq!((short_name("Den", Some("Den"), &tv), glyph(&tv)), ("TV".to_string(), "tv"));
    assert_eq!(short_name("Den", Some("Den"), &thing("light.living_room")), "Lights");
    assert_eq!(short_name("Den Lamp", None, &tv), "Den Lamp");
    // Names are tidied wherever they are shown.
    assert_eq!(tidy_name("  Front  door\tDoor "), "Front door");
    assert_eq!(tidy_name("Входная дверь Дверь"), "Входная дверь");
    assert_eq!(tidy_name("Hall\u{7}\nlamp"), "Hall lamp");
    assert_eq!(tidy_name("Door"), "Door");
    // A number or a letter that only says the word before it again is dropped.
    for (name, tidied) in [("Hue Go 2 2", "Hue Go 2"), ("Echo Dot 3 3", "Echo Dot 3"), ("Lamp 2 2", "Lamp 2"), ("TV 4K 4K", "TV 4K"), ("Thermostat T T", "Thermostat T")] {
        assert_eq!(tidy_name(name), tidied, "{name}");
    }
    // A number or a letter at the end tells two things apart, so it stays.
    assert_eq!((tidy_name("Bedroom 2 Lamp 2"), tidy_name("Bedroom 2 Lamp 1")), ("Bedroom 2 Lamp 2".into(), "Bedroom 2 Lamp 1".into()));
    assert_eq!((tidy_name("Hall B Sensor B"), tidy_name("Bed 2nd Lamp 2nd")), ("Hall B Sensor B".into(), "Bed 2nd Lamp 2nd".into()));
    assert_eq!((named("Bedroom 2 Lamp 1", "Bedroom 2", "light.a"), named("Bedroom 2 Lamp 2", "Bedroom 2", "light.b")), ("Lamp 1".into(), "Lamp 2".into()));
    assert_eq!(one(r#"{"entity_id":"light.bed_light","state":"on","attributes":{"friendly_name":"  "}}"#).name(), "Bed light");
    assert_eq!(one(r#"{"entity_id":"light.bed_light","state":"on"}"#).name(), "Bed light");
    assert_eq!((worded("heat_cool"), worded("fan_only"), worded("auto_low"), worded("eco")), ("Heat and cool".into(), "Fan only".into(), "Auto low".into(), "Eco".into()));
    assert_eq!((counted(1, "light"), counted(0, "device"), counted(3, "lock")), ("1 light".into(), "0 devices".into(), "3 locks".into()));
    assert_eq!((listed(&["Ana".into()]), listed(&["Ana".into(), "Ben".into()]), listed(&["Ana".into(), "Ben".into(), "Dee".into()])), ("Ana".into(), "Ana and Ben".into(), "Ana, Ben, Dee".into()));
    // What lets people or cars through is told from what only shades a window.
    let garage_like = |id: &str, attributes: &str| one(&format!(r#"{{"entity_id":"{id}","state":"closed","attributes":{attributes}}}"#)).garage_like();
    assert!(garage_like("cover.a", r#"{"device_class":"garage"}"#) && garage_like("cover.a", r#"{"device_class":"gate"}"#) && garage_like("cover.a", r#"{"device_class":"door"}"#));
    assert!(garage_like("cover.side_gate", "{}") && garage_like("cover.a", r#"{"friendly_name":"Garage"}"#));
    assert!(!garage_like("cover.a", r#"{"device_class":"blind"}"#) && !garage_like("cover.kitchen_window", "{}") && !garage_like("cover.garage_window", r#"{"device_class":"shade"}"#));
}

#[test]
fn lengths_of_time_are_words() {
    assert_eq!((span(0), span(59_000), span(12 * 60_000), span(60 * 60_000), span(5 * 3_600_000), span(3 * 86_400_000)), ("For 1 minute".into(), "For 1 minute".into(), "For 12 minutes".into(), "For 1 hour".into(), "For 5 hours".into(), "For 3 days".into()));
    let home = home_in(None);
    assert_eq!(home.how_long(home.find("binary_sensor.front_door").unwrap()).as_deref(), Some("For 12 minutes"));
    assert_eq!(home.how_long(home.find("lock.kitchen_door").unwrap()).as_deref(), Some("For 2 hours"));
    // Without the moment it changed, or with a clock that is behind it, nothing is said.
    assert_eq!(home.how_long(home.find("lock.front_door").unwrap()), None);
    let early = Home::build(states(), &registry(), None, &Options::default(), now() - 86_400_000);
    assert_eq!(early.how_long(early.find("binary_sensor.front_door").unwrap()), None);
}

// Presses

#[test]
fn presses_are_read_strictly() {
    assert_eq!(Press::parse("toggle:light.bed_light"), Some(Press::Toggle("light.bed_light")));
    assert_eq!(Press::parse("step:light.bed_light:brightness:+10"), Some(Press::Step { entity: "light.bed_light", what: "brightness", by: 10.0 }));
    assert_eq!(Press::parse("step:media_player.tv:volume:-5"), Some(Press::Step { entity: "media_player.tv", what: "volume", by: -5.0 }));
    assert_eq!(Press::parse("set:climate.hvac:temperature:22.0"), Some(Press::Set { entity: "climate.hvac", what: "temperature", value: "22.0" }));
    // A value keeps its colons and spaces.
    assert_eq!(Press::parse("set:media_player.tv:source:HDMI 2: Xbox"), Some(Press::Set { entity: "media_player.tv", what: "source", value: "HDMI 2: Xbox" }));
    assert_eq!(Press::parse("cover:cover.garage_door:open"), Some(Press::Cover { entity: "cover.garage_door", verb: "open" }));
    assert_eq!(Press::parse("all_off:"), Some(Press::AllOff("")));
    assert_eq!(Press::parse("all_on:living_room"), Some(Press::AllOn("living_room")));
    assert_eq!(Press::parse("camera:camera.porch"), Some(Press::Camera("camera.porch")));
    let refused = [
        "",
        "toggle",
        "toggle:",
        "toggle:light",
        "toggle:light.",
        "toggle:.bed",
        "toggle:light.bed light",
        "toggle:light.Bed",
        "toggle:light.bed/../../config",
        "toggle:light.bed?x=1",
        "toggle:light.bed#x",
        "toggle:light.bed.light",
        "toggle:climate.hvac",
        "toggle:automation.morning",
        "scene:light.bed_light",
        "script:scene.movie_time",
        "unlock:cover.garage_door",
        "lock:light.bed_light",
        "camera:light.bed_light",
        "step:light.bed_light:brightness",
        "step:light.bed_light:brightness:lots",
        "step:light.bed_light:brightness:inf",
        "step:light.bed_light:brightness:5000",
        "set:climate.hvac:temperature:",
        "set:climate.hvac::22",
        "set:homeassistant.core:restart:now",
        "cover:cover.garage_door:smash",
        "cover:lock.front_door:open",
        "media:media_player.tv:eject",
        "vacuum:vacuum.robo:explode",
        "alarm:alarm_control_panel.home:trigger",
        "all_on:",
        "all_off:Living Room",
        "all_off:../kitchen",
        "here:Living Room",
        "restart:homeassistant.core",
        "movie:12",
    ];
    for action in refused {
        assert_eq!(Press::parse(action), None, "{action}");
    }
    // A press that reads but does not suit the thing makes no call.
    let bed = one(r#"{"entity_id":"light.bed_light","state":"on"}"#);
    for unsuited in ["set:light.bed_light:temperature:22.0", "set:light.bed_light:colour:red", "set:light.bed_light:colour:FF00", "set:light.bed_light:kelvin:99999", "step:light.bed_light:volume:+5", "set:light.bed_light:source:dvd"] {
        assert_eq!(plan(&Press::parse(unsuited).unwrap(), Some(&bed)), None, "{unsuited}");
    }
    assert_eq!(plan(&Press::parse("step:switch.ac:brightness:+10").unwrap(), None), None);
    // Sheets are named as strictly.
    let home = home_in(None);
    for id in ["room:Living Room", "room:../x", "dev:light", "dev:light.nope", "dev:light.bed/..", "pick:nothing", "pick:climate.heatpump", "pick:climate.heatpump:colour", "pick:light.ceiling_lights:mode", "attic", ""] {
        assert!(home.sheet(id).is_none(), "{id}");
    }
    // Anything unknown is said in the words of a tile that has aged.
    assert_eq!(<HomeAssistant as sdk::Plugin>::resolve("restart:homeassistant.core").err().as_deref(), Some("This tile is out of date. Refresh the plugin, then try again."));
}

#[test]
fn each_press_is_one_service_call() {
    let call = |action: &str, entity: &str| {
        let call = plan(&Press::parse(action).unwrap_or_else(|| panic!("{action} does not read")), Some(&thing(entity))).unwrap_or_else(|| panic!("{action} makes no call"));
        (call.service, call.data)
    };
    let made = |service: &str, data: Value| (service.to_string(), data);
    assert_eq!(call("toggle:light.ceiling_lights", "light.ceiling_lights"), made("light/turn_off", json!({"entity_id": "light.ceiling_lights"})));
    assert_eq!(call("toggle:light.kitchen_lights", "light.kitchen_lights"), made("light/turn_on", json!({"entity_id": "light.kitchen_lights"})));
    assert_eq!(call("toggle:switch.decorative_lights", "switch.decorative_lights"), made("switch/turn_off", json!({"entity_id": "switch.decorative_lights"})));
    assert_eq!(call("toggle:fan.living_room_fan", "fan.living_room_fan"), made("fan/turn_on", json!({"entity_id": "fan.living_room_fan"})));
    assert_eq!(call("scene:scene.movie_time", "scene.movie_time"), made("scene/turn_on", json!({"entity_id": "scene.movie_time"})));
    assert_eq!(call("script:script.welcome_home", "script.welcome_home"), made("script/turn_on", json!({"entity_id": "script.welcome_home"})));
    assert_eq!(call("step:media_player.living_room:volume:+5", "media_player.living_room"), made("media_player/volume_set", json!({"entity_id": "media_player.living_room", "volume_level": 0.45})));
    assert_eq!(call("step:cover.living_room_window:position:-10", "cover.living_room_window"), made("cover/set_cover_position", json!({"entity_id": "cover.living_room_window", "position": 60})));
    assert_eq!(call("step:cover.living_room_window:tilt:+10", "cover.living_room_window"), made("cover/set_cover_tilt_position", json!({"entity_id": "cover.living_room_window", "tilt_position": 60})));
    assert_eq!(call("step:fan.living_room_fan:speed:+1", "fan.living_room_fan"), made("fan/set_percentage", json!({"entity_id": "fan.living_room_fan", "percentage": 33})));
    assert_eq!(call("set:climate.heatpump:temperature:21.5", "climate.heatpump"), made("climate/set_temperature", json!({"entity_id": "climate.heatpump", "temperature": 21.5})));
    // One end of a range goes with the other end as it stands.
    assert_eq!(call("set:climate.ecobee:low:20.5", "climate.ecobee"), made("climate/set_temperature", json!({"entity_id": "climate.ecobee", "target_temp_low": 20.5, "target_temp_high": 24.0})));
    assert_eq!(call("set:climate.ecobee:high:25.0", "climate.ecobee"), made("climate/set_temperature", json!({"entity_id": "climate.ecobee", "target_temp_low": 21.0, "target_temp_high": 25.0})));
    assert_eq!(call("set:climate.ecobee:mode:fan_only", "climate.ecobee"), made("climate/set_hvac_mode", json!({"entity_id": "climate.ecobee", "hvac_mode": "fan_only"})));
    assert_eq!(call("set:climate.ecobee:preset:eco", "climate.ecobee"), made("climate/set_preset_mode", json!({"entity_id": "climate.ecobee", "preset_mode": "eco"})));
    assert_eq!(call("set:climate.ecobee:fan:on_low", "climate.ecobee"), made("climate/set_fan_mode", json!({"entity_id": "climate.ecobee", "fan_mode": "on_low"})));
    assert_eq!(call("set:fan.living_room_fan:preset:sleep", "fan.living_room_fan"), made("fan/set_preset_mode", json!({"entity_id": "fan.living_room_fan", "preset_mode": "sleep"})));
    assert_eq!(call("set:fan.living_room_fan:oscillating:on", "fan.living_room_fan"), made("fan/oscillate", json!({"entity_id": "fan.living_room_fan", "oscillating": true})));
    assert_eq!(call("set:light.ceiling_lights:kelvin:2700", "light.ceiling_lights"), made("light/turn_on", json!({"entity_id": "light.ceiling_lights", "color_temp_kelvin": 2700})));
    assert_eq!(call("set:light.ceiling_lights:colour:FF8000", "light.ceiling_lights"), made("light/turn_on", json!({"entity_id": "light.ceiling_lights", "rgb_color": [255, 128, 0]})));
    assert_eq!(call("set:media_player.living_room:source:HDMI 2: Xbox", "media_player.living_room"), made("media_player/select_source", json!({"entity_id": "media_player.living_room", "source": "HDMI 2: Xbox"})));
    assert_eq!(call("set:vacuum.robo:fan:max", "vacuum.robo"), made("vacuum/set_fan_speed", json!({"entity_id": "vacuum.robo", "fan_speed": "max"})));
    assert_eq!(call("cover:cover.living_room_window:toggle", "cover.living_room_window"), made("cover/close_cover", json!({"entity_id": "cover.living_room_window"})));
    assert_eq!(call("cover:cover.garage_door:open_asked", "cover.garage_door"), made("cover/open_cover", json!({"entity_id": "cover.garage_door"})));
    assert_eq!(call("cover:cover.living_room_window:stop", "cover.living_room_window"), made("cover/stop_cover", json!({"entity_id": "cover.living_room_window"})));
    assert_eq!(call("lock:lock.kitchen_door", "lock.kitchen_door"), made("lock/lock", json!({"entity_id": "lock.kitchen_door"})));
    assert_eq!(call("unlock:lock.front_door", "lock.front_door"), made("lock/unlock", json!({"entity_id": "lock.front_door"})));
    assert_eq!(call("media:media_player.living_room:play_pause", "media_player.living_room"), made("media_player/media_pause", json!({"entity_id": "media_player.living_room"})));
    assert_eq!(call("media:media_player.living_room:next", "media_player.living_room"), made("media_player/media_next_track", json!({"entity_id": "media_player.living_room"})));
    assert_eq!(call("media:media_player.living_room:previous", "media_player.living_room"), made("media_player/media_previous_track", json!({"entity_id": "media_player.living_room"})));
    assert_eq!(call("media:media_player.living_room:mute", "media_player.living_room"), made("media_player/volume_mute", json!({"entity_id": "media_player.living_room", "is_volume_muted": true})));
    assert_eq!(call("media:media_player.living_room:off", "media_player.living_room"), made("media_player/turn_off", json!({"entity_id": "media_player.living_room"})));
    assert_eq!(call("vacuum:vacuum.robo:start", "vacuum.robo"), made("vacuum/start", json!({"entity_id": "vacuum.robo"})));
    assert_eq!(call("vacuum:vacuum.robo:pause", "vacuum.robo"), made("vacuum/pause", json!({"entity_id": "vacuum.robo"})));
    assert_eq!(call("vacuum:vacuum.robo:dock", "vacuum.robo"), made("vacuum/return_to_base", json!({"entity_id": "vacuum.robo"})));
    assert_eq!(call("vacuum:vacuum.robo:locate", "vacuum.robo"), made("vacuum/locate", json!({"entity_id": "vacuum.robo"})));
    assert_eq!(call("alarm:alarm_control_panel.house_alarm:home", "alarm_control_panel.house_alarm"), made("alarm_control_panel/alarm_arm_home", json!({"entity_id": "alarm_control_panel.house_alarm"})));
    assert_eq!(call("alarm:alarm_control_panel.house_alarm:away", "alarm_control_panel.house_alarm"), made("alarm_control_panel/alarm_arm_away", json!({"entity_id": "alarm_control_panel.house_alarm"})));
    assert_eq!(call("alarm:alarm_control_panel.house_alarm:night", "alarm_control_panel.house_alarm"), made("alarm_control_panel/alarm_arm_night", json!({"entity_id": "alarm_control_panel.house_alarm"})));
    assert_eq!(call("alarm:alarm_control_panel.house_alarm:disarm", "alarm_control_panel.house_alarm"), made("alarm_control_panel/alarm_disarm", json!({"entity_id": "alarm_control_panel.house_alarm"})));
    // Things the fixture's home has none of.
    let other = |action: &str, state: &str| {
        let call = plan(&Press::parse(action).unwrap(), Some(&one(state))).unwrap();
        (call.service, call.data)
    };
    assert_eq!(other("toggle:humidifier.a", r#"{"entity_id":"humidifier.a","state":"on"}"#), made("humidifier/turn_off", json!({"entity_id": "humidifier.a"})));
    assert_eq!(other("toggle:input_boolean.a", r#"{"entity_id":"input_boolean.a","state":"off"}"#), made("input_boolean/turn_on", json!({"entity_id": "input_boolean.a"})));
    assert_eq!(other("set:humidifier.a:humidity:55", r#"{"entity_id":"humidifier.a","state":"on"}"#), made("humidifier/set_humidity", json!({"entity_id": "humidifier.a", "humidity": 55})));
    assert_eq!(other("set:humidifier.a:mode:eco", r#"{"entity_id":"humidifier.a","state":"on"}"#), made("humidifier/set_mode", json!({"entity_id": "humidifier.a", "mode": "eco"})));
    assert_eq!(other("set:water_heater.a:temperature:55.0", r#"{"entity_id":"water_heater.a","state":"eco"}"#), made("water_heater/set_temperature", json!({"entity_id": "water_heater.a", "temperature": 55.0})));
    assert_eq!(other("set:water_heater.a:mode:heat_pump", r#"{"entity_id":"water_heater.a","state":"eco"}"#), made("water_heater/set_operation_mode", json!({"entity_id": "water_heater.a", "operation_mode": "heat_pump"})));
    assert_eq!(other("set:water_heater.a:away:on", r#"{"entity_id":"water_heater.a","state":"eco"}"#), made("water_heater/set_away_mode", json!({"entity_id": "water_heater.a", "away_mode": true})));
    assert_eq!(other("media:media_player.a:play_pause", r#"{"entity_id":"media_player.a","state":"paused"}"#), made("media_player/media_play", json!({"entity_id": "media_player.a"})));
    assert_eq!(other("media:media_player.a:play_pause", r#"{"entity_id":"media_player.a","state":"off"}"#), made("media_player/turn_on", json!({"entity_id": "media_player.a"})));
    assert_eq!(other("cover:cover.a:toggle", r#"{"entity_id":"cover.a","state":"opening","attributes":{"device_class":"blind"}}"#), made("cover/stop_cover", json!({"entity_id": "cover.a"})));
    // A level is kept inside what the thing can take.
    assert_eq!(other("step:media_player.a:volume:+5", r#"{"entity_id":"media_player.a","state":"playing","attributes":{"volume_level":0.98}}"#).1["volume_level"], json!(1.0));
    assert_eq!(other("step:cover.a:position:-10", r#"{"entity_id":"cover.a","state":"open","attributes":{"current_position":4}}"#).1["position"], json!(0));
    let fan = |state: &str, speed: &str, by: &str| other(&format!("step:fan.a:speed:{by}"), &format!(r#"{{"entity_id":"fan.a","state":"{state}","attributes":{{"percentage":{speed},"percentage_step":33.333333333333336}}}}"#)).1["percentage"].clone();
    assert_eq!((fan("on", "33", "+1"), fan("on", "66", "+1"), fan("on", "100", "+1"), fan("on", "33", "-1"), fan("off", "0", "-1")), (json!(67), json!(100), json!(100), json!(0), json!(0)));
    // Dimming asks Home Assistant to step, and needs no reading of the lamp first.
    let dim = |action: &str| plan(&Press::parse(action).unwrap(), None).map(|c| (c.service, c.data, c.say));
    assert_eq!(dim("step:light.bed_light:brightness:+10"), Some(("light/turn_on".to_string(), json!({"entity_id": "light.bed_light", "brightness_step_pct": 10}), None)));
    assert_eq!(dim("step:light.bed_light:brightness:-10").map(|c| c.1["brightness_step_pct"].clone()), Some(json!(-10)));
    assert!(!Press::parse("step:light.bed_light:brightness:-10").unwrap().reads_first() && Press::parse("step:cover.a:position:-10").unwrap().reads_first());
    // Every other press reads the thing first, and a press on nothing in particular has nothing to read.
    assert_eq!(Press::parse("toggle:light.bed_light").map(|p| (p.entity(), p.reads_first())), Some((Some("light.bed_light"), true)));
    assert_eq!(Press::parse("all_off:kitchen").map(|p| p.entity()), Some(None));
    assert_eq!(dim("toggle:light.bed_light"), None);
    // The call goes to the server's own service address, as JSON with the token in its header.
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    let request = server.request("POST", "/api/services/light/turn_on", Some(json!({"entity_id": "light.bed_light"}).to_string()), PRESS_TIMEOUT_MS);
    assert_eq!((request.method.as_str(), request.url.as_str(), request.timeout_ms), ("POST", "http://192.168.0.20:8123/api/services/light/turn_on", 9_000));
    assert_eq!(request.headers.get("Content-Type").map(String::as_str), Some("application/json"));
    assert_eq!(request.body.as_deref(), Some(r#"{"entity_id":"light.bed_light"}"#));
}

#[test]
fn all_the_lights_of_a_room_go_in_one_call_that_names_them() {
    let home = home_in(Some("living_room"));
    let off = home.all_lights("living_room", false).unwrap();
    assert_eq!((off.service.as_str(), off.data, off.say.as_deref()), ("light/turn_off", json!({"entity_id": ["light.living_room", "light.ceiling_lights", "light.living_room_lamp"]}), Some("Living Room lights off")));
    let on = home.all_lights("kitchen", true).unwrap();
    assert_eq!((on.service.as_str(), on.data, on.say.as_deref()), ("light/turn_on", json!({"entity_id": ["light.kitchen_lights"]}), Some("Kitchen lights on")));
    // The whole home is every light the plugin shows, less the one that does not answer.
    let all = home.all_lights("", false).unwrap();
    assert_eq!((all.service.as_str(), all.data, all.say.as_deref()), ("light/turn_off", json!({"entity_id": ["light.living_room", "light.kitchen_lights", "light.ceiling_lights", "light.living_room_lamp"]}), Some("2 lights off")));
    // A room with no lights, or no such room, makes no call.
    assert_eq!((home.all_lights("garage", false), home.all_lights("cellar", false)), (None, None));
    // A label keeps the call to the lights that carry it.
    let labelled = Home::build(states(), &registry(), None, &Options { label: Some("TV".into()), ..Default::default() }, now());
    assert_eq!(labelled.all_lights("", false).unwrap().data, json!({"entity_id": ["light.ceiling_lights"]}));
}

#[test]
fn a_press_says_what_it_did() {
    let said = |action: &str, entity: &str| plan(&Press::parse(action).unwrap(), Some(&thing(entity))).unwrap().say.unwrap_or_default();
    assert_eq!(said("toggle:light.ceiling_lights", "light.ceiling_lights"), "Ceiling Lights off");
    assert_eq!(said("toggle:light.kitchen_lights", "light.kitchen_lights"), "Kitchen Lights on");
    assert_eq!(said("scene:scene.movie_time", "scene.movie_time"), "Movie time set");
    assert_eq!(said("script:script.welcome_home", "script.welcome_home"), "Welcome home started");
    assert_eq!(said("cover:cover.living_room_window:toggle", "cover.living_room_window"), "Living Room Window closing");
    assert_eq!(said("cover:cover.garage_door:open_asked", "cover.garage_door"), "Garage Door opening");
    assert_eq!(said("cover:cover.garage_door:stop", "cover.garage_door"), "Garage Door stopped");
    assert_eq!(said("media:media_player.living_room:play_pause", "media_player.living_room"), "Living Room paused");
    assert_eq!(said("media:media_player.living_room:off", "media_player.living_room"), "Living Room off");
    assert_eq!(said("vacuum:vacuum.robo:start", "vacuum.robo"), "Robo cleaning");
    assert_eq!(said("vacuum:vacuum.robo:dock", "vacuum.robo"), "Robo going home");
    // A step or a setting shows on its row, and a held key would say it over and over.
    for (quiet, entity) in [
        ("step:media_player.living_room:volume:+5", "media_player.living_room"),
        ("step:cover.living_room_window:position:+10", "cover.living_room_window"),
        ("set:climate.heatpump:temperature:21.5", "climate.heatpump"),
        ("set:climate.ecobee:mode:auto", "climate.ecobee"),
        ("set:light.ceiling_lights:kelvin:2700", "light.ceiling_lights"),
        ("media:media_player.living_room:next", "media_player.living_room"),
        ("media:media_player.living_room:mute", "media_player.living_room"),
        ("vacuum:vacuum.robo:locate", "vacuum.robo"),
    ] {
        assert_eq!(said(quiet, entity), "", "{quiet}");
    }
    // Choosing a room is said by the room's name, which the TV keeps and needs no server for.
    let registry = registry();
    assert_eq!(choose_room(&registry, "buro_cafe").and_then(|a| a.say), Some("This TV is in Büro & Café".to_string()));
    assert_eq!(choose_room(&registry, "").and_then(|a| a.say), Some("This TV has no room".to_string()));
    assert_eq!(choose_room(&registry, "cellar"), None);
    assert!(choose_room(&registry, "attic").is_some_and(|a| a.did_the_work()));
}

#[test]
fn a_lock_or_an_alarm_is_said_to_be_as_it_came_back() {
    let after = |action: &str, service: &str, before: &str, answer: &str| {
        let tv = tv();
        let id = Press::parse(action).unwrap().entity().unwrap().to_string();
        let entity = |state: &str| format!(r#"{{"entity_id":"{id}","state":"{state}","attributes":{{"friendly_name":"Hall"}}}}"#);
        tv.answer(&format!("{BASE}/api/states/{id}"), &entity(before));
        tv.answer_with("POST", &format!("{BASE}/api/services/{service}"), ok(&if answer.is_empty() { "[]".to_string() } else { format!("[{}]", entity(answer)) }));
        press(action).map(|a| a.say.unwrap_or_default())
    };
    let lock = |before: &str, answer: &str| after("lock:lock.hall", "lock/lock", before, answer);
    assert_eq!(lock("unlocked", "locked"), Ok("Hall locked".into()));
    assert_eq!(lock("unlocked", "locking"), Ok("Hall locking".into()));
    assert_eq!(lock("unlocked", "jammed"), Ok("Hall is jammed. Check the lock, then try again.".into()));
    // With no word from the lock nothing is claimed, unless it stood that way already.
    assert_eq!((lock("unlocked", ""), lock("jammed", ""), lock("locked", "")), (Ok("Hall locking".into()), Ok("Hall locking".into()), Ok("Hall locked".into())));
    let unlock = |answer: &str| after("unlock:lock.hall", "lock/unlock", "locked", answer);
    assert_eq!((unlock("unlocked"), unlock("open"), unlock("unlocking"), unlock("")), (Ok("Hall unlocked".into()), Ok("Hall unlocked".into()), Ok("Hall unlocking".into()), Ok("Hall unlocking".into())));
    let arm = |answer: &str| after("alarm:alarm_control_panel.hall:away", "alarm_control_panel/alarm_arm_away", "disarmed", answer);
    assert_eq!((arm("armed_away"), arm("arming"), arm("")), (Ok("Hall armed".into()), Ok("Hall arming".into()), Ok("Hall arming".into())));
    let disarm = |answer: &str| after("alarm:alarm_control_panel.hall:disarm", "alarm_control_panel/alarm_disarm", "armed_away", answer);
    assert_eq!((disarm("disarmed"), disarm("disarming")), (Ok("Hall disarmed".into()), Ok("Hall disarming".into())));
}

#[test]
fn a_cover_of_no_known_kind_never_moves_on_one_press() {
    let cover = |name: &str, more: &str| one(&format!(r#"{{"entity_id":"cover.a","state":"closed","attributes":{{"friendly_name":"{name}"{more}}}}}"#));
    let opens_a_sheet = |e: &Entity| press_of(e).0.sheet.is_some();
    for name in ["Tor", "Portail", "Cancello", "Brama wjazdowa", "Poort", "Side gate"] {
        assert!(opens_a_sheet(&cover(name, "")) && opens_a_sheet(&cover(name, r#","current_position":0"#)), "{name}");
    }
    // A blind says so, or has slats.
    assert!(!opens_a_sheet(&cover("Tor", r#","device_class":"blind""#)) && !opens_a_sheet(&cover("Tor", r#","current_tilt_position":0"#)));
    // In its room's sheet it is a way in too, never a row that moves it.
    let home = Home::build(vec![cover("Tor", r#","current_position":0"#)], &Registry::default(), None, &Options::default(), now());
    assert_eq!(home.row(&home.things[0], "Tor").kind, SheetRow::open("a", "Tor", "dev:cover.a").kind);
    // Its own sheet starts on a row that asks, and while it is shut its position is only read.
    assert_eq!(
        rows(&home.sheet("dev:cover.a").unwrap()),
        [
            "Confirm | Open |  | ok cover:cover.a:open_asked, asks Yes, open Tor",
            "Confirm | Close |  | ok cover:cover.a:close_asked, asks Yes, close Tor",
            "Press | Stop |  | ok cover:cover.a:stop",
            "Text | Position | 0%",
        ]
    );
    assert_eq!(home.sheet("dev:cover.a").unwrap().footnote.as_deref(), Some("Check that nothing is in its way first."));
    // Once it stands ajar it is set as a blind is, since most such covers are blinds.
    let tor = |state: &str, more: &str| one(&format!(r#"{{"entity_id":"cover.a","state":"{state}","attributes":{{"friendly_name":"Tor"{more}}}}}"#));
    let sheet_of = |state: &str, more: &str| Home::build(vec![tor(state, more)], &Registry::default(), None, &Options::default(), now()).sheet("dev:cover.a").unwrap();
    assert_eq!(rows(&sheet_of("open", r#","current_position":40"#))[3], "Step | Position | 40% | left step:cover.a:position:-10, right step:cover.a:position:+10");
    // Shut is whatever cannot be told to be open: closed, at nothing, or not known. Home
    // Assistant works out the state and the position apart, so one may say shut and the other not.
    let shut = [("closed", ""), ("unknown", ""), ("closed", r#","current_position":0"#), ("closed", r#","current_position":30"#), ("unknown", r#","current_position":50"#), ("open", r#","current_position":0"#), ("opening", r#","current_position":0"#), ("closed", r#","current_position":0,"supported_features":4"#)];
    let ajar = [("open", ""), ("open", r#","current_position":100,"supported_features":15"#), ("closing", r#","current_position":60"#)];
    for (state, more) in shut.into_iter().chain(ajar) {
        let sheet = sheet_of(state, more);
        let is_shut = shut.contains(&(state, more));
        let steps = !is_shut && more.contains("position");
        let moves = |r: &&SheetRow| r.resolve.as_deref().is_some_and(|press| press.starts_with("cover:") && !press.ends_with(":stop"));
        assert!(sheet.rows.iter().filter(moves).all(|r| r.kind == SheetRowKind::Confirm), "{state} {more}: {:?}", rows(&sheet));
        assert_eq!(sheet.rows[0].kind, SheetRowKind::Confirm, "{state} {more}");
        assert_eq!((sheet.rows.iter().any(|r| r.up.is_some()), sheet.rows.iter().any(|r| r.down.is_some())), (steps, steps), "{state} {more}: {:?}", rows(&sheet));
        // A step either way that a sheet read a moment too early still sends is not made on one that is shut.
        for by in ["+10", "-10"] {
            let step = plan(&Press::parse(&format!("step:cover.a:position:{by}")).unwrap(), Some(&tor(state, more)));
            assert_eq!(step.is_some(), steps, "{state} {more} {by}");
        }
        // Nor does a press drawn while it passed for a blind move it, whichever way: only one that asked.
        for (verb, moved) in [("toggle", false), ("open", false), ("close", false), ("open_asked", true), ("close_asked", true), ("stop", true)] {
            let call = plan(&Press::parse(&format!("cover:cover.a:{verb}")).unwrap(), Some(&tor(state, more)));
            assert_eq!(call.is_some(), moved, "{state} {more} {verb}");
        }
    }
    // A garage door or a gate that says what it is has no row that steps it, so a step drawn
    // while it passed for a blind moves it neither way, nor its slats, open or shut.
    for (state, more) in [("open", r#","current_position":10"#), ("open", r#","current_position":50,"current_tilt_position":50"#), ("closed", r#","current_position":0,"current_tilt_position":0"#)] {
        for class in ["garage", "gate", "door"] {
            let door = one(&format!(r#"{{"entity_id":"cover.a","state":"{state}","attributes":{{"device_class":"{class}"{more}}}}}"#));
            for step in ["position:+10", "position:-10", "tilt:+10", "tilt:-10"] {
                assert_eq!(plan(&Press::parse(&format!("step:cover.a:{step}")).unwrap(), Some(&door)), None, "{class} {state} {step}");
            }
        }
    }
    // A blind's slats step as its position does.
    let slats = one(r#"{"entity_id":"cover.a","state":"closed","attributes":{"device_class":"blind","current_position":0,"current_tilt_position":40}}"#);
    assert_eq!(plan(&Press::parse("step:cover.a:tilt:+10").unwrap(), Some(&slats)).map(|call| call.data), Some(json!({"entity_id": "cover.a", "tilt_position": 50})));
    // The same holds for a garage door or a gate that says what it is.
    let gate = one(r#"{"entity_id":"cover.a","state":"closed","attributes":{"device_class":"gate","current_position":0}}"#);
    for verb in ["toggle", "open", "close"] {
        assert_eq!(plan(&Press::parse(&format!("cover:cover.a:{verb}")).unwrap(), Some(&gate)), None, "{verb}");
    }
    assert_eq!(plan(&Press::parse("cover:cover.a:open_asked").unwrap(), Some(&gate)).map(|call| call.service).as_deref(), Some("cover/open_cover"));
    // A blind steps and toggles from shut.
    let blind = one(r#"{"entity_id":"cover.a","state":"closed","attributes":{"device_class":"blind","current_position":0}}"#);
    assert_eq!(plan(&Press::parse("step:cover.a:position:+10").unwrap(), Some(&blind)).map(|call| call.data), Some(json!({"entity_id": "cover.a", "position": 10})));
    assert_eq!(plan(&Press::parse("cover:cover.a:toggle").unwrap(), Some(&blind)).map(|call| call.service).as_deref(), Some("cover/open_cover"));
    // One that takes a position and no order to open is opened, once asked, by its position.
    let sheet = sheet_of("closed", r#","current_position":0,"supported_features":4"#);
    assert_eq!(rows(&sheet)[..2], ["Confirm | Open |  | ok cover:cover.a:open_asked, asks Yes, open Tor", "Confirm | Close |  | ok cover:cover.a:close_asked, asks Yes, close Tor"]);
    let only_position = tor("closed", r#","current_position":0,"supported_features":4"#);
    let call = |verb: &str| plan(&Press::parse(&format!("cover:cover.a:{verb}")).unwrap(), Some(&only_position)).map(|call| (call.service, call.data["position"].as_i64()));
    assert_eq!((call("open_asked"), call("close_asked")), (Some(("cover/set_cover_position".into(), Some(100))), Some(("cover/set_cover_position".into(), Some(0)))));
    // One that takes only one of the two orders is offered that one, and a blind likewise.
    assert_eq!(rows(&sheet_of("closed", r#","supported_features":1"#)), ["Confirm | Open |  | ok cover:cover.a:open_asked, asks Yes, open Tor"]);
    assert_eq!(rows(&sheet_of("open", r#","supported_features":10"#)), ["Confirm | Close |  | ok cover:cover.a:close_asked, asks Yes, close Tor", "Press | Stop |  | ok cover:cover.a:stop"]);
    assert_eq!(rows(&sheet_of("open", r#","device_class":"blind","supported_features":2"#)), ["Press | Close |  | ok cover:cover.a:close"]);
    assert_eq!(rows(&sheet_of("closed", r#","device_class":"blind","supported_features":1"#)), ["Press | Open |  | ok cover:cover.a:open"]);
}

#[test]
fn a_lock_never_unlocks_on_one_press() {
    let home = home_in(Some("hall"));
    let items = home.items(BASE);
    let tile = |id: &str| items.iter().find(|i| i.id == id).map(|i| (does(i), i.on, i.subtitle.clone().unwrap_or_default())).unwrap();
    // Locked, its tile opens the sheet, where unlocking asks first.
    assert_eq!(tile("e:lock.front_door"), ("opens dev:lock.front_door".to_string(), Some(false), "Locked".to_string()));
    assert_eq!(rows(&home.sheet("dev:lock.front_door").unwrap()), ["Confirm | Unlock |  | ok unlock:lock.front_door, asks Yes, unlock Front Door"]);
    assert_eq!(home.sheet("dev:lock.front_door").unwrap().rows[0].kind, SheetRowKind::Confirm);
    // Unlocked, one press locks it.
    let kitchen = home_in(Some("kitchen"));
    let unlocked = kitchen.items(BASE).into_iter().find(|i| i.id == "e:lock.kitchen_door").unwrap();
    assert_eq!((does(&unlocked), unlocked.on, unlocked.more.as_deref()), ("lock:lock.kitchen_door".to_string(), Some(true), Some("dev:lock.kitchen_door")));
    assert_eq!(rows(&kitchen.sheet("dev:lock.kitchen_door").unwrap()), ["Press | Lock |  | ok lock:lock.kitchen_door"]);
    // A press that could go either way only ever locks, whatever the lock says it is.
    for state in ["locked", "unlocked", "jammed", "unlocking", "unknown"] {
        let lock = one(&format!(r#"{{"entity_id":"lock.front_door","state":"{state}","attributes":{{"friendly_name":"Front Door"}}}}"#));
        assert_eq!(plan(&Press::Toggle("lock.front_door"), Some(&lock)).map(|c| c.service).as_deref(), Some("lock/lock"), "{state}");
        let (action, _) = press_of(&lock);
        assert!(!action.resolve.as_deref().unwrap_or("").starts_with("unlock"), "{state}");
        // Only the row that asks first carries the unlocking.
        let lists = [home.row(&Thing { e: lock.clone(), room: None, name: "Front Door".into(), extra: false, phone: false }, "Front Door")];
        assert!(lists.iter().all(|r| r.resolve.as_deref() != Some("unlock:lock.front_door") || r.kind == SheetRowKind::Confirm), "{state}");
    }
    // One that jammed can be tried either way.
    let jammed = home_after(Some("hall"), &[("lock.front_door", "jammed")]);
    assert_eq!(rows(&jammed.sheet("dev:lock.front_door").unwrap()), ["Press | Lock |  | ok lock:lock.front_door", "Confirm | Unlock |  | ok unlock:lock.front_door, asks Yes, unlock Front Door"]);
    // A lock that wants its code cannot be worked from a remote at all.
    assert_eq!(tile("e:lock.front_door").0, "opens dev:lock.front_door");
    let garage = home_in(Some("garage"));
    let cellar = garage.items(BASE).into_iter().find(|i| i.id == "e:lock.cellar_door").unwrap();
    assert_eq!(does(&cellar), "opens dev:lock.cellar_door");
    assert_eq!(rows(&garage.sheet("dev:lock.cellar_door").unwrap()), ["Text | Needs its code, so unlock it in Home Assistant"]);
    let open = home_after(Some("garage"), &[("lock.cellar_door", "unlocked")]);
    assert_eq!(does(&open.items(BASE).into_iter().find(|i| i.id == "e:lock.cellar_door").unwrap()), "opens dev:lock.cellar_door");
    assert_eq!(rows(&open.sheet("dev:lock.cellar_door").unwrap()), ["Text | Needs its code, so lock it in Home Assistant"]);
    // In the list of locks, the locked ones ask and the unlocked one locks.
    assert_eq!(
        rows(&home.sheet("locks").unwrap()),
        [
            "Text | Cellar Door | Locked",
            "Confirm | Front Door | Locked | ok unlock:lock.front_door, asks Yes, unlock Front Door",
            "Press | Kitchen Door | Unlocked | ok lock:lock.kitchen_door",
        ]
    );
    // An alarm that needs no code disarms after asking, and arms in one press.
    assert_eq!(rows(&home.sheet("dev:alarm_control_panel.house_alarm").unwrap()), ["Press | Arm home |  | ok alarm:alarm_control_panel.house_alarm:home", "Press | Arm away |  | ok alarm:alarm_control_panel.house_alarm:away", "Press | Arm night |  | ok alarm:alarm_control_panel.house_alarm:night"]);
    let armed = home_after(Some("hall"), &[("alarm_control_panel.house_alarm", "armed_night")]);
    assert_eq!(rows(&armed.sheet("dev:alarm_control_panel.house_alarm").unwrap()), ["Confirm | Disarm |  | ok alarm:alarm_control_panel.house_alarm:disarm, asks Yes, disarm House Alarm"]);
    // One that wants a code is read and not worked.
    let coded = |state: &str| {
        let alarm = one(&format!(r#"{{"entity_id":"alarm_control_panel.security","state":"{state}","attributes":{{"code_format":"number","code_arm_required":true,"friendly_name":"Security","supported_features":63}}}}"#));
        rows(&Home::build(vec![alarm], &Registry::default(), None, &Options::default(), now()).sheet("dev:alarm_control_panel.security").unwrap())
    };
    assert_eq!(coded("disarmed"), ["Text | Needs its code, so arm it in Home Assistant"]);
    assert_eq!(coded("armed_away"), ["Text | Needs its code, so disarm it in Home Assistant"]);
}

#[test]
fn a_garage_door_asks_before_it_moves() {
    let home = home_in(Some("garage"));
    let items = home.items(BASE);
    let door = items.iter().find(|i| i.id == "e:cover.garage_door").unwrap();
    assert_eq!((does(door).as_str(), door.glyph.as_deref(), door.on, door.subtitle.as_deref(), door.more.as_deref()), ("opens dev:cover.garage_door", Some("garage"), Some(false), Some("Closed"), None));
    let sheet = home.sheet("dev:cover.garage_door").unwrap();
    assert_eq!((sheet.title.as_str(), sheet.subtitle.as_deref()), ("Garage Door", Some("Garage, closed")));
    assert_eq!(rows(&sheet), ["Confirm | Open |  | ok cover:cover.garage_door:open_asked, asks Yes, open Garage Door"]);
    let open = home_after(Some("garage"), &[("cover.garage_door", "open")]);
    assert_eq!(rows(&open.sheet("dev:cover.garage_door").unwrap()), ["Confirm | Close |  | ok cover:cover.garage_door:close_asked, asks Yes, close Garage Door"]);
    // While it moves the one thing to do is stop it, which needs no asking.
    let moving = home_after(Some("garage"), &[("cover.garage_door", "closing")]);
    assert_eq!(rows(&moving.sheet("dev:cover.garage_door").unwrap()), ["Press | Stop | Closing | ok cover:cover.garage_door:stop"]);
    // In its room's sheet it is a row that opens that sheet, never one that moves it.
    assert_eq!(rows(&home.sheet("room:garage").unwrap())[..4], ["Group | Blinds and doors", "Open | Door | Closed | opens dev:cover.garage_door", "Group | Locks", "Text | Cellar Door | Locked"]);
    // A blind is not a door: its tile moves it, and its sheet offers each way.
    let window = home_in(Some("living_room")).sheet("dev:cover.living_room_window").unwrap();
    assert_eq!(
        rows(&window),
        [
            "Step | Position | 70% | ok cover:cover.living_room_window:toggle, left step:cover.living_room_window:position:-10, right step:cover.living_room_window:position:+10",
            "Press | Open |  | ok cover:cover.living_room_window:open",
            "Press | Close |  | ok cover:cover.living_room_window:close",
            "Press | Stop |  | ok cover:cover.living_room_window:stop",
            "Step | Tilt | 50% | left step:cover.living_room_window:tilt:-10, right step:cover.living_room_window:tilt:+10",
        ]
    );
}

#[test]
fn changed_states_from_a_press_update_what_is_kept() {
    let mut snap = Snap::renewed(states(), Vec::new(), now());
    let at = |snap: &Snap, id: &str| snap.entities.iter().find(|e| e.id == id).map(|e| (e.state.clone(), e.a.brightness, e.updated_ms));
    let three = sdk::epoch_ms(2026, 11, 20, 15, 0, 0, 0);
    assert_eq!(at(&snap, "light.ceiling_lights"), Some(("on".to_string(), Some(180.0), Some(three))));
    // What a call answers with is the state it left behind.
    let changed = read_states(r#"[{"entity_id":"light.ceiling_lights","state":"off","attributes":{"supported_color_modes":["color_temp","hs"],"brightness":null,"friendly_name":"Ceiling Lights"},"last_changed":"2026-11-20T16:03:01+00:00","last_updated":"2026-11-20T16:03:01+00:00"}]"#).unwrap();
    snap.patch(changed);
    assert_eq!(at(&snap, "light.ceiling_lights"), Some(("off".to_string(), None, Some(now() + 1000))));
    assert_eq!(snap.entities.len(), 41);
    // A reading that was on its way during the press does not undo it.
    let stale = Snap::renewed(states(), snap.entities.clone(), now() + 2000);
    assert_eq!(at(&stale, "light.ceiling_lights"), Some(("off".to_string(), None, Some(now() + 1000))));
    assert_eq!(stale.at_ms, now() + 2000);
    // A later one does, and a thing Home Assistant no longer lists goes.
    let later = one(r#"{"entity_id":"light.ceiling_lights","state":"on","attributes":{"brightness":26},"last_updated":"2026-11-20T16:05:00+00:00"}"#);
    let fewer: Vec<Entity> = vec![later, thing("light.kitchen_lights")];
    let renewed = Snap::renewed(fewer, snap.entities.clone(), now() + 120_000);
    assert_eq!(renewed.entities.iter().map(|e| (e.id.as_str(), e.state.as_str())).collect::<Vec<_>>(), [("light.ceiling_lights", "on"), ("light.kitchen_lights", "off")]);
    // Something read for the first time is taken in.
    snap.patch(vec![one(r#"{"entity_id":"light.new_lamp","state":"on"}"#)]);
    assert_eq!((snap.entities.len(), at(&snap, "light.new_lamp").map(|s| s.0)), (42, Some("on".to_string())));
    // A call's answer may be empty, or not a list of states at all.
    assert!(read_states("[]").unwrap().is_empty() && read_states(r#"{"message":"ok"}"#).is_err());
    // A press writes down only what it found, and the kept home takes that in when it is read.
    let kept = Snap::renewed(states(), Vec::new(), now());
    let off = one(r#"{"entity_id":"light.ceiling_lights","state":"off","last_updated":"2026-11-20T16:03:05+00:00"}"#);
    let found = Recent::default().with(vec![off.clone()], Doubt::Nothing, now() + 5000);
    assert_eq!((found.at_ms, found.unsure, found.entities.len()), (now() + 5000, false, 1));
    let read = kept.clone().with(found.clone());
    assert_eq!((at(&read, "light.ceiling_lights").map(|s| s.0), read.at_ms, read.entities.len()), (Some("off".to_string()), now(), 41));
    // A device that has not said what became of it makes the kept home count as old.
    let unsure = found.clone().with(vec![thing("light.kitchen_lights")], Doubt::Many, now() + 6000);
    assert_eq!((unsure.entities.len(), unsure.unsure, kept.clone().with(unsure.clone()).at_ms), (2, true, 0));
    // What was found long ago is dropped when the next press writes, and it comes back as it went.
    let again = unsure.clone().with(vec![off], Doubt::Nothing, now() + 10 * 60_000);
    assert_eq!((again.entities.len(), again.unsure), (1, false));
    assert_eq!(serde_json::from_slice::<Recent>(&unsure.kept()).unwrap(), unsure);
    // More than one stored value holds is not kept, and the next sheet reads the home again.
    let flood = Recent::default().with((0..3000).map(|n| one(&format!(r#"{{"entity_id":"light.l{n}","state":"off","attributes":{{"friendly_name":"A light with quite a long name, number {n}"}}}}"#))).collect(), Doubt::Nothing, 9);
    assert_eq!(serde_json::from_slice::<Recent>(&flood.kept()).unwrap(), Recent { at_ms: 9, unsure: true, ..Default::default() });
}

/// The home above with the front door's lock in `state`, which Home Assistant dates `at`.
fn home_with_lock(state: &str, at: &str) -> String {
    let mut home: Vec<Value> = serde_json::from_str(HOME).unwrap();
    let lock = home.iter_mut().find(|e| e["entity_id"] == "lock.front_door").unwrap();
    (lock["state"], lock["last_changed"], lock["last_updated"]) = (json!(state), json!(at), json!(at));
    serde_json::to_string(&home).unwrap()
}

/// What the kept home says of the front door's lock.
fn kept_lock() -> String {
    Snap::load().entities.into_iter().find(|e| e.id == "lock.front_door").unwrap().state
}

#[test]
fn what_was_just_read_stands_whichever_way_a_clock_moved() {
    let tile = |items: &[Item]| lines(items).iter().find(|line| line.0 == "e:lock.front_door").map(|line| line.2.to_string());
    let tv = tv();
    tv.keep(HERE_KEY, "hall");
    serve(&tv, &home_with_lock("locked", "2026-11-20T16:00:00+00:00"));
    assert_eq!(tile(&refresh_at(now())).as_deref(), Some("Locked"));
    // Home Assistant's clock goes back an hour, the door is unlocked, and nothing dates it again.
    tv.answer(&format!("{BASE}/api/states"), &home_with_lock("unlocked", "2026-11-20T15:01:00+00:00"));
    refresh_at(now() + 30_000);
    let items = refresh_at(now() + 60_000);
    assert_eq!((tile(&items).as_deref(), kept_lock().as_str()), (Some("Unlocked"), "unlocked"));
    // A sheet that reads the home itself shows the same, also with the TV's clock back a day.
    tv.at(now() - 86_400_000);
    assert!(rows(&sheet_of("room:hall")).iter().any(|row| row.contains("Front Door") && row.contains("Unlocked")), "{:?}", rows(&sheet_of("room:hall")));
    // What a press finds stands too, though both clocks say it came before the reading.
    let answer = r#"[{"entity_id":"lock.front_door","state":"locked","attributes":{"friendly_name":"Front Door"},"last_changed":"2026-11-20T14:00:00+00:00","last_updated":"2026-11-20T14:00:00+00:00"}]"#;
    tv.answer(&format!("{BASE}/api/states/lock.front_door"), r#"{"entity_id":"lock.front_door","state":"unlocked","attributes":{"friendly_name":"Front Door"},"last_updated":"2026-11-20T15:01:00+00:00"}"#);
    tv.answer_with("POST", &format!("{BASE}/api/services/lock/lock"), ok(answer)).at(now() - 2 * 86_400_000);
    assert_eq!(press("lock:lock.front_door").unwrap().say.as_deref(), Some("Front Door locked"));
    assert_eq!(kept_lock(), "locked");
    // The next reading of the home says otherwise again, and is believed.
    refresh_at(now() - 2 * 86_400_000 + 30_000);
    assert_eq!((kept_lock().as_str(), tv.kept(RECENT_KEY)), ("unlocked", None));
}

#[test]
fn a_press_that_came_while_the_home_was_being_read_is_kept() {
    let tv = tv();
    let lock = |state: &str, at: &str| one(&format!(r#"{{"entity_id":"lock.front_door","state":"{state}","last_updated":"2026-11-20T{at}+00:00"}}"#));
    let home = |state: &str, at: &str| read_states(&home_with_lock(state, &format!("2026-11-20T{at}+00:00"))).unwrap();
    Before::note().renew(home("unlocked", "16:00:00"), now());
    // The states were read just before the press, and arrive just after it.
    let reading = Before::note();
    Before::note().add(vec![lock("locked", "16:00:05")], Doubt::Nothing, now() + 5000);
    reading.renew(home("unlocked", "16:00:00"), now() + 4000);
    assert_eq!((kept_lock().as_str(), tv.kept(RECENT_KEY)), ("locked", None));
    // Or they were read just after it, and say what has happened since.
    let reading = Before::note();
    Before::note().add(vec![lock("unlocking", "16:01:00")], Doubt::Nothing, now() + 60_000);
    reading.renew(home("unlocked", "16:01:02"), now() + 60_000);
    assert_eq!(kept_lock(), "unlocked");
    // A press that took so long that the home was read during it does not undo that reading.
    let press = Before::note();
    Before::note().renew(home("locked", "16:02:05"), now() + 125_000);
    press.add(vec![lock("locking", "16:02:00"), one(r#"{"entity_id":"light.hall","state":"on"}"#)], Doubt::Nothing, now() + 120_000);
    assert_eq!((kept_lock().as_str(), Recent::load().entities.len()), ("locked", 1));
    // A reading takes in what came before it was stored, and leaves what a press adds later.
    let early = Recent::load();
    Before::note().add(vec![lock("unlocked", "16:03:00")], Doubt::Nothing, now() + 180_000);
    Recent::forget(&early, false);
    assert_eq!((kept_lock().as_str(), Recent::load().entities.len()), ("unlocked", 1));
    // Two readings at once keep the later state of each thing, whichever is stored last.
    let slow = Before::note();
    Before::note().renew(home("locked", "16:04:00"), now() + 240_000);
    slow.renew(home("unlocked", "16:03:00"), now() + 239_000);
    assert_eq!(kept_lock(), "locked");
}

#[test]
fn a_press_with_no_word_back_has_only_its_own_thing_read_again() {
    let tv = tv();
    tv.keep(HERE_KEY, "living_room");
    serve(&tv, HOME);
    refresh_at(now());
    let since = |from: usize| tv.requests()[from..].iter().map(|r| format!("{} {}", r.method, r.url.trim_start_matches(BASE))).collect::<Vec<_>>();
    let lamp = |brightness: u32| format!(r#"{{"entity_id":"light.ceiling_lights","state":"on","attributes":{{"supported_color_modes":["color_temp","hs"],"brightness":{brightness},"friendly_name":"Ceiling Lights"}},"last_updated":"2026-11-20T16:03:02+00:00"}}"#);
    let shown = |sheet: &Sheet| rows(sheet).into_iter().find(|row| row.contains("| Ceiling Lights |")).unwrap_or_default();
    let turn_on = format!("{BASE}/api/services/light/turn_on");
    // Each call ends before the lamp has told Home Assistant how it stands, but for the eighth,
    // which answers with its state.
    for answer in ["[]", "[]", "[]", "[]", "[]", "[]", "[]", &format!("[{}]", lamp(230)), "[]"] {
        tv.answer_with("POST", &turn_on, ok(answer));
    }
    tv.answer(&format!("{BASE}/api/states/light.ceiling_lights"), &lamp(205)).at(now() + 2000);
    let from = tv.requests().len();
    press("step:light.ceiling_lights:brightness:+10").unwrap();
    let sheet = sheet_of("room:living_room");
    assert_eq!(since(from), ["POST /api/services/light/turn_on", "GET /api/states/light.ceiling_lights"]);
    assert!(shown(&sheet).starts_with("Step | Ceiling Lights | 80% |"), "{}", shown(&sheet));
    // One reading settles it, and the sheets that follow show what it found.
    let from = tv.requests().len();
    assert!(shown(&sheet_of("lights")).starts_with("Step | Ceiling Lights | 80% |"));
    sheet_of("room:living_room");
    assert_eq!(since(from), [] as [&str; 0]);
    // The list of rooms shows no states, so it leaves a thing in doubt for a sheet that does.
    // However many presses left it so, it is one thing to read.
    for _ in 0..5 {
        press("step:light.ceiling_lights:brightness:+10").unwrap();
    }
    let from = tv.requests().len();
    sheet_of(ROOMS);
    assert_eq!(since(from), [] as [&str; 0]);
    sheet_of("lights");
    assert_eq!(since(from), ["GET /api/states/light.ceiling_lights"]);
    // A thing that has gone from Home Assistant is asked after once.
    tv.answer_with("GET", &format!("{BASE}/api/states/light.attic"), HttpResponse { status: 404, body: r#"{"message":"Entity not found."}"#.into(), ..Default::default() });
    press("step:light.attic:brightness:+10").unwrap();
    let from = tv.requests().len();
    sheet_of("lights");
    sheet_of("lights");
    assert_eq!(since(from), ["GET /api/states/light.attic"]);
    // Once a call answers with the lamp's state there is nothing left to read.
    press("step:light.ceiling_lights:brightness:+10").unwrap();
    let from = tv.requests().len();
    assert!(shown(&sheet_of("room:living_room")).starts_with("Step | Ceiling Lights | 90% |"));
    assert_eq!(since(from), [] as [&str; 0]);
    // A press with no word back, then one that is answered before any sheet: nothing is in doubt.
    Before::note().add(Vec::new(), Doubt::One("light.ceiling_lights"), now() + 2000);
    assert_eq!(Recent::load().doubted, ["light.ceiling_lights"]);
    Before::note().add(vec![one(&lamp(128))], Doubt::Nothing, now() + 2000);
    let from = tv.requests().len();
    assert!(shown(&sheet_of("room:living_room")).starts_with("Step | Ceiling Lights | 50% |"));
    assert_eq!(since(from), [] as [&str; 0]);
    // A whole room's lights are too many to read one by one, and so are several lamps in doubt.
    tv.answer_with("POST", &format!("{BASE}/api/services/light/turn_off"), ok("[]"));
    press("all_off:living_room").unwrap();
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(from), ["GET /api/states"]);
    for light in ["light.ceiling_lights", "light.living_room_lamp", "light.living_room", "light.kitchen_lights"] {
        press(&format!("step:{light}:brightness:+10")).unwrap();
    }
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(from), ["GET /api/states"]);
    // A refresh reads everything, which settles what was in doubt.
    refresh_at(now() + 30_000);
    tv.at(now() + 31_000);
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(from), [] as [&str; 0]);
    // A doubt kept by an older version of the plugin names nothing, and the home is read whole.
    tv.keep(RECENT_KEY, format!(r#"{{"at_ms":{},"unsure":true,"entities":[]}}"#, now() + 31_000));
    sheet_of("room:living_room");
    assert_eq!(since(from), ["GET /api/states"]);
}

#[test]
fn a_press_that_lands_while_a_sheet_is_reading_keeps_its_doubt() {
    let tv = tv();
    serve(&tv, HOME);
    refresh_at(now());
    tv.answer_with("POST", &format!("{BASE}/api/services/light/turn_on"), ok("[]")).at(now() + 2000);
    press("step:light.ceiling_lights:brightness:+10").unwrap();
    // The sheet begins its reading, and a second press is stored before the sheet has stored.
    let asked = Snap::load().doubted;
    let reading = Before::note();
    let read = vec![one(r#"{"entity_id":"light.ceiling_lights","state":"on","attributes":{"brightness":100},"last_updated":"2026-11-20T16:03:02+00:00"}"#)];
    tv.at(now() + 2100);
    press("step:light.ceiling_lights:brightness:+10").unwrap();
    reading.settle(&asked, read.clone(), now() + 2100);
    assert_eq!((Snap::load().doubted, Recent::load().entities.len()), (vec!["light.ceiling_lights".to_string()], 0));
    // With no press in between, the reading settles it.
    let reading = Before::note();
    reading.settle(&asked, read, now() + 2200);
    assert_eq!((Snap::load().doubted, Recent::load().entities.len()), (Vec::new(), 1));
    // The same goes for a reading of the whole home: a press stored while it was on its way
    // keeps its doubt, and the reading after that one ends it.
    let reading = Before::note();
    tv.at(now() + 2300);
    press("step:light.ceiling_lights:brightness:+10").unwrap();
    reading.renew(states(), now() + 2300);
    assert_eq!(Snap::load().doubted, ["light.ceiling_lights"]);
    Before::note().renew(states(), now() + 2400);
    assert_eq!((Snap::load().doubted, tv.kept(RECENT_KEY)), (Vec::new(), None));
    // So does a press on a whole room's lights, whose doubt names no one thing.
    let reading = Before::note();
    tv.answer_with("POST", &format!("{BASE}/api/services/light/turn_off"), ok("[]")).at(now() + 2500);
    press("all_off:living_room").unwrap();
    reading.renew(states(), now() + 2500);
    assert!(Recent::load().unsure && Snap::load().at_ms == 0);
    Before::note().renew(states(), now() + 2600);
    assert_eq!((Snap::load().at_ms, tv.kept(RECENT_KEY)), (now() + 2600, None));
}

#[test]
fn a_group_with_no_word_back_is_read_with_what_it_stands_for() {
    let since = |tv: &sdk::testing::Host, from: usize| tv.requests()[from..].iter().map(|r| format!("{} {}", r.method, r.url.trim_start_matches(BASE))).collect::<Vec<_>>();
    let off = |id: &str, more: &str| format!(r#"{{"entity_id":"{id}","state":"off","attributes":{{"supported_color_modes":["color_temp","hs"]{more}}},"last_updated":"2026-11-20T16:03:02+00:00"}}"#);
    let group = r#","entity_id":["light.ceiling_lights","light.living_room_lamp"],"friendly_name":"Living Room""#;
    let serve_lamps = |tv: &sdk::testing::Host| {
        // The group as it stands before the press, then as it and its lamps stand after.
        let on = off("light.living_room", group).replace(r#""state":"off""#, r#""state":"on""#);
        tv.answer(&format!("{BASE}/api/states/light.living_room"), &on).answer(&format!("{BASE}/api/states/light.living_room"), &off("light.living_room", group));
        tv.answer(&format!("{BASE}/api/states/light.ceiling_lights"), &off("light.ceiling_lights", r#","friendly_name":"Ceiling Lights""#));
        tv.answer(&format!("{BASE}/api/states/light.living_room_lamp"), &off("light.living_room_lamp", r#","friendly_name":"Living Room Lamp""#));
        tv.answer_with("POST", &format!("{BASE}/api/services/light/turn_off"), ok("[]")).at(now() + 2000);
    };
    let lit = |sheet: &Sheet| sheet.rows.iter().filter(|r| r.on == Some(true)).map(|r| r.title.clone()).collect::<Vec<_>>();
    // The room's sheet reads the group and its two lamps, and shows them all off.
    let tv = tv();
    tv.keep(HERE_KEY, "living_room");
    serve(&tv, HOME);
    refresh_at(now());
    serve_lamps(&tv);
    press("toggle:light.living_room").unwrap();
    let from = tv.requests().len();
    let sheet = sheet_of("room:living_room");
    assert_eq!(since(&tv, from), ["GET /api/states/light.living_room", "GET /api/states/light.ceiling_lights", "GET /api/states/light.living_room_lamp"]);
    assert!(!lit(&sheet).iter().any(|title| ["All lights", "Lights", "Ceiling Lights", "Lamp"].contains(&title.as_str())), "{:?}", lit(&sheet));
    assert_eq!(tv.requests().len(), { sheet_of("lights"); tv.requests().len() });
    drop(tv);
    // So does the group's own sheet, which lists its lamps.
    let tv = self::tv();
    serve(&tv, HOME);
    refresh_at(now());
    serve_lamps(&tv);
    press("toggle:light.living_room").unwrap();
    let from = tv.requests().len();
    let sheet = sheet_of("dev:light.living_room");
    assert_eq!(since(&tv, from), ["GET /api/states/light.living_room", "GET /api/states/light.ceiling_lights", "GET /api/states/light.living_room_lamp"]);
    assert_eq!(lit(&sheet), [] as [&str; 0]);
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(&tv, from), [] as [&str; 0]);
    drop(tv);
    // A scene answers with its own state, which is no word from its lights. They are read
    // with it, unless the answer holds them too.
    let tv = self::tv();
    serve(&tv, HOME);
    refresh_at(now());
    let ran = |id: &str| {
        let sets = if id == "scene.movie_time" { r#""entity_id":["light.ceiling_lights","light.living_room_lamp","input_number.fade"],"# } else { "" };
        format!(r#"{{"entity_id":"{id}","state":"2026-11-20T16:03:02.123456+00:00","attributes":{{{sets}"friendly_name":"Ran"}},"last_updated":"2026-11-20T16:03:02+00:00"}}"#)
    };
    // It also sets a helper, which the plugin does not read and so does not wait to hear from.
    tv.answer(&format!("{BASE}/api/states/scene.movie_time"), r#"{"entity_id":"scene.movie_time","state":"unknown","attributes":{"entity_id":["light.ceiling_lights","light.living_room_lamp","input_number.fade"],"friendly_name":"Movie time"}}"#);
    tv.answer(&format!("{BASE}/api/states/light.ceiling_lights"), &off("light.ceiling_lights", "")).answer(&format!("{BASE}/api/states/light.living_room_lamp"), &off("light.living_room_lamp", ""));
    let scene = format!("{BASE}/api/services/scene/turn_on");
    tv.answer_with("POST", &scene, ok(&format!("[{}]", ran("scene.movie_time"))));
    tv.answer_with("POST", &scene, ok(&format!("[{},{},{}]", ran("scene.movie_time"), off("light.ceiling_lights", ""), off("light.living_room_lamp", ""))));
    tv.answer_with("POST", &scene, ok(&format!("[{},{}]", ran("scene.movie_time"), off("light.ceiling_lights", ""))));
    tv.answer_with("POST", &scene, ok(&format!("[{},{}]", ran("scene.living_room_relax"), off("light.ceiling_lights", ""))));
    tv.at(now() + 2000);
    press("scene:scene.movie_time").unwrap();
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(&tv, from), ["GET /api/states/scene.movie_time", "GET /api/states/light.ceiling_lights", "GET /api/states/light.living_room_lamp"]);
    press("scene:scene.movie_time").unwrap();
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(&tv, from), [] as [&str; 0]);
    // An answer that holds only some of its lights leaves it in doubt.
    press("scene:scene.movie_time").unwrap();
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(&tv, from), ["GET /api/states/scene.movie_time", "GET /api/states/light.ceiling_lights", "GET /api/states/light.living_room_lamp"]);
    // One that does not say what it sets, and any script, may have changed anything.
    tv.answer(&format!("{BASE}/api/states/scene.living_room_relax"), r#"{"entity_id":"scene.living_room_relax","state":"unknown","attributes":{"friendly_name":"Living Room Relax"}}"#);
    press("scene:scene.living_room_relax").unwrap();
    let from = tv.requests().len();
    sheet_of("room:living_room");
    assert_eq!(since(&tv, from), ["GET /api/states"]);
    tv.answer(&format!("{BASE}/api/states/script.welcome_home"), r#"{"entity_id":"script.welcome_home","state":"off","attributes":{"friendly_name":"Welcome home"}}"#);
    tv.answer_with("POST", &format!("{BASE}/api/services/script/turn_on"), ok(&format!("[{},{}]", ran("script.welcome_home").replace("2026-11-20T16:03:02.123456+00:00", "on"), off("light.kitchen_lights", ""))));
    press("script:script.welcome_home").unwrap();
    let from = tv.requests().len();
    sheet_of("lights");
    assert_eq!(since(&tv, from), ["GET /api/states"]);
    drop(tv);
    // A group of more lamps than are read one at a time has the home read by a sheet that shows
    // the home. Its own sheet reads the group alone, so dimming it there stays quick.
    let tv = self::tv();
    let lamp = |id: &str, more: &str| format!(r#"{{"entity_id":"{id}","state":"on","attributes":{{"supported_color_modes":["brightness"],"brightness":128{more}}}}}"#);
    let all = lamp("light.all", r#","entity_id":["light.a","light.b","light.c"]"#);
    serve(&tv, &format!("[{all},{},{},{}]", lamp("light.a", ""), lamp("light.b", ""), lamp("light.c", "")));
    refresh_at(now());
    tv.answer(&format!("{BASE}/api/states/light.all"), &all.replace(r#""brightness":128"#, r#""brightness":204"#)).answer_with("POST", &format!("{BASE}/api/services/light/turn_on"), ok("[]")).at(now() + 2000);
    let from = tv.requests().len();
    for _ in 0..5 {
        press("step:light.all:brightness:+10").unwrap();
        assert_eq!(sheet_of("dev:light.all").rows[0].value.as_deref(), Some("80%"));
    }
    assert_eq!(since(&tv, from), ["POST /api/services/light/turn_on", "GET /api/states/light.all"].repeat(5));
    let from = tv.requests().len();
    sheet_of("lights");
    assert_eq!(since(&tv, from), ["GET /api/states"]);
    let snap = |members: &str| Snap { entities: vec![one(&format!(r#"{{"entity_id":"light.all","state":"on","attributes":{{"entity_id":[{members}]}}}}"#))], ..Default::default() };
    assert_eq!(snap(r#""light.a","light.b""#).to_settle(&["light.all".into()]), Some(vec!["light.all".into(), "light.a".into(), "light.b".into()]));
    assert_eq!(snap(r#""light.a","light.b","light.c""#).to_settle(&["light.all".into()]), None);
    assert_eq!(snap(r#""light.a","sun.sun","Not An Id""#).to_settle(&["light.all".into(), "light.a".into(), "switch.unknown".into()]), Some(vec!["light.all".into(), "light.a".into(), "switch.unknown".into()]));
    let hue = Snap { entities: vec![one(r#"{"entity_id":"light.all","state":"on","attributes":{"is_hue_group":true}}"#)], ..Default::default() };
    assert_eq!((hue.to_settle(&["light.all".into()]), hue.to_settle(&[])), (None, Some(Vec::new())));
}

// Sheets

#[test]
fn the_room_sheet_lists_what_can_be_done_there() {
    let home = home_in(Some("living_room"));
    let sheet = home.sheet("room:living_room").unwrap();
    assert_eq!((sheet.title.as_str(), sheet.subtitle.as_deref(), sheet.footnote.as_deref()), ("Living Room", Some("2 lights on, 19.5°"), None));
    assert_eq!(
        rows(&sheet),
        [
            "Press | All lights | 2 on | ok all_off:living_room",
            "Group | Scenes",
            "Press | Movie time |  | ok scene:scene.movie_time",
            "Press | Relax |  | ok scene:scene.living_room_relax",
            "Group | Lights",
            "Step | Lights | 65% | ok toggle:light.living_room, left step:light.living_room:brightness:-10, right step:light.living_room:brightness:+10",
            "Step | Ceiling Lights | 71% | ok toggle:light.ceiling_lights, left step:light.ceiling_lights:brightness:-10, right step:light.ceiling_lights:brightness:+10",
            "Step | Lamp | 60% | ok toggle:light.living_room_lamp, left step:light.living_room_lamp:brightness:-10, right step:light.living_room_lamp:brightness:+10",
            "Group | Blinds and doors",
            "Step | Window | 70% open | ok cover:cover.living_room_window:toggle, left step:cover.living_room_window:position:-10, right step:cover.living_room_window:position:+10",
            "Group | Climate",
            "Open | HeatPump | 19.5°, heating to 21° | opens dev:climate.heatpump",
            "Group | Fans",
            "Step | Fan | Off | ok toggle:fan.living_room_fan, left step:fan.living_room_fan:speed:-1, right step:fan.living_room_fan:speed:+1",
            "Group | Speakers and TVs",
            "Open | Speaker | Playing | opens dev:media_player.living_room",
            "Group | Switches",
            "Press | Decorative Lights | On | ok toggle:switch.decorative_lights",
            "Group | More",
            "Press | Child lock | Off | ok toggle:switch.living_room_child_lock",
            "Group | This TV",
            "Press | This TV is in this room | On | ok here:",
        ]
    );
    assert_eq!(sheet.rows[15].subtitle.as_deref(), Some("Kind of Blue"));
    // Row ids stay put from one reading to the next, so the TV keeps its place.
    let mut ids: Vec<&str> = sheet.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids[..6], ["all", "g:scenes", "scene.movie_time", "scene.living_room_relax", "g:lights", "light.living_room"]);
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), sheet.rows.len());
    assert!(sheet.rows.iter().filter_map(|r| r.glyph.as_deref()).all(|g| sdk::GLYPHS.contains(&g)));
    // Another room offers to become this TV's, and with its lights off offers to turn them on.
    let kitchen = home.sheet("room:kitchen").unwrap();
    assert_eq!(
        rows(&kitchen),
        [
            "Press | All lights | Off | ok all_on:kitchen",
            "Group | Lights",
            "Press | Lights | Off | ok toggle:light.kitchen_lights",
            "Group | Switches",
            "Press | Plug | On | ok toggle:switch.kitchen_plug",
            "Group | Locks",
            "Press | Door | Unlocked | ok lock:lock.kitchen_door",
            "Group | Vacuums",
            "Open | Robo | Docked | opens dev:vacuum.robo",
            "Group | This TV",
            "Press | This TV is in this room | Off | ok here:kitchen",
            "Press | Its own row on the home screen | Off | ok row_on:kitchen",
        ]
    );
    // The hall has its alarm and its camera, and a lamp that does not answer still has its row.
    assert_eq!(rows(&home.sheet("room:hall").unwrap())[..6], ["Group | Locks", "Confirm | Front Door | Locked | ok unlock:lock.front_door, asks Yes, unlock Front Door", "Group | Alarm", "Open | House Alarm | Disarmed | opens dev:alarm_control_panel.house_alarm", "Group | Cameras", "Press | Porch |  | ok camera:camera.porch"]);
    assert_eq!(rows(&home.sheet("room:buro_cafe").unwrap())[..3], ["Press | All lights | Off | ok all_on:buro_cafe", "Group | Lights", "Press | Office Lamp | Not responding | ok toggle:light.office_lamp"]);
    // What has no room is listed with how to give it one, and is no room for the TV to be in.
    let loose = home.sheet("room:").unwrap();
    assert_eq!((loose.title.as_str(), loose.subtitle.as_deref()), ("Not in a room", Some("1 device")));
    assert_eq!(rows(&loose), ["Group | Cameras", "Press | Drive |  | ok camera:camera.drive"]);
    assert!(loose.footnote.is_some_and(|note| reads_as_sentence(&note)));
    // A room with more than the TV keeps of a sheet still ends with the row for this TV.
    let mut states = states();
    states.extend((0..80).map(|n| one(&format!(r#"{{"entity_id":"switch.attic_{n:02}","state":"off","attributes":{{"friendly_name":"Attic Socket {n:02}"}}}}"#))));
    let mut registry = registry();
    registry.areas[5].e.extend((0..80).map(|n| format!("switch.attic_{n:02}")));
    let attic = Home::build(states, &registry, None, &Options::default(), now()).sheet("room:attic").unwrap();
    assert_eq!((attic.rows.len(), attic.rows[56].resolve.as_deref(), attic.rows[57].resolve.as_deref(), attic.rows[59].sheet.as_deref()), (60, Some("here:attic"), Some("row_on:attic"), Some("favs:attic")));
    // The lights that are on, room by room, with one row that asks before it turns them all off.
    assert_eq!(
        rows(&home.sheet("lights").unwrap()),
        [
            "Confirm | All lights off |  | ok all_off:, asks Yes, turn off 2 lights",
            "Group | Living Room",
            "Step | Ceiling Lights | 71% | ok toggle:light.ceiling_lights, left step:light.ceiling_lights:brightness:-10, right step:light.ceiling_lights:brightness:+10",
            "Step | Lamp | 60% | ok toggle:light.living_room_lamp, left step:light.living_room_lamp:brightness:-10, right step:light.living_room_lamp:brightness:+10",
        ]
    );
    assert_eq!(home.sheet("lights").unwrap().subtitle.as_deref(), Some("2 lights in 1 room"));
}

#[test]
fn a_thermostat_steps_by_its_own_step() {
    let home = home_in(Some("living_room"));
    let sheet = home.sheet("dev:climate.heatpump").unwrap();
    assert_eq!((sheet.title.as_str(), sheet.subtitle.as_deref()), ("HeatPump", Some("Living Room, 19.5°, heating to 21°")));
    // It names no step of its own, so it moves by half a degree, to a temperature and not by an amount.
    assert_eq!(
        rows(&sheet),
        [
            "Text | Now | 19.5°",
            "Step | Temperature | 21° | left set:climate.heatpump:temperature:20.5, right set:climate.heatpump:temperature:21.5",
            "Open | Mode | Heat | opens pick:climate.heatpump:mode",
        ]
    );
    let stepped = |attributes: &str| {
        let thermostat = one(&format!(r#"{{"entity_id":"climate.a","state":"heat","attributes":{attributes}}}"#));
        rows(&Home::build(vec![thermostat], &Registry::default(), None, &Options::default(), now()).sheet("dev:climate.a").unwrap())
    };
    assert_eq!(stepped(r#"{"temperature":21,"target_temp_step":1}"#), ["Step | Temperature | 21° | left set:climate.a:temperature:20.0, right set:climate.a:temperature:22.0"]);
    assert_eq!(stepped(r#"{"temperature":21.2,"target_temp_step":0.1}"#), ["Step | Temperature | 21.2° | left set:climate.a:temperature:21.1, right set:climate.a:temperature:21.3"]);
    // It stops at the ends of what the thermostat takes.
    assert_eq!(stepped(r#"{"temperature":35,"min_temp":7,"max_temp":35}"#), ["Step | Temperature | 35° | left set:climate.a:temperature:34.5, right set:climate.a:temperature:35.0"]);
    assert_eq!(stepped(r#"{"temperature":7,"min_temp":7,"max_temp":35,"target_temp_step":2}"#), ["Step | Temperature | 7° | left set:climate.a:temperature:7.0, right set:climate.a:temperature:9.0"]);
    // One that holds a range has an end to heat to and an end to cool to.
    let ecobee = home.sheet("dev:climate.ecobee").unwrap();
    assert_eq!(ecobee.subtitle.as_deref(), Some("Büro & Café, 23°, 21° to 24°"));
    assert_eq!(
        rows(&ecobee),
        [
            "Text | Now | 23°",
            "Step | Heat to | 21° | left set:climate.ecobee:low:20.5, right set:climate.ecobee:low:21.5",
            "Step | Cool to | 24° | left set:climate.ecobee:high:23.5, right set:climate.ecobee:high:24.5",
            "Open | Mode | Heat and cool | opens pick:climate.ecobee:mode",
            "Open | Preset | Home | opens pick:climate.ecobee:preset",
            "Open | Fan | Auto low | opens pick:climate.ecobee:fan",
        ]
    );
    // A water heater steps the same way and has its own modes.
    let heater = one(r#"{"entity_id":"water_heater.tank","state":"eco","attributes":{"min_temp":43.3,"max_temp":60.0,"target_temp_step":1,"operation_list":["eco","electric","off"],"current_temperature":null,"temperature":48.3,"operation_mode":"eco","away_mode":"off","friendly_name":"Tank"}}"#);
    assert_eq!(
        rows(&Home::build(vec![heater], &Registry::default(), None, &Options::default(), now()).sheet("dev:water_heater.tank").unwrap()),
        [
            "Step | Temperature | 48.3° | left set:water_heater.tank:temperature:47.3, right set:water_heater.tank:temperature:49.3",
            "Open | Mode | Eco | opens pick:water_heater.tank:mode",
            "Press | Away mode | Off | ok set:water_heater.tank:away:on",
        ]
    );
    // A humidifier steps its target by five in a hundred, and OK switches it.
    let humidifier = one(r#"{"entity_id":"humidifier.bedroom","state":"on","attributes":{"min_humidity":30,"max_humidity":70,"available_modes":["home","eco"],"current_humidity":45,"humidity":68,"mode":"home","friendly_name":"Bedroom Humidifier"}}"#);
    assert_eq!(
        rows(&Home::build(vec![humidifier], &Registry::default(), None, &Options::default(), now()).sheet("dev:humidifier.bedroom").unwrap()),
        [
            "Text | Now | 45%",
            "Step | Humidity | 68% | ok toggle:humidifier.bedroom, left set:humidifier.bedroom:humidity:63, right set:humidifier.bedroom:humidity:70",
            "Open | Mode | Home | opens pick:humidifier.bedroom:mode",
        ]
    );
}

#[test]
fn a_mode_is_chosen_from_a_list_and_set_by_one_press() {
    let home = home_in(Some("living_room"));
    // No row of a thermostat sets a mode, a preset or a fan setting on the way to another.
    let sets = |sheet: &Sheet, what: &str| sheet.rows.iter().flat_map(|r| [&r.resolve, &r.down, &r.up]).flatten().any(|action| action.contains(what));
    let ecobee = home.sheet("dev:climate.ecobee").unwrap();
    assert!(!sets(&ecobee, ":mode:") && !sets(&ecobee, ":preset:") && !sets(&ecobee, ":fan:"));
    // The list names each mode as people read it, marks the one in use, and a press sets that one.
    let modes = home.sheet("pick:climate.ecobee:mode").unwrap();
    assert_eq!((modes.title.as_str(), modes.subtitle.as_deref()), ("Mode", Some("Ecobee")));
    assert_eq!(
        rows(&modes),
        [
            "Press | Off |  | ok set:climate.ecobee:mode:off",
            "Press | Cool |  | ok set:climate.ecobee:mode:cool",
            "Press | Heat and cool |  | ok set:climate.ecobee:mode:heat_cool",
            "Press | Auto |  | ok set:climate.ecobee:mode:auto",
            "Press | Dry |  | ok set:climate.ecobee:mode:dry",
            "Press | Fan only |  | ok set:climate.ecobee:mode:fan_only",
        ]
    );
    assert_eq!(modes.rows.iter().map(|r| r.on == Some(true)).collect::<Vec<_>>(), [false, false, true, false, false, false]);
    let call = plan(&Press::parse("set:climate.ecobee:mode:auto").unwrap(), Some(&thing("climate.ecobee"))).unwrap();
    assert_eq!((call.service.as_str(), &call.data), ("climate/set_hvac_mode", &json!({"entity_id": "climate.ecobee", "hvac_mode": "auto"})));
    let presets = home.sheet("pick:climate.ecobee:preset").unwrap();
    assert_eq!((presets.title.as_str(), rows(&presets)[1].as_str(), presets.rows[0].on), ("Preset", "Press | Eco |  | ok set:climate.ecobee:preset:eco", Some(true)));
    let fans = home.sheet("pick:climate.ecobee:fan").unwrap();
    assert_eq!((fans.title.as_str(), rows(&fans)[0].as_str(), fans.rows.len()), ("Fan", "Press | On low |  | ok set:climate.ecobee:fan:on_low", 5));
    // A fan's modes, with none in use while it is off.
    let fan = home.sheet("pick:fan.living_room_fan:preset").unwrap();
    assert_eq!((fan.title.as_str(), fan.rows.len(), fan.rows.iter().any(|r| r.on == Some(true))), ("Mode", 4, false));
    // A source is shown as the speaker names it.
    assert_eq!(rows(&home.sheet("pick:media_player.living_room:source").unwrap()), ["Press | dvd |  | ok set:media_player.living_room:source:dvd", "Press | youtube |  | ok set:media_player.living_room:source:youtube"]);
    // A thing that has stopped answering while its list is open says so.
    let away = home_after(Some("living_room"), &[("climate.ecobee", "unavailable")]);
    assert_eq!(rows(&away.sheet("pick:climate.ecobee:mode").unwrap()), ["Text | Not responding"]);
    // The list is read for the one thing it is about.
    let tv = tv();
    serve(&tv, HOME);
    refresh_at(now());
    tv.answer(&format!("{BASE}/api/states/climate.ecobee"), &serde_json::to_string(&json!({"entity_id": "climate.ecobee", "state": "cool", "attributes": {"hvac_modes": ["off", "cool", "heat_cool"], "friendly_name": "Ecobee"}})).unwrap());
    let from = tv.requests().len();
    let read = sheet_of("pick:climate.ecobee:mode");
    assert_eq!(tv.requests()[from..].iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [format!("{BASE}/api/states/climate.ecobee")]);
    assert_eq!(read.rows.iter().map(|r| (r.title.as_str(), r.on == Some(true))).collect::<Vec<_>>(), [("Off", false), ("Cool", true), ("Heat and cool", false)]);
}

#[test]
fn bounds_given_the_wrong_way_round_still_open_the_sheet() {
    let sheet_of = |state: &str| {
        let e = one(state);
        let id = format!("dev:{}", e.id);
        rows(&Home::build(vec![e], &Registry::default(), None, &Options::default(), now()).sheet(&id).unwrap())
    };
    let lamp = sheet_of(r#"{"entity_id":"light.a","state":"on","attributes":{"supported_color_modes":["color_temp"],"brightness":255,"color_temp_kelvin":2700,"min_color_temp_kelvin":6500,"max_color_temp_kelvin":2700}}"#);
    assert_eq!(lamp[1], "Step | Warmth | Warm | left set:light.a:kelvin:2700, right set:light.a:kelvin:4000");
    let heating = sheet_of(r#"{"entity_id":"climate.a","state":"heat","attributes":{"temperature":34.8,"min_temp":35,"max_temp":7}}"#);
    assert_eq!(heating[0], "Step | Temperature | 34.8° | left set:climate.a:temperature:34.3, right set:climate.a:temperature:35.0");
    let damp = sheet_of(r#"{"entity_id":"humidifier.a","state":"on","attributes":{"humidity":33,"min_humidity":80,"max_humidity":30}}"#);
    assert_eq!(damp[0], "Step | Humidity | 33% | ok toggle:humidifier.a, left set:humidifier.a:humidity:30, right set:humidifier.a:humidity:38");
}

#[test]
fn a_light_sheet_offers_only_what_the_light_can_do() {
    let home = home_in(Some("living_room"));
    // Warm white now: its warmth is named, and its colour is not one of the wheel's.
    let ceiling = home.sheet("dev:light.ceiling_lights").unwrap();
    assert_eq!((ceiling.title.as_str(), ceiling.subtitle.as_deref()), ("Ceiling Lights", Some("Living Room, on, 71%")));
    assert_eq!(
        rows(&ceiling),
        [
            "Step | Brightness | 71% | ok toggle:light.ceiling_lights, left step:light.ceiling_lights:brightness:-10, right step:light.ceiling_lights:brightness:+10",
            "Step | Warmth | Warm | left set:light.ceiling_lights:kelvin:2200, right set:light.ceiling_lights:kelvin:4000",
            "Step | Colour |  | left set:light.ceiling_lights:colour:FF00AA, right set:light.ceiling_lights:colour:FF0000",
        ]
    );
    // A lamp of colours alone has no warmth to set, and says the colour it is nearest.
    assert_eq!(
        rows(&home.sheet("dev:light.living_room_lamp").unwrap()),
        [
            "Step | Brightness | 60% | ok toggle:light.living_room_lamp, left step:light.living_room_lamp:brightness:-10, right step:light.living_room_lamp:brightness:+10",
            "Step | Colour | Red | left set:light.living_room_lamp:colour:FF00AA, right set:light.living_room_lamp:colour:FF8000",
        ]
    );
    // One that only switches has one row.
    assert_eq!(rows(&home.sheet("dev:light.kitchen_lights").unwrap()), ["Press | Power | Off | ok toggle:light.kitchen_lights"]);
    // One that does not answer says so and offers nothing.
    assert_eq!(rows(&home.sheet("dev:light.office_lamp").unwrap()), ["Text | Not responding"]);
    assert_eq!(home.sheet("dev:light.office_lamp").unwrap().subtitle.as_deref(), Some("Büro & Café, not responding"));
    // A group is followed by the lamps in it.
    assert_eq!(
        rows(&home.sheet("dev:light.living_room").unwrap()),
        [
            "Step | Brightness | 65% | ok toggle:light.living_room, left step:light.living_room:brightness:-10, right step:light.living_room:brightness:+10",
            "Step | Warmth |  | left set:light.living_room:kelvin:2700, right set:light.living_room:kelvin:5000",
            "Step | Colour | Red | left set:light.living_room:colour:FF00AA, right set:light.living_room:colour:FF8000",
            "Group | In this group",
            "Step | Ceiling Lights | 71% | ok toggle:light.ceiling_lights, left step:light.ceiling_lights:brightness:-10, right step:light.ceiling_lights:brightness:+10",
            "Step | Living Room Lamp | 60% | ok toggle:light.living_room_lamp, left step:light.living_room_lamp:brightness:-10, right step:light.living_room_lamp:brightness:+10",
        ]
    );
    // Warmth stays inside what the lamp can show, and stops at its ends.
    let narrow = one(r#"{"entity_id":"light.a","state":"on","attributes":{"supported_color_modes":["color_temp"],"brightness":255,"color_temp_kelvin":2700,"min_color_temp_kelvin":2700,"max_color_temp_kelvin":4000}}"#);
    assert_eq!(rows(&Home::build(vec![narrow], &Registry::default(), None, &Options::default(), now()).sheet("dev:light.a").unwrap())[1], "Step | Warmth | Warm | left set:light.a:kelvin:2700, right set:light.a:kelvin:4000");
    assert_eq!((hue([255, 0, 0]), hue([0, 255, 0]), hue([0, 0, 255]), hue([255, 255, 255]), hue([128, 128, 130])), (Some(0.0), Some(120.0), Some(240.0), None, None));
    // The other kinds, each with what it can do and no more.
    assert_eq!(
        rows(&home.sheet("dev:fan.living_room_fan").unwrap()),
        [
            "Step | Speed | Off | ok toggle:fan.living_room_fan, left step:fan.living_room_fan:speed:-1, right step:fan.living_room_fan:speed:+1",
            "Press | Oscillate | Off | ok set:fan.living_room_fan:oscillating:on",
            "Open | Mode |  | opens pick:fan.living_room_fan:preset",
        ]
    );
    assert_eq!(
        rows(&home.sheet("dev:media_player.living_room").unwrap()),
        [
            "Press | Pause | Playing | ok media:media_player.living_room:play_pause",
            "Step | Volume | 40% | ok media:media_player.living_room:mute, left step:media_player.living_room:volume:-5, right step:media_player.living_room:volume:+5",
            "Press | Next |  | ok media:media_player.living_room:next",
            "Press | Previous |  | ok media:media_player.living_room:previous",
            "Open | Source | dvd | opens pick:media_player.living_room:source",
            "Press | Turn off |  | ok media:media_player.living_room:off",
        ]
    );
    assert_eq!(
        rows(&home.sheet("dev:vacuum.robo").unwrap()),
        [
            "Press | Start | Docked | ok vacuum:vacuum.robo:start",
            "Press | Send home |  | ok vacuum:vacuum.robo:dock",
            "Press | Find it |  | ok vacuum:vacuum.robo:locate",
            "Step | Power | Medium | left set:vacuum.robo:fan:min, right set:vacuum.robo:fan:high",
        ]
    );
    // A speaker's sources are a list on a sheet of their own, however many there are.
    let sources: Vec<String> = (1..=10).map(|n| format!("\"HDMI {n}\"")).collect();
    let tv = one(&format!(r#"{{"entity_id":"media_player.tv","state":"on","attributes":{{"device_class":"tv","source_list":[{}],"source":"HDMI 2","friendly_name":"TV","supported_features":2441}}}}"#, sources.join(",")));
    let den = Home::build(vec![tv], &Registry::default(), None, &Options::default(), now());
    assert_eq!(rows(&den.sheet("dev:media_player.tv").unwrap()), ["Press | Play | On | ok media:media_player.tv:play_pause", "Open | Source | HDMI 2 | opens pick:media_player.tv:source", "Press | Turn off |  | ok media:media_player.tv:off"]);
    let list = den.sheet("pick:media_player.tv:source").unwrap();
    assert_eq!((list.title.as_str(), list.subtitle.as_deref(), list.rows.len()), ("Source", Some("TV"), 10));
    assert_eq!(rows(&list)[1], "Press | HDMI 2 |  | ok set:media_player.tv:source:HDMI 2");
    assert_eq!(list.rows.iter().filter(|r| r.on == Some(true)).count(), 1);
}

// Errors and search

#[test]
fn errors_say_the_cause_and_the_fix() {
    let odd_names = ["Kitchen Lights", "iPad dock", "3D printer", "客厅灯", "\"Quoted\"", &"A very long name that someone typed without ever stopping to think ".repeat(8)];
    let mut sentences: Vec<String> = [REFUSED, SIGNED_OUT, SIGN_IN, NO_COMPANION, BLOCKED, NOT_LET_IN, NOT_ALLOWED, TOO_LARGE, TOO_MANY, TOO_MANY_FOR_LABEL, NO_LABELS, LABELS_NEED_ADMIN, OUT_OF_DATE].iter().map(|s| s.to_string()).collect();
    sentences.push(still_starting("http://192.168.0.20:8123"));
    sentences.push(cannot_list("http://192.168.0.20:8123"));
    sentences.push(turned_away("http://192.168.0.20:8123"));
    for name in odd_names {
        sentences.extend([no_label(name), gone(name), not_responding(name), turned_down(name), could_not(name), still_working(name)]);
    }
    for sentence in &sentences {
        assert!(reads_as_sentence(sentence), "{sentence}");
        assert!(!sentence.contains('!') && !sentence.contains("Oops") && !sentence.contains(" - "), "{sentence}");
    }
    assert_eq!(not_responding("Bed Light"), "Home Assistant can't reach Bed Light. Check its power and connection, then try again.");
    assert_eq!(gone("Bed Light"), "Home Assistant no longer has Bed Light. If it was renamed there, its tile catches up in a few minutes.");
    assert_eq!(turned_down("Hvac"), "Home Assistant turned that down for Hvac. Check the device in Home Assistant.");
    assert_eq!(could_not("Front Door"), "Home Assistant couldn't get Front Door to do that. Check the device there, then try again.");
    assert_eq!(still_working("Slow fade"), "Home Assistant is still working on Slow fade. Look at its tile in a moment.");
    assert_eq!(no_label("TV"), "Home Assistant has no label called TV. Check the label in the plugin's settings.");
    assert_eq!(still_starting("http://192.168.0.20:8123"), "Home Assistant at 192.168.0.20:8123 is still starting. The tiles come back by themselves in a minute.");
    // With no token yet, the settings are where to add one.
    assert_eq!(Server::open(BASE, None).err().as_deref(), Some("Add the access token in the plugin's settings."));
    assert_eq!(Server::open(BASE, Some("  ")).err().as_deref(), Some("Add the access token in the plugin's settings."));
    // Off the TV nothing answers, which reads as a server that is away.
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    assert_eq!(server.states(0).err().as_deref(), Some("Home Assistant didn't answer at 192.168.0.20:8123. Check the server, then try again."));
    assert_eq!(server.explain(Failure::Slow), "Home Assistant didn't answer at 192.168.0.20:8123. Check the server, then try again.");
    assert_eq!((server.explain(Failure::Refused).as_str(), server.explain(Failure::Blocked).as_str()), (REFUSED, BLOCKED));
    assert_eq!(server.explain(Failure::Limit(host::BUDGET_SPENT.into())), host::BUDGET_SPENT);
    assert_eq!(server.wrong_status(404, "/api/states"), "The server at 192.168.0.20:8123 didn't answer like a Home Assistant server. Check the server address in the plugin's settings.");
    assert_eq!(server.wrong_status(502, "/api/states"), "Home Assistant at 192.168.0.20:8123 answered with error 502. Check the server, then try again.");
    // A press on a server that is away says so too, and never the token.
    let call = Call::new("light/turn_on", json!({"entity_id": "light.bed_light"}));
    assert_eq!(server.call(&call, Some("Bed Light"), false).err().as_deref(), Some("Home Assistant didn't answer at 192.168.0.20:8123. Check the server, then try again."));
    // What Home Assistant says of a refusal goes to the log in its own words, cut short.
    assert_eq!(said(r#"{"message":"Entity cover.kitchen_window does not support action cover.set_cover_position"}"#), "Entity cover.kitchen_window does not support action cover.set_cover_position");
    assert_eq!(said("400: Bad Request"), "400: Bad Request");
    assert_eq!(said(&"x".repeat(900)).len(), 200);
}

#[test]
fn a_call_that_takes_too_long_is_said_to_be_still_at_work() {
    let tv = tv();
    tv.answer(&format!("{BASE}/api/states/script.slow_fade"), r#"{"entity_id":"script.slow_fade","state":"off","attributes":{"friendly_name":"Slow fade"}}"#);
    tv.fail("POST", &format!("{BASE}/api/services/script/turn_on"), "192.168.0.20 took too long to answer");
    assert_eq!(press("script:script.slow_fade").err().as_deref(), Some("Home Assistant is still working on Slow fade. Look at its tile in a moment."));
    tv.fail("GET", &format!("{BASE}/api/states"), "192.168.0.20 took too long to answer");
    assert_eq!(Server::connect().unwrap().states(0).err().as_deref(), Some("Home Assistant didn't answer at 192.168.0.20:8123. Check the server, then try again."));
}

#[test]
fn a_list_that_fails_is_read_by_template() {
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    // Only Home Assistant's own failure is read around, not a proxy's or another server's.
    let answer = |status: u16, body: &str| HttpResponse { status, headers: Default::default(), body: body.into(), body_base64: None };
    assert!(in_trouble(&answer(500, "500 Internal Server Error\n\nServer got itself in trouble")));
    assert!(!in_trouble(&answer(500, "<html>500 Internal Server Error</html>")) && !in_trouble(&answer(502, IN_TROUBLE)) && !in_trouble(&answer(200, "[]")));
    // The template is asked for one page at a time, with the sheet's or the refresh's timeout.
    let request = server.states_request(400, SHEET_TIMEOUT_MS, false);
    assert_eq!((request.method.as_str(), request.url.as_str(), request.timeout_ms), ("POST", "http://192.168.0.20:8123/api/template", 8_000));
    let sent: Value = serde_json::from_str(request.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["template"], STATES_TEMPLATE);
    let asked = &sent["variables"];
    assert_eq!((asked["skip"].as_u64(), asked["take"].as_u64()), (Some(400), Some(200)));
    // It is told the attributes the plugin keeps, the kinds it reads whole and the sensors by class.
    let kept = serde_json::to_value(Attributes { friendly_name: Some("Bed".into()), brightness: Some(180.0), temperature_unit: Some("°C".into()), ..Default::default() }).unwrap();
    assert!(kept.as_object().unwrap().keys().all(|key| asked["keys"].as_array().unwrap().contains(&json!(key))));
    assert_eq!((&asked["dom"], &asked["sensors"]), (&json!(WHOLE_KINDS), &json!([])));
    assert_eq!(asked["binary"], json!(["smoke", "gas", "carbon_monoxide", "door", "window", "garage_door", "opening", "moisture"]));
    // The sensors are asked for apart, with a pattern that fits no other thing.
    let sensors: Value = serde_json::from_str(server.states_request(0, 0, true).body.as_deref().unwrap()).unwrap();
    assert_eq!(sensors["variables"], json!({"dom": "^$", "sensors": ["battery", "temperature", "humidity"], "binary": [], "picks": [], "keys": asked["keys"], "skip": 0, "take": 200}));
    // The conversation agents come too, which no row shows.
    let kinds: Vec<&str> = WHOLE_KINDS.trim_start_matches('(').trim_end_matches(")[.]").split('|').collect();
    assert!(kinds.iter().filter(|kind| **kind != "conversation").all(|kind| Domain::of(&format!("{kind}.x")).is_some_and(|domain| !matches!(domain, Domain::Sensor | Domain::BinarySensor))), "{kinds:?}");
    assert!(kinds.contains(&"conversation"));
    assert!(states().iter().all(|e| matches!(e.domain(), Domain::Sensor | Domain::BinarySensor) || kinds.contains(&e.id.split_once('.').unwrap().0)));
    // A page reads as the list does, and says how many states it held so a full one is followed by another.
    let page = r#"[{"entity_id":"light.ceiling_lights","state":"on","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T15:00:00+00:00","attributes":{"min_color_temp_kelvin":2000,"max_color_temp_kelvin":6535,"supported_color_modes":["color_temp","hs"],"brightness":180,"color_temp_kelvin":2631,"rgb_color":[255,164,82],"friendly_name":"Ceiling Lights","supported_features":0}},{"entity_id":"light.ghost_lamp","state":"unavailable","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{"restored":true,"friendly_name":"Ghost Lamp"}}]"#;
    let mut found = Found::default();
    assert_eq!(found.take(page), Ok(2));
    assert_eq!(found.entities, [states().into_iter().find(|e| e.id == "light.ceiling_lights").unwrap()]);
    assert!(found.take(r#"{"message":"Error rendering template"}"#).is_err());
    // The list is left alone for an hour after it failed for this server and sign-in.
    let failed = format!("{} {}", now(), server.mark());
    assert!(server.noted(Some(&failed), now()) && server.noted(Some(&failed), now() + 59 * 60_000));
    assert!(!server.noted(Some(&failed), now() + 60 * 60_000) && !server.noted(Some(&failed), now() - 1));
    let other = Server::open(BASE, Some("another.long.lived")).unwrap();
    assert!(!other.noted(Some(&failed), now()) && !server.noted(None, now()) && !server.noted(Some("not a mark"), now()));
    assert_eq!(cannot_list(BASE), "Home Assistant at 192.168.0.20:8123 can't list its devices while one of them reports something it can't send. Find that device in Home Assistant's log, or connect as an administrator to read around it.");
}

/// What Home Assistant answers a template whose answer came out longer than it allows.
fn too_long_answer() -> HttpResponse {
    HttpResponse { status: 400, body: r#"{"message":"Error rendering template: Template output exceeded maximum size of 262144 characters"}"#.into(), ..Default::default() }
}

/// The variables each request to the template address was sent with.
fn asked_of_the_template(tv: &sdk::testing::Host) -> Vec<Value> {
    let sent = tv.requests().into_iter().filter(|r| r.url.ends_with("/api/template"));
    sent.map(|r| serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["variables"].clone()).collect()
}

#[test]
fn rooms_too_many_to_list_are_asked_for_without_the_sensors_nobody_reads() {
    let template = format!("{BASE}/api/template");
    let norooms = |items: &[Item]| items.iter().find(|i| i.id == "norooms").map(|i| (i.title.clone(), i.subtitle.clone().unwrap_or_default()));
    // The second asking names the sensors by class, and its answer is the home's rooms.
    let tv = tv();
    tv.answer(&format!("{BASE}/api/states"), HOME).answer(&format!("{BASE}/api/config"), CONFIG);
    tv.answer_with("POST", &template, too_long_answer()).answer_with("POST", &template, ok(ROOMS_ANSWER));
    let items = refresh_at(now());
    assert!(norooms(&items).is_none() && items.iter().any(|i| i.id == "room:kitchen"));
    let asked = asked_of_the_template(&tv);
    assert_eq!(asked.len(), 2);
    assert_eq!((&asked[0]["dom"], &asked[0]["sensors"]), (&json!(KINDS), &Value::Null));
    assert_eq!(asked[1], json!({"dom": KINDS_BUT_SENSORS, "label": "", "sensors": ["battery", "temperature", "humidity"], "binary": ["smoke", "gas", "carbon_monoxide", "door", "window", "garage_door", "opening", "moisture"]}));
    assert_eq!(KINDS_BUT_SENSORS, KINDS.replace("|binary_sensor|sensor", ""));
    drop(tv);
    // Still too many, the home is shown without rooms, and the tile says why.
    let tv = self::tv();
    tv.answer(&format!("{BASE}/api/states"), HOME).answer(&format!("{BASE}/api/config"), CONFIG).answer_with("POST", &template, too_long_answer());
    let items = refresh_at(now());
    assert_eq!(norooms(&items), Some(("No rooms shown".into(), "Too many devices".into())));
    assert_eq!((asked_of_the_template(&tv).len(), Registry::load().unwrap().mode), (2, Mode::TooMany));
    assert!(tv.logs().iter().any(|line| line.contains("No rooms, which hold more than Home Assistant lists in one answer")), "{:?}", tv.logs());
    // A label cannot be kept to without them, which is said and not passed over.
    drop(tv);
    let tv = self::tv();
    tv.set("label", "tv");
    tv.answer(&format!("{BASE}/api/states"), HOME).answer(&format!("{BASE}/api/config"), CONFIG).answer_with("POST", &template, too_long_answer());
    assert_eq!(<HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err().as_deref(), Some(TOO_MANY_FOR_LABEL));
    drop(tv);
    // A Home Assistant too old for the template is asked the plain one.
    let tv = self::tv();
    tv.answer(&format!("{BASE}/api/states"), HOME).answer(&format!("{BASE}/api/config"), CONFIG);
    let old = HttpResponse { status: 400, body: r#"{"message":"Error rendering template: UndefinedError: 'area_devices' is undefined"}"#.into(), ..Default::default() };
    tv.answer_with("POST", &template, old).answer_with("POST", &template, ok(r#"{"areas":[{"id":"kitchen","name":"Kitchen","e":["light.kitchen_lights"]}]}"#));
    let items = refresh_at(now());
    assert!(items.iter().any(|i| i.id == "room:kitchen"));
    let asked: Vec<String> = tv.requests().into_iter().filter(|r| r.url == template).map(|r| serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["template"].as_str().unwrap().to_string()).collect();
    assert_eq!(asked, [TEMPLATE, PLAIN_TEMPLATE]);
}

#[test]
fn a_list_too_large_to_read_whole_is_read_in_parts() {
    let page = |n: usize| ok(&format!("[{}]", (0..n).map(|i| format!(r#"{{"entity_id":"light.l{i}","state":"on","attributes":{{}}}}"#)).collect::<Vec<_>>().join(",")));
    let states = format!("{BASE}/api/states");
    let template = format!("{BASE}/api/template");
    // An administrator's sign-in reads the states a page at a time, and leaves the list alone for a while.
    let tv = tv();
    tv.fail("GET", &states, host::TOO_LARGE);
    let battery = r#"[{"entity_id":"sensor.b","state":"50","attributes":{"device_class":"battery"}}]"#;
    tv.answer_with("POST", &template, page(200)).answer_with("POST", &template, page(3)).answer_with("POST", &template, ok(battery));
    let server = Server::connect().unwrap();
    assert_eq!(server.states(0).map(|found| (found.entities.len(), found.lean)), Ok((201, false)));
    assert!(server.noted(tv.kept(LIST_FAILS_KEY).and_then(|kept| String::from_utf8(kept).ok()).as_deref(), now()));
    // Everything but the sensors first, then the sensors.
    assert_eq!(asked_of_the_template(&tv).iter().map(|asked| (asked["skip"].as_u64(), asked["dom"] == "^$")).collect::<Vec<_>>(), [(Some(0), false), (Some(200), false), (Some(0), true)]);
    drop(tv);
    // A sign-in that has been refused the template is not sent there for a list that failed
    // a while ago, which would be refused once more. It asks for the list.
    let tv = self::tv();
    let noted = format!("{} {}", now(), server.mark());
    tv.keep(LIST_FAILS_KEY, &noted).keep(NO_ADMIN_KEY, &noted).answer(&states, HOME);
    assert_eq!(server.states(0).map(|found| found.entities.len()), Ok(self::states().len()));
    assert_eq!(tv.requests().iter().map(|r| r.method.as_str()).collect::<Vec<_>>(), ["GET"]);
    drop(tv);
    // Any other sign-in is told what would let the plugin read it, once and without asking again.
    let tv = self::tv();
    tv.fail("GET", &states, host::TOO_LARGE);
    tv.answer_with("POST", &template, HttpResponse { status: 401, body: "401: Unauthorized".into(), ..Default::default() });
    let said = "Home Assistant's list of devices is larger than the 8 MB a plugin may read at once. Connect as an administrator and this plugin reads it in parts.";
    assert_eq!(<HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err().as_deref(), Some(said));
    assert_eq!(<HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err().as_deref(), Some(said));
    assert_eq!((asked_of_the_template(&tv).len(), tv.kept(REFUSED_KEY)), (1, None));
}

#[test]
fn a_home_with_too_many_things_loses_its_sensors_before_anything_else() {
    let light = |n: usize| format!(r#"{{"entity_id":"light.l{n}","state":"on","attributes":{{}}}}"#);
    let battery = |n: usize| format!(r#"{{"entity_id":"sensor.b{n}","state":"50","attributes":{{"device_class":"battery"}}}}"#);
    let door = r#"{"entity_id":"binary_sensor.door","state":"off","attributes":{"device_class":"door"}}"#.to_string();
    let list = |things: Vec<String>| format!("[{}]", things.join(","));
    let count = |found: &Found, domain: Domain| found.entities.iter().filter(|e| e.domain() == domain).count();
    // Up to the most it holds, everything is kept.
    let mut found = Found::default();
    found.take(&list((0..THINGS_MOST - 500).map(light).chain((0..500).map(battery)).collect())).unwrap();
    assert_eq!((found.entities.len(), found.lean, found.over), (THINGS_MOST, false, false));
    // One more, and the sensors go to make room for the rest, wherever they come in the list.
    let mut found = Found::default();
    found.take(&list((0..300).map(battery).chain((0..THINGS_MOST - 500).map(light)).chain((300..500).map(battery)).chain([door.clone()]).chain((0..9).map(battery)).collect())).unwrap();
    assert_eq!((count(&found, Domain::Light), count(&found, Domain::Sensor), count(&found, Domain::BinarySensor), found.lean, found.over), (THINGS_MOST - 500, 0, 1, true, false));
    // More than that without the sensors is more than it holds at all.
    let mut found = Found::default();
    found.take(&list((0..THINGS_MOST + 1).map(light).chain((0..10).map(battery)).collect())).unwrap();
    assert_eq!((found.entities.len(), found.lean, found.over), (THINGS_MOST, true, true));
    // The home says that its batteries are not shown, since no tile for them would read as all well.
    let tv = tv();
    serve(&tv, &list((0..THINGS_MOST - 2).map(light).chain((0..3).map(battery)).collect()));
    tv.answer(&format!("{BASE}/api/states"), &list((0..THINGS_MOST - 3).map(light).chain((0..3).map(battery)).collect()));
    let items = refresh_at(now());
    assert_eq!(lines(&row(&items, AROUND).iter().map(|i| (*i).clone()).collect::<Vec<_>>())[0], ("nosensors", "Batteries not shown", "Too many devices"));
    assert!(!refresh_at(now() + 30_000).iter().any(|i| i.id == "nosensors"));
    drop(tv);
    let tv = self::tv();
    tv.answer(&format!("{BASE}/api/states"), &list((0..THINGS_MOST + 1).map(light).collect()));
    let said = "Home Assistant has more lights, switches and other devices than this plugin can hold, so it can't show a home that large yet.";
    assert_eq!(<HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err().as_deref(), Some(said));
    drop(tv);
    // Read by template, everything but the sensors comes first, so one reading tells a home
    // that is too large with its sensors from one that is too large without them.
    let template = format!("{BASE}/api/template");
    let page = |kind: &dyn Fn(usize) -> String, from: usize, count: usize| ok(&list((from..from + count).map(kind).collect()));
    let read = |answers: Vec<HttpResponse>| {
        let tv = self::tv();
        tv.fail("GET", &format!("{BASE}/api/states"), host::TOO_LARGE);
        for answer in answers {
            tv.answer_with("POST", &template, answer);
        }
        tv
    };
    let rest = |things: usize| (0..=things / PAGE).map(|n| page(&light, n * PAGE, PAGE.min(things - n * PAGE))).collect::<Vec<_>>();
    // Exactly the most it holds is not too many, and with no sensor nothing is left out.
    let tv = read(rest(THINGS_MOST).into_iter().chain([ok("[]")]).collect());
    let server = Server::connect().unwrap();
    assert_eq!(server.states(0).map(|found| (found.entities.len(), found.lean)), Ok((THINGS_MOST, false)));
    assert_eq!(asked_of_the_template(&tv).len(), PAGES + 2);
    drop(tv);
    // One sensor more is one thing too many, and the sensors go.
    let tv = read(rest(THINGS_MOST).into_iter().chain([page(&battery, 0, 1)]).collect());
    assert_eq!(server.states(0).map(|found| (found.entities.len(), found.lean)), Ok((THINGS_MOST, true)));
    assert!(tv.kept(LEAN_KEY).is_some() && tv.logs().iter().any(|line| line.contains("its sensors are left out")));
    drop(tv);
    // One more of anything else is more than it holds.
    let tv = read(rest(THINGS_MOST + 1));
    assert_eq!(server.states(0).err().as_deref(), Some(said));
    drop(tv);
    // With room for some sensors and not for all, none is kept, and they are not asked for
    // again for a while.
    let mut answers = rest(THINGS_MOST - 50);
    answers.push(page(&battery, 0, PAGE));
    answers.extend(rest(THINGS_MOST - 50));
    answers.push(ok("[]"));
    let tv = read(answers);
    let found = server.states(0).unwrap();
    assert_eq!((count(&found, Domain::Light), count(&found, Domain::Sensor), found.lean), (THINGS_MOST - 50, 0, true));
    assert_eq!(asked_of_the_template(&tv).len(), PAGES + 1);
    let found = server.states(0).unwrap();
    assert_eq!((found.entities.len(), found.lean), (THINGS_MOST - 50, true));
    let asked = asked_of_the_template(&tv);
    assert_eq!((asked.len(), asked.iter().filter(|asked| asked["dom"] == "^$").count()), (2 * PAGES + 1, 1));
    // After that while they are asked for once more.
    tv.at(now() + LIST_FAILS_LAST_MS);
    tv.fail("GET", &format!("{BASE}/api/states"), host::TOO_LARGE);
    assert_eq!(server.states(0).map(|found| found.lean), Ok(false));
    assert_eq!(asked_of_the_template(&tv).last().map(|asked| asked["dom"] == "^$"), Some(true));
    drop(tv);
    // More than it holds without any sensor is said, within the requests one refresh may make.
    let tv = read(vec![page(&light, 0, PAGE)]);
    assert_eq!(server.states(0).err().as_deref(), Some(said));
    assert_eq!(asked_of_the_template(&tv).len(), PAGES + 1);
    assert!(PAGES + 2 + 6 <= 64);
}

#[test]
fn a_refused_token_is_not_tried_again() {
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    let refused = format!("{} {}", now(), server.mark());
    // The same server and token are turned away, before any request is made.
    assert!(server.refused(Some(&refused), now()) && server.refused(Some(&refused), now() + 86_400_000));
    assert!(Server::open("192.168.0.20:8123/", Some(&format!("Bearer {TOKEN}\n"))).unwrap().refused(Some(&refused), now()));
    let tv = tv();
    tv.keep(REFUSED_KEY, &refused);
    assert_eq!(Server::connect().err().as_deref(), Some("Home Assistant didn't accept the access token. Check it in the plugin's settings, or make a new one."));
    assert!(tv.requests().is_empty());
    // A new token, or the same one for another server, is given its chance.
    tv.set("token", "a.new.token");
    assert!(Server::connect().is_ok());
    tv.set("token", TOKEN).set("server", "http://192.168.0.21:8123");
    assert!(Server::connect().is_ok());
    drop(tv);
    assert!(!server.refused(Some(""), now()) && !server.refused(None, now()));
    // The address is cut to the server, and the token to itself.
    assert_eq!(origin("http://192.168.0.20:8123/lovelace/0?edit=1"), "http://192.168.0.20:8123");
    assert_eq!(origin("https://ha.example.org"), "https://ha.example.org");
    assert_eq!(origin("http://[fd00::5]:8123/"), "http://[fd00::5]:8123");
    assert_eq!((tidy_token(" Bearer abc.def \n"), tidy_token("bearer abc"), tidy_token("abc.\ndef"), tidy_token("bearer")), ("abc.def".into(), "abc".into(), "abc.def".into(), "bearer".into()));
    assert_eq!(server.auth.header(), format!("Bearer {TOKEN}"));
    // A token that reads but may not control is noted the same way, under a key of its own,
    // so its reads go on and its presses are turned away here.
    assert_ne!((NOT_ALLOWED, NO_CALLS_KEY), (REFUSED, REFUSED_KEY));
}

#[test]
fn a_refusal_is_remembered_for_a_month_and_until_a_setting_changes() {
    const DAY: i64 = 86_400_000;
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    let noted = format!("{} {}", now(), server.mark());
    assert!(server.refused(Some(&noted), now() + 29 * DAY) && !server.refused(Some(&noted), now() + 30 * DAY));
    // A TV whose clock has gone back does not take that for the month having passed.
    assert!(server.refused(Some(&noted), now() - 400 * DAY));
    // A note an older version left has no date, and is asked about once more.
    assert!(!server.refused(Some(&server.mark()), now()));

    // An account that is not an administrator's is refused the rooms once.
    let template = format!("{BASE}/api/template");
    let tv = tv();
    tv.answer(&format!("{BASE}/api/states"), HOME).answer(&format!("{BASE}/api/config"), CONFIG);
    let unauthorized = HttpResponse { status: 401, body: "401: Unauthorized".into(), ..Default::default() };
    tv.answer_with("POST", &template, unauthorized.clone()).answer_with("POST", &template, unauthorized.clone()).answer_with("POST", &template, ok(ROOMS_ANSWER));
    let norooms = |items: &[Item]| items.iter().find(|i| i.id == "norooms").and_then(|i| i.subtitle.clone());
    let asked = || tv.requests().iter().filter(|r| r.url == template).count();
    let refresh = |at: i64| {
        tv.at(at);
        <HomeAssistant as sdk::Plugin>::refresh(&RefreshContext { now_ms: at, ..Default::default() }).unwrap()
    };
    assert_eq!((norooms(&refresh(now())).as_deref(), asked()), (Some("Needs an admin token"), 1));
    assert_eq!(tv.kept(NO_ADMIN_KEY), Some(noted.clone().into_bytes()));
    // It is not asked again that day or that week, however often the home is read.
    assert_eq!((norooms(&refresh(now() + 6 * 60_000)).as_deref(), asked()), (Some("Needs an admin token"), 1));
    assert_eq!((norooms(&refresh(now() + 7 * DAY)).as_deref(), asked()), (Some("Needs an admin token"), 1));
    // After a month it is asked once more, and the answer is remembered for another.
    assert_eq!((norooms(&refresh(now() + 30 * DAY)).as_deref(), asked()), (Some("Needs an admin token"), 2));
    assert_eq!((norooms(&refresh(now() + 45 * DAY)).as_deref(), asked()), (Some("Needs an admin token"), 2));
    // A changed setting asks at once, which is how an account made an administrator gets its rooms.
    tv.set("scripts", "true");
    let items = refresh(now() + 45 * DAY + 60_000);
    assert_eq!((norooms(&items), asked(), tv.kept(NO_ADMIN_KEY)), (None, 3, None));
    assert!(items.iter().any(|i| i.id == "room:kitchen"));
    drop(tv);

    // A token Home Assistant refused outright is tried again on the same terms.
    let tv = self::tv();
    let states = format!("{BASE}/api/states");
    tv.answer_with("GET", &states, unauthorized.clone());
    let refresh = |at: i64| {
        tv.at(at);
        <HomeAssistant as sdk::Plugin>::refresh(&RefreshContext { now_ms: at, ..Default::default() }).err()
    };
    let asked = || tv.requests().len();
    assert_eq!((refresh(now()).as_deref(), asked()), (Some(REFUSED), 1));
    assert_eq!((refresh(now() + 29 * DAY).as_deref(), asked()), (Some(REFUSED), 1));
    assert_eq!((refresh(now() + 30 * DAY).as_deref(), asked()), (Some(REFUSED), 2));
    tv.set("label", "tv");
    assert_eq!((refresh(now() + 31 * DAY).as_deref(), asked()), (Some(REFUSED), 3));
    assert_eq!((refresh(now() + 32 * DAY).as_deref(), asked()), (Some(REFUSED), 3));
    // So is the same token, cleared and pasted back.
    tv.set("token", "").callback("http://192.168.0.30:8787/signin/tv.lounge.homeassistant");
    assert!(refresh(now() + 32 * DAY + 1000).is_some_and(|ask| ask != REFUSED));
    tv.set("token", TOKEN);
    assert_eq!((refresh(now() + 32 * DAY + 2000).as_deref(), asked()), (Some(REFUSED), 4));
    drop(tv);

    // So is one that may read the home and not control it.
    let tv = self::tv();
    tv.answer(&format!("{BASE}/api/states/light.kitchen_lights"), r#"{"entity_id":"light.kitchen_lights","state":"off","attributes":{}}"#);
    tv.answer_with("POST", &format!("{BASE}/api/services/light/turn_on"), unauthorized);
    let calls = || tv.requests().iter().filter(|r| r.method == "POST").count();
    assert_eq!((press("toggle:light.kitchen_lights").err().as_deref(), calls()), (Some(NOT_ALLOWED), 1));
    assert_eq!((press("toggle:light.kitchen_lights").err().as_deref(), calls()), (Some(NOT_ALLOWED), 1));
    tv.at(now() + 30 * DAY);
    assert_eq!((press("toggle:light.kitchen_lights").err().as_deref(), calls()), (Some(NOT_ALLOWED), 2));
    // A changed setting has it asked again too.
    Options::read().ask_again_when_changed();
    assert_eq!((press("toggle:light.kitchen_lights").err().as_deref(), calls()), (Some(NOT_ALLOWED), 2));
    tv.set("label", "tv");
    Options::read().ask_again_when_changed();
    assert_eq!((tv.kept(NO_CALLS_KEY), press("toggle:light.kitchen_lights").err().as_deref(), calls()), (None, Some(NOT_ALLOWED), 3));
}

#[test]
fn a_403_is_a_ban_only_when_home_assistant_words_it_as_one() {
    let refused = |body: &str| HttpResponse { status: 403, body: body.into(), ..Default::default() };
    let away = "Home Assistant at 192.168.0.20:8123 turned this TV away with error 403. If a proxy or a firewall stands in front of it, check that it lets this TV through.";
    assert!(reads_as_sentence(away) && reads_as_sentence(NOT_LET_IN));
    // Home Assistant's own answer to an address it has banned.
    let tv = tv();
    tv.answer_with("GET", &format!("{BASE}/api/states"), refused("403: Forbidden"));
    assert_eq!(<HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err().as_deref(), Some(BLOCKED));
    drop(tv);
    // A proxy in front of it has words of its own, and the list of banned addresses is no help.
    for body in ["<html><head><title>403 Forbidden</title></head><body>nginx</body></html>", "", "error code: 1020", r#"{"message":"Forbidden"}"#] {
        let tv = self::tv();
        tv.answer_with("GET", &format!("{BASE}/api/states"), refused(body));
        assert_eq!(<HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err().as_deref(), Some(away), "{body}");
        assert!(tv.kept(REFUSED_KEY).is_none());
    }
    // A press and a question are told the same.
    let tv = self::tv();
    tv.answer_with("GET", &format!("{BASE}/api/states/light.kitchen_lights"), refused("Access denied"));
    assert_eq!(press("toggle:light.kitchen_lights").err().as_deref(), Some(away));
    drop(tv);

    // A sign-in made on a phone is renewed at another address, which refuses a user and not this TV.
    let renewing = |answer: HttpResponse| {
        let tv = sdk::testing::Host::of::<HomeAssistant>();
        tv.set("server", BASE).at(now());
        tv.keep(SESSION_KEY, serde_json::to_vec(&Session { base: BASE.into(), client: "http://192.168.0.30:8787/".into(), access: "old".into(), expires_ms: 0, refresh: "kept".into() }).unwrap());
        tv.answer_with("POST", &format!("{BASE}/auth/token"), answer);
        let said = Server::connect().err();
        // The sign-in is kept, since the user may be let in again.
        assert!(tv.kept(SESSION_KEY).is_some());
        said
    };
    assert_eq!(renewing(refused(r#"{"error":"access_denied","error_description":"User is not active"}"#)).as_deref(), Some(NOT_LET_IN_NO_COMPANION));
    assert_eq!(renewing(refused(r#"{"error": "access_denied", "error_description": "User cannot authenticate remotely"}"#)).as_deref(), Some(NOT_LET_IN_NO_COMPANION));
    assert_eq!(renewing(refused("403: Forbidden")).as_deref(), Some(BLOCKED));
    assert_eq!(renewing(refused("<html>403 Forbidden</html>")).as_deref(), Some(away));
}

#[test]
fn a_user_switched_off_is_asked_about_once_and_then_seldom() {
    const HOUR: i64 = 60 * 60_000;
    let landing = "http://192.168.0.30:8787/signin/tv.lounge.homeassistant";
    let token = format!("{BASE}/auth/token");
    let session = Session { base: BASE.into(), client: "http://192.168.0.30:8787/".into(), access: "old".into(), expires_ms: 0, refresh: "kept".into() };
    let denied = HttpResponse { status: 403, body: r#"{"error":"access_denied","error_description":"User is not active"}"#.into(), ..Default::default() };
    let given = |access: &str| ok(&format!(r#"{{"access_token":"{access}","expires_in":1800,"token_type":"Bearer","refresh_token":"another"}}"#));
    let signed_in = |answers: Vec<HttpResponse>| {
        let tv = sdk::testing::Host::of::<HomeAssistant>();
        tv.set("server", BASE).callback(landing).at(now());
        tv.keep(SESSION_KEY, serde_json::to_vec(&session).unwrap());
        for answer in answers {
            tv.answer_with("POST", &token, answer);
        }
        tv
    };
    let refresh = |tv: &sdk::testing::Host, at: i64| {
        tv.at(at);
        <HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err()
    };
    let said = "Home Assistant doesn't let this TV's user sign in. Check there, under Settings, People, that the user is active and may sign in from this TV's network, then sign in again on your phone.";
    assert!(NOT_LET_IN == said && reads_as_sentence(said));

    // Every asking counts towards a ban, so refreshes, sheets and presses ask once between them.
    let tv = signed_in(vec![denied.clone(), denied.clone(), denied.clone(), given("new")]);
    let asked = || tv.requests().len();
    for n in 0..10 {
        assert_eq!(refresh(&tv, now() + n * 30_000).as_deref(), Some(said));
    }
    assert_eq!(<HomeAssistant as sdk::Plugin>::sheet("room:").err().as_deref(), Some(said));
    assert_eq!(press("toggle:light.kitchen_lights").err().as_deref(), Some(said));
    assert_eq!(asked(), 1);
    // The sign-in is kept and offered again on the phone, which sends Home Assistant nothing.
    let offered: Started = serde_json::from_slice(&tv.kept(SIGN_IN_KEY).unwrap()).unwrap();
    assert!(tv.kept(SESSION_KEY).is_some() && offered.link().starts_with(&format!("{BASE}/auth/authorize?")));
    // After an hour it is asked once more, for a user switched off by mistake and back on.
    assert_eq!((refresh(&tv, now() + HOUR - 1).as_deref(), asked()), (Some(said), 1));
    assert_eq!((refresh(&tv, now() + HOUR).as_deref(), asked()), (Some(said), 2));
    // Refused again, it is left for as long as any other refusal, whichever way the clock goes.
    assert_eq!((refresh(&tv, now() + 3 * HOUR).as_deref(), asked()), (Some(said), 2));
    assert_eq!((refresh(&tv, now() + 29 * 24 * HOUR).as_deref(), asked()), (Some(said), 2));
    assert_eq!((refresh(&tv, now() - 400 * 24 * HOUR).as_deref(), asked()), (Some(said), 2));
    assert_eq!((refresh(&tv, now() + 31 * 24 * HOUR).as_deref(), asked()), (Some(said), 3));
    // A changed setting asks at once.
    tv.set("scripts", "true").at(now() + 31 * 24 * HOUR + 60_000);
    Options::read().ask_again_when_changed();
    assert_eq!((tv.kept(DENIED_KEY), Server::connect().map(|server| server.auth.header()), asked()), (None, Ok("Bearer new".into()), 4));
    drop(tv);

    // A user let in again at the hour leaves nothing noted.
    let tv = signed_in(vec![denied.clone(), given("new")]);
    assert_eq!(refresh(&tv, now()).as_deref(), Some(said));
    assert!(tv.kept(DENIED_KEY).is_some());
    tv.at(now() + HOUR);
    assert_eq!((Server::connect().map(|server| server.auth.header()), tv.kept(DENIED_KEY)), (Ok("Bearer new".into()), None));
    drop(tv);

    // Signing in on the phone, as that user put right or as another, is taken at once.
    let tv = signed_in(vec![denied.clone(), given("fresh")]);
    assert_eq!((refresh(&tv, now()).as_deref(), tv.requests().len()), (Some(said), 1));
    let offered: Started = serde_json::from_slice(&tv.kept(SIGN_IN_KEY).unwrap()).unwrap();
    tv.keep(sdk::CALLBACK_KEY, format!("code=abc&state={}", offered.state)).at(now() + 60_000);
    assert_eq!(Server::connect().map(|server| server.auth.header()), Ok("Bearer fresh".into()));
    let sent = tv.requests().last().and_then(|request| request.body.clone()).unwrap_or_default();
    assert!(sent.contains("grant_type=authorization_code") && sent.contains("code=abc"), "{sent}");
    let kept: Session = serde_json::from_slice(&tv.kept(SESSION_KEY).unwrap()).unwrap();
    assert_eq!((kept.refresh.as_str(), tv.kept(DENIED_KEY), tv.kept(SIGN_IN_KEY)), ("another", None, None));
    drop(tv);

    // A note of another sign-in says nothing of this one.
    let tv = signed_in(vec![given("new")]);
    tv.keep(DENIED_KEY, format!("{} {} 2", now(), "0123456789abcdef"));
    assert_eq!((Server::connect().map(|server| server.auth.header()), tv.requests().len()), (Ok("Bearer new".into()), 1));
    drop(tv);

    // A user who is not let in at the sign-in itself is told so, and offered it again.
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).callback(landing).at(now());
    assert_eq!(refresh(&tv, now()).as_deref(), Some(SIGN_IN));
    let offered: Started = serde_json::from_slice(&tv.kept(SIGN_IN_KEY).unwrap()).unwrap();
    tv.keep(sdk::CALLBACK_KEY, format!("code=abc&state={}", offered.state)).answer_with("POST", &token, denied.clone()).answer_with("POST", &token, given("fresh"));
    assert_eq!((refresh(&tv, now() + 1000).as_deref(), tv.requests().len()), (Some(said), 1));
    // The offer goes on saying why, at no cost of a request, until a sign-in is taken.
    assert_eq!((refresh(&tv, now() + 2000).as_deref(), tv.requests().len(), tv.kept(SESSION_KEY)), (Some(said), 1, None));
    let offered: Started = serde_json::from_slice(&tv.kept(SIGN_IN_KEY).unwrap()).unwrap();
    tv.keep(sdk::CALLBACK_KEY, format!("code=def&state={}", offered.state));
    assert_eq!((Server::connect().map(|server| server.auth.header()), tv.kept(SIGN_IN_KEY)), (Ok("Bearer fresh".into()), None));
    drop(tv);

    // With the phone companion off there is no sign-in to offer, so the sentence says to turn
    // it on as well.
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).at(now());
    tv.keep(SESSION_KEY, serde_json::to_vec(&Session { expires_ms: now() - 1000, ..session.clone() }).unwrap()).answer_with("POST", &token, denied);
    let alone = "Home Assistant doesn't let this TV's user sign in. Check the user there, under Settings, People, then turn on Phone companion in Lounge's settings and sign in again on your phone.";
    assert_eq!((refresh(&tv, now()).as_deref(), tv.kept(SIGN_IN_KEY)), (Some(alone), None));
    assert!(NOT_LET_IN_NO_COMPANION == alone && reads_as_sentence(alone));
    // The token it had is not sent again, though the clock may go back.
    let kept: Session = serde_json::from_slice(&tv.kept(SESSION_KEY).unwrap()).unwrap();
    assert_eq!((kept.expires_ms, refresh(&tv, now() - 86_400_000).as_deref(), tv.requests().len()), (0, Some(alone), 1));
}

#[test]
fn a_refusal_dated_by_a_clock_that_ran_ahead_is_dated_again() {
    const DAY: i64 = 86_400_000;
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    let ahead = format!("{} {}", now() + 365 * DAY, server.mark());
    let dated = |tv: &sdk::testing::Host| String::from_utf8(tv.kept(NO_ADMIN_KEY).unwrap()).unwrap();
    // With nothing read from Home Assistant yet there is no telling which clock was wrong.
    let tv = tv();
    tv.keep(NO_ADMIN_KEY, &ahead);
    assert!(server.barred(NO_ADMIN_KEY) && dated(&tv) == ahead);
    // Home Assistant's own dates lie behind this TV's clock, so the note is from a clock that
    // ran ahead, and its month starts over.
    Before::note().renew(states(), now());
    assert!(server.barred(NO_ADMIN_KEY));
    assert_eq!(dated(&tv), format!("{} {}", now(), server.mark()));
    tv.at(now() + 29 * DAY);
    assert!(server.barred(NO_ADMIN_KEY));
    tv.at(now() + 30 * DAY);
    assert!(!server.barred(NO_ADMIN_KEY));
    // A clock behind the latest of Home Assistant's dates is behind, though some are older.
    let latest = sdk::epoch_ms(2026, 11, 20, 15, 50, 30, 0) + 123;
    assert_eq!(Snap::stored().latest_ms(), Some(latest));
    tv.keep(NO_ADMIN_KEY, &ahead).at(latest - 60_000);
    assert!(server.barred(NO_ADMIN_KEY) && dated(&tv) == ahead);
    // A TV that has just started, with its clock behind what Home Assistant last dated, leaves
    // the note as it is, since dating it then would end it once the clock is set.
    tv.keep(NO_ADMIN_KEY, format!("{} {}", now(), server.mark())).at(now() - 10 * 365 * DAY);
    assert!(server.barred(NO_ADMIN_KEY));
    assert_eq!(dated(&tv), format!("{} {}", now(), server.mark()));
    drop(tv);
    // The note of a user who was not let in goes by the same rule.
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).at(now());
    let session = Session { base: BASE.into(), client: "http://192.168.0.30:8787/".into(), access: "old".into(), expires_ms: 0, refresh: "kept".into() };
    tv.keep(SESSION_KEY, serde_json::to_vec(&session).unwrap()).keep(DENIED_KEY, format!("{} {} 2", now() + 365 * DAY, session.name()));
    Before::note().renew(states(), now());
    assert_eq!((Server::connect().err().as_deref(), tv.requests().len()), (Some(NOT_LET_IN_NO_COMPANION), 0));
    assert_eq!(tv.kept(DENIED_KEY), Some(format!("{} {} 2", now(), session.name()).into_bytes()));
}

#[test]
fn search_finds_rooms_scenes_and_devices_by_name() {
    let home = home_in(Some("kitchen"));
    let found = |query: &str| home.search(query, 12, true);
    // The room first, then the scene, then what is in the room, each as its tile would be.
    assert_eq!(
        lines(&found("liv")),
        [
            ("room:living_room", "Living Room", "2 lights on, 19.5°"),
            ("e:scene.living_room_relax", "Living Room Relax", "Living Room"),
            ("e:light.living_room", "Living Room", "Living Room, on, 65%"),
            ("e:light.living_room_lamp", "Living Room Lamp", "Living Room, on, 60%"),
            ("e:cover.living_room_window", "Living Room Window", "Living Room, 70% open"),
            ("e:fan.living_room_fan", "Living Room Fan", "Living Room, off"),
            ("e:media_player.living_room", "Living Room", "Living Room, playing, Kind of Blue"),
        ]
    );
    assert_eq!(found("liv").iter().map(does).collect::<Vec<_>>()[..3], ["opens room:living_room", "scene:scene.living_room_relax", "toggle:light.living_room"]);
    // A word is matched from its start, in any case, and several words as they stand.
    assert_eq!(found("LAMP").iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Office Lamp", "Living Room Lamp"]);
    assert_eq!(found("room la").iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Living Room Lamp"]);
    assert!(found("amp").is_empty() && found("  ").is_empty() && found("xyzzy").is_empty());
    assert_eq!(found("café").iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["room:buro_cafe"]);
    // Nothing that lets someone in moves on one press from a search either.
    assert_eq!(
        found("door").iter().map(|i| (i.title.as_str(), i.subtitle.as_deref().unwrap_or(""), does(i))).collect::<Vec<_>>(),
        [
            ("Garage Door", "Garage, closed", "opens dev:cover.garage_door".to_string()),
            ("Cellar Door", "Garage, locked", "opens dev:lock.cellar_door".to_string()),
            ("Front Door", "Hall, locked", "opens dev:lock.front_door".to_string()),
            ("Kitchen Door", "Kitchen, unlocked", "lock:lock.kitchen_door".to_string()),
        ]
    );
    // A scene of the whole home, a switch kept under More, a sensor and a hidden fan.
    assert_eq!(lines(&found("good")), [("e:scene.good_night", "Good night", "Scene")]);
    assert!(found("child").is_empty() && found("battery").is_empty() && found("hidden").is_empty());
    assert_eq!(lines(&found("drive")), [("e:camera.drive", "Drive", "Streaming")]);
    // No more than were asked for.
    assert_eq!(home.search("l", 3, true).len(), 3);
    // Once the states are old the room is still said, and the state and its light are not.
    let stale = home.search("lamp", 12, false);
    assert_eq!(lines(&stale), [("e:light.office_lamp", "Office Lamp", "Büro & Café"), ("e:light.living_room_lamp", "Living Room Lamp", "Living Room")]);
    assert!(stale.iter().all(|i| i.on.is_none() && i.tint.is_none() && i.glyph.as_deref() == Some("light")));
    assert_eq!(lines(&home.search("liv", 1, false)), [("room:living_room", "Living Room", "")]);
    assert_eq!(home.search("door", 12, false).iter().map(does).collect::<Vec<_>>(), ["opens dev:cover.garage_door", "opens dev:lock.cellar_door", "opens dev:lock.front_door", "lock:lock.kitchen_door"]);
    assert!(matches_words("Living Room Lamp", "room") && !matches_words("Bedroom Lamp", "room") && matches_words("Büro & Café", "caf"));
    // Russian writes е for ё or not, and either finds the other.
    assert!(matches_words("Ёлка", &folded("елка")) && matches_words("Свет зеленый", &folded("ЗЕЛЁН")) && !matches_words("Свет", &folded("ёлка")));
    assert!(matches_words("客厅主灯", "主灯") && matches_words("客厅LED灯", "led") && !matches_words("客厅主灯", "卧室"));
}

// On a TV

/// What Home Assistant says of itself, as it answers /api/config.
const CONFIG: &str = r#"{"unit_system":{"length":"km","temperature":"°C"},"location_name":"Home","state":"RUNNING","version":"2026.11.1"}"#;

/// A TV with the plugin set up for the home above, with an access token, at `now()`.
fn tv() -> sdk::testing::Host {
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).set("token", TOKEN).at(now());
    tv
}

fn ok(body: &str) -> HttpResponse {
    HttpResponse { status: 200, body: body.into(), ..Default::default() }
}

/// Answers what a refresh reads: the states, what the server says of itself, and its rooms.
fn serve(tv: &sdk::testing::Host, states: &str) {
    tv.answer(&format!("{BASE}/api/states"), states).answer(&format!("{BASE}/api/config"), CONFIG).answer_with("POST", &format!("{BASE}/api/template"), ok(ROOMS_ANSWER));
}

fn refresh_at(now_ms: i64) -> Vec<Item> {
    <HomeAssistant as sdk::Plugin>::refresh(&RefreshContext { now_ms, ..Default::default() }).unwrap()
}

fn press(action: &str) -> Result<Action, String> {
    <HomeAssistant as sdk::Plugin>::resolve(action)
}

fn sheet_of(id: &str) -> Sheet {
    <HomeAssistant as sdk::Plugin>::sheet(id).unwrap()
}

/// The rows of rooms that a refresh published, by id and title, in the order published.
fn room_rows(items: &[Item]) -> Vec<(&str, &str)> {
    items.iter().filter(|i| i.kind == sdk::ItemKind::Row && i.id.starts_with("row")).map(|i| (i.id.as_str(), i.title.as_str())).collect()
}

#[test]
fn with_no_room_given_a_row_a_refresh_publishes_no_room_rows() {
    // A sum of the items as JSON, for a home with this TV in no room and in the living room,
    // so any change to what such a home publishes shows here.
    const LIVING_ROOM: &str = "5c9f63dd89dc886f";
    for (here, count, sum) in [(None, 19, "1bac77a23e822c36"), (Some("living_room"), 28, LIVING_ROOM)] {
        let tv = tv();
        serve(&tv, HOME);
        if let Some(here) = here {
            tv.keep(HERE_KEY, here);
        }
        let items = refresh_at(now());
        assert_eq!((items.len(), fnv(&serde_json::to_string(&items).unwrap()).as_str()), (count, sum), "{here:?}");
        // This TV's row is titled with its room's name.
        assert_eq!(titled(&items, HERE), here.map(|_| "Living Room"));
        assert_eq!(tv.requests().iter().map(|r| r.url.trim_start_matches(BASE)).collect::<Vec<_>>(), ["/api/states", "/api/config", "/api/template"]);
        assert_eq!(tv.kept(ROWS_KEY), None);
    }
    // A room Home Assistant no longer has, or this TV's own, makes no row and changes nothing.
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(HERE_KEY, "living_room").keep(ROWS_KEY, r#"["conservatory","living_room"]"#);
    let items = refresh_at(now());
    assert_eq!(fnv(&serde_json::to_string(&items).unwrap()), LIVING_ROOM);
    // A refresh only reads the choice, so a press made while it runs is never undone.
    assert_eq!(tv.kept(ROWS_KEY).as_deref(), Some(br#"["conservatory","living_room"]"#.as_slice()));
}

#[test]
fn a_room_given_a_row_of_its_own_shows_on_the_home() {
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(HERE_KEY, "living_room");
    refresh_at(now());
    let read = tv.requests().len();
    // The kitchen's sheet offers the row beside the room this TV is in, and the TV's own room does not.
    let kitchen = rows(&sheet_of("room:kitchen"));
    assert_eq!(kitchen[kitchen.len() - 3..], ["Group | This TV", "Press | This TV is in this room | Off | ok here:kitchen", "Press | Its own row on the home screen | Off | ok row_on:kitchen"]);
    assert_eq!(sheet_of("room:kitchen").rows.iter().find(|r| r.id == "row").map(|r| (r.on, r.glyph.clone())), Some((Some(false), Some("home".to_string()))));
    assert!(!rows(&sheet_of("room:living_room")).iter().any(|r| r.contains("row_")));
    // Two rooms are chosen, the hall first. Choosing reads nothing from Home Assistant.
    assert_eq!(press("row_on:hall").unwrap().say.as_deref(), Some("Hall has its own row on the home screen"));
    assert_eq!(press("row_on:kitchen").unwrap().say.as_deref(), Some("Kitchen has its own row on the home screen"));
    assert_eq!(tv.requests().len(), read);
    assert_eq!(tv.kept(ROWS_KEY).as_deref(), Some(br#"["hall","kitchen"]"#.as_slice()));
    assert_eq!(rows(&sheet_of("room:kitchen")).last().unwrap(), "Press | Its own row on the home screen | On | ok row_off:kitchen");
    // From the refresh after this one, Home Assistant lists the kitchen lights as on.
    let mut lit: Vec<Value> = serde_json::from_str(HOME).unwrap();
    lit.iter_mut().find(|e| e["entity_id"] == "light.kitchen_lights").unwrap()["state"] = json!("on");
    tv.answer(&format!("{BASE}/api/states"), &serde_json::to_string(&lit).unwrap());
    // Each has a row under its name, in the order Home Assistant lists the rooms.
    let items = refresh_at(now() + 30_000);
    assert_eq!(room_rows(&items), [("row:kitchen", "Kitchen"), ("row:hall", "Hall")]);
    assert!(items.iter().filter(|i| i.kind == sdk::ItemKind::Row && i.id.starts_with("row:")).all(|i| i.row_style == Some(RowStyle::Compact)));
    let kitchen = row(&items, "row:kitchen");
    assert_eq!(
        lines(&kitchen.iter().map(|i| (*i).clone()).collect::<Vec<_>>()),
        [
            ("whole:kitchen", "Whole room", "Lights off, 21.4°"),
            ("e:light.kitchen_lights", "Lights", "Off"),
            ("e:switch.kitchen_plug", "Plug", "On"),
            ("e:lock.kitchen_door", "Door", "Unlocked"),
            ("e:vacuum.robo", "Robo", "Docked"),
        ]
    );
    assert_eq!(does(kitchen[0]), "opens room:kitchen");
    assert!(kitchen.windows(2).all(|pair| pair[0].weight > pair[1].weight));
    // Both keep their tiles among the other rooms, which lead to the sheet that turns a row off.
    assert_eq!(row(&items, ROOMS).iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Büro & Café", "Garage", "Hall", "Kitchen", "Not in a room"]);
    // A refresh within a few minutes reads the states alone, as it always has.
    assert_eq!(tv.requests()[read..].iter().map(|r| r.url.trim_start_matches(BASE)).collect::<Vec<_>>(), ["/api/states"]);

    // A light in the kitchen's row switches with one press, and the next refresh shows it.
    let lamp = kitchen[1];
    assert_eq!(does(lamp), "toggle:light.kitchen_lights");
    tv.answer(&format!("{BASE}/api/states/light.kitchen_lights"), r#"{"entity_id":"light.kitchen_lights","state":"off","attributes":{"supported_color_modes":["onoff"],"friendly_name":"Kitchen Lights"},"last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00"}"#);
    tv.answer_with("POST", &format!("{BASE}/api/services/light/turn_on"), ok(r#"[{"entity_id":"light.kitchen_lights","state":"on","attributes":{"supported_color_modes":["onoff"],"friendly_name":"Kitchen Lights"},"last_changed":"2026-11-20T16:03:40+00:00","last_updated":"2026-11-20T16:03:40+00:00"}]"#));
    tv.at(now() + 40_000);
    assert_eq!(press(lamp.action.resolve.as_deref().unwrap()).unwrap().say.as_deref(), Some("Kitchen Lights on"));
    let sent = tv.requests();
    let last = sent.last().unwrap();
    assert_eq!((last.url.trim_start_matches(BASE), last.body.as_deref()), ("/api/services/light/turn_on", Some(r#"{"entity_id":"light.kitchen_lights"}"#)));
    let items = refresh_at(now() + 41_000);
    assert_eq!(lines(&row(&items, "row:kitchen").iter().take(2).map(|i| (*i).clone()).collect::<Vec<_>>()), [("whole:kitchen", "Whole room", "1 light on, 21.4°"), ("e:light.kitchen_lights", "Lights", "On")]);

    // Turned off, the kitchen's row goes and its tile stays among the rooms.
    assert_eq!(press("row_off:kitchen").unwrap().say.as_deref(), Some("Kitchen has no row of its own"));
    let items = refresh_at(now() + 60_000);
    assert_eq!(room_rows(&items), [("row:hall", "Hall")]);
    assert!(row(&items, "row:kitchen").is_empty() && row(&items, ROOMS).iter().any(|i| i.id == "room:kitchen"));
    assert!(press("row_off:kitchen").is_ok());
    assert_eq!(tv.kept(ROWS_KEY).as_deref(), Some(br#"["hall"]"#.as_slice()));
}

#[test]
fn rooms_with_rows_have_a_limit_that_the_press_explains() {
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(HERE_KEY, "living_room");
    refresh_at(now());
    for area in ["kitchen", "hall", "garage", "buro_cafe"] {
        assert!(press(&format!("row_on:{area}")).is_ok(), "{area}");
    }
    let full = tv.kept(ROWS_KEY);
    let refused = press("row_on:attic").unwrap_err();
    assert_eq!(refused, "Only 4 rooms can have their own row on the home screen. Turn one of them off first.");
    assert!(reads_as_sentence(&refused));
    assert_eq!(tv.kept(ROWS_KEY), full);
    // Choosing one already chosen takes no new place.
    assert!(press("row_on:hall").is_ok());
    assert_eq!(tv.kept(ROWS_KEY), full);
    let items = refresh_at(now() + 30_000);
    assert_eq!(room_rows(&items), [("row:kitchen", "Kitchen"), ("row:buro_cafe", "Büro & Café"), ("row:hall", "Hall"), ("row:garage", "Garage")]);
    // A room Home Assistant no longer has holds no place, and is let go at the next press.
    tv.keep(ROWS_KEY, r#"["conservatory","kitchen","hall","garage"]"#);
    assert!(press("row_on:attic").is_ok());
    assert_eq!(tv.kept(ROWS_KEY).as_deref(), Some(br#"["kitchen","hall","garage","attic"]"#.as_slice()));
    // A room that becomes this TV's shows once, as this TV's, and gives up its place.
    assert_eq!(press("here:hall").unwrap().say.as_deref(), Some("This TV is in Hall"));
    assert_eq!(tv.kept(ROWS_KEY).as_deref(), Some(br#"["kitchen","garage","attic"]"#.as_slice()));
    let items = refresh_at(now() + 60_000);
    assert_eq!(room_rows(&items), [("row:kitchen", "Kitchen"), ("row:garage", "Garage"), ("row:attic", "Attic")]);
    assert!(row(&items, HERE).iter().any(|i| i.id == "e:lock.front_door"));
    // This TV's room cannot be chosen too, and a press from a sheet that has aged changes nothing.
    assert!(!rows(&sheet_of("room:hall")).iter().any(|r| r.contains("row_")));
    assert_eq!(press("row_on:hall").err().as_deref(), Some(OUT_OF_DATE));
    assert_eq!(press("row_on:conservatory").err().as_deref(), Some(OUT_OF_DATE));
    assert_eq!(tv.kept(ROWS_KEY).as_deref(), Some(br#"["kitchen","garage","attic"]"#.as_slice()));
    // With the last one turned off nothing is kept.
    for area in ["kitchen", "garage", "attic"] {
        press(&format!("row_off:{area}")).unwrap();
    }
    assert_eq!(tv.kept(ROWS_KEY), None);
}

#[test]
fn a_room_row_has_its_scenes_and_a_safe_id() {
    // The living room's scenes move to its row, and the home's own stay in the scenes row.
    let home = home_in(Some("kitchen")).with_rows(&["living_room".into()], &registry());
    let items = home.items(BASE);
    assert_eq!(row(&items, "row:living_room").iter().map(|i| i.title.as_str()).collect::<Vec<_>>()[..4], ["Whole room", "Movie time", "Relax", "Lights"]);
    assert_eq!(row(&items, SCENES).iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Good night"]);
    // Nothing is published twice, so the refresh drops no item, with rooms given rows or not.
    for home in [home_in(Some("living_room")), home_in(Some("living_room")).with_rows(&["kitchen".into(), "hall".into()], &registry()), home] {
        assert_eq!(sdk::dedup_ids(&mut home.items(BASE)), 0);
    }
    // A home without rooms has no room rows.
    let flat = Home::build(states(), &Registry { mode: Mode::Flat, ..Default::default() }, None, &Options::default(), now()).with_rows(&["kitchen".into()], &registry());
    assert!(flat.own.is_empty());
    // A row's id is at most 64 bytes, stays the same for the same room, and differs between rooms.
    assert_eq!(row_id("kitchen"), "row:kitchen");
    let longest = "a".repeat(60);
    assert_eq!(row_id(&longest), format!("row:{longest}"));
    for odd in ["a".repeat(61), "b".repeat(500), "Living Room".into(), "wohnzimmer_ä".into(), "x\ny".into()] {
        let id = row_id(&odd);
        assert!(id.len() <= 64 && id.starts_with("row~") && id.bytes().all(|b| b.is_ascii_graphic()), "{id}");
        assert_eq!(id, row_id(&odd));
    }
    assert_ne!(row_id(&"a".repeat(61)), row_id(&"a".repeat(62)));
    assert_eq!(Press::parse("row_on:kitchen"), Some(Press::Row("kitchen", true)));
    assert_eq!(Press::parse("row_off:kitchen"), Some(Press::Row("kitchen", false)));
    for refused in ["row_on:", "row_off:", "row_on:Living Room", "row_on:../x", "row:kitchen"] {
        assert_eq!(Press::parse(refused), None, "{refused}");
    }
}

/// The home above with two conversation agents among its states.
fn home_with_agents() -> String {
    let agents = r#"{"entity_id":"conversation.home_assistant","state":"unknown","attributes":{"friendly_name":"Home Assistant","supported_features":1}},{"entity_id":"conversation.claude","state":"unknown","attributes":{"friendly_name":"Claude"}},"#;
    HOME.replacen('[', &format!("[{agents}"), 1)
}

#[test]
fn the_assistant_sheet_lists_the_agents_the_refresh_found() {
    let tv = tv();
    // Before any refresh Home Assistant's own agent answers, and the sheet asks nothing.
    assert_eq!(rows(&sheet_of(AGENT_SHEET)), ["Group | In Home Assistant", "Text | Home Assistant | In use"]);
    assert!(tv.requests().is_empty());
    serve(&tv, &home_with_agents());
    refresh_at(now());
    let read = tv.requests().len();
    assert_eq!(rows(&sheet_of(AGENT_SHEET)), ["Group | In Home Assistant", "Press | Home Assistant | In use | ok agent:conversation.home_assistant", "Press | Claude |  | ok agent:conversation.claude"]);
    assert_eq!(press("agent:conversation.claude").unwrap().say.as_deref(), Some("Claude answers now."));
    assert_eq!(sheet_of(AGENT_SHEET).subtitle.as_deref(), Some("Answers come from Claude"));
    assert_eq!(tv.requests().len(), read);
    // The things of the home are as they were.
    assert_eq!(Snap::load().entities.len(), 41);
}

#[test]
fn agents_are_found_when_the_list_of_states_fails() {
    let tv = tv();
    tv.answer_with("GET", &format!("{BASE}/api/states"), HttpResponse { status: 500, body: format!("500 Internal Server Error\n\n{IN_TROUBLE}"), ..Default::default() });
    // The states come a page at a time from the template, the sensors last, then the rooms from theirs.
    let page = r#"[{"entity_id":"light.kitchen_lights","state":"off","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{"friendly_name":"Kitchen Lights"}},{"entity_id":"conversation.home_assistant","state":"unknown","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{"friendly_name":"Home Assistant"}},{"entity_id":"conversation.local_model","state":"unknown","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{}}]"#;
    let template = format!("{BASE}/api/template");
    tv.answer_with("POST", &template, ok(page)).answer_with("POST", &template, ok("[]")).answer_with("POST", &template, ok(ROOMS_ANSWER)).answer(&format!("{BASE}/api/config"), CONFIG);
    refresh_at(now());
    let asked: Value = serde_json::from_str(tv.requests()[1].body.as_deref().unwrap()).unwrap();
    assert_eq!(asked["variables"]["dom"], WHOLE_KINDS);
    let read = tv.requests().len();
    assert_eq!(rows(&sheet_of(AGENT_SHEET))[1..], ["Press | Home Assistant | In use | ok agent:conversation.home_assistant", "Press | Local model |  | ok agent:conversation.local_model"]);
    assert!(press("agent:conversation.local_model").is_ok());
    assert_eq!(tv.requests().len(), read);
}

#[test]
fn a_room_s_scenes_past_its_row_stay_in_the_scenes_row() {
    // The living room has fourteen scenes, and its row holds the first eight.
    let mut states = states();
    states.extend((0..12).map(|n| one(&format!(r#"{{"entity_id":"scene.living_room_mood_{n:02}","state":"unknown","attributes":{{"friendly_name":"Living Room Mood {n:02}"}}}}"#))));
    let mut registry = registry();
    registry.areas[0].e.extend((0..12).map(|n| format!("scene.living_room_mood_{n:02}")));
    let rest = ["Good night", "Living Room Mood 07", "Living Room Mood 08", "Living Room Mood 09", "Living Room Mood 10", "Living Room Mood 11", "Living Room Relax"];
    // So it is whether the room is this TV's or has a row of its own.
    let here = Home::build(states.clone(), &registry, Some("living_room"), &Options::default(), now());
    let own = Home::build(states, &registry, Some("kitchen"), &Options::default(), now()).with_rows(&["living_room".into()], &registry);
    for (home, row_of) in [(here, HERE), (own, "row:living_room")] {
        let items = home.items(BASE);
        assert_eq!(row(&items, row_of).iter().filter(|i| i.glyph.as_deref() == Some("scene")).count(), SCENES_FIRST);
        assert_eq!(row(&items, SCENES).iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), rest, "{row_of}");
        assert_eq!(sdk::dedup_ids(&mut home.items(BASE)), 0);
    }
}

#[test]
fn the_assistant_sheet_needs_no_server() {
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.keep(AGENTS_KEY, r#"{"list":[{"id":"conversation.home_assistant","name":"Home Assistant"}]}"#);
    assert_eq!(rows(&sheet_of(AGENT_SHEET))[1], "Press | Home Assistant | In use | ok agent:conversation.home_assistant");
    assert!(tv.requests().is_empty());
    // Any other sheet still asks for the address.
    assert_eq!(<HomeAssistant as sdk::Plugin>::sheet("rooms").err().as_deref(), Some("Add the Home Assistant address in the plugin's settings."));
    // However many agents there are, the sheet keeps to the rows the TV takes.
    let many = Agents { list: (0..80).map(|n| Agent { id: format!("conversation.a{n:02}"), name: format!("Agent {n:02}") }).collect(), picked: None };
    assert_eq!(agent_sheet(&many).rows.len(), SHEET_ROWS);
}

#[test]
fn a_hidden_room_row_leaves_its_scenes_in_the_scenes_row() {
    let scenes = |items: &[Item]| row(items, SCENES).iter().map(|i| i.title.clone()).collect::<Vec<_>>();
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(HERE_KEY, "kitchen").keep(ROWS_KEY, r#"["living_room"]"#);
    let items = refresh_at(now());
    assert_eq!(scenes(&items), ["Good night"]);
    assert_eq!(row(&items, "row:living_room")[1].title, "Movie time");
    // Hidden in Lounge, the living room's row gives its scenes back, and stays chosen.
    tv.hide_row("row:living_room");
    let items = refresh_at(now() + 30_000);
    assert_eq!(scenes(&items), ["Good night", "Movie time", "Living Room Relax"]);
    assert_eq!(room_rows(&items), [("row:living_room", "Living Room")]);
    // Each scene is one tile, so a hidden row holds none of its room's scenes.
    assert!(row(&items, "row:living_room").iter().all(|i| i.glyph.as_deref() != Some("scene")));
    assert_eq!(tv.kept(ROWS_KEY).as_deref(), Some(br#"["living_room"]"#.as_slice()));
    assert_eq!(rows(&sheet_of("room:living_room")).last().unwrap(), "Press | Its own row on the home screen | On | ok row_off:living_room");
    assert_eq!(sdk::dedup_ids(&mut home_in(Some("kitchen")).with_rows(&["living_room".into()], &registry()).hiding(vec!["row:living_room".into()]).items(BASE)), 0);
    // Shown again, they go back to its row.
    tv.show_row("row:living_room");
    assert_eq!(scenes(&refresh_at(now() + 60_000)), ["Good night"]);
    // A Lounge too old to say what is hidden keeps them in the row.
    tv.hide_row("row:living_room").lounge(None);
    assert_eq!(scenes(&refresh_at(now() + 90_000)), ["Good night"]);
    // A room whose id is too long for a row's id goes by the summed id, hidden or shown.
    let long = "living_room_".repeat(6);
    let mut registry = registry();
    registry.areas[0].id = long.clone();
    let row_of = row_id(&long);
    assert!(row_of.starts_with("row~"));
    let home = || Home::build(states(), &registry, Some("kitchen"), &Options::default(), now()).with_rows(&[long.clone()], &registry);
    let shown = home().items(BASE);
    assert_eq!((scenes(&shown), row(&shown, &row_of)[1].title.as_str()), (vec!["Good night".to_string()], "Movie time"));
    let hidden = home().hiding(vec![row_of.clone()]).items(BASE);
    assert_eq!(scenes(&hidden), ["Good night", "Movie time", "Living Room Relax"]);
    assert!(row(&hidden, &row_of).iter().all(|i| i.glyph.as_deref() != Some("scene")));
    assert_eq!(sdk::dedup_ids(&mut home().hiding(vec![row_of]).items(BASE)), 0);
}

#[test]
fn a_hidden_row_for_this_tv_s_room_leaves_its_scenes_in_the_scenes_row() {
    let scenes = |items: &[Item]| row(items, SCENES).iter().map(|i| i.title.clone()).collect::<Vec<_>>();
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(HERE_KEY, "living_room");
    assert_eq!(scenes(&refresh_at(now())), ["Good night"]);
    tv.hide_row(HERE);
    let items = refresh_at(now() + 30_000);
    assert_eq!(scenes(&items), ["Good night", "Movie time", "Living Room Relax"]);
    assert_eq!(titled(&items, HERE), Some("Living Room"));
    assert_eq!(sdk::dedup_ids(&mut home_in(Some("living_room")).hiding(vec![HERE.into()]).items(BASE)), 0);
    // Another row hidden changes nothing here.
    tv.show_row(HERE).hide_row(CAMERAS);
    assert_eq!(scenes(&refresh_at(now() + 60_000)), ["Good night"]);
}

#[test]
fn signed_out_the_phone_sign_in_is_gone_and_offered_afresh() {
    const HOUR: i64 = 60 * 60_000;
    let landing = "http://192.168.0.30:8787/signin/tv.lounge.homeassistant";
    let token = format!("{BASE}/auth/token");
    let session = Session { base: BASE.into(), client: "http://192.168.0.30:8787/".into(), access: "good".into(), expires_ms: now() + 60_000, refresh: "kept".into() };
    let denied = || HttpResponse { status: 403, body: r#"{"error":"access_denied","error_description":"User is not active"}"#.into(), ..Default::default() };
    let given = |access: &str| ok(&format!(r#"{{"access_token":"{access}","expires_in":1800,"token_type":"Bearer","refresh_token":"another"}}"#));
    let refresh = |tv: &sdk::testing::Host| <HomeAssistant as sdk::Plugin>::refresh(&tv.context()).err();
    let found = || <HomeAssistant as sdk::Plugin>::search("l", 12).unwrap().len();

    // An access token is a setting, so with one there is nothing kept to sign out of.
    let tv = self::tv();
    serve(&tv, HOME);
    assert_eq!(refresh(&tv), None);
    assert!(!tv.sign_out() && found() > 0);
    drop(tv);

    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).callback(landing).at(now());
    tv.keep(SESSION_KEY, serde_json::to_vec(&session).unwrap());
    serve(&tv, HOME);
    assert_eq!(refresh(&tv), None);
    assert!(found() > 0);
    let old = Server::connect().unwrap();
    assert_eq!(old.auth.header(), "Bearer good");
    // What the old sign-in was refused is noted for it alone.
    old.bar(NO_ADMIN_KEY);
    let asked = tv.requests().len();
    assert!(tv.sign_out());
    assert_eq!(tv.kept(SESSION_KEY), None);
    // The home as it was last read is still kept, and a search shows none of it.
    assert!(tv.kept(SNAP_KEY).is_some());
    assert_eq!(found(), 0);
    // The refresh offers the sign-in and sends Home Assistant nothing, the old token least of all.
    assert_eq!(refresh(&tv).as_deref(), Some(SIGN_IN));
    assert_eq!(tv.requests().len(), asked);
    // Whoever signs in next is asked everything anew.
    let offered: Started = serde_json::from_slice(&tv.kept(SIGN_IN_KEY).unwrap()).unwrap();
    tv.keep(sdk::CALLBACK_KEY, format!("code=abc&state={}", offered.state));
    tv.answer_with("POST", &token, given("new"));
    let new = Server::connect().unwrap();
    assert_eq!(new.auth.header(), "Bearer new");
    assert!(!new.barred(NO_ADMIN_KEY) && found() > 0);
    drop(tv);

    // A user who was not let in, by the kept sign-in and then on the phone too, and is let in
    // again later. Signed out after that, the offer says nothing of it.
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).callback(landing).at(now());
    tv.keep(SESSION_KEY, serde_json::to_vec(&Session { expires_ms: 0, ..session.clone() }).unwrap());
    tv.answer_with("POST", &token, denied()).answer_with("POST", &token, denied()).answer_with("POST", &token, given("back"));
    assert_eq!(refresh(&tv).as_deref(), Some(NOT_LET_IN));
    let offered: Started = serde_json::from_slice(&tv.kept(SIGN_IN_KEY).unwrap()).unwrap();
    tv.keep(sdk::CALLBACK_KEY, format!("code=abc&state={}", offered.state)).at(now() + 1000);
    assert_eq!((refresh(&tv).as_deref(), tv.requests().len()), (Some(NOT_LET_IN), 2));
    tv.at(now() + HOUR);
    assert_eq!(Server::connect().map(|server| server.auth.header()), Ok("Bearer back".into()));
    assert_eq!((tv.kept(SIGN_IN_KEY), tv.kept(DENIED_KEY)), (None, None));
    assert!(tv.sign_out());
    assert_eq!((refresh(&tv).as_deref(), tv.requests().len()), (Some(SIGN_IN), 3));
    drop(tv);

    // While its user is not let in, the page shows the offer and no Sign out. The plugin can
    // still be signed out once it is turned off, and the offer it makes when it is on again is plain.
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).callback(landing).at(now());
    tv.keep(SESSION_KEY, serde_json::to_vec(&Session { expires_ms: 0, ..session }).unwrap());
    tv.answer_with("POST", &token, denied());
    assert_eq!(refresh(&tv).as_deref(), Some(NOT_LET_IN));
    assert_eq!(refresh(&tv).as_deref(), Some(NOT_LET_IN));
    assert!(tv.sign_out());
    assert_eq!((refresh(&tv).as_deref(), tv.requests().len()), (Some(SIGN_IN), 1));
}

// Favourites

fn search(query: &str) -> Vec<Item> {
    <HomeAssistant as sdk::Plugin>::search(query, 12).unwrap()
}

fn kept_picks(tv: &sdk::testing::Host) -> Vec<String> {
    tv.kept(PICKS_KEY).map(|kept| serde_json::from_slice(&kept).unwrap()).unwrap_or_default()
}

/// A home with these favourites, as a refresh that read them would sort it out.
fn home_with_picks(picks: &[&str]) -> Home {
    let mut found = Found::keeping(picks.iter().map(|id| id.to_string()).collect());
    found.take(HOME).unwrap();
    Home::build(found.entities, &registry(), None, &Options { picks: picks.iter().map(|id| id.to_string()).collect(), ..Default::default() }, now())
}

fn sensor(id: &str, state: &str, more: &str) -> Entity {
    Entity::read(serde_json::from_str(&format!(r#"{{"entity_id":"{id}","state":"{state}","attributes":{{"friendly_name":"A"{more}}}}}"#)).unwrap(), true).unwrap()
}

#[test]
fn the_favourites_have_a_row_in_the_order_they_were_put() {
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(HERE_KEY, "kitchen");
    assert!(row(&refresh_at(now()), PICKS).is_empty());
    let asked = tv.requests().len();
    for entity in ["switch.kitchen_plug", "sensor.power_consumption", "binary_sensor.movement_backyard", "scene.movie_time", "sensor.hall_sensor_battery"] {
        assert_eq!(press(&format!("pick_on:{entity}")).unwrap().say.as_deref(), Some("Added to Favourites"), "{entity}");
    }
    // Putting a thing there asks Home Assistant nothing, and putting it there twice changes nothing.
    assert!(press("pick_on:scene.movie_time").is_ok());
    assert_eq!((tv.requests().len(), kept_picks(&tv).len()), (asked, 5));
    let items = refresh_at(now());
    // A device's tile does what it does in its room, and a sensor's leads with its reading.
    // A sensor of a class the home does not read is read once it is a favourite.
    assert_eq!(
        row(&items, PICKS).iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref().unwrap_or(""), i.glyph.as_deref().unwrap_or(""), i.on, does(i))).collect::<Vec<_>>(),
        [
            ("f:switch.kitchen_plug", "Kitchen Plug", "On", "plug", Some(true), "toggle:switch.kitchen_plug".to_string()),
            ("f:sensor.power_consumption", "100 W", "Power consumption", "bolt", None, "opens dev:sensor.power_consumption".to_string()),
            ("f:binary_sensor.movement_backyard", "Movement Backyard", "Detected", "motion", Some(true), "opens dev:binary_sensor.movement_backyard".to_string()),
            ("f:scene.movie_time", "Movie time", "Scene", "scene", None, "scene:scene.movie_time".to_string()),
            ("f:sensor.hall_sensor_battery", "9%", "Hall Sensor Battery", "battery", None, "opens dev:sensor.hall_sensor_battery".to_string()),
        ]
    );
    let weights: Vec<i32> = row(&items, PICKS).iter().map(|i| i.weight).collect();
    assert_eq!(weights, [5, 4, 3, 2, 1]);
    assert!(row(&items, PICKS).iter().filter_map(|i| i.glyph.as_deref()).all(|g| sdk::GLYPHS.contains(&g)));
    // Each has its sheet a menu away, and the plug keeps its tile in its room's row.
    assert_eq!(row(&items, PICKS)[0].more.as_deref(), Some("dev:switch.kitchen_plug"));
    assert!(row(&items, HERE).iter().any(|i| i.id == "e:switch.kitchen_plug"));
    assert_eq!(titled(&items, PICKS), None);

    // Left and right move one along the row, as far as either end.
    assert!(press("pick_move:sensor.hall_sensor_battery:-1").is_ok() && press("pick_move:switch.kitchen_plug:-1").is_ok());
    assert_eq!(kept_picks(&tv), ["switch.kitchen_plug", "sensor.power_consumption", "binary_sensor.movement_backyard", "sensor.hall_sensor_battery", "scene.movie_time"]);
    assert!(press("pick_move:scene.movie_time:+1").is_ok() && press("pick_move:switch.kitchen_plug:+1").is_ok());
    assert_eq!(kept_picks(&tv)[..2], ["sensor.power_consumption", "switch.kitchen_plug"]);
    assert_eq!(press("pick_off:sensor.power_consumption").unwrap().say.as_deref(), Some("Taken out of Favourites"));
    assert_eq!(row(&refresh_at(now()), PICKS).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["f:switch.kitchen_plug", "f:binary_sensor.movement_backyard", "f:sensor.hall_sensor_battery", "f:scene.movie_time"]);
    // No press asked Home Assistant anything: each refresh read the states, and that is all.
    assert_eq!(tv.requests().len(), asked + 2);

    // A camera has its own row, people are told about the home, and a press is one of those the sheet makes.
    for wrong in ["pick_on:camera.porch", "pick_on:person.ana", "pick_on:weather.home", "pick_on:sun.sun", "pick_on:kitchen", "pick_move:switch.kitchen_plug:+2", "pick_move:switch.kitchen_plug", "pick_move:light.not_one:+1"] {
        assert_eq!(press(wrong).err().as_deref(), Some(OUT_OF_DATE), "{wrong}");
    }
    // The row holds so many, and says so.
    for n in kept_picks(&tv).len()..PICKS_MOST {
        assert!(press(&format!("pick_on:sensor.s{n}")).is_ok());
    }
    let full = press("pick_on:sensor.one_more").unwrap_err();
    assert_eq!(full, "Favourites holds 30 things. Take one out first.");
    assert!(reads_as_sentence(&full) && kept_picks(&tv).len() == PICKS_MOST);
    // One that is there can still be taken out, and with the last gone nothing is kept.
    for entity in kept_picks(&tv) {
        assert!(press(&format!("pick_off:{entity}")).is_ok());
    }
    assert_eq!(tv.kept(PICKS_KEY), None);
}

#[test]
fn a_sheet_ends_on_the_thing_s_place_among_the_favourites() {
    let home = home_with_picks(&["sensor.power_consumption", "switch.kitchen_plug", "binary_sensor.movement_backyard"]);
    let sheet = |entity: &str| home.sheet(&format!("dev:{entity}")).unwrap();
    assert_eq!(favourite_rows(&sheet("light.ceiling_lights")), ["Group | Home screen", "Press | In Favourites | Off | ok pick_on:light.ceiling_lights"]);
    assert_eq!(
        favourite_rows(&sheet("switch.kitchen_plug")),
        ["Group | Home screen", "Press | In Favourites | On | ok pick_off:switch.kitchen_plug", "Step | Place in the row | 2 of 3 | left pick_move:switch.kitchen_plug:-1, right pick_move:switch.kitchen_plug:+1"]
    );
    // Every kind that can be put there has the rows, and with one favourite there is nowhere to move it.
    for entity in ["lock.front_door", "climate.heatpump", "cover.garage_door", "media_player.living_room", "vacuum.robo", "alarm_control_panel.house_alarm", "fan.living_room_fan", "scene.movie_time"] {
        assert_eq!(favourite_rows(&sheet(entity))[1], format!("Press | In Favourites | Off | ok pick_on:{entity}"));
    }
    assert_eq!(favourite_rows(&home_with_picks(&["vacuum.robo"]).sheet("dev:vacuum.robo").unwrap()), ["Group | Home screen", "Press | In Favourites | On | ok pick_off:vacuum.robo"]);
    // What had no sheet before has one, with what its tile does.
    assert_eq!(rows(&sheet("switch.kitchen_plug")), ["Press | Power | On | ok toggle:switch.kitchen_plug"]);
    assert_eq!(rows(&sheet("scene.movie_time")), ["Press | Turn on |  | ok scene:scene.movie_time"]);
    assert_eq!(rows(&sheet("sensor.power_consumption")), ["Text | State | 100 W"]);
    assert_eq!(rows(&sheet("binary_sensor.movement_backyard")), ["Text | State | Detected"]);
    assert_eq!((sheet("sensor.power_consumption").title.as_str(), sheet("sensor.power_consumption").subtitle.as_deref()), ("Power consumption", Some("100 W")));
    let scripted = Home::build(states(), &registry(), None, &Options { scripts: true, ..Default::default() }, now());
    assert_eq!(rows(&scripted.sheet("dev:script.welcome_home").unwrap()), ["Press | Start |  | ok script:script.welcome_home"]);

    // A sheet with more rows than the TV keeps gives up the last of its own, not these.
    let lights: Vec<String> = (0..70).map(|n| format!(r#"{{"entity_id":"light.l{n:02}","state":"on","attributes":{{}}}}"#)).collect();
    let members: Vec<String> = (0..70).map(|n| format!(r#""light.l{n:02}""#)).collect();
    let all = format!(r#"{{"entity_id":"light.all","state":"on","attributes":{{"entity_id":[{}]}}}}"#, members.join(","));
    let large = Home::build(read_states(&format!("[{all},{}]", lights.join(","))).unwrap(), &Registry::default(), None, &Options { picks: vec!["light.all".into(), "light.l00".into()], ..Default::default() }, now());
    let long = large.sheet("dev:light.all").unwrap();
    assert_eq!(long.rows.len(), SHEET_ROWS);
    assert_eq!(favourite_rows(&long).len(), 3);
    assert_eq!(long.rows[SHEET_ROWS - 1].down.as_deref(), Some("pick_move:light.all:-1"));
}

#[test]
fn a_favourite_shows_whatever_else_hides_it() {
    let picks = ["fan.hidden_fan", "switch.kitchen_plug", "input_boolean.guest_mode"];
    let labelled = |picks: &[&str]| Home::build(states(), &registry(), None, &Options { label: Some("TV".into()), picks: picks.iter().map(|id| id.to_string()).collect(), ..Default::default() }, now());
    assert!(picks.iter().all(|id| labelled(&[]).find(id).is_none()));
    let home = labelled(&picks);
    assert_eq!(lines(&home.picks_row()), [("f:fan.hidden_fan", "Hidden Fan", "Off"), ("f:switch.kitchen_plug", "Kitchen Plug", "On"), ("f:input_boolean.guest_mode", "Guest mode", "Off")]);
    // The sheet of a thing a search found is opened though nothing shows the thing.
    let open = Home::build(states(), &registry(), None, &Options { label: Some("TV".into()), open: Some("switch.kitchen_plug".into()), ..Default::default() }, now());
    assert!(open.sheet("dev:switch.kitchen_plug").is_some() && open.picks_row().is_empty());
    assert!(labelled(&[]).sheet("dev:switch.kitchen_plug").is_none());
}

#[test]
fn a_favourite_that_has_gone_keeps_its_place_and_can_be_taken_out() {
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(PICKS_KEY, r#"["sensor.old_meter","switch.kitchen_plug"]"#);
    let items = refresh_at(now());
    assert_eq!(
        row(&items, PICKS).iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref().unwrap_or(""), i.glyph.as_deref().unwrap_or(""), does(i))).collect::<Vec<_>>(),
        [
            ("f:sensor.old_meter", "Old meter", "Not in Home Assistant", "gauge", "opens gone:sensor.old_meter".to_string()),
            ("f:switch.kitchen_plug", "Kitchen Plug", "On", "plug", "toggle:switch.kitchen_plug".to_string()),
        ]
    );
    // Its sheet reads nothing from Home Assistant, which has nothing to say of it.
    let asked = tv.requests().len();
    let sheet = sheet_of("gone:sensor.old_meter");
    assert_eq!((sheet.title.as_str(), tv.requests().len()), ("Old meter", asked));
    assert_eq!(
        described(&sheet.rows),
        [
            "Text | Not in Home Assistant",
            "Group | Home screen",
            "Press | In Favourites | On | ok pick_off:sensor.old_meter",
            "Step | Place in the row | 1 of 2 | left pick_move:sensor.old_meter:-1, right pick_move:sensor.old_meter:+1",
        ]
    );
    assert_eq!(sheet.rows[0].subtitle.as_deref(), Some("If it was renamed there, search for its new name and add that"));
    assert!(press("pick_off:sensor.old_meter").is_ok());
    assert_eq!(row(&refresh_at(now()), PICKS).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["f:switch.kitchen_plug"]);
    assert!(<HomeAssistant as sdk::Plugin>::sheet("gone:not an id").is_err());
}

#[test]
fn a_favourite_is_read_whatever_its_class_and_however_large_the_home() {
    let picks = || vec!["sensor.power_consumption".to_string(), "binary_sensor.movement_backyard".to_string(), "sensor.late".to_string()];
    let has = |found: &Found, id: &str| found.entities.iter().any(|e| e.id == id);
    let mut found = Found::keeping(picks());
    found.take(HOME).unwrap();
    assert!(has(&found, "sensor.power_consumption") && has(&found, "binary_sensor.movement_backyard"));
    assert!(!states().iter().any(|e| e.id == "sensor.power_consumption" || e.id == "binary_sensor.movement_backyard"));

    // A home that gives up its sensors keeps these, wherever they come in the list, and they
    // do not make it too large to hold.
    let light = |n: usize| format!(r#"{{"entity_id":"light.l{n}","state":"on","attributes":{{}}}}"#);
    let battery = |n: usize| format!(r#"{{"entity_id":"sensor.b{n}","state":"50","attributes":{{"device_class":"battery"}}}}"#);
    let power = |id: &str| format!(r#"{{"entity_id":"{id}","state":"1","attributes":{{"device_class":"power"}}}}"#);
    let things: Vec<String> = [power("sensor.power_consumption")].into_iter().chain((0..10).map(battery)).chain((0..THINGS_MOST).map(light)).chain([power("sensor.late"), power("sensor.other")]).collect();
    let mut found = Found::keeping(picks());
    found.take(&format!("[{}]", things.join(","))).unwrap();
    assert_eq!((found.lean, found.over, found.entities.len()), (true, false, THINGS_MOST + 2));
    assert!(has(&found, "sensor.power_consumption") && has(&found, "sensor.late") && !has(&found, "sensor.b0") && !has(&found, "sensor.other"));

    // Read by the template, they are asked for with everything but the sensors.
    let tv = tv();
    tv.keep(PICKS_KEY, serde_json::to_vec(&picks()).unwrap());
    let server = Server::open(BASE, Some(TOKEN)).unwrap();
    let variables = |sensors: bool| serde_json::from_str::<Value>(server.states_request(0, 0, sensors).body.as_deref().unwrap()).unwrap()["variables"].clone();
    assert_eq!((&variables(false)["picks"], &variables(true)["picks"]), (&json!(picks()), &json!([])));
}

#[test]
fn a_reading_is_said_in_about_three_figures_with_its_unit() {
    let _tv = tv();
    let reads = |state: &str, unit: &str| line(&sensor("sensor.a", state, &format!(r#","unit_of_measurement":"{unit}""#)), false);
    for (state, unit, said) in [
        ("4213.72", "W", "4214 W"),
        ("1234.5", "W", "1235 W"),
        ("4.196", "kW", "4.2 kW"),
        ("12.34", "A", "12.3 A"),
        ("0.05", "kWh", "0.05 kWh"),
        ("-3.25", "kW", "\u{2212}3.25 kW"),
        ("-0.001", "W", "\u{2212}0.001 W"),
        ("-0.0", "W", "0 W"),
        // A small one keeps the figures that say anything.
        ("0.0042", "€/kWh", "0.0042 €/kWh"),
        ("0.004", "m³", "0.004 m³"),
        ("0.000012345", "V", "0.000012 V"),
        ("1e-05", "V", "0.00001 V"),
        ("1.5e3", "W", "1500 W"),
        ("85.4", "%", "85%"),
        // A temperature reads as the thermostats' do, with its scale.
        ("5.0", "°C", "5°C"),
        ("-3.25", "°C", "\u{2212}3.3°C"),
        ("72.4", "°F", "72°F"),
        // With no unit it may be a version or a year, and is left as it came.
        ("7", "", "7"),
        ("17.10", "", "17.10"),
        ("2025.12", "", "2025.12"),
        ("charging", "", "Charging"),
        ("heat_pump", "", "Heat pump"),
        ("unknown", "W", "Unknown"),
        ("unavailable", "W", "Not responding"),
    ] {
        assert_eq!(reads(state, unit), said, "{state} {unit}");
    }
    assert_eq!(line_after(&sensor("sensor.a", "charging", ""), false), "charging");
    // A sensor that is on or off says what it senses.
    let senses = |state: &str, class: &str| line(&sensor("binary_sensor.a", state, &format!(r#","device_class":"{class}""#)), false);
    for (state, class, said) in [("on", "motion", "Detected"), ("off", "smoke", "Clear"), ("on", "door", "Open"), ("off", "window", "Closed"), ("on", "lock", "Unlocked"), ("on", "battery", "Low"), ("off", "battery", "Normal"), ("on", "running", "On"), ("off", "", "Off"), ("unknown", "motion", "Unknown")] {
        assert_eq!(senses(state, class), said, "{state} {class}");
    }
    assert_eq!(line_after(&sensor("binary_sensor.a", "on", r#","device_class":"motion""#), false), "detected");
    // Each has a glyph Lounge draws.
    let drawn = |id: &str, class: &str| glyph(&sensor(id, "1", &format!(r#","device_class":"{class}""#)));
    assert_eq!([drawn("sensor.a", "power"), drawn("sensor.a", "energy"), drawn("sensor.a", "battery"), drawn("sensor.a", "temperature"), drawn("sensor.a", "humidity"), drawn("sensor.a", "pressure"), drawn("sensor.a", "")], ["bolt", "bolt", "battery", "thermostat", "humidity", "gauge", "gauge"]);
    assert_eq!([drawn("binary_sensor.a", "motion"), drawn("binary_sensor.a", "smoke"), drawn("binary_sensor.a", "door"), drawn("binary_sensor.a", "window"), drawn("binary_sensor.a", "moisture"), drawn("binary_sensor.a", "running")], ["motion", "smoke", "door", "window", "drop", "gauge"]);
}

/// What Home Assistant answers a search for "power" with: a match, a time of day, a name
/// that only holds the word, and a sensor that is on or off.
const FOUND: &str = r#"[
        {"entity_id":"sensor.power_consumption","state":"100","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{"friendly_name":"Power consumption","device_class":"power","unit_of_measurement":"W"}},
        {"entity_id":"sensor.power_read_at","state":"2026-11-20T15:00:00+00:00","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{"friendly_name":"Power read at","device_class":"timestamp"}},
        {"entity_id":"sensor.superpower","state":"1","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{"friendly_name":"Superpower"}},
        {"entity_id":"binary_sensor.power_feed","state":"on","last_changed":"2026-11-20T12:00:00+00:00","last_updated":"2026-11-20T12:00:00+00:00","attributes":{"friendly_name":"Power feed","device_class":"power"}}
    ]"#;

#[test]
fn search_finds_sensors_as_home_assistant_has_them_now() {
    let tv = tv();
    serve(&tv, HOME);
    // The template's answers in the order they are asked for: the rooms, then one a search.
    let template = format!("{BASE}/api/template");
    tv.answer_with("POST", &template, ok(FOUND)).answer_with("POST", &template, ok(&FOUND.replace("Power", "Kitchen")));
    tv.fail("POST", &template, "connection refused").answer_with("POST", &template, HttpResponse { status: 400, body: "TemplateError".into(), ..Default::default() });
    refresh_at(now());
    let asked = tv.requests().len();
    let found = search(" Power ");
    assert_eq!(
        found.iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref().unwrap_or(""), i.glyph.as_deref().unwrap_or(""), i.on, does(i))).collect::<Vec<_>>(),
        [
            ("e:sensor.power_consumption", "Power consumption", "100 W", "bolt", None, "opens dev:sensor.power_consumption".to_string()),
            ("e:sensor.power_read_at", "Power read at", "3:00 pm", "clock", None, "opens dev:sensor.power_read_at".to_string()),
            ("e:binary_sensor.power_feed", "Power feed", "On", "plug", None, "opens dev:binary_sensor.power_feed".to_string()),
        ]
    );
    // None is on or off as a lamp is, which is how the TV would take a found tile that says so.
    assert!(found.iter().all(|i| i.on.is_none()));
    // One request, for sensors alone, by the words as typed in lower case.
    let requests = tv.requests();
    assert_eq!(requests.len(), asked + 1);
    let sent: Value = serde_json::from_str(requests[asked].body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["variables"], json!({"dom": "(sensor|binary_sensor)[.]", "sensors": [], "binary": [], "picks": [], "named": "power", "label": "", "keys": ["friendly_name", "device_class", "unit_of_measurement", "icon"], "skip": 0, "take": 200}));
    // The note that it was asking is gone once the answer is dealt with.
    assert_eq!(tv.kept(ASKS_KEY), None);
    assert_eq!((requests[asked].url.as_str(), requests[asked].timeout_ms), (template.as_str(), READ_TIMEOUT_MS));
    // What the home keeps comes first, and the sensors fill what room is left.
    let kitchen = search("kitchen");
    assert_eq!((kitchen[0].id.as_str(), kitchen.last().map(|i| i.id.as_str())), ("room:kitchen", Some("e:binary_sensor.power_feed")));
    assert_eq!(<HomeAssistant as sdk::Plugin>::search("kitchen", 2).unwrap().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["room:kitchen", "e:light.kitchen_lights"]);
    // One letter is no name to ask by, and enough results of the home's own leave nothing to ask for.
    let asked = tv.requests().len();
    assert!(search("p").iter().all(|i| !i.id.contains("sensor.")));
    assert_eq!(<HomeAssistant as sdk::Plugin>::search("l", 3).unwrap().len(), 3);
    assert_eq!(tv.requests().len(), asked);
    // A server that does not answer leaves the home's own results, and is not asked twice.
    assert_eq!(search("kitchen").last().map(|i| i.id.as_str()), Some("e:lock.kitchen_door"));
    assert_eq!(tv.requests().len(), asked + 1);
    // A template that is turned down leaves the list to read.
    assert_eq!(lines(&search("power")), [("e:sensor.power_consumption", "Power consumption", "100 W")]);
    assert_eq!(tv.requests().len(), asked + 3);

    // The sheet of one that was found reads it, whatever its class, and offers to keep it.
    tv.answer(&format!("{BASE}/api/states/sensor.power_consumption"), r#"{"entity_id":"sensor.power_consumption","state":"1234.5","attributes":{"device_class":"power","unit_of_measurement":"W","friendly_name":"Power consumption"}}"#);
    let sheet = sheet_of("dev:sensor.power_consumption");
    assert_eq!((sheet.title.as_str(), sheet.subtitle.as_deref(), rows(&sheet)), ("Power consumption", Some("1235 W"), vec!["Text | State | 1235 W".to_string()]));
    assert_eq!(favourite_rows(&sheet), ["Group | Home screen", "Press | In Favourites | Off | ok pick_on:sensor.power_consumption"]);
}

#[test]
fn a_sensor_spelt_with_yo_or_with_ye_is_asked_for_and_found_either_way() {
    let tv = tv();
    serve(&tv, HOME);
    let template = format!("{BASE}/api/template");
    tv.answer_with("POST", &template, ok(&FOUND.replace("Power consumption", "Ёлка"))).answer_with("POST", &template, ok(&FOUND.replace("Power consumption", "Елка")));
    refresh_at(now());
    for (typed, title) in [("елка", "Ёлка"), ("Ёлка", "Елка")] {
        let asked = tv.requests().len();
        assert_eq!(lines(&search(typed)), [("e:sensor.power_consumption", title, "100 W")], "{typed}");
        let sent: Value = serde_json::from_str(tv.requests()[asked].body.as_deref().unwrap()).unwrap();
        assert_eq!(sent["variables"]["named"], "елка", "{typed}");
    }
    // Home Assistant compares that with the name folded alike.
    assert!(STATES_TEMPLATE.contains("named in (s.name | lower | replace('ё', 'е'))"));
}

#[test]
fn a_sign_in_that_may_not_ask_has_its_search_read_the_list() {
    let template = format!("{BASE}/api/template");
    let refused = || HttpResponse { status: 401, body: "401: Unauthorized".into(), ..Default::default() };
    {
        let tv = tv();
        serve(&tv, HOME);
        tv.answer_with("POST", &template, refused());
        refresh_at(now());
        let paths = |from: usize| tv.requests()[from..].iter().map(|r| r.url.trim_start_matches(BASE).to_string()).collect::<Vec<_>>();
        // The server still answers this sign-in, so it is the template it may not ask.
        let asked = tv.requests().len();
        assert_eq!(lines(&search("power")), [("e:sensor.power_consumption", "Power consumption", "100 W")]);
        assert_eq!(paths(asked), ["/api/template", "/api/states"]);
        // The note is the search's own: the rooms are not given up on a search's word.
        assert!(tv.kept(NO_FIND_KEY).is_some() && tv.kept(NO_ADMIN_KEY).is_none() && tv.kept(REFUSED_KEY).is_none());
        // It is not asked again, and the list is read for sensors alone.
        let asked = tv.requests().len();
        assert_eq!(lines(&search("movement")), [("e:binary_sensor.movement_backyard", "Movement Backyard", "Detected")]);
        assert_eq!(paths(asked), ["/api/states"]);
        assert!(search("sun").is_empty());
    }

    // A sign-in the server no longer takes is noted as a refresh notes it, and sent once.
    let tv = tv();
    serve(&tv, HOME);
    tv.answer_with("POST", &template, refused()).answer_with("GET", &format!("{BASE}/api/states"), refused());
    refresh_at(now());
    let asked = tv.requests().len();
    assert!(search("power").is_empty());
    assert_eq!(tv.requests().len(), asked + 2);
    assert!(tv.kept(REFUSED_KEY).is_some() && tv.kept(ASKS_KEY).is_none());
    assert!(search("power").is_empty());
    assert_eq!(tv.requests().len(), asked + 2);
}

#[test]
fn a_search_asks_the_server_only_while_a_refresh_has_lately_had_its_answer() {
    let tv = tv();
    serve(&tv, HOME);
    let template = format!("{BASE}/api/template");
    tv.answer_with("POST", &template, ok(FOUND));
    let paths = |from: usize| tv.requests()[from..].iter().map(|r| r.url.trim_start_matches(BASE).to_string()).collect::<Vec<_>>();
    // Before the home has been read there is no telling whether the server answers.
    assert!(search("power").is_empty() && tv.requests().is_empty());
    refresh_at(now());
    let asked = tv.requests().len();
    assert_eq!(search("power").len(), 3);
    assert_eq!(paths(asked), ["/api/template"]);
    // A favourite is found as the tile the home has for it.
    assert!(press("pick_on:sensor.power_consumption").is_ok());
    assert_eq!(search("power").iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["f:sensor.power_consumption", "e:sensor.power_read_at", "e:binary_sensor.power_feed"]);

    // Two searches in a row that asked and never noted the answer may each have been refused,
    // so the next asks nothing.
    let mark = Server::open(BASE, Some(TOKEN)).unwrap().mark();
    let asked = tv.requests().len();
    tv.keep(ASKS_KEY, format!("2 {} {mark}", now() + 1_000));
    tv.at(now() + 2_000);
    assert!(search("power").is_empty());
    assert_eq!(tv.requests().len(), asked);
    // One such search is no reason to stop, nor is a note about another sign-in.
    tv.keep(ASKS_KEY, format!("1 {} {mark}", now() + 1_000));
    assert_eq!(search("power").len(), 3);
    assert_eq!(tv.kept(ASKS_KEY), None);
    tv.keep(ASKS_KEY, format!("2 {} another", now() + 1_000));
    assert_eq!(search("power").len(), 3);
    // Once a refresh has read the states since, the sign-in is known to stand, and it asks again.
    tv.keep(ASKS_KEY, format!("2 {} {mark}", now() + 1_000));
    refresh_at(now() + 30_000);
    tv.at(now() + 31_000);
    let asked = tv.requests().len();
    assert_eq!(search("power").len(), 3);
    assert_eq!(paths(asked), ["/api/template"]);
    assert_eq!(tv.kept(ASKS_KEY), None);
    // A note dated ahead by a clock that has since been put right counts from now, so it
    // does not outlast the next refresh.
    tv.keep(ASKS_KEY, format!("2 {} {mark}", now() + 400 * 24 * 3_600_000));
    assert!(search("power").is_empty());
    refresh_at(now() + 60_000);
    tv.at(now() + 61_000);
    assert_eq!(search("power").len(), 3);

    // A home last read a good while ago is one whose server is likely away.
    tv.at(now() + 60_000 + SEARCH_ASKS_MS);
    let asked = tv.requests().len();
    assert!(search("power").is_empty());
    assert_eq!(tv.requests().len(), asked);
}

#[test]
fn a_label_keeps_a_search_to_the_sensors_that_carry_it() {
    let tv = tv();
    tv.set("label", "TV");
    serve(&tv, HOME);
    let template = format!("{BASE}/api/template");
    tv.answer_with("POST", &template, ok(FOUND)).answer_with("POST", &template, HttpResponse { status: 400, body: "TemplateError".into(), ..Default::default() });
    refresh_at(now());
    let asked = tv.requests().len();
    assert_eq!(search("power").len(), 3);
    let sent: Value = serde_json::from_str(tv.requests()[asked].body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["variables"]["label"], "TV");
    // The list does not say what carries a label, so it is not read in the template's place.
    let asked = tv.requests().len();
    assert!(search("power").is_empty());
    assert_eq!(tv.requests().len(), asked + 1);
    // A thing the label leaves out still opens the lists of its sheet once it is asked for.
    tv.answer(&format!("{BASE}/api/states/climate.heatpump"), r#"{"entity_id":"climate.heatpump","state":"heat","attributes":{"hvac_modes":["heat","off"],"friendly_name":"HeatPump"}}"#);
    assert!(<HomeAssistant as sdk::Plugin>::sheet("dev:climate.heatpump").is_ok());
    assert_eq!(sheet_of("pick:climate.heatpump:mode").rows.len(), 2);
}

#[test]
fn a_favourite_the_home_leaves_out_changes_nothing_else_of_it() {
    // An open door, a low battery, a thermometer, a lamp that is on and a script, none of
    // which the label or the settings show.
    let picks = ["binary_sensor.front_door", "sensor.hall_sensor_battery", "sensor.kitchen_temperature", "light.living_room_lamp", "script.welcome_home", "lock.kitchen_door"];
    let home = |picks: &[&str]| Home::build(states(), &registry(), Some("living_room"), &Options { label: Some("TV".into()), picks: picks.iter().map(|id| id.to_string()).collect(), ..Default::default() }, now());
    let (with, without) = (home(&picks), home(&[]));
    assert_eq!(with.picks_row().len(), picks.len());
    let rest = |home: &Home| home.items(BASE).into_iter().filter(|i| i.row.as_deref() != Some(PICKS)).collect::<Vec<_>>();
    assert_eq!(rest(&with), rest(&without));
    for query in ["door", "lamp", "welcome", "kitchen"] {
        assert_eq!(with.search(query, 12, true), without.search(query, 12, true), "{query}");
    }
    for sheet in ["lights", "open", "locks", "batteries", "room:kitchen", "room:living_room"] {
        assert_eq!(with.sheet(sheet), without.sheet(sheet), "{sheet}");
    }
    assert_eq!(with.all_lights("", false), without.all_lights("", false));
    // Each still has its tile and its sheet.
    assert!(picks.iter().all(|id| with.sheet(&format!("dev:{id}")).is_some() && without.sheet(&format!("dev:{id}")).is_none()));

    // With Scripts turned off, a script that was a favourite stays one and leaves the scenes.
    let scripts = |on: bool| Home::build(states(), &registry(), None, &Options { scripts: on, picks: vec!["script.welcome_home".into()], ..Default::default() }, now());
    let in_scenes = |home: &Home| row(&home.items(BASE), SCENES).iter().any(|i| i.id == "e:script.welcome_home");
    assert!(in_scenes(&scripts(true)) && !in_scenes(&scripts(false)));
    assert_eq!(lines(&scripts(false).picks_row()), [("f:script.welcome_home", "Welcome home", "Script")]);
    assert_eq!(does(&scripts(false).picks_row()[0]), "script:script.welcome_home");
}

#[test]
fn a_favourite_home_assistant_has_not_loaded_says_it_does_not_respond() {
    // After a restart Home Assistant lists what it remembers as restored until it loads.
    let restored = r#"[{"entity_id":"sensor.solar_power","state":"unavailable","attributes":{"restored":true,"device_class":"power","unit_of_measurement":"W","friendly_name":"Solar power"}},
        {"entity_id":"light.ghost_lamp","state":"unavailable","attributes":{"restored":true,"friendly_name":"Ghost Lamp"}}]"#;
    let mut found = Found::keeping(vec!["sensor.solar_power".into()]);
    found.take(restored).unwrap();
    assert_eq!(found.entities.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["sensor.solar_power"]);
    let home = Home::build(found.entities, &Registry::default(), None, &Options { picks: vec!["sensor.solar_power".into()], ..Default::default() }, now());
    assert_eq!(lines(&home.picks_row()), [("f:sensor.solar_power", "Not responding", "Solar power")]);
    assert_eq!(does(&home.picks_row()[0]), "opens dev:sensor.solar_power");
    // A lamp, a lock and a door sensor that have not loaded are favourites and nothing more:
    // the rest of the home is as it would be without them.
    let unloaded = r#"[{"entity_id":"light.ghost_lamp","state":"unavailable","attributes":{"restored":true,"friendly_name":"Ghost Lamp"}},
        {"entity_id":"lock.back_door","state":"unavailable","attributes":{"restored":true,"friendly_name":"Back Door"}},
        {"entity_id":"binary_sensor.back_door","state":"unavailable","attributes":{"restored":true,"device_class":"door","friendly_name":"Back Door Sensor"}},
        {"entity_id":"light.hall","state":"on","attributes":{"friendly_name":"Hall"}}]"#;
    let picks = vec!["light.ghost_lamp".to_string(), "lock.back_door".to_string(), "binary_sensor.back_door".to_string()];
    let mut found = Found::keeping(picks.clone());
    found.take(unloaded).unwrap();
    let with = Home::build(found.entities, &Registry::default(), None, &Options { picks, ..Default::default() }, now());
    let without = Home::build(read_states(unloaded).unwrap(), &Registry::default(), None, &Options::default(), now());
    let rest = |home: &Home| home.items(BASE).into_iter().filter(|i| i.row.as_deref() != Some(PICKS)).collect::<Vec<_>>();
    assert_eq!((with.picks_row().len(), rest(&with)), (3, rest(&without)));
    assert!(with.search("ghost", 12, true).is_empty());
    assert_eq!(favourite_rows(&home.sheet("dev:sensor.solar_power").unwrap())[1], "Press | In Favourites | On | ok pick_off:sensor.solar_power");
}

#[test]
fn a_search_that_is_refused_does_not_cost_the_rooms() {
    let tv = tv();
    serve(&tv, HOME);
    tv.keep(HERE_KEY, "kitchen");
    let template = format!("{BASE}/api/template");
    // The template answers the rooms, refuses a search, then answers the rooms again.
    tv.answer_with("POST", &template, HttpResponse { status: 401, body: "401: Unauthorized".into(), ..Default::default() }).answer_with("POST", &template, ok(ROOMS_ANSWER));
    refresh_at(now());
    assert_eq!(lines(&search("power")), [("e:sensor.power_consumption", "Power consumption", "100 W")]);
    assert!(tv.kept(NO_FIND_KEY).is_some());
    // The next reading of the rooms is asked for as ever, and its answer lets a search ask too.
    let later = now() + ROOMS_LAST_MS + 1_000;
    tv.at(later);
    let items = refresh_at(later);
    assert_eq!(titled(&items, HERE), Some("Kitchen"));
    assert!(tv.kept(NO_FIND_KEY).is_none() && tv.kept(NO_ADMIN_KEY).is_none());
}

#[test]
fn a_search_never_renews_a_sign_in_made_on_a_phone() {
    let tv = sdk::testing::Host::of::<HomeAssistant>();
    tv.set("server", BASE).at(now());
    let session = |expires_ms: i64| serde_json::to_vec(&Session { base: BASE.into(), client: "http://192.168.0.30:8787/".into(), access: "good".into(), expires_ms, refresh: "kept".into() }).unwrap();
    tv.keep(SESSION_KEY, session(now() + 60_000));
    serve(&tv, HOME);
    tv.answer_with("POST", &format!("{BASE}/api/template"), ok(FOUND));
    refresh_at(now());
    // While its token is good the search asks with it.
    let asked = tv.requests().len();
    assert_eq!(search("power").len(), 3);
    assert_eq!(tv.requests()[asked].headers.get("Authorization").map(String::as_str), Some("Bearer good"));
    // Once it has run out the search asks nothing, and leaves the renewing to a refresh.
    tv.keep(SESSION_KEY, session(now() - 1_000));
    let asked = tv.requests().len();
    assert!(search("power").is_empty());
    assert_eq!(tv.requests().len(), asked);
}

#[test]
fn a_room_s_sheet_reaches_the_favourites_for_what_has_no_tile_on_the_home() {
    let home = home_with_picks(&["switch.kitchen_plug"]);
    // A room with things to choose ends on the way there, and one with none does not.
    assert_eq!(favourite_rows(&home.sheet("room:kitchen").unwrap()), ["Group | Home screen", "Open | Favourites |  | opens favs:kitchen"]);
    assert!(favourite_rows(&home.sheet("room:attic").unwrap()).is_empty());
    // What has no room is reached the same way.
    let unplaced = r#"[{"entity_id":"switch.boiler","state":"off","attributes":{"friendly_name":"Boiler"}},{"entity_id":"light.shed","state":"off","attributes":{"friendly_name":"Shed"}}]"#;
    let loose = Home::build(read_states(unplaced).unwrap(), &registry(), None, &Options::default(), now());
    assert_eq!(favourite_rows(&loose.sheet("room:").unwrap()), ["Group | Home screen", "Open | Favourites |  | opens favs:"]);
    assert_eq!(described(&loose.sheet("favs:").unwrap().rows), ["Press | Shed | Off | ok pick_on:light.shed", "Press | Boiler | Off | ok pick_on:switch.boiler"]);
    let kitchen = home.sheet("favs:kitchen").unwrap();
    assert_eq!((kitchen.title.as_str(), kitchen.subtitle.as_deref()), ("Favourites", Some("Kitchen")));
    assert_eq!(
        described(&kitchen.rows),
        [
            "Press | Lights | Off | ok pick_on:light.kitchen_lights",
            "Press | Plug | On | ok pick_off:switch.kitchen_plug",
            "Press | Door | Off | ok pick_on:lock.kitchen_door",
            "Press | Robo | Off | ok pick_on:vacuum.robo",
        ]
    );
    assert_eq!(kitchen.rows.iter().map(|r| r.on).collect::<Vec<_>>(), [Some(false), Some(true), Some(false), Some(false)]);
    // A room's scenes and its lesser switches are there, and a camera is not.
    let titles = |sheet: &str| home.sheet(sheet).unwrap().rows.iter().map(|r| r.title.clone()).collect::<Vec<_>>();
    assert!(titles("favs:living_room").contains(&"Relax".to_string()) && titles("favs:living_room").contains(&"Child lock".to_string()));
    assert!(!titles("favs:hall").contains(&"Porch".to_string()) && titles("favs:hall").contains(&"Front Door".to_string()));
    assert_eq!((home.sheet("favs:").unwrap().subtitle.as_deref(), home.sheet("favs:nowhere")), (Some("Not in a room"), None));

    // It asks Home Assistant nothing, and a press there is kept.
    let tv = tv();
    serve(&tv, HOME);
    refresh_at(now());
    let asked = tv.requests().len();
    assert_eq!(sheet_of("favs:kitchen").rows.len(), 4);
    assert!(press("pick_on:vacuum.robo").is_ok());
    assert_eq!(sheet_of("favs:kitchen").rows[3].on, Some(true));
    assert_eq!(tv.requests().len(), asked);
}

#[test]
fn favourites_go_in_the_rows_the_person_names() {
    let tv = tv();
    serve(&tv, HOME);
    // Names are tidied and taken once each, the first row's own name is not one of them, and
    // there are only so many.
    tv.set("rows", "Energy\n  Heating  now \nenergy\nFavourites\n\nOutside");
    assert_eq!(pick_row_names(), ["Energy", "Heating now", "Outside"]);
    tv.set("rows", "照明，暖气、窗帘");
    assert_eq!(pick_row_names(), ["照明", "暖气", "窗帘"]);
    tv.set("rows", "1\n2\n3\n4\n5\n6\n7\n8");
    assert_eq!(pick_row_names().len(), PICK_ROWS_MOST);
    // The TV's field has one line, so a comma parts them too, and a name keeps all its words.
    tv.set("rows", "Energy, Heating,Hot water and cold water ,, energy");
    assert_eq!(pick_row_names(), ["Energy", "Heating", "Hot water and cold water"]);
    tv.set("rows", "Energy\nHeating\nOutside");
    let picks = ["light.kitchen_lights", "switch.kitchen_plug", "sensor.power_consumption", "sensor.hall_sensor_battery"];
    for entity in picks {
        assert!(press(&format!("pick_on:{entity}")).is_ok());
    }
    let asked = tv.requests().len();
    let energy = pick_row_id("Energy");
    let in_row = |items: &[Item], id: &str| row(items, id).iter().map(|i| i.id.clone()).collect::<Vec<_>>();

    // A favourite starts in the first row, and its sheet offers the others.
    let home = || Home::from_kept(Snap::load(), now());
    assert_eq!(in_row(&refresh_at(now()), PICKS).len(), 4);
    assert_eq!(
        favourite_rows(&home().sheet("dev:switch.kitchen_plug").unwrap()),
        [
            "Group | Home screen",
            "Press | In Favourites | On | ok pick_off:switch.kitchen_plug",
            "Open | Row | Favourites | opens favrow:switch.kitchen_plug",
            "Step | Place in the row | 2 of 4 | left pick_move:switch.kitchen_plug:-1, right pick_move:switch.kitchen_plug:+1",
        ]
    );
    let list = sheet_of("favrow:switch.kitchen_plug");
    assert_eq!((list.title.as_str(), list.subtitle.as_deref()), ("Row", Some("Kitchen Plug")));
    assert_eq!(
        described(&list.rows),
        [
            "Press | Favourites |  | ok pick_row:switch.kitchen_plug:".to_string(),
            format!("Press | Energy |  | ok pick_row:switch.kitchen_plug:{}", pick_row_key("Energy")),
            format!("Press | Heating |  | ok pick_row:switch.kitchen_plug:{}", pick_row_key("Heating")),
            format!("Press | Outside |  | ok pick_row:switch.kitchen_plug:{}", pick_row_key("Outside")),
        ]
    );
    assert_eq!(list.rows.iter().map(|r| r.on).collect::<Vec<_>>(), [Some(true), Some(false), Some(false), Some(false)]);

    // Each lands last in the row it is moved to, and a row with nothing in it is not published.
    assert_eq!(press(&format!("pick_row:sensor.power_consumption:{}", pick_row_key("Energy"))).unwrap().say.as_deref(), Some("Moved to Energy"));
    assert!(press(&format!("pick_row:switch.kitchen_plug:{}", pick_row_key("Energy"))).is_ok());
    assert!(press(&format!("pick_row:sensor.hall_sensor_battery:{}", pick_row_key("Outside"))).is_ok());
    let items = refresh_at(now());
    assert_eq!(in_row(&items, PICKS), ["f:light.kitchen_lights"]);
    assert_eq!(in_row(&items, &energy), ["f:sensor.power_consumption", "f:switch.kitchen_plug"]);
    assert_eq!(in_row(&items, &pick_row_id("Outside")), ["f:sensor.hall_sensor_battery"]);
    assert_eq!((titled(&items, &energy), titled(&items, &pick_row_id("Outside")), titled(&items, &pick_row_id("Heating"))), (Some("Energy"), Some("Outside"), None));
    assert!(items.iter().filter(|i| i.kind == sdk::ItemKind::Row && i.id.starts_with("picks~")).all(|i| i.row_style == Some(RowStyle::Compact)));
    assert_eq!(sheet_of("favrow:switch.kitchen_plug").rows.iter().map(|r| r.on).collect::<Vec<_>>(), [Some(false), Some(true), Some(false), Some(false)]);

    // Choosing the row it is in already moves nothing and says nothing.
    assert_eq!(press(&format!("pick_row:sensor.power_consumption:{}", pick_row_key("Energy"))).unwrap().say, None);
    assert_eq!(in_row(&refresh_at(now()), &energy), ["f:sensor.power_consumption", "f:switch.kitchen_plug"]);
    // A name written in other capitals is the same row under its new title.
    tv.set("rows", "ENERGY\nHeating\nOutside");
    let items = refresh_at(now());
    assert_eq!((in_row(&items, &energy), titled(&items, &energy), pick_row_id("ENERGY") == energy), (vec!["f:sensor.power_consumption".to_string(), "f:switch.kitchen_plug".to_string()], Some("ENERGY"), true));
    tv.set("rows", "Energy\nHeating\nOutside");

    // Its place is counted in its own row, and a move passes only what shares the row.
    let rows = favourite_rows(&home().sheet("dev:switch.kitchen_plug").unwrap());
    assert_eq!(rows[2..], ["Open | Row | Energy | opens favrow:switch.kitchen_plug", "Step | Place in the row | 2 of 2 | left pick_move:switch.kitchen_plug:-1, right pick_move:switch.kitchen_plug:+1"]);
    assert!(press("pick_move:switch.kitchen_plug:-1").is_ok() && press("pick_move:switch.kitchen_plug:-1").is_ok());
    assert!(press("pick_move:sensor.hall_sensor_battery:+1").is_ok() && press("pick_move:light.kitchen_lights:-1").is_ok());
    let items = refresh_at(now());
    assert_eq!(in_row(&items, &energy), ["f:switch.kitchen_plug", "f:sensor.power_consumption"]);
    assert_eq!((in_row(&items, PICKS), in_row(&items, &pick_row_id("Outside"))), (vec!["f:light.kitchen_lights".to_string()], vec!["f:sensor.hall_sensor_battery".to_string()]));
    // One alone in its row has nowhere to move.
    assert!(!favourite_rows(&home().sheet("dev:sensor.hall_sensor_battery").unwrap()).iter().any(|r| r.contains("Place in the row")));

    // A row whose name is taken out of the settings gives its favourites back to the first,
    // and has them again when the name returns.
    tv.set("rows", "Outside");
    assert_eq!(in_row(&refresh_at(now()), PICKS), ["f:light.kitchen_lights", "f:switch.kitchen_plug", "f:sensor.power_consumption"]);
    assert_eq!(press(&format!("pick_row:switch.kitchen_plug:{}", pick_row_key("Energy"))).err().as_deref(), Some(OUT_OF_DATE));
    tv.set("rows", "Energy\nOutside");
    assert_eq!(in_row(&refresh_at(now()), &energy), ["f:switch.kitchen_plug", "f:sensor.power_consumption"]);

    // Back to the first row, and out altogether, which forgets its row.
    assert_eq!(press("pick_row:switch.kitchen_plug:").unwrap().say.as_deref(), Some("Moved to Favourites"));
    assert!(press("pick_off:sensor.power_consumption").is_ok());
    let places: BTreeMap<String, String> = serde_json::from_slice(&tv.kept(PLACES_KEY).unwrap()).unwrap();
    assert_eq!(places.into_iter().collect::<Vec<_>>(), [("sensor.hall_sensor_battery".to_string(), "Outside".to_string())]);
    for wrong in ["pick_row:switch.kitchen_plug:zz", "pick_row:switch.kitchen_plug", "pick_row:switch.kitchen_plug:abcd", "pick_row:light.not_one:"] {
        assert_eq!(press(wrong).err().as_deref(), Some(OUT_OF_DATE), "{wrong}");
    }
    // None of it asked Home Assistant for more than the seven refreshes read.
    assert_eq!(tv.requests()[asked..].iter().map(|r| r.url.trim_start_matches(BASE)).collect::<Vec<_>>(), ["/api/states", "/api/config", "/api/template", "/api/states", "/api/states", "/api/states", "/api/states", "/api/states", "/api/states"]);

    // With no rows named there is nothing to choose between.
    tv.set("rows", "");
    assert!(!favourite_rows(&home().sheet("dev:switch.kitchen_plug").unwrap()).iter().any(|r| r.starts_with("Open | Row")));
    assert!(<HomeAssistant as sdk::Plugin>::sheet("favrow:switch.kitchen_plug").is_err());
    assert_eq!(in_row(&refresh_at(now()), PICKS).len(), 3);
}

#[test]
fn a_thing_wears_the_icon_the_person_chose_where_lounge_has_its_like() {
    let with = |id: &str, icon: &str, class: &str| glyph(&sensor(id, "on", &format!(r#","icon":"{icon}","device_class":"{class}""#)));
    // A sensor takes whatever was chosen for it.
    for (icon, drawn) in [
        ("mdi:solar-power", "bolt"),
        ("mdi:lightning-bolt-outline", "bolt"),
        ("mdi:home-battery", "battery"),
        ("mdi:water-percent", "humidity"),
        ("mdi:water-boiler", "thermostat"),
        ("mdi:pump", "drop"),
        ("mdi:water", "drop"),
        ("mdi:lightbulb-group", "light"),
        ("mdi:clock-outline", "clock"),
        ("mdi:window-shutter", "blind"),
        ("mdi:window-closed", "window"),
        ("mdi:speedometer", "gauge"),
    ] {
        assert_eq!(with("sensor.a", icon, "pressure"), drawn, "{icon}");
        assert!(sdk::GLYPHS.contains(&drawn));
    }
    // One Lounge has no like of, or that is no Material Design icon, leaves the kind to say.
    assert_eq!([with("sensor.a", "mdi:unicorn", "power"), with("sensor.a", "phu:bulb", "power"), with("sensor.a", "", "power")], ["bolt", "bolt", "bolt"]);
    // A name only counts by its whole words, so a pumpkin is no pump and an alarm light no clock.
    assert_eq!([with("sensor.a", "mdi:pumpkin", "power"), with("sensor.a", "mdi:alarm-light", "power"), with("sensor.a", "mdi:fire-alert", "power"), with("sensor.a", "mdi:fanfare", "power")], ["bolt"; 4]);
    assert_eq!([with("sensor.a", "mdi:flashlight", ""), with("sensor.a", "mdi:lamps", ""), with("sensor.a", "mdi:flash-outline", ""), with("sensor.a", "mdi:pump-off", "")], ["light", "light", "bolt", "drop"]);
    // What warns of smoke or gas keeps its own glyph whatever was chosen.
    assert_eq!([with("binary_sensor.a", "mdi:fireplace", "smoke"), with("binary_sensor.a", "mdi:water", "gas"), with("binary_sensor.a", "mdi:water", "moisture")], ["smoke", "smoke", "drop"]);
    // A switch may become another thing that switches, and nothing else.
    assert_eq!([with("switch.a", "mdi:lightbulb", ""), with("switch.a", "mdi:fan", ""), with("input_boolean.a", "mdi:ceiling-light", "")], ["light", "fan", "light"]);
    assert_eq!([with("switch.a", "mdi:pump", ""), with("switch.a", "mdi:lock", ""), with("input_boolean.a", "mdi:shield-home", "")], ["plug", "plug", "toggle"]);
    // What already says what it is keeps its glyph.
    assert_eq!([with("light.a", "mdi:fan", ""), with("lock.a", "mdi:lightbulb", ""), with("cover.a", "mdi:lightbulb", "blind"), with("scene.a", "mdi:lightbulb", "")], ["light", "lock", "blind", "scene"]);
    // The icon is read with the rest of a state, by the list and by the template.
    assert!(ATTRIBUTES.contains(&"icon") && SENSOR_ATTRIBUTES.contains(&"icon"));
    let listed = r#"[{"entity_id":"switch.porch","state":"on","attributes":{"friendly_name":"Porch","icon":"mdi:lightbulb-outline"}}]"#;
    let home = Home::build(read_states(listed).unwrap(), &Registry::default(), None, &Options { picks: vec!["switch.porch".into()], ..Default::default() }, now());
    assert_eq!(home.picks_row()[0].glyph.as_deref(), Some("light"));
    // The glyphs a switch may take are the ones the TV takes a press to switch, as its own code lists them.
    let tv = std::fs::read_to_string(format!("{}/../../android/feature/home/src/main/kotlin/tv/lounge/feature/home/tv/AtHome.kt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let list = tv.lines().find(|line| line.contains("val SWITCHED = setOf(")).expect("the TV's list of what a press switches");
    let mut on_tv: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
    let mut here = SWITCHED.to_vec();
    on_tv.sort_unstable();
    here.sort_unstable();
    assert_eq!(here, on_tv);
}

#[test]
fn a_date_or_a_time_reads_as_the_tv_s_clock_has_it() {
    let tv = tv();
    // An hour ahead of UTC, so three minutes past five on the afternoon of the 20th.
    tv.utc_offset(60).clock_24h(true);
    let at = |state: &str| line(&sensor("sensor.a", state, r#","device_class":"timestamp""#), false);
    for (state, said) in [
        ("2026-11-20T15:00:00+00:00", "16:00"),
        ("2026-11-20T07:05:09.123456+00:00", "08:05"),
        // Half past eleven at night in UTC is already today here.
        ("2026-11-19T23:30:00+00:00", "00:30"),
        ("2026-11-21T06:30:00+00:00", "Tomorrow, 07:30"),
        ("2026-11-19T20:00:00+00:00", "Yesterday, 21:00"),
        ("2026-12-24T10:00:00+00:00", "2026-12-24, 11:00"),
        ("2024-02-29T12:00:00+00:00", "2024-02-29, 13:00"),
        ("1999-12-31T23:59:59+00:00", "2000-01-01, 00:59"),
        ("2026-11-20T18:00:00+02:00", "17:00"),
        ("unknown", "Unknown"),
        ("not a time", "Not a time"),
    ] {
        assert_eq!(at(state), said, "{state}");
    }
    tv.clock_24h(false);
    assert_eq!([at("2026-11-20T15:00:00+00:00"), at("2026-11-20T07:05:00+00:00"), at("2026-11-19T23:30:00+00:00"), at("2026-11-20T11:10:00+00:00")], ["4:00 pm", "8:05 am", "12:30 am", "12:10 pm"]);
    assert_eq!(at("2026-11-21T06:30:00+00:00"), "Tomorrow, 7:30 am");
    let in_chinese = sdk::words::in_language("zh-CN", &[<HomeAssistant as sdk::Plugin>::locales()], || at("2026-11-21T06:30:00+00:00"));
    assert_eq!(in_chinese, "明天上午 7:30");
    let on = |state: &str| line(&sensor("sensor.a", state, r#","device_class":"date""#), false);
    assert_eq!([on("2026-11-20"), on("2026-11-21"), on("2026-11-19"), on("2027-01-05"), on("unknown"), on("soon")], ["Today", "Tomorrow", "Yesterday", "2027-01-05", "Unknown", "Soon"]);
    // After a room's name and a comma the day is said in small letters.
    let after = |state: &str, class: &str| line_after(&sensor("sensor.a", state, &format!(r#","device_class":"{class}""#)), false);
    assert_eq!([after("2026-11-21T06:30:00+00:00", "timestamp"), after("2026-11-19T20:00:00+00:00", "timestamp"), after("2026-11-20", "date"), after("2026-11-21", "date"), after("2026-11-19", "date")], ["tomorrow, 7:30 am", "yesterday, 9:00 pm", "today", "tomorrow", "yesterday"]);
    // When a device started is a moment like any other.
    assert_eq!((line(&sensor("sensor.a", "2026-11-20T07:05:09+00:00", r#","device_class":"uptime""#), false), glyph(&sensor("sensor.a", "x", r#","device_class":"uptime""#))), ("8:05 am".to_string(), "clock"));
    // Behind UTC, two in the morning there is still the evening before here.
    tv.utc_offset(-300).clock_24h(true);
    assert_eq!([at("2026-11-20T02:00:00+00:00"), at("2026-11-20T16:00:00+00:00"), on("2026-11-20")], ["Yesterday, 21:00", "11:00", "Today"]);
    // A moment past the next change of the clocks is told by the clock as it will be then.
    tv.utc_offset(60).next_utc_offset(sdk::epoch_ms(2026, 11, 21, 1, 0, 0, 0), 0);
    assert_eq!([at("2026-11-21T00:30:00+00:00"), at("2026-11-21T06:30:00+00:00")], ["Tomorrow, 01:30", "Tomorrow, 06:30"]);
    tv.clock_24h(false);
    // Each has a clock for its glyph, and a tile that leads with the reading.
    let dawn = r#"[{"entity_id":"sensor.next_dawn","state":"2026-11-21T06:30:00+00:00","attributes":{"device_class":"timestamp","friendly_name":"Next dawn"}}]"#;
    let mut found = Found::keeping(vec!["sensor.next_dawn".into()]);
    found.take(dawn).unwrap();
    let home = Home::build(found.entities, &Registry::default(), None, &Options { picks: vec!["sensor.next_dawn".into()], ..Default::default() }, now());
    let tile = &home.picks_row()[0];
    assert_eq!((tile.title.as_str(), tile.subtitle.as_deref(), tile.glyph.as_deref()), ("Tomorrow, 6:30 am", Some("Next dawn"), Some("clock")));
}
