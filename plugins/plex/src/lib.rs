//! Plex plugin: On Deck becomes Continue watching, the newest arrivals a "Recently added on
//! Plex" row, or a row for each library when there are several, and the library answers search.
//! Items open in the Plex app. With a pasted token it talks to the server alone. Without one the
//! person signs in with a code at plex.tv, which gives the token and says where the account's
//! servers are; everything else still comes from the server. Something marked as watched in
//! Lounge is marked as watched on the server.
use lounge_plugin_sdk::{self as sdk, host, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Told};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub struct Plex;

const APP_PACKAGE: &str = "com.plexapp.android";
const PLEX_TV: &str = "https://plex.tv/api/v2";
const CLIENT_KEY: &str = "client";
const PIN_KEY: &str = "pin";
const ACCOUNT_KEY: &str = "account";
const SERVERS_KEY: &str = "servers";
/// The address of the server the tiles on the home are from. Only a refresh writes it.
const TILES_FROM_KEY: &str = "tiles_from";
/// The machine identifier of that server, for search's links into the Plex app. Only a refresh
/// writes it.
const MACHINE_KEY: &str = "machine";
/// How a server was found to take the token for its pictures: `header` or `address`, then its
/// machine identifier and version. Only a refresh writes it.
const HEADER_ART_KEY: &str = "header_art";
const BY_HEADER: &str = "header";
const BY_ADDRESS: &str = "address";
/// The first Lounge that sends an item's headers when it fetches the item's pictures.
const PICTURE_HEADERS_SINCE: &str = "0.9.9";
/// How long a sign-in code lasts when plex.tv does not say.
const PIN_FOR_MS: i64 = 15 * 60_000;
/// Servers named in a message, so it stays short enough to read on the TV.
const SERVERS_NAMED: usize = 3;

