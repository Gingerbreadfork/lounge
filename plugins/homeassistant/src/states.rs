//! What Home Assistant says.

use super::*;

/// One state as it arrives. The attributes are read only for a kind the plugin shows.
#[derive(Deserialize)]
pub(crate) struct Raw<'a> {
    #[serde(borrow)]
    pub(crate) entity_id: Cow<'a, str>,
    #[serde(borrow)]
    state: Cow<'a, str>,
    #[serde(borrow, default)]
    pub(crate) attributes: Option<&'a RawValue>,
    #[serde(borrow, default)]
    last_changed: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    last_updated: Option<Cow<'a, str>>,
}

#[derive(Deserialize, Default)]
pub(crate) struct Config {
    #[serde(default)]
    pub(crate) unit_system: Units,
    /// "RUNNING" once everything has loaded.
    #[serde(default)]
    pub(crate) state: String,
    #[serde(default)]
    pub(crate) location_name: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct Units {
    #[serde(default)]
    pub(crate) temperature: String,
}

/// The kinds of thing the plugin reads, in the order a room lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Domain {
    Scene,
    Script,
    Light,
    Cover,
    Climate,
    Humidifier,
    WaterHeater,
    Fan,
    Media,
    Switch,
    Toggle,
    Lock,
    Vacuum,
    Alarm,
    Camera,
    Person,
    Weather,
    BinarySensor,
    Sensor,
}

impl Domain {
    pub(crate) fn of(entity: &str) -> Option<Domain> {
        Some(match entity.split_once('.')?.0 {
            "scene" => Domain::Scene,
            "script" => Domain::Script,
            "light" => Domain::Light,
            "cover" => Domain::Cover,
            "climate" => Domain::Climate,
            "fan" => Domain::Fan,
            "media_player" => Domain::Media,
            "switch" => Domain::Switch,
            "input_boolean" => Domain::Toggle,
            "lock" => Domain::Lock,
            "vacuum" => Domain::Vacuum,
            "humidifier" => Domain::Humidifier,
            "water_heater" => Domain::WaterHeater,
            "alarm_control_panel" => Domain::Alarm,
            "camera" => Domain::Camera,
            "person" => Domain::Person,
            "weather" => Domain::Weather,
            "binary_sensor" => Domain::BinarySensor,
            "sensor" => Domain::Sensor,
            _ => return None,
        })
    }

    /// Whether a room lists it among what can be done there.
    pub(crate) fn placed(self) -> bool {
        self <= Domain::Camera
    }

    /// Whether the person may put it among the favourites. A camera has its own row, and people
    /// and the weather are told in the row about the home.
    pub(crate) fn picked(self) -> bool {
        !matches!(self, Domain::Camera | Domain::Person | Domain::Weather)
    }

    /// Whether it gets a tile in its room's row. Scenes come before those, and alarms and
    /// cameras have rows of their own.
    pub(crate) fn tiled(self) -> bool {
        (Domain::Light..=Domain::Vacuum).contains(&self)
    }

    /// What one is called when its own name says no more than its room's.
    pub(crate) fn noun(self) -> String {
        match self {
            Domain::Scene => t!("Scene"),
            Domain::Script => t!("Script"),
            Domain::Light => tc!("device", "Light"),
            Domain::Cover => tc!("device", "Blind"),
            Domain::Climate => tc!("device", "Thermostat"),
            Domain::Fan => tc!("device", "Fan"),
            Domain::Media => tc!("device", "Speaker"),
            Domain::Switch | Domain::Toggle => tc!("device", "Switch"),
            Domain::Lock => tc!("device", "Lock"),
            Domain::Vacuum => tc!("device", "Vacuum"),
            Domain::Humidifier => tc!("device", "Humidifier"),
            Domain::WaterHeater => tc!("device", "Water heater"),
            Domain::Alarm => tc!("device", "Alarm"),
            Domain::Camera => tc!("device", "Camera"),
            Domain::Person => t!("Person"),
            Domain::Weather => t!("Weather"),
            Domain::BinarySensor | Domain::Sensor => tc!("device", "Sensor"),
        }
    }

