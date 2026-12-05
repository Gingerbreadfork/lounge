//! Trakt: what you paused, the next episode of every show you are watching and your watchlist,
//! whichever service they live on. Trakt knows the title, not the app, so selecting an item
//! searches for it: Lounge's own search, or the TV's. Sign-in is Trakt's device code, shown on
//! the plugin's page until it has been entered at trakt.tv/activate. Something marked as
//! watched in Lounge is added to the history at Trakt, so the next episode comes up.
use lounge_plugin_sdk::{self as sdk, host, mark, parse_iso8601, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Told};
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

pub struct Trakt;

const API: &str = "https://api.trakt.tv";
const TOKEN_KEY: &str = "token";
const DEVICE_KEY: &str = "device";
/// Each paused item's id with the numbers Trakt knows its pauses by. Only a refresh writes it.
const PAUSES_KEY: &str = "pauses";
/// The cleared pause a refresh last asked Trakt to delete. Only a refresh writes it.
const TRIED_KEY: &str = "cleared_tried";
/// The pauses of what was marked as watched, for the next refresh to clear at Trakt. Only
/// `told` writes it.
const CLEARED_KEY: &str = "cleared";
/// Most pauses remembered as marked.
const CLEARED_KEPT: usize = 50;
// Translators: "Refresh now" is the button on the plugin's page on the TV.
const SIGNED_OUT: &str = mark!("Trakt no longer accepts this sign-in; it is renewed on the next refresh, or press Refresh now.");
const PAUSE: &str = mark!("Trakt is asking for a pause between requests. It tries again on the next refresh.");
/// Most shows in Up next.
const UP_NEXT_SHOWS: usize = 12;
/// Shows looked at to fill Up next, so ones already caught up on do not leave it short; well
/// inside the host's 64 fetches a refresh.
const UP_NEXT_LOOKUPS: usize = 36;
const WATCHLIST_ITEMS: usize = 24;
const WEEK_MS: i64 = 7 * 86_400_000;
const HOUR_MS: i64 = 3_600_000;