impl sdk::Plugin for Plex {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.plex".into(),
            name: "Plex".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            // Translators: On Deck is Plex's own name for what to watch next.
            description: t!("On Deck and recently added from your Plex Media Server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["$server".into(), "plex.tv".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![RowSpec { id: "recent".into(), title: t!("Recently added on Plex"), style: RowStyle::Poster }],
            settings: vec![
                SettingSpec {
                    key: "server".into(),
                    label: t!("Server address"),
                    kind: SettingKind::Url,
                    required: false,
                    help: Some(t!("Turn the plugin on and sign in with the code it shows, and this page says which address to enter. It looks like http://192.168.0.10:32400.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "token".into(),
                    label: t!("Plex token"),
                    kind: SettingKind::Password,
                    required: false,
                    // Translators: Get Info and View XML are names in Plex Web's menus.
                    help: Some(t!("Leave it empty to sign in with a code instead. To skip plex.tv, or to use an address of your own, paste one: in Plex Web open any item, then Get Info, then View XML, and copy the value after X-Plex-Token= at the end of the address.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "libraries".into(), label: t!("Libraries for recently added"), kind: SettingKind::Text, required: false, help: Some(t!("Library names separated by commas. Empty means all of them.")), default: None, ..Default::default() },
            ],
            homepage: Some("https://www.plex.tv".into()),
            self_signed_servers: false,
            for_apps: vec![APP_PACKAGE.into()],
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            told: true,
            sign_in_keys: vec![ACCOUNT_KEY.into(), SERVERS_KEY.into()],
            ..Default::default()
        }
    }

    fn told(told: &[Told]) -> Result<(), String> {
        let marked: Vec<&str> = told.iter().filter(|done| done.what == Deed::Watched).filter_map(|done| done.item.strip_prefix("resume:")).filter(|key| !key.is_empty()).collect();
        if marked.is_empty() {
            return Ok(());
        }
        // The sign-in is the one a refresh settled on. Nothing is asked of plex.tv from here.
        let access = Access::known().ok_or("there is no sign-in in use; the next refresh makes one")?;
        // A server's numbers for its items mean other items on another server.
        match host::kv_get_string(TILES_FROM_KEY) {
            Some(from) if from == access.base => {}
            Some(_) => return Err("the tiles are not from the server the settings name now, so nothing was sent".into()),
            None => return Err("no refresh has yet noted which server the tiles are from, so nothing was sent; a mark made before the first refresh is not passed on".into()),
        }
        let server = Server { base: access.base, token: access.token, client: kept_client_id(), machine: String::new(), version: String::new(), name: "Plex".into() };
        let mut failed = Vec::new();
        for key in &marked {
            let asked = server.request(&format!("/:/scrobble?key={}&identifier=com.plexapp.plugins.library", sdk::url_encode(key)));
            match sdk::fetch_from("Plex", &server.base, &asked) {
                Ok(answer) if answer.ok() => {}
                Ok(answer) => failed.push(format!("HTTP {} for {key}", answer.status)),
                Err(e) => failed.push(format!("{key} not sent: {e}")),
            }
        }
        sdk::info!("marked {} of {} as watched on the server", marked.len() - failed.len(), marked.len());
        if failed.is_empty() { Ok(()) } else { Err(format!("Plex did not mark everything as watched: {}", failed.join("; "))) }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let server = Server::connect(Access::for_refresh(ctx.now_ms)?, client_id(ctx.now_ms))?;
        let mut items = Vec::new();
        let on_deck: Container = server.get_json("/library/onDeck")?;
        let mut deck: Vec<Item> = on_deck.media_container.metadata.iter().map(|m| server.resume_item(m)).collect();
        date_in_order(&mut deck);
        items.extend(deck);
        // Asked of each movie and TV library, so music and photos never take the row's places.
        let wanted = libraries_setting();
        let sections: Container = server.get_json("/library/sections")?;
        let mut chosen = video_sections(&sections.media_container.directory, &wanted);
        let videos: Vec<&str> = sections.media_container.directory.iter().filter(|s| matches!(s.kind.as_str(), "movie" | "show")).map(|s| s.title.trim()).collect();
        let unknown: Vec<&str> = wanted.iter().map(String::as_str).filter(|w| !videos.iter().any(|v| same_name(w, v))).collect();
        if !unknown.is_empty() && !videos.is_empty() {
            let used = if chosen.is_empty() { "so every one is used" } else { "so those are left out" };
            sdk::warn!("no movie or TV library is called {}, {used}; the server has {}", unknown.join(" or "), videos.join(", "));
        }
        if chosen.is_empty() && !wanted.is_empty() {
            chosen = video_sections(&sections.media_container.directory, &[]);
        }
        // Several libraries each get a row of their own. One keeps the row the manifest names.
        let apart = chosen.len() > 1;
        let mut recent: Vec<(Option<String>, Metadata)> = Vec::new();
        for section in chosen {
            let row = apart.then(|| library_row(&section.key));
            match server.get_json::<Container>(&recently_added(section)) {
                Ok(c) => {
                    if let Some(row) = &row {
                        items.push(Item::new_row(row.clone(), library_title(&section.title)).styled(RowStyle::Poster));
                    }
                    recent.extend(gathered(c.media_container.metadata).into_iter().take(RECENT).map(|m| (row.clone(), m)));
                }
                Err(e) => sdk::warn!("{}: {e}", section.title),
            }
        }
        if !apart {
            recent.sort_by_key(|(_, m)| std::cmp::Reverse(m.added_at.unwrap_or(0)));
            recent.truncate(RECENT);
        }
        for (row, m) in &recent {
            if let Some(mut item) = server.recent_item(m) {
                item.is_new = m.is_new(ctx.now_ms);
                if let Some(row) = row {
                    item.row = Some(row.clone());
                }
                items.push(item);
            }
        }
        sdk::dedup_ids(&mut items);
        let by_header = server.gives_pictures_by_header(&items);
        server.sign(&mut items, by_header);
        // Written only once the items are sure to be returned, so it never names a server whose tiles are not shown.
        // The machine is written before the address, so once a search finds this address the
        // machine kept is this server's.
        if host::kv_get_string(MACHINE_KEY).as_deref() != Some(server.machine.as_str()) {
            host::kv_set(MACHINE_KEY, server.machine.as_bytes());
        }
        if host::kv_get_string(TILES_FROM_KEY).as_deref() != Some(server.base.as_str()) {
            host::kv_set(TILES_FROM_KEY, server.base.as_bytes());
        }
        sdk::info!("{} items from {}", items.len(), server.name);
        Ok(items)
    }

    /// Search asks the server once with the kept address and token, and never signs in,
    /// renews or forgets a token; that is left to the refresh.
    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let Some(access) = Access::known() else { return Ok(Vec::new()) };
        // Links name the server only when the last refresh read this one's identity. The address
        // is read before the machine, the reverse of the refresh's writes, so the two always match.
        let here = host::kv_get_string(TILES_FROM_KEY).as_deref() == Some(access.base.as_str());
        let machine = if here { host::kv_get_string(MACHINE_KEY).unwrap_or_default() } else { String::new() };
        let server = Server { base: access.base, token: access.token, client: kept_client_id(), machine, version: String::new(), name: "Plex".into() };
        let hubs: Container = server.get_json(&format!("/hubs/search?query={}&limit={}&includeCollections=0", sdk::url_encode(query), limit.clamp(1, 30)))?;
        let mut out: Vec<Item> = Vec::new();
        for hub in hubs.media_container.hub {
            if !matches!(hub.kind.as_str(), "movie" | "show" | "episode") {
                continue;
            }
            for m in hub.metadata {
                if let Some(item) = server.recent_item(&m) {
                    out.push(item);
                }
            }
        }
        sdk::dedup_ids(&mut out);
        // The token goes with the pictures the way the last refresh found this server takes it.
        let by_header = host::lounge_at_least(PICTURE_HEADERS_SINCE) && server.found_before() == Some(true);
        server.sign(&mut out, by_header);
        Ok(out)
    }
}

sdk::export_plugin!(Plex);

/// On Deck comes most recent first, but a show's next episode, not yet started, has no time of
/// its own. Each takes a millisecond less than the one above it, so it keeps its place instead of
/// jumping to the front of Continue watching the first time Lounge sees it.
fn date_in_order(deck: &mut [Item]) {
    let first = deck.iter().position(|i| i.last_used_ms.is_some());
    let Some(first) = first else { return };
    let mut above = deck[first].last_used_ms.map(|t| t + first as i64 + 1);
    for item in deck.iter_mut() {
        match item.last_used_ms {
            Some(t) => above = Some(t),
            None => {
                above = above.map(|t| t - 1);
                item.last_used_ms = above;
            }
        }
    }
}

/// Items in the Recently added row, and in each library's row when there are several.
const RECENT: usize = 40;

/// Items asked of a TV library. It answers with each new episode by itself, so one show's can
/// fill a shorter answer before they are gathered into a tile.
const RECENT_EPISODES: usize = 120;

/// The request for what a library has newly added.
fn recently_added(section: &Section) -> String {
    let size = if section.kind == "show" { RECENT_EPISODES } else { RECENT };
    format!("/library/sections/{}/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={size}", sdk::url_encode(&section.key))
}

/// Gathers a show's new episodes into one item where there are several, so the show takes one
/// place in the row: their season when they share one, else the show. An episode alone stays
/// as it is, and so does everything else. The order is kept, by each show's newest episode.
fn gathered(recent: Vec<Metadata>) -> Vec<Metadata> {
    fn show_of(m: &Metadata) -> Option<&str> {
        if m.kind == "episode" { m.grandparent_rating_key.as_deref().or(m.grandparent_title.as_deref()) } else { None }
    }
    let mut done: Vec<&str> = Vec::new();
    let mut out = Vec::with_capacity(recent.len());
    for (at, m) in recent.iter().enumerate() {
        let Some(show) = show_of(m) else {
            out.push(m.clone());
            continue;
        };
        if done.contains(&show) {
            continue;
        }
        done.push(show);
        let episodes: Vec<&Metadata> = recent[at..].iter().filter(|e| show_of(e) == Some(show)).collect();
        out.push(if episodes.len() == 1 { m.clone() } else { together(&episodes) });
    }
    out
}

/// The season or show that stands for several of its episodes, the newest of them first.
fn together(episodes: &[&Metadata]) -> Metadata {
    let first = episodes[0];
    let watched = episodes.iter().filter(|e| e.view_count.unwrap_or(0) > 0).count() as i64;
    let both = Metadata { added_at: episodes.iter().filter_map(|e| e.added_at).max(), viewed_leaf_count: Some(watched), art: first.grandparent_art.clone(), ..Default::default() };
    let one_season = episodes.iter().all(|e| e.parent_rating_key == first.parent_rating_key);
    match (&first.parent_rating_key, &first.parent_title, &first.grandparent_rating_key) {
        (Some(season), Some(name), _) if one_season => Metadata {
            rating_key: season.clone(),
            kind: "season".into(),
            title: name.clone(),
            index: first.parent_index,
            parent_title: first.grandparent_title.clone(),
            parent_rating_key: first.grandparent_rating_key.clone(),
            thumb: first.parent_thumb.clone().or_else(|| first.grandparent_thumb.clone()),
            ..both
        },
        (_, _, Some(show)) => Metadata {
            rating_key: show.clone(),
            kind: "show".into(),
            title: first.grandparent_title.clone().unwrap_or_else(|| first.title.clone()),
            thumb: first.grandparent_thumb.clone(),
            ..both
        },
        // Nothing says which show to open, so the newest episode stands for the rest.
        _ => first.clone(),
    }
}

/// The id of the row for the library with this key. The person's place for the row is kept
/// by it, so it is the same at every refresh.
fn library_row(key: &str) -> String {
    let own: String = key.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).take(48).collect();
    format!("library:{own}")
}

/// A library's row heading, with a long name cut so the heading keeps to its length.
fn library_title(name: &str) -> String {
    let name = name.trim();
    let short: String = if name.chars().count() > 20 { name.chars().take(19).chain(['…']).collect() } else { name.to_string() };
    // Translators: the heading of a row. {library} is the name of one library on the server, such as "Films" or "Kids".
    t!("Recently added in {library} on Plex", library = short)
}
/// Libraries asked for recently added items, which keeps a refresh well inside its fetch budget.
const MAX_SECTIONS: usize = 12;

/// The movie and TV libraries named in `wanted`, or all of them when it is empty.
fn video_sections<'a>(sections: &'a [Section], wanted: &[String]) -> Vec<&'a Section> {
    sections
        .iter()
        .filter(|s| matches!(s.kind.as_str(), "movie" | "show"))
        .filter(|s| wanted.is_empty() || wanted.iter().any(|w| same_name(w, &s.title)))
        .take(MAX_SECTIONS)
        .collect()
}