    /// The heading its rows sit under in a room's sheet, said with `sdk::tr` where it is shown.
    pub(crate) fn heading(self) -> &'static str {
        match self {
            Domain::Scene | Domain::Script => mark!("Scenes"),
            Domain::Light => mark!("Lights"),
            Domain::Cover => mark!("Blinds and doors"),
            Domain::Climate | Domain::Humidifier | Domain::WaterHeater => mark!("Climate"),
            Domain::Fan => mark!("Fans"),
            Domain::Media => mark!("Speakers and TVs"),
            Domain::Switch | Domain::Toggle => mark!("Switches"),
            Domain::Lock => mark!("Locks"),
            Domain::Vacuum => mark!("Vacuums"),
            Domain::Alarm => mark!("Alarm"),
            Domain::Camera => mark!("Cameras"),
            _ => mark!("Sensors"),
        }
    }
}

/// Reads an attribute if it has the shape expected, and leaves it out otherwise.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(deserializer: D) -> Result<Option<T>, D::Error> {
    let raw: &RawValue = Deserialize::deserialize(deserializer)?;
    Ok(serde_json::from_str(raw.get()).ok())
}

/// Declares the attributes kept from a state. One of an unexpected shape is left out so the
/// rest still read, and none is written while it is absent.
macro_rules! attributes {
    ($($name:ident: $kind:ty,)*) => {
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        pub(crate) struct Attributes {
            $(#[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
            pub(crate) $name: Option<$kind>,)*
        }

        /// The names of those attributes, as the states template is given them.
        pub(crate) const ATTRIBUTES: &[&str] = &[$(stringify!($name)),*];
    };
}

attributes! {
    friendly_name: String,
    device_class: String,
    unit_of_measurement: String,
    icon: String,
    supported_features: u32,
    restored: bool,
    entity_id: Vec<String>,
    is_hue_group: bool,
    brightness: f64,
    rgb_color: [u8; 3],
    color_temp_kelvin: f64,
    min_color_temp_kelvin: f64,
    max_color_temp_kelvin: f64,
    supported_color_modes: Vec<String>,
    percentage: f64,
    percentage_step: f64,
    oscillating: bool,
    preset_mode: String,
    preset_modes: Vec<String>,
    current_position: f64,
    current_tilt_position: f64,
    code_format: String,
    code_arm_required: bool,
    current_temperature: f64,
    temperature: f64,
    target_temp_low: f64,
    target_temp_high: f64,
    target_temp_step: f64,
    min_temp: f64,
    max_temp: f64,
    hvac_action: String,
    hvac_modes: Vec<String>,
    fan_mode: String,
    fan_modes: Vec<String>,
    operation_mode: String,
    operation_list: Vec<String>,
    away_mode: String,
    humidity: f64,
    current_humidity: f64,
    min_humidity: f64,
    max_humidity: f64,
    mode: String,
    available_modes: Vec<String>,
    media_title: String,
    volume_level: f64,
    is_volume_muted: bool,
    source: String,
    source_list: Vec<String>,
    fan_speed: String,
    fan_speed_list: Vec<String>,
    access_token: String,
    temperature_unit: String,
}

/// One thing in the home, with what the plugin reads of it. This is also what is kept between
/// calls, so sheets and search need no request.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entity {
    pub(crate) id: String,
    pub(crate) state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) changed_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) updated_ms: Option<i64>,
    #[serde(default)]
    pub(crate) a: Attributes,
}

pub(crate) const SMOKE: [&str; 3] = ["smoke", "gas", "carbon_monoxide"];
pub(crate) const OPENINGS: [&str; 4] = ["door", "window", "garage_door", "opening"];
pub(crate) const READ_OF_SENSORS: [&str; 3] = ["battery", "temperature", "humidity"];

