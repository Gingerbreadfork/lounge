//! Sheets.

use super::*;

// Translators: how warm a lamp's white light is.
const WARMTHS: [(&str, f64); 5] = [(mark!("Candlelight"), 2200.0), (mark!("Warm"), 2700.0), (mark!("Neutral"), 4000.0), (mark!("Cool"), 5000.0), (mark!("Daylight"), 6500.0)];
/// Colours around the wheel, each with its hue in degrees.
const COLOURS: [(&str, &str, f64); 9] = [
    (mark!("Red"), "FF0000", 0.0),
    (mark!("Orange"), "FF8000", 30.0),
    (mark!("Yellow"), "FFFF00", 60.0),
    (mark!("Green"), "00FF00", 120.0),
    (mark!("Turquoise"), "00FFD5", 170.0),
    (mark!("Sky blue"), "00AAFF", 200.0),
    (mark!("Blue"), "0000FF", 240.0),
    (mark!("Purple"), "8000FF", 270.0),
    (mark!("Pink"), "FF00AA", 320.0),
];

/// The hue of a colour, in degrees around the wheel, or nothing for a white or a grey.
pub(crate) fn hue([r, g, b]: [u8; 3]) -> Option<f64> {
    let (r, g, b) = (f64::from(r), f64::from(g), f64::from(b));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 8.0 {
        return None;
    }
    let sixth = if max == r { ((g - b) / (max - min)).rem_euclid(6.0) } else if max == g { (b - r) / (max - min) + 2.0 } else { (r - g) / (max - min) + 4.0 };
    Some(sixth * 60.0)
}

/// Which of `count` choices `at` is nearest to, given how far each is from it.
fn nearest(count: usize, far: impl Fn(usize) -> f64) -> usize {
    (0..count).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap_or(0)
}

/// A row that steps through `choices`, left to the one before `current` and right to the one
/// after, coming round at the ends. Each step is made on the device, so this is for levels and
/// never for modes.
fn cycle(id: &str, title: &str, entity: &str, what: &str, choices: &[String], current: Option<&str>) -> Option<SheetRow> {
    if choices.is_empty() {
        return None;
    }
    let at = current.and_then(|c| choices.iter().position(|choice| choice == c));
    let count = choices.len();
    let (down, up) = match at {
        Some(at) => (&choices[(at + count - 1) % count], &choices[(at + 1) % count]),
        None => (&choices[count - 1], &choices[0]),
    };
    let row = SheetRow::step(id, title, format!("set:{entity}:{what}:{down}"), format!("set:{entity}:{what}:{up}"));
    Some(match current {
        Some(current) => row.value(worded(current)),
        None => row,
    })
}

/// What a thing offers to choose between: its modes, its presets or its sources.
struct Offered<'a> {
    title: String,
    choices: &'a [String],
    current: Option<&'a str>,
    /// Whether the choices are Home Assistant's own words, which are worded for people. A
    /// source is shown as the device names it.
    worded: bool,
}

impl Offered<'_> {
    fn word(&self, choice: &str) -> String {
        if self.worded { worded(choice) } else { choice.to_string() }
    }
}

/// What `e` offers for `what`, as a press that sets it spells that, when it offers anything.
fn offered<'a>(e: &'a Entity, what: &str) -> Option<Offered<'a>> {
    let a = &e.a;
    let state = Some(e.state.as_str());
    let (title, choices, current) = match (e.domain(), what) {
        (Domain::Climate, "mode") => (t!("Mode"), &a.hvac_modes, state),
        (Domain::WaterHeater, "mode") => (t!("Mode"), &a.operation_list, a.operation_mode.as_deref().or(state)),
        (Domain::Humidifier, "mode") => (t!("Mode"), &a.available_modes, a.mode.as_deref()),
        (Domain::Fan, "preset") => (t!("Mode"), &a.preset_modes, a.preset_mode.as_deref()),
        // Translators: a thermostat's ready-made setting, such as Eco or Away.
        (Domain::Climate, "preset") => (t!("Preset"), &a.preset_modes, a.preset_mode.as_deref()),
        // Translators: how hard a thermostat's own fan blows.
        (Domain::Climate, "fan") => (tc!("setting", "Fan"), &a.fan_modes, a.fan_mode.as_deref()),
        // Translators: what a speaker or a TV plays from, such as an input or an app.
        (Domain::Media, "source") => (t!("Source"), &a.source_list, a.source.as_deref()),
        _ => return None,
    };
    let choices = choices.as_deref().filter(|choices| !choices.is_empty())?;
    Some(Offered { title, choices, current, worded: what != "source" })
}

