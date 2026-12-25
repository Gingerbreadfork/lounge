//! Reads a feed in any of its forms, RSS, Atom or JSON Feed, into its name and its articles.
use crate::text::{cut, entities, plain, start};
use lounge_plugin_sdk as sdk;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};

/// The most articles read from one feed, which lists its newest first.
pub const MOST_READ: usize = 30;
/// The most characters kept of a headline and of a summary.
const MOST_TITLE: usize = 200;
const MOST_SUMMARY: usize = 400;

/// One thing a feed lists.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Article {
    /// What the feed tells it apart by, or its address or headline where it gives none.
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub published_ms: Option<i64>,
    /// The date its feed gives while that is still to come by the TV's clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said_ms: Option<i64>,
    /// When an article its feed gives no date was first read, which is its place among the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub title: String,
    /// The feed's own mark, for an article that has no picture.
    pub image: Option<String>,
    pub articles: Vec<Article>,
}

/// What an address turned out to hold.
#[derive(Debug, PartialEq)]
pub enum Read {
    Feed(Feed),
    /// A web page that names its feed, with the feed's address.
    Page(String),
    /// A web page that names none.
    Silent,
    Neither,
}

/// Reads what an address answered with. `address` is where it came from, which the addresses
/// inside are read against.
pub fn read(body: &str, address: &str) -> Read {
    let doc = body.trim_start_matches('\u{feff}').trim_start();
    if doc.starts_with('{') {
        return json_feed(doc, address).map_or(Read::Neither, Read::Feed);
    }
    let outermost = root(doc);
    if ["rss", "feed", "rdf:rdf"].contains(&outermost.as_str()) {
        let feed = xml_feed(doc, address);
        return if feed.title.is_empty() && feed.articles.is_empty() { Read::Neither } else { Read::Feed(feed) };
    }
    let opening = start(doc, 2_000).to_ascii_lowercase();
    match named_feed(doc, address) {
        Some(named) => Read::Page(named),
        None if outermost == "html" || opening.contains("<html") || opening.contains("<!doctype html") => Read::Silent,
        None => Read::Neither,
    }
}

/// The name of a document's outermost tag in small letters, past its prologue and comments.
fn root(doc: &str) -> String {
    let mut rest = doc;
    for _ in 0..16 {
        let Some(at) = rest.find('<') else { break };
        rest = &rest[at + 1..];
        let past = if rest.starts_with("!--") {
            rest.find("-->").map(|end| end + 3)
        } else if rest.starts_with(['?', '!']) {
            rest.find('>').map(|end| end + 1)
        } else {
            return rest.chars().take_while(|c| !c.is_whitespace() && !matches!(c, '>' | '/')).take(32).collect::<String>().to_ascii_lowercase();
        };
        match past {
            Some(end) => rest = &rest[end..],
            None => break,
        }
    }
    String::new()
}

/// The most of an article's words that are read for its headline and for its summary.
const MOST_RAW_TITLE: usize = 4_000;
const MOST_RAW_SUMMARY: usize = 32_000;

/// The start of marked-up words, ending before a tag the cut would leave open.
fn opening_of(raw: &str, most: usize) -> &str {
    let kept = start(raw, most);
    match kept.rfind('<') {
        Some(tag) if kept.len() < raw.len() && !kept[tag..].contains('>') => &kept[..tag],
        _ => kept,
    }
}

/// An article as it is read, before its parts are settled.
#[derive(Default)]
struct Draft {
    guid: String,
    title: String,
    link: String,
    summary: String,
    content: String,
    published: String,
    updated: String,
    thumbnail: Option<String>,
    enclosure: Option<String>,
}

impl Draft {
    fn article(self, address: &str) -> Option<Article> {
        let title = cut(&plain(opening_of(&self.title, MOST_RAW_TITLE)), MOST_TITLE);
        let link = absolute(self.link.trim(), address);
        let summary = plain(opening_of(if self.summary.trim().is_empty() { &self.content } else { &self.summary }, MOST_RAW_SUMMARY));
        if title.is_empty() && summary.is_empty() {
            return None;
        }
        // A picture named for the article, or the first one its words carry.
        let image = self.thumbnail.or(self.enclosure).or_else(|| first_picture(&self.content)).or_else(|| first_picture(&self.summary)).and_then(|image| absolute(&image, address));
        let key = [self.guid.trim(), link.as_deref().unwrap_or(""), title.as_str()].into_iter().find(|key| !key.is_empty())?.to_string();
        let published_ms = date(&self.published).or_else(|| date(&self.updated));
        // A summary that only says the headline again adds nothing.
        let summary = if summary == title { String::new() } else { cut(&summary, MOST_SUMMARY) };
        Some(Article { key, title: if title.is_empty() { cut(&summary, 80) } else { title }, link, summary, image, published_ms, said_ms: None, seen_ms: None })
    }
}

/// The tags whose words are read. Every other tag's words are passed over.
const READ: [&str; 17] = ["title", "link", "guid", "id", "pubDate", "published", "updated", "dc:date", "date", "description", "summary", "content:encoded", "content", "url", "logo", "icon", "subtitle"];

