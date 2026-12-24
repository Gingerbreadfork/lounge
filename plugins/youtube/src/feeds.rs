//! Subscriptions' feeds, spread over refreshes.

use super::*;

#[derive(Serialize, Deserialize, Default, Clone)]
pub(crate) struct CachedChannel {
    pub(crate) title: String,
    pub(crate) fetched_ms: i64,
    /// When the feed was last asked for, whether or not it came.
    #[serde(default)]
    pub(crate) attempted_ms: i64,
    #[serde(default)]
    pub(crate) videos: Vec<Video>,
}

/// A feed read in turn: a subscribed channel, or an entry far down the channels setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Followed {
    /// What the cache knows it by: a channel's id, or `list:` and a playlist's.
    pub(crate) key: String,
    pub(crate) title: String,
}

impl Followed {
    pub(crate) fn subscribed(s: Subscribed) -> Followed {
        Followed { key: s.channel_id, title: s.title }
    }

    /// An entry of the channels setting; a handle that could not be looked up names no feed.
    pub(crate) fn listed(source: &Source) -> Option<Followed> {
        let key = match source {
            Source::Channel(id) => id.clone(),
            Source::Playlist(id) => format!("list:{id}"),
            Source::Named(_) => return None,
        };
        Some(Followed { key, title: source.label() })
    }

    pub(crate) fn source(&self) -> Source {
        match self.key.strip_prefix("list:") {
            Some(id) => Source::Playlist(id.to_string()),
            None => Source::Channel(self.key.clone()),
        }
    }
}

/// What the settings ask of each feed: whether Shorts are wanted, and how many videos.
#[derive(Clone, Copy)]
pub(crate) struct Asked {
    pub(crate) shorts: bool,
    pub(crate) per_channel: usize,
}

/// The newest videos of each followed feed, from the public feeds. A refresh reads the feeds
/// not asked for longest, as many as the budget allows, and keeps the rest from last time, so
/// a long list still fits the host's fetches. A feed asked for a short while ago is left alone,
/// unless the settings have changed since.
#[derive(Serialize, Deserialize, Default)]
pub(crate) struct SubsCache {
    pub(crate) channels: BTreeMap<String, CachedChannel>,
    /// The settings the feeds are read under, and when they came to be those.
    #[serde(default)]
    asked: String,
    #[serde(default)]
    asked_ms: i64,
}

