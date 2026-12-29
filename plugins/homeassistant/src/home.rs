//! The home.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Room {
    pub(crate) id: String,
    pub(crate) name: String,
    /// How warm the room is, by its thermostat or a sensor made to measure rooms.
    pub(crate) temperature: Option<f64>,
}

/// One thing with where it is and what it is called there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Thing {
    pub(crate) e: Entity,
    /// Its place in the home's list of rooms.
    pub(crate) room: Option<usize>,
    /// Its name without the room's, as it reads inside that room.
    pub(crate) name: String,
    /// A switch on a device that is mainly something else, kept off the home.
    pub(crate) extra: bool,
    /// A phone's own sensor, whose battery is its owner's business.
    pub(crate) phone: bool,
}

/// Where a thing goes, worked out before the thing itself is moved there.
struct Place {
    room: Option<usize>,
    name: String,
    extra: bool,
    phone: bool,
    /// Whether nothing shows it but that the person asked for it.
    apart: bool,
}

/// Everything the plugin shows, sorted out: the rooms by name, and each thing in the order a
/// row lists it, which never depends on its state.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Home {
    pub(crate) now_ms: i64,
    pub(crate) mode: Mode,
    pub(crate) fahrenheit: bool,
    pub(crate) home_name: Option<String>,
    pub(crate) rooms: Vec<Room>,
    /// This TV's room, as a place in `rooms`.
    pub(crate) here: Option<usize>,
    /// The other rooms with a row of their own, in the order Home Assistant lists them.
    pub(crate) own: Vec<usize>,
    /// The ids of this plugin's rows the person has hidden in Lounge.
    pub(crate) hidden: Vec<String>,
    /// Whether the sensors were left out because the home has too many things.
    pub(crate) lean: bool,
    /// Whether the sign-in was made on a phone, which has no access token to speak of.
    pub(crate) by_phone: bool,
    /// The person's favourites by entity id, in the order their rows show them.
    pub(crate) picks: Vec<String>,
    /// The rows the person named for favourites, and the one each favourite was put in.
    pub(crate) pick_rows: Vec<String>,
    pub(crate) places: BTreeMap<String, String>,
    pub(crate) things: Vec<Thing>,
    /// What the label or a setting keeps out of the home and the person asked for by name: a
    /// favourite, or the thing whose sheet is open. No row, count or press but those takes
    /// them in.
    pub(crate) apart: Vec<Thing>,
    /// When the rooms were last read with the sign-in that `rooms_sig` stands for.
    pub(crate) rooms_ms: i64,
    pub(crate) rooms_sig: String,
    /// Each room's things as places in `things`, and after the last room those with no room.
    members: Vec<Vec<usize>>,
}