/// Whether a typed name is the library's, whatever the case of any letter.
fn same_name(typed: &str, title: &str) -> bool {
    typed.trim().to_lowercase() == title.trim().to_lowercase()
}

fn libraries_setting() -> Vec<String> {
    host::setting("libraries").unwrap_or_default().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

struct Server {
    base: String,
    token: String,
    /// This TV's own id, which the server lists it under.
    client: String,
    machine: String,
    version: String,
    name: String,
}

#[derive(Deserialize, Default)]
struct Container {
    #[serde(rename = "MediaContainer", default)]
    media_container: MediaContainer,
}

#[derive(Deserialize, Default)]
struct MediaContainer {
    #[serde(rename = "machineIdentifier", default)]
    machine_identifier: Option<String>,
    #[serde(rename = "friendlyName", default)]
    friendly_name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(rename = "Metadata", default)]
    metadata: Vec<Metadata>,
    #[serde(rename = "Hub", default)]
    hub: Vec<Hub>,
    #[serde(rename = "Directory", default)]
    directory: Vec<Section>,
}

/// A library, as `/library/sections` lists it.
#[derive(Deserialize, Default)]
struct Section {
    #[serde(default)]
    key: String,
    #[serde(default)]
    title: String,
    #[serde(rename = "type", default)]
    kind: String,
}

#[derive(Deserialize, Default)]
struct Hub {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(rename = "Metadata", default)]
    metadata: Vec<Metadata>,
}

