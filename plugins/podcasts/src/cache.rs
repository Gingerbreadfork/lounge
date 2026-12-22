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
}

impl FeedCache {
    pub(crate) fn load() -> FeedCache {
        host::kv_get(FEEDS_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        let mut trimmed = FeedCache { shows: self.shows.clone() };
        for per_show in [STORED_PER_FEED, 5, 3, 1] {
            for s in trimmed.shows.values_mut() {
                s.episodes.truncate(per_show);
            }
            if let Ok(json) = serde_json::to_vec(&trimmed)
                && json.len() <= CACHE_BYTES
            {
                host::kv_set(FEEDS_KEY, &json);
                return;
            }
        }
        sdk::warn!("too many podcasts to remember between refreshes; starting over");
        host::kv_delete(FEEDS_KEY);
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
            let to = if f.from_tv { &mut *tv_failures } else { &mut *failures };
            if entry.oversized_ms > 0 && now_ms - entry.oversized_ms < DAY_MS {
                to.push(too_large(&f.url));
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
                            to.push(if f.from_tv { gone_from_tv(&f.url) } else { t!("The link {address} is not a podcast feed. Check it in the plugin's settings.", address = sdk::address(&f.url)) });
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
                Err(FeedError::Gone(e)) => {
                    entry.gone_ms = now_ms;
                    to.push(if f.from_tv { gone_from_tv(&f.url) } else { e });
                    if let Some(id) = &f.apple_id {
                        gone.push(id.clone());
                    }
                }
                Err(FeedError::TooLarge(e)) => {
                    to.push(e);
                    entry.oversized_ms = now_ms;
                }
                Err(FeedError::Budget) => {
                    budget.spent = true;
                    break;
                }
                // A feed that did not come keeps last time's episodes.
                Err(FeedError::Unanswered(_)) if f.from_tv => to.push(t!("The feed at {address} didn't answer. Check the TV's connection, or stop following the podcast from its tile on the home.", address = sdk::address(&f.url))),
                Err(FeedError::Unanswered(e) | FeedError::Other(e)) => to.push(e),
            }
        }
        gone
    }
}

/// What a refresh says of a show followed from the TV whose feed is gone.
fn gone_from_tv(url: &str) -> String {
    t!("There is no podcast feed at {address} any more. Stop following it from its tile on the home.", address = sdk::address(url))
}

/// The feed at `url` read whole for a press, its failure said as a sentence.
pub(crate) fn read_for_press(url: &str) -> Result<Show, String> {
    match fetch_feed(url, None, RESOLVE_TIMEOUT_MS) {
        Ok(Fetched::Body(body)) => Ok(parse_feed(&body.text, url)),
        Ok(Fetched::Unchanged) => Err(sdk::tr(OUT_OF_DATE)),
        Err(FeedError::Budget) => Err(host::BUDGET_SPENT.into()),
        // The show may have no link in the settings to check.
        Err(FeedError::Gone(_)) => Err(t!("There is no feed at {address} any more.", address = sdk::address(url))),
        Err(FeedError::TooLarge(e) | FeedError::Unanswered(e) | FeedError::Other(e)) => Err(e),
    }
}
