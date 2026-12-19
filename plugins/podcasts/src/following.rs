//! Following from the TV: a show's sheet, and the shows followed there.

use super::*;

/// A podcast followed from the TV.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub(crate) struct Followed {
    pub(crate) feed: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) art: Option<String>,
}

/// A podcast search found.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) feed: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) artist: String,
    #[serde(default)]
    pub(crate) art: Option<String>,
    #[serde(default)]
    pub(crate) id: i64,
}

/// A show as its sheet last drew it, with the episodes read for it or that none came.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub(crate) struct Peeked {
    feed: String,
    name: String,
    #[serde(default)]
    art: Option<String>,
    read_ms: i64,
    #[serde(default)]
    episodes: Vec<Episode>,
    #[serde(default)]
    failed: bool,
    /// What answered is no podcast feed, or nothing is there any more.
    #[serde(default)]
    gone: bool,
}

pub(crate) fn kept<T: serde::de::DeserializeOwned + Default>(key: &str) -> T {
    host::kv_get(key).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
}

pub(crate) fn keep<T: Serialize>(key: &str, value: &T) {
    host::kv_set(key, serde_json::to_string(value).unwrap_or_default().as_bytes());
}

pub(crate) fn followed() -> Vec<Followed> {
    kept(FOLLOWED_KEY)
}

pub(crate) fn show_sheet_id(feed: &str) -> String {
    format!("show:{}", fnv(feed))
}

/// The feed whose key is `key`, from wherever the plugin last saw it.
pub(crate) fn feed_of(key: &str) -> Option<String> {
    let found: Vec<Found> = kept(FOUND_KEY);
    let peeked: Vec<Peeked> = kept(PEEK_KEY);
    followed().into_iter().map(|f| f.feed).chain(peeked.into_iter().map(|p| p.feed)).chain(found.into_iter().map(|f| f.feed)).chain(FeedCache::load().shows.into_keys()).find(|feed| fnv(feed) == key)
}

/// A feed's address as it is compared: no scheme, the host in lower case, no trailing slash.
fn feed_key(url: &str) -> String {
    let url = url.trim();
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    format!("{}{}", host.to_ascii_lowercase(), path.trim_end_matches('/'))
}

pub(crate) fn same_feed(a: &str, b: &str) -> bool {
    feed_key(a) == feed_key(b)
}

/// Adds the shows followed from the TV to those from the settings, a show in both once. A
/// show without Apple's cover takes the one search found for it, if any.
pub(crate) fn add_followed(feeds: &mut Vec<FeedRef>, followed: &[Followed]) {
    for f in followed {
        match feeds.iter_mut().find(|r| same_feed(&r.url, &f.feed)) {
            Some(r) => r.art = r.art.take().or_else(|| f.art.clone()),
            None => feeds.push(FeedRef { url: f.feed.clone(), apple_id: None, art: f.art.clone(), from_tv: true }),
        }
    }
    let found: Vec<Found> = kept(FOUND_KEY);
    for r in feeds.iter_mut().filter(|r| r.art.is_none()) {
        r.art = found.iter().find(|f| same_feed(&f.feed, &r.url)).and_then(|f| f.art.clone());
    }
}

/// Keeps what a search found, so a result's sheet can be drawn and its cover used.
pub(crate) fn remember_found(found: &[Found]) {
    if found.is_empty() {
        return;
    }
    let mut all: Vec<Found> = kept(FOUND_KEY);
    all.retain(|k| !found.iter().any(|f| f.feed == k.feed));
    all.extend(found.iter().cloned());
    let over = all.len().saturating_sub(MOST_FOUND);
    all.drain(..over);
    keep(FOUND_KEY, &all);
}

