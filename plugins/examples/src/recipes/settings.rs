//! Recipe: settings of each kind, a text, a number with limits, a switch and a choice, and how
//! each reads back.
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingOption, SettingSpec};

pub struct Mine;

const ROW: &str = "forecast";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.forecast".into(),
            name: "Forecast".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "A tile that says what its settings are.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            refresh_minutes: 60,
            rows: vec![RowSpec { id: ROW.into(), title: "Forecast".into(), style: RowStyle::Compact }],
            settings: vec![
                SettingSpec { key: "town".into(), label: "Town".into(), required: true, ..Default::default() },
                SettingSpec {
                    key: "days".into(),
                    label: "Days to show".into(),
                    kind: SettingKind::Number,
                    default: Some("5".into()),
                    min: Some(1.0),
                    max: Some(10.0),
                    ..Default::default()
                },
                SettingSpec { key: "feels_like".into(), label: "Say how warm it feels".into(), kind: SettingKind::Toggle, ..Default::default() },
                SettingSpec {
                    key: "units".into(),
                    label: "Temperatures in".into(),
                    kind: SettingKind::Choice,
                    default: Some("celsius".into()),
                    options: vec![SettingOption::new("celsius", "Celsius"), SettingOption::new("fahrenheit", "Fahrenheit")],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let town = host::required_setting("town", "town")?;
        let days = host::setting("days").and_then(|d| d.parse::<f64>().ok()).map_or(5, |d| d.clamp(1.0, 10.0) as u32);
        let feels_like = host::setting("feels_like").as_deref() == Some("true");
        let fahrenheit = host::setting("units").as_deref() == Some("fahrenheit");

        let units = if fahrenheit { "Fahrenheit" } else { "Celsius" };
        let feels = if feels_like { ", with how warm it feels" } else { "" };
        Ok(vec![Item {
            id: "settings".into(),
            kind: ItemKind::Program,
            title: town,
            subtitle: Some(format!("{days} days in {units}{feels}")),
            row: Some(ROW.into()),
            ..Default::default()
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    fn said() -> String {
        Mine::refresh(&RefreshContext::default()).unwrap()[0].subtitle.clone().unwrap()
    }

    #[test]
    fn a_required_setting_left_empty_asks_for_itself() {
        let tv = sdk::testing::Host::of::<Mine>();
        assert_eq!(Mine::refresh(&RefreshContext::default()).unwrap_err(), "Add the town in the plugin's settings.");
        // Spaces alone count as empty.
        tv.set("town", "  ");
        assert!(Mine::refresh(&RefreshContext::default()).is_err());
    }

    #[test]
    fn unset_settings_read_as_their_defaults() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.set("town", "Hobart");
        assert_eq!(said(), "5 days in Celsius");
    }

    #[test]
    fn each_kind_reads_back_as_text() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.set("town", "Hobart").set("days", "7").set("feels_like", "true").set("units", "fahrenheit");
        assert_eq!(said(), "7 days in Fahrenheit, with how warm it feels");
        tv.set("feels_like", "false");
        assert_eq!(said(), "7 days in Fahrenheit");
    }

    #[test]
    fn a_number_out_of_bounds_is_kept_as_the_bound() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.set("town", "Hobart").set("days", "40");
        assert_eq!(said(), "10 days in Celsius");
        // The TV does the same when the number is saved, and keeps 7.0 as 7.
        let days = &Mine::manifest().settings[1];
        assert_eq!((days.kept("40").as_deref(), days.kept("7.0").as_deref(), days.kept("many")), (Some("10"), Some("7"), None));
        // A choice keeps only one of its options.
        let units = &Mine::manifest().settings[3];
        assert_eq!((units.kept("kelvin"), units.read(Some("kelvin")).as_deref()), (None, Some("celsius")));
    }
}
