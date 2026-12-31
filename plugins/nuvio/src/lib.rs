//! Nuvio: what you paused, what is up next and the library of your Nuvio account, read from
//! the sync backend the Nuvio apps share, on nuvio.tv or self-hosted. Nuvio keeps only ids and
//! positions there, so names and pictures come from the library, Cinemeta and, for TMDB ids,
//! TMDB. Items open on their page in the Nuvio TV app; search asks Cinemeta, so a title found
//! here opens there too.

use lounge_plugin_sdk::{self as sdk, host, mark, t, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub struct Nuvio;

const OFFICIAL: &str = "https://api.nuvio.tv";
const CINEMETA: &str = "https://v3-cinemeta.strem.io";
const TMDB: &str = "https://api.themoviedb.org/3";
const TMDB_IMAGES: &str = "https://image.tmdb.org/t/p";
const GITHUB_PACKAGE: &str = "com.nuvio.tv";
const PLAY_PACKAGE: &str = "com.nuvio.app";
const BACKEND_KEY: &str = "backend";
const SESSION_KEY: &str = "session";
const META_KEY: &str = "meta_v2";
const RESUME_ITEMS: usize = 24;
/// Most shows in up next.
const UP_NEXT_SHOWS: usize = 12;
const LIBRARY_ITEMS: usize = 60;
/// Most lookups of names and pictures in one refresh; the rest come with the next.
const LOOKUPS: usize = 20;
/// Nuvio counts a title finished from here, and drops it from Continue watching.
const FINISHED: f32 = 0.9;
/// Nuvio's own home stops showing a position older than this.
const KEPT_DAYS_MS: i64 = 60 * 86_400_000;
/// The key-value store takes 256 KB a key; the cache stays well under it.
const CACHE_BYTES: usize = 200 * 1024;
const MINUTE_MS: i64 = 60_000;
/// How long "nothing out yet" stands before a show is asked about again.
const NOTHING_NEXT_FOR_MS: i64 = 6 * 3_600_000;
/// A mark of the TMDB key that TMDB last refused and when, so the refusal is said once and the
/// key is not tried again for a day or until it changes. Only a refresh writes it.
const TMDB_REFUSED_KEY: &str = "tmdb_refused";
const TMDB_REFUSED_FOR_MS: i64 = 86_400_000;
const REJECTED: &str = mark!("Nuvio rejected the email or password. Check them in the plugin's settings.");
const TMDB_REFUSED: &str = mark!("TMDB didn't accept the API key. Check the TMDB API key in the plugin's settings, or leave it empty.");
/// What [`tmdb_get`] fails with when TMDB refuses the key.
const TMDB_REFUSED_LOG: &str = "TMDB refused the API key";

impl sdk::Plugin for Nuvio {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.nuvio".into(),
            name: "Nuvio".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, up next and your library from your Nuvio account's sync, opened in Nuvio."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["api.nuvio.tv".into(), "$server".into(), "v3-cinemeta.strem.io".into(), "api.themoviedb.org".into(), "*".into()],
            refresh_minutes: 15,
            refresh_seconds: 0,
            rows: vec![RowSpec { id: "library".into(), title: t!("Library on Nuvio"), style: RowStyle::Poster }],
            settings: vec![
                SettingSpec {
                    key: "email".into(),
                    label: t!("Email"),
                    kind: SettingKind::Text,
                    required: true,
                    // Translators: a position is how far into a film or an episode someone stopped.
                    help: Some(t!("The email of your Nuvio account. Positions come from Nuvio's own sync: a profile that follows Trakt, Simkl or MDBList for its progress keeps none there, so use the Trakt plugin for that one.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: true, help: None, default: None, ..Default::default() },
                SettingSpec {
                    key: "profile".into(),
                    // Translators: one of the profiles of a Nuvio account, each a person with their own lists.
                    label: t!("Profile"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("Leave empty for the first profile, or type another profile's name as Nuvio shows it.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "library".into(), label: t!("Library row"), kind: SettingKind::Toggle, required: false, help: Some(t!("The movies and shows saved in your Nuvio library, newest first.")), default: Some("true".into()), ..Default::default() },
                SettingSpec {
                    key: "tmdb_key".into(),
                    label: t!("TMDB API key"),
                    kind: SettingKind::Password,
                    required: false,
                    // Translators: "API Key (v3)" and "Read Access Token" are what TMDB's settings page calls them.
                    help: Some(t!("Fill this in when tiles show a code like tmdb:1234 instead of a name. Use the API Key (v3) from themoviedb.org/settings/api, not the Read Access Token.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "server".into(),
                    label: t!("Self-hosted server address"),
                    kind: SettingKind::Url,
                    required: false,
                    help: Some(t!("Leave empty for Nuvio's own. For a self-hosted backend, its address, like https://nuvio.example.com.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "play_store".into(),
                    label: t!("Installed from Google Play"),
                    kind: SettingKind::Toggle,
                    required: false,
                    help: Some(t!("On if you installed Nuvio from Google Play, off if from GitHub or a downloaded APK.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
            ],
            homepage: Some("https://nuvio.tv".into()),
            self_signed_servers: false,
            for_apps: vec![GITHUB_PACKAGE.into(), PLAY_PACKAGE.into()],
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            sign_in_keys: vec![SESSION_KEY.into()],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let mut client = Client::connect(ctx.now_ms)?;
        let mut tmdb_key = host::secret("tmdb_key").map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        // A key already refused was said once; the home goes on without it.
        let refused: Option<RefusedKey> = host::kv_get(TMDB_REFUSED_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        if let Some(k) = tmdb_key.as_deref()
            && refused.is_some_and(|r| r.mark == key_mark(k) && ctx.now_ms - r.at_ms < TMDB_REFUSED_FOR_MS)
        {
            sdk::warn!("TMDB refused the API key less than a day ago; names are looked up without it until a day has passed or the key changes");
            tmdb_key = None;
        }
        let profile = resolve_profile(&mut client)?;
        let package = app_package();
        let mut items = Vec::new();

        let progress: Vec<Progress> = client.rows("sync_pull_watch_progress", serde_json::json!({ "p_profile_id": profile, "p_since_last_watched": ctx.now_ms - KEPT_DAYS_MS, "p_limit": 300 }))?;
        let watching = continue_watching(&progress);
        let watched: Vec<Watched> = match client.rows("sync_pull_watched_items", serde_json::json!({ "p_profile_id": profile, "p_page": 1, "p_page_size": 300 })) {
            Ok(watched) => watched,
            Err(e) => {
                sdk::warn!("watched episodes: {e}");
                Vec::new()
            }
        };
        let show_library = host::setting("library").map(|v| v != "false").unwrap_or(true);
        let saved: Vec<Saved> = match client.rows("sync_pull_library", serde_json::json!({ "p_profile_id": profile, "p_limit": LIBRARY_ITEMS, "p_offset": 0 })) {
            Ok(saved) => saved,
            // The positions are worth more than a library that did not come.
            Err(e) => {
                sdk::warn!("library: {e}");
                Vec::new()
            }
        };
        let by_id: HashMap<&str, &Saved> = saved.iter().map(|s| (s.content_id.as_str(), s)).collect();

        let mut meta = MetaCache::load();
        let mut lookups = 0;
        for p in &watching {
            let episode = p.episode();
            let known_from_library = by_id.contains_key(p.content_id.as_str());
            if lookups < LOOKUPS && meta.needs(&p.content_id, episode, known_from_library) {
                lookups += meta.fetch(&p.content_id, &p.content_type, episode, tmdb_key.as_deref());
            }
            let named = watched.iter().find(|w| w.content_id == p.content_id && !w.title.is_empty()).map(|w| w.title.as_str());
            items.push(resume_item(p, by_id.get(p.content_id.as_str()).copied(), meta.get(&p.content_id), named, &package));
        }

        let finished = last_finished(&watched, &watching);
        let mut up_next = 0;
        for w in &finished {
            let after = (w.season.unwrap_or(0) as u32, w.episode.unwrap_or(0) as u32);
            if lookups < LOOKUPS && meta.needs_next(&w.content_id, after, ctx.now_ms) {
                lookups += meta.fetch_next(w, after, ctx.now_ms, tmdb_key.as_deref());
            }
            if let Some(item) = up_next_item(w, by_id.get(w.content_id.as_str()).copied(), meta.get(&w.content_id), &package) {
                items.push(item);
                up_next += 1;
            }
        }
        meta.keep(watching.iter().map(|p| p.content_id.as_str()).chain(finished.iter().map(|w| w.content_id.as_str())));
        meta.save();
        if meta.tmdb_refused
            && let Some(key) = &tmdb_key
        {
            let refused = RefusedKey { mark: key_mark(key), at_ms: ctx.now_ms };
            host::kv_set(TMDB_REFUSED_KEY, serde_json::to_string(&refused).unwrap_or_default().as_bytes());
            return Err(sdk::tr(TMDB_REFUSED));
        }

        let mut listed = 0;
        if show_library {
            let count = saved.len() as i32;
            for (i, s) in saved.iter().enumerate() {
                items.push(library_item(s, count - i as i32, ctx.now_ms, &package));
                listed += 1;
            }
        }
        if progress.is_empty() && watched.is_empty() {
            sdk::warn!("No positions for profile {profile} on Nuvio's sync. A profile that follows Trakt, Simkl or MDBList for its progress keeps none here.");
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{} positions, {} to continue, {up_next} up next, {listed} in the library", progress.len(), watching.len());
        Ok(items)
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let package = app_package();
        cinemeta_search(query, limit as usize, &|m| open(&m.kind, &m.id, &m.name, &package))
    }
}

sdk::export_plugin!(Nuvio);

fn app_package() -> String {
    if host::setting("play_store").map(|v| v == "true").unwrap_or(false) { PLAY_PACKAGE.into() } else { GITHUB_PACKAGE.into() }
}

#[derive(Deserialize, Default)]
struct Profile {
    #[serde(default)]
    profile_index: i64,
    #[serde(default)]
    name: String,
}

/// The profile to follow: the first unless a name, or a number, says otherwise. Nuvio hands
/// out profile numbers as slots, so a name is what a person knows.
fn resolve_profile(client: &mut Client) -> Result<i64, String> {
    let Some(wanted) = host::setting("profile").map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
        return Ok(1);
    };
    if let Ok(n) = wanted.parse::<i64>()
        && n >= 1
    {
        return Ok(n);
    }
    let profiles: Vec<Profile> = client.rows("sync_pull_profiles", serde_json::json!({}))?;
    let lower = wanted.to_lowercase();
    match profiles.iter().find(|p| p.name.trim().to_lowercase() == lower) {
        Some(p) => Ok(p.profile_index),
        None => {
            let names: Vec<&str> = profiles.iter().map(|p| p.name.trim()).filter(|n| !n.is_empty()).collect();
            Err(if names.is_empty() {
                // Translators: {name} is the profile name typed in the plugin's settings.
                t!("Nuvio has no profile called {name}. Leave the field empty for the first profile.", name = wanted)
            } else {
                // Translators: {name} is the profile name typed in the plugin's settings, and {names} the account's profiles with commas between them.
                t!("Nuvio has no profile called {name}. Besides the first, it has: {names}.", name = wanted, names = names.join(sdk::words::name_comma()))
            })
        }
    }
}

// ---------------------------------------------------------------------------
// The backend: a Supabase project found through its discovery document
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Discovery {
    #[serde(default)]
    service: String,
    #[serde(default)]
    backend_url: String,
    #[serde(default)]
    publishable_key: String,
    #[serde(default)]
    capabilities: Capabilities,
}

#[derive(Deserialize, Default)]
struct Capabilities {
    #[serde(default)]
    email_password_auth: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Backend {
    /// The address the user gave, which the saved key belongs to.
    server: String,
    url: String,
    key: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Session {
    access: String,
    refresh: String,
    expires_ms: i64,
    /// Whose session this is: server and email, so a change of either signs in afresh.
    owner: String,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: i64,
}

#[derive(Deserialize, Default)]
struct AuthError {
    #[serde(default)]
    msg: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize, Default)]
struct RpcError {
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

struct Client {
    backend: Backend,
    session: Session,
    email: String,
    now_ms: i64,
}

/// The server setting as an address, or Nuvio's own when it is empty.
fn server_setting() -> String {
    host::setting("server").map(|s| sdk::server_address(&s)).filter(|s| s != "http://").unwrap_or_else(|| OFFICIAL.to_string())
}

impl Client {
    fn connect(now_ms: i64) -> Result<Client, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let email = host::required_setting("email", &t!("email"))?.trim().to_string();
        let server = server_setting();
        let backend = backend_for(&server)?;
        let owner = format!("{}\n{email}", backend.url);
        let saved: Option<Session> = host::kv_get(SESSION_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|s: &Session| s.owner == owner);
        let session = match saved {
            Some(s) if s.expires_ms - now_ms > 2 * MINUTE_MS => s,
            Some(s) => match renew(&backend, &s, now_ms) {
                Ok(s) => s,
                Err(e) => {
                    sdk::warn!("could not renew the sign-in ({e}); signing in again");
                    sign_in(&backend, &email, now_ms)?
                }
            },
            None => sign_in(&backend, &email, now_ms)?,
        };
        Ok(Client { backend, session, email, now_ms })
    }

    /// Calls one of the backend's sync functions. A session the backend no longer accepts is
    /// renewed once, then made again.
    fn rpc<T: serde::de::DeserializeOwned>(&mut self, name: &str, params: serde_json::Value) -> Result<T, String> {
        for attempt in 0..2 {
            let req = HttpRequest {
                method: "POST".into(),
                url: format!("{}/rest/v1/rpc/{name}", self.backend.url),
                headers: [
                    ("apikey".to_string(), self.backend.key.clone()),
                    ("Authorization".to_string(), format!("Bearer {}", self.session.access)),
                    ("Content-Type".to_string(), "application/json".to_string()),
                    ("Accept".to_string(), "application/json".to_string()),
                ]
                .into_iter()
                .collect(),
                body: Some(params.to_string()),
                timeout_ms: 0,
                ..Default::default()
            };
            let r = fetch(&self.backend, &req)?;
            match r.status {
                401 | 403 if attempt == 0 => {
                    let e: RpcError = serde_json::from_str(&r.body).unwrap_or_default();
                    sdk::warn!("{name}: HTTP {} {} {}; signing in again", r.status, e.code.unwrap_or_default(), e.message.unwrap_or_default());
                    self.session = match renew(&self.backend, &self.session, self.now_ms) {
                        Ok(s) => s,
                        Err(_) => sign_in(&self.backend, &self.email, self.now_ms)?,
                    };
                }
                s if !(200..300).contains(&s) => {
                    let e: RpcError = serde_json::from_str(&r.body).unwrap_or_default();
                    sdk::warn!("{name}: HTTP {s} {} {}", e.code.unwrap_or_default(), e.message.unwrap_or_default());
                    return Err(if s == 404 { sdk::wrong_server("Nuvio", &self.backend.url) } else { error_status(&self.backend, s) });
                }
                _ => {
                    return serde_json::from_str(&r.body).map_err(|e| {
                        sdk::warn!("unexpected answer for {name}: {e}");
                        sdk::unreadable("Nuvio", &self.backend.url)
                    });
                }
            }
        }
        Err(sdk::tr(REJECTED))
    }

    /// One of the backend's lists, read a row at a time, so a few rows this plugin cannot read
    /// cost only themselves. When most cannot be read the list has changed, and the call fails.
    fn rows<T: serde::de::DeserializeOwned>(&mut self, name: &str, params: serde_json::Value) -> Result<Vec<T>, String> {
        let values: Vec<serde_json::Value> = self.rpc(name, params)?;
        let total = values.len();
        let mut first_error = None;
        let mut rows = Vec::new();
        for v in values {
            match serde_json::from_value::<T>(v) {
                Ok(row) => rows.push(row),
                Err(e) => drop(first_error.get_or_insert(e.to_string())),
            }
        }
        let unread = total - rows.len();
        if unread > 0 && (rows.is_empty() || unread * 2 > total) {
            sdk::warn!("unexpected answer for {name}: {unread} of {total} rows could not be read: {}", first_error.unwrap_or_default());
            return Err(sdk::unreadable("Nuvio", &self.backend.url));
        }
        if unread > 0 {
            sdk::warn!("{name}: {unread} rows could not be read");
        }
        Ok(rows)
    }
}

fn is_official(backend: &Backend) -> bool {
    backend.server == OFFICIAL
}

/// A fetch from the backend, worded for Nuvio's own service or for a server the user named.
fn fetch(backend: &Backend, req: &HttpRequest) -> Result<lounge_plugin_sdk::HttpResponse, String> {
    if is_official(backend) { sdk::fetch_online("Nuvio", req) } else { sdk::fetch_from("Nuvio", &backend.url, req) }
}

fn error_status(backend: &Backend, status: u16) -> String {
    if is_official(backend) { sdk::online_error("Nuvio", status) } else { sdk::answered_error("Nuvio", &backend.url, status) }
}

/// The backend behind `server`: its address and public key, from the discovery document every
/// Nuvio server publishes, kept until the server setting changes.
fn backend_for(server: &str) -> Result<Backend, String> {
    if let Some(b) = host::kv_get(BACKEND_KEY).and_then(|v| serde_json::from_slice::<Backend>(&v).ok()).filter(|b| b.server == server) {
        return Ok(b);
    }
    let probe = Backend { server: server.to_string(), url: server.to_string(), key: String::new() };
    let r = fetch(&probe, &HttpRequest::get(format!("{server}/.well-known/nuvio")).header("Accept", "application/json"))?;
    if !r.ok() {
        sdk::warn!("HTTP {} for the discovery document", r.status);
        return Err(sdk::wrong_server("Nuvio", server));
    }
    let d: Discovery = serde_json::from_str(&r.body).map_err(|e| {
        sdk::warn!("unexpected discovery document: {e}");
        sdk::wrong_server("Nuvio", server)
    })?;
    if !d.service.eq_ignore_ascii_case("nuvio") || d.publishable_key.trim().is_empty() {
        return Err(sdk::wrong_server("Nuvio", server));
    }
    if !d.capabilities.email_password_auth {
        return Err(t!("This Nuvio server doesn't allow signing in with an email and password, which is the only way this plugin can."));
    }
    let url = sdk::server_address(&d.backend_url);
    let url = if url == "http://" { server.to_string() } else { url };
    let backend = Backend { server: server.to_string(), url, key: d.publishable_key.trim().to_string() };
    host::kv_set(BACKEND_KEY, serde_json::to_string(&backend).unwrap_or_default().as_bytes());
    Ok(backend)
}

fn token_request(backend: &Backend, grant: &str, body: serde_json::Value) -> HttpRequest {
    HttpRequest {
        method: "POST".into(),
        url: format!("{}/auth/v1/token?grant_type={grant}", backend.url),
        headers: [("apikey".to_string(), backend.key.clone()), ("Content-Type".to_string(), "application/json".to_string()), ("Accept".to_string(), "application/json".to_string())].into_iter().collect(),
        body: Some(body.to_string()),
        timeout_ms: 0,
        ..Default::default()
    }
}

fn save_session(backend: &Backend, email: &str, t: TokenAnswer, now_ms: i64) -> Session {
    let lifetime_ms = if t.expires_in > 0 { t.expires_in * 1000 } else { 3_600_000 };
    let session = Session { access: t.access_token, refresh: t.refresh_token, expires_ms: now_ms + lifetime_ms, owner: format!("{}\n{email}", backend.url) };
    host::kv_set(SESSION_KEY, serde_json::to_string(&session).unwrap_or_default().as_bytes());
    session
}

fn sign_in(backend: &Backend, email: &str, now_ms: i64) -> Result<Session, String> {
    // Translators: names the setting inside "Add the {label} in the plugin's settings."
    let password = host::secret("password").filter(|p| !p.is_empty()).ok_or_else(|| sdk::not_set(&t!("password")))?;
    let r = fetch(backend, &token_request(backend, "password", serde_json::json!({ "email": email, "password": password })))?;
    match r.status {
        200..=299 => {}
        // The server's own key was refused, not the person's: it is looked up again next time.
        401 => {
            host::kv_delete(BACKEND_KEY);
            sdk::warn!("the server's key was refused: HTTP 401 {}", r.body.chars().take(200).collect::<String>());
            return Err(t!("The Nuvio server turned the sign-in away. Lounge checks the server's settings again on the next refresh."));
        }
        400 | 403 | 422 => {
            let e: AuthError = serde_json::from_str(&r.body).unwrap_or_default();
            sdk::warn!("sign-in refused: HTTP {} {}", r.status, e.msg.or(e.error_description).or(e.error).unwrap_or_default());
            return Err(sdk::tr(REJECTED));
        }
        s => {
            sdk::warn!("HTTP {s} signing in");
            return Err(error_status(backend, s));
        }
    }
    let t: TokenAnswer = serde_json::from_str(&r.body).map_err(|e| {
        sdk::warn!("unexpected sign-in answer: {e}");
        sdk::unreadable("Nuvio", &backend.url)
    })?;
    Ok(save_session(backend, email, t, now_ms))
}

/// A fresh access token from the session's refresh token.
fn renew(backend: &Backend, s: &Session, now_ms: i64) -> Result<Session, String> {
    if s.refresh.is_empty() {
        return Err("no refresh token".into());
    }
    let r = fetch(backend, &token_request(backend, "refresh_token", serde_json::json!({ "refresh_token": s.refresh })))?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    let t: TokenAnswer = serde_json::from_str(&r.body).map_err(|e| e.to_string())?;
    let email = s.owner.split_once('\n').map(|(_, e)| e).unwrap_or_default();
    Ok(save_session(backend, email, t, now_ms))
}

// ---------------------------------------------------------------------------
// What the backend keeps
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Progress {
    #[serde(default)]
    pub content_id: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub season: Option<i64>,
    #[serde(default)]
    pub episode: Option<i64>,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub duration: i64,
    #[serde(default)]
    pub last_watched: i64,
}

/// Nuvio calls a show `series` or `tv`.
fn is_show(content_type: &str) -> bool {
    content_type == "series" || content_type == "tv"
}

impl Progress {
    fn is_series(&self) -> bool {
        is_show(&self.content_type)
    }

    fn progress(&self) -> Option<f32> {
        (self.duration > 1 && self.position > 0).then(|| (self.position as f32 / self.duration as f32).clamp(0.0, 1.0))
    }

    /// Nuvio's rule for a title still being watched: any position short of finished, with a
    /// duration or without one.
    fn in_progress(&self) -> bool {
        !self.content_id.is_empty() && self.position > 0 && self.progress().is_none_or(|p| p < FINISHED)
    }

    fn episode(&self) -> Option<(u32, u32)> {
        if !self.is_series() {
            return None;
        }
        match (self.season, self.episode) {
            (Some(s), Some(e)) if s >= 0 && e >= 0 => Some((s as u32, e as u32)),
            _ => episode_of(&self.video_id),
        }
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Watched {
    #[serde(default)]
    pub content_id: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub season: Option<i64>,
    #[serde(default)]
    pub episode: Option<i64>,
    #[serde(default)]
    pub watched_at: i64,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Saved {
    #[serde(default)]
    pub content_id: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub release_info: Option<String>,
    #[serde(default)]
    pub added_at: i64,
}

/// The newest position of each title, where that one is still being watched, most recent first.
/// A title whose newest position is finished is not being watched, whatever it left earlier.
fn continue_watching(progress: &[Progress]) -> Vec<&Progress> {
    let mut newest: HashMap<&str, &Progress> = HashMap::new();
    for p in progress.iter().filter(|p| !p.content_id.is_empty() && p.position > 0) {
        newest.entry(p.content_id.as_str()).and_modify(|n| if p.last_watched > n.last_watched { *n = p }).or_insert(p);
    }
    let mut watching: Vec<&Progress> = newest.into_values().filter(|p| p.in_progress()).collect();
    watching.sort_by_key(|p| std::cmp::Reverse((p.last_watched, p.content_id.clone())));
    watching.truncate(RESUME_ITEMS);
    watching
}

/// The last episode finished of each show not part-way through another, most recent first,
/// as Nuvio's own home works out what is up next. Specials never lead anywhere.
fn last_finished<'a>(watched: &'a [Watched], watching: &[&Progress]) -> Vec<&'a Watched> {
    let mut latest: HashMap<&str, &Watched> = HashMap::new();
    for w in watched.iter().filter(|w| !w.content_id.is_empty() && is_show(&w.content_type) && w.season.is_some_and(|s| s > 0) && w.episode.is_some_and(|e| e > 0)) {
        if watching.iter().any(|p| p.content_id == w.content_id) {
            continue;
        }
        latest.entry(w.content_id.as_str()).and_modify(|l| if (w.watched_at, w.season, w.episode) > (l.watched_at, l.season, l.episode) { *l = w }).or_insert(w);
    }
    let mut finished: Vec<&Watched> = latest.into_values().collect();
    finished.sort_by_key(|w| std::cmp::Reverse((w.watched_at, w.content_id.clone())));
    finished.truncate(UP_NEXT_SHOWS);
    finished
}

/// The season and episode in a Stremio-style video id such as `tt0903747:2:4`.
fn episode_of(video_id: &str) -> Option<(u32, u32)> {
    let mut parts = video_id.rsplit(':');
    let episode = parts.next()?.parse().ok()?;
    let season = parts.next()?.parse().ok()?;
    parts.next()?;
    Some((season, episode))
}

// ---------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------

/// What the library and the lookups together know of a title: its name and pictures.
fn title_of(id: &str, saved: Option<&Saved>, known: Option<&KnownMeta>) -> (String, Option<String>, Option<String>) {
    let name = saved.map(|s| s.name.clone()).filter(|n| !n.is_empty()).or_else(|| known.and_then(|m| m.name.clone())).unwrap_or_else(|| id.to_string());
    let poster = saved.and_then(|s| picture(&s.poster)).or_else(|| known.and_then(|m| m.poster.clone()));
    let background = saved.and_then(|s| picture(&s.background)).or_else(|| known.and_then(|m| m.background.clone()));
    (name, poster, background)
}

/// A resume tile. `named` is the title the watched rows give, for when nothing else names it.
fn resume_item(p: &Progress, saved: Option<&Saved>, known: Option<&KnownMeta>, named: Option<&str>, package: &str) -> Item {
    let episode = p.episode();
    let video = episode.and_then(|(s, e)| known.and_then(|m| m.videos.get(&episode_key(s, e))));
    let (title, poster, background) = title_of(&p.content_id, saved, known);
    let title = match named {
        Some(named) if title == p.content_id => named.to_string(),
        _ => title,
    };
    Item {
        id: format!("resume:{}", p.content_id),
        kind: ItemKind::Resume,
        title: title.clone(),
        subtitle: video.map(|v| v.title.clone()).filter(|t| !t.is_empty()),
        season: episode.map(|(s, _)| s.to_string()),
        episode: episode.map(|(_, e)| e.to_string()),
        duration_ms: (p.duration > 1).then_some(p.duration),
        position_ms: Some(p.position),
        progress: p.progress(),
        last_used_ms: (p.last_watched > 0).then_some(p.last_watched),
        poster,
        thumbnail: video.and_then(|v| v.thumbnail.clone()).or(background),
        action: open(&p.content_type, &p.content_id, &title, package),
        ..Default::default()
    }
}

/// The episode after the one last finished, once a lookup has named it.
fn up_next_item(w: &Watched, saved: Option<&Saved>, known: Option<&KnownMeta>, package: &str) -> Option<Item> {
    let after = episode_key(w.season? as u32, w.episode? as u32);
    let next = known?.next.as_ref().filter(|n| n.after == after)?.episode.as_ref()?;
    let (title, poster, background) = title_of(&w.content_id, saved, known);
    let title = if title == w.content_id && !w.title.is_empty() { w.title.clone() } else { title };
    Some(Item {
        id: format!("next:{}", w.content_id),
        kind: ItemKind::Resume,
        title: title.clone(),
        subtitle: Some(next.title.clone()).filter(|t| !t.is_empty()),
        season: Some(next.season.to_string()),
        episode: Some(next.episode.to_string()),
        last_used_ms: (w.watched_at > 0).then_some(w.watched_at),
        poster,
        thumbnail: next.thumbnail.clone().or(background),
        action: open(&w.content_type, &w.content_id, &title, package),
        ..Default::default()
    })
}

fn library_item(s: &Saved, weight: i32, now_ms: i64, package: &str) -> Item {
    let added_ms = (s.added_at > 0).then_some(s.added_at);
    Item {
        id: format!("lib:{}", s.content_id),
        kind: ItemKind::Program,
        title: s.name.clone(),
        subtitle: s.release_info.clone().filter(|r| !r.is_empty()),
        added_ms,
        is_new: sdk::new_this_week(added_ms, now_ms),
        poster: picture(&s.poster),
        thumbnail: picture(&s.background),
        row: Some("library".into()),
        weight,
        action: open(&s.content_type, &s.content_id, &s.name, package),
        ..Default::default()
    }
}

fn picture(url: &Option<String>) -> Option<String> {
    url.as_deref().map(str::trim).filter(|u| u.starts_with("http://") || u.starts_with("https://")).map(larger_metahub_poster)
}

/// Opens the title's page in Nuvio, which reads `nuvio://detail/{type}/{id}` with an IMDb or
/// `tmdb:` id. Only Nuvio answers the scheme, so the app's name is kept for the fallback.
fn open(kind: &str, id: &str, title: &str, package: &str) -> Action {
    Action {
        view: Some(format!("nuvio://detail/{}/{}", encode_segment(kind), encode_segment(id))),
        fallback_launch: Some(package.to_string()),
        title: Some(title.to_string()),
        ..Default::default()
    }
}

/// Percent-encodes a path segment, leaving the colon of a `tmdb:` id readable.
fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Nuvio keeps the small metahub poster; the medium one suits a TV.
fn larger_metahub_poster(url: &str) -> String {
    match url.strip_prefix("https://images.metahub.space/poster/small/") {
        Some(rest) => format!("https://images.metahub.space/poster/medium/{rest}"),
        None => url.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Names and pictures: Cinemeta for IMDb ids, TMDB for the rest
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct MetaAnswer {
    meta: Option<CinemetaMeta>,
}

#[derive(Deserialize, Default)]
struct CinemetaMeta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    poster: Option<String>,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    videos: Vec<CinemetaVideo>,
}

#[derive(Deserialize, Default, Clone)]
struct CinemetaVideo {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    season: Option<u32>,
    #[serde(default)]
    episode: Option<u32>,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default)]
    released: Option<String>,
}

impl CinemetaVideo {
    /// Cinemeta names an episode in `name`; other add-ons use `title`.
    fn title(&self) -> String {
        self.name.clone().or_else(|| self.title.clone()).unwrap_or_default()
    }

    fn number(&self) -> Option<(u32, u32)> {
        Some((self.season?, self.episode?))
    }

    /// Whether the episode is out by `now_ms`; one without a date is taken to be.
    fn out_by(&self, now_ms: i64) -> bool {
        self.released.as_deref().and_then(sdk::parse_iso8601).is_none_or(|r| r <= now_ms)
    }
}

/// What a Cinemeta lookup gave: the title's details, nothing for a title it has never heard
/// of, or an error for an answer that may be better next time.
fn cinemeta_meta(content_type: &str, id: &str) -> Result<Option<CinemetaMeta>, String> {
    let kind = if is_show(content_type) { "series" } else { "movie" };
    let url = format!("{CINEMETA}/meta/{kind}/{}.json", encode_segment(id));
    let r = sdk::fetch_online("Cinemeta", &HttpRequest::get(&url))?;
    match r.status {
        404 => Ok(None),
        s if !(200..300).contains(&s) => Err(format!("HTTP {s}")),
        _ => serde_json::from_str::<MetaAnswer>(&r.body).map(|a| a.meta).map_err(|e| e.to_string()),
    }
}

#[derive(Deserialize, Default)]
struct TmdbTitle {
    #[serde(default, alias = "name")]
    title: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    seasons: Vec<TmdbSeason>,
    #[serde(default)]
    last_episode_to_air: Option<TmdbAired>,
}

#[derive(Deserialize, Default)]
struct TmdbSeason {
    #[serde(default)]
    season_number: u32,
    #[serde(default)]
    episode_count: u32,
}

#[derive(Deserialize, Default)]
struct TmdbAired {
    #[serde(default)]
    season_number: u32,
    #[serde(default)]
    episode_number: u32,
}

#[derive(Deserialize, Default)]
struct TmdbEpisode {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    still_path: Option<String>,
}

impl TmdbTitle {
    /// The episode after `after` that has aired, by TMDB's season lengths.
    fn next_after(&self, after: (u32, u32)) -> Option<(u32, u32)> {
        let (s, e) = after;
        let mut seasons: Vec<&TmdbSeason> = self.seasons.iter().filter(|x| x.season_number > 0 && x.episode_count > 0).collect();
        seasons.sort_by_key(|x| x.season_number);
        let next = match seasons.iter().find(|x| x.season_number == s) {
            Some(this) if e < this.episode_count => (s, e + 1),
            _ => (seasons.iter().find(|x| x.season_number > s)?.season_number, 1),
        };
        match &self.last_episode_to_air {
            Some(last) if next > (last.season_number, last.episode_number) => None,
            _ => Some(next),
        }
    }
}

/// What a TMDB lookup gave, as [`cinemeta_meta`] does. The key stays out of the log.
fn tmdb_get<T: serde::de::DeserializeOwned + Default>(path: &str, key: &str) -> Result<Option<T>, String> {
    let r = sdk::fetch_online("TMDB", &HttpRequest::get(format!("{TMDB}/{path}?api_key={}{}", encode_segment(key), tmdb_language())))?;
    match r.status {
        404 => Ok(None),
        // Of TMDB's answers with a 401, only these two are about the key itself.
        401 if matches!(serde_json::from_str::<TmdbError>(&r.body).map(|e| e.status_code), Ok(7 | 10)) => Err(TMDB_REFUSED_LOG.into()),
        s if !(200..300).contains(&s) => Err(format!("HTTP {s}")),
        _ => serde_json::from_str::<T>(&r.body).map(Some).map_err(|e| e.to_string()),
    }
}

#[derive(Deserialize)]
struct TmdbError {
    #[serde(default)]
    status_code: i64,
}

#[derive(Serialize, Deserialize)]
struct RefusedKey {
    mark: String,
    at_ms: i64,
}

/// A short mark of a TMDB key, to tell whether it changed without keeping the key itself.
fn key_mark(key: &str) -> String {
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// The part of a TMDB address that asks for names in the language in use. TMDB answers in
/// English when not asked.
fn tmdb_language() -> String {
    match sdk::words::language().as_str() {
        sdk::words::SOURCE => String::new(),
        tag => format!("&language={tag}"),
    }
}

#[derive(Deserialize)]
struct CatalogAnswer {
    #[serde(default)]
    metas: Vec<CatalogMeta>,
}

#[derive(Deserialize, Default, Clone)]
pub struct CatalogMeta {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(rename = "releaseInfo", default)]
    pub release_info: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct KnownMeta {
    name: Option<String>,
    poster: Option<String>,
    background: Option<String>,
    /// The episode last asked about, by season and episode; a show is only ever at one.
    #[serde(default)]
    videos: BTreeMap<String, KnownVideo>,
    /// What follows the episode last finished, once asked.
    #[serde(default)]
    next: Option<NextEpisode>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct KnownVideo {
    title: String,
    thumbnail: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct NextEpisode {
    /// The finished episode this answers for, as `season:episode`.
    after: String,
    /// None when the show has nothing out past that episode.
    episode: Option<NextKnown>,
    /// When this was asked.
    #[serde(default)]
    asked_ms: i64,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct NextKnown {
    season: u32,
    episode: u32,
    title: String,
    thumbnail: Option<String>,
}

/// Where the names are kept. Each language keeps its own, since TMDB names a title in each.
fn meta_key() -> String {
    match sdk::words::language().as_str() {
        sdk::words::SOURCE => META_KEY.to_string(),
        tag => format!("{META_KEY}:{tag}"),
    }
}

fn episode_key(season: u32, episode: u32) -> String {
    format!("{season}:{episode}")
}

/// The kind of id Nuvio has for a title, which decides who is asked about it.
enum IdKind<'a> {
    Imdb,
    Tmdb(&'a str),
    Unknown,
}

fn id_kind(id: &str) -> IdKind<'_> {
    if id.starts_with("tt") {
        IdKind::Imdb
    } else if let Some(num) = id.strip_prefix("tmdb:") {
        IdKind::Tmdb(num)
    } else {
        IdKind::Unknown
    }
}

/// What Cinemeta and TMDB have said about the titles being watched, kept between refreshes so
/// each is asked about once, and once more for each new episode. Only answers are kept, so a
/// lookup that failed is tried again next time.
#[derive(Default)]
struct MetaCache {
    known: HashMap<String, KnownMeta>,
    /// Whether TMDB refused the key in this refresh; it is not asked again after that.
    tmdb_refused: bool,
}

impl MetaCache {
    fn load() -> MetaCache {
        MetaCache { known: host::kv_get(&meta_key()).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default(), tmdb_refused: false }
    }

    fn save(&self) {
        let key = meta_key();
        match serde_json::to_vec(&self.known) {
            Ok(json) if json.len() <= CACHE_BYTES => host::kv_set(&key, &json),
            Ok(json) => {
                sdk::warn!("{key}: {} bytes is too much to keep; starting over", json.len());
                host::kv_delete(&key);
            }
            Err(_) => {}
        }
    }

    fn get(&self, id: &str) -> Option<&KnownMeta> {
        self.known.get(id)
    }

    /// Whether a lookup is due: a title not seen yet and not in the library, or an episode of
    /// a show not seen yet. The library has the title's name and pictures, never an episode's.
    fn needs(&self, id: &str, episode: Option<(u32, u32)>, in_library: bool) -> bool {
        match (self.known.get(id), episode) {
            (None, None) => !in_library,
            (None, Some(_)) => true,
            (Some(m), Some((s, e))) => !m.videos.contains_key(&episode_key(s, e)),
            (Some(_), None) => false,
        }
    }

    /// Whether what follows `after` is still to be asked, or to be asked again because nothing
    /// was out yet the last time.
    fn needs_next(&self, id: &str, after: (u32, u32), now_ms: i64) -> bool {
        match self.known.get(id).and_then(|m| m.next.as_ref()) {
            Some(n) if n.after == episode_key(after.0, after.1) => n.episode.is_none() && now_ms - n.asked_ms >= NOTHING_NEXT_FOR_MS,
            _ => true,
        }
    }

    /// Asks about one title, and about its episode when there is one; returns how many fetches
    /// that took.
    fn fetch(&mut self, id: &str, content_type: &str, episode: Option<(u32, u32)>, tmdb_key: Option<&str>) -> usize {
        match id_kind(id) {
            IdKind::Imdb => match cinemeta_meta(content_type, id) {
                Ok(meta) => {
                    let meta = meta.unwrap_or_default();
                    let entry = self.known.entry(id.to_string()).or_default();
                    entry.take_cinemeta(&meta);
                    if let Some((s, e)) = episode {
                        let video = meta.videos.iter().find(|v| v.number() == Some((s, e))).map(|v| KnownVideo { title: v.title(), thumbnail: v.thumbnail.clone() }).unwrap_or_default();
                        entry.videos.clear();
                        entry.videos.insert(episode_key(s, e), video);
                    }
                    1
                }
                Err(e) => {
                    sdk::warn!("Cinemeta did not answer for {id}: {e}");
                    1
                }
            },
            IdKind::Tmdb(num) => {
                let Some(key) = tmdb_key.filter(|_| !self.tmdb_refused) else { return 0 };
                let kind = if is_show(content_type) { "tv" } else { "movie" };
                let title: TmdbTitle = match tmdb_get(&format!("{kind}/{}", encode_segment(num)), key) {
                    Ok(t) => t.unwrap_or_default(),
                    Err(e) => {
                        self.tmdb_refused |= e == TMDB_REFUSED_LOG;
                        sdk::warn!("TMDB lookup for {id} failed: {e}");
                        return 1;
                    }
                };
                let entry = self.known.entry(id.to_string()).or_default();
                entry.take_tmdb(&title);
                let Some((s, e)) = episode else { return 1 };
                match tmdb_get::<TmdbEpisode>(&format!("tv/{}/season/{s}/episode/{e}", encode_segment(num)), key) {
                    Ok(ep) => {
                        let ep = ep.unwrap_or_default();
                        entry.videos.clear();
                        entry.videos.insert(episode_key(s, e), KnownVideo { title: ep.name.unwrap_or_default(), thumbnail: ep.still_path.map(|p| format!("{TMDB_IMAGES}/w780{p}")) });
                    }
                    Err(err) => {
                        self.tmdb_refused |= err == TMDB_REFUSED_LOG;
                        sdk::warn!("TMDB has no episode {s}:{e} for {id}: {err}");
                    }
                }
                2
            }
            // Nothing this plugin can ask knows the id; it is noted, so it is not asked again.
            IdKind::Unknown => {
                self.known.entry(id.to_string()).or_default();
                0
            }
        }
    }

    /// Asks what follows the episode `after` of a show, and returns the fetches that took.
    fn fetch_next(&mut self, w: &Watched, after: (u32, u32), now_ms: i64, tmdb_key: Option<&str>) -> usize {
        let id = w.content_id.as_str();
        match id_kind(id) {
            IdKind::Imdb => match cinemeta_meta(&w.content_type, id) {
                Ok(meta) => {
                    let meta = meta.unwrap_or_default();
                    let mut later: Vec<&CinemetaVideo> = meta.videos.iter().filter(|v| v.number().is_some_and(|(s, e)| s > 0 && (s, e) > after) && v.out_by(now_ms)).collect();
                    later.sort_by_key(|v| v.number());
                    let next = later.first().map(|v| NextKnown { season: v.season.unwrap_or_default(), episode: v.episode.unwrap_or_default(), title: v.title(), thumbnail: v.thumbnail.clone() });
                    let entry = self.known.entry(id.to_string()).or_default();
                    entry.take_cinemeta(&meta);
                    entry.next = Some(NextEpisode { after: episode_key(after.0, after.1), episode: next, asked_ms: now_ms });
                    1
                }
                Err(e) => {
                    sdk::warn!("Cinemeta did not answer for {id}: {e}");
                    1
                }
            },
            IdKind::Tmdb(num) => {
                let Some(key) = tmdb_key.filter(|_| !self.tmdb_refused) else { return 0 };
                let title: TmdbTitle = match tmdb_get(&format!("tv/{}", encode_segment(num)), key) {
                    Ok(t) => t.unwrap_or_default(),
                    Err(e) => {
                        self.tmdb_refused |= e == TMDB_REFUSED_LOG;
                        sdk::warn!("TMDB lookup for {id} failed: {e}");
                        return 1;
                    }
                };
                let next = title.next_after(after);
                let entry = self.known.entry(id.to_string()).or_default();
                entry.take_tmdb(&title);
                let Some((s, e)) = next else {
                    entry.next = Some(NextEpisode { after: episode_key(after.0, after.1), episode: None, asked_ms: now_ms });
                    return 1;
                };
                match tmdb_get::<TmdbEpisode>(&format!("tv/{}/season/{s}/episode/{e}", encode_segment(num)), key) {
                    Ok(ep) => {
                        let ep = ep.unwrap_or_default();
                        entry.next = Some(NextEpisode {
                            after: episode_key(after.0, after.1),
                            episode: Some(NextKnown { season: s, episode: e, title: ep.name.unwrap_or_default(), thumbnail: ep.still_path.map(|p| format!("{TMDB_IMAGES}/w780{p}")) }),
                            asked_ms: now_ms,
                        });
                    }
                    Err(err) => {
                        self.tmdb_refused |= err == TMDB_REFUSED_LOG;
                        sdk::warn!("TMDB has no episode {s}:{e} for {id}: {err}");
                    }
                }
                2
            }
            IdKind::Unknown => {
                let entry = self.known.entry(id.to_string()).or_default();
                entry.next = Some(NextEpisode { after: episode_key(after.0, after.1), episode: None, asked_ms: now_ms });
                0
            }
        }
    }

    /// Forgets titles no longer on the home, so the store stays the size of the rows.
    fn keep<'a>(&mut self, ids: impl Iterator<Item = &'a str>) {
        let wanted: Vec<String> = ids.map(str::to_string).collect();
        self.known.retain(|id, _| wanted.iter().any(|w| w == id));
    }
}

impl KnownMeta {
    fn take_cinemeta(&mut self, meta: &CinemetaMeta) {
        self.name = meta.name.clone().filter(|n| !n.is_empty()).or(self.name.take());
        self.poster = meta.poster.as_deref().map(larger_metahub_poster).or(self.poster.take());
        self.background = meta.background.clone().or(self.background.take());
    }

    fn take_tmdb(&mut self, title: &TmdbTitle) {
        self.name = title.title.clone().filter(|n| !n.is_empty()).or(self.name.take());
        self.poster = title.poster_path.as_ref().map(|p| format!("{TMDB_IMAGES}/w500{p}")).or(self.poster.take());
        self.background = title.backdrop_path.as_ref().map(|p| format!("{TMDB_IMAGES}/w1280{p}")).or(self.background.take());
    }
}

/// Movies and shows matching `query` in Cinemeta's catalogue, each opened with `open`.
pub fn cinemeta_search(query: &str, limit: usize, open: &dyn Fn(&CatalogMeta) -> Action) -> Result<Vec<Item>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut found_by_kind = Vec::new();
    for kind in ["movie", "series"] {
        let mut items = Vec::new();
        let url = format!("{CINEMETA}/catalog/{kind}/top/search={}.json", encode_segment(query));
        // The address holds the words searched for, so a failure is logged without it.
        let r = host::fetch(&HttpRequest::get(&url)).map_err(|e| {
            if [host::TOO_LARGE, host::BUDGET_SPENT].contains(&e.as_str()) {
                return e;
            }
            sdk::warn!("a search for {kind} got no answer from Cinemeta");
            sdk::offline("Cinemeta")
        })?;
        if !r.ok() {
            sdk::warn!("HTTP {} searching {kind}", r.status);
            continue;
        }
        let found: CatalogAnswer = serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected search answer: {e}");
            sdk::unreadable("Cinemeta", CINEMETA)
        })?;
        for m in found.metas.into_iter().filter(|m| !m.id.is_empty()) {
            items.push(Item {
                id: format!("found:{}:{}", m.kind, m.id),
                kind: ItemKind::Program,
                title: m.name.clone(),
                subtitle: m.release_info.clone().filter(|r| !r.is_empty()),
                poster: m.poster.as_deref().map(larger_metahub_poster),
                thumbnail: m.background.clone(),
                action: open(&m),
                ..Default::default()
            });
        }
        found_by_kind.push(items);
    }
    let mut items = rank_matches(found_by_kind, query);
    items.truncate(limit.max(1));
    Ok(items)
}

/// Cinemeta ranks loosely, so the best matches come first, and within each rank films and
/// shows take turns in Cinemeta's own order. That way a show matching as well as many films
/// still survives the cut.
fn rank_matches(found_by_kind: Vec<Vec<Item>>, query: &str) -> Vec<Item> {
    let q = folded(query);
    let mut ranked = Vec::new();
    for (kind, items) in found_by_kind.into_iter().enumerate() {
        let mut so_far = [0usize; 4];
        for it in items {
            let rank = match_rank(&it.title, &q);
            ranked.push(((rank, so_far[rank], kind), it));
            so_far[rank] += 1;
        }
    }
    ranked.sort_by_key(|(key, _)| *key);
    ranked.into_iter().map(|(_, it)| it).collect()
}

/// Text in lower case, and with ё as the е that Russian often writes for it.
fn folded(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// 0 for the title asked for, 1 for it behind a leading article, 2 for a title that begins
/// with the query with or without its article, 3 for anything else.
fn match_rank(title: &str, query: &str) -> usize {
    let t = folded(title);
    let bare = without_article(&t);
    if t == query {
        0
    } else if bare == Some(query) {
        1
    } else if t.starts_with(query) || bare.is_some_and(|b| b.starts_with(query)) {
        2
    } else {
        3
    }
}

/// A lowercased title without a leading English "the", "a" or "an" as a word of its own. It
/// only ever lifts a rank, so a title in another language opening with such a word loses nothing.
fn without_article(title: &str) -> Option<&str> {
    ["the ", "a ", "an "].iter().find_map(|a| title.strip_prefix(a)).map(str::trim_start).filter(|rest| !rest.is_empty())
}

#[cfg(test)]
mod tests;
