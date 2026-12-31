//! Search.

use super::*;

/// Text as names are compared and put in order by: in lower case, and with ё as the е that Russian
/// often writes for it.
pub(crate) fn folded(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// Whether `query`, already [folded], starts a word of `name`. In Chinese any character may.
pub(crate) fn matches_words(name: &str, query: &str) -> bool {
    let name = folded(name);
    let Some(first) = query.chars().next() else { return true };
    name.match_indices(query).any(|(at, _)| !name[..at].chars().next_back().is_some_and(|before| sdk::words::carries_on(before, first)))
}

impl Home {
    /// Rooms first, then scenes, then devices. A result does what its tile does, so nothing
    /// that lets someone in moves on one press. `fresh` says whether the states are recent
    /// enough to show.
    pub(crate) fn search(&self, query: &str, limit: usize, fresh: bool) -> Vec<Item> {
        let query = folded(query.trim());
        if query.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<Item> = self
            .rooms
            .iter()
            .enumerate()
            .filter(|(_, room)| matches_words(&room.name, &query))
            .map(|(i, room)| Item { action: Action::sheet(format!("room:{}", room.id)), ..tile(format!("room:{}", room.id), &room.name, fresh.then(|| self.summary(Some(i))), "home") })
            .collect();
        let scene = |t: &&Thing| matches!(t.e.domain(), Domain::Scene | Domain::Script);
        let named = |t: &&Thing| t.e.domain().placed() && !t.extra && matches_words(&t.e.name(), &query);
        let things = self.things.iter().filter(named);
        for t in things.clone().filter(scene).chain(things.filter(|t| !scene(t))) {
            let mut item = self.tile(t, &t.e.name());
            let room = self.room_name(t).map(str::to_string);
            let words = item.subtitle.take().filter(|_| fresh && t.e.domain() != Domain::Scene);
            item.subtitle = match (room, words) {
                // Translators: {room} is the room a device is in and {state} how it stands, worded to follow the comma, as in "Kitchen, on, 60%".
                (Some(room), Some(_)) => Some(t!("{room}, {state}", room = room, state = line_after(&t.e, self.fahrenheit))),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => Some(t.e.domain().noun()),
            };
            if !fresh {
                item.on = None;
                item.tint = None;
            }
            found.push(item);
        }
        found.truncate(limit);
        found
    }
}
