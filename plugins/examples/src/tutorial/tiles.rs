//! Step 4 of docs/PLUGIN_TUTORIAL.md: the tiles a new plugin starts with, made your own.
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};

pub struct Mine;

const ROW: &str = "notes";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.gallery".into(),
            name: "Gallery".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Two tiles to read, as a place to start.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // Every host refresh fetches from goes here, such as "api.example.com".
            fetch_hosts: vec![],
            refresh_minutes: 30,
            rows: vec![RowSpec { id: ROW.into(), title: "From Gallery".into(), style: RowStyle::Compact }],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        sdk::info!("refreshed at {}", host::now_ms());
        let minutes = ctx.now_ms / 60_000 % 60;
        Ok(vec![
            tile("hello", "Hello from the sofa", "My first plugin"),
            tile("clock", "Last refreshed", &format!("{minutes} minutes past the hour")),
        ])
    }
}

/// A tile to read: it carries no action, so pressing it opens nothing.
fn tile(id: &str, title: &str, subtitle: &str) -> Item {
    Item { id: id.into(), kind: ItemKind::Program, title: title.into(), subtitle: Some(subtitle.into()), row: Some(ROW.into()), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn the_second_tile_tells_the_minutes() {
        let _tv = sdk::testing::Host::of::<Mine>();
        let items = Mine::refresh(&RefreshContext { now_ms: 25 * 60_000, ..Default::default() }).unwrap();
        assert_eq!(items[1].subtitle.as_deref(), Some("25 minutes past the hour"));
    }
}