impl sdk::Plugin for Trakt {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.trakt".into(),
            name: "Trakt".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, up next and your watchlist from Trakt, across every service."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["api.trakt.tv".into(), "*.trakt.tv".into()],
            refresh_minutes: 15,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "upnext".into(), title: t!("Up next on Trakt"), style: RowStyle::Landscape },
                RowSpec { id: "watchlist".into(), title: t!("Watchlist on Trakt"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec {
                    key: "client_id".into(),
                    label: t!("Client ID"),
                    kind: SettingKind::Text,
                    required: true,
                    help: Some(t!("At trakt.tv/oauth/applications create an app (any name, redirect urn:ietf:wg:oauth:2.0:oob) and copy its Client ID and Client Secret.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "client_secret".into(), label: t!("Client secret"), kind: SettingKind::Password, required: true, help: None, default: None, ..Default::default() },
                SettingSpec { key: "upnext".into(), label: t!("Up next row"), kind: SettingKind::Toggle, required: false, help: Some(t!("The next episode of each show you are part-way through.")), default: Some("true".into()), ..Default::default() },
                SettingSpec { key: "watchlist".into(), label: t!("Watchlist row"), kind: SettingKind::Toggle, required: false, help: None, default: Some("true".into()), ..Default::default() },
                SettingSpec {
                    key: "tv_search".into(),
                    label: t!("Open with the TV's own search"),
                    kind: SettingKind::Toggle,
                    required: false,
                    help: Some(t!("On, a title opens in the TV's own search, which on Google TV lists where it streams. Off, Lounge searches your apps and plugins for it.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
            ],
            homepage: Some("https://trakt.tv".into()),
            self_signed_servers: false,
            for_apps: Vec::new(),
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
        let marked: Vec<&str> = told.iter().filter(|done| done.what == Deed::Watched).map(|done| done.item.as_str()).collect();
        let ids = |kind: &str| -> Vec<serde_json::Value> {
            let own = format!("resume:{kind}:");
            marked.iter().filter_map(|item| item.strip_prefix(&own)?.parse::<u64>().ok()).map(|id| serde_json::json!({ "ids": { "trakt": id } })).collect()
        };
        let (movies, episodes) = (ids("movie"), ids("episode"));
        if movies.is_empty() && episodes.is_empty() {
            return Ok(());
        }
        let client = Client::kept(host::now_ms())?;
        let (count, body) = (movies.len() + episodes.len(), serde_json::json!({ "movies": movies, "episodes": episodes }));
        let answer = client.send("POST", "/sync/history", Some(body))?;
        if !answer.ok() {
            return Err(format!("Trakt answered HTTP {} when asked to add {count} to the history", answer.status));
        }
        let added: HistoryAnswer = serde_json::from_str(&answer.body).unwrap_or_default();
        sdk::info!("added {} of {count} to the history at Trakt", added.added.movies + added.added.episodes);
        // The pauses are cleared by later refreshes: Trakt takes one change a second, and this was it.
        let pauses: BTreeMap<String, Pauses> = host::kv_get(PAUSES_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        let mut cleared: Vec<u64> = host::kv_get(CLEARED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        for item in marked.iter().filter(|item| item.starts_with("resume:movie:") || item.starts_with("resume:episode:")) {
            let Some(found) = pauses.get(*item) else {
                sdk::info!("no pause of {item} is known, so it stays paused at Trakt; no refresh has listed the pauses since the plugin was installed or updated");
                continue;
            };
            for pause in found.numbers() {
                if !cleared.contains(&pause) {
                    cleared.push(pause);
                }
            }
        }
        let over = cleared.len().saturating_sub(CLEARED_KEPT);
        host::kv_set(CLEARED_KEY, serde_json::to_string(&cleared[over..]).unwrap_or_default().as_bytes());
        Ok(())
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let client = Client::connect(ctx.now_ms)?;
        let tv_search = host::setting("tv_search").map(|v| v == "true").unwrap_or(false);
        let open = |title: &str| if tv_search { tv_search_action(title) } else { Action::search(title) };
        let mut items = Vec::new();

        let mut playback: Vec<Playback> = client.get_json("/sync/playback?extended=full,images&limit=50")?;
        let now = ctx.now_ms;
        // A pause of something since marked as watched is cleared at Trakt and left out here.
        let cleared: Vec<u64> = host::kv_get(CLEARED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        // One at a refresh, since Trakt takes one change a second. They take turns, so one
        // that keeps failing does not hold up the rest.
        let waiting: Vec<u64> = playback.iter().map(|p| p.id).filter(|id| *id > 0 && cleared.contains(id)).collect();
        let last = host::kv_get_string(TRIED_KEY).and_then(|v| v.parse::<u64>().ok());
        if let Some(pause) = next_turn(&waiting, last) {
            host::kv_set(TRIED_KEY, pause.to_string().as_bytes());
            match client.send("DELETE", &format!("/sync/playback/{pause}"), None) {
                Ok(answer) if answer.ok() || answer.status == 404 => {}
                Ok(answer) => sdk::warn!("HTTP {} when clearing a pause at Trakt; it is tried again in turn", answer.status),
                Err(e) => sdk::warn!("clearing a pause at Trakt: {e}"),
            }
        }
        playback.retain(|p| !cleared.contains(&p.id));
        let mut pauses: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for p in &playback {
            if let Some(item) = resume_item(p, &open) {
                // Two pauses of one thing show as one tile, and a mark on it clears both.
                if p.id > 0 {
                    pauses.entry(item.id.clone()).or_default().push(p.id);
                }
                items.push(item);
            }
        }
        host::kv_set(PAUSES_KEY, serde_json::to_string(&pauses).unwrap_or_default().as_bytes());
        let paused = items.len();
        // An episode paused part-way is in Continue watching; Up next would show it twice.
        let paused_episodes: Vec<u64> = playback.iter().filter_map(|p| p.episode.as_ref()).map(|e| e.ids.trakt).filter(|&id| id > 0).collect();

        let mut up_next = 0;
        if host::setting("upnext").map(|v| v != "false").unwrap_or(true) {
            let watched: Vec<Watched> = client.get_json("/sync/watched/shows?extended=noseasons,images")?;
            let mut shows: Vec<&Watched> = watched.iter().filter(|w| w.show.ids.trakt > 0).collect();
            shows.sort_by_key(|w| std::cmp::Reverse(w.last_watched_at.as_deref().and_then(parse_iso8601).unwrap_or(0)));
            for (i, w) in shows.iter().take(UP_NEXT_LOOKUPS).enumerate() {
                if up_next >= UP_NEXT_SHOWS {
                    break;
                }
                let progress: Progress = match client.get_json(&format!("/shows/{}/progress/watched?hidden=false&specials=false&count_specials=false", w.show.ids.trakt)) {
                    Ok(p) => p,
                    // Every request after one of these fails the same way.
                    Err(e) if e == host::BUDGET_SPENT || e == sdk::tr(SIGNED_OUT) || e == sdk::tr(PAUSE) => break,
                    Err(e) => {
                        sdk::warn!("{}: {e}", w.show.title);
                        continue;
                    }
                };
                let next = progress.next_episode.as_ref().filter(|e| !paused_episodes.contains(&e.ids.trakt));
                if let Some(item) = up_next_item(w, next, (UP_NEXT_LOOKUPS - i) as i32, &open) {
                    items.push(item);
                    up_next += 1;
                }
            }
        }

        let mut listed = 0;
        if host::setting("watchlist").map(|v| v != "false").unwrap_or(true) {
            // The newest of each kind, since only the newest of both together are shown.
            let watchlist = || -> Result<Vec<Listed>, String> {
                let mut entries: Vec<Listed> = client.get_json(&format!("/sync/watchlist/movies/added/desc?extended=images&page=1&limit={WATCHLIST_ITEMS}"))?;
                entries.extend(client.get_json::<Vec<Listed>>(&format!("/sync/watchlist/shows/added/desc?extended=images&page=1&limit={WATCHLIST_ITEMS}"))?);
                Ok(entries)
            };
            let mut entries = match watchlist() {
                Ok(entries) => entries,
                // What is already gathered is worth more than a watchlist that did not come.
                Err(e) if !items.is_empty() => {
                    sdk::warn!("watchlist: {e}");
                    Vec::new()
                }
                Err(e) => return Err(e),
            };
            entries.sort_by_key(|l| std::cmp::Reverse(l.listed_at.as_deref().and_then(parse_iso8601).unwrap_or(0)));
            for (i, l) in entries.iter().take(WATCHLIST_ITEMS).enumerate() {
                if let Some(item) = watchlist_item(l, now, (WATCHLIST_ITEMS - i) as i32, &open) {
                    items.push(item);
                    listed += 1;
                }
            }
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{paused} paused, {up_next} up next, {listed} on the watchlist");
        Ok(items)
    }
}

sdk::export_plugin!(Trakt);

/// The pause to clear at this refresh: the lowest numbered after the one tried last, or the
/// lowest of all once every one has had its turn.
fn next_turn(waiting: &[u64], last: Option<u64>) -> Option<u64> {
    let after = last.and_then(|last| waiting.iter().copied().filter(|id| *id > last).min());
    after.or_else(|| waiting.iter().copied().min())
}

/// An item's pauses as the store keeps them. A version before kept one number for each item.
#[derive(Deserialize)]
#[serde(untagged)]
enum Pauses {
    One(u64),
    Many(Vec<u64>),
}

impl Pauses {
    fn numbers(&self) -> Vec<u64> {
        match self {
            Pauses::One(id) => vec![*id],
            Pauses::Many(ids) => ids.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Signing in: Trakt's device code, one step per refresh
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: String,
    expires_ms: i64,
    /// How long Trakt said the token lasts; 0 for a token saved before this was kept.
    #[serde(default)]
    lifetime_ms: i64,
}

impl Token {
    /// Renewal is due once a fifth of the token's life is left, and always an hour ahead.
    fn due(&self, now_ms: i64) -> bool {
        let ahead = if self.lifetime_ms > 0 { (self.lifetime_ms / 5).max(HOUR_MS) } else { WEEK_MS };
        self.expires_ms - now_ms < ahead
    }
}

/// Why a renewal failed: Trakt refused the refresh token, or no usable answer came back.
enum RenewError {
    Refused(u16),
    Failed(String),
}

/// What follows a renewal: the token to use, a new sign-in, or an error until the next refresh.
enum Renewed {
    Use(Token),
    SignInAgain,
    TryLater(String),
}

fn after_renewal(current: Token, outcome: Result<Token, RenewError>, now_ms: i64) -> Renewed {
    match outcome {
        Ok(fresh) => Renewed::Use(fresh),
        // Only a refresh token Trakt refuses needs the person to sign in again.
        Err(RenewError::Refused(status)) => {
            sdk::warn!("Trakt refused to renew the sign-in (HTTP {status}); signing in again");
            Renewed::SignInAgain
        }
        // Anything else may pass, so the current token serves while it lasts.
        Err(RenewError::Failed(e)) if current.expires_ms > now_ms => {
            sdk::warn!("could not renew the sign-in ({e}); using the current one");
            Renewed::Use(current)
        }
        Err(RenewError::Failed(e)) => {
            sdk::warn!("could not renew the sign-in ({e})");
            Renewed::TryLater(t!("Could not renew the Trakt sign-in. It tries again on the next refresh."))
        }
    }
}

/// Marks the saved token as spent, so the next refresh renews it with the refresh token.
fn expire_token() {
    if let Some(mut t) = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice::<Token>(&v).ok()) {
        t.expires_ms = 0;
        host::kv_set(TOKEN_KEY, serde_json::to_string(&t).unwrap_or_default().as_bytes());
    }
}

#[derive(Serialize, Deserialize)]
struct Device {
    device_code: String,
    user_code: String,
    verification_url: String,
    expires_ms: i64,
}

#[derive(Deserialize)]
struct DeviceAnswer {
    device_code: String,
    user_code: String,
    verification_url: String,
    expires_in: i64,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
}

struct Client {
    client_id: String,
    token: String,
}

impl Client {
    /// A signed-in client, or the one sentence the plugin's page should show to get there.
    fn connect(now_ms: i64) -> Result<Client, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let client_id = host::required_setting("client_id", &t!("client ID"))?.trim().to_string();
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let secret = host::secret("client_secret").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(|| sdk::not_set(&t!("client secret")))?;
        let saved: Option<Token> = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let token = match saved {
            Some(t) if !t.due(now_ms) => t,
            Some(t) => {
                let outcome = renew(&client_id, &secret, &t, now_ms);
                match after_renewal(t, outcome, now_ms) {
                    Renewed::Use(t) => t,
                    Renewed::SignInAgain => {
                        host::kv_delete(TOKEN_KEY);
                        device_step(&client_id, &secret, now_ms)?
                    }
                    Renewed::TryLater(e) => return Err(e),
                }
            }
            None => device_step(&client_id, &secret, now_ms)?,
        };
        Ok(Client { client_id, token: token.access })
    }

    /// The client for the sign-in a refresh left, for a call that must not renew it: a refresh
    /// may be renewing it at the same moment, and Trakt takes each refresh token once.
    fn kept(now_ms: i64) -> Result<Client, String> {
        let client_id = host::setting("client_id").map(|id| id.trim().to_string()).filter(|id| !id.is_empty()).ok_or("the client ID is not set")?;
        let saved: Option<Token> = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let token = saved.filter(|token| token.expires_ms > now_ms).ok_or("there is no sign-in in use; the next refresh makes one")?;
        Ok(Client { client_id, token: token.access })
    }

    fn request(&self, path: &str) -> HttpRequest {
        HttpRequest::get(format!("{API}{path}"))
            .header("Content-Type", "application/json")
            .header("trakt-api-version", "2")
            .header("trakt-api-key", &self.client_id)
            .header("Authorization", &format!("Bearer {}", self.token))
    }

    /// Sends a change to Trakt and returns its answer, whatever the status.
    fn send(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Result<sdk::HttpResponse, String> {
        let request = HttpRequest { method: method.into(), body: body.map(|body| body.to_string()), ..self.request(path) };
        sdk::fetch_online("Trakt", &request)
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_online("Trakt", &self.request(path))?;
        let path = path.split('?').next().unwrap_or(path);
        match r.status {
            401 => {
                expire_token();
                return Err(sdk::tr(SIGNED_OUT));
            }
            429 => return Err(sdk::tr(PAUSE)),
            s if !(200..300).contains(&s) => {
                sdk::warn!("HTTP {s} for {path}");
                return Err(sdk::online_error("Trakt", s));
            }
            _ => {}
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable("Trakt", API)
        })
    }
}

fn post(path: &str, body: serde_json::Value, client_id: &str) -> Result<(u16, String), String> {
    let req = HttpRequest {
        method: "POST".into(),
        url: format!("{API}{path}"),
        headers: [("Content-Type".to_string(), "application/json".to_string()), ("trakt-api-version".to_string(), "2".to_string()), ("trakt-api-key".to_string(), client_id.to_string())].into_iter().collect(),
        body: Some(body.to_string()),
        timeout_ms: 0,
        ..Default::default()
    };
    let r = sdk::fetch_online("Trakt", &req)?;
    Ok((r.status, r.body))
}

/// The error for a sign-in answer that cannot be read; the cause goes to the log.
fn unreadable_sign_in(e: serde_json::Error) -> String {
    sdk::warn!("unexpected sign-in answer: {e}");
    sdk::unreadable("Trakt", API)
}

/// The token once the sign-in has gone through, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. One poll per refresh is all the host's rhythm
/// allows.
fn device_step(client_id: &str, secret: &str, now_ms: i64) -> Result<Token, String> {
    let pending: Option<Device> = host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|d: &Device| d.expires_ms > now_ms);
    if let Some(d) = pending {
        let (status, body) = post("/oauth/device/token", serde_json::json!({ "code": d.device_code, "client_id": client_id, "client_secret": secret }), client_id)?;
        match status {
            200 => {
                let t: TokenAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
                host::kv_delete(DEVICE_KEY);
                return Ok(save_token(&t, now_ms));
            }
            400 | 429 => return Err(instruction(&d)),
            418 => {
                host::kv_delete(DEVICE_KEY);
                // Translators: "Refresh now" is the button on the plugin's page on the TV.
                return Err(t!("The sign-in was declined on trakt.tv. Press Refresh now for a new code."));
            }
            // Trakt no longer knows the code, or it was used or ran out, so another is asked for.
            404 | 409 | 410 => host::kv_delete(DEVICE_KEY),
            // Anything else may pass, and the person may be typing the code in.
            _ => return Err(instruction(&d)),
        }
    }
    let (status, body) = post("/oauth/device/code", serde_json::json!({ "client_id": client_id }), client_id)?;
    if status == 403 || status == 401 {
        return Err(t!("Trakt does not know this Client ID. Check it against your app at trakt.tv/oauth/applications."));
    }
    if !(200..300).contains(&status) {
        sdk::warn!("HTTP {status} when asked for a sign-in code");
        return Err(sdk::online_error("Trakt", status));
    }
    let a: DeviceAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
    let d = Device { device_code: a.device_code, user_code: a.user_code, verification_url: a.verification_url, expires_ms: now_ms + a.expires_in * 1000 };
    host::kv_set(DEVICE_KEY, serde_json::to_string(&d).unwrap_or_default().as_bytes());
    Err(instruction(&d))
}

fn instruction(d: &Device) -> String {
    sdk::sign_in_kept(&d.verification_url, &d.user_code, DEVICE_KEY)
}

fn renew(client_id: &str, secret: &str, old: &Token, now_ms: i64) -> Result<Token, RenewError> {
    let (status, body) = post(
        "/oauth/token",
        serde_json::json!({ "refresh_token": old.refresh, "client_id": client_id, "client_secret": secret, "redirect_uri": "urn:ietf:wg:oauth:2.0:oob", "grant_type": "refresh_token" }),
        client_id,
    )
    .map_err(RenewError::Failed)?;
    if matches!(status, 400 | 401) {
        return Err(RenewError::Refused(status));
    }
    if !(200..300).contains(&status) {
        return Err(RenewError::Failed(format!("HTTP {status}")));
    }
    let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| RenewError::Failed(e.to_string()))?;
    Ok(save_token(&t, now_ms))
}

fn save_token(t: &TokenAnswer, now_ms: i64) -> Token {
    let lifetime_ms = t.expires_in * 1000;
    let token = Token { access: t.access_token.clone(), refresh: t.refresh_token.clone(), expires_ms: now_ms + lifetime_ms, lifetime_ms };
    host::kv_set(TOKEN_KEY, serde_json::to_string(&token).unwrap_or_default().as_bytes());
    token
}

// ---------------------------------------------------------------------------
// What Trakt sends
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Ids {
    #[serde(default)]
    pub trakt: u64,
    #[serde(default)]
    pub slug: Option<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Images {
    #[serde(default)]
    pub poster: Vec<String>,
    #[serde(default)]
    pub fanart: Vec<String>,
    #[serde(default)]
    pub screenshot: Vec<String>,
    #[serde(default)]
    pub thumb: Vec<String>,
}

impl Images {
    fn first(list: &[String]) -> Option<String> {
        list.first().map(|u| if u.contains("://") { u.clone() } else { format!("https://{u}") })
    }
    fn poster(&self) -> Option<String> {
        Self::first(&self.poster)
    }
    fn wide(&self) -> Option<String> {
        Self::first(&self.fanart).or_else(|| Self::first(&self.screenshot)).or_else(|| Self::first(&self.thumb))
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Media {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: Option<u32>,
    #[serde(default)]
    pub ids: Ids,
    /// Minutes.
    #[serde(default)]
    pub runtime: Option<u32>,
    #[serde(default)]
    pub images: Images,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Episode {
    #[serde(default)]
    pub season: u32,
    #[serde(default)]
    pub number: u32,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub ids: Ids,
    #[serde(default)]
    pub runtime: Option<u32>,
    #[serde(default)]
    pub images: Images,
}

/// What Trakt says of a request to add to the history.
#[derive(Deserialize, Default)]
struct HistoryAnswer {
    #[serde(default)]
    added: HistoryCount,
}

#[derive(Deserialize, Default)]
struct HistoryCount {
    #[serde(default)]
    movies: u32,
    #[serde(default)]
    episodes: u32,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Playback {
    /// The number Trakt knows this pause by.
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub progress: f32,
    #[serde(default)]
    pub paused_at: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub movie: Option<Media>,
    #[serde(default)]
    pub show: Option<Media>,
    #[serde(default)]
    pub episode: Option<Episode>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Watched {
    #[serde(default)]
    pub last_watched_at: Option<String>,
    #[serde(default)]
    pub show: Media,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Progress {
    #[serde(default)]
    pub next_episode: Option<Episode>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Listed {
    #[serde(default)]
    pub listed_at: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub movie: Option<Media>,
    #[serde(default)]
    pub show: Option<Media>,
}

/// The TV's own search for a title: the intent its global search provider answers.
pub fn tv_search_action(title: &str) -> Action {
    Action { view: Some(format!("intent:#Intent;action=android.search.action.GLOBAL_SEARCH;S.query={};end", uri_encode(title))), ..Default::default() }
}

pub fn resume_item(p: &Playback, open: &dyn Fn(&str) -> Action) -> Option<Item> {
    let paused = p.paused_at.as_deref().and_then(parse_iso8601);
    let progress = (p.progress / 100.0).clamp(0.0, 1.0);
    let item = match p.kind.as_str() {
        "movie" => {
            let m = p.movie.as_ref()?;
            Item {
                id: format!("resume:movie:{}", m.ids.trakt),
                kind: ItemKind::Resume,
                title: m.title.clone(),
                subtitle: m.year.map(|y| y.to_string()),
                year: m.year.map(|y| y as i32),
                duration_ms: m.runtime.map(|r| i64::from(r) * 60_000),
                poster: m.images.poster(),
                thumbnail: m.images.wide(),
                action: open(&m.title),
                ..Default::default()
            }
        }
        "episode" => {
            let (s, e) = (p.show.as_ref()?, p.episode.as_ref()?);
            Item {
                id: format!("resume:episode:{}", e.ids.trakt),
                kind: ItemKind::Resume,
                title: s.title.clone(),
                subtitle: e.title.clone().filter(|t| !t.is_empty()),
                season: Some(e.season.to_string()),
                episode: Some(e.number.to_string()),
                year: s.year.map(|y| y as i32),
                duration_ms: e.runtime.or(s.runtime).map(|r| i64::from(r) * 60_000),
                poster: s.images.poster(),
                thumbnail: e.images.wide().or_else(|| s.images.wide()),
                action: open(&s.title),
                ..Default::default()
            }
        }
        _ => return None,
    };
    if item.title.trim().is_empty() {
        return None;
    }
    Some(Item {
        progress: Some(progress),
        position_ms: item.duration_ms.map(|d| (d as f32 * progress) as i64),
        last_used_ms: paused,
        ..item
    })
}

pub fn up_next_item(w: &Watched, next: Option<&Episode>, weight: i32, open: &dyn Fn(&str) -> Action) -> Option<Item> {
    let e = next?;
    if w.show.title.trim().is_empty() {
        return None;
    }
    Some(Item {
        id: format!("next:{}", w.show.ids.trakt),
        kind: ItemKind::Program,
        title: w.show.title.clone(),
        subtitle: e.title.clone().filter(|t| !t.is_empty()),
        season: Some(e.season.to_string()),
        episode: Some(e.number.to_string()),
        year: w.show.year.map(|y| y as i32),
        added_ms: w.last_watched_at.as_deref().and_then(parse_iso8601),
        poster: w.show.images.poster(),
        thumbnail: e.images.wide().or_else(|| w.show.images.wide()),
        row: Some("upnext".into()),
        weight,
        action: open(&w.show.title),
        ..Default::default()
    })
}

pub fn watchlist_item(l: &Listed, now_ms: i64, weight: i32, open: &dyn Fn(&str) -> Action) -> Option<Item> {
    let m = match l.kind.as_str() {
        "movie" => l.movie.as_ref()?,
        "show" => l.show.as_ref()?,
        _ => return None,
    };
    if m.title.trim().is_empty() {
        return None;
    }
    let listed = l.listed_at.as_deref().and_then(parse_iso8601);
    Some(Item {
        id: format!("list:{}:{}", l.kind, m.ids.trakt),
        kind: ItemKind::Program,
        title: m.title.clone(),
        subtitle: m.year.map(|y| y.to_string()),
        year: m.year.map(|y| y as i32),
        added_ms: listed,
        is_new: listed.is_some_and(|t| now_ms - t < WEEK_MS),
        poster: m.images.poster(),
        thumbnail: m.images.wide(),
        row: Some("watchlist".into()),
        weight,
        action: open(&m.title),
        ..Default::default()
    })
}

/// Percent-encoding as `Intent.parseUri` undoes it: no plus signs for spaces.
fn uri_encode(s: &str) -> String {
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
    use sdk::Plugin;

    const PLAYBACK: &str = r#"[
      {"progress": 25.5, "paused_at": "2026-10-20T22:01:32.000Z", "id": 13, "type": "movie",
       "movie": {"title": "Charade", "year": 1963, "runtime": 113, "ids": {"trakt": 100, "slug": "charade-1963"},
                 "images": {"fanart": ["walter.trakt.tv/images/movies/000/000/100/fanarts/medium/a.jpg"], "poster": ["walter.trakt.tv/images/movies/000/000/100/posters/thumb/p.jpg"]}}},
      {"progress": 60, "paused_at": "2026-10-21T20:00:00.000Z", "id": 14, "type": "episode",
       "episode": {"season": 2, "number": 4, "title": "Honeydew", "runtime": 30, "ids": {"trakt": 555}, "images": {"screenshot": ["walter.trakt.tv/images/episodes/000/000/555/screenshots/medium/s.jpg"]}},
       "show": {"title": "The Bear", "year": 2022, "ids": {"trakt": 1390}, "images": {"poster": ["walter.trakt.tv/images/shows/000/001/390/posters/thumb/p.jpg"]}}},
      {"progress": 10, "type": "podcast"}
    ]"#;

    #[test]
    fn paused_playback_becomes_resume_points() {
        let list: Vec<Playback> = serde_json::from_str(PLAYBACK).unwrap();
        let open = |t: &str| Action::search(t);
        let items: Vec<Item> = list.iter().filter_map(|p| resume_item(p, &open)).collect();
        assert_eq!(items.len(), 2);
        let movie = &items[0];
        assert_eq!(movie.id, "resume:movie:100");
        assert_eq!(movie.kind, ItemKind::Resume);
        assert_eq!(movie.progress, Some(0.255));
        assert_eq!(movie.duration_ms, Some(113 * 60_000));
        assert_eq!(movie.position_ms, Some((113.0 * 60_000.0 * 0.255) as i64));
        assert_eq!(movie.last_used_ms, parse_iso8601("2026-10-20T22:01:32.000Z"));
        assert_eq!(movie.thumbnail.as_deref(), Some("https://walter.trakt.tv/images/movies/000/000/100/fanarts/medium/a.jpg"));
        assert_eq!(movie.action.search.as_deref(), Some("Charade"));
        let ep = &items[1];
        assert_eq!(ep.title, "The Bear");
        assert_eq!(ep.subtitle.as_deref(), Some("Honeydew"));
        assert_eq!((ep.season.as_deref(), ep.episode.as_deref()), (Some("2"), Some("4")));
        assert!(ep.thumbnail.as_deref().unwrap().contains("screenshots"));
        assert!(ep.poster.as_deref().unwrap().contains("posters"));
    }

    #[test]
    fn the_next_episode_and_the_watchlist_fill_their_rows() {
        let w: Watched = serde_json::from_str(r#"{"plays": 56, "last_watched_at": "2026-10-19T09:00:00.000Z", "show": {"title": "Severance", "year": 2022, "ids": {"trakt": 7}, "images": {"fanart": ["walter.trakt.tv/f.jpg"]}}}"#).unwrap();
        let p: Progress = serde_json::from_str(r#"{"aired": 19, "completed": 12, "next_episode": {"season": 2, "number": 3, "title": "Who Is Alive?", "ids": {"trakt": 9}}}"#).unwrap();
        let open = |t: &str| tv_search_action(t);
        let item = up_next_item(&w, p.next_episode.as_ref(), 5, &open).unwrap();
        assert_eq!(item.row.as_deref(), Some("upnext"));
        assert_eq!(item.subtitle.as_deref(), Some("Who Is Alive?"));
        assert_eq!(item.thumbnail.as_deref(), Some("https://walter.trakt.tv/f.jpg"));
        assert_eq!(item.action.view.as_deref(), Some("intent:#Intent;action=android.search.action.GLOBAL_SEARCH;S.query=Severance;end"));
        let done: Progress = serde_json::from_str(r#"{"aired": 19, "completed": 19, "next_episode": null}"#).unwrap();
        assert!(up_next_item(&w, done.next_episode.as_ref(), 5, &open).is_none());

        let l: Vec<Listed> = serde_json::from_str(r#"[{"rank": 1, "listed_at": "2026-10-21T10:00:00.000Z", "type": "movie", "movie": {"title": "Metropolis", "year": 1927, "ids": {"trakt": 3}}},
            {"rank": 2, "listed_at": "2026-01-01T10:00:00.000Z", "type": "show", "show": {"title": "Patience", "year": 2024, "ids": {"trakt": 4}}}]"#).unwrap();
        let now = parse_iso8601("2026-10-22T00:00:00Z").unwrap();
        let a = watchlist_item(&l[0], now, 2, &open).unwrap();
        assert_eq!(a.id, "list:movie:3");
        assert!(a.is_new);
        assert_eq!(a.row.as_deref(), Some("watchlist"));
        let b = watchlist_item(&l[1], now, 1, &open).unwrap();
        assert_eq!(b.id, "list:show:4");
        assert!(!b.is_new);
        assert_eq!(uri_encode("The Bear & co"), "The%20Bear%20%26%20co");
    }

    #[test]
    fn the_sign_in_instruction_names_the_code() {
        let d = Device { device_code: "x".into(), user_code: "5055CC52".into(), verification_url: "https://trakt.tv/activate".into(), expires_ms: 0 };
        assert_eq!(instruction(&d), "Sign in: on your phone open trakt.tv/activate and enter 5055CC52, then press Refresh now here.");
        // Off the TV no setting is filled in, so the first one asked for is named.
        assert_eq!(Client::connect(0).err().as_deref(), Some("Add the client ID in the plugin's settings."));
    }

    /// A TV signed in to Trakt, with the settings filled in.
    fn signed_in() -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<Trakt>();
        tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
        tv.keep(TOKEN_KEY, r#"{"access":"tok","refresh":"r","expires_ms":9000000000000,"lifetime_ms":7776000000}"#);
        tv
    }

    fn answer(status: u16, body: &str) -> sdk::HttpResponse {
        sdk::HttpResponse { status, body: body.into(), ..Default::default() }
    }

    fn word(what: Deed, item: &str) -> Told {
        Told { what, item: item.into() }
    }

    #[test]
    fn a_mark_is_added_to_the_history_and_its_pause_cleared_at_the_next_refresh() {
        let tv = signed_in();
        tv.set("upnext", "false").set("watchlist", "false");
        tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), PLAYBACK);
        let shown = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap();
        assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100", "resume:episode:555"]);
        // A show's year is what tells it from another of the same name.
        assert_eq!(shown.iter().map(|item| item.year).collect::<Vec<_>>(), [Some(1963), Some(2022)]);

        // The mark on the episode goes to the history in one request that carries the sign-in.
        // A hide, and a mark on something that is not a pause, ask nothing of Trakt.
        tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":0,"episodes":1},"not_found":{"movies":[],"episodes":[]}}"#));
        Trakt::told(&[word(Deed::Hidden, "resume:movie:100"), word(Deed::Watched, "resume:episode:555"), word(Deed::Watched, "next:1390"), word(Deed::Shown, "list:movie:3")]).unwrap();
        let sent = tv.requests().into_iter().filter(|r| r.method == "POST").collect::<Vec<_>>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].url, format!("{API}/sync/history"));
        assert_eq!(sent[0].headers.get("Authorization").map(String::as_str), Some("Bearer tok"));
        assert_eq!(serde_json::from_str::<serde_json::Value>(sent[0].body.as_deref().unwrap()).unwrap(), serde_json::json!({ "movies": [], "episodes": [{ "ids": { "trakt": 555 } }] }));
        assert!(tv.logs().iter().any(|line| line == "info: added 1 of 1 to the history at Trakt"), "{:?}", tv.logs());

        // The next refresh clears that pause at Trakt and no longer shows it. The film's stays.
        tv.answer_with("DELETE", &format!("{API}/sync/playback/14"), answer(204, ""));
        let shown = Trakt::refresh(&RefreshContext { now_ms: 2_000, ..Default::default() }).unwrap();
        assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100"]);
        let cleared: Vec<String> = tv.requests().into_iter().filter(|r| r.method == "DELETE").map(|r| r.url).collect();
        assert_eq!(cleared, [format!("{API}/sync/playback/14")]);
    }

    #[test]
    fn only_the_newest_of_the_watchlist_is_asked_for() {
        let tv = signed_in();
        tv.set("upnext", "false");
        tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), "[]");
        tv.answer(
            &format!("{API}/sync/watchlist/movies/added/desc?extended=images&page=1&limit=24"),
            r#"[{"listed_at": "2026-10-21T10:00:00.000Z", "type": "movie", "movie": {"title": "Metropolis", "year": 1927, "ids": {"trakt": 3}}}]"#,
        );
        tv.answer(
            &format!("{API}/sync/watchlist/shows/added/desc?extended=images&page=1&limit=24"),
            r#"[{"listed_at": "2026-10-22T10:00:00.000Z", "type": "show", "show": {"title": "Patience", "year": 2024, "ids": {"trakt": 4}}}]"#,
        );
        let shown = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap();
        assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["list:show:4", "list:movie:3"]);
        assert_eq!(tv.requests().len(), 3);
    }

    #[test]
    fn a_mark_that_cannot_be_passed_on_says_why_and_leaves_the_sign_in_alone() {
        // With nothing told that Trakt keeps, nothing is asked and no sign-in is needed.
        let tv = sdk::testing::Host::of::<Trakt>();
        assert_eq!(Trakt::told(&[word(Deed::Hidden, "resume:episode:555"), word(Deed::Watched, "list:show:4")]), Ok(()));
        assert!(tv.requests().is_empty());
        // With no sign-in in use the mark is not sent, and none is started from here.
        tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
        assert!(Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap_err().contains("no sign-in in use"));
        tv.keep(TOKEN_KEY, r#"{"access":"tok","refresh":"r","expires_ms":500,"lifetime_ms":100}"#);
        assert!(Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap_err().contains("no sign-in in use"));
        assert!(tv.requests().is_empty());
        drop(tv);

        // A refusal is an error for the log, and the kept sign-in is as it was for the refresh.
        let tv = signed_in();
        let before = tv.kept(TOKEN_KEY);
        tv.answer_with("POST", &format!("{API}/sync/history"), answer(401, ""));
        assert_eq!(Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap_err(), "Trakt answered HTTP 401 when asked to add 1 to the history");
        assert_eq!(tv.kept(TOKEN_KEY), before);
        assert_eq!(tv.kept(CLEARED_KEY), None);
    }

    #[test]
    fn only_so_many_cleared_pauses_are_remembered_and_a_new_pause_of_the_same_thing_is_kept() {
        let tv = signed_in();
        tv.set("upnext", "false").set("watchlist", "false");
        let earlier: Vec<u64> = (101..=100 + CLEARED_KEPT as u64).collect();
        tv.keep(CLEARED_KEY, serde_json::to_string(&earlier).unwrap());
        // Pauses as the version before kept them, one number for each item.
        tv.keep(PAUSES_KEY, r#"{"resume:episode:555":14}"#);
        tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":0,"episodes":1}}"#));
        Trakt::told(&[word(Deed::Watched, "resume:episode:555")]).unwrap();
        let kept: Vec<u64> = serde_json::from_slice(&tv.kept(CLEARED_KEY).unwrap()).unwrap();
        assert_eq!((kept.len(), kept[0], *kept.last().unwrap()), (CLEARED_KEPT, 102, 14));

        // The same episode paused again is another pause to Trakt, and is shown.
        let again = PLAYBACK.replace(r#""id": 14"#, r#""id": 15"#);
        tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), &again);
        let shown = Trakt::refresh(&RefreshContext { now_ms: 2_000, ..Default::default() }).unwrap();
        assert!(shown.iter().any(|item| item.id == "resume:episode:555"));
        assert!(tv.requests().iter().all(|r| r.method != "DELETE"));
        // A pause that could not be cleared is left out all the same, and tried again.
        tv.keep(CLEARED_KEY, "[15]");
        tv.answer_with("DELETE", &format!("{API}/sync/playback/15"), answer(429, ""));
        let shown = Trakt::refresh(&RefreshContext { now_ms: 3_000, ..Default::default() }).unwrap();
        assert!(shown.iter().all(|item| item.id != "resume:episode:555"));
        assert!(tv.logs().iter().any(|line| line.contains("HTTP 429 when clearing a pause")), "{:?}", tv.logs());
    }

    #[test]
    fn cleared_pauses_take_turns_so_one_that_keeps_failing_holds_up_none() {
        let tv = signed_in();
        tv.set("upnext", "false").set("watchlist", "false");
        tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), PLAYBACK);
        tv.keep(CLEARED_KEY, "[13,14]");
        tv.answer_with("DELETE", &format!("{API}/sync/playback/13"), answer(500, ""));
        tv.answer_with("DELETE", &format!("{API}/sync/playback/14"), answer(500, ""));
        let deleted = || tv.requests().into_iter().filter(|r| r.method == "DELETE").map(|r| r.url.rsplit('/').next().unwrap().to_string()).collect::<Vec<_>>();
        for now_ms in [2_000, 3_000, 4_000] {
            let shown = Trakt::refresh(&RefreshContext { now_ms, ..Default::default() }).unwrap();
            assert!(shown.is_empty());
        }
        assert_eq!(deleted(), ["13", "14", "13"]);
    }

    #[test]
    fn a_mark_clears_every_pause_of_the_thing() {
        let tv = signed_in();
        tv.set("upnext", "false").set("watchlist", "false");
        // Trakt lists two pauses of the same episode.
        let twice = PLAYBACK.replacen(r#"{"progress": 10, "type": "podcast"}"#, r#"{"progress": 30, "paused_at": "2026-10-19T20:00:00.000Z", "id": 16, "type": "episode", "episode": {"season": 2, "number": 4, "ids": {"trakt": 555}}, "show": {"title": "The Bear", "year": 2022, "ids": {"trakt": 1390}}}"#, 1);
        tv.answer(&format!("{API}/sync/playback?extended=full,images&limit=50"), &twice);
        let shown = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap();
        assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100", "resume:episode:555"]);

        tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":0,"episodes":1}}"#));
        Trakt::told(&[word(Deed::Watched, "resume:episode:555")]).unwrap();
        assert_eq!(serde_json::from_slice::<Vec<u64>>(&tv.kept(CLEARED_KEY).unwrap()).unwrap(), [14, 16]);

        // Neither pause comes back under the tile, and each is cleared at a refresh of its own.
        tv.answer_with("DELETE", &format!("{API}/sync/playback/14"), answer(204, ""));
        tv.answer_with("DELETE", &format!("{API}/sync/playback/16"), answer(204, ""));
        for now_ms in [2_000, 3_000] {
            let shown = Trakt::refresh(&RefreshContext { now_ms, ..Default::default() }).unwrap();
            assert_eq!(shown.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["resume:movie:100"]);
        }
        let deleted: Vec<String> = tv.requests().into_iter().filter(|r| r.method == "DELETE").map(|r| r.url).collect();
        assert_eq!(deleted, [format!("{API}/sync/playback/14"), format!("{API}/sync/playback/16")]);
    }

    #[test]
    fn a_mark_before_any_refresh_has_listed_the_pauses_says_its_pause_stays() {
        let tv = signed_in();
        tv.answer_with("POST", &format!("{API}/sync/history"), answer(201, r#"{"added":{"movies":1,"episodes":0}}"#));
        Trakt::told(&[word(Deed::Watched, "resume:movie:100")]).unwrap();
        assert!(tv.requests().iter().any(|r| r.url == format!("{API}/sync/history")));
        assert!(tv.logs().iter().any(|line| line.starts_with("info: no pause of resume:movie:100 is known, so it stays paused at Trakt")), "{:?}", tv.logs());
        assert_eq!(serde_json::from_slice::<Vec<u64>>(&tv.kept(CLEARED_KEY).unwrap()).unwrap(), Vec::<u64>::new());
    }

    #[test]
    fn a_sign_in_code_outlives_a_bad_answer_from_trakt() {
        let tv = sdk::testing::Host::of::<Trakt>();
        tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
        tv.keep(DEVICE_KEY, r#"{"device_code":"dev","user_code":"5055CC52","verification_url":"https://trakt.tv/activate","expires_ms":600000}"#);
        // A fault at Trakt while the code is being typed in leaves the same code on the page.
        tv.answer_with("POST", &format!("{API}/oauth/device/token"), answer(502, ""));
        let said = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap_err();
        assert!(said.contains("5055CC52"), "{said}");
        assert!(tv.kept(DEVICE_KEY).is_some());
        assert_eq!(tv.requests().len(), 1);
        drop(tv);

        // A code that has run out at Trakt is let go, and a new one asked for.
        let tv = sdk::testing::Host::of::<Trakt>();
        tv.set("client_id", "id").set("client_secret", "secret").at(1_000);
        tv.keep(DEVICE_KEY, r#"{"device_code":"dev","user_code":"5055CC52","verification_url":"https://trakt.tv/activate","expires_ms":600000}"#);
        tv.answer_with("POST", &format!("{API}/oauth/device/token"), answer(410, ""));
        tv.answer_with("POST", &format!("{API}/oauth/device/code"), answer(200, r#"{"device_code":"new","user_code":"A1B2C3D4","verification_url":"https://trakt.tv/activate","expires_in":600,"interval":5}"#));
        let said = Trakt::refresh(&RefreshContext { now_ms: 1_000, ..Default::default() }).unwrap_err();
        assert!(said.contains("A1B2C3D4") && !said.contains("5055CC52"), "{said}");
    }

    fn token(expires_ms: i64, lifetime_ms: i64) -> Token {
        Token { access: "old".into(), refresh: "r".into(), expires_ms, lifetime_ms }
    }

    #[test]
    fn renewal_is_due_when_a_fifth_of_the_life_is_left() {
        let day = 86_400_000;
        assert!(!token(day, day).due(0));
        assert!(!token(day, day).due(day - 5 * HOUR_MS));
        assert!(token(day, day).due(day - 4 * HOUR_MS));
        assert!(!token(90 * day, 90 * day).due(60 * day));
        assert!(token(90 * day, 90 * day).due(75 * day));
        // A token saved before its lifetime was kept renews a week ahead, as it did.
        let old: Token = serde_json::from_str(r#"{"access": "a", "refresh": "r", "expires_ms": 1000000000}"#).unwrap();
        assert!(old.due(1_000_000_000 - WEEK_MS + 1));
        assert!(!old.due(1_000_000_000 - WEEK_MS - 1));
    }

    #[test]
    fn only_a_refused_renewal_asks_for_a_new_sign_in() {
        assert!(matches!(after_renewal(token(10, 10), Err(RenewError::Refused(401)), 0), Renewed::SignInAgain));
        assert!(matches!(after_renewal(token(10, 10), Err(RenewError::Failed("HTTP 503".into())), 0), Renewed::Use(t) if t.access == "old"));
        assert!(matches!(after_renewal(token(10, 10), Err(RenewError::Failed("timed out".into())), 20), Renewed::TryLater(e) if e == "Could not renew the Trakt sign-in. It tries again on the next refresh."));
        assert!(matches!(after_renewal(token(10, 10), Ok(token(99, 99)), 0), Renewed::Use(t) if t.expires_ms == 99));
    }
}