/// The feeds the settings list, as far as is known without asking anyone. An Apple link not
/// yet looked up stands as `apple:` and its id.
fn settings_feeds() -> Vec<String> {
    let sources = parse_sources(&host::setting("feeds").unwrap_or_default()).unwrap_or_default();
    let apple = apple_known();
    let opml: BTreeMap<String, Vec<String>> = kept(OPML_KEY);
    let mut out = Vec::new();
    for source in sources {
        match source {
            Source::Feed(url) => push_unique(&mut out, url),
            Source::Apple(id) => push_unique(&mut out, apple.get(&id).map_or_else(|| format!("apple:{id}"), |k| k.feed.clone())),
            Source::Opml(url) => match opml.get(&url) {
                Some(listed) => listed.iter().for_each(|f| push_unique(&mut out, f.clone())),
                None => push_unique(&mut out, url),
            },
        }
    }
    out
}

/// Whether `listed`, from [settings_feeds], holds the show at `feed`, by its address or by the
/// Apple id search found it under.
fn in_settings(feed: &str, listed: &[String]) -> bool {
    let found: Vec<Found> = kept(FOUND_KEY);
    listed.iter().any(|l| same_feed(l, feed)) || found.iter().filter(|f| same_feed(&f.feed, feed)).any(|f| listed.contains(&format!("apple:{}", f.id)))
}

fn is_followed(feed: &str) -> bool {
    followed().iter().any(|f| same_feed(&f.feed, feed))
}

fn cached_show<'a>(cache: &'a FeedCache, feed: &str) -> Option<&'a Show> {
    cache.shows.iter().find(|(url, _)| same_feed(url, feed)).map(|(_, show)| show)
}

/// A show's name, cover and maker, from whatever has been seen of it.
pub(crate) fn about(feed: &str, cache: &FeedCache) -> (String, Option<String>, String) {
    let found = kept::<Vec<Found>>(FOUND_KEY).into_iter().find(|f| same_feed(&f.feed, feed));
    let followed = followed().into_iter().find(|f| same_feed(&f.feed, feed));
    let peeked = kept::<Vec<Peeked>>(PEEK_KEY).into_iter().find(|p| same_feed(&p.feed, feed));
    let show = cached_show(cache, feed);
    let name = [found.as_ref().map(|f| &f.name), followed.as_ref().map(|f| &f.name), peeked.as_ref().map(|p| &p.name), show.map(|s| &s.title)].into_iter().flatten().find(|n| !n.is_empty()).cloned().unwrap_or_default();
    let art = found.as_ref().and_then(|f| f.art.clone()).or_else(|| followed.and_then(|f| f.art)).or_else(|| peeked.and_then(|p| p.art)).or_else(|| show.and_then(|s| s.cover.clone()));
    (name, art, found.map(|f| f.artist).unwrap_or_default())
}

/// The newest episodes of a show not in the refresh's keeping: those its sheet read before,
/// or the start of its feed, read now. A feed that fails is tried again a minute later.
pub(crate) fn peek(feed: &str, name: &str, art: &Option<String>) -> Peeked {
    let now = host::now_ms();
    let mut all: Vec<Peeked> = kept(PEEK_KEY);
    if let Some(p) = all.iter().find(|p| same_feed(&p.feed, feed))
        && now - p.read_ms < if p.failed { PEEK_RETRY_MS } else { PEEK_KEPT_MS }
    {
        return p.clone();
    }
    let mut peeked = Peeked { feed: feed.to_string(), name: name.to_string(), art: art.clone(), read_ms: now, ..Default::default() };
    match fetch_feed_once(feed, None, Some(SHEET_BYTES), SHEET_TIMEOUT_MS) {
        Ok(Fetched::Body(body)) => {
            let show = parse_feed(&body.text, feed);
            if show.title.is_empty() && show.episodes.is_empty() {
                sdk::warn!("{} is not a podcast feed", sdk::address(feed));
                (peeked.failed, peeked.gone) = (true, true);
            }
            if peeked.name.is_empty() {
                peeked.name = show.title;
            }
            peeked.episodes = show.episodes.into_iter().filter(|e| !e.trailer).take(SHEET_EPISODES).collect();
        }
        Ok(Fetched::Unchanged) | Err(FeedError::Budget) => peeked.failed = true,
        Err(FeedError::Gone(e)) => {
            sdk::warn!("{e}");
            (peeked.failed, peeked.gone) = (true, true);
        }
        Err(FeedError::TooLarge(e) | FeedError::Unanswered(e) | FeedError::Other(e)) => {
            sdk::warn!("{e}");
            peeked.failed = true;
        }
    }
    remember_peek(&mut all, peeked.clone());
    peeked
}