impl SubsCache {
    pub(crate) fn load() -> SubsCache {
        host::kv_get(SUBS_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
    }

    pub(crate) fn save(&self, now_ms: i64) {
        match self.fitted(now_ms) {
            Some(json) => host::kv_set(SUBS_KEY, &json),
            None => {
                sdk::warn!("too many channels to remember between refreshes; starting over");
                host::kv_delete(SUBS_KEY);
            }
        }
    }

    /// The cache as it fits the store: with fewer videos a feed, and then with none for the
    /// feeds read longest ago. Every feed keeps its entry, so each still gets its turn and its
    /// videos come back when it is read again.
    pub(crate) fn fitted(&self, now_ms: i64) -> Option<Vec<u8>> {
        let mut trimmed = SubsCache { channels: self.channels.clone(), asked: self.asked.clone(), asked_ms: self.asked_ms };
        let fits = |cache: &SubsCache| serde_json::to_vec(cache).ok().filter(|json| json.len() <= CACHE_BYTES);
        for per_channel in [FEED_SIZE, 10, 7, STORED_PER_CHANNEL, 3, 2, 1] {
            for c in trimmed.channels.values_mut() {
                c.videos.truncate(per_channel);
            }
            if let Some(json) = fits(&trimmed) {
                return Some(json);
            }
        }
        // A time noted while the clock was ahead counts as never read.
        let mut oldest: Vec<(i64, String)> = trimmed.channels.iter().map(|(key, c)| (if c.fetched_ms > now_ms { 0 } else { c.fetched_ms }, key.clone())).collect();
        oldest.sort();
        for batch in oldest.chunks(oldest.len().div_ceil(8).max(1)) {
            for (_, key) in batch {
                if let Some(c) = trimmed.channels.get_mut(key) {
                    c.videos.clear();
                }
            }
            if let Some(json) = fits(&trimmed) {
                return Some(json);
            }
        }
        None
    }

    /// Whether the feed of `source` did not come when it was last asked for.
    pub(crate) fn failed(&self, source: &Source) -> bool {
        Followed::listed(source).and_then(|f| self.channels.get(&f.key)).is_some_and(|c| c.attempted_ms > c.fetched_ms)
    }

    /// The feeds kept from earlier that `followed` does not name.
    pub(crate) fn others(&self, followed: &[Followed]) -> Vec<Followed> {
        self.channels.iter().filter(|(key, _)| !followed.iter().any(|f| &f.key == *key)).map(|(key, c)| Followed { key: key.clone(), title: c.title.clone() }).collect()
    }

    /// Reads the feeds due, those not asked for longest first, keeping `reserve` fetches back,
    /// and forgets feeds no longer followed. What is kept of a feed follows `asked`, so after
    /// those settings change each channel catches up when its turn comes, and none waits for
    /// having been read a short while before the change. Says whether there is something new
    /// to keep.
    pub(crate) fn refresh(&mut self, followed: &[Followed], now_ms: i64, asked: Asked, upcoming: &dyn Fn(&Video) -> bool, reserve: usize, budget: &mut Budget) -> bool {
        let most = asked.per_channel.max(STORED_PER_CHANNEL);
        // A channel's other feeds are read to make up a higher count only while every feed
        // followed could have its own read in one refresh, so a long list takes its turns as fast.
        let roomy = followed.len() * (1 + WITHOUT_SHORTS.len()) <= budget.left().saturating_sub(reserve);
        let want = if roomy { most } else { STORED_PER_CHANNEL };
        let before = self.channels.len();
        let under = format!("{} {}", asked.per_channel, asked.shorts);
        let settled = self.asked == under;
        if !settled {
            (self.asked, self.asked_ms) = (under, now_ms);
        }
        self.channels.retain(|key, _| followed.iter().any(|f| &f.key == key));
        let mut due: Vec<&Followed> = followed.iter().collect();
        // A time noted while the clock was ahead counts as never read.
        let noted = |ms: i64| if ms > now_ms { 0 } else { ms };
        let since = noted(self.asked_ms);
        due.sort_by_key(|f| self.channels.get(&f.key).map_or(0, |c| noted(c.attempted_ms).max(noted(c.fetched_ms))));
        let mut read = 0;
        for s in due {
            // The feeds still to come were asked for more lately than this one. One asked for
            // under other settings has nothing to rest for.
            let last = self.channels.get(&s.key).map_or(0, |c| noted(c.attempted_ms).max(noted(c.fetched_ms)));
            if settled && last > 0 && last >= since && now_ms - last < FEED_REST_MS {
                break;
            }
            if budget.left() <= reserve || !budget.spend() {
                break;
            }
            read += 1;
            let entry = self.channels.entry(s.key.clone()).or_default();
            entry.title = s.title.clone();
            entry.attempted_ms = now_ms;
            match source_videos(&s.source(), want, asked.shorts, upcoming, reserve, budget) {
                Ok(mut videos) => {
                    keep_ready(&mut videos, most, upcoming);
                    entry.videos = videos;
                    entry.fetched_ms = now_ms;
                }
                // A feed that did not come keeps last time's videos and waits its turn again.
                Err(e) => sdk::warn!("{}: {e}", s.title),
            }
        }
        sdk::info!("{read} of {} followed feeds read this time", followed.len());
        read > 0 || self.channels.len() != before || !settled
    }
}

/// The videos last read from each feed at the head of the channels setting, kept so that a feed
/// which does not come one time still has its videos in the row. When each was read is kept
/// apart, with the settings they are read under, so a read that brings nothing new writes
/// only that.
#[derive(Default)]
pub(crate) struct ListedKept {
    videos: BTreeMap<String, Vec<Video>>,
    read: ListedRead,
    /// Whether the videos, and the times, differ from what the store holds.
    changed: (bool, bool),
}

/// When each feed was read, with the settings they are read under and when they came to be those.
#[derive(Serialize, Deserialize, Default)]
struct ListedRead {
    asked: String,
    asked_ms: i64,
    at_ms: BTreeMap<String, i64>,
}

impl ListedKept {
    /// What is kept, for a refresh at `now_ms` under the settings `asked` stands for.
    pub(crate) fn load(asked: String, now_ms: i64) -> ListedKept {
        let videos = host::kv_get(LISTED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        let mut read: ListedRead = host::kv_get(LISTED_READ_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        let moved = read.asked != asked;
        if moved {
            (read.asked, read.asked_ms) = (asked, now_ms);
        }
        ListedKept { videos, read, changed: (false, moved) }
    }

    /// A feed's videos as last read, where that was within the day.
    pub(crate) fn of(&self, source: &Source, now_ms: i64) -> Option<Vec<Video>> {
        self.read_within(source, now_ms, DAY_MS)
    }

    /// A feed's videos where it was read too short a while ago to be read again. One read
    /// before a setting changed was not.
    pub(crate) fn lately(&self, source: &Source, now_ms: i64) -> Option<Vec<Video>> {
        // A change noted while the clock was ahead counts as long past.
        let since = if self.read.asked_ms > now_ms { 0 } else { self.read.asked_ms };
        let read_since = Followed::listed(source).and_then(|f| self.read.at_ms.get(&f.key)).is_some_and(|read_ms| *read_ms >= since);
        self.read_within(source, now_ms, FEED_REST_MS).filter(|_| read_since)
    }

    fn read_within(&self, source: &Source, now_ms: i64, span_ms: i64) -> Option<Vec<Video>> {
        let key = Followed::listed(source)?.key;
        let read_ms = *self.read.at_ms.get(&key)?;
        (0..span_ms).contains(&(now_ms - read_ms)).then(|| self.videos.get(&key).cloned().unwrap_or_default())
    }

    pub(crate) fn keep(&mut self, source: &Source, videos: &[Video], now_ms: i64) {
        let Some(key) = Followed::listed(source).map(|f| f.key) else { return };
        if self.videos.get(&key).map(Vec::as_slice) != Some(videos) {
            self.videos.insert(key.clone(), videos.to_vec());
            self.changed.0 = true;
        }
        self.read.at_ms.insert(key, now_ms);
        self.changed.1 = true;
    }

    /// Writes what has changed of `sources` and forgets the rest. Feeds give up their older
    /// videos where all of them are more than one key holds.
    pub(crate) fn save(&mut self, sources: &[Source]) {
        let listed: Vec<String> = sources.iter().filter_map(Followed::listed).map(|f| f.key).collect();
        let before = (self.videos.len(), self.read.at_ms.len());
        self.videos.retain(|key, _| listed.contains(key));
        self.read.at_ms.retain(|key, _| listed.contains(key));
        if self.changed.1 || self.read.at_ms.len() != before.1 {
            host::kv_set(LISTED_READ_KEY, &serde_json::to_vec(&self.read).unwrap_or_default());
        }
        if !self.changed.0 && self.videos.len() == before.0 {
            return;
        }
        for most in [FEED_SIZE, STORED_PER_CHANNEL, 2] {
            self.videos.values_mut().for_each(|videos| videos.truncate(most));
            if let Some(json) = serde_json::to_vec(&self.videos).ok().filter(|json| json.len() <= CACHE_BYTES) {
                return host::kv_set(LISTED_KEY, &json);
            }
        }
        host::kv_delete(LISTED_KEY);
    }
}

/// A channel or a playlist, as the user wrote it. A channel named by its handle or an old-style
/// link is looked up on its page before its feed can be read.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    Channel(String),
    Playlist(String),
    Named(String),
}

impl Source {
    pub(crate) fn feed_url(&self) -> String {
        match self {
            Source::Channel(id) => format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"),
            Source::Playlist(id) => format!("https://www.youtube.com/feeds/videos.xml?playlist_id={id}"),
            Source::Named(name) => page_url(name),
        }
    }

