//! The content graph: every source normalises into `Item`s, rows are queries
//! over the graph, and ranking is deterministic and explainable.

pub mod color;
pub mod rank;

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub use color::{light_from_palette, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemKind {
    App,
    Program,
    Channel,
    Input,
    Device,
    MediaSession,
    Resume,
    Game,
    /// A picture for the screensaver; never a tile.
    Wallpaper,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DeepLink {
    LaunchApp { package: String, activity: String },
    ViewUri(String),
    /// Open a URI; if nothing handles it, launch the package instead.
    ViewOrLaunch { uri: String, package: String },
    /// A stream URL for whatever player the device has, from `start_ms` for a resume point. The
    /// player is handed `headers` for its request, and an audio player is asked first when `audio`.
    Play {
        url: String,
        title: String,
        #[serde(default)]
        start_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        headers: std::collections::BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        audio: bool,
    },
    /// Ask the plugin what to do when the item is selected.
    PluginResolve { plugin: String, action: String },
    SwitchInput(String),
    Tune(String),
    Control(String),
    /// Nothing happens on select: wallpapers.
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Artwork {
    pub poster: Option<String>,
    pub landscape: Option<String>,
    /// Larger landscape variant for the Stage (640×360 for app banners, up to 1280×720 for key art).
    pub hero: Option<String>,
    /// Tiny thumbnail used as a soft backdrop behind framed artwork.
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    pub palette: Option<Palette>,
    /// The lowered Stage's light: six colours read across the key art's focal line, left to right.
    #[serde(default)]
    pub glow: Vec<u32>,
    /// The full-screen picture of a wallpaper item.
    #[serde(default)]
    pub wallpaper: Option<String>,
    /// Where the picture's interest sits vertically within its 16:9 frame (0 top, 1 bottom).
    #[serde(default = "half")]
    pub focal_y: f32,
}

fn half() -> f32 {
    0.5
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flags {
    pub is_game: bool,
    pub is_live: bool,
    pub is_new: bool,
    pub has_banner: bool,
    /// Published to Watch Next (any type): belongs in Continue watching even without progress.
    #[serde(default)]
    pub watch_next: bool,
    /// An input or device with a live connection (as opposed to cabled but in standby).
    #[serde(default)]
    pub connected: bool,
    /// A wallpaper shown whole with the room around it, not filling the screen.
    #[serde(default)]
    pub framed: bool,
    /// A title to be read whole, which a landscape tile gives two lines.
    #[serde(default)]
    pub wrap_title: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: ItemKind,
    pub source: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub artwork: Artwork,
    pub progress: Option<f32>,
    pub last_used_ms: Option<i64>,
    pub added_ms: Option<i64>,
    pub airing_start_ms: Option<i64>,
    pub airing_end_ms: Option<i64>,
    pub deep_link: DeepLink,
    pub flags: Flags,
    /// Package of the app this came from, when the deep link does not say.
    #[serde(default)]
    pub owner: Option<String>,
    /// Season and episode as the provider labels them ("2", "4").
    #[serde(default)]
    pub season: Option<String>,
    #[serde(default)]
    pub episode: Option<String>,
    /// Running time of the content, for "minutes left".
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// TvProvider channel this programme or schedule entry belongs to.
    #[serde(default)]
    pub channel_id: Option<i64>,
    #[serde(default)]
    pub channel_name: Option<String>,
    /// Provider-supplied ordering weight (preview programmes).
    #[serde(default)]
    pub weight: i32,
    /// Source artwork aspect (width / height); 0 when unknown.
    #[serde(default)]
    pub art_aspect: f32,
    /// Row a plugin put this in (its manifest's row id).
    #[serde(default)]
    pub row: Option<String>,
    /// The glyph a control wears in place of a picture, by its name in Lounge's set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<String>,
    /// Whether a control is on, when it can be on or off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// The item's own light, as ARGB, in place of its pictures' palette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<u32>,
    /// The plugin sheet with more to do with this item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    /// What is known of it beyond what a tile draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Facts>,
    /// An app's own name, while the person has given it another to go by here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_title: Option<String>,
}

/// What is known of something to watch that no tile draws, for answering questions about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

impl Facts {
    /// The facts worth keeping out of what a source gave, or none when it gave nothing usable.
    /// Text is trimmed and cut to `summary_chars`, and a year outside the age of film is dropped.
    pub fn kept(year: Option<i32>, genres: &[String], summary: Option<&str>, genre_count: usize, summary_chars: usize) -> Option<Facts> {
        let year = year.filter(|y| (1880..=2200).contains(y));
        let mut kept: Vec<String> = Vec::new();
        for genre in genres {
            let genre: String = genre.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(32).collect();
            if !genre.is_empty() && !kept.iter().any(|k| k.eq_ignore_ascii_case(&genre)) && kept.len() < genre_count {
                kept.push(genre);
            }
        }
        let summary = summary.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty()).map(|s| {
            if s.chars().count() <= summary_chars {
                return s;
            }
            // Cut at the last whole word that fits.
            let cut: String = s.chars().take(summary_chars).collect();
            let end = cut.rfind(' ').filter(|&i| i > summary_chars / 2).unwrap_or(cut.len());
            format!("{}…", cut[..end].trim_end_matches([',', ';', ':', ' ']))
        });
        (year.is_some() || !kept.is_empty() || summary.is_some()).then_some(Facts { year, genres: kept, summary })
    }
}

impl Item {
    /// A content item (programme, channel, observed playback) with nothing attached yet.
    pub fn content(id: &str, kind: ItemKind, source: &str, title: &str, deep_link: DeepLink) -> Item {
        Item {
            id: id.to_string(),
            kind,
            source: source.to_string(),
            title: title.to_string(),
            subtitle: None,
            artwork: Artwork::default(),
            progress: None,
            last_used_ms: None,
            added_ms: None,
            airing_start_ms: None,
            airing_end_ms: None,
            deep_link,
            flags: Flags::default(),
            owner: None,
            season: None,
            episode: None,
            duration_ms: None,
            channel_id: None,
            channel_name: None,
            weight: 0,
            art_aspect: 0.0,
            row: None,
            glyph: None,
            on: None,
            tint: None,
            more: None,
            facts: None,
            own_title: None,
        }
    }

    pub fn app(package: &str, activity: &str, label: &str) -> Item {
        Item {
            id: format!("app:{package}"),
            kind: ItemKind::App,
            source: "apps".into(),
            title: label.to_string(),
            subtitle: None,
            artwork: Artwork::default(),
            progress: None,
            last_used_ms: None,
            added_ms: None,
            airing_start_ms: None,
            airing_end_ms: None,
            deep_link: DeepLink::LaunchApp {
                package: package.to_string(),
                activity: activity.to_string(),
            },
            flags: Flags::default(),
            owner: Some(package.to_string()),
            season: None,
            episode: None,
            duration_ms: None,
            channel_id: None,
            channel_name: None,
            weight: 0,
            art_aspect: 0.0,
            row: None,
            glyph: None,
            on: None,
            tint: None,
            more: None,
            facts: None,
            own_title: None,
        }
    }

    pub fn package(&self) -> Option<&str> {
        match &self.deep_link {
            DeepLink::LaunchApp { package, .. } => Some(package),
            DeepLink::ViewOrLaunch { package, .. } => Some(package),
            _ => self.owner.as_deref(),
        }
    }

    /// Whether this is something to continue: a resume point, something playing, or a Watch
    /// Next entry.
    pub fn continues(&self) -> bool {
        matches!(self.kind, ItemKind::Resume | ItemKind::MediaSession) || (self.kind == ItemKind::Program && self.flags.watch_next)
    }

    /// Where something to continue comes from: the app it opens in, or its plugin when it opens
    /// in no app. Continue watching can leave a provider out, and the Stage shares its places
    /// between them.
    pub fn provider(&self) -> Option<&str> {
        self.package().filter(|p| !p.is_empty()).or_else(|| self.source.starts_with("plugin:").then_some(self.source.as_str()))
    }

    /// Portrait or square artwork is framed in the Stage; wide artwork goes full-bleed.
    pub fn framed_art(&self) -> bool {
        self.art_aspect > 0.0 && self.art_aspect < 1.2
    }

    /// The light the tile gives off: its own while it is on or has no state, else its pictures'.
    pub fn light(&self) -> u32 {
        if let Some(tint) = self.tint.filter(|_| self.on != Some(false)) {
            return tint;
        }
        self.artwork
            .palette
            .as_ref()
            .map(light_from_palette)
            .unwrap_or(color::HOUSELIGHT)
    }

    /// Whether this is something to switch or set, not something to watch.
    pub fn is_control(&self) -> bool {
        self.glyph.is_some() || self.on.is_some()
    }
}

/// User-authored layout state that survives re-indexing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub hidden: HashSet<String>,
    pub pinned_apps: Vec<String>,
    pub row_order: Vec<String>,
    pub stage_pins: Vec<String>,
    /// Notice tiles ("turn on TV listings") the user dismissed; they stay dismissed.
    #[serde(default)]
    pub dismissed_notices: HashSet<String>,
    /// Preview channels (other apps' rows) the user chose to show.
    #[serde(default)]
    pub enabled_channels: HashSet<i64>,
    /// Rows the user showed or hid by hand; a row not listed follows its default.
    #[serde(default)]
    pub row_visibility: HashMap<String, bool>,
    /// How many recently opened apps follow the pins in Your apps; zero keeps the row to pins.
    #[serde(default = "default_recent_apps")]
    pub recent_apps: u32,
    /// Apps and plugins left out of Continue watching, each by [Item::provider].
    #[serde(default)]
    pub muted_providers: HashSet<String>,
    /// Rows of apps the person put together, each shown as the row `group:<id>`.
    #[serde(default)]
    pub groups: Vec<AppGroup>,
    /// Things to continue that the person marked as watched, each with when it was last
    /// watched then. One watched again since is no longer marked.
    #[serde(default)]
    pub watched: HashMap<String, i64>,
    /// Whether the home keeps to apps: no Continue watching, live TV or plugin rows, and a
    /// Stage of apps alone.
    #[serde(default)]
    pub apps_only: bool,
    /// Whether the TV's home shows no Stage. Continue watching then holds what the Stage would
    /// have shown.
    #[serde(default)]
    pub stage_off: bool,
    /// Whether the home leaves out its ways into TV controls: the tile before the inputs and
    /// the Stage's card. The TV's own setting, which it says at every start.
    #[serde(default)]
    pub tv_controls_off: bool,
    /// The packages of the apps children may open in Kids mode.
    #[serde(default)]
    pub kids_apps: Vec<String>,
    /// The names the person gave apps, each by its package.
    #[serde(default)]
    pub app_names: HashMap<String, String>,
}

/// A row of apps the person put together and named.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppGroup {
    pub id: String,
    pub name: String,
    /// Packages in the order they are shown. One whose app is gone keeps its place for its return.
    pub apps: Vec<String>,
}

impl AppGroup {
    /// The most groups a layout keeps, and the longest a name may be in characters.
    pub const MAX_GROUPS: usize = 24;
    pub const MAX_NAME: usize = 40;
    /// The most apps a group keeps.
    pub const MAX_APPS: usize = 200;

    /// The id of the row that shows this group.
    pub fn row_id(&self) -> String {
        format!("group:{}", self.id)
    }

    /// A name as it is kept: trimmed, on one line and no longer than [Self::MAX_NAME].
    pub fn tidy_name(name: &str) -> String {
        let one_line: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
        one_line.chars().take(Self::MAX_NAME).collect()
    }
}

impl Layout {
    /// The longest name an app can be given.
    pub const MAX_APP_NAME: usize = 40;

    /// A name as it is kept: trimmed, on one line and no longer than [Self::MAX_APP_NAME].
    pub fn tidy_app_name(name: &str) -> String {
        name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(Self::MAX_APP_NAME).collect()
    }

    /// Gives one app the name `names` holds for it, keeping its own beside it, or its own name
    /// back. A name that is the app's own is no name given.
    pub fn name_app(names: &HashMap<String, String>, app: &mut Item) {
        let own = app.own_title.take().unwrap_or_else(|| std::mem::take(&mut app.title));
        match app.package().and_then(|p| names.get(p)).filter(|given| **given != own) {
            Some(given) => {
                app.title = given.clone();
                app.own_title = Some(own);
            }
            None => app.title = own,
        }
    }
}

pub const DEFAULT_RECENT_APPS: u32 = 5;

/// How many watched marks a layout keeps before those for things no longer listed are let go.
const MAX_WATCHED: usize = 500;
/// Most rows the saved order holds places for.
const MAX_ROW_ORDER: usize = 400;

fn default_recent_apps() -> u32 {
    DEFAULT_RECENT_APPS
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            hidden: HashSet::new(),
            pinned_apps: Vec::new(),
            row_order: Vec::new(),
            stage_pins: Vec::new(),
            dismissed_notices: HashSet::new(),
            enabled_channels: HashSet::new(),
            row_visibility: HashMap::new(),
            recent_apps: DEFAULT_RECENT_APPS,
            muted_providers: HashSet::new(),
            groups: Vec::new(),
            watched: HashMap::new(),
            apps_only: false,
            stage_off: false,
            tv_controls_off: false,
            kids_apps: Vec::new(),
            app_names: HashMap::new(),
        }
    }
}

