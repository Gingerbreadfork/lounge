//! The user's libraries, and a row of the newest in each.

use crate::MediaItem;
use lounge_plugin_sdk::{self as sdk, host};
use serde::{Deserialize, Serialize};

/// The most library rows the plugin makes. Each costs a fetch at every refresh, and more would
/// crowd the home.
pub const MAX_ROWS: usize = 8;
/// Where the libraries last listed are kept, for a refresh that cannot list them.
pub const LIBRARIES_KEY: &str = "libraries";
/// The most libraries kept, and the most characters of each one's name.
pub const KEPT_LIBRARIES: usize = 64;
pub const KEPT_NAME_CHARS: usize = 64;
/// The library the next refresh reads first, when a refresh ran out of fetches before it.
pub const NEXT_LIBRARY_KEY: &str = "next_library";
/// The most characters of a library's name that go into its row's heading, so the heading
/// stays within the TV's 60 in every language.
pub const LIBRARY_NAME_CHARS: usize = 20;

/// One of the user's libraries, as the server lists them and as they are kept.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Library {
    #[serde(rename = "Id", default)]
    pub id: String,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Type", default)]
    pub kind: String,
    /// What it holds, such as `movies` or `tvshows`.
    #[serde(rename = "CollectionType")]
    pub collection_type: Option<String>,
}

impl Library {
    /// Whether it may hold films or shows. A mixed library has no type, as a channel has, so an
    /// untyped one must be a library's folder.
    pub fn holds_films_or_shows(&self) -> bool {
        match self.collection_type.as_deref().map(str::to_ascii_lowercase).as_deref().filter(|kind| !kind.is_empty()) {
            Some("movies" | "tvshows" | "mixed") => true,
            None => self.kind == "CollectionFolder",
            Some(_) => false,
        }
    }
}

#[derive(Deserialize, Default)]
pub struct LibrariesResponse {
    #[serde(rename = "Items", default)]
    pub items: Vec<Library>,
}

/// The libraries last listed, with the server and user they were listed for.
#[derive(Serialize, Deserialize)]
pub struct KeptLibraries {
    pub owner: String,
    pub libraries: Vec<Library>,
}

/// Reads the newest of each library, starting with the one where the last refresh ran out of
/// fetches, so a slow server still gives every library its turn. Reading stops when the fetches
/// run out. What was read comes back in the libraries' own order.
pub fn read_libraries<'a>(libraries: &'a [Library], newest_in: impl Fn(&Library) -> Result<Vec<MediaItem>, String>) -> Vec<(&'a Library, Vec<MediaItem>)> {
    let kept = host::kv_get_string(NEXT_LIBRARY_KEY);
    let start = kept.as_deref().and_then(|id| libraries.iter().position(|l| l.id == id)).unwrap_or(0);
    let mut read: Vec<Option<Vec<MediaItem>>> = vec![None; libraries.len()];
    let mut unread = None;
    for (n, i) in (start..libraries.len()).chain(0..start).enumerate() {
        match newest_in(&libraries[i]) {
            Ok(newest) => read[i] = Some(newest),
            Err(e) if e == host::BUDGET_SPENT => {
                sdk::info!("the refresh's fetches ran out with {} of {} libraries unread; the next refresh reads them first", libraries.len() - n, libraries.len());
                unread = Some(&libraries[i].id);
                break;
            }
            // A library that cannot be read loses its row for this refresh, and the rest go on.
            Err(_) => sdk::warn!("no row for library {}: its newest could not be read", libraries[i].id),
        }
    }
    match unread {
        Some(id) => host::kv_set(NEXT_LIBRARY_KEY, id.as_bytes()),
        None if kept.is_some() => host::kv_delete(NEXT_LIBRARY_KEY),
        None => {}
    }
    libraries.iter().zip(read).filter_map(|(library, newest)| Some((library, newest?))).collect()
}

/// A library's name as its row's heading gives it, cut short to fit.
pub fn row_name(name: &str) -> String {
    let name = name.trim();
    if name.chars().count() > LIBRARY_NAME_CHARS {
        format!("{}…", name.chars().take(LIBRARY_NAME_CHARS - 1).collect::<String>().trim_end())
    } else {
        name.to_string()
    }
}