    pub(crate) fn label(&self) -> String {
        match self {
            Source::Channel(id) => format!("channel {id}"),
            Source::Playlist(id) => format!("playlist {id}"),
            Source::Named(name) => format!("channel {name}"),
        }
    }
}

/// Accepts channel ids, `/channel/UC…` links, @handles, `/c/` and `/user/` links, playlist ids
/// and `list=` links, separated by line breaks, spaces, commas or semicolons. A line that names
/// a source may carry other words; one that names nothing is refused, naming it so the user can
/// fix it. A row of a Google Takeout subscriptions export is an id, the channel's link and its
/// title, and is read as that whatever the field it was pasted into did with the line breaks.
pub fn parse_sources(raw: &str) -> Result<Vec<Source>, String> {
    let mut out = Vec::new();
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let before = out.len();
        let mut unknown: Option<&str> = None;
        let pieces: Vec<&str> = line.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()).collect();
        for (i, piece) in pieces.iter().enumerate() {
            // After an id and the link to the same channel comes that channel's title, whose
            // words name nothing unless one is plainly a link or a handle.
            let title = i >= 2 && channel_link(pieces[i - 1]).is_some_and(|id| pieces[i - 2].ends_with(&id));
            let found = out.len();
            out.extend(piece.split_whitespace().filter(|word| !title || word.starts_with('@') || word.contains('/')).filter_map(parse_piece));
            if out.len() == found && !title {
                unknown = unknown.or(Some(piece));
            }
        }
        // An export's heading names nothing and is no mistake.
        let heading = line.get(..10).is_some_and(|h| h.eq_ignore_ascii_case("channel id"));
        if out.len() == before
            && !heading
            && let Some(piece) = unknown
        {
            // Translators: {piece} is what was typed into the Channels setting.
            return Err(t!("\"{piece}\" is not a channel or playlist id or link. Check the channels in the plugin's settings.", piece = piece));
        }
    }
    out.dedup();
    Ok(out)
}

