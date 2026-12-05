//! Step 5 of docs/PLUGIN_TUTORIAL.md: a row of paintings fetched from a museum.
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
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
            description: "Paintings of boats from the Cleveland Museum of Art.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // Every host refresh fetches from goes here: the museum's API, and where its pictures are.
            fetch_hosts: vec!["openaccess-api.clevelandart.org".into(), "openaccess-cdn.clevelandart.org".into()],
            refresh_minutes: 360,
            rows: vec![RowSpec { id: ROW.into(), title: "Paintings from the Cleveland Museum of Art".into(), style: RowStyle::Landscape }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        paintings("boats")
    }
}

/// Up to eight paintings of `subject`, each a tile with its picture.
fn paintings(subject: &str) -> Result<Vec<Item>, String> {
    let url = format!("{MUSEUM}?q={subject}&type=Painting&has_image=1&cc0=1&limit=8&fields=id,title,creators,images");
    let body = host::get_text(&url)?;
    let answer: Value = serde_json::from_str(&body).map_err(|_| sdk::unreadable("The museum", &url))?;
    let Some(works) = answer["data"].as_array() else {
        return Err(sdk::unreadable("The museum", &url));
    };
    Ok(works.iter().filter_map(painting).collect())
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

    #[test]
    fn each_work_with_a_picture_becomes_a_tile() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(
            &format!("{MUSEUM}?q=boats&type=Painting&has_image=1&cc0=1&limit=8&fields=id,title,creators,images"),
            r#"{"data": [
                {"id": 7, "title": "Boats at Berck-sur-Mer", "creators": [{"description": "Édouard Manet (French, 1832–1883)"}], "images": {"web": {"url": "https://openaccess-cdn.clevelandart.org/7_web.jpg"}}},
                {"id": 8, "title": "No picture", "creators": [], "images": {}}
            ]}"#,
        );
        let items = Mine::refresh(&tv.context()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].title.as_str(), items[0].subtitle.as_deref()), ("Boats at Berck-sur-Mer", Some("Édouard Manet (French, 1832–1883)")));
        assert_eq!(items[0].thumbnail.as_deref(), Some("https://openaccess-cdn.clevelandart.org/7_web.jpg"));
    }
}