/// How deep tags may sit inside one another before a feed is given up on.
const MOST_DEPTH: usize = 64;

/// A feed written as XML: RSS in its versions, and Atom. Something broken in the middle ends
/// the read where it stands, keeping what came before.
fn xml_feed(xml: &str, address: &str) -> Feed {
    let mut reader = quick_xml::Reader::from_str(xml);
    let config = reader.config_mut();
    config.allow_dangling_amp = true;
    // Markup put into a feed's words unescaped leaves tags that never close.
    config.check_end_names = false;
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    // The tag whose words are being gathered, by how deep it sits, and the words so far.
    let mut reading: Option<usize> = None;
    let mut text = String::new();
    // How deep an entry's note of the feed it was copied from sits, while the read is inside it.
    let mut aside: Option<usize> = None;
    let mut feed = Feed::default();
    let mut current: Option<Draft> = None;
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if aside.is_none() && current.is_some() && name == "source" {
                    aside = Some(path.len());
                }
                if aside.is_none() {
                    if name == "item" || name == "entry" {
                        if feed.articles.len() >= MOST_READ {
                            break;
                        }
                        current = Some(Draft::default());
                    }
                    element(&name, &e, current.as_mut(), &mut feed);
                    if reading.is_none() && READ.contains(&name.as_str()) {
                        reading = Some(path.len());
                        text.clear();
                    } else if reading.is_some() {
                        // Markup written as tags of its own, as Atom allows, parts the words.
                        text.push(' ');
                    }
                }
                path.push(name);
                if path.len() > MOST_DEPTH {
                    break;
                }
            }
            Ok(Event::Empty(e)) if aside.is_none() => {
                let name = e.name().as_ref().to_string();
                element(&name, &e, current.as_mut(), &mut feed);
                if reading.is_some() {
                    text.push(' ');
                }
            }
            Ok(Event::Text(t)) if reading.is_some() => text.push_str(&entities(t.into_inner().as_ref())),
            Ok(Event::CData(c)) if reading.is_some() => text.push_str(c.into_inner().as_ref()),
            Ok(Event::GeneralRef(r)) if reading.is_some() => text.push_str(&entity(&r)),
            Ok(Event::End(e)) => {
                let name = e.name().as_ref().to_string();
                // A tag that closes nothing open is passed over, and one that closes over others
                // closes them too.
                let Some(depth) = path.iter().rposition(|open| *open == name) else { continue };
                path.truncate(depth);
                match aside {
                    Some(inside) if inside < depth => continue,
                    Some(inside) => {
                        aside = None;
                        if inside == depth {
                            continue;
                        }
                    }
                    None => {}
                }
                if reading.is_some_and(|read| read > depth) {
                    reading = None;
                }
                if reading == Some(depth) {
                    reading = None;
                    let value = std::mem::take(&mut text);
                    let value = value.trim();
                    let parent = path.last().map(String::as_str).unwrap_or("");
                    // Only what an article says of itself is its own, not what its parts say.
                    let (own, outside) = (matches!(parent, "item" | "entry"), current.is_none());
                    match (current.as_mut().filter(|_| own), name.as_str()) {
                        (Some(draft), "title") => draft.title = value.to_string(),
                        (Some(draft), "link") if draft.link.is_empty() => draft.link = value.to_string(),
                        (Some(draft), "guid" | "id") => draft.guid = value.to_string(),
                        (Some(draft), "pubDate" | "published" | "dc:date" | "date") => draft.published = value.to_string(),
                        (Some(draft), "updated") => draft.updated = value.to_string(),
                        (Some(draft), "description" | "summary") => draft.summary = value.to_string(),
                        (Some(draft), "content:encoded" | "content") => draft.content = value.to_string(),
                        (None, "title") if outside && matches!(parent, "channel" | "feed") => feed.title = cut(&plain(start(value, MOST_RAW_TITLE)), 60),
                        (None, "url") if outside && parent == "image" => feed.image = feed.image.take().or_else(|| absolute(value, address)),
                        (None, "logo" | "icon") if outside && parent == "feed" => feed.image = feed.image.take().or_else(|| absolute(value, address)),
                        _ => {}
                    }
                }
                if name == "item" || name == "entry" {
                    feed.articles.extend(current.take().and_then(|draft| draft.article(address)));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    feed
}

/// Takes what a tag says in its attributes: a link, a picture, a file that comes with it.
fn element(name: &str, e: &BytesStart, draft: Option<&mut Draft>, feed: &mut Feed) {
    let Some(draft) = draft else {
        if name == "itunes:image" {
            feed.image = feed.image.take().or_else(|| attribute(e, "href"));
        }
        return;
    };
    match name {
        // Atom gives an address in an attribute, and may give several of different kinds.
        "link" => {
            let kind = attribute(e, "rel").unwrap_or_else(|| "alternate".into());
            let pictured = attribute(e, "type").is_some_and(|kind| kind.starts_with("image/"));
            match (kind.as_str(), attribute(e, "href")) {
                ("alternate", Some(href)) => draft.link = href,
                ("enclosure", Some(href)) if pictured => draft.enclosure = draft.enclosure.take().or(Some(href)),
                _ => {}
            }
        }
        "media:thumbnail" => draft.thumbnail = draft.thumbnail.take().or_else(|| attribute(e, "url")),
        "media:content" | "enclosure" => {
            let kind = attribute(e, "type").unwrap_or_default();
            let medium = attribute(e, "medium").unwrap_or_default();
            if let Some(url) = attribute(e, "url").filter(|url| kind.starts_with("image/") || medium == "image" || (kind.is_empty() && medium.is_empty() && looks_like_a_picture(url))) {
                draft.enclosure = draft.enclosure.take().or(Some(url));
            }
        }
        _ => {}
    }
}

fn attribute(e: &BytesStart, name: &str) -> Option<String> {
    e.try_get_attribute(name).ok().flatten().map(|a| entities(a.value.as_ref()).trim().to_string()).filter(|v| !v.is_empty())
}

/// An entity written on its own in the words, such as `&amp;` between two runs of text.
fn entity(r: &quick_xml::events::BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    entities(&format!("&{};", r.as_ref()))
}

fn looks_like_a_picture(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".gif"].iter().any(|end| path.ends_with(end))
}