fn remember_peek(all: &mut Vec<Peeked>, peeked: Peeked) {
    all.retain(|p| !same_feed(&p.feed, &peeked.feed));
    all.push(peeked);
    let over = all.len().saturating_sub(MOST_PEEKED);
    all.drain(..over);
    keep(PEEK_KEY, all);
}

/// Whether the sheet last found no podcast feed at `feed`.
fn known_gone(feed: &str) -> bool {
    kept::<Vec<Peeked>>(PEEK_KEY).iter().any(|p| same_feed(&p.feed, feed) && p.gone)
}

pub(crate) fn cannot_follow() -> String {
    t!("There is no podcast feed at this podcast's address, so it can't be followed.")
}

/// A show's sheet: a row to follow it or stop, where else it was added, then its newest
/// episodes or why there are none.
pub(crate) fn show_sheet(feed: &str) -> Sheet {
    let cache = FeedCache::load();
    let (mut name, art, artist) = about(feed, &cache);
    let key = fnv(feed);
    let listed = in_settings(feed, &settings_feeds());
    let here = is_followed(feed);
    let read = match cached_show(&cache, feed).filter(|s| !s.episodes.is_empty()) {
        Some(show) => Peeked { episodes: show.episodes.iter().filter(|e| !e.trailer).take(SHEET_EPISODES).cloned().collect(), gone: show.gone_ms > 0, failed: show.gone_ms > 0, ..Default::default() },
        None => {
            let peeked = peek(feed, &name, &art);
            if name.is_empty() {
                name = peeked.name.clone();
            }
            peeked
        }
    };
    let mut rows = Vec::new();
    if here {
        rows.push(SheetRow::press("follow", t!("Stop following"), format!("unfollow:{key}")));
        if listed {
            rows.push(SheetRow::text("settings", t!("Also added in the plugin's settings")));
        }
    } else if listed {
        rows.push(SheetRow::text("follow", t!("Added in the plugin's settings")));
    } else if read.gone {
        rows.push(SheetRow::text("follow", t!("Can't be followed")).subtitle(t!("There is no podcast feed at its address.")));
    } else {
        rows.push(SheetRow::press("follow", t!("Follow"), format!("follow:{key}")));
    }
    let followable = !here && !listed;
    if read.gone {
        if !followable {
            rows.push(SheetRow::text("episodes", t!("No podcast feed")).subtitle(t!("There is no podcast feed at its address any more.")));
        }
    } else if read.failed {
        let why = if followable { t!("Its episodes can't be shown, but it can be followed all the same.") } else { t!("Its episodes can't be shown. Try again later.") };
        rows.push(SheetRow::text("episodes", t!("The feed didn't answer")).subtitle(why));
    } else if read.episodes.is_empty() {
        rows.push(SheetRow::text("episodes", t!("This podcast has no episodes to play yet.")));
    } else {
        rows.push(SheetRow::group("episodes", t!("Latest episodes")));
        for e in read.episodes {
            let row = SheetRow::press(format!("ep:{}", e.id), clip(&e.title, SHEET_TITLE_CHARS), format!("play:{key}:{}", e.id));
            rows.push(match e.duration_ms {
                Some(d) if d > 0 => row.subtitle(length_text(d)),
                _ => row,
            });
        }
    }
    Sheet { title: clip(&name, SHEET_TITLE_CHARS), subtitle: Some(clip(&artist, SHEET_SUBTITLE_CHARS)).filter(|a| !a.is_empty()), footnote: None, rows }
}