impl Home {
    pub(crate) fn build(entities: Vec<Entity>, registry: &Registry, here: Option<&str>, options: &Options, now_ms: i64) -> Home {
        let mut rooms: Vec<Room> = registry.areas.iter().map(|area| Room { id: area.id.clone(), name: area.shown_name(), temperature: None }).collect();
        rooms.sort_by_key(|room| (room.name.to_lowercase(), room.id.clone()));
        let place: HashMap<&str, usize> = rooms.iter().enumerate().map(|(i, room)| (room.id.as_str(), i)).collect();
        let mut room_of: HashMap<&str, usize> = HashMap::new();
        let mut device_of: HashMap<&str, &Vec<String>> = HashMap::new();
        for area in &registry.areas {
            for entity in &area.e {
                room_of.insert(entity, place[area.id.as_str()]);
            }
            for device in &area.d {
                for entity in device {
                    device_of.insert(entity, device);
                }
            }
        }
        let hidden: HashSet<&str> = registry.hidden.iter().map(String::as_str).collect();
        let labelled: Option<HashSet<&str>> = options.label.as_ref().map(|_| registry.label.iter().map(String::as_str).collect());
        let phones: HashSet<&str> = registry.phones.iter().map(String::as_str).collect();
        let asked_for: HashSet<&str> = options.picks.iter().chain(&options.open).map(String::as_str).collect();
        let by_id: HashMap<&str, &Entity> = entities.iter().map(|e| (e.id.as_str(), e)).collect();

        // First where each thing goes, while the others can still be looked up beside it.
        let mut measured: HashMap<usize, f64> = HashMap::new();
        let mut places: Vec<Option<Place>> = Vec::with_capacity(entities.len());
        for e in &entities {
            let domain = e.domain();
            let id = e.id.as_str();
            let carries_label = labelled.as_ref().is_none_or(|l| l.contains(id));
            // People and the weather are not devices, so a label does not put them away.
            let shown = !hidden.contains(id) && (carries_label || matches!(domain, Domain::Person | Domain::Weather)) && (domain != Domain::Script || options.scripts);
            let mut room = room_of.get(id).copied();
            // A scene made in Home Assistant has no room of its own, so it takes the one all its lights share.
            if room.is_none() && domain == Domain::Scene {
                let mut set = e.a.entity_id.iter().flatten().map(|member| room_of.get(member.as_str()).copied());
                let first = set.next().flatten();
                room = first.filter(|_| set.all(|other| other == first));
            }
            // A helper is shown only once someone has given it a room or the label.
            let shown = shown && !(domain == Domain::Toggle && room.is_none() && labelled.is_none());
            // One that Home Assistant has not loaded is read only for the person's asking.
            let shown = shown && e.a.restored != Some(true);
            // What the person asked for by name is kept, apart from the home when nothing else shows it.
            if !shown && !asked_for.contains(id) {
                places.push(None);
                continue;
            }
            let siblings = || device_of.get(id).into_iter().flat_map(|device| device.iter()).filter(move |other| other.as_str() != id);
            let main = [Domain::Light, Domain::Cover, Domain::Climate, Domain::Media, Domain::Lock, Domain::Vacuum, Domain::Fan, Domain::Camera];
            let extra = domain == Domain::Switch && siblings().any(|other| Domain::of(other).is_some_and(|d| main.contains(&d)));
            // A plug's own thermometer says nothing of the room. One that also reads humidity was made to.
            let reads_humidity = || siblings().any(|other| by_id.get(other.as_str()).is_some_and(|o| o.domain() == Domain::Sensor && o.class() == "humidity"));
            if let (Domain::Sensor, "temperature", Some(room), Some(reading)) = (domain, e.class(), room, e.number())
                && shown
                && reads_humidity()
            {
                measured.entry(room).or_insert(reading);
            }
            let name = short_name(&e.name(), room.map(|i| rooms[i].name.as_str()), e);
            places.push(Some(Place { room, name, extra, phone: phones.contains(id), apart: !shown }));
        }
        drop(by_id);
        let (mut things, mut apart) = (Vec::new(), Vec::new());
        for (e, place) in entities.into_iter().zip(places) {
            if let Some(Place { room, name, extra, phone, apart: kept_apart }) = place {
                if kept_apart { &mut apart } else { &mut things }.push(Thing { e, room, name, extra, phone });
            }
        }
        things.sort_by_cached_key(Thing::order);
        let here = here.and_then(|id| place.get(id).copied());
        // A room is as warm as its first thermostat says, or else as its own sensor does.
        for t in things.iter().filter(|t| t.e.domain() == Domain::Climate) {
            if let (Some(i), Some(reading)) = (t.room, t.e.a.current_temperature) {
                rooms[i].temperature.get_or_insert(reading);
            }
        }
        for (i, reading) in measured {
            rooms[i].temperature.get_or_insert(reading);
        }
        let mut members = vec![Vec::new(); rooms.len() + 1];
        for (n, t) in things.iter().enumerate() {
            members[t.room.unwrap_or(rooms.len())].push(n);
        }
        Home { now_ms, mode: registry.mode, fahrenheit: registry.fahrenheit, home_name: registry.home_name.clone(), rooms, here, own: Vec::new(), hidden: Vec::new(), lean: false, by_phone: false, picks: options.picks.clone(), pick_rows: options.rows.clone(), places: options.places.clone(), things, apart, rooms_ms: registry.at_ms, rooms_sig: registry.sig.clone(), members }
    }

    /// Gives the rooms of `chosen` rows of their own, in the order Home Assistant lists them.
    /// A room Home Assistant no longer has, and this TV's own, are passed over.
    pub(crate) fn with_rows(mut self, chosen: &[String], registry: &Registry) -> Home {
        if self.mode == Mode::Rooms {
            let listed = registry.areas.iter().filter(|area| chosen.contains(&area.id));
            self.own = listed.filter_map(|area| self.rooms.iter().position(|room| room.id == area.id)).filter(|&i| Some(i) != self.here).take(ROOM_ROWS).collect();
        }
        self
    }

    /// Takes note of the rows the person has hidden, whose scenes then stay in the scenes row.
    pub(crate) fn hiding(mut self, hidden: Vec<String>) -> Home {
        self.hidden = hidden;
        self
    }

    /// Takes note that the sensors were left out, which the home then says.
    pub(crate) fn without_sensors(mut self, lean: bool) -> Home {
        self.lean = lean;
        self
    }

    /// Takes note of how the plugin signed in, for words that name a token or do not.
    pub(crate) fn signed_in(mut self, auth: &Auth) -> Home {
        self.by_phone = matches!(auth, Auth::Session(..));
        self
    }

    /// The home as the kept states and the kept layout make it, for a call that reads nothing new.
    pub(crate) fn from_kept(snap: Snap, now_ms: i64) -> Home {
        Home::from_kept_showing(snap, now_ms, None)
    }