/// One Plex item, whatever its type; the fields a tile needs.
#[derive(Deserialize, Default, Clone, Debug)]
pub struct Metadata {
    #[serde(rename = "ratingKey", default)]
    pub rating_key: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(rename = "grandparentTitle")]
    pub grandparent_title: Option<String>,
    #[serde(rename = "parentTitle")]
    pub parent_title: Option<String>,
    #[serde(rename = "grandparentRatingKey")]
    pub grandparent_rating_key: Option<String>,
    #[serde(rename = "parentRatingKey")]
    pub parent_rating_key: Option<String>,
    #[serde(rename = "parentIndex")]
    pub parent_index: Option<i64>,
    #[serde(default)]
    pub index: Option<i64>,
    #[serde(default)]
    pub year: Option<i64>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub duration: Option<i64>,
    #[serde(rename = "viewOffset")]
    pub view_offset: Option<i64>,
    #[serde(rename = "lastViewedAt")]
    pub last_viewed_at: Option<i64>,
    #[serde(rename = "addedAt")]
    pub added_at: Option<i64>,
    #[serde(rename = "viewCount")]
    pub view_count: Option<i64>,
    #[serde(rename = "viewedLeafCount")]
    pub viewed_leaf_count: Option<i64>,
    #[serde(default)]
    pub thumb: Option<String>,
    #[serde(default)]
    pub art: Option<String>,
    #[serde(rename = "grandparentThumb")]
    pub grandparent_thumb: Option<String>,
    #[serde(rename = "grandparentArt")]
    pub grandparent_art: Option<String>,
    #[serde(rename = "parentThumb")]
    pub parent_thumb: Option<String>,
    #[serde(rename = "Genre", default)]
    pub genres: Vec<Tag>,
}

/// One of the labels Plex hangs on an item, such as a genre.
#[derive(Deserialize, Default, Clone, Debug)]
pub struct Tag {
    #[serde(default)]
    pub tag: String,
}

impl Metadata {
    /// Adds what the server knows of it that no tile draws.
    fn told(&self, mut item: Item) -> Item {
        // An episode's year is its own, where an item's year is its show's, so it is left out.
        item.year = self.year.filter(|_| self.kind != "episode").and_then(|y| i32::try_from(y).ok());
        item.genres = self.genres.iter().map(|g| g.tag.clone()).filter(|g| !g.is_empty()).take(sdk::FACT_GENRES).collect();
        item.summary = self.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(sdk::FACT_SUMMARY).collect());
        item
    }

    /// Whether it earns a New badge: added in the past week and none of it watched. A season or
    /// show has no `viewCount` and counts its watched episodes in `viewedLeafCount`.
    fn is_new(&self, now_ms: i64) -> bool {
        let watched = self.view_count.unwrap_or(0) > 0 || self.viewed_leaf_count.unwrap_or(0) > 0;
        sdk::new_this_week(self.added_at.map(|s| s * 1000), now_ms) && !watched
    }
}

/// Where the server is and the token to show it: both from the settings, or the address from
/// the settings and the token from a sign-in by code.
struct Access {
    base: String,
    token: String,
    by_code: bool,
}

impl Access {
    /// For a refresh, which signs in and asks plex.tv for the account's servers when it must.
    /// Without an address yet, the error says which one to enter.
    fn for_refresh(now_ms: i64) -> Result<Access, String> {
        if let Some(token) = pasted_token() {
            // Translators: names the setting inside "Add the {label} in the plugin's settings."
            return Ok(Access { base: host::server_setting("server", &t!("server address"))?, token, by_code: false });
        }
        // With no address yet, the page says which to enter; that is a step to take, not a failure.
        let Some(base) = typed_server() else {
            return Err(sdk::ask(sdk::Ask { say: where_servers_are(&list_servers(now_ms)?), ..Default::default() }));
        };
        let kept = kept_servers().and_then(|servers| token_for(&servers, &base));
        let token = match kept {
            Some(token) => token,
            None => {
                let servers = list_servers(now_ms)?;
                token_for(&servers, &base).ok_or_else(|| unknown_address(&servers, &base))?
            }
        };
        Ok(Access { base, token, by_code: true })
    }

    /// From what is already settled, without asking plex.tv anything.
    fn known() -> Option<Access> {
        let base = typed_server()?;
        match pasted_token() {
            Some(token) => Some(Access { base, token, by_code: false }),
            None => Some(Access { token: token_for(&kept_servers()?, &base)?, base, by_code: true }),
        }
    }
}

fn pasted_token() -> Option<String> {
    host::secret("token").map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn typed_server() -> Option<String> {
    host::setting("server").filter(|v| !v.trim().is_empty()).map(|v| sdk::server_address(&v))
}

fn kept_servers() -> Option<Vec<Found>> {
    host::kv_get(SERVERS_KEY).and_then(|v| serde_json::from_slice(&v).ok())
}

/// A sign-in code waiting to be entered at plex.tv/link.
#[derive(Serialize, Deserialize)]
struct Pin {
    id: u64,
    code: String,
    expires_ms: i64,
}

/// What plex.tv says of a sign-in code: the token once the person has entered it.
#[derive(Deserialize)]
pub struct PinAnswer {
    pub id: u64,
    #[serde(default)]
    pub code: String,
    #[serde(rename = "expiresIn", default)]
    pub expires_in: Option<i64>,
    #[serde(rename = "authToken", default)]
    pub auth_token: Option<String>,
}

/// A server the account may use, as plex.tv lists it, with the token that server takes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub token: String,
    pub owned: bool,
    pub https_required: bool,
    pub connections: Vec<Connection>,
}

