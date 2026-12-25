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
            // With the token's key named here, the plugin's page offers Sign out.
            sign_in_keys: vec!["token".into()],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let token = signed_in(ctx.now_ms)?;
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
fn signed_in(now_ms: i64) -> Result<String, String> {
    if let Some(token) = host::kv_get_string("token") {
        return Ok(token);
    }
    // A code from an earlier refresh that has not run out: ask whether it has been entered yet.
    let kept = host::kv_get_string("device").and_then(|text| serde_json::from_str::<Value>(&text).ok());
    if let Some(code) = kept.filter(|code| code["expires_ms"].as_i64().is_some_and(|ends| ends > now_ms)) {
        // A poll that fails may pass, and the person may be typing the code in: the same code again.
        let Ok(answer) = post("/device/token", json!({ "device_code": code["device_code"] })) else { return Err(show(&code)) };
        if answer.status == 200 {
            let reply: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
            let token = reply["access_token"].as_str().ok_or_else(|| sdk::unreadable(SERVICE, API))?;
            host::kv_set("token", token.as_bytes());
            host::kv_delete("device");
            return Ok(token.to_string());
        }
        // Only an answer that says the code was used, has run out or was turned down ends it.
        // Anything else means not entered yet, or a fault at the service that may pass.
        let ended = matches!(answer.status, 404 | 409 | 410 | 418) || error_in(&answer.body).is_some_and(|error| ["expired_token", "access_denied", "invalid_grant"].contains(&error.as_str()));
        if !ended {
            return Err(show(&code));
        }
        // Forget it and ask for another below.
        host::kv_delete("device");
    }
    let answer = post("/device/code", json!({}))?;
    if !answer.ok() {
        return Err(sdk::online_error(SERVICE, answer.status));
    }
    let mut code: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
    if !code["device_code"].is_string() || !code["user_code"].is_string() {
        return Err(sdk::unreadable(SERVICE, API));
    }
    // The service says how long the code lasts. After that nothing more is asked about it.
    code["expires_ms"] = json!(now_ms + code["expires_in"].as_i64().filter(|seconds| *seconds > 0).unwrap_or(600) * 1000);
    host::kv_set("device", code.to_string().as_bytes());
    Err(show(&code))
}

/// The error a failed answer names, as most services send it.
fn error_in(body: &str) -> Option<String> {
    serde_json::from_str::<Value>(body).ok()?["error"].as_str().map(str::to_string)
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

    const CODE: &str = r#"{"device_code": "d-123", "user_code": "WXYZ-1234", "verification_uri": "https://example.com/activate", "expires_in": 600}"#;
    /// The code as the plugin keeps it, with when it runs out.
    const KEPT: &str = r#"{"device_code": "d-123", "user_code": "WXYZ-1234", "verification_uri": "https://example.com/activate", "expires_ms": 600000}"#;
    const OLD: &str = r#"{"device_code": "old", "user_code": "OLD", "verification_uri": "https://example.com/activate", "expires_ms": 600000}"#;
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
        let kept: Value = serde_json::from_slice(&tv.kept("device").unwrap()).unwrap();
        assert_eq!(kept["expires_ms"], 600_000);
    }

    #[test]
    fn a_later_refresh_waits_then_finds_the_sign_in_done() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("device", KEPT);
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
    fn signed_out_it_asks_for_a_code_again() {
        let tv = sdk::testing::Host::of::<Mine>();
        // A code that is still waiting is not a sign-in, so there is nothing to sign out of yet.
        tv.keep("device", KEPT);
        assert!(!tv.sign_out());
        tv.keep("token", "t0k").keep("device", "").answer_with("POST", "https://example.com/api/device/code", answer(200, CODE));
        assert!(tv.sign_out());
        assert_eq!(tv.kept("token"), None);
        assert_eq!(refreshed().unwrap_err(), ASKS);
        assert!(!tv.requests()[0].headers.contains_key("Authorization"));
    }

    #[test]
    fn a_code_that_ran_out_is_replaced() {
        // The service says so by its status or by the error it names.
        for ended in [answer(410, ""), answer(404, ""), answer(409, ""), answer(418, ""), answer(400, r#"{"error": "expired_token"}"#), answer(403, r#"{"error": "access_denied"}"#)] {
            let tv = sdk::testing::Host::of::<Mine>();
            tv.keep("device", OLD);
            tv.answer_with("POST", "https://example.com/api/device/token", ended).answer_with("POST", "https://example.com/api/device/code", answer(200, CODE));
            assert_eq!(refreshed().unwrap_err(), ASKS);
            let kept: Value = serde_json::from_slice(&tv.kept("device").unwrap()).unwrap();
            assert_eq!(kept["user_code"], "WXYZ-1234");
        }

        // Past its time nothing is asked about it at all, and one kept with no time is taken for past it.
        for (old, now_ms) in [(OLD, 600_000), (r#"{"device_code": "old", "user_code": "OLD", "verification_uri": "https://example.com/activate"}"#, 0)] {
            let tv = sdk::testing::Host::of::<Mine>();
            tv.keep("device", old).answer_with("POST", "https://example.com/api/device/code", answer(200, CODE));
            assert_eq!(Mine::refresh(&RefreshContext { now_ms, ..Default::default() }).unwrap_err(), ASKS);
            assert_eq!(tv.requests().len(), 1);
        }
    }

    #[test]
    fn anything_else_leaves_the_code_the_person_is_typing() {
        // A fault at the service, a poll that came too soon, a 400 in a shape of the service's own, and no answer at all.
        let waiting = [Some(answer(503, "")), Some(answer(400, r#"{"error": "slow_down"}"#)), Some(answer(400, r#"{"statusCode": 400, "error": "Bad Request", "message": "authorization_pending"}"#)), Some(answer(400, "")), None];
        for said in waiting {
            let tv = sdk::testing::Host::of::<Mine>();
            tv.keep("device", KEPT);
            match said {
                Some(said) => tv.answer_with("POST", "https://example.com/api/device/token", said),
                None => tv.fail("POST", "https://example.com/api/device/token", "Nothing answered at https://example.com/api/device/token."),
            };
            assert_eq!(refreshed().unwrap_err(), ASKS);
            assert_eq!(tv.requests().len(), 1);
            assert!(tv.kept("device").is_some());
        }
    }

    #[test]
    fn an_answer_that_holds_no_code_is_said_to_be_unreadable() {
        for body in ["[]", "\"busy\"", r#"{"error": "x"}"#, "null"] {
            let tv = sdk::testing::Host::of::<Mine>();
            tv.answer_with("POST", "https://example.com/api/device/code", answer(200, body));
            assert_eq!(refreshed().unwrap_err(), sdk::unreadable(SERVICE, API), "{body}");
            assert_eq!(tv.kept("device"), None);
        }
    }

    #[test]
    fn a_sign_in_the_service_ended_is_forgotten() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("token", "t0k").answer_with("GET", "https://example.com/api/watchlist", answer(401, ""));
        assert_eq!(refreshed().unwrap_err(), "Example signed this TV out. Press Refresh now to sign in again.");
        assert_eq!(tv.kept("token"), None);
    }
}
