//! Kodi: what is part-way through, the next episode of each show, what was added lately and
//! Live TV, read from Kodi's library over JSON-RPC. Selecting something tells Kodi to play it,
//! and then brings Kodi to the front on this TV, or leaves it be if Kodi is a box across the room.
//! Something marked as watched in Lounge is marked as watched in Kodi's library at the next
//! refresh that reaches Kodi, unless Kodi shows it was watched some more since its tile was
//! published.
use lounge_plugin_sdk::{self as sdk, host, redact_url, t, tc, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Told};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub struct Kodi;

const DEFAULT_APP: &str = "org.xbmc.kodi";
/// What was marked as watched and waits for a refresh to set it in Kodi. Only `told` writes it.
const MARKED_KEY: &str = "marked";
/// The marks a refresh has dealt with. Only a refresh writes it.
const SETTLED_KEY: &str = "settled";
/// What the last refresh to finish published to continue, and from which Kodi. Only a refresh
/// writes it.
const PUBLISHED_KEY: &str = "published";
/// Most marks remembered.
const MARKS_KEPT: usize = 50;
/// Most marks sent to Kodi in one refresh, so the rest of the refresh keeps its fetches.
const MARKS_SENT: usize = 5;

/// One thing marked as watched: its item id, when, the Kodi its tile came from, and what that
/// Kodi said of it when the tile was published.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Mark {
    item: String,
    at_ms: i64,
    server: String,
    lastplayed: Option<String>,
    position: f64,
}

/// The things to continue a refresh published, and the Kodi they came from.
#[derive(Serialize, Deserialize, PartialEq, Debug, Default)]
struct Published {
    server: String,
    places: Vec<Place>,
}

/// A thing to continue as Kodi gave it: its `lastplayed` text untouched and where it resumes.
#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct Place {
    item: String,
    lastplayed: Option<String>,
    position: f64,
}

impl Place {
    fn of(what: &str, id: u64, lastplayed: &Option<String>, resume: Resume) -> Place {
        Place { item: format!("{what}:{id}"), lastplayed: lastplayed.clone(), position: resume.position }
    }
}

/// Shows whose next episode is looked up, one request each.
const UP_NEXT_SHOWS: usize = 12;
const RECENT: usize = 20;
const IN_PROGRESS: usize = 30;

/// The error for a call Kodi answers with an error of its own.
fn turned_down() -> String {
    t!("Kodi turned down the plugin's request. Check that Kodi is up to date, then try again.")
}

/// The error for a tile whose action this version of the plugin does not know.
fn out_of_date() -> String {
    t!("This tile is out of date. Refresh the plugin, then try again.")
}

