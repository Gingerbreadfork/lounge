//! Recipe: a row of posters and a row of small tiles from the manifest, and a row for each of
//! the person's playlists, made at the refresh.
use lounge_plugin_sdk::{self as sdk, host, Action, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json::{self, Value};

pub struct Mine;

const FILMS: &str = "films";
const NOTES: &str = "notes";
const SERVICE: &str = "https://example.com/api";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.rows".into(),
            name: "Rows".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Films as posters, notes as small tiles, and a row for each playlist.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["example.com".into()],
            refresh_minutes: 60,
            rows: vec![
                RowSpec { id: FILMS.into(), title: "New films on Example".into(), style: RowStyle::Poster },
                RowSpec { id: NOTES.into(), title: "Notes from Example".into(), style: RowStyle::Compact },
            ],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let mut items = vec![
            film(FILMS, &serde_json::json!({ "id": 1, "title": "Sintel" })),
            Item {
                id: "note:welcome".into(),
                title: "Welcome back".into(),
                subtitle: Some("3 new films this week".into()),
                logo: Some("https://example.com/logo.png".into()),
                row: Some(NOTES.into()),
                ..Default::default()
            },
        ];
        items.extend(playlists()?);
        Ok(items)
    }
}

/// A row for each of the person's playlists, with its films in it.
fn playlists() -> Result<Vec<Item>, String> {
    let url = format!("{SERVICE}/playlists");
    let answer: Value = serde_json::from_str(&host::get_text(&url)?).map_err(|_| sdk::unreadable("Example", &url))?;
    let mut items = Vec::new();
    // The TV takes 16 rows from one refresh.
    for list in answer["playlists"].as_array().into_iter().flatten().take(16) {
        let Some(id) = list["id"].as_u64() else { continue };
        let row = format!("list:{id}");
        let name = list["name"].as_str().unwrap_or("Playlist");
        items.push(Item::new_row(&row, format!("{name} on Example")).styled(RowStyle::Poster));
        items.extend(list["films"].as_array().into_iter().flatten().map(|f| film(&row, f)));
    }
    Ok(items)
}

/// A film as a poster tile in `row`.
fn film(row: &str, film: &Value) -> Item {
    let id = film["id"].as_u64().unwrap_or_default();
    Item {
        // A film may be in two rows, and each item's id must be its own.
        id: format!("{row}/film:{id}"),
        kind: ItemKind::Program,
        title: film["title"].as_str().unwrap_or("Untitled").into(),
        poster: Some(format!("https://example.com/posters/{id}.jpg")),
        row: Some(row.into()),
        action: Action::view(format!("https://example.com/films/{id}")),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    const LISTS: &str = r#"{"playlists": [
        {"id": 7, "name": "Sunday films", "films": [{"id": 1, "title": "Sintel"}, {"id": 2, "title": "Tears of Steel"}]},
        {"id": 8, "name": "With the children", "films": [{"id": 3, "title": "Big Buck Bunny"}]}
    ]}"#;

    #[test]
    fn each_playlist_is_a_row_of_its_own_with_its_films_in_it() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer("https://example.com/api/playlists", LISTS);
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        let rows: Vec<&Item> = items.iter().filter(|item| item.kind == ItemKind::Row).collect();
        assert_eq!(rows.iter().map(|row| (row.id.as_str(), row.title.as_str())).collect::<Vec<_>>(), [("list:7", "Sunday films on Example"), ("list:8", "With the children on Example")]);
        assert!(rows.iter().all(|row| row.row_style == Some(RowStyle::Poster)));
        let in_row = |row: &str| items.iter().filter(|item| item.row.as_deref() == Some(row)).map(|item| item.title.as_str()).collect::<Vec<_>>();
        assert_eq!(in_row("list:7"), ["Sintel", "Tears of Steel"]);
        assert_eq!(in_row("list:8"), ["Big Buck Bunny"]);
        assert_eq!(in_row(FILMS), ["Sintel"]);
        assert_eq!(in_row(NOTES), ["Welcome back"]);
    }

    #[test]
    fn a_film_in_two_rows_has_two_ids() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer("https://example.com/api/playlists", LISTS);
        let mut items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!(sdk::dedup_ids(&mut items), 0);
    }

    #[test]
    fn no_more_than_sixteen_rows_are_made() {
        let tv = sdk::testing::Host::of::<Mine>();
        let many: Vec<Value> = (0..20).map(|id| serde_json::json!({ "id": id, "name": format!("List {id}"), "films": [] })).collect();
        tv.answer("https://example.com/api/playlists", &serde_json::json!({ "playlists": many }).to_string());
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!(items.iter().filter(|item| item.kind == ItemKind::Row).count(), 16);
    }
}