/// The channel id in a `/channel/` link.
fn channel_link(piece: &str) -> Option<String> {
    let id = id_token(piece.split("/channel/").nth(1)?);
    (!id.is_empty()).then_some(id)
}

pub(crate) fn parse_piece(piece: &str) -> Option<Source> {
    let piece = unescaped(piece);
    let piece = piece.as_str();
    // A bare id pasted from a share link can carry "?si=…" after it.
    let token = id_token(piece);
    if let Some(id) = find_param(piece, "list=") {
        Some(Source::Playlist(id))
    } else if let Some(id) = find_param(piece, "channel_id=") {
        Some(Source::Channel(id))
    } else if let Some(rest) = piece.split("/channel/").nth(1) {
        Some(Source::Channel(id_token(rest)))
    } else if let Some(rest) = piece.split("/playlist/").nth(1) {
        Some(Source::Playlist(id_token(rest)))
    } else if token.starts_with("UC") && token.len() == 24 && !piece.contains('/') {
        Some(Source::Channel(token))
    } else if ["PL", "UU", "OL", "FL", "RD"].iter().any(|p| token.starts_with(p)) && token.len() >= 13 && !piece.contains('/') {
        Some(Source::Playlist(token))
    } else if let Some(rest) = piece.strip_prefix('@').or_else(|| piece.split("/@").nth(1)) {
        let handle = name_token(rest);
        (!handle.is_empty()).then(|| Source::Named(format!("@{handle}")))
    } else if let Some(rest) = piece.split("/c/").nth(1) {
        let name = name_token(rest);
        (!name.is_empty()).then(|| Source::Named(format!("c/{name}")))
    } else if let Some(rest) = piece.split("/user/").nth(1) {
        let name = name_token(rest);
        (!name.is_empty()).then(|| Source::Named(format!("user/{name}")))
    } else {
        None
    }
}