/// The address of the first picture in an article's words.
fn first_picture(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let tag = lower.find("<img")?;
    let end = tag + lower[tag..].find('>')?;
    let src = tag + lower[tag..end].find("src=")? + 4;
    let quote = html[src..].chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let value = &html[src + 1..];
    let address = entities(&value[..value.find(quote)?]);
    // A picture of a dot or two is there to count readers, not to be looked at.
    let tiny = ["width=\"1\"", "height=\"1\"", "width='1'", "height='1'"].iter().any(|size| lower[tag..end].contains(size));
    (!tiny && !address.trim().is_empty()).then(|| address.trim().to_string())
}

/// A feed written as JSON.
fn json_feed(json: &str, address: &str) -> Option<Feed> {
    #[derive(Deserialize)]
    struct Whole {
        #[serde(default)]
        version: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        icon: Option<String>,
        #[serde(default)]
        favicon: Option<String>,
        #[serde(default)]
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        #[serde(default)]
        id: serde_json::Value,
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        external_url: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        summary: Option<String>,
        #[serde(default)]
        content_text: Option<String>,
        #[serde(default)]
        content_html: Option<String>,
        #[serde(default)]
        image: Option<String>,
        #[serde(default)]
        banner_image: Option<String>,
        #[serde(default)]
        date_published: Option<String>,
        #[serde(default)]
        date_modified: Option<String>,
    }
    let whole: Whole = serde_json::from_str(json).ok()?;
    if !whole.version.contains("jsonfeed") {
        return None;
    }
    let articles = whole.items.into_iter().take(MOST_READ).filter_map(|item| {
        let guid = match item.id {
            serde_json::Value::String(id) => id,
            serde_json::Value::Number(id) => id.to_string(),
            _ => String::new(),
        };
        let draft = Draft {
            guid,
            title: item.title.unwrap_or_default(),
            link: item.url.or(item.external_url).unwrap_or_default(),
            summary: item.summary.or(item.content_text).unwrap_or_default(),
            content: item.content_html.unwrap_or_default(),
            published: item.date_published.unwrap_or_default(),
            updated: item.date_modified.unwrap_or_default(),
            thumbnail: item.image.or(item.banner_image),
            enclosure: None,
        };
        draft.article(address)
    });
    Some(Feed { title: cut(&plain(&whole.title), 60), image: whole.icon.or(whole.favicon).and_then(|image| absolute(&image, address)), articles: articles.collect() })
}

/// The feed a web page names in its head, as most sites that have one do.
fn named_feed(html: &str, address: &str) -> Option<String> {
    // Only the head is read, which on some sites runs to most of a megabyte.
    let most = (0..=html.len().min(2 << 20)).rev().find(|at| html.is_char_boundary(*at)).unwrap_or(0);
    let lower = html[..most].to_ascii_lowercase();
    let lower = &lower[..lower.find("</head>").unwrap_or(lower.len())];
    let head = &html[..lower.len()];
    let mut from = 0;
    while let Some(at) = lower[from..].find("<link") {
        let tag = from + at;
        let end = tag + lower[tag..].find('>')?;
        from = end;
        let (written, lowered) = (&head[tag..end], &lower[tag..end]);
        let feed = ["application/rss+xml", "application/atom+xml", "application/feed+json"].iter().any(|kind| lowered.contains(kind));
        if !feed || !lowered.contains("alternate") {
            continue;
        }
        let Some(href) = lowered.find("href=").map(|at| at + 5) else { continue };
        let Some(quote) = written[href..].chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
        let value = &written[href + 1..];
        let Some(close) = value.find(quote) else { continue };
        if let Some(link) = absolute(&entities(&value[..close]), address) {
            return Some(link);
        }
    }
    None
}

