//! Favourites.

use super::*;

/// The person's favourites by entity id, in the order their row shows them.
pub(crate) fn picks() -> Vec<String> {
    host::kv_get(PICKS_KEY).and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default()
}

fn keep_picks(picks: &[String]) {
    match serde_json::to_vec(picks) {
        Ok(json) if !picks.is_empty() => host::kv_set(PICKS_KEY, &json),
        _ => host::kv_delete(PICKS_KEY),
    }
}

/// The rows the person named for their favourites besides the first, with a comma or a new
/// line between the names: tidied, once each whatever the case, and no more than there is
/// room for.
pub(crate) fn pick_row_names() -> Vec<String> {
    let first = t!("Favourites").to_lowercase();
    let mut names: Vec<String> = Vec::new();
    for entry in host::setting("rows").unwrap_or_default().split(|c| c == '\n' || sdk::words::is_comma(c)) {
        let name = brief(&sdk::heading(entry));
        let lower = name.to_lowercase();
        if !name.is_empty() && lower != first && !names.iter().any(|other| other.to_lowercase() == lower) {
            names.push(name);
        }
    }
    names.truncate(PICK_ROWS_MOST);
    names
}

/// Whether two names are one row's. A change of case alone leaves a row what it was.
fn same_row(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// What a row's name sums to, whatever its case.
pub(crate) fn pick_row_key(name: &str) -> String {
    fnv(&name.to_lowercase())
}

/// The named row each favourite was put in, by entity id. One in no named row is not here.
pub(crate) fn pick_places() -> BTreeMap<String, String> {
    host::kv_get(PLACES_KEY).and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default()
}

fn keep_places(places: &BTreeMap<String, String>) {
    match serde_json::to_vec(places) {
        Ok(json) if !places.is_empty() => host::kv_set(PLACES_KEY, &json),
        _ => host::kv_delete(PLACES_KEY),
    }
}

/// The id of a named row of favourites, which stays the same for as long as its name does.
pub(crate) fn pick_row_id(name: &str) -> String {
    format!("picks~{}", pick_row_key(name))
}

/// Puts a thing last among the favourites, or takes it out.
pub(crate) fn choose_pick(entity: &str, on: bool) -> Result<Action, String> {
    let mut picks = picks();
    let at = picks.iter().position(|id| id == entity);
    match (on, at) {
        (true, None) if picks.len() >= PICKS_MOST => {
            return Err(tn!(PICKS_MOST, "Favourites holds {n} thing. Take one out first.", "Favourites holds {n} things. Take one out first."));
        }
        (true, None) => picks.push(entity.to_string()),
        (false, Some(at)) => {
            picks.remove(at);
            let mut places = pick_places();
            if places.remove(entity).is_some() {
                keep_places(&places);
            }
        }
        _ => {}
    }
    keep_picks(&picks);
    Ok(Action::default().said(if on { t!("Added to Favourites") } else { t!("Taken out of Favourites") }))
}

/// Moves a favourite to the end of the named row whose name sums to `key`, or with no key to
/// the first row.
pub(crate) fn choose_pick_row(entity: &str, key: &str) -> Option<Action> {
    let mut picks = picks();
    let at = picks.iter().position(|id| id == entity)?;
    let names = pick_row_names();
    let name = if key.is_empty() { None } else { Some(names.iter().find(|name| pick_row_key(name) == key)?.clone()) };
    let mut places = pick_places();
    // The row it is in already is no move.
    let now_in = places.get(entity).filter(|kept| names.iter().any(|row| same_row(row, kept)));
    if now_in.map(|kept| kept.to_lowercase()) == name.as_ref().map(|name| name.to_lowercase()) {
        return Some(Action::default());
    }
    match &name {
        Some(name) => places.insert(entity.to_string(), name.clone()),
        None => places.remove(entity),
    };
    keep_places(&places);
    let id = picks.remove(at);
    picks.push(id);
    keep_picks(&picks);
    // Translators: said once a device has been moved to another row of favourites. {row} is the row's name.
    Some(Action::default().said(t!("Moved to {row}", row = name.unwrap_or_else(|| t!("Favourites")))))
}

/// Moves a favourite one place along its row, past the next one that shares the row, as far
/// as either end.
pub(crate) fn move_pick(entity: &str, by: i64) -> Option<Action> {
    let mut picks = picks();
    let at = picks.iter().position(|id| id == entity)?;
    let (names, places) = (pick_row_names(), pick_places());
    let row_of = |id: &String| places.get(id).map(|name| name.to_lowercase()).filter(|name| names.iter().any(|row| same_row(row, name)));
    let shares = |other: &usize| row_of(&picks[*other]) == row_of(&picks[at]);
    let to = if by < 0 { (0..at).rev().find(shares) } else { (at + 1..picks.len()).find(shares) };
    if let Some(to) = to {
        let id = picks.remove(at);
        picks.insert(to, id);
        keep_picks(&picks);
    }
    Some(Action::default())
}

/// A sensor as a tile under its name, which opens its sheet.
pub(crate) fn sensor_tile(e: &Entity, fahrenheit: bool) -> Item {
    let on = (e.domain() == Domain::BinarySensor).then(|| e.is_on());
    Item { on, action: Action::sheet(device_sheet(e)), ..tile(format!("e:{}", e.id), e.name(), Some(line(e, fahrenheit)), glyph(e)) }
}

impl Home {
    /// The named row a favourite is in, while the settings still name that row.
    fn row_of(&self, entity: &str) -> Option<&str> {
        let kept = self.places.get(entity)?;
        self.pick_rows.iter().find(|row| same_row(row, kept)).map(String::as_str)
    }

    /// The favourites of one row in the order the person put them: a named row's, or with no
    /// name those of the first row.
    fn picks_in(&self, row: Option<&str>) -> impl Iterator<Item = &String> {
        self.picks.iter().filter(move |id| self.row_of(id) == row)
    }

    /// The tiles of the first row of favourites. One that Home Assistant no longer has keeps
    /// its place and says so, which leaves a way to take it out.
    pub(crate) fn picks_row(&self) -> Vec<Item> {
        self.picks_row_of(None)
    }

    fn picks_row_of(&self, row: Option<&str>) -> Vec<Item> {
        self.picks_in(row).map(|id| self.find_asked(id).map_or_else(|| self.gone_tile(id), |t| self.pick_tile(t))).collect()
    }

    /// Every row of favourites with something in it: the first, then those the person named,
    /// each named row under a title of its own.
    pub(crate) fn picks_items(&self) -> Vec<Item> {
        let mut items = placed(PICKS, self.picks_row());
        for name in &self.pick_rows {
            let tiles = self.picks_row_of(Some(name));
            if !tiles.is_empty() {
                let id = pick_row_id(name);
                items.extend(placed(&id, tiles));
                items.push(Item::new_row(id, name).styled(RowStyle::Compact));
            }
        }
        items
    }

    /// A favourite's tile. The id is its own, since the thing may have a tile in its room's row
    /// too. A sensor leads with its reading, which is what the tile is there to show.
    fn pick_tile(&self, t: &Thing) -> Item {
        let e = &t.e;
        let id = format!("f:{}", e.id);
        match e.domain() {
            Domain::Sensor => {
                let found = sensor_tile(e, self.fahrenheit);
                Item { id, title: found.subtitle.clone().unwrap_or_default(), subtitle: Some(found.title.clone()), ..found }
            }
            Domain::BinarySensor => Item { id, ..sensor_tile(e, self.fahrenheit) },
            _ => Item { id, ..self.tile(t, &e.name()) },
        }
    }

    fn gone_tile(&self, entity: &str) -> Item {
        let gone = Entity { id: entity.to_string(), ..Default::default() };
        Item { action: Action::sheet(format!("gone:{entity}")), ..tile(format!("f:{entity}"), name_from_id(entity), Some(t!("Not in Home Assistant")), glyph(&gone)) }
    }

    /// The rows of a thing's sheet that put it among the favourites, choose its row where the
    /// person has named some, and move it along that row.
    pub(crate) fn favourite_rows(&self, entity: &str) -> Vec<SheetRow> {
        let picked = self.picks.iter().any(|id| id == entity);
        // Translators: the heading over the rows of a device's sheet that say where the home screen shows it.
        let mut rows = vec![SheetRow::group("g:home", t!("Home screen"))];
        // Translators: a switch in a device's sheet that puts the device in the Favourites row of the home screen.
        rows.push(SheetRow::press("pick", t!("In Favourites"), format!("pick_{}:{entity}", if picked { "off" } else { "on" })).glyph("home").on(picked).value(switched(picked)));
        if !picked {
            return rows;
        }
        let row = self.row_of(entity);
        if !self.pick_rows.is_empty() {
            // Translators: a row in a device's sheet that opens the list of rows of favourites, to choose which one the device is in.
            rows.push(SheetRow::open("row", tc!("of the home screen", "Row"), format!("favrow:{entity}")).value(row.map_or_else(|| t!("Favourites"), str::to_string)));
        }
        let mates: Vec<&String> = self.picks_in(row).collect();
        if let Some(place) = mates.iter().position(|id| *id == entity).filter(|_| mates.len() > 1) {
            // Translators: beside "Place in the row", where a device comes in the Favourites row, as in "2 of 6".
            let value = t!("{place} of {count}", place = place + 1, count = mates.len());
            // Translators: a row that moves a device earlier or later in the Favourites row.
            rows.push(SheetRow::step("place", t!("Place in the row"), format!("pick_move:{entity}:-1"), format!("pick_move:{entity}:+1")).value(value));
        }
        rows
    }

    /// The rows of favourites to choose between for one of them, the one it is in lit.
    pub(crate) fn pick_row_sheet(&self, entity: &str) -> Option<Sheet> {
        if self.pick_rows.is_empty() || !self.picks.iter().any(|id| id == entity) {
            return None;
        }
        let row = self.row_of(entity);
        let mut rows = vec![SheetRow::press("first", t!("Favourites"), format!("pick_row:{entity}:")).on(row.is_none())];
        rows.extend(self.pick_rows.iter().enumerate().map(|(n, name)| SheetRow::press(format!("r{n}"), name, format!("pick_row:{entity}:{}", pick_row_key(name))).on(row == Some(name.as_str()))));
        let name = self.find_asked(entity).map_or_else(|| name_from_id(entity), |t| t.e.name());
        Some(Sheet { title: tc!("of the home screen", "Row"), subtitle: Some(name), footnote: None, rows })
    }

    /// What a room's sheet lists that can be a favourite: its scenes, its devices and its
    /// lesser switches. With no room, what has none.
    pub(crate) fn listed_for_picks(&self, room: Option<usize>) -> impl Iterator<Item = &Thing> {
        let scenes = self.scenes(room).filter(move |_| room.is_some());
        scenes.chain(self.devices(room)).chain(self.within(room).filter(|t| t.extra)).filter(|t| t.e.domain().picked())
    }

    /// A room's things, each with a press that puts it among the favourites or takes it out.
    pub(crate) fn picks_sheet(&self, area: &str) -> Option<Sheet> {
        let room = if area.is_empty() { None } else { Some(self.rooms.iter().position(|room| room.id == area)?) };
        let rows = self
            .listed_for_picks(room)
            .map(|t| {
                let picked = self.picks.contains(&t.e.id);
                SheetRow::press(&t.e.id, &t.name, format!("pick_{}:{}", if picked { "off" } else { "on" }, t.e.id)).glyph(glyph(&t.e)).on(picked).value(switched(picked))
            })
            .collect();
        let subtitle = room.map_or_else(|| t!("Not in a room"), |i| self.rooms[i].name.clone());
        Some(Sheet { title: t!("Favourites"), subtitle: Some(subtitle), footnote: None, rows })
    }

    /// The sheet of a favourite that Home Assistant no longer has.
    pub(crate) fn gone_sheet(&self, entity: &str) -> Sheet {
        let mut rows = vec![SheetRow::text("state", t!("Not in Home Assistant")).subtitle(t!("If it was renamed there, search for its new name and add that"))];
        rows.extend(self.favourite_rows(entity));
        Sheet { title: name_from_id(entity), subtitle: None, footnote: None, rows }
    }
}
