//! Jellyfin plugin: signs in with Quick Connect or the user's credentials, publishes resume points and the next
//! episode of each show into Continue watching, the newest library additions and the user's
//! favourites into rows of their own, and searches the library. Items open on their page in the
//! Jellyfin Android TV app, or in another Jellyfin app the TV has or the settings name.

use lounge_plugin_sdk::{self as sdk, host, parse_iso8601, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowStyle, RowSpec, SettingKind, SettingOption, SettingSpec, Told};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub struct Jellyfin;

const APP_PACKAGE: &str = "org.jellyfin.androidtv";

/// The app a title opens in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum App {
    #[default]
    Jellyfin,
    Wholphin,
    Moonfin,
    Fladder,
    Streamyfin,
}

impl App {
    /// Every app, in the order one is taken when the settings leave the choice to Lounge.
    const ALL: [App; 5] = [App::Jellyfin, App::Wholphin, App::Moonfin, App::Fladder, App::Streamyfin];

    /// The app the settings name, or the first one that is on the TV when they leave it to Lounge.
    fn chosen() -> App {
        App::of(host::setting("open_with").as_deref(), host::installed_apps().as_deref())
    }

    /// The named app while it is on the TV or the TV does not say what it has, else the first
    /// of them that is there. With none there it is the named one, or Jellyfin's own.
    fn of(setting: Option<&str>, installed: Option<&[String]>) -> App {
        let named = setting.map(str::trim).and_then(|key| App::ALL.into_iter().find(|app| app.name().eq_ignore_ascii_case(key)));
        let Some(installed) = installed else { return named.unwrap_or_default() };
        let here = |app: &App| installed.iter().any(|a| a == app.package());
        named.filter(here).or_else(|| App::ALL.into_iter().find(here)).or(named).unwrap_or_default()
    }

    /// The app's name, which is also what the setting keeps in lower case.
    fn name(self) -> &'static str {
        match self {
            App::Jellyfin => "Jellyfin",
            App::Wholphin => "Wholphin",
            App::Moonfin => "Moonfin",
            App::Fladder => "Fladder",
            App::Streamyfin => "Streamyfin",
        }
    }

    fn package(self) -> &'static str {
        match self {
            App::Jellyfin => APP_PACKAGE,
            App::Wholphin => "com.github.damontecres.wholphin",
            App::Moonfin => "org.moonfin.androidtv",
            App::Fladder => "nl.jknaapen.fladder",
            App::Streamyfin => "com.fredrikburmester.streamyfin",
        }
    }
}
const QUICK_KEY: &str = "quick";
/// The most library rows the plugin makes. Each costs a fetch at every refresh, and more would
/// crowd the home.
const MAX_ROWS: usize = 8;
/// Where the libraries last listed are kept, for a refresh that cannot list them.
const LIBRARIES_KEY: &str = "libraries";
/// Where the server's genre names are kept, with when they were read and for whom.
const GENRES_KEY: &str = "genres";
const GENRES_KEPT_MS: i64 = 24 * 60 * 60 * 1000;
const KEPT_GENRES: usize = 200;
/// How long the list of genres and a search by kind may each take, and how long a search by
/// name may have taken for them still to be asked. Together they stay inside a search's time.
const GENRES_WAIT_MS: u32 = 3_000;
const KIND_WAIT_MS: u32 = 4_000;
const NAMES_SLOW_MS: i64 = 4_000;
/// The most libraries kept, and the most characters of each one's name.
const KEPT_LIBRARIES: usize = 64;
const KEPT_NAME_CHARS: usize = 64;
/// The library the next refresh reads first, when a refresh ran out of fetches before it.
const NEXT_LIBRARY_KEY: &str = "next_library";
/// The most characters of a library's name that go into its row's heading, so the heading
/// stays within the TV's 60 in every language.
const LIBRARY_NAME_CHARS: usize = 20;
/// The client header, sent as `Authorization`, which every Jellyfin reads; newer servers ignore
/// `X-Emby-Authorization` and `api_key` unless legacy authorization is switched on. It names this
/// TV by an id of its own, since the server signs out an older session of the same user and id.
fn auth_header(device_id: &str) -> String {
    format!("MediaBrowser Client=\"Lounge\", Device=\"Android TV\", DeviceId=\"{device_id}\", Version=\"{}\"", env!("CARGO_PKG_VERSION"))
}