/// A row that opens the list of what `e` offers for `what`, with the one in use at its end.
/// Stepping through them on the row itself would set each one on the way to another.
fn choose(row: &str, e: &Entity, what: &str) -> Option<SheetRow> {
    let offered = offered(e, what)?;
    let current = offered.current.map(|current| offered.word(current)).unwrap_or_default();
    Some(valued(SheetRow::open(row, offered.title.as_str(), format!("pick:{}:{what}", e.id)), &current))
}

/// `value` kept between two bounds, whichever of them is the lower.
fn between(value: f64, one: f64, other: f64) -> f64 {
    value.max(one.min(other)).min(one.max(other))
}

fn on_off(on: bool) -> String {
    if on { tc!("state", "On") } else { tc!("state", "Off") }
}

/// The value of a row that switches a setting, which is not a device being on or off.
pub(crate) fn switched(on: bool) -> String {
    // Translators: the value beside a setting that is switched on or off, such as "Away mode" or "This TV is in this room".
    if on { tc!("a setting's switch", "On") } else { tc!("a setting's switch", "Off") }
}

/// `row` with `words` at its end, when there are any.
fn valued(row: SheetRow, words: &str) -> SheetRow {
    if words.is_empty() { row } else { row.value(words) }
}

impl Home {
    pub(crate) fn sheet(&self, id: &str) -> Option<Sheet> {
        let mut sheet = match id {
            ROOMS => self.rooms_sheet(),
            "lights" => self.lights_sheet(),
            "open" => self.openings_sheet(),
            "locks" => self.locks_sheet(),
            "people" => self.people_sheet(),
            "batteries" => self.batteries_sheet(),
            _ => {
                let (kind, rest) = id.split_once(':')?;
                match kind {
                    "room" => self.room_sheet(area_id(rest)?)?,
                    "dev" => self.device_sheet(self.find_asked(entity_id(rest)?)?),
                    "gone" => self.gone_sheet(entity_id(rest)?),
                    "favs" => self.picks_sheet(area_id(rest)?)?,
                    "favrow" => self.pick_row_sheet(entity_id(rest)?)?,
                    "pick" => {
                        let (entity, what) = rest.split_once(':')?;
                        self.choices_sheet(self.find_asked(entity_id(entity)?)?, what)?
                    }
                    _ => return None,
                }
            }
        };
        sheet.rows.truncate(SHEET_ROWS);
        Some(sheet)
    }