impl Layout {
    pub const DEFAULT_ROWS: [&'static str; 5] = [
        "continue",
        "apps",
        "games",
        "live",
        "tvcontrols",
    ];

    /// Drop repeats from the ordered lists, keeping each entry's first place; the home keys rows
    /// and tiles by id, so a repeat must never reach it. Groups are held to their limits, and a
    /// group that has gone takes its row's place and choice with it.
    pub fn normalise(&mut self) {
        fn dedupe(v: &mut Vec<String>) {
            let mut seen = HashSet::new();
            v.retain(|x| seen.insert(x.clone()));
        }
        dedupe(&mut self.row_order);
        // Rows that can be built are saved first, so the cut falls on places kept for rows that
        // are not there now, such as ones a plugin published once.
        self.row_order.truncate(MAX_ROW_ORDER);
        dedupe(&mut self.pinned_apps);
        dedupe(&mut self.stage_pins);
        let mut ids = HashSet::new();
        self.groups.retain_mut(|g| {
            g.name = AppGroup::tidy_name(&g.name);
            dedupe(&mut g.apps);
            g.apps.truncate(AppGroup::MAX_APPS);
            let plain = !g.id.is_empty() && g.id.len() <= 32 && g.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            plain && !g.name.is_empty() && ids.insert(g.id.clone())
        });
        self.groups.truncate(AppGroup::MAX_GROUPS);
        // Names from a backup are held to the same length as ones typed here.
        for name in self.app_names.values_mut() {
            *name = Self::tidy_app_name(name);
        }
        self.app_names.retain(|package, name| !name.is_empty() && package.len() <= 255);
        let groups = &self.groups;
        let kept = |row: &String| row.strip_prefix("group:").is_none_or(|id| groups.iter().any(|g| g.id == id));
        self.row_order.retain(kept);
        self.row_visibility.retain(|row, _| kept(row));
    }

