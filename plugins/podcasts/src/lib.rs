//! Podcasts: the RSS feed of each show you list becomes new episodes on the home, handed to
//! a player app on the TV, with a tile per show that plays its latest. Apple Podcasts links
//! and OPML exports are turned into feeds, and Apple's directory answers search. No account:
//! the feeds are the ones every podcast publishes. Feeds are asked only for what changed, and
//! a feed too big to read whole is read from its start, where the newest episodes are.
use lounge_plugin_sdk::{self as sdk, host, mark, t, tn, Action, HttpRequest, HttpResponse, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Sheet, SheetRow};
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
/// The key-value store takes 256 KB a key; the cache stays well under it.
const CACHE_BYTES: usize = 200 * 1024;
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
                host::kv_delete(FEEDS_KEY);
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
        for e in failures.iter().chain(&tv_failures) {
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
                items.push(unread_item(&f.url, name.or_else(|| show.map(|s| s.title.clone())).unwrap_or_else(|| sdk::address(&f.url)), f.art.clone(), read, if shows_row { "shows" } else { "new" }));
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
        let found: Directory = fetch_json(&format!("{ITUNES}/search?media=podcast&entity=podcast&limit={}&term={}{country}", limit.clamp(1, 25), url_encode(query)))?;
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

// ---------------------------------------------------------------------------
// Reading a feed: only what changed, and only the start of one too big
// ---------------------------------------------------------------------------

/// Why a feed did not come: it is gone, it is too big even in part, the refresh's fetches are
/// used up, the server did not answer, or something else said in a sentence.
enum FeedError {
    Gone(String),
    TooLarge(String),
    Budget,
    Unanswered(String),
    Other(String),
}

/// A feed's text with what the server said about it, or that nothing has changed.
enum Fetched {
    Unchanged,
    Body(FeedBody),
}

struct FeedBody {
    text: String,
    etag: Option<String>,
    last_modified: Option<String>,
    /// Only the start of the feed was asked for.
    partial: bool,
    /// What the answer cost to read, in bytes, with the slow kind counted several times over.
    weight: usize,
}

/// The feed at `url`. With what was kept from last time, the server is asked only for what
/// changed; a feed the host finds too big is asked for again from its start.
fn fetch_feed(url: &str, cached: Option<&Show>, timeout_ms: u32) -> Result<Fetched, FeedError> {
    let partial = cached.is_some_and(|s| s.partial);
    match fetch_feed_once(url, cached, partial.then_some(PARTIAL_BYTES), timeout_ms) {
        Err(FeedError::TooLarge(_)) if !partial => fetch_feed_once(url, None, Some(PARTIAL_BYTES), timeout_ms),
        other => other,
    }
}

/// One request for the feed at `url`, or for only its first bytes when `first_bytes` is set.
fn fetch_feed_once(url: &str, cached: Option<&Show>, first_bytes: Option<usize>, timeout_ms: u32) -> Result<Fetched, FeedError> {
    let mut req = HttpRequest::get(url).header("Accept", "application/rss+xml, application/atom+xml, application/xml, text/xml, */*").header("User-Agent", concat!("Lounge/", env!("CARGO_PKG_VERSION"), " (Android TV podcast reader)"));
    req.timeout_ms = timeout_ms;
    if let Some(bytes) = first_bytes {
        req = req.header("Range", &format!("bytes=0-{}", bytes - 1)).header("Accept-Encoding", "identity");
    } else if let Some(c) = cached {
        if let Some(etag) = &c.etag {
            req = req.header("If-None-Match", etag);
        }
        if let Some(when) = &c.last_modified {
            req = req.header("If-Modified-Since", when);
        }
    }
    let r = host::fetch(&req).map_err(|e| {
        if e == host::TOO_LARGE {
            FeedError::TooLarge(t!("The feed at {address} is too big to read, even in part. Only its newest episodes are needed; the publisher's other links may give a smaller feed.", address = sdk::address(url)))
        } else if e == host::BUDGET_SPENT {
            FeedError::Budget
        } else {
            sdk::warn!("{e}");
            FeedError::Unanswered(t!("The feed at {address} didn't answer. Check the link in the plugin's settings and the TV's connection.", address = sdk::address(url)))
        }
    })?;
    match r.status {
        304 => Ok(Fetched::Unchanged),
        404 | 410 => Err(FeedError::Gone(t!("There is no feed at {address} any more. Check the link in the plugin's settings.", address = sdk::address(url)))),
        s if !(200..300).contains(&s) => Err(FeedError::Other(t!("The feed at {address} answered with error {status}. Try again later.", address = sdk::address(url), status = s))),
        s => {
            let header = |name: &str| r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()).filter(|v| !v.is_empty());
            let etag = header("etag");
            let last_modified = header("last-modified");
            let (text, weight) = feed_text(r);
            Ok(Fetched::Body(FeedBody { text, etag, last_modified, partial: first_bytes.is_some() && s == 206, weight }))
        }
    }
}

/// A feed's text from the answer. Text that is not UTF-8 is read as Latin-1, which is what a
/// feed that says so, or says nothing, almost always is; it costs the host several times the
/// fuel, and weighs accordingly. UTF-8 cut off inside its last character, as the start of a
/// feed often is, is read as UTF-8 without that character.
fn feed_text(r: HttpResponse) -> (String, usize) {
    if r.body_base64.is_none() {
        let weight = r.body.len();
        return (r.body, weight);
    }
    let mut bytes = sdk::body_bytes(r);
    if let Err(e) = std::str::from_utf8(&bytes)
        && e.error_len().is_none()
    {
        bytes.truncate(e.valid_up_to());
        let weight = bytes.len() * UTF8_FROM_BYTES;
        return (String::from_utf8(bytes).unwrap_or_default(), weight);
    }
    let weight = bytes.len() * 6;
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
    let text = if head.contains("iso-8859-1") || head.contains("windows-1252") || head.contains("latin1") || !head.contains("utf-8") {
        bytes.iter().map(|&b| b as char).collect()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    (text, weight)
}

// ---------------------------------------------------------------------------
// What the person listed: feed links, Apple links, OPML
// ---------------------------------------------------------------------------

/// A podcast as the person wrote it: its feed, an Apple Podcasts page to ask Apple about, or
/// an OPML export holding feeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Feed(String),
    Apple(String),
    Opml(String),
}

/// Accepts feed links, Apple Podcasts links, links to OPML files and pasted OPML, separated by
/// line breaks, spaces, commas or semicolons; refuses what is none of those, naming it so the
/// person can fix it.
pub fn parse_sources(raw: &str) -> Result<Vec<Source>, String> {
    read_sources(raw).map(|(sources, _)| sources)
}

/// [parse_sources], with the storefront of the last Apple link that names one. Around pasted
/// OPML, a line holding a plain word is text that came with the file and is passed over whole.
fn read_sources(raw: &str) -> Result<(Vec<Source>, Option<String>), String> {
    let raw = raw.trim_start_matches('\u{feff}');
    let (mut out, mut storefront) = (Vec::new(), None);
    let Some((start, end)) = opml_span(raw) else {
        links_into(raw, &mut out, &mut storefront)?;
        return Ok((out, storefront));
    };
    let plain = |piece: &str| !piece.contains('.') && !piece.contains("://");
    let beside = |text: &str, out: &mut Vec<Source>, storefront: &mut Option<String>| {
        text.lines().filter(|line| !line.split_whitespace().flat_map(links_in).any(plain)).try_for_each(|line| links_into(line, out, storefront))
    };
    beside(&raw[..start], &mut out, &mut storefront)?;
    for url in opml_feeds(&raw[start..end]) {
        push_unique(&mut out, Source::Feed(url));
    }
    beside(&raw[end..], &mut out, &mut storefront)?;
    Ok((out, storefront))
}

/// Where pasted OPML stands in the text: from its first tag to its last.
fn opml_span(raw: &str) -> Option<(usize, usize)> {
    if !raw.contains("xmlUrl=") && !raw.contains("<opml") {
        return None;
    }
    let start = raw.find('<')?;
    let end = raw.rfind('>')? + 1;
    (start < end).then_some((start, end))
}

/// The links in `raw`, added to `out` once each.
fn links_into(raw: &str, out: &mut Vec<Source>, storefront: &mut Option<String>) -> Result<(), String> {
    for piece in raw.split_whitespace().flat_map(links_in) {
        let lower = piece.to_ascii_lowercase();
        let source = if let Some(id) = apple_id(piece) {
            if let Some(code) = apple_storefront(piece) {
                *storefront = Some(code);
            }
            Source::Apple(id)
        } else if is_apple(&lower) {
            // Translators: {piece} is a link typed into the plugin's settings.
            return Err(t!("\"{piece}\" is an Apple link without a podcast id. Open the podcast's own page and copy that link.", piece = piece));
        } else {
            let url = match lower.find("://") {
                Some(i) if ["http", "https"].contains(&&lower[..i]) => format!("{}{}", &lower[..i + 3], &piece[i + 3..]),
                Some(i) if ["feed", "itpc", "pcast", "podcast"].contains(&&lower[..i]) => format!("https://{}", &piece[i + 3..]),
                // Translators: {piece} is a link typed into the plugin's settings.
                Some(_) => return Err(t!("\"{piece}\" is not a link Lounge can fetch. Check the podcasts in the plugin's settings.", piece = piece)),
                None if piece.contains('.') => format!("https://{piece}"),
                // Translators: {piece} is what was typed into the plugin's settings.
                None => return Err(t!("\"{piece}\" is not a feed link or an Apple Podcasts link. Check the podcasts in the plugin's settings.", piece = piece)),
            };
            if lower.contains(".opml") || lower.contains("/opml") || lower.contains("format=opml") { Source::Opml(url) } else { Source::Feed(url) }
        };
        push_unique(out, source);
    }
    Ok(())
}

/// The links in one unbroken run of text: split at commas and semicolons, unless what follows
/// one is no link of its own and so belongs to the address before it.
fn links_in(run: &str) -> Vec<&str> {
    let parts: Vec<&str> = run.split([',', ';']).filter(|p| !p.is_empty()).collect();
    if parts.iter().skip(1).all(|p| p.contains('.')) { parts } else { vec![run] }
}

