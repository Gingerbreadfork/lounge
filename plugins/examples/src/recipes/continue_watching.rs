//! Recipe: an episode someone stopped part-way through, in Continue watching, and the next one
//! after an episode they finished.
use lounge_plugin_sdk::{self as sdk, Action, Item, ItemKind, Kind, Manifest, RefreshContext};

pub struct Mine;

const SHOW: &str = "The Lighthouse Keepers";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.continue".into(),
            name: "Continue".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Where you stopped, in Continue watching.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // The TV fetches the pictures, so their host is listed too.
            fetch_hosts: vec!["media.example.com".into()],
            refresh_minutes: 30,
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let hour_ago = ctx.now_ms - 3_600_000;
        let yesterday = ctx.now_ms - 86_400_000;
        Ok(vec![
            stopped_at("s2e4", "The long night", (2, 4), 12 * 60_000, 30 * 60_000, hour_ago),
            up_next("s1e6", "Fog", (1, 6), yesterday),
        ])
    }
}

/// An episode stopped `position_ms` into its `duration_ms`, last watched at `watched_ms`.
fn stopped_at(id: &str, title: &str, (season, episode): (u32, u32), position_ms: i64, duration_ms: i64, watched_ms: i64) -> Item {
    Item {
        id: id.into(),
        kind: ItemKind::Resume,
        title: SHOW.into(),
        subtitle: Some(title.into()),
        season: Some(season.to_string()),
        episode: Some(episode.to_string()),
        position_ms: Some(position_ms),
        duration_ms: Some(duration_ms),
        last_used_ms: Some(watched_ms),
        thumbnail: Some(format!("https://media.example.com/{id}.jpg")),
        // Play from where they stopped.
        action: Action::play(format!("https://media.example.com/{id}.mp4"), SHOW).starting_at(position_ms),
        ..Default::default()
    }
}

/// The episode after one they finished: a resume item with no position, shown as up next.
fn up_next(id: &str, title: &str, (season, episode): (u32, u32), finished_ms: i64) -> Item {
    Item {
        id: id.into(),
        kind: ItemKind::Resume,
        title: SHOW.into(),
        subtitle: Some(title.into()),
        season: Some(season.to_string()),
        episode: Some(episode.to_string()),
        last_used_ms: Some(finished_ms),
        thumbnail: Some(format!("https://media.example.com/{id}.jpg")),
        action: Action::play(format!("https://media.example.com/{id}.mp4"), SHOW),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    #[test]
    fn a_part_watched_episode_plays_from_where_it_stopped() {
        let tv = sdk::testing::Host::of::<Mine>();
        let now = 1_767_225_600_000;
        tv.at(now);
        let items = Mine::refresh(&tv.context()).unwrap();
        let stopped = &items[0];
        assert_eq!(stopped.kind, ItemKind::Resume);
        assert_eq!(stopped.row, None);
        assert_eq!((stopped.position_ms, stopped.duration_ms), (Some(720_000), Some(1_800_000)));
        assert_eq!(stopped.action.start_ms, stopped.position_ms);
        assert_eq!(stopped.last_used_ms, Some(now - 3_600_000));
        assert_eq!((stopped.season.as_deref(), stopped.episode.as_deref()), (Some("2"), Some("4")));
    }

    #[test]
    fn the_next_episode_has_no_position_and_an_older_time() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.at(1_767_225_600_000);
        let items = Mine::refresh(&tv.context()).unwrap();
        let next = &items[1];
        assert_eq!(next.kind, ItemKind::Resume);
        assert_eq!((next.position_ms, next.progress, next.action.start_ms), (None, None, None));
        // Newest first: the episode stopped an hour ago comes before the one finished yesterday.
        assert!(items[0].last_used_ms > next.last_used_ms);
    }
}
