//! Recipe: a tile whose stream address is asked for only when it is pressed.
use lounge_plugin_sdk::{self as sdk, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json::{self, Value};

pub struct Mine;

const ROW: &str = "stations";
const SERVICE: &str = "Example Radio";
const API: &str = "https://radio.example.com/api";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.radio".into(),
            name: "Radio".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Stations whose address is looked up when you press one.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["radio.example.com".into()],
            refresh_minutes: 360,
            rows: vec![RowSpec { id: ROW.into(), title: "Stations on Example Radio".into(), style: RowStyle::Landscape }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![station("42", "Jazz all night"), station("7", "Morning news")])
    }

    fn resolve(action: &str) -> Result<Action, String> {
        let Some(id) = action.strip_prefix("station:") else {
            return Err("This plugin can't open that.".into());
        };
        let url = format!("{API}/stations/{id}/stream");
        let answer = sdk::fetch_online(SERVICE, &HttpRequest::get(&url))?;
        if answer.status == 404 {
            return Err(format!("{SERVICE} no longer has this station. Press Refresh now on the plugin's page."));
        }
        if !answer.ok() {
            return Err(sdk::online_error(SERVICE, answer.status));
        }
        let stream: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, &url))?;
        let address = stream["url"].as_str().ok_or_else(|| sdk::unreadable(SERVICE, &url))?;
        Ok(Action::play(address, stream["name"].as_str().unwrap_or("Radio")).audio())
    }
}

/// A station's tile. Its action is a note to `resolve` of which station was pressed.
fn station(id: &str, name: &str) -> Item {
    Item {
        id: format!("station:{id}"),
        kind: ItemKind::Program,
        title: name.into(),
        row: Some(ROW.into()),
        action: Action::resolve(format!("station:{id}")),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::{HttpResponse, Media, Plugin};

    const STREAM: &str = "https://radio.example.com/api/stations/42/stream";

    #[test]
    fn the_refresh_asks_nothing_and_a_press_asks_for_the_address() {
        let tv = sdk::testing::Host::of::<Mine>();
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!(items[0].action.resolve.as_deref(), Some("station:42"));
        assert!(tv.requests().is_empty());

        tv.answer(STREAM, r#"{"url": "https://cdn.example.net/jazz.mp3", "name": "Jazz all night"}"#);
        let action = Mine::resolve("station:42").unwrap();
        assert_eq!((action.play.as_deref(), action.title.as_deref(), action.media), (Some("https://cdn.example.net/jazz.mp3"), Some("Jazz all night"), Media::Audio));
        assert_eq!(tv.requests().len(), 1);
    }

    #[test]
    fn a_failed_press_is_a_sentence() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer_with("GET", STREAM, HttpResponse { status: 404, ..Default::default() });
        assert_eq!(Mine::resolve("station:42").unwrap_err(), "Example Radio no longer has this station. Press Refresh now on the plugin's page.");
        tv.fail("GET", "https://radio.example.com/api/stations/7/stream", "timed out");
        assert_eq!(Mine::resolve("station:7").unwrap_err(), "Example Radio didn't answer. Check the TV's internet connection, then try again.");
        assert_eq!(Mine::resolve("something:else").unwrap_err(), "This plugin can't open that.");
    }
}
