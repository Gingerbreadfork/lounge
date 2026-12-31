//! One playlist as a row.

use super::*;

/// A playlist's videos in the playlist's order, with its name.
#[derive(Default)]
pub(crate) struct Queue {
    pub(crate) title: Option<String>,
    pub(crate) videos: Vec<Queued>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Queued {
    pub(crate) video: Video,
    /// The picture the API names for it, when the API was asked.
    #[serde(default)]
    pub(crate) picture: Option<String>,
}

impl Queue {
    /// Read through the account when there is one, which also reaches its private playlists,
    /// and from the playlist's public feed otherwise.
    pub(crate) fn read(list: &str, account: Option<&Client>, now_ms: i64, budget: &mut Budget) -> Result<Queue, String> {
        let Some(client) = account else { return Queue::from_feed(list, budget) };
        match client.playlist_items(list, budget) {
            Ok(videos) => Ok(Queue { title: client.playlist_title(list, now_ms, budget), videos }),
            // A public playlist is still in its feed when the API will not answer.
            Err(e) => Queue::from_feed(list, budget).map_err(|_| e),
        }
    }

    fn from_feed(list: &str, budget: &mut Budget) -> Result<Queue, String> {
        if !budget.spend() {
            return Err(host::BUDGET_SPENT.into());
        }
        let xml = feed(&Source::Playlist(list.to_string()))?;
        let videos = parse_feed(&xml).into_iter().map(|video| Queued { video, picture: None }).collect();
        Ok(Queue { title: feed_title(&xml), videos })
    }
}

impl Queued {
    /// An entry of the playlist, unless its video was deleted or made private.
    pub(crate) fn listed(item: PlaylistItem) -> Option<Queued> {
        let published_ms = sdk::parse_iso8601(item.details.published.as_deref()?)?;
        if item.details.video_id.is_empty() || item.snippet.title.is_empty() {
            return None;
        }
        let picture = item.snippet.thumbnails.best();
        Some(Queued { video: Video { id: item.details.video_id, title: item.snippet.title, channel: item.snippet.channel, published_ms, short: false }, picture })
    }
}

/// The playlist a setting names by its id or by a link that carries it.
pub fn parse_playlist(raw: &str) -> Result<String, String> {
    let named = raw.split(|c: char| c.is_whitespace() || sdk::words::is_comma(c) || sdk::words::is_semicolon(c)).filter_map(parse_piece).find_map(|source| match source {
        Source::Playlist(id) => Some(id),
        _ => None,
    });
    if named.as_deref() == Some("WL") {
        // Translators: "Watch later" is YouTube's own playlist of that name.
        return Err(t!("YouTube does not hand out Watch later. Name a playlist of your own in the plugin's settings."));
    }
    // Translators: {piece} is what was typed into the "Playlist as a row" setting.
    named.ok_or_else(|| t!("\"{piece}\" is not a playlist's id or link. Check the playlist in the plugin's settings.", piece = raw.trim()))
}

/// The row's title from the playlist's name, which is cut short so the ending still fits.
pub(crate) fn queue_title(name: &str) -> String {
    let name: String = name.chars().take(40).collect();
    // Translators: the title of a row of one playlist's videos. {playlist} is the playlist's name, as its owner wrote it.
    t!("{playlist} on YouTube", playlist = name.trim())
}

/// A feed's own title, which for a playlist's feed is the playlist's name.
pub(crate) fn feed_title(xml: &str) -> Option<String> {
    let head = xml.split("<entry>").next()?;
    let start = head.find("<title>")? + "<title>".len();
    let end = start + head[start..].find("</title>")?;
    let title = quick_xml::escape::unescape(&head[start..end]).ok()?.trim().to_string();
    (!title.is_empty()).then_some(title)
}
