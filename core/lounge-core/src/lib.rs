//! The public core: the only crate the Kotlin shell sees.
//!
//! Most entry points return at once; their work runs on the core's worker thread and the
//! results arrive through `SnapshotListener`. Those that answer a question wait for it: `guide`,
//! `perform`, `available_channels`, `search_plugins`, `install_plugin` and `companion_pairing`,
//! so they are called off the main thread. Reads such as `plugins`, `screensavers` and
//! `diagnostics` share a lock with the worker and can wait out an ingest or a build, so they are
//! called off the main thread too.

mod backups;
mod companion;
#[cfg(test)]
mod counted;
mod engine;
mod kids;
pub use kids::{KidsBedtime, KidsEnding, KidsLeave, KidsRest, KidsStatus};
mod plugins;
mod screensavers;
mod search;
mod tell;
mod worker;

use lounge_graph::{Graph, Layout};
use lounge_store::{PluginRow, Store, StoreError};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::Arc;

uniffi::setup_scaffolding!();

/// Lounge's own text in the languages it ships, one catalog each under `core/locales`.
pub(crate) const CATALOGS: lounge_words::Catalogs = &[
    ("cs", include_str!("../../locales/cs.po")),
    ("de", include_str!("../../locales/de.po")),
    ("es", include_str!("../../locales/es.po")),
    ("fil", include_str!("../../locales/fil.po")),
    ("fr", include_str!("../../locales/fr.po")),
    ("hu", include_str!("../../locales/hu.po")),
    ("id", include_str!("../../locales/id.po")),
    ("it", include_str!("../../locales/it.po")),
    ("nl", include_str!("../../locales/nl.po")),
    ("pl", include_str!("../../locales/pl.po")),
    ("pt-BR", include_str!("../../locales/pt-BR.po")),
    ("pt-PT", include_str!("../../locales/pt-PT.po")),
    ("ro", include_str!("../../locales/ro.po")),
    ("ru", include_str!("../../locales/ru.po")),
    ("tr", include_str!("../../locales/tr.po")),
    ("zh-CN", include_str!("../../locales/zh-CN.po")),
    ("zh-TW", include_str!("../../locales/zh-TW.po")),
];

/// The store's key for the language its rows and plugin items were written in.
const LANGUAGE_META: &str = "language";

// ---------------------------------------------------------------------------
// Records and enums that cross the boundary
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum DeviceTier {
    A,
    B,
    C,
}

impl DeviceTier {
    /// The tier as plugins and the phone are told it.
    pub(crate) fn letter(self) -> &'static str {
        match self {
            DeviceTier::A => "a",
            DeviceTier::B => "b",
            DeviceTier::C => "c",
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreConfig {
    pub data_dir: String,
    pub cache_dir: String,
    pub tier: DeviceTier,
    pub utc_offset_minutes: i32,
    pub has_tv_controls: bool,
    pub device_name: String,
    /// The panel's own pixels, which can be more than the TV draws its apps at: screensaver
    /// pictures are prepared for the panel. Zero when unknown.
    pub screen_width: u32,
    pub screen_height: u32,
}

impl CoreConfig {
    /// A panel taller than 1080p gets screensaver pictures prepared at 2160p.
    pub fn uhd_wallpapers(&self) -> bool {
        self.screen_height >= 2000
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AppRecord {
    pub package: String,
    pub activity: String,
    pub label: String,
    pub banner_path: Option<String>,
    pub icon_path: Option<String>,
    pub last_used_ms: Option<i64>,
    pub installed_ms: i64,
    pub is_game: bool,
    pub is_leanback: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AppUsage {
    pub package: String,
    pub last_used_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum ProgramKind {
    /// A Watch Next entry (resume point, next episode, new content, watchlist).
    WatchNext,
    /// A programme on another app's preview channel.
    Preview,
    /// A tuner / TV-input channel.
    Channel,
    /// A schedule entry (EPG) for a channel.
    Schedule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum WatchNextType {
    Continue,
    Next,
    New,
    Watchlist,
    Unknown,
}

/// One TvProvider row, with artwork already copied to local files by the shell.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ProgramRecord {
    pub id: String,
    pub kind: ProgramKind,
    pub package: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub season: Option<String>,
    pub episode: Option<String>,
    pub watch_next_type: WatchNextType,
    pub position_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub engaged_ms: Option<i64>,
    pub poster_path: Option<String>,
    pub poster_is_portrait: bool,
    pub thumbnail_path: Option<String>,
    pub logo_path: Option<String>,
    pub intent_uri: Option<String>,
    pub channel_id: Option<i64>,
    pub channel_name: Option<String>,
    pub channel_number: Option<String>,
    pub input_id: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub weight: i32,
    /// What the app says of it that no tile draws: when it came out, its genres, what it is about.
    #[uniffi(default = None)]
    pub year: Option<i32>,
    #[uniffi(default = [])]
    pub genres: Vec<String>,
    #[uniffi(default = None)]
    pub summary: Option<String>,
}

/// What the home says of a new version of Lounge.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UpdateNotice {
    /// It can be had, and waits for the person to ask for it.
    Available { version: String },
    /// It has been downloaded and waits for the person to install it.
    Ready { version: String },
    /// It has been installed, and its notes have not been opened.
    Installed { version: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

/// One active media session as the shell sees it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SessionRecord {
    pub package: String,
    pub app_label: String,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub art_path: Option<String>,
    pub duration_ms: Option<i64>,
    pub position_ms: Option<i64>,
    pub status: PlaybackStatus,
    pub can_pause: bool,
    pub can_play: bool,
    pub can_skip_next: bool,
    pub can_skip_previous: bool,
    pub updated_ms: i64,
    /// The album it is from, when the app names one.
    #[uniffi(default = None)]
    pub album: Option<String>,
    /// Whether Android lists the app among those for music and audio.
    #[uniffi(default = false)]
    pub audio_app: bool,
    /// Whether the app lets what is playing be moved to another place in it.
    #[uniffi(default = false)]
    pub can_seek: bool,
    /// What plays after this by title, the nearest first, where the app has a queue to tell of.
    #[uniffi(default = [])]
    pub up_next: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum InputState {
    Connected,
    Standby,
    Disconnected,
}

/// One TV input from `TvInputManager`: HDMI/AV ports (pass-through) and tuners.
#[derive(Clone, Debug, uniffi::Record)]
pub struct InputRecord {
    pub id: String,
    pub label: String,
    /// The name the user or CEC gave it ("PlayStation 5"), if any.
    pub custom_label: Option<String>,
    /// hdmi, av, tuner or other.
    pub kind: String,
    pub hdmi_port: Option<i32>,
    pub state: InputState,
    pub package: String,
    pub passthrough: bool,
}

/// Which optional accesses the user has granted; drives the notice tiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record, Serialize, Deserialize)]
pub struct Permissions {
    pub tv_listings: bool,
    pub notifications: bool,
    pub usage: bool,
}

/// What is playing right now, for the top bar chip and the Now Playing card.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub package: String,
    pub app_label: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub art_path: Option<String>,
    pub light_argb: u32,
    pub duration_ms: Option<i64>,
    pub position_ms: Option<i64>,
    pub status: PlaybackStatus,
    pub can_pause: bool,
    pub can_play: bool,
    pub can_skip_next: bool,
    pub can_skip_previous: bool,
    pub updated_ms: i64,
    /// Whether the app lets what is playing be moved to another place in it.
    #[uniffi(default = false)]
    #[serde(default)]
    pub can_seek: bool,
    /// What plays after this by title, the nearest first, where the app has a queue to tell of.
    #[uniffi(default = [])]
    #[serde(default)]
    pub up_next: Vec<String>,
}

/// One programme in the guide grid.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GuideProgramme {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub is_now: bool,
}

/// One channel row in the guide grid, programmes in airing order within the requested window.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GuideChannel {
    pub id: String,
    pub name: String,
    pub number: Option<String>,
    pub logo_path: Option<String>,
    pub light_argb: u32,
    pub action: String,
    pub programmes: Vec<GuideProgramme>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Guide {
    pub from_ms: i64,
    pub to_ms: i64,
    pub now_ms: i64,
    pub channels: Vec<GuideChannel>,
    /// The channel opened last, when it is among `channels`.
    #[uniffi(default = None)]
    pub last_channel: Option<String>,
}

/// One setting a plugin asks for, with its current value (secrets only say whether one is set).
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSettingInfo {
    pub key: String,
    pub label: String,
    /// text, list, url, secret_url, password, number, toggle or choice.
    pub kind: String,
    pub required: bool,
    pub help: Option<String>,
    /// What the plugin uses when nothing is set, as the manifest gives it.
    pub default_value: Option<String>,
    pub value: Option<String>,
    pub has_value: bool,
    /// What a choice offers, in the order to show it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[uniffi(default = [])]
    pub options: Vec<PluginSettingOption>,
    /// The least and the most a number may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub max: Option<f64>,
}

/// One thing a choice setting offers: the value that is saved and the words shown for it.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize)]
pub struct PluginSettingOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// Hex Ed25519 public key the bundle was signed with; pinned on first install.
    pub publisher: String,
    pub publisher_name: String,
    pub kinds: Vec<String>,
    pub fetch_hosts: Vec<String>,
    /// Whether the servers it is given or finds at home may show a certificate of their own.
    pub self_signed_servers: bool,
    pub enabled: bool,
    pub built_in: bool,
    /// Every required setting has a value.
    pub configured: bool,
    pub refresh_minutes: u32,
    /// How often it refreshes while it reaches only the home network, in seconds; 0 when it
    /// refreshes by the minute.
    #[serde(default)]
    #[uniffi(default = 0)]
    pub refresh_seconds: u32,
    pub last_refresh_ms: Option<i64>,
    pub last_error: Option<String>,
    /// What the plugin waits on the person for, in place of an error.
    pub ask: Option<PluginAsk>,
    /// Something the plugin says of what it shows, though nothing failed.
    #[serde(default)]
    #[uniffi(default = None)]
    pub note: Option<String>,
    pub items: u32,
    pub settings: Vec<PluginSettingInfo>,
    /// Packages of the apps the plugin brings to the home.
    pub for_apps: Vec<String>,
    /// Where an update that turned the plugin off also asks to reach. Empty unless that is why it is off.
    pub update_asks_to_reach: Vec<String>,
    /// An assistant that is given only the person's words, with nothing of the TV and no tools.
    #[serde(default)]
    #[uniffi(default = false)]
    pub answers_alone: bool,
    /// Whether the plugin is told what the person marks as watched or hides among its items.
    #[serde(default)]
    #[uniffi(default = false)]
    pub told: bool,
    /// The picture the plugin is known by, as a file on the TV: its own icon, or that of an
    /// app on the TV it is for.
    #[serde(default)]
    #[uniffi(default = None)]
    pub icon_path: Option<String>,
    /// Whether a refresh of the plugin is waiting or running. While it is, what the last one
    /// brought may be older than the settings.
    #[serde(default)]
    #[uniffi(default = false)]
    pub refreshing: bool,
    /// Whether the plugin keeps a sign-in on this TV that Sign out would forget, and shows no
    /// sign-in step in its place.
    #[serde(default)]
    #[uniffi(default = false)]
    pub can_sign_out: bool,
}

/// Who answers Ask AI and whether it can.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct AskStatus {
    /// The plugin chosen to answer. None while Ask AI is off.
    pub plugin: Option<String>,
    /// The chosen plugin is on and has what it needs.
    pub ready: bool,
    /// It answers alone, from the person's words only.
    pub alone: bool,
}

/// What is known of one thing beyond what its tile draws, for Ask AI.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct ItemFacts {
    pub year: Option<i32>,
    pub genres: Vec<String>,
    /// How long it runs, in minutes.
    pub minutes: Option<u32>,
    pub summary: Option<String>,
}

/// A step a plugin waits on the person for, such as a sign-in on their phone.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAsk {
    /// The whole instruction as one sentence.
    pub say: String,
    /// The address to open, with its scheme.
    pub link: Option<String>,
    /// The same as it is read out, without the scheme, when it is short enough to type.
    pub link_text: Option<String>,
    /// The code to enter there.
    pub code: Option<String>,
    /// What to do once the page is open, when it is more than entering the code.
    pub after: Option<String>,
    /// Whether the plugin can be asked for a new code.
    pub new_code: bool,
    /// Whether the TV notices by itself when the step is done.
    pub watched: bool,
    /// A QR code of the link as a picture on the TV, for the TV's own screen.
    pub qr_png_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CompanionStatus {
    pub running: bool,
    /// `http://<lan ip>:<port>` while running.
    pub url: Option<String>,
    pub port: u16,
    pub paired: u32,
    /// The code and QR link that pair a phone now. A used one is replaced at once, so this is
    /// what the TV shows; none once it has expired.
    pub pairing: Option<PairingInfo>,
}

/// What the TV shows to pair a phone: a code to type and a link (as a QR PNG) that pairs by itself.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PairingInfo {
    pub code: String,
    pub url: String,
    pub qr_png_path: String,
    pub expires_ms: i64,
}

/// A preview channel another app publishes, for the channels picker.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ChannelInfo {
    pub id: i64,
    pub name: String,
    pub package: String,
    pub enabled: bool,
    pub programmes: u32,
}