    /// The same with the thing `open` shown, for its sheet, though no label or room shows it.
    pub(crate) fn from_kept_showing(snap: Snap, now_ms: i64, open: Option<&str>) -> Home {
        let registry = Registry::load().unwrap_or_default();
        let here = host::kv_get_string(HERE_KEY).filter(|area| registry.has(area));
        let options = Options { open: open.map(str::to_string), ..Options::read() };
        Home::build(snap.entities, &registry, here.as_deref(), &options, now_ms).with_rows(&own_rows(), &registry)
    }

    pub(crate) fn of(&self, domain: Domain) -> impl Iterator<Item = &Thing> {
        self.things.iter().filter(move |t| t.e.domain() == domain)
    }

    /// One thing by its id, among the home's own.
    pub(crate) fn find(&self, entity: &str) -> Option<&Thing> {
        self.things.iter().find(|t| t.e.id == entity)
    }

    /// One thing by its id, whether the home shows it or only the person's asking does.
    pub(crate) fn find_asked(&self, entity: &str) -> Option<&Thing> {
        self.find(entity).or_else(|| self.apart.iter().find(|t| t.e.id == entity))
    }

    pub(crate) fn room_name(&self, t: &Thing) -> Option<&str> {
        t.room.map(|i| self.rooms[i].name.as_str())
    }

    /// The things of one room in their order, or with no room those that have none.
    pub(crate) fn within(&self, room: Option<usize>) -> impl Iterator<Item = &Thing> {
        self.members[room.unwrap_or(self.rooms.len())].iter().map(|&n| &self.things[n])
    }

    /// The devices a room lists, without its scenes and the switches kept under More.
    pub(crate) fn devices(&self, room: Option<usize>) -> impl Iterator<Item = &Thing> {
        self.within(room).filter(|t| t.e.domain().placed() && !t.extra && !matches!(t.e.domain(), Domain::Scene | Domain::Script))
    }

    pub(crate) fn scenes(&self, room: Option<usize>) -> impl Iterator<Item = &Thing> {
        self.within(room).filter(|t| matches!(t.e.domain(), Domain::Scene | Domain::Script))
    }

    /// The lights to count among `things`: each lamp once, so a group is counted only where
    /// there is nothing else.
    pub(crate) fn lamps<'a>(&self, things: impl Iterator<Item = &'a Thing>) -> Vec<&'a Thing> {
        let lights: Vec<&Thing> = things.filter(|t| t.e.domain() == Domain::Light && !t.extra).collect();
        let singles: Vec<&Thing> = lights.iter().copied().filter(|t| !t.e.is_group()).collect();
        if singles.is_empty() { lights } else { singles }
    }

    /// A room in a line: "2 lights on, 21°".
    pub(crate) fn summary(&self, room: Option<usize>) -> String {
        let lamps = self.lamps(self.within(room));
        let lights = (!lamps.is_empty()).then(|| match lamps.iter().filter(|t| t.e.is_on()).count() {
            0 => t!("Lights off"),
            on => tn!(on, "{n} light on", "{n} lights on"),
        });
        let temperature = room.and_then(|i| self.rooms[i].temperature).map(|reading| degrees(reading, self.fahrenheit));
        match (lights, temperature) {
            // Translators: {lights} says how many lights are on, as in "2 lights on", and {temperature} how warm the room is, as in 21°.
            (Some(lights), Some(temperature)) => t!("{lights}, {temperature}", lights = lights, temperature = temperature),
            (Some(only), None) | (None, Some(only)) => only,
            (None, None) => tn!(self.devices(room).count(), "{n} device", "{n} devices"),
        }
    }

    /// The line for the plugin's log: "7 rooms, 41 devices, 5 lights on".
    pub(crate) fn log_line(&self) -> String {
        let devices = self.things.iter().filter(|t| t.e.domain().placed() && !matches!(t.e.domain(), Domain::Scene | Domain::Script)).count();
        let on = self.lamps(self.things.iter()).iter().filter(|t| t.e.is_on()).count();
        let rooms = match self.mode {
            Mode::Rooms => counted(self.rooms.len(), "room"),
            Mode::Flat => "No rooms".to_string(),
            Mode::NoAdmin => "No rooms, which only an administrator may list".to_string(),
            Mode::TooMany => "No rooms, which hold more than Home Assistant lists in one answer".to_string(),
        };
        format!("{rooms}, {}, {} on", counted(devices, "device"), counted(on, "light"))
    }
}

impl Thing {
    /// Where it comes among the others: by kind, a kind's leaders first, then room by room and
    /// by name within the room.
    fn order(&self) -> (Domain, bool, bool, Option<usize>, String, String) {
        let later = match self.e.domain() {
            Domain::Light => !self.e.is_group(),
            // Scenes made in Home Assistant itself come before those an integration brings by the dozen.
            Domain::Scene => self.e.a.entity_id.is_none(),
            _ => false,
        };
        (self.e.domain(), later, self.room.is_none(), self.room, self.name.to_lowercase(), self.e.id.clone())
    }
}