impl Entity {
    /// The state as the plugin keeps it, or nothing for a kind it does not show. A sensor is
    /// kept only for the classes the plugin reads, and a thing only once it has loaded, unless
    /// `asked` says the person asked for this one by name.
    pub(crate) fn read(raw: Raw, asked: bool) -> Option<Entity> {
        /// A sensor's class alone, read first since most sensors are of no class the plugin shows.
        #[derive(Deserialize)]
        struct Class<'a> {
            #[serde(borrow, default)]
            device_class: Option<Cow<'a, str>>,
        }
        let domain = Domain::of(&raw.entity_id)?;
        if !asked && matches!(domain, Domain::Sensor | Domain::BinarySensor) {
            let class = raw.attributes.and_then(|a| serde_json::from_str::<Class>(a.get()).ok()).and_then(|c| c.device_class).unwrap_or_default();
            let read = if domain == Domain::Sensor { READ_OF_SENSORS.contains(&&*class) } else { SMOKE.contains(&&*class) || OPENINGS.contains(&&*class) || class == "moisture" };
            if !read {
                return None;
            }
        }
        let a: Attributes = raw.attributes.and_then(|a| serde_json::from_str(a.get()).ok()).unwrap_or_default();
        // Home Assistant lists as restored a thing it remembers and has not loaded, which the
        // home leaves out. One the person asked for is kept, and says it does not respond.
        if a.restored == Some(true) && !asked {
            return None;
        }
        let time = |text: Option<Cow<str>>| text.and_then(|t| sdk::parse_iso8601(&t));
        Some(Entity { id: raw.entity_id.into_owned(), state: raw.state.into_owned(), changed_ms: time(raw.last_changed), updated_ms: time(raw.last_updated), a })
    }

    /// Only things of a kind the plugin shows are ever kept, so this always finds one.
    pub(crate) fn domain(&self) -> Domain {
        Domain::of(&self.id).unwrap_or(Domain::Sensor)
    }

    /// The name people gave it, tidied, or one made from its id.
    pub(crate) fn name(&self) -> String {
        let given = self.a.friendly_name.as_deref().map(tidy_name).filter(|n| !n.is_empty());
        given.unwrap_or_else(|| name_from_id(&self.id))
    }

    pub(crate) fn class(&self) -> &str {
        self.a.device_class.as_deref().unwrap_or("")
    }

    pub(crate) fn unavailable(&self) -> bool {
        self.state == "unavailable"
    }

    pub(crate) fn known(&self) -> bool {
        !matches!(self.state.as_str(), "unavailable" | "unknown" | "")
    }

    /// Whether the thing is doing what its kind does: lit, open, unlocked, playing, armed.
    pub(crate) fn is_on(&self) -> bool {
        let state = self.state.as_str();
        match self.domain() {
            Domain::Cover => self.known() && state != "closed",
            Domain::Lock => self.known() && state != "locked",
            Domain::Climate => matches!(self.a.hvac_action.as_deref(), Some("heating" | "preheating" | "cooling")),
            Domain::Media => matches!(state, "playing" | "buffering"),
            Domain::Vacuum => matches!(state, "cleaning" | "returning"),
            Domain::Alarm => self.known() && state != "disarmed",
            Domain::WaterHeater => self.known() && state != "off",
            Domain::Person => state == "home",
            Domain::Scene | Domain::Camera | Domain::Weather | Domain::Sensor => false,
            _ => state == "on",
        }
    }

    /// Whether Home Assistant says it supports the feature with this bit, when it says at all.
    pub(crate) fn supports(&self, bit: u32) -> bool {
        self.a.supported_features.is_none_or(|features| features & bit != 0)
    }

    /// A light that stands for several others.
    pub(crate) fn is_group(&self) -> bool {
        self.domain() == Domain::Light && (self.a.entity_id.as_ref().is_some_and(|members| !members.is_empty()) || self.a.is_hue_group == Some(true))
    }

    fn modes(&self) -> &[String] {
        self.a.supported_color_modes.as_deref().unwrap_or(&[])
    }

    pub(crate) fn dimmable(&self) -> bool {
        if self.a.supported_color_modes.is_none() {
            return self.a.brightness.is_some();
        }
        self.modes().iter().any(|mode| mode != "onoff")
    }

    pub(crate) fn takes_warmth(&self) -> bool {
        self.modes().iter().any(|mode| mode == "color_temp")
    }

    pub(crate) fn takes_colour(&self) -> bool {
        self.modes().iter().any(|mode| matches!(mode.as_str(), "hs" | "xy" | "rgb" | "rgbw" | "rgbww"))
    }

    /// A cover that lets people or cars through, which never moves on one press.
    pub(crate) fn garage_like(&self) -> bool {
        match self.class() {
            "garage" | "gate" | "door" => true,
            "" => {
                let named = format!("{} {}", self.id, self.name()).to_lowercase();
                named.contains("garage") || named.contains("gate")
            }
            _ => false,
        }
    }

    /// Whether moving this cover should take more than one press: it lets people or cars through,
    /// or Home Assistant does not say what it is. Only a blind has slats to tilt.
    pub(crate) fn may_let_in(&self) -> bool {
        self.garage_like() || (self.class().is_empty() && self.a.current_tilt_position.is_none())
    }

    /// Whether a cover cannot be told to stand open: it is closed, or does not say how it stands.
    pub(crate) fn shut(&self) -> bool {
        !self.is_on() || self.a.current_position.is_some_and(|position| position <= 0.0)
    }

    /// Whether a lock or an alarm asks for a code, which a remote cannot give.
    pub(crate) fn needs_code(&self) -> bool {
        self.a.code_format.as_deref().is_some_and(|format| !format.is_empty() && format != "no_code")
    }

    /// The state as a number, as a sensor gives a level or a temperature.
    pub(crate) fn number(&self) -> Option<f64> {
        self.state.trim().parse::<f64>().ok().filter(|n| n.is_finite())
    }
}