    /// One thing as a row in a list: a press for what its tile does, a step where it has a
    /// level, and its own sheet where it has more than a row can hold.
    pub(crate) fn row(&self, t: &Thing, title: &str) -> SheetRow {
        let e = &t.e;
        let id = e.id.as_str();
        let words = line(e, self.fahrenheit);
        let lit = e.is_on();
        let row = match e.domain() {
            Domain::Scene => return SheetRow::press(id, title, format!("scene:{id}")).glyph(glyph(e)),
            // Translators: a script that is running now.
            Domain::Script => valued(SheetRow::press(id, title, format!("script:{id}")), &if lit { t!("Running") } else { String::new() }),
            Domain::Light if e.dimmable() && !e.unavailable() => {
                let shown = e.a.brightness.filter(|_| lit).map_or_else(|| on_off(false), level);
                SheetRow::step(id, title, format!("step:{id}:brightness:-10"), format!("step:{id}:brightness:+10")).pressing(format!("toggle:{id}")).value(shown)
            }
            Domain::Fan if e.a.percentage_step.is_some() && !e.unavailable() => {
                let speed = e.a.percentage.filter(|_| lit).map_or_else(|| on_off(lit), percent);
                SheetRow::step(id, title, format!("step:{id}:speed:-1"), format!("step:{id}:speed:+1")).pressing(format!("toggle:{id}")).value(speed)
            }
            Domain::Light | Domain::Switch | Domain::Toggle | Domain::Fan => SheetRow::press(id, title, format!("toggle:{id}")).value(words),
            Domain::Cover if e.may_let_in() => SheetRow::open(id, title, device_sheet(e)).value(words),
            Domain::Cover if e.a.current_position.is_some() && !e.unavailable() => SheetRow::step(id, title, format!("step:{id}:position:-10"), format!("step:{id}:position:+10")).pressing(format!("cover:{id}:toggle")).value(words),
            Domain::Cover => SheetRow::press(id, title, format!("cover:{id}:toggle")).value(words),
            Domain::Lock if e.needs_code() => SheetRow::text(id, title).value(words).subtitle(t!("Needs its code, so use it in Home Assistant")),
            Domain::Lock if e.state == "locked" => SheetRow::confirm(id, title, t!("Yes, unlock {name}", name = brief(&e.name())), format!("unlock:{id}")).value(words),
            Domain::Lock => SheetRow::press(id, title, format!("lock:{id}")).value(words),
            Domain::Camera => valued(SheetRow::press(id, title, format!("camera:{id}")), if e.unavailable() { &words } else { "" }),
            Domain::Media => {
                let state = if e.unavailable() { words } else { worded(&e.state) };
                let row = SheetRow::open(id, title, device_sheet(e)).value(state);
                match e.a.media_title.as_deref().filter(|_| matches!(e.state.as_str(), "playing" | "paused")) {
                    Some(playing) => row.subtitle(playing),
                    None => row,
                }
            }
            Domain::Person | Domain::Weather | Domain::BinarySensor | Domain::Sensor => SheetRow::text(id, title).value(words),
            _ => SheetRow::open(id, title, device_sheet(e)).value(words),
        };
        row.glyph(glyph(e)).on(lit)
    }

    /// The rooms to choose this TV's from, one press each.
    fn rooms_sheet(&self) -> Sheet {
        let mut rows: Vec<SheetRow> = self
            .rooms
            .iter()
            .enumerate()
            .map(|(i, room)| {
                let chosen = Some(i) == self.here;
                valued(SheetRow::press(format!("room:{}", room.id), &room.name, format!("here:{}", room.id)), &if chosen { t!("This TV") } else { String::new() }).glyph("home").on(chosen)
            })
            .collect();
        rows.truncate(SHEET_ROWS - 1);
        if self.here.is_some() {
            rows.push(SheetRow::press("none", t!("None of these"), "here:"));
        }
        let footnote = if self.rooms.is_empty() { t!("Home Assistant has no areas yet. Add some there and they show here as rooms.") } else { t!("The first row of the home screen shows this room's lights and scenes.") };
        Sheet { title: t!("This TV's room"), subtitle: Some(t!("Choose the room this TV is in")), footnote: Some(footnote), rows }
    }

    /// Everything in a room, kind by kind, with what its row cannot fit. No room at all lists
    /// what has none.
    fn room_sheet(&self, area: &str) -> Option<Sheet> {
        let room = if area.is_empty() { None } else { Some(self.rooms.iter().position(|room| room.id == area)?) };
        let mut rows = Vec::new();
        let lamps = self.lamps(self.within(room));
        if !lamps.is_empty() && room.is_some() {
            let on = lamps.iter().filter(|t| t.e.is_on()).count();
            // Translators: how many of a room's lights are on, beside "All lights".
            let (does, value) = if on > 0 { ("all_off", tn!(on, "{n} on", "{n} on")) } else { ("all_on", on_off(false)) };
            rows.push(SheetRow::press("all", t!("All lights"), format!("{does}:{area}")).glyph("light").on(on > 0).value(value));
        }
        let mut heading = "";
        let scenes = self.scenes(room).filter(|_| room.is_some());
        let more = self.within(room).filter(|t| t.extra);
        // Translators: the heading over a room's lesser switches.
        for (t, under) in scenes.chain(self.devices(room)).map(|t| (t, t.e.domain().heading())).chain(more.map(|t| (t, mark!("More")))) {
            if under != heading {
                heading = under;
                rows.push(SheetRow::group(format!("g:{}", under.to_lowercase()), sdk::tr(under)));
            }
            rows.push(self.row(t, &t.name));
        }
        // A room's things have no tile to hold OK on unless the room has a row, so its sheet
        // has a way to the favourites too.
        let favourites = self.listed_for_picks(room).next().is_some();
        let last = if favourites { 2 } else { 0 };
        if room.is_none() {
            rows.truncate(SHEET_ROWS - last);
        }
        if let Some(i) = room {
            let here = Some(i) == self.here;
            rows.truncate(SHEET_ROWS - last - if here { 2 } else { 3 });
            rows.push(SheetRow::group("g:tv", t!("This TV")));
            rows.push(SheetRow::press("here", t!("This TV is in this room"), format!("here:{}", if here { "" } else { area })).glyph("tv").on(here).value(switched(here)));
            // This TV's room has its row already.
            if !here {
                let rowed = self.own.contains(&i);
                // Translators: a switch in a room's sheet that gives the room a row of its own on the home screen.
                rows.push(SheetRow::press("row", t!("Its own row on the home screen"), format!("row_{}:{area}", if rowed { "off" } else { "on" })).glyph("home").on(rowed).value(switched(rowed)));
            }
        }
        if favourites {
            rows.push(SheetRow::group("g:home", t!("Home screen")));
            rows.push(SheetRow::open("picks", t!("Favourites"), format!("favs:{area}")).glyph("home"));
        }
        let (title, footnote) = match room {
            Some(i) => (self.rooms[i].name.clone(), None),
            None => (t!("Not in a room"), Some(t!("Give these an area in Home Assistant and they move to its room."))),
        };
        Some(Sheet { title, subtitle: Some(self.summary(room)), footnote, rows })
    }