    pub fn row_order_or_default(&self) -> Vec<String> {
        if self.row_order.is_empty() {
            Self::DEFAULT_ROWS.iter().map(|s| s.to_string()).collect()
        } else {
            self.row_order.clone()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    /// Each item is boxed: the map keeps room for more entries than it holds, and an item is large.
    items: HashMap<String, Box<Item>>,
    pub layout: Layout,
}

impl Graph {
    pub fn new(mut layout: Layout) -> Graph {
        layout.normalise();
        Graph {
            items: HashMap::new(),
            layout,
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&Item> {
        self.items.get(id).map(|it| &**it)
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.items.values().map(|it| &**it)
    }

    /// Replace every item from `source` with `items`, keeping items from other sources.
    pub fn replace_source(&mut self, source: &str, items: Vec<Item>) {
        self.items.retain(|_, it| it.source != source);
        for it in items {
            self.items.insert(it.id.clone(), Box::new(it));
        }
    }

    pub fn upsert(&mut self, item: Item) {
        self.items.insert(item.id.clone(), Box::new(item));
    }

    pub fn remove(&mut self, id: &str) {
        self.items.remove(id);
    }

    pub fn set_usage(&mut self, package: &str, last_used_ms: i64) {
        let id = format!("app:{package}");
        if let Some(it) = self.items.get_mut(&id) {
            it.last_used_ms = Some(match it.last_used_ms {
                Some(prev) => prev.max(last_used_ms),
                None => last_used_ms,
            });
        }
    }

    /// Hides an item from every row. Returns whether that changed anything.
    pub fn hide(&mut self, id: &str) -> bool {
        self.layout.hidden.insert(id.to_string())
    }

    /// Shows a hidden item again. Returns whether that changed anything.
    pub fn unhide(&mut self, id: &str) -> bool {
        self.layout.hidden.remove(id)
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.layout.hidden.contains(id)
    }

    pub fn mute_provider(&mut self, provider: &str) {
        self.layout.muted_providers.insert(provider.to_string());
    }

    pub fn unmute_provider(&mut self, provider: &str) {
        self.layout.muted_providers.remove(provider);
    }

    /// Leaves something out of Continue watching until it is watched some more, with every
    /// other source's entry for its title. Returns the ids newly marked that are the very thing
    /// the person marked, as [Self::same_thing] tells it.
    pub fn mark_watched(&mut self, id: &str) -> Vec<String> {
        let marks: Vec<(String, i64)> = self.same_to_continue(id).map(|it| (it.id.clone(), it.last_used_ms.unwrap_or(0))).collect();
        if marks.is_empty() {
            return Vec::new();
        }
        let same = self.same_things(id, marks.iter().map(|(marked, _)| marked.as_str()));
        let newly: Vec<String> = marks.iter().filter(|(marked, at)| self.layout.watched.get(marked) != Some(at) && same.contains(marked.as_str())).map(|(marked, _)| marked.clone()).collect();
        // Marks for things no longer listed are let go once there are many.
        if self.layout.watched.len() >= MAX_WATCHED {
            let listed: HashSet<String> = self.items.keys().cloned().collect();
            self.layout.watched.retain(|id, _| listed.contains(id));
        }
        self.layout.watched.extend(marks);
        newly
    }

    /// Takes the mark off again. Returns the ids whose mark still stood that are the very
    /// thing the person unmarked.
    pub fn unmark_watched(&mut self, id: &str) -> Vec<String> {
        let mut ids: Vec<String> = self.same_to_continue(id).map(|it| it.id.clone()).collect();
        if !ids.iter().any(|same| same == id) {
            ids.push(id.to_string());
        }
        let same = self.same_things(id, ids.iter().map(String::as_str));
        let stood: Vec<String> = ids.iter().filter(|marked| self.get(marked).is_some_and(|it| self.is_watched(it)) && same.contains(marked.as_str())).cloned().collect();
        for id in &ids {
            self.layout.watched.remove(id);
        }
        stood
    }

    /// Those of `among` that are the very thing `id` is, as [Self::same_thing] tells it. An item
    /// with no year whose namesakes carry two years cannot be told apart from either, so it is
    /// only itself.
    fn same_things<'a>(&self, id: &str, among: impl Iterator<Item = &'a str>) -> HashSet<&'a str> {
        let same: HashSet<&str> = among.filter(|other| self.same_thing(id, other)).collect();
        let year = |id: &str| self.get(id).and_then(|it| it.facts.as_ref()).and_then(|facts| facts.year);
        let years: HashSet<i32> = same.iter().filter_map(|other| year(other)).collect();
        if year(id).is_none() && years.len() > 1 {
            return same.into_iter().filter(|other| *other == id).collect();
        }
        same
    }

    /// Whether `other` is `id` itself or another source's entry for the same episode: the
    /// same title with the same season and episode, both of them given, and no two years that
    /// differ. A film, or anything else with no episode to its name, is only itself.
    fn same_thing(&self, id: &str, other: &str) -> bool {
        if id == other {
            return true;
        }
        let (Some(a), Some(b)) = (self.get(id), self.get(other)) else { return false };
        let episode = |it: &Item| it.season.clone().zip(it.episode.clone());
        let year = |it: &Item| it.facts.as_ref().and_then(|facts| facts.year);
        let years_agree = year(a).zip(year(b)).is_none_or(|(a, b)| a == b);
        episode(a).is_some() && episode(a) == episode(b) && years_agree && rank::normalise(&a.title) == rank::normalise(&b.title)
    }

    /// The item and every other source's entry to continue the same title. The row shows one
    /// of them for all, so a mark on it is a mark on each.
    fn same_to_continue<'a>(&'a self, id: &str) -> impl Iterator<Item = &'a Item> + 'a {
        let marked = self.get(id);
        let title = marked.map(|it| rank::normalise(&it.title));
        let id = id.to_string();
        self.items().filter(move |it| marked.is_some() && (it.id == id || (it.continues() && Some(rank::normalise(&it.title)) == title)))
    }

    /// Whether the person marked this as watched and has not watched it since.
    fn is_watched(&self, it: &Item) -> bool {
        self.layout.watched.get(&it.id) == Some(&it.last_used_ms.unwrap_or(0))
    }

    fn is_muted(&self, it: &Item) -> bool {
        it.provider().is_some_and(|p| self.layout.muted_providers.contains(p))
    }

    pub fn pin_app(&mut self, package: &str) {
        let p = package.to_string();
        if !self.layout.pinned_apps.contains(&p) {
            self.layout.pinned_apps.push(p);
        }
    }

    pub fn unpin_app(&mut self, package: &str) {
        self.layout.pinned_apps.retain(|p| p != package);
    }

    /// Moves an app to `to_index` in Your apps as it is shown. The apps up to the last pinned or
    /// moved one keep their places as pins; pins not shown now, such as an uninstalled app's, stay
    /// at the end so they come back where they were left.
    pub fn move_app(&mut self, package: &str, to_index: usize) {
        let pins = &self.layout.pinned_apps;
        let mut order: Vec<String> = self.your_apps().iter().filter_map(|it| it.id.strip_prefix("app:")).map(str::to_string).collect();
        let stale: Vec<String> = pins.iter().filter(|p| *p != package && !order.contains(p)).cloned().collect();
        order.retain(|p| p != package);
        order.insert(to_index.min(order.len()), package.to_string());
        let last = order.iter().rposition(|p| p == package || pins.contains(p)).unwrap_or(0);
        order.truncate(last + 1);
        order.extend(stale);
        self.layout.pinned_apps = order;
    }

    /// A group by id.
    pub fn group(&self, id: &str) -> Option<&AppGroup> {
        self.layout.groups.iter().find(|g| g.id == id)
    }

    /// The apps a group shows: its apps that are installed and not hidden, in its order.
    pub fn group_apps(&self, id: &str) -> Vec<&Item> {
        let Some(group) = self.group(id) else { return Vec::new() };
        group.apps.iter().filter_map(|p| self.get(&format!("app:{p}"))).filter(|it| !self.is_hidden(&it.id)).collect()
    }

    /// Starts a group named `name`, with `package` in it if one is given. Nothing happens once
    /// the layout holds as many groups as it may, or when the name is empty.
    pub fn create_group(&mut self, name: &str, package: Option<&str>) {
        let name = AppGroup::tidy_name(name);
        if name.is_empty() || self.layout.groups.len() >= AppGroup::MAX_GROUPS {
            return;
        }
        let next = self.layout.groups.iter().filter_map(|g| g.id.strip_prefix('g')?.parse::<u32>().ok()).max().map_or(1, |n| n + 1);
        self.layout.groups.push(AppGroup { id: format!("g{next}"), name, apps: package.map(str::to_string).into_iter().collect() });
    }

    pub fn rename_group(&mut self, id: &str, name: &str) {
        let name = AppGroup::tidy_name(name);
        if name.is_empty() {
            return;
        }
        if let Some(g) = self.layout.groups.iter_mut().find(|g| g.id == id) {
            g.name = name;
        }
    }

    pub fn delete_group(&mut self, id: &str) {
        self.layout.groups.retain(|g| g.id != id);
        self.layout.normalise();
    }

    pub fn add_to_group(&mut self, id: &str, package: &str) {
        if let Some(g) = self.layout.groups.iter_mut().find(|g| g.id == id) {
            if !g.apps.iter().any(|p| p == package) {
                g.apps.push(package.to_string());
            }
        }
    }

    pub fn remove_from_group(&mut self, id: &str, package: &str) {
        if let Some(g) = self.layout.groups.iter_mut().find(|g| g.id == id) {
            g.apps.retain(|p| p != package);
        }
    }

    /// Moves an app to `to_index` in its group as the group is shown. Apps not shown now, such
    /// as an uninstalled one, go to the end so they come back after the rest.
    pub fn move_in_group(&mut self, id: &str, package: &str, to_index: usize) {
        let mut order: Vec<String> = self.group_apps(id).iter().filter_map(|it| it.package()).map(str::to_string).collect();
        if !order.iter().any(|p| p == package) {
            return;
        }
        order.retain(|p| p != package);
        order.insert(to_index.min(order.len()), package.to_string());
        if let Some(g) = self.layout.groups.iter_mut().find(|g| g.id == id) {
            let unseen: Vec<String> = g.apps.iter().filter(|p| !order.contains(p)).cloned().collect();
            order.extend(unseen);
            g.apps = order;
        }
    }

    pub fn set_row_order(&mut self, rows: Vec<String>) {
        self.layout.row_order = rows;
        self.layout.normalise();
    }

    pub fn set_row_shown(&mut self, row_id: &str, shown: bool) {
        self.layout.row_visibility.insert(row_id.to_string(), shown);
    }

    /// The user's own choice for a row, if they made one.
    pub fn row_choice(&self, row_id: &str) -> Option<bool> {
        self.layout.row_visibility.get(row_id).copied()
    }

    pub fn reset_layout(&mut self) {
        let tv_controls_off = self.layout.tv_controls_off;
        self.layout = Layout { tv_controls_off, ..Layout::default() };
        self.name_apps();
    }

    /// Gives an app the name it goes by here, or with nothing its own name back.
    pub fn rename_app(&mut self, package: &str, name: Option<&str>) {
        match name.map(Layout::tidy_app_name).filter(|n| !n.is_empty()) {
            Some(name) => self.layout.app_names.insert(package.to_string(), name),
            None => self.layout.app_names.remove(package),
        };
        self.name_apps();
    }

    /// Puts the names the layout holds on the apps, and their own names back on the rest.
    pub fn name_apps(&mut self) {
        let names = &self.layout.app_names;
        for it in self.items.values_mut().filter(|it| it.kind == ItemKind::App) {
            Layout::name_app(names, it);
        }
    }

    /// An app's own name when the person gave it another, by its package.
    pub fn own_app_name(&self, package: &str) -> Option<&str> {
        self.get(&format!("app:{package}")).and_then(|it| it.own_title.as_deref())
    }

    /// Apps the user pinned, in their order, then the most recently opened of the rest, as many
    /// as the layout allows. Games keep to their own row. Without usage data the recent ones
    /// are the first by name, so a new TV's row has something in it.
    pub fn your_apps(&self) -> Vec<&Item> {
        let mut out: Vec<&Item> = Vec::new();
        for p in &self.layout.pinned_apps {
            if let Some(it) = self.get(&format!("app:{p}")) {
                if !self.is_hidden(&it.id) {
                    out.push(it);
                }
            }
        }
        let mut rest: Vec<&Item> = self.items()
            .filter(|it| it.kind == ItemKind::App && !it.flags.is_game)
            .filter(|it| !self.is_hidden(&it.id))
            .filter(|it| !out.iter().any(|o| o.id == it.id))
            .collect();
        // Apps with a banner first among those never opened, so a bare system app does not fill a
        // new TV's row ahead of the streaming apps.
        rest.sort_by_cached_key(|it| (std::cmp::Reverse(it.last_used_ms), !it.flags.has_banner, it.title.to_lowercase()));
        out.extend(rest.into_iter().take(self.layout.recent_apps as usize));
        out
    }

    /// The apps Your apps holds right now: pinned, and recent behind them.
    pub fn your_apps_counts(&self) -> (usize, usize) {
        let all = self.your_apps();
        let pinned = all.iter().filter(|it| it.package().is_some_and(|p| self.layout.pinned_apps.iter().any(|x| x == p))).count();
        (pinned, all.len() - pinned)
    }

    pub fn all_apps(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items()
            .filter(|it| it.kind == ItemKind::App)
            .filter(|it| !self.is_hidden(&it.id))
            .collect();
        v.sort_by_cached_key(|it| it.title.to_lowercase());
        v
    }

    /// Every app A to Z, hidden ones too: the All apps screen and search keep them, so the way to
    /// an app is never lost by hiding it from the rows.
    pub fn every_app(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items().filter(|it| it.kind == ItemKind::App).collect();
        v.sort_by_cached_key(|it| it.title.to_lowercase());
        v
    }

    pub fn games(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items()
            .filter(|it| (it.kind == ItemKind::Game || it.flags.is_game) && !self.is_hidden(&it.id))
            .collect();
        rank::by_recency_then_title(&mut v);
        v
    }

    /// The apps and plugins with something to continue, left out or not, each with how many
    /// titles it brings and one of them.
    pub fn continue_providers(&self) -> Vec<(&str, usize, &Item)> {
        let mut by_provider: HashMap<&str, (usize, &Item)> = HashMap::new();
        for it in self.items().filter(|it| it.continues() && !self.is_hidden(&it.id) && !self.is_watched(it)) {
            if let Some(provider) = it.provider() {
                by_provider.entry(provider).or_insert((0, it)).0 += 1;
            }
        }
        by_provider.into_iter().map(|(provider, (count, sample))| (provider, count, sample)).collect()
    }

    /// Resume points and Watch Next entries, newest first, one per title, without those from
    /// apps and plugins the user left out or marked as watched.
    pub fn continue_watching(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items()
            .filter(|it| it.continues() && !self.is_hidden(&it.id) && !self.is_muted(it) && !self.is_watched(it))
            .collect();
        rank::by_recency_then_title(&mut v);
        rank::dedupe_by_title(&mut v);
        v
    }

    /// Tuner channels (anything that is not a preview channel), by number then name.
    pub fn channels(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items()
            .filter(|it| it.kind == ItemKind::Channel && !self.is_hidden(&it.id))
            .collect();
        v.sort_by(|a, b| {
            let na = a.subtitle.as_deref().and_then(channel_number_key);
            let nb = b.subtitle.as_deref().and_then(channel_number_key);
            match (na, nb) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then_with(|| a.title.cmp(&b.title))
        });
        v
    }

    /// Tuner channels, most recently watched first; what each is airing comes from the airing index.
    pub fn live_now(&self) -> Vec<&Item> {
        let mut v = self.channels();
        v.sort_by(|a, b| b.last_used_ms.cmp(&a.last_used_ms));
        v
    }

    /// What is airing on every channel at `now_ms`, in one pass over the items. Where a guide's
    /// entries overlap, the one that started last wins, the same one every rebuild.
    pub fn airing_index(&self, now_ms: i64) -> HashMap<i64, &Item> {
        let mut out: HashMap<i64, &Item> = HashMap::new();
        for it in self.items() {
            if it.kind != ItemKind::Program {
                continue;
            }
            let Some(ch) = it.channel_id else { continue };
            if airing_at(it, now_ms) {
                let slot = out.entry(ch).or_insert(it);
                if (it.airing_start_ms, &it.id) > (slot.airing_start_ms, &slot.id) {
                    *slot = it;
                }
            }
        }
        out
    }

    /// Schedule entries for every channel in `[from_ms, to_ms)`, in airing order, in one pass.
    pub fn schedule_index(&self, from_ms: i64, to_ms: i64) -> HashMap<i64, Vec<&Item>> {
        let mut out: HashMap<i64, Vec<&Item>> = HashMap::new();
        for it in self.items() {
            if it.kind != ItemKind::Program || it.flags.watch_next {
                continue;
            }
            let Some(ch) = it.channel_id else { continue };
            if airing_within(it, from_ms, to_ms) {
                out.entry(ch).or_default().push(it);
            }
        }
        for v in out.values_mut() {
            v.sort_by_key(|it| it.airing_start_ms);
        }
        out
    }

    /// The next moment after `now_ms` when a programme starts or ends.
    pub fn next_airing_change(&self, now_ms: i64) -> Option<i64> {
        self.items()
            .filter(|it| it.kind == ItemKind::Program)
            .flat_map(|it| [it.airing_start_ms, it.airing_end_ms])
            .flatten()
            .filter(|&t| t > now_ms)
            .min()
    }

    /// The channel a schedule entry belongs to.
    pub fn channel_for(&self, channel_id: i64) -> Option<&Item> {
        self.items().find(|it| it.kind == ItemKind::Channel && it.channel_id == Some(channel_id))
    }

    /// Items a plugin published into one of its rows, by weight then recency, without the hidden ones.
    pub fn plugin_row(&self, plugin: &str, row: &str) -> Vec<&Item> {
        let source = format!("plugin:{plugin}");
        let mut v: Vec<&Item> = self.items().filter(|it| it.source == source && it.row.as_deref() == Some(row) && !self.is_hidden(&it.id)).collect();
        v.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.added_ms.cmp(&a.added_ms)).then_with(|| a.title.cmp(&b.title)));
        v
    }

    /// Pictures plugins published for the screensaver, each source's by weight then recency, the
    /// sources taking turns so one with many pictures cannot crowd out the rest.
    pub fn wallpapers(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items().filter(|it| it.kind == ItemKind::Wallpaper && !self.is_hidden(&it.id)).collect();
        v.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.added_ms.cmp(&a.added_ms)).then_with(|| a.id.cmp(&b.id)));
        let mut by_source: std::collections::BTreeMap<&str, std::collections::VecDeque<&Item>> = Default::default();
        for it in v {
            by_source.entry(it.source.as_str()).or_default().push_back(it);
        }
        let mut out = Vec::new();
        while by_source.values().any(|q| !q.is_empty()) {
            out.extend(by_source.values_mut().filter_map(|q| q.pop_front()));
        }
        out
    }

    pub fn count_source(&self, source: &str) -> usize {
        self.items().filter(|it| it.source == source).count()
    }

    /// Preview programmes grouped by channel: (channel id, channel name, programmes by weight).
    pub fn preview_channels(&self) -> Vec<(i64, String, Vec<&Item>)> {
        let mut by_channel: HashMap<i64, (String, Vec<&Item>)> = HashMap::new();
        for it in self.items() {
            if it.kind != ItemKind::Program || it.flags.watch_next || it.airing_start_ms.is_some() {
                continue;
            }
            let Some(ch) = it.channel_id else { continue };
            if self.is_hidden(&it.id) {
                continue;
            }
            let entry = by_channel.entry(ch).or_insert_with(|| (it.channel_name.clone().unwrap_or_default(), Vec::new()));
            entry.1.push(it);
        }
        let mut out: Vec<(i64, String, Vec<&Item>)> = by_channel
            .into_iter()
            .map(|(id, (name, mut items))| {
                items.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.added_ms.cmp(&a.added_ms)).then_with(|| a.title.cmp(&b.title)));
                (id, name, items)
            })
            .collect();
        out.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        out
    }

    /// Inputs and devices: connected first (weight), then as the collector ordered them.
    pub fn devices(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items()
            .filter(|it| matches!(it.kind, ItemKind::Input | ItemKind::Device) && !self.is_hidden(&it.id))
            .collect();
        v.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.title.cmp(&b.title)));
        v
    }

    /// Stage candidates: pinned first, then continue-watching, then recent apps, capped at `cap`.
    /// No app or plugin takes more than half the places the pins leave while another has
    /// something to continue; what it is passed over for comes after the others.
    pub fn stage_candidates(&self, cap: usize) -> Vec<&Item> {
        let mut out: Vec<&Item> = Vec::new();
        for id in &self.layout.stage_pins {
            if out.len() >= cap {
                break;
            }
            if let Some(it) = self.get(id) {
                // A control has nothing to show on the Stage, and a home of apps alone shows only apps there.
                if !self.is_hidden(&it.id) && !self.is_watched(it) && !it.is_control() && (!self.layout.apps_only || it.kind == ItemKind::App) {
                    out.push(it);
                }
            }
        }
        let share = cap.saturating_sub(out.len()).div_ceil(2);
        let mut taken: HashMap<&str, usize> = HashMap::new();
        let mut passed_over: Vec<&Item> = Vec::new();
        let to_continue = if self.layout.apps_only { Vec::new() } else { self.continue_watching() };
        for it in to_continue {
            if out.len() >= cap {
                break;
            }
            if out.iter().any(|o| o.id == it.id) {
                continue;
            }
            if let Some(provider) = it.provider() {
                let places = taken.entry(provider).or_default();
                if *places >= share {
                    passed_over.push(it);
                    continue;
                }
                *places += 1;
            }
            out.push(it);
        }
        let free = cap.saturating_sub(out.len());
        out.extend(passed_over.into_iter().take(free));
        if out.len() < cap {
            let mut recent: Vec<&Item> = self.items()
                .filter(|it| it.kind == ItemKind::App && it.last_used_ms.is_some() && !self.is_hidden(&it.id))
                .collect();
            rank::by_recency_then_title(&mut recent);
            for it in recent {
                if out.len() >= cap {
                    break;
                }
                if !out.iter().any(|o| o.id == it.id) {
                    out.push(it);
                }
            }
        }
        // Without usage data (first run, or usage access not granted) the Stage still has to
        // open on something: the pinned apps, then banner apps by name, whatever Your apps shows.
        if out.len() < cap {
            let mut fallback: Vec<&Item> = self.your_apps();
            let mut named: Vec<&Item> = self.items().filter(|it| it.kind == ItemKind::App && it.flags.has_banner && !it.flags.is_game && !self.is_hidden(&it.id)).collect();
            named.sort_by_cached_key(|it| it.title.to_lowercase());
            fallback.extend(named);
            for it in fallback {
                if out.len() >= cap {
                    break;
                }
                if !out.iter().any(|o| o.id == it.id) {
                    out.push(it);
                }
            }
        }
        out
    }
}

