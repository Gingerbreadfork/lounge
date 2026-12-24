//! What the server says of the user and of what is in the libraries.

use lounge_plugin_sdk::parse_iso8601;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct AuthResponse {
    #[serde(rename = "AccessToken")]
    pub access_token: String,
    #[serde(rename = "User")]
    pub user: AuthUser,
}

#[derive(Deserialize)]
pub struct AuthUser {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Configuration", default)]
    pub configuration: UserConfiguration,
}

/// The user as the server describes them, for their settings.
#[derive(Deserialize, Default)]
pub struct User {
    #[serde(rename = "Configuration", default)]
    pub configuration: UserConfiguration,
}

#[derive(Deserialize, Default)]
pub struct UserConfiguration {
    #[serde(rename = "LatestItemsExcludes", default)]
    pub latest_excludes: Vec<String>,
}

#[derive(Deserialize, Default)]
pub struct ItemsResponse {
    #[serde(rename = "Items", default)]
    pub items: Vec<MediaItem>,
    /// How many items there are in all, where the server was left to count them.
    #[serde(rename = "TotalRecordCount", default)]
    pub total: Option<i64>,
}

#[derive(Deserialize, Default, Clone)]
pub struct MediaItem {
    #[serde(rename = "Id", default)]
    pub id: String,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Type", default)]
    pub kind: String,
    #[serde(rename = "SeriesName")]
    pub series_name: Option<String>,
    #[serde(rename = "SeriesId")]
    pub series_id: Option<String>,
    #[serde(rename = "ParentIndexNumber")]
    pub season: Option<i64>,
    #[serde(rename = "IndexNumber")]
    pub episode: Option<i64>,
    #[serde(rename = "Overview")]
    pub overview: Option<String>,
    #[serde(rename = "RunTimeTicks")]
    pub runtime_ticks: Option<i64>,
    #[serde(rename = "UserData")]
    pub user_data: Option<UserData>,
    #[serde(rename = "BackdropImageTags", default)]
    pub backdrop_tags: Vec<String>,
    #[serde(rename = "ImageTags", default)]
    pub image_tags: HashMap<String, String>,
    #[serde(rename = "SeriesPrimaryImageTag")]
    pub series_image_tag: Option<String>,
    #[serde(rename = "DateCreated")]
    pub date_created: Option<String>,
    /// When a show or a season last had an episode added.
    #[serde(rename = "DateLastMediaAdded")]
    pub date_last_added: Option<String>,
    #[serde(rename = "ProductionYear")]
    pub year: Option<i64>,
    #[serde(rename = "Genres", default)]
    pub genres: Vec<String>,
}

impl MediaItem {
    /// Whether it is an episode or a season, which belong under their show's name.
    pub fn is_part_of_a_show(&self) -> bool {
        matches!(self.kind.as_str(), "Episode" | "Season")
    }

    /// When it was added, which for a show or a season is when its newest episode was.
    pub fn added_ms(&self) -> Option<i64> {
        self.date_last_added.as_deref().and_then(parse_iso8601).max(self.date_created.as_deref().and_then(parse_iso8601))
    }
}

#[derive(Deserialize, Default, Clone)]
pub struct UserData {
    #[serde(rename = "PlaybackPositionTicks")]
    pub position_ticks: Option<i64>,
    #[serde(rename = "LastPlayedDate")]
    pub last_played: Option<String>,
    #[serde(rename = "Played", default)]
    pub played: bool,
}

/// The next episodes not yet started. Older servers ignore `EnableResumable=false`, and a started
/// episode already has a resume tile.
pub fn not_started(next_up: Vec<MediaItem>) -> Vec<MediaItem> {
    next_up.into_iter().filter(|it| !it.user_data.as_ref().and_then(|u| u.position_ticks).is_some_and(|t| t > 0)).collect()
}

/// When an episode of each series was last finished, from the most recent plays.
pub struct Finished {
    by_series: HashMap<String, i64>,
    /// The oldest of those plays: a series missing from them was last watched before it.
    oldest: Option<i64>,
}

impl Finished {
    pub fn from_plays(played: &[MediaItem]) -> Finished {
        let mut by_series = HashMap::new();
        let mut oldest: Option<i64> = None;
        for it in played {
            let Some(at) = it.user_data.as_ref().and_then(|u| u.last_played.as_deref()).and_then(parse_iso8601) else {
                continue;
            };
            if let Some(series) = &it.series_id {
                by_series.entry(series.clone()).and_modify(|t: &mut i64| *t = (*t).max(at)).or_insert(at);
            }
            oldest = Some(oldest.map_or(at, |o| o.min(at)));
        }
        Finished { by_series, oldest }
    }

    pub fn at(&self, series_id: Option<&str>) -> Option<i64> {
        series_id.and_then(|s| self.by_series.get(s).copied()).or(self.oldest)
    }
}

pub fn first_sentence(s: &str) -> String {
    let end = s.find(". ").map(|i| i + 1).unwrap_or(s.len()).min(160);
    let cut = s.char_indices().take_while(|(i, _)| *i < end).map(|(i, c)| i + c.len_utf8()).last().unwrap_or(0);
    s[..cut].trim().to_string()
}

/// Whether two ids name one item. The server may write an id with or without dashes.
pub fn same_id(a: &str, b: &str) -> bool {
    a.replace('-', "").eq_ignore_ascii_case(&b.replace('-', ""))
}
