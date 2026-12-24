//! Podcasts: the RSS feed of each show you list becomes new episodes on the home, handed to
//! a player app on the TV, with a tile per show that plays its latest. Apple Podcasts links
//! and OPML exports are turned into feeds, and Apple's directory answers search. No account:
//! the feeds are the ones every podcast publishes. Feeds are asked only for what changed, and
//! a feed too big to read whole is read from its start, where the newest episodes are.
use lounge_plugin_sdk::{self as sdk, host, mark, t, tn, Action, HttpRequest, HttpResponse, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Sheet, SheetRow};
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod fetch;
mod sources;
mod cache;
mod following;
mod tiles;
mod rss;

use fetch::*;
use sources::*;
use cache::*;
use following::*;
use tiles::*;
use rss::*;

pub struct Podcasts;

const ITUNES: &str = "https://itunes.apple.com";
const FEEDS_KEY: &str = "feeds";
const APPLE_KEY: &str = "apple";
const OPML_KEY: &str = "opml";
const STOREFRONT_KEY: &str = "storefront";
/// Podcasts followed from the TV. Only a press on a sheet writes it.
const FOLLOWED_KEY: &str = "followed";
/// Podcasts search found, newest last, so their sheets can be drawn. Only search writes it.
const FOUND_KEY: &str = "found";
/// The podcasts whose sheets were opened last, with the episodes read for them.
const PEEK_KEY: &str = "peek";
/// Feeds read in one refresh; the rest keep last time's episodes and come first next time.
const FEEDS_PER_REFRESH: usize = 40;
/// The most podcasts followed from the TV, which fit the one key they are kept under.
const MOST_FOLLOWED: usize = 200;
/// Feed bytes read in one refresh, inside the fuel the host allows for decoding them.
const BYTES_PER_REFRESH: usize = 100 << 20;
/// What a byte of UTF-8 weighs when it came as base64, for the decoding.
const UTF8_FROM_BYTES: usize = 2;
/// How much of a feed too big to read whole is asked for: its start, holding the newest
/// episodes.
const PARTIAL_BYTES: usize = 3 << 20;
/// Episodes kept per show between refreshes.
const STORED_PER_FEED: usize = 10;
const MOST_EPISODES: usize = 200;
/// The key-value store takes 256 KB a key; each part of the cache stays well under it.
const PART_BYTES: usize = 200 * 1024;
/// The most keys the cache is spread over.
const CACHE_KEYS: usize = 8;
const DAY_MS: i64 = 86_400_000;
const MOST_DAYS: i64 = 3_650;
const FEED_TIMEOUT_MS: u32 = 10_000;
const RESOLVE_TIMEOUT_MS: u32 = 8_000;
/// Tags whose text is read; everything else, show notes above all, is skipped unread.
const READ_TAGS: [&str; 12] = ["title", "guid", "id", "pubDate", "published", "updated", "itunes:duration", "itunes:season", "itunes:episode", "itunes:episodeType", "itunes:image", "url"];
/// Items read from one feed. Feeds list newest first, and a long-running show's early years
/// are not worth the fuel.
const MOST_ITEMS_READ: usize = 100;
/// Search results kept for their sheets.
const MOST_FOUND: usize = 200;
/// Sheets whose episodes are kept between reads of the sheet.
const MOST_PEEKED: usize = 4;
/// Episodes a sheet lists.
const SHEET_EPISODES: usize = 8;
/// How much of a feed a sheet reads: its start, which holds more than a sheet lists.
const SHEET_BYTES: usize = 256 << 10;
/// A sheet is drawn while the person waits, so its feed has less time than a refresh's.
const SHEET_TIMEOUT_MS: u32 = 6_000;
/// How long a sheet's episodes are kept before the feed is read again, and a failure before
/// it is tried again.
const PEEK_KEPT_MS: i64 = 30 * 60_000;
const PEEK_RETRY_MS: i64 = 60_000;
/// What the TV keeps of a sheet's or a row's title, and of the line under it.
const SHEET_TITLE_CHARS: usize = 80;
const SHEET_SUBTITLE_CHARS: usize = 200;
const OUT_OF_DATE: &str = mark!("This tile is out of date. Refresh the plugin, then try again.");

