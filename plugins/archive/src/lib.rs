//! Internet Archive: three rows of free, legally hosted video from archive.org collections,
//! and search across those collections. A row shows a page of a collection's most watched
//! well-rated items, drawn anew each day; selecting one looks up its files and plays the MP4 in
//! the TV's own player.
use lounge_plugin_sdk::{self as sdk, host, mark, t, Action, HttpRequest, Item, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub struct Archive;

/// How errors name the service.
fn service() -> String {
    // Translators: names the service where a sentence starts with it, as in "The Internet Archive didn't answer."
    t!("The Internet Archive")
}

/// Each row's id, its title, the label of the setting that names its collection, the
/// collection it shows unless that setting says otherwise, and how far down the collection's
/// most downloaded well-rated items its daily draw reaches.
const ROWS: [(&str, &str, &str, &str, usize); 3] = [
    ("films", mark!("Feature films on the Internet Archive"), mark!("Feature films collection"), "feature_films", 480),
    ("cartoons", mark!("Classic cartoons on the Internet Archive"), mark!("Classic cartoons collection"), "classic_cartoons", 160),
    ("tv", mark!("Classic television on the Internet Archive"), mark!("Classic television collection"), "classic_tv", 320),
];

const DAY_MS: i64 = 86_400_000;

impl sdk::Plugin for Archive {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.archive".into(),
            name: "Internet Archive".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Free films, cartoons and television from archive.org, played on the TV."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["archive.org".into(), "*.archive.org".into()],
            refresh_minutes: 24 * 60,
            refresh_seconds: 0,
            rows: ROWS.iter().map(|(id, title, _, _, _)| RowSpec { id: (*id).into(), title: sdk::tr(title), style: RowStyle::Landscape }).collect(),
            settings: ROWS
                .iter()
                .map(|(id, _, label, collection, _)| SettingSpec {
                    key: format!("{id}_collection"),
                    label: sdk::tr(label),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("An archive.org collection id, the last part of its address, such as feature_films.")),
                    default: Some((*collection).into()),
                    ..Default::default()
                })
                .chain(std::iter::once(SettingSpec {
                    key: "per_row".into(),
                    label: t!("Items per row"),
                    kind: SettingKind::Number,
                    required: false,
                    help: None,
                    default: Some("24".into()),
                    min: Some(4.0),
                    max: Some(60.0),
                    ..Default::default()
                }))
                .collect(),
            homepage: Some("https://archive.org".into()),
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
        let per_row = host::setting("per_row").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(24).clamp(4, 60);
        let day = (ctx.now_ms + i64::from(ctx.utc_offset_minutes) * 60_000).div_euclid(DAY_MS);
        let mut rows = Vec::new();
        let mut items = Vec::new();
        let mut failures = Vec::new();
        let mut shown = HashSet::new();
        for (row, _, _, default, depth) in ROWS {
            let collection = collection_for(row, default);
            if collection != default {
                rows.extend(collection_title(row, &collection).map(|title| Item::new_row(row, title)));
            }
            // A few extra, as an item already in an earlier row is left out of this one.
            let wanted = per_row + 8;
            let docs = match todays_draw(row, &collection, wanted, depth, day) {
                Ok(d) => d,
                Err(e) => {
                    sdk::warn!("{collection}: {e}");
                    failures.push(e);
                    continue;
                }
            };
            let docs = row_docs(docs, || search(&collection_query(&collection, false), wanted, 1).map(|f| f.docs).unwrap_or_default(), &mut shown, per_row);
            let count = docs.len();
            items.extend(docs.into_iter().enumerate().map(|(i, d)| item_for(&d, Some(row), (count - i) as i32)));
        }
        if items.is_empty() {
            return Err(failures.into_iter().next().unwrap_or_else(|| t!("The Internet Archive has nothing in these collections. Check the collections in the plugin's settings.")));
        }
        sdk::info!("{} items", items.len());
        rows.extend(items);
        Ok(rows)
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let Some(title) = title_query(query) else { return Ok(Vec::new()) };
        let collections: Vec<String> = ROWS.iter().map(|(row, _, _, default, _)| collection_for(row, default)).collect();
        Ok(search(&search_query(&title, &collections), limit.clamp(1, 40) as usize, 1)?.docs.iter().map(|d| item_for(d, None, 0)).collect())
    }

    fn resolve(action: &str) -> Result<Action, String> {
        let identifier = action.strip_prefix("play:").ok_or_else(|| {
            sdk::warn!("unknown action {action}");
            t!("This tile is out of date. Refresh the plugin, then try again.")
        })?;
        let meta: Metadata = get_json(&format!("https://archive.org/metadata/{}", encode_path(identifier)))?;
        let file = best_video(&meta.files).ok_or_else(|| t!("This item has no video file the TV can play. Try another one."))?;
        let title = meta.metadata.and_then(|m| m.title.map(|t| t.into_string())).unwrap_or_else(|| identifier.to_string());
        Ok(Action::play(format!("https://archive.org/download/{}/{}", encode_path(identifier), encode_path(&file.name)), title))
    }
}

sdk::export_plugin!(Archive);

#[derive(Deserialize, Default)]
struct SearchResponse {
    response: SearchBody,
}

#[derive(Deserialize, Default)]
struct SearchBody {
    #[serde(default, rename = "numFound")]
    found: usize,
    #[serde(default)]
    docs: Vec<Doc>,
}

/// One page of a search, and how many items match it in all.
struct Found {
    docs: Vec<Doc>,
    total: usize,
}

/// One search hit. archive.org returns most fields as a string or a list of strings.
#[derive(Deserialize, Serialize, Default, Clone, Debug)]
pub struct Doc {
    #[serde(default)]
    pub identifier: String,
    #[serde(default)]
    pub title: Option<Text>,
    #[serde(default)]
    pub year: Option<Text>,
    #[serde(default)]
    pub runtime: Option<Text>,
    #[serde(default)]
    pub description: Option<Text>,
    #[serde(default)]
    pub creator: Option<Text>,
    #[serde(default)]
    pub subject: Option<Text>,
    /// Set on a stored doc, whose description is already plain text and must not be read as
    /// markup again. The search's field list never asks archive.org for it.
    #[serde(default)]
    pub plain: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum Text {
    One(String),
    Many(Vec<String>),
    Number(f64),
    /// Any other shape, such as a list of years, so one odd field does not lose the whole answer.
    Other(serde_json::Value),
}

impl Text {
    pub fn into_string(self) -> String {
        match self {
            Text::One(s) => s,
            Text::Many(v) => v.into_iter().next().unwrap_or_default(),
            Text::Number(n) => format!("{}", n as i64),
            Text::Other(v) => first_text(&v),
        }
    }

    /// Every entry, splitting a string at the semicolons archive.org joins lists with.
    fn into_list(self) -> Vec<String> {
        let all = match self {
            Text::Many(v) => v,
            Text::Other(serde_json::Value::Array(a)) => a.iter().map(first_text).collect(),
            other => vec![other.into_string()],
        };
        all.iter().flat_map(|s| s.split(';')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    }
}

fn first_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.as_i64().map_or_else(|| n.to_string(), |i| i.to_string()),
        serde_json::Value::Array(a) => a.first().map(first_text).unwrap_or_default(),
        _ => String::new(),
    }
}

#[derive(Deserialize, Default)]
struct Metadata {
    #[serde(default)]
    files: Vec<ArchiveFile>,
    #[serde(default)]
    metadata: Option<ItemMeta>,
}