pub(crate) fn read_states(body: &str) -> Result<Vec<Entity>, String> {
    let mut found = Found::default();
    found.take(body)?;
    Ok(found.entities)
}

/// The states read so far that the plugin keeps, and the conversation agents among them. A
/// home with more things than [THINGS_MOST] is read without its sensors.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub(crate) entities: Vec<Entity>,
    pub(crate) agents: Vec<Agent>,
    /// Whether the sensors are left out to make room for the rest.
    pub(crate) lean: bool,
    /// Whether there were more things than can be held even without the sensors.
    pub(crate) over: bool,
    /// The person's favourites, which are kept whatever their class and however large the home.
    picks: HashSet<String>,
    /// How many of `entities` are favourites, which do not count towards [THINGS_MOST].
    picked: usize,
}

impl Found {
    pub(crate) fn keeping(picks: Vec<String>) -> Found {
        Found { picks: picks.into_iter().collect(), ..Default::default() }
    }

    /// Takes in the states in `body`, and says how many states it held.
    pub(crate) fn take(&mut self, body: &str) -> Result<usize, String> {
        let mut held = 0;
        sdk::for_each_in_array::<Raw>(body, |raw| {
            held += 1;
            let picked = self.picks.contains(&*raw.entity_id);
            match Agent::read(&raw) {
                Some(agent) => self.agents.push(agent),
                None if self.over || (self.lean && !picked && Domain::of(&raw.entity_id) == Some(Domain::Sensor)) => {}
                None => {
                    if let Some(entity) = Entity::read(raw, picked) {
                        self.keep(entity);
                    }
                }
            }
        })?;
        Ok(held)
    }

    /// Holds `entity`. With too many things the sensors are let go, and past that nothing more
    /// is held.
    fn keep(&mut self, entity: Entity) {
        // The favourites are few enough to hold past the limit.
        if self.picks.contains(&entity.id) {
            self.picked += 1;
            self.entities.push(entity);
            return;
        }
        if self.entities.len() - self.picked >= THINGS_MOST && !self.lean {
            self.lean = true;
            self.entities.retain(|e| e.domain() != Domain::Sensor || self.picks.contains(&e.id));
            if entity.domain() == Domain::Sensor {
                return;
            }
        }
        if self.entities.len() - self.picked >= THINGS_MOST {
            self.over = true;
            return;
        }
        self.entities.push(entity);
    }
}

/// What the plugin last read, kept so sheets and search need no request. A large home's states
/// are more than one stored value holds, so they are kept as several lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Snap {
    pub(crate) at_ms: i64,
    pub(crate) entities: Vec<Entity>,
    /// How many lists the states were read from, so a shorter save leaves none behind.
    pub(crate) parts: usize,
    /// The things a press changed that have not said how they stand, which is never stored here.
    pub(crate) doubted: Vec<String>,
}

/// What is stored under the snapshot's own key: when it was read, and how many lists hold it.
#[derive(Serialize, Deserialize)]
struct Kept {
    at_ms: i64,
    parts: usize,
    /// A sum of each list as stored, so a list that has not changed is not written again.
    #[serde(default)]
    sums: Vec<String>,
}

impl Kept {
    fn load() -> Option<Kept> {
        host::kv_get(SNAP_KEY).and_then(|v| serde_json::from_slice(&v).ok())
    }
}

