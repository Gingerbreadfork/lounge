//! Tiles.

use super::*;

/// A tile with a glyph and no state of its own.
pub(crate) fn tile(id: impl Into<String>, title: impl Into<String>, subtitle: Option<String>, glyph: &str) -> Item {
    Item { id: id.into(), title: title.into(), subtitle, glyph: Some(glyph.into()), ..Default::default() }
}

/// Puts tiles in a row in the order given, which the TV keeps by their weights.
pub(crate) fn placed(row: &str, mut tiles: Vec<Item>) -> Vec<Item> {
    tiles.truncate(ROW_TILES);
    let count = tiles.len();
    for (i, tile) in tiles.iter_mut().enumerate() {
        tile.row = Some(row.into());
        tile.weight = (count - i) as i32;
    }
    tiles
}

pub(crate) fn pressing(action: String) -> Action {
    Action { resolve: Some(action), ..Default::default() }
}

pub(crate) fn device_sheet(e: &Entity) -> String {
    format!("dev:{}", e.id)
}

/// A camera's picture as it is now. The address carries the camera's own short-lived token,
/// never the access token.
pub(crate) fn camera_picture(base: &str, camera: &Entity, small: bool) -> Option<String> {
    let token = camera.a.access_token.as_deref().filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric()))?;
    let size = if small { "&width=960&height=540" } else { "" };
    Some(format!("{base}/api/camera_proxy/{}?token={token}{size}", camera.id))
}

