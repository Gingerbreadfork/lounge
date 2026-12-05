//! Recipe: being told when the person marks one of the plugin's items as watched or hides it,
//! and passing that on to the service.
use lounge_plugin_sdk::{self as sdk, host, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, Told};

pub struct Mine;

const SERVICE: &str = "Example";
const API: &str = "https://example.com/api";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.progress".into(),
            name: "Progress".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Where you stopped on Example, kept in step both ways.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["example.com".into()],
            refresh_minutes: 30,
            // Without this the plugin is told nothing.
            told: true,
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![Item {
            // The service's own id, so `told` can pass it on as it is.
            id: "ep:42".into(),
            kind: ItemKind::Resume,
            title: "The Lighthouse Keepers".into(),
            position_ms: Some(12 * 60_000),
            duration_ms: Some(30 * 60_000),
            action: Action::view("https://example.com/watch/42"),
            ..Default::default()
        }])
    }

    fn told(told: &[Told]) -> Result<(), String> {
        let mut failed = Vec::new();
        for done in told {
            let Some(id) = done.item.strip_prefix("ep:") else { continue };
            let passed_on = match done.what {
                Deed::Watched => send("POST", &format!("{API}/watched/{id}")),
                Deed::Hidden => send("DELETE", &format!("{API}/continue/{id}")),
                // Anything else, including what a later Lounge may add, needs nothing here.
                _ => Ok(()),
            };
            if let Err(why) = passed_on {
                failed.push(format!("{}: {why}", done.item));
            }
        }
        // The error goes to the plugin's log, and only there.
        if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
    }
}

fn send(method: &str, url: &str) -> Result<(), String> {
    let answer = host::fetch(&HttpRequest { method: method.into(), ..HttpRequest::get(url) })?;
    if answer.ok() { Ok(()) } else { Err(format!("{SERVICE} answered HTTP {}", answer.status)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::{HttpResponse, Plugin};

    fn done(what: Deed, item: &str) -> Told {
        Told { what, item: item.into() }
    }

    #[test]
    fn a_mark_and_a_hiding_are_passed_on() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer_with("POST", "https://example.com/api/watched/42", HttpResponse { status: 204, ..Default::default() })
            .answer_with("DELETE", "https://example.com/api/continue/7", HttpResponse { status: 204, ..Default::default() });
        Mine::told(&[done(Deed::Watched, "ep:42"), done(Deed::Hidden, "ep:7"), done(Deed::Shown, "ep:7")]).unwrap();
        let sent: Vec<(String, String)> = tv.requests().into_iter().map(|r| (r.method, r.url)).collect();
        assert_eq!(sent, [("POST".into(), "https://example.com/api/watched/42".into()), ("DELETE".into(), "https://example.com/api/continue/7".into())]);
    }

    #[test]
    fn one_failure_does_not_stop_the_rest() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer_with("POST", "https://example.com/api/watched/1", HttpResponse { status: 500, ..Default::default() })
            .answer_with("POST", "https://example.com/api/watched/2", HttpResponse { status: 204, ..Default::default() });
        let error = Mine::told(&[done(Deed::Watched, "ep:1"), done(Deed::Watched, "ep:2")]).unwrap_err();
        assert_eq!(error, "ep:1: Example answered HTTP 500");
        assert_eq!(tv.requests().len(), 2);
    }

    #[test]
    fn the_manifest_asks_to_be_told() {
        assert!(Mine::manifest().told);
    }
}