impl sdk::Plugin for Podcasts {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.podcasts".into(),
            name: t!("Podcasts"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("New episodes of the podcasts you follow, from their feeds, played in a player app such as VLC."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["itunes.apple.com".into(), "*".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "new".into(), title: t!("New podcast episodes"), style: RowStyle::Landscape },
                RowSpec { id: "shows".into(), title: t!("Your podcasts"), style: RowStyle::Landscape },
            ],
            settings: vec![
                SettingSpec {
                    key: "feeds".into(),
                    label: t!("Podcasts you follow"),
                    kind: SettingKind::List,
                    required: false,
                    help: Some(t!("Feed links, Apple Podcasts links or a link to an OPML export, one per line or separated by commas. An OPML file from another podcast app can be pasted in whole. Podcasts can also be followed from Lounge's search.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "per_feed".into(), label: t!("Episodes per podcast"), kind: SettingKind::Number, required: false, help: None, default: Some("3".into()), min: Some(1.0), max: Some(STORED_PER_FEED as f64), ..Default::default() },
                SettingSpec {
                    key: "days".into(),
                    // Translators: the label of a field that takes a number, which stands where the … is.
                    label: t!("Only the last … days"),
                    kind: SettingKind::Number,
                    required: false,
                    help: Some(t!("0 shows each feed's newest episodes whatever their age.")),
                    default: Some("30".into()),
                    min: Some(0.0),
                    max: Some(MOST_DAYS as f64),
                    ..Default::default()
                },
                SettingSpec { key: "shows".into(), label: t!("Your podcasts row"), kind: SettingKind::Toggle, required: false, help: Some(t!("A tile per podcast that plays its latest episode.")), default: Some("true".into()), ..Default::default() },
                SettingSpec { key: "country".into(), label: t!("Country for search"), kind: SettingKind::Text, required: false, help: Some(t!("Two letters, like au or gb, so search finds the podcasts of your country first. Left empty, it follows your Apple links.")), default: None, ..Default::default() },
            ],
            homepage: None,
            self_signed_servers: false,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        if let Some(typed) = host::setting("country").map(|c| c.trim().to_string()).filter(|c| !c.is_empty())
            && search_country().is_none()
        {
            sdk::warn!("the country for search, \"{typed}\", is not a two-letter code, so search is not narrowed to a country; write one such as au or gb in the plugin's settings");
        }
        let (sources, storefront) = read_sources(&host::setting("feeds").unwrap_or_default())?;
        if let Some(storefront) = storefront {
            host::kv_set(STOREFRONT_KEY, storefront.as_bytes());
        }
        let followed = followed();
        if sources.is_empty() && followed.is_empty() {
            // The last show followed from the TV is let go: its tiles go too, which a failed
            // refresh would leave standing.
            if host::kv_get(FOLLOWED_KEY).is_some() && host::kv_get(FEEDS_KEY).is_some() {
                FeedCache::forget();
                return Ok(Vec::new());
            }
            return Err(t!("No podcasts yet. Follow one from Lounge's search, or add a feed link, an Apple Podcasts link or an OPML export in the plugin's settings."));
        }
        let per_feed = number_setting("per_feed", 3).clamp(1, STORED_PER_FEED as i64) as usize;
        let days = number_setting("days", 30).clamp(0, MOST_DAYS);
        let since = if days == 0 { 0 } else { ctx.now_ms - days * DAY_MS };
        let mut budget = Budget::default();
        let mut failures: Vec<String> = Vec::new();
        let listed_any = !sources.is_empty();
        let mut feeds = resolve_sources(sources, &mut budget, &mut failures);
        add_followed(&mut feeds, &followed);
        let mut cache = FeedCache::load();
        let mut tv_failures: Vec<String> = Vec::new();
        let dead = cache.refresh(&feeds, ctx.now_ms, &mut budget, &mut failures, &mut tv_failures);
        cache.save();
        forget_apple(&dead);
        let noted: Vec<String> = failures.iter().chain(&tv_failures).cloned().collect();
        for e in &noted {
            sdk::warn!("{e}");
        }
        // Only the settings' own failures fail the refresh, and only with nothing to show at all.
        // Shows followed from the TV keep their tiles, so they can be let go.
        if listed_any
            && cache.shows.values().all(|s| s.episodes.is_empty())
            && let Some(e) = failures.into_iter().next()
        {
            return Err(e);
        }
        sdk::note_failures(noted.iter().map(String::as_str));

        let mut episodes: Vec<(&Show, &Episode)> = cache.shows.values().flat_map(|s| s.episodes.iter().filter(|e| e.published_ms >= since && !e.trailer).take(per_feed).map(move |e| (s, e))).collect();
        episodes.sort_by_key(|(_, e)| std::cmp::Reverse(e.published_ms));
        episodes.truncate(MOST_EPISODES);
        let recent = ctx.now_ms - 3 * DAY_MS;
        let count = episodes.len();
        let here = |show: &Show| followed.iter().any(|f| same_feed(&f.feed, &show.url)).then(|| show_sheet_id(&show.url));
        let mut items: Vec<Item> = episodes.into_iter().enumerate().map(|(i, (show, e))| Item { more: here(show), ..episode_item(show, e, (count - i) as i32, e.published_ms >= recent) }).collect();
        let shows_row = host::setting("shows").map(|v| v != "false").unwrap_or(true);
        if shows_row {
            let mut shows: Vec<&Show> = cache.shows.values().filter(|s| s.latest().is_some()).collect();
            shows.sort_by_key(|s| std::cmp::Reverse(s.latest().map_or(0, |e| e.published_ms)));
            let total = shows.len();
            items.extend(shows.into_iter().enumerate().filter_map(|(i, s)| show_item(s, (total - i) as i32).map(|item| Item { more: here(s), ..item })));
        }
        for f in feeds.iter().filter(|f| f.from_tv) {
            let show = cache.shows.get(&f.url);
            if show.is_none_or(|s| s.latest().is_none()) {
                let name = followed.iter().find(|k| same_feed(&k.feed, &f.url)).map(|k| k.name.clone()).filter(|n| !n.is_empty());
                let read = show.is_some_and(|s| s.attempted_ms > 0);
                items.push(unread_item(&f.url, name.or_else(|| show.map(|s| s.title.clone()).filter(|t| !t.is_empty())).unwrap_or_else(|| host_name(&f.url)), f.art.clone(), read, if shows_row { "shows" } else { "new" }));
            }
        }
        sdk::dedup_ids(&mut items);
        let shows = cache.shows.values().filter(|s| !s.episodes.is_empty()).count();
        sdk::info!("{count} episode{} from {shows} podcast{}, {} read this time", plural(count), plural(shows), budget.fetches);
        Ok(items)
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let country = search_country().or_else(|| host::kv_get_string(STOREFRONT_KEY));
        let country = country.map(|c| format!("&country={c}")).unwrap_or_default();
        let found: Directory = fetch_json(&format!("{ITUNES}/search?media=podcast&entity=podcast&limit={}&term={}{country}", limit.clamp(1, 25), sdk::url_encode(query)))?;
        let found: Vec<Found> = found
            .results
            .into_iter()
            .filter(|r| !r.feed_url.is_empty() && !r.collection_name.is_empty())
            .map(|r| Found { feed: r.feed_url, name: r.collection_name, artist: r.artist_name, art: r.artwork_url_600.filter(|u| u.starts_with("https://")), id: r.collection_id })
            .collect();
        remember_found(&found);
        Ok(found
            .into_iter()
            .map(|f| Item {
                id: format!("found:{}", f.id),
                kind: ItemKind::Program,
                subtitle: Some(f.artist).filter(|a| !a.is_empty()),
                thumbnail: f.art,
                action: Action::sheet(show_sheet_id(&f.feed)),
                title: f.name,
                ..Default::default()
            })
            .collect())
    }

    /// A show's sheet: following it or not, and its newest episodes.
    fn sheet(id: &str) -> Result<Sheet, String> {
        let feed = id.strip_prefix("show:").and_then(feed_of).ok_or_else(|| sdk::tr(OUT_OF_DATE))?;
        Ok(show_sheet(&feed))
    }

    /// Follows a show, stops following it, or plays an episode from its sheet. `latest:` plays
    /// a feed's latest episode.
    fn resolve(action: &str) -> Result<Action, String> {
        if let Some(key) = action.strip_prefix("follow:") {
            return follow(&feed_of(key).ok_or_else(|| sdk::tr(OUT_OF_DATE))?);
        }
        if let Some(key) = action.strip_prefix("unfollow:") {
            return unfollow(&feed_of(key).ok_or_else(|| sdk::tr(OUT_OF_DATE))?);
        }
        if let Some((key, episode)) = action.strip_prefix("play:").and_then(|rest| rest.split_once(':')) {
            return play_from_sheet(&feed_of(key).ok_or_else(|| sdk::tr(OUT_OF_DATE))?, episode);
        }
        let Some(url) = action.strip_prefix("latest:") else {
            return Err(sdk::tr(OUT_OF_DATE));
        };
        let show = read_for_press(url)?;
        let latest = show.latest().ok_or_else(|| {
            if show.title.is_empty() {
                t!("This podcast has no episodes to play yet.")
            } else {
                // Translators: {title} is a podcast's name.
                t!("{title} has no episodes to play yet.", title = show.title)
            }
        })?;
        Ok(latest.play())
    }
}

sdk::export_plugin!(Podcasts);

/// The two-letter country search asks Apple for, as the setting gives it.
fn search_country() -> Option<String> {
    host::setting("country").map(|c| c.trim().to_ascii_lowercase()).filter(|c| c.len() == 2)
}

fn number_setting(key: &str, default: i64) -> i64 {
    host::setting(key).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// What one refresh may still read: the host's fetches, kept inside its fuel by counting bytes.
#[derive(Default)]
struct Budget {
    fetches: usize,
    bytes: usize,
    spent: bool,
}

impl Budget {
    fn feeds_left(&self) -> bool {
        !self.spent && self.fetches < FEEDS_PER_REFRESH && self.bytes < BYTES_PER_REFRESH
    }
}

fn fetch_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    let r = sdk::fetch_online("Apple Podcasts", &HttpRequest::get(url).header("Accept", "application/json"))?;
    if !r.ok() {
        sdk::warn!("HTTP {} for {}", r.status, sdk::redact_url(url));
        return Err(sdk::online_error("Apple Podcasts", r.status));
    }
    serde_json::from_str(&r.body).map_err(|e| {
        sdk::warn!("unexpected answer from Apple: {e}");
        sdk::unreadable("Apple Podcasts", ITUNES)
    })
}

#[cfg(test)]
mod tests;