impl sdk::Plugin for Kodi {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.kodi".into(),
            name: "Kodi".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, up next, recently added and Live TV from your Kodi library; Kodi plays them."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Epg, Kind::Search],
            // Loopback is refused unless named, and Kodi often runs on the TV itself.
            fetch_hosts: vec!["$server".into(), "localhost".into(), "127.0.0.1".into()],
            refresh_minutes: 10,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "upnext".into(), title: t!("Up next on Kodi"), style: RowStyle::Landscape },
                RowSpec { id: "recent".into(), title: t!("New on Kodi"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec {
                    key: "server".into(),
                    label: t!("Kodi address"),
                    kind: SettingKind::Url,
                    required: true,
                    // Translators: Settings, Services, Control and Allow remote control via HTTP are names in Kodi's own menus.
                    help: Some(t!("Like http://192.168.0.20:8080, or http://localhost:8080 for Kodi on this TV. In Kodi's Settings, Services, Control, turn on Allow remote control via HTTP.")),
                    default: None,
                    ..Default::default()
                },
                // Translators: a setting and its help. The second kodi is the username itself, kept as it is.
                SettingSpec { key: "username".into(), label: t!("Username"), kind: SettingKind::Text, required: false, help: Some(t!("Kodi's default is kodi.")), default: Some("kodi".into()), ..Default::default() },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: false, help: None, default: None, ..Default::default() },
                SettingSpec { key: "app".into(), label: t!("Kodi app"), kind: SettingKind::Text, required: false, help: Some(t!("The package brought to the front after Kodi starts playing.")), default: Some(DEFAULT_APP.into()), ..Default::default() },
                SettingSpec {
                    key: "front".into(),
                    label: t!("Bring Kodi to the front"),
                    kind: SettingKind::Toggle,
                    required: false,
                    help: Some(t!("On when Kodi runs on this TV. Off when it is another box: it starts playing and this TV stays where it is.")),
                    default: Some("true".into()),
                    ..Default::default()
                },
                SettingSpec { key: "pvr".into(), label: t!("Live TV channels"), kind: SettingKind::Toggle, required: false, help: Some(t!("Kodi's PVR channels in Live now and the guide.")), default: Some("true".into()), ..Default::default() },
            ],
            homepage: Some("https://kodi.tv".into()),
            self_signed_servers: false,
            for_apps: vec![DEFAULT_APP.into()],
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            told: true,
            ..Default::default()
        }
    }

    /// Notes each mark for the next refresh to set in Kodi, which answers only while it runs
    /// and seldom does while the person is on Lounge's home. A mark keeps what Kodi said of the
    /// thing when its tile was published, so the refresh can tell whether it was watched since.
    fn told(told: &[Told]) -> Result<(), String> {
        let marked: Vec<&str> = told.iter().filter(|done| done.what == Deed::Watched).map(|done| done.item.as_str()).filter(|item| in_library(item).is_some()).collect();
        if marked.is_empty() {
            return Ok(());
        }
        let Some(published) = host::kv_get(PUBLISHED_KEY).and_then(|v| serde_json::from_slice::<Published>(&v).ok()) else {
            return Err(format!("{} not noted: no refresh has listed what is part-way through yet", marked.join(", ")));
        };
        let mut marks: Vec<Mark> = host::kv_get(MARKED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        let at_ms = host::now_ms();
        let mut unknown = Vec::new();
        let mut noted = 0;
        for item in marked {
            let Some(place) = published.places.iter().find(|place| place.item == item) else {
                unknown.push(item);
                continue;
            };
            marks.push(Mark { item: item.to_string(), at_ms, server: published.server.clone(), lastplayed: place.lastplayed.clone(), position: place.position });
            noted += 1;
        }
        if noted > 0 {
            let over = marks.len().saturating_sub(MARKS_KEPT);
            host::kv_set(MARKED_KEY, serde_json::to_string(&marks[over..]).unwrap_or_default().as_bytes());
            sdk::info!("{noted} marked as watched, to be set in Kodi at the next refresh");
        }
        if unknown.is_empty() { Ok(()) } else { Err(format!("{} not noted: not among what the last refresh listed as part-way through", unknown.join(", "))) }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let kodi = Server::connect()?;
        let offset = ctx.utc_offset_minutes;
        let mut items = Vec::new();

        let mut movies: Movies = kodi.call("VideoLibrary.GetMovies", json!({
            "filter": {"field": "inprogress", "operator": "true", "value": ""},
            "properties": MOVIE_PROPS, "sort": {"method": "lastplayed", "order": "descending"}, "limits": {"end": IN_PROGRESS}
        }))?;
        let mut episodes: Episodes = kodi.call("VideoLibrary.GetEpisodes", json!({
            "filter": {"field": "inprogress", "operator": "true", "value": ""},
            "properties": EPISODE_PROPS, "sort": {"method": "lastplayed", "order": "descending"}, "limits": {"end": IN_PROGRESS}
        }))?;
        kodi.set_marks(&mut movies.movies, &mut episodes.episodes);
        let places = movies.movies.iter().map(|m| Place::of("movie", m.movieid, &m.lastplayed, m.resume));
        let published = Published { server: kodi.base.clone(), places: places.chain(episodes.episodes.iter().map(|e| Place::of("episode", e.episodeid, &e.lastplayed, e.resume))).collect() };
        items.extend(movies.movies.iter().map(|m| kodi.movie_item(m, true, offset)));
        items.extend(episodes.episodes.iter().map(|e| kodi.episode_item(e, true, offset)));
        let paused = items.len();
        let in_progress: Vec<u64> = episodes.episodes.iter().map(|e| e.episodeid).collect();

        let mut up_next = 0;
        let shows: Shows = kodi.call("VideoLibrary.GetTVShows", json!({
            "filter": {"field": "inprogress", "operator": "true", "value": ""},
            "properties": ["title", "art", "lastplayed"], "sort": {"method": "lastplayed", "order": "descending"}, "limits": {"end": UP_NEXT_SHOWS}
        }))?;
        for (i, show) in shows.tvshows.iter().enumerate() {
            let next = match kodi.next_episode(show.tvshowid) {
                Ok(n) => n,
                Err(e) if e == host::BUDGET_SPENT => break,
                Err(e) => {
                    sdk::warn!("{}: {e}", show.title);
                    continue;
                }
            };
            let Some(e) = next.filter(|e| !in_progress.contains(&e.episodeid)) else { continue };
            let mut item = kodi.up_next_item(&e, show, offset);
            item.weight = (UP_NEXT_SHOWS - i) as i32;
            items.push(item);
            up_next += 1;
        }

        let recent_movies: Movies = kodi.call("VideoLibrary.GetRecentlyAddedMovies", json!({"properties": MOVIE_PROPS, "limits": {"end": RECENT}}))?;
        let recent_episodes: Episodes = kodi.call("VideoLibrary.GetRecentlyAddedEpisodes", json!({"properties": EPISODE_PROPS, "limits": {"end": RECENT}}))?;
        let recent = kodi.recent_items(&recent_movies.movies, &recent_episodes.episodes, offset, ctx.now_ms);
        let added = recent.len();
        items.extend(recent);

        let mut channels = 0;
        if host::setting("pvr").map(|v| v != "false").unwrap_or(true) {
            match kodi.call::<Channels>("PVR.GetChannels", json!({"channelgroupid": "alltv", "properties": ["channel", "channelnumber", "thumbnail", "hidden", "broadcastnow", "broadcastnext"]})) {
                Ok(list) => {
                    for c in list.channels.iter().filter(|c| !c.hidden) {
                        items.extend(kodi.channel_items(c));
                        channels += 1;
                    }
                }
                // Kodi without a PVR client answers with an error, which is not a problem here.
                Err(e) if e == turned_down() => sdk::info!("no Live TV"),
                Err(e) => sdk::info!("no Live TV: {e}"),
            }
        }
        // Written last, since a refresh that fails publishes nothing.
        if host::kv_get(PUBLISHED_KEY).and_then(|v| serde_json::from_slice::<Published>(&v).ok()).as_ref() != Some(&published) {
            host::kv_set(PUBLISHED_KEY, serde_json::to_string(&published).unwrap_or_default().as_bytes());
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{paused} paused, {up_next} up next, {added} new, {channels} channels");
        Ok(items)
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let kodi = Server::connect()?;
        let limit = limit.clamp(1, 50) as usize;
        let offset = host::utc_offset_minutes().unwrap_or(0);
        let movies: Movies = kodi.call("VideoLibrary.GetMovies", json!({
            "filter": {"field": "title", "operator": "contains", "value": query}, "properties": MOVIE_PROPS, "limits": {"end": limit}
        }))?;
        let shows: Shows = kodi.call("VideoLibrary.GetTVShows", json!({
            "filter": {"field": "title", "operator": "contains", "value": query}, "properties": ["title", "art", "lastplayed", "year"], "limits": {"end": limit}
        }))?;
        // Turn about, so a word that matches many films still finds the shows.
        let mut items = take_turns(movies.movies.iter().map(|m| kodi.movie_item(m, false, offset)), shows.tvshows.iter().map(|s| kodi.show_item(s)));
        items.truncate(limit);
        Ok(items)
    }

    /// Tells Kodi to play the item, then opens Kodi here or leaves it where it is.
    fn resolve(action: &str) -> Result<Action, String> {
        let kodi = Server::connect()?;
        let front = host::setting("front").map(|v| v != "false").unwrap_or(true);
        // Kodi's web server runs only while Kodi does, and Android stops it in the background,
        // so a Kodi on this TV that does not answer is opened instead.
        if front && kodi.on_this_tv() && !kodi.answers() {
            return Ok(Action { launch: Some(app()), ..Default::default() });
        }
        let unknown = || {
            sdk::warn!("unknown action {action}");
            out_of_date()
        };
        let (what, id) = action.split_once(':').ok_or_else(unknown)?;
        let id: u64 = id.parse().map_err(|_| unknown())?;
        let item = match what {
            "movie" => json!({"movieid": id}),
            "episode" => json!({"episodeid": id}),
            "channel" => json!({"channelid": id}),
            "show" => {
                let next = kodi.next_episode(id)?.or_else(|| kodi.first_episode(id).ok().flatten()).ok_or_else(|| t!("Kodi has no episodes of this show. Update Kodi's library, then try again."))?;
                json!({"episodeid": next.episodeid})
            }
            _ => return Err(unknown()),
        };
        let resume = what != "channel";
        kodi.call::<Value>("Player.Open", json!({"item": item, "options": {"resume": resume}}))
            .map_err(|e| if e == turned_down() { t!("Kodi would not play it. Refresh the plugin, then try again.") } else { e })?;
        Ok(if front { Action { launch: Some(app()), ..Default::default() } } else { Action::default() })
    }
}

sdk::export_plugin!(Kodi);

/// The kind and Kodi's own number of a film or episode to continue, from its item id. Any
/// other id is of something that cannot be marked.
fn in_library(item: &str) -> Option<(&str, u64)> {
    let (what, id) = item.split_once(':')?;
    matches!(what, "movie" | "episode").then_some(())?;
    Some((what, id.parse().ok()?))
}

/// `base` with its host swapped for localhost, the way to Kodi on this TV.
fn on_localhost(base: &str) -> String {
    let (scheme, rest) = base.split_once("://").unwrap_or(("http", base));
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let port = authority.rsplit_once(':').map(|(_, p)| p).filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    format!("{scheme}://localhost{}{path}", port.map(|p| format!(":{p}")).unwrap_or_default())
}

fn app() -> String {
    host::setting("app").map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).unwrap_or_else(|| DEFAULT_APP.into())
}

const MOVIE_PROPS: [&str; 10] = ["title", "year", "runtime", "resume", "art", "lastplayed", "playcount", "dateadded", "genre", "plot"];
const EPISODE_PROPS: [&str; 12] = ["title", "showtitle", "season", "episode", "runtime", "resume", "art", "lastplayed", "playcount", "dateadded", "tvshowid", "plot"];

// ---------------------------------------------------------------------------
// Kodi's answers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Reply<T> {
    #[serde(default = "Option::default")]
    result: Option<T>,
    #[serde(default)]
    error: Option<RpcError>,
}

#[derive(Deserialize, Default)]
struct RpcError {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize, Default)]
pub struct Movies {
    #[serde(default)]
    pub movies: Vec<Movie>,
}

#[derive(Deserialize, Default)]
pub struct Episodes {
    #[serde(default)]
    pub episodes: Vec<Episode>,
}

#[derive(Deserialize, Default)]
pub struct Shows {
    #[serde(default)]
    pub tvshows: Vec<Show>,
}

#[derive(Deserialize, Default)]
pub struct Channels {
    #[serde(default)]
    pub channels: Vec<Channel>,
}

#[derive(Deserialize, Default, Clone, Copy)]
pub struct Resume {
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub total: f64,
}

