//! Tiles.

use super::*;

/// A length in words: "48 minutes", "2 hours 25 minutes", "1 hour".
pub fn length_text(ms: i64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    let hours = |h: i64| tn!(h, "{n} hour", "{n} hours");
    let minutes_of = |m: i64| tn!(m, "{n} minute", "{n} minutes");
    match (minutes / 60, minutes % 60) {
        (0, m) => minutes_of(m.max(1)),
        (h, 0) => hours(h),
        // Translators: a length of time. {hours} is a count of hours, such as "2 hours", and {minutes} a count of minutes, such as "25 minutes".
        (h, m) => t!("{hours} {minutes}", hours = hours(h), minutes = minutes_of(m)),
    }
}

pub(crate) fn episode_item(show: &Show, e: &Episode, weight: i32, is_new: bool) -> Item {
    let subtitle = match e.duration_ms {
        // Translators: {show} is a podcast's name and {length} how long the episode runs, such as "48 minutes".
        Some(d) if d > 0 => t!("{show}, {length}", show = show.title, length = length_text(d)),
        _ => show.title.clone(),
    };
    Item {
        id: format!("ep:{}", e.id),
        kind: ItemKind::Program,
        title: e.title.clone(),
        subtitle: Some(subtitle).filter(|s| !s.is_empty()),
        season: e.season.map(|s| s.to_string()).filter(|_| e.number.is_some()),
        episode: e.number.map(|n| n.to_string()).filter(|_| e.season.is_some()),
        duration_ms: e.duration_ms,
        added_ms: Some(e.published_ms),
        is_new,
        thumbnail: e.image.clone().or_else(|| show.image.clone()),
        row: Some("new".into()),
        weight,
        action: e.play(),
        ..Default::default()
    }
}

/// The tile of a show followed from the TV with no episode to play, which opens its sheet.
/// `read` says its feed was asked for, so none came; otherwise they are still to come.
pub(crate) fn unread_item(feed: &str, title: String, art: Option<String>, read: bool, row: &str) -> Item {
    Item {
        id: format!("show:{}", fnv(feed)),
        kind: ItemKind::Program,
        title,
        subtitle: Some(if read { t!("No episodes to show") } else { t!("Episodes on their way") }),
        thumbnail: art,
        row: Some(row.into()),
        action: Action::sheet(show_sheet_id(feed)),
        more: Some(show_sheet_id(feed)),
        ..Default::default()
    }
}

/// A podcast's own tile, which plays its latest episode.
pub(crate) fn show_item(show: &Show, weight: i32) -> Option<Item> {
    let latest = show.latest()?;
    Some(Item {
        id: format!("show:{}", fnv(&show.url)),
        kind: ItemKind::Program,
        title: show.title.clone(),
        // Translators: {title} is the title of a podcast's newest episode.
        subtitle: Some(t!("Latest: {title}", title = latest.title)),
        thumbnail: show.image.clone().or_else(|| latest.image.clone()),
        row: Some("shows".into()),
        weight,
        action: latest.play(),
        ..Default::default()
    })
}
