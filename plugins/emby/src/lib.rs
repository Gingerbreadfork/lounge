//! Emby plugin: signs in with the user's credentials, publishes resume points and the next
//! episode of each show into Continue watching, the newest library additions and the user's
//! favourites into rows of their own, and searches the library. Items open in the Emby for Android TV app. Emby and Jellyfin share one API, so this
//! is the Jellyfin plugin with Emby's names, app and paths.

use lounge_plugin_sdk::{self as sdk, host, parse_iso8601, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowStyle, RowSpec, SettingKind, SettingSpec, Told};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub struct Emby;

const APP_PACKAGE: &str = "tv.emby.embyatv";
/// The client header. It names this TV by an id of its own, since the server signs out an older
/// session of the same user and id.
fn auth_header(device_id: &str) -> String {
    format!("MediaBrowser Client=\"Lounge\", Device=\"Android TV\", DeviceId=\"{device_id}\", Version=\"{}\"", env!("CARGO_PKG_VERSION"))
}

/// This TV's device id, made the first time from the TV's chance and kept as it is, since the
/// sign-in was made with it. A Lounge with no chance to give gets one from the clock.
fn device_id() -> String {
    host::kv_get_string("device_id").unwrap_or_else(|| {
        let id = match host::random() {
            Some(bytes) => format!("lounge-{}", bytes[..16].iter().map(|b| format!("{b:02x}")).collect::<String>()),
            None => format!("lounge-{:x}", host::now_ms()),
        };
        host::kv_set("device_id", id.as_bytes());
        id
    })
}