#[derive(Deserialize, Default)]
struct ItemMeta {
    #[serde(default)]
    title: Option<Text>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct ArchiveFile {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub size: Option<Text>,
    /// "true" for files only archive.org's own players may fetch, such as TV News clips.
    #[serde(default)]
    pub private: Option<Text>,
}

impl ArchiveFile {
    fn is_private(&self) -> bool {
        self.private.clone().is_some_and(|p| p.into_string() == "true")
    }
}

/// The collection a row shows: its setting, or the row's own default.
fn collection_for(row: &str, default: &str) -> String {
    host::setting(&format!("{row}_collection")).map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).unwrap_or_else(|| default.to_string())
}

/// A collection's films, leaving out what a living room row should not surprise anyone with.
fn collection_query(collection: &str, well_rated: bool) -> String {
    let base = format!("collection:{} AND {}", quote(collection), suitable());
    if well_rated { format!("{base} AND avg_rating:[4 TO 5] AND num_reviews:[3 TO 100000]") } else { base }
}

/// A title search across the rows' collections, kept to what the rows would show.
fn search_query(title: &str, collections: &[String]) -> String {
    let within: Vec<String> = collections.iter().map(|c| quote(c)).collect();
    format!("{title} AND collection:({}) AND {}", within.join(" OR "), suitable())
}

fn suitable() -> String {
    format!("mediatype:movies AND NOT (subject:({EXCLUDED}) OR title:({EXCLUDED}))")
}

const EXCLUDED: &str = "sex OR adult OR erotic OR erotica OR nudist OR nudism OR nudity OR sexploitation OR burlesque OR striptease";

fn search_url(query: &str, rows: usize, page: usize) -> String {
    format!(
        "https://archive.org/advancedsearch.php?q={}&fl[]=identifier&fl[]=title&fl[]=year&fl[]=runtime&fl[]=description&fl[]=creator&fl[]=subject&sort[]=downloads+desc&rows={rows}&page={page}&output=json",
        encode_query(query)
    )
}

/// One page of `rows` items of a search, most downloaded first, counting pages from 1.
fn search(query: &str, rows: usize, page: usize) -> Result<Found, String> {
    let r: SearchResponse = get_json(&search_url(query, rows, page))?;
    Ok(Found { docs: unique_docs(r.response.docs), total: r.response.found })
}

/// A row's draw as the store keeps it: the day it was made, what it was made for, and how many
/// well-rated items the collection had then.
#[derive(Serialize, Deserialize)]
struct Draw {
    day: i64,
    collection: String,
    wanted: usize,
    total: usize,
    docs: Vec<Doc>,
}

/// The docs a row shows today: the day's draw from the store, or a new one. When a new draw
/// fails, the last draw of the same collection stands until the next refresh tries again.
fn todays_draw(row: &str, collection: &str, wanted: usize, depth: usize, day: i64) -> Result<Vec<Doc>, String> {
    let key = format!("draw:{row}");
    let kept = host::kv_get_string(&key).and_then(|s| serde_json::from_str::<Draw>(&s).ok()).filter(|d| d.collection == collection);
    if let Some(d) = kept.as_ref().filter(|d| d.day == day && d.wanted == wanted) {
        return Ok(d.docs.clone());
    }
    match draw(collection, wanted, depth, kept.as_ref().map(|d| d.total), Chance::for_day(day, collection)) {
        Ok(found) if found.docs.is_empty() && kept.as_ref().is_some_and(|d| !d.docs.is_empty()) => {
            sdk::warn!("{collection}: keeping the last draw, the new one came back empty");
            Ok(kept.map(|d| d.docs).unwrap_or_default())
        }
        Ok(found) => {
            let docs: Vec<Doc> = found.docs.into_iter().filter_map(compact).collect();
            let draw = Draw { day, collection: collection.to_string(), wanted, total: found.total, docs };
            // An empty draw is not kept, so the next refresh draws again.
            if draw.docs.is_empty() {
                sdk::warn!("{collection}: the draw came back empty");
            } else {
                keep_draw(&key, &draw);
            }
            Ok(draw.docs)
        }
        Err(e) => match kept {
            Some(d) if !d.docs.is_empty() => {
                sdk::warn!("{collection}: keeping the last draw, {e}");
                Ok(d.docs)
            }
            _ => Err(e),
        },
    }
}

/// One page of the collection's well-rated items, picked at random among the full pages within
/// `depth` of the top, in an order of its own. `total` is the count the last draw saw, if any.
fn draw(collection: &str, wanted: usize, depth: usize, total: Option<usize>, mut chance: Chance) -> Result<Found, String> {
    let pages = |total: usize| (total.min(depth) / wanted).max(1);
    let query = collection_query(collection, true);
    let page = 1 + chance.below(pages(total.unwrap_or(depth)));
    let mut found = search(&query, wanted, page)?;
    // The collection is smaller than was thought, so draw again from the pages it has.
    if page > pages(found.total) {
        let total = found.total;
        found = search(&query, wanted, 1 + chance.below(pages(total)))?;
    }
    chance.shuffle(&mut found.docs);
    Ok(found)
}

/// A doc cut to what its tile and facts use, so a row's draw fits in one stored value.
/// A doc whose identifier is longer than archive.org allows is left out.
fn compact(d: Doc) -> Option<Doc> {
    if d.identifier.len() > 100 {
        return None;
    }
    let short = |t: Option<Text>, limit: usize| t.map(|t| Text::One(clip(&t.into_string(), limit)));
    Some(Doc {
        identifier: d.identifier,
        title: short(d.title, 200),
        year: short(d.year, 16),
        runtime: short(d.runtime, 16),
        description: d.description.map(|t| Text::One(clip(&plain_text(&t.into_string()), SUMMARY + 80))),
        creator: short(d.creator, 100),
        subject: d.subject.map(|t| Text::Many(genres(t))),
        plain: true,
    })
}

/// Stores a row's draw unless it is too big for one value, in which case the next refresh
/// draws again. Returns whether it was stored.
fn keep_draw(key: &str, draw: &Draw) -> bool {
    let json = serde_json::to_string(draw).unwrap_or_default();
    if json.is_empty() || json.len() > STORED_VALUE {
        sdk::warn!("{}: a draw of {} bytes is too big to keep", draw.collection, json.len());
        return false;
    }
    host::kv_set(key, json.as_bytes());
    true
}

/// The most one value in the store may hold.
const STORED_VALUE: usize = 256 * 1024;

/// Chance from the TV, or the day's number on a Lounge that has none to give.
struct Chance(u64);

impl Chance {
    fn for_day(day: i64, collection: &str) -> Chance {
        let seed = host::random().map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]));
        // Each collection gets its own draw from the day's number.
        Chance(seed.unwrap_or_else(|| collection.bytes().fold(day as u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)))))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number from 0 up to but not including `n`.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn shuffle<T>(&mut self, list: &mut [T]) {
        for i in (1..list.len()).rev() {
            list.swap(i, self.below(i + 1));
        }
    }
}

#[derive(Serialize, Deserialize)]
struct CollectionTitle {
    collection: String,
    title: String,
}

