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
        let server = Server { base: access.base, token: access.token, client: kept_client_id(), machine: String::new(), name: "Plex".into() };
        let mut failed = Vec::new();
        for key in &marked {
            let asked = server.request(&format!("/:/scrobble?key={}&identifier=com.plexapp.plugins.library", url_encode(key)));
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
        let server = Server { base: access.base, token: access.token, client: kept_client_id(), machine, name: "Plex".into() };
        let hubs: Container = server.get_json(&format!("/hubs/search?query={}&limit={}&includeCollections=0", url_encode(query), limit.clamp(1, 30)))?;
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
    format!("/library/sections/{}/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={size}", url_encode(&section.key))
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
        let probe = Server { base: access.base, token: access.token, client, machine: String::new(), name: "Plex".into() };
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
        let (machine, name) = identity(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer from the server's root: {e}");
            sdk::wrong_server("Plex", &probe.base)
        })?;
        Ok(Server { machine, name, ..probe })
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
            sdk::warn!("HTTP {} for {path}", r.status);
            return Err(sdk::answered_error("Plex", &self.base, r.status));
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable("Plex", &self.base)
        })
    }

    /// A picture through the server's resizer, so a 4000 px poster arrives at TV size.
    fn image(&self, path: &str, width: u32, height: u32) -> String {
        format!("{}/photo/:/transcode?width={width}&height={height}&minSize=1&upscale=1&url={}&X-Plex-Token={}", self.base, url_encode(path), self.token)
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
        let key = url_encode(&format!("/library/metadata/{}", show.unwrap_or(&m.rating_key)));
        let tv = if show.is_some() { "tv/" } else { "" };
        Action {
            view: Some(format!("plex://libraries/{}/unmatched/{tv}{key}", url_encode(&self.machine))),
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

/// The machine identifier and friendly name from the server's root.
fn identity(body: &str) -> Result<(String, String), serde_json::Error> {
    let root: Container = serde_json::from_str(body)?;
    let c = root.media_container;
    Ok((c.machine_identifier.unwrap_or_default(), c.friendly_name.filter(|n| !n.is_empty()).unwrap_or_else(|| "Plex".into())))
}

fn first_sentence(s: &str) -> String {
    let end = s.find(". ").map(|i| i + 1).unwrap_or(s.len()).min(160);
    let cut = s.char_indices().take_while(|(i, _)| *i < end).map(|(i, c)| i + c.len_utf8()).last().unwrap_or(0);
    s[..cut].trim().to_string()
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        Server { base: "http://plex:32400".into(), token: "tok".into(), client: "lounge-1".into(), machine: "abc".into(), name: "Den".into() }
    }

    /// A TV with the server's address and a pasted token, which needs no sign-in at plex.tv.
    fn with_token() -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<Plex>();
        tv.set("server", "http://plex:32400").set("token", "tok").at(1_760_900_000_000);
        tv
    }

    #[test]
    fn a_mark_is_passed_to_the_server_as_watched() {
        use sdk::Plugin;
        let tv = with_token();
        tv.keep(TILES_FROM_KEY, "http://plex:32400");
        let word = |what: Deed, item: &str| Told { what, item: item.into() };
        // A hide and a mark on a recently added tile ask nothing of the server.
        assert_eq!(Plex::told(&[word(Deed::Hidden, "resume:1201"), word(Deed::Watched, "recent:77"), word(Deed::Shown, "resume:1201")]), Ok(()));
        assert!(tv.requests().is_empty());

        let scrobble = |key: &str| format!("http://plex:32400/:/scrobble?key={key}&identifier=com.plexapp.plugins.library");
        tv.answer(&scrobble("1201"), "");
        tv.answer_with("GET", &scrobble("1300"), sdk::HttpResponse { status: 401, ..Default::default() });
        // Each is tried, and the one the server refuses is named.
        let said = Plex::told(&[word(Deed::Watched, "resume:1300"), word(Deed::Watched, "resume:1201")]).unwrap_err();
        assert_eq!(said, "Plex did not mark everything as watched: HTTP 401 for 1300");
        let asked = tv.requests();
        assert_eq!(asked.iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [scrobble("1300"), scrobble("1201")]);
        // The token goes in a header and in no address, and no other server is asked.
        assert!(asked.iter().all(|r| r.headers.get("X-Plex-Token").map(String::as_str) == Some("tok") && !r.url.contains("tok")));
        assert!(tv.logs().iter().any(|line| line == "info: marked 1 of 2 as watched on the server"), "{:?}", tv.logs());
        drop(tv);

        // With no sign-in settled by a refresh, nothing is sent and none is started.
        let tv = sdk::testing::Host::of::<Plex>();
        tv.set("server", "http://plex:32400");
        assert!(Plex::told(&[word(Deed::Watched, "resume:1201")]).unwrap_err().contains("no sign-in in use"));
        assert!(tv.requests().is_empty());
        drop(tv);

        // Tiles from the server the settings named before are not marked on the one named now.
        let tv = with_token();
        tv.keep(TILES_FROM_KEY, "http://old:32400");
        assert!(Plex::told(&[word(Deed::Watched, "resume:1201")]).unwrap_err().contains("not from the server"));
        assert!(tv.requests().is_empty());
        assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://old:32400".as_slice()));
        drop(tv);

        // Before any refresh has noted where the tiles are from, the log says the mark is dropped.
        let tv = with_token();
        let said = Plex::told(&[word(Deed::Watched, "resume:1201")]).unwrap_err();
        assert!(said.contains("before the first refresh is not passed on"), "{said}");
        assert!(tv.requests().is_empty());
    }

    #[test]
    fn a_refresh_that_fails_after_reaching_a_new_server_leaves_marks_with_the_old_one() {
        use sdk::Plugin;
        let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
        let failed = sdk::HttpResponse { status: 500, ..Default::default() };
        // The address has just changed from the old server to this one.
        let moved = |deck: Result<&str, ()>, sections: Result<&str, ()>| {
            let tv = with_token();
            tv.keep(TILES_FROM_KEY, "http://old:32400");
            tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
            match deck {
                Ok(body) => tv.answer("http://plex:32400/library/onDeck", body),
                Err(()) => tv.answer_with("GET", "http://plex:32400/library/onDeck", failed.clone()),
            };
            match sections {
                Ok(body) => tv.answer("http://plex:32400/library/sections", body),
                Err(()) => tv.answer_with("GET", "http://plex:32400/library/sections", failed.clone()),
            };
            tv
        };

        let tv = moved(Err(()), Ok(r#"{"MediaContainer": {}}"#));
        assert!(Plex::refresh(&ctx).is_err());
        // The home still shows the old server's tiles, so a mark on one is not sent to the new server.
        assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://old:32400".as_slice()));
        assert!(Plex::told(&[Told { what: Deed::Watched, item: "resume:1201".into() }]).unwrap_err().contains("not from the server"));
        assert!(!tv.requests().iter().any(|r| r.url.contains("scrobble")));
        drop(tv);

        // The same holds when the list of libraries fails.
        let tv = moved(Ok(ON_DECK), Err(()));
        assert!(Plex::refresh(&ctx).is_err());
        assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://old:32400".as_slice()));
        drop(tv);

        // A refresh that returns its items names the new server.
        let tv = moved(Ok(ON_DECK), Ok(r#"{"MediaContainer": {}}"#));
        assert_eq!(Plex::refresh(&ctx).unwrap().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["resume:1201"]);
        assert_eq!(tv.kept(TILES_FROM_KEY).as_deref(), Some(b"http://plex:32400".as_slice()));
    }

    const FOUND: &str = r#"{"MediaContainer": {"Hub": [{"type": "movie", "Metadata": [{"ratingKey": "9", "type": "movie", "title": "Nosferatu", "year": 1922}]}]}}"#;

    fn search_at(query: &str) -> String {
        format!("http://plex:32400/hubs/search?query={query}&limit=10&includeCollections=0")
    }

    #[test]
    fn a_search_is_one_request_with_the_kept_sign_in() {
        use sdk::Plugin;
        let tv = with_token();
        tv.answer(&search_at("nos"), FOUND);
        // Before any refresh the server's identity is unknown, so the result opens the app.
        let found = Plex::search("nos", 10).unwrap();
        assert_eq!(tv.requests().iter().map(|r| r.url.clone()).collect::<Vec<_>>(), [search_at("nos")]);
        assert_eq!((found[0].action.view.as_deref(), found[0].action.launch.as_deref()), (None, Some(APP_PACKAGE)));
        // After a refresh of this server the result opens the item on it.
        tv.keep(TILES_FROM_KEY, "http://plex:32400").keep(MACHINE_KEY, "abc");
        assert_eq!(Plex::search("nos", 10).unwrap()[0].action.view.as_deref(), Some("plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F9"));
        // A machine noted for another server is not used.
        tv.keep(TILES_FROM_KEY, "http://old:32400");
        assert_eq!(Plex::search("nos", 10).unwrap()[0].action.view, None);
        drop(tv);

        // A token from a sign-in that the server turns away is left for the refresh to deal with.
        let tv = sdk::testing::Host::of::<Plex>();
        tv.set("server", "http://192.168.0.10:32400").at(1_760_900_000_000);
        let servers = servers_in(RESOURCES).unwrap();
        tv.keep(SERVERS_KEY, serde_json::to_string(&servers).unwrap()).keep(ACCOUNT_KEY, "account-token");
        tv.answer_with("GET", "http://192.168.0.10:32400/hubs/search?query=nos&limit=10&includeCollections=0", sdk::HttpResponse { status: 401, ..Default::default() });
        assert!(Plex::search("nos", 10).is_err());
        assert_eq!(tv.requests().len(), 1);
        assert_eq!(tv.requests()[0].headers.get("X-Plex-Token").map(String::as_str), Some("nas-token"));
        assert!(tv.kept(SERVERS_KEY).is_some() && tv.kept(ACCOUNT_KEY).is_some() && tv.kept(CLIENT_KEY).is_none());
    }

    #[test]
    fn the_server_is_told_this_tv_s_own_id() {
        use sdk::Plugin;
        let tv = with_token();
        tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
        tv.answer("http://plex:32400/library/onDeck", ON_DECK);
        tv.answer("http://plex:32400/library/sections", r#"{"MediaContainer": {}}"#);
        Plex::refresh(&RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() }).unwrap();
        let id = String::from_utf8(tv.kept(CLIENT_KEY).unwrap()).unwrap();
        assert_eq!(id, format!("lounge-{:x}", 1_760_900_000_000_i64));
        assert_eq!(tv.kept(MACHINE_KEY).as_deref(), Some(b"abc".as_slice()));
        // A mark and a search send the same id, and write nothing.
        tv.answer("http://plex:32400/:/scrobble?key=1201&identifier=com.plexapp.plugins.library", "");
        tv.answer(&search_at("nos"), FOUND);
        Plex::told(&[Told { what: Deed::Watched, item: "resume:1201".into() }]).unwrap();
        Plex::search("nos", 10).unwrap();
        assert!(tv.requests().iter().all(|r| r.headers.get("X-Plex-Client-Identifier") == Some(&id)), "{:?}", tv.requests());
        assert_eq!(tv.kept(CLIENT_KEY).as_deref(), Some(id.as_bytes()));
    }

    #[test]
    fn library_names_that_match_nothing_fall_back_and_say_so_in_the_log() {
        use sdk::Plugin;
        let recent = |key: &str| format!("http://plex:32400/library/sections/{key}/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={}", if key == "1" { RECENT_EPISODES } else { RECENT });
        let serve = |libraries: &str| {
            let tv = with_token();
            tv.set("libraries", libraries);
            tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
            tv.answer("http://plex:32400/library/onDeck", ON_DECK);
            tv.answer("http://plex:32400/library/sections", r#"{"MediaContainer": {"Directory": [{"key": "1", "title": "Émissions", "type": "show"}, {"key": "3", "title": "Films", "type": "movie"}, {"key": "4", "title": "Music", "type": "artist"}]}}"#);
            tv.answer(&recent("1"), r#"{"MediaContainer": {}}"#);
            tv.answer(&recent("3"), r#"{"MediaContainer": {}}"#);
            tv
        };
        let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
        let asked = |tv: &sdk::testing::Host| tv.requests().iter().filter(|r| r.url.contains("recentlyAdded")).count();
        let warned = |tv: &sdk::testing::Host| tv.logs().into_iter().filter(|l| l.starts_with("warn:")).collect::<Vec<_>>();

        // A name that matches nothing still brings the home up to date, from every library.
        let tv = serve("Movies");
        assert_eq!(Plex::refresh(&ctx).unwrap()[0].id, "resume:1201");
        assert_eq!(asked(&tv), 2);
        assert_eq!(warned(&tv), ["warn: no movie or TV library is called Movies, so every one is used; the server has Émissions, Films"]);
        drop(tv);

        // Case does not matter for any letter, and a name that matches nothing beside one that does is named.
        let tv = serve("émissions, Movies");
        Plex::refresh(&ctx).unwrap();
        assert_eq!(asked(&tv), 1);
        assert_eq!(warned(&tv), ["warn: no movie or TV library is called Movies, so those are left out; the server has Émissions, Films"]);
        drop(tv);

        let tv = serve("ÉMISSIONS");
        Plex::refresh(&ctx).unwrap();
        assert_eq!((asked(&tv), warned(&tv).len()), (1, 0));
    }

    #[test]
    fn several_libraries_each_have_a_row_and_one_keeps_the_row_it_had() {
        use sdk::Plugin;
        let added = |key: u32, title: &str, at: i64| format!(r#"{{"ratingKey": "{key}", "type": "movie", "title": "{title}", "year": 1950, "addedAt": {at}, "thumb": "/library/metadata/{key}/thumb/1"}}"#);
        let listed = |films: &[String]| format!(r#"{{"MediaContainer": {{"Metadata": [{}]}}}}"#, films.join(","));
        let recent = |section: &str| format!("http://plex:32400/library/sections/{section}/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={RECENT}");
        let serve = |sections: &str| {
            let tv = with_token();
            tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
            tv.answer("http://plex:32400/library/onDeck", r#"{"MediaContainer": {}}"#);
            tv.answer("http://plex:32400/library/sections", sections);
            tv.answer(&recent("1"), &listed(&[added(10, "Laura", 1_760_800_000), added(11, "Gilda", 1_760_700_000)]));
            tv.answer(&recent("2"), &listed(&[added(20, "Bambi", 1_760_850_000)]));
            tv
        };
        let ctx = RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() };
        let placed = |items: &[Item]| items.iter().map(|i| (i.id.clone(), i.title.clone(), i.row.clone())).collect::<Vec<_>>();
        let row = |id: &str| Some(id.to_string());

        // Music is no library of films or shows, so two are left and each has a row.
        let tv = serve(r#"{"MediaContainer": {"Directory": [{"key": "1", "title": "Films", "type": "movie"}, {"key": "2", "title": "Kids", "type": "movie"}, {"key": "3", "title": "Music", "type": "artist"}]}}"#);
        let items = Plex::refresh(&ctx).unwrap();
        assert_eq!(
            placed(&items),
            [
                ("library:1".into(), "Recently added in Films on Plex".into(), None),
                ("library:2".into(), "Recently added in Kids on Plex".into(), None),
                ("recent:10".into(), "Laura".into(), row("library:1")),
                ("recent:11".into(), "Gilda".into(), row("library:1")),
                ("recent:20".into(), "Bambi".into(), row("library:2")),
            ]
        );
        assert!(items[..2].iter().all(|i| i.kind == ItemKind::Row && i.row_style == Some(RowStyle::Poster)));
        assert_eq!(tv.requests().len(), 5);
        drop(tv);

        // One library of films is the row the manifest names, newest first.
        let tv = serve(r#"{"MediaContainer": {"Directory": [{"key": "1", "title": "Films", "type": "movie"}, {"key": "3", "title": "Music", "type": "artist"}]}}"#);
        assert_eq!(placed(&Plex::refresh(&ctx).unwrap()), [("recent:10".into(), "Laura".into(), row("recent")), ("recent:11".into(), "Gilda".into(), row("recent"))]);
        drop(tv);

        // A heading keeps to its length in every language whatever the library is called, and an id to its letters.
        for lang in ["en", "cs", "de", "es", "fil", "fr", "hu", "id", "it", "nl", "pl", "pt-BR", "pt-PT", "ro", "tr"] {
            let heading = sdk::words::in_language(lang, &[<Plex as sdk::Plugin>::locales()], || library_title(&"Extraordinarily long library name ".repeat(3)));
            assert!(heading.chars().count() <= 60 && heading.contains('…'), "{lang}: {heading}");
        }
        assert_eq!(library_row("12/..?x y"), "library:12xy");
    }

    const ON_DECK: &str = r#"{"MediaContainer": {"size": 1, "Metadata": [{
        "ratingKey": "1201", "type": "episode", "title": "Honeydew", "grandparentTitle": "The Bear", "parentIndex": 2, "index": 4,
        "duration": 1800000, "viewOffset": 900000, "lastViewedAt": 1760800000, "thumb": "/library/metadata/1201/thumb/1", "grandparentThumb": "/library/metadata/1100/thumb/1", "grandparentArt": "/library/metadata/1100/art/1"
    }]}}"#;

    /// What plex.tv lists for an account: its own server, a friend's, and a player.
    const RESOURCES: &str = r#"[
        {"name": "Living room TV", "product": "Plex for Android (TV)", "provides": "client,player", "accessToken": null, "owned": true, "connections": []},
        {"name": "Cabin", "product": "Plex Media Server", "provides": "server", "accessToken": "cabin-token", "owned": false, "httpsRequired": true, "connections": [
            {"protocol": "https", "address": "203.0.113.20", "port": 32400, "uri": "https://203-0-113-20.ffee0011.plex.direct:32400", "local": false, "relay": false, "IPv6": false}]},
        {"name": "Office NAS", "product": "Plex Media Server", "provides": "server", "publicAddress": "203.0.113.7", "accessToken": "nas-token", "owned": true, "httpsRequired": false, "connections": [
            {"protocol": "https", "address": "192.168.0.10", "port": 32400, "uri": "https://192-168-0-10.0123abcd.plex.direct:32400", "local": true, "relay": false, "IPv6": false},
            {"protocol": "https", "address": "203.0.113.7", "port": 32400, "uri": "https://203-0-113-7.0123abcd.plex.direct:32400", "local": false, "relay": false, "IPv6": false},
            {"protocol": "https", "address": "198.51.100.9", "port": 8443, "uri": "https://198-51-100-9.0123abcd.plex.direct:8443", "local": false, "relay": true, "IPv6": false}]}
    ]"#;

    #[test]
    fn a_sign_in_code_is_shown_until_it_is_entered() {
        let waiting: PinAnswer = serde_json::from_str(
            r#"{"id": 479540091, "code": "25Q4", "product": "Lounge", "trusted": false, "qr": "https://plex.tv/api/v2/pins/qr/25Q4", "clientIdentifier": "lounge-1", "location": {"code": "AU"},
                "expiresIn": 899, "createdAt": "2026-11-09T21:03:22Z", "expiresAt": "2026-11-09T21:18:22Z", "authToken": null, "newRegistration": null}"#,
        )
        .unwrap();
        assert_eq!((waiting.id, waiting.code.as_str(), waiting.expires_in, waiting.auth_token.as_deref()), (479540091, "25Q4", Some(899), None));
        let pin = Pin { id: waiting.id, code: waiting.code, expires_ms: 0 };
        assert_eq!(instruction(&pin), "Sign in: on your phone open plex.tv/link and enter 25Q4, then press Refresh now here.");
        let entered: PinAnswer = serde_json::from_str(r#"{"id": 479540091, "code": "25Q4", "authToken": "account-token"}"#).unwrap();
        assert_eq!(entered.auth_token.as_deref(), Some("account-token"));
    }

    #[test]
    fn the_account_s_servers_say_which_address_to_enter() {
        let servers = servers_in(RESOURCES).unwrap();
        // The account's own server first; the player is no server.
        assert_eq!(servers.iter().map(|s| (s.name.as_str(), s.owned)).collect::<Vec<_>>(), [("Office NAS", true), ("Cabin", false)]);
        assert_eq!(servers[0].connections.len(), 3);
        // At home the plain address is short enough to type; a server that insists on HTTPS, or
        // one elsewhere, is entered by its plex.direct name.
        assert_eq!(address_to_enter(&servers[0]).as_deref(), Some("http://192.168.0.10:32400"));
        assert_eq!(address_to_enter(&servers[1]).as_deref(), Some("https://203-0-113-20.ffee0011.plex.direct:32400"));
        let strict = Found { https_required: true, ..servers[0].clone() };
        assert_eq!(address_to_enter(&strict).as_deref(), Some("https://192-168-0-10.0123abcd.plex.direct:32400"));
        assert_eq!(
            where_servers_are(&servers),
            "Signed in to Plex. Now enter your server's address in the plugin's settings: Office NAS is at http://192.168.0.10:32400, Cabin is at https://203-0-113-20.ffee0011.plex.direct:32400."
        );
        assert!(where_servers_are(&[]).starts_with("Signed in to Plex, but this account has no server."));
        // Older answers give flags and ports as text.
        let texty = servers_in(r#"[{"name": "Den", "provides": "server", "accessToken": "t", "owned": "1", "connections": [{"address": "10.0.0.2", "port": "32400", "uri": "", "local": "1", "relay": "0"}]}]"#).unwrap();
        assert_eq!((texty[0].owned, texty[0].connections[0].port, texty[0].connections[0].local, texty[0].connections[0].relay), (true, 32400, true, false));
        assert!(servers_in("{}").is_err());
    }

    #[test]
    fn a_server_s_token_only_goes_where_plex_says_that_server_is() {
        let servers = servers_in(RESOURCES).unwrap();
        assert_eq!(token_for(&servers, "http://192.168.0.10:32400").as_deref(), Some("nas-token"));
        assert_eq!(token_for(&servers, "https://192-168-0-10.0123ABCD.plex.direct:32400").as_deref(), Some("nas-token"));
        assert_eq!(token_for(&servers, "https://203-0-113-20.ffee0011.plex.direct:32400").as_deref(), Some("cabin-token"));
        // Another address or port gets nothing, and neither does a relay by its bare address.
        assert_eq!(token_for(&servers, "http://192.168.0.11:32400"), None);
        assert_eq!(token_for(&servers, "http://192.168.0.10:8080"), None);
        assert_eq!(token_for(&servers, "http://192.168.0.10"), None);
        assert_eq!(token_for(&servers, "https://192-168-0-10.0123abcd.plex.direct:8080"), None);
        assert_eq!(token_for(&servers, "http://198.51.100.9:8443"), None);
        // Someone else's server is known by its public address or its name, never by an address
        // on their home network, which this home has too.
        assert_eq!(token_for(&servers, "http://203.0.113.20:32400").as_deref(), Some("cabin-token"));
        let friend = Found { name: "Friend".into(), token: "friend-token".into(), owned: false, https_required: false, connections: vec![Connection { address: "192.168.1.10".into(), port: 32400, uri: "https://192-168-1-10.aa11.plex.direct:32400".into(), local: true, relay: false }] };
        assert_eq!(token_for(std::slice::from_ref(&friend), "http://192.168.1.10:32400"), None);
        assert_eq!(token_for(std::slice::from_ref(&friend), "https://192-168-1-10.aa11.plex.direct:32400").as_deref(), Some("friend-token"));
        assert_eq!(address_to_enter(&friend), None);
        assert_eq!((port_of("http://[fd00::5]/x"), port_of("https://[fd00::5]:32400"), port_of("https://plex.example"), port_of("plex.example")), (Some(80), Some(32400), Some(443), None));
        assert_eq!(token_for(&servers, "https://198-51-100-9.0123abcd.plex.direct:8443").as_deref(), Some("nas-token"));
        let said = unknown_address(&servers, "http://192.168.0.11:32400");
        assert!(said.starts_with("Plex knows no server of yours at 192.168.0.11:32400."), "{said}");
        assert!(said.ends_with("Office NAS is at http://192.168.0.10:32400, Cabin is at https://203-0-113-20.ffee0011.plex.direct:32400."), "{said}");
    }

    #[test]
    fn the_plugin_can_be_turned_on_with_nothing_filled_in() {
        let m = <Plex as sdk::Plugin>::manifest();
        assert!(m.validate().is_ok());
        assert!(m.settings.iter().all(|s| !s.required));
        assert_eq!(m.fetch_hosts, ["$server", "plex.tv"]);
        assert_eq!(m.for_apps, [APP_PACKAGE]);
    }

    #[test]
    fn a_show_s_new_episodes_share_one_tile() {
        use sdk::Plugin;
        let episode = |key: u32, show: (u32, &str), season: (u32, u32), number: u32, at: i64, seen: u32| {
            format!(
                r#"{{"ratingKey": "{key}", "type": "episode", "title": "Episode {number}", "grandparentTitle": "{}", "grandparentRatingKey": "{}", "parentTitle": "Season {}", "parentRatingKey": "{}",
                    "parentIndex": {}, "index": {number}, "addedAt": {at}, "viewCount": {seen}, "thumb": "/e{key}", "parentThumb": "/s{}", "grandparentThumb": "/g{}", "grandparentArt": "/a{}"}}"#,
                show.1, show.0, season.1, season.0, season.1, season.0, show.0, show.0
            )
        };
        let (arcane, bear, shogun) = ((100, "Arcane"), (200, "The Bear"), (300, "Shogun"));
        let listed = [
            episode(105, arcane, (120, 2), 5, 1_760_850_000, 0),
            episode(104, arcane, (120, 2), 4, 1_760_850_000, 0),
            episode(301, shogun, (310, 1), 1, 1_760_840_000, 0),
            episode(103, arcane, (120, 2), 3, 1_760_830_000, 0),
            episode(202, bear, (220, 2), 1, 1_760_820_000, 0),
            episode(201, bear, (210, 1), 8, 1_760_810_000, 1),
            r#"{"ratingKey": "410", "type": "season", "title": "Season 4", "parentTitle": "Slow Horses", "addedAt": 1760800000, "thumb": "/s410"}"#.to_string(),
        ];
        let tv = with_token();
        tv.answer("http://plex:32400/", r#"{"MediaContainer": {"machineIdentifier": "abc", "friendlyName": "Den"}}"#);
        tv.answer("http://plex:32400/library/onDeck", r#"{"MediaContainer": {}}"#);
        tv.answer("http://plex:32400/library/sections", r#"{"MediaContainer": {"Directory": [{"key": "2", "title": "TV Shows", "type": "show"}]}}"#);
        // A library of shows is asked for more, since several of its answers become one tile.
        tv.answer(
            &format!("http://plex:32400/library/sections/2/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={RECENT_EPISODES}"),
            &format!(r#"{{"MediaContainer": {{"Metadata": [{}]}}}}"#, listed.join(",")),
        );
        let items = Plex::refresh(&RefreshContext { now_ms: 1_760_900_000_000, ..Default::default() }).unwrap();
        let shown: Vec<(&str, &str, Option<&str>, bool)> = items.iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref(), i.is_new)).collect();
        // A season is given by its number, for Lounge to word, and one the server gives without a number by its name.
        assert_eq!(items.iter().map(|i| (i.season.as_deref(), i.episode.as_deref())).collect::<Vec<_>>(), [(Some("2"), None), (Some("1"), Some("1")), (None, None), (None, None)]);
        assert_eq!(
            shown,
            [
                // Three episodes of one season are that season, where the newest of them stood.
                ("recent:120", "Arcane", None, true),
                // One episode alone is itself.
                ("recent:301", "Shogun", Some("Episode 1"), true),
                // Episodes of two seasons are the show, and one of them watched takes the badge away.
                ("recent:200", "The Bear", None, false),
                ("recent:410", "Slow Horses", Some("Season 4"), true),
            ]
        );
        // The season's tile carries its poster and opens its show's page, as the show's tile does. An episode opens its own.
        let opens: Vec<&str> = items.iter().filter_map(|i| i.action.view.as_deref()).collect();
        assert_eq!(
            opens,
            [
                "plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F100",
                "plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F301",
                "plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F200",
                // A season that names no show is all there is to ask for.
                "plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F410",
            ]
        );
        assert!(items[0].poster.as_deref().is_some_and(|p| p.contains("%2Fs120")), "{:?}", items[0].poster);
        assert_eq!(items[0].added_ms, Some(1_760_850_000_000));
        assert!(items[2].poster.as_deref().is_some_and(|p| p.contains("%2Fg200")));
    }

    #[test]
    fn episodes_that_name_no_show_to_open_leave_the_newest() {
        let c: Container = serde_json::from_str(
            r#"{"MediaContainer": {"Metadata": [
            {"ratingKey": "2", "type": "episode", "title": "Two", "grandparentTitle": "Patience", "addedAt": 1760000100},
            {"ratingKey": "1", "type": "episode", "title": "One", "grandparentTitle": "Patience", "addedAt": 1760000000},
            {"ratingKey": "9", "type": "movie", "title": "Charade"}
        ]}}"#,
        )
        .unwrap();
        let kept: Vec<String> = gathered(c.media_container.metadata).into_iter().map(|m| m.rating_key).collect();
        assert_eq!(kept, ["2", "9"]);
    }

    #[test]
    fn recently_added_comes_from_the_movie_and_tv_libraries_named() {
        let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Directory": [
            {"key": "1", "title": "Films", "type": "movie"},
            {"key": "2", "title": "Music", "type": "artist"},
            {"key": "3", "title": "TV Shows", "type": "show"},
            {"key": "4", "title": "Photos", "type": "photo"}
        ]}}"#)
        .unwrap();
        let keys = |wanted: &[&str]| -> Vec<String> {
            let wanted: Vec<String> = wanted.iter().map(|w| w.to_string()).collect();
            video_sections(&c.media_container.directory, &wanted).iter().map(|s| s.key.clone()).collect()
        };
        assert_eq!(keys(&[]), vec!["1", "3"]);
        assert_eq!(keys(&["tv shows"]), vec!["3"]);
        assert!(keys(&["Music"]).is_empty());
    }

    #[test]
    fn undated_next_episodes_keep_their_place_on_deck() {
        let mut deck: Vec<Item> = [None, Some(900), None, None, Some(500), None].into_iter().map(|t| Item { last_used_ms: t, ..Default::default() }).collect();
        date_in_order(&mut deck);
        assert_eq!(deck.iter().map(|i| i.last_used_ms).collect::<Vec<_>>(), [Some(901), Some(900), Some(899), Some(898), Some(500), Some(499)]);
        let mut none = vec![Item::default()];
        date_in_order(&mut none);
        assert_eq!(none[0].last_used_ms, None);
    }

    #[test]
    fn on_deck_becomes_a_resume_point() {
        let c: Container = serde_json::from_str(ON_DECK).unwrap();
        let item = server().resume_item(&c.media_container.metadata[0]);
        assert_eq!(item.kind, ItemKind::Resume);
        assert_eq!(item.title, "The Bear");
        assert_eq!(item.subtitle.as_deref(), Some("Honeydew"));
        assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("2"), Some("4")));
        assert_eq!(item.progress, Some(0.5));
        assert_eq!(item.last_used_ms, Some(1760800000000));
        assert!(item.poster.unwrap().contains("url=%2Flibrary%2Fmetadata%2F1100%2Fthumb%2F1&X-Plex-Token=tok"));
        assert!(item.thumbnail.unwrap().contains("width=1280"));
        assert_eq!(item.action.view.as_deref(), Some("plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F1201"));
        assert_eq!(item.action.fallback_launch.as_deref(), Some(APP_PACKAGE));
    }

    #[test]
    fn recently_added_handles_every_type() {
        let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Metadata": [
            {"ratingKey": "1", "type": "movie", "title": "Charade", "year": 1963, "thumb": "/t1", "art": "/a1", "addedAt": 1760000000, "duration": 6780000,
             "summary": "A widow is chased through Paris.", "Genre": [{"tag": "Comedy"}, {"tag": "Mystery"}]},
            {"ratingKey": "2", "type": "season", "title": "Season 2", "parentTitle": "The Bear", "parentRatingKey": "20", "thumb": "/t2", "parentThumb": "/pt2"},
            {"ratingKey": "3", "type": "artist", "title": "Someone"}
        ]}}"#).unwrap();
        let s = server();
        let items: Vec<Item> = c.media_container.metadata.iter().filter_map(|m| s.recent_item(m)).collect();
        assert_eq!(items.len(), 2);
        assert_eq!((items[0].title.as_str(), items[0].subtitle.as_deref()), ("Charade", Some("1963")));
        assert_eq!(items[0].added_ms, Some(1760000000000));
        // What no tile draws goes with it, for questions about it.
        assert_eq!((items[0].year, items[0].duration_ms, items[0].summary.as_deref()), (Some(1963), Some(6_780_000), Some("A widow is chased through Paris.")));
        assert_eq!(items[0].genres, ["Comedy", "Mystery"]);
        assert_eq!((items[1].year, items[1].genres.len(), items[1].summary.as_deref()), (None, 0, None));
        assert_eq!((items[1].title.as_str(), items[1].subtitle.as_deref()), ("The Bear", Some("Season 2")));
        assert!(items[1].poster.is_some());
        assert_eq!(items[0].action.view.as_deref(), Some("plex://libraries/abc/unmatched/%2Flibrary%2Fmetadata%2F1"));
        assert_eq!(items[1].action.view.as_deref(), Some("plex://libraries/abc/unmatched/tv/%2Flibrary%2Fmetadata%2F20"));
    }

    #[test]
    fn a_new_season_with_episodes_watched_loses_its_new_badge() {
        let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Metadata": [
            {"ratingKey": "2", "type": "season", "title": "Season 2", "parentTitle": "The Bear", "addedAt": 1760000000, "leafCount": 10, "viewedLeafCount": 10},
            {"ratingKey": "5", "type": "season", "title": "Season 1", "parentTitle": "Shogun", "addedAt": 1760000000, "leafCount": 10, "viewedLeafCount": 0},
            {"ratingKey": "1", "type": "movie", "title": "Charade", "addedAt": 1760000000, "viewCount": 1},
            {"ratingKey": "6", "type": "movie", "title": "Nosferatu", "addedAt": 1760000000}
        ]}}"#).unwrap();
        let now = 1_760_000_000_000 + 86_400_000;
        let new: Vec<bool> = c.media_container.metadata.iter().map(|m| m.is_new(now)).collect();
        assert_eq!(new, [false, true, false, true]);
        assert!(!c.media_container.metadata[3].is_new(now + 7 * 86_400_000));
    }

    #[test]
    fn the_name_comes_from_the_root_not_identity() {
        let root = r#"{"MediaContainer": {"size": 25, "allowSync": true, "friendlyName": "Den", "machineIdentifier": "abc123", "version": "1.41.0", "Directory": [{"key": "library", "title": "library"}]}}"#;
        assert_eq!(identity(root).unwrap(), ("abc123".to_string(), "Den".to_string()));
        let identity_only = r#"{"MediaContainer": {"size": 0, "claimed": true, "machineIdentifier": "abc123", "version": "1.41.0"}}"#;
        assert_eq!(identity(identity_only).unwrap().1, "Plex");
        assert!(identity("<html>").is_err());
    }

    #[test]
    fn hubs_search_flattens_the_useful_hubs() {
        let c: Container = serde_json::from_str(r#"{"MediaContainer": {"Hub": [
            {"type": "movie", "Metadata": [{"ratingKey": "9", "type": "movie", "title": "Nosferatu", "year": 1922}]},
            {"type": "actor", "Metadata": [{"ratingKey": "10", "type": "person", "title": "Max"}]}
        ]}}"#).unwrap();
        let s = server();
        let found: Vec<Item> = c.media_container.hub.iter().filter(|h| matches!(h.kind.as_str(), "movie" | "show" | "episode")).flat_map(|h| h.metadata.iter().filter_map(|m| s.recent_item(m))).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Nosferatu");
    }
}