    /// The lights that are on, room by room, with one row to turn them all off.
    fn lights_sheet(&self) -> Sheet {
        let lit: Vec<&Thing> = self.lamps(self.things.iter()).into_iter().filter(|t| t.e.is_on()).collect();
        let mut rooms: Vec<Option<usize>> = lit.iter().map(|t| t.room).collect();
        rooms.sort_by_key(|room| (room.is_none(), *room));
        rooms.dedup();
        let mut rows = Vec::new();
        if !lit.is_empty() {
            // Translators: a button that turns off every light that is on.
            let all_off = tc!("button", "All lights off");
            rows.push(SheetRow::confirm("all", all_off, tn!(lit.len(), "Yes, turn off {n} light", "Yes, turn off {n} lights"), "all_off:").glyph("light"));
        }
        for room in &rooms {
            let name = room.map_or_else(|| t!("Not in a room"), |i| self.rooms[i].name.clone());
            rows.push(SheetRow::group(format!("g:{}", room.map_or("", |i| self.rooms[i].id.as_str())), name));
            rows.extend(lit.iter().filter(|t| t.room == *room).map(|t| self.row(t, &t.name)));
        }
        let placed = rooms.iter().flatten().count();
        let subtitle = match (lit.len(), placed) {
            (0, _) => t!("All lights are off"),
            (count, 0) => tn!(count, "{n} light", "{n} lights"),
            (count, rooms) => {
                // Translators: ends "3 lights in 2 rooms".
                let spread = tn!(rooms, "in {n} room", "in {n} rooms");
                // Translators: {spread} is the rest of the line, such as "in 2 rooms".
                tn!(count, "{n} light {spread}", "{n} lights {spread}", spread = spread)
            }
        };
        // Translators: the title of the list of lights that are on.
        Sheet { title: t!("Lights on"), subtitle: Some(subtitle), footnote: None, rows }
    }

    /// Doors and windows: the open ones first with how long they have been, then those whose
    /// state is not known.
    fn openings_sheet(&self) -> Sheet {
        let mut openings = self.openings();
        openings.sort_by_key(|t| (!t.e.is_on(), t.e.known()));
        let rows = openings
            .iter()
            .map(|t| {
                let open = t.e.is_on();
                let state = if t.e.unavailable() {
                    t!("Not responding")
                } else if open {
                    tc!("state", "Open")
                } else if t.e.known() {
                    tc!("state", "Closed")
                } else {
                    tc!("state", "Unknown")
                };
                let row = SheetRow::text(&t.e.id, t.e.name()).glyph(glyph(&t.e)).on(open).value(state);
                match self.how_long(t).filter(|_| open) {
                    Some(long) => row.subtitle(long),
                    None => row,
                }
            })
            .collect();
        Sheet { title: t!("Doors and windows"), subtitle: None, footnote: None, rows }
    }