/// One row the home screen could show, for the row editor: whether it is on, and what it holds.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowInfo {
    pub id: String,
    pub title: String,
    pub shown: bool,
    /// Whether the user chose that, rather than the row following its default.
    pub chosen: bool,
    /// Tiles the row would carry now; a shown row with none stays off the screen.
    pub count: u32,
    /// One short line under the title: "14 apps", "Jellyfin, 30 titles", "Same apps as Your apps".
    pub detail: String,
}

/// A group of apps the person put together, for the editors. Its row on the home is `group:<id>`.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupInfo {
    pub id: String,
    pub name: String,
    /// Packages in the group's order, with any whose app is not on the TV now.
    pub apps: Vec<String>,
}

/// An app or plugin that Continue watching draws on, for the editors: how much it brings and
/// whether it is shown.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    /// What the layout knows it by: a tile's `provider`.
    pub id: String,
    pub title: String,
    pub icon_path: Option<String>,
    /// Titles it has to continue now.
    pub count: u32,
    pub shown: bool,
}

/// An item named for an editor list: something hidden or pinned.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRef {
    pub id: String,
    pub title: String,
    pub icon_path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum TileKind {
    Poster,
    Landscape,
    AppBanner,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum Badge {
    Live,
    New,
    Connected,
    Controller,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    pub id: String,
    pub kind: TileKind,
    pub title: String,
    pub subtitle: Option<String>,
    pub artwork_path: Option<String>,
    pub icon_path: Option<String>,
    pub light_argb: u32,
    pub progress: Option<f32>,
    pub badge: Option<Badge>,
    pub action: String,
    pub pinned: bool,
    pub stage_pinned: bool,
    /// The picture is the owning app's banner, standing in for art the item did not bring.
    #[serde(default)]
    pub borrowed_art: bool,
    /// What the tile says over a picture that already says some of the title: the rest of it,
    /// or nothing when the picture says it all. Unset, the tile says its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_title: Option<String>,
    /// Where the app falls by last opened and by arrival, for sorting the All apps screen; set
    /// only on that screen's tiles, and only changing when the order does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_rank: Option<u32>,
    /// The app or plugin something to continue comes from, as the layout knows it, and its name;
    /// set on those tiles only, so their menu can leave it out of Continue watching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_name: Option<String>,
    /// An app hidden from every row; only All apps and search still list it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[uniffi(default = false)]
    pub hidden: bool,
    /// How long is left, "23 minutes left", for what is read out about the tile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub time_left: Option<String>,
    /// The glyph a control wears in place of a picture, by its name in Lounge's set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub glyph: Option<String>,
    /// Whether a control is on, when it can be on or off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub on: Option<bool>,
    /// The plugin sheet with more to do with this tile, as "<plugin id>:<sheet id>".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub more: Option<String>,
    /// An app's own name while it goes by one the person gave it, so it is still found by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub also_called: Option<String>,
    /// Whether the tile is one season or one episode of its title, so its second line says which.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[uniffi(default = false)]
    pub part: bool,
    /// Whether the title is to be read whole, so a landscape tile gives it two lines.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[uniffi(default = false)]
    pub wrap_title: bool,
}

/// A QR code for the screen to draw itself: `size` modules a side, and row by row whether
/// each is dark.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct QrCode {
    pub size: u32,
    pub dark: Vec<bool>,
}

/// How a time zone's clock runs over a span: how far it is from UTC as the span opens, and
/// each change within it, in order.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct ZoneClock {
    pub first_offset_minutes: i32,
    pub changes: Vec<ZoneChange>,
}

/// One change of a zone's clock: its moment in epoch milliseconds, and the minutes from UTC
/// from then on.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct ZoneChange {
    pub at_ms: i64,
    pub offset_minutes: i32,
}

/// The TV's power and input controls, as the phone lists them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, uniffi::Record)]
pub struct TvControls {
    /// Why power and input are missing, and where to set them up, when they are.
    pub note: Option<String>,
    pub controls: Vec<TvControl>,
}

/// One row of [TvControls].
#[derive(Clone, Debug, Default, PartialEq, Serialize, uniffi::Record)]
pub struct TvControl {
    pub id: String,
    pub title: String,
    /// How things stand, at the row's end: "TV is on", "Standby".
    pub value: Option<String>,
    /// The label the row sits under, when it has one: "Switch the TV to".
    pub group: Option<String>,
    /// tv, power or input.
    pub glyph: String,
    /// Why the control last failed and what to do about it, under its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub detail: Option<String>,
}

/// What a press did, when it worked.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct Performed {
    /// A sentence the plugin gives for a press with nothing to see, such as "Movie time set".
    pub say: Option<String>,
}

/// A sheet a plugin describes: rows to press or step, in a panel at the side.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginSheet {
    pub title: String,
    pub subtitle: Option<String>,
    pub footnote: Option<String>,
    pub rows: Vec<PluginSheetRow>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginSheetRow {
    /// The same from one answer to the next, so focus can stay on the row.
    pub id: String,
    pub glyph: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub value: Option<String>,
    pub on: Option<bool>,
    pub kind: PluginSheetRowKind,
}

/// What a sheet row does. Each action is handed back through `plugin_sheet_press`.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum PluginSheetRowKind {
    Text,
    Group,
    Press { action: String },
    /// Left and Right, and OK when the row has a press of its own.
    Step { down: Option<String>, up: Option<String>, press: Option<String> },
    Open { sheet: String },
    /// The first OK asks `ask`; the second acts.
    Confirm { action: String, ask: String },
}

