//! Recipe: answering Lounge's search with what a service finds.
use lounge_plugin_sdk::{self as sdk, host, Action, Item, ItemKind, Kind, Manifest, RefreshContext};
use sdk::serde_json::{self, Value};

pub struct Mine;

const API: &str = "https://example.com/api";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.finder".into(),
            name: "Finder".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Films on Example, in Lounge's search.".into(),
            publisher_name: "Me".into(),
            // Search is a kind of its own; without it `search` is never called.
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["example.com".into()],
            refresh_minutes: 360,
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(Vec::new())
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let url = format!("{API}/search?q={}&limit={limit}", encode(query.trim()));
        let answer: Value = serde_json::from_str(&host::get_text(&url)?).map_err(|_| sdk::unreadable("Example", &url))?;
        Ok(answer["results"].as_array().into_iter().flatten().filter_map(found).take(limit as usize).collect())
    }
}

/// One result as a tile that opens the film on the service's site.
fn found(film: &Value) -> Option<Item> {
    let id = film["id"].as_u64()?;
    Some(Item {
        id: format!("film:{id}"),
        kind: ItemKind::Program,
        title: film["title"].as_str()?.into(),
        subtitle: film["year"].as_u64().map(|year| year.to_string()),
        poster: Some(format!("https://example.com/posters/{id}.jpg")),
        action: Action::view(format!("https://example.com/films/{id}")),
        ..Default::default()
    })
}

/// `text` as it may stand in an address: everything but letters and digits becomes %XX.
fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn what_the_person_typed_is_asked_for_and_each_result_opens_its_film() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer("https://example.com/api/search?q=big%20buck&limit=12", r#"{"results": [{"id": 3, "title": "Big Buck Bunny", "year": 2008}, {"title": "No id, so left out"}]}"#);
        let found = Mine::search(" big buck ", 12).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].title.as_str(), found[0].subtitle.as_deref()), ("Big Buck Bunny", Some("2008")));
        assert_eq!(found[0].action.view.as_deref(), Some("https://example.com/films/3"));
        assert_eq!(found[0].row, None);
    }

    #[test]
    fn no_more_than_the_limit_comes_back() {
        let tv = sdk::testing::Host::of::<Mine>();
        let many: Vec<Value> = (0..5).map(|id| serde_json::json!({ "id": id, "title": format!("Film {id}") })).collect();
        tv.answer("https://example.com/api/search?q=film&limit=2", &serde_json::json!({ "results": many }).to_string());
        assert_eq!(Mine::search("film", 2).unwrap().len(), 2);
    }
}
