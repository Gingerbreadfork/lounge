//! Recipe: an answer read into the plugin's own types with serde's derive, instead of picked
//! apart as a `Value`.
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json;
use serde::Deserialize;

pub struct Mine;

const ROW: &str = "films";
const LIST: &str = "https://example.com/api/films";

/// The answer, as far as the plugin needs it. Fields it does not name are passed over.
#[derive(Deserialize)]
struct Answer {
    films: Vec<Film>,
}

#[derive(Deserialize)]
struct Film {
    id: u64,
    title: String,
    // Missing from the answer reads as None.
    year: Option<i32>,
    // Missing reads as an empty list.
    #[serde(default)]
    genres: Vec<String>,
    // The answer calls it "posterUrl".
    #[serde(rename = "posterUrl")]
    poster: Option<String>,
}

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.films".into(),
            name: "Films".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Films read into a type of their own.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["example.com".into()],
            refresh_minutes: 60,
            rows: vec![RowSpec { id: ROW.into(), title: "Films on Example".into(), style: RowStyle::Poster }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let body = host::get_text(LIST)?;
        let answer: Answer = serde_json::from_str(&body).map_err(|e| {
            sdk::warn!("unexpected answer: {e}");
            sdk::unreadable("Example", LIST)
        })?;
        Ok(answer.films.into_iter().map(tile).collect())
    }
}

fn tile(film: Film) -> Item {
    Item {
        id: format!("film:{}", film.id),
        kind: ItemKind::Program,
        title: film.title,
        year: film.year,
        genres: film.genres,
        poster: film.poster,
        row: Some(ROW.into()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn named_fields_are_read_and_the_rest_passed_over() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(LIST, r#"{"films": [{"id": 1, "title": "Sintel", "year": 2010, "genres": ["Fantasy"], "posterUrl": "https://example.com/1.jpg", "rating": 7.4}], "page": 1}"#);
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!((items[0].id.as_str(), items[0].title.as_str(), items[0].year), ("film:1", "Sintel", Some(2010)));
        assert_eq!(items[0].genres, ["Fantasy"]);
        assert_eq!(items[0].poster.as_deref(), Some("https://example.com/1.jpg"));
    }

    #[test]
    fn optional_fields_may_be_missing() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(LIST, r#"{"films": [{"id": 2, "title": "Tears of Steel"}]}"#);
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!((items[0].year, items[0].genres.len(), items[0].poster.as_deref()), (None, 0, None));
    }

    #[test]
    fn a_missing_required_field_fails_the_whole_answer_in_a_sentence() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(LIST, r#"{"films": [{"id": 3}]}"#);
        assert_eq!(Mine::refresh(&RefreshContext::default()).unwrap_err(), "Example at example.com/api/films sent a reply this plugin can't read.");
        assert!(tv.logs()[0].starts_with("warn: unexpected answer: missing field `title`"));
    }
}
