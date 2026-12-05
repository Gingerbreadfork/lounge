//! Recipe: tiles that play a stream in the TV's player, a film, a radio station and a film
//! from a point part-way through.
use lounge_plugin_sdk::{self as sdk, Action, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};

pub struct Mine;

const ROW: &str = "streams";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.streams".into(),
            name: "Streams".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "A film, a radio station and a film from its middle, played on the TV.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            refresh_minutes: 360,
            rows: vec![RowSpec { id: ROW.into(), title: "Streams".into(), style: RowStyle::Landscape }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![
            tile("film", "Sintel", Action::play("https://media.example.com/sintel.mp4", "Sintel")),
            tile("radio", "Jazz all night", Action::play("https://radio.example.com/jazz.mp3", "Jazz all night").audio()),
            tile("film:dragon", "Sintel, from the dragon", Action::play("https://media.example.com/sintel.mp4", "Sintel").starting_at(9 * 60_000)),
            tile("guarded", "Members' film", Action::play("https://media.example.com/members.mp4", "Members' film").header("Referer", "https://example.com/")),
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
    use sdk::{Media, Plugin};

    #[test]
    fn video_sound_a_start_and_a_header_reach_the_player() {
        let _tv = sdk::testing::Host::of::<Mine>();
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        let film = &items[0].action;
        assert_eq!((film.play.as_deref(), film.title.as_deref(), film.media), (Some("https://media.example.com/sintel.mp4"), Some("Sintel"), Media::Video));
        assert_eq!(items[1].action.media, Media::Audio);
        assert_eq!(items[2].action.start_ms, Some(540_000));
        assert_eq!(items[2].action.play, film.play);
        assert_eq!(items[3].action.play_headers().get("Referer").map(String::as_str), Some("https://example.com/"));
    }
}