/// Whether list `part` is already stored as it is now.
pub(crate) fn unchanged(stored: &[String], sums: &[String], part: usize) -> bool {
    stored.get(part).is_some_and(|sum| Some(sum) == sums.get(part))
}

pub(crate) fn part_key(part: usize) -> String {
    format!("{SNAP_KEY}:{part}")
}

/// Puts the states of `found` in `entities`, each in place of what was read of that thing before.
fn take_in(entities: &mut Vec<Entity>, found: Vec<Entity>) {
    for new in found {
        match entities.iter_mut().find(|e| e.id == new.id) {
            Some(old) => *old = new,
            None => entities.push(new),
        }
    }
}

/// What a press changed without hearing from Home Assistant how it stands now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Doubt<'a> {
    Nothing,
    One(&'a str),
    /// More than is worth reading one at a time.
    Many,
}

/// What presses and single readings have found since the last refresh. It is kept apart from
/// the rest, so a press never has to store the whole home again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Recent {
    pub(crate) at_ms: i64,
    /// Whether things were changed that these states do not show yet, too many to name.
    #[serde(default)]
    pub(crate) unsure: bool,
    /// The few things that were changed and have not said how they stand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) doubted: Vec<String>,
    #[serde(default)]
    pub(crate) entities: Vec<Entity>,
}

impl Recent {
    pub(crate) fn load() -> Recent {
        host::kv_get(RECENT_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
    }

    /// These with `found` taken in and `doubt` noted, as of now. What was found a while ago has
    /// been refreshed since. A thing among `found` is out of doubt unless `doubt` names it.
    pub(crate) fn with(self, found: Vec<Entity>, doubt: Doubt, now_ms: i64) -> Recent {
        let mut recent = if (0..RECENT_LASTS_MS).contains(&(now_ms - self.at_ms)) { self } else { Recent::default() };
        recent.doubted.retain(|id| !found.iter().any(|e| e.id == *id));
        take_in(&mut recent.entities, found);
        match doubt {
            Doubt::Nothing => {}
            Doubt::One(id) if recent.doubted.iter().any(|doubted| doubted == id) => {}
            Doubt::One(id) => recent.doubted.push(id.to_string()),
            Doubt::Many => recent.unsure = true,
        }
        // Past a few, one reading of the whole home is the quicker.
        if recent.unsure || recent.doubted.len() > DOUBTED_MOST {
            recent.unsure = true;
            recent.doubted.clear();
        }
        Recent { at_ms: now_ms, ..recent }
    }

    /// As stored. Too many states to hold are left for the next reading to find.
    pub(crate) fn kept(&self) -> Vec<u8> {
        let whole = serde_json::to_vec(self).unwrap_or_default();
        if whole.len() <= KV_ROOM { whole } else { serde_json::to_vec(&Recent { at_ms: self.at_ms, unsure: true, ..Default::default() }).unwrap_or_default() }
    }

    /// What was found that `before` does not hold.
    fn since(&self, before: &[Entity]) -> Vec<Entity> {
        self.entities.iter().filter(|e| !before.contains(e)).cloned().collect()
    }

    /// Clears `taken`, which the stored home has taken in, and leaves what a press has added
    /// since. With `doubt_stands` the doubt in `taken` is kept, for a home that was read while
    /// a press was being stored and may not show what the press did.
    pub(crate) fn forget(taken: &Recent, doubt_stands: bool) {
        let recent = Recent::load();
        if recent != *taken {
            let left = Recent { entities: recent.since(&taken.entities), ..recent };
            host::kv_set(RECENT_KEY, &left.kept());
        } else if doubt_stands && (recent.unsure || !recent.doubted.is_empty()) {
            host::kv_set(RECENT_KEY, &Recent { entities: Vec::new(), ..recent }.kept());
        } else if recent != Recent::default() {
            host::kv_delete(RECENT_KEY);
        }
    }
}

/// What was stored when a reading of the home or a press began. What comes of it is newer than
/// that, whatever the clocks say. Against what was stored since, Home Assistant's dates decide.
pub(crate) struct Before {
    snap: Option<Vec<u8>>,
    recent: Vec<Entity>,
    /// When a press or a single reading last stored what it found.
    recent_at_ms: i64,
}

impl Before {
    pub(crate) fn note() -> Before {
        let recent = Recent::load();
        Before { snap: host::kv_get(SNAP_KEY), recent: recent.entities, recent_at_ms: recent.at_ms }
    }