/// Whether a lowercased link leads to Apple itself, not merely to a name that ends like it.
fn is_apple(lower: &str) -> bool {
    let rest = lower.split_once("://").map_or(lower, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
    host == "apple.com" || host.ends_with(".apple.com")
}

fn push_unique<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

/// The `xmlUrl` of every outline in an OPML document, in order.
pub fn opml_feeds(opml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = opml;
    while let Some(i) = rest.find("xmlUrl=") {
        rest = &rest[i + 7..];
        let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
        let Some(end) = rest[1..].find(quote) else { break };
        let url = unescape_soft(&rest[1..1 + end]).trim().to_string();
        if (url.starts_with("http://") || url.starts_with("https://")) && !out.contains(&url) {
            out.push(url);
        }
        rest = &rest[1 + end..];
    }
    out
}

/// The podcast id in an Apple link, or in one of the links that carry it: `/id123`, `?id=123`,
/// `overcast.fm/itunes123`, `pod.link/123`.
pub fn apple_id(link: &str) -> Option<String> {
    let lower = link.to_ascii_lowercase();
    let digits = |from: usize| -> Option<String> {
        let id: String = link[from..].chars().take_while(|c| c.is_ascii_digit()).collect();
        (id.len() >= 6).then_some(id)
    };
    if lower.contains("podcasts.apple.com/") || lower.contains("itunes.apple.com/") {
        if let Some(i) = lower.rfind("/id") {
            return digits(i + 3);
        }
        if let Some(i) = lower.find("?id=").or_else(|| lower.find("&id=")) {
            return digits(i + 4);
        }
        return None;
    }
    if let Some(i) = lower.find("overcast.fm/itunes") {
        return digits(i + "overcast.fm/itunes".len());
    }
    if let Some(i) = lower.find("pod.link/") {
        return digits(i + "pod.link/".len());
    }
    None
}

/// The two-letter storefront in an Apple link, such as `au` in `podcasts.apple.com/au/…`.
pub fn apple_storefront(link: &str) -> Option<String> {
    let lower = link.to_ascii_lowercase();
    let after = lower.find("apple.com/")? + "apple.com/".len();
    let code: String = lower[after..].chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    (code.len() == 2).then_some(code)
}

#[derive(Deserialize, Default)]
struct Directory {
    #[serde(default)]
    results: Vec<DirectoryEntry>,
}

#[derive(Deserialize, Default, Clone)]
struct DirectoryEntry {
    #[serde(rename = "collectionId", default)]
    collection_id: i64,
    #[serde(rename = "collectionName", default)]
    collection_name: String,
    #[serde(rename = "artistName", default)]
    artist_name: String,
    #[serde(rename = "feedUrl", default)]
    feed_url: String,
    #[serde(rename = "artworkUrl600", default)]
    artwork_url_600: Option<String>,
}

/// What Apple said about a podcast id, kept so it is asked once.
#[derive(Serialize, Deserialize, Default, Clone)]
struct AppleKnown {
    feed: String,
    name: String,
    art: Option<String>,
}

/// A feed to read, with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedRef {
    pub url: String,
    pub apple_id: Option<String>,
    pub art: Option<String>,
    /// Followed from the TV alone, so the settings hold no link to check.
    pub from_tv: bool,
}

