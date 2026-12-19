//! A row for each of the account's first playlists, read in turn.

use super::*;

/// What was last read of a playlist that has a row.
#[derive(Serialize, Deserialize, Default)]
pub(crate) struct KeptList {
    /// When it was last asked for, whether or not it came.
    pub(crate) read_ms: i64,
    /// Its count of videos in the account's list of playlists when a read last came.
    #[serde(default)]
    pub(crate) count: Option<u32>,
    /// Whether the last read that came had no video left to show.
    #[serde(default)]
    pub(crate) empty: bool,
    /// Its name and its place among the rows, for a refresh that cannot read the list.
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) place: usize,
    #[serde(default)]
    pub(crate) videos: Vec<Queued>,
}

/// A playlist's row as this refresh shows it.
pub(crate) struct OwnRow {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) videos: Vec<Queued>,
}

pub(crate) fn row_id(list: &str) -> String {
    format!("list:{list}")
}

/// Whether a playlist could have a row: it has a name and videos, an id the TV takes, and is
/// not the one the "Playlist as a row" setting already shows.
fn may_have_row(p: &Playlist, queue: Option<&str>) -> bool {
    !p.id.is_empty() && !p.snippet.title.trim().is_empty() && p.details.item_count != Some(0) && Some(p.id.as_str()) != queue && row_id(&p.id).len() <= ROW_ID_BYTES
}

/// What was kept of a playlist when its last read that came found nothing to show.
fn found_empty<'a>(p: &Playlist, kept: &'a BTreeMap<String, KeptList>) -> Option<&'a KeptList> {
    kept.get(&p.id).filter(|k| k.empty)
}

/// The playlists that get rows: the first few in YouTube's order that may have one and were
/// not found empty.
fn with_rows<'a>(listed: &'a [Playlist], queue: Option<&str>, kept: &BTreeMap<String, KeptList>) -> Vec<&'a Playlist> {
    listed.iter().filter(|p| may_have_row(p, queue) && found_empty(p, kept).is_none()).take(PLAYLIST_ROWS).collect()
}

/// Playlists found empty whose count of videos has changed since, placed where a read that
/// finds videos would give them a row.
fn to_recheck<'a>(listed: &'a [Playlist], queue: Option<&str>, kept: &BTreeMap<String, KeptList>) -> Vec<&'a Playlist> {
    let mut out = Vec::new();
    let mut rows = 0;
    for p in listed.iter().filter(|p| may_have_row(p, queue)) {
        if rows == PLAYLIST_ROWS {
            break;
        }
        match found_empty(p, kept) {
            Some(k) if k.count != p.details.item_count => out.push(p),
            Some(_) => {}
            None => rows += 1,
        }
    }
    out
}

/// Rows for the account's first playlists. A refresh reads `PLAYLIST_READS` of them and of those
/// to recheck: at most one whose count of videos changed, the rest those asked for longest ago. The others show
/// what was kept, and so do all of them when the account's list of playlists was not read.
pub(crate) fn own_rows(client: &Client, listed: Option<&[Playlist]>, queue: Option<&str>, now_ms: i64, budget: &mut Budget) -> Vec<OwnRow> {
    let stored = host::kv_get(OWN_ROWS_KEY);
    let mut kept: BTreeMap<String, KeptList> = stored.as_deref().and_then(|v| serde_json::from_slice(v).ok()).unwrap_or_default();
    let Some(listed) = listed else {
        let mut rows: Vec<(usize, OwnRow)> = kept
            .into_iter()
            .filter(|(id, k)| Some(id.as_str()) != queue && !k.title.is_empty() && !k.videos.is_empty())
            .map(|(id, k)| (k.place, OwnRow { id, title: k.title, videos: k.videos }))
            .collect();
        rows.sort_by_key(|(place, _)| *place);
        if !rows.is_empty() {
            sdk::info!("{} playlists' rows shown as last read", rows.len());
        }
        return rows.into_iter().map(|(_, row)| row).collect();
    };
    let mut due = with_rows(listed, queue, &kept);
    due.extend(to_recheck(listed, queue, &kept));
    // A time noted while the clock was ahead counts as never read.
    due.sort_by_key(|p| kept.get(&p.id).map(|k| k.read_ms).filter(|ms| *ms <= now_ms).unwrap_or(0));
    let changed = due.iter().position(|p| kept.get(&p.id).is_some_and(|k| k.count != p.details.item_count));
    let mut reads: Vec<&Playlist> = changed.map(|at| due.remove(at)).into_iter().collect();
    reads.extend(due.into_iter().take(PLAYLIST_READS - reads.len()));
    for p in reads {
        if budget.left() == 0 {
            break;
        }
        let entry = kept.entry(p.id.clone()).or_default();
        entry.read_ms = now_ms;
        match client.playlist_items(&p.id, budget) {
            Ok(videos) => {
                entry.count = p.details.item_count;
                entry.empty = videos.is_empty();
                entry.videos = videos;
            }
            // A playlist that did not come keeps last time's videos and waits its turn again.
            Err(e) => sdk::warn!("playlist {}: {e}", p.id),
        }
    }
    // Playlists found empty are remembered, so they keep out of the rows until a read finds
    // videos in them.
    let chosen = with_rows(listed, queue, &kept);
    kept.retain(|id, k| listed.iter().any(|p| &p.id == id) && (k.empty || chosen.iter().any(|c| &c.id == id)));
    for (place, p) in chosen.iter().enumerate() {
        if let Some(k) = kept.get_mut(&p.id) {
            k.title = p.snippet.title.clone();
            k.place = place;
        }
    }
    if kept.is_empty() {
        if stored.is_some() {
            host::kv_delete(OWN_ROWS_KEY);
        }
    } else {
        match fitted_lists(&mut kept) {
            Some(json) if stored.as_deref() != Some(&json[..]) => host::kv_set(OWN_ROWS_KEY, &json),
            Some(_) => {}
            None => {
                sdk::warn!("too much in the playlists' rows to remember between refreshes; starting over");
                host::kv_delete(OWN_ROWS_KEY);
            }
        }
    }
    chosen
        .into_iter()
        .filter_map(|p| {
            let videos = kept.get(&p.id).map(|k| k.videos.clone()).filter(|v| !v.is_empty())?;
            Some(OwnRow { id: p.id.clone(), title: p.snippet.title.clone(), videos })
        })
        .collect()
}

/// The kept playlists as they fit the store, with fewer videos each when they do not.
pub(crate) fn fitted_lists(kept: &mut BTreeMap<String, KeptList>) -> Option<Vec<u8>> {
    for most in [50, 25, 10] {
        for k in kept.values_mut() {
            k.videos.truncate(most);
        }
        if let Some(json) = serde_json::to_vec(kept).ok().filter(|json| json.len() <= CACHE_BYTES) {
            return Some(json);
        }
    }
    None
}