pub(crate) fn page_url(name: &str) -> String {
    let mut path = String::new();
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b'@' => path.push(b as char),
            _ => path.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://www.youtube.com/{path}")
}

/// The ids of the channels looked up so far, by the handle or link that names each.
pub(crate) fn known_handles() -> BTreeMap<String, String> {
    host::kv_get_string(HANDLES_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Turns channels named by a handle or an old-style link into channel ids from the channel's own
/// page, each looked up once and remembered. A refresh looks up at most `LOOKUPS` and keeps
/// `reserve` fetches back; a channel not found this time is left out and said so.
pub(crate) fn resolve_named(sources: Vec<Source>, reserve: usize, budget: &mut Budget, failures: &mut Vec<(String, String)>) -> Vec<Source> {
    let mut known = known_handles();
    let mut learned = false;
    let (mut looked_up, mut waiting) = (0, 0);
    let mut out = Vec::new();
    for source in sources {
        let Source::Named(name) = source else {
            out.push(source);
            continue;
        };
        if let Some(id) = known.get(&name) {
            out.push(Source::Channel(id.clone()));
            continue;
        }
        if looked_up == LOOKUPS || budget.left() <= reserve || !budget.spend() {
            waiting += 1;
            continue;
        }
        looked_up += 1;
        match channel_page_id(&name) {
            Ok(id) => {
                known.insert(name, id.clone());
                learned = true;
                out.push(Source::Channel(id));
            }
            Err(e) => failures.push((format!("channel {name}"), e)),
        }
    }
    if waiting > 0 {
        failures.push((format!("{waiting} channels left to look up"), host::BUDGET_SPENT.to_string()));
    }
    if learned {
        host::kv_set(HANDLES_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
    }
    out
}

/// The channel id on the page at youtube.com/{name}. The consent cookie keeps YouTube from
/// answering with its cookie notice instead of the page, and a desktop browser's name keeps it
/// from sending the TV to the mobile site.
fn channel_page_id(name: &str) -> Result<String, String> {
    let req = HttpRequest::get(page_url(name))
        .header("Accept", "text/html")
        .header("Accept-Language", "en")
        .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36")
        .header("Cookie", "SOCS=CAI; CONSENT=YES+");
    let r = sdk::fetch_online("YouTube", &req)?;
    match r.status {
        // Translators: {name} is a channel's handle or the end of its link, such as @mkbhd.
        404 => Err(t!("YouTube has no channel {name}. Check the channels in the plugin's settings.", name = name)),
        s if !(200..300).contains(&s) => Err(sdk::online_error("YouTube", s)),
        _ => {
            let html = if r.body_base64.is_some() { String::from_utf8_lossy(&sdk::body_bytes(r)).into_owned() } else { r.body };
            channel_id_in(&html).ok_or_else(|| t!("YouTube's page for {name} doesn't say which channel it is. Use the channel's id, which starts with UC, instead.", name = name))
        }
    }
}

/// The page's own channel id: its canonical link, else its identifier, else its external id.
pub fn channel_id_in(html: &str) -> Option<String> {
    let canonical = html.find("rel=\"canonical\" href=\"").and_then(|start| {
        let link = &html[start..];
        let end = link[23..].find('"')? + 23;
        let channel = link[..end].find("/channel/")? + 9;
        Some(id_token(&link[channel..end]))
    });
    let marked = |marker: &str| html.find(marker).map(|start| id_token(&html[start + marker.len()..]));
    [canonical, marked("itemprop=\"identifier\" content=\""), marked("\"externalId\":\"")].into_iter().flatten().find(|id| id.starts_with("UC") && id.len() == 24)
}

fn find_param(s: &str, key: &str) -> Option<String> {
    let start = s.find(key)? + key.len();
    Some(id_token(&s[start..]))
}

fn id_token(s: &str) -> String {
    s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect()
}

/// A handle or channel name as it appears in a link: letters and digits of any script, and dots.
/// A name is never cut short at a character it may hold, since the rest could be another channel's.
fn name_token(s: &str) -> String {
    let punctuation = |c: char| matches!(c, '«' | '»' | '\u{2000}'..='\u{206F}' | '\u{3000}'..='\u{3003}' | '\u{3008}'..='\u{3020}' | '\u{FF01}'..='\u{FF0F}' | '\u{FF1A}'..='\u{FF20}');
    s.chars().take_while(|&c| if c.is_ascii() { c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') } else { !c.is_whitespace() && !punctuation(c) }).collect()
}

/// `text` with its percent escapes turned back into what they stand for, as a link copied from a
/// browser spells the letters outside English.
fn unescaped(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while let Some(&byte) = text.as_bytes().get(at) {
        let escape = (byte == b'%').then(|| text.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())).flatten();
        out.push(escape.unwrap_or(byte));
        at += if escape.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub published_ms: i64,
    /// A vertical Short rather than a video.
    #[serde(default)]
    pub short: bool,
}

/// Videos from YouTube's Atom feed, in feed order (newest first).
pub fn parse_feed(xml: &str) -> Vec<Video> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut current: Option<Video> = None;
    let mut feed_author = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if name == "entry" {
                    current = Some(Video { id: String::new(), title: String::new(), channel: feed_author.clone(), published_ms: 0, short: false });
                }
                path.push(name);
                text.clear();
            }
            Ok(Event::Text(t)) => {
                let raw = t.into_inner();
                text.push_str(&quick_xml::escape::unescape(raw.as_ref()).map(|c| c.into_owned()).unwrap_or_else(|_| raw.into_owned()));
            }
            Ok(Event::GeneralRef(r)) => text.push_str(&entity(&r)),
            // An entry's own link goes to /shorts/ when it is a Short.
            Ok(Event::Empty(e)) if e.name().as_ref() == "link" && path.last().is_some_and(|p| p == "entry") => {
                let href = e.try_get_attribute("href").ok().flatten().map(|a| a.value.into_owned()).unwrap_or_default();
                if let Some(v) = current.as_mut() {
                    v.short |= href.contains("/shorts/");
                }
            }
            Ok(Event::End(_)) => {
                let value = text.trim().to_string();
                text.clear();
                let in_entry = path.iter().any(|p| p == "entry");
                let tag = path.last().map(String::as_str).unwrap_or("");
                let parent = path.iter().rev().nth(1).map(String::as_str).unwrap_or("");
                if !value.is_empty() {
                    match (in_entry, tag, parent) {
                        (true, "yt:videoId", _) => current.as_mut().map(|v| v.id = value),
                        (true, "title", "entry") => current.as_mut().map(|v| v.title = value),
                        (true, "name", "author") => current.as_mut().map(|v| v.channel = value),
                        (true, "published", "entry") => current.as_mut().map(|v| v.published_ms = sdk::parse_iso8601(&value).unwrap_or(0)),
                        (false, "name", "author") => {
                            feed_author = value;
                            None
                        }
                        _ => None,
                    };
                }
                if tag == "entry" {
                    out.extend(current.take().filter(|v| !v.id.is_empty() && !v.title.is_empty()));
                }
                path.pop();
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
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
        _ => "",
    }
    .to_string()
}
