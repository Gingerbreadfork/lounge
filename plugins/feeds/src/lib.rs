//! News feeds: the latest headlines from the feeds the person names, as a row of picture tiles,
//! each of which opens the feed's own summary of the article. Any RSS, Atom or JSON feed works,
//! and a site's own address does where the site names its feed. A message names a feed by its
//! host alone, since an address can carry a key of the person's.
mod feed;
mod text;

use feed::{Article, Read};
use lounge_plugin_sdk::{self as sdk, host, t, tn, Action, HttpRequest, Item, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingOption, SettingSpec, Sheet, SheetRow};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub struct Feeds;

const ROW: &str = "headlines";
/// The most feeds read, which leaves each a row of its own among the rows a refresh may make.
const MOST_FEEDS: usize = 12;
/// The most headlines in the one row, and how many of them one feed may take.
const MOST_TILES: usize = 40;
const MOST_FROM_ONE: usize = 10;
/// The most headlines in a feed's own row.
const MOST_IN_A_ROW: usize = 20;
/// Once this much has been read in one refresh, the feeds still to come are left for the next.
const MOST_BYTES: usize = 24 << 20;
/// As much of a feed as is asked for when the whole is more than a plugin may read. A feed
/// lists its newest first, so its start holds what is wanted.
const START_BYTES: usize = 1 << 20;
/// Where a site that names no feed in its page most often keeps one.
const USUAL_PLACES: [&str; 4] = ["/feed", "/rss", "/feed.xml", "/atom.xml"];
/// An article's address longer than this is left out, so its sheet has no row to open it.
const MOST_LINK_BYTES: usize = 2_000;
const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;
/// Where the row as last shown is kept, for the sheet a tile opens.
const SHOWN_KEY: &str = "shown";
/// Where the keys of the feeds kept are listed, so one whose address has gone can be dropped.
const KEPT_KEYS: &str = "kept";
/// Where the number of each feed's own row is kept, by the feed's key.
const NUMBERS_KEY: &str = "numbers";
/// Where the keys of the feeds whose servers did not answer at the last refresh are listed.
const SILENT_KEY: &str = "silent";
/// The most bytes one feed's articles may take when kept, which is under what one key may hold.
const MOST_KEPT_BYTES: usize = 200 << 10;