/// The title archive.org gives a collection, fetched once and then kept until the row is
/// pointed at another collection.
fn collection_title(row: &str, collection: &str) -> Option<String> {
    let key = format!("title:{row}");
    if let Some(kept) = host::kv_get_string(&key).and_then(|s| serde_json::from_str::<CollectionTitle>(&s).ok()).filter(|k| k.collection == collection) {
        return Some(kept.title);
    }
    let meta: Metadata = get_json(&format!("https://archive.org/metadata/{}", encode_path(collection))).map_err(|e| sdk::warn!("{collection}: no title, {e}")).ok()?;
    let title = clip(&plain_text(&meta.metadata?.title?.into_string()), ROW_TITLE);
    if title.is_empty() {
        return None;
    }
    host::kv_set(&key, serde_json::to_string(&CollectionTitle { collection: collection.to_string(), title: title.clone() }).unwrap_or_default().as_bytes());
    Some(title)
}

/// A row's docs: the well-rated ones, topped up from `more` when there are fewer than eight,
/// leaving out anything an earlier row already shows.
fn row_docs(mut docs: Vec<Doc>, more: impl FnOnce() -> Vec<Doc>, shown: &mut HashSet<String>, per_row: usize) -> Vec<Doc> {
    docs.retain(|d| !shown.contains(&d.identifier));
    if docs.len() < 8 {
        for d in more() {
            if !shown.contains(&d.identifier) && !docs.iter().any(|x| x.identifier == d.identifier) {
                docs.push(d);
            }
        }
    }
    docs.truncate(per_row);
    shown.extend(docs.iter().map(|d| d.identifier.clone()));
    docs
}

/// Docs with an identifier, each identifier once.
fn unique_docs(docs: Vec<Doc>) -> Vec<Doc> {
    let mut seen = HashSet::new();
    docs.into_iter().filter(|d| !d.identifier.is_empty() && seen.insert(d.identifier.clone())).collect()
}

fn get_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    let r = sdk::fetch_online(&service(), &HttpRequest::get(url))?;
    if !r.ok() {
        sdk::warn!("HTTP {} for {}", r.status, sdk::redact_url(url));
        return Err(sdk::online_error(&service(), r.status));
    }
    serde_json::from_str(&r.body).map_err(|e| {
        sdk::warn!("unexpected answer from archive.org: {e}");
        sdk::unreadable(&service(), "archive.org")
    })
}

fn item_for(d: &Doc, row: Option<&str>, weight: i32) -> Item {
    let title = d.title.clone().map(Text::into_string).unwrap_or_else(|| d.identifier.clone());
    let year = d.year.clone().map(Text::into_string).filter(|y| !y.is_empty());
    let creator = d.creator.clone().map(Text::into_string).filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case(&title));
    let description = d.description.clone().map(|t| if d.plain { t.into_string() } else { plain_text(&t.into_string()) }).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&title));
    let blurb = || description.as_deref().map(first_sentence).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&title));
    let year_number = year.as_deref().and_then(year_of);
    let subtitle = match (year, creator) {
        (Some(y), Some(c)) => Some(format!("{y}, {c}")),
        (Some(y), None) => Some(y),
        (None, Some(c)) => Some(c),
        (None, None) => blurb(),
    }
    .filter(|s| !s.eq_ignore_ascii_case(&title))
    .or_else(blurb);
    Item {
        id: format!("item:{}", d.identifier),
        title,
        subtitle,
        duration_ms: d.runtime.clone().and_then(|r| parse_runtime(&r.into_string())),
        thumbnail: Some(format!("https://archive.org/services/img/{}", d.identifier)),
        row: row.map(Into::into),
        weight,
        action: Action { resolve: Some(format!("play:{}", d.identifier)), ..Default::default() },
        year: year_number,
        genres: d.subject.clone().map(genres).unwrap_or_default(),
        summary: description.map(|s| clip(&s, SUMMARY)),
        ..Default::default()
    }
}

/// As much of a summary as the TV keeps.
const SUMMARY: usize = 320;

/// As much of a row's title as the TV shows.
const ROW_TITLE: usize = 60;

/// The year a text such as "1940" or "1940-05-01" opens with.
fn year_of(s: &str) -> Option<i32> {
    let s = s.trim();
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits != 4 {
        return None;
    }
    s[..4].parse().ok().filter(|y| (1850..=2200).contains(y))
}

/// The genres among an item's subjects, which are mostly free tags such as cast names, up to
/// four and in the order the item lists them.
fn genres(subject: Text) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in subject.into_list() {
        let Some(genre) = GENRES.iter().find(|(names, _)| names.split('|').any(|n| n.eq_ignore_ascii_case(&tag))).map(|(_, g)| g.to_string()) else { continue };
        if !out.contains(&genre) {
            out.push(genre);
        }
        if out.len() == 4 {
            break;
        }
    }
    out
}

/// Subject tags that name a genre, and the genre's name.
const GENRES: [(&str, &str); 20] = [
    ("comedy|comedies", "Comedy"),
    ("drama", "Drama"),
    ("horror", "Horror"),
    ("thriller|suspense", "Thriller"),
    ("mystery", "Mystery"),
    ("crime", "Crime"),
    ("noir|film noir", "Film noir"),
    ("romance", "Romance"),
    ("western|westerns", "Western"),
    ("war", "War"),
    ("adventure", "Adventure"),
    ("action", "Action"),
    ("science fiction|sci-fi|scifi", "Science fiction"),
    ("fantasy", "Fantasy"),
    ("musical|musicals", "Musical"),
    ("documentary", "Documentary"),
    ("animation|cartoon|cartoons", "Animation"),
    ("family", "Family"),
    ("sitcom", "Sitcom"),
    ("silent|silent film", "Silent film"),
];

/// Text without HTML tags, comments, scripts, styles and entities, without control and
/// text direction characters, and with its runs of white space made single spaces. It reads
/// the text once, so what an entity decodes to is never taken for markup.
fn plain_text(s: &str) -> String {
    let mut reader = Markup { s, lower: s.to_ascii_lowercase(), tags_close: true, comments_close: true, quotes_close: true };
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    while let Some(c) = s[at..].chars().next() {
        let after = at + c.len_utf8();
        if c == '<'
            && let Some(end) = reader.skip(after, &mut out)
        {
            at = end;
            continue;
        }
        if c == '&'
            && let Some((decoded, len)) = entity(&s[after..])
        {
            push_plain(&mut out, decoded);
            at = after + len;
            continue;
        }
        push_plain(&mut out, c);
        at = after;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Adds `c` to plain text: white space as a space, and no control or text direction character.
fn push_plain(out: &mut String, c: char) {
    if c.is_whitespace() {
        out.push(' ');
    } else if !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') {
        out.push(c);
    }
}

/// Finds where markup ends. Once a search for the end of a tag or a comment has failed, none
/// follows, so later ones are not searched for and the text is read in linear time.
struct Markup<'a> {
    s: &'a str,
    /// `s` in lower case, at the same byte offsets.
    lower: String,
    tags_close: bool,
    comments_close: bool,
    quotes_close: bool,
}