impl From<lounge_plugin_api::Sheet> for PluginSheet {
    fn from(sheet: lounge_plugin_api::Sheet) -> PluginSheet {
        use lounge_plugin_api::SheetRowKind as Kind;
        let rows = sheet
            .rows
            .into_iter()
            .map(|r| PluginSheetRow {
                kind: match (r.kind, r.resolve, r.sheet, r.ask) {
                    (Kind::Press, Some(action), _, _) => PluginSheetRowKind::Press { action },
                    (Kind::Step, press, _, _) => PluginSheetRowKind::Step { down: r.down, up: r.up, press },
                    (Kind::Open, _, Some(sheet), _) => PluginSheetRowKind::Open { sheet },
                    (Kind::Confirm, Some(action), _, Some(ask)) => PluginSheetRowKind::Confirm { action, ask },
                    (Kind::Group, ..) => PluginSheetRowKind::Group,
                    _ => PluginSheetRowKind::Text,
                },
                id: r.id,
                glyph: r.glyph,
                title: r.title,
                subtitle: r.subtitle,
                value: r.value,
                on: r.on,
            })
            .collect();
        PluginSheet { title: sheet.title, subtitle: sheet.subtitle, footnote: sheet.footnote, rows }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum RowSize {
    S,
    M,
    L,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub title: String,
    pub kind: TileKind,
    pub size: RowSize,
    pub badge: Option<Badge>,
    pub tiles: Vec<Tile>,
    /// A line beside the header, such as "Offline, showing what we have" for a plugin's row whose
    /// last refresh failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageAction {
    pub label: String,
    pub action: String,
}

/// What the spotlight is, so the Stage can compose its artwork appropriately: an app banner
/// is framed at native size, key art goes full-bleed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
pub enum SpotlightKind {
    App,
    Game,
    Content,
    Channel,
    Device,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageSpotlight {
    pub id: String,
    pub kind: SpotlightKind,
    pub category: String,
    pub title: String,
    pub lines: Vec<String>,
    pub progress: Option<f32>,
    pub artwork_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub icon_path: Option<String>,
    pub light_argb: u32,
    pub primary: StageAction,
    pub secondary: Option<StageAction>,
    pub explanation: Option<String>,
    /// Framed artwork sits at its own size over a soft backdrop; otherwise it fills the Stage.
    #[serde(default)]
    pub framed: bool,
    /// Source artwork aspect (width / height); 0 when unknown.
    #[serde(default)]
    pub art_aspect: f32,
    /// The lowered Stage's light: colours evenly across the band, left to right, read from the key
    /// art at index time; empty for framed art and anything without key art.
    #[serde(default)]
    pub glow_argb: Vec<u32>,
    /// Where the picture's interest sits vertically in its 16:9 frame (0 top, 1 bottom).
    #[serde(default = "half")]
    pub focal_y: f32,
    /// Where OK will take you: the app or plugin that has this, or the channel.
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub source_icon_path: Option<String>,
}

fn half() -> f32 {
    0.5
}

#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    pub spotlights: Vec<StageSpotlight>,
    pub strip: Vec<Tile>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeSnapshot {
    pub revision: u64,
    pub generated_at_ms: i64,
    pub stage: Stage,
    pub rows: Vec<Row>,
    /// Rows the user hid, built all the same so search still finds what is in them.
    #[serde(default)]
    pub hidden_rows: Vec<Row>,
    /// Every app, A to Z, for the All apps screen and for search.
    #[serde(default)]
    pub all_apps: Vec<Tile>,
    #[serde(default)]
    pub now_playing: Option<NowPlaying>,
    /// Pictures plugins published for the screensaver, prepared like any artwork.
    #[serde(default)]
    pub wallpapers: Vec<Wallpaper>,
    /// Kids mode is on: this is the home of the allowed apps alone.
    #[serde(default)]
    #[uniffi(default = false)]
    pub kids: bool,
    /// Kids mode rests: its time is up for today or it is bedtime, and this home is empty.
    #[serde(default)]
    #[uniffi(default = None)]
    pub kids_rest: Option<KidsRest>,
    /// Kids mode's time ends within a few minutes.
    #[serde(default)]
    #[uniffi(default = None)]
    pub kids_ending: Option<KidsEnding>,
    /// A reading a plugin keeps beside the clock.
    #[serde(default)]
    #[uniffi(default = None)]
    pub beside_clock: Option<ClockNote>,
}

/// A short reading beside the clock, such as the temperature outside, with what is drawn before it.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockNote {
    pub text: String,
    /// The prepared picture, such as the sky's symbol.
    #[serde(default)]
    pub icon_path: Option<String>,
    /// One of Lounge's glyphs, for an item with no picture.
    #[serde(default)]
    pub glyph: Option<String>,
    /// What a screen reader says of it: the item's title and the line under it.
    pub spoken: String,
}

/// An abstract screensaver a plugin publishes, checked and ready for the renderer.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct ShaderScreensaver {
    /// "plugin:<plugin id>:<item id>".
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub source: String,
    pub plugin_name: String,
    pub uniforms: Vec<ShaderUniform>,
}

/// A value for one of a program's own uniforms: numbers, or a colour as ARGB.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct ShaderUniform {
    pub name: String,
    pub floats: Vec<f32>,
    pub color_argb: Option<u32>,
}

/// One screensaver picture from a plugin: the prepared file, what it shows and who sent it.
#[derive(Clone, Debug, PartialEq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wallpaper {
    pub artwork_path: String,
    pub title: String,
    /// The line under the title, when the plugin gave one; otherwise the screensaver names the source.
    #[serde(default)]
    pub subtitle: Option<String>,
    pub source: String,
    /// Shown whole with the room around it, in its own shape, rather than filling the screen.
    #[serde(default)]
    pub framed: bool,
}