impl sdk::Plugin for Feeds {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.feeds".into(),
            name: t!("News feeds"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("The latest headlines from the RSS, Atom and JSON feeds you name, each with its picture and a summary to read."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content],
            // A feed's pictures, and the feed a site names, can be on any host.
            fetch_hosts: vec!["$feeds".into(), "*".into()],
            refresh_minutes: 15,
            rows: vec![RowSpec { id: ROW.into(), title: t!("Headlines from your feeds"), style: RowStyle::Landscape }],
            settings: vec![
                SettingSpec {
                    key: "feeds".into(),
                    label: t!("Feed addresses"),
                    kind: SettingKind::List,
                    required: true,
                    help: Some(t!("The addresses of RSS, Atom or JSON feeds, with a space between them. A site's own address works too where the site names its feed.")),
                    ..Default::default()
                },
                SettingSpec {
                    key: "rows".into(),
                    label: t!("Rows"),
                    kind: SettingKind::Choice,
                    // Translators: each option is at most 32 characters.
                    options: vec![SettingOption::new("one", t!("One row of headlines")), SettingOption::new("each", t!("A row for each feed"))],
                    default: Some("one".into()),
                    ..Default::default()
                },
                SettingSpec {
                    key: "browser".into(),
                    label: t!("Open articles in a browser"),
                    kind: SettingKind::Toggle,
                    help: Some(t!("For a TV with a web browser installed. Each article then has a row that opens its page.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let Some(setting) = host::setting("feeds").filter(|feeds| !feeds.trim().is_empty()) else {
            // With the addresses gone, nothing their feeds held is kept.
            forget_others(&[]);
            host::kv_delete(SHOWN_KEY);
            host::kv_delete(SILENT_KEY);
            // Translators: names the setting inside "Add the {label} in the plugin's settings."
            return Err(sdk::not_set(&t!("feed address")));
        };
        let mut links = links(&setting)?;
        let more = links.len() > MOST_FEEDS;
        links.truncate(MOST_FEEDS);
        let each = host::setting("rows").is_some_and(|rows| rows.trim() == "each");
        let mut sources: Vec<Kept> = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        let mut bytes = 0;
        let rows = row_numbers(&links);
        // A server that does not answer uses up the time the refresh has for all of them, so the
        // feeds that had one last time are asked after the others.
        let silent: Vec<String> = host::kv_get(SILENT_KEY).and_then(|keys| serde_json::from_slice(&keys).ok()).unwrap_or_default();
        let keys: Vec<String> = links.iter().map(|link| kept_key(link)).collect();
        let mut order: Vec<usize> = (0..links.len()).collect();
        order.sort_by_key(|&at| silent.contains(&keys[at]));
        let mut still_silent: Vec<&String> = Vec::new();
        let mut read: Vec<Option<Result<Kept, String>>> = links.iter().map(|_| None).collect();
        for at in order {
            let host = sdk::host_of(&links[at]).unwrap_or_default();
            if bytes > MOST_BYTES {
                sdk::warn!("the feed at {host} was left for the next refresh, since those before it were as much as one reads");
                continue;
            }
            let mut server = Server::Answered;
            read[at] = Some(latest(&links[at], &host, ctx.now_ms, &mut bytes, &mut server));
            // One there was no time left to ask stays where it was in the order.
            if server == Server::Silent || (server == Server::NotAsked && silent.contains(&keys[at])) {
                still_silent.push(&keys[at]);
            }
        }
        if still_silent.iter().map(|key| key.as_str()).ne(silent.iter().map(String::as_str)) {
            host::kv_set(SILENT_KEY, &serde_json::to_vec(&still_silent).unwrap_or_default());
        }
        // The rows and what is said keep the order the feeds are named in.
        for (result, row) in read.into_iter().zip(rows) {
            match result {
                Some(Ok(kept)) => sources.push(Kept { row: format!("feed:{row}"), ..kept }),
                Some(Err(why)) => {
                    sdk::warn!("{why}");
                    failed.push(why);
                }
                None => {}
            }
        }
        forget_others(&links);
        if let (true, Some(why)) = (sources.is_empty(), failed.first()) {
            return Err(why.clone());
        }
        sdk::note_failures(failed.iter().map(String::as_str));
        // Translators: {most} is always 12.
        let too_many = more.then(|| t!("Only the first {most} feed addresses are read. The rest are left out.", most = MOST_FEEDS));
        sdk::note(too_many.as_deref());
        let (shown, json) = fitting(if each { by_feed(&sources) } else { together(&sources) });
        sdk::info!("{} headlines from {} of {} feeds", shown.len(), sources.len(), links.len());
        host::kv_set(SHOWN_KEY, &json);
        Ok(tiles(&shown, &sources, each, ctx.now_ms))
    }

    /// The sheet a tile opens: where the article is from, and the feed's own summary of it.
    fn sheet(id: &str) -> Result<Sheet, String> {
        let headline = shown(id)?;
        let mut rows = vec![SheetRow::text("from", &headline.source).subtitle(headline.published_ms.map(|at| ago(host::now_ms() - at)).unwrap_or_default())];
        if headline.title.chars().count() > 80 {
            rows.push(SheetRow::text("headline", t!("Headline")).subtitle(text::cut(&headline.title, 200)));
        }
        if !headline.summary.is_empty() {
            rows.push(SheetRow::text("summary", t!("Summary")).subtitle(&headline.summary));
        }
        if headline.link.is_some() && host::setting("browser").is_some_and(|on| on.trim() == "true") {
            rows.push(SheetRow::press("open", t!("Open the article"), format!("open:{id}")));
        }
        Ok(Sheet { title: text::cut(&headline.title, 80), subtitle: None, footnote: None, rows })
    }

    /// A press on the sheet's last row opens the article's page in whatever browser the TV has.
    fn resolve(action: &str) -> Result<Action, String> {
        let id = action.strip_prefix("open:").ok_or_else(gone)?;
        let link = shown(id)?.link.ok_or_else(gone)?;
        Ok(Action::view(link))
    }
}

sdk::export_plugin!(Feeds);

fn gone() -> String {
    t!("That headline has left the feed.")
}

/// A headline as it was last shown: what its tile and its sheet say.
#[derive(Clone, Serialize, Deserialize)]
struct Headline {
    id: String,
    /// The row it is in.
    row: String,
    /// The feed it came from, by its name and by its place among those read.
    source: String,
    #[serde(skip)]
    feed: usize,
    title: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    link: Option<String>,
    #[serde(skip)]
    image: Option<String>,
    #[serde(default)]
    published_ms: Option<i64>,
    /// Its place among the others: when it was published, or first read where its feed does not say.
    #[serde(skip)]
    at_ms: i64,
}

/// The headline a tile or a sheet's row names, from the row as it was last shown.
fn shown(id: &str) -> Result<Headline, String> {
    last_shown().into_iter().find(|headline| headline.id == id).ok_or_else(gone)
}

fn last_shown() -> Vec<Headline> {
    host::kv_get(SHOWN_KEY).and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default()
}

/// The headlines with what is kept of them for their sheets. Where that is more than one key
/// may hold, every row gives up its last until it is not.
fn fitting(mut shown: Vec<Headline>) -> (Vec<Headline>, Vec<u8>) {
    let mut most = shown.len();
    loop {
        let json = serde_json::to_vec(&shown).unwrap_or_default();
        if json.len() <= MOST_KEPT_BYTES || most <= 1 {
            return (shown, json);
        }
        most -= most.div_ceil(4);
        let mut in_row: BTreeMap<String, usize> = Default::default();
        shown.retain(|headline| {
            let place = in_row.entry(headline.row.clone()).or_default();
            *place += 1;
            *place <= most
        });
    }
}

/// The addresses in the setting, each once, however many there are.
fn links(setting: &str) -> Result<Vec<String>, String> {
    let mut links: Vec<String> = Vec::new();
    // An address may hold a comma, so only one at an address's end is taken to part two.
    // None holds a full-width mark.
    for part in setting.split(|c: char| c.is_whitespace() || matches!(c, '，' | '；' | '、')).map(|part| part.trim_end_matches([',', ';'])).filter(|part| !part.is_empty()) {
        let (scheme, rest) = part.split_once("://").unwrap_or(("https", part));
        // A site named by its host alone is asked for its front page.
        let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let rest = if rest[host_end..].starts_with('/') { rest.to_string() } else { format!("{}/{}", &rest[..host_end], &rest[host_end..]) };
        let link = match scheme.to_ascii_lowercase().as_str() {
            "https" | "feed" => format!("https://{rest}"),
            "http" => format!("http://{rest}"),
            _ => return Err(t!("One of the feed addresses is not a web address. A feed's address opens with https://.")),
        };
        if !links.contains(&link) {
            links.push(link);
        }
    }
    if links.is_empty() { Err(sdk::not_set(&t!("feed address"))) } else { Ok(links) }
}

/// What one feed held when it was last read, kept so an unchanged feed is not read again and so
/// its headlines still show while its server cannot be reached.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Kept {
    /// The address the feed itself is at, which a site's own address leads to.
    address: String,
    /// What the server called that version of the feed, to ask whether it has changed.
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    modified: Option<String>,
    /// When the server last answered, with the feed or with word that it stands.
    seen_ms: i64,
    /// The feed's name, short enough to sit under a headline.
    title: String,
    /// The feed's name as it gives it, for the head of a row of its own.
    #[serde(default)]
    heading: String,
    #[serde(default)]
    image: Option<String>,
    articles: Vec<Article>,
    /// The feed is too large to read whole, so only its start is asked for.
    #[serde(default)]
    partial: bool,
    /// The id of the feed's own row.
    #[serde(skip)]
    row: String,
}

/// Why a feed did not come: its server could not be reached, or it would not give it.
enum Trouble {
    Unreachable(String),
    Refused(String),
}

/// How a feed's server did when it was asked: it answered, it did not, or the refresh had no
/// fetches or time left to ask it.
#[derive(PartialEq)]
enum Server {
    Answered,
    Silent,
    NotAsked,
}

/// What a fetch brought: the body with what the server calls this version and whether it is
/// only the feed's start, or word that the version asked about still stands.
enum Fetched {
    Body { text: String, etag: Option<String>, modified: Option<String>, partial: bool },
    Unchanged,
}

/// One feed's latest articles. The feed is fetched unless its server says the one kept still
/// stands, and the one kept also serves for a day when the server cannot be reached. `server`
/// is told how the feed's server did.
fn latest(link: &str, host: &str, now_ms: i64, bytes: &mut usize, server: &mut Server) -> Result<Kept, String> {
    let key = kept_key(link);
    let kept = host::kv_get(&key).and_then(|kept| serde_json::from_slice::<Kept>(&kept).ok()).filter(|kept| kept.seen_ms <= now_ms);
    let mut address = kept.as_ref().map_or(link, |kept| kept.address.as_str()).to_string();
    let keep = |kept: &Kept| match serde_json::to_vec(kept) {
        Ok(json) if json.len() <= MOST_KEPT_BYTES => host::kv_set(&key, &json),
        _ => host::kv_delete(&key),
    };
    let fetched = match fetch(&address, host, kept.as_ref()) {
        // The feed a site named has gone from there, so the site is asked again where it is.
        Err(Trouble::Refused(_)) if address != link => {
            address = link.to_string();
            fetch(link, host, None)
        }
        other => other,
    };
    *server = match &fetched {
        Err(Trouble::Unreachable(why)) if why == host::BUDGET_SPENT => Server::NotAsked,
        Err(Trouble::Unreachable(_)) => Server::Silent,
        _ => Server::Answered,
    };
    match (fetched, kept) {
        (Ok(Fetched::Unchanged), Some(mut kept)) => {
            // The time is written again at most once an hour, to spare the TV's storage.
            if first_seen(&mut kept.articles, None, now_ms) || now_ms - kept.seen_ms >= 60 * MINUTE_MS {
                kept.seen_ms = now_ms;
                keep(&kept);
            }
            Ok(kept)
        }
        (Ok(Fetched::Unchanged), None) => Err(sdk::online_error(host, 304)),
        (Ok(Fetched::Body { text, etag, modified, partial }), before) => {
            *bytes += text.len();
            // A site's own address leads to its feed, which is fetched in its place from then on.
            let Found { address, read, etag, modified, partial } = match feed::read(&text, &address) {
                Read::Feed(read) => Found { address, read, etag, modified, partial },
                Read::Page(named) => feed_at(&named, host, bytes).ok_or_else(|| no_feed(host))?,
                // A page that names no feed may still keep one where most sites do.
                Read::Silent => USUAL_PLACES.iter().filter_map(|place| feed::absolute(place, &address)).find_map(|guess| feed_at(&guess, host, bytes)).ok_or_else(|| no_feed(host))?,
                Read::Neither => return Err(no_feed(host)),
            };
            let title = source_name(&read.title, host);
            let heading = if read.title.is_empty() { title.clone() } else { read.title };
            let mut fresh = Kept { address, etag, modified, seen_ms: now_ms, title, heading, image: read.image, articles: read.articles, partial, row: String::new() };
            first_seen(&mut fresh.articles, before.as_ref(), now_ms);
            // A feed that says what it did before is not written again within the hour.
            let same = before.as_ref().is_some_and(|before| before.articles == fresh.articles && before.etag == fresh.etag && before.modified == fresh.modified && before.address == fresh.address && before.partial == fresh.partial && now_ms - before.seen_ms < 60 * MINUTE_MS);
            if !same {
                keep(&fresh);
            }
            Ok(fresh)
        }
        (Err(Trouble::Unreachable(why)), Some(kept)) if (0..DAY_MS).contains(&(now_ms - kept.seen_ms)) => {
            sdk::warn!("{why} Showing the feed as it was read before.");
            Ok(kept)
        }
        (Err(trouble), _) => Err(told(trouble)),
    }
}

/// Gives each article with no date the time it was first read: the one `before` kept for it, or
/// now. A date well ahead of the TV's clock is set aside until it has come: it is most often a
/// time in a zone whose name is not known, and would hold the head of the row. Says whether any
/// article was changed.
fn first_seen(articles: &mut [Article], before: Option<&Kept>, now_ms: i64) -> bool {
    // A server's clock and the TV's may differ by a few minutes.
    const AHEAD_MS: i64 = 15 * MINUTE_MS;
    let mut any = false;
    // A date set aside stands again once it has come, as it would on reading the feed afresh.
    for article in articles.iter_mut().filter(|article| article.published_ms.is_none() && article.said_ms.is_some_and(|at| at <= now_ms + AHEAD_MS)) {
        (article.published_ms, article.seen_ms) = (article.said_ms.take(), None);
        any = true;
    }
    for article in articles.iter_mut().filter(|article| article.published_ms.is_some_and(|at| at > now_ms + AHEAD_MS)) {
        article.said_ms = article.published_ms.take();
        any = true;
    }
    for article in articles.iter_mut().filter(|article| article.published_ms.is_none() && article.seen_ms.is_none()) {
        let kept = before.and_then(|before| before.articles.iter().find(|kept| kept.key == article.key)).and_then(|kept| kept.seen_ms);
        article.seen_ms = Some(kept.unwrap_or(now_ms));
        any = true;
    }
    any
}

/// A feed as it was read, with where it is, what its server calls this version and whether
/// only its start was read.
struct Found {
    address: String,
    read: feed::Feed,
    etag: Option<String>,
    modified: Option<String>,
    partial: bool,
}

/// The feed at an address, where it holds one.
fn feed_at(address: &str, host: &str, bytes: &mut usize) -> Option<Found> {
    let Ok(Fetched::Body { text, etag, modified, partial }) = fetch(address, host, None) else { return None };
    *bytes += text.len();
    match feed::read(&text, address) {
        Read::Feed(read) => Some(Found { address: address.to_string(), read, etag, modified, partial }),
        _ => None,
    }
}

fn told(trouble: Trouble) -> String {
    match trouble {
        Trouble::Unreachable(why) | Trouble::Refused(why) => why,
    }
}

fn no_feed(host: &str) -> String {
    t!("{host} gave no feed at that address. Use the address of the site's RSS or Atom feed.", host = host)
}

/// A feed's name, short enough to sit under a headline. Many feeds name themselves with a
/// motto or a section after a dash or a bar, so the part that says the site's own name is
/// kept, or the first part where none does.
fn source_name(title: &str, host: &str) -> String {
    let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let site = letters(host);
    let mut parts = vec![title];
    for mark in [" - ", " – ", " — ", " | ", " :: ", " » "] {
        parts = parts.into_iter().flat_map(|part| part.split(mark)).collect();
    }
    let parts: Vec<&str> = parts.into_iter().map(str::trim).filter(|part| !part.is_empty()).collect();
    let own = parts.iter().find(|part| {
        let name = letters(part);
        let bare = name.strip_prefix("the").unwrap_or(&name);
        bare.chars().count() >= 3 && site.contains(bare)
    });
    match own.or(parts.first()) {
        Some(name) => text::cut(name, 28),
        None => host.trim_start_matches("www.").to_string(),
    }
}

/// The key a feed is kept under.
fn kept_key(link: &str) -> String {
    format!("feed:{:016x}", hash(link))
}

/// The keys of the feeds the last refresh was given, in their order.
fn keys_before() -> Vec<String> {
    host::kv_get(KEPT_KEYS).and_then(|keys| serde_json::from_slice(&keys).ok()).unwrap_or_default()
}

/// The number of each feed's row, in the order of `links`. A feed keeps the number it is first
/// given and no other feed gets it, so what the person chose for a row stays with its feed.
fn row_numbers(links: &[String]) -> Vec<usize> {
    let kept = host::kv_get(NUMBERS_KEY).and_then(|kept| serde_json::from_slice::<BTreeMap<String, usize>>(&kept).ok());
    let mut numbers = kept.clone().unwrap_or_else(numbers_shown);
    let keys: Vec<String> = links.iter().map(|link| kept_key(link)).collect();
    let before = keys_before();
    for (place, key) in keys.iter().enumerate().filter(|(_, key)| !numbers.contains_key(*key)).collect::<Vec<_>>() {
        // An address changed where it stands is taken for the same feed at a new address.
        let changed = before.get(place).filter(|old| before.len() == keys.len() && !keys.contains(old));
        let number = changed.and_then(|old| numbers.remove(old)).unwrap_or_else(|| numbers.values().max().map_or(0, |most| most + 1));
        numbers.insert(key.clone(), number);
    }
    if kept.as_ref() != Some(&numbers) {
        host::kv_set(NUMBERS_KEY, &serde_json::to_vec(&numbers).unwrap_or_default());
    }
    keys.iter().map(|key| numbers[key]).collect()
}

/// The numbers the feeds' rows have on the home of a TV that keeps none. Version 1.0.6 and older
/// count only the feeds that could be read, so a feed's number is found by its headlines there.
fn numbers_shown() -> BTreeMap<String, usize> {
    let keys = keys_before();
    let shown: BTreeMap<String, String> = last_shown().into_iter().map(|headline| (headline.id, headline.row)).collect();
    let number = |key: &String| {
        let kept: Kept = serde_json::from_slice(&host::kv_get(key)?).ok()?;
        kept.articles.iter().find_map(|article| shown.get(&headline_id(&kept.address, article))?.strip_prefix("feed:")?.parse().ok())
    };
    let found: Vec<Option<usize>> = keys.iter().map(number).collect();
    // One that was not shown gets a number none of the rows had.
    let first = found.iter().flatten().max().map_or(0, |most| keys.len().max(most + 1));
    keys.into_iter().zip(found).enumerate().map(|(place, (key, found))| (key, found.unwrap_or(first + place))).collect()
}

/// Drops what is kept of feeds whose addresses are no longer in the setting.
fn forget_others(links: &[String]) {
    let now: Vec<String> = links.iter().map(|link| kept_key(link)).collect();
    let before = keys_before();
    if before == now {
        return;
    }
    for gone in before.iter().filter(|key| !now.contains(key)) {
        host::kv_delete(gone);
    }
    if let Ok(json) = serde_json::to_vec(&now) {
        host::kv_set(KEPT_KEYS, &json);
    }
}

/// Fetches a feed, asking only whether it has changed when `kept` says what the server called
/// it last time. A feed known to be too large to read whole is asked for by its start from the
/// first. What goes wrong is said with the host alone: the TV's own words for a failed fetch
/// name the whole address, so they are neither passed on nor logged.
fn fetch(address: &str, host: &str, kept: Option<&Kept>) -> Result<Fetched, Trouble> {
    let request = |whole: bool| {
        let mut request = HttpRequest::get(address).header("Accept", "application/rss+xml, application/atom+xml, application/feed+json, application/xml, text/xml, */*");
        if !whole {
            request = request.header("Range", &format!("bytes=0-{}", START_BYTES - 1)).header("Accept-Encoding", "identity");
        }
        if let Some(etag) = kept.and_then(|kept| kept.etag.as_deref()) {
            request = request.header("If-None-Match", etag);
        }
        if let Some(modified) = kept.and_then(|kept| kept.modified.as_deref()) {
            request = request.header("If-Modified-Since", modified);
        }
        request
    };
    let whole = !kept.is_some_and(|kept| kept.partial);
    let answer = match host::fetch(&request(whole)) {
        // A feed too large to read whole is asked for again by its start alone.
        Err(why) if whole && why == host::TOO_LARGE => host::fetch(&request(false)),
        other => other,
    };
    let mut response = answer.map_err(|why| {
        if why == host::TOO_LARGE {
            Trouble::Refused(t!("The feed at {host} is larger than a plugin may read, even by its start alone.", host = host))
        } else if why == host::BUDGET_SPENT {
            // What was read before still shows for a feed this refresh had no fetches left for.
            Trouble::Unreachable(why)
        } else if host::is_off_the_list(&why) {
            Trouble::Refused(t!("{host} passes the TV on to an address this plugin may not open. Use the address of the feed itself.", host = host))
        } else if host::is_untrusted(&why) {
            Trouble::Unreachable(sdk::untrusted(host))
        } else {
            Trouble::Unreachable(sdk::offline(host))
        }
    })?;
    if response.status == 304 && kept.is_some() {
        return Ok(Fetched::Unchanged);
    }
    if [401, 403].contains(&response.status) {
        return Err(Trouble::Refused(t!("{host} would not give its feed to the TV. Some sites give theirs only to a web browser.", host = host)));
    }
    if [400, 404, 410].contains(&response.status) {
        return Err(Trouble::Refused(t!("{host} no longer gives a feed at that address. Check the address in the plugin's settings.", host = host)));
    }
    if !response.ok() {
        // A server that is busy or asks to be left alone a while may answer again soon.
        let trouble = if response.status >= 500 || [408, 429].contains(&response.status) { Trouble::Unreachable } else { Trouble::Refused };
        return Err(trouble(sdk::online_error(host, response.status)));
    }
    let said = |name: &str| response.header(name).map(|value| value.trim().to_string()).filter(|value| !value.is_empty() && value.len() <= 200);
    // A server names the whole feed's version when it sends only its start.
    let (etag, modified, partial) = (said("etag"), said("last-modified"), response.status == 206);
    let named = said("content-type").map(|kind| kind.to_ascii_lowercase());
    response.headers.clear();
    Ok(Fetched::Body { text: feed_text(response, named.as_deref()), etag, modified, partial })
}

/// The most of a feed in an older encoding that is read, since it costs more than UTF-8 does
/// and a feed lists its newest first.
const MOST_OTHER_BYTES: usize = 2 << 20;
/// What the upper half of each older encoding stands for, byte by byte.
const WINDOWS_1252: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}Ž\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}žŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const WINDOWS_1250: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const LATIN_2: &str = "\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";