impl sdk::Plugin for Emby {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.emby".into(),
            name: "Emby".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, recently added and favourites from your Emby server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "recent".into(), title: t!("Recently added on Emby"), style: RowStyle::Poster },
                RowSpec { id: "favourites".into(), title: t!("Favourites on Emby"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:8096")), default: None, ..Default::default() },
                SettingSpec { key: "username".into(), label: t!("Username"), kind: SettingKind::Text, required: true, help: None, default: None, ..Default::default() },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: false, help: None, default: None, ..Default::default() },
            ],
            homepage: Some("https://emby.media".into()),
            self_signed_servers: false,
            for_apps: vec![APP_PACKAGE.into()],
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            told: true,
            ..Default::default()
        }
    }

    /// Marks played at the server what the person marked as watched among the things to continue.
    fn told(told: &[Told]) -> Result<(), String> {
        let mut marked: Vec<&str> = told
            .iter()
            .filter(|done| done.what == Deed::Watched)
            .filter_map(|done| done.item.strip_prefix("resume:").or_else(|| done.item.strip_prefix("next:")))
            .filter(|id| !id.is_empty())
            .collect();
        marked.sort_unstable();
        marked.dedup();
        if marked.is_empty() {
            return Ok(());
        }
        let session = Session::kept()?;
        let mut failed = Vec::new();
        for id in &marked {
            let path = format!("/Users/{}/PlayedItems/{}", session.user_id, url_encode(id));
            let request = HttpRequest { method: "POST".into(), ..session.request(&path) };
            match host::fetch(&request) {
                Ok(answer) if answer.ok() => {}
                Ok(answer) => failed.push(format!("HTTP {} for {id}", answer.status)),
                Err(e) => failed.push(format!("{id} not sent: {e}")),
            }
        }
        sdk::info!("marked {} of {} as played at {}", marked.len() - failed.len(), marked.len(), sdk::redact_url(&session.server));
        if failed.is_empty() { Ok(()) } else { Err(format!("Emby did not mark everything as played: {}", failed.join("; "))) }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let session = Session::connect()?;
        let mut items = Vec::new();
        let resume: ItemsResponse = session.get_json(&format!(
            "/Users/{}/Items/Resume?Limit=24&Recursive=true&MediaTypes=Video&Fields=Overview,Genres,ParentId,SeriesInfo,RunTimeTicks&EnableImageTypes=Primary,Backdrop,Thumb",
            session.user_id
        ))?;
        for it in resume.items {
            items.push(session.resume_item(&it));
        }
        let next_up: ItemsResponse = session.get_json(&format!(
            "/Shows/NextUp?UserId={}&Limit=24&EnableResumable=false&EnableImageTypes=Primary,Backdrop,Thumb",
            session.user_id
        ))?;
        let next_up = not_started(next_up.items);
        if !next_up.is_empty() {
            let played: ItemsResponse = session.get_json(&format!(
                "/Users/{}/Items?Recursive=true&IncludeItemTypes=Episode&IsPlayed=true&SortBy=DatePlayed&SortOrder=Descending&Limit=200&EnableImages=false",
                session.user_id
            ))?;
            let finished = Finished::from_plays(&played.items);
            for it in next_up {
                items.push(session.next_up_item(&it, &finished));
            }
        }
        // Everything the refresh cannot do without comes before the rows of each library, which
        // may use up the refresh's fetches.
        let favourites: ItemsResponse = session.get_json(&format!(
            "/Users/{}/Items?Recursive=true&IsFavorite=true&IncludeItemTypes=Movie,Series&SortBy=SortName&Limit=60&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop",
            session.user_id
        ))?;
        let latest_path = format!(
            "/Users/{}/Items/Latest?Limit=20&IncludeItemTypes=Movie,Series&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop",
            session.user_id
        );
        let libraries = session.libraries();
        if libraries.len() < 2 {
            for it in session.get_json::<Vec<MediaItem>>(&latest_path)? {
                let mut item = session.latest_item(&it);
                item.is_new = sdk::new_this_week(item.added_ms, ctx.now_ms);
                items.push(item);
            }
        } else {
            if libraries.len() > MAX_ROWS {
                sdk::info!("{} libraries of films and shows; rows are made for the first {MAX_ROWS}", libraries.len());
            }
            let libraries = &libraries[..libraries.len().min(MAX_ROWS)];
            for (library, newest) in read_libraries(libraries, |library| session.get_json(&format!("{latest_path}&ParentId={}", url_encode(&library.id)))) {
                let row = format!("library:{}", library.id);
                items.push(Item::new_row(&row, library_title(&library.name)).styled(RowStyle::Poster));
                for it in newest {
                    let mut item = session.latest_item(&it);
                    item.is_new = sdk::new_this_week(item.added_ms, ctx.now_ms);
                    item.row = Some(row.clone());
                    items.push(item);
                }
            }
        }
        let count = favourites.items.len() as i32;
        for (i, it) in favourites.items.iter().enumerate() {
            items.push(session.favourite_item(it, count - i as i32));
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{} items from {}", items.len(), sdk::redact_url(&session.server));
        Ok(items)
    }

    /// A search uses the sign-in a refresh left and never makes, renews or forgets one. Without a
    /// good one it finds nothing, and the next refresh signs in again.
    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let Ok(session) = Session::kept() else { return Ok(Vec::new()) };
        let path = format!(
            "/Users/{}/Items?searchTerm={}&Recursive=true&IncludeItemTypes=Movie,Series,Episode&Limit={}&Fields=Overview,Genres,SeriesInfo",
            session.user_id,
            url_encode(query),
            limit.clamp(1, 50)
        );
        let answer = sdk::fetch_from("Emby", &session.server, &session.request(&path))?;
        if answer.status == 401 {
            sdk::warn!("the kept sign-in was refused at search; the next refresh signs in again");
            return Ok(Vec::new());
        }
        let found: ItemsResponse = session.read_json(&path, answer)?;
        Ok(found.items.iter().map(|it| session.latest_item(it)).collect())
    }
}

sdk::export_plugin!(Emby);

struct Session {
    server: String,
    token: String,
    user_id: String,
    device_id: String,
    /// The ids of the libraries the user leaves out of what is newest.
    latest_excludes: Vec<String>,
}

#[derive(Deserialize)]
struct AuthResponse {
    #[serde(rename = "AccessToken")]
    access_token: String,
    #[serde(rename = "User")]
    user: AuthUser,
}

#[derive(Deserialize)]
struct AuthUser {
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "Configuration", default)]
    configuration: UserConfiguration,
}

/// The user as the server describes them, for their settings.
#[derive(Deserialize, Default)]
struct User {
    #[serde(rename = "Configuration", default)]
    configuration: UserConfiguration,
}