impl HomeSnapshot {
    pub fn empty() -> HomeSnapshot {
        HomeSnapshot {
            revision: 0,
            generated_at_ms: 0,
            stage: Stage {
                spotlights: Vec::new(),
                strip: Vec::new(),
            },
            rows: Vec::new(),
            hidden_rows: Vec::new(),
            all_apps: Vec::new(),
            now_playing: None,
            wallpapers: Vec::new(),
            kids: false,
            kids_rest: None,
            kids_ending: None,
            beside_clock: None,
        }
    }
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum LayoutCommand {
    HideItem { id: String },
    UnhideItem { id: String },
    /// Leaves an app's or plugin's titles out of Continue watching, by a tile's `provider`.
    MuteProvider { provider: String },
    UnmuteProvider { provider: String },
    /// Leaves something out of Continue watching and off the Stage until it is watched some more.
    MarkWatched { id: String },
    UnmarkWatched { id: String },
    PinApp { package: String },
    UnpinApp { package: String },
    MoveApp { package: String, to_index: u32 },
    PinToStage { id: String },
    UnpinFromStage { id: String },
    SetRowOrder { row_ids: Vec<String> },
    ShowRow { row_id: String },
    HideRow { row_id: String },
    /// Moves a row to `to_index` in the home's order, counting every row the home could show.
    MoveRow { row_id: String, to_index: u32 },
    /// How many recently opened apps follow the pins in Your apps; zero keeps the row to pins.
    SetRecentApps { count: u32 },
    /// Whether the home keeps to apps alone.
    SetAppsOnly { on: bool },
    /// Whether the TV's home shows the Stage. With it off, Continue watching holds every title,
    /// those the Stage would have shown among them.
    SetStageShown { on: bool },
    /// Starts a group of apps, a row of its own, with `package` in it if one is given.
    CreateGroup { name: String, package: Option<String> },
    RenameGroup { group_id: String, name: String },
    DeleteGroup { group_id: String },
    AddToGroup { group_id: String, package: String },
    RemoveFromGroup { group_id: String, package: String },
    /// Gives an app the name it goes by on Lounge, or with nothing its own name back.
    RenameApp { package: String, name: Option<String> },
    /// Moves an app to `to_index` in its group as the group's row shows it.
    MoveInGroup { group_id: String, package: String, to_index: u32 },
    ResetLayout,
    DismissNotice { id: String },
    EnableChannel { channel_id: i64 },
    DisableChannel { channel_id: i64 },
    /// Whether the home shows its ways into TV controls on a TV that has them.
    SetTvControlsShown { on: bool },
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Diagnostics {
    pub items: u32,
    pub revision: u64,
    pub ffi_calls: u64,
    pub last_ingest_ms: i64,
    pub last_build_micros: u64,
    pub db_bytes: u64,
    pub queue_depth: u32,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("storage: {detail}")]
    Storage { detail: String },
    #[error("unknown action: {action}")]
    UnknownAction { action: String },
    #[error("platform: {detail}")]
    Platform { detail: String },
    #[error("plugin: {detail}")]
    Plugin { detail: String },
    #[error("companion: {detail}")]
    Companion { detail: String },
    /// The disk is full or would not read or write. The database may be sound, so it is kept.
    #[error("storage: the disk is full or would not read or write")]
    DiskFull,
    /// Kids mode would not do what was asked. The detail is a sentence for the screen.
    #[error("{detail}")]
    Kids { detail: String },
}

impl From<lounge_store::StoreError> for CoreError {
    fn from(e: lounge_store::StoreError) -> Self {
        if e.is_disk_full() {
            return CoreError::DiskFull;
        }
        CoreError::Storage {
            detail: e.to_string(),
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum PlatformError {
    #[error("{detail}")]
    Failed { detail: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for PlatformError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        PlatformError::Failed {
            detail: e.to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Foreign traits implemented by the Kotlin shell
// ---------------------------------------------------------------------------

#[uniffi::export(with_foreign)]
pub trait Platform: Send + Sync {
    fn launch_app(&self, package: String, activity: String) -> Result<(), PlatformError>;
    fn view_uri(&self, uri: String) -> Result<(), PlatformError>;
    fn switch_input(&self, input_id: String) -> Result<(), PlatformError>;
    fn tune(&self, channel_uri: String) -> Result<(), PlatformError>;
    fn control(&self, command: String) -> Result<(), PlatformError>;
    fn open_app_info(&self, package: String) -> Result<(), PlatformError>;
    /// Transport command for `package`'s media session: play-pause, play, pause, next, previous, stop,
    /// or `seek=` with a place in milliseconds.
    fn media_command(&self, package: String, command: String) -> Result<(), PlatformError>;
    /// Ask the user for an optional access: tv_listings, notifications, usage.
    fn request_permission(&self, name: String) -> Result<(), PlatformError>;
    /// Play a stream URL in whatever player the device has, from `start_ms` when given. The
    /// player is handed `headers` for its request, and an audio player is asked first when `audio`.
    fn play_stream(&self, url: String, title: String, start_ms: Option<i64>, headers: std::collections::HashMap<String, String>, audio: bool) -> Result<(), PlatformError>;
    /// A remote key from the companion: up, down, left, right, center, back, home, menu,
    /// play_pause, rewind, fast_forward, volume_up, volume_down, mute.
    fn send_key(&self, key: String) -> Result<(), PlatformError>;
    /// Text from the companion into the TV's focused field.
    fn type_text(&self, text: String) -> Result<(), PlatformError>;
    /// The shell's own settings by name, such as the theme and the background, for a backup.
    fn preferences(&self) -> Result<std::collections::HashMap<String, String>, PlatformError>;
    /// Sets the settings a backup carried. A name or a value the shell does not know is left as it is.
    fn restore_preferences(&self, preferences: std::collections::HashMap<String, String>) -> Result<(), PlatformError>;
    /// The TV's power and input controls as they stand now, for the phone to list.
    fn tv_controls(&self) -> Result<TvControls, PlatformError>;
    /// Runs one of those controls by its id. The error is a sentence saying what to check.
    fn run_tv_control(&self, id: String) -> Result<(), PlatformError>;
    /// What only the shell knows, as JSON for the phone to show: "settings" or "notifications".
    fn phone_view(&self, what: String) -> Result<String, PlatformError>;
    /// How the clock of the time zone named `zone` in the time zone database runs from
    /// `from_ms` to `until_ms`, both in epoch milliseconds. Nothing for a zone the TV does not know.
    fn zone_clock(&self, zone: String, from_ms: i64, until_ms: i64) -> Result<Option<ZoneClock>, PlatformError>;
}

#[uniffi::export(with_foreign)]
pub trait SnapshotListener: Send + Sync {
    fn on_snapshot(&self, snapshot: HomeSnapshot);
}

#[uniffi::export(with_foreign)]
pub trait SearchListener: Send + Sync {
    /// More rows for the search, to go below those already handed over.
    fn on_found(&self, rows: Vec<Row>);
}

// ---------------------------------------------------------------------------
// The core object
// ---------------------------------------------------------------------------

impl Core {
    /// The calls a paired phone makes, for a test to press as a phone does.
    #[doc(hidden)]
    pub fn as_phone(&self) -> Arc<dyn lounge_companion::CompanionActions> {
        companion::actions(&self.inner)
    }
}

pub(crate) struct Inner {
    pub config: CoreConfig,
    pub platform: Arc<dyn Platform>,
    pub state: Mutex<State>,
    pub snapshot: RwLock<HomeSnapshot>,
    /// The snapshot as phones are served it, with the revision it was made from. It leaves out
    /// the screensaver's pictures, which the phone page never shows.
    pub snapshot_json: Mutex<(u64, String)>,
    pub listeners: Mutex<Vec<Arc<dyn SnapshotListener>>>,
    pub ffi_calls: AtomicU64,
    pub screen_on: AtomicBool,
    pub last_ingest_ms: AtomicU64,
    pub last_build_micros: AtomicU64,
    pub tx: crossbeam_channel::Sender<worker::Job>,
    pub queue_depth: AtomicU64,
    pub loaded: parking_lot::Condvar,
    pub utc_offset_minutes: AtomicI32,
    /// When the TV's clock next changes for daylight saving, and its minutes from UTC from then.
    pub next_utc_offset: Mutex<Option<(i64, i32)>>,
    /// Whether the TV has said which clock it shows, twelve hours or twenty-four.
    pub clock_known: AtomicBool,
    pub plugins: Arc<plugins::PluginManager>,
    pub companion: Mutex<Option<lounge_companion::Companion>>,
    pub started_ms: i64,
    /// What the tiles of the latest plugin search open, by tile id.
    pub search_links: Mutex<search::SearchLinks>,
    /// The plugin whose item was opened last, refreshed once Lounge is back in front.
    pub opened_plugin: Mutex<Option<String>>,
    /// What an address in the home is told of this TV, once a person has given one.
    pub tell: tell::Tell,
    /// Whether Kids mode has been told someone is watching since the start, so it is told once.
    pub kids_watched: AtomicBool,
    /// The question a phone put to Ask AI and still waits on.
    pub phone_ask: Mutex<Option<companion::PhoneAsk>>,
}

impl Inner {
    pub(crate) fn enqueue_job(&self, job: worker::Job) {
        self.queue_depth.fetch_add(1, Ordering::Relaxed);
        if self.tx.send(job).is_err() {
            tracing::error!("worker thread is gone; job dropped");
        }
    }
}

pub(crate) struct State {
    pub graph: Graph,
    pub store: Store,
    pub revision: u64,
    pub art_dir: PathBuf,
    /// How many pictures prepare at once: each one holds its full-size decode while it works.
    pub art_threads: usize,
    /// The `art_threads` threads pictures are prepared on.
    pub art_pool: Option<Arc<rayon::ThreadPool>>,
    pub permissions: Permissions,
    pub now_playing: Option<NowPlaying>,
    /// What the home says of a new version, if anything.
    pub update: Option<UpdateNotice>,
    /// What Lounge has lost on this TV, `home`, `home_back_on` or `buttons`, with the round it was lost in.
    pub lost: Option<(String, u32)>,
    /// Whether the home offers Lite mode because this TV has been slow to draw it.
    pub lite_offer: bool,
    /// Settings lost with a damaged database, until the person has answered the notice of it.
    pub damage: Option<backups::Damage>,
    /// Set once the worker has loaded the stored items into the graph.
    pub loaded: bool,
    /// Installed plugins with their manifests, for rows and refresh scheduling.
    pub plugins: Vec<plugins::PluginEntry>,
    /// How often each app was opened in each local hour, for honest "usually" explanations.
    pub habits: std::collections::HashMap<String, [u32; 24]>,
    /// Packages whose media session was playing at the last session ingest.
    pub playing: std::collections::HashSet<String>,
    /// Ingests whose pictures are still being prepared, a few at a time.
    pub pending_art: worker::PendingArt,
    /// The latest preview programmes from the TV provider. Their pictures are prepared only once
    /// their channel is switched on, which can be after they arrived.
    pub last_previews: Vec<ProgramRecord>,
    /// Whether the TV shows a 24-hour clock, so the Stage writes times as the clock does.
    pub clock_24h: bool,
    /// The inputs the TV last reported. Their tiles are worded when taken in, so they are
    /// taken in again when the language changes.
    pub last_inputs: Vec<InputRecord>,
    /// What each source's stored rows were last replaced with, so the same rows are not written again.
    pub stored_rows: worker::StoredRows,
    /// The rows each plugin's last refresh published, by plugin id.
    pub published_rows: std::collections::HashMap<String, Vec<lounge_plugin_api::PublishedRow>>,
    /// What the stored media sessions last held, so playing on is not written at every report.
    pub stored_sessions: worker::StoredSessions,
    /// Kids mode: whether it is on, its code and a reset under way.
    pub kids: kids::Kids,
    /// What the clock read when uses were first found noted at a time still to come, and the
    /// time since the TV started that it was read at.
    pub ahead_since: Option<(i64, i64)>,
}

#[derive(uniffi::Object)]
pub struct Core {
    inner: Arc<Inner>,
}

#[uniffi::export]
impl Core {
    /// Open (or create) the database under `config.data_dir`, load the persisted snapshot so
    /// the first frame has content, and start the worker thread.
    #[uniffi::constructor]
    pub fn open(config: CoreConfig, platform: Arc<dyn Platform>) -> Result<Arc<Self>, CoreError> {
        init_logging();
        let db_path = PathBuf::from(&config.data_dir).join(DB_FILE);
        let gone = !Store::exists(&db_path) && backups::had_settings(&config.data_dir);
        let Opened { store, layout, persisted, plugins: plugin_rows, habits, language, lost } =
            open_store(&db_path).inspect_err(|e| tracing::error!("could not open the database: {e}"))?;
        // What is stored was written in this language, so it is spoken until the TV says which it shows.
        if let Some(language) = language {
            lounge_words::speak(&language, &[CATALOGS]);
        }
        // Only the persisted snapshot is needed for the first frame; the graph itself is loaded
        // by the worker as its first job, so opening the core costs one small read.
        let graph = Graph::new(layout);
        let (revision, snapshot) = match persisted {
            Some((rev, json)) => match serde_json::from_str::<HomeSnapshot>(&json) {
                Ok(s) => (rev, s),
                Err(e) => {
                    tracing::warn!("persisted snapshot unreadable, rebuilding: {e}");
                    (rev, HomeSnapshot::empty())
                }
            },
            None => (0, HomeSnapshot::empty()),
        };
        let art_dir = lounge_artwork::out_dir_for(&PathBuf::from(&config.cache_dir));
        let art_threads = match config.tier { DeviceTier::A => 2, _ => 1 };
        let art_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(art_threads)
            .thread_name(|i| format!("lounge-art-{i}"))
            .build()
            .ok()
            .map(Arc::new);
        let plugin_entries = plugins::entries_from_rows(&plugin_rows);
        let published_rows = plugin_rows.iter().map(|row| (row.id.clone(), plugins::stored_published_rows(&store, &row.id))).filter(|(_, rows)| !rows.is_empty()).collect();
        let (plugin_manager, plugin_jobs, plugin_services) = plugins::PluginManager::new(&PathBuf::from(&config.data_dir), &PathBuf::from(&config.cache_dir));
        let utc_offset = config.utc_offset_minutes;
        let damage = backups::damage(&store, &config.data_dir, lost || gone);
        let kids = kids::Kids::load(&store);
        let tell = tell::Tell::start(&store, config.device_name.clone());

        let (tx, rx) = crossbeam_channel::unbounded();
        let inner = Arc::new(Inner {
            config,
            platform,
            state: Mutex::new(State {
                graph,
                store,
                revision,
                art_dir,
                art_threads,
                art_pool,
                permissions: Permissions::default(),
                update: None,
                lost: None,
                lite_offer: false,
                damage,
                now_playing: None,
                loaded: false,
                plugins: plugin_entries,
                habits,
                playing: Default::default(),
                pending_art: Default::default(),
                last_previews: Vec::new(),
                clock_24h: false,
                last_inputs: Vec::new(),
                stored_rows: Default::default(),
                published_rows,
                stored_sessions: Default::default(),
                kids,
                ahead_since: None,
            }),
            snapshot: RwLock::new(snapshot),
            snapshot_json: Mutex::new((0, String::new())),
            listeners: Mutex::new(Vec::new()),
            ffi_calls: AtomicU64::new(0),
            screen_on: AtomicBool::new(true),
            last_ingest_ms: AtomicU64::new(0),
            last_build_micros: AtomicU64::new(0),
            tx,
            queue_depth: AtomicU64::new(0),
            loaded: parking_lot::Condvar::new(),
            utc_offset_minutes: AtomicI32::new(utc_offset),
            next_utc_offset: Mutex::new(None),
            clock_known: AtomicBool::new(false),
            plugins: plugin_manager,
            companion: Mutex::new(None),
            started_ms: now_ms(),
            search_links: Mutex::new(search::SearchLinks::default()),
            opened_plugin: Mutex::new(None),
            tell,
            kids_watched: AtomicBool::new(false),
            phone_ask: Mutex::new(None),
        });
        inner.queue_depth.fetch_add(1, Ordering::Relaxed);
        let _ = inner.tx.send(worker::Job::LoadGraph);
        worker::spawn(Arc::clone(&inner), rx);
        plugins::spawn(Arc::clone(&inner), plugin_jobs, plugin_services);
        tracing::info!("core opened, revision {}", inner.state.lock().revision);
        Ok(Arc::new(Core { inner }))
    }

    /// Register for snapshots. The current snapshot is delivered immediately.
    pub fn add_listener(&self, listener: Arc<dyn SnapshotListener>) {
        self.count();
        // Delivered with no lock held, so the listener may call back into the core. It is listed
        // once nothing newer came out meanwhile, so it neither misses one nor ends on an older one.
        let mut snapshot = self.inner.snapshot.read().clone();
        loop {
            let delivered = snapshot.revision;
            listener.on_snapshot(snapshot);
            let mut listeners = self.inner.listeners.lock();
            let current = self.inner.snapshot.read();
            if current.revision == delivered {
                listeners.push(listener);
                return;
            }
            snapshot = current.clone();
        }
    }

    pub fn snapshot(&self) -> HomeSnapshot {
        self.count();
        self.inner.snapshot.read().clone()
    }

    /// Replace the complete set of installed apps.
    pub fn ingest_apps(&self, apps: Vec<AppRecord>) {
        self.count();
        self.enqueue(worker::Job::IngestApps(apps));
    }

    pub fn report_usage(&self, usage: Vec<AppUsage>) {
        self.count();
        self.enqueue(worker::Job::Usage(usage));
    }

    /// Replace everything read from the TV provider.
    pub fn ingest_programs(&self, programs: Vec<ProgramRecord>) {
        self.count();
        self.enqueue(worker::Job::IngestPrograms(programs));
    }

    /// Replace the set of TV inputs.
    pub fn ingest_inputs(&self, inputs: Vec<InputRecord>) {
        self.count();
        self.inner.state.lock().last_inputs.clone_from(&inputs);
        self.enqueue(worker::Job::IngestInputs(inputs));
    }

    /// The current media sessions; observed playback becomes resume items.
    pub fn ingest_sessions(&self, sessions: Vec<SessionRecord>) {
        self.count();
        self.enqueue(worker::Job::IngestSessions(sessions));
    }

    pub fn set_permissions(&self, permissions: Permissions) {
        self.count();
        self.enqueue(worker::Job::Permissions(permissions));
    }

    /// What the home says of a new version; `None` takes the notice down.
    pub fn set_update_notice(&self, notice: Option<UpdateNotice>) {
        self.count();
        self.enqueue(worker::Job::UpdateNotice(notice));
    }

    /// Something Lounge was set up to hold and has lost, `home`, `home_back_on` or `buttons`, for a
    /// notice at the top of the home; `None` takes it down. A new `round` brings back a notice that
    /// was dismissed.
    pub fn set_lost_notice(&self, lost: Option<String>, round: u32) {
        self.count();
        self.enqueue(worker::Job::LostNotice(lost.map(|what| (what, round))));
    }

    /// Whether the home offers Lite mode in a notice at its top, until it is dismissed.
    pub fn set_lite_offer(&self, shown: bool) {
        self.count();
        self.enqueue(worker::Job::LiteOffer(shown));
    }

    /// Whether the offer of Lite mode was dismissed on this TV, which a layout reset does not undo.
    pub fn lite_offer_answered(&self) -> bool {
        self.count();
        engine::lite_offer_answered(&self.inner.state.lock().store)
    }

    /// The guide grid: every tuner channel with its schedule for `hours` from `from_ms`.
    pub fn guide(&self, from_ms: i64, hours: u32) -> Guide {
        self.count();
        engine::wait_for_graph(&self.inner);
        let now = now_ms();
        let to_ms = from_ms + hours as i64 * 3_600_000;
        let state = self.inner.state.lock();
        // Channels play in no app a parent could have allowed, so Kids mode has no guide.
        if state.kids.on {
            return Guide { from_ms, to_ms, now_ms: now, channels: Vec::new(), last_channel: None };
        }
        let schedules = state.graph.schedule_index(from_ms, to_ms);
        let channels = state.graph.channels();
        let last_channel = state.graph.opened_lately(&channels, now).first().map(|ch| ch.id.clone());
        let channels = channels
            .into_iter()
            .map(|ch| GuideChannel {
                id: ch.id.clone(),
                name: ch.title.clone(),
                number: ch.subtitle.clone(),
                logo_path: ch.artwork.logo.clone(),
                light_argb: ch.light(),
                action: format!("open:{}", ch.id),
                programmes: ch
                    .channel_id
                    .and_then(|cid| schedules.get(&cid))
                    .map(|progs| {
                        progs
                            .iter()
                            .map(|p| GuideProgramme {
                                id: p.id.clone(),
                                title: p.title.clone(),
                                subtitle: p.subtitle.clone(),
                                start_ms: p.airing_start_ms.unwrap_or(from_ms),
                                end_ms: p.airing_end_ms.unwrap_or(to_ms),
                                is_now: matches!((p.airing_start_ms, p.airing_end_ms), (Some(s), Some(e)) if s <= now && now < e),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect();
        Guide {
            from_ms,
            to_ms,
            now_ms: now,
            channels,
            last_channel,
        }
    }

    /// Every row the home could show, in order, for the row editor.
    pub fn home_rows(&self) -> Vec<RowInfo> {
        self.count();
        engine::wait_for_graph(&self.inner);
        let state = self.inner.state.lock();
        engine::row_infos(&state, &self.inner.config)
    }

    /// The groups of apps the person made, in the order they were made.
    pub fn app_groups(&self) -> Vec<GroupInfo> {
        self.count();
        engine::wait_for_graph(&self.inner);
        let state = self.inner.state.lock();
        engine::group_infos(&state)
    }

    /// Whether the home keeps to apps alone.
    pub fn apps_only(&self) -> bool {
        self.count();
        self.inner.state.lock().graph.layout.apps_only
    }

    /// Whether the notice `id` was dismissed with "Don't show this again".
    pub fn notice_dismissed(&self, id: String) -> bool {
        self.count();
        engine::wait_for_graph(&self.inner);
        self.inner.state.lock().graph.layout.dismissed_notices.contains(&id)
    }

    /// How many recently opened apps follow the pins in Your apps.
    pub fn recent_apps(&self) -> u32 {
        self.count();
        self.inner.state.lock().graph.layout.recent_apps
    }

    /// Items hidden from every row, by title.
    pub fn hidden_items(&self) -> Vec<ItemRef> {
        self.count();
        engine::wait_for_graph(&self.inner);
        let state = self.inner.state.lock();
        engine::hidden_items(&state)
    }

    /// Every app and plugin Continue watching draws on, by name, with those left out of it.
    pub fn continue_sources(&self) -> Vec<SourceInfo> {
        self.count();
        engine::wait_for_graph(&self.inner);
        let state = self.inner.state.lock();
        engine::continue_sources(&state, &self.inner.plugins)
    }

    /// Preview channels other apps publish, with whether each is shown as a row.
    pub fn available_channels(&self) -> Vec<ChannelInfo> {
        self.count();
        engine::wait_for_graph(&self.inner);
        let state = self.inner.state.lock();
        let mut channels: Vec<ChannelInfo> = state
            .graph
            .preview_channels()
            .into_iter()
            .map(|(id, name, items)| ChannelInfo {
                id,
                name: engine::channel_title(&state.graph, id, &name, &items),
                package: items.first().and_then(|it| it.owner.clone()).unwrap_or_default(),
                enabled: state.graph.layout.enabled_channels.contains(&id),
                programmes: items.len() as u32,
            })
            .collect();
        // In the order of the names as they now read.
        channels.sort_by_cached_key(|c| (lounge_graph::rank::name_key(&c.name), c.id));
        channels
    }

    /// Keeps a backup of how the TV is set up, as before an update changes anything. It reads the
    /// shell's settings and writes a file, so it is called off the main thread.
    pub fn keep_backup(&self) {
        self.count();
        backups::keep(&self.inner);
    }

    /// Whether settings were lost with a damaged database and the person has not answered yet.
    pub fn settings_lost(&self) -> bool {
        self.count();
        backups::pending(&self.inner.state.lock())
    }

    /// Says that the plugins that come with Lounge are in place, so lost settings can be restored.
    pub fn bundled_plugins_ready(&self) {
        self.count();
        if backups::plugins_ready(&mut self.inner.state.lock()) {
            self.enqueue(worker::Job::Rebuild);
        }
    }

    pub fn command(&self, command: LayoutCommand) {
        self.count();
        self.enqueue(worker::Job::Command(command));
    }

    /// Dispatch a tile or stage action. Returns an error only for malformed actions;
    /// platform failures are reported by the platform itself.
    pub fn perform(&self, action: String) -> Result<Performed, CoreError> {
        self.count();
        engine::perform(&self.inner, &action)
    }

    /// The QR code that leads to `text`, such as an address to open on a phone.
    pub fn qr_code(&self, text: String) -> Result<QrCode, CoreError> {
        self.count();
        let (size, dark) = lounge_companion::qr_modules(&text).map_err(|e| CoreError::Companion { detail: e.to_string() })?;
        Ok(QrCode { size, dark })
    }

    /// Refuses what only the full home offers while Kids mode is on. No screen of Kids mode
    /// asks for these, and this keeps one that forgets from getting them.
    fn outside_kids_mode(&self) -> Result<(), CoreError> {
        if self.inner.state.lock().kids.on {
            return Err(CoreError::Kids { detail: lounge_words::t!("That isn't part of Kids mode.") });
        }
        Ok(())
    }

    /// The sheet a plugin describes under `id`. Blocks while the plugin answers.
    pub fn plugin_sheet(&self, plugin: String, id: String) -> Result<PluginSheet, CoreError> {
        self.count();
        self.outside_kids_mode()?;
        self.inner.plugins.read_sheet(&plugin, &id).map(PluginSheet::from).map_err(|detail| CoreError::Plugin { detail })
    }

    /// Hands a sheet row's action to its plugin. Only the TV's own screens call this; a phone
    /// names a row of a sheet it was given, so it cannot send a plugin an action of its own.
    pub fn plugin_sheet_press(&self, plugin: String, action: String) -> Result<Performed, CoreError> {
        self.count();
        self.outside_kids_mode()?;
        engine::dispatch(&self.inner, lounge_graph::DeepLink::PluginResolve { plugin, action })
    }

    /// Asks a plugin for a new address for the live picture it is showing at `url`. Only a
    /// picture a tile or a sheet opened can be asked about, with the action that opened it.
    pub fn plugin_live(&self, plugin: String, url: String) -> Result<String, CoreError> {
        self.count();
        self.outside_kids_mode()?;
        engine::live_again(&self.inner, &plugin, &url)
    }

    /// Fetches a picture for a plugin's live view, by the rules the plugin itself fetches under.
    pub fn plugin_picture(&self, plugin: String, url: String) -> Result<Vec<u8>, CoreError> {
        self.count();
        self.outside_kids_mode()?;
        self.inner.plugins.picture(&plugin, &url).map_err(|detail| CoreError::Plugin { detail })
    }

    /// Whether the TV is awake and whether its screensaver is up, for the home to be told of a change.
    pub fn set_device_state(&self, awake: bool, screensaver: bool) {
        self.count();
        self.inner.tell.device(awake, screensaver);
        // Kids mode's time counts only while the TV is awake and its screensaver is not up.
        let clock = kids::Clock::of(&self.inner);
        if kids::device(&mut self.inner.state.lock(), awake, screensaver, &clock) {
            self.enqueue(worker::Job::Rebuild);
        }
    }

    /// The media sessions as they stand, the one that matters most first, for the home to be
    /// told when something plays, is paused or ends. It is given them whichever app is in front.
    pub fn tell_sessions(&self, sessions: Vec<SessionRecord>) {
        self.count();
        self.inner.tell.sessions(&sessions);
    }

    /// A button on the remote whose job is to tell the home it was pressed.
    pub fn tell_button(&self, name: String) {
        self.count();
        self.inner.tell.button(&name);
    }

    /// An app's own name while it goes by another the person gave it, or nothing while it does not.
    pub fn own_app_name(&self, package: String) -> Option<String> {
        self.count();
        self.inner.state.lock().graph.own_app_name(&package).map(str::to_string)
    }

    /// Whether an address in the home is told what happens here, which is what gives a button that job.
    pub fn tells_home(&self) -> bool {
        self.count();
        self.inner.tell.address().is_some()
    }

    pub fn set_screen_state(&self, on: bool) {
        self.count();
        self.inner.screen_on.store(on, Ordering::Relaxed);
        if on {
            self.inner.tell.home();
            // Back from watching something a plugin offered, so its resume points have moved.
            if let Some(plugin) = self.inner.opened_plugin.lock().take() {
                self.inner.plugins.refresh_soon(&plugin);
            }
            self.inner.plugins.refresh_asking();
            plugins::home_back(&self.inner);
            self.inner.plugins.wake_schedule();
            self.enqueue(worker::Job::Tick);
        }
    }

    /// The TV has a network to use again. Plugins whose last refresh reached no server are tried
    /// now, not when their wait is up.
    pub fn network_back(&self) {
        self.count();
        plugins::network_back(&self.inner);
    }

    pub fn set_utc_offset_minutes(&self, minutes: i32) {
        self.count();
        self.inner.utc_offset_minutes.store(minutes, Ordering::Relaxed);
        self.enqueue(worker::Job::UtcOffset(minutes));
    }

    /// When the TV's clock next changes for daylight saving, in epoch milliseconds, and how far
    /// it is from UTC from then on. A time of zero or less says it never changes.
    pub fn set_next_utc_offset(&self, at_ms: i64, minutes: i32) {
        self.count();
        *self.inner.next_utc_offset.lock() = (at_ms > 0).then_some((at_ms, minutes));
    }

    /// Whether the TV shows a 24-hour clock; times the core and the plugins write follow it.
    /// When the person changes it, every plugin that is on is refreshed so its times do too.
    pub fn set_clock_24h(&self, on: bool) {
        self.count();
        let known = self.inner.clock_known.swap(true, Ordering::Relaxed);
        let (changed, plugins_on): (bool, Vec<String>) = {
            let mut state = self.inner.state.lock();
            (std::mem::replace(&mut state.clock_24h, on) != on, state.plugins.iter().filter(|p| p.enabled).map(|p| p.id.clone()).collect())
        };
        if changed {
            self.enqueue(worker::Job::Rebuild);
        }
        if changed && known {
            for id in &plugins_on {
                self.inner.plugins.refresh_soon(id);
            }
            self.inner.plugins.wake_schedule();
        }
    }

    /// The language the TV shows Lounge in, as a tag such as `de` or `pt-BR`. What the core
    /// writes follows it, and every plugin that is on is refreshed so what it brings does too.
    /// Returns the language now in use, which is English when Lounge has no such translation.
    pub fn set_locale(&self, tag: String) -> String {
        self.count();
        let before = lounge_words::language();
        let now = lounge_words::speak(&tag, &[CATALOGS]);
        let on: Vec<String> = {
            let mut state = self.inner.state.lock();
            if now == before && state.store.meta(LANGUAGE_META).ok().flatten().is_some_and(|stored| stored == now) {
                return now;
            }
            if let Err(e) = state.store.set_meta(LANGUAGE_META, &now) {
                tracing::warn!("the language was not stored: {e}");
            }
            let rows = state.store.plugins().unwrap_or_default();
            state.plugins = plugins::entries_from_rows(&rows);
            state.plugins.iter().filter(|p| p.enabled).map(|p| p.id.clone()).collect()
        };
        if now != before {
            // A loaded plugin carries its name as the old language said it.
            self.inner.plugins.forget_loaded();
            for id in &on {
                self.inner.plugins.refresh_soon(id);
            }
            self.inner.plugins.wake_schedule();
            let inputs = self.inner.state.lock().last_inputs.clone();
            if !inputs.is_empty() {
                self.enqueue(worker::Job::IngestInputs(inputs));
            }
        }
        self.enqueue(worker::Job::Rebuild);
        now
    }

    /// The tag of the language the core writes in.
    pub fn language(&self) -> String {
        self.count();
        lounge_words::language()
    }

    // ----- plugins -----

    /// Abstract screensavers from enabled plugins, in install order.
    pub fn screensavers(&self) -> Vec<ShaderScreensaver> {
        self.count();
        let state = self.inner.state.lock();
        state.plugins.iter().filter(|p| p.enabled).flat_map(|p| screensavers::load(&state.store, &p.id)).collect()
    }

    /// Installed plugins, with settings and status, in install order.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        self.count();
        self.inner.plugins_info()
    }

    /// One installed plugin as `plugins` has it, or none under that id. For a page that shows one.
    pub fn plugin(&self, id: String) -> Option<PluginInfo> {
        self.count();
        self.inner.plugin_info(&id)
    }

    /// Verify and install (or update) a `.lgp` bundle. New plugins start disabled.
    pub fn install_plugin(&self, path: String, built_in: bool) -> Result<PluginInfo, CoreError> {
        self.count();
        self.inner.plugin_install(std::path::Path::new(&path), built_in).map_err(|detail| CoreError::Plugin { detail })
    }

    pub fn remove_plugin(&self, id: String) {
        self.count();
        if let Err(e) = self.inner.plugin_remove(&id) {
            tracing::warn!("plugin {id}: {e}");
        }
    }

    pub fn set_plugin_enabled(&self, id: String, enabled: bool) {
        self.count();
        self.inner.plugin_switch(&id, enabled);
    }

    /// Set (or clear with None) one setting; an enabled plugin refreshes with the new value.
    pub fn set_plugin_setting(&self, id: String, key: String, value: Option<String>) -> Result<(), CoreError> {
        self.count();
        // A value the setting cannot take, or the TV could not keep, is left unsaved and said.
        self.inner.plugin_set_setting(&id, &key, value).map_err(|detail| CoreError::Plugin { detail })
    }

    /// The TV controls opened over another app: what plugins say of the things at home is
    /// refreshed where it has grown old. The home is not told anything by it.
    pub fn refresh_switches(&self) {
        self.count();
        plugins::refresh_switches(&self.inner);
    }

    pub fn refresh_plugin(&self, id: String) {
        self.count();
        self.inner.plugins.refresh_now(&id);
    }

    /// Has a plugin that shows a sign-in code ask for another.
    pub fn new_plugin_code(&self, id: String) {
        self.count();
        self.inner.plugins.new_code(&id);
    }

    /// Signs a plugin out: the sign-in it keeps on this TV is forgotten and it refreshes, so its
    /// page offers the sign-in again. An error is a sentence for the screen.
    pub fn sign_out_plugin(&self, id: String) -> Result<(), CoreError> {
        self.count();
        self.inner.plugin_sign_out(&id).map_err(|detail| CoreError::Plugin { detail })
    }

    /// Says a plugin's page is open, so a sign-in it waits on stays watched. Call it every few
    /// seconds while the page shows.
    pub fn watch_plugin(&self, id: String) {
        self.inner.plugins.keep_watching(&id);
    }

    /// Ask the enabled search plugins about `query` for a question: one row per plugin that found
    /// something, without any that is slow to answer. It can take a few seconds, so call it off the
    /// main thread; when the next of these starts, one still waiting returns nothing.
    pub fn search_plugins(&self, query: String) -> Vec<Row> {
        self.count();
        search::all(&self.inner, query.trim())
    }

    /// The search screen's search, with each plugin's row handed over as it comes. Returns once the
    /// last plugin has answered or been given up, or the screen has started a newer search.
    pub fn search_plugins_as_found(&self, query: String, listener: Arc<dyn SearchListener>) {
        self.count();
        search::as_found(&self.inner, query.trim(), |rows| listener.on_found(rows));
    }

    // ----- Kids mode -----

    /// Kids mode as it stands: on or off, whether a code is set, the apps allowed, its time.
    pub fn kids_status(&self) -> KidsStatus {
        self.count();
        let clock = kids::Clock::of(&self.inner);
        let mut state = self.inner.state.lock();
        if kids::expire(&mut state, &clock) {
            drop(state);
            self.enqueue(worker::Job::Rebuild);
            return kids::status(&self.inner.state.lock(), &clock);
        }
        kids::status(&state, &clock)
    }

    /// Chooses the apps children may open, by package. An error says that the choice was not
    /// kept, as a sentence for the screen.
    pub fn set_kids_apps(&self, packages: Vec<String>) -> Result<(), CoreError> {
        self.count();
        kids::keep_apps(&mut self.inner.state.lock(), |_| packages).map_err(|detail| CoreError::Kids { detail })?;
        self.enqueue(worker::Job::Rebuild);
        Ok(())
    }

    /// Adds one app to those children may open, or takes it out, leaving the rest of the list
    /// as the TV holds it then. An error says that the choice was not kept, as a sentence for
    /// the screen.
    pub fn allow_kids_app(&self, package: String, allowed: bool) -> Result<(), CoreError> {
        self.count();
        let changed = |mut apps: Vec<String>| {
            apps.retain(|held| *held != package);
            if allowed {
                apps.push(package);
            }
            apps
        };
        kids::keep_apps(&mut self.inner.state.lock(), changed).map_err(|detail| CoreError::Kids { detail })?;
        self.enqueue(worker::Job::Rebuild);
        Ok(())
    }

    /// Sets the code that leaves Kids mode: four arrow presses, each written U, D, L or R.
    pub fn set_kids_code(&self, code: String) -> Result<(), CoreError> {
        self.count();
        kids::set_code(&mut self.inner.state.lock(), &code).map_err(|detail| CoreError::Kids { detail })
    }

    /// Turns Kids mode on. An error says what it still needs, as a sentence for the screen.
    pub fn start_kids(&self) -> Result<(), CoreError> {
        self.count();
        let clock = kids::Clock::of(&self.inner);
        kids::start(&mut self.inner.state.lock(), &clock).map_err(|detail| CoreError::Kids { detail })?;
        self.enqueue(worker::Job::Rebuild);
        Ok(())
    }

    /// Tries a code entered on the TV to leave Kids mode.
    pub fn leave_kids(&self, code: String) -> KidsLeave {
        self.count();
        let left = kids::leave(&mut self.inner.state.lock(), &code, &kids::Clock::of(&self.inner));
        if left == KidsLeave::Left {
            self.enqueue(worker::Job::Rebuild);
        }
        left
    }

    /// A person did something that shows they are at the TV, such as a key reaching Lounge. Kids
    /// mode's count waits for this, or for the TV waking or its screensaver ending, after a start.
    pub fn someone_watching(&self) {
        self.count();
        if !self.inner.kids_watched.swap(true, Ordering::Relaxed) {
            self.enqueue(worker::Job::KidsWatched);
        }
    }

    /// Tries a code entered on the TV and leaves Kids mode as it is. `Left` says the code was
    /// right, and a wrong one counts towards a wait as when leaving.
    pub fn check_kids_code(&self, code: String) -> KidsLeave {
        self.count();
        kids::check(&mut self.inner.state.lock(), &code, &kids::Clock::of(&self.inner))
    }

    /// Sets how many minutes of Kids mode may be watched each day, or with None no limit.
    pub fn set_kids_daily(&self, minutes: Option<u32>) -> Result<(), CoreError> {
        self.count();
        let clock = kids::Clock::of(&self.inner);
        kids::set_daily(&mut self.inner.state.lock(), minutes, &clock).map_err(|detail| CoreError::Kids { detail })?;
        self.enqueue(worker::Job::Rebuild);
        Ok(())
    }

    /// Sets Kids mode's bedtime, from a time in the evening to one in the morning, or with None
    /// takes it away.
    pub fn set_kids_bedtime(&self, bedtime: Option<KidsBedtime>) -> Result<(), CoreError> {
        self.count();
        let clock = kids::Clock::of(&self.inner);
        kids::set_bedtime(&mut self.inner.state.lock(), bedtime, &clock).map_err(|detail| CoreError::Kids { detail })?;
        self.enqueue(worker::Job::Rebuild);
        Ok(())
    }

    /// Gives Kids mode more minutes, up to four hours at once: added to today's time, or bedtime
    /// put off by as long when it is in the way. Only what a child cannot reach may call this.
    pub fn more_kids_time(&self, minutes: u32) -> Result<(), CoreError> {
        self.count();
        let clock = kids::Clock::of(&self.inner);
        kids::more_time(&mut self.inner.state.lock(), minutes, &clock).map_err(|detail| CoreError::Kids { detail })?;
        self.enqueue(worker::Job::Rebuild);
        Ok(())
    }

    /// Turns Kids mode off without its code. Only what a child cannot reach may call this.
    pub fn end_kids(&self) {
        self.count();
        kids::end(&mut self.inner.state.lock());
        self.enqueue(worker::Job::Rebuild);
    }

    /// Starts the wait after which a forgotten code clears itself and Kids mode ends.
    pub fn forgot_kids_code(&self) -> KidsStatus {
        self.count();
        let clock = kids::Clock::of(&self.inner);
        let mut state = self.inner.state.lock();
        kids::forgot(&mut state, &clock);
        // The worker looks at the reset as it runs, once it knows of it.
        self.enqueue(worker::Job::Tick);
        kids::status(&state, &clock)
    }

    /// Who answers Ask AI, and whether it can now.
    pub fn ask_status(&self) -> AskStatus {
        self.count();
        let state = self.inner.state.lock();
        let plugin = state.store.meta(plugins::ASK_META).ok().flatten().filter(|id| !id.is_empty());
        let answerer = plugins::answerer(&state);
        AskStatus { plugin, ready: answerer.is_some(), alone: answerer.is_some_and(|p| p.manifest.answers_alone) }
    }

    /// Chooses the plugin that answers Ask AI, or with None turns Ask AI off.
    pub fn set_ask_plugin(&self, id: Option<String>) {
        self.count();
        let state = self.inner.state.lock();
        if let Err(e) = state.store.set_meta(plugins::ASK_META, id.as_deref().unwrap_or("")) {
            tracing::warn!("could not keep who answers Ask AI ({e})");
        }
    }

    /// What is known beyond their tiles of the things with these ids, one answer for each id in
    /// order. An id is a tile's, from the home or from a search.
    pub fn facts(&self, ids: Vec<String>) -> Vec<ItemFacts> {
        self.count();
        let state = self.inner.state.lock();
        let found = self.inner.search_links.lock();
        ids.iter()
            .map(|id| match state.graph.get(id) {
                Some(it) => item_facts(it.facts.as_ref(), it.duration_ms),
                None => found.about(id).map(|(facts, duration_ms)| item_facts(facts, duration_ms)).unwrap_or_default(),
            })
            .collect()
    }

    /// Tells the core an answer Ask AI gave, as JSON with the `question` it answers, so that a
    /// phone waiting on that question is handed it. Call it with every answer.
    pub fn ask_answered(&self, answer_json: String) {
        self.count();
        companion::ask_answered(&self.inner, &answer_json);
    }

    /// One turn with the AI model, for Ask AI: a `ChatRequest` as JSON in, a `ChatReply` as JSON
    /// out. It waits on the model, so call it off the main thread. An error is a sentence for
    /// the screen.
    pub fn chat(&self, request_json: String) -> Result<String, CoreError> {
        self.count();
        self.chat_as(request_json, None)
    }

    /// As [Self::chat], and while it runs [Self::chat_said] reads the words written so far
    /// under the name `turn`, a short id the caller makes up for this turn alone.
    pub fn chat_turn(&self, request_json: String, turn: String) -> Result<String, CoreError> {
        self.count();
        self.chat_as(request_json, Some(turn))
    }

    /// The words the model has written so far in the turn of that name, for showing while it
    /// answers. Empty once it has taken them back to do something else, which is when to clear
    /// what is shown. None before it has written any and once the turn is over.
    pub fn chat_said(&self, turn: String) -> Option<String> {
        self.count();
        self.inner.plugins.said_in(&turn)
    }

    /// The plugin's recent log lines, oldest first.
    pub fn plugin_log(&self, id: String) -> Vec<String> {
        self.count();
        self.inner.plugins.logs(&id)
    }

    // ----- companion -----

    /// Start the LAN companion server on `port` (0 picks a free one).
    pub fn start_companion(&self, port: u16) -> Result<CompanionStatus, CoreError> {
        self.count();
        companion::start(&self.inner, port).map_err(|detail| CoreError::Companion { detail })?;
        Ok(self.companion_status())
    }

    pub fn stop_companion(&self) {
        self.count();
        // Taken out first, so the server stops without the lock held.
        let stopped = self.inner.companion.lock().take();
        drop(stopped);
    }

    pub fn companion_status(&self) -> CompanionStatus {
        self.count();
        companion::status(&self.inner)
    }

    /// A fresh pairing code and QR link, valid for five minutes; the code shown before stops working.
    pub fn companion_pairing(&self) -> Result<PairingInfo, CoreError> {
        self.count();
        companion::pairing(&self.inner).map_err(|detail| CoreError::Companion { detail })
    }

    /// Forget every paired phone. An error means they are forgotten only until the next restart.
    pub fn companion_forget_all(&self) -> Result<(), CoreError> {
        self.count();
        match self.inner.companion.lock().as_ref() {
            Some(c) => c.forget_all().map_err(|detail| CoreError::Companion { detail }),
            None => Ok(()),
        }
    }

    pub fn diagnostics(&self) -> Diagnostics {
        self.count();
        let state = self.inner.state.lock();
        Diagnostics {
            items: state.graph.len() as u32,
            revision: state.revision,
            ffi_calls: self.inner.ffi_calls.load(Ordering::Relaxed),
            last_ingest_ms: self.inner.last_ingest_ms.load(Ordering::Relaxed) as i64,
            last_build_micros: self.inner.last_build_micros.load(Ordering::Relaxed),
            db_bytes: state.store.db_bytes(),
            queue_depth: self.inner.queue_depth.load(Ordering::Relaxed) as u32,
        }
    }

    pub fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }
}

impl Core {
    fn count(&self) {
        self.inner.ffi_calls.fetch_add(1, Ordering::Relaxed);
    }

    /// One turn with the AI model, its words so far kept under `turn` when it has a name.
    fn chat_as(&self, request_json: String, turn: Option<String>) -> Result<String, CoreError> {
        self.outside_kids_mode()?;
        let request: lounge_plugin_api::ChatRequest = serde_json::from_str(&request_json).map_err(|e| CoreError::Plugin { detail: format!("bad chat request: {e}") })?;
        let reply = self.inner.plugins.ask_model(request, turn).map_err(|detail| CoreError::Plugin { detail })?;
        serde_json::to_string(&reply).map_err(|e| CoreError::Plugin { detail: e.to_string() })
    }

    fn enqueue(&self, job: worker::Job) {
        self.inner.enqueue_job(job);
    }
}

fn init_logging() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        #[cfg(target_os = "android")]
        {
            use tracing_subscriber::layer::SubscriberExt;
            let subscriber = tracing_subscriber::registry().with(tracing_android::layer("Lounge").ok());
            let _ = tracing::subscriber::set_global_default(subscriber);
            // Android discards stderr, so a panic's message would otherwise be lost.
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                tracing::error!("panic on {}: {info}", std::thread::current().name().unwrap_or("an unnamed thread"));
                default_hook(info);
            }));
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        }
    });
}

const DB_FILE: &str = "lounge.db";

/// What the first frame needs from the store, read together so an unreadable file shows up
/// before anything starts.
struct Opened {
    store: Store,
    layout: Layout,
    persisted: Option<(u64, String)>,
    plugins: Vec<PluginRow>,
    habits: std::collections::HashMap<String, [u32; 24]>,
    /// The language everything stored was last written in.
    language: Option<String>,
    /// Whether something the person chose was lost with a damaged database.
    lost: bool,
}

fn read_store(path: &Path) -> Result<Opened, StoreError> {
    let store = Store::open(path)?;
    // Damage here would read as Kids mode off, or as a plugin with nothing filled in.
    store.check(&["meta", "plugin_settings"])?;
    let layout = store.load_layout()?;
    let persisted = store.load_snapshot()?;
    let plugins = store.plugins()?;
    let habits = store.load_habits()?;
    let language = store.meta(LANGUAGE_META)?;
    Ok(Opened { store, layout, persisted, plugins, habits, language, lost: false })
}

/// Opens the store. A damaged database is replaced by one with everything that still reads, or by
/// an empty one when nothing does.
fn open_store(path: &Path) -> Result<Opened, StoreError> {
    let broken = match read_store(path) {
        Err(e) if e.is_corrupt() => e,
        other => return other,
    };
    tracing::error!("database damaged ({broken}); rebuilding it from what still reads");
    let lost = Store::replace_damaged(path)?;
    read_store(path).map(|opened| Opened { lost, ..opened })
}

/// Moves the database under `data_dir` aside so the next `Core::open` starts empty. The recovery
/// screen offers this when the core will not open.
#[uniffi::export]
pub fn set_storage_aside(data_dir: String) -> Result<String, CoreError> {
    let aside = Store::set_aside(&PathBuf::from(data_dir).join(DB_FILE))?;
    Ok(aside.to_string_lossy().into_owned())
}

/// Runs `f`, or returns `None` if it panicked. The core's long-lived threads run each piece of
/// work through this, so one bad picture or plugin answer cannot end the thread.
pub(crate) fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Some(v),
        Err(_) => {
            tracing::error!("{what} panicked; carrying on without it");
            None
        }
    }
}

/// Android's background thread priority, as a nice value.
const BACKGROUND_NICE: i32 = 10;

/// Sets the calling thread's nice value on Android. A refused change leaves it as it was.
fn set_nice(nice: i32) {
    #[cfg(target_os = "android")]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, nice);
    }
    #[cfg(not(target_os = "android"))]
    let _ = nice;
}

/// Wraps a thread's body so it runs at background priority, as do the threads it starts. It must
/// not call into Kotlin: a Java thread started from there would keep the low priority for good.
pub(crate) fn in_background<T>(body: impl FnOnce() -> T) -> impl FnOnce() -> T {
    move || {
        set_nice(BACKGROUND_NICE);
        body()
    }
}

/// Runs `f` at normal priority on a background thread, for work the person asked for.
pub(crate) fn at_normal_priority<T>(f: impl FnOnce() -> T) -> T {
    struct Lower;
    impl Drop for Lower {
        fn drop(&mut self) {
            set_nice(BACKGROUND_NICE);
        }
    }
    set_nice(0);
    let _lower = Lower;
    f()
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn item_facts(facts: Option<&lounge_graph::Facts>, duration_ms: Option<i64>) -> ItemFacts {
    ItemFacts {
        year: facts.and_then(|f| f.year),
        genres: facts.map(|f| f.genres.clone()).unwrap_or_default(),
        // Under a minute is a clip's length or a wrong number, and says nothing useful.
        minutes: duration_ms.filter(|&ms| ms >= 60_000).map(|ms| ((ms + 30_000) / 60_000) as u32),
        summary: facts.and_then(|f| f.summary.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_database_is_set_aside_and_a_new_one_opens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DB_FILE);
        std::fs::write(&path, vec![0x5a; 8192]).unwrap();
        let opened = open_store(&path).unwrap();
        assert!(opened.persisted.is_none());
        assert!(opened.plugins.is_empty());
        assert!(dir.path().join("lounge.db.broken").exists());
    }

    #[test]
    fn a_full_disk_asks_for_space_rather_than_a_fresh_start() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE t(x); PRAGMA max_page_count = 2;").unwrap();
        let full = db.execute("INSERT INTO t VALUES (?1)", ["x".repeat(100_000)]).unwrap_err();
        assert!(matches!(CoreError::from(StoreError::Db(full)), CoreError::DiskFull));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DB_FILE), vec![0x5a; 8192]).unwrap();
        assert!(matches!(CoreError::from(Store::open(&dir.path().join(DB_FILE)).err().unwrap()), CoreError::Storage { .. }));
    }

    #[test]
    fn a_panic_is_contained() {
        assert_eq!(guarded("a sum", || 2 + 5), Some(7));
        assert_eq!(guarded("a test", || -> i32 { panic!("on purpose") }), None);
    }
}