/// A feed's text from the answer. Text that is not UTF-8 is read in the encoding the feed names,
/// or its server, or as Windows-1252 where neither does. UTF-8 cut off inside its last
/// character is read without it.
fn feed_text(response: sdk::HttpResponse, named: Option<&str>) -> String {
    if response.body_base64.is_none() {
        return response.body;
    }
    let mut bytes = sdk::body_bytes(response);
    match std::str::from_utf8(&bytes) {
        Ok(_) => {}
        Err(cut) if cut.error_len().is_none() => bytes.truncate(cut.valid_up_to()),
        Err(_) => {
            bytes.truncate(MOST_OTHER_BYTES);
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
            let declared = head.split_once("encoding=").map(|(_, value)| value.trim_start_matches(['"', '\'']).split(['"', '\'', ' ', '?']).next().unwrap_or("").to_string());
            let encoding = declared.as_deref().or(named).unwrap_or("");
            let upper = match encoding {
                e if e.contains("utf-8") || e.contains("utf8") => None,
                e if e.contains("8859-2") => Some(LATIN_2),
                e if e.contains("1250") => Some(WINDOWS_1250),
                _ => Some(WINDOWS_1252),
            };
            if let Some(upper) = upper {
                let upper: Vec<char> = upper.chars().collect();
                return bytes.iter().map(|&byte| if byte < 0x80 { byte as char } else { upper[usize::from(byte) - 0x80] }).collect();
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// One row for all the feeds: the newest first, no feed taking more than its share.
fn together(sources: &[Kept]) -> Vec<Headline> {
    let mut all: Vec<Headline> = sources.iter().enumerate().flat_map(|(feed, source)| headlines(source, feed, ROW).into_iter().take(MOST_FROM_ONE)).collect();
    all.sort_by_key(|headline| std::cmp::Reverse(headline.at_ms));
    once(&mut all);
    all.truncate(MOST_TILES);
    all
}

/// A row for each feed, in the order the feeds are named, each with its own newest first.
fn by_feed(sources: &[Kept]) -> Vec<Headline> {
    let mut all: Vec<Headline> = sources.iter().enumerate().flat_map(|(feed, source)| headlines(source, feed, &source.row).into_iter().take(MOST_IN_A_ROW)).collect();
    once(&mut all);
    all
}

/// Leaves an article that two feeds carry, or that one lists twice, shown once.
fn once(all: &mut Vec<Headline>) {
    let mut seen = std::collections::BTreeSet::new();
    all.retain(|headline| {
        let same = headline.link.as_ref().map(|link| format!("{link}\n{}", headline.title));
        seen.insert(headline.id.clone()) && same.is_none_or(|same| seen.insert(same))
    });
}

/// A feed's articles as headlines, the newest first where the feed dates them.
fn headlines(source: &Kept, feed: usize, row: &str) -> Vec<Headline> {
    let mut articles = source.articles.clone();
    if articles.iter().all(|article| article.published_ms.is_some()) {
        articles.sort_by_key(|article| std::cmp::Reverse(article.published_ms));
    }
    let headline = |article: Article| Headline {
        id: headline_id(&source.address, &article),
        row: row.to_string(),
        source: source.title.clone(),
        feed,
        title: article.title,
        summary: text::cut(&article.summary, 200),
        link: article.link.filter(|link| link.len() <= MOST_LINK_BYTES),
        image: article.image,
        published_ms: article.published_ms,
        at_ms: article.published_ms.or(article.seen_ms).unwrap_or(0),
    };
    articles.into_iter().map(headline).collect()
}

/// Two feeds may tell their articles apart by the same words, so the feed is part of the id.
fn headline_id(feed: &str, article: &Article) -> String {
    format!("a:{:016x}", hash(&format!("{feed}\n{}", article.key)))
}

/// The rows and their tiles. A tile shows the article's picture, or the feed's own mark where
/// it has none, and opens a sheet with the summary.
fn tiles(shown: &[Headline], sources: &[Kept], each: bool, now_ms: i64) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    if each {
        // Each feed's row is named for the feed, in the feed's own words.
        let named = |source: &Kept| if source.heading.is_empty() { source.title.clone() } else { source.heading.clone() };
        items.extend(sources.iter().map(|source| Item::new_row(source.row.clone(), named(source)).styled(RowStyle::Landscape)));
    }
    let count = shown.len();
    items.extend(shown.iter().enumerate().map(|(i, headline)| {
        let age = headline.published_ms.map(|at| ago(now_ms - at));
        let subtitle = match (each, age) {
            (true, age) => age,
            // Translators: under a headline: the feed it is from and how long ago, as in "ABC News, 2 hours ago".
            (false, Some(age)) => Some(t!("{source}, {age}", source = headline.source, age = age)),
            (false, None) => Some(headline.source.clone()),
        };
        let mark = sources.get(headline.feed).and_then(|source| source.image.clone());
        Item {
            id: headline.id.clone(),
            title: headline.title.clone(),
            subtitle,
            thumbnail: headline.image.clone(),
            logo: if headline.image.is_none() { mark } else { None },
            row: Some(headline.row.clone()),
            added_ms: headline.published_ms,
            weight: (count - i) as i32,
            wrap_title: true,
            action: Action::sheet(&headline.id),
            ..Default::default()
        }
    }));
    items
}

/// How long ago, in words: "just now", "5 minutes ago", "2 hours ago", "3 days ago".
fn ago(ms: i64) -> String {
    let minutes = ms / MINUTE_MS;
    match minutes {
        ..1 => t!("just now"),
        1..60 => tn!(minutes, "{n} minute ago", "{n} minutes ago"),
        60..1_440 => tn!(minutes / 60, "{n} hour ago", "{n} hours ago"),
        _ => tn!(minutes / 1_440, "{n} day ago", "{n} days ago"),
    }
}

/// A number for a text, the same on every TV and at every refresh.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

#[cfg(test)]
mod tests;