fn apple_known() -> BTreeMap<String, AppleKnown> {
    host::kv_get(APPLE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
}

/// Apple links become feeds through one directory call for all the ids not yet known, and
/// OPML links through their file; what comes back is remembered.
fn resolve_sources(sources: Vec<Source>, budget: &mut Budget, failures: &mut Vec<String>) -> Vec<FeedRef> {
    let mut known = apple_known();
    let unknown: Vec<String> = sources.iter().filter_map(|s| if let Source::Apple(id) = s { (!known.contains_key(id)).then(|| id.clone()) } else { None }).collect();
    if !unknown.is_empty() {
        budget.fetches += 1;
        match fetch_json::<Directory>(&format!("{ITUNES}/lookup?id={}", unknown.join(","))) {
            Ok(d) => {
                let mut apple_only = false;
                for r in d.results.into_iter().filter(|r| r.collection_id > 0) {
                    if r.feed_url.is_empty() {
                        apple_only = true;
                        failures.push(if r.collection_name.is_empty() {
                            t!("A podcast you listed is only on Apple Podcasts, with no feed to read.")
                        } else {
                            // Translators: {title} is a podcast's name.
                            t!("{title} is only on Apple Podcasts, with no feed to read.", title = r.collection_name)
                        });
                        continue;
                    }
                    known.insert(r.collection_id.to_string(), AppleKnown { feed: r.feed_url, name: r.collection_name, art: r.artwork_url_600.filter(|u| u.starts_with("https://")) });
                }
                for id in &unknown {
                    if !known.contains_key(id) && !apple_only {
                        failures.push(t!("Apple has no podcast with the id {id}. Check the link in the plugin's settings.", id = id));
                    }
                }
                host::kv_set(APPLE_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
            }
            Err(e) => failures.push(e),
        }
    }
    let mut opml_known: BTreeMap<String, Vec<String>> = host::kv_get(OPML_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
    let mut feeds: Vec<FeedRef> = Vec::new();
    for source in sources {
        match source {
            Source::Feed(url) => push_unique(&mut feeds, FeedRef { url, apple_id: None, art: None, from_tv: false }),
            Source::Apple(id) => {
                if let Some(k) = known.get(&id) {
                    let feed = FeedRef { url: k.feed.clone(), apple_id: Some(id), art: k.art.clone(), from_tv: false };
                    // The same show listed by its feed as well is read once, with Apple's cover.
                    match feeds.iter_mut().find(|f| f.url == feed.url) {
                        Some(f) => {
                            f.apple_id = feed.apple_id;
                            f.art = feed.art;
                        }
                        None => feeds.push(feed),
                    }
                }
            }
            Source::Opml(url) => {
                budget.fetches += 1;
                let listed = match fetch_feed(&url, None, FEED_TIMEOUT_MS) {
                    Ok(Fetched::Body(body)) => {
                        let listed = opml_feeds(&body.text);
                        if listed.is_empty() {
                            failures.push(t!("The list at {address} holds no podcast feeds. Check the link in the plugin's settings.", address = sdk::address(&url)));
                        } else {
                            opml_known.insert(url.clone(), listed.clone());
                            host::kv_set(OPML_KEY, serde_json::to_string(&opml_known).unwrap_or_default().as_bytes());
                        }
                        listed
                    }
                    Ok(Fetched::Unchanged) => opml_known.get(&url).cloned().unwrap_or_default(),
                    Err(FeedError::Budget) => {
                        budget.spent = true;
                        opml_known.get(&url).cloned().unwrap_or_default()
                    }
                    Err(FeedError::Gone(e) | FeedError::TooLarge(e) | FeedError::Unanswered(e) | FeedError::Other(e)) => {
                        failures.push(e);
                        opml_known.get(&url).cloned().unwrap_or_default()
                    }
                };
                for feed in listed {
                    push_unique(&mut feeds, FeedRef { url: feed, apple_id: None, art: None, from_tv: false });
                }
            }
        }
    }
    feeds
}

/// Forgets what Apple said about podcasts whose feeds have gone, so Apple is asked again.
fn forget_apple(ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    let mut known = apple_known();
    for id in ids {
        known.remove(id);
    }
    host::kv_set(APPLE_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
}

// ---------------------------------------------------------------------------
// Feeds, read a few dozen a refresh and kept between refreshes
// ---------------------------------------------------------------------------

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
    fn play(&self) -> Action {
        let action = Action::play(&self.url, &self.title);
        if self.audio { action.audio() } else { action }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct FeedCache {
    shows: BTreeMap<String, Show>,
}

impl FeedCache {
    fn load() -> FeedCache {
        host::kv_get(FEEDS_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
    }

    fn save(&self) {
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
    fn refresh(&mut self, feeds: &[FeedRef], now_ms: i64, budget: &mut Budget, failures: &mut Vec<String>, tv_failures: &mut Vec<String>) -> Vec<String> {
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
fn read_for_press(url: &str) -> Result<Show, String> {
    match fetch_feed(url, None, RESOLVE_TIMEOUT_MS) {
        Ok(Fetched::Body(body)) => Ok(parse_feed(&body.text, url)),
        Ok(Fetched::Unchanged) => Err(sdk::tr(OUT_OF_DATE)),
        Err(FeedError::Budget) => Err(host::BUDGET_SPENT.into()),
        // The show may have no link in the settings to check.
        Err(FeedError::Gone(_)) => Err(t!("There is no feed at {address} any more.", address = sdk::address(url))),
        Err(FeedError::TooLarge(e) | FeedError::Unanswered(e) | FeedError::Other(e)) => Err(e),
    }
}

// ---------------------------------------------------------------------------
// Following from the TV: a show's sheet, and the shows followed there
// ---------------------------------------------------------------------------

/// A podcast followed from the TV.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
struct Followed {
    feed: String,
    name: String,
    #[serde(default)]
    art: Option<String>,
}

/// A podcast search found.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
struct Found {
    feed: String,
    name: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    art: Option<String>,
    #[serde(default)]
    id: i64,
}

/// A show as its sheet last drew it, with the episodes read for it or that none came.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
struct Peeked {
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

fn kept<T: serde::de::DeserializeOwned + Default>(key: &str) -> T {
    host::kv_get(key).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
}

fn keep<T: Serialize>(key: &str, value: &T) {
    host::kv_set(key, serde_json::to_string(value).unwrap_or_default().as_bytes());
}

fn followed() -> Vec<Followed> {
    kept(FOLLOWED_KEY)
}

fn show_sheet_id(feed: &str) -> String {
    format!("show:{}", fnv(feed))
}

/// The feed whose key is `key`, from wherever the plugin last saw it.
fn feed_of(key: &str) -> Option<String> {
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

fn same_feed(a: &str, b: &str) -> bool {
    feed_key(a) == feed_key(b)
}

/// Adds the shows followed from the TV to those from the settings, a show in both once. A
/// show without Apple's cover takes the one search found for it, if any.
fn add_followed(feeds: &mut Vec<FeedRef>, followed: &[Followed]) {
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
fn remember_found(found: &[Found]) {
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
fn about(feed: &str, cache: &FeedCache) -> (String, Option<String>, String) {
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
fn peek(feed: &str, name: &str, art: &Option<String>) -> Peeked {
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

fn cannot_follow() -> String {
    t!("There is no podcast feed at this podcast's address, so it can't be followed.")
}

/// A show's sheet: a row to follow it or stop, where else it was added, then its newest
/// episodes or why there are none.
fn show_sheet(feed: &str) -> Sheet {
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
fn follow(feed: &str) -> Result<Action, String> {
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
fn unfollow(feed: &str) -> Result<Action, String> {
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
fn play_from_sheet(feed: &str, episode: &str) -> Result<Action, String> {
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

// ---------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------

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

fn episode_item(show: &Show, e: &Episode, weight: i32, is_new: bool) -> Item {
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
fn unread_item(feed: &str, title: String, art: Option<String>, read: bool, row: &str) -> Item {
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
fn show_item(show: &Show, weight: i32) -> Option<Item> {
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

// ---------------------------------------------------------------------------
// RSS, as podcasts publish it
// ---------------------------------------------------------------------------

/// A show and its episodes from an RSS or Atom feed, newest first. Episodes without a file
/// are left out; one without a date goes last. An unclosed tag in the feed's prose ends the
/// read where it stands, keeping what came before.
pub fn parse_feed(xml: &str, url: &str) -> Show {
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().allow_dangling_amp = true;
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut reading = false;
    let mut items_read = 0;
    let mut show = Show { url: url.to_string(), ..Default::default() };
    let mut channel_image_from_tag = false;
    let mut current: Option<Draft> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if name == "item" || name == "entry" {
                    items_read += 1;
                    if items_read > MOST_ITEMS_READ {
                        break;
                    }
                    current = Some(Draft::default());
                }
                take_element(&name, &e, current.as_mut(), &mut show, &mut channel_image_from_tag);
                reading = READ_TAGS.contains(&name.as_str());
                path.push(name);
                text.clear();
            }
            Ok(Event::Empty(e)) => {
                let name = e.name().as_ref().to_string();
                take_element(&name, &e, current.as_mut(), &mut show, &mut channel_image_from_tag);
            }
            Ok(Event::Text(t)) if reading => text.push_str(&unescape_soft(t.into_inner().as_ref())),
            // Feeds often escape the text inside CDATA as well, so it is unescaped when it reads that way.
            Ok(Event::CData(c)) if reading => text.push_str(&unescape_soft(c.into_inner().as_ref())),
            Ok(Event::GeneralRef(r)) if reading => text.push_str(&entity(&r)),
            Ok(Event::End(_)) => {
                let value = text.trim().to_string();
                text.clear();
                reading = false;
                let tag = path.last().map(String::as_str).unwrap_or("");
                let parent = path.iter().rev().nth(1).map(String::as_str).unwrap_or("");
                if !value.is_empty() {
                    match current.as_mut() {
                        Some(d) => d.take_text(tag, parent, &value),
                        None => match (tag, parent) {
                            ("title", "channel") | ("title", "feed") => show.title = value,
                            // The RSS image is the fallback; iTunes' is the one sized for a screen.
                            ("url", "image") if !channel_image_from_tag => show.image = Some(value),
                            ("itunes:image", _) if value.starts_with("http") && !channel_image_from_tag => {
                                show.image = Some(value);
                                channel_image_from_tag = true;
                            }
                            _ => {}
                        },
                    }
                }
                if (tag == "item" || tag == "entry")
                    && let Some(episode) = current.take().and_then(|d| d.finish(url))
                {
                    show.episodes.push(episode);
                }
                path.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                sdk::warn!("{}: the feed could not be read past where it stands: {e}", sdk::address(url));
                break;
            }
            _ => {}
        }
        buf.clear();
    }
    let mut seen = std::collections::HashSet::new();
    show.episodes.retain(|e| seen.insert(e.id.clone()));
    show.episodes.sort_by_key(|e| std::cmp::Reverse(e.published_ms));
    show
}

/// What an element's attributes say: an enclosure, an iTunes image, an Atom enclosure link.
fn take_element(name: &str, e: &quick_xml::events::BytesStart, current: Option<&mut Draft>, show: &mut Show, channel_image_from_tag: &mut bool) {
    if name == "enclosure" {
        if let Some(d) = current {
            d.take_enclosure(e);
        }
    } else if name.ends_with(":image") {
        if let Some(href) = attribute(e, "href") {
            match current {
                Some(d) => d.image = Some(href),
                None => {
                    show.image = Some(href);
                    *channel_image_from_tag = true;
                }
            }
        }
    } else if name == "link"
        && attribute(e, "rel").as_deref() == Some("enclosure")
        && let Some(href) = attribute(e, "href")
        && let Some(d) = current
        && d.url.is_empty()
    {
        d.url = href;
        d.enclosure_type = attribute(e, "type").unwrap_or_default();
    }
}

/// An attribute's text; one whose entities are broken is taken as written.
fn attribute(e: &quick_xml::events::BytesStart, name: &str) -> Option<String> {
    e.try_get_attribute(name).ok().flatten().map(|a| unescape_soft(a.value.as_ref()).trim().to_string()).filter(|v| !v.is_empty())
}

/// Text with its entities resolved. One that the strict rules refuse, such as `&nbsp;` or a
/// bare `&`, has the usual entities replaced and the rest left as written.
pub fn unescape_soft(raw: &str) -> String {
    if let Ok(text) = quick_xml::escape::unescape(raw) {
        return text.into_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|&j| j <= 10);
        let replaced = end.and_then(|j| {
            let name = &rest[1..j];
            let text = match name {
                "amp" => Some("&".to_string()),
                "lt" => Some("<".to_string()),
                "gt" => Some(">".to_string()),
                "quot" => Some("\"".to_string()),
                "apos" => Some("'".to_string()),
                "nbsp" => Some(" ".to_string()),
                n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32).map(String::from),
                n if n.starts_with('#') => n[1..].parse::<u32>().ok().and_then(char::from_u32).map(String::from),
                _ => None,
            }?;
            Some((text, j + 1))
        });
        match replaced {
            Some((text, used)) => {
                out.push_str(&text);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// An episode as it is read, before it is known to be complete.
#[derive(Default)]
struct Draft {
    guid: String,
    title: String,
    url: String,
    enclosure_type: String,
    published: String,
    duration: String,
    image: Option<String>,
    season: Option<u32>,
    number: Option<u32>,
    trailer: bool,
}

impl Draft {
    fn take_enclosure(&mut self, e: &quick_xml::events::BytesStart) {
        let url = attribute(e, "url").unwrap_or_default();
        let kind = attribute(e, "type").unwrap_or_default();
        let playable = |k: &str| k.starts_with("audio") || k.starts_with("video");
        // The first audio or video file is the episode; a transcript or picture is not.
        if !url.is_empty() && (self.url.is_empty() || (!playable(&self.enclosure_type) && playable(&kind))) {
            self.url = url;
            self.enclosure_type = kind;
        }
    }

    fn take_text(&mut self, tag: &str, parent: &str, value: &str) {
        let own = parent == "item" || parent == "entry";
        match tag {
            "title" if own && self.title.is_empty() => self.title = value.to_string(),
            "guid" | "id" if own => self.guid = value.to_string(),
            "pubDate" | "published" | "updated" if own && self.published.is_empty() => self.published = value.to_string(),
            "itunes:duration" if own => self.duration = value.to_string(),
            "itunes:season" if own => self.season = value.parse().ok(),
            "itunes:episode" if own => self.number = value.parse().ok(),
            "itunes:episodeType" if own => self.trailer = value.eq_ignore_ascii_case("trailer"),
            "itunes:image" if own && self.image.is_none() && value.starts_with("http") => self.image = Some(value.to_string()),
            _ => {}
        }
    }

    fn finish(self, feed_url: &str) -> Option<Episode> {
        if self.url.is_empty() || self.title.is_empty() {
            return None;
        }
        Some(Episode {
            id: episode_id(feed_url, &self.guid, &self.url),
            title: self.title,
            url: self.url,
            published_ms: parse_date(&self.published).unwrap_or(0),
            duration_ms: parse_duration(&self.duration),
            image: self.image,
            season: self.season,
            number: self.number,
            trailer: self.trailer,
            audio: self.enclosure_type.starts_with("audio"),
        })
    }
}

/// A stable id for an episode: its guid, or its file's address. A short guid such as "1" is
/// one show's numbering, so the feed is mixed in to keep shows apart.
pub fn episode_id(feed_url: &str, guid: &str, enclosure_url: &str) -> String {
    let key = if guid.is_empty() { enclosure_url } else { guid };
    if key.contains("://") || key.len() >= 20 { fnv(key) } else { fnv(&format!("{feed_url}\n{key}")) }
}

/// The text an entity reference stands for: `&amp;`, `&#8217;` and friends.
fn entity(r: &quick_xml::events::BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    match r.as_ref() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => "",
    }
    .to_string()
}

/// A date as feeds give it: RSS's own form, or ISO 8601 with or without seconds or a time.
pub fn parse_date(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(ms) = parse_rfc2822(s) {
        return Some(ms);
    }
    if let Some(ms) = sdk::parse_iso8601(s) {
        return Some(ms);
    }
    // "2026-11-09T10:00Z" lacks seconds; "2026-11-09" lacks a time.
    if s.len() >= 16 && s.is_char_boundary(16) && s.as_bytes()[10] == b'T' && s.as_bytes().get(16).is_none_or(|c| !c.is_ascii_digit() && *c != b':') {
        return sdk::parse_iso8601(&format!("{}:00{}", &s[..16], &s[16..]));
    }
    if s.len() == 10 {
        return sdk::parse_iso8601(&format!("{s}T00:00:00Z"));
    }
    None
}

/// A date as RSS gives it: `Mon, 09 Nov 2026 10:00:00 +0000`, with or without the weekday,
/// the month in full or short, and a zone as an offset or a name.
pub fn parse_rfc2822(s: &str) -> Option<i64> {
    let mut parts = s.split([' ', ',']).filter(|p| !p.is_empty()).peekable();
    if parts.peek().is_some_and(|p| p.chars().all(|c| c.is_ascii_alphabetic())) {
        parts.next();
    }
    let day: u32 = parts.next()?.parse().ok()?;
    let month_name = parts.next()?.to_ascii_lowercase();
    let month = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| month_name.starts_with(m))? as u32 + 1;
    let year: i64 = parts.next()?.parse().ok()?;
    let year = if year < 100 { year + 2000 } else { year };
    let mut clock = parts.next().unwrap_or("00:00:00").split(':').map(|p| p.parse::<u32>().unwrap_or(0));
    let (hour, minute, second) = (clock.next().unwrap_or(0), clock.next().unwrap_or(0), clock.next().unwrap_or(0));
    let zone = parts.next().unwrap_or("+0000");
    let offset_minutes = zone_offset(zone)?;
    if !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(sdk::epoch_ms(year, month, day, hour, minute, second.min(59), offset_minutes))
}

/// A zone as feeds write it: `+0000`, `+05:30`, `GMT+1000`, or a name.
fn zone_offset(zone: &str) -> Option<i32> {
    let zone = zone.trim().trim_start_matches("GMT").trim_start_matches("UTC");
    let named = match zone {
        "" | "UT" | "Z" => Some(0),
        "BST" | "IST" | "CET" | "WEST" | "WAT" => Some(60),
        "CEST" | "EET" | "SAST" | "CAT" => Some(120),
        "EEST" | "MSK" | "EAT" => Some(180),
        "AEST" => Some(600),
        "AEDT" => Some(660),
        "NZST" => Some(720),
        "NZDT" => Some(780),
        "JST" | "KST" => Some(540),
        "HKT" | "SGT" | "AWST" => Some(480),
        "AST" => Some(-240),
        "EST" => Some(-300),
        "EDT" => Some(-240),
        "CST" => Some(-360),
        "CDT" => Some(-300),
        "MST" => Some(-420),
        "MDT" => Some(-360),
        "PST" => Some(-480),
        "PDT" => Some(-420),
        "AKST" => Some(-540),
        "AKDT" => Some(-480),
        "HST" => Some(-600),
        _ => None,
    };
    if let Some(minutes) = named {
        return Some(minutes);
    }
    let (sign, rest) = match zone.as_bytes().first()? {
        b'+' => (1, &zone[1..]),
        b'-' => (-1, &zone[1..]),
        _ => return None,
    };
    let digits: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
    let n: i32 = match digits.len() {
        4 => digits.parse().ok()?,
        2 => digits.parse::<i32>().ok()? * 100,
        _ => return None,
    };
    Some(sign * (n / 100 * 60 + n % 100))
}

/// A duration as feeds give it: seconds, `MM:SS` or `HH:MM:SS`.
pub fn parse_duration(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut total = 0i64;
    for part in s.split(':') {
        total = total * 60 + part.trim().parse::<f64>().ok()? as i64;
    }
    (total > 0).then_some(total * 1000)
}

/// A short, stable id for a feed or episode: FNV-1a over its text, in hex.
pub fn fnv(s: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd" xmlns:atom="http://www.w3.org/2005/Atom">
 <channel>
  <title>Radiolab</title>
  <image><url>https://img.example/radiolab-small.jpg</url><title>Radiolab</title></image>
  <itunes:image href="https://img.example/radiolab.jpg"/>
  <description>Q&A about <br/> everything</description>
  <item>
   <title><![CDATA[The Other Latif &amp; Co]]></title>
   <guid isPermaLink="false">ep-2</guid>
   <pubDate>Fri, 06 November 2026 10:00:00 -0500</pubDate>
   <enclosure url="https://cdn.example/ep2.mp3" type="audio/mpeg" length="1234"></enclosure>
   <itunes:duration>2:25:12</itunes:duration>
   <itunes:image href="https://img.example/ep2.jpg"/>
   <itunes:season>3</itunes:season><itunes:episode>7</itunes:episode>
  </item>
  <item>
   <title>Older one</title>
   <guid>ep-1</guid>
   <pubDate>Mon, 02 Nov 2026 09:00:00 GMT</pubDate>
   <enclosure url="https://cdn.example/ep1-transcript.txt" type="text/plain"/>
   <enclosure url="https://cdn.example/ep1.mp3" type="audio/mpeg"/>
   <itunes:duration>3600</itunes:duration>
  </item>
  <item>
   <title>Bonus &#8217; newest</title>
   <guid>https://cdn.example/guid/ep-3</guid>
   <pubDate>Sun, 08 Nov 2026 20:30:00 +0000</pubDate>
   <enclosure url="https://cdn.example/ep3.m4a?a=1&amp;b=2&c=3" type="audio/x-m4a"/>
  </item>
  <item>
   <title>Coming soon</title>
   <guid>trailer-1</guid>
   <pubDate>Mon, 09 Nov 2026 08:00:00 +0000</pubDate>
   <itunes:episodeType>trailer</itunes:episodeType>
   <enclosure url="https://cdn.example/trailer.mp3" type="audio/mpeg"/>
  </item>
  <item>
   <title>No file</title>
   <guid>ep-4</guid>
   <pubDate>Sun, 08 Nov 2026 21:30:00 +0000</pubDate>
  </item>
  <item>
   <title>Older one</title>
   <guid>ep-1</guid>
   <enclosure url="https://cdn.example/ep1.mp3" type="audio/mpeg"/>
  </item>
 </channel>
</rss>"#;

    #[test]
    fn a_feed_becomes_a_show_with_its_episodes_newest_first() {
        let show = parse_feed(FEED, "https://feeds.example/radiolab");
        assert_eq!(show.title, "Radiolab");
        assert_eq!(show.image.as_deref(), Some("https://img.example/radiolab.jpg"), "the iTunes picture wins over the RSS one");
        let titles: Vec<&str> = show.episodes.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Coming soon", "Bonus \u{2019} newest", "The Other Latif & Co", "Older one"]);
        assert_eq!(show.latest().map(|e| e.title.as_str()), Some("Bonus \u{2019} newest"), "a trailer is not the latest episode");
        let latif = &show.episodes[2];
        assert_eq!(latif.url, "https://cdn.example/ep2.mp3", "an enclosure that is not self-closing still counts");
        assert_eq!(latif.published_ms, sdk::parse_iso8601("2026-11-06T15:00:00Z").unwrap(), "a month in full is read");
        assert_eq!(latif.duration_ms, Some(8_712_000));
        assert_eq!(latif.image.as_deref(), Some("https://img.example/ep2.jpg"));
        assert_eq!((latif.season, latif.number), (Some(3), Some(7)));
        assert_eq!(latif.id, episode_id("https://feeds.example/radiolab", "ep-2", ""));
        assert_ne!(latif.id, episode_id("https://feeds.example/other", "ep-2", ""), "short guids are one show's own");
        assert_eq!(show.episodes[1].id, fnv("https://cdn.example/guid/ep-3"), "a guid that is an address stands alone");
        assert_eq!(show.episodes[1].url, "https://cdn.example/ep3.m4a?a=1&b=2&c=3", "a bare ampersand in an address is kept");
        let older = &show.episodes[3];
        assert_eq!(older.url, "https://cdn.example/ep1.mp3", "the transcript is not the episode");
        assert_eq!(older.duration_ms, Some(3_600_000));
        assert_eq!(show.episodes.iter().filter(|e| e.title == "Older one").count(), 1);
    }

    #[test]
    fn atom_feeds_and_text_images_are_read_too() {
        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><title>Atomic</title><itunes:image>https://img.example/atomic.jpg</itunes:image>
          <entry><title>One</title><id>urn:uuid:12345678-1234-1234-1234-123456789abc</id><updated>2026-11-09T10:00Z</updated><link rel="enclosure" href="https://cdn.example/one.mp3" type="audio/mpeg"></link></entry></feed>"#;
        let show = parse_feed(atom, "https://feeds.example/atomic");
        assert_eq!(show.title, "Atomic");
        assert_eq!(show.image.as_deref(), Some("https://img.example/atomic.jpg"));
        assert_eq!(show.episodes.len(), 1);
        assert_eq!(show.episodes[0].url, "https://cdn.example/one.mp3");
        assert_eq!(show.episodes[0].published_ms, sdk::parse_iso8601("2026-11-09T10:00:00Z").unwrap());
        assert_eq!(parse_feed("<html>not a feed</html>", "https://x").episodes.len(), 0);
    }

    #[test]
    fn episodes_and_shows_become_tiles() {
        let show = parse_feed(FEED, "https://feeds.example/radiolab");
        let item = episode_item(&show, &show.episodes[2], 3, true);
        assert_eq!(item.title, "The Other Latif & Co");
        assert_eq!(item.subtitle.as_deref(), Some("Radiolab, 2 hours 25 minutes"));
        assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("3"), Some("7")));
        assert_eq!(item.thumbnail.as_deref(), Some("https://img.example/ep2.jpg"));
        assert_eq!(item.action.play.as_deref(), Some("https://cdn.example/ep2.mp3"));
        assert_eq!(item.action.title.as_deref(), Some("The Other Latif & Co"));
        assert_eq!(item.action.media, sdk::Media::Audio);
        assert!(item.is_new);
        assert_eq!(item.row.as_deref(), Some("new"));
        let plain = episode_item(&show, &show.episodes[1], 1, false);
        assert_eq!(plain.subtitle.as_deref(), Some("Radiolab"));
        assert_eq!(plain.thumbnail.as_deref(), Some("https://img.example/radiolab.jpg"));
        assert_eq!((plain.season, plain.episode), (None, None));
        let tile = show_item(&show, 1).unwrap();
        assert_eq!((tile.title.as_str(), tile.subtitle.as_deref(), tile.row.as_deref()), ("Radiolab", Some("Latest: Bonus \u{2019} newest"), Some("shows")));
        assert_eq!(tile.action.play.as_deref(), Some("https://cdn.example/ep3.m4a?a=1&b=2&c=3"));
        assert_eq!(length_text(48 * 60_000), "48 minutes");
        assert_eq!(length_text(2 * 3_600_000), "2 hours");
        assert_eq!(length_text(20_000), "1 minute");
        assert_eq!(length_text(61 * 60_000), "1 hour 1 minute");
    }

    #[test]
    fn only_a_file_the_feed_calls_audio_goes_to_an_audio_player() {
        let feed = |kind: &str| format!(r#"<rss><channel><title>Show</title><item><title>One</title><guid>1</guid><enclosure url="https://cdn.example/1" {kind}/></item></channel></rss>"#);
        let media = |kind: &str| episode_item(&parse_feed(&feed(kind), "https://feeds.example/show"), &parse_feed(&feed(kind), "https://feeds.example/show").episodes[0], 1, false).action.media;
        assert_eq!(media(r#"type="audio/mpeg""#), sdk::Media::Audio);
        assert_eq!(media(r#"type="video/mp4""#), sdk::Media::Video);
        // A feed that does not say is offered as video.
        assert_eq!(media(""), sdk::Media::Video);
    }

    #[test]
    fn dates_and_durations_come_in_every_shape() {
        let expect = sdk::parse_iso8601("2026-11-09T10:00:00Z").unwrap();
        assert_eq!(parse_date("Mon, 09 Nov 2026 10:00:00 +0000"), Some(expect));
        assert_eq!(parse_date("09 Nov 2026 10:00:00 GMT"), Some(expect));
        assert_eq!(parse_date("Mon, 9 Nov 2026 05:00:00 EST"), Some(expect));
        assert_eq!(parse_date("Mon, 09 Nov 2026 20:00:00 +1000"), Some(expect));
        assert_eq!(parse_date("Mon, 09 Nov 2026 20:00:00 GMT+1000"), Some(expect));
        assert_eq!(parse_date("Mon, 09 Nov 2026 15:30:00 +05:30"), Some(expect));
        assert_eq!(parse_date("Mon, 09 Nov 2026 21:00:00 AEDT"), Some(expect));
        assert_eq!(parse_date("Mon, 09 Nov 2026 11:00:00 CET"), Some(expect));
        assert_eq!(parse_date("Wed, 04 Sept 2026 10:00:00 +0000"), sdk::parse_iso8601("2026-09-04T10:00:00Z"));
        assert_eq!(parse_date("Mon, 09 Nov 26 10:00 +0000"), Some(expect));
        assert_eq!(parse_date("2026-11-09T10:00:00Z"), Some(expect));
        assert_eq!(parse_date("2026-11-09T10:00Z"), Some(expect));
        assert_eq!(parse_date("2026-11-09T10:00+00:00"), Some(expect));
        assert_eq!(parse_date("2026-11-09"), sdk::parse_iso8601("2026-11-09T00:00:00Z"));
        assert_eq!(parse_date("Mon, 32 Nov 2026 10:00:00 +0000"), None);
        assert_eq!(parse_date("Mon, 09 Nov 2026 10:00:00 XYZ"), None);
        assert_eq!(parse_date(""), None);
        // Text that is no date is refused wherever its letters fall.
        assert_eq!(parse_date("aaaaaaaaaaTaaaa\u{e9}"), None);
        assert_eq!(parse_duration("48:12"), Some(2_892_000));
        assert_eq!(parse_duration("1:02:03"), Some(3_723_000));
        assert_eq!(parse_duration("3723.5"), Some(3_723_000));
        assert_eq!(parse_duration("0"), None);
        assert_eq!(parse_duration("soon"), None);
        assert_eq!(fnv("ep-2").len(), 16);
    }

    #[test]
    fn broken_entities_are_read_as_written() {
        assert_eq!(unescape_soft("Tom&nbsp;and Jerry &amp; friends &#8217; &#x2019; &unknown; Q&A"), "Tom and Jerry & friends \u{2019} \u{2019} &unknown; Q&A");
        assert_eq!(unescape_soft("plain &amp; simple"), "plain & simple");
        assert_eq!(unescape_soft("https://x/?a=1&b=2"), "https://x/?a=1&b=2");
    }

    #[test]
    fn sources_are_feeds_apple_links_or_opml() {
        let s = parse_sources("https://feeds.example/a\nhttps://podcasts.apple.com/au/podcast/radiolab/id152249110?uo=4, feed://feeds.example/b\nfeeds.example/c https://feeds.example/a HTTPS://Feeds.Example/D pcast://feeds.example/e https://overcast.fm/itunes394775318/99-invisible https://pod.link/152249110 https://files.example/subs.opml").unwrap();
        assert_eq!(
            s,
            vec![
                Source::Feed("https://feeds.example/a".into()),
                Source::Apple("152249110".into()),
                Source::Feed("https://feeds.example/b".into()),
                Source::Feed("https://feeds.example/c".into()),
                Source::Feed("https://Feeds.Example/D".into()),
                Source::Feed("https://feeds.example/e".into()),
                Source::Apple("394775318".into()),
                Source::Opml("https://files.example/subs.opml".into()),
            ]
        );
        assert!(parse_sources("https://podcasts.apple.com/us/browse").unwrap_err().contains("without a podcast id"));
        assert!(parse_sources("radiolab").unwrap_err().contains("not a feed link"));
        // Only Apple's own names are Apple links, and a comma inside an address stays in it.
        assert_eq!(parse_sources("https://pineapple.com/feed.xml").unwrap(), vec![Source::Feed("https://pineapple.com/feed.xml".into())]);
        assert!(parse_sources("https://music.apple.com/us/album/x").unwrap_err().contains("without a podcast id"));
        assert_eq!(parse_sources("https://feeds.example/show?tags=a,b;c").unwrap(), vec![Source::Feed("https://feeds.example/show?tags=a,b;c".into())]);
        assert_eq!(parse_sources("feeds.example/a,feeds.example/b;").unwrap(), vec![Source::Feed("https://feeds.example/a".into()), Source::Feed("https://feeds.example/b".into())]);
        assert!(parse_sources("ftp://x.example/feed").unwrap_err().contains("not a link Lounge can fetch"));
        assert_eq!(apple_id("https://podcasts.apple.com/gb/podcast/id152249110"), Some("152249110".into()));
        assert_eq!(apple_id("https://itunes.apple.com/lookup?id=152249110"), Some("152249110".into()));
        assert_eq!(apple_storefront("https://podcasts.apple.com/au/podcast/x/id1"), Some("au".into()));
        assert_eq!(apple_storefront("https://podcasts.apple.com/podcast/x/id1"), None);
        let opml = r#"<?xml version="1.0"?><opml version="2.0"><body><outline text="Tech"><outline type="rss" text="Syntax" xmlUrl="https://feed.syntax.fm/rss?a=1&amp;b=2" htmlUrl="https://syntax.fm"/><outline type="rss" text="Dup" xmlUrl='https://feed.syntax.fm/rss?a=1&amp;b=2'/></outline></body></opml>"#;
        assert_eq!(parse_sources(opml).unwrap(), vec![Source::Feed("https://feed.syntax.fm/rss?a=1&b=2".into())]);
        let d: Directory = serde_json::from_str(r#"{"resultCount":1,"results":[{"wrapperType":"track","collectionId":152249110,"collectionName":"Radiolab","artistName":"WNYC Studios","feedUrl":"https://feeds.simplecast.com/EmVW7VGp","artworkUrl600":"https://is1-ssl.mzstatic.com/x/600x600bb.jpg"}]}"#).unwrap();
        assert_eq!(d.results[0].feed_url, "https://feeds.simplecast.com/EmVW7VGp");
    }

    #[test]
    fn feeds_are_asked_for_longest_ago_first_and_kept_when_they_fail() {
        let mut cache = FeedCache::default();
        let kept = parse_feed(FEED, "https://feeds.example/kept");
        cache.shows.insert("https://feeds.example/kept".into(), Show { fetched_ms: 500, attempted_ms: 500, ..kept });
        cache.shows.insert("https://feeds.example/gone".into(), Show { fetched_ms: 900, ..Default::default() });
        cache.shows.insert("https://feeds.example/huge".into(), Show { oversized_ms: 950, attempted_ms: 950, ..Default::default() });
        let feeds: Vec<FeedRef> = ["https://feeds.example/kept", "https://feeds.example/new", "https://feeds.example/huge"].iter().map(|u| FeedRef { url: u.to_string(), apple_id: None, art: None, from_tv: false }).collect();
        let mut budget = Budget { fetches: FEEDS_PER_REFRESH - 1, ..Default::default() };
        let mut failures = Vec::new();
        // One fetch left: the never-asked feed goes first and, off the TV, fails; the kept one stays.
        let gone = cache.refresh(&feeds, 1_000, &mut budget, &mut failures, &mut Vec::new());
        assert!(gone.is_empty());
        assert_eq!(budget.fetches, FEEDS_PER_REFRESH);
        assert_eq!(failures.len(), 1);
        assert!(failures[0].starts_with("The feed at feeds.example/new didn't answer."), "{}", failures[0]);
        assert!(!cache.shows.contains_key("https://feeds.example/gone"));
        assert_eq!(cache.shows["https://feeds.example/kept"].episodes.len(), 4);
        assert_eq!(cache.shows["https://feeds.example/kept"].fetched_ms, 500);
        assert_eq!(cache.shows["https://feeds.example/new"].attempted_ms, 1_000, "a failed feed is not first in line again");
        // A feed found too big yesterday is left alone today.
        let mut budget = Budget::default();
        cache.refresh(&feeds[2..], 1_000 + DAY_MS / 2, &mut budget, &mut failures, &mut Vec::new());
        assert_eq!(budget.fetches, 0);
    }

    /// A feed of `n` episodes a day apart, the newest on 9 November 2026, up to 31 of them.
    fn feed_with(title: &str, n: usize) -> String {
        let items: String = (0..n)
            .map(|i| format!(r#"<item><title>{title} {i}</title><guid>{title}-{i}</guid><pubDate>{}</pubDate><enclosure url="https://cdn.example/{title}/{i}.mp3" type="audio/mpeg"/><itunes:duration>{}</itunes:duration></item>"#, if i < 9 { format!("{:02} Nov 2026 10:00:00 +0000", 9 - i) } else { format!("{:02} Oct 2026 10:00:00 +0000", 40 - i) }, 600 * (i + 1)))
            .collect();
        format!(r#"<rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel><title>{title}</title><itunes:image href="https://img.example/{title}.jpg"/>{items}</channel></rss>"#)
    }

    const NOW: i64 = 1_794_225_600_000;

    /// A TV following a feed link, an Apple link and an OPML list from the settings alone.
    fn settings_only_tv() -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.set("feeds", "https://feeds.example/radiolab\nhttps://podcasts.apple.com/au/podcast/x/id152249110, https://files.example/subs.opml")
            .at(NOW)
            .answer("https://itunes.apple.com/lookup?id=152249110", r#"{"resultCount":1,"results":[{"collectionId":152249110,"collectionName":"Apple Show","artistName":"Someone","feedUrl":"https://feeds.example/apple","artworkUrl600":"https://is1-ssl.mzstatic.com/apple/600x600bb.jpg"}]}"#)
            .answer("https://files.example/subs.opml", r#"<opml><body><outline xmlUrl="https://feeds.example/listed"/></body></opml>"#)
            .answer_with("GET", "https://feeds.example/radiolab", HttpResponse { status: 200, body: FEED.into(), headers: [("ETag".to_string(), "\"r1\"".to_string())].into(), ..Default::default() })
            .answer("https://feeds.example/apple", &feed_with("Apple", 4))
            .answer("https://feeds.example/listed", &feed_with("Listed", 12));
        tv
    }

    /// What a refresh published and asked for, in a form to compare.
    fn published(items: &[Item], tv: &sdk::testing::Host) -> String {
        let asked: Vec<String> = tv.requests().iter().map(|r| format!("{} {:?}", r.url, r.headers)).collect();
        format!("{}\n{}", serde_json::to_string_pretty(items).unwrap(), asked.join("\n"))
    }

    #[test]
    fn with_nothing_followed_on_the_tv_a_refresh_matches_the_recorded_one() {
        let tv = settings_only_tv();
        let first = refresh_at(NOW).unwrap();
        let second = refresh_at(NOW + 1_800_000).unwrap();
        let got = format!("{}\n{}", published(&first, &tv), serde_json::to_string_pretty(&second).unwrap()).replace(concat!("Lounge/", env!("CARGO_PKG_VERSION"), " "), "Lounge/VERSION ");
        // What a TV with these settings alone publishes and asks for.
        assert!(got == include_str!("testdata/settings-only.txt"), "the refresh changed:\n{got}");
    }

    const SEARCH: &str = "https://itunes.apple.com/search?media=podcast&entity=podcast&limit=12&term=radio";
    const RADIOLAB: &str = "https://feeds.example/radiolab";
    const FOUND_RADIO: &str = r#"{"resultCount":2,"results":[{"collectionId":152249110,"collectionName":"Radiolab","artistName":"WNYC Studios","feedUrl":"https://feeds.example/radiolab","artworkUrl600":"https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"},{"collectionId":7,"collectionName":"Radio Nowhere","artistName":"","feedUrl":"","artworkUrl600":"https://is1-ssl.mzstatic.com/x.jpg"}]}"#;

    fn refresh_at(now_ms: i64) -> Result<Vec<Item>, String> {
        <Podcasts as sdk::Plugin>::refresh(&RefreshContext { now_ms, ..Default::default() })
    }

    fn sheet(id: &str) -> Sheet {
        <Podcasts as sdk::Plugin>::sheet(id).unwrap()
    }

    fn press(row: &SheetRow) -> Result<Action, String> {
        <Podcasts as sdk::Plugin>::resolve(row.resolve.as_deref().unwrap())
    }

    fn row<'a>(sheet: &'a Sheet, id: &str) -> &'a SheetRow {
        sheet.rows.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("no row {id} in {:?}", sheet.rows))
    }

    #[test]
    fn a_show_found_in_search_is_followed_from_its_sheet_and_let_go_from_its_tile() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
        assert!(refresh_at(NOW).unwrap_err().starts_with("No podcasts yet."));

        // A result opens the show's sheet; one without a feed is left out.
        let found = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap();
        assert_eq!(found.len(), 1);
        let id = found[0].action.sheet.clone().unwrap();
        assert_eq!((found[0].action.resolve.as_deref(), found[0].thumbnail.as_deref()), (None, Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg")));

        // The sheet reads only the start of the feed, with less time than a refresh.
        let first = sheet(&id);
        let read = tv.requests().last().cloned().unwrap();
        assert_eq!((read.url.as_str(), read.headers.get("Range").map(String::as_str), read.timeout_ms), (RADIOLAB, Some("bytes=0-262143"), SHEET_TIMEOUT_MS));
        assert_eq!((first.title.as_str(), first.subtitle.as_deref()), ("Radiolab", Some("WNYC Studios")));
        assert_eq!(first.rows[0].title, "Follow");
        let titles: Vec<&str> = first.rows[2..].iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["Bonus \u{2019} newest", "The Other Latif & Co", "Older one"], "no trailer");
        assert_eq!(first.rows[3].subtitle.as_deref(), Some("2 hours 25 minutes"));
        // Read again every few seconds while it is open, it asks the feed nothing more.
        let asked = tv.requests().len();
        assert_eq!(sheet(&id), first);
        assert_eq!(tv.requests().len(), asked);
        assert_eq!(press(&first.rows[3]).unwrap().play.as_deref(), Some("https://cdn.example/ep2.mp3"));

        // Following does the work itself, so the TV refreshes at once, and the row turns round.
        let followed = press(row(&first, "follow")).unwrap();
        assert!(followed.did_the_work() && followed.say.is_none());
        assert_eq!(row(&sheet(&id), "follow").title, "Stop following");

        // The refresh reads it as it would a pasted feed, under Apple's cover, with a way back to the sheet.
        let items = refresh_at(NOW).unwrap();
        let tile = items.iter().find(|i| i.row.as_deref() == Some("shows")).unwrap();
        assert_eq!((tile.title.as_str(), tile.thumbnail.as_deref(), tile.more.as_deref()), ("Radiolab", Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"), Some(id.as_str())));
        assert_eq!(tile.action.play.as_deref(), Some("https://cdn.example/ep3.m4a?a=1&b=2&c=3"), "the tile still plays the latest");
        assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("new")).count(), 3);
        assert!(items.iter().all(|i| i.more.as_deref() == Some(id.as_str())));

        // From the tile the sheet is drawn from what the refresh kept, with nothing to fetch.
        let asked = tv.requests().len();
        let from_tile = sheet(&id);
        assert_eq!(tv.requests().len(), asked);
        let stop = row(&from_tile, "follow");
        assert_eq!(stop.title, "Stop following");
        assert!(press(stop).unwrap().did_the_work());

        // Let go, the show leaves the home and its sheet stays drawn, ready to follow again.
        assert_eq!(refresh_at(NOW + 60_000).unwrap(), Vec::new());
        assert!(refresh_at(NOW + 120_000).unwrap_err().starts_with("No podcasts yet."));
        let after = sheet(&id);
        assert_eq!((after.title.as_str(), after.rows[0].title.as_str(), after.rows.len()), ("Radiolab", "Follow", 5));
        assert_eq!(tv.requests().len(), asked, "the sheet kept the episodes it showed");
    }

    #[test]
    fn a_sheet_whose_feed_fails_still_follows_and_tries_again_a_minute_later() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).answer(SEARCH, FOUND_RADIO).fail("GET", RADIOLAB, "timed out").answer(RADIOLAB, FEED);
        let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
        let failed = sheet(&id);
        assert_eq!(failed.title, "Radiolab", "the name comes from the search");
        assert_eq!(failed.rows.len(), 2);
        assert_eq!(failed.rows[1].subtitle.as_deref(), Some("Its episodes can't be shown, but it can be followed all the same."));
        assert!(tv.logs().iter().any(|l| l.starts_with("warn: The feed at feeds.example/radiolab didn't answer.")));
        // Read again within the minute, it does not wait on the feed again.
        let asked = tv.requests().len();
        assert_eq!(sheet(&id), failed);
        assert_eq!(tv.requests().len(), asked);
        tv.at(NOW + PEEK_RETRY_MS);
        assert_eq!(sheet(&id).rows.len(), 5);
        assert_eq!(tv.requests().len(), asked + 1);
        // Following needs no feed.
        tv.at(NOW);
        let ok = press(&failed.rows[0]).unwrap();
        assert!(ok.did_the_work());
        let kept: Vec<Followed> = serde_json::from_slice(&tv.kept(FOLLOWED_KEY).unwrap()).unwrap();
        assert_eq!(kept, [Followed { feed: RADIOLAB.into(), name: "Radiolab".into(), art: Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg".into()) }]);
    }

    #[test]
    fn a_show_in_the_settings_under_another_spelling_is_one_show() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        let typed = "http://Feeds.Example/radiolab/";
        tv.at(NOW).set("feeds", typed).answer(SEARCH, FOUND_RADIO).answer(typed, FEED);
        let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
        // Only in the settings, the TV cannot follow it or let it go, and says where it is.
        let listed = sheet(&id);
        assert_eq!((listed.rows[0].title.as_str(), listed.rows[0].kind, listed.rows[0].resolve.as_deref()), ("Added in the plugin's settings", sdk::SheetRowKind::Text, None));
        assert!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).unwrap().did_the_work());
        assert_eq!(tv.kept(FOLLOWED_KEY), None);

        // Followed on the TV under Apple's spelling as well, it is one show, read once, and
        // its sheet lets the TV's following go and says it is in the settings too.
        tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#));
        let items = refresh_at(NOW).unwrap();
        let tiles: Vec<&Item> = items.iter().filter(|i| i.row.as_deref() == Some("shows")).collect();
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].id, format!("show:{}", fnv(typed)), "ids follow the address as it was typed");
        assert_eq!(tv.requests().iter().filter(|r| r.url == typed).count(), 1);
        let both = sheet(&id);
        assert_eq!((both.rows[0].title.as_str(), both.rows[1].title.as_str(), both.rows[1].kind), ("Stop following", "Also added in the plugin's settings", sdk::SheetRowKind::Text));
        assert_eq!(sheet(tiles[0].more.as_deref().unwrap()).rows[0].title, "Stop following");
    }

    #[test]
    fn an_apple_link_not_yet_looked_up_is_known_from_search() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).set("feeds", "https://podcasts.apple.com/us/podcast/radiolab/id152249110").answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
        let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
        assert_eq!(sheet(&id).rows[0].title, "Added in the plugin's settings");
        // Neither the sheet nor a press writes what only the refresh keeps.
        assert_eq!(tv.kept(STOREFRONT_KEY), None);
        tv.answer("https://itunes.apple.com/lookup?id=152249110", FOUND_RADIO);
        refresh_at(NOW).unwrap();
        assert_eq!(tv.kept(STOREFRONT_KEY).as_deref(), Some(b"us".as_slice()));
    }

    #[test]
    fn a_feed_that_is_gone_is_not_offered_to_follow_but_a_slow_one_is() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        // The feed answers 404, then with a page that is no feed, then not at all.
        tv.at(NOW).answer(SEARCH, FOUND_RADIO).answer_with("GET", RADIOLAB, HttpResponse { status: 404, ..Default::default() }).answer(RADIOLAB, "<html><body>Moved</body></html>").fail("GET", RADIOLAB, "timed out");
        let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
        let gone = sheet(&id);
        assert_eq!(gone.rows.len(), 1);
        assert_eq!((gone.rows[0].title.as_str(), gone.rows[0].subtitle.as_deref(), gone.rows[0].kind), ("Can't be followed", Some("There is no podcast feed at its address."), sdk::SheetRowKind::Text));
        assert_eq!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).unwrap_err(), "There is no podcast feed at this podcast's address, so it can't be followed.");
        assert_eq!(tv.kept(FOLLOWED_KEY), None);
        // A page that is no feed is the same.
        tv.at(NOW + PEEK_RETRY_MS);
        assert_eq!(sheet(&id).rows[0].kind, sdk::SheetRowKind::Text);
        // One that is only slow can still be followed.
        tv.at(NOW + 2 * PEEK_RETRY_MS);
        assert_eq!(sheet(&id).rows[0].title, "Follow");
    }

    #[test]
    fn a_followed_show_whose_feed_dies_keeps_a_tile_to_be_let_go_from() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED).answer_with("GET", RADIOLAB, HttpResponse { status: 404, ..Default::default() });
        let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
        press(&sheet(&id).rows[0]).unwrap();
        // Gone by the refresh that follows, the show alone does not fail it: its tile opens its sheet.
        let items = refresh_at(NOW).unwrap();
        assert_eq!(items.len(), 1);
        let tile = &items[0];
        assert_eq!((tile.title.as_str(), tile.subtitle.as_deref(), tile.action.sheet.as_deref(), tile.more.as_deref()), ("Radiolab", Some("No episodes to show"), Some(id.as_str()), Some(id.as_str())));
        assert!(tv.logs().contains(&"warn: There is no podcast feed at feeds.example/radiolab any more. Stop following it from its tile on the home.".to_string()), "{:?}", tv.logs());
        tv.at(NOW + PEEK_KEPT_MS);
        let dead = sheet(&id);
        assert_eq!((dead.rows[0].title.as_str(), dead.rows[1].subtitle.as_deref()), ("Stop following", Some("There is no podcast feed at its address any more.")));
        assert!(press(&dead.rows[0]).unwrap().did_the_work());
        assert_eq!(refresh_at(NOW).unwrap(), Vec::new());
        // Let go, it is still known to be gone and is not offered to follow again.
        let after = sheet(&id);
        assert_eq!(after.rows[0].kind, sdk::SheetRowKind::Text);
        assert!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).is_err());

        // Beside a show that is fine, a followed one that does not answer is said with its way out.
        let tv2 = {
            drop(tv);
            sdk::testing::Host::of::<Podcasts>()
        };
        tv2.at(NOW).set("feeds", "https://feeds.example/fine").answer("https://feeds.example/fine", &feed_with("Fine", 2)).fail("GET", RADIOLAB, "timed out");
        tv2.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#));
        let items = refresh_at(NOW).unwrap();
        assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("shows")).count(), 2);
        assert!(tv2.logs().iter().any(|l| l.ends_with("didn't answer. Check the TV's connection, or stop following the podcast from its tile on the home.")), "{:?}", tv2.logs());
        let slow = sheet(&id);
        assert_eq!((slow.rows[1].title.as_str(), slow.rows[1].subtitle.as_deref()), ("The feed didn't answer", Some("Its episodes can't be shown. Try again later.")));
    }

    #[test]
    fn a_refresh_fails_only_when_no_show_from_either_place_has_episodes() {
        const DEAD: &str = "https://feeds.example/dead";
        const SETTINGS_SAY: &str = "There is no feed at feeds.example/dead any more. Check the link in the plugin's settings.";
        let tv_says = |url: &str| format!("warn: There is no podcast feed at {} any more. Stop following it from its tile on the home.", sdk::address(url));
        let gone = HttpResponse { status: 404, ..Default::default() };
        let tiles = |items: &[Item]| items.iter().filter(|i| i.row.as_deref() == Some("shows")).map(|i| (i.title.clone(), i.subtitle.clone().unwrap_or_default())).collect::<Vec<_>>();
        let follow = |tv: &sdk::testing::Host, url: &str, name: &str| {
            tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{url}","name":"{name}"}}]"#));
        };

        // The settings' feed is dead and a followed show is fine: the home goes on, the log says why.
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).set("feeds", DEAD).answer_with("GET", DEAD, gone.clone()).answer(RADIOLAB, FEED);
        assert_eq!(refresh_at(NOW).unwrap_err(), SETTINGS_SAY, "alone it fails the refresh");
        follow(&tv, RADIOLAB, "Radiolab");
        let items = refresh_at(NOW + DAY_MS).unwrap();
        assert_eq!(tiles(&items), [("Radiolab".to_string(), "Latest: Bonus \u{2019} newest".to_string())]);
        assert!(tv.logs().contains(&format!("warn: {SETTINGS_SAY}")));
        drop(tv);

        // The settings' feed is fine and a followed show is dead: its tile stays, its log line points to it.
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).set("feeds", RADIOLAB).answer(RADIOLAB, FEED).answer_with("GET", DEAD, gone.clone());
        follow(&tv, DEAD, "Dead");
        let items = refresh_at(NOW).unwrap();
        assert_eq!(tiles(&items).len(), 2);
        assert!(tiles(&items).contains(&("Dead".to_string(), "No episodes to show".to_string())));
        assert!(tv.logs().contains(&tv_says(DEAD)));
        drop(tv);

        // Both dead: the settings' own sentence, as ever.
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).set("feeds", DEAD).answer_with("GET", DEAD, gone.clone()).answer_with("GET", RADIOLAB, gone.clone());
        follow(&tv, RADIOLAB, "Radiolab");
        assert_eq!(refresh_at(NOW).unwrap_err(), SETTINGS_SAY);
        drop(tv);

        // Nothing in the settings and every followed show dead: no failure, and a tile to let each go.
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).answer_with("GET", DEAD, gone);
        follow(&tv, DEAD, "Dead");
        let items = refresh_at(NOW).unwrap();
        assert_eq!(tiles(&items), [("Dead".to_string(), "No episodes to show".to_string())]);
        assert!(tv.logs().contains(&tv_says(DEAD)));
    }

    #[test]
    fn a_show_let_go_because_its_feed_died_is_not_offered_again() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).answer(RADIOLAB, FEED).answer_with("GET", RADIOLAB, HttpResponse { status: 404, ..Default::default() });
        tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#));
        refresh_at(NOW).unwrap();
        // Dead at the next refresh, it keeps its old episodes, and its sheet reads no feed.
        let items = refresh_at(NOW + DAY_MS).unwrap();
        let tile = items.iter().find(|i| i.row.as_deref() == Some("shows")).unwrap();
        let open = sheet(tile.more.as_deref().unwrap());
        let asked = tv.requests().len();
        assert_eq!((open.rows[0].title.as_str(), open.rows[1].title.as_str()), ("Stop following", "No podcast feed"));
        assert!(press(&open.rows[0]).unwrap().did_the_work());
        assert_eq!(refresh_at(NOW + DAY_MS).unwrap(), Vec::new());
        let after = sheet(tile.more.as_deref().unwrap());
        assert_eq!(after.rows[0].title, "Can't be followed");
        assert!(<Podcasts as sdk::Plugin>::resolve(&format!("follow:{}", fnv(RADIOLAB))).is_err());
        assert_eq!(tv.requests().len(), asked, "the refresh's note was enough");
    }

    #[test]
    fn a_show_followed_but_not_yet_read_says_its_episodes_are_coming() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        let listed: Vec<String> = (0..FEEDS_PER_REFRESH).map(|i| format!("https://feeds.example/{i}")).collect();
        tv.at(NOW).set("feeds", &listed.join(" "));
        for url in &listed {
            tv.answer(url, &feed_with("Listed", 1));
        }
        tv.keep(FOLLOWED_KEY, format!(r#"[{{"feed":"{RADIOLAB}","name":"Radiolab"}}]"#)).fail("GET", RADIOLAB, "timed out");
        // The forty pasted feeds use the refresh's reads; the new show waits for the next.
        let first = refresh_at(NOW).unwrap();
        let waiting = first.iter().find(|i| i.title == "Radiolab").unwrap();
        assert_eq!(waiting.subtitle.as_deref(), Some("Episodes on their way"));
        assert!(tv.requests().iter().all(|r| r.url != RADIOLAB));
        // Read and found wanting, it says so.
        let second = refresh_at(NOW + 1_800_000).unwrap();
        assert_eq!(second.iter().find(|i| i.title == "Radiolab").unwrap().subtitle.as_deref(), Some("No episodes to show"));
    }

    #[test]
    fn following_past_what_a_refresh_reads_says_so() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        let listed: Vec<String> = (0..FEEDS_PER_REFRESH - 1).map(|i| format!("https://feeds.example/{i}")).collect();
        tv.at(NOW).set("feeds", &listed.join("\n")).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
        tv.answer("https://itunes.apple.com/search?media=podcast&entity=podcast&limit=12&term=other", r#"{"results":[{"collectionId":9,"collectionName":"Other","feedUrl":"https://feeds.example/other"}]}"#).answer("https://feeds.example/other", &feed_with("Other", 2));
        let id = <Podcasts as sdk::Plugin>::search("radio", 12).unwrap()[0].action.sheet.clone().unwrap();
        assert!(press(&sheet(&id).rows[0]).is_ok(), "the fortieth fits");
        let other = <Podcasts as sdk::Plugin>::search("other", 12).unwrap()[0].action.sheet.clone().unwrap();
        let refused = press(&sheet(&other).rows[0]).unwrap_err();
        assert_eq!(refused, "You follow 40 podcasts, and Lounge reads 40 at most. Stop following one, then try again.");
        assert_eq!(sheet(&other).rows[0].title, "Follow");
        // When the settings alone hold that many, it is there that one must go.
        tv.keep(FOLLOWED_KEY, "[]").set("feeds", &(0..FEEDS_PER_REFRESH).map(|i| format!("https://feeds.example/{i}")).collect::<Vec<_>>().join(" "));
        assert_eq!(press(&sheet(&other).rows[0]).unwrap_err(), "The plugin's settings list 40 podcasts, and Lounge reads 40 at most. Remove one there to follow this one.");
    }

    #[test]
    fn a_pasted_feed_takes_the_cover_search_found_and_keeps_it() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).set("feeds", RADIOLAB).answer(SEARCH, FOUND_RADIO).answer(RADIOLAB, FEED);
        let cover = |items: Vec<Item>| items.into_iter().find(|i| i.row.as_deref() == Some("shows")).and_then(|i| i.thumbnail);
        assert_eq!(cover(refresh_at(NOW).unwrap()).as_deref(), Some("https://img.example/radiolab.jpg"));
        <Podcasts as sdk::Plugin>::search("radio", 12).unwrap();
        // Unchanged since, the feed is not read again, and the cover changes all the same.
        tv.answer_with("GET", RADIOLAB, HttpResponse { status: 304, ..Default::default() });
        assert_eq!(cover(refresh_at(NOW + DAY_MS).unwrap()).as_deref(), Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"));
        // Kept with the show, it outlasts what search found.
        tv.keep(FOUND_KEY, "[]").answer(RADIOLAB, FEED);
        assert_eq!(cover(refresh_at(NOW + 2 * DAY_MS).unwrap()).as_deref(), Some("https://is1-ssl.mzstatic.com/radiolab/600x600bb.jpg"));
        assert_eq!(tv.requests().iter().filter(|r| r.url.starts_with(ITUNES)).count(), 1, "only the search asked Apple");
    }

    #[test]
    fn opml_pasted_among_links_leaves_the_links_in_place() {
        let opml = r#"<?xml version="1.0"?><opml version="2.0"><body><outline type="rss" text="Syntax" xmlUrl="https://feed.syntax.fm/rss"/></body></opml>"#;
        let feed = |u: &str| Source::Feed(u.into());
        assert_eq!(parse_sources(&format!("https://feeds.example/before\n{opml}\nhttps://feeds.example/after, https://feeds.example/also")).unwrap(), [feed("https://feeds.example/before"), feed("https://feed.syntax.fm/rss"), feed("https://feeds.example/after"), feed("https://feeds.example/also")]);
        // A line of words that came with the file is passed over whole, its own link too.
        let exported = format!("\u{feff}Exported from https://pocketcasts.com, 1 November 2026\n{opml}\nfeeds.example/mine podcasts.apple.com/us/podcast/x/id152249110\nthat was all");
        assert_eq!(parse_sources(&exported).unwrap(), [feed("https://feed.syntax.fm/rss"), feed("https://feeds.example/mine"), Source::Apple("152249110".into())]);
        // What looks like a link is read as it would be without the OPML, mistakes included.
        assert_eq!(parse_sources(&format!("{opml}\nhttps//feeds.example/x")).unwrap()[1..], parse_sources("https//feeds.example/x").unwrap());
        assert!(parse_sources(&format!("{opml}\nftp://x.example/feed")).unwrap_err().contains("not a link Lounge can fetch"));
        assert!(parse_sources("radiolab").unwrap_err().contains("not a feed link"));
    }

    #[test]
    fn the_start_of_a_feed_cut_inside_a_character_weighs_what_it_holds() {
        let text = "<rss><channel><title>Новости</title>".repeat(1_000);
        let bytes = text.as_bytes();
        // A range ending one byte into a two-byte letter is not UTF-8, so it comes as base64.
        let cut = bytes.len() - "</title>".len() - 1;
        let body = |b: &[u8]| HttpResponse { status: 206, body_base64: HttpRequest::get("").with_bytes(b).body_base64, ..Default::default() };
        let (read, weight) = feed_text(body(&bytes[..cut]));
        assert_eq!(read, text[..cut - 1]);
        assert_eq!(weight, (cut - 1) * UTF8_FROM_BYTES);
        // Latin-1 is still read as Latin-1, at its weight.
        let (latin, weight) = feed_text(body(b"<rss><title>Caf\xe9</title>"));
        assert_eq!((latin.as_str(), weight), ("<rss><title>Caf\u{e9}</title>", 24 * 6));
    }

    #[test]
    fn a_country_search_cannot_use_is_said_on_the_plugins_page() {
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).set("feeds", RADIOLAB).set("country", "Australia").answer(RADIOLAB, FEED);
        refresh_at(NOW).unwrap();
        assert!(tv.logs().iter().any(|l| l.starts_with("warn: the country for search, \"Australia\", is not a two-letter code")), "{:?}", tv.logs());
        tv.set("country", " AU ");
        let before = tv.logs().len();
        refresh_at(NOW).unwrap();
        assert!(tv.logs()[before..].iter().all(|l| !l.contains("country")));
        tv.answer("https://itunes.apple.com/search?media=podcast&entity=podcast&limit=12&term=radio&country=au", FOUND_RADIO);
        assert_eq!(<Podcasts as sdk::Plugin>::search("radio", 12).unwrap().len(), 1);
    }

    #[test]
    fn number_fields_carry_their_bounds() {
        let manifest = <Podcasts as sdk::Plugin>::manifest();
        let field = |key: &str| manifest.settings.iter().find(|s| s.key == key).unwrap().clone();
        let per_feed = field("per_feed");
        assert_eq!((per_feed.min, per_feed.max, per_feed.help), (Some(1.0), Some(10.0), None));
        assert_eq!((field("days").min, field("days").max), (Some(0.0), Some(3_650.0)));
        // The code holds to them too, for a Lounge that does not know them.
        let tv = sdk::testing::Host::of::<Podcasts>();
        tv.at(NOW).set("feeds", "https://feeds.example/long").set("per_feed", "50").set("days", "0").answer("https://feeds.example/long", &feed_with("Long", 20));
        assert_eq!(refresh_at(NOW).unwrap().iter().filter(|i| i.row.as_deref() == Some("new")).count(), 10);
    }

    #[test]
    fn every_text_a_sheet_shows_fits_its_field_in_every_language() {
        let long = format!("https://feeds.example/{}rss", "a-rather-long-path-segment/".repeat(10));
        let empty = "<rss><channel><title>Quiet</title></channel></rss>";
        let languages = ["en", "cs", "de", "es", "fil", "fr", "hu", "id", "it", "nl", "pl", "pt-BR", "pt-PT", "ro", "tr"];
        let shipped = [<Podcasts as sdk::Plugin>::locales()];
        for listed in [false, true] {
            for followed in [false, true] {
                for answer in ["fine", "slow", "gone", "empty"] {
                    let tv = sdk::testing::Host::of::<Podcasts>();
                    tv.at(NOW).keep(FOUND_KEY, serde_json::to_vec(&[Found { feed: long.clone(), name: "N".repeat(120), artist: "A".repeat(300), art: None, id: 1 }]).unwrap());
                    if listed {
                        tv.set("feeds", &long);
                    }
                    if followed {
                        tv.keep(FOLLOWED_KEY, serde_json::to_vec(&[Followed { feed: long.clone(), name: "N".repeat(120), art: None }]).unwrap());
                    }
                    match answer {
                        "fine" => {
                            tv.answer(&long, FEED);
                        }
                        "slow" => {
                            tv.fail("GET", &long, "timed out");
                        }
                        "gone" => {
                            tv.answer_with("GET", &long, HttpResponse { status: 404, ..Default::default() });
                        }
                        _ => {
                            tv.answer(&long, empty);
                        }
                    }
                    for lang in languages {
                        let shown = sdk::words::in_language(lang, &shipped, || sheet(&show_sheet_id(&long)));
                        let case = format!("{lang}, listed {listed}, followed {followed}, {answer}");
                        let fits = |text: &str, most: usize| assert!(text.chars().count() <= most, "{case}: {text:?} is over {most}");
                        if lang == "de" && !listed && !followed && answer == "fine" {
                            assert_eq!(shown.rows[0].title, "Folgen", "the sheet is drawn in the language asked for");
                        }
                        fits(&shown.title, 80);
                        shown.subtitle.iter().for_each(|t| fits(t, 200));
                        shown.footnote.iter().for_each(|t| fits(t, 300));
                        for row in &shown.rows {
                            fits(&row.title, 80);
                            row.subtitle.iter().for_each(|t| fits(t, 200));
                            row.value.iter().for_each(|t| fits(t, 24));
                        }
                        // What a press on the sheet answers is shown whole up to 400 characters.
                        if let Some(follow) = shown.rows.iter().find(|r| r.resolve.as_deref().is_some_and(|a| a.starts_with("follow:"))) {
                            let pressed = sdk::words::in_language(lang, &shipped, || <Podcasts as sdk::Plugin>::resolve(follow.resolve.as_deref().unwrap()));
                            if let Err(e) = pressed {
                                fits(&e, 400);
                            }
                            tv.keep(FOLLOWED_KEY, if followed { serde_json::to_vec(&[Followed { feed: long.clone(), name: String::new(), art: None }]).unwrap() } else { b"[]".to_vec() });
                        }
                    }
                    let refused = |lang: &str| sdk::words::in_language(lang, &shipped, cannot_follow);
                    languages.iter().for_each(|lang| assert!(refused(lang).chars().count() <= 400));
                }
            }
        }
    }

    #[test]
    fn errors_say_what_to_check() {
        assert_eq!(<Podcasts as sdk::Plugin>::resolve("latest:https://feeds.example/x").err().as_deref(), Some("The feed at feeds.example/x didn't answer. Check the link in the plugin's settings and the TV's connection."));
        assert_eq!(<Podcasts as sdk::Plugin>::resolve("other").err().as_deref(), Some(OUT_OF_DATE));
        assert_eq!(<Podcasts as sdk::Plugin>::search("  ", 12).unwrap().len(), 0);
        assert!(<Podcasts as sdk::Plugin>::manifest().settings.iter().all(|s| !s.required));
        assert_eq!(zone_offset("PDT"), Some(-420));
        assert_eq!(zone_offset("+0530"), Some(330));
        assert_eq!(zone_offset("-03"), Some(-180));
        assert_eq!(zone_offset("nope"), None);
    }
}