    /// `found` without the states that a reading stored in the meantime has a later one of.
    fn later(&self, mut found: Vec<Entity>) -> Vec<Entity> {
        if host::kv_get(SNAP_KEY) != self.snap {
            let read = Snap::stored().entities;
            found.retain(|new| !read.iter().any(|e| e.id == new.id && e.updated_ms > new.updated_ms));
        }
        found
    }

    /// Keeps what a press found, except where a reading stored in the meantime is the later one.
    pub(crate) fn add(&self, found: Vec<Entity>, doubt: Doubt, now_ms: i64) {
        host::kv_set(RECENT_KEY, &Recent::load().with(self.later(found), doubt, now_ms).kept());
    }

    /// Keeps what a sheet read of the things in `asked`, which puts them out of doubt. One
    /// that has gone from Home Assistant is not among `read`. A press that stored its own
    /// finding while the sheet was reading is the later word, and its doubt stands.
    pub(crate) fn settle(&self, asked: &[String], read: Vec<Entity>, now_ms: i64) {
        let kept = Recent::load();
        if kept.at_ms != self.recent_at_ms {
            return;
        }
        let mut recent = kept.with(self.later(read), Doubt::Nothing, now_ms);
        recent.doubted.retain(|id| !asked.contains(id));
        host::kv_set(RECENT_KEY, &recent.kept());
    }

    /// Stores the home as just read and returns it, with what a press or another reading has
    /// stored in the meantime where that is the later one.
    pub(crate) fn renew(&self, fresh: Vec<Entity>, now_ms: i64) -> Snap {
        let recent = Recent::load();
        let mut meanwhile = if host::kv_get(SNAP_KEY) == self.snap { Vec::new() } else { Snap::stored().entities };
        meanwhile.extend(recent.since(&self.recent));
        let snap = Snap { parts: Kept::load().map_or(0, |kept| kept.parts), ..Snap::renewed(fresh, meanwhile, now_ms) };
        snap.save();
        Recent::forget(&recent, recent.at_ms != self.recent_at_ms);
        snap
    }
}

impl Snap {
    /// The home as last read, with what has been found since.
    pub(crate) fn load() -> Snap {
        Snap::stored().with(Recent::load())
    }

    /// When the home was last read whole, whatever presses have found since.
    pub(crate) fn read_ms() -> i64 {
        Kept::load().map_or(0, |kept| kept.at_ms)
    }

    pub(crate) fn stored() -> Snap {
        let Some(kept) = Kept::load() else { return Snap::default() };
        Snap::read(kept.at_ms, (0..kept.parts.min(SNAP_PARTS)).map(|part| host::kv_get(&part_key(part)).unwrap_or_default()))
    }

    /// The latest date Home Assistant put on any of these states.
    pub(crate) fn latest_ms(&self) -> Option<i64> {
        self.entities.iter().filter_map(|e| e.updated_ms.max(e.changed_ms)).max()
    }

    /// These states with what presses have found since they were read. A press whose outcome
    /// is not known yet leaves its thing in doubt, for a sheet to read again. With too many in
    /// doubt the states count as old, so a sheet reads them all.
    pub(crate) fn with(mut self, recent: Recent) -> Snap {
        take_in(&mut self.entities, recent.entities);
        if recent.unsure {
            self.at_ms = 0;
        }
        self.doubted = recent.doubted;
        self
    }

    /// The states from the lists they were stored as. With a list missing, none of it is used.
    pub(crate) fn read(at_ms: i64, lists: impl Iterator<Item = Vec<u8>>) -> Snap {
        let mut snap = Snap { at_ms, ..Default::default() };
        for list in lists {
            let Ok(more) = serde_json::from_slice::<Vec<Entity>>(&list) else { return Snap::default() };
            snap.entities.extend(more);
            snap.parts += 1;
        }
        snap
    }

