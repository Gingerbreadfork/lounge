//! RSS, as podcasts publish it.

use super::*;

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
                sdk::warn!("{}: the feed could not be read past where it stands: {e}", host_name(url));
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
                n => named(n).map(String::from),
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

/// The text an entity reference stands for: `&amp;`, `&#8217;`, `&eacute;` and friends.
pub(crate) fn entity(r: &quick_xml::events::BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    match r.as_ref() {
        "amp" => "&".to_string(),
        "lt" => "<".to_string(),
        "gt" => ">".to_string(),
        "quot" => "\"".to_string(),
        "apos" => "'".to_string(),
        "nbsp" => " ".to_string(),
        name => named(name).map(String::from).unwrap_or_default(),
    }
}

/// The character an entity's name stands for in HTML 4, which is the set feeds carry.
fn named(name: &str) -> Option<char> {
    if let Some(place) = LATIN_1.split(' ').position(|known| known == name) {
        return char::from_u32(0xa0 + place as u32);
    }
    OTHER.binary_search_by(|(known, _)| (*known).cmp(name)).ok().map(|at| OTHER[at].1)
}

/// The names of the characters from U+00A0 to U+00FF, in their order.
const LATIN_1: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
/// Every other name, sorted, with its character.
const OTHER: [(&str, char); 152] = [
    ("Alpha", 'Α'), ("Beta", 'Β'), ("Chi", 'Χ'), ("Dagger", '‡'), ("Delta", 'Δ'), ("Epsilon", 'Ε'), ("Eta", 'Η'), ("Gamma", 'Γ'), ("Iota", 'Ι'), ("Kappa", 'Κ'), ("Lambda", 'Λ'), ("Mu", 'Μ'),
    ("Nu", 'Ν'), ("OElig", 'Œ'), ("Omega", 'Ω'), ("Omicron", 'Ο'), ("Phi", 'Φ'), ("Pi", 'Π'), ("Prime", '″'), ("Psi", 'Ψ'), ("Rho", 'Ρ'), ("Scaron", 'Š'), ("Sigma", 'Σ'), ("Tau", 'Τ'),
    ("Theta", 'Θ'), ("Upsilon", 'Υ'), ("Xi", 'Ξ'), ("Yuml", 'Ÿ'), ("Zeta", 'Ζ'), ("alefsym", 'ℵ'), ("alpha", 'α'), ("and", '∧'), ("ang", '∠'), ("asymp", '≈'), ("bdquo", '„'), ("beta", 'β'),
    ("bull", '•'), ("cap", '∩'), ("chi", 'χ'), ("circ", 'ˆ'), ("clubs", '♣'), ("cong", '≅'), ("crarr", '↵'), ("cup", '∪'), ("dArr", '⇓'), ("dagger", '†'), ("darr", '↓'), ("delta", 'δ'),
    ("diams", '♦'), ("empty", '∅'), ("emsp", '\u{2003}'), ("ensp", '\u{2002}'), ("epsilon", 'ε'), ("equiv", '≡'), ("eta", 'η'), ("euro", '€'), ("exist", '∃'), ("fnof", 'ƒ'), ("forall", '∀'),
    ("frasl", '⁄'), ("gamma", 'γ'), ("ge", '≥'), ("hArr", '⇔'), ("harr", '↔'), ("hearts", '♥'), ("hellip", '…'), ("image", 'ℑ'), ("infin", '∞'), ("int", '∫'), ("iota", 'ι'), ("isin", '∈'),
    ("kappa", 'κ'), ("lArr", '⇐'), ("lambda", 'λ'), ("lang", '〈'), ("larr", '←'), ("lceil", '⌈'), ("ldquo", '“'), ("le", '≤'), ("lfloor", '⌊'), ("lowast", '∗'), ("loz", '◊'), ("lrm", '\u{200e}'),
    ("lsaquo", '‹'), ("lsquo", '‘'), ("mdash", '—'), ("minus", '−'), ("mu", 'μ'), ("nabla", '∇'), ("ndash", '–'), ("ne", '≠'), ("ni", '∋'), ("notin", '∉'), ("nsub", '⊄'), ("nu", 'ν'),
    ("oelig", 'œ'), ("oline", '‾'), ("omega", 'ω'), ("omicron", 'ο'), ("oplus", '⊕'), ("or", '∨'), ("otimes", '⊗'), ("part", '∂'), ("permil", '‰'), ("perp", '⊥'), ("phi", 'φ'), ("pi", 'π'),
    ("piv", 'ϖ'), ("prime", '′'), ("prod", '∏'), ("prop", '∝'), ("psi", 'ψ'), ("rArr", '⇒'), ("radic", '√'), ("rang", '〉'), ("rarr", '→'), ("rceil", '⌉'), ("rdquo", '”'), ("real", 'ℜ'),
    ("rfloor", '⌋'), ("rho", 'ρ'), ("rlm", '\u{200f}'), ("rsaquo", '›'), ("rsquo", '’'), ("sbquo", '‚'), ("scaron", 'š'), ("sdot", '⋅'), ("sigma", 'σ'), ("sigmaf", 'ς'), ("sim", '∼'),
    ("spades", '♠'), ("sub", '⊂'), ("sube", '⊆'), ("sum", '∑'), ("sup", '⊃'), ("supe", '⊇'), ("tau", 'τ'), ("there4", '∴'), ("theta", 'θ'), ("thetasym", 'ϑ'), ("thinsp", '\u{2009}'),
    ("tilde", '˜'), ("trade", '™'), ("uArr", '⇑'), ("uarr", '↑'), ("upsih", 'ϒ'), ("upsilon", 'υ'), ("weierp", '℘'), ("xi", 'ξ'), ("zeta", 'ζ'), ("zwj", '\u{200d}'), ("zwnj", '\u{200c}'),
];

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
    let offset_minutes = zone_offset(parts.next().unwrap_or("+0000"), (year, month, day))?;
    Some(sdk::epoch_ms(year, month, day, hour, minute, second.min(59), offset_minutes))
}

/// A zone as feeds write it: `+0000`, `+05:30`, `GMT+1` or a name, in minutes from UTC.
/// `day` is the day the time is on, for a name that stands for both of a zone's clocks.
pub(crate) fn zone_offset(zone: &str, day: (i64, u32, u32)) -> Option<i32> {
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
