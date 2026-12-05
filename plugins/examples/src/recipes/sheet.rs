//! Recipe: a side panel for a lamp, with a switch, a brightness to step up and down and a row
//! that asks before it acts, opened from a tile.
use lounge_plugin_sdk::{self as sdk, host, Action, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, Sheet, SheetRow};
use sdk::serde_json::{self, json, Value};

pub struct Mine;

const ROW: &str = "lamp";
// The sheet's id, which the tile names and `sheet` answers to.
const LAMP: &str = "lamp";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.lamp".into(),
            name: "Lamp".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "A lamp to switch and dim from the sofa.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            refresh_minutes: 60,
            rows: vec![RowSpec { id: ROW.into(), title: "Lamp".into(), style: RowStyle::Compact }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![lamp_tile()])
    }

    fn sheet(id: &str) -> Result<Sheet, String> {
        if id != LAMP {
            return Err("This plugin has nothing more to show here.".into());
        }
        let (on, level) = lamp();
        // A step with nothing to hand over at one end does nothing there.
        let down = if level > 10 { "dim" } else { "" };
        let up = if level < 100 { "brighten" } else { "" };
        Ok(Sheet {
            title: "Sofa lamp".into(),
            subtitle: Some(state(on, level)),
            footnote: None,
            rows: vec![
                SheetRow::press("power", "Light", "toggle").glyph("light").value(if on { "On" } else { "Off" }).on(on),
                SheetRow::step("level", "Brightness", down, up).value(format!("{level}%")),
                SheetRow::confirm("reset", "Reset the lamp", "Yes, reset the lamp", "reset"),
            ],
        })
    }

    fn resolve(action: &str) -> Result<Action, String> {
        let (on, level) = lamp();
        match action {
            "toggle" => keep_lamp(!on, level),
            "dim" => keep_lamp(on, level.saturating_sub(10).max(10)),
            "brighten" => keep_lamp(on, (level + 10).min(100)),
            "reset" => {
                keep_lamp(false, 100);
                return Ok(Action::default().said("The lamp is back as it came"));
            }
            _ => return Err("This plugin can't open that.".into()),
        }
        // An empty action: the work is done and there is nothing to open.
        Ok(Action::default())
    }
}

/// The lamp as a small tile that shows its state and opens its sheet.
fn lamp_tile() -> Item {
    let (on, level) = lamp();
    Item {
        id: "lamp".into(),
        kind: ItemKind::Program,
        title: "Sofa lamp".into(),
        subtitle: Some(state(on, level)),
        glyph: Some("light".into()),
        on: Some(on),
        row: Some(ROW.into()),
        action: Action::sheet(LAMP),
        ..Default::default()
    }
}

/// Whether the lamp is on and how bright it is, as the store keeps them.
fn lamp() -> (bool, u32) {
    let kept: Value = host::kv_get_string("lamp").and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    (kept["on"].as_bool().unwrap_or(false), kept["level"].as_u64().map_or(100, |level| level as u32))
}

/// Keeps the lamp's state, where a real plugin would tell the lamp.
fn keep_lamp(on: bool, level: u32) {
    host::kv_set("lamp", json!({ "on": on, "level": level }).to_string().as_bytes());
}

/// The state in words, as the tile's second line and the sheet's.
fn state(on: bool, level: u32) -> String {
    if on { format!("On, {level}%") } else { "Off".into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::{Plugin, SheetRowKind};

    #[test]
    fn the_tile_opens_the_sheet_and_shows_the_state() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("lamp", r#"{"on": true, "level": 60}"#);
        let tile = &Mine::refresh(&RefreshContext::default()).unwrap()[0];
        assert_eq!(tile.action.sheet.as_deref(), Some(LAMP));
        assert_eq!((tile.on, tile.subtitle.as_deref()), (Some(true), Some("On, 60%")));
    }

    #[test]
    fn a_press_changes_what_the_next_read_of_the_sheet_shows() {
        let tv = sdk::testing::Host::of::<Mine>();
        let rows = Mine::sheet(LAMP).unwrap().rows;
        assert_eq!((rows[0].kind, rows[0].value.as_deref(), rows[0].on), (SheetRowKind::Press, Some("Off"), Some(false)));

        assert!(Mine::resolve("toggle").unwrap().did_the_work());
        let kept: Value = serde_json::from_slice(&tv.kept("lamp").unwrap()).unwrap();
        assert_eq!(kept, json!({ "on": true, "level": 100 }));
        let rows = Mine::sheet(LAMP).unwrap().rows;
        assert_eq!((rows[0].value.as_deref(), rows[0].on), (Some("On"), Some(true)));
    }

    #[test]
    fn the_step_stops_at_each_end() {
        let tv = sdk::testing::Host::of::<Mine>();
        let level = || Mine::sheet(LAMP).unwrap().rows[1].clone();
        assert_eq!((level().down.as_deref(), level().up.as_deref(), level().value.as_deref()), (Some("dim"), Some(""), Some("100%")));
        Mine::resolve("dim").unwrap();
        assert_eq!((level().up.as_deref(), level().value.as_deref()), (Some("brighten"), Some("90%")));
        tv.keep("lamp", r#"{"on": true, "level": 10}"#);
        assert_eq!(level().down.as_deref(), Some(""));
        Mine::resolve("dim").unwrap();
        assert_eq!(level().value.as_deref(), Some("10%"));
    }

    #[test]
    fn the_reset_asks_first_and_says_when_it_is_done() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("lamp", r#"{"on": true, "level": 30}"#);
        let reset = Mine::sheet(LAMP).unwrap().rows[2].clone();
        assert_eq!((reset.kind, reset.ask.as_deref(), reset.resolve.as_deref()), (SheetRowKind::Confirm, Some("Yes, reset the lamp"), Some("reset")));
        let done = Mine::resolve("reset").unwrap();
        assert_eq!(done.say.as_deref(), Some("The lamp is back as it came"));
        assert_eq!(Mine::sheet(LAMP).unwrap().subtitle.as_deref(), Some("Off"));
    }
}