    /// The states just read. `meanwhile` is what was found while they were on their way, and
    /// its state of a thing is used where Home Assistant dates it later.
    pub(crate) fn renewed(fresh: Vec<Entity>, meanwhile: Vec<Entity>, now_ms: i64) -> Snap {
        let mut found: HashMap<String, Entity> = HashMap::new();
        for e in meanwhile {
            if found.get(&e.id).is_none_or(|other| other.updated_ms <= e.updated_ms) {
                found.insert(e.id.clone(), e);
            }
        }
        let mut entities: Vec<Entity> = fresh
            .into_iter()
            .map(|new| match found.remove(&new.id) {
                Some(other) if other.updated_ms > new.updated_ms => other,
                _ => new,
            })
            .collect();
        // The kinds a home shows first come first, so a home too large to keep whole loses its sensors.
        entities.sort_by(|a, b| (a.domain(), &a.id).cmp(&(b.domain(), &b.id)));
        Snap { at_ms: now_ms, entities, ..Default::default() }
    }

    /// The things to read one at a time to settle the doubt about `asked`: each of them, and
    /// with a group or a scene the things it stands for. Nothing comes back when those cannot
    /// be told, as with a script, or are more than is worth reading singly.
    pub(crate) fn to_settle(&self, asked: &[String]) -> Option<Vec<String>> {
        let mut ids: Vec<String> = Vec::new();
        for id in asked {
            let e = self.entities.iter().find(|e| e.id == *id);
            let members = e.and_then(|e| e.a.entity_id.as_deref()).unwrap_or(&[]);
            let untold = match Domain::of(id) {
                Some(Domain::Script) => true,
                Some(Domain::Scene) => members.is_empty(),
                _ => members.is_empty() && e.is_some_and(Entity::is_group),
            };
            if untold {
                return None;
            }
            for one in std::iter::once(id).chain(members.iter().filter(|member| entity_id(member).is_some_and(|member| Domain::of(member).is_some()))) {
                if !ids.contains(one) {
                    ids.push(one.clone());
                }
            }
        }
        (ids.len() <= DOUBTED_MOST).then_some(ids)
    }

    /// Takes in states read after the ones kept.
    pub(crate) fn patch(&mut self, changed: Vec<Entity>) {
        take_in(&mut self.entities, changed);
    }

    /// The states as the lists they are stored as, each small enough for one stored value.
    /// Past [SNAP_PARTS] lists the rest are left out.
    pub(crate) fn lists(&self) -> Vec<Vec<u8>> {
        let mut lists = Vec::new();
        let mut list = vec![b'['];
        for (n, entity) in self.entities.iter().enumerate() {
            let Ok(one) = serde_json::to_vec(entity) else { continue };
            if list.len() > 1 && list.len() + one.len() + 2 > KV_ROOM {
                list.push(b']');
                lists.push(std::mem::replace(&mut list, vec![b'[']));
                if lists.len() == SNAP_PARTS {
                    sdk::warn!("the home is too large to keep whole, so sheets and search know its first {n} things");
                    return lists;
                }
            }
            if list.len() > 1 {
                list.push(b',');
            }
            list.extend(one);
        }
        list.push(b']');
        lists.push(list);
        lists
    }

    /// Stores the lists that differ from what is stored, then when they were read. A home
    /// where nothing changed costs one small write.
    pub(crate) fn save(&self) {
        let lists = self.lists();
        let stored = Kept::load().map(|kept| kept.sums).unwrap_or_default();
        let sums: Vec<String> = lists.iter().map(|list| fnv_of(list)).collect();
        for (part, list) in lists.iter().enumerate() {
            if !unchanged(&stored, &sums, part) {
                host::kv_set(&part_key(part), list);
            }
        }
        for part in lists.len()..self.parts {
            host::kv_delete(&part_key(part));
        }
        if let Ok(kept) = serde_json::to_vec(&Kept { at_ms: self.at_ms, parts: lists.len(), sums }) {
            host::kv_set(SNAP_KEY, &kept);
        }
    }
}

/// `value` as JSON that fits the room one stored entry has, cut down with `shrink` until it
/// does. A store that is refused would end the whole call.
pub(crate) fn fitted<T: Serialize>(mut value: T, mut shrink: impl FnMut(&mut T) -> bool) -> Option<Vec<u8>> {
    loop {
        let bytes = serde_json::to_vec(&value).ok()?;
        if bytes.len() <= KV_ROOM {
            return Some(bytes);
        }
        if !shrink(&mut value) {
            return None;
        }
    }
}
