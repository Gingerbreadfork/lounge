//! Recipe: channels in Live now and the guide, with what is on them.
use lounge_plugin_sdk::{self as sdk, host, Action, Item, ItemKind, Kind, Manifest, RefreshContext};
use sdk::serde_json::{self, Value};

pub struct Mine;

const LINEUP: &str = "https://tv.example.com/api/lineup";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.channels".into(),
            name: "Channels".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Channels and their guide from Example TV.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Epg],
            fetch_hosts: vec!["tv.example.com".into()],
            refresh_minutes: 60,
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let lineup: Value = serde_json::from_str(&host::get_text(LINEUP)?).map_err(|_| sdk::unreadable("Example TV", LINEUP))?;
        // Only as far ahead as the TV asks for.
        let until = ctx.now_ms + i64::from(ctx.window_hours) * 3_600_000;
        let mut items = Vec::new();
        for c in lineup["channels"].as_array().into_iter().flatten() {
            let Some(channel) = channel(c) else { continue };
            let number = channel.channel_id.clone().unwrap_or_default();
            let guide = c["guide"].as_array().into_iter().flatten().filter_map(|show| programme(&number, show));
            let shown: Vec<Item> = guide.filter(|p| p.end_ms > Some(ctx.now_ms) && p.start_ms < Some(until)).collect();
            items.push(channel);
            items.extend(shown);
        }
        Ok(items)
    }
}

/// A channel for Live now and the guide, which plays its stream when pressed.
fn channel(c: &Value) -> Option<Item> {
    let (number, name, stream) = (c["number"].as_str()?, c["name"].as_str()?, c["stream"].as_str()?);
    Some(Item {
        id: format!("channel:{number}"),
        kind: ItemKind::Channel,
        title: name.into(),
        channel_id: Some(number.into()),
        channel_name: Some(name.into()),
        channel_number: Some(number.into()),
        action: Action::play(stream, name),
        ..Default::default()
    })
}

/// One programme on the channel `number`. This guide's times are in seconds.
fn programme(number: &str, show: &Value) -> Option<Item> {
    let start = show["start"].as_i64()?;
    Some(Item {
        id: format!("show:{number}:{start}"),
        kind: ItemKind::Schedule,
        title: show["title"].as_str()?.into(),
        // The channel it is on, by the channel's `channel_id`.
        channel_id: Some(number.into()),
        start_ms: Some(start * 1000),
        end_ms: Some(show["end"].as_i64()? * 1000),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn a_channel_plays_and_its_guide_is_kept_to_the_window() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(LINEUP, r#"{"channels": [{"number": "7", "name": "Seven", "stream": "https://tv.example.com/live/7.m3u8", "guide": [
            {"title": "Over already", "start": 1000, "end": 2000},
            {"title": "News", "start": 3000, "end": 6600},
            {"title": "Too far ahead", "start": 90000, "end": 93600}
        ]}]}"#);
        // The stand-in's context asks for the TV's 12 hours of guide.
        let items = Mine::refresh(&tv.at(3_500_000).context()).unwrap();
        let channel = &items[0];
        assert_eq!((channel.kind, channel.channel_id.as_deref(), channel.channel_number.as_deref()), (ItemKind::Channel, Some("7"), Some("7")));
        assert_eq!(channel.action.play.as_deref(), Some("https://tv.example.com/live/7.m3u8"));
        let shows: Vec<&Item> = items.iter().filter(|item| item.kind == ItemKind::Schedule).collect();
        assert_eq!(shows.len(), 1);
        assert_eq!((shows[0].title.as_str(), shows[0].channel_id.as_deref()), ("News", Some("7")));
        assert_eq!((shows[0].start_ms, shows[0].end_ms), (Some(3_000_000), Some(6_600_000)));
        assert_eq!(shows[0].action, Action::default());
    }
}
