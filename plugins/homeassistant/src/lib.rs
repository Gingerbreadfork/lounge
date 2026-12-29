//! Home Assistant: the lights, scenes, blinds, heating and locks of the room this TV is in, the
//! other rooms, the home's scenes and cameras, and a row that says how things stand around the
//! home. A tile switches the thing it shows, and a sheet at the side adjusts it.
use lounge_plugin_sdk::{
    self as sdk, host, mark, t, tc, tn, Action, Ask, ChatReply, ChatRequest, ChatRole, HttpRequest, HttpResponse, Item, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec,
    Sheet, SheetRow,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

mod server;
mod states;
mod rooms;
mod home;
mod wording;
mod tiles;
mod sheets;
mod presses;
mod search;
mod picks;

use server::*;
use states::*;
use rooms::*;
use home::*;
use wording::*;
use tiles::*;
use sheets::switched;
use presses::*;
use search::*;
use picks::*;

pub struct HomeAssistant;

const SERVICE: &str = "Home Assistant";
/// Asks Home Assistant for its rooms and what is in them, in one answer.
const TEMPLATE: &str = include_str!("registry.jinja");
/// Asks for the rooms alone, for a Home Assistant that turns the first one down.
const PLAIN_TEMPLATE: &str = "{%- set ns = namespace(areas=[]) -%}{%- for a in areas() -%}{%- set ns.areas = ns.areas + [{'id': a, 'name': area_name(a), 'e': area_entities(a) | select('match', dom) | list}] -%}{%- endfor -%}{{ {'areas': ns.areas} | tojson }}";
/// Changes when the template's answer does, so an answer kept from before is asked for again.
const TEMPLATE_VERSION: u32 = 1;
/// The kinds of thing the rooms are asked about, as the template matches their ids.
const KINDS: &str = "(light|switch|input_boolean|fan|cover|lock|climate|media_player|vacuum|scene|script|humidifier|water_heater|alarm_control_panel|camera|binary_sensor|sensor)[.]";
/// The kinds the rooms are asked about when the sensors are asked for by their class.
const KINDS_BUT_SENSORS: &str = "(light|switch|input_boolean|fan|cover|lock|climate|media_player|vacuum|scene|script|humidifier|water_heater|alarm_control_panel|camera)[.]";
/// How Home Assistant words its refusal of a template whose answer is longer than it allows.
const TOO_LONG: &str = "exceeded maximum size";
/// Asks for a page of the states one attribute at a time, for a Home Assistant whose own list fails.
const STATES_TEMPLATE: &str = include_str!("states.jinja");
/// The kinds of thing the states template gives whole, the conversation agents among them. It is
/// told the sensors to give by their class.
const WHOLE_KINDS: &str = "(light|switch|input_boolean|fan|cover|lock|climate|media_player|vacuum|scene|script|humidifier|water_heater|alarm_control_panel|camera|person|weather|conversation)[.]";
/// Matches no entity id, for a page of the states template that is to give sensors alone.
const NO_KIND: &str = "^$";
/// The states in one page, few enough to stay under the size Home Assistant lets a template render.
const PAGE: usize = 200;
/// The pages that bring the most things the plugin holds. One read asks for two more at most,
/// which with the rest of a refresh stays under the 64 requests one call may make.
const PAGES: usize = 40;
/// Most things the plugin holds at once, besides the favourites. Its list of them doubles in
/// size past 8,192, and the memory a plugin is given does not hold that.
const THINGS_MOST: usize = PAGES * PAGE;
const _: () = assert!(THINGS_MOST + PICKS_MOST <= 8_192);
/// The sensors a search looks through, as the states template matches their ids.
const SENSOR_KINDS: &str = "(sensor|binary_sensor)[.]";
/// What a search reads of a sensor it finds.
const SENSOR_ATTRIBUTES: &[&str] = &["friendly_name", "device_class", "unit_of_measurement", "icon"];
/// How long after the home was last read a search still asks the server. Refreshes come
/// oftener than this while the server answers them.
const SEARCH_ASKS_MS: i64 = 6 * 60_000;
/// Most searches in a row that may ask the server without getting to note its answer.
const ASKS_MOST: u32 = 2;
/// How Home Assistant's web server words an answer of 500 for a request it could not finish.
const IN_TROUBLE: &str = "Server got itself in trouble";
/// How Home Assistant's web server words the 403 it gives an address it has banned.
const BANNED: &str = "403: Forbidden";

const HERE_KEY: &str = "here";
/// The rooms given a row of their own, which only a press writes.
const ROWS_KEY: &str = "room_rows";
/// The person's favourites, which only a press writes.
const PICKS_KEY: &str = "picks";
/// The named row each favourite is in, which only a press writes.
const PLACES_KEY: &str = "pick_rows";
const REGISTRY_KEY: &str = "registry";
const SNAP_KEY: &str = "snap";
const RECENT_KEY: &str = "recent";
const REFUSED_KEY: &str = "refused";
const NO_ADMIN_KEY: &str = "no_admin";
const NO_CALLS_KEY: &str = "no_calls";
/// A search's template was refused, which stands until the rooms template is answered.
const NO_FIND_KEY: &str = "no_find";
const LIST_FAILS_KEY: &str = "list_fails";
const LEAN_KEY: &str = "lean";
/// A sum of the settings as the last refresh found them.
const SETTINGS_KEY: &str = "settings";
const SESSION_KEY: &str = "session";
const SAID_KEY: &str = "said";
const SIGN_IN_KEY: &str = "sign_in";
/// The searches that asked the server and have not noted its answer.
const ASKS_KEY: &str = "asks";
/// A sign-in whose user Home Assistant would not let in when its token was last renewed.
const DENIED_KEY: &str = "denied";
/// Room for one stored value, under the 256 KB a key may hold.
const KV_ROOM: usize = 200 * 1024;
/// Most stored values the kept states may take between them.
const SNAP_PARTS: usize = 8;

/// How long the rooms are kept before Home Assistant is asked for them again.
const ROOMS_LAST_MS: i64 = 5 * 60_000;
/// How long a server whose list of states failed is read by the template before the list is
/// tried again, and how long a home with too many things is read without its sensors.
const LIST_FAILS_LAST_MS: i64 = 60 * 60_000;
/// How long a refusal is remembered before Home Assistant is asked once more. Every refusal
/// counts towards a ban of this TV where Home Assistant is set to ban, so this is long.
const REFUSAL_LASTS_MS: i64 = 30 * 24 * 60 * 60_000;
/// How long a sign-in whose user was not let in waits before its first asking again, which is
/// for a user switched off by mistake. Refused again, it waits as long as any other refusal.
const DENIED_LASTS_MS: i64 = 60 * 60_000;
/// How long the kept states serve a sheet before they are read again.
const STATES_LAST_MS: i64 = 45_000;
/// How long what a press found is kept for a refresh to take in.
const RECENT_LASTS_MS: i64 = 2 * 60_000;
/// Most things a sheet reads one at a time because a press left them in doubt.
const DOUBTED_MOST: usize = 3;
/// How long the kept states are fresh enough for a search result to say them.
const SAID_IN_SEARCH_MS: i64 = 60_000;
const READ_TIMEOUT_MS: u32 = 2_500;
const PRESS_TIMEOUT_MS: u32 = 9_000;
const SHEET_TIMEOUT_MS: u32 = 8_000;
/// Short, so a renewal still leaves a press or a sheet time to finish.
const GRANT_TIMEOUT_MS: u32 = 4_000;

const PICKS: &str = "picks";
const HERE: &str = "here";
const ROOMS: &str = "rooms";
const SCENES: &str = "scenes";
const CAMERAS: &str = "cameras";
const AROUND: &str = "around";
/// Tiles the TV shows in one row.
const ROW_TILES: usize = 60;
/// Most rooms that may have a row of their own besides this TV's.
const ROOM_ROWS: usize = 4;
/// Most things the person may put among the favourites.
const PICKS_MOST: usize = 30;
/// Most rows of favourites the person may name.
const PICK_ROWS_MOST: usize = 6;
/// Scenes that come before the lights in the room's row.
const SCENES_FIRST: usize = 8;
const CAMERA_TILES: usize = 20;
/// Rows the TV keeps of one sheet.
const SHEET_ROWS: usize = 60;
/// A battery below this many percent is low.
const LOW_BATTERY: f64 = 15.0;

const REFUSED: &str = mark!("Home Assistant didn't accept the access token. Check it in the plugin's settings, or make a new one.");
const SIGNED_OUT: &str = mark!("Home Assistant no longer accepts this TV's sign-in. Refresh the plugin to sign in again.");
const SIGN_IN: &str = mark!("Sign in to Home Assistant on your phone: scan the code on the plugin's page, or tap the link in the phone companion.");
const SIGN_IN_AFTER: &str = mark!("Sign in there as you do in Home Assistant. This TV carries on by itself.");
const NO_COMPANION: &str = mark!("To sign in on your phone, turn on Phone companion in Lounge's settings. Or paste an access token in this plugin's settings.");
const BLOCKED: &str = mark!("Home Assistant has blocked this TV after too many refused sign-ins. Remove the TV's address from ip_bans.yaml there, then restart Home Assistant.");
const NOT_LET_IN: &str = mark!("Home Assistant doesn't let this TV's user sign in. Check there, under Settings, People, that the user is active and may sign in from this TV's network, then sign in again on your phone.");
const NOT_LET_IN_NO_COMPANION: &str = mark!("Home Assistant doesn't let this TV's user sign in. Check the user there, under Settings, People, then turn on Phone companion in Lounge's settings and sign in again on your phone.");
const NOT_ALLOWED: &str = mark!("Home Assistant lets this access token read the home but not control it. Use an administrator's token in the plugin's settings.");
const TOO_LARGE: &str = mark!("Home Assistant's list of devices is larger than the 8 MB a plugin may read at once. Connect as an administrator and this plugin reads it in parts.");
const TOO_MANY: &str = mark!("Home Assistant has more lights, switches and other devices than this plugin can hold, so it can't show a home that large yet.");
const TOO_MANY_FOR_LABEL: &str = mark!("Home Assistant has too many devices in its areas to say which carry a label. Clear the label in the plugin's settings to see the home without rooms.");
const NO_LABELS: &str = mark!("Labels need Home Assistant 2024.4 or newer. Clear the label in the plugin's settings, or update Home Assistant.");
const LABELS_NEED_ADMIN: &str = mark!("Home Assistant lets only an administrator's access token read labels. Clear the label in the plugin's settings, or use an administrator's token.");
/// The error for a tile whose action this version of the plugin does not know.
const OUT_OF_DATE: &str = mark!("This tile is out of date. Refresh the plugin, then try again.");

fn no_label(label: &str) -> String {
    t!("Home Assistant has no label called {label}. Check the label in the plugin's settings.", label = brief(label))
}

fn cannot_list(base: &str) -> String {
    t!("Home Assistant at {address} can't list its devices while one of them reports something it can't send. Find that device in Home Assistant's log, or connect as an administrator to read around it.", address = sdk::address(base))
}

fn turned_away(base: &str) -> String {
    t!("Home Assistant at {address} turned this TV away with error 403. If a proxy or a firewall stands in front of it, check that it lets this TV through.", address = sdk::address(base))
}

fn still_starting(base: &str) -> String {
    t!("Home Assistant at {address} is still starting. The tiles come back by themselves in a minute.", address = sdk::address(base))
}

fn gone(name: &str) -> String {
    t!("Home Assistant no longer has {name}. If it was renamed there, its tile catches up in a few minutes.", name = brief(name))
}

fn not_responding(name: &str) -> String {
    t!("Home Assistant can't reach {name}. Check its power and connection, then try again.", name = brief(name))
}

fn turned_down(name: &str) -> String {
    t!("Home Assistant turned that down for {name}. Check the device in Home Assistant.", name = brief(name))
}

fn could_not(name: &str) -> String {
    t!("Home Assistant couldn't get {name} to do that. Check the device there, then try again.", name = brief(name))
}

fn still_working(name: &str) -> String {
    t!("Home Assistant is still working on {name}. Look at its tile in a moment.", name = brief(name))
}

/// A name short enough to sit inside a sentence.
fn brief(name: &str) -> String {
    if name.chars().count() > 60 { format!("{}…", name.chars().take(59).collect::<String>().trim_end()) } else { name.to_string() }
}

impl sdk::Plugin for HomeAssistant {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.homeassistant".into(),
            name: "Home Assistant".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Lights, scenes, blinds, heating, locks and cameras from Home Assistant, starting with the room this TV is in."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search, Kind::Assistant],
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 5,
            refresh_seconds: 30,
            rows: vec![
                // Translators: the title of the row of devices and sensors the person chose for the home screen.
                RowSpec { id: PICKS.into(), title: t!("Favourites"), style: RowStyle::Compact },
                RowSpec { id: HERE.into(), title: t!("This room"), style: RowStyle::Compact },
                RowSpec { id: ROOMS.into(), title: t!("Rooms"), style: RowStyle::Compact },
                RowSpec { id: SCENES.into(), title: t!("Scenes"), style: RowStyle::Compact },
                RowSpec { id: CAMERAS.into(), title: t!("Cameras"), style: RowStyle::Landscape },
                RowSpec { id: AROUND.into(), title: t!("Around the home"), style: RowStyle::Compact },
            ],
            settings: vec![
                SettingSpec {
                    key: "server".into(),
                    label: t!("Home Assistant address"),
                    kind: SettingKind::Url,
                    required: true,
                    help: Some(t!("Like http://192.168.0.20:8123 or http://homeassistant.local:8123.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "token".into(),
                    label: t!("Access token"),
                    kind: SettingKind::Password,
                    required: false,
                    help: Some(t!("Leave it empty to sign in on your phone. Or make a long-lived access token in an administrator's Home Assistant profile, under Security, and paste it here.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "label".into(),
                    label: t!("Label"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("Shows only what carries this label in Home Assistant, on an entity, a device or a whole area. Left empty, everything shows.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "rows".into(),
                    label: t!("Rows of favourites"),
                    kind: SettingKind::List,
                    required: false,
                    help: Some(t!("Up to six names with a comma between them, such as Energy, Heating. Each is a row to put favourites in, shown once it holds one.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "scripts".into(),
                    label: t!("Scripts"),
                    kind: SettingKind::Toggle,
                    required: false,
                    help: Some(t!("Adds scripts to the Scenes row. Leave it off when most of yours are parts of automations.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
            ],
            homepage: Some("https://www.home-assistant.io".into()),
            self_signed_servers: true,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: true,
            min_lounge: None,
            icon: None,
            // Only a sign-in made on a phone is kept here. An access token is a setting.
            sign_in_keys: vec![SESSION_KEY.into()],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let options = Options::read();
        options.ask_again_when_changed();
        let server = Server::connect()?;
        let before = Before::note();
        let Found { entities: fresh, agents, lean, .. } = server.states(0)?;
        // A Home Assistant that has just restarted lists only some of its things at first.
        if fresh.len() * 2 < Snap::stored().entities.len() && !server.running() {
            return Err(still_starting(&server.base));
        }
        Agents::keep(agents);
        let (registry, asked) = Registry::current(&server, &options, &fresh, ctx.now_ms)?;
        let chosen = host::kv_get_string(HERE_KEY);
        let here = chosen.clone().filter(|area| registry.has(area));
        // A room that has gone from Home Assistant is forgotten once its rooms have been read again.
        if asked && registry.mode == Mode::Rooms && chosen.is_some() && here.is_none() {
            host::kv_delete(HERE_KEY);
        }
        let snap = before.renew(fresh, ctx.now_ms);
        let home = Home::build(snap.entities, &registry, here.as_deref(), &options, ctx.now_ms).with_rows(&own_rows(), &registry).hiding(host::hidden_rows()).without_sensors(lean).signed_in(&server.auth);
        let mut items = home.items(&server.base);
        sdk::dedup_ids(&mut items);
        // The log says how the home stands when that changes, not on every refresh.
        let line = home.log_line();
        if host::kv_get_string(SAID_KEY).as_deref() != Some(line.as_str()) {
            sdk::info!("{line}");
            host::kv_set(SAID_KEY, line.as_bytes());
        }
        Ok(items)
    }

    /// Rooms, scenes and devices by name, from what the last refresh read, then sensors by
    /// name as Home Assistant has them now. With no one signed in it finds nothing, though the
    /// home as it was last read is still kept.
    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        if !Server::signed_in() {
            return Ok(Vec::new());
        }
        let now_ms = host::now_ms();
        let limit = limit.clamp(1, 50) as usize;
        let options = Options::read();
        let states_ms = Snap::read_ms();
        let snap = Snap::load();
        let fresh = (0..SAID_IN_SEARCH_MS).contains(&(now_ms - snap.at_ms));
        let home = Home::from_kept(snap, now_ms);
        let mut found = home.search(query, limit, fresh);
        // The home keeps few kinds of sensor, so the rest are asked for, once there is enough
        // of a name to go by.
        let query = query.trim().to_lowercase();
        if found.len() < limit
            && query.chars().count() >= 2
            && let Some(server) = Server::at_hand()
        {
            let label = options.label.as_deref();
            let by_template = home.mode != Mode::NoAdmin && home.rooms_sig == Registry::sig(&server, label.unwrap_or(""));
            let read = LastRead { states_ms, rooms_ms: by_template.then_some(home.rooms_ms) };
            let fahrenheit = home.fahrenheit;
            // The home is let go first, since the list of states may be large.
            drop(home);
            // A found sensor says how it stands in words alone. The TV takes a found tile that
            // is on or off for something a press switches.
            found.extend(server.sensors_named(&query, limit - found.len(), label, &read).iter().map(|e| Item { on: None, ..sensor_tile(e, fahrenheit) }));
        }
        // A favourite is found as its own tile on the home, not as a second one.
        for item in found.iter_mut() {
            if let Some(entity) = item.id.strip_prefix("e:").filter(|entity| options.picks.iter().any(|pick| pick == entity)) {
                item.id = format!("f:{entity}");
            }
        }
        Ok(found)
    }

    /// Does what a tile or a sheet row asks, with one call to Home Assistant.
    fn resolve(action: &str) -> Result<Action, String> {
        let unknown = || {
            sdk::warn!("unknown action {action}");
            sdk::tr(OUT_OF_DATE)
        };
        if let Some(agent) = action.strip_prefix("agent:") {
            return choose_agent(agent).ok_or_else(unknown);
        }
        let press = Press::parse(action).ok_or_else(unknown)?;
        let now_ms = host::now_ms();
        if let Press::Here(area) = press {
            return choose_room(&Registry::load().unwrap_or_default(), area).ok_or_else(unknown);
        }
        if let Press::Row(area, on) = press {
            return choose_row(&Registry::load().unwrap_or_default(), area, on).ok_or_else(unknown)?;
        }
        if let Press::Pick(entity, on) = press {
            return choose_pick(entity, on);
        }
        if let Press::Place(entity, by) = press {
            return move_pick(entity, by).ok_or_else(unknown);
        }
        if let Press::PickRow(entity, key) = press {
            return choose_pick_row(entity, key).ok_or_else(unknown);
        }
        let server = Server::connect()?;
        let before = Before::note();
        if !matches!(press, Press::Camera(_)) && server.barred(NO_CALLS_KEY) {
            return Err(sdk::tr(NOT_ALLOWED));
        }
        let fresh = match press.entity().filter(|_| press.reads_first()) {
            Some(id) => {
                // The kept home is read only to name something that has gone from Home Assistant.
                let known = || Snap::load().entities.iter().find(|e| e.id == id).map(Entity::name).unwrap_or_else(|| name_from_id(id));
                let entity = server.state(id)?.ok_or_else(|| gone(&known()))?;
                if entity.unavailable() {
                    return Err(not_responding(&entity.name()));
                }
                Some(entity)
            }
            None => None,
        };
        if let (Press::Camera(_), Some(camera)) = (&press, &fresh) {
            let picture = camera_picture(&server.base, camera, false).ok_or_else(|| not_responding(&camera.name()))?;
            return Ok(Action::live(picture, camera.name()));
        }
        let call = match press {
            Press::AllOff(area) | Press::AllOn(area) => Home::from_kept(Snap::load(), now_ms).all_lights(area, matches!(press, Press::AllOn(_))),
            _ => plan(&press, fresh.as_ref()),
        }
        .ok_or_else(unknown)?;
        let name = fresh.as_ref().map(Entity::name).or_else(|| press.entity().map(name_from_id));
        let changed = server.call(&call, name.as_deref(), fresh.is_some())?;
        let told = changed.iter().find(|e| press.entity() == Some(e.id.as_str())).map(|e| e.state.clone());
        // With no word from it, a thing stands as it did, except that a jam may have been cleared.
        let state = told.clone().or_else(|| fresh.as_ref().map(|e| e.state.clone()).filter(|state| state != "jammed")).unwrap_or_default();
        // A scene or a script answers that it ran, which is no word from the things it changed
        // unless each of them is in the answer too.
        let ran = matches!(press, Press::Scene(_) | Press::Script(_));
        let members = fresh.as_ref().and_then(|e| e.a.entity_id.as_deref()).unwrap_or(&[]);
        let read = |member: &&String| entity_id(member).is_some_and(|member| Domain::of(member).is_some());
        let all_told = !members.is_empty() && members.iter().filter(read).all(|member| changed.iter().any(|e| e.id == *member));
        // A device that has not said what became of it is read again by the next sheet.
        let doubt = match (&told, press.entity()) {
            (Some(_), _) if !ran || all_told => Doubt::Nothing,
            (_, Some(entity)) => Doubt::One(entity),
            (_, None) => Doubt::Many,
        };
        before.add(fresh.into_iter().chain(changed).collect(), doubt, now_ms);
        let say = outcome(&call, name.as_deref().unwrap_or_default(), &state).or(call.say);
        Ok(match say {
            Some(words) => Action::default().said(words),
            None => Action::default(),
        })
    }

    fn sheet(id: &str) -> Result<Sheet, String> {
        let unknown = || {
            sdk::warn!("unknown sheet {id}");
            sdk::tr(OUT_OF_DATE)
        };
        // The agents are as the last refresh found them, so their sheet needs no server.
        if id == AGENT_SHEET {
            return Ok(agent_sheet(&Agents::load()));
        }
        let now_ms = host::now_ms();
        // A favourite that has gone from Home Assistant has nothing there to read, and the
        // list of what a room has for the favourites is the same whatever state things are in.
        if ["gone:", "favs:", "favrow:"].iter().any(|kind| id.starts_with(kind)) {
            return Home::from_kept(Snap::load(), now_ms).sheet(id).ok_or_else(unknown);
        }
        let server = Server::connect()?;
        let mut snap = Snap::load();
        // A list of one device's modes or sources names the device before what is chosen.
        let listed = id.strip_prefix("pick:").map(|rest| rest.split_once(':').map_or(rest, |(entity, _)| entity));
        let whole = |before: Before| Ok::<Snap, String>(before.renew(server.states(SHEET_TIMEOUT_MS)?.entities, now_ms));
        let singly = |ids: &[String]| ids.iter().map(|id| server.state(id)).collect::<Result<Vec<_>, _>>().map(|read| read.into_iter().flatten().collect::<Vec<Entity>>());
        match id.strip_prefix("dev:").or(listed) {
            // One device is always read again, since a lock or a door has to show the truth.
            Some(entity) => {
                let entity = entity_id(entity).ok_or_else(unknown)?;
                let known = snap.entities.iter().find(|e| e.id == entity).map(Entity::name).unwrap_or_else(|| name_from_id(entity));
                // A doubt about it is settled with what it stands for, which a group's sheet lists.
                let asked: Vec<String> = snap.doubted.iter().filter(|doubted| *doubted == entity).cloned().collect();
                match snap.to_settle(&asked) {
                    Some(with) => {
                        let before = (!asked.is_empty()).then(Before::note);
                        let fresh = server.state(entity)?.ok_or_else(|| gone(&known))?;
                        let others: Vec<String> = with.into_iter().filter(|id| id != entity).collect();
                        let read: Vec<Entity> = std::iter::once(fresh).chain(singly(&others)?).collect();
                        snap.patch(read.clone());
                        if let Some(before) = before {
                            before.settle(&asked, read, now_ms);
                        }
                    }
                    // With too much in doubt for this sheet to read, the doubt is left to one
                    // that shows the home.
                    None => snap.patch(vec![server.state(entity)?.ok_or_else(|| gone(&known))?]),
                }
            }
            // The list of rooms is the same whatever state things are in.
            None if id != ROOMS => {
                let fresh = (0..STATES_LAST_MS).contains(&(now_ms - snap.at_ms));
                let asked = std::mem::take(&mut snap.doubted);
                let before = Before::note();
                match snap.to_settle(&asked).filter(|_| fresh) {
                    Some(ids) if ids.is_empty() => {}
                    // What a press left in doubt is all that states read a moment ago may have wrong.
                    Some(ids) => {
                        let read = singly(&ids)?;
                        snap.patch(read.clone());
                        before.settle(&asked, read, now_ms);
                    }
                    None => snap = whole(before)?,
                }
            }
            None => {}
        }
        // A sensor a search found has its sheet, and the lists that open from it, though
        // nothing else of the home shows it.
        let open = id.strip_prefix("dev:").or(listed).and_then(entity_id);
        Home::from_kept_showing(snap, now_ms, open).sheet(id).ok_or_else(unknown)
    }

    /// Hands what the person said to one of Home Assistant's conversation agents, which answers
    /// in words and may switch things there itself.
    fn chat(request: &ChatRequest) -> Result<ChatReply, String> {
        let said: Vec<&str> = request.messages.iter().filter(|m| m.role == ChatRole::User).map(|m| m.text.trim()).filter(|text| !text.is_empty()).collect();
        let Some(words) = said.last().copied() else { return Err(t!("Home Assistant was given nothing to answer.")) };
        let server = Server::connect()?;
        let agents = Agents::load();
        let agent = agents.chosen();
        // A second question carries on the conversation the first one started.
        let before = said.len().checked_sub(2).map(|i| said[i]);
        let talk = Talk::load().filter(|talk| Some(talk.after.as_str()) == before.map(fnv).as_deref() && talk.agent == agent.id);
        let mut body = json!({ "text": words, "agent_id": agent.id });
        if let Some(language) = request.language.as_deref().filter(|l| !l.is_empty()) {
            body["language"] = json!(language);
        }
        if let Some(talk) = &talk {
            body["conversation_id"] = json!(talk.id);
        }
        let path = "/api/conversation/process";
        let response = server.send(&server.request("POST", path, Some(body.to_string()), CHAT_TIMEOUT_MS)).map_err(|failure| match failure {
            Failure::Slow => t!("Home Assistant took too long to answer. Try again in a moment."),
            other => server.explain(other),
        })?;
        match response.status {
            200 => {}
            404 => {
                sdk::warn!("HTTP 404 for {path}");
                return Err(t!("This Home Assistant has no assistant to ask. Add Assist there, under Settings, Voice assistants."));
            }
            status => return Err(server.wrong_status(status, path)),
        }
        let answer = read_answer(&response.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable(SERVICE, &server.base)
        })?;
        match &answer.conversation {
            Some(id) => Talk { id: id.clone(), after: fnv(words), agent: agent.id.clone() }.save(),
            None => host::kv_delete(TALK_KEY),
        }
        // What it could not do is a reason, not an answer, so the screen offers another way.
        if answer.failed {
            sdk::info!("{} could not: {}", agent.name, answer.code.as_deref().unwrap_or("no reason given"));
            return Err(answer.speech);
        }
        Ok(ChatReply { text: answer.speech, calls: Vec::new(), model: Some(agent.name) })
    }
}

sdk::export_plugin!(HomeAssistant);

/// The sheet Ask AI opens for choosing who answers.
const AGENT_SHEET: &str = "model";
/// The agent Home Assistant comes with, which answers when no other is chosen.
const OWN_AGENT: &str = "conversation.home_assistant";
const AGENT_KEY: &str = "agent";
const AGENTS_KEY: &str = "agents";
const TALK_KEY: &str = "talk";
/// An agent with a language model behind it may take this long.
const CHAT_TIMEOUT_MS: u32 = 60_000;

/// One of Home Assistant's conversation agents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Agent {
    id: String,
    name: String,
}

/// The conversation agents Home Assistant had at the last refresh, and the one chosen here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Agents {
    #[serde(default)]
    list: Vec<Agent>,
    #[serde(skip)]
    picked: Option<String>,
}

impl Agents {
    fn load() -> Agents {
        let mut agents: Agents = host::kv_get_string(AGENTS_KEY).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
        agents.picked = host::kv_get_string(AGENT_KEY).filter(|id| !id.is_empty());
        agents
    }

    /// Keeps the agents a refresh found among the states, its own first, writing only a change.
    /// Only a refresh calls this, so the sheet that lists them needs no request.
    fn keep(mut list: Vec<Agent>) {
        list.sort_by(|a, b| (a.id != OWN_AGENT).cmp(&(b.id != OWN_AGENT)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        let Ok(json) = serde_json::to_string(&Agents { list, picked: None }) else { return };
        if host::kv_get_string(AGENTS_KEY).as_deref() != Some(json.as_str()) {
            host::kv_set(AGENTS_KEY, json.as_bytes());
        }
    }

    /// The agent that answers: the one picked while Home Assistant still has it, else its own.
    fn chosen(&self) -> Agent {
        let own = || Agent { id: OWN_AGENT.into(), name: SERVICE.into() };
        match &self.picked {
            Some(id) => self.list.iter().find(|a| &a.id == id).cloned().unwrap_or_else(own),
            None => self.list.iter().find(|a| a.id == OWN_AGENT).cloned().unwrap_or_else(own),
        }
    }
}

impl Agent {
    /// The agent a state stands for, when it is a conversation agent's.
    fn read(raw: &Raw) -> Option<Agent> {
        #[derive(Deserialize)]
        struct Named {
            #[serde(default)]
            friendly_name: Option<String>,
        }
        raw.entity_id.strip_prefix("conversation.").filter(|object| !object.is_empty())?;
        let id = raw.entity_id.to_string();
        let given = raw.attributes.and_then(|a| serde_json::from_str::<Named>(a.get()).ok()).and_then(|a| a.friendly_name);
        let name = given.map(|n| tidy_name(&n)).filter(|n| !n.is_empty()).unwrap_or_else(|| name_from_id(&id));
        Some(Agent { id, name })
    }
}

/// The agents to choose between, the one in use marked.
fn agent_sheet(agents: &Agents) -> Sheet {
    let chosen = agents.chosen();
    let mut rows = vec![SheetRow::group("agents", t!("In Home Assistant"))];
    if agents.list.is_empty() {
        rows.push(SheetRow::text("own", chosen.name.as_str()).value(t!("In use")).on(true));
    }
    for agent in agents.list.iter().take(SHEET_ROWS - 1) {
        let row = SheetRow::press(format!("agent:{}", agent.id), agent.name.as_str(), format!("agent:{}", agent.id));
        rows.push(if agent.id == chosen.id { row.value(t!("In use")).on(true) } else { row });
    }
    Sheet {
        title: t!("Assistant"),
        subtitle: Some(t!("Answers come from {assistant}", assistant = chosen.name)),
        footnote: Some(t!("These are the conversation agents set up in Home Assistant. Each answers by its own rules and switches what Home Assistant lets it.")),
        rows,
    }
}

/// Keeps the agent picked in the sheet, and starts its conversations afresh.
fn choose_agent(id: &str) -> Option<Action> {
    let agents = Agents::load();
    let agent = agents.list.iter().find(|a| a.id == id)?;
    host::kv_set(AGENT_KEY, agent.id.as_bytes());
    host::kv_delete(TALK_KEY);
    Some(Action::default().said(t!("{assistant} answers now.", assistant = agent.name)))
}

/// A conversation under way with an agent: its id, and the words it last answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Talk {
    id: String,
    /// A sum of what the person last said in it.
    after: String,
    agent: String,
}

impl Talk {
    fn load() -> Option<Talk> {
        host::kv_get_string(TALK_KEY).and_then(|json| serde_json::from_str(&json).ok())
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_string(self) {
            host::kv_set(TALK_KEY, json.as_bytes());
        }
    }
}

/// What a conversation agent answered.
#[derive(Clone, Debug, PartialEq)]
struct Answer {
    speech: String,
    /// It could not do or did not understand what was asked.
    failed: bool,
    code: Option<String>,
    conversation: Option<String>,
}

fn read_answer(body: &str) -> Result<Answer, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let response = value.get("response").ok_or("no response in the answer")?;
    let speech = response.pointer("/speech/plain/speech").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or("no speech in the answer")?;
    Ok(Answer {
        speech: speech.to_string(),
        failed: response.get("response_type").and_then(Value::as_str) == Some("error"),
        code: response.pointer("/data/code").and_then(Value::as_str).map(str::to_string),
        conversation: value.get("conversation_id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_string),
    })
}

/// Remembers the room this TV is in, or that it has none. A room with a row of its own gives
/// that row up, since this TV's room has one.
fn choose_room(registry: &Registry, area: &str) -> Option<Action> {
    if area.is_empty() {
        host::kv_delete(HERE_KEY);
        return Some(Action::default().said(t!("This TV has no room")));
    }
    let room = registry.areas.iter().find(|a| a.id == area)?;
    host::kv_set(HERE_KEY, area.as_bytes());
    let rows = own_rows();
    if rows.iter().any(|id| id == area) {
        keep_rows(&rows.into_iter().filter(|id| id != area).collect::<Vec<_>>());
    }
    Some(Action::default().said(t!("This TV is in {room}", room = room.shown_name())))
}

/// Gives a room a row of its own on the home, or takes it away. A room Home Assistant no
/// longer has, or this TV's own, is let go here, so it never holds one of the places.
fn choose_row(registry: &Registry, area: &str, on: bool) -> Option<Result<Action, String>> {
    let room = registry.areas.iter().find(|a| a.id == area)?;
    let here = host::kv_get_string(HERE_KEY).filter(|here| registry.has(here));
    if on && here.as_deref() == Some(area) {
        return None;
    }
    let mut rows: Vec<String> = own_rows().into_iter().filter(|id| registry.has(id) && here.as_ref() != Some(id)).collect();
    if !on {
        rows.retain(|id| id != area);
    } else if !rows.iter().any(|id| id == area) {
        if rows.len() >= ROOM_ROWS {
            return Some(Err(tn!(ROOM_ROWS, "Only {n} room can have its own row on the home screen. Turn it off first.", "Only {n} rooms can have their own row on the home screen. Turn one of them off first.")));
        }
        rows.push(area.to_string());
    }
    keep_rows(&rows);
    let room = room.shown_name();
    Some(Ok(Action::default().said(if on { t!("{room} has its own row on the home screen", room = room) } else { t!("{room} has no row of its own", room = room) })))
}

/// The rooms given a row of their own, by area id, as the presses that chose them left them.
fn own_rows() -> Vec<String> {
    host::kv_get(ROWS_KEY).and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default()
}

fn keep_rows(rows: &[String]) {
    match serde_json::to_vec(rows) {
        Ok(json) if !rows.is_empty() => host::kv_set(ROWS_KEY, &json),
        _ => host::kv_delete(ROWS_KEY),
    }
}

/// The id of a room's own row: its area id after "row:", or a sum of that id where it is too
/// long for a row's id or not plain. It is never a tile's id, since the refresh drops an item
/// whose id came before.
fn row_id(area: &str) -> String {
    const ROW: &str = "row:";
    match area_id(area).filter(|plain| !plain.is_empty() && ROW.len() + plain.len() <= 64) {
        Some(plain) => format!("{ROW}{plain}"),
        None => format!("row~{}", fnv(area)),
    }
}

/// What the person chose in the plugin's settings and on the TV.
#[derive(Clone, Debug, Default, PartialEq)]
struct Options {
    label: Option<String>,
    scripts: bool,
    /// The favourites, which are shown whatever the label says.
    picks: Vec<String>,
    /// The rows named for favourites, and the one each favourite was put in.
    rows: Vec<String>,
    places: BTreeMap<String, String>,
    /// The thing whose sheet is being opened, which is shown for as long.
    open: Option<String>,
}

impl Options {
    fn read() -> Options {
        Options {
            label: host::setting("label").map(|l| l.trim().to_string()).filter(|l| !l.is_empty()),
            scripts: host::setting("scripts").is_some_and(|v| v == "true"),
            picks: picks(),
            rows: pick_row_names(),
            places: pick_places(),
            open: None,
        }
    }

    /// Forgets what Home Assistant refused when one of these has changed since the last
    /// refresh, so that changing a setting asks it once more. A refusal is noted for the
    /// address and token it was given to, so of those only whether there is a token counts,
    /// which lets clearing one and pasting it back ask again.
    fn ask_again_when_changed(&self) {
        let token = host::secret("token").is_some_and(|token| !tidy_token(&token).is_empty());
        let now = fnv(&format!("{}\n{}\n{token}", self.label.as_deref().unwrap_or_default(), self.scripts));
        let before = host::kv_get_string(SETTINGS_KEY);
        if before.as_deref() == Some(now.as_str()) {
            return;
        }
        if before.is_some() {
            [REFUSED_KEY, NO_ADMIN_KEY, NO_CALLS_KEY, DENIED_KEY].into_iter().for_each(host::kv_delete);
        }
        host::kv_set(SETTINGS_KEY, now.as_bytes());
    }
}

#[cfg(test)]
mod tests;