fn quick_off() -> String {
    // Translators: Quick Connect, Dashboard and General are names in Jellyfin's own pages.
    t!("Quick Connect is turned off on this Jellyfin server. Turn it on in the Dashboard under General, or enter a username and password in the plugin's settings.")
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

impl sdk::Plugin for Jellyfin {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.jellyfin".into(),
            name: "Jellyfin".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, recently added and favourites from your Jellyfin server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "recent".into(), title: t!("Recently added on Jellyfin"), style: RowStyle::Poster },
                RowSpec { id: "favourites".into(), title: t!("Favourites on Jellyfin"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:8096")), default: None, ..Default::default() },
                SettingSpec {
                    key: "username".into(),
                    label: t!("Username"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("Leave empty to sign in with Quick Connect: this page shows a code to enter in Jellyfin on a phone or computer that is already signed in.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: false, help: None, default: None, ..Default::default() },
                SettingSpec {
                    key: "open_with".into(),
                    label: t!("Open with"),
                    kind: SettingKind::Choice,
                    // Translators: at most 32 characters. The other options are apps' names.
                    options: std::iter::once(SettingOption::new("auto", t!("The app on this TV")))
                        .chain(App::ALL.into_iter().map(|app| SettingOption::new(app.name().to_ascii_lowercase(), app.name())))
                        .collect(),
                    default: Some("auto".into()),
                    // Translators: Wholphin is an app, and "Sign in automatically" is a setting in it; use the name the app itself shows in your language.
                    help: Some(t!("The app titles open in. It must be signed in to this server. Wholphin needs \"Sign in automatically\" on and a profile without a PIN.")),
                    ..Default::default()
                },
            ],
            homepage: Some("https://jellyfin.org".into()),
            self_signed_servers: false,
            for_apps: App::ALL.into_iter().map(|app| app.package().into()).collect(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            told: true,
            ..Default::default()
        }
    }

    /// A mark on a thing to continue is passed on as played, so the server moves on to what follows.
    fn told(told: &[Told]) -> Result<(), String> {
        let marked: Vec<&str> = told
            .iter()
            .filter(|done| done.what == Deed::Watched)
            .filter_map(|done| done.item.strip_prefix("resume:").or_else(|| done.item.strip_prefix("next:")))
            .collect();
        if marked.is_empty() {
            return Ok(());
        }
        let session = Session::kept()?;
        let failed: Vec<String> = marked.iter().filter_map(|id| session.mark_played(id).err()).collect();
        sdk::info!("marked {} of {} as played on {}", marked.len() - failed.len(), marked.len(), sdk::redact_url(&session.server));
        if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        // Translators: "Refresh now" is the button on the plugin's page on the TV.
        let Some(session) = Session::connect(true)? else { return Err(t!("Jellyfin isn't signed in yet. Press Refresh now to sign in.")) };
        let mut items = Vec::new();
        let resume: ItemsResponse = session.get_json(&format!(
            "/Users/{}/Items/Resume?Limit=24&Recursive=true&MediaTypes=Video&Fields=Overview,Genres,ParentId,SeriesInfo,RunTimeTicks&EnableImageTypes=Primary,Backdrop,Thumb",
            session.user_id
        ))?;
        let next_up: ItemsResponse = session.get_json(&format!(
            "/Shows/NextUp?UserId={}&Limit=24&EnableResumable=false&EnableImageTypes=Primary,Backdrop,Thumb",
            session.user_id
        ))?;
        let next_up = not_started(next_up.items);
        let shows = session.show_years(resume.items.iter().chain(&next_up));
        for it in &resume.items {
            items.push(shows.give(it, session.resume_item(it)));
        }
        if !next_up.is_empty() {
            let played: ItemsResponse = session.get_json(&format!(
                "/Users/{}/Items?Recursive=true&IncludeItemTypes=Episode&IsPlayed=true&SortBy=DatePlayed&SortOrder=Descending&Limit=200&EnableImages=false",
                session.user_id
            ))?;
            let finished = Finished::from_plays(&played.items);
            for it in &next_up {
                items.push(shows.give(it, session.next_up_item(it, &finished)));
            }
        }
        // Everything the refresh cannot do without comes before the rows of each library, which
        // may use up the refresh's fetches.
        let favourites: ItemsResponse = session.get_json(&format!(
            "/Users/{}/Items?Recursive=true&IsFavorite=true&IncludeItemTypes=Movie,Series&SortBy=SortName&Limit=60&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop",
            session.user_id
        ))?;
        let latest = |of: &str| {
            session.get_json::<Vec<MediaItem>>(&format!("/Users/{}/Items/Latest?{of}Limit=20&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop", session.user_id))
        };
        let mut libraries = session.libraries();
        if libraries.len() > MAX_ROWS {
            sdk::info!("{} libraries of films and shows; rows for the first {MAX_ROWS}", libraries.len());
            libraries.truncate(MAX_ROWS);
        }
        if libraries.len() > 1 {
            // A library is asked as Jellyfin's own home asks it, without naming kinds: some
            // servers answer nothing when a library of shows is asked for series.
            for (library, newest) in read_libraries(&libraries, |library| latest(&format!("ParentId={}&", url_encode(&library.id)))) {
                items.push(Item::new_row(library.id.clone(), library_title(&library.name)).styled(RowStyle::Poster));
                // A mixed library may answer with photos or music too, which have no place in the row.
                for it in newest.into_iter().filter(|it| matches!(it.kind.as_str(), "Movie" | "Series" | "Season" | "Episode")) {
                    let mut item = session.latest_item(&it);
                    item.is_new = sdk::new_this_week(item.added_ms, ctx.now_ms);
                    item.row = Some(library.id.clone());
                    items.push(item);
                }
            }
        } else {
            for it in latest(ALL_LIBRARIES)? {
                let mut item = session.latest_item(&it);
                item.is_new = sdk::new_this_week(item.added_ms, ctx.now_ms);
                items.push(item);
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
        let limit = limit.clamp(1, 50) as usize;
        let started = host::now_ms();
        let path = format!(
            "/Users/{}/Items?searchTerm={}&Recursive=true&IncludeItemTypes=Movie,Series,Episode&Limit={limit}&Fields=Overview,Genres,SeriesInfo",
            session.user_id,
            url_encode(query),
        );
        let answer = sdk::fetch_from("Jellyfin", &session.server, &session.request(&path))?;
        if answer.status == 401 {
            sdk::warn!("the kept sign-in was refused at search; the next refresh signs in again");
            return Ok(Vec::new());
        }
        let mut found: ItemsResponse = session.read_json(&path, answer)?;
        // A genre or a year in the search also brings what the library files under it, best
        // rated first, after what is so named. A slow server is asked no more.
        let room = found.items.len() < limit && host::now_ms() - started < NAMES_SLOW_MS;
        if let Some(kind) = room.then(|| kind_filter(query, || session.genres())).flatten() {
            let path = format!(
                "/Users/{}/Items?{kind}&Recursive=true&IncludeItemTypes=Movie,Series&SortBy=CommunityRating,SortName&SortOrder=Descending&Limit={limit}&Fields=Overview,Genres,SeriesInfo",
                session.user_id,
            );
            let request = HttpRequest { timeout_ms: KIND_WAIT_MS, ..session.request(&path) };
            match sdk::fetch_from("Jellyfin", &session.server, &request).and_then(|answer| session.read_json::<ItemsResponse>(&path, answer)) {
                Ok(of_kind) => {
                    for it in of_kind.items {
                        if found.items.len() < limit && !found.items.iter().any(|named| named.id == it.id) {
                            found.items.push(it);
                        }
                    }
                }
                Err(e) => sdk::warn!("the search by genre and year failed: {e}"),
            }
        }
        Ok(found.items.iter().map(|it| session.latest_item(it)).collect())
    }
}

sdk::export_plugin!(Jellyfin);

/// The filter for what a search names as a kind of thing: its years and decades, and the
/// server's genres that its other words name. `genres` lists the server's genres and is asked
/// only when there are such words.
fn kind_filter(query: &str, genres: impl FnOnce() -> Vec<String>) -> Option<String> {
    let mut years: Vec<u32> = Vec::new();
    let mut other: Vec<&str> = Vec::new();
    for word in query.split_whitespace() {
        match years_named(word) {
            Some(named) => years.extend(named),
            None => other.push(word),
        }
    }
    let mut parts = Vec::new();
    if !other.is_empty() {
        let asked = genre_words(&other.join(" "));
        let named: Vec<String> = genres().iter().filter(|genre| genre_fits(genre, &asked)).map(|genre| url_encode(genre)).collect();
        if !named.is_empty() {
            parts.push(format!("Genres={}", named.join("%7C")));
        }
    }
    if !years.is_empty() {
        parts.push(format!("Years={}", years.iter().map(u32::to_string).collect::<Vec<_>>().join(",")));
    }
    (!parts.is_empty()).then(|| parts.join("&"))
}

/// The years a word names: itself when it is a year, or the ten of a decade such as "1990s" or
/// "90s". A decade said without its century is the last one of that name.
fn years_named(word: &str) -> Option<std::ops::Range<u32>> {
    let word = word.replace(APOSTROPHES, "");
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if word.len() == 4 && all_digits(&word) {
        return word.parse().ok().filter(|year| (1900..2100).contains(year)).map(|year| year..year + 1);
    }
    let tens = word.strip_suffix(['s', 'S']).and_then(|decade| decade.strip_suffix('0')).filter(|tens| all_digits(tens))?;
    let first = match (tens.len(), tens.parse::<u32>().ok()?) {
        (3, tens) if (190..210).contains(&tens) => tens * 10,
        (1, tens) if tens >= 3 => 1900 + tens * 10,
        (1, tens) => 2000 + tens * 10,
        _ => return None,
    };
    Some(first..first + 10)
}

const APOSTROPHES: [char; 2] = ['\'', '\u{2019}'];

/// The words genres are compared by: lower case, in the singular, with sci-fi as science fiction.
fn genre_words(text: &str) -> Vec<String> {
    let plain = text.to_lowercase().replace(APOSTROPHES, "");
    let mut words: Vec<String> = plain.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(singular).collect();
    let before = words.len();
    words.retain(|word| word != "scifi" && word != "sci" && word != "fi");
    if words.len() != before {
        words.extend(["science".to_string(), "fiction".to_string()]);
    }
    words
}

/// A word without its plural ending, so "comedies" is "comedy" and "westerns" is "western".
fn singular(word: &str) -> String {
    let letters = word.chars().count();
    match word.strip_suffix("ies") {
        Some(stem) if letters > 4 => format!("{stem}y"),
        _ if letters > 4 && word.ends_with('s') && !word.ends_with("ss") => word[..word.len() - 1].to_string(),
        _ => word.to_string(),
    }
}

/// Whether `genre` is among the words asked for. A genre that joins two, as "Action &
/// Adventure" does, is each of them.
fn genre_fits(genre: &str, asked: &[String]) -> bool {
    let joined = genre.replace(['&', '/', ',', '+'], " and ");
    let words: Vec<&str> = joined.split_whitespace().collect();
    words.split(|word| word.eq_ignore_ascii_case("and")).any(|part| {
        let part = genre_words(&part.join(" "));
        !part.is_empty() && part.iter().all(|word| asked.contains(word))
    })
}

/// The newest of every library at once is asked for as films and episodes, which keeps music and
/// photos out. A show's new episodes come back as the show, and a lone one as itself.
const ALL_LIBRARIES: &str = "IncludeItemTypes=Movie,Episode&";

/// A library row's heading, with the library's name cut short to fit.
fn library_title(name: &str) -> String {
    let name = name.trim();
    let name = if name.chars().count() > LIBRARY_NAME_CHARS {
        format!("{}…", name.chars().take(LIBRARY_NAME_CHARS - 1).collect::<String>().trim_end())
    } else {
        name.to_string()
    };
    // Translators: a row's title on the TV's home. {library} is the name of a library on the Jellyfin server, such as Movies.
    t!("Recently added in {library} on Jellyfin", library = name)
}

struct Session {
    server: String,
    token: String,
    user_id: String,
    device_id: String,
    /// The ids of the libraries the user leaves out of what is newest.
    latest_excludes: Vec<String>,
    /// The app this session's titles open in.
    app: App,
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

#[derive(Deserialize, Default)]
struct ItemsResponse {
    #[serde(rename = "Items", default)]
    items: Vec<MediaItem>,
}

#[derive(Deserialize, Default)]
struct GenresResponse {
    #[serde(rename = "Items", default)]
    items: Vec<Genre>,
}

#[derive(Deserialize, Default)]
struct Genre {
    #[serde(rename = "Name", default)]
    name: String,
}

/// The server's genre names as they are kept between searches.
#[derive(Serialize, Deserialize, Default)]
struct KeptGenres {
    owner: String,
    at_ms: i64,
    names: Vec<String>,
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
    #[serde(rename = "ProductionYear")]
    pub year: Option<i64>,
    #[serde(rename = "Genres", default)]
    pub genres: Vec<String>,
}

/// One of the user's libraries, as the server lists them and as they are kept.
#[derive(Serialize, Deserialize, Default, Clone)]
struct Library {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Type", default)]
    kind: String,
    /// What it holds, such as `movies` or `tvshows`.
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

impl MediaItem {
    /// Whether it is an episode or a season, which belong under their show's name.
    fn is_part_of_a_show(&self) -> bool {
        matches!(self.kind.as_str(), "Episode" | "Season")
    }

    /// Adds what the server knows of it that no tile draws.
    fn told(&self, mut item: Item) -> Item {
        // An episode's or a season's year is its own, not its show's, so it is left out.
        item.year = self.year.filter(|_| !self.is_part_of_a_show()).and_then(|y| i32::try_from(y).ok());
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

/// A Quick Connect request waiting to be approved where the person is signed in.
#[derive(Serialize, Deserialize)]
struct Quick {
    server: String,
    secret: String,
    code: String,
}

/// What the server says of a Quick Connect request.
#[derive(Deserialize, Default)]
pub struct QuickAnswer {
    #[serde(rename = "Secret", default)]
    pub secret: String,
    #[serde(rename = "Code", default)]
    pub code: String,
    #[serde(rename = "Authenticated", default)]
    pub authenticated: bool,
}

fn quick_request(method: &str, url: String, device_id: &str, body: Option<String>) -> HttpRequest {
    let mut headers: std::collections::BTreeMap<String, String> = [("Authorization".to_string(), auth_header(device_id)), ("Accept".to_string(), "application/json".to_string())].into_iter().collect();
    if body.is_some() {
        headers.insert("Content-Type".to_string(), "application/json".to_string());
    }
    HttpRequest { method: method.into(), url, headers, body, timeout_ms: 0, ..Default::default() }
}

/// The session once the code has been approved, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. A refresh asks about the code once.
fn quick_connect(server: &str, device_id: &str) -> Result<AuthResponse, String> {
    let unreadable = |e: serde_json::Error| {
        sdk::warn!("unexpected Quick Connect answer: {e}");
        sdk::wrong_server("Jellyfin", server)
    };
    let pending: Option<Quick> = host::kv_get(QUICK_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|q: &Quick| q.server == server);
    if let Some(quick) = pending {
        let ask = quick_request("GET", format!("{server}/QuickConnect/Connect?secret={}", url_encode(&quick.secret)), device_id, None);
        // A server that does not answer, or answers badly for a moment, leaves the code good,
        // so it stays on the screen.
        let Ok(r) = sdk::fetch_from("Jellyfin", server, &ask) else { return Err(instruction(&quick.code)) };
        match r.status {
            200 => {
                let answer: QuickAnswer = serde_json::from_str(&r.body).map_err(unreadable)?;
                if !answer.authenticated {
                    return Err(instruction(&quick.code));
                }
                let take = quick_request("POST", format!("{server}/Users/AuthenticateWithQuickConnect"), device_id, Some(serde_json::json!({ "Secret": quick.secret }).to_string()));
                let r = sdk::fetch_from("Jellyfin", server, &take)?;
                // An approved request is kept until it has been taken, or the server refuses it.
                if r.status >= 500 {
                    return Err(sdk::answered_error("Jellyfin", server, r.status));
                }
                host::kv_delete(QUICK_KEY);
                if !r.ok() {
                    return Err(sdk::answered_error("Jellyfin", server, r.status));
                }
                return serde_json::from_str(&r.body).map_err(unreadable);
            }
            401 => return Err(quick_off()),
            // The code has run out; a new one follows.
            404 => host::kv_delete(QUICK_KEY),
            s if s >= 500 => {
                sdk::warn!("HTTP {s} when asked about the Quick Connect code");
                return Err(instruction(&quick.code));
            }
            s => return Err(sdk::answered_error("Jellyfin", server, s)),
        }
    }
    // Servers before 10.9 start a request with GET.
    let start = |method: &str| sdk::fetch_from("Jellyfin", server, &quick_request(method, format!("{server}/QuickConnect/Initiate"), device_id, None));
    let mut r = start("POST")?;
    if r.status == 405 {
        r = start("GET")?;
    }
    match r.status {
        401 => return Err(quick_off()),
        404 => return Err(sdk::wrong_server("Jellyfin", server)),
        _ if !r.ok() => return Err(sdk::answered_error("Jellyfin", server, r.status)),
        _ => {}
    }
    let answer: QuickAnswer = serde_json::from_str(&r.body).map_err(unreadable)?;
    if answer.secret.is_empty() || answer.code.is_empty() {
        return Err(sdk::wrong_server("Jellyfin", server));
    }
    let quick = Quick { server: server.to_string(), secret: answer.secret, code: answer.code };
    host::kv_set(QUICK_KEY, serde_json::to_string(&quick).unwrap_or_default().as_bytes());
    Err(instruction(&quick.code))
}

/// The code is entered in Jellyfin's own settings, which the server's address does not lead
/// to, so the ask has no link. Jellyfin's TV app has no place to enter one.
fn instruction(code: &str) -> String {
    sdk::ask(sdk::Ask {
        // Translators: {code} is a short code. Settings and Quick Connect are names in Jellyfin. "Refresh now" is the button on the plugin's page on the TV.
        say: t!("Sign in: on a phone or computer signed in to Jellyfin, open Settings, then Quick Connect, and enter {code}, then press Refresh now here.", code = code),
        link: None,
        code: Some(code.to_string()),
        // Translators: shown on the TV with the code.
        after: Some(t!("On a phone or computer signed in to Jellyfin, open Settings, then Quick Connect, and enter this code.")),
        watch: true,
        code_key: Some(QUICK_KEY.into()),
    })
}

impl Session {
    /// Reuse the cached token; sign in again when there is none or the server rejects it. With
    /// no username that is by Quick Connect, which only `may_ask` starts; without it there is
    /// no session yet.
    fn connect(may_ask: bool) -> Result<Option<Session>, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let server = host::server_setting("server", &t!("server address"))?;
        let username = host::setting("username").map(|u| u.trim().to_string()).unwrap_or_default();
        let device_id = device_id();
        // The saved session belongs to one server and user; another of either signs in afresh.
        let owner = format!("{server}\n{username}");
        if host::kv_get_string("session_for").as_deref() == Some(owner.as_str())
            && let (Some(token), Some(user_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"))
        {
            let mut s = Session { server: server.clone(), token, user_id, device_id: device_id.clone(), latest_excludes: Vec::new(), app: App::chosen() };
            let probe = sdk::fetch_from("Jellyfin", &server, &s.request(&format!("/Users/{}", s.user_id)))?;
            match probe.status {
                _ if probe.ok() => {
                    s.latest_excludes = serde_json::from_str::<User>(&probe.body).unwrap_or_default().configuration.latest_excludes;
                    return Ok(Some(s));
                }
                // The server no longer takes the token, or no longer has the user. Anything else
                // is the server having a bad moment, which is no reason to sign in again.
                401 | 403 | 404 => {
                    host::kv_delete("token");
                    host::kv_delete("user_id");
                }
                status => return Err(sdk::answered_error("Jellyfin", &server, status)),
            }
        }
        if username.is_empty() {
            if !may_ask {
                return Ok(None);
            }
            let auth = quick_connect(&server, &device_id)?;
            return Ok(Some(Session::keep(server, auth, &owner, device_id)));
        }
        let password = host::secret("password").unwrap_or_default();
        let body = serde_json::json!({ "Username": username, "Pw": password }).to_string();
        let req = HttpRequest {
            method: "POST".into(),
            url: format!("{server}/Users/AuthenticateByName"),
            headers: [
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Authorization".to_string(), auth_header(&device_id)),
            ]
            .into_iter()
            .collect(),
            body: Some(body),
            timeout_ms: 0,
            ..Default::default()
        };
        let response = sdk::fetch_from("Jellyfin", &server, &req)?;
        match response.status {
            401 => return Err(t!("Jellyfin rejected the username or password. Check them in the plugin's settings.")),
            404 => return Err(sdk::wrong_server("Jellyfin", &server)),
            _ if !response.ok() => return Err(sdk::answered_error("Jellyfin", &server, response.status)),
            _ => {}
        }
        let auth: AuthResponse = serde_json::from_str(&response.body).map_err(|e| {
            sdk::warn!("unexpected sign-in response: {e}");
            sdk::wrong_server("Jellyfin", &server)
        })?;
        Ok(Some(Session::keep(server, auth, &owner, device_id)))
    }

    /// The sign-in a refresh left, for a call that may run beside a refresh. It reads the store
    /// and never writes it, so it neither signs in nor forgets a token.
    fn kept() -> Result<Session, String> {
        const NONE: &str = "there is no sign-in in use; the next refresh makes one";
        let server = host::setting("server").filter(|s| !s.trim().is_empty()).map(|s| sdk::server_address(&s)).ok_or("the server address is not set")?;
        let username = host::setting("username").map(|u| u.trim().to_string()).unwrap_or_default();
        if host::kv_get_string("session_for").as_deref() != Some(format!("{server}\n{username}").as_str()) {
            return Err(NONE.into());
        }
        let (Some(token), Some(user_id), Some(device_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"), host::kv_get_string("device_id")) else {
            return Err(NONE.into());
        };
        Ok(Session { server, token, user_id, device_id, latest_excludes: Vec::new(), app: App::chosen() })
    }

    /// Marks an item played for the signed-in user, at the older address or, when the server
    /// does not know it, at the newer one.
    fn mark_played(&self, item_id: &str) -> Result<(), String> {
        let id = url_encode(item_id);
        let post = |path: String| {
            let request = HttpRequest { method: "POST".into(), ..self.request(&path) };
            sdk::fetch_from("Jellyfin", &self.server, &request).map_err(|_| format!("Jellyfin did not answer when asked to mark {item_id} as played"))
        };
        let mut answer = post(format!("/Users/{}/PlayedItems/{id}", self.user_id))?;
        if answer.status == 404 {
            answer = post(format!("/UserPlayedItems/{id}?userId={}", self.user_id))?;
        }
        if answer.ok() { Ok(()) } else { Err(format!("Jellyfin answered HTTP {} when asked to mark {item_id} as played", answer.status)) }
    }

    /// Remembers a sign-in for the server and user it was made for.
    fn keep(server: String, auth: AuthResponse, owner: &str, device_id: String) -> Session {
        host::kv_set("token", auth.access_token.as_bytes());
        host::kv_set("user_id", auth.user.id.as_bytes());
        host::kv_set("session_for", owner.as_bytes());
        Session { server, token: auth.access_token, user_id: auth.user.id, device_id, latest_excludes: auth.user.configuration.latest_excludes, app: App::chosen() }
    }

    fn request(&self, path: &str) -> HttpRequest {
        HttpRequest::get(format!("{}{}", self.server, path))
            .header("Authorization", &format!("{}, Token=\"{}\"", auth_header(&self.device_id), self.token))
            .header("Accept", "application/json")
    }

    /// The names of the server's genres, read again once a day. A read that fails leaves the
    /// names kept before, or none.
    fn genres(&self) -> Vec<String> {
        let owner = format!("{}\n{}", self.server, self.user_id);
        let kept: Option<KeptGenres> = host::kv_get(GENRES_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|kept: &KeptGenres| kept.owner == owner);
        let now = host::now_ms();
        if let Some(kept) = kept.as_ref().filter(|kept| (0..GENRES_KEPT_MS).contains(&(now - kept.at_ms))) {
            return kept.names.clone();
        }
        let path = format!("/Genres?userId={}&IncludeItemTypes=Movie,Series&EnableImages=false&EnableTotalRecordCount=false", self.user_id);
        let request = HttpRequest { timeout_ms: GENRES_WAIT_MS, ..self.request(&path) };
        match sdk::fetch_from("Jellyfin", &self.server, &request).and_then(|answer| self.read_json::<GenresResponse>(&path, answer)) {
            Ok(listed) => {
                let names: Vec<String> = listed.items.into_iter().map(|genre| genre.name).filter(|name| !name.trim().is_empty()).take(KEPT_GENRES).collect();
                let keep = KeptGenres { owner, at_ms: now, names };
                host::kv_set(GENRES_KEY, serde_json::to_string(&keep).unwrap_or_default().as_bytes());
                keep.names
            }
            Err(_) => kept.map(|kept| kept.names).unwrap_or_default(),
        }
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_from("Jellyfin", &self.server, &self.request(path))?;
        self.read_json(path, r)
    }

    /// The server's answer to `path`, read as JSON.
    fn read_json<T: serde::de::DeserializeOwned>(&self, path: &str, r: sdk::HttpResponse) -> Result<T, String> {
        if !r.ok() {
            sdk::warn!("HTTP {} for {path}", r.status);
            return Err(sdk::answered_error("Jellyfin", &self.server, r.status));
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected response for {path}: {e}");
            sdk::unreadable("Jellyfin", &self.server)
        })
    }

    /// Item pictures need no sign-in, so the token stays out of every picture's address. They are
    /// asked for as JPEG: a poster kept as PNG is many times the bytes and far slower to decode.
    fn image(&self, item_id: &str, kind: &str, size: &str) -> String {
        format!("{}/Items/{item_id}/Images/{kind}?{size}&quality=90&format=jpg", self.server)
    }

    /// The item's poster, where the server says it has one. An episode of a show has its show's,
    /// and so has a season with none of its own.
    fn poster(&self, it: &MediaItem) -> Option<String> {
        let own = || it.image_tags.contains_key("Primary").then(|| self.image(&it.id, "Primary", "maxHeight=600"));
        let shows = || it.series_id.as_deref().filter(|_| it.series_image_tag.is_some()).map(|series| self.image(series, "Primary", "maxHeight=600"));
        match it.kind.as_str() {
            "Episode" if it.series_id.is_some() => shows(),
            "Season" => own().or_else(shows),
            _ => own(),
        }
    }

    /// The user's libraries that may hold films and shows, in the server's order, without those
    /// the user leaves out of what is newest. When the server will not list them, the list last
    /// read for this server and user stands in, and without one the newest share one row.
    fn libraries(&self) -> Vec<Library> {
        let owner = format!("{}\n{}", self.server, self.user_id);
        let listed = match self.get_json::<LibrariesResponse>(&format!("/Users/{}/Views", self.user_id)) {
            Ok(views) => {
                let listed: Vec<Library> = views
                    .items
                    .into_iter()
                    .filter(Library::holds_films_or_shows)
                    .filter(|view| (1..=64).contains(&view.id.len()) && !view.name.trim().is_empty())
                    .take(KEPT_LIBRARIES)
                    .map(|view| Library { name: view.name.trim().chars().take(KEPT_NAME_CHARS).collect(), ..view })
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
        let left_out = |library: &Library| self.latest_excludes.iter().any(|id| same_id(id, &library.id));
        // A view that groups libraries shows the newest of all of them, even one left out. The
        // one row leaves such a library out, so it is used instead.
        let hidden_left_out = self.latest_excludes.iter().any(|id| !listed.iter().any(|library| same_id(id, &library.id)));
        if hidden_left_out && listed.iter().any(|library| library.kind == "UserView") {
            sdk::info!("a view groups libraries and one may be left out of the newest; the newest share one row");
            return Vec::new();
        }
        listed.into_iter().filter(|library| !left_out(library)).collect()
    }

    /// The year each show of these episodes came out, in one request. Without it an episode
    /// has no year, since its own is not its show's.
    fn show_years<'a>(&self, episodes: impl Iterator<Item = &'a MediaItem>) -> ShowYears {
        let mut ids: Vec<&str> = episodes.filter(|it| it.kind == "Episode").filter_map(|it| it.series_id.as_deref()).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return ShowYears::default();
        }
        let path = format!("/Users/{}/Items?Ids={}&EnableImages=false&EnableUserData=false", self.user_id, ids.iter().map(|id| url_encode(id)).collect::<Vec<_>>().join(","));
        match self.get_json::<ItemsResponse>(&path) {
            Ok(shows) => ShowYears(shows.items.into_iter().filter_map(|s| Some((s.id, i32::try_from(s.year?).ok()?))).collect()),
            Err(_) => ShowYears::default(),
        }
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
            poster,
            thumbnail,
            action: open(it, self.app),
            ..Default::default()
        })
    }

    /// The next episode of a show, dated by the last time an episode of its series was finished.
    fn next_up_item(&self, it: &MediaItem, finished: &Finished) -> Item {
        let mut item = self.resume_item(it);
        item.id = format!("next:{}", it.id);
        item.last_used_ms = finished.at(it.series_id.as_deref());
        item
    }

    fn latest_item(&self, it: &MediaItem) -> Item {
        let (is_episode, of_a_show) = (it.kind == "Episode", it.is_part_of_a_show());
        // A season's own number is where an episode's is. Lounge words a season by it, and one
        // without a number, as Specials is, keeps its name.
        let numbered = it.kind == "Season" && it.episode.is_some_and(|n| n > 0);
        it.told(Item {
            id: format!("latest:{}", it.id),
            kind: ItemKind::Program,
            // An episode or a season goes under its show's name, with its own beneath.
            title: if of_a_show { it.series_name.clone().unwrap_or_else(|| it.name.clone()) } else { it.name.clone() },
            subtitle: if numbered { None } else if of_a_show { Some(it.name.clone()) } else { it.year.map(|y| y.to_string()) },
            season: if numbered { it.episode } else { it.season.filter(|_| is_episode) }.map(|n| n.to_string()),
            episode: it.episode.filter(|_| is_episode).map(|n| n.to_string()),
            duration_ms: it.runtime_ticks.map(|t| t / 10_000).filter(|&d| d > 0),
            added_ms: it.date_created.as_deref().and_then(parse_iso8601),
            poster: self.poster(it),
            thumbnail: (!it.backdrop_tags.is_empty()).then(|| self.image(&it.id, "Backdrop/0", "maxWidth=1280")),
            row: Some("recent".into()),
            action: open(it, self.app),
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
}

/// The year each show came out, by the show's id.
#[derive(Default)]
struct ShowYears(HashMap<String, i32>);

impl ShowYears {
    /// Gives an episode its show's year, which is how Lounge tells two shows of one name apart.
    fn give(&self, it: &MediaItem, mut item: Item) -> Item {
        if it.kind == "Episode" {
            item.year = it.series_id.as_ref().and_then(|s| self.0.get(s)).copied();
        }
        item
    }
}

/// Opens the item's page in `app`. Jellyfin's start screen takes an item id the way the app's own
/// Watch Next entries pass it; the others take a view of an address of their own.
fn open(item: &MediaItem, app: App) -> Action {
    let id = url_encode(&item.id);
    let view = match app {
        App::Jellyfin => format!("intent:#Intent;component={APP_PACKAGE}/org.jellyfin.androidtv.ui.startup.StartupActivity;S.ItemId={id};end"),
        // Wholphin reads the id as a UUID, which goes with its dashes.
        App::Wholphin => own("wholphin", &format!("view?itemId={}", url_encode(&dashed(&item.id))), app),
        App::Moonfin => own("moonfin", &format!("item?id={id}"), app),
        App::Fladder => own("fladder", &format!("details?id={id}"), app),
        App::Streamyfin => {
            // A season lands on its show with that season picked, which takes both.
            let season = match (item.kind.as_str(), &item.series_id, item.episode) {
                ("Season", Some(series), Some(number)) => format!("&seriesId={}&seasonIndex={number}", url_encode(series)),
                _ => String::new(),
            };
            own("streamyfin", &format!("topshelf/item?id={id}&type={}{season}", url_encode(&item.kind)), app)
        }
    };
    Action { view: Some(view), fallback_launch: Some(app.package().into()), title: Some(item.name.clone()), ..Default::default() }
}

/// A view of `scheme://rest` that only `app` is asked to open.
fn own(scheme: &str, rest: &str, app: App) -> String {
    format!("intent://{rest}#Intent;scheme={scheme};package={};end", app.package())
}

/// A Jellyfin id of 32 hex digits as the UUID it is, in five groups; any other id as it came.
fn dashed(id: &str) -> String {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return id.to_string();
    }
    format!("{}-{}-{}-{}-{}", &id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..])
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

#[cfg(test)]
mod tests;
