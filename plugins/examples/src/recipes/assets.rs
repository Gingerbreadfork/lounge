//! Recipe: pictures the plugin carries in its bundle, shown with nothing to fetch.
use lounge_plugin_sdk::{self as sdk, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};

pub struct Mine;

const ROW: &str = "sky";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.sky".into(),
            name: "Sky".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Tiles that show pictures the plugin carries.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // Carried pictures are not fetched, so no host is needed for them.
            fetch_hosts: vec![],
            refresh_minutes: 60,
            rows: vec![RowSpec { id: ROW.into(), title: "Sky".into(), style: RowStyle::Compact }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![sky("today", "Today", "Sunny", "sun.png"), sky("tomorrow", "Tomorrow", "Rain", "rain.png")])
    }
}

/// A small tile with a carried picture beside its two lines.
fn sky(id: &str, title: &str, words: &str, picture: &str) -> Item {
    Item {
        id: id.into(),
        kind: ItemKind::Program,
        title: title.into(),
        subtitle: Some(words.into()),
        // `assets/sun.png` beside Cargo.toml, named where an address would go.
        logo: Some(sdk::asset(picture)),
        row: Some(ROW.into()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn a_carried_picture_is_named_by_its_file_name() {
        let tv = sdk::testing::Host::of::<Mine>();
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!(items[0].logo.as_deref(), Some("asset:sun.png"));
        assert_eq!(sdk::asset_named(items[1].logo.as_deref().unwrap()), Some("rain.png"));
        assert!(sdk::valid_asset_name("sun.png") && !sdk::valid_asset_name("Sun.PNG"));
        assert!(tv.requests().is_empty());
    }
}