    fn locks_sheet(&self) -> Sheet {
        Sheet { title: t!("Locks"), subtitle: None, footnote: None, rows: self.of(Domain::Lock).map(|t| self.row(t, &t.e.name())).collect() }
    }

    fn people_sheet(&self) -> Sheet {
        Sheet { title: t!("Who is home"), subtitle: None, footnote: None, rows: self.of(Domain::Person).filter(|t| t.e.known()).map(|t| self.row(t, &t.e.name())).collect() }
    }

    fn batteries_sheet(&self) -> Sheet {
        let rows = self.batteries().into_iter().map(|(t, level)| SheetRow::text(&t.e.id, battery_name(&t.e)).glyph("battery").on(level < LOW_BATTERY).value(percent(level))).collect();
        Sheet { title: t!("Batteries"), subtitle: None, footnote: None, rows }
    }

    /// What one thing offers for `what`, one press each, with the one in use lit.
    fn choices_sheet(&self, t: &Thing, what: &str) -> Option<Sheet> {
        let e = &t.e;
        if e.unavailable() {
            let rows = vec![SheetRow::text("state", t!("Not responding")).subtitle(t!("Check its power and connection"))];
            return Some(Sheet { title: e.name(), subtitle: None, footnote: None, rows });
        }
        let offered = offered(e, what)?;
        let rows = offered.choices.iter().enumerate().map(|(n, choice)| SheetRow::press(format!("s{n}"), offered.word(choice), format!("set:{}:{what}:{choice}", e.id)).on(offered.current == Some(choice.as_str()))).collect();
        Some(Sheet { title: offered.title, subtitle: Some(e.name()), footnote: None, rows })
    }

