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
mod tests;