/// The elements of HTML, the obsolete ones included. A `<` before anything else is text, as in
/// `x<y`, unless the name holds a `:` or `-` as Word's markup and custom elements do.
const TAGS: [&str; 140] = [
    "a", "abbr", "acronym", "address", "applet", "area", "article", "aside", "audio", "b", "base", "basefont", "bdi", "bdo", "bgsound", "big",
    "blink", "blockquote", "body", "br", "button", "canvas", "caption", "center", "cite", "code", "col", "colgroup", "data", "datalist", "dd",
    "del", "details", "dfn", "dialog", "dir", "div", "dl", "dt", "em", "embed", "fieldset", "figcaption", "figure", "font", "footer", "form",
    "frame", "frameset", "h1", "h2", "h3", "h4", "h5", "h6", "head", "header", "hgroup", "hr", "html", "i", "iframe", "image", "img", "input",
    "ins", "kbd", "keygen", "label", "legend", "li", "link", "main", "map", "mark", "marquee", "math", "menu", "menuitem", "meta", "meter",
    "nav", "nobr", "noembed", "noframes", "noscript", "object", "ol", "optgroup", "option", "output", "p", "param", "picture", "plaintext",
    "pre", "progress", "q", "rb", "rp", "rt", "rtc", "ruby", "s", "samp", "script", "search", "section", "select", "slot", "small", "source",
    "spacer", "span", "strike", "strong", "style", "sub", "summary", "sup", "svg", "table", "tbody", "td", "template", "textarea", "tfoot",
    "th", "thead", "time", "title", "tr", "track", "tt", "u", "ul", "var", "video", "wbr", "xmp",
];

/// Tags within a line, which join the words around them instead of parting them.
const INLINE: [&str; 37] = [
    "a", "abbr", "acronym", "b", "bdi", "bdo", "big", "blink", "cite", "code", "data", "del", "dfn", "em", "font", "i", "ins", "kbd", "label",
    "mark", "nobr", "q", "rb", "rp", "rt", "ruby", "s", "samp", "small", "span", "strike", "strong", "sub", "sup", "time", "tt", "u",
];

impl Markup<'_> {
    /// Where the markup that opens with a `<` just before `at` ends, adding a space to `out`
    /// where it parts words. Nothing when that `<` is text.
    fn skip(&mut self, at: usize, out: &mut String) -> Option<usize> {
        let rest = &self.lower[at..];
        if let Some(comment) = rest.strip_prefix("!--") {
            if !self.comments_close {
                return None;
            }
            let Some(end) = comment.find("-->") else {
                self.comments_close = false;
                return None;
            };
            out.push(' ');
            return Some(at + 3 + end + 3);
        }
        let closing = rest.starts_with('/');
        let named = &rest[usize::from(closing)..];
        let name_len = named.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-')).count();
        let name = named[..name_len].to_string();
        let declaration = !closing && rest.starts_with('!');
        let ends_name = matches!(named[name_len..].chars().next(), Some('>' | '/') | Some(' ' | '\t' | '\n' | '\r'));
        let known = TAGS.contains(&name.as_str()) || (name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.contains([':', '-']));
        if !declaration && !(known && ends_name) {
            return None;
        }
        let gt = self.tag_end(at + usize::from(closing) + name_len)?;
        let mut end = gt + 1;
        if !closing && (name == "script" || name == "style") {
            // Its contents go with it, to the end of the text when it is never closed.
            end = match self.lower[end..].find(&format!("</{name}")) {
                Some(close) => self.lower[end + close..].find('>').map_or(self.s.len(), |gt| end + close + gt + 1),
                None => self.s.len(),
            };
        }
        // Word's namespaced tags, such as a place name's, sit within a line.
        if declaration || !(INLINE.contains(&name.as_str()) || name.contains(':')) {
            out.push(' ');
        }
        Some(end)
    }

    /// The `>` that ends a tag whose attributes start at `from`, passing over quoted values.
    /// After a quote that never closes, quotes are no longer heeded, which keeps this linear.
    fn tag_end(&mut self, from: usize) -> Option<usize> {
        if !self.tags_close {
            return None;
        }
        if self.quotes_close {
            let mut quote = None;
            for (i, b) in self.lower.as_bytes()[from..].iter().enumerate() {
                match (quote, b) {
                    (None, b'>') => return Some(from + i),
                    (None, b'"' | b'\'') => quote = Some(*b),
                    (Some(q), b) if q == *b => quote = None,
                    _ => {}
                }
            }
            if quote.is_none() {
                self.tags_close = false;
                return None;
            }
            self.quotes_close = false;
        }
        let found = self.lower[from..].find('>').map(|gt| from + gt);
        self.tags_close = found.is_some();
        found
    }
}

/// The character an entity such as `amp;` or `#39;` stands for, and its length.
fn entity(s: &str) -> Option<(char, usize)> {
    let end = s.char_indices().take(10).find(|(_, c)| *c == ';')?.0;
    let name = &s[..end];
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "rsquo" | "lsquo" => '\'',
        "rdquo" | "ldquo" => '"',
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(code)?
        }
    };
    Some((c, end + 1))
}

/// The file to play: archive.org's own h.264 copies first, then an uploaded MP4, then whatever
/// the player stands a chance with. Several files of one kind are usually a series or a film in
/// parts, so the first by name plays.
pub fn best_video(files: &[ArchiveFile]) -> Option<&ArchiveFile> {
    const ORDER: [&str; 8] = ["h.264", "h.264 IA", "h.264 HD", "h.264 MPEG4", "MPEG4", "HiRes MPEG4", "512Kb MPEG4", "Ogg Video"];
    let open = || files.iter().filter(|f| !f.is_private());
    for format in ORDER {
        if let Some(f) = open().filter(|f| f.format == format).min_by_key(|f| natural_key(&f.name)) {
            return Some(f);
        }
    }
    open().filter(|f| f.name.to_ascii_lowercase().ends_with(".mp4")).min_by_key(|f| natural_key(&f.name))
}

/// `name` in lower case with each run of digits padded, so "Episode 2" sorts before "Episode 10".
fn natural_key(name: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push_str(&format!("{digits:0>20}"));
            digits.clear();
        }
        out.push(c);
    }
    if !digits.is_empty() {
        out.push_str(&format!("{digits:0>20}"));
    }
    out
}

/// "1:31:44", "72 min." or "20:33" → milliseconds.
pub fn parse_runtime(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(min) = s.strip_suffix("min.").or_else(|| s.strip_suffix("min")).or_else(|| s.strip_suffix("minutes")) {
        return min.trim().parse::<i64>().ok().map(|m| m * 60_000);
    }
    let parts: Vec<i64> = s.split(':').map(|p| p.trim().parse::<i64>().ok()).collect::<Option<Vec<_>>>()?;
    let seconds = match parts.as_slice() {
        [h, m, sec] => h * 3600 + m * 60 + sec,
        [m, sec] => m * 60 + sec,
        _ => return None,
    };
    Some(seconds * 1000)
}

fn first_sentence(s: &str) -> String {
    let s = s.replace('\n', " ");
    let end = s.find(". ").map(|i| i + 1).unwrap_or(s.len());
    clip(s[..end].trim(), 80)
}

/// `s` if it fits in `limit` bytes, otherwise cut at the last white space before the limit and
/// ended with "…".
fn clip(s: &str, limit: usize) -> String {
    if s.len() <= limit {
        return s.to_string();
    }
    let mut cut = limit;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    let head = &s[..cut];
    let head = head.rfind(char::is_whitespace).map_or(head, |space| &head[..space]).trim_end();
    format!("{head}…")
}

