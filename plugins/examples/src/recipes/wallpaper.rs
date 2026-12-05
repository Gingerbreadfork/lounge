//! Recipe: pictures for the screensaver, from an album online.
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext};
use sdk::serde_json::{self, Value};

pub struct Mine;

const ALBUM: &str = "https://example.com/api/album";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.album".into(),
            name: "Album".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Photos and paintings from an album, for the screensaver.".into(),
            publisher_name: "Me".into(),
            // Wallpaper items go to the screensaver, not to a row.
            kinds: vec![Kind::Wallpaper],
            fetch_hosts: vec!["example.com".into(), "photos.example.com".into()],
            refresh_minutes: 360,
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let answer: Value = serde_json::from_str(&host::get_text(ALBUM)?).map_err(|_| sdk::unreadable("Example", ALBUM))?;
        Ok(answer["pictures"].as_array().into_iter().flatten().filter_map(wallpaper).collect())
    }
}

/// One picture for the screensaver: its largest size, a title and a line under it.
fn wallpaper(picture: &Value) -> Option<Item> {
    let id = picture["id"].as_str()?;
    Some(Item {
        id: format!("picture:{id}"),
        kind: ItemKind::Wallpaper,
        title: picture["title"].as_str().unwrap_or("Untitled").into(),
        subtitle: picture["place"].as_str().map(Into::into),
        thumbnail: Some(format!("https://photos.example.com/{id}/original.jpg")),
        // A painting is hung whole on a dark wall; a photo fills the screen.
        framed: picture["painting"].as_bool().unwrap_or(false),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn each_picture_becomes_a_wallpaper_and_a_painting_is_framed() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(ALBUM, r#"{"pictures": [
            {"id": "p1", "title": "Morning on the bay", "place": "Hobart"},
            {"id": "p2", "title": "Water lilies", "painting": true}
        ]}"#);
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert!(items.iter().all(|item| item.kind == ItemKind::Wallpaper && item.row.is_none() && item.action == sdk::Action::default()));
        assert_eq!(items[0].thumbnail.as_deref(), Some("https://photos.example.com/p1/original.jpg"));
        assert_eq!((items[0].subtitle.as_deref(), items[0].framed), (Some("Hobart"), false));
        assert_eq!((items[1].subtitle.as_deref(), items[1].framed), (None, true));
    }
}