#[derive(Deserialize, Default)]
struct UserConfiguration {
    #[serde(rename = "LatestItemsExcludes", default)]
    latest_excludes: Vec<String>,
}

/// The most library rows the plugin makes. Each costs a fetch at every refresh, and more would
/// crowd the home.
const MAX_ROWS: usize = 8;
/// Where the libraries last listed are kept, for a refresh that cannot list them.
const LIBRARIES_KEY: &str = "libraries";
/// The most libraries kept, and the most characters of each one's name.
const KEPT_LIBRARIES: usize = 64;
const KEPT_NAME_CHARS: usize = 64;
/// The library the next refresh reads first, when a refresh ran out of fetches before it.
const NEXT_LIBRARY_KEY: &str = "next_library";
/// The most characters of a library's name that go into its row's heading, so the heading
/// stays within the TV's 60 in every language.
const LIBRARY_NAME_CHARS: usize = 20;

/// One of the user's libraries, as the server lists them and as they are kept.
#[derive(Serialize, Deserialize, Default, Clone)]
struct Library {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Type", default)]
    kind: String,
    #[serde(rename = "CollectionType")]
    collection_type: Option<String>,
}

impl Library {
    /// Whether it may hold films or shows. A mixed library has no type, as a channel has, so an
    /// untyped one must be a library's folder.
    fn holds_films_or_shows(&self) -> bool {
        match self.collection_type.as_deref().map(str::to_ascii_lowercase).as_deref().filter(|kind| !kind.is_empty()) {
            Some("movies" | "tvshows" | "mixed") => true,
            None => self.kind == "CollectionFolder",
            Some(_) => false,
        }
    }
}

#[derive(Deserialize, Default)]
struct LibrariesResponse {
    #[serde(rename = "Items", default)]
    items: Vec<Library>,
}

/// The libraries last listed, with the server and user they were listed for.
#[derive(Serialize, Deserialize)]
struct KeptLibraries {
    owner: String,
    libraries: Vec<Library>,
}

