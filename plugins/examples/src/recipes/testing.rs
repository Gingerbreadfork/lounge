//! Recipe: tests for the awkward cases. The plugin keeps its last good answer and shows it for a
//! day while the server is away; the tests fail the server, answer in turn, fix the clock and
//! look in the store.
use lounge_plugin_sdk::{self as sdk, host, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json::{self, json, Value};

pub struct Mine;

const ROW: &str = "headlines";
const NEWS: &str = "https://example.com/api/headlines";
const DAY_MS: i64 = 86_400_000;

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.headlines".into(),
            name: "Headlines".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Headlines, still shown for a day while the server is away.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["example.com".into()],
            refresh_minutes: 30,
            rows: vec![RowSpec { id: ROW.into(), title: "Headlines from Example".into(), style: RowStyle::Compact }],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        match fetch_headlines() {
            Ok(titles) => {
                host::kv_set("headlines", json!(titles).to_string().as_bytes());
                host::kv_set("headlines_at", ctx.now_ms.to_string().as_bytes());
                Ok(tiles(&titles))
            }
            Err(why) => {
                let at: Option<i64> = host::kv_get_string("headlines_at").and_then(|at| at.parse().ok());
                let titles: Vec<String> = host::kv_get_string("headlines").and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
                if !at.is_some_and(|at| ctx.now_ms - at < DAY_MS) || titles.is_empty() {
                    return Err(why);
                }
                sdk::warn!("showing the last headlines: {why}");
                Ok(tiles(&titles))
            }
        }
    }
}

fn fetch_headlines() -> Result<Vec<String>, String> {
    let answer = sdk::fetch_online("Example", &HttpRequest::get(NEWS))?;
    if !answer.ok() {
        return Err(sdk::online_error("Example", answer.status));
    }
    let body: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable("Example", NEWS))?;
    Ok(body["headlines"].as_array().into_iter().flatten().filter_map(|h| h.as_str().map(Into::into)).collect())
}

fn tiles(titles: &[String]) -> Vec<Item> {
    titles.iter().enumerate().map(|(n, title)| Item { id: format!("headline:{n}"), kind: ItemKind::Program, title: title.clone(), row: Some(ROW.into()), ..Default::default() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::{HttpResponse, Plugin};

    // Noon on 1 January 2026 in UTC, in milliseconds since 1970.
    const NOON: i64 = 1_767_268_800_000;

    /// The titles of the tiles, to compare in one line.
    fn titles(items: &[Item]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_str()).collect()
    }

    #[test]
    fn answers_to_one_address_come_in_turn() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(NEWS, r#"{"headlines": ["First"]}"#).answer(NEWS, r#"{"headlines": ["Second"]}"#);
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["First"]);
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["Second"]);
        // The last answer is given from then on.
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["Second"]);
    }

    #[test]
    fn a_good_answer_is_kept_with_its_time() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.at(NOON).answer(NEWS, r#"{"headlines": ["Ferry back on time"]}"#);
        Mine::refresh(&tv.context()).unwrap();
        // `kept` gives the bytes stored, or None.
        assert_eq!(tv.kept("headlines").as_deref(), Some(br#"["Ferry back on time"]"#.as_slice()));
        assert_eq!(tv.kept("headlines_at"), Some(NOON.to_string().into_bytes()));
    }

    #[test]
    fn a_server_that_is_away_shows_the_last_answer_for_a_day() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("headlines", r#"["Ferry back on time"]"#).keep("headlines_at", NOON.to_string());
        tv.fail("GET", NEWS, "connection reset");
        tv.at(NOON + DAY_MS - 1);
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["Ferry back on time"]);
        assert_eq!(tv.logs(), ["warn: connection reset", "warn: showing the last headlines: Example didn't answer. Check the TV's internet connection, then try again."]);
        tv.at(NOON + DAY_MS);
        assert_eq!(Mine::refresh(&tv.context()).unwrap_err(), "Example didn't answer. Check the TV's internet connection, then try again.");
    }

    #[test]
    fn a_server_error_with_nothing_kept_is_a_sentence() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer_with("GET", NEWS, HttpResponse { status: 502, ..Default::default() });
        assert_eq!(Mine::refresh(&tv.context()).unwrap_err(), "Example answered with error 502. Try again later.");
        assert_eq!(tv.kept("headlines"), None);
    }

    #[test]
    fn the_refresh_and_the_host_tell_one_time() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.at(NOON);
        assert_eq!((tv.context().now_ms, host::now_ms()), (NOON, NOON));
    }
}
