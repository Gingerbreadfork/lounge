//! Feeds, read a few dozen a refresh and kept between refreshes.

use super::*;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Show {
    pub url: String,
    pub title: String,
    pub image: Option<String>,
    /// When the feed was last read in full or found unchanged.
    #[serde(default)]
    pub fetched_ms: i64,
    /// When it was last asked for, so a failing feed does not go first every time.
    #[serde(default)]
    pub attempted_ms: i64,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    /// The feed is too big to read whole, so only its start is asked for.
    #[serde(default)]
    pub partial: bool,
    /// When the feed was last found too big even in part; it is left alone for a day.
    #[serde(default)]
    pub oversized_ms: i64,
    /// When the feed was last found gone or no podcast feed; 0 once it is read again.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gone_ms: i64,
    /// Newest first.
    #[serde(default)]
    pub episodes: Vec<Episode>,
    /// Apple's cover for the show, kept so it stays after Apple's answer is forgotten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

impl Show {
    /// The newest episode that is an episode, not a trailer.
    pub fn latest(&self) -> Option<&Episode> {
        self.episodes.iter().find(|e| !e.trailer)
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Episode {
    pub id: String,
    pub title: String,
    /// The audio or video file.
    pub url: String,
    pub published_ms: i64,
    pub duration_ms: Option<i64>,
    pub image: Option<String>,
    pub season: Option<u32>,
    pub number: Option<u32>,
    #[serde(default)]
    pub trailer: bool,
    /// The feed says the file is sound alone. Unset for a video and where the feed does not say.
    #[serde(default)]
    pub audio: bool,
}

impl Episode {
    /// Plays the episode, in an audio player when the feed says it is sound alone.
    pub(crate) fn play(&self) -> Action {
        let action = Action::play(&self.url, &self.title);
        if self.audio { action.audio() } else { action }
    }
}

#[derive(Serialize, Deserialize, Default)]
pub(crate) struct FeedCache {
    pub(crate) shows: BTreeMap<String, Show>,
    /// How many keys the shows are spread over. A cache kept before there were parts does not say.
    #[serde(default)]
    parts: usize,
}

/// The key the shows past the first key's are kept under, part by part.
fn part_key(part: usize) -> String {
    format!("{FEEDS_KEY}:{part}")
}

impl FeedCache {
    pub(crate) fn load() -> FeedCache {
        let read = |key: &str| host::kv_get(key).and_then(|v| serde_json::from_slice::<FeedCache>(&v).ok());
        let mut cache = read(FEEDS_KEY).unwrap_or_default();
        for part in 1..cache.parts.min(CACHE_KEYS) {
            cache.shows.extend(read(&part_key(part)).unwrap_or_default().shows);
        }
        cache
    }

    /// Forgets every show kept.
    pub(crate) fn forget() {
        let parts = FeedCache::load().parts;
        (1..parts.min(CACHE_KEYS)).for_each(|part| host::kv_delete(&part_key(part)));
        host::kv_delete(FEEDS_KEY);
    }

    /// Keeps the shows over as many keys as they need, each with as many episodes as leaves
    /// room for every show. Where even one episode a show is too much, the shows asked for
    /// longest ago are left out and read again in their turn.
    pub(crate) fn save(&self) {
        let all: Vec<(&String, &Show)> = self.shows.iter().collect();
        let fitting = |per_show: usize| Some(packed(&all, per_show)).filter(|(parts, whole)| *whole && parts.len() <= CACHE_KEYS).map(|(parts, _)| parts);
        let parts = [STORED_PER_FEED, 5, 3, 1].into_iter().find_map(fitting).unwrap_or_else(|| {
            sdk::warn!("too many podcasts to remember them all between refreshes; the ones read longest ago are read again");
            let mut latest = all.clone();
            latest.sort_by_key(|(_, show)| std::cmp::Reverse(show.attempted_ms));
            let (mut parts, _) = packed(&latest, 1);
            parts.truncate(CACHE_KEYS);
            parts
        });
        let count = parts.len();
        for (part, shows) in parts.into_iter().enumerate() {
            let json = format!("{{\"shows\":{{{shows}}},\"parts\":{count}}}");
            host::kv_set(&if part == 0 { FEEDS_KEY.to_string() } else { part_key(part) }, json.as_bytes());
        }
        (count..self.parts.min(CACHE_KEYS)).for_each(|part| host::kv_delete(&part_key(part)));
    }

    /// Reads the feeds not asked for longest, as many as fit, and forgets ones no longer
    /// listed. Returns the Apple ids of feeds that have gone, so Apple can be asked again.
    /// Failures of feeds followed from the TV alone go to `tv_failures`.
    pub(crate) fn refresh(&mut self, feeds: &[FeedRef], now_ms: i64, budget: &mut Budget, failures: &mut Vec<String>, tv_failures: &mut Vec<String>) -> Vec<String> {
        self.shows.retain(|url, _| feeds.iter().any(|f| &f.url == url));
        let mut gone = Vec::new();
        let mut due: Vec<&FeedRef> = feeds.iter().collect();
        due.sort_by_key(|f| self.shows.get(&f.url).map_or(0, |s| s.attempted_ms));
        for f in due {
            if !budget.feeds_left() {
                break;
            }
            let entry = self.shows.entry(f.url.clone()).or_insert_with(|| Show { url: f.url.clone(), ..Default::default() });
            let cover = f.art.clone().or_else(|| entry.cover.clone());
            let (to, added) = if f.from_tv { (&mut *tv_failures, Added::OnTheTv) } else { (&mut *failures, Added::InSettings) };
            let named = Named::of(&f.url, if entry.title.is_empty() { &f.name } else { &entry.title });
            if entry.oversized_ms > 0 && now_ms - entry.oversized_ms < DAY_MS {
                to.push(named.too_large());
                continue;
            }
            budget.fetches += 1;
            entry.attempted_ms = now_ms;
            match fetch_feed(&f.url, Some(entry), FEED_TIMEOUT_MS) {
                Ok(Fetched::Unchanged) => {
                    entry.fetched_ms = now_ms;
                    entry.gone_ms = 0;
                    if cover.is_some() {
                        entry.image = cover.clone();
                        entry.cover = cover;
                    }
                }
                Ok(Fetched::Body(body)) => {
                    budget.bytes += body.weight;
                    let mut show = parse_feed(&body.text, &f.url);
                    if show.episodes.is_empty() {
                        if show.title.is_empty() {
                            entry.gone_ms = now_ms;
                            to.push(if f.from_tv || !named.title.is_empty() { named.gone(added) } else { t!("The link {address} is not a podcast feed. Check it in the plugin's settings.", address = named.host) });
                            if let Some(id) = &f.apple_id {
                                gone.push(id.clone());
                            }
                        } else {
                            // Translators: {title} is a podcast's name.
                            to.push(t!("{title} has no episodes with a file to play.", title = show.title));
                        }
                        continue;
                    }
                    show.episodes.truncate(STORED_PER_FEED);
                    show.fetched_ms = now_ms;
                    show.attempted_ms = now_ms;
                    show.etag = body.etag;
                    show.last_modified = body.last_modified;
                    show.partial = body.partial;
                    // Apple's cover is sized for a screen; a feed's own can be too big to show.
                    if cover.is_some() {
                        show.image = cover.clone();
                        show.cover = cover;
                    }
                    *entry = show;
                }
                Err(FeedError::Budget) => {
                    budget.spent = true;
                    break;
                }
                // A feed that did not come keeps last time's episodes.
                Err(e) => {
                    to.push(named.say(&e, added));
                    match e {
                        FeedError::Gone => {
                            entry.gone_ms = now_ms;
                            if let Some(id) = &f.apple_id {
                                gone.push(id.clone());
                            }
                        }
                        FeedError::TooLarge => entry.oversized_ms = now_ms,
                        _ => {}
                    }
                }
            }
        }
        gone
    }
}

/// The feed at `url` read whole for a press, its failure said as a sentence.
pub(crate) fn read_for_press(url: &str) -> Result<Show, String> {
    match fetch_feed(url, None, RESOLVE_TIMEOUT_MS) {
        Ok(Fetched::Body(body)) => Ok(parse_feed(&body.text, url)),
        Ok(Fetched::Unchanged) => Err(sdk::tr(OUT_OF_DATE)),
        Err(e) => Err(Named::of(url, &about(url, &FeedCache::load()).0).say(&e, Added::Pressed)),
    }
}

/// The shows as the insides of JSON maps, each small enough for one key, with at most
/// `per_show` episodes a show. A show too large for a key of its own is left out, and the
/// second value says whether none was.
fn packed(shows: &[(&String, &Show)], per_show: usize) -> (Vec<String>, bool) {
    let (mut parts, mut whole) = (vec![String::new()], true);
    for (url, show) in shows {
        let mut kept = (*show).clone();
        kept.episodes.truncate(per_show);
        let entry = match (serde_json::to_string(url), serde_json::to_string(&kept)) {
            (Ok(url), Ok(kept)) if url.len() + kept.len() < PART_BYTES => format!("{url}:{kept}"),
            _ => {
                whole = false;
                continue;
            }
        };
        match parts.last_mut() {
            Some(part) if part.is_empty() => *part = entry,
            Some(part) if part.len() + 1 + entry.len() <= PART_BYTES => {
                part.push(',');
                part.push_str(&entry);
            }
            _ => parts.push(entry),
        }
    }
    (parts, whole)
}
