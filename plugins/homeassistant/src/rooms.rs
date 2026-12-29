//! Rooms.

use super::*;

/// What the template answers with.
#[derive(Deserialize, Default)]
pub(crate) struct Rendered {
    #[serde(default)]
    pub(crate) areas: Vec<Area>,
    #[serde(default)]
    pub(crate) hidden: Vec<String>,
    /// Whether this Home Assistant has labels at all.
    #[serde(default)]
    pub(crate) labels: bool,
    #[serde(default)]
    label_found: bool,
    #[serde(default)]
    label: Vec<String>,
    #[serde(default)]
    phones: Vec<String>,
}

/// A room: its entities, and those that share a device, device by device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Area {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) e: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) d: Vec<Vec<String>>,
}

impl Area {
    pub(crate) fn shown_name(&self) -> String {
        self.name.as_deref().map(tidy_name).filter(|n| !n.is_empty()).unwrap_or_else(|| name_from_id(&self.id))
    }
}

/// How much of the home's layout the plugin could read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    /// Rooms, each with what is in it.
    Rooms,
    /// No rooms: Home Assistant has none, or would not list them.
    #[default]
    Flat,
    /// No rooms, because the token is not an administrator's.
    NoAdmin,
    /// No rooms, because they hold more than Home Assistant will list in one answer.
    TooMany,
}

/// The home's layout as last read, kept for a few minutes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Registry {
    /// The server, sign-in and label this was read for.
    pub(crate) sig: String,
    pub(crate) at_ms: i64,
    pub(crate) mode: Mode,
    #[serde(default)]
    pub(crate) fahrenheit: bool,
    /// What Home Assistant calls the home, which its own weather forecast is named after.
    #[serde(default)]
    pub(crate) home_name: Option<String>,
    #[serde(default)]
    pub(crate) areas: Vec<Area>,
    #[serde(default)]
    pub(crate) hidden: Vec<String>,
    #[serde(default)]
    pub(crate) label: Vec<String>,
    #[serde(default)]
    pub(crate) phones: Vec<String>,
}

/// Whether Home Assistant turned a template down because its answer came out too long.
fn too_long(response: &HttpResponse) -> bool {
    response.status == 400 && response.body.contains(TOO_LONG)
}

impl Registry {
    pub(crate) fn load() -> Option<Registry> {
        host::kv_get(REGISTRY_KEY).and_then(|v| serde_json::from_slice(&v).ok())
    }

    /// Stands for the server, sign-in and label a layout was read for.
    pub(crate) fn sig(server: &Server, label: &str) -> String {
        fnv(&format!("{}\n{label}\n{TEMPLATE_VERSION}", server.mark()))
    }

    pub(crate) fn has(&self, area: &str) -> bool {
        self.areas.iter().any(|a| a.id == area)
    }

    /// Whether this still stands for a server, sign-in and label signed `sig`.
    pub(crate) fn stands(&self, sig: &str, now_ms: i64) -> bool {
        self.sig == sig && (0..ROOMS_LAST_MS).contains(&(now_ms - self.at_ms))
    }