/// An address as it stands on its own, read against the address of what named it. One that is
/// no web address gives nothing.
pub fn absolute(link: &str, base: &str) -> Option<String> {
    let link = link.trim();
    let lower = link.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(link.to_string());
    }
    if link.is_empty() || lower.contains("://") || lower.starts_with("data:") || lower.starts_with("javascript:") || lower.starts_with("mailto:") {
        return None;
    }
    let (scheme, rest) = base.split_once("://")?;
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(host_end);
    if let Some(same_scheme) = link.strip_prefix("//") {
        return Some(format!("{scheme}://{same_scheme}"));
    }
    if link.starts_with('/') {
        return Some(format!("{scheme}://{host}{link}"));
    }
    let folder = path.split(['?', '#']).next().unwrap_or("");
    let folder = folder.rfind('/').map_or("/", |last| &folder[..=last]);
    Some(format!("{scheme}://{host}{folder}{link}"))
}

/// A date as feeds give it: RSS's own form, or ISO 8601 with or without seconds or a time.
pub fn date(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(ms) = rss_date(s).or_else(|| sdk::parse_iso8601(s)) {
        return Some(ms);
    }
    // "2026-11-09T10:00Z" lacks seconds, and "2026-11-09" a time.
    if s.len() >= 16 && s.is_char_boundary(16) && s.as_bytes()[10] == b'T' && s.as_bytes().get(16).is_none_or(|c| !c.is_ascii_digit() && *c != b':') {
        return sdk::parse_iso8601(&format!("{}:00{}", &s[..16], &s[16..]));
    }
    if s.len() == 10 {
        return sdk::parse_iso8601(&format!("{s}T00:00:00Z"));
    }
    None
}

/// A date as RSS gives it: "Mon, 09 Nov 2026 10:00:00 +0000", with or without the weekday, the
/// month in full or short, and a zone as an offset or a name.
fn rss_date(s: &str) -> Option<i64> {
    let mut parts = s.split([' ', ',']).filter(|p| !p.is_empty()).peekable();
    if parts.peek().is_some_and(|p| p.chars().all(|c| c.is_ascii_alphabetic())) {
        parts.next();
    }
    let day: u32 = parts.next()?.parse().ok()?;
    let month_name = parts.next()?.to_ascii_lowercase();
    let month = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| month_name.starts_with(m))? as u32 + 1;
    let year: i64 = parts.next()?.parse().ok()?;
    let year = if year < 100 { year + 2000 } else { year };
    // A clock of twelve hours says which half of the day, after the time or joined to it.
    let written = parts.next().unwrap_or("00:00:00").to_ascii_uppercase();
    let half = |text: &str| ["AM", "PM"].iter().position(|half| text.eq_ignore_ascii_case(half));
    let joined = written.len().checked_sub(2).filter(|at| written.is_char_boundary(*at)).and_then(|at| half(&written[at..]));
    let (written, afternoon) = match (joined, parts.peek().and_then(|next| half(next))) {
        (Some(joined), _) => (&written[..written.len() - 2], Some(joined == 1)),
        (_, Some(after)) => {
            parts.next();
            (written.as_str(), Some(after == 1))
        }
        _ => (written.as_str(), None),
    };
    let mut clock = written.split(':').map(|p| p.parse::<u32>().unwrap_or(0));
    let (hour, minute, second) = (clock.next().unwrap_or(0), clock.next().unwrap_or(0), clock.next().unwrap_or(0));
    // An hour past twelve, or none, is on a clock of twenty-four whatever follows it.
    let hour = match afternoon {
        Some(afternoon) if (1..=12).contains(&hour) => hour % 12 + if afternoon { 12 } else { 0 },
        _ => hour,
    };
    if !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let offset_minutes = zone(parts.next().unwrap_or("+0000"), (year, month, day))?;
    Some(sdk::epoch_ms(year, month, day, hour, minute, second.min(59), offset_minutes))
}