/// One way to a server: its address on a network, and the `plex.direct` name for the same.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Connection {
    pub address: String,
    pub port: u16,
    pub uri: String,
    pub local: bool,
    pub relay: bool,
}

/// The name this TV goes by at plex.tv and on the server, made once and kept.
fn client_id(now_ms: i64) -> String {
    if let Some(id) = host::kv_get_string(CLIENT_KEY).filter(|id| !id.is_empty()) {
        return id;
    }
    let id = format!("lounge-{now_ms:x}");
    host::kv_set(CLIENT_KEY, id.as_bytes());
    id
}

/// The kept id, for calls that write nothing to the store. Every refresh makes it first.
fn kept_client_id() -> String {
    host::kv_get_string(CLIENT_KEY).filter(|id| !id.is_empty()).unwrap_or_else(|| "lounge-launcher".into())
}

fn plex_tv(request: HttpRequest, client: &str) -> HttpRequest {
    request.header("Accept", "application/json").header("X-Plex-Product", "Lounge").header("X-Plex-Version", env!("CARGO_PKG_VERSION")).header("X-Plex-Client-Identifier", client)
}

/// The error for an answer from plex.tv that cannot be read; the cause goes to the log.
fn unreadable_sign_in(e: serde_json::Error) -> String {
    sdk::warn!("unexpected answer from plex.tv: {e}");
    sdk::unreadable("Plex", PLEX_TV)
}

/// The account's token once the code has been entered, so the refresh goes on with it, or else
/// the sentence the plugin's page shows meanwhile. A refresh asks about the code once.
fn pin_step(now_ms: i64) -> Result<String, String> {
    let client = client_id(now_ms);
    let pending: Option<Pin> = host::kv_get(PIN_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|p: &Pin| p.expires_ms > now_ms);
    if let Some(pin) = pending {
        // plex.tv not answering, or answering badly for a moment, leaves the code good, so it
        // stays on the screen.
        let Ok(r) = sdk::fetch_online("Plex", &plex_tv(HttpRequest::get(format!("{PLEX_TV}/pins/{}", pin.id)), &client)) else { return Err(instruction(&pin)) };
        match r.status {
            200 => {
                let answer: PinAnswer = serde_json::from_str(&r.body).map_err(unreadable_sign_in)?;
                let Some(token) = answer.auth_token.filter(|t| !t.is_empty()) else { return Err(instruction(&pin)) };
                host::kv_delete(PIN_KEY);
                host::kv_set(ACCOUNT_KEY, token.as_bytes());
                return Ok(token);
            }
            429 => return Err(instruction(&pin)),
            s if s >= 500 => {
                sdk::warn!("HTTP {s} when asked about the sign-in code");
                return Err(instruction(&pin));
            }
            // The code has run out or is unknown; a new one follows.
            _ => host::kv_delete(PIN_KEY),
        }
    }
    let ask = HttpRequest { method: "POST".into(), body: Some(String::new()), ..HttpRequest::get(format!("{PLEX_TV}/pins")) };
    let r = sdk::fetch_online("Plex", &plex_tv(ask, &client))?;
    if !r.ok() {
        sdk::warn!("HTTP {} when asked for a sign-in code", r.status);
        return Err(sdk::online_error("Plex", r.status));
    }
    let answer: PinAnswer = serde_json::from_str(&r.body).map_err(unreadable_sign_in)?;
    let life_ms = answer.expires_in.filter(|s| *s > 0).map_or(PIN_FOR_MS, |s| s * 1000);
    let pin = Pin { id: answer.id, code: answer.code, expires_ms: now_ms + life_ms };
    host::kv_set(PIN_KEY, serde_json::to_string(&pin).unwrap_or_default().as_bytes());
    Err(instruction(&pin))
}

fn instruction(pin: &Pin) -> String {
    sdk::sign_in_kept("https://plex.tv/link", &pin.code, PIN_KEY)
}

/// The account's servers from plex.tv, kept for later refreshes. Signs in first when no one
/// has, and again when plex.tv no longer takes the token.
fn list_servers(now_ms: i64) -> Result<Vec<Found>, String> {
    let token = match host::kv_get_string(ACCOUNT_KEY).filter(|t| !t.is_empty()) {
        Some(token) => token,
        None => pin_step(now_ms)?,
    };
    let ask = plex_tv(HttpRequest::get(format!("{PLEX_TV}/resources?includeHttps=1&includeRelay=1")), &client_id(now_ms)).header("X-Plex-Token", &token);
    let r = sdk::fetch_online("Plex", &ask)?;
    match r.status {
        401 => {
            host::kv_delete(ACCOUNT_KEY);
            host::kv_delete(SERVERS_KEY);
            Err(pin_step(now_ms).err().unwrap_or_else(|| sdk::online_error("Plex", 401)))
        }
        _ if !r.ok() => {
            sdk::warn!("HTTP {} for the account's servers", r.status);
            Err(sdk::online_error("Plex", r.status))
        }
        _ => {
            let servers = servers_in(&r.body).map_err(unreadable_sign_in)?;
            host::kv_set(SERVERS_KEY, serde_json::to_string(&servers).unwrap_or_default().as_bytes());
            Ok(servers)
        }
    }
}

