//! What the person listed: feed links, Apple links, OPML.

use super::*;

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
pub(crate) fn read_sources(raw: &str) -> Result<(Vec<Source>, Option<String>), String> {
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
        // Some apps hand a feed out as "feed:" set before its web address.
        let piece = match piece.get(..5) {
            Some(head) if head.eq_ignore_ascii_case("feed:") && piece[5..].to_ascii_lowercase().starts_with("http") => &piece[5..],
            _ => piece,
        };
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
            // What stands before "://" is a scheme only where it is written as one. Otherwise
            // the piece is an address without one that carries another address.
            let scheme = lower.find("://").filter(|&i| lower[..i].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')));
            let url = match scheme {
                Some(i) if ["http", "https"].contains(&&lower[..i]) => format!("{}{}", &lower[..i + 3], &piece[i + 3..]),
                Some(i) if ["feed", "itpc", "pcast", "podcast"].contains(&&lower[..i]) => format!("https://{}", &piece[i + 3..]),
                // What follows the host may be a key of the person's, so only the start is said.
                // Translators: {piece} is the start of a link typed into the plugin's settings.
                Some(i) => return Err(t!("\"{piece}\" is not a link Lounge can fetch. Check the podcasts in the plugin's settings.", piece = format!("{}{}", &piece[..i + 3], host_name(piece)))),
                None if piece.contains('.') => format!("https://{piece}"),
                None => return Err(t!("One of the podcasts is not a feed link or an Apple Podcasts link. Check the podcasts in the plugin's settings.")),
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
    let parts: Vec<&str> = run.split(|c| sdk::words::is_comma(c) || sdk::words::is_semicolon(c)).filter(|p| !p.is_empty()).collect();
    if parts.iter().skip(1).all(|p| p.contains('.')) { parts } else { vec![run] }
}

/// Whether a lowercased link leads to Apple itself, not merely to a name that ends like it.
fn is_apple(lower: &str) -> bool {
    let rest = lower.split_once("://").map_or(lower, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
    host == "apple.com" || host.ends_with(".apple.com")
}

pub(crate) fn push_unique<T: PartialEq>(list: &mut Vec<T>, value: T) {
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
pub(crate) struct Directory {
    #[serde(default)]
    pub(crate) results: Vec<DirectoryEntry>,
}

#[derive(Deserialize, Default, Clone)]
pub(crate) struct DirectoryEntry {
    #[serde(rename = "collectionId", default)]
    pub(crate) collection_id: i64,
    #[serde(rename = "collectionName", default)]
    pub(crate) collection_name: String,
    #[serde(rename = "artistName", default)]
    pub(crate) artist_name: String,
    #[serde(rename = "feedUrl", default)]
    pub(crate) feed_url: String,
    #[serde(rename = "artworkUrl600", default)]
    pub(crate) artwork_url_600: Option<String>,
}

/// What Apple said about a podcast id, kept so it is asked once.
#[derive(Serialize, Deserialize, Default, Clone)]
pub(crate) struct AppleKnown {
    pub(crate) feed: String,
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
    /// The podcast's name where it is known before its feed is read.
    pub name: String,
}

pub(crate) fn apple_known() -> BTreeMap<String, AppleKnown> {
    host::kv_get(APPLE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
}

/// Apple links become feeds through one directory call for all the ids not yet known, and
/// OPML links through their file; what comes back is remembered.
pub(crate) fn resolve_sources(sources: Vec<Source>, budget: &mut Budget, failures: &mut Vec<String>) -> Vec<FeedRef> {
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
            Source::Feed(url) => push_unique(&mut feeds, FeedRef { url, apple_id: None, art: None, from_tv: false, name: String::new() }),
            Source::Apple(id) => {
                if let Some(k) = known.get(&id) {
                    let feed = FeedRef { url: k.feed.clone(), apple_id: Some(id), art: k.art.clone(), from_tv: false, name: k.name.clone() };
                    // The same show listed by its feed as well is read once, with Apple's cover.
                    match feeds.iter_mut().find(|f| f.url == feed.url) {
                        Some(f) => {
                            f.apple_id = feed.apple_id;
                            f.art = feed.art;
                            f.name = feed.name;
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
                            failures.push(t!("The list at {address} holds no podcast feeds. Check the link in the plugin's settings.", address = host_name(&url)));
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
                    Err(e) => {
                        failures.push(Named::of(&url, "").say(&e, Added::InSettings));
                        opml_known.get(&url).cloned().unwrap_or_default()
                    }
                };
                for feed in listed {
                    push_unique(&mut feeds, FeedRef { url: feed, apple_id: None, art: None, from_tv: false, name: String::new() });
                }
            }
        }
    }
    feeds
}

/// Forgets what Apple said about podcasts whose feeds have gone, so Apple is asked again.
pub(crate) fn forget_apple(ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    let mut known = apple_known();
    for id in ids {
        known.remove(id);
    }
    host::kv_set(APPLE_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
}