/// Follows a show from its sheet, while the shows followed stay within what a refresh reads.
pub(crate) fn follow(feed: &str) -> Result<Action, String> {
    let mut list = followed();
    let listed = settings_feeds();
    if is_followed(feed) || in_settings(feed, &listed) {
        return Ok(Action::default());
    }
    if known_gone(feed) {
        return Err(cannot_follow());
    }
    let from_tv = list.iter().filter(|f| !in_settings(&f.feed, &listed)).count();
    let count = listed.len() + from_tv;
    if count >= FEEDS_PER_REFRESH {
        return Err(if from_tv == 0 {
            // Translators: {count} is never less than {most}, which is 40.
            t!("The plugin's settings list {count} podcasts, and Lounge reads {most} at most. Remove one there to follow this one.", count = count, most = FEEDS_PER_REFRESH)
        } else {
            // Translators: {count} is never less than {most}, which is 40.
            t!("You follow {count} podcasts, and Lounge reads {most} at most. Stop following one, then try again.", count = count, most = FEEDS_PER_REFRESH)
        });
    }
    let (name, art, _) = about(feed, &FeedCache::load());
    list.push(Followed { feed: feed.to_string(), name, art });
    keep(FOLLOWED_KEY, &list);
    sdk::info!("followed {}", sdk::address(feed));
    Ok(Action::default())
}

/// Stops following a show followed from the TV. Its sheet keeps the episodes it showed, so it
/// stays drawn once the refresh has let the show go.
pub(crate) fn unfollow(feed: &str) -> Result<Action, String> {
    let mut list = followed();
    let Some(at) = list.iter().position(|f| same_feed(&f.feed, feed)) else {
        return Ok(Action::default());
    };
    let gone = list.remove(at);
    keep(FOLLOWED_KEY, &list);
    let cache = FeedCache::load();
    // A feed the sheet or the refresh found gone stays known as gone, so it is not offered to
    // follow again.
    if !known_gone(feed)
        && let Some(show) = cached_show(&cache, feed).filter(|s| !s.episodes.is_empty() || s.gone_ms > 0)
    {
        let episodes = show.episodes.iter().filter(|e| !e.trailer).take(SHEET_EPISODES).cloned().collect();
        let name = if gone.name.is_empty() { show.title.clone() } else { gone.name };
        let dead = show.gone_ms > 0;
        remember_peek(&mut kept(PEEK_KEY), Peeked { feed: feed.to_string(), name, art: gone.art, read_ms: host::now_ms(), episodes, failed: dead, gone: dead });
    }
    sdk::info!("stopped following {}", sdk::address(feed));
    Ok(Action::default())
}

/// Plays an episode a sheet listed, reading the feed again if it is no longer kept.
pub(crate) fn play_from_sheet(feed: &str, episode: &str) -> Result<Action, String> {
    let cache = FeedCache::load();
    let peeked: Vec<Peeked> = kept(PEEK_KEY);
    let mut kept_here = cached_show(&cache, feed).into_iter().flat_map(|s| s.episodes.iter()).chain(peeked.iter().filter(|p| same_feed(&p.feed, feed)).flat_map(|p| p.episodes.iter()));
    if let Some(e) = kept_here.find(|e| e.id == episode) {
        return Ok(e.play());
    }
    let show = read_for_press(feed)?;
    show.episodes.iter().find(|e| e.id == episode).map(Episode::play).ok_or_else(|| t!("This episode is no longer in the podcast's feed."))
}

/// `text` cut to `most` characters, with an ellipsis where it was cut.
fn clip(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(most - 1).collect();
    cut.push('…');
    cut
}