/// The servers in plex.tv's list of the account's devices, the account's own first. Players
/// and servers it gives no token for are left out.
pub fn servers_in(json: &str) -> Result<Vec<Found>, serde_json::Error> {
    let devices: Vec<Value> = serde_json::from_str(json)?;
    let mut servers: Vec<Found> = devices
        .iter()
        .filter(|d| text(&d["provides"]).split(',').any(|p| p.trim() == "server"))
        .filter_map(|d| {
            let connections = d["connections"].as_array().map(|list| list.iter().filter_map(connection).collect()).unwrap_or_default();
            Some(Found { name: text(&d["name"]), token: Some(text(&d["accessToken"])).filter(|t| !t.is_empty())?, owned: flag(&d["owned"]), https_required: flag(&d["httpsRequired"]), connections })
        })
        .collect();
    servers.sort_by_key(|s| !s.owned);
    Ok(servers)
}

fn connection(c: &Value) -> Option<Connection> {
    let port = c["port"].as_u64().or_else(|| c["port"].as_str()?.parse().ok()).and_then(|p| u16::try_from(p).ok())?;
    Some(Connection { address: text(&c["address"]), port, uri: text(&c["uri"]), local: flag(&c["local"]), relay: flag(&c["relay"]) })
}

/// A value plex.tv gives as text or as a number.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// A value plex.tv gives as true, 1 or "1".
fn flag(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64() != Some(0),
        Value::String(s) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// The address to enter for a server: the plain one on the home network when the server is
/// the account's own and takes it, else its `plex.direct` name, with a relay only as the last
/// resort. Someone else's server is on their network, not this one, so it is named from outside.
pub fn address_to_enter(server: &Found) -> Option<String> {
    let direct = |local: bool| server.connections.iter().find(move |c| c.local == local && !c.relay);
    let at_home = direct(true).filter(|_| server.owned);
    let plain = at_home.filter(|c| !server.https_required && !c.address.is_empty() && !c.address.contains(':')).map(|c| format!("http://{}:{}", c.address, c.port));
    let named = || [at_home, direct(false), server.connections.iter().find(|c| c.relay)].into_iter().flatten().map(|c| c.uri.clone()).find(|uri| !uri.is_empty());
    plain.or_else(named)
}

/// "Den is at http://192.168.0.10:32400, Cabin is at …" for the first few servers.
fn named_addresses(servers: &[Found]) -> String {
    let named: Vec<String> = servers.iter().filter_map(|s| Some(named_address(&s.name, &address_to_enter(s)?))).take(SERVERS_NAMED).collect();
    named.join(", ")
}

fn named_address(server: &str, address: &str) -> String {
    if server.is_empty() {
        t!("Your server is at {address}", address = address)
    } else {
        // Translators: {server} is the name a Plex server was given, such as Den.
        t!("{server} is at {address}", server = server, address = address)
    }
}

/// What to do once signed in with no address entered yet.
pub fn where_servers_are(servers: &[Found]) -> String {
    match named_addresses(servers) {
        // Translators: "Refresh now" is the button on the plugin's page on the TV.
        named if named.is_empty() => t!("Signed in to Plex, but this account has no server. Sign the server in to the same account, then press Refresh now."),
        // Translators: {servers} lists servers and where they are, such as "Den is at http://192.168.0.10:32400, Cabin is at https://cabin.example:32400".
        named => t!("Signed in to Plex. Now enter your server's address in the plugin's settings: {servers}.", servers = named),
    }
}

/// The error for an address that is none of the account's servers. A token from the sign-in
/// only goes to an address plex.tv gives for the server it belongs to.
fn unknown_address(servers: &[Found], base: &str) -> String {
    let (named, address) = (named_addresses(servers), sdk::address(base));
    if named.is_empty() {
        t!("Plex knows no server of yours at {address}. Check the server address in the plugin's settings, or paste a Plex token to use this one.", address = address)
    } else {
        // Translators: {servers} lists servers and where they are, such as "Den is at http://192.168.0.10:32400, Cabin is at https://cabin.example:32400".
        t!("Plex knows no server of yours at {address}. Check the server address in the plugin's settings, or paste a Plex token to use this one. {servers}.", address = address, servers = named)
    }
}

/// The token for the server at `base`: that of the server plex.tv lists at the same host and
/// port. A `plex.direct` name is one server's alone. A bare address counts only where it can
/// be no one else's: never a relay's, which servers share, and a home-network one only for the
/// account's own server, since another home has the same addresses.
pub fn token_for(servers: &[Found], base: &str) -> Option<String> {
    let (host, port) = (sdk::host_of(base)?, port_of(base));
    servers
        .iter()
        .find(|s| {
            s.connections.iter().any(|c| {
                let by_name = sdk::host_of(&c.uri).as_deref() == Some(host.as_str()) && port_of(&c.uri) == port;
                let by_address = !c.relay && (s.owned || !c.local) && c.address.eq_ignore_ascii_case(&host) && Some(c.port) == port;
                by_name || by_address
            })
        })
        .map(|s| s.token.clone())
}

/// The port an address names, or the one its scheme implies.
fn port_of(url: &str) -> Option<u16> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    // An IPv6 literal's own colons sit inside its brackets.
    let after_host = authority.rsplit_once(']').map_or(authority, |(_, after)| after);
    match after_host.rsplit_once(':') {
        Some((_, port)) => port.parse().ok(),
        None => Some(if scheme.eq_ignore_ascii_case("https") { 443 } else { 80 }),
    }
}