    /// The layout to use now, and whether Home Assistant was just asked for it.
    pub(crate) fn current(server: &Server, options: &Options, read: &[Entity], now_ms: i64) -> Result<(Registry, bool), String> {
        let label = options.label.as_deref().unwrap_or("");
        let sig = Registry::sig(server, label);
        let kept = Registry::load();
        // A token that may not ask for the rooms is not made to ask twice.
        let no_admin = server.barred(NO_ADMIN_KEY);
        // A layout without rooms for want of an administrator stands only while that refusal does.
        if let Some(registry) = kept.as_ref().filter(|r| r.stands(&sig, now_ms) && (r.mode != Mode::NoAdmin || no_admin)) {
            return Ok((registry.clone(), false));
        }
        let config = server.config();
        let mut registry = Registry {
            sig: sig.clone(),
            at_ms: now_ms,
            fahrenheit: config.as_ref().is_some_and(|c| c.unit_system.temperature.contains('F')),
            home_name: config.and_then(|c| c.location_name),
            ..Default::default()
        };
        let rendered = if no_admin { Err(Failure::Refused) } else { server.render(TEMPLATE, label, false) };
        let long = matches!(&rendered, Ok(response) if too_long(response));
        let rendered = match rendered {
            // Most of a long answer is sensors of classes the plugin does not read.
            Ok(_) if long => {
                sdk::warn!("the rooms are more than Home Assistant lists in one answer, so they are asked for without the sensors the plugin does not read");
                server.render(TEMPLATE, label, true)
            }
            Ok(response) if response.status == 400 => {
                sdk::warn!("the rooms template was turned down: {}", said(&response.body));
                server.render(PLAIN_TEMPLATE, label, false)
            }
            other => other,
        };
        // An answer that is missing or cannot be read leaves the rooms as they were.
        let as_before = |registry: Registry| Ok((kept.clone().filter(|r| r.sig == sig).unwrap_or(registry), false));
        // A template answered is one this sign-in may ask, whatever a search was told before.
        if matches!(&rendered, Ok(response) if response.status == 200) && host::kv_get(NO_FIND_KEY).is_some() {
            host::kv_delete(NO_FIND_KEY);
        }
        match rendered {
            Ok(response) if response.status == 200 => match serde_json::from_str::<Rendered>(&response.body) {
                Ok(rendered) if !label.is_empty() && !rendered.labels => return Err(sdk::tr(NO_LABELS)),
                Ok(rendered) if !label.is_empty() && !rendered.label_found => return Err(no_label(label)),
                Ok(rendered) => registry.take(rendered),
                Err(e) => {
                    sdk::warn!("unexpected answer for the rooms: {e}");
                    return as_before(registry);
                }
            },
            Ok(response) if response.status == 400 && (long || too_long(&response)) => {
                sdk::warn!("the rooms are more than Home Assistant lists in one answer, so the home is shown without them: {}", said(&response.body));
                if !label.is_empty() {
                    return Err(sdk::tr(TOO_MANY_FOR_LABEL));
                }
                registry.mode = Mode::TooMany;
            }
            // A Home Assistant too old for either template still shows the home, without rooms.
            Ok(response) if response.status == 400 => {
                sdk::warn!("the plain rooms template was turned down: {}", said(&response.body));
                if !label.is_empty() {
                    return Err(sdk::tr(NO_LABELS));
                }
            }
            Ok(response) => {
                sdk::warn!("HTTP {} for the rooms: {}", response.status, said(&response.body));
                return as_before(registry);
            }
            // States read with this token a moment ago, so it is the rooms it may not ask for.
            Err(Failure::Refused) => {
                if !no_admin {
                    sdk::warn!("the access token is not an administrator's, so Home Assistant will not list the rooms");
                    server.bar(NO_ADMIN_KEY);
                }
                if !label.is_empty() {
                    return Err(sdk::tr(LABELS_NEED_ADMIN));
                }
                registry.mode = Mode::NoAdmin;
            }
            Err(Failure::Blocked) => return Err(sdk::tr(BLOCKED)),
            Err(_) => return as_before(registry),
        }
        if let Some(bytes) = registry.stored(&read.iter().map(|e| e.id.as_str()).collect()) {
            host::kv_set(REGISTRY_KEY, &bytes);
        }
        Ok((registry, true))
    }

    pub(crate) fn take(&mut self, rendered: Rendered) {
        self.mode = if rendered.areas.is_empty() { Mode::Flat } else { Mode::Rooms };
        self.areas = rendered.areas;
        self.hidden = rendered.hidden;
        self.label = rendered.label;
        self.phones = rendered.phones;
    }

    /// The layout as it is stored: whole, or cut down a step at a time until one entry holds
    /// it. `read` names the things whose states the plugin keeps.
    pub(crate) fn stored(&self, read: &HashSet<&str>) -> Option<Vec<u8>> {
        let mut step = 0;
        fitted(self.clone(), |registry| {
            step += 1;
            registry.shed(step, read)
        })
    }

    /// Cuts the layout down a step at a time: first the sensors the plugin does not read, then
    /// the devices that group no switch or sensor, then every device, then the end of each
    /// room's list.
    fn shed(&mut self, step: usize, read: &HashSet<&str>) -> bool {
        let sensor = |id: &String| matches!(Domain::of(id), Some(Domain::Sensor | Domain::BinarySensor));
        let extra = |id: &String| sensor(id) || Domain::of(id) == Some(Domain::Switch);
        match step {
            1 => self.areas.iter_mut().for_each(|area| {
                area.e.retain(|id| !sensor(id) || read.contains(id.as_str()));
                area.d.iter_mut().for_each(|device| device.retain(|id| !sensor(id) || read.contains(id.as_str())));
                area.d.retain(|device| device.len() > 1);
            }),
            2 => self.areas.iter_mut().for_each(|area| area.d.retain(|device| device.iter().any(extra))),
            3 => self.areas.iter_mut().for_each(|area| area.d.clear()),
            _ => {
                let longest = self.areas.iter().map(|area| area.e.len()).max().unwrap_or(0);
                if longest == 0 {
                    return false;
                }
                let keep = longest - (longest / 8).max(1);
                sdk::warn!("the rooms are too many to keep whole, so each keeps its first {keep} things");
                self.areas.iter_mut().for_each(|area| {
                    area.e.sort_by_key(|id| Domain::of(id));
                    area.e.truncate(keep);
                });
            }
        }
        true
    }
}
