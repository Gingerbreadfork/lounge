//! Recipe: a server the person names, reached with a key they give, and the SDK's sentences
//! for each way that can fail.
use lounge_plugin_sdk::{self as sdk, host, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use sdk::serde_json::{self, Value};

pub struct Mine;

const ROW: &str = "films";
const SERVICE: &str = "Filmshelf";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.filmshelf".into(),
            name: "Filmshelf".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "The newest films on your Filmshelf server.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // Whatever host the person types in the "server" setting.
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 30,
            rows: vec![RowSpec { id: ROW.into(), title: "New on Filmshelf".into(), style: RowStyle::Poster }],
            settings: vec![
                SettingSpec { key: "server".into(), label: "Server address".into(), kind: SettingKind::Url, required: true, help: Some("Such as nas.local:8096".into()), ..Default::default() },
                SettingSpec { key: "api_key".into(), label: "API key".into(), kind: SettingKind::Password, required: true, ..Default::default() },
            ],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let server = host::server_setting("server", "server address")?;
        let key = host::required_secret("api_key", "API key")?;
        let request = HttpRequest::get(format!("{server}/api/films?sort=newest")).header("X-Api-Key", &key);
        let answer = sdk::fetch_from(SERVICE, &server, &request)?;
        if answer.status == 401 {
            return Err(format!("{SERVICE} at {} turned down the API key. Check it in the plugin's settings.", sdk::address(&server)));
        }
        if !answer.ok() {
            sdk::warn!("HTTP {} for {}", answer.status, sdk::redact_url(&request.url));
            return Err(sdk::answered_error(SERVICE, &server, answer.status));
        }
        // Something else that answers on that address will not send this.
        let films: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::wrong_server(SERVICE, &server))?;
        let Some(films) = films["films"].as_array() else {
            return Err(sdk::wrong_server(SERVICE, &server));
        };
        Ok(films.iter().filter_map(|film| film_tile(&server, film)).collect())
    }
}

/// A film as a poster tile, or nothing when the server sent no id for it.
fn film_tile(server: &str, film: &Value) -> Option<Item> {
    let id = film["id"].as_str()?;
    Some(Item {
        id: format!("film:{id}"),
        kind: ItemKind::Program,
        title: film["title"].as_str().unwrap_or("Untitled").into(),
        poster: Some(format!("{server}/api/films/{id}/poster")),
        row: Some(ROW.into()),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::{HttpResponse, Plugin};

    const FILMS: &str = "http://nas.local:8096/api/films?sort=newest";

    fn tv() -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.set("server", "nas.local:8096").set("api_key", "k3y");
        tv
    }

    fn refreshed() -> Result<Vec<Item>, String> {
        Mine::refresh(&RefreshContext::default())
    }

    #[test]
    fn the_key_goes_in_a_header_to_the_server_the_person_named() {
        let tv = tv();
        tv.answer(FILMS, r#"{"films": [{"id": "a1", "title": "Sintel"}]}"#);
        let items = refreshed().unwrap();
        assert_eq!(items[0].title, "Sintel");
        assert_eq!(items[0].poster.as_deref(), Some("http://nas.local:8096/api/films/a1/poster"));
        assert_eq!(tv.requests()[0].headers.get("X-Api-Key").map(String::as_str), Some("k3y"));
        // A password is read only through `secret`.
        assert_eq!(host::setting("api_key"), None);
    }

    #[test]
    fn nothing_set_says_what_to_fill_in() {
        let tv = sdk::testing::Host::of::<Mine>();
        assert_eq!(refreshed().unwrap_err(), "Add the server address in the plugin's settings.");
        tv.set("server", "nas.local:8096").set("api_key", " ");
        assert_eq!(refreshed().unwrap_err(), "Add the API key in the plugin's settings.");
        assert!(tv.requests().is_empty());
    }

    #[test]
    fn a_server_that_does_not_answer() {
        let tv = tv();
        tv.fail("GET", FILMS, "connection refused");
        assert_eq!(refreshed().unwrap_err(), "Filmshelf didn't answer at nas.local:8096. Check the server, then try again.");
        assert_eq!(tv.logs(), ["warn: connection refused"]);
    }

    #[test]
    fn a_server_that_answers_with_an_error() {
        let tv = tv();
        tv.answer_with("GET", FILMS, HttpResponse { status: 503, ..Default::default() });
        assert_eq!(refreshed().unwrap_err(), "Filmshelf at nas.local:8096 answered with error 503. Check the server, then try again.");
    }

    #[test]
    fn a_key_the_server_turns_down() {
        let tv = tv();
        tv.answer_with("GET", FILMS, HttpResponse { status: 401, ..Default::default() });
        assert_eq!(refreshed().unwrap_err(), "Filmshelf at nas.local:8096 turned down the API key. Check it in the plugin's settings.");
    }

    #[test]
    fn something_else_on_that_address() {
        let tv = tv();
        tv.answer(FILMS, "<html>Router login</html>");
        assert_eq!(refreshed().unwrap_err(), "The server at nas.local:8096 didn't answer like a Filmshelf server. Check the server address in the plugin's settings.");
    }
}