impl Server {
    /// Checks the address and token once per refresh and remembers the server's identity. The
    /// server's root needs the token, unlike `/identity`, so a wrong token is caught here.
    fn connect(access: Access, client: String) -> Result<Server, String> {
        let probe = Server { base: access.base, token: access.token, client, machine: String::new(), version: String::new(), name: "Plex".into() };
        let r = sdk::fetch_from("Plex", &probe.base, &probe.request("/"))?;
        match r.status {
            // The server's token may have changed, so the account's servers are read again next time.
            401 if access.by_code => {
                host::kv_delete(SERVERS_KEY);
                // Translators: "Refresh now" is the button on the plugin's page on the TV.
                return Err(t!("Plex rejected the sign-in at this server. Press Refresh now to check it again."));
            }
            401 => return Err(t!("Plex rejected the token. Copy a fresh X-Plex-Token from Plex Web.")),
            404 => return Err(sdk::wrong_server("Plex", &probe.base)),
            _ if !r.ok() => return Err(sdk::answered_error("Plex", &probe.base, r.status)),
            _ => {}
        }
        let (machine, name, version) = identity(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer from the server's root: {e}");
            sdk::wrong_server("Plex", &probe.base)
        })?;
        Ok(Server { machine, name, version, ..probe })
    }

    fn request(&self, path: &str) -> HttpRequest {
        HttpRequest::get(format!("{}{}", self.base, path))
            .header("X-Plex-Token", &self.token)
            .header("X-Plex-Client-Identifier", &self.client)
            .header("X-Plex-Product", "Lounge")
            .header("X-Plex-Version", env!("CARGO_PKG_VERSION"))
            .header("Accept", "application/json")
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_from("Plex", &self.base, &self.request(path))?;
        if !r.ok() {
            sdk::warn!("HTTP {} for {}", r.status, logged(path));
            return Err(sdk::answered_error("Plex", &self.base, r.status));
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer for {}: {e}", logged(path));
            sdk::unreadable("Plex", &self.base)
        })
    }

    /// A picture through the server's resizer, so a 4000 px poster arrives at TV size. The
    /// address carries no token: [`Server::sign`] gives the items theirs.
    fn image(&self, path: &str, width: u32, height: u32) -> String {
        format!("{}/photo/:/transcode?width={width}&height={height}&minSize=1&upscale=1&url={}", self.base, sdk::url_encode(path))
    }

    /// Whether this server, at any version, was found to take the token for pictures in a
    /// header. None where nothing was found for it.
    fn found_before(&self) -> Option<bool> {
        let mark = host::kv_get_string(HEADER_ART_KEY)?;
        let mut words = mark.split(' ');
        let how = words.next()?;
        (!self.machine.is_empty() && words.next() == Some(self.machine.as_str())).then_some(how == BY_HEADER)
    }

    /// Whether the TV can send the token with this server's pictures in a header. The server is
    /// asked for one of the pictures with no token and then with the token in a header, once
    /// and again after it changes version, and only a picture that the header alone brings
    /// counts. Any answer but that picture or a refusal of the sign-in decides nothing.
    fn gives_pictures_by_header(&self, items: &[Item]) -> bool {
        if self.machine.is_empty() || !host::lounge_at_least(PICTURE_HEADERS_SINCE) {
            return false;
        }
        let found = |how: &str| format!("{how} {} {}", self.machine, self.version);
        let marked = host::kv_get_string(HEADER_ART_KEY);
        if let Some(how) = [BY_HEADER, BY_ADDRESS].into_iter().find(|how| marked.as_deref() == Some(found(how).as_str())) {
            return how == BY_HEADER;
        }
        let before = self.found_before() == Some(true);
        let Some(picture) = items.iter().find_map(|item| item.poster.as_ref().or(item.thumbnail.as_ref())) else { return before };
        let is_picture = |r: &sdk::HttpResponse| r.ok() && r.header("content-type").is_some_and(|kind| kind.trim().starts_with("image/"));
        let undecided = |why: String| {
            sdk::info!("the server was not heard on how it takes the token for pictures ({why}), so they are asked for as before");
            before
        };
        // A server that gives its pictures to anyone here says nothing of the header by giving one.
        match host::fetch(&HttpRequest::get(picture)) {
            Ok(r) if is_picture(&r) => {
                sdk::info!("the server gives pictures here without a sign-in, so the token stays in the picture addresses");
                host::kv_set(HEADER_ART_KEY, found(BY_ADDRESS).as_bytes());
                return false;
            }
            Ok(_) => {}
            Err(why) => return undecided(why),
        }
        // Asked as the TV asks for a picture, with the token and nothing else.
        match host::fetch(&HttpRequest::get(picture).header("X-Plex-Token", &self.token)) {
            Ok(r) if is_picture(&r) => {
                host::kv_set(HEADER_ART_KEY, found(BY_HEADER).as_bytes());
                true
            }
            // Only a refusal of the sign-in says the header is not read. A picture that is
            // missing or a server in trouble says nothing of it.
            Ok(r) if matches!(r.status, 401 | 403) => {
                sdk::info!("the server refused a request for a picture with the token in a header (error {}), so the token stays in the picture addresses", r.status);
                host::kv_set(HEADER_ART_KEY, found(BY_ADDRESS).as_bytes());
                false
            }
            Ok(r) if r.ok() => undecided("it answered with something that is no picture".to_string()),
            Ok(r) => undecided(format!("it answered with error {}", r.status)),
            Err(why) => undecided(why),
        }
    }

    /// Gives each item's pictures the token: in a header for the TV to send, or else at the end
    /// of their addresses.
    fn sign(&self, items: &mut [Item], by_header: bool) {
        for item in items.iter_mut().filter(|item| item.poster.is_some() || item.thumbnail.is_some()) {
            if by_header {
                item.picture_headers.insert("X-Plex-Token".into(), self.token.clone());
                continue;
            }
            for picture in [&mut item.poster, &mut item.thumbnail].into_iter().flatten() {
                picture.push_str("&X-Plex-Token=");
                picture.push_str(&self.token);
            }
        }
    }

    /// Opens the item's page in the Plex app, or just the app when the server's identity is not known.
    fn open(&self, m: &Metadata) -> Action {
        if self.machine.is_empty() {
            return Action { launch: Some(APP_PACKAGE.into()), title: Some(m.title.clone()), ..Default::default() };
        }
        // The app takes a show's key after "tv/", and a season opens its show's page.
        let show = match m.kind.as_str() {
            "show" => Some(m.rating_key.as_str()),
            "season" => Some(m.parent_rating_key.as_deref().filter(|k| !k.is_empty()).unwrap_or(&m.rating_key)),
            _ => None,
        };
        let key = sdk::url_encode(&format!("/library/metadata/{}", show.unwrap_or(&m.rating_key)));
        let tv = if show.is_some() { "tv/" } else { "" };
        Action {
            view: Some(format!("plex://libraries/{}/unmatched/{tv}{key}", sdk::url_encode(&self.machine))),
            fallback_launch: Some(APP_PACKAGE.into()),
            title: Some(m.title.clone()),
            ..Default::default()
        }
    }

    fn pictures(&self, m: &Metadata) -> (Option<String>, Option<String>) {
        let is_episode = m.kind == "episode";
        let poster = if is_episode { m.grandparent_thumb.as_deref().or(m.parent_thumb.as_deref()) } else { m.thumb.as_deref() }.map(|p| self.image(p, 600, 900));
        let thumbnail = if is_episode { m.thumb.as_deref().or(m.grandparent_art.as_deref()) } else { m.art.as_deref() }.map(|p| self.image(p, 1280, 720));
        (poster, thumbnail)
    }

    fn resume_item(&self, m: &Metadata) -> Item {
        let is_episode = m.kind == "episode";
        let (poster, thumbnail) = self.pictures(m);
        let progress = match (m.view_offset, m.duration) {
            (Some(p), Some(d)) if d > 0 => Some((p as f32 / d as f32).clamp(0.0, 1.0)),
            _ => None,
        };
        m.told(Item {
            id: format!("resume:{}", m.rating_key),
            kind: ItemKind::Resume,
            title: if is_episode { m.grandparent_title.clone().unwrap_or_else(|| m.title.clone()) } else { m.title.clone() },
            subtitle: if is_episode { Some(m.title.clone()) } else { m.summary.as_deref().map(first_sentence) },
            season: if is_episode { m.parent_index.map(|n| n.to_string()) } else { None },
            episode: if is_episode { m.index.map(|n| n.to_string()) } else { None },
            duration_ms: m.duration,
            position_ms: m.view_offset,
            progress,
            last_used_ms: m.last_viewed_at.map(|s| s * 1000),
            poster,
            thumbnail,
            action: self.open(m),
            ..Default::default()
        })
    }

    fn recent_item(&self, m: &Metadata) -> Option<Item> {
        // A season goes by its number, which Lounge words. One without a number, as Specials is, keeps its name.
        let numbered = m.kind == "season" && m.index.is_some_and(|n| n > 0);
        let (title, subtitle) = match m.kind.as_str() {
            "movie" => (m.title.clone(), m.year.map(|y| y.to_string())),
            "show" => (m.title.clone(), m.year.map(|y| y.to_string())),
            "season" => (m.parent_title.clone().unwrap_or_else(|| m.title.clone()), (!numbered).then(|| m.title.clone())),
            "episode" => (m.grandparent_title.clone().unwrap_or_else(|| m.title.clone()), Some(m.title.clone())),
            _ => return None,
        };
        let (poster, thumbnail) = self.pictures(m);
        let poster = poster.or_else(|| m.parent_thumb.as_deref().or(m.thumb.as_deref()).map(|p| self.image(p, 600, 900)));
        Some(m.told(Item {
            id: format!("recent:{}", m.rating_key),
            duration_ms: m.duration.filter(|&d| d > 0 && matches!(m.kind.as_str(), "movie" | "episode")),
            kind: ItemKind::Program,
            title,
            subtitle,
            season: if m.kind == "episode" { m.parent_index } else { m.index.filter(|_| numbered) }.map(|n| n.to_string()),
            episode: if m.kind == "episode" { m.index.map(|n| n.to_string()) } else { None },
            added_ms: m.added_at.map(|s| s * 1000),
            poster,
            thumbnail,
            row: Some("recent".into()),
            action: self.open(m),
            ..Default::default()
        }))
    }
}

/// A path as the log names it: without its query, which may hold what someone searched for.
fn logged(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}

/// The machine identifier, friendly name and version from the server's root.
fn identity(body: &str) -> Result<(String, String, String), serde_json::Error> {
    let root: Container = serde_json::from_str(body)?;
    let c = root.media_container;
    Ok((c.machine_identifier.unwrap_or_default(), c.friendly_name.filter(|n| !n.is_empty()).unwrap_or_else(|| "Plex".into()), c.version.unwrap_or_default()))
}

fn first_sentence(s: &str) -> String {
    let end = s.find(". ").map(|i| i + 1).unwrap_or(s.len()).min(160);
    let cut = s.char_indices().take_while(|(i, _)| *i < end).map(|(i, c)| i + c.len_utf8()).last().unwrap_or(0);
    s[..cut].trim().to_string()
}

#[cfg(test)]
mod tests;
