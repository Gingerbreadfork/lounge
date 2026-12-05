//! Recipe: signing in with a code the person types on their phone. One refresh asks the service
//! for a code and shows it; a later one finds the sign-in done and carries on.
use lounge_plugin_sdk::{self as sdk, host, HttpRequest, HttpResponse, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json::{self, json, Value};

pub struct Mine;

const ROW: &str = "watchlist";
const SERVICE: &str = "Example";
const API: &str = "https://example.com/api";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.watchlist".into(),
            name: "Watchlist".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Your watchlist on Example, after you sign in with a code.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["example.com".into()],
            refresh_minutes: 60,
            rows: vec![RowSpec { id: ROW.into(), title: "Watchlist on Example".into(), style: RowStyle::Poster }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let token = signed_in()?;
        let answer = sdk::fetch_online(SERVICE, &HttpRequest::get(format!("{API}/watchlist")).header("Authorization", &format!("Bearer {token}")))?;
        if answer.status == 401 {
            // The service ended the sign-in, so the next refresh asks for a new code.
            host::kv_delete("token");
            return Err(format!("{SERVICE} signed this TV out. Press Refresh now to sign in again."));
        }
        if !answer.ok() {
            return Err(sdk::online_error(SERVICE, answer.status));
        }
        let list: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
        Ok(list["titles"].as_array().into_iter().flatten().filter_map(title).collect())
    }
}

/// The token of a sign-in that is done, or the error that shows the person a code to enter.
fn signed_in() -> Result<String, String> {
    if let Some(token) = host::kv_get_string("token") {
        return Ok(token);
    }
    // A code from an earlier refresh: ask whether it has been entered yet.
    if let Some(code) = host::kv_get_string("device").and_then(|text| serde_json::from_str::<Value>(&text).ok()) {
        let answer = post("/device/token", json!({ "device_code": code["device_code"] }))?;
        match answer.status {
            200 => {
                let reply: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
                let token = reply["access_token"].as_str().ok_or_else(|| sdk::unreadable(SERVICE, API))?;
                host::kv_set("token", token.as_bytes());
                host::kv_delete("device");
                return Ok(token.to_string());
            }
            // Not entered yet.
            400 => return Err(show(&code)),
            // Used or run out: forget it and ask for another below.
            _ => host::kv_delete("device"),
        }
    }
    let answer = post("/device/code", json!({}))?;
    if !answer.ok() {
        return Err(sdk::online_error(SERVICE, answer.status));
    }
    let code: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
    host::kv_set("device", code.to_string().as_bytes());
    Err(show(&code))
}

/// The sentence that puts the link and the code on the plugin's page, with a QR code.
fn show(code: &Value) -> String {
    sdk::sign_in_kept(code["verification_uri"].as_str().unwrap_or_default(), code["user_code"].as_str().unwrap_or_default(), "device")
}

/// Sends `body` as JSON to `path` on the service, and returns its answer whatever the status.
fn post(path: &str, body: Value) -> Result<HttpResponse, String> {
    let request = HttpRequest { method: "POST".into(), body: Some(body.to_string()), ..HttpRequest::get(format!("{API}{path}")) };
    sdk::fetch_online(SERVICE, &request.header("Content-Type", "application/json"))
}

fn title(entry: &Value) -> Option<Item> {
    Some(Item {
        id: format!("title:{}", entry["id"].as_u64()?),
        kind: ItemKind::Program,
        title: entry["title"].as_str()?.into(),
        row: Some(ROW.into()),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    const CODE: &str = r#"{"device_code": "d-123", "user_code": "WXYZ-1234", "verification_uri": "https://example.com/activate"}"#;
    const ASKS: &str = "Sign in: on your phone open example.com/activate and enter WXYZ-1234, then press Refresh now here.";

    fn answer(status: u16, body: &str) -> HttpResponse {
        HttpResponse { status, body: body.into(), ..Default::default() }
    }

    fn refreshed() -> Result<Vec<Item>, String> {
        Mine::refresh(&RefreshContext::default())
    }

    #[test]
    fn the_first_refresh_shows_a_code_and_keeps_it() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer_with("POST", "https://example.com/api/device/code", answer(200, CODE));
        assert_eq!(refreshed().unwrap_err(), ASKS);
        assert!(tv.kept("device").is_some());
    }

    #[test]
    fn a_later_refresh_waits_then_finds_the_sign_in_done() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("device", CODE);
        tv.answer_with("POST", "https://example.com/api/device/token", answer(400, r#"{"error": "authorization_pending"}"#))
            .answer_with("POST", "https://example.com/api/device/token", answer(200, r#"{"access_token": "t0k"}"#))
            .answer("https://example.com/api/watchlist", r#"{"titles": [{"id": 9, "title": "Sintel"}]}"#);

        // Not entered yet: the same code again, and nothing new asked for.
        assert_eq!(refreshed().unwrap_err(), ASKS);
        assert_eq!(tv.requests().len(), 1);

        let items = refreshed().unwrap();
        assert_eq!(items[0].title, "Sintel");
        assert_eq!(tv.kept("token").as_deref(), Some(b"t0k".as_slice()));
        assert_eq!(tv.kept("device"), None);
        assert_eq!(tv.requests()[2].headers.get("Authorization").map(String::as_str), Some("Bearer t0k"));
        assert_eq!(tv.requests()[1].body.as_deref(), Some(r#"{"device_code":"d-123"}"#));
    }

    #[test]
    fn a_code_that_ran_out_is_replaced() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("device", r#"{"device_code": "old", "user_code": "OLD", "verification_uri": "https://example.com/activate"}"#);
        tv.answer_with("POST", "https://example.com/api/device/token", answer(410, ""))
            .answer_with("POST", "https://example.com/api/device/code", answer(200, CODE));
        assert_eq!(refreshed().unwrap_err(), ASKS);
        let kept: Value = serde_json::from_slice(&tv.kept("device").unwrap()).unwrap();
        assert_eq!(kept["user_code"], "WXYZ-1234");
    }

    #[test]
    fn a_sign_in_the_service_ended_is_forgotten() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("token", "t0k").answer_with("GET", "https://example.com/api/watchlist", answer(401, ""));
        assert_eq!(refreshed().unwrap_err(), "Example signed this TV out. Press Refresh now to sign in again.");
        assert_eq!(tv.kept("token"), None);
    }
}