/// Whether a schedule entry is on at `now_ms`. One with a start and no end, a live stream, is
/// on from its start until something else is known.
fn airing_at(it: &Item, now_ms: i64) -> bool {
    match (it.airing_start_ms, it.airing_end_ms) {
        (Some(s), Some(e)) => s <= now_ms && now_ms < e,
        (Some(s), None) => s <= now_ms,
        _ => false,
    }
}

/// Whether a schedule entry overlaps `[from_ms, to_ms)`.
fn airing_within(it: &Item, from_ms: i64, to_ms: i64) -> bool {
    match (it.airing_start_ms, it.airing_end_ms) {
        (Some(s), Some(e)) => e > from_ms && s < to_ms,
        (Some(s), None) => s < to_ms,
        _ => false,
    }
}

fn channel_number_key(s: &str) -> Option<f64> {
    let mut parts = s.split(['-', '.']);
    let major: f64 = parts.next()?.trim().parse().ok().filter(|f: &f64| f.is_finite())?;
    let minor: f64 = parts.next().and_then(|m| m.trim().parse().ok()).filter(|f: &f64| f.is_finite()).unwrap_or(0.0);
    Some(major + minor / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_keep_what_is_usable_and_nothing_else() {
        assert_eq!(Facts::kept(None, &[], Some("   "), 4, 320), None);
        assert_eq!(Facts::kept(Some(12), &[" ".into()], None, 4, 320), None, "a year no film came out in");
        let genres: Vec<String> = ["Comedy", "comedy", " Science   fiction ", "Drama", "Crime", "War"].iter().map(|g| g.to_string()).collect();
        let kept = Facts::kept(Some(2019), &genres, Some("Two friends\n open a bakery."), 4, 320).unwrap();
        assert_eq!(kept.year, Some(2019));
        assert_eq!(kept.genres, ["Comedy", "Science fiction", "Drama", "Crime"]);
        assert_eq!(kept.summary.as_deref(), Some("Two friends open a bakery."));
        // A long summary ends at a whole word, and says it was cut.
        let long = "A detective returns to the town she left, where nothing is as she remembers it.";
        assert_eq!(Facts::kept(None, &[], Some(long), 4, 40).unwrap().summary.as_deref(), Some("A detective returns to the town she…"));
        assert_eq!(Facts::kept(None, &[], Some("ééééééééééééééé"), 4, 10).unwrap().summary.as_deref(), Some("éééééééééé…"));
    }

    fn app(pkg: &str, label: &str, used: Option<i64>) -> Item {
        let mut it = Item::app(pkg, "Main", label);
        it.last_used_ms = used;
        it.flags.has_banner = true;
        it
    }

    #[test]
    fn wallpapers_are_listed_by_weight_and_hidden_ones_skipped() {
        let mut g = Graph::new(Layout::default());
        for (id, weight) in [("plugin:x:a", 1), ("plugin:x:b", 5), ("plugin:x:c", 3)] {
            let mut it = Item::content(id, ItemKind::Wallpaper, "plugin:x", "Summer", DeepLink::None);
            it.weight = weight;
            g.upsert(it);
        }
        g.hide("plugin:x:c");
        let ids: Vec<&str> = g.wallpapers().iter().map(|it| it.id.as_str()).collect();
        assert_eq!(ids, vec!["plugin:x:b", "plugin:x:a"]);
    }

    #[test]
    fn wallpaper_sources_take_turns() {
        let mut g = Graph::new(Layout::default());
        for (source, n) in [("plugin:immich", 5), ("plugin:art", 2)] {
            for i in 0..n {
                let mut it = Item::content(&format!("{source}:{i}"), ItemKind::Wallpaper, source, "Picture", DeepLink::None);
                it.weight = 300 - i;
                g.upsert(it);
            }
        }
        let ids: Vec<&str> = g.wallpapers().iter().map(|it| it.id.as_str()).collect();
        assert_eq!(ids, ["plugin:art:0", "plugin:immich:0", "plugin:art:1", "plugin:immich:1", "plugin:immich:2", "plugin:immich:3", "plugin:immich:4"]);
    }

    #[test]
    fn a_layout_saved_before_row_visibility_still_loads() {
        let json = r#"{"hidden":[],"pinned_apps":["a"],"row_order":["apps"],"stage_pins":[]}"#;
        let l: Layout = serde_json::from_str(json).unwrap();
        assert!(l.row_visibility.is_empty());
        assert_eq!(l.pinned_apps, vec!["a"]);
    }

    #[test]
    fn a_row_choice_is_remembered() {
        let mut g = Graph::default();
        assert_eq!(g.row_choice("games"), None);
        g.set_row_shown("games", false);
        assert_eq!(g.row_choice("games"), Some(false));
        g.set_row_shown("games", true);
        assert_eq!(g.row_choice("games"), Some(true));
    }

    #[test]
    fn pinned_apps_come_first_then_recency() {
        let mut g = Graph::default();
        g.replace_source(
            "apps",
            vec![
                app("a", "Alpha", Some(10)),
                app("b", "Bravo", Some(30)),
                app("c", "Charlie", None),
            ],
        );
        g.pin_app("c");
        let ids: Vec<&str> = g.your_apps().iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["app:c", "app:b", "app:a"]);
    }

    #[test]
    fn your_apps_holds_the_pins_and_then_the_recent_few() {
        let mut g = Graph::default();
        let mut apps: Vec<Item> = (0..6).map(|i| app(&format!("p{i}"), &format!("App {i}"), Some(100 - i as i64))).collect();
        let mut game = app("game", "A Game", Some(1000));
        game.flags.is_game = true;
        apps.push(game);
        let mut plain = Item::app("plain", "Main", "Aardvark");
        plain.last_used_ms = None;
        apps.push(plain);
        g.replace_source("apps", apps);
        g.layout.recent_apps = 3;
        g.pin_app("p5");
        let ids: Vec<&str> = g.your_apps().iter().map(|i| i.id.as_str()).collect();
        // The pin, then the three opened most recently; the game and the never-opened app wait.
        assert_eq!(ids, vec!["app:p5", "app:p0", "app:p1", "app:p2"]);
        assert_eq!(g.your_apps_counts(), (1, 3));
        g.layout.recent_apps = 0;
        assert_eq!(g.your_apps().len(), 1);
        // Never opened: a banner app comes before a bare one with an earlier name.
        g.layout.recent_apps = 10;
        for it in g.items.values_mut() {
            it.last_used_ms = None;
        }
        let ids: Vec<&str> = g.your_apps().iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids.last(), Some(&"app:plain"));
    }

    #[test]
    fn hidden_items_never_appear() {
        let mut g = Graph::default();
        g.replace_source("apps", vec![app("a", "Alpha", None)]);
        g.hide("app:a");
        assert!(g.your_apps().is_empty());
        assert!(g.all_apps().is_empty());
        // Every app keeps it, for the All apps screen and search.
        assert_eq!(g.every_app().len(), 1);
        g.unhide("app:a");
        assert_eq!(g.all_apps().len(), 1);
    }

    #[test]
    fn something_marked_as_watched_stays_away_until_it_is_watched_again() {
        let mut g = Graph::default();
        let resume = |id: &str, title: &str, at: i64| {
            let mut it = Item::content(id, ItemKind::Resume, "plugin:jf", title, DeepLink::None);
            it.last_used_ms = Some(at);
            it
        };
        g.replace_source("plugin:jf", vec![resume("r1", "Severance", 100), resume("r2", "The Bear", 200)]);
        let titles = |g: &Graph| g.continue_watching().iter().map(|i| i.title.clone()).collect::<Vec<_>>();
        g.mark_watched("r2");
        g.mark_watched("gone");
        assert_eq!(titles(&g), vec!["Severance"]);
        // The same entry read again changes nothing. Watched some more, it is back.
        g.replace_source("plugin:jf", vec![resume("r1", "Severance", 100), resume("r2", "The Bear", 200)]);
        assert_eq!(titles(&g), vec!["Severance"]);
        g.replace_source("plugin:jf", vec![resume("r1", "Severance", 100), resume("r2", "The Bear", 300)]);
        assert_eq!(titles(&g), vec!["The Bear", "Severance"]);
        g.mark_watched("r1");
        g.unmark_watched("r1");
        assert_eq!(titles(&g).len(), 2);
    }

    #[test]
    fn a_title_marked_as_watched_is_gone_from_every_source_and_from_the_stage() {
        let mut g = Graph::default();
        g.replace_source("tvprovider", vec![watching("wn:1", "tv.canal", "The Bear", 200), watching("wn:2", "tv.canal", "Severance", 100)]);
        let mut server = Item::content("jf:1", ItemKind::Resume, "plugin:jf", "the bear", DeepLink::None);
        server.last_used_ms = Some(150);
        g.replace_source("plugin:jf", vec![server.clone()]);
        g.layout.stage_pins = vec!["wn:1".into()];
        let titles = |g: &Graph| g.continue_watching().iter().map(|i| i.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&g), vec!["The Bear", "Severance"]);
        g.mark_watched("wn:1");
        // The other source's entry for it does not take its place.
        assert_eq!(titles(&g), vec!["Severance"]);
        assert!(g.stage_candidates(8).iter().all(|it| it.title != "The Bear"));
        assert_eq!(g.continue_providers().iter().map(|(_, count, _)| count).sum::<usize>(), 1);
        // Watched some more on the server, it is back from there.
        server.last_used_ms = Some(400);
        g.replace_source("plugin:jf", vec![server]);
        assert_eq!(titles(&g), vec!["the bear", "Severance"]);
        g.mark_watched("jf:1");
        g.unmark_watched("wn:1");
        assert_eq!(titles(&g).len(), 2);
    }

    #[test]
    fn a_group_shows_its_apps_in_its_own_order() {
        let mut g = Graph::default();
        g.replace_source("apps", vec![app("a", "Alpha", Some(10)), app("b", "Bravo", Some(30)), app("c", "Charlie", None)]);
        g.create_group("  Kids\n ", Some("b"));
        g.create_group("", Some("a"));
        assert_eq!(g.layout.groups.len(), 1);
        let id = g.layout.groups[0].id.clone();
        assert_eq!(g.layout.groups[0].name, "Kids");
        g.add_to_group(&id, "gone");
        g.add_to_group(&id, "a");
        g.add_to_group(&id, "a");
        g.add_to_group(&id, "c");
        let shown = |g: &Graph| g.group_apps(&id).iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        assert_eq!(shown(&g), vec!["app:b", "app:a", "app:c"]);
        // A move counts the apps as shown, and one not on the TV keeps to the end.
        g.move_in_group(&id, "c", 0);
        assert_eq!(g.layout.groups[0].apps, vec!["c", "b", "a", "gone"]);
        g.hide("app:b");
        assert_eq!(shown(&g), vec!["app:c", "app:a"]);
        g.remove_from_group(&id, "c");
        g.rename_group(&id, "Little ones");
        g.rename_group(&id, "   ");
        assert_eq!(g.group(&id).map(|x| (x.name.as_str(), x.apps.len())), Some(("Little ones", 3)));
    }

    #[test]
    fn a_deleted_group_takes_its_row_s_place_and_choice_with_it() {
        let mut g = Graph::default();
        g.create_group("Kids", None);
        g.create_group("Sport", None);
        let (kids, sport) = (g.layout.groups[0].row_id(), g.layout.groups[1].row_id());
        g.set_row_order(vec!["apps".into(), sport.clone(), kids.clone()]);
        g.set_row_shown(&kids, false);
        g.delete_group(&g.layout.groups[0].id.clone());
        assert_eq!(g.layout.row_order, vec!["apps".to_string(), sport]);
        assert!(g.row_choice(&kids).is_none());
        // A new group never takes an id still in use.
        g.create_group("Music", None);
        assert_eq!(g.layout.groups.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["g2", "g3"]);
    }

    #[test]
    fn groups_from_outside_are_held_to_the_limits() {
        let group = |id: &str, name: &str| AppGroup { id: id.into(), name: name.into(), apps: vec!["a".into(), "a".into()] };
        let mut layout = Layout { groups: vec![group("one", "Kids"), group("one", "Again"), group("two words", "Sport"), group("three", " ")], ..Layout::default() };
        layout.groups.extend((0..40).map(|i| group(&format!("n{i}"), &"x".repeat(90))));
        layout.normalise();
        assert_eq!(layout.groups.len(), AppGroup::MAX_GROUPS);
        assert_eq!((layout.groups[0].name.as_str(), layout.groups[0].apps.len()), ("Kids", 1));
        assert_eq!(layout.groups[1].id, "n0");
        assert_eq!(layout.groups[1].name.chars().count(), AppGroup::MAX_NAME);
    }

    #[test]
    fn a_mark_names_the_very_thing_marked_and_not_its_namesakes() {
        let mut g = Graph::default();
        let resume = |id: &str, source: &str, title: &str, episode: Option<(&str, &str)>| {
            let mut it = Item::content(id, ItemKind::Resume, source, title, DeepLink::None);
            it.last_used_ms = Some(1_000);
            (it.season, it.episode) = (episode.map(|e| e.0.to_string()), episode.map(|e| e.1.to_string()));
            it
        };
        g.replace_source("plugin:a", vec![resume("plugin:a:s1e3", "plugin:a", "The Bear", Some(("1", "3"))), resume("plugin:a:film", "plugin:a", "Heat", None)]);
        g.replace_source(
            "plugin:b",
            vec![resume("plugin:b:same", "plugin:b", "the bear", Some(("1", "3"))), resume("plugin:b:later", "plugin:b", "The Bear", Some(("2", "5"))), resume("plugin:b:film", "plugin:b", "Heat", None)],
        );
        // Every entry for the title leaves Continue watching, and the same episode elsewhere is named with it.
        let mut named = g.mark_watched("plugin:a:s1e3");
        named.sort();
        assert_eq!(named, ["plugin:a:s1e3", "plugin:b:same"]);
        assert_eq!(g.layout.watched.len(), 3);
        // The same title and episode from two years apart are two shows.
        let aged = |id: &str, source: &str, year: i32| {
            let mut it = resume(id, source, "The Office", Some(("1", "3")));
            it.facts = Facts::kept(Some(year), &[], None, 4, 320);
            it
        };
        g.replace_source("plugin:c", vec![aged("plugin:c:uk", "plugin:c", 2001)]);
        g.replace_source("plugin:d", vec![aged("plugin:d:us", "plugin:d", 2005), resume("plugin:d:undated", "plugin:d", "The Office", Some(("1", "3")))]);
        let mut named = g.mark_watched("plugin:c:uk");
        named.sort();
        assert_eq!(named, ["plugin:c:uk", "plugin:d:undated"]);
        g.unmark_watched("plugin:c:uk");
        // Marked from the entry with no year, which of the two it is cannot be told.
        assert_eq!(g.mark_watched("plugin:d:undated"), ["plugin:d:undated"]);
        assert_eq!(g.unmark_watched("plugin:d:undated"), ["plugin:d:undated"]);
        // With only one year among them, it can.
        g.replace_source("plugin:d", vec![resume("plugin:d:undated", "plugin:d", "The Office", Some(("1", "3")))]);
        let mut named = g.mark_watched("plugin:d:undated");
        named.sort();
        assert_eq!(named, ["plugin:c:uk", "plugin:d:undated"]);
        g.unmark_watched("plugin:d:undated");
        // A mark that stands is not named again, and a film is only itself.
        assert!(g.mark_watched("plugin:a:s1e3").is_empty());
        assert_eq!(g.mark_watched("plugin:a:film"), ["plugin:a:film"]);
        let mut unmarked = g.unmark_watched("plugin:b:same");
        unmarked.sort();
        assert_eq!(unmarked, ["plugin:a:s1e3", "plugin:b:same"]);
        // One watched some more since has no mark left to take off.
        g.mark_watched("plugin:a:film");
        g.items.get_mut("plugin:a:film").unwrap().last_used_ms = Some(2_000);
        assert!(g.unmark_watched("plugin:a:film").is_empty());
        assert!(g.layout.watched.is_empty());
    }

    #[test]
    fn the_saved_order_keeps_places_for_only_so_many_rows() {
        let mut g = Graph::default();
        let rows: Vec<String> = (0..MAX_ROW_ORDER + 50).map(|n| format!("plugin:p:day:{n}")).collect();
        g.set_row_order(rows.clone());
        assert_eq!(g.layout.row_order, rows[..MAX_ROW_ORDER]);
    }

    #[test]
    fn a_layout_saved_before_groups_still_reads() {
        let old = serde_json::to_value(Layout::default()).map(|mut v| {
            v.as_object_mut().unwrap().remove("groups");
            v
        });
        let layout: Layout = serde_json::from_value(old.unwrap()).unwrap();
        assert!(layout.groups.is_empty());
    }

    #[test]
    fn move_app_reorders_pins() {
        let mut g = Graph::default();
        g.replace_source("apps", vec![app("a", "A", None), app("b", "B", None), app("c", "C", None)]);
        g.pin_app("a");
        g.pin_app("b");
        g.move_app("c", 0);
        assert_eq!(g.layout.pinned_apps, vec!["c", "a", "b"]);
        g.move_app("a", 99);
        assert_eq!(g.layout.pinned_apps, vec!["c", "b", "a"]);
    }

    #[test]
    fn a_move_follows_the_row_as_shown_past_pins_of_missing_apps() {
        let mut g = Graph::default();
        g.replace_source("apps", vec![app("a", "A", None), app("b", "B", None), app("c", "C", None)]);
        g.layout.pinned_apps = vec!["gone".into(), "a".into(), "b".into()];
        g.move_app("a", 1);
        let shown: Vec<&str> = g.your_apps().iter().map(|it| it.id.as_str()).collect();
        assert_eq!(shown, vec!["app:b", "app:a", "app:c"]);
        assert_eq!(g.layout.pinned_apps, vec!["b", "a", "gone"]);
    }

    #[test]
    fn continue_watching_includes_watch_next_and_dedupes() {
        let mut g = Graph::default();
        let mut a = Item::content("wn:1", ItemKind::Resume, "tvprovider", "The Bear", DeepLink::ViewUri("x".into()));
        a.last_used_ms = Some(20);
        let mut b = Item::content("session:1", ItemKind::MediaSession, "sessions", "The Bear", DeepLink::ViewUri("y".into()));
        b.last_used_ms = Some(10);
        let mut c = Item::content("wn:2", ItemKind::Program, "tvprovider", "Up Next Show", DeepLink::ViewUri("z".into()));
        c.flags.watch_next = true;
        let d = Item::content("prog:9", ItemKind::Program, "tvprovider", "Schedule only", DeepLink::ViewUri("w".into()));
        g.replace_source("tvprovider", vec![a, c, d]);
        g.replace_source("sessions", vec![b]);
        let ids: Vec<&str> = g.continue_watching().iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["wn:1", "wn:2"]);
    }

    /// A resume point `title` from `provider`, last watched at `used`.
    fn watching(id: &str, provider: &str, title: &str, used: i64) -> Item {
        let mut it = Item::content(id, ItemKind::Resume, "tvprovider", title, DeepLink::ViewUri(id.to_string()));
        it.owner = Some(provider.to_string());
        it.last_used_ms = Some(used);
        it
    }

    #[test]
    fn a_provider_is_an_app_or_a_plugin_that_opens_in_none() {
        assert_eq!(watching("wn:1", "tv.canal", "A", 1).provider(), Some("tv.canal"));
        let mut server = Item::content("plugin:plex:1", ItemKind::Resume, "plugin:plex", "B", DeepLink::ViewOrLaunch { uri: "plex://1".into(), package: "com.plexapp.android".into() });
        assert_eq!(server.provider(), Some("com.plexapp.android"));
        server.deep_link = DeepLink::Control("search:B".into());
        assert_eq!(server.provider(), Some("plugin:plex"));
        // A Watch Next entry that names no app has no provider.
        assert_eq!(watching("wn:2", "", "C", 1).provider(), None);
    }

    #[test]
    fn a_muted_provider_stays_out_of_continue_watching_and_the_stage() {
        let mut g = Graph::default();
        g.replace_source("tvprovider", vec![watching("wn:c1", "tv.canal", "News", 30), watching("wn:c2", "tv.canal", "Severance", 20), watching("wn:p1", "tv.plex", "Severance", 10)]);
        let ids = |g: &Graph| g.continue_watching().iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&g), ["wn:c1", "wn:c2"]);
        g.mute_provider("tv.canal");
        // The same title from another app takes the place the muted one held.
        assert_eq!(ids(&g), ["wn:p1"]);
        assert_eq!(g.stage_candidates(6).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["wn:p1"]);
        // A pin is the user's own choice, muted or not.
        g.layout.stage_pins = vec!["wn:c1".into()];
        assert_eq!(g.stage_candidates(6).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["wn:c1", "wn:p1"]);
        // What each app brings is counted whether it is left out or not.
        let mut bringing: Vec<(&str, usize)> = g.continue_providers().into_iter().map(|(provider, count, _)| (provider, count)).collect();
        bringing.sort();
        assert_eq!(bringing, [("tv.canal", 2), ("tv.plex", 1)]);
        g.unmute_provider("tv.canal");
        assert_eq!(ids(&g), ["wn:c1", "wn:c2"]);
    }

    #[test]
    fn a_layout_saved_before_muting_still_loads() {
        let l: Layout = serde_json::from_str(r#"{"hidden":[],"pinned_apps":[],"row_order":[],"stage_pins":[]}"#).unwrap();
        assert!(l.muted_providers.is_empty());
    }

    #[test]
    fn no_provider_takes_more_than_half_the_stage_while_another_waits() {
        let mut g = Graph::default();
        let mut items: Vec<Item> = (0..8).map(|i| watching(&format!("wn:c{i}"), "tv.canal", &format!("Canal {i}"), 100 - i)).collect();
        items.extend((0..2).map(|i| watching(&format!("wn:p{i}"), "tv.plex", &format!("Plex {i}"), 50 - i)));
        g.replace_source("tvprovider", items);
        let stage = |g: &Graph, cap| g.stage_candidates(cap).iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        // Three places each way, then the one passed over fills the place still free.
        assert_eq!(stage(&g, 6), ["wn:c0", "wn:c1", "wn:c2", "wn:p0", "wn:p1", "wn:c3"]);
        // Two pins leave four places, so two for each.
        g.replace_source("apps", vec![app("a", "A", None), app("b", "B", None)]);
        g.layout.stage_pins = vec!["app:a".into(), "app:b".into()];
        assert_eq!(stage(&g, 6), ["app:a", "app:b", "wn:c0", "wn:c1", "wn:p0", "wn:p1"]);
        // On its own, one provider has every place.
        g.layout.stage_pins.clear();
        g.mute_provider("tv.plex");
        assert_eq!(stage(&g, 6), ["wn:c0", "wn:c1", "wn:c2", "wn:c3", "wn:c4", "wn:c5"]);
    }

    #[test]
    fn channels_sort_by_number_and_schedule_finds_now() {
        let mut g = Graph::default();
        let mut c10 = Item::content("chan:10", ItemKind::Channel, "tvprovider", "Ten", DeepLink::Tune("t".into()));
        c10.subtitle = Some("10".into());
        c10.channel_id = Some(10);
        let mut c2 = Item::content("chan:2", ItemKind::Channel, "tvprovider", "ABC", DeepLink::Tune("a".into()));
        c2.subtitle = Some("2".into());
        c2.channel_id = Some(2);
        let mut p = Item::content("prog:1", ItemKind::Program, "tvprovider", "News", DeepLink::Tune("a".into()));
        p.channel_id = Some(2);
        p.airing_start_ms = Some(100);
        p.airing_end_ms = Some(200);
        g.replace_source("tvprovider", vec![c10, c2, p]);
        let ids: Vec<&str> = g.channels().iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["chan:2", "chan:10"]);
        assert_eq!(g.airing_index(150).get(&2).map(|i| i.title.as_str()), Some("News"));
        assert!(!g.airing_index(250).contains_key(&2));
        assert_eq!(g.schedule_index(0, 1000).get(&2).map(Vec::len), Some(1));
    }

    #[test]
    fn a_stream_with_no_end_is_on_from_its_start() {
        let mut g = Graph::default();
        let mut ch = Item::content("chan:tw", ItemKind::Channel, "plugin:tw", "Someone", DeepLink::None);
        ch.channel_id = Some(7);
        let mut live = Item::content("prog:tw", ItemKind::Program, "plugin:tw", "Speedruns", DeepLink::None);
        live.channel_id = Some(7);
        live.airing_start_ms = Some(100);
        g.replace_source("plugin:tw", vec![ch, live]);
        assert!(!g.airing_index(50).contains_key(&7));
        assert_eq!(g.airing_index(5_000_000).get(&7).map(|i| i.title.as_str()), Some("Speedruns"));
        assert_eq!(g.live_now().len(), 1);
        assert_eq!(g.schedule_index(1_000, 2_000).get(&7).map(Vec::len), Some(1));
        assert_eq!(g.next_airing_change(50), Some(100));
        assert_eq!(g.next_airing_change(200), None);
    }

    #[test]
    fn layouts_never_repeat_an_entry() {
        let mut l = Layout { row_order: vec!["apps".into(), "live".into(), "apps".into()], pinned_apps: vec!["a".into(), "a".into()], stage_pins: vec!["x".into(), "y".into(), "x".into()], ..Default::default() };
        l.normalise();
        assert_eq!(l.row_order, vec!["apps", "live"]);
        assert_eq!(l.pinned_apps, vec!["a"]);
        assert_eq!(l.stage_pins, vec!["x", "y"]);
        let mut g = Graph::new(Layout::default());
        g.set_row_order(vec!["a".into(), "a".into()]);
        assert_eq!(g.layout.row_order, vec!["a"]);
    }

    #[test]
    fn stage_pins_respect_the_cap() {
        let mut g = Graph::default();
        let apps: Vec<Item> = (0..5).map(|i| app(&format!("p{i}"), "A", None)).collect();
        g.replace_source("apps", apps);
        g.layout.stage_pins = (0..5).map(|i| format!("app:p{i}")).collect();
        assert_eq!(g.stage_candidates(3).len(), 3);
    }

    #[test]
    fn a_control_is_lit_by_its_own_light_and_kept_off_the_stage() {
        let mut lamp = Item::content("plugin:h:lamp", ItemKind::Program, "plugin:h", "Lamp", DeepLink::None);
        assert!(!lamp.is_control());
        lamp.glyph = Some("light".into());
        lamp.on = Some(true);
        lamp.tint = Some(0xFF5599FF);
        assert!(lamp.is_control());
        assert_eq!(lamp.light(), 0xFF5599FF);
        // Off, it gives off no colour of its own.
        lamp.on = Some(false);
        assert_eq!(lamp.light(), color::HOUSELIGHT);
        // A scene has no state, and keeps the colour it was given.
        lamp.on = None;
        assert_eq!(lamp.light(), 0xFF5599FF);

        let mut g = Graph::default();
        g.replace_source("plugin:h", vec![lamp]);
        g.replace_source("apps", vec![app("p", "A", None)]);
        g.layout.stage_pins = vec!["plugin:h:lamp".into(), "app:p".into()];
        assert_eq!(g.stage_candidates(6).iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["app:p"]);
    }

    #[test]
    fn an_item_stored_before_controls_still_loads() {
        let stored = serde_json::to_value(Item::content("plugin:h:film", ItemKind::Program, "plugin:h", "Film", DeepLink::None)).unwrap();
        let mut old = stored.as_object().unwrap().clone();
        for field in ["glyph", "on", "tint", "more"] {
            old.remove(field);
        }
        let item: Item = serde_json::from_value(old.into()).unwrap();
        assert_eq!((item.glyph, item.on, item.tint, item.more), (None, None, None, None));
    }

    #[test]
    fn a_plugin_s_row_holds_what_it_put_there_and_nothing_hidden() {
        let mut g = Graph::default();
        let tile = |id: &str, row: &str| {
            let mut it = Item::content(id, ItemKind::Program, "plugin:h", id, DeepLink::None);
            it.row = Some(row.into());
            it
        };
        g.replace_source("plugin:h", vec![tile("plugin:h:a", "here"), tile("plugin:h:b", "here"), tile("plugin:h:c", "rooms")]);
        g.layout.hidden.insert("plugin:h:b".into());
        assert_eq!(g.plugin_row("h", "here").iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), ["plugin:h:a"]);
        assert_eq!(g.plugin_row("h", "rooms").len(), 1);
        assert!(g.plugin_row("h", "nowhere").is_empty());
    }

    #[test]
    fn overlapping_entries_give_the_same_programme_every_time() {
        let mut g = Graph::default();
        let programme = |id: &str, start: i64| {
            let mut p = Item::content(id, ItemKind::Program, "t", id, DeepLink::None);
            p.channel_id = Some(1);
            p.airing_start_ms = Some(start);
            p.airing_end_ms = Some(1000);
            p
        };
        g.replace_source("t", vec![programme("p:a", 0), programme("p:b", 100), programme("p:c", 100)]);
        assert_eq!(g.airing_index(500).get(&1).map(|i| i.id.as_str()), Some("p:c"));
    }

    #[test]
    fn the_next_change_is_the_nearest_boundary() {
        let mut g = Graph::default();
        let mut a = Item::content("p:1", ItemKind::Program, "t", "A", DeepLink::None);
        a.airing_start_ms = Some(100);
        a.airing_end_ms = Some(200);
        let mut b = Item::content("p:2", ItemKind::Program, "t", "B", DeepLink::None);
        b.airing_start_ms = Some(200);
        b.airing_end_ms = Some(400);
        g.replace_source("t", vec![a, b]);
        assert_eq!(g.next_airing_change(150), Some(200));
        assert_eq!(g.next_airing_change(250), Some(400));
        assert_eq!(g.next_airing_change(400), None);
    }

    #[test]
    fn replace_source_keeps_other_sources() {
        let mut g = Graph::default();
        g.replace_source("apps", vec![app("a", "A", None)]);
        let mut ch = Item::app("x", "y", "Channel");
        ch.id = "chan:1".into();
        ch.kind = ItemKind::Channel;
        ch.source = "tif".into();
        g.replace_source("tif", vec![ch]);
        g.replace_source("apps", vec![]);
        assert_eq!(g.len(), 1);
        assert!(g.get("chan:1").is_some());
    }
}
