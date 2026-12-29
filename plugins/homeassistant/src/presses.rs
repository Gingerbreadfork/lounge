//! Presses.

use super::*;

/// An entity id as Home Assistant writes one, and nothing that could reach another address.
pub(crate) fn entity_id(text: &str) -> Option<&str> {
    let plain = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    let (domain, object) = text.split_once('.')?;
    (plain(domain) && plain(object)).then_some(text)
}

/// An area id, or the empty one that stands for no room.
pub(crate) fn area_id(text: &str) -> Option<&str> {
    text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_').then_some(text)
}

/// What a tile or a sheet row asks for, as its action spells it: a verb, the thing, and for
/// some what to change and to what.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Press<'a> {
    Toggle(&'a str),
    Scene(&'a str),
    Script(&'a str),
    Lock(&'a str),
    Unlock(&'a str),
    Camera(&'a str),
    Step { entity: &'a str, what: &'a str, by: f64 },
    Set { entity: &'a str, what: &'a str, value: &'a str },
    Cover { entity: &'a str, verb: &'a str },
    Media { entity: &'a str, verb: &'a str },
    Vacuum { entity: &'a str, verb: &'a str },
    Alarm { entity: &'a str, verb: &'a str },
    AllOff(&'a str),
    AllOn(&'a str),
    Here(&'a str),
    /// A room's own row on the home screen, turned on or off.
    Row(&'a str, bool),
    /// A thing put among the favourites, or taken out.
    Pick(&'a str, bool),
    /// A favourite moved along its row, earlier or later.
    Place(&'a str, i64),
    /// A favourite moved to the row whose name sums to the key, or with no key to the first.
    PickRow(&'a str, &'a str),
}

impl<'a> Press<'a> {
    pub(crate) fn parse(action: &'a str) -> Option<Press<'a>> {
        let (verb, rest) = action.split_once(':')?;
        let of = |text: &'a str, kinds: &[Domain]| entity_id(text).filter(|e| Domain::of(e).is_some_and(|d| kinds.contains(&d)));
        let one = |kinds: &[Domain]| of(rest, kinds);
        // The thing and one of the verbs its kind knows.
        let two = |kind: Domain, verbs: &[&'static str]| {
            let (entity, verb) = rest.split_once(':')?;
            Some((of(entity, &[kind])?, *verbs.iter().find(|known| **known == verb)?))
        };
        // The thing, what to change, and the rest as the value, colons and all.
        let three = || {
            let mut parts = rest.splitn(3, ':');
            let entity = entity_id(parts.next()?).filter(|e| Domain::of(e).is_some())?;
            Some((entity, parts.next().filter(|what| !what.is_empty())?, parts.next().filter(|value| !value.is_empty())?))
        };
        Some(match verb {
            "toggle" => Press::Toggle(one(&[Domain::Light, Domain::Switch, Domain::Toggle, Domain::Fan, Domain::Humidifier, Domain::Lock])?),
            "scene" => Press::Scene(one(&[Domain::Scene])?),
            "script" => Press::Script(one(&[Domain::Script])?),
            "lock" => Press::Lock(one(&[Domain::Lock])?),
            "unlock" => Press::Unlock(one(&[Domain::Lock])?),
            "camera" => Press::Camera(one(&[Domain::Camera])?),
            "step" => {
                let (entity, what, by) = three()?;
                Press::Step { entity, what, by: by.parse::<f64>().ok().filter(|by| by.is_finite() && by.abs() <= 100.0)? }
            }
            "set" => {
                let (entity, what, value) = three()?;
                Press::Set { entity, what, value }
            }
            "cover" => {
                let (entity, verb) = two(Domain::Cover, &["open", "close", "stop", "toggle", "open_asked", "close_asked"])?;
                Press::Cover { entity, verb }
            }
            "media" => {
                let (entity, verb) = two(Domain::Media, &["play_pause", "next", "previous", "mute", "on", "off"])?;
                Press::Media { entity, verb }
            }
            "vacuum" => {
                let (entity, verb) = two(Domain::Vacuum, &["start", "pause", "dock", "locate"])?;
                Press::Vacuum { entity, verb }
            }
            "alarm" => {
                let (entity, verb) = two(Domain::Alarm, &["home", "away", "night", "disarm"])?;
                Press::Alarm { entity, verb }
            }
            "all_off" => Press::AllOff(area_id(rest)?),
            "all_on" => Press::AllOn(area_id(rest).filter(|area| !area.is_empty())?),
            "here" => Press::Here(area_id(rest)?),
            "row_on" | "row_off" => Press::Row(area_id(rest).filter(|area| !area.is_empty())?, verb == "row_on"),
            "pick_on" => Press::Pick(entity_id(rest).filter(|e| Domain::of(e).is_some_and(Domain::picked))?, true),
            // One that is among them can always be taken out.
            "pick_off" => Press::Pick(entity_id(rest)?, false),
            "pick_row" => {
                let (entity, key) = rest.split_once(':')?;
                Press::PickRow(entity_id(entity)?, Some(key).filter(|key| key.bytes().all(|b| b.is_ascii_hexdigit()))?)
            }
            "pick_move" => {
                let (entity, by) = rest.split_once(':')?;
                Press::Place(entity_id(entity)?, match by {
                    "-1" => -1,
                    "+1" => 1,
                    _ => return None,
                })
            }
            _ => return None,
        })
    }

    /// The one thing the press is about, when it is about one.
    pub(crate) fn entity(&self) -> Option<&'a str> {
        match *self {
            Press::Toggle(e) | Press::Scene(e) | Press::Script(e) | Press::Lock(e) | Press::Unlock(e) | Press::Camera(e) => Some(e),
            Press::Step { entity, .. } | Press::Set { entity, .. } | Press::Cover { entity, .. } | Press::Media { entity, .. } | Press::Vacuum { entity, .. } | Press::Alarm { entity, .. } => Some(entity),
            Press::AllOff(_) | Press::AllOn(_) | Press::Here(_) | Press::Row(..) | Press::Pick(..) | Press::Place(..) | Press::PickRow(..) => None,
        }
    }

    /// Whether the thing is read before the call. A call on something gone or unreachable
    /// succeeds and does nothing, so only a read can tell. Dimming leaves the read out, to keep
    /// up with a held key.
    pub(crate) fn reads_first(&self) -> bool {
        !matches!(self, Press::Step { what: "brightness", .. })
    }
}

/// One call to a Home Assistant service, and what to say once it has worked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Call {
    /// The service as its address ends: "light/turn_on".
    pub(crate) service: String,
    pub(crate) data: Value,
    pub(crate) say: Option<String>,
}

impl Call {
    pub(crate) fn new(service: &str, data: Value) -> Call {
        Call { service: service.into(), data, say: None }
    }

    fn saying(mut self, words: String) -> Call {
        self.say = Some(words);
        self
    }
}

/// The call a press makes, given the thing as it stands now. Nothing comes back for a press
/// that does not suit the thing.
pub(crate) fn plan(press: &Press, fresh: Option<&Entity>) -> Option<Call> {
    let on = |entity: &str, service: &str| Call::new(service, json!({"entity_id": entity}));
    let with = |entity: &str, service: &str, key: &str, value: Value| Call::new(service, json!({"entity_id": entity, key: value}));
    if let Press::Step { entity, what: "brightness", by } = *press {
        return (Domain::of(entity) == Some(Domain::Light)).then(|| with(entity, "light/turn_on", "brightness_step_pct", json!(by.round() as i64)));
    }
    let e = fresh?;
    let a = &e.a;
    let name = e.name();
    let state = e.state.as_str();
    let flag = |value: &str| match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    Some(match *press {
        // A lock is only ever locked by a press that could go either way.
        Press::Toggle(id) if e.domain() == Domain::Lock => on(id, "lock/lock"),
        Press::Toggle(id) => {
            let domain = id.split_once('.')?.0;
            if state == "on" { on(id, &format!("{domain}/turn_off")).saying(tc!("after a press", "{name} off", name = name)) } else { on(id, &format!("{domain}/turn_on")).saying(tc!("after a press", "{name} on", name = name)) }
        }
        // Translators: said once a scene has been set. {name} is the scene's name.
        Press::Scene(id) => on(id, "scene/turn_on").saying(tc!("after a press", "{name} set", name = name)),
        // Calling a script by its own name waits for it to end, and turning it on does not.
        // Translators: said once a script has been started. {name} is the script's name.
        Press::Script(id) => on(id, "script/turn_on").saying(tc!("after a press", "{name} started", name = name)),
        Press::Lock(id) => on(id, "lock/lock"),
        Press::Unlock(id) => on(id, "lock/unlock"),
        Press::Step { entity, what, by } => match (e.domain(), what) {
            (Domain::Media, "volume") => with(entity, "media_player/volume_set", "volume_level", json!(((a.volume_level? * 100.0 + by).clamp(0.0, 100.0)).round() / 100.0)),
            // A garage door or a gate has no row that steps it, and a cover that may be one is
            // moved from shut only by a row that asks.
            (Domain::Cover, _) if e.garage_like() || (e.may_let_in() && e.shut()) => return None,
            (Domain::Cover, "position") => with(entity, "cover/set_cover_position", "position", json!((a.current_position? + by).clamp(0.0, 100.0).round() as i64)),
            (Domain::Cover, "tilt") => with(entity, "cover/set_cover_tilt_position", "tilt_position", json!((a.current_tilt_position? + by).clamp(0.0, 100.0).round() as i64)),
            (Domain::Fan, "speed") => {
                let notch = a.percentage_step.filter(|step| *step > 0.0)?;
                let now = if state == "on" { a.percentage.unwrap_or(0.0) } else { 0.0 };
                let notches = (100.0 / notch).round();
                with(entity, "fan/set_percentage", "percentage", json!((((now / notch).round() + by.signum()).clamp(0.0, notches) * notch).min(100.0).round() as i64))
            }
            _ => return None,
        },
        Press::Set { entity, what, value } => {
            let number = || value.parse::<f64>().ok().filter(|n| n.is_finite());
            match (e.domain(), what) {
                (Domain::Climate, "temperature") => with(entity, "climate/set_temperature", "temperature", json!(number()?)),
                (Domain::WaterHeater, "temperature") => with(entity, "water_heater/set_temperature", "temperature", json!(number()?)),
                (Domain::Climate, "low") => Call::new("climate/set_temperature", json!({"entity_id": entity, "target_temp_low": number()?, "target_temp_high": a.target_temp_high?})),
                (Domain::Climate, "high") => Call::new("climate/set_temperature", json!({"entity_id": entity, "target_temp_low": a.target_temp_low?, "target_temp_high": number()?})),
                (Domain::Climate, "mode") => with(entity, "climate/set_hvac_mode", "hvac_mode", json!(value)),
                (Domain::Humidifier, "mode") => with(entity, "humidifier/set_mode", "mode", json!(value)),
                (Domain::WaterHeater, "mode") => with(entity, "water_heater/set_operation_mode", "operation_mode", json!(value)),
                (Domain::Climate, "preset") => with(entity, "climate/set_preset_mode", "preset_mode", json!(value)),
                (Domain::Fan, "preset") => with(entity, "fan/set_preset_mode", "preset_mode", json!(value)),
                (Domain::Climate, "fan") => with(entity, "climate/set_fan_mode", "fan_mode", json!(value)),
                (Domain::Vacuum, "fan") => with(entity, "vacuum/set_fan_speed", "fan_speed", json!(value)),
                (Domain::Light, "kelvin") => with(entity, "light/turn_on", "color_temp_kelvin", json!(number().filter(|k| (1000.0..=12000.0).contains(k))?.round() as i64)),
                (Domain::Light, "colour") => {
                    let rgb = u32::from_str_radix(value, 16).ok().filter(|_| value.len() == 6)?;
                    with(entity, "light/turn_on", "rgb_color", json!([rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff]))
                }
                (Domain::Media, "source") => with(entity, "media_player/select_source", "source", json!(value)),
                (Domain::Humidifier, "humidity") => with(entity, "humidifier/set_humidity", "humidity", json!(number().filter(|h| (0.0..=100.0).contains(h))?.round() as i64)),
                (Domain::Fan, "oscillating") => with(entity, "fan/oscillate", "oscillating", json!(flag(value)?)),
                (Domain::WaterHeater, "away") => with(entity, "water_heater/set_away_mode", "away_mode", json!(flag(value)?)),
                _ => return None,
            }
        }
        Press::Cover { entity, verb } => {
            // A cover that takes a position and no order to open or close is sent to its ends.
            let to = |bit: u32, service: &str, end: i64| if e.supports(bit) || a.current_position.is_none() { on(entity, service) } else { with(entity, "cover/set_cover_position", "position", json!(end)) };
            let asked = matches!(verb, "open_asked" | "close_asked");
            match (verb, state) {
                ("stop", _) => on(entity, "cover/stop_cover").saying(tc!("after a press", "{name} stopped", name = name)),
                // A press drawn while the cover passed for a blind moves nothing once it may be a
                // door or a gate, which only a row that asked moves.
                _ if e.may_let_in() && !asked => return None,
                ("toggle", "opening" | "closing") => on(entity, "cover/stop_cover").saying(tc!("after a press", "{name} stopped", name = name)),
                ("open" | "open_asked", _) | ("toggle", "closed") => to(1, "cover/open_cover", 100).saying(tc!("after a press", "{name} opening", name = name)),
                _ => to(2, "cover/close_cover", 0).saying(tc!("after a press", "{name} closing", name = name)),
            }
        }
        Press::Media { entity, verb } => match (verb, state) {
            ("on", _) | ("play_pause", "off" | "standby") => on(entity, "media_player/turn_on").saying(tc!("after a press", "{name} on", name = name)),
            ("off", _) => on(entity, "media_player/turn_off").saying(tc!("after a press", "{name} off", name = name)),
            ("play_pause", "playing" | "buffering") => on(entity, "media_player/media_pause").saying(tc!("after a press", "{name} paused", name = name)),
            ("play_pause", _) => on(entity, "media_player/media_play").saying(tc!("after a press", "{name} playing", name = name)),
            ("next", _) => on(entity, "media_player/media_next_track"),
            ("previous", _) => on(entity, "media_player/media_previous_track"),
            _ => with(entity, "media_player/volume_mute", "is_volume_muted", json!(a.is_volume_muted != Some(true))),
        },
        Press::Vacuum { entity, verb } => match verb {
            "start" => on(entity, "vacuum/start").saying(tc!("after a press", "{name} cleaning", name = name)),
            "pause" => on(entity, "vacuum/pause").saying(tc!("after a press", "{name} paused", name = name)),
            "dock" => on(entity, "vacuum/return_to_base").saying(tc!("after a press", "{name} going home", name = name)),
            _ => on(entity, "vacuum/locate"),
        },
        Press::Alarm { entity, verb } => match verb {
            "home" => on(entity, "alarm_control_panel/alarm_arm_home"),
            "away" => on(entity, "alarm_control_panel/alarm_arm_away"),
            "night" => on(entity, "alarm_control_panel/alarm_arm_night"),
            _ => on(entity, "alarm_control_panel/alarm_disarm"),
        },
        Press::Camera(_) | Press::AllOff(_) | Press::AllOn(_) | Press::Here(_) | Press::Row(..) | Press::Pick(..) | Press::Place(..) | Press::PickRow(..) => return None,
    })
}

/// What to say of a lock or an alarm, which may take a while or fail, from its state after the
/// call. Nothing comes back for a call on anything else.
pub(crate) fn outcome(call: &Call, name: &str, state: &str) -> Option<String> {
    let armed = state.starts_with("armed");
    Some(match (call.service.as_str(), state) {
        ("lock/lock" | "lock/unlock", "jammed") => t!("{name} is jammed. Check the lock, then try again.", name = brief(name)),
        ("lock/lock", "locked") => tc!("after a press", "{name} locked", name = name),
        ("lock/lock", _) => tc!("after a press", "{name} locking", name = name),
        ("lock/unlock", "unlocked" | "open") => tc!("after a press", "{name} unlocked", name = name),
        ("lock/unlock", _) => tc!("after a press", "{name} unlocking", name = name),
        ("alarm_control_panel/alarm_disarm", "disarmed") => tc!("after a press", "{name} disarmed", name = name),
        ("alarm_control_panel/alarm_disarm", _) => tc!("after a press", "{name} disarming", name = name),
        (service, _) if service.starts_with("alarm_control_panel/alarm_arm") && armed => tc!("after a press", "{name} armed", name = name),
        (service, _) if service.starts_with("alarm_control_panel/alarm_arm") => tc!("after a press", "{name} arming", name = name),
        _ => return None,
    })
}

impl Home {
    /// Every light of a room, or with no room every light of the home, turned on or off in one
    /// call that names each of them.
    pub(crate) fn all_lights(&self, area: &str, on: bool) -> Option<Call> {
        let room = if area.is_empty() { None } else { Some(self.rooms.iter().position(|room| room.id == area)?) };
        let lights: Vec<&Thing> = self.of(Domain::Light).filter(|t| !t.e.unavailable() && (room.is_none() || t.room == room)).collect();
        if lights.is_empty() {
            return None;
        }
        let ids: Vec<&str> = lights.iter().map(|t| t.e.id.as_str()).collect();
        let say = match room {
            // Translators: said once a room's lights have been turned on. {room} is the room's name.
            Some(i) if on => tc!("after a press", "{room} lights on", room = self.rooms[i].name),
            // Translators: said once a room's lights have been turned off. {room} is the room's name.
            Some(i) => tc!("after a press", "{room} lights off", room = self.rooms[i].name),
            None => match self.lamps(self.things.iter()).iter().filter(|t| t.e.is_on()).count() {
                0 => tc!("after a press", "All lights off"),
                // Translators: said once the lights that were on have been turned off.
                lit => tn!(lit, "{n} light off", "{n} lights off"),
            },
        };
        Some(Call::new(if on { "light/turn_on" } else { "light/turn_off" }, json!({"entity_id": ids})).saying(say))
    }
}
