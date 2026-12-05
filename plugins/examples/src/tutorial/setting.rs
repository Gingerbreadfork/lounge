//! Step 6 of docs/PLUGIN_TUTORIAL.md: a setting says what to look for.
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingSpec};
use sdk::serde_json::{self, Value};

pub struct Mine;

const ROW: &str = "paintings";
const MUSEUM: &str = "https://openaccess-api.clevelandart.org/api/artworks/";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.gallery".into(),
            name: "Gallery".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Paintings from the Cleveland Museum of Art, found by a word you choose.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // Every host refresh fetches from goes here: the museum's API, and where its pictures are.
            fetch_hosts: vec!["openaccess-api.clevelandart.org".into(), "openaccess-cdn.clevelandart.org".into()],
            refresh_minutes: 360,
            rows: vec![RowSpec { id: ROW.into(), title: "Paintings from the Cleveland Museum of Art".into(), style: RowStyle::Landscape }],
            settings: vec![SettingSpec {
                key: "subject".into(),
                label: "What to look for".into(),
                help: Some("A word or two, such as boats, flowers or winter.".into()),
                default: Some("boats".into()),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let subject = host::setting("subject").unwrap_or_default();
        let items = paintings(&subject)?;
        if items.is_empty() {
            return Err(format!("The museum has no paintings to show for \"{subject}\". Try another word in the plugin's settings."));
        }
        Ok(items)
    }
}

/// Up to eight paintings of `subject`, each a tile with its picture.
fn paintings(subject: &str) -> Result<Vec<Item>, String> {
    let url = address(subject);
    let body = host::get_text(&url)?;
    let answer: Value = serde_json::from_str(&body).map_err(|_| sdk::unreadable("The museum", &url))?;
    let Some(works) = answer["data"].as_array() else {
        return Err(sdk::unreadable("The museum", &url));
    };
    Ok(works.iter().filter_map(painting).collect())
}

/// The address that asks the museum for up to eight paintings of `subject`.
fn address(subject: &str) -> String {
    format!("{MUSEUM}?q={}&type=Painting&has_image=1&cc0=1&limit=8&fields=id,title,creators,images", encode(subject))
}

/// `text` as it may stand in an address: everything but letters and digits becomes %XX.
fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// One work as a tile, or nothing when the museum sent no id or picture for it.
fn painting(work: &Value) -> Option<Item> {
    Some(Item {
        id: format!("work:{}", work["id"].as_u64()?),
        kind: ItemKind::Program,
        title: work["title"].as_str().unwrap_or("Untitled").into(),
        subtitle: work["creators"][0]["description"].as_str().map(Into::into),
        thumbnail: Some(work["images"]["web"]["url"].as_str()?.into()),
        row: Some(ROW.into()),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    const FOUND: &str = r#"{"data": [{"id": 7, "title": "Boats at Berck-sur-Mer", "creators": [{"description": "Édouard Manet (French, 1832–1883)"}], "images": {"web": {"url": "https://openaccess-cdn.clevelandart.org/7_web.jpg"}}}]}"#;

    #[test]
    fn a_word_goes_into_the_address_as_an_address_takes_it() {
        assert_eq!(address("fishing boats"), format!("{MUSEUM}?q=fishing%20boats&type=Painting&has_image=1&cc0=1&limit=8&fields=id,title,creators,images"));
    }

    #[test]
    fn the_setting_chooses_the_paintings() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.set("subject", "fishing boats").answer(&address("fishing boats"), FOUND);
        let items = Mine::refresh(&tv.context()).unwrap();
        assert_eq!(items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Boats at Berck-sur-Mer"]);
    }

    #[test]
    fn nothing_found_is_said_in_a_sentence() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(&address("boats"), r#"{"data": []}"#);
        assert_eq!(Mine::refresh(&tv.context()).unwrap_err(), "The museum has no paintings to show for \"boats\". Try another word in the plugin's settings.");
    }
}