/// A zone as feeds write it: "+0000", "+05:30", "GMT+1" or a name, in minutes from UTC.
/// `day` is the day the time is on, for a name that stands for both of a zone's clocks.
fn zone(zone: &str, day: (i64, u32, u32)) -> Option<i32> {
    let zone = zone.trim().to_ascii_uppercase();
    let zone = zone.trim_start_matches("GMT").trim_start_matches("UTC");
    let either = |standard: i32| Some(standard + if daylight(zone, day) { 60 } else { 0 });
    let named = match zone {
        "" | "UT" | "Z" | "WET" => Some(0),
        "BST" | "CET" | "MEZ" | "MET" | "WEST" | "WAT" => Some(60),
        "CEST" | "MESZ" | "MEST" | "EET" | "SAST" | "CAT" => Some(120),
        "EEST" | "MSK" | "EAT" | "TRT" => Some(180),
        "GST" => Some(240),
        "PKT" => Some(300),
        "NPT" => Some(345),
        // India's, where most feeds that write IST are from.
        "IST" => Some(330),
        "ICT" | "WIB" => Some(420),
        "HKT" | "SGT" | "AWST" | "MYT" | "PHT" | "WITA" => Some(480),
        "JST" | "KST" | "WIT" => Some(540),
        "ACST" => Some(570),
        "AEST" => Some(600),
        "ACDT" => Some(630),
        "AEDT" => Some(660),
        "NZST" => Some(720),
        "NZDT" => Some(780),
        "NDT" => Some(-150),
        "ADT" | "BRT" | "ART" => Some(-180),
        "NST" => Some(-210),
        "AST" | "EDT" => Some(-240),
        "EST" | "CDT" => Some(-300),
        "CST" | "MDT" => Some(-360),
        "MST" | "PDT" => Some(-420),
        "PST" | "AKDT" => Some(-480),
        "AKST" => Some(-540),
        "HST" => Some(-600),
        // A name for both of a zone's clocks, with no word on which is kept.
        "ET" => either(-300),
        "CT" => either(-360),
        "MT" => either(-420),
        "PT" => either(-480),
        "AET" => either(600),
        "NZT" => either(720),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let (sign, rest) = match zone.as_bytes().first()? {
        b'+' => (1, &zone[1..]),
        b'-' => (-1, &zone[1..]),
        // A name that is not known is read as UTC, which is nearer than no time at all.
        _ => return zone.bytes().all(|b| b.is_ascii_alphabetic()).then_some(0),
    };
    let digits: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
    let n: i32 = match digits.len() {
        3 | 4 => digits.parse().ok()?,
        1 | 2 => digits.parse::<i32>().ok()? * 100,
        _ => return None,
    };
    Some(sign * (n / 100 * 60 + n % 100))
}

/// Whether a place that has one name for both its clocks keeps daylight time on a day. The
/// United States does from the second Sunday of March until the first of November, eastern
/// Australia from the first Sunday of October until the first of April, and New Zealand from
/// the last Sunday of September until the first of April.
fn daylight(zone: &str, (year, month, day): (i64, u32, u32)) -> bool {
    // The day of the month of a month's first Sunday. The first day of 1970 was a Thursday.
    let first_sunday = |month: u32| {
        let weekday = (sdk::epoch_ms(year, month, 1, 0, 0, 0, 0).div_euclid(86_400_000) + 4).rem_euclid(7) as u32;
        1 + (7 - weekday) % 7
    };
    // South of the equator it starts in the month `from`, on the day `first`, and ends in April.
    let southern = |from: u32, first: u32| match month {
        4 => day < first_sunday(4),
        month if month == from => day >= first,
        month => month < 4 || month > from,
    };
    match (zone, month) {
        ("AET", _) => southern(10, first_sunday(10)),
        ("NZT", _) => southern(9, first_sunday(9) + (30 - first_sunday(9)) / 7 * 7),
        (_, 3) => day >= first_sunday(3) + 7,
        (_, 11) => day < first_sunday(11),
        (_, month) => (4..=10).contains(&month),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "https://news.example.com/world/feed.xml";

    fn feed(body: &str) -> Feed {
        match read(body, HERE) {
            Read::Feed(feed) => feed,
            other => panic!("not a feed: {other:?}"),
        }
    }

    #[test]
    fn rss_gives_its_name_its_mark_and_its_articles() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel>
  <title>Example News &amp; Weather</title>
  <link>https://news.example.com/</link>
  <description>All the news</description>
  <image><url>/logo.png</url><title>Example News</title><link>https://news.example.com/</link></image>
  <item>
    <title><![CDATA[Council votes to close the <em>old</em> bridge]]></title>
    <link>https://news.example.com/world/bridge?utm=rss&amp;x=1</link>
    <guid isPermaLink="false">bridge-123</guid>
    <pubDate>Wed, 16 Dec 2026 14:28:52 +1100</pubDate>
    <description><![CDATA[<p>The council voted on Tuesday to close the bridge.</p><img src="https://cdn.example.net/pixel.gif" width="1" height="1"><img src="//cdn.example.net/bridge.jpg">]]></description>
    <media:thumbnail url="https://cdn.example.net/thumb/bridge.jpg" width="640"/>
  </item>
  <item>
    <title>Storm &#8216;of the decade&#8217; due Friday</title>
    <link>storm.html</link>
    <dc:date>2026-12-16T01:00:00Z</dc:date>
    <content:encoded><![CDATA[<figure><img src='pictures/storm.webp' alt='Clouds'></figure><p>Forecasters say a storm is due.</p>]]></content:encoded>
  </item>
  <item>
    <title>Podcast: the week</title>
    <enclosure url="https://cdn.example.net/week.mp3" type="audio/mpeg" length="1"/>
    <enclosure url="https://cdn.example.net/week.png" type="image/png" length="1"/>
  </item>
  <item><description></description></item>
</channel>
</rss>"#;
        let read = feed(rss);
        assert_eq!((read.title.as_str(), read.image.as_deref()), ("Example News & Weather", Some("https://news.example.com/logo.png")));
        assert_eq!(read.articles.len(), 3);
        let bridge = &read.articles[0];
        assert_eq!((bridge.key.as_str(), bridge.title.as_str(), bridge.summary.as_str()), ("bridge-123", "Council votes to close the old bridge", "The council voted on Tuesday to close the bridge."));
        assert_eq!((bridge.link.as_deref(), bridge.image.as_deref()), (Some("https://news.example.com/world/bridge?utm=rss&x=1"), Some("https://cdn.example.net/thumb/bridge.jpg")));
        assert_eq!(bridge.published_ms, Some(sdk::epoch_ms(2026, 12, 16, 14, 28, 52, 660)));
        let storm = &read.articles[1];
        assert_eq!((storm.title.as_str(), storm.link.as_deref()), ("Storm \u{2018}of the decade\u{2019} due Friday", Some("https://news.example.com/world/storm.html")));
        // With no picture named, the first one in the article's words is taken, read against the feed's address.
        assert_eq!((storm.image.as_deref(), storm.summary.as_str(), storm.key.as_str()), (Some("https://news.example.com/world/pictures/storm.webp"), "Forecasters say a storm is due.", "https://news.example.com/world/storm.html"));
        // A sound file is no picture, and with no address the headline tells an article apart.
        assert_eq!((read.articles[2].image.as_deref(), read.articles[2].key.as_str(), read.articles[2].link.as_deref()), (Some("https://cdn.example.net/week.png"), "Podcast: the week", None));
    }

    #[test]
    fn atom_and_the_older_rss_are_read_too() {
        let atom = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title type="html">The &lt;b&gt;Blog&lt;/b&gt;</title>
  <icon>https://blog.example.org/icon.png</icon>
  <link rel="self" href="https://blog.example.org/atom.xml"/>
  <link href="https://blog.example.org/"/>
  <entry>
    <title type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">Less <em>is</em> more</div></title>
    <link rel="enclosure" type="image/jpeg" href="https://blog.example.org/less.jpg"/>
    <link rel="alternate" type="text/html" href="/2026/less"/>
    <id>tag:blog.example.org,2026:less</id>
    <updated>2026-12-15T09:30:00+01:00</updated>
    <summary type="html">&lt;p&gt;A short post &amp;amp; a long title.&lt;/p&gt;</summary>
  </entry>
  <entry>
    <title>No summary here</title>
    <link href="https://blog.example.org/2026/none"/>
    <id>tag:blog.example.org,2026:none</id>
    <published>2026-12-14T09:30Z</published>
    <content type="html">&lt;p&gt;The whole post, which is long.&lt;/p&gt;</content>
  </entry>
</feed>"#;
        let read = feed(atom);
        assert_eq!((read.title.as_str(), read.image.as_deref(), read.articles.len()), ("The Blog", Some("https://blog.example.org/icon.png"), 2));
        let less = &read.articles[0];
        assert_eq!((less.title.as_str(), less.summary.as_str(), less.key.as_str()), ("Less is more", "A short post & a long title.", "tag:blog.example.org,2026:less"));
        assert_eq!((less.link.as_deref(), less.image.as_deref()), (Some("https://news.example.com/2026/less"), Some("https://blog.example.org/less.jpg")));
        assert_eq!(less.published_ms, Some(sdk::epoch_ms(2026, 12, 15, 9, 30, 0, 60)));
        assert_eq!((read.articles[1].summary.as_str(), read.articles[1].published_ms), ("The whole post, which is long.", Some(sdk::epoch_ms(2026, 12, 14, 9, 30, 0, 0))));
        // RSS 1.0 keeps its items beside the channel.
        let rdf = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel rdf:about="https://old.example.org/"><title>Old Site</title></channel>
<item rdf:about="https://old.example.org/a"><title>An item</title><link>https://old.example.org/a</link><dc:date>2026-12-01</dc:date></item>
</rdf:RDF>"#;
        let old = feed(rdf);
        assert_eq!((old.title.as_str(), old.articles[0].title.as_str(), old.articles[0].published_ms), ("Old Site", "An item", Some(sdk::epoch_ms(2026, 12, 1, 0, 0, 0, 0))));
    }

    #[test]
    fn what_an_entry_quotes_of_another_feed_is_not_taken_for_its_own() {
        let planet = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Planet</title>
<entry><title>My post</title><id>post-1</id><link href="https://one.example/post"/><updated>2026-12-15T09:30:00Z</updated>
<source><title>One's blog</title><id>blog-1</id><link href="https://one.example/"/><updated>2026-01-01T00:00:00Z</updated></source></entry>
<entry><title>Another post</title><id>post-2</id><link href="https://one.example/another"/>
<source><title>One's blog</title><id>blog-1</id><link href="https://one.example/"/></source><summary>After the source.</summary></entry></feed>"#;
        let read = feed(planet);
        let said: Vec<(&str, &str, Option<&str>)> = read.articles.iter().map(|a| (a.title.as_str(), a.key.as_str(), a.link.as_deref())).collect();
        assert_eq!(said, [("My post", "post-1", Some("https://one.example/post")), ("Another post", "post-2", Some("https://one.example/another"))]);
        assert_eq!((read.articles[0].published_ms, read.articles[1].summary.as_str()), (Some(sdk::epoch_ms(2026, 12, 15, 9, 30, 0, 0)), "After the source."));
        // A title inside one of an item's parts is that part's.
        let parts = "<rss><channel><title>Parts</title><item><title>The item</title><image><title>The picture</title><url>https://p.example/a.jpg</url></image><guid>1</guid></item></channel></rss>";
        assert_eq!(feed(parts).articles[0].title, "The item");
    }

    #[test]
    fn markup_left_unescaped_in_an_item_does_not_end_the_feed() {
        let loose = "<rss><channel><title>Loose</title><item><title>One</title><description>Line one<br>line <b>two</description><guid>1</guid></item><item><title>Two</title><description><p>Never closed</description><guid>2</guid></item></channel></rss>";
        let read = feed(loose);
        let said: Vec<(&str, &str)> = read.articles.iter().map(|a| (a.title.as_str(), a.summary.as_str())).collect();
        assert_eq!(said, [("One", "Line one line two"), ("Two", "Never closed")]);
        // Tags nested without end give the feed up and keep what was read.
        let deep = format!("<rss><channel><title>Deep</title><item><title>Kept</title><guid>1</guid></item>{}", "<a>".repeat(100_000));
        assert_eq!(feed(&deep).articles.len(), 1);
    }

    #[test]
    fn a_json_feed_is_read() {
        let json = r#"{"version": "https://jsonfeed.org/version/1.1", "title": "JSON Site", "favicon": "/favicon.ico", "items": [
            {"id": 7, "url": "https://json.example.org/7", "title": "Seven", "content_html": "<p>Seven things &amp; more.</p><img src=\"/seven.png\">", "date_published": "2026-12-16T03:00:00Z"},
            {"id": "eight", "external_url": "https://elsewhere.example.org/8", "content_text": "A note with no title of its own, which runs on for a while so that it has to be cut somewhere near here.", "banner_image": "https://json.example.org/8.jpg"},
            {"id": "empty"}
        ]}"#;
        let read = feed(json);
        assert_eq!((read.title.as_str(), read.image.as_deref(), read.articles.len()), ("JSON Site", Some("https://news.example.com/favicon.ico"), 2));
        assert_eq!((read.articles[0].key.as_str(), read.articles[0].title.as_str(), read.articles[0].summary.as_str(), read.articles[0].image.as_deref()), ("7", "Seven", "Seven things & more.", Some("https://news.example.com/seven.png")));
        assert!(read.articles[1].title.starts_with("A note with no title") && read.articles[1].title.ends_with('…') && read.articles[1].link.as_deref() == Some("https://elsewhere.example.org/8"));
        assert_eq!(super::read(r#"{"version": "1", "items": []}"#, HERE), Read::Neither);
    }

    #[test]
    fn a_page_names_its_feed_and_other_things_are_neither() {
        let page = r#"<!DOCTYPE html><html><head><title>News</title>
<link rel="stylesheet" href="/style.css">
<link rel="alternate" type="application/rss+xml" title="RSS" href="/feeds/all.rss?a=1&amp;b=2">
<link rel="alternate" type="application/atom+xml" href="https://news.example.com/atom">
</head><body>Hello</body></html>"#;
        assert_eq!(read(page, "https://news.example.com/"), Read::Page("https://news.example.com/feeds/all.rss?a=1&b=2".into()));
        assert_eq!(read("<html><head><link rel='alternate' type='application/feed+json' href='feed.json'></head></html>", "https://a.example/blog/index.html"), Read::Page("https://a.example/blog/feed.json".into()));
        assert_eq!(read("<html><head><title>No feed</title></head></html>", HERE), Read::Silent);
        // A feed named in the page's body is someone else's, and a long head is read to its end.
        assert_eq!(read("<html><head></head><body><link rel='alternate' type='application/rss+xml' href='/other'></body></html>", HERE), Read::Silent);
        let long = format!("<html><head>{}<link rel=\"alternate\" type=\"application/rss+xml\" href=\"/late.rss\"></head></html>", "<meta name=\"é\">".repeat(40_000));
        assert_eq!(read(&long, HERE), Read::Page("https://news.example.com/late.rss".into()));
        assert_eq!(read("", HERE), Read::Neither);
        // A page is not taken for a feed for a tag in it whose name starts as a feed's does.
        let widget = format!("<!DOCTYPE html><html><head><title>{}</title><link rel=\"alternate\" type=\"application/atom+xml\" href=\"/atom\"></head><body><feedback-widget></feedback-widget></body></html>", "\u{e9}".repeat(1_200));
        assert_eq!(read(&widget, HERE), Read::Page("https://news.example.com/atom".into()));
        // A feed is known by its outermost tag, past a prologue and comments.
        assert!(matches!(read("<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<!DOCTYPE rss>\n<rss><channel><title>Commented</title></channel></rss>", HERE), Read::Feed(_)));
        assert_eq!(read("Not found", HERE), Read::Neither);
    }

    #[test]
    fn a_feed_broken_off_keeps_what_came_before_and_a_long_one_stops() {
        let cut_off = "<rss><channel><title>Half</title><item><title>Whole item</title><link>https://h.example/1</link></item><item><title>Half an it";
        let read = feed(cut_off);
        assert_eq!((read.title.as_str(), read.articles.len()), ("Half", 1));
        let many: String = (0..80).map(|n| format!("<item><title>Item {n}</title><guid>{n}</guid></item>")).collect();
        assert_eq!(feed(&format!("<rss><channel><title>Long</title>{many}</channel></rss>")).articles.len(), MOST_READ);
    }

    #[test]
    fn addresses_and_dates_are_read_as_written() {
        assert_eq!(absolute("//cdn.example.net/a.jpg", "http://x.example/y"), Some("http://cdn.example.net/a.jpg".into()));
        assert_eq!(absolute("a.jpg", "https://x.example"), Some("https://x.example/a.jpg".into()));
        assert_eq!(absolute("a.jpg", "https://x.example/one/two?q=/z"), Some("https://x.example/one/a.jpg".into()));
        for none in ["", "data:image/png;base64,AAAA", "javascript:alert(1)", "ftp://x.example/a", "mailto:a@x.example"] {
            assert_eq!(absolute(none, HERE), None, "{none}");
        }
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 GMT"), Some(sdk::epoch_ms(2026, 11, 9, 10, 0, 0, 0)));
        assert_eq!(date("9 November 2026 10:00 AEDT"), Some(sdk::epoch_ms(2026, 11, 9, 10, 0, 0, 660)));
        assert_eq!((date("yesterday"), date(""), date("2026-13-40")), (None, None, None));
    }

    #[test]
    fn letters_written_by_name_are_read_in_a_feed_s_own_text_and_in_its_escaped_text() {
        let read = feed("<rss><channel><title>Le Caf&eacute;</title><item><title>L&rsquo;&eacute;t&eacute; &agrave; Paris</title><description><![CDATA[<p>&Uuml;ber &laquo;uns&raquo; &hellip;</p>]]></description><guid>1</guid></item></channel></rss>");
        assert_eq!((read.title.as_str(), read.articles[0].title.as_str(), read.articles[0].summary.as_str()), ("Le Caf\u{e9}", "L\u{2019}\u{e9}t\u{e9} \u{e0} Paris", "\u{dc}ber \u{ab}uns\u{bb} \u{2026}"));
    }

    #[test]
    fn a_zone_is_read_by_its_name_wherever_it_is_from() {
        let at = |hour: u32, offset: i32| Some(sdk::epoch_ms(2026, 11, 9, hour, 0, 0, offset));
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 MESZ"), at(10, 120));
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 mez"), at(10, 60));
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 WET"), at(10, 0));
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 GMT+1"), at(10, 60));
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 UTC-3"), at(10, -180));
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 IST"), at(10, 330));
        // A name for both of a zone's clocks goes by the day.
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 PT"), at(10, -480));
        assert_eq!(date("Sat, 31 Oct 2026 10:00:00 PT"), Some(sdk::epoch_ms(2026, 10, 31, 10, 0, 0, -420)));
        assert_eq!(date("Sun, 01 Nov 2026 10:00:00 ET"), Some(sdk::epoch_ms(2026, 11, 1, 10, 0, 0, -300)));
        assert_eq!(date("Sat, 07 Mar 2026 10:00:00 CT"), Some(sdk::epoch_ms(2026, 3, 7, 10, 0, 0, -360)));
        assert_eq!(date("Sun, 08 Mar 2026 10:00:00 MT"), Some(sdk::epoch_ms(2026, 3, 8, 10, 0, 0, -360)));
        assert_eq!(date("Sat, 26 Sep 2026 10:00:00 NZT"), Some(sdk::epoch_ms(2026, 9, 26, 10, 0, 0, 720)));
        assert_eq!(date("Sun, 27 Sep 2026 10:00:00 NZT"), Some(sdk::epoch_ms(2026, 9, 27, 10, 0, 0, 780)));
        assert_eq!(date("Sat, 03 Oct 2026 10:00:00 AET"), Some(sdk::epoch_ms(2026, 10, 3, 10, 0, 0, 600)));
        assert_eq!(date("Sun, 04 Oct 2026 10:00:00 AET"), Some(sdk::epoch_ms(2026, 10, 4, 10, 0, 0, 660)));
        assert_eq!((date("Sat, 04 Apr 2026 10:00:00 AET"), date("Sun, 05 Apr 2026 10:00:00 NZT")), (Some(sdk::epoch_ms(2026, 4, 4, 10, 0, 0, 660)), Some(sdk::epoch_ms(2026, 4, 5, 10, 0, 0, 720))));
        for (name, minutes) in [("WITA", 480), ("WIT", 540), ("PHT", 480), ("MYT", 480), ("NPT", 345)] {
            assert_eq!(date(&format!("Mon, 09 Nov 2026 10:00:00 {name}")), at(10, minutes), "{name}");
        }
        // A clock of twelve hours is read as one, and its half of the day is never taken for a zone.
        assert_eq!(date("Mon, 09 Nov 2026 10:00 PM EST"), at(22, -300));
        assert_eq!(date("Mon, 09 Nov 2026 12:00:00 am GMT"), at(0, 0));
        assert_eq!((date("Mon, 09 Nov 2026 12:00PM +0100"), date("Mon, 09 Nov 2026 9:00 AM")), (at(12, 60), at(9, 0)));
        assert_eq!((date("Mon, 09 Nov 2026 22:00 PM EST"), date("Mon, 09 Nov 2026 00:30 AM EST"), date("Mon, 09 Nov 2026 24:00 PM EST")), (at(22, -300), Some(sdk::epoch_ms(2026, 11, 9, 0, 30, 0, -300)), None));
        // A name nobody knows is read as UTC, and a zone that is no zone is refused.
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 XYZT"), at(10, 0));
        assert_eq!(date("Mon, 09 Nov 2026 10:00:00 +12345"), None);
    }
}