/// A title search that finds titles while a word is still being typed: every word must appear,
/// and the last may be the start of one. Lucene's syntax characters are dropped and words are
/// lowercased, so a typed "and" or "or" stays a word.
fn title_query(typed: &str) -> Option<String> {
    let words: Vec<String> = typed
        .split_whitespace()
        .map(|w| w.chars().filter(|c| c.is_alphanumeric() || *c == '\'').collect::<String>().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    let (last, rest) = words.split_last()?;
    let mut terms = rest.to_vec();
    terms.push(if last.chars().count() >= 3 { format!("{last}*") } else { last.clone() });
    Some(format!("title:({})", terms.join(" AND ")))
}

fn quote(s: &str) -> String {
    let cleaned: String = s.chars().filter(|c| !matches!(c, '"' | '(' | ')' | ':' | '[' | ']')).collect();
    if cleaned.contains(' ') { format!("\"{}\"", cleaned.trim()) } else { cleaned }
}

fn encode_query(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn encode_path(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_name_the_archive_and_settings_name_the_collection() {
        let m = <Archive as sdk::Plugin>::manifest();
        assert_eq!(m.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Feature films on the Internet Archive", "Classic cartoons on the Internet Archive", "Classic television on the Internet Archive"]);
        assert_eq!(m.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["films", "cartoons", "tv"]);
        assert_eq!((m.settings[0].key.as_str(), m.settings[0].label.as_str()), ("films_collection", "Feature films collection"));
    }

    #[test]
    fn runtimes_parse() {
        assert_eq!(parse_runtime("1:31:44"), Some(5_504_000));
        assert_eq!(parse_runtime("20:33"), Some(1_233_000));
        assert_eq!(parse_runtime("72 min."), Some(4_320_000));
        assert_eq!(parse_runtime("soon"), None);
    }

    #[test]
    fn the_mp4_wins() {
        let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "x.ogv", "format": "Ogg Video", "size": "390213679"},
            {"name": "x.mpeg", "format": "MPEG2", "size": "3292094468"},
            {"name": "x.mp4", "format": "h.264", "size": "575274912"},
            {"name": "__ia_thumb.jpg", "format": "Item Tile", "size": "12290"}
        ]"#).unwrap();
        assert_eq!(best_video(&files).unwrap().name, "x.mp4");
    }

    #[test]
    fn search_keeps_to_the_rows_collections_and_their_filter() {
        let q = search_query("title:(girl*)", &["feature_films".into(), "classic_tv".into()]);
        assert!(q.starts_with("title:(girl*) AND collection:(feature_films OR classic_tv) AND mediatype:movies AND NOT ("), "{q}");
        assert!(q.contains("burlesque"));
        assert!(collection_query("feature_films", false).ends_with(&suitable()));
    }

    #[test]
    fn a_series_plays_from_its_first_episode() {
        let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "Season 1 - 010 - The Fair.mp4", "format": "h.264", "size": "900"},
            {"name": "Season 1 - 002 - The Cow.mp4", "format": "h.264", "size": "300"},
            {"name": "Season 1 - 1 - Pilot.mp4", "format": "h.264", "size": "200"}
        ]"#).unwrap();
        assert_eq!(best_video(&files).unwrap().name, "Season 1 - 1 - Pilot.mp4");
    }

    #[test]
    fn private_files_are_never_chosen() {
        let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "news.mp4", "format": "h.264", "private": "true"},
            {"name": "news.ogv", "format": "Ogg Video"}
        ]"#).unwrap();
        assert_eq!(best_video(&files).unwrap().name, "news.ogv");
        assert!(best_video(&files[..1]).is_none());
    }

    #[test]
    fn an_odd_field_does_not_lose_the_answer() {
        let r: SearchResponse = serde_json::from_str(r#"{"response": {"docs": [
            {"identifier": "a", "title": "A", "year": [1925, 1926], "creator": {"name": "x"}},
            {"identifier": "b", "title": "B"}
        ]}}"#).unwrap();
        assert_eq!(item_for(&r.response.docs[0], None, 0).subtitle.as_deref(), Some("1925"));
        assert_eq!(r.response.docs.len(), 2);
    }

    #[test]
    fn search_docs_read_mixed_field_shapes() {
        let r: SearchResponse = serde_json::from_str(r#"{"response": {"docs": [
            {"identifier": "his_girl_friday", "title": "His Girl Friday", "year": "1940", "runtime": "1:31:44", "description": ["Hilarious. Really."]},
            {"identifier": "two", "title": ["Two"], "year": 1925, "creator": "two"}
        ]}}"#).unwrap();
        let a = item_for(&r.response.docs[0], Some("films"), 2);
        assert_eq!(a.title, "His Girl Friday");
        assert_eq!(a.subtitle.as_deref(), Some("1940"));
        assert_eq!(a.duration_ms, Some(5_504_000));
        assert_eq!(a.action.resolve.as_deref(), Some("play:his_girl_friday"));
        let b = item_for(&r.response.docs[1], None, 0);
        assert_eq!(b.subtitle.as_deref(), Some("1925"));
    }

    #[test]
    fn an_identifier_appears_once() {
        let r: SearchResponse = serde_json::from_str(r#"{"response": {"docs": [
            {"identifier": "a"}, {"identifier": ""}, {"identifier": "b"}, {"identifier": "a"}
        ]}}"#).unwrap();
        let ids: Vec<String> = unique_docs(r.response.docs).into_iter().map(|d| d.identifier).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn an_item_in_two_rows_shows_in_the_first() {
        let doc = |id: &str| Doc { identifier: id.into(), ..Default::default() };
        let mut shown = HashSet::new();
        let films = row_docs(vec![doc("a"), doc("b"), doc("c")], Vec::new, &mut shown, 24);
        let tv = row_docs(vec![doc("b"), doc("d")], || vec![doc("a"), doc("e"), doc("d")], &mut shown, 24);
        let ids = |docs: &[Doc]| docs.iter().map(|d| d.identifier.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&films), ["a", "b", "c"]);
        assert_eq!(ids(&tv), ["d", "e"]);
        let items: Vec<Item> = films.iter().chain(&tv).map(|d| item_for(d, Some("films"), 0)).collect();
        assert_eq!(items.iter().map(|i| &i.id).collect::<HashSet<_>>().len(), 5);
    }

    use sdk::testing::Host;
    use sdk::{HttpResponse, ItemKind, Plugin};

    const WANTED: usize = 12;

    fn on_day(day: i64) -> RefreshContext {
        RefreshContext { now_ms: day * DAY_MS + 12 * 3_600_000, ..Default::default() }
    }

    fn docs_json(ids: &[String], total: usize) -> String {
        let docs: Vec<String> = ids.iter().map(|id| format!(r#"{{"identifier": "{id}", "title": "{id}", "year": "1950"}}"#)).collect();
        format!(r#"{{"responseHeader": {{"status": 0}}, "response": {{"numFound": {total}, "start": 0, "docs": [{}]}}}}"#, docs.join(","))
    }

    /// A collection of `total` well-rated items as archive.org pages it, with an empty page past
    /// its end, and its other items for the top-up.
    fn shelf(tv: &Host, collection: &str, total: usize) {
        for page in 1..=50 {
            let ids: Vec<String> = ((page - 1) * WANTED..(page * WANTED).min(total)).map(|i| format!("{collection}-{i}")).collect();
            tv.answer(&search_url(&collection_query(collection, true), WANTED, page), &docs_json(&ids, total));
        }
        let more: Vec<String> = (0..WANTED).map(|i| format!("{collection}-more-{i}")).collect();
        tv.answer(&search_url(&collection_query(collection, false), WANTED, 1), &docs_json(&more, 5000));
    }

    fn archive(tv: &Host) {
        tv.set("per_row", "4");
        shelf(tv, "feature_films", 1092);
        shelf(tv, "classic_cartoons", 400);
        shelf(tv, "classic_tv", 790);
    }

    /// The other rows as `archive` answers them, and only the films row's top-up.
    fn all_but_films(tv: &Host) {
        tv.set("per_row", "4");
        shelf(tv, "classic_cartoons", 400);
        shelf(tv, "classic_tv", 790);
        let more: Vec<String> = (0..WANTED).map(|i| format!("feature_films-more-{i}")).collect();
        tv.answer(&search_url(&collection_query("feature_films", false), WANTED, 1), &docs_json(&more, 5000));
    }

    fn row(items: &[Item], row: &str) -> Vec<String> {
        items.iter().filter(|i| i.row.as_deref() == Some(row)).map(|i| i.id.trim_start_matches("item:").to_string()).collect()
    }

    /// The page each id came from, by its place in the collection.
    fn pages(ids: &[String]) -> HashSet<usize> {
        ids.iter().filter_map(|id| id.rsplit('-').next()?.parse::<usize>().ok()).map(|i| i / WANTED + 1).collect()
    }

    fn page_of(url: &str) -> usize {
        url.split("&page=").nth(1).and_then(|p| p.split('&').next()).and_then(|p| p.parse().ok()).unwrap()
    }

    #[test]
    fn a_row_is_drawn_once_a_day() {
        let tv = Host::of::<Archive>();
        archive(&tv);
        let first = Archive::refresh(&on_day(20_000)).unwrap();
        assert_eq!(tv.requests().len(), 3, "one page for each row");
        let films = row(&first, "films");
        assert_eq!(films.len(), 4);
        let page = pages(&films);
        assert_eq!(page.len(), 1, "{films:?}");
        assert!(page.iter().all(|p| (1..=480 / WANTED).contains(p)), "{page:?}");
        assert!(tv.kept("draw:films").is_some());

        // A later refresh the same day shows the same tiles and asks archive.org nothing.
        let again = Archive::refresh(&RefreshContext { now_ms: 20_000 * DAY_MS + 23 * 3_600_000, ..Default::default() }).unwrap();
        assert_eq!(tv.requests().len(), 3);
        assert_eq!(again.iter().map(|i| &i.id).collect::<Vec<_>>(), first.iter().map(|i| &i.id).collect::<Vec<_>>());

        // Each new day draws again, and over a week the row shows more than one part of the collection.
        let mut seen = page;
        for day in 20_001..20_008 {
            let before = tv.requests().len();
            let items = Archive::refresh(&on_day(day)).unwrap();
            assert_eq!(tv.requests().len(), before + 3);
            seen.extend(pages(&row(&items, "films")));
        }
        assert!(seen.len() > 3, "{seen:?}");
    }

    #[test]
    fn a_day_starts_at_midnight_on_the_tv() {
        let tv = Host::of::<Archive>();
        archive(&tv);
        Archive::refresh(&RefreshContext { now_ms: 20_000 * DAY_MS + 22 * 3_600_000, utc_offset_minutes: 0, ..Default::default() }).unwrap();
        // 23:00 UTC is already the next day two hours east of it.
        Archive::refresh(&RefreshContext { now_ms: 20_000 * DAY_MS + 23 * 3_600_000, utc_offset_minutes: 120, ..Default::default() }).unwrap();
        assert_eq!(tv.requests().len(), 6);
    }

    #[test]
    fn a_failed_draw_keeps_the_last_one_until_the_next_refresh() {
        let kept: Vec<(String, Vec<u8>)>;
        let shown;
        {
            let tv = Host::of::<Archive>();
            archive(&tv);
            shown = Archive::refresh(&on_day(20_000)).unwrap();
            kept = ["draw:films", "draw:cartoons", "draw:tv"].iter().map(|k| (k.to_string(), tv.kept(k).unwrap())).collect();
        }
        let tv = Host::of::<Archive>();
        tv.set("per_row", "4");
        for (k, v) in &kept {
            tv.keep(k, v);
        }
        for (collection, slow) in [("feature_films", true), ("classic_cartoons", false), ("classic_tv", true)] {
            for page in 1..=50 {
                let url = search_url(&collection_query(collection, true), WANTED, page);
                if slow {
                    tv.fail("GET", &url, "archive.org did not answer in time");
                } else {
                    tv.answer_with("GET", &url, HttpResponse { status: 503, body: "Service Unavailable".into(), ..Default::default() });
                }
            }
        }
        let next_day = Archive::refresh(&on_day(20_001)).unwrap();
        assert_eq!(next_day.iter().map(|i| &i.id).collect::<Vec<_>>(), shown.iter().map(|i| &i.id).collect::<Vec<_>>());
        assert_eq!(tv.kept("draw:films").unwrap(), kept[0].1, "the failed day is not kept as drawn");

        // Once archive.org answers again, the next refresh that day draws anew.
        drop(tv);
        let tv = Host::of::<Archive>();
        for (k, v) in &kept {
            tv.keep(k, v);
        }
        archive(&tv);
        Archive::refresh(&on_day(20_001)).unwrap();
        assert_eq!(tv.requests().len(), 3);
        let draw: Draw = serde_json::from_slice(&tv.kept("draw:films").unwrap()).unwrap();
        assert_eq!(draw.day, 20_001);
    }

    #[test]
    fn with_nothing_drawn_a_failure_is_said() {
        let tv = Host::of::<Archive>();
        for (_, _, _, collection, _) in ROWS {
            for page in 1..=50 {
                tv.answer_with("GET", &search_url(&collection_query(collection, true), 32, page), HttpResponse { status: 503, ..Default::default() });
            }
        }
        let e = Archive::refresh(&on_day(20_000)).unwrap_err();
        assert!(e.contains("Internet Archive"), "{e}");
        assert!(tv.kept("draw:films").is_none());
    }

    #[test]
    fn an_older_lounge_draws_by_the_day() {
        let draw_on = |day: i64| {
            let tv = Host::of::<Archive>();
            tv.lounge(None);
            archive(&tv);
            row(&Archive::refresh(&on_day(day)).unwrap(), "films")
        };
        assert_eq!(draw_on(20_000), draw_on(20_000));
        let week: HashSet<usize> = (20_000..20_007).flat_map(|d| pages(&draw_on(d))).collect();
        assert!(week.len() > 3, "{week:?}");
    }

    #[test]
    fn a_small_collection_shows_its_one_page_topped_up() {
        let tv = Host::of::<Archive>();
        archive(&tv);
        tv.set("cartoons_collection", "fleischer");
        shelf(&tv, "fleischer", 5);
        tv.answer("https://archive.org/metadata/fleischer", r#"{"metadata": {"identifier": "fleischer", "title": "Fleischer Studios"}}"#);
        let items = Archive::refresh(&on_day(20_000)).unwrap();
        let cartoons = row(&items, "cartoons");
        assert_eq!(cartoons.len(), 4);
        assert!(cartoons.iter().all(|id| id.starts_with("fleischer-")));
        let asked: Vec<usize> = tv.requests().iter().filter(|r| r.url.contains("fleischer") && r.url.contains("avg_rating")).map(|r| page_of(&r.url)).collect();
        // Not knowing its size, the first draw may guess a page past its end, then takes page 1.
        assert!(asked.len() <= 2 && asked.last() == Some(&1), "{asked:?}");
        assert!(tv.requests().iter().any(|r| r.url.contains("fleischer") && !r.url.contains("avg_rating") && r.url.contains("advancedsearch")), "the short row is topped up");

        // The next day it already knows the collection has one page.
        let before = tv.requests().len();
        Archive::refresh(&on_day(20_001)).unwrap();
        let asked: Vec<usize> = tv.requests()[before..].iter().filter(|r| r.url.contains("fleischer") && r.url.contains("avg_rating")).map(|r| page_of(&r.url)).collect();
        assert_eq!(asked, [1]);
    }

    #[test]
    fn a_row_pointed_elsewhere_is_named_after_its_collection() {
        let tv = Host::of::<Archive>();
        archive(&tv);
        tv.set("films_collection", "silent_films");
        shelf(&tv, "silent_films", 300);
        tv.fail("GET", "https://archive.org/metadata/silent_films", "archive.org did not answer in time");
        tv.answer("https://archive.org/metadata/silent_films", r#"{"files": [], "metadata": {"identifier": "silent_films", "title": "Silent Films", "mediatype": "collection"}}"#);
        let titled = |items: &[Item]| items.iter().filter(|i| i.kind == ItemKind::Row).map(|i| (i.id.clone(), i.title.clone())).collect::<Vec<_>>();

        // Without an answer the manifest's title stands, and the next refresh asks again.
        assert!(titled(&Archive::refresh(&on_day(20_000)).unwrap()).is_empty());
        let items = Archive::refresh(&on_day(20_000)).unwrap();
        assert_eq!(titled(&items), [("films".to_string(), "Silent Films".to_string())]);
        assert_eq!(items[0].kind, ItemKind::Row);
        let asked = |tv: &Host| tv.requests().iter().filter(|r| r.url.contains("/metadata/")).count();
        assert_eq!(asked(&tv), 2);

        // Kept, it costs no fetch, even on a new day.
        let items = Archive::refresh(&on_day(20_001)).unwrap();
        assert_eq!(titled(&items).len(), 1);
        assert_eq!(asked(&tv), 2);

        // Back on the default collection, the manifest's title is the row's again.
        tv.set("films_collection", "feature_films");
        assert!(titled(&Archive::refresh(&on_day(20_001)).unwrap()).is_empty());
    }

    #[test]
    fn items_carry_their_year_genres_and_summary() {
        let r: SearchResponse = serde_json::from_str(r#"{"response": {"numFound": 1, "docs": [
            {"identifier": "Pygmalion", "title": "Pygmalion", "year": "1938", "subject": ["Comedy", "Drama", "Romance", "Wendy Hiller", "Leslie Howard", "comedy"],
             "description": "Loosely based on the Greek myth &quot;Pygmalion&quot;. The snobbish &amp; intellectual Professor Higgins makes a bet."},
            {"identifier": "his_girl_friday", "title": "His Girl Friday", "year": "1940-01-18", "subject": "romance;comedy"},
            {"identifier": "odd", "title": "Odd", "year": "c. 1930", "subject": "Leslie Howard"}
        ]}}"#).unwrap();
        let a = item_for(&r.response.docs[0], None, 0);
        assert_eq!(a.year, Some(1938));
        assert_eq!(a.genres, ["Comedy", "Drama", "Romance"]);
        assert_eq!(a.summary.as_deref(), Some("Loosely based on the Greek myth \"Pygmalion\". The snobbish & intellectual Professor Higgins makes a bet."));
        assert_eq!(a.subtitle.as_deref(), Some("1938"));
        let b = item_for(&r.response.docs[1], None, 0);
        assert_eq!((b.year, b.genres.as_slice(), b.summary.as_deref()), (Some(1940), &["Romance".to_string(), "Comedy".to_string()][..], None));
        let c = item_for(&r.response.docs[2], None, 0);
        assert_eq!((c.year, c.genres.len()), (None, 0));
    }

    #[test]
    fn a_draw_fits_in_one_value() {
        let tv = Host::of::<Archive>();
        tv.set("per_row", "60");
        let long = format!("<p>{}</p>", "A very long description of a film that goes on. ".repeat(400));
        for (_, _, _, collection, _) in ROWS {
            for page in 1..=50 {
                let docs: Vec<String> = (0..68).map(|i| format!(r#"{{"identifier": "{collection}-{page}-{i}", "description": {long:?}, "subject": {:?}}}"#, vec!["drama"; 200])).collect();
                tv.answer(&search_url(&collection_query(collection, true), 68, page), &format!(r#"{{"response": {{"numFound": 3400, "docs": [{}]}}}}"#, docs.join(",")));
            }
        }
        let items = Archive::refresh(&on_day(20_000)).unwrap();
        assert_eq!(row(&items, "films").len(), 60);
        assert!(tv.kept("draw:films").unwrap().len() < STORED_VALUE);
        let again = Archive::refresh(&on_day(20_000)).unwrap();
        assert_eq!(again, items);
    }

    #[test]
    fn every_stored_field_is_cut_to_what_tiles_use() {
        let tv = Host::of::<Archive>();
        all_but_films(&tv);
        let crowd = serde_json::to_string(&vec!["Somebody Else Entirely"; 15_000]).unwrap();
        let years = serde_json::to_string(&vec![1950; 20_000]).unwrap();
        let odd = format!(
            r#"{{"identifier": "odd", "title": {:?}, "creator": {crowd}, "year": {years}, "runtime": {:?}, "description": "Short."}}"#,
            "Title ".repeat(20_000),
            "9".repeat(50_000)
        );
        for page in 1..=50 {
            tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &format!(r#"{{"response": {{"numFound": 1092, "docs": [{odd}]}}}}"#));
        }
        let items = Archive::refresh(&on_day(20_000)).unwrap();
        let kept = tv.kept("draw:films").expect("the draw is kept");
        assert!(kept.len() < 2_000, "{}", kept.len());
        let film = items.iter().find(|i| i.id == "item:odd").unwrap();
        assert_eq!(film.year, Some(1950));
        assert_eq!(film.subtitle.as_deref(), Some("1950, Somebody Else Entirely"));
        assert_eq!(Archive::refresh(&on_day(20_000)).unwrap(), items);
    }

    #[test]
    fn a_draw_too_big_to_keep_is_not_kept() {
        let tv = Host::of::<Archive>();
        let huge = Doc { identifier: "x".into(), description: Some(Text::One("x".repeat(STORED_VALUE))), ..Default::default() };
        let draw = Draw { day: 1, collection: "feature_films".into(), wanted: 32, total: 1, docs: vec![huge] };
        assert!(!keep_draw("draw:films", &draw));
        assert!(tv.kept("draw:films").is_none());
        assert!(tv.logs().iter().any(|l| l.contains("too big to keep")), "{:?}", tv.logs());
    }

    #[test]
    fn an_empty_answer_keeps_the_last_draw() {
        let kept;
        let shown;
        {
            let tv = Host::of::<Archive>();
            archive(&tv);
            shown = row(&Archive::refresh(&on_day(20_000)).unwrap(), "films");
            kept = tv.kept("draw:films").unwrap();
        }
        let tv = Host::of::<Archive>();
        all_but_films(&tv);
        tv.keep("draw:films", &kept);
        for page in 1..=50 {
            tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &docs_json(&[], 0));
        }
        let items = Archive::refresh(&on_day(20_001)).unwrap();
        assert_eq!(row(&items, "films"), shown);
        assert_eq!(tv.kept("draw:films").unwrap(), kept);
    }

    #[test]
    fn an_empty_first_draw_is_not_kept() {
        let tv = Host::of::<Archive>();
        all_but_films(&tv);
        for page in 1..=50 {
            tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &docs_json(&[], 0));
        }
        let items = Archive::refresh(&on_day(20_000)).unwrap();
        assert!(row(&items, "films").iter().all(|id| id.starts_with("feature_films-more-")));
        assert!(tv.kept("draw:films").is_none());
        let before = tv.requests().len();
        Archive::refresh(&on_day(20_000)).unwrap();
        assert!(tv.requests()[before..].iter().any(|r| r.url.contains("feature_films") && r.url.contains("avg_rating")), "the next refresh draws again");
    }

    #[test]
    fn a_stored_description_is_read_as_markup_once() {
        let tv = Host::of::<Archive>();
        all_but_films(&tv);
        let doc = r#"{"identifier": "night", "title": "Night", "description": "&amp;lt;b&amp;gt; falls &lt;i&gt;slowly&lt;/i&gt;."}"#;
        for page in 1..=50 {
            tv.answer(&search_url(&collection_query("feature_films", true), WANTED, page), &format!(r#"{{"response": {{"numFound": 1092, "docs": [{doc}]}}}}"#));
        }
        let summary = |items: Vec<Item>| items.into_iter().find(|i| i.id == "item:night").and_then(|i| i.summary);
        let first = summary(Archive::refresh(&on_day(20_000)).unwrap());
        assert_eq!(first.as_deref(), Some("&lt;b&gt; falls <i>slowly</i>."));
        assert_eq!(summary(Archive::refresh(&on_day(20_000)).unwrap()), first);
    }

    #[test]
    fn a_long_text_is_cut_between_words() {
        let long = "An extraordinarily long opening without any sentence end that runs well past the room a tile has for it";
        let cut = first_sentence(long);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(long.starts_with(cut.trim_end_matches('…')));
        assert!(long[cut.trim_end_matches('…').len()..].starts_with(' '), "{cut}");
        assert_eq!(first_sentence("Short and whole"), "Short and whole");
        assert_eq!(first_sentence("One sentence. And another."), "One sentence.");
        let wide = "é".repeat(60);
        assert!(first_sentence(&wide).ends_with('…'));
        assert_eq!(clip("one two\u{a0}three", 12), "one two…");
        assert_eq!(clip("one two\nthree", 11), "one two…");
        assert_eq!(clip("one\ttwo", 7), "one\ttwo");
    }

    #[test]
    fn markup_never_reaches_a_tile() {
        let d = Doc { identifier: "x".into(), title: Some(Text::One("X".into())), description: Some(Text::One("<p>Four <b>Chaplin</b> shorts &amp; more.</p>\n<p>On <a href=\"http://imdb.com/\">its IMDb page</a>.</p>".into())), ..Default::default() };
        let item = item_for(&d, None, 0);
        assert_eq!(item.subtitle.as_deref(), Some("Four Chaplin shorts & more."));
        assert_eq!(item.summary.as_deref(), Some("Four Chaplin shorts & more. On its IMDb page."));
    }

    #[test]
    fn plain_text_keeps_only_what_a_person_should_read() {
        let cases = [
            ("<p>Four <b>Chaplin</b> shorts &amp; more.</p><p>Fine.</p>", "Four Chaplin shorts & more. Fine."),
            ("x<y and b>c", "x<y and b>c"),
            ("a < b and c > d", "a < b and c > d"),
            ("<a", "<a"),
            ("a&#0;b&#7;c&#27;d", "abcd"),
            ("raw\u{7}bell\u{1b}[31m", "rawbell[31m"),
            ("left&#8238;right\u{202e}x\u{2066}y&#x2069;z", "leftrightxyz"),
            ("<script>alert('x')</script>Film<style>p { color: red }</style> night", "Film night"),
            ("<SCRIPT type=\"text/javascript\">a > b</SCRIPT>after", "after"),
            ("before<script>never closed", "before"),
            ("<!-- a > b -->text", "text"),
            ("<!-- never closed", "<!-- never closed"),
            ("<!DOCTYPE html><html><body>Hi</body></html>", "Hi"),
            ("&lt;b&gt;bold&lt;/b&gt;", "<b>bold</b>"),
            ("&amp;lt;b&amp;gt;", "&lt;b&gt;"),
            ("Amos & Andy; and &bogus; &#xZZ;", "Amos & Andy; and &bogus; &#xZZ;"),
            ("tab\there\u{a0}nbsp\r\nline", "tab here nbsp line"),
            ("<br/>Line<br />two", "Line two"),
            ("<p class=MsoNormal>In <st1:place>Paris</st1:place>.<o:p></o:p></p>", "In Paris."),
            ("<custom-tag>Inside</custom-tag> out", "Inside out"),
            ("<section><article>A</article></section><wbr>B<nobr>C</nobr><label>D</label>", "A BCD"),
            ("<noscript>E</noscript><figure>F</figure><video><source src=x>G</video>", "E F G"),
            ("<a title=\"a > b\" href=x>t</a>", "t"),
            ("<a title='it\"s > here' href=x>t</a>", "t"),
            ("<user> wrote to <john@example.com>", "<user> wrote to <john@example.com>"),
            ("<a title=\"never closed>t</a> and <b>bold</b>", "t and bold"),
        ];
        for (input, want) in cases {
            assert_eq!(plain_text(input), want, "{input:?}");
        }
    }

    #[test]
    fn plain_text_takes_linear_time() {
        for unit in ["<a", "<a ", "&", "<!--", "<p", "<script>", "<a title=\"", "<a title=\"x\" "] {
            let text = unit.repeat((1 << 20) / unit.len());
            let started = std::time::Instant::now();
            let _ = plain_text(&text);
            assert!(started.elapsed() < std::time::Duration::from_secs(1), "{unit:?} took {:?}", started.elapsed());
        }
    }

    #[test]
    fn items_per_row_has_bounds() {
        let m = <Archive as sdk::Plugin>::manifest();
        let s = m.settings.iter().find(|s| s.key == "per_row").unwrap();
        assert_eq!((s.min, s.max), (Some(4.0), Some(60.0)));
    }

    #[test]
    fn the_web_copy_beats_the_upload() {
        // An uploaded MP4 of any codec, and archive.org's own h.264 copy of it.
        let files: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "Planet.ia.mp4", "format": "h.264 IA", "source": "derivative"},
            {"name": "Planet.mp4", "format": "MPEG4", "source": "original"}
        ]"#).unwrap();
        assert_eq!(best_video(&files).unwrap().name, "Planet.ia.mp4");
        let parts: Vec<ArchiveFile> = serde_json::from_str(r#"[
            {"name": "Part 2.mp4", "format": "h.264 MPEG4"},
            {"name": "Part 1.mp4", "format": "h.264 MPEG4"},
            {"name": "Part 1.ogv", "format": "Ogg Video"}
        ]"#).unwrap();
        assert_eq!(best_video(&parts).unwrap().name, "Part 1.mp4");
    }

    #[test]
    fn queries_are_quoted_and_encoded() {
        let q = collection_query("feature_films", true);
        assert!(q.starts_with("collection:feature_films AND mediatype:movies AND NOT (subject:(sex OR "));
        assert!(q.ends_with(") AND avg_rating:[4 TO 5] AND num_reviews:[3 TO 100000]"));
        assert_eq!(quote("night of the living dead"), "\"night of the living dead\"");
        assert_eq!(title_query("Night of the Liv").as_deref(), Some("title:(night AND of AND the AND liv*)"));
        assert_eq!(title_query("Alien: (1979) OR x").as_deref(), Some("title:(alien AND 1979 AND or AND x)"));
        assert_eq!(title_query(" ( ) "), None);
        assert_eq!(encode_query("a b:c"), "a+b%3Ac");
        assert_eq!(encode_path("his girl friday.mp4"), "his%20girl%20friday.mp4");
    }
}