#[derive(Deserialize, Default)]
pub struct Movie {
    #[serde(default)]
    pub movieid: u64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: u32,
    /// Seconds.
    #[serde(default)]
    pub runtime: f64,
    #[serde(default)]
    pub resume: Resume,
    #[serde(default)]
    pub art: serde_json::Map<String, Value>,
    #[serde(default)]
    pub lastplayed: Option<String>,
    #[serde(default)]
    pub playcount: u32,
    #[serde(default)]
    pub dateadded: Option<String>,
    #[serde(default)]
    pub genre: Vec<String>,
    #[serde(default)]
    pub plot: Option<String>,
}

/// What Kodi says something is about, tidied and cut to what the host keeps.
fn summary(plot: Option<&str>) -> Option<String> {
    plot.map(str::trim).filter(|p| !p.is_empty()).map(|p| p.chars().take(sdk::FACT_SUMMARY).collect())
}

#[derive(Deserialize, Default)]
pub struct Episode {
    #[serde(default)]
    pub episodeid: u64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub showtitle: String,
    #[serde(default)]
    pub season: i32,
    #[serde(default)]
    pub episode: i32,
    #[serde(default)]
    pub runtime: f64,
    #[serde(default)]
    pub resume: Resume,
    #[serde(default)]
    pub art: serde_json::Map<String, Value>,
    #[serde(default)]
    pub lastplayed: Option<String>,
    #[serde(default)]
    pub playcount: u32,
    #[serde(default)]
    pub dateadded: Option<String>,
    #[serde(default)]
    pub tvshowid: u64,
    #[serde(default)]
    pub plot: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct Show {
    #[serde(default)]
    pub tvshowid: u64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: u32,
    #[serde(default)]
    pub art: serde_json::Map<String, Value>,
    #[serde(default)]
    pub lastplayed: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct Channel {
    #[serde(default)]
    pub channelid: u64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub channelnumber: u32,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub broadcastnow: Option<Broadcast>,
    #[serde(default)]
    pub broadcastnext: Option<Broadcast>,
}

#[derive(Deserialize)]
struct Player {
    playerid: i64,
    #[serde(rename = "type", default)]
    kind: String,
}

#[derive(Deserialize)]
struct Playing {
    #[serde(default)]
    item: Option<PlayingItem>,
}

#[derive(Deserialize)]
struct PlayingItem {
    #[serde(rename = "type", default)]
    kind: String,
    /// Signed, since a file outside the library has no library id.
    #[serde(default)]
    id: i64,
}

#[derive(Deserialize, Default)]
pub struct Broadcast {
    #[serde(default)]
    pub broadcastid: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub starttime: String,
    #[serde(default)]
    pub endtime: String,
    #[serde(default)]
    pub thumbnail: String,
}

// ---------------------------------------------------------------------------
// The server
// ---------------------------------------------------------------------------

pub struct Server {
    base: String,
    auth: Option<String>,
}

impl Server {
    fn connect() -> Result<Server, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let base = host::server_setting("server", &tc!("in a sentence", "Kodi address"))?;
        let username = host::setting("username").map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
        let password = host::secret("password").unwrap_or_default();
        Ok(Server::new(&base, username.as_deref(), &password))
    }

    pub fn new(base: &str, username: Option<&str>, password: &str) -> Server {
        let auth = username.map(|u| format!("Basic {}", base64(format!("{u}:{password}").as_bytes())));
        Server { base: base.to_string(), auth }
    }

    fn request(&self, method: &str, params: Value) -> HttpRequest {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let mut req = HttpRequest { method: "POST".into(), url: format!("{}/jsonrpc", self.base), headers: Default::default(), body: Some(body), timeout_ms: 0, ..Default::default() };
        req.headers.insert("Content-Type".into(), "application/json".into());
        if let Some(a) = &self.auth {
            req.headers.insert("Authorization".into(), a.clone());
        }
        req
    }

    /// Whether anything answers at Kodi's address at all.
    fn answers(&self) -> bool {
        host::fetch(&self.request("JSONRPC.Ping", json!({}))).is_ok()
    }

    fn on_this_tv(&self) -> bool {
        lounge_plugin_sdk::host_in_setting(&self.base).is_some_and(|h| h == "localhost" || h == "::1" || h.starts_with("127."))
    }

    fn call<T: serde::de::DeserializeOwned>(&self, method: &str, params: Value) -> Result<T, String> {
        let r = host::fetch(&self.request(method, params)).map_err(|e| {
            if e == host::BUDGET_SPENT {
                return e;
            }
            sdk::warn!("{e}");
            if e.contains("leads to this device itself") {
                // Translators: {address} is the address in the settings and {local} the one to use, such as http://localhost:8080.
                t!("The address {address} is this TV's own, which a plugin may not use. For Kodi on this TV, set the address to {local}.", address = redact_url(&self.base), local = on_localhost(&self.base))
            } else {
                t!("Kodi didn't answer at {address}. Check that it is running and allows remote control over HTTP, then try again.", address = sdk::address(&self.base))
            }
        })?;
        match r.status {
            401 => return Err(t!("Kodi refused the username or password. Check them in the plugin's settings.")),
            s if !(200..300).contains(&s) => {
                sdk::warn!("HTTP {s} for {method}");
                return Err(sdk::answered_error("Kodi", &self.base, s));
            }
            _ => {}
        }
        let unreadable = |why: &str| {
            sdk::warn!("unexpected answer to {method}: {why}");
            sdk::unreadable("Kodi", &self.base)
        };
        let reply: Reply<T> = serde_json::from_str(&r.body).map_err(|e| unreadable(&e.to_string()))?;
        if let Some(e) = reply.error {
            // Kodi without a PVR client turns down the PVR calls, which is no cause for a warning.
            sdk::info!("{method}: {} ({})", e.message, e.code);
            return Err(turned_down());
        }
        reply.result.ok_or_else(|| unreadable("no result"))
    }

    /// The first episode not yet watched, in season and episode order, specials left out.
    fn next_episode(&self, tvshowid: u64) -> Result<Option<Episode>, String> {
        let list: Episodes = self.call("VideoLibrary.GetEpisodes", json!({
            "tvshowid": tvshowid,
            "filter": {"and": [{"field": "playcount", "operator": "is", "value": "0"}, {"field": "season", "operator": "greaterthan", "value": "0"}]},
            "properties": EPISODE_PROPS, "sort": {"method": "episode", "order": "ascending"}, "limits": {"end": 1}
        }))?;
        Ok(list.episodes.into_iter().next())
    }

    fn first_episode(&self, tvshowid: u64) -> Result<Option<Episode>, String> {
        let list: Episodes = self.call("VideoLibrary.GetEpisodes", json!({
            "tvshowid": tvshowid, "properties": EPISODE_PROPS, "sort": {"method": "episode", "order": "ascending"}, "limits": {"end": 1}
        }))?;
        Ok(list.episodes.into_iter().next())
    }

    /// A Kodi art reference as an address the TV can fetch, through Kodi's own image service.
    pub fn art(&self, value: Option<&Value>) -> Option<String> {
        let v = value?.as_str()?.trim();
        if v.is_empty() {
            return None;
        }
        Some(format!("{}/image/{}", self.base, url_encode(v)))
    }

    /// `item` with the sign-in to send with its pictures, which are all on this Kodi. It stays
    /// out of the addresses, so the password is never part of one.
    fn signed(&self, mut item: Item) -> Item {
        if let Some(auth) = &self.auth
            && (item.poster.is_some() || item.thumbnail.is_some() || item.logo.is_some())
        {
            item.picture_headers.insert("Authorization".into(), auth.clone());
        }
        item
    }

    /// Sets in Kodi what was marked as watched since the last refresh, and takes it out of what
    /// is part-way through. A mark waits when Kodi cannot take it now, and is settled with
    /// nothing sent when Kodi turns it down or there is nothing to set.
    fn set_marks(&self, movies: &mut Vec<Movie>, episodes: &mut Vec<Episode>) {
        let marked: Vec<Mark> = host::kv_get(MARKED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        let before: Vec<Mark> = host::kv_get(SETTLED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        let mut settled: Vec<Mark> = before.iter().filter(|mark| marked.contains(mark)).cloned().collect();
        let mut playing = None;
        let mut sent = 0;
        let mut stopped = false;
        for mark in marked.iter().filter(|mark| !before.contains(mark)) {
            let Some((what, id)) = in_library(&mark.item) else { continue };
            let held = if what == "movie" {
                movies.iter().find(|m| m.movieid == id).map(|m| (m.playcount, &m.lastplayed, m.resume.position))
            } else {
                episodes.iter().find(|e| e.episodeid == id).map(|e| (e.playcount, &e.lastplayed, e.resume.position))
            };
            // Set only on the Kodi the tile came from, on something still among the first part-way
            // through it lists, and unchanged since the tile was published.
            let Some((played, ..)) = held.filter(|(_, last, position)| mark.server == self.base && **last == mark.lastplayed && *position == mark.position) else {
                settled.push(mark.clone());
                continue;
            };
            if stopped || sent == MARKS_SENT {
                continue;
            }
            if playing.is_none() {
                match self.playing() {
                    Ok(now) => playing = Some(now),
                    Err(e) => {
                        sdk::warn!("marks wait: {e}");
                        stopped = true;
                        continue;
                    }
                }
            }
            // Kodi writes its own place to resume from when it stops playing.
            if playing.as_ref().and_then(Option::as_ref).is_some_and(|(kind, playing_id)| kind == what && *playing_id == id as i64) {
                sdk::info!("{what} {id} is playing in Kodi, so the mark is not set");
                settled.push(mark.clone());
                continue;
            }
            sent += 1;
            let (method, key) = if what == "movie" { ("VideoLibrary.SetMovieDetails", "movieid") } else { ("VideoLibrary.SetEpisodeDetails", "episodeid") };
            // A play to the end counts once more and leaves no place to resume from.
            match self.call::<Value>(method, json!({key: id, "playcount": played + 1, "resume": {"position": 0, "total": 0}})) {
                Ok(_) => {
                    settled.push(mark.clone());
                    movies.retain(|m| what != "movie" || m.movieid != id);
                    episodes.retain(|e| what != "episode" || e.episodeid != id);
                }
                Err(e) if e == turned_down() => {
                    sdk::warn!("Kodi turned down marking {what} {id} as watched, so it is not tried again");
                    settled.push(mark.clone());
                }
                Err(e) => {
                    sdk::warn!("{what} {id} was not marked as watched in Kodi, and marks wait: {e}");
                    stopped = true;
                }
            }
        }
        if settled != before {
            host::kv_set(SETTLED_KEY, serde_json::to_string(&settled).unwrap_or_default().as_bytes());
        }
    }

    /// The kind and library id of the video Kodi is playing, if any. A Kodi that turns the
    /// question down is taken to be playing nothing.
    fn playing(&self) -> Result<Option<(String, i64)>, String> {
        let players: Vec<Player> = match self.call("Player.GetActivePlayers", json!({})) {
            Err(e) if e == turned_down() => return Ok(None),
            other => other?,
        };
        let Some(video) = players.iter().find(|p| p.kind == "video") else { return Ok(None) };
        let now: Playing = self.call("Player.GetItem", json!({"playerid": video.playerid}))?;
        Ok(now.item.map(|item| (item.kind, item.id)))
    }

    pub fn movie_item(&self, m: &Movie, resume: bool, offset: i32) -> Item {
        let title = if m.title.trim().is_empty() { m.label.clone() } else { m.title.clone() };
        let duration = (m.runtime > 0.0).then_some((m.runtime * 1000.0) as i64);
        self.signed(Item {
            id: format!("movie:{}", m.movieid),
            kind: if resume { ItemKind::Resume } else { ItemKind::Program },
            title: title.clone(),
            subtitle: (m.year > 0).then(|| m.year.to_string()),
            duration_ms: duration,
            position_ms: resume.then_some((m.resume.position * 1000.0) as i64),
            progress: progress(m.resume, resume),
            last_used_ms: parse_local(m.lastplayed.as_deref().unwrap_or(""), offset),
            added_ms: parse_local(m.dateadded.as_deref().unwrap_or(""), offset),
            poster: self.art(m.art.get("poster")),
            thumbnail: self.art(m.art.get("fanart")).or_else(|| self.art(m.art.get("thumb"))),
            action: Action { resolve: Some(format!("movie:{}", m.movieid)), title: Some(title), ..Default::default() },
            year: (m.year > 0).then_some(m.year as i32),
            genres: m.genre.iter().take(sdk::FACT_GENRES).cloned().collect(),
            summary: summary(m.plot.as_deref()),
            ..Default::default()
        })
    }

    pub fn episode_item(&self, e: &Episode, resume: bool, offset: i32) -> Item {
        let show = if e.showtitle.trim().is_empty() { e.label.clone() } else { e.showtitle.clone() };
        let duration = (e.runtime > 0.0).then_some((e.runtime * 1000.0) as i64);
        self.signed(Item {
            id: format!("episode:{}", e.episodeid),
            kind: if resume { ItemKind::Resume } else { ItemKind::Program },
            title: show.clone(),
            subtitle: Some(e.title.trim()).filter(|t| !t.is_empty()).map(str::to_string),
            season: (e.season >= 0).then(|| e.season.to_string()),
            episode: (e.episode > 0).then(|| e.episode.to_string()),
            duration_ms: duration,
            position_ms: resume.then_some((e.resume.position * 1000.0) as i64),
            progress: progress(e.resume, resume),
            last_used_ms: parse_local(e.lastplayed.as_deref().unwrap_or(""), offset),
            added_ms: parse_local(e.dateadded.as_deref().unwrap_or(""), offset),
            poster: self.art(e.art.get("tvshow.poster")).or_else(|| self.art(e.art.get("season.poster"))),
            thumbnail: self.art(e.art.get("thumb")).or_else(|| self.art(e.art.get("tvshow.fanart"))),
            action: Action { resolve: Some(format!("episode:{}", e.episodeid)), title: Some(show), ..Default::default() },
            summary: summary(e.plot.as_deref()),
            ..Default::default()
        })
    }

    /// The next episode of `show`. Up next and the New row give their tiles ids of their own, so
    /// an episode in both keeps a tile in each.
    pub fn up_next_item(&self, e: &Episode, show: &Show, offset: i32) -> Item {
        let mut item = self.episode_item(e, false, offset);
        item.id = format!("next:{}", item.id);
        item.row = Some("upnext".into());
        item.added_ms = parse_local(show.lastplayed.as_deref().unwrap_or(""), offset);
        if item.poster.is_none() {
            item.poster = self.art(show.art.get("poster"));
        }
        self.signed(item)
    }

    /// The unwatched films and episodes added lately, newest first. A film part-way through is
    /// still new, so these tiles carry ids apart from its resume point.
    pub fn recent_items(&self, movies: &[Movie], episodes: &[Episode], offset: i32, now_ms: i64) -> Vec<Item> {
        let mut recent: Vec<Item> = movies.iter().filter(|m| m.playcount == 0).map(|m| self.movie_item(m, false, offset)).collect();
        recent.extend(episodes.iter().filter(|e| e.playcount == 0).map(|e| self.episode_item(e, false, offset)));
        recent.sort_by_key(|i| std::cmp::Reverse(i.added_ms.unwrap_or(0)));
        recent.truncate(RECENT);
        for (i, item) in recent.iter_mut().enumerate() {
            item.id = format!("recent:{}", item.id);
            item.row = Some("recent".into());
            item.weight = (RECENT - i) as i32;
            item.is_new = sdk::new_this_week(item.added_ms, now_ms);
        }
        recent
    }

    pub fn show_item(&self, s: &Show) -> Item {
        let title = if s.title.trim().is_empty() { s.label.clone() } else { s.title.clone() };
        self.signed(Item {
            id: format!("show:{}", s.tvshowid),
            kind: ItemKind::Program,
            title: title.clone(),
            subtitle: (s.year > 0).then(|| s.year.to_string()),
            poster: self.art(s.art.get("poster")),
            thumbnail: self.art(s.art.get("fanart")),
            action: Action { resolve: Some(format!("show:{}", s.tvshowid)), title: Some(title), ..Default::default() },
            ..Default::default()
        })
    }

    /// The channel, and what is on it now and next.
    pub fn channel_items(&self, c: &Channel) -> Vec<Item> {
        let name = if c.channel.trim().is_empty() { c.label.clone() } else { c.channel.clone() };
        let id = c.channelid.to_string();
        let action = Action { resolve: Some(format!("channel:{}", c.channelid)), title: Some(name.clone()), ..Default::default() };
        let logo = self.art(Some(&Value::String(c.thumbnail.clone())));
        let mut items = vec![self.signed(Item {
            id: format!("ch:{id}"),
            kind: ItemKind::Channel,
            title: name.clone(),
            channel_id: Some(id.clone()),
            channel_name: Some(name.clone()),
            channel_number: (c.channelnumber > 0).then(|| c.channelnumber.to_string()),
            logo,
            action: action.clone(),
            ..Default::default()
        })];
        // Kodi keeps its guide in UTC, unlike its library's dates, which are in the TV's own time.
        for b in [&c.broadcastnow, &c.broadcastnext].into_iter().flatten() {
            let (Some(start), Some(end)) = (parse_local(&b.starttime, 0), parse_local(&b.endtime, 0)) else { continue };
            if b.title.trim().is_empty() || end <= start {
                continue;
            }
            items.push(self.signed(Item {
                id: format!("b:{}:{start}", b.broadcastid),
                kind: ItemKind::Schedule,
                title: b.title.trim().to_string(),
                channel_id: Some(id.clone()),
                channel_name: Some(name.clone()),
                start_ms: Some(start),
                end_ms: Some(end),
                thumbnail: self.art(Some(&Value::String(b.thumbnail.clone()))),
                action: action.clone(),
                ..Default::default()
            }));
        }
        items
    }
}

fn progress(r: Resume, resume: bool) -> Option<f32> {
    (resume && r.total > 0.0 && r.position > 0.0).then(|| (r.position / r.total).clamp(0.0, 1.0) as f32)
}

/// "2026-10-20 21:14:33" in the TV's own time, which is Kodi's: it is in the same house.
pub fn parse_local(s: &str, utc_offset_minutes: i32) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<u32>().ok();
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hour, minute, second) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if year == 0 || month == 0 || day == 0 {
        return None;
    }
    Some(sdk::epoch_ms(i64::from(year), month, day, hour, minute, second, utc_offset_minutes))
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

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One from `a`, one from `b`, and so on, then whatever is left of the longer.
fn take_turns<T>(a: impl IntoIterator<Item = T>, b: impl IntoIterator<Item = T>) -> Vec<T> {
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    let mut out = Vec::new();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return out,
            (x, y) => out.extend(x.into_iter().chain(y)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_help_fits_the_tv_whole() {
        let manifest = <Kodi as sdk::Plugin>::manifest();
        let help = manifest.settings.iter().find(|s| s.key == "server").and_then(|s| s.help.clone()).unwrap();
        assert!(help.chars().count() <= 160, "{} characters", help.chars().count());
        assert!(help.contains("Allow remote control via HTTP"));
    }

    #[test]
    fn kodi_on_this_tv_is_reached_through_localhost() {
        assert_eq!(on_localhost("http://192.168.0.30:8080"), "http://localhost:8080");
        assert_eq!(on_localhost("https://tv.home/kodi"), "https://localhost/kodi");
        assert!(Server::new("http://127.0.0.1:8080", None, "").on_this_tv());
        assert!(!Server::new("http://192.168.0.30:8080", None, "").on_this_tv());
    }

    #[test]
    fn search_results_take_turns() {
        assert_eq!(take_turns(["m1", "m2", "m3"], ["s1"]), ["m1", "s1", "m2", "m3"]);
        assert_eq!(take_turns(Vec::<&str>::new(), ["s1", "s2"]), ["s1", "s2"]);
    }

    fn kodi() -> Server {
        Server::new("http://kodi.lan:8080", Some("kodi"), "s3cret")
    }

    const RPC: &str = "http://kodi.lan:8080/jsonrpc";

    fn reply(result: &str) -> sdk::HttpResponse {
        sdk::HttpResponse { status: 200, body: format!(r#"{{"id":1,"jsonrpc":"2.0","result":{result}}}"#), ..Default::default() }
    }

    /// Kodi's answers to the coming calls, in turn.
    fn kodi_answers(tv: &sdk::testing::Host, results: &[&str]) {
        for result in results {
            tv.answer_with("POST", RPC, reply(result));
        }
    }

    /// The TV after another call, with the store of `tv` and the settings of these tests, and
    /// no answers or requests yet.
    fn anew(tv: sdk::testing::Host) -> sdk::testing::Host {
        let kept: Vec<(&str, Option<Vec<u8>>)> = [MARKED_KEY, SETTLED_KEY, PUBLISHED_KEY].into_iter().map(|key| (key, tv.kept(key))).collect();
        drop(tv);
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080").set("pvr", "false");
        for (key, value) in kept.into_iter().filter_map(|(key, value)| Some((key, value?))) {
            tv.keep(key, value);
        }
        tv
    }

    /// Every JSON-RPC call made.
    fn calls(tv: &sdk::testing::Host) -> Vec<Value> {
        tv.requests().iter().map(|r| serde_json::from_str(r.body.as_deref().unwrap()).unwrap()).collect()
    }

    fn sets(tv: &sdk::testing::Host) -> Vec<Value> {
        calls(tv).into_iter().filter(|call| call["method"].as_str().is_some_and(|m| m.starts_with("VideoLibrary.Set"))).collect()
    }

    fn film(id: u64, last: &str, position: f64) -> Movie {
        serde_json::from_str(&format!(r#"{{"movieid":{id},"title":"Film {id}","playcount":0,"lastplayed":"{last}","resume":{{"position":{position},"total":5000}}}}"#)).unwrap()
    }

    /// A mark made an hour past midnight on the TV's clock.
    fn mark(id: u64, last: &str, position: f64, server: &str) -> Mark {
        Mark { item: format!("movie:{id}"), at_ms: 3_600_000, server: server.into(), lastplayed: Some(last.into()), position }
    }

    fn settled(tv: &sdk::testing::Host) -> Vec<String> {
        serde_json::from_slice::<Vec<Mark>>(&tv.kept(SETTLED_KEY).unwrap_or_default()).unwrap_or_default().into_iter().map(|mark| mark.item).collect()
    }

    #[test]
    fn a_mark_is_noted_at_once_and_set_in_kodi_by_the_next_refresh() {
        use sdk::Plugin;
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080").set("pvr", "false").at(1_000_000);
        let word = |what: Deed, item: &str| Told { what, item: item.into() };
        // Before any refresh there is no tile it could have come from, so nothing is noted.
        assert!(Kodi::told(&[word(Deed::Watched, "movie:12")]).is_err());
        assert_eq!(tv.kept(MARKED_KEY), None);

        let movies = r#"{"movies":[{"movieid":12,"title":"Charade","playcount":2,"lastplayed":"2026-12-01 21:00:00","resume":{"position":1700,"total":6780}},
            {"movieid":13,"title":"Laura","playcount":0,"lastplayed":"2026-12-01 20:00:00","resume":{"position":60,"total":5000}}]}"#;
        let episodes = r#"{"episodes":[{"episodeid":500,"title":"Pilot","showtitle":"Fargo","lastplayed":"2026-12-01 19:00:00","resume":{"position":300,"total":3000}}]}"#;
        kodi_answers(&tv, &[movies, episodes, r#"{"tvshows":[]}"#, r#"{"movies":[]}"#, r#"{"episodes":[]}"#]);
        Kodi::refresh(&RefreshContext { now_ms: 1_000_000, ..Default::default() }).unwrap();

        // A refresh that fails part-way publishes nothing, so the tiles on screen are still those
        // of the one before, and so is what a mark keeps.
        let tv = anew(tv);
        let published = tv.kept(PUBLISHED_KEY);
        kodi_answers(&tv, &[r#"{"movies":[{"movieid":12,"lastplayed":"2026-12-02 08:00:00","resume":{"position":2500,"total":6780}}]}"#, episodes]);
        tv.fail("POST", RPC, "connection refused");
        assert!(Kodi::refresh(&RefreshContext { now_ms: 1_000_000, ..Default::default() }).is_err());
        assert_eq!(tv.kept(PUBLISHED_KEY), published);

        let tv = anew(tv);
        tv.at(1_000_000);
        // A hide, an up-next tile, a newly added one and a channel are not marks on the library.
        assert_eq!(Kodi::told(&[word(Deed::Hidden, "movie:12"), word(Deed::Watched, "next:episode:77"), word(Deed::Watched, "recent:movie:12"), word(Deed::Watched, "channel:3")]), Ok(()));
        assert_eq!(tv.kept(MARKED_KEY), None);
        // A mark is noted without asking Kodi anything, since Kodi is seldom awake to answer.
        assert_eq!(Kodi::told(&[word(Deed::Watched, "movie:12"), word(Deed::Watched, "episode:500")]), Ok(()));
        assert!(tv.requests().is_empty());
        let marks: Vec<Mark> = serde_json::from_slice(&tv.kept(MARKED_KEY).unwrap()).unwrap();
        assert_eq!(marks[0], Mark { item: "movie:12".into(), at_ms: 1_000_000, server: "http://kodi.lan:8080".into(), lastplayed: Some("2026-12-01 21:00:00".into()), position: 1700.0 });

        // The next refresh finds the film as it was, with two plays behind it, and sets a third
        // with no place to resume from. The episode is not part-way through any more.
        let tv = anew(tv);
        kodi_answers(&tv, &[movies, r#"{"episodes":[]}"#, "[]", r#""OK""#, r#"{"tvshows":[]}"#, r#"{"movies":[]}"#, r#"{"episodes":[]}"#]);
        let shown = Kodi::refresh(&RefreshContext { now_ms: 2_000_000, ..Default::default() }).unwrap();
        assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["movie:13"]);
        let set = sets(&tv);
        assert_eq!(set.len(), 1);
        assert_eq!((set[0]["method"].as_str(), &set[0]["params"]), (Some("VideoLibrary.SetMovieDetails"), &json!({"movieid": 12, "playcount": 3, "resume": {"position": 0, "total": 0}})));
        // Both marks are dealt with, so the refresh after sets nothing again.
        assert_eq!(settled(&tv), ["movie:12", "episode:500"]);
        let tv = anew(tv);
        kodi_answers(&tv, &[movies, r#"{"episodes":[]}"#, r#"{"tvshows":[]}"#, r#"{"movies":[]}"#, r#"{"episodes":[]}"#]);
        Kodi::refresh(&RefreshContext { now_ms: 3_000_000, ..Default::default() }).unwrap();
        assert!(sets(&tv).is_empty());
    }

    #[test]
    fn a_mark_is_set_only_when_kodi_says_what_it_said_when_the_tile_was_published() {
        let kodi = kodi();
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080");
        let here = "http://kodi.lan:8080";
        // Kodi's clock reads hours ahead of the TV's for the first two, and behind for the third.
        let marks = vec![
            mark(1, "1970-01-01 05:00:00", 600.0, here),
            mark(2, "1970-01-01 05:00:00", 600.0, "http://other:8080"),
            mark(3, "1970-01-01 00:10:00", 600.0, here),
            mark(4, "1970-01-01 00:10:00", 600.0, here),
            mark(5, "1970-01-01 00:10:00", 600.0, here),
        ];
        tv.keep(MARKED_KEY, serde_json::to_string(&marks).unwrap());
        kodi_answers(&tv, &["[]", r#""OK""#]);
        // Film 3 was played on since the mark, though Kodi's time for it is before the mark's,
        // film 4 resumes elsewhere, and film 5 is not listed as part-way through.
        let mut movies = vec![film(1, "1970-01-01 05:00:00", 600.0), film(2, "1970-01-01 05:00:00", 600.0), film(3, "1970-01-01 00:20:00", 900.0), film(4, "1970-01-01 00:10:00", 900.0)];
        kodi.set_marks(&mut movies, &mut Vec::new());
        let set = sets(&tv);
        assert_eq!(set.iter().map(|call| call["params"]["movieid"].as_u64().unwrap()).collect::<Vec<_>>(), [1]);
        assert_eq!(movies.iter().map(|m| m.movieid).collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!(settled(&tv), ["movie:1", "movie:2", "movie:3", "movie:4", "movie:5"]);
        // The list of marks is for `told` alone to write, and is as it was.
        assert_eq!(tv.kept(MARKED_KEY).as_deref(), Some(serde_json::to_string(&marks).unwrap().as_bytes()));
    }

    #[test]
    fn a_mark_names_the_kodi_its_tile_came_from() {
        use sdk::Plugin;
        let tv = sdk::testing::Host::of::<Kodi>();
        // The address was changed after the last refresh, whose tiles are still on screen.
        tv.set("server", "http://other:8080");
        let places = (0..MARKS_KEPT as u64 + 5).map(|n| Place { item: format!("movie:{n}"), lastplayed: Some("2026-12-01 21:00:00".into()), position: 60.0 }).collect();
        tv.keep(PUBLISHED_KEY, serde_json::to_string(&Published { server: "http://kodi.lan:8080".into(), places }).unwrap());
        let watched = |item: &str| Told { what: Deed::Watched, item: item.into() };
        let err = Kodi::told(&[watched("movie:1"), watched("movie:999")]).unwrap_err();
        assert!(err.contains("movie:999") && !err.contains("movie:1,"), "{err}");
        let kept: Vec<Mark> = serde_json::from_slice(&tv.kept(MARKED_KEY).unwrap()).unwrap();
        assert_eq!((kept.len(), kept[0].server.as_str()), (1, "http://kodi.lan:8080"));
        // So the refresh against the new address sets nothing.
        Server::new("http://other:8080", None, "").set_marks(&mut vec![film(1, "2026-12-01 21:00:00", 60.0)], &mut Vec::new());
        assert!(tv.requests().is_empty());
        assert_eq!(settled(&tv), ["movie:1"]);

        // Only so many marks are kept, the latest of them.
        let many: Vec<Told> = (0..MARKS_KEPT as u64 + 5).map(|n| watched(&format!("movie:{n}"))).collect();
        Kodi::told(&many).unwrap();
        let kept: Vec<Mark> = serde_json::from_slice(&tv.kept(MARKED_KEY).unwrap()).unwrap();
        assert_eq!((kept.len(), kept[0].item.as_str()), (MARKS_KEPT, "movie:5"));
    }

    #[test]
    fn a_mark_kodi_turns_down_is_dropped_and_one_it_cannot_take_waits() {
        let kodi = kodi();
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080");
        let last = "2026-12-01 21:00:00";
        let marks: Vec<Mark> = (1..=8).map(|id| mark(id, last, 60.0, "http://kodi.lan:8080")).collect();
        tv.keep(MARKED_KEY, serde_json::to_string(&marks).unwrap());
        let mut movies: Vec<Movie> = (1..=8).map(|id| film(id, last, 60.0)).collect();
        tv.answer_with("POST", RPC, reply("[]"));
        tv.answer_with("POST", RPC, sdk::HttpResponse { status: 200, body: r#"{"id":1,"jsonrpc":"2.0","error":{"code":-32602,"message":"Invalid params."}}"#.into(), ..Default::default() });
        tv.answer_with("POST", RPC, reply(r#""OK""#));
        // Only so many are sent in one refresh. The one turned down is not tried again.
        kodi.set_marks(&mut movies, &mut Vec::new());
        assert_eq!(sets(&tv).len(), MARKS_SENT);
        assert_eq!(settled(&tv), ["movie:1", "movie:2", "movie:3", "movie:4", "movie:5"]);
        assert!(tv.logs().iter().any(|line| line.contains("turned down marking movie 1")), "{:?}", tv.logs());
        let tv = anew(tv);
        kodi_answers(&tv, &["[]", r#""OK""#]);
        kodi.set_marks(&mut movies, &mut Vec::new());
        assert_eq!(sets(&tv).iter().map(|call| call["params"]["movieid"].as_u64().unwrap()).collect::<Vec<_>>(), [6, 7, 8]);
        assert_eq!(movies.iter().map(|m| m.movieid).collect::<Vec<_>>(), [1]);
        drop(tv);

        // A Kodi that stops answering keeps the marks for later and is not asked again.
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080");
        tv.keep(MARKED_KEY, serde_json::to_string(&marks[..3]).unwrap());
        tv.answer_with("POST", RPC, reply("[]"));
        tv.fail("POST", RPC, "connection refused");
        kodi.set_marks(&mut (1..=3).map(|id| film(id, last, 60.0)).collect(), &mut Vec::new());
        assert_eq!(sets(&tv).len(), 1);
        assert!(settled(&tv).is_empty());
    }

    #[test]
    fn a_mark_on_what_kodi_is_playing_is_left_to_kodi() {
        let kodi = kodi();
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080");
        let last = "2026-12-01 21:00:00";
        tv.keep(MARKED_KEY, serde_json::to_string(&[mark(12, last, 60.0, "http://kodi.lan:8080"), mark(13, last, 60.0, "http://kodi.lan:8080")]).unwrap());
        kodi_answers(&tv, &[r#"[{"playerid":1,"type":"video","playertype":"internal"}]"#, r#"{"item":{"id":12,"type":"movie","label":"Film 12"}}"#, r#""OK""#]);
        kodi.set_marks(&mut vec![film(12, last, 60.0), film(13, last, 60.0)], &mut Vec::new());
        let methods: Vec<String> = calls(&tv).iter().map(|call| call["method"].as_str().unwrap().to_string()).collect();
        assert_eq!(methods, ["Player.GetActivePlayers", "Player.GetItem", "VideoLibrary.SetMovieDetails"]);
        assert_eq!(calls(&tv)[1]["params"], json!({"playerid": 1}));
        assert_eq!(sets(&tv)[0]["params"]["movieid"], 13);
        assert_eq!(settled(&tv), ["movie:12", "movie:13"]);
    }

    #[test]
    fn a_paused_movie_is_a_resume_point_with_its_art_through_kodi() {
        let reply: Reply<Movies> = serde_json::from_str(r#"{"id":1,"jsonrpc":"2.0","result":{"limits":{"end":1,"start":0,"total":1},"movies":[
            {"movieid":12,"label":"Charade","title":"Charade","year":1963,"runtime":6780,"playcount":0,"lastplayed":"2026-10-20 21:14:33","dateadded":"2026-09-01 10:00:00",
             "genre":["Comedy","Mystery"],"plot":" A widow is chased through Paris for a fortune she knows nothing of. ",
             "resume":{"position":1700.5,"total":6780},
             "art":{"poster":"image://http%3a%2f%2fimage.tmdb.org%2ft%2fp%2foriginal%2fabc.jpg/","fanart":"image://smb%3a%2f%2fnas%2fmovies%2fCharade%2ffanart.jpg/"}}]}}"#).unwrap();
        let m = &reply.result.unwrap().movies[0];
        let item = kodi().movie_item(m, true, 600);
        assert_eq!(item.id, "movie:12");
        assert_eq!(item.kind, ItemKind::Resume);
        assert_eq!(item.duration_ms, Some(6_780_000));
        assert_eq!((item.year, item.genres.as_slice()), (Some(1963), ["Comedy".to_string(), "Mystery".to_string()].as_slice()));
        assert_eq!(item.summary.as_deref(), Some("A widow is chased through Paris for a fortune she knows nothing of."));
        assert_eq!(item.position_ms, Some(1_700_500));
        assert!((item.progress.unwrap() - 0.2508).abs() < 0.001);
        assert_eq!(item.last_used_ms, Some(sdk::epoch_ms(2026, 10, 20, 21, 14, 33, 600)));
        assert_eq!(item.poster.as_deref(), Some("http://kodi.lan:8080/image/image%3A%2F%2Fhttp%253a%252f%252fimage.tmdb.org%252ft%252fp%252foriginal%252fabc.jpg%2F"));
        assert_eq!(item.sent_with_pictures().get("Authorization").map(String::as_str), Some("Basic a29kaTpzM2NyZXQ="));
        assert!(item.thumbnail.as_deref().unwrap().contains("fanart.jpg"));
        assert_eq!(item.action.resolve.as_deref(), Some("movie:12"));
        let plain = kodi().movie_item(m, false, 0);
        assert_eq!(plain.kind, ItemKind::Program);
        assert_eq!(plain.progress, None);
        let open = Server::new("http://kodi.lan:8080", None, "");
        assert_eq!(open.art(Some(&Value::String("image://x/".into()))).as_deref(), Some("http://kodi.lan:8080/image/image%3A%2F%2Fx%2F"));
        assert!(open.movie_item(m, true, 0).picture_headers.is_empty());
    }

    #[test]
    fn the_password_goes_with_the_pictures_and_never_in_an_address() {
        let k = Server::new("http://kodi.lan:8080", Some("kodi"), "p@ss:word");
        let basic = format!("Basic {}", base64(b"kodi:p@ss:word"));
        let movies: Movies = serde_json::from_str(r#"{"movies":[{"movieid":12,"title":"Charade","art":{"poster":"image://p/","fanart":"image://f/"}}]}"#).unwrap();
        let shows: Shows = serde_json::from_str(r#"{"tvshows":[{"tvshowid":5,"title":"The Bear","art":{"poster":"image://sp/"}}]}"#).unwrap();
        let episodes: Episodes = serde_json::from_str(r#"{"episodes":[{"episodeid":77,"title":"Honeydew","showtitle":"The Bear","tvshowid":5}]}"#).unwrap();
        let channels: Channels = serde_json::from_str(r#"{"channels":[{"channelid":3,"channel":"BBC One","thumbnail":"image://pvr/bbc.png/",
            "broadcastnow":{"broadcastid":900,"title":"The One Show","starttime":"2026-10-22 19:00:00","endtime":"2026-10-22 19:30:00","thumbnail":"image://b/"}}]}"#).unwrap();
        let mut items = vec![k.movie_item(&movies.movies[0], true, 0), k.show_item(&shows.tvshows[0]), k.up_next_item(&episodes.episodes[0], &shows.tvshows[0], 0)];
        items.extend(k.channel_items(&channels.channels[0]));
        for item in &items {
            let pictures: Vec<&str> = [&item.poster, &item.thumbnail, &item.logo].into_iter().flatten().map(String::as_str).collect();
            assert!(!pictures.is_empty(), "{}", item.id);
            assert!(pictures.iter().all(|p| p.starts_with("http://kodi.lan:8080/image/") && !p.contains("kodi@") && !p.contains("p%40ss")), "{pictures:?}");
            assert_eq!(item.sent_with_pictures().get("Authorization"), Some(&basic), "{}", item.id);
        }
        // An item with no picture carries no sign-in.
        let bare = k.episode_item(&episodes.episodes[0], false, 0);
        assert_eq!((bare.poster.as_ref(), bare.thumbnail.as_ref()), (None, None));
        assert!(bare.picture_headers.is_empty());
    }

    #[test]
    fn an_episode_names_its_show_and_takes_the_shows_poster() {
        let list: Episodes = serde_json::from_str(r#"{"episodes":[{"episodeid":77,"label":"2x04. Honeydew","title":"Honeydew","showtitle":"The Bear","season":2,"episode":4,"runtime":1800,"playcount":0,"tvshowid":5,
            "resume":{"position":0,"total":0},"dateadded":"2026-10-21 08:00:00","art":{"thumb":"image://a/","tvshow.poster":"image://p/","tvshow.fanart":"image://f/"}}]}"#).unwrap();
        let item = kodi().episode_item(&list.episodes[0], false, 0);
        assert_eq!(item.title, "The Bear");
        assert_eq!(item.subtitle.as_deref(), Some("Honeydew"));
        assert_eq!((item.season.as_deref(), item.episode.as_deref()), (Some("2"), Some("4")));
        assert!(item.poster.as_deref().unwrap().ends_with("/image/image%3A%2F%2Fp%2F"));
        assert!(item.thumbnail.as_deref().unwrap().ends_with("/image/image%3A%2F%2Fa%2F"));
        assert_eq!(item.added_ms, Some(sdk::epoch_ms(2026, 10, 21, 8, 0, 0, 0)));
        assert_eq!(item.progress, None);
    }

    #[test]
    fn a_new_film_part_watched_keeps_its_tile_in_the_new_row() {
        let movies: Movies = serde_json::from_str(r#"{"movies":[{"movieid":12,"title":"Charade","runtime":6780,"playcount":0,"dateadded":"2026-10-20 10:00:00",
            "resume":{"position":1700,"total":6780}}]}"#).unwrap();
        let episodes: Episodes = serde_json::from_str(r#"{"episodes":[{"episodeid":77,"title":"Honeydew","showtitle":"The Bear","season":2,"episode":4,"playcount":0,
            "dateadded":"2026-10-21 08:00:00","tvshowid":5}]}"#).unwrap();
        let show: Show = serde_json::from_str(r#"{"tvshowid":5,"title":"The Bear","lastplayed":"2026-10-19 20:00:00"}"#).unwrap();
        let now = sdk::epoch_ms(2026, 10, 22, 0, 0, 0, 0);
        let k = kodi();
        let mut items = vec![k.movie_item(&movies.movies[0], true, 0), k.up_next_item(&episodes.episodes[0], &show, 0)];
        items.extend(k.recent_items(&movies.movies, &episodes.episodes, 0, now));
        assert_eq!(sdk::dedup_ids(&mut items), 0);
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["movie:12", "next:episode:77", "recent:episode:77", "recent:movie:12"]);
        assert_eq!(items[1].row.as_deref(), Some("upnext"));
        assert!(items[2..].iter().all(|i| i.row.as_deref() == Some("recent") && i.is_new));
        assert_eq!(items[3].action.resolve.as_deref(), Some("movie:12"));
    }

    #[test]
    fn a_film_dated_ahead_of_the_tv_s_clock_is_not_new() {
        let movies: Movies = serde_json::from_str(r#"{"movies":[{"movieid":12,"title":"Charade","playcount":0,"dateadded":"2026-10-23 10:00:00"},
            {"movieid":13,"title":"Laura","playcount":0,"dateadded":"2026-10-21 10:00:00"}]}"#).unwrap();
        let now = sdk::epoch_ms(2026, 10, 22, 0, 0, 0, 0);
        let new: Vec<(String, bool)> = kodi().recent_items(&movies.movies, &[], 0, now).into_iter().map(|i| (i.id, i.is_new)).collect();
        assert_eq!(new, [("recent:movie:12".into(), false), ("recent:movie:13".into(), true)]);
    }

    #[test]
    fn a_search_reads_kodi_s_dates_in_the_tv_s_own_time() {
        use sdk::Plugin;
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080").utc_offset(600);
        kodi_answers(&tv, &[r#"{"movies":[{"movieid":12,"title":"Charade","dateadded":"2026-10-21 08:00:00","lastplayed":"2026-10-21 20:00:00"}]}"#, r#"{"tvshows":[]}"#]);
        let found = Kodi::search("char", 10).unwrap();
        assert_eq!((found[0].added_ms, found[0].last_used_ms), (Some(sdk::epoch_ms(2026, 10, 21, 8, 0, 0, 600)), Some(sdk::epoch_ms(2026, 10, 21, 20, 0, 0, 600))));
        drop(tv);
        // A Lounge that does not say its zone is taken to be on UTC.
        let tv = sdk::testing::Host::of::<Kodi>();
        tv.set("server", "http://kodi.lan:8080").utc_offset(600).lounge(None);
        kodi_answers(&tv, &[r#"{"movies":[{"movieid":12,"title":"Charade","dateadded":"2026-10-21 08:00:00"}]}"#, r#"{"tvshows":[]}"#]);
        assert_eq!(Kodi::search("char", 10).unwrap()[0].added_ms, Some(sdk::epoch_ms(2026, 10, 21, 8, 0, 0, 0)));
    }

    #[test]
    fn a_pvr_channel_brings_now_and_next() {
        let list: Channels = serde_json::from_str(r#"{"channels":[{"channelid":3,"label":"BBC One","channel":"BBC One","channelnumber":1,"hidden":false,"thumbnail":"image://pvr/bbc.png/",
            "broadcastnow":{"broadcastid":900,"title":"The One Show","starttime":"2026-10-22 19:00:00","endtime":"2026-10-22 19:30:00","thumbnail":""},
            "broadcastnext":{"broadcastid":901,"title":"EastEnders","starttime":"2026-10-22 19:30:00","endtime":"2026-10-22 20:00:00","thumbnail":""}},
            {"channelid":4,"label":"Hidden","channel":"Hidden","channelnumber":99,"hidden":true}]}"#).unwrap();
        let items = kodi().channel_items(&list.channels[0]);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].kind, ItemKind::Channel);
        assert_eq!(items[0].channel_number.as_deref(), Some("1"));
        assert_eq!(items[0].action.resolve.as_deref(), Some("channel:3"));
        assert!(items[0].logo.as_deref().unwrap().contains("bbc.png"));
        assert_eq!(items[1].title, "The One Show");
        assert_eq!(items[1].start_ms, Some(sdk::epoch_ms(2026, 10, 22, 19, 0, 0, 0)));
        assert_eq!(items[1].end_ms, Some(sdk::epoch_ms(2026, 10, 22, 19, 30, 0, 0)));
        assert_eq!(items[2].title, "EastEnders");
        assert!(items[2].thumbnail.is_none());
        assert!(list.channels[1].hidden);
    }

    #[test]
    fn errors_from_kodi_are_read() {
        let reply: Reply<Channels> = serde_json::from_str(r#"{"id":1,"jsonrpc":"2.0","error":{"code":-32100,"message":"Failed to execute method."}}"#).unwrap();
        assert_eq!(reply.error.unwrap().code, -32100);
        assert!(reply.result.is_none());
        assert_eq!(parse_local("", 0), None);
        assert_eq!(parse_local("0000-00-00 00:00:00", 0), None);
        assert_eq!(base64(b"kodi:s3cret"), "a29kaTpzM2NyZXQ=");
    }

    #[test]
    fn a_missing_address_says_where_to_add_it() {
        assert_eq!(<Kodi as sdk::Plugin>::resolve("movie:12").err().as_deref(), Some("Add the Kodi address in the plugin's settings."));
    }

    #[test]
    fn kodi_on_this_tv_is_within_reach() {
        let hosts = <Kodi as sdk::Plugin>::manifest().fetch_hosts;
        assert!(hosts.iter().any(|h| h == "localhost") && hosts.iter().any(|h| h == "127.0.0.1"));
    }
}
