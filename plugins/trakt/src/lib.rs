//! Trakt: what you paused, the next episode of every show you are watching and your watchlist,
//! whichever service they live on. Trakt knows the title, not the app, so selecting an item
//! searches for it: Lounge's own search, or the TV's. Sign-in is Trakt's device code, shown on
//! the plugin's page until it has been entered at auth.trakt.tv/activate. Something marked as
//! watched in Lounge is added to the history at Trakt, so the next episode comes up.
use lounge_plugin_sdk::{self as sdk, host, mark, parse_iso8601, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Told};
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

pub struct Trakt;

const API: &str = "https://api.trakt.tv";
/// Where Trakt takes every sign-in request; the rest of the API stays at [API].
const AUTH: &str = "https://auth.trakt.tv";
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
// Translators: developer.trakt.tv/apps is where a Trakt app is made, and where its owner links a GitHub account.
const APP_TURNED_AWAY: &str = mark!("Trakt refused this Client ID. Check it against your app at developer.trakt.tv/apps, and link your GitHub account there: Trakt refuses an app without one.");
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
                    help: Some(t!("At developer.trakt.tv/apps link your GitHub account, create an app (any name, redirect urn:ietf:wg:oauth:2.0:oob) and copy its Client ID.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "client_secret".into(),
                    label: t!("Client secret"),
                    kind: SettingKind::Password,
                    required: false,
                    help: Some(t!("Only for an older Trakt app that has one. Leave it empty for a new app.")),
                    default: None,
                    ..Default::default()
                },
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
            sign_in_keys: vec![TOKEN_KEY.into(), PAUSES_KEY.into(), CLEARED_KEY.into(), TRIED_KEY.into()],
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
            // Trakt's own list says what is next for every show in one answer. Where it does
            // not come, each show watched lately is asked about in turn.
            let listed = client.up_next()?;
            let from_the_list = listed.is_some();
            let mut shows: Vec<(Watched, Option<Episode>)> = match listed {
                Some(listed) => listed.into_iter().map(|next| (Watched { last_watched_at: next.progress.last_watched_at, show: next.show }, next.progress.next_episode)).collect(),
                None => client.get_json::<Vec<Watched>>("/sync/watched/shows?extended=noseasons,images")?.into_iter().map(|watched| (watched, None)).collect(),
            };
            shows.retain(|(w, _)| w.show.ids.trakt > 0);
            shows.sort_by_key(|(w, _)| std::cmp::Reverse(w.last_watched_at.as_deref().and_then(parse_iso8601).unwrap_or(0)));
            for (i, (w, next)) in shows.into_iter().take(UP_NEXT_LOOKUPS).enumerate() {
                if up_next >= UP_NEXT_SHOWS {
                    break;
                }
                let next = if from_the_list {
                    next
                } else {
                    match client.get_json::<Progress>(&format!("/shows/{}/progress/watched?hidden=false&specials=false&count_specials=false", w.show.ids.trakt)) {
                        Ok(progress) => progress.next_episode,
                        // Every request after one of these fails the same way.
                        Err(e) if e == host::BUDGET_SPENT || [SIGNED_OUT, PAUSE, APP_TURNED_AWAY].iter().any(|said| e == sdk::tr(said)) => break,
                        Err(e) => {
                            sdk::warn!("{}: {e}", w.show.title);
                            continue;
                        }
                    }
                };
                let next = next.as_ref().filter(|e| !paused_episodes.contains(&e.ids.trakt));
                if let Some(item) = up_next_item(&w, next, (UP_NEXT_LOOKUPS - i) as i32, &open) {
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
    /// How long Trakt wants between two polls, and when it was last asked.
    #[serde(default)]
    interval_ms: i64,
    #[serde(default)]
    asked_ms: i64,
    /// The Client ID the code was asked for with, when that is known.
    #[serde(default)]
    client_id: String,
    /// A sum of the app's details Trakt turned the last poll away for.
    #[serde(default)]
    refused: Option<String>,
}

impl Device {
    /// Whether Trakt was asked so recently that another poll would be too soon.
    fn too_soon(&self, now_ms: i64) -> bool {
        (0..self.interval_ms).contains(&(now_ms - self.asked_ms))
    }

    fn save(&self) {
        host::kv_set(DEVICE_KEY, serde_json::to_string(self).unwrap_or_default().as_bytes());
    }
}

#[derive(Deserialize)]
struct DeviceAnswer {
    device_code: String,
    user_code: String,
    verification_url: String,
    expires_in: i64,
    #[serde(default)]
    interval: i64,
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
        let secret = host::secret("client_secret").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let secret = secret.as_deref();
        let saved: Option<Token> = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let token = match saved {
            Some(t) if !t.due(now_ms) => t,
            Some(t) => {
                let outcome = renew(&client_id, secret, &t, now_ms);
                match after_renewal(t, outcome, now_ms) {
                    Renewed::Use(t) => t,
                    Renewed::SignInAgain => {
                        host::kv_delete(TOKEN_KEY);
                        device_step(&client_id, secret, now_ms)?
                    }
                    Renewed::TryLater(e) => return Err(e),
                }
            }
            None => device_step(&client_id, secret, now_ms)?,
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

    /// Trakt's list of what is up next, or nothing where it does not come or is not a list of
    /// shows. A refusal here says nothing of the sign-in, which the requests around this one
    /// have used.
    fn up_next(&self) -> Result<Option<Vec<UpNext>>, String> {
        let show_by_show = |why: String| {
            sdk::warn!("no use of /sync/progress/up_next ({why}); asking show by show");
            Ok(None)
        };
        let r = match sdk::fetch_online("Trakt", &self.request(&format!("/sync/progress/up_next?extended=images&page=1&limit={UP_NEXT_LOOKUPS}&sort_by=activity&sort_how=desc"))) {
            Ok(r) => r,
            Err(e) if e == host::BUDGET_SPENT => return Err(e),
            Err(_) => return show_by_show("no answer".into()),
        };
        match r.status {
            200 => match serde_json::from_str::<Vec<UpNext>>(&r.body) {
                Ok(listed) if listed.iter().any(|next| next.show.ids.trakt == 0) => show_by_show("an entry names no show".into()),
                // An empty list is taken at its word. Shows with not one next episode among them are not.
                Ok(listed) if !listed.is_empty() && listed.iter().all(|next| next.progress.next_episode.is_none()) => show_by_show("no show has a next episode".into()),
                Ok(listed) => Ok(Some(listed)),
                Err(e) => show_by_show(format!("unexpected answer: {e}")),
            },
            429 => Err(sdk::tr(PAUSE)),
            status => show_by_show(format!("HTTP {status}")),
        }
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_online("Trakt", &self.request(path))?;
        let path = path.split('?').next().unwrap_or(path);
        match r.status {
            401 => {
                expire_token();
                return Err(sdk::tr(SIGNED_OUT));
            }
            403 => {
                sdk::warn!("HTTP 403 for {path}: Trakt does not know the Client ID or has not approved the app");
                return Err(sdk::tr(APP_TURNED_AWAY));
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

/// A post to one of Trakt's sign-in endpoints.
fn post(path: &str, body: serde_json::Value, client_id: &str) -> Result<(u16, String), String> {
    let req = HttpRequest {
        method: "POST".into(),
        url: format!("{AUTH}{path}"),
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
    sdk::unreadable("Trakt", AUTH)
}

/// `body` with the app's client secret, for an app that was given one.
fn with_secret(mut body: serde_json::Value, secret: Option<&str>) -> serde_json::Value {
    if let Some(secret) = secret {
        body["client_secret"] = secret.into();
    }
    body
}

/// The token once the sign-in has gone through, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. An open page refreshes more often than Trakt
/// lets a code be polled, so a refresh that comes too soon only repeats what the last one said.
fn device_step(client_id: &str, secret: Option<&str>, now_ms: i64) -> Result<Token, String> {
    // A code belongs to the app that asked for it, so one from another Client ID is let go.
    let pending: Option<Device> =
        host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|d: &Device| d.expires_ms > now_ms && (d.client_id.is_empty() || d.client_id == client_id));
    let details = sdk::sum(&format!("{client_id}\n{}", secret.unwrap_or_default()));
    if let Some(mut d) = pending {
        if d.too_soon(now_ms) {
            // Details changed since they were refused have not been tried yet, so the code shows.
            return Err(if d.refused.as_deref() == Some(&details) { app_refused(secret) } else { instruction(&d) });
        }
        d.asked_ms = now_ms;
        d.refused = None;
        d.save();
        let (status, body) = post("/oauth/device/token", with_secret(serde_json::json!({ "code": d.device_code, "client_id": client_id }), secret), client_id)?;
        match status {
            200 => {
                let t: TokenAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
                host::kv_delete(DEVICE_KEY);
                return Ok(save_token(&t, now_ms));
            }
            400 | 429 => return Err(instruction(&d)),
            // The code needs no secret and the poll does, so a wrong one shows here. The code is
            // kept, since it still works once the secret is put right. A 403 with no error of
            // Trakt's own in it comes from something in front of Trakt and may pass.
            401 | 403 if status == 401 || names_an_error(&body) => {
                sdk::warn!("HTTP {status} while waiting for the sign-in: Trakt refused the app's details");
                d.refused = Some(details);
                d.save();
                return Err(app_refused(secret));
            }
            418 => {
                host::kv_delete(DEVICE_KEY);
                // Translators: "Refresh now" is the button on the plugin's page on the TV.
                return Err(t!("The sign-in was declined on trakt.tv. Press Refresh now for a new code."));
            }
            // Trakt no longer knows the code, or it was used or ran out, so another is asked for.
            404 | 409 | 410 => host::kv_delete(DEVICE_KEY),
            // Anything else may pass, and the person may be typing the code in.
            _ => {
                sdk::warn!("HTTP {status} while waiting for the sign-in; keeping the code");
                return Err(instruction(&d));
            }
        }
    }
    let (status, body) = post("/oauth/device/code", serde_json::json!({ "client_id": client_id }), client_id)?;
    // Trakt answers so for a Client ID it does not know and for an app it has not approved.
    if status == 403 || status == 401 {
        return Err(sdk::tr(APP_TURNED_AWAY));
    }
    if !(200..300).contains(&status) {
        sdk::warn!("HTTP {status} when asked for a sign-in code");
        return Err(sdk::online_error("Trakt", status));
    }
    let a: DeviceAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
    let d = Device {
        device_code: a.device_code,
        user_code: a.user_code,
        verification_url: a.verification_url,
        expires_ms: now_ms + a.expires_in * 1000,
        interval_ms: a.interval * 1000,
        asked_ms: now_ms,
        client_id: client_id.to_string(),
        refused: None,
    };
    d.save();
    Err(instruction(&d))
}

/// Whether `body` is an answer of Trakt's own that names an error.
fn names_an_error(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body).is_ok_and(|answer| answer.get("error").is_some())
}

/// What the page says when Trakt turns the app away while a code waits.
fn app_refused(secret: Option<&str>) -> String {
    match secret {
        Some(_) => t!("Trakt refused the client secret. Check it against your app at developer.trakt.tv/apps, or clear it if the app has none."),
        None => t!("Trakt refused the sign-in for your Trakt app. If the app at developer.trakt.tv/apps has a client secret, enter it in the plugin's settings."),
    }
}

fn instruction(d: &Device) -> String {
    sdk::sign_in_kept(&d.verification_url, &d.user_code, DEVICE_KEY)
}

fn renew(client_id: &str, secret: Option<&str>, old: &Token, now_ms: i64) -> Result<Token, RenewError> {
    let (status, body) = post(
        "/oauth/token",
        with_secret(serde_json::json!({ "refresh_token": old.refresh, "client_id": client_id, "redirect_uri": "urn:ietf:wg:oauth:2.0:oob", "grant_type": "refresh_token" }), secret),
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
    pub last_watched_at: Option<String>,
    #[serde(default)]
    pub next_episode: Option<Episode>,
}

/// A show in Trakt's list of what is up next, with how far the person is through it.
#[derive(Deserialize, Default)]
struct UpNext {
    #[serde(default)]
    show: Media,
    #[serde(default)]
    progress: Progress,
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

/// The TV's own search for a title: the intent its global search provider answers. A space
/// goes as `%20`, since `Intent.parseUri` does not read `+` as one.
pub fn tv_search_action(title: &str) -> Action {
    Action { view: Some(format!("intent:#Intent;action=android.search.action.GLOBAL_SEARCH;S.query={};end", sdk::url_encode(title))), ..Default::default() }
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

#[cfg(test)]
mod tests;