/// Reads the newest of each library, starting with the one where the last refresh ran out of
/// fetches, so a slow server still gives every library its turn. Reading stops when the fetches
/// run out. What was read comes back in the libraries' own order.
fn read_libraries<'a>(libraries: &'a [Library], newest_in: impl Fn(&Library) -> Result<Vec<MediaItem>, String>) -> Vec<(&'a Library, Vec<MediaItem>)> {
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

/// A library row's heading, with the library's name cut short to fit.
fn library_title(name: &str) -> String {
    let name = name.trim();
    let name = if name.chars().count() > LIBRARY_NAME_CHARS {
        format!("{}…", name.chars().take(LIBRARY_NAME_CHARS - 1).collect::<String>().trim_end())
    } else {
        name.to_string()
    };
    // Translators: a row's title on the TV's home. {library} is the name of a library on the Emby server, such as Movies.
    t!("Recently added in {library} on Emby", library = name)
}

#[derive(Deserialize, Default)]
struct ItemsResponse {
    #[serde(rename = "Items", default)]
    items: Vec<MediaItem>,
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
    #[serde(rename = "DateCreated")]
    pub date_created: Option<String>,
    #[serde(rename = "ProductionYear")]
    pub year: Option<i64>,
    #[serde(rename = "Genres", default)]
    pub genres: Vec<String>,
}

impl MediaItem {
    /// Adds what the server knows of it that no tile draws.
    fn told(&self, mut item: Item) -> Item {
        // An episode's year is its own, not its show's, so it is left out.
        item.year = self.year.filter(|_| self.kind != "Episode").and_then(|y| i32::try_from(y).ok());
        item.genres = self.genres.iter().take(sdk::FACT_GENRES).cloned().collect();
        item.summary = self.overview.as_deref().map(str::trim).filter(|o| !o.is_empty()).map(|o| o.chars().take(sdk::FACT_SUMMARY).collect());
        item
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

impl Session {
    /// Reuse the cached token; sign in again when there is none or the server rejects it.
    fn connect() -> Result<Session, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let server = host::server_setting("server", &t!("server address"))?;
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let username = host::required_setting("username", &t!("username"))?;
        let device_id = device_id();
        // The saved session belongs to one server and user; another of either signs in afresh.
        let owner = format!("{server}\n{username}");
        if host::kv_get_string("session_for").as_deref() == Some(owner.as_str())
            && let (Some(token), Some(user_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"))
        {
            let mut s = Session { server: server.clone(), token, user_id, device_id: device_id.clone(), latest_excludes: Vec::new() };
            let probe = sdk::fetch_from("Emby", &server, &s.request(&format!("/Users/{}", s.user_id)))?;
            match probe.status {
                _ if probe.ok() => {
                    s.latest_excludes = serde_json::from_str::<User>(&probe.body).unwrap_or_default().configuration.latest_excludes;
                    return Ok(s);
                }
                // The server no longer takes the token, or no longer has the user. Anything else
                // is the server having a bad moment, which is no reason to sign in again.
                401 | 403 | 404 => {
                    host::kv_delete("token");
                    host::kv_delete("user_id");
                }
                status => return Err(sdk::answered_error("Emby", &server, status)),
            }
        }
        let password = host::secret("password").unwrap_or_default();
        let body = serde_json::json!({ "Username": username, "Pw": password }).to_string();
        let req = HttpRequest {
            method: "POST".into(),
            url: format!("{server}/emby/Users/AuthenticateByName"),
            headers: [
                ("Content-Type".to_string(), "application/json".to_string()),
                ("X-Emby-Authorization".to_string(), auth_header(&device_id)),
            ]
            .into_iter()
            .collect(),
            body: Some(body),
            timeout_ms: 0,
            ..Default::default()
        };
        let response = sdk::fetch_from("Emby", &server, &req)?;
        match response.status {
            401 => return Err(t!("Emby rejected the username or password. Check them in the plugin's settings.")),
            404 => return Err(sdk::wrong_server("Emby", &server)),
            _ if !response.ok() => return Err(sdk::answered_error("Emby", &server, response.status)),
            _ => {}
        }
        let auth: AuthResponse = serde_json::from_str(&response.body).map_err(|e| {
            sdk::warn!("unexpected sign-in response: {e}");
            sdk::wrong_server("Emby", &server)
        })?;
        host::kv_set("token", auth.access_token.as_bytes());
        host::kv_set("user_id", auth.user.id.as_bytes());
        host::kv_set("session_for", owner.as_bytes());
        Ok(Session { server, token: auth.access_token, user_id: auth.user.id, device_id, latest_excludes: auth.user.configuration.latest_excludes })
    }

    /// The session a refresh left in the store, read and never changed, for a call that may run
    /// alongside a refresh.
    fn kept() -> Result<Session, String> {
        let server = host::setting("server").map(|s| sdk::server_address(&s)).ok_or("the server address is not set")?;
        let username = host::setting("username").ok_or("the username is not set")?;
        let none = "there is no sign-in in use; the next refresh makes one";
        if host::kv_get_string("session_for") != Some(format!("{server}\n{username}")) {
            return Err(none.into());
        }
        let (Some(token), Some(user_id), Some(device_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"), host::kv_get_string("device_id")) else {
            return Err(none.into());
        };
        Ok(Session { server, token, user_id, device_id, latest_excludes: Vec::new() })
    }

    fn request(&self, path: &str) -> HttpRequest {
        HttpRequest::get(format!("{}/emby{}", self.server, path))
            .header("X-Emby-Authorization", &format!("{}, Token=\"{}\"", auth_header(&self.device_id), self.token))
            .header("Accept", "application/json")
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_from("Emby", &self.server, &self.request(path))?;
        self.read_json(path, r)
    }

    /// The server's answer to `path`, read as JSON.
    fn read_json<T: serde::de::DeserializeOwned>(&self, path: &str, r: sdk::HttpResponse) -> Result<T, String> {
        if !r.ok() {
            sdk::warn!("HTTP {} for {path}", r.status);
            return Err(sdk::answered_error("Emby", &self.server, r.status));
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected response for {path}: {e}");
            sdk::unreadable("Emby", &self.server)
        })
    }

    /// The user's libraries that may hold films and shows, in the server's order, without those
    /// the user leaves out of what is newest and any whose id is too long for a row's. When the
    /// server will not list them, the list last read for this server and user stands in, and
    /// without one the newest share one row.
    fn libraries(&self) -> Vec<Library> {
        let owner = format!("{}\n{}", self.server, self.user_id);
        let listed = match self.get_json::<LibrariesResponse>(&format!("/Users/{}/Views?IncludeExternalContent=false", self.user_id)) {
            Ok(found) => {
                let listed: Vec<Library> = found
                    .items
                    .into_iter()
                    .filter(|l| l.holds_films_or_shows() && !l.id.is_empty() && l.id.len() <= 56)
                    .take(KEPT_LIBRARIES)
                    .map(|l| Library { name: l.name.trim().chars().take(KEPT_NAME_CHARS).collect(), ..l })
                    .collect();
                let kept = KeptLibraries { owner, libraries: listed };
                let bytes = serde_json::to_vec(&kept).unwrap_or_default();
                if host::kv_get(LIBRARIES_KEY).as_deref() != Some(bytes.as_slice()) {
                    host::kv_set(LIBRARIES_KEY, &bytes);
                }
                kept.libraries
            }
            Err(_) => match host::kv_get(LIBRARIES_KEY).and_then(|v| serde_json::from_slice::<KeptLibraries>(&v).ok()).filter(|kept| kept.owner == owner) {
                Some(kept) => {
                    sdk::info!("the libraries could not be listed; the {} listed before stand in", kept.libraries.len());
                    kept.libraries
                }
                None => Vec::new(),
            },
        };
        listed.into_iter().filter(|l| !self.latest_excludes.iter().any(|left_out| same_id(left_out, &l.id))).collect()
    }

    /// Pictures are asked for as JPEG: a poster kept as PNG is many times the bytes and far slower
    /// to decode.
    fn image(&self, item_id: &str, kind: &str, size: &str) -> String {
        format!("{}/emby/Items/{item_id}/Images/{kind}?{size}&quality=90&format=jpg", self.server)
    }

    /// The item's poster: an episode's is its show's, and anything else's only where the server
    /// says it has one. Emby's reference gives no way to ask for the tag of an episode's show, so
    /// that one is not checked.
    fn poster(&self, it: &MediaItem) -> Option<String> {
        match it.series_id.as_deref().filter(|_| it.kind == "Episode") {
            Some(series) => Some(self.image(series, "Primary", "maxHeight=600")),
            None => it.image_tags.contains_key("Primary").then(|| self.image(&it.id, "Primary", "maxHeight=600")),
        }
    }

    /// The token as the TV sends it with an item's pictures, which are all on this server. It
    /// stays out of the addresses, so a new token does not download every picture again.
    fn picture_headers(&self, poster: &Option<String>, thumbnail: &Option<String>) -> std::collections::BTreeMap<String, String> {
        if poster.is_none() && thumbnail.is_none() {
            return Default::default();
        }
        [("X-Emby-Token".to_string(), self.token.clone())].into()
    }

    /// Opens the Emby app at its home, since the app has no link to an item.
    fn open(&self, item: &MediaItem) -> Action {
        Action { launch: Some(APP_PACKAGE.into()), title: Some(item.name.clone()), ..Default::default() }
    }

    fn resume_item(&self, it: &MediaItem) -> Item {
        let is_episode = it.kind == "Episode";
        let title = if is_episode { it.series_name.clone().unwrap_or_else(|| it.name.clone()) } else { it.name.clone() };
        let subtitle = if is_episode { Some(it.name.clone()) } else { it.overview.as_ref().map(|o| first_sentence(o)) };
        let duration_ms = it.runtime_ticks.map(|t| t / 10_000);
        let position_ms = it.user_data.as_ref().and_then(|u| u.position_ticks).map(|t| t / 10_000).filter(|&p| p > 0);
        let progress = match (position_ms, duration_ms) {
            (Some(p), Some(d)) if d > 0 => Some((p as f32 / d as f32).clamp(0.0, 1.0)),
            _ => None,
        };
        let thumbnail = if is_episode {
            it.image_tags.contains_key("Primary").then(|| self.image(&it.id, "Primary", "maxWidth=960"))
        } else {
            (!it.backdrop_tags.is_empty()).then(|| self.image(&it.id, "Backdrop/0", "maxWidth=1280"))
        };
        let poster = self.poster(it);
        it.told(Item {
            id: format!("resume:{}", it.id),
            kind: ItemKind::Resume,
            title,
            subtitle,
            season: it.season.map(|n| n.to_string()),
            episode: it.episode.map(|n| n.to_string()),
            duration_ms,
            position_ms,
            progress,
            last_used_ms: it.user_data.as_ref().and_then(|u| u.last_played.as_deref()).and_then(parse_iso8601),
            picture_headers: self.picture_headers(&poster, &thumbnail),
            poster,
            thumbnail,
            action: self.open(it),
            ..Default::default()
        })
    }

    /// A favourite movie or show; `weight` keeps the row in the server's alphabetical order.
    fn favourite_item(&self, it: &MediaItem, weight: i32) -> Item {
        let mut item = self.latest_item(it);
        item.id = format!("fav:{}", it.id);
        item.row = Some("favourites".into());
        item.weight = weight;
        item
    }

    /// The next episode of a show, dated by the last time an episode of its series was finished.
    fn next_up_item(&self, it: &MediaItem, finished: &Finished) -> Item {
        let mut item = self.resume_item(it);
        item.id = format!("next:{}", it.id);
        item.last_used_ms = finished.at(it.series_id.as_deref());
        item
    }

    fn latest_item(&self, it: &MediaItem) -> Item {
        let is_episode = it.kind == "Episode";
        let poster = self.poster(it);
        let thumbnail = (!it.backdrop_tags.is_empty()).then(|| self.image(&it.id, "Backdrop/0", "maxWidth=1280"));
        it.told(Item {
            id: format!("latest:{}", it.id),
            kind: ItemKind::Program,
            title: if is_episode { it.series_name.clone().unwrap_or_else(|| it.name.clone()) } else { it.name.clone() },
            subtitle: if is_episode { Some(it.name.clone()) } else { it.year.map(|y| y.to_string()) },
            season: it.season.map(|n| n.to_string()),
            episode: it.episode.map(|n| n.to_string()),
            duration_ms: it.runtime_ticks.map(|t| t / 10_000).filter(|&d| d > 0),
            added_ms: it.date_created.as_deref().and_then(parse_iso8601),
            picture_headers: self.picture_headers(&poster, &thumbnail),
            poster,
            thumbnail,
            row: Some("recent".into()),
            action: self.open(it),
            ..Default::default()
        })
    }
}

fn first_sentence(s: &str) -> String {
    let end = s.find(". ").map(|i| i + 1).unwrap_or(s.len()).min(160);
    let cut = s.char_indices().take_while(|(i, _)| *i < end).map(|(i, c)| i + c.len_utf8()).last().unwrap_or(0);
    s[..cut].trim().to_string()
}

/// Whether two ids name one item. The server may write an id with or without dashes.
fn same_id(a: &str, b: &str) -> bool {
    a.replace('-', "").eq_ignore_ascii_case(&b.replace('-', ""))
}

fn url_encode(s: &str) -> String {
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

/// The next episodes not yet started. Older servers ignore `EnableResumable=false`, and a started
/// episode already has a resume tile.
fn not_started(next_up: Vec<MediaItem>) -> Vec<MediaItem> {
    next_up.into_iter().filter(|it| !it.user_data.as_ref().and_then(|u| u.position_ticks).is_some_and(|t| t > 0)).collect()
}

/// When an episode of each series was last finished, from the most recent plays.
struct Finished {
    by_series: HashMap<String, i64>,
    /// The oldest of those plays: a series missing from them was last watched before it.
    oldest: Option<i64>,
}

impl Finished {
    fn from_plays(played: &[MediaItem]) -> Finished {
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

    fn at(&self, series_id: Option<&str>) -> Option<i64> {
        series_id.and_then(|s| self.by_series.get(s).copied()).or(self.oldest)
    }
}

#[cfg(test)]
mod tests;
