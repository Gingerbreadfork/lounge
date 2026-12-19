//! Words.

use super::*;

/// A name on one line: no control characters, single spaces, and without a last word that only
/// repeats an earlier one, as "Front door Door" does. A number or a single letter at the end
/// tells one thing from another, as in "Bedroom 2 Lamp 2", so it stays unless it follows itself.
pub(crate) fn tidy_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut words: Vec<&str> = clean.split_whitespace().collect();
    let tells_apart = |word: &str| word.chars().count() == 1 || word.chars().any(char::is_numeric);
    if let Some((last, rest)) = words.split_last()
        && rest.iter().any(|word| word.eq_ignore_ascii_case(last))
        && (!tells_apart(last) || rest.last().is_some_and(|before| before.eq_ignore_ascii_case(last)))
    {
        words.pop();
    }
    words.join(" ")
}

/// "light.bed_light" as "Bed light".
pub(crate) fn name_from_id(entity: &str) -> String {
    let object = entity.split_once('.').map_or(entity, |(_, object)| object);
    capitalised(&object.replace('_', " "))
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn uncapitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A thing's name inside its room: without the room's name in front, and the kind's own word
/// when nothing else is left.
pub(crate) fn short_name(name: &str, room: Option<&str>, e: &Entity) -> String {
    let Some(room) = room else { return name.to_string() };
    let starts = name.len() >= room.len() && name.is_char_boundary(room.len()) && name[..room.len()].eq_ignore_ascii_case(room);
    let rest = if starts { &name[room.len()..] } else { return name.to_string() };
    // "Kitchenette lamp" is not the kitchen's.
    if rest.chars().next().is_some_and(char::is_alphanumeric) {
        return name.to_string();
    }
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '-');
    if !rest.is_empty() {
        return capitalised(rest);
    }
    match e.domain() {
        Domain::Light if e.is_group() => t!("Lights"),
        Domain::Media if e.class() == "tv" => t!("TV"),
        domain => domain.noun(),
    }
}