    /// All that can be done with one thing. A row is there only for what the thing can do.
    fn device_sheet(&self, t: &Thing) -> Sheet {
        let e = &t.e;
        let a = &e.a;
        let id = e.id.as_str();
        let name = e.name();
        let lit = e.is_on();
        let state = e.state.as_str();
        let press = |row: &str, title: String, action: String| SheetRow::press(row, title, action);
        // Translators: the row that turns a device on or off.
        let power = || tc!("on or off", "Power");
        let mut rows: Vec<SheetRow> = Vec::new();
        let mut footnote = None;
        if e.unavailable() {
            rows.push(SheetRow::text("state", t!("Not responding")).subtitle(t!("Check its power and connection")));
        } else {
            match e.domain() {
                Domain::Light => {
                    rows.push(if e.dimmable() { SheetRow { id: "brightness".into(), title: t!("Brightness"), ..self.row(t, "") } } else { press("power", power(), format!("toggle:{id}")).value(on_off(lit)).on(lit) });
                    if e.takes_warmth() {
                        let (low, high) = (a.min_color_temp_kelvin.unwrap_or(2000.0), a.max_color_temp_kelvin.unwrap_or(6500.0));
                        let reach = |n: usize| between(WARMTHS[n].1, low, high).round() as i64;
                        let at = a.color_temp_kelvin.map(|kelvin| nearest(WARMTHS.len(), |n| (WARMTHS[n].1 - kelvin).abs()));
                        let (down, up) = at.map_or((1, 3), |at| (at.saturating_sub(1), (at + 1).min(WARMTHS.len() - 1)));
                        // Translators: how warm a lamp's white light is.
                        let row = SheetRow::step("warmth", t!("Warmth"), format!("set:{id}:kelvin:{}", reach(down)), format!("set:{id}:kelvin:{}", reach(up)));
                        rows.push(at.filter(|_| lit).map_or(row.clone(), |at| row.value(sdk::tr(WARMTHS[at].0))));
                    }
                    if e.takes_colour() {
                        // A lamp set to a white says its warmth, and its colour only stands in for that.
                        let shown = a.rgb_color.filter(|_| lit && a.color_temp_kelvin.is_none()).and_then(hue);
                        let at = shown.map(|hue| nearest(COLOURS.len(), |n| ((COLOURS[n].2 - hue).abs()).min(360.0 - (COLOURS[n].2 - hue).abs())));
                        let count = COLOURS.len();
                        let (down, up) = at.map_or((count - 1, 0), |at| ((at + count - 1) % count, (at + 1) % count));
                        let row = SheetRow::step("colour", t!("Colour"), format!("set:{id}:colour:{}", COLOURS[down].1), format!("set:{id}:colour:{}", COLOURS[up].1));
                        rows.push(at.map_or(row.clone(), |at| row.value(sdk::tr(COLOURS[at].0))));
                    }
                    let members: Vec<&Thing> = a.entity_id.iter().flatten().filter_map(|member| self.find(member)).collect();
                    if !members.is_empty() {
                        rows.push(SheetRow::group("g:members", t!("In this group")));
                        rows.extend(members.into_iter().map(|member| self.row(member, &member.e.name())));
                    }
                }
                Domain::Fan => {
                    rows.push(if a.percentage_step.is_some() { SheetRow { id: "speed".into(), title: t!("Speed"), ..self.row(t, "") } } else { press("power", power(), format!("toggle:{id}")).value(on_off(lit)).on(lit) });
                    if let Some(turning) = a.oscillating {
                        // Translators: whether a fan turns from side to side.
                        rows.push(press("oscillating", t!("Oscillate"), format!("set:{id}:oscillating:{}", if turning { "off" } else { "on" })).value(switched(turning)).on(turning));
                    }
                    rows.extend(choose("preset", e, "preset"));
                }
                Domain::Cover if e.garage_like() => {
                    match state {
                        "opening" | "closing" => rows.push(press("stop", tc!("button", "Stop"), format!("cover:{id}:stop")).value(worded(state))),
                        "closed" => rows.push(SheetRow::confirm("open", tc!("button", "Open"), t!("Yes, open {name}", name = brief(&name)), format!("cover:{id}:open_asked"))),
                        _ => rows.push(SheetRow::confirm("close", tc!("button", "Close"), t!("Yes, close {name}", name = brief(&name)), format!("cover:{id}:close_asked"))),
                    }
                    // Translators: shown before a garage door or a gate is moved.
                    footnote = Some(t!("Check that nothing is in its way first."));
                }
                // One that may be a door or a gate asks before it opens or closes, and while it
                // is shut no row moves it without asking.
                Domain::Cover if e.may_let_in() => {
                    let positioned = a.current_position.is_some();
                    if e.supports(1) || positioned {
                        rows.push(SheetRow::confirm("open", tc!("button", "Open"), t!("Yes, open {name}", name = brief(&name)), format!("cover:{id}:open_asked")));
                    }
                    if e.supports(2) || positioned {
                        rows.push(SheetRow::confirm("close", tc!("button", "Close"), t!("Yes, close {name}", name = brief(&name)), format!("cover:{id}:close_asked")));
                    }
                    if e.supports(8) {
                        rows.push(press("stop", tc!("button", "Stop"), format!("cover:{id}:stop")));
                    }
                    if let Some(position) = a.current_position {
                        // Translators: how far a blind is open.
                        let title = t!("Position");
                        let row = if e.shut() { SheetRow::text("position", title) } else { SheetRow::step("position", title, format!("step:{id}:position:-10"), format!("step:{id}:position:+10")) };
                        rows.push(row.value(percent(position)).on(lit));
                    }
                    footnote = Some(t!("Check that nothing is in its way first."));
                }
                Domain::Cover => {
                    if let Some(position) = a.current_position {
                        // Translators: how far a blind is open.
                        rows.push(SheetRow::step("position", t!("Position"), format!("step:{id}:position:-10"), format!("step:{id}:position:+10")).pressing(format!("cover:{id}:toggle")).value(percent(position)).on(lit));
                    }
                    if e.supports(1) {
                        rows.push(press("open", tc!("button", "Open"), format!("cover:{id}:open")));
                    }
                    if e.supports(2) {
                        rows.push(press("close", tc!("button", "Close"), format!("cover:{id}:close")));
                    }
                    if e.supports(8) {
                        rows.push(press("stop", tc!("button", "Stop"), format!("cover:{id}:stop")));
                    }
                    if let Some(tilt) = a.current_tilt_position {
                        // Translators: the angle of a blind's slats.
                        rows.push(SheetRow::step("tilt", t!("Tilt"), format!("step:{id}:tilt:-10"), format!("step:{id}:tilt:+10")).value(percent(tilt)));
                    }
                }
                Domain::Lock if e.needs_code() => rows.push(SheetRow::text("code", if state == "locked" { t!("Needs its code, so unlock it in Home Assistant") } else { t!("Needs its code, so lock it in Home Assistant") })),
                Domain::Lock => {
                    if state != "locked" {
                        rows.push(press("lock", tc!("button", "Lock"), format!("lock:{id}")).glyph("lock"));
                    }
                    if matches!(state, "locked" | "jammed") {
                        rows.push(SheetRow::confirm("unlock", tc!("button", "Unlock"), t!("Yes, unlock {name}", name = brief(&name)), format!("unlock:{id}")).glyph("lock"));
                    }
                }
                Domain::Climate | Domain::WaterHeater => {
                    let step = a.target_temp_step.filter(|step| *step > 0.0).unwrap_or(if self.fahrenheit { 1.0 } else { 0.5 });
                    let (low, high) = (a.min_temp.unwrap_or(f64::MIN), a.max_temp.unwrap_or(f64::MAX));
                    let stepper = |row: &str, title: String, what: &str, at: f64| {
                        let to = |target: f64| format!("set:{id}:{what}:{:.1}", between(target, low, high));
                        SheetRow::step(row, title, to(at - step), to(at + step)).value(degrees(at, self.fahrenheit))
                    };
                    if let Some(now) = a.current_temperature {
                        let now = degrees(now, self.fahrenheit);
                        // Translators: how warm and how humid it is now, as in "21°, 45%".
                        let reading = a.current_humidity.map(|humidity| t!("{temperature}, {humidity}", temperature = now, humidity = percent(humidity)));
                        // Translators: the row that shows the reading as it is now.
                        rows.push(SheetRow::text("now", t!("Now")).value(reading.unwrap_or(now)));
                    }
                    match (a.target_temp_low, a.target_temp_high, a.temperature) {
                        (Some(heat), Some(cool), _) => {
                            // Translators: the temperature below which the heating comes on.
                            rows.push(stepper("low", t!("Heat to"), "low", heat));
                            // Translators: the temperature above which the cooling comes on.
                            rows.push(stepper("high", t!("Cool to"), "high", cool));
                        }
                        (_, _, Some(target)) => rows.push(stepper("temperature", t!("Temperature"), "temperature", target)),
                        _ => {}
                    }
                    if e.domain() == Domain::Climate {
                        rows.extend(["mode", "preset", "fan"].into_iter().filter_map(|what| choose(what, e, what)));
                    } else {
                        rows.extend(choose("mode", e, "mode"));
                        if let Some(away) = a.away_mode.as_deref().map(|mode| mode == "on") {
                            // Translators: a water heater's setting for when nobody is home.
                            rows.push(press("away", t!("Away mode"), format!("set:{id}:away:{}", if away { "off" } else { "on" })).value(switched(away)).on(away));
                        }
                    }
                }
                Domain::Humidifier => {
                    let (low, high) = (a.min_humidity.unwrap_or(0.0), a.max_humidity.unwrap_or(100.0));
                    if let Some(now) = a.current_humidity {
                        // Translators: the row that shows the reading as it is now.
                        rows.push(SheetRow::text("now", t!("Now")).value(percent(now)));
                    }
                    let toggle = format!("toggle:{id}");
                    rows.push(match a.humidity {
                        Some(target) => {
                            let to = |humidity: f64| format!("set:{id}:humidity:{}", between(humidity, low, high).round() as i64);
                            SheetRow::step("humidity", t!("Humidity"), to(target - 5.0), to(target + 5.0)).pressing(toggle).value(if lit { percent(target) } else { on_off(false) }).on(lit)
                        }
                        None => press("power", power(), toggle).value(on_off(lit)).on(lit),
                    });
                    rows.extend(choose("mode", e, "mode"));
                }
                Domain::Media => {
                    if matches!(state, "off" | "standby") {
                        rows.push(press("on", t!("Turn on"), format!("media:{id}:on")));
                    } else {
                        if e.supports(1) || e.supports(16_384) {
                            rows.push(press("play", if lit { tc!("button", "Pause") } else { tc!("button", "Play") }, format!("media:{id}:play_pause")).value(worded(state)).on(lit));
                        }
                        if let Some(volume) = a.volume_level {
                            let muted = a.is_volume_muted == Some(true);
                            rows.push(SheetRow::step("volume", t!("Volume"), format!("step:{id}:volume:-5"), format!("step:{id}:volume:+5")).pressing(format!("media:{id}:mute")).value(if muted { t!("Muted") } else { percent(volume * 100.0) }).on(!muted));
                        }
                        if a.supported_features.is_some_and(|features| features & 32 != 0) {
                            // Translators: a button that skips to the next track.
                            rows.push(press("next", tc!("track", "Next"), format!("media:{id}:next")));
                        }
                        if a.supported_features.is_some_and(|features| features & 16 != 0) {
                            // Translators: a button that goes back to the track before.
                            rows.push(press("previous", tc!("track", "Previous"), format!("media:{id}:previous")));
                        }
                        rows.extend(choose("source", e, "source"));
                        if a.supported_features.is_some_and(|features| features & 256 != 0) {
                            rows.push(press("off", t!("Turn off"), format!("media:{id}:off")));
                        }
                    }
                }
                Domain::Vacuum => {
                    let cleaning = state == "cleaning";
                    rows.push(press("start", if cleaning { tc!("button", "Pause") } else { tc!("button", "Start") }, format!("vacuum:{id}:{}", if cleaning { "pause" } else { "start" })).value(line(e, false)).on(lit));
                    if e.supports(16) {
                        // Translators: a button that sends a robot vacuum back to its dock.
                        rows.push(press("dock", t!("Send home"), format!("vacuum:{id}:dock")));
                    }
                    if a.supported_features.is_some_and(|features| features & 512 != 0) {
                        // Translators: a button that makes a robot vacuum sound, so it can be found.
                        rows.push(press("locate", t!("Find it"), format!("vacuum:{id}:locate")));
                    }
                    // Translators: how hard a robot vacuum sucks.
                    rows.extend(cycle("power", &tc!("suction", "Power"), id, "fan", a.fan_speed_list.as_deref().unwrap_or(&[]), a.fan_speed.as_deref()));
                }
                Domain::Alarm => {
                    let code = e.needs_code();
                    if state == "disarmed" {
                        if code && a.code_arm_required != Some(false) {
                            rows.push(SheetRow::text("code", t!("Needs its code, so arm it in Home Assistant")));
                        } else {
                            // Translators: buttons that arm an alarm in its mode for people at home, for everyone out, and for the night.
                            let ways = [("home", mark!("Arm home"), 1), ("away", mark!("Arm away"), 2), ("night", mark!("Arm night"), 4)];
                            rows.extend(ways.into_iter().filter(|(_, _, bit)| e.supports(*bit)).map(|(way, title, _)| press(way, sdk::tr(title), format!("alarm:{id}:{way}"))));
                        }
                    } else if code {
                        rows.push(SheetRow::text("code", t!("Needs its code, so disarm it in Home Assistant")));
                    } else {
                        rows.push(SheetRow::confirm("disarm", t!("Disarm"), t!("Yes, disarm {name}", name = brief(&name)), format!("alarm:{id}:disarm")));
                    }
                }
                Domain::Switch | Domain::Toggle => rows.push(press("power", power(), format!("toggle:{id}")).value(on_off(lit)).on(lit)),
                Domain::Scene => rows.push(press("on", t!("Turn on"), format!("scene:{id}"))),
                Domain::Script => rows.push(valued(press("start", tc!("button", "Start"), format!("script:{id}")), &if lit { t!("Running") } else { String::new() })),
                // Translators: the row that says how a device stands.
                _ => rows.push(self.row(t, &t!("State"))),
            }
        }
        if e.domain().picked() {
            let favourite = self.favourite_rows(id);
            rows.truncate(SHEET_ROWS - favourite.len());
            rows.extend(favourite);
        }
        let subtitle = match self.room_name(t) {
            // Translators: {room} is the room a device is in and {state} how it stands, worded to follow the comma, as in "Kitchen, on, 60%".
            Some(room) => t!("{room}, {state}", room = room, state = line_after(e, self.fahrenheit)),
            None => line(e, self.fahrenheit),
        };
        Sheet { title: name, subtitle: Some(subtitle), footnote, rows }
    }
}