/// "#FFA452" for a lamp that is lit in a colour of its own.
pub(crate) fn tint(e: &Entity) -> Option<String> {
    let [r, g, b] = e.a.rgb_color.filter(|_| e.domain() == Domain::Light && e.is_on())?;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

/// What OK does on a thing's tile, and the sheet its menu offers. Anything that lets someone
/// in, or cannot be done in one safe press, opens its sheet.
pub(crate) fn press_of(e: &Entity) -> (Action, Option<String>) {
    let id = &e.id;
    let sheet = device_sheet(e);
    let opens = || (Action::sheet(sheet.clone()), None);
    match e.domain() {
        Domain::Scene => (pressing(format!("scene:{id}")), None),
        Domain::Script => (pressing(format!("script:{id}")), None),
        Domain::Light => (pressing(format!("toggle:{id}")), (e.dimmable() || e.is_group()).then_some(sheet)),
        Domain::Fan | Domain::Humidifier => (pressing(format!("toggle:{id}")), Some(sheet)),
        Domain::Switch | Domain::Toggle => (pressing(format!("toggle:{id}")), None),
        Domain::Cover if e.may_let_in() => opens(),
        Domain::Cover => (pressing(format!("cover:{id}:toggle")), Some(sheet)),
        Domain::Lock if e.state == "unlocked" && !e.needs_code() => (pressing(format!("lock:{id}")), Some(sheet)),
        Domain::Media => (pressing(format!("media:{id}:play_pause")), Some(sheet)),
        Domain::Vacuum => (pressing(format!("vacuum:{id}:{}", if e.state == "cleaning" { "pause" } else { "start" })), Some(sheet)),
        Domain::Camera => (Action { title: Some(e.name()), ..pressing(format!("camera:{id}")) }, None),
        Domain::Lock | Domain::Climate | Domain::WaterHeater | Domain::Alarm => opens(),
        Domain::Person | Domain::Weather | Domain::BinarySensor | Domain::Sensor => (Action::default(), None),
    }
}

impl Home {
    /// A thing's tile, titled as given: its glyph, whether it is lit and in what colour, how it
    /// stands, and what a press does.
    pub(crate) fn tile(&self, t: &Thing, title: &str) -> Item {
        let (action, more) = press_of(&t.e);
        Item { on: (t.e.domain() != Domain::Scene).then(|| t.e.is_on()), tint: tint(&t.e), action, more, ..tile(format!("e:{}", t.e.id), title, Some(line(&t.e, self.fahrenheit)), glyph(&t.e)) }
    }

    pub(crate) fn items(&self, base: &str) -> Vec<Item> {
        let mut items = placed(HERE, self.here_row());
        items.extend(placed(ROOMS, self.rooms_row()));
        items.extend(placed(SCENES, self.scenes_row()));
        items.extend(placed(CAMERAS, self.cameras_row(base)));
        items.extend(placed(AROUND, self.around_row()));
        for &i in &self.own {
            items.extend(placed(&row_id(&self.rooms[i].id), self.room_row(i, format!("whole:{}", self.rooms[i].id))));
        }
        items.extend(self.row_titles());
        items
    }

    /// The titles two rows take from the home: this TV's room's name over its own row, and
    /// "Other rooms" over the rest once a room is chosen. A home without rooms is one row. Then
    /// the rows of the rooms that have one of their own, each under its room's name.
    fn row_titles(&self) -> Vec<Item> {
        let here = match (self.mode, self.here) {
            (Mode::Rooms, Some(i)) => Some(self.rooms[i].name.clone()),
            (Mode::Rooms, None) => None,
            // Translators: the title of the row that shows the whole home when it has no rooms.
            _ => Some(tc!("the whole home", "Home")),
        };
        let others = (self.mode == Mode::Rooms && self.here.is_some()).then(|| t!("Other rooms"));
        // A room with no name leaves its row under the manifest's title.
        let mut titles: Vec<Item> = [(HERE, here), (ROOMS, others)].into_iter().filter_map(|(row, title)| Some(Item::new_row(row, title.filter(|t| !t.trim().is_empty())?))).collect();
        titles.extend(self.own.iter().map(|&i| Item::new_row(row_id(&self.rooms[i].id), &self.rooms[i].name).styled(RowStyle::Compact)));
        titles
    }

    /// Whether the person has left room `i`'s row shown, under the id it is published by.
    fn row_shown(&self, i: usize) -> bool {
        let row = if Some(i) == self.here { HERE.to_string() } else { row_id(&self.rooms[i].id) };
        !self.hidden.contains(&row)
    }

    /// A room's row: a tile for the whole room with the id `whole`, its scenes, then what is in
    /// it. A row the person has hidden leaves its scenes to the scenes row.
    fn room_row(&self, i: usize, whole: String) -> Vec<Item> {
        let room = &self.rooms[i];
        let lit = self.lamps(self.within(Some(i))).iter().any(|t| t.e.is_on());
        let whole = Item { action: Action::sheet(format!("room:{}", room.id)), on: Some(lit), ..tile(whole, t!("Whole room"), Some(self.summary(Some(i))), "home") };
        let scenes = self.scenes(Some(i)).take(if self.row_shown(i) { SCENES_FIRST } else { 0 });
        let devices = self.devices(Some(i)).filter(|t| t.e.domain().tiled());
        std::iter::once(whole).chain(scenes.chain(devices).map(|t| self.tile(t, &t.name))).collect()
    }

    /// This TV's room: the room itself, its scenes, then what is in it. Before a room is
    /// chosen the row asks for one, and a home without rooms shows everything here.
    fn here_row(&self) -> Vec<Item> {
        match (self.mode, self.here) {
            (Mode::Rooms, Some(i)) => self.room_row(i, HERE.into()),
            (Mode::Rooms, None) => vec![Item { action: Action::sheet(ROOMS), ..tile(HERE, t!("Choose this room"), Some(t!("See its lights here")), "home") }],
            (mode, _) => {
                let mut row: Vec<Item> = self.things.iter().filter(|t| t.e.domain().tiled() && !t.extra).map(|t| self.tile(t, &t.name)).collect();
                row.truncate(ROW_TILES - 1);
                let (title, why) = match mode {
                    // Translators: why the rooms are not shown to someone who signed in on a phone with a user that is not an administrator.
                    Mode::NoAdmin if self.by_phone => (t!("No rooms shown"), t!("Needs an admin user")),
                    Mode::NoAdmin => (t!("No rooms shown"), t!("Needs an admin token")),
                    // Translators: why a very large home is shown without its rooms.
                    Mode::TooMany => (t!("No rooms shown"), t!("Too many devices")),
                    _ => (t!("No rooms yet"), t!("Areas show as rooms")),
                };
                row.push(tile("norooms", title, Some(why), "home"));
                row
            }
        }
    }

    /// The other rooms, each opening its sheet, and last whatever has no room.
    fn rooms_row(&self) -> Vec<Item> {
        if self.mode != Mode::Rooms {
            return Vec::new();
        }
        let mut row = Vec::new();
        for (i, room) in self.rooms.iter().enumerate() {
            let empty = self.devices(Some(i)).next().is_none() && self.scenes(Some(i)).next().is_none();
            if Some(i) == self.here || (empty && room.temperature.is_none()) {
                continue;
            }
            let lamps = self.lamps(self.within(Some(i)));
            let lit = (!lamps.is_empty()).then(|| lamps.iter().any(|t| t.e.is_on()));
            row.push(Item { action: Action::sheet(format!("room:{}", room.id)), on: lit, ..tile(format!("room:{}", room.id), &room.name, Some(self.summary(Some(i))), "home") });
        }
        let loose = self.devices(None).count();
        if loose > 0 {
            row.push(Item { action: Action::sheet("room:"), ..tile("room:", t!("Not in a room"), Some(tn!(loose, "{n} device", "{n} devices")), "home") });
        }
        row
    }

    /// Scenes for the whole home, then other rooms' scenes under their room's name, leaving out
    /// those a room's own row shows while the person has not hidden that row.
    fn scenes_row(&self) -> Vec<Item> {
        let rooms = self.here.iter().chain(&self.own).copied().filter(|&i| self.row_shown(i));
        let rowed: HashSet<&str> = rooms.flat_map(|i| self.scenes(Some(i)).take(SCENES_FIRST)).map(|t| t.e.id.as_str()).collect();
        let mut scenes: Vec<&Thing> = self.things.iter().filter(|t| matches!(t.e.domain(), Domain::Scene | Domain::Script) && !rowed.contains(t.e.id.as_str())).collect();
        scenes.sort_by_key(|t| (t.e.domain(), t.room.is_some(), t.room));
        scenes
            .into_iter()
            .map(|t| {
                let mut item = self.tile(t, &t.e.name());
                if let Some(room) = self.room_name(t).filter(|_| t.e.state != "on") {
                    item.subtitle = Some(room.to_string());
                }
                item
            })
            .collect()
    }

    /// A snapshot of each camera, this room's first. The address changes when the camera's
    /// token does, which is when the TV fetches the picture again.
    fn cameras_row(&self, base: &str) -> Vec<Item> {
        let mut cameras: Vec<&Thing> = self.of(Domain::Camera).collect();
        cameras.sort_by_key(|t| t.room.is_none() || t.room != self.here);
        cameras
            .into_iter()
            .take(CAMERA_TILES)
            .map(|t| {
                let (action, _) = press_of(&t.e);
                let words = if t.e.unavailable() { Some(t!("Not responding")) } else { self.room_name(t).map(str::to_string) };
                Item { id: format!("e:{}", t.e.id), title: t.e.name(), subtitle: words, thumbnail: camera_picture(base, &t.e, true).filter(|_| !t.e.unavailable()), action, ..Default::default() }
            })
            .collect()
    }

    /// Where a thing is, for a line that has to say: its room, or its own name.
    fn whereabouts(&self, t: &Thing) -> String {
        self.room_name(t).map(str::to_string).unwrap_or_else(|| t.e.name())
    }

    /// How long a thing has stood as it does: "For 12 minutes".
    pub(crate) fn how_long(&self, t: &Thing) -> Option<String> {
        t.e.changed_ms.filter(|&since| since <= self.now_ms).map(|since| span(self.now_ms - since))
    }

    fn alerts(&self, classes: &[&str]) -> Vec<&Thing> {
        self.of(Domain::BinarySensor).filter(|t| classes.contains(&t.e.class()) && t.e.state == "on").collect()
    }

    /// Doors and windows with a sensor on them, and the garage doors and gates themselves.
    pub(crate) fn openings(&self) -> Vec<&Thing> {
        self.things.iter().filter(|t| (t.e.domain() == Domain::BinarySensor && OPENINGS.contains(&t.e.class())) || (t.e.domain() == Domain::Cover && t.e.garage_like())).collect()
    }

    /// The batteries that report a level, lowest first. A phone's is its owner's to mind.
    pub(crate) fn batteries(&self) -> Vec<(&Thing, f64)> {
        let mut levels: Vec<(&Thing, f64)> = self.of(Domain::Sensor).filter(|t| t.e.class() == "battery" && !t.phone).filter_map(|t| Some((t, t.e.number()?))).collect();
        levels.sort_by(|a, b| a.1.total_cmp(&b.1));
        levels
    }

    /// The forecast named after the home when there is one, since that is the one for where it stands.
    pub(crate) fn weather(&self) -> Option<&Thing> {
        let named = self.of(Domain::Weather).find(|t| self.home_name.as_ref().is_some_and(|home| t.e.a.friendly_name.as_ref() == Some(home)));
        named.or_else(|| self.of(Domain::Weather).next()).filter(|t| t.e.known())
    }

    /// How things stand around the home, in an order that never changes: what is wrong first,
    /// then what a person checks before bed, then who is in and what it is like outside.
    fn around_row(&self) -> Vec<Item> {
        let mut row = Vec::new();
        let places = |things: &[&Thing]| listed(&once_each(things.iter().map(|t| self.whereabouts(t))));
        let smoke = self.alerts(&SMOKE);
        if let Some(first) = smoke.first() {
            let what = match first.e.class() {
                "gas" => t!("Gas detected"),
                // Translators: CO is carbon monoxide.
                "carbon_monoxide" => t!("CO detected"),
                _ => t!("Smoke detected"),
            };
            row.push(Item { on: Some(true), ..tile("smoke", what, Some(places(&smoke)), "smoke") });
        }
        let leaks = self.alerts(&["moisture"]);
        if !leaks.is_empty() {
            row.push(Item { on: Some(true), ..tile("leak", t!("Water leak"), Some(places(&leaks)), "drop") });
        }
        row.extend(self.of(Domain::Alarm).map(|t| self.tile(t, &t.e.name())));

        let names = |things: &[&Thing]| listed(&things.iter().map(|t| t.e.name()).collect::<Vec<_>>());
        let locks: Vec<&Thing> = self.of(Domain::Lock).collect();
        if !locks.is_empty() {
            let undone: Vec<&Thing> = locks.iter().copied().filter(|t| t.e.known() && t.e.state != "locked").collect();
            let unsure: Vec<&Thing> = locks.iter().copied().filter(|t| !t.e.known()).collect();
            // One that is not locked is said first, then one that may not be for all anyone knows.
            let (title, words) = match (&undone[..], &unsure[..]) {
                // Translators: every lock in the home is locked.
                ([], []) => (t!("All locked"), Some(tn!(locks.len(), "{n} lock", "{n} locks"))),
                // Translators: how many locks cannot be said to be locked or not, since they have not reported or do not answer. Their names follow on the next line.
                ([], _) => (tn!(unsure.len(), "{n} lock unknown", "{n} locks unknown"), Some(names(&unsure))),
                ([one], _) => (unlocked_title(&one.e), self.how_long(one)),
                _ => (tn!(undone.len(), "{n} lock unlocked", "{n} locks unlocked"), Some(names(&undone))),
            };
            row.push(Item { on: Some(!undone.is_empty()), action: Action::sheet("locks"), ..tile("locks", title, words, "lock") });
        }

        let openings = self.openings();
        if !openings.is_empty() {
            let open: Vec<&Thing> = openings.iter().copied().filter(|t| t.e.is_on()).collect();
            let unsure: Vec<&Thing> = openings.iter().copied().filter(|t| !t.e.known()).collect();
            // One that stands open is said first, then one that may be open for all anyone knows,
            // which a sensor with a flat battery is.
            let (title, words) = match (&open[..], &unsure[..]) {
                // Translators: every door and window in the home is closed.
                ([], []) => (t!("All closed"), Some(tn!(openings.len(), "{n} door or window", "{n} doors and windows"))),
                // Translators: how many doors and windows cannot be said to be open or closed, since their sensor has not reported or does not answer. Their names follow on the next line.
                ([], _) => (tn!(unsure.len(), "{n} unknown", "{n} unknown"), Some(names(&unsure))),
                // Translators: {name} is a door, a window or a lock that stands open.
                ([one], _) => (t!("{name} open", name = one.e.name()), self.how_long(one)),
                // Translators: how many doors and windows stand open.
                _ => (tn!(open.len(), "{n} left open", "{n} left open"), Some(names(&open))),
            };
            row.push(Item { on: Some(!open.is_empty()), action: Action::sheet("open"), ..tile("openings", title, words, "door") });
        }

        let low: Vec<(&Thing, f64)> = self.batteries().into_iter().filter(|(_, level)| *level < LOW_BATTERY).collect();
        if let Some((first, level)) = low.first() {
            let (title, words) = match low.len() {
                1 => {
                    // Translators: {name} is what a battery is in and {level} how full it is, such as 9%.
                    let words = t!("{name}, {level}", name = battery_name(&first.e), level = percent(*level));
                    (t!("Battery low"), words)
                }
                count => (tn!(count, "{n} battery low", "{n} batteries low"), listed(&low.iter().map(|(t, _)| battery_name(&t.e)).collect::<Vec<_>>())),
            };
            row.push(Item { on: Some(true), action: Action::sheet("batteries"), ..tile("batteries", title, Some(words), "battery") });
        }

        // With no sensors read there is no battery to find low, which is said and not passed over.
        if self.lean {
            // Translators: a tile that says battery levels are not shown, in a home with too many devices to read its sensors.
            row.push(tile("nosensors", t!("Batteries not shown"), Some(t!("Too many devices")), "battery"));
        }

        let people: Vec<&Thing> = self.of(Domain::Person).filter(|t| t.e.known()).collect();
        if !people.is_empty() {
            let names = |home: bool| people.iter().filter(|t| t.e.is_on() == home).map(|t| t.e.name()).collect::<Vec<_>>();
            let (home, away) = (names(true), names(false));
            let gone = || match &away[..] {
                [] => None,
                // Translators: {name} is a person who is out.
                [one] => Some(t!("{name} away", name = one)),
                // Translators: {first} and {second} are two people who are out.
                [first, second] => Some(t!("{first} and {second} away", first = first, second = second)),
                // Translators: how many people are out.
                more => Some(tn!(more.len(), "{n} away", "{n} away")),
            };
            let (title, words) = match &home[..] {
                [] => (t!("Nobody home"), None),
                // Translators: {name} is a person who is at home.
                [one] => (t!("{name} home", name = one), gone()),
                // Translators: {first} and {second} are two people who are at home.
                [first, second] => (t!("{first} and {second} home", first = first, second = second), gone()),
                more => (tn!(more.len(), "{n} person home", "{n} people home"), Some(listed(&home))),
            };
            row.push(Item { on: Some(!home.is_empty()), action: Action::sheet("people"), ..tile("people", title, words, "person") });
        }

        if let Some(weather) = self.weather()
            && let Some(outside) = weather.e.a.temperature
        {
            let scale = if weather.e.a.temperature_unit.as_deref().map_or(self.fahrenheit, |unit| unit.contains('F')) { "F" } else { "C" };
            // Translators: {reading} is a temperature with its scale, such as 12°C.
            row.push(tile("weather", t!("{reading} outside", reading = format!("{}{scale}", degrees(outside.round(), false))), sky(&weather.e.state).map(sdk::tr), "sun"));
        }

        let lamps = self.lamps(self.things.iter());
        if !lamps.is_empty() {
            let lit: Vec<&Thing> = lamps.iter().copied().filter(|t| t.e.is_on()).collect();
            let mut rooms: Vec<usize> = lit.iter().filter_map(|t| t.room).collect();
            rooms.sort_unstable();
            rooms.dedup();
            let rooms: Vec<String> = rooms.into_iter().map(|i| self.rooms[i].name.clone()).collect();
            let (title, words) = match lit.len() {
                // Translators: no light in the home is on.
                0 => (tc!("state", "All lights off"), None),
                count => (tn!(count, "{n} light on", "{n} lights on"), Some(if rooms.is_empty() { listed(&lit.iter().take(3).map(|t| t.e.name()).collect::<Vec<_>>()) } else { commas(&rooms) })),
            };
            let action = if lit.is_empty() { Action::default() } else { Action::sheet("lights") };
            row.push(Item { on: Some(!lit.is_empty()), action, ..tile("lights", title, words, "light") });
        }
        row
    }
}

/// The title for a lock that is not locked: "Front door unlocked".
fn unlocked_title(e: &Entity) -> String {
    let name = e.name();
    match e.state.as_str() {
        "unlocked" => t!("{name} unlocked", name = name),
        "unlocking" => t!("{name} unlocking", name = name),
        "locking" => t!("{name} locking", name = name),
        "jammed" => t!("{name} jammed", name = name),
        "open" => t!("{name} open", name = name),
        "opening" => t!("{name} opening", name = name),
        // Translators: {name} is a lock and {state} how it stands, in a word this plugin has no wording for.
        _ => t!("{name} {state}", name = name, state = line_after(e, false)),
    }
}

/// What a battery is in, from its sensor's name: "Hall Sensor Battery" is the hall sensor's.
pub(crate) fn battery_name(e: &Entity) -> String {
    let name = e.name();
    let without = |tail: &str| {
        let cut = name.len().checked_sub(tail.len()).filter(|&cut| name.is_char_boundary(cut))?;
        name[cut..].eq_ignore_ascii_case(tail).then(|| name[..cut].trim_end()).filter(|rest| !rest.is_empty())
    };
    without("battery level").or_else(|| without("battery")).map(str::to_string).unwrap_or(name)
}