/// "1 light", "3 lights", as the log counts them.
pub(crate) fn counted(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// A temperature with a true minus sign: whole degrees in Fahrenheit, and otherwise a decimal
/// only when there is one to show.
pub(crate) fn degrees(temperature: f64, fahrenheit: bool) -> String {
    let tenths = if fahrenheit { temperature.round() * 10.0 } else { (temperature * 10.0).round() };
    let (whole, tenth) = ((tenths.abs() / 10.0).trunc() as i64, (tenths.abs() % 10.0).round() as i64);
    let sign = if tenths < 0.0 { "\u{2212}" } else { "" };
    if tenth == 0 { format!("{sign}{whole}°") } else { format!("{sign}{}°", sdk::words::decimal(tenths.abs() / 10.0, 1)) }
}

/// A share of a whole as "60%".
pub(crate) fn percent(value: f64) -> String {
    // Translators: {share} is a whole number, as in 60%.
    t!("{share}%", share = value.round() as i64)
}

/// A lamp's brightness, which Home Assistant counts to 255, as a share. A lit lamp is never at 0%.
pub(crate) fn level(brightness: f64) -> String {
    percent((brightness / 255.0 * 100.0).max(1.0))
}

/// How long a thing has stood as it does, in the largest unit that fits: "For 40 minutes",
/// "For 1 hour", "For 3 days".
pub(crate) fn span(ms: i64) -> String {
    let minutes = (ms / 60_000).max(1);
    match minutes {
        // Translators: how long a door has been open or a lock unlocked.
        ..60 => tn!(minutes, "For {n} minute", "For {n} minutes"),
        // Translators: how long a door has been open or a lock unlocked.
        60..2_880 => tn!(minutes / 60, "For {n} hour", "For {n} hours"),
        // Translators: how long a door has been open or a lock unlocked.
        _ => tn!(minutes / 1_440, "For {n} day", "For {n} days"),
    }
}

/// One of Home Assistant's own words for a state or a mode, such as "heat_cool" or "fan_only",
/// as people read it. A word a device made up is shown as it came, tidied.
pub(crate) fn worded(value: &str) -> String {
    known(value, false).unwrap_or_else(|| plain(value))
}

/// The same word as it follows a comma: "heat" in "Kitchen, heat".
fn worded_after(value: &str) -> String {
    known(value, true).unwrap_or_else(|| uncapitalised(&plain(value)))
}

/// A word as it came, with spaces for its underscores and a capital first.
pub(crate) fn plain(value: &str) -> String {
    capitalised(&value.replace('_', " "))
}

/// The wording for a state or a mode Home Assistant itself names. `after` asks for the one that
/// follows a comma.
pub(crate) fn known(value: &str, after: bool) -> Option<String> {
    Some(match value {
        "on" => if after { tc!("state, after a comma", "on") } else { tc!("state", "On") },
        "off" => if after { tc!("state, after a comma", "off") } else { tc!("state", "Off") },
        "unknown" => if after { tc!("state, after a comma", "unknown") } else { tc!("state", "Unknown") },
        "open" => if after { tc!("state, after a comma", "open") } else { tc!("state", "Open") },
        "closed" => if after { tc!("state, after a comma", "closed") } else { tc!("state", "Closed") },
        "opening" => if after { tc!("state, after a comma", "opening") } else { tc!("state", "Opening") },
        "closing" => if after { tc!("state, after a comma", "closing") } else { tc!("state", "Closing") },
        "locked" => if after { tc!("state, after a comma", "locked") } else { tc!("state", "Locked") },
        "unlocked" => if after { tc!("state, after a comma", "unlocked") } else { tc!("state", "Unlocked") },
        "locking" => if after { tc!("state, after a comma", "locking") } else { tc!("state", "Locking") },
        "unlocking" => if after { tc!("state, after a comma", "unlocking") } else { tc!("state", "Unlocking") },
        "jammed" => if after { tc!("state, after a comma", "jammed") } else { tc!("state", "Jammed") },
        "playing" => if after { tc!("state, after a comma", "playing") } else { tc!("state", "Playing") },
        "paused" => if after { tc!("state, after a comma", "paused") } else { tc!("state", "Paused") },
        "idle" => if after { tc!("state, after a comma", "idle") } else { tc!("state", "Idle") },
        "standby" => if after { tc!("state, after a comma", "standby") } else { tc!("state", "Standby") },
        "buffering" => if after { tc!("state, after a comma", "buffering") } else { tc!("state", "Buffering") },
        "cleaning" => if after { tc!("state, after a comma", "cleaning") } else { tc!("state", "Cleaning") },
        "docked" => if after { tc!("state, after a comma", "docked") } else { tc!("state", "Docked") },
        "disarmed" => if after { tc!("state, after a comma", "disarmed") } else { tc!("state", "Disarmed") },
        "arming" => if after { tc!("state, after a comma", "arming") } else { tc!("state", "Arming") },
        "disarming" => if after { tc!("state, after a comma", "disarming") } else { tc!("state", "Disarming") },
        "triggered" => if after { tc!("state, after a comma", "triggered") } else { tc!("state", "Triggered") },
        "recording" => if after { tc!("state, after a comma", "recording") } else { tc!("state", "Recording") },
        "streaming" => if after { tc!("state, after a comma", "streaming") } else { tc!("state", "Streaming") },
        "heat" => if after { tc!("mode, after a comma", "heat") } else { tc!("mode", "Heat") },
        "cool" => if after { tc!("mode, after a comma", "cool") } else { tc!("mode", "Cool") },
        "heat_cool" => if after { tc!("mode, after a comma", "heat and cool") } else { tc!("mode", "Heat and cool") },
        "auto" => if after { tc!("mode, after a comma", "auto") } else { tc!("mode", "Auto") },
        "dry" => if after { tc!("mode, after a comma", "dry") } else { tc!("mode", "Dry") },
        "fan_only" => if after { tc!("mode, after a comma", "fan only") } else { tc!("mode", "Fan only") },
        "none" => if after { tc!("mode, after a comma", "none") } else { tc!("mode", "None") },
        "eco" => if after { tc!("mode, after a comma", "eco") } else { tc!("mode", "Eco") },
        "away" => if after { tc!("mode, after a comma", "away") } else { tc!("mode", "Away") },
        "boost" => if after { tc!("mode, after a comma", "boost") } else { tc!("mode", "Boost") },
        "comfort" => if after { tc!("mode, after a comma", "comfort") } else { tc!("mode", "Comfort") },
        "home" => if after { tc!("mode, after a comma", "home") } else { tc!("mode", "Home") },
        "sleep" => if after { tc!("mode, after a comma", "sleep") } else { tc!("mode", "Sleep") },
        "activity" => if after { tc!("mode, after a comma", "activity") } else { tc!("mode", "Activity") },
        "low" => if after { tc!("mode, after a comma", "low") } else { tc!("mode", "Low") },
        "medium" => if after { tc!("mode, after a comma", "medium") } else { tc!("mode", "Medium") },
        "high" => if after { tc!("mode, after a comma", "high") } else { tc!("mode", "High") },
        "top" => if after { tc!("mode, after a comma", "top") } else { tc!("mode", "Top") },
        "middle" => if after { tc!("mode, after a comma", "middle") } else { tc!("mode", "Middle") },
        "focus" => if after { tc!("mode, after a comma", "focus") } else { tc!("mode", "Focus") },
        "diffuse" => if after { tc!("mode, after a comma", "diffuse") } else { tc!("mode", "Diffuse") },
        "electric" => if after { tc!("mode, after a comma", "electric") } else { tc!("mode", "Electric") },
        "performance" => if after { tc!("mode, after a comma", "performance") } else { tc!("mode", "Performance") },
        "high_demand" => if after { tc!("mode, after a comma", "high demand") } else { tc!("mode", "High demand") },
        "heat_pump" => if after { tc!("mode, after a comma", "heat pump") } else { tc!("mode", "Heat pump") },
        "gas" => if after { tc!("mode, after a comma", "gas") } else { tc!("mode", "Gas") },
        "normal" => if after { tc!("mode, after a comma", "normal") } else { tc!("mode", "Normal") },
        "baby" => if after { tc!("mode, after a comma", "baby") } else { tc!("mode", "Baby") },
        _ => return None,
    })
}

/// The names once each, in the order they first come.
pub(crate) fn once_each(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = Vec::new();
    for name in names {
        if !seen.contains(&name) {
            seen.push(name);
        }
    }
    seen
}

/// A list of names for a second line: "Ana and Ben", "Kitchen, Hall, Office".
pub(crate) fn listed(names: &[String]) -> String {
    match names {
        [_, _] => sdk::words::list(names),
        _ => commas(names),
    }
}

/// Names with a comma between each: "Kitchen, Hall, Office".
pub(crate) fn commas(names: &[String]) -> String {
    let mut rest = names.iter();
    let Some(first) = rest.next() else { return String::new() };
    // Translators: two names in a list, as in "Kitchen, Hall, Office".
    rest.fold(first.clone(), |said, next| t!("{first}, {next}", first = said, next = next))
}

/// How a thing stands, as a tile's second line. A device that does not answer says so whatever it is.
pub(crate) fn line(e: &Entity, fahrenheit: bool) -> String {
    stands(e, fahrenheit, false)
}

/// The same as it follows a room's name and a comma: "on, 60%" in "Kitchen, on, 60%".
pub(crate) fn line_after(e: &Entity, fahrenheit: bool) -> String {
    stands(e, fahrenheit, true)
}

/// How a thing stands, worded to stand alone or, with `after`, to follow a comma.
pub(crate) fn stands(e: &Entity, fahrenheit: bool, after: bool) -> String {
    if e.unavailable() {
        return if after { tc!("after a comma", "not responding") } else { t!("Not responding") };
    }
    let a = &e.a;
    let state = e.state.as_str();
    let word = |value: &str| if after { worded_after(value) } else { worded(value) };
    let temperature = |t: f64| degrees(t, fahrenheit);
    match e.domain() {
        Domain::Light => match (state, a.brightness.filter(|_| e.dimmable())) {
            ("on", Some(brightness)) => on_at(&level(brightness), after),
            _ => word(state),
        },
        Domain::Fan => match (state, a.percentage, a.preset_mode.as_deref()) {
            // Translators: {mode} is a fan's mode, such as "auto".
            ("on", _, Some(preset)) => if after { tc!("after a comma", "on, {mode}", mode = worded_after(preset)) } else { t!("On, {mode}", mode = worded_after(preset)) },
            ("on", Some(speed), _) => on_at(&percent(speed), after),
            _ => word(state),
        },
        Domain::Cover => match (state, a.current_position) {
            ("opening" | "closing", _) => word(state),
            // Translators: how far a blind is open, as in "40% open".
            ("open", Some(position)) if position > 0.0 && position < 100.0 => if after { tc!("after a comma", "{position} open", position = percent(position)) } else { t!("{position} open", position = percent(position)) },
            _ => word(state),
        },
        Domain::Climate => climate_line(e, fahrenheit, after),
        Domain::Media => match (state, a.media_title.as_deref().map(str::trim).filter(|title| !title.is_empty())) {
            // Translators: {title} is what a speaker or a TV is playing.
            ("playing", Some(title)) => if after { tc!("after a comma", "playing, {title}", title = title) } else { t!("Playing, {title}", title = title) },
            // Translators: {title} is what a speaker or a TV was playing when it was paused.
            ("paused", Some(title)) => if after { tc!("after a comma", "paused, {title}", title = title) } else { t!("Paused, {title}", title = title) },
            _ => word(state),
        },
        Domain::Vacuum => match state {
            // Translators: a robot vacuum on its way back to its dock.
            "returning" => if after { tc!("after a comma", "going home") } else { t!("Going home") },
            "error" => if after { tc!("after a comma", "needs attention") } else { t!("Needs attention") },
            _ => word(state),
        },
        Domain::Scene => if after { tc!("after a comma", "scene") } else { t!("Scene") },
        // Translators: a script that is running now.
        Domain::Script if state == "on" => if after { tc!("after a comma", "running") } else { t!("Running") },
        Domain::Script => if after { tc!("after a comma", "script") } else { t!("Script") },
        Domain::Humidifier => match (state, a.current_humidity, a.humidity) {
            ("off", ..) => word("off"),
            (_, now, Some(target)) => set_to(now.map(percent), &percent(target), after),
            _ => word(state),
        },
        Domain::WaterHeater => match (state, a.current_temperature, a.temperature) {
            ("off", ..) => word("off"),
            (_, now, Some(target)) => set_to(now.map(temperature), &temperature(target), after),
            _ => word(state),
        },
        Domain::Alarm => match state {
            // Translators: an alarm armed in its mode for when people are at home.
            "armed_home" => if after { tc!("after a comma", "armed, home") } else { t!("Armed, home") },
            // Translators: an alarm armed in its mode for when everyone is out.
            "armed_away" => if after { tc!("after a comma", "armed, away") } else { t!("Armed, away") },
            // Translators: an alarm armed in its mode for the night.
            "armed_night" => if after { tc!("after a comma", "armed, night") } else { t!("Armed, night") },
            // Translators: an alarm armed in its mode for when the home is left for days.
            "armed_vacation" => if after { tc!("after a comma", "armed, vacation") } else { t!("Armed, vacation") },
            "armed_custom_bypass" => if after { tc!("state, after a comma", "armed") } else { tc!("state", "Armed") },
            // Translators: an alarm counting down before it sounds, so the person coming in can disarm it.
            "pending" => if after { tc!("after a comma", "entry delay") } else { t!("Entry delay") },
            _ => word(state),
        },
        Domain::Person => match state {
            "home" => if after { tc!("presence, after a comma", "home") } else { tc!("presence", "Home") },
            "not_home" => if after { tc!("presence, after a comma", "away") } else { tc!("presence", "Away") },
            // Anywhere else is a zone, named as the home named it.
            zone => if after { uncapitalised(&plain(zone)) } else { plain(zone) },
        },
        _ => word(state),
    }
}

/// "On, 60%" for a lamp's brightness or a fan's speed.
fn on_at(level: &str, after: bool) -> String {
    // Translators: {level} is a lamp's brightness or a fan's speed, such as 60%.
    if after { tc!("after a comma", "on, {level}", level = level) } else { t!("On, {level}", level = level) }
}

/// "45%, set to 50%", or "Set to 50%" where there is no reading.
fn set_to(now: Option<String>, target: &str, after: bool) -> String {
    match now {
        // Translators: {now} is a reading and {target} what the device is set to: temperatures such as 21°, or humidities such as 50%.
        Some(now) => if after { tc!("after a comma", "{now}, set to {target}", now = now, target = target) } else { t!("{now}, set to {target}", now = now, target = target) },
        // Translators: {target} is what a device is set to: a temperature such as 21°, or a humidity such as 50%.
        None => if after { tc!("after a comma", "set to {target}", target = target) } else { t!("Set to {target}", target = target) },
    }
}

/// A thermostat's line: how warm it is, and what it is set to or is doing about it.
fn climate_line(e: &Entity, fahrenheit: bool, after: bool) -> String {
    let a = &e.a;
    let temperature = |t: f64| degrees(t, fahrenheit);
    let now = a.current_temperature.map(temperature);
    let between = a.target_temp_low.zip(a.target_temp_high).map(|(low, high)| (temperature(low), temperature(high)));
    let doing = a.hvac_action.as_deref();
    match (e.state.as_str(), now, between, a.temperature.map(temperature)) {
        // Translators: a thermostat that is off, and {now} is how warm the room is, such as 19°.
        ("off", Some(now), ..) => if after { tc!("after a comma", "off, {now}", now = now) } else { t!("Off, {now}", now = now) },
        ("off", None, ..) => if after { worded_after("off") } else { worded("off") },
        // Translators: {now} is how warm the room is, and the thermostat keeps it between {low} and {high}.
        (_, Some(now), Some((low, high)), _) => if after { tc!("after a comma", "{now}, {low} to {high}", now = now, low = low, high = high) } else { t!("{now}, {low} to {high}", now = now, low = low, high = high) },
        (_, Some(now), None, Some(target)) => match doing {
            // Translators: {now} is how warm the room is and {target} how warm the thermostat is making it.
            Some("heating" | "preheating") => if after { tc!("after a comma", "{now}, heating to {target}", now = now, target = target) } else { t!("{now}, heating to {target}", now = now, target = target) },
            // Translators: {now} is how warm the room is and {target} how cool the thermostat is making it.
            Some("cooling") => if after { tc!("after a comma", "{now}, cooling to {target}", now = now, target = target) } else { t!("{now}, cooling to {target}", now = now, target = target) },
            _ => set_to(Some(now), &target, after),
        },
        (_, Some(now), None, None) => now,
        // Translators: the two temperatures a thermostat keeps the room between.
        (_, None, Some((low, high)), _) => if after { tc!("after a comma", "{low} to {high}", low = low, high = high) } else { t!("{low} to {high}", low = low, high = high) },
        (_, None, None, Some(target)) => match doing {
            Some("heating" | "preheating") => if after { tc!("after a comma", "heating to {target}", target = target) } else { t!("Heating to {target}", target = target) },
            Some("cooling") => if after { tc!("after a comma", "cooling to {target}", target = target) } else { t!("Cooling to {target}", target = target) },
            _ => set_to(None, &target, after),
        },
        (state, None, None, None) => if after { worded_after(state) } else { worded(state) },
    }
}

/// The glyph Lounge draws for a thing.
pub(crate) fn glyph(e: &Entity) -> &'static str {
    match e.domain() {
        Domain::Scene => "scene",
        Domain::Script => "script",
        Domain::Light => "light",
        Domain::Cover => match e.class() {
            "garage" | "gate" => "garage",
            "door" => "door",
            "window" => "window",
            _ if e.garage_like() => "garage",
            _ => "blind",
        },
        Domain::Climate | Domain::WaterHeater => "thermostat",
        Domain::Fan => "fan",
        Domain::Media if e.class() == "tv" => "tv",
        Domain::Media => "speaker",
        Domain::Switch => "plug",
        Domain::Toggle => "toggle",
        Domain::Lock => "lock",
        Domain::Vacuum => "vacuum",
        Domain::Humidifier => "humidity",
        Domain::Alarm => "shield",
        Domain::Camera => "camera",
        Domain::Person => "person",
        Domain::Weather => "sun",
        Domain::BinarySensor if SMOKE.contains(&e.class()) => "smoke",
        Domain::BinarySensor if e.class() == "moisture" => "drop",
        Domain::BinarySensor if e.class() == "window" => "window",
        Domain::BinarySensor => "door",
        Domain::Sensor if e.class() == "battery" => "battery",
        Domain::Sensor => "thermostat",
    }
}

/// The weather in a couple of words, for the conditions Home Assistant names, said with
/// `sdk::tr` where it is shown.
pub(crate) fn sky(condition: &str) -> Option<&'static str> {
    Some(match condition {
        "clear-night" => mark!("Clear"),
        "cloudy" => mark!("Cloudy"),
        "fog" => mark!("Fog"),
        "hail" => mark!("Hail"),
        "lightning" => mark!("Thunderstorm"),
        "lightning-rainy" => mark!("Thunder and rain"),
        "partlycloudy" => mark!("Partly cloudy"),
        "pouring" => mark!("Heavy rain"),
        "rainy" => mark!("Rain"),
        "snowy" => mark!("Snow"),
        "snowy-rainy" => mark!("Sleet"),
        "sunny" => mark!("Sunny"),
        "windy" | "windy-variant" => mark!("Windy"),
        _ => return None,
    })
}
