//! Recipe: tiles that open an app, a web page, and a place inside an app.
use lounge_plugin_sdk::{self as sdk, Action, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};

pub struct Mine;

const ROW: &str = "shortcuts";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.shortcuts".into(),
            name: "Shortcuts".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Tiles that open an app, a web page and a film inside an app.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            refresh_minutes: 360,
            rows: vec![RowSpec { id: ROW.into(), title: "Shortcuts".into(), style: RowStyle::Landscape }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![
            // An app, by its package name.
            tile("vlc", "VLC", Action::launch("org.videolan.vlc")),
            // A web page, opened in the TV's browser.
            tile("news", "Today's news", Action::view("https://example.com/news")),
            // A place inside an app, and the app itself when nothing on the TV knows the link.
            tile("film:42", "Sintel", Action::view("exampleplayer://film/42").or_launch("com.example.player")),
        ])
    }
}

/// A tile in the row that does `action` when it is pressed.
fn tile(id: &str, title: &str, action: Action) -> Item {
    Item { id: id.into(), kind: ItemKind::Program, title: title.into(), row: Some(ROW.into()), action, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn each_tile_opens_what_it_says() {
        let _tv = sdk::testing::Host::of::<Mine>();
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!(items[0].action.launch.as_deref(), Some("org.videolan.vlc"));
        assert_eq!(items[1].action.view.as_deref(), Some("https://example.com/news"));
        assert_eq!(items[2].action.view.as_deref(), Some("exampleplayer://film/42"));
        assert_eq!(items[2].action.fallback_launch.as_deref(), Some("com.example.player"));
        assert!(items.iter().all(|item| item.row.as_deref() == Some(ROW)));
    }
}
