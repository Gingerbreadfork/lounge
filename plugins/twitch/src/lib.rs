//! Twitch: the channels you follow that are live right now become channels in Live now and the
//! guide, each with what is being streamed and since when, and open in the Twitch app. Sign-in is
//! Twitch's device code, shown on the plugin's page until it has been entered at twitch.tv/activate.
use lounge_plugin_sdk::{self as sdk, host, parse_iso8601, t, tn, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, SettingKind, SettingSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub struct Twitch;

const API: &str = "https://api.twitch.tv/helix";
const ID: &str = "https://id.twitch.tv/oauth2";
const SCOPES: &str = "user:read:follows";
const TOKEN_KEY: &str = "token";
const DEVICE_KEY: &str = "device";
const USER_KEY: &str = "user";
const AVATARS_KEY: &str = "avatars";
const DEFAULT_APP: &str = "tv.twitch.android.app";
/// How long the TV shows one preview of a stream before it fetches the next. Its address
/// changes then, and when the stream goes on to another game, and not before.
const PREVIEW_MS: i64 = 30 * 60_000;
/// A stream's first previews are replaced sooner. Twitch's picture is a frame of the last five
/// minutes, which a stream just begun may not have.
const EARLY_PREVIEW_MS: i64 = 5 * 60_000;
const EARLY_PREVIEWS: i64 = 2;

impl sdk::Plugin for Twitch {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.twitch".into(),
            name: "Twitch".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("The channels you follow that are live now, in Live now and the guide, opening in the Twitch app."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Epg],
            fetch_hosts: vec!["id.twitch.tv".into(), "api.twitch.tv".into(), "static-cdn.jtvnw.net".into()],
            refresh_minutes: 5,
            refresh_seconds: 0,
            rows: vec![],
            settings: vec![
                SettingSpec {
                    key: "client_id".into(),
                    label: t!("Client ID"),
                    kind: SettingKind::Text,
                    required: true,
                    // Translators: "Other" and "Public" are choices on Twitch's developer console.
                    help: Some(t!("At dev.twitch.tv/console register an application (category Other, type Public, redirect http://localhost) and copy its Client ID.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "app".into(), label: t!("Twitch app"), kind: SettingKind::Text, required: false, help: Some(t!("The package that opens streams.")), default: Some(DEFAULT_APP.into()), ..Default::default() },
            ],
            homepage: Some("https://www.twitch.tv".into()),
            self_signed_servers: false,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            sign_in_keys: vec![TOKEN_KEY.into(), USER_KEY.into()],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let client = Client::connect(ctx.now_ms)?;
        let app = host::setting("app").map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).unwrap_or_else(|| DEFAULT_APP.into());
        let user_id = client.user_id()?;
        let streams: Page<Stream> = client.get_json(&format!("/streams/followed?user_id={user_id}&first=100"))?;
        let mut avatars = Avatars::load();
        avatars.expire(ctx.now_ms);
        let missing: Vec<&str> = streams.data.iter().map(|s| s.user_id.as_str()).filter(|id| !avatars.has(id)).take(100).collect();
        if !missing.is_empty() {
            let query: Vec<String> = missing.iter().map(|id| format!("id={id}")).collect();
            match client.get_json::<Page<User>>(&format!("/users?{}", query.join("&"))) {
                Ok(users) => avatars.add(&users.data),
                Err(e) => sdk::warn!("profile pictures: {e}"),
            }
        }
        avatars.save();
        let mut items = Vec::new();
        for s in &streams.data {
            items.extend(stream_items(s, avatars.get(&s.user_id), &app, ctx.now_ms));
        }
        sdk::info!("{} channels live", streams.data.len());
        Ok(items)
    }
}

sdk::export_plugin!(Twitch);

// ---------------------------------------------------------------------------
// Signing in: Twitch's device code, one step per refresh
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: String,
    expires_ms: i64,
}

/// Why a renewal failed: Twitch refused the refresh token, or no usable answer came back.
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
        // Only a refresh token Twitch refuses needs the person to sign in again.
        Err(RenewError::Refused(status)) => {
            sdk::warn!("Twitch refused to renew the sign-in (HTTP {status}); signing in again");
            Renewed::SignInAgain
        }
        // Anything else may pass, so the current token serves while it lasts.
        Err(RenewError::Failed(e)) if current.expires_ms > now_ms => {
            sdk::warn!("could not renew the sign-in ({e}); using the current one");
            Renewed::Use(current)
        }
        Err(RenewError::Failed(e)) => {
            sdk::warn!("could not renew the sign-in ({e})");
            Renewed::TryLater(t!("Could not renew the Twitch sign-in. It tries again on the next refresh."))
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
    verification_uri: String,
    expires_ms: i64,
    /// The Client ID the code was issued for. A code kept without one counts as the current one's.
    #[serde(default)]
    client_id: Option<String>,
}

#[derive(Deserialize)]
struct DeviceAnswer {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: i64,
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
struct Failure {
    #[serde(default)]
    message: String,
}

struct Client {
    client_id: String,
    token: String,
}

impl Client {
    fn connect(now_ms: i64) -> Result<Client, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let client_id = host::required_setting("client_id", &t!("client ID"))?.trim().to_string();
        let saved: Option<Token> = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let token = match saved {
            Some(t) if t.expires_ms > now_ms + 10 * 60_000 => t,
            Some(t) => {
                let outcome = renew(&client_id, &t, now_ms);
                match after_renewal(t, outcome, now_ms) {
                    Renewed::Use(t) => t,
                    Renewed::SignInAgain => {
                        host::kv_delete(TOKEN_KEY);
                        host::kv_delete(USER_KEY);
                        device_step(&client_id, now_ms)?
                    }
                    Renewed::TryLater(e) => return Err(e),
                }
            }
            None => device_step(&client_id, now_ms)?,
        };
        Ok(Client { client_id, token: token.access })
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let req = HttpRequest::get(format!("{API}{path}")).header("Client-Id", &self.client_id).header("Authorization", &format!("Bearer {}", self.token));
        let r = sdk::fetch_online("Twitch", &req)?;
        let path = path.split('?').next().unwrap_or(path);
        match r.status {
            401 => {
                expire_token();
                // Translators: "Refresh now" is the button on the plugin's page on the TV.
                return Err(t!("Twitch no longer accepts this sign-in; it is renewed on the next refresh, or press Refresh now."));
            }
            s if !(200..300).contains(&s) => {
                let why = serde_json::from_str::<Failure>(&r.body).map(|f| f.message).unwrap_or_default();
                sdk::warn!("HTTP {s} for {path}: {why}");
                return Err(sdk::online_error("Twitch", s));
            }
            _ => {}
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable("Twitch", "twitch.tv")
        })
    }

    /// The signed-in user's id, looked up once and kept.
    fn user_id(&self) -> Result<String, String> {
        if let Some(id) = host::kv_get_string(USER_KEY).filter(|s| !s.is_empty()) {
            return Ok(id);
        }
        let me: Page<User> = self.get_json("/users")?;
        let id = me.data.first().map(|u| u.id.clone()).filter(|s| !s.is_empty()).ok_or_else(|| t!("Twitch did not say who is signed in. It tries again on the next refresh."))?;
        host::kv_set(USER_KEY, id.as_bytes());
        Ok(id)
    }
}

fn post_form(url: &str, form: &[(&str, &str)]) -> Result<(u16, String), String> {
    let body: Vec<String> = form.iter().map(|(k, v)| format!("{k}={}", sdk::url_encode(v))).collect();
    let req = HttpRequest {
        method: "POST".into(),
        url: url.to_string(),
        headers: [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string())].into_iter().collect(),
        body: Some(body.join("&")),
        timeout_ms: 0,
        ..Default::default()
    };
    let r = sdk::fetch_online("Twitch", &req)?;
    Ok((r.status, r.body))
}

/// The error for a sign-in answer that cannot be read; the cause goes to the log.
fn unreadable_sign_in(e: serde_json::Error) -> String {
    sdk::warn!("unexpected sign-in answer: {e}");
    sdk::unreadable("Twitch", "twitch.tv")
}

/// The token once the sign-in has gone through, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. One poll per refresh is all the host's rhythm
/// allows.
fn device_step(client_id: &str, now_ms: i64) -> Result<Token, String> {
    let mut pending: Option<Device> = host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|d: &Device| d.expires_ms > now_ms);
    // A code issued for another Client ID can never go through.
    if pending.as_ref().is_some_and(|d| d.client_id.as_deref().is_some_and(|id| id != client_id)) {
        host::kv_delete(DEVICE_KEY);
        pending = None;
    }
    if let Some(d) = pending {
        let (status, body) = post_form(&format!("{ID}/token"), &[("client_id", client_id), ("scopes", SCOPES), ("device_code", &d.device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")])?;
        if (200..300).contains(&status) {
            let t: TokenAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
            host::kv_delete(DEVICE_KEY);
            return Ok(save_token(&t, now_ms));
        }
        let why = serde_json::from_str::<Failure>(&body).map(|f| f.message.to_ascii_lowercase()).unwrap_or_default();
        if why.contains("access_denied") {
            host::kv_delete(DEVICE_KEY);
            // Translators: "Refresh now" is the button on the plugin's page on the TV.
            return Err(t!("The sign-in was declined on twitch.tv. Press Refresh now for a new code."));
        }
        // Twitch won't take the code: it was used, ran out or is unknown, so another is asked for.
        if why.contains("invalid device code") || why.contains("expired_token") {
            host::kv_delete(DEVICE_KEY);
        } else {
            // Anything else may pass, and the person may be typing the code in.
            if !why.contains("authorization_pending") && !why.contains("slow_down") {
                sdk::warn!("HTTP {status} while waiting for the sign-in: {why}");
            }
            return Err(instruction(&d));
        }
    }
    let (status, body) = post_form(&format!("{ID}/device"), &[("client_id", client_id), ("scopes", SCOPES)])?;
    if !(200..300).contains(&status) {
        let why = serde_json::from_str::<Failure>(&body).map(|f| f.message).unwrap_or_default();
        if status == 400 && why.contains("client") {
            return Err(t!("Twitch does not know this Client ID. Check it against your application at dev.twitch.tv/console."));
        }
        sdk::warn!("HTTP {status} when asked for a sign-in code: {why}");
        return Err(sdk::online_error("Twitch", status));
    }
    let a: DeviceAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
    let d = Device { device_code: a.device_code, user_code: a.user_code, verification_uri: a.verification_uri, expires_ms: now_ms + a.expires_in * 1000, client_id: Some(client_id.to_string()) };
    host::kv_set(DEVICE_KEY, serde_json::to_string(&d).unwrap_or_default().as_bytes());
    Err(instruction(&d))
}

/// The address Twitch gives already carries the code, so a phone that scans it has nothing to type.
fn instruction(d: &Device) -> String {
    sdk::sign_in_kept(&d.verification_uri, &d.user_code, DEVICE_KEY)
}

fn renew(client_id: &str, old: &Token, now_ms: i64) -> Result<Token, RenewError> {
    let (status, body) = post_form(&format!("{ID}/token"), &[("client_id", client_id), ("grant_type", "refresh_token"), ("refresh_token", &old.refresh)]).map_err(RenewError::Failed)?;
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
    let expires = if t.expires_in > 0 { t.expires_in } else { 4 * 3600 };
    let token = Token { access: t.access_token.clone(), refresh: t.refresh_token.clone(), expires_ms: now_ms + expires * 1000 };
    host::kv_set(TOKEN_KEY, serde_json::to_string(&token).unwrap_or_default().as_bytes());
    token
}

// ---------------------------------------------------------------------------
// What Twitch sends
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
struct Page<T> {
    #[serde(default)]
    data: Vec<T>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Stream {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub user_login: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub game_name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub viewer_count: u64,
    #[serde(default)]
    pub started_at: String,
    /// A template with `{width}` and `{height}` in it.
    #[serde(default)]
    pub thumbnail_url: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct User {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub profile_image_url: String,
}

/// Profile pictures by user id, kept so each is asked for once a week.
#[derive(Serialize, Deserialize, Default)]
struct Avatars {
    urls: BTreeMap<String, String>,
    #[serde(default)]
    fetched_ms: i64,
}

impl Avatars {
    fn load() -> Avatars {
        host::kv_get(AVATARS_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
    }
    fn has(&self, id: &str) -> bool {
        self.urls.contains_key(id)
    }
    fn get(&self, id: &str) -> Option<&str> {
        self.urls.get(id).map(String::as_str).filter(|u| !u.is_empty())
    }
    /// Forgets pictures a week old, before the refresh decides which to fetch, so it fetches them
    /// all again rather than showing none.
    fn expire(&mut self, now_ms: i64) {
        if now_ms - self.fetched_ms > 7 * 86_400_000 {
            self.urls.clear();
            self.fetched_ms = now_ms;
        }
    }
    fn add(&mut self, users: &[User]) {
        for u in users {
            self.urls.insert(u.id.clone(), u.profile_image_url.clone());
        }
        while self.urls.len() > 500 {
            let first = self.urls.keys().next().cloned();
            if let Some(k) = first {
                self.urls.remove(&k);
            }
        }
    }
    fn save(&self) {
        host::kv_set(AVATARS_KEY, serde_json::to_string(self).unwrap_or_default().as_bytes());
    }
}

/// A live stream as a channel that is on, and the stream itself as what is on it.
pub fn stream_items(s: &Stream, avatar: Option<&str>, app: &str, now_ms: i64) -> Vec<Item> {
    if s.user_login.is_empty() {
        return Vec::new();
    }
    let name = if s.user_name.trim().is_empty() { s.user_login.clone() } else { s.user_name.clone() };
    let started_ms = parse_iso8601(&s.started_at);
    // A number for the game, so that a picture of the last one is not kept for this one.
    let game = s.game_name.bytes().fold(0u16, |sum, byte| sum.wrapping_mul(31).wrapping_add(u16::from(byte)));
    let preview = (!s.thumbnail_url.is_empty()).then(|| format!("{}?r={}.{game}", s.thumbnail_url.replace("{width}", "1280").replace("{height}", "720"), preview_since(started_ms, now_ms) / 60_000));
    let action = Action { view: Some(stream_link(&s.user_login, app)), fallback_launch: Some(app.to_string()), title: Some(name.clone()), ..Default::default() };
    let channel = Item {
        id: format!("ch:{}", s.user_login),
        kind: ItemKind::Channel,
        title: name.clone(),
        channel_id: Some(s.user_login.clone()),
        channel_name: Some(name.clone()),
        logo: avatar.map(str::to_string),
        thumbnail: preview.clone(),
        action: action.clone(),
        ..Default::default()
    };
    let facts = match s.game_name.trim() {
        "" => watching(s.viewer_count),
        game => playing(game, s.viewer_count),
    };
    let live = Item {
        id: format!("live:{}", if s.id.is_empty() { s.user_login.clone() } else { s.id.clone() }),
        kind: ItemKind::Schedule,
        title: if s.title.trim().is_empty() { name.clone() } else { clip(s.title.trim(), 90) },
        subtitle: Some(facts),
        channel_id: Some(s.user_login.clone()),
        channel_name: Some(name),
        start_ms: Some(started_ms.unwrap_or(now_ms)),
        thumbnail: preview,
        action,
        ..Default::default()
    };
    vec![channel, live]
}

/// When the preview now shown was first due, counted from the stream's start, or by the clock
/// for a stream that does not say when it started.
fn preview_since(started_ms: Option<i64>, now_ms: i64) -> i64 {
    let early = EARLY_PREVIEWS * EARLY_PREVIEW_MS;
    match started_ms.map(|start| (start, now_ms - start)) {
        Some((start, age)) if (0..early).contains(&age) => start + age / EARLY_PREVIEW_MS * EARLY_PREVIEW_MS,
        Some((start, age)) if age >= early => start + early + (age - early) / PREVIEW_MS * PREVIEW_MS,
        _ => now_ms / PREVIEW_MS * PREVIEW_MS,
    }
}

/// The link that opens a channel's stream. With the setting as it comes, Twitch's own link goes
/// to whichever app takes it. Another app named there is the one asked: one of Twitch's own with
/// that link, and any other with the channel's web address, which is what such apps open.
fn stream_link(login: &str, app: &str) -> String {
    let package = app.contains('.') && app.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'));
    if app == DEFAULT_APP || !package {
        format!("twitch://stream/{login}")
    } else if app.starts_with("tv.twitch.") {
        format!("intent://stream/{login}#Intent;scheme=twitch;package={app};end")
    } else {
        format!("intent://www.twitch.tv/{login}#Intent;scheme=https;package={app};end")
    }
}

/// How many are watching a stream that names no game.
fn watching(n: u64) -> String {
    match n {
        0 => t!("Nobody watching yet"),
        n if n < 1000 => tn!(n, "{n} watching", "{n} watching"),
        // Translators: {thousands} is a count of viewers in thousands, such as 2.7.
        n => t!("{thousands}k watching", thousands = thousands(n)),
    }
}

/// The game being played and how many are watching. A game's name is written as its makers write it.
fn playing(game: &str, n: u64) -> String {
    match n {
        // Translators: {game} is the name of the game being streamed.
        0 => t!("{game}, nobody watching yet", game = game),
        // Translators: {game} is the name of the game being streamed.
        n if n < 1000 => tn!(n, "{game}, {n} watching", "{game}, {n} watching", game = game),
        // Translators: {game} is the name of the game being streamed and {thousands} a count of viewers in thousands, such as 2.7.
        n => t!("{game}, {thousands}k watching", game = game, thousands = thousands(n)),
    }
}

fn thousands(n: u64) -> String {
    sdk::words::decimal(n as f64 / 1000.0, 1)
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lounge_plugin_sdk::HttpResponse;

    #[test]
    fn a_live_stream_is_a_channel_with_something_on() {
        let page: Page<Stream> = serde_json::from_str(r#"{"data": [{"id": "41375541868", "user_id": "459331509", "user_login": "summoningsalt", "user_name": "SummoningSalt",
            "game_id": "509658", "game_name": "Super Mario 64", "type": "live", "title": "16 star speedruns, then history video research", "viewer_count": 2742,
            "started_at": "2026-10-21T19:00:00Z", "language": "en", "thumbnail_url": "https://static-cdn.jtvnw.net/previews-ttv/live_user_summoningsalt-{width}x{height}.jpg"}], "pagination": {}}"#).unwrap();
        let now = parse_iso8601("2026-10-21T21:00:00Z").unwrap();
        let items = stream_items(&page.data[0], Some("https://static-cdn.jtvnw.net/jtv_user_pictures/x.png"), DEFAULT_APP, now);
        assert_eq!(items.len(), 2);
        let ch = &items[0];
        assert_eq!(ch.kind, ItemKind::Channel);
        assert_eq!(ch.title, "SummoningSalt");
        assert_eq!(ch.channel_id.as_deref(), Some("summoningsalt"));
        assert_eq!(ch.logo.as_deref(), Some("https://static-cdn.jtvnw.net/jtv_user_pictures/x.png"));
        assert_eq!(ch.action.view.as_deref(), Some("twitch://stream/summoningsalt"));
        assert_eq!(ch.action.fallback_launch.as_deref(), Some(DEFAULT_APP));
        let live = &items[1];
        assert_eq!(live.kind, ItemKind::Schedule);
        assert_eq!(live.title, "16 star speedruns, then history video research");
        assert_eq!(live.subtitle.as_deref(), Some("Super Mario 64, 2.7k watching"));
        assert_eq!(live.start_ms, parse_iso8601("2026-10-21T19:00:00Z"));
        assert_eq!(live.end_ms, None);
        let preview = live.thumbnail.as_deref().unwrap();
        assert!(preview.starts_with("https://static-cdn.jtvnw.net/previews-ttv/live_user_summoningsalt-1280x720.jpg?r="));
        assert_eq!(ch.thumbnail, live.thumbnail);
    }

    #[test]
    fn the_app_named_in_the_settings_is_the_one_asked_to_open_a_stream() {
        let live = Stream { user_login: "summoningsalt".into(), ..Default::default() };
        let opens = |app: &str| stream_items(&live, None, app, 0)[0].action.clone();
        // Left as it comes, Twitch's own link goes to whichever app takes it.
        assert_eq!((opens(DEFAULT_APP).view.as_deref(), opens(DEFAULT_APP).fallback_launch.as_deref()), (Some("twitch://stream/summoningsalt"), Some(DEFAULT_APP)));
        // Another app is asked by name, with the kind of link it opens.
        let other = opens("com.github.andreyasadchy.xtra");
        assert_eq!((other.view.as_deref(), other.fallback_launch.as_deref()), (Some("intent://www.twitch.tv/summoningsalt#Intent;scheme=https;package=com.github.andreyasadchy.xtra;end"), Some("com.github.andreyasadchy.xtra")));
        assert_eq!(opens("tv.twitch.android.viewer").view.as_deref(), Some("intent://stream/summoningsalt#Intent;scheme=twitch;package=tv.twitch.android.viewer;end"));
        // What is no package name cannot be asked for by name.
        assert_eq!(opens("Twitch;S.x=1").view.as_deref(), Some("twitch://stream/summoningsalt"));
        // Both tiles of a stream open the same way.
        let items = stream_items(&live, None, "com.github.andreyasadchy.xtra", 0);
        assert_eq!(items[0].action, items[1].action);
    }

    #[test]
    fn a_stream_s_preview_is_fetched_again_now_and_then_and_sooner_at_its_start() {
        let start = parse_iso8601("2026-10-21T19:00:00Z").unwrap();
        let live = Stream { user_login: "x".into(), started_at: "2026-10-21T19:00:00Z".into(), thumbnail_url: "https://static-cdn.jtvnw.net/previews-ttv/live_user_x-{width}x{height}.jpg".into(), ..Default::default() };
        let preview = |minutes: i64| stream_items(&live, None, DEFAULT_APP, start + minutes * 60_000)[0].thumbnail.clone().unwrap();
        // Twice in its first ten minutes, then every half hour.
        assert!(preview(3) != preview(6) && preview(6) != preview(12));
        assert_eq!((preview(12), preview(25)), (preview(39), preview(39)));
        assert_ne!(preview(39), preview(41));
        let mut seen: Vec<String> = (0..180).step_by(5).map(preview).collect();
        seen.dedup();
        assert_eq!(seen.len(), 8);
        // A stream that goes on to another game has a new picture at once.
        let other_game = Stream { game_name: "Chess".into(), ..live.clone() };
        assert_ne!(stream_items(&other_game, None, DEFAULT_APP, start + 12 * 60_000)[0].thumbnail, Some(preview(12)));
        // Another stream of the same channel never has the address of this one's pictures.
        let later = Stream { started_at: "2026-10-22T19:00:00Z".into(), ..live.clone() };
        assert_ne!(stream_items(&later, None, DEFAULT_APP, start + 86_400_000)[0].thumbnail, Some(preview(0)));
        // One that does not say when it started goes by the clock.
        let undated = Stream { started_at: String::new(), ..live.clone() };
        let by_clock = |ms: i64| stream_items(&undated, None, DEFAULT_APP, ms)[0].thumbnail.clone();
        assert!(by_clock(0) == by_clock(PREVIEW_MS - 1) && by_clock(0) != by_clock(PREVIEW_MS));
    }

    #[test]
    fn viewer_counts_read_well() {
        assert_eq!(watching(0), "Nobody watching yet");
        assert_eq!(watching(1), "1 watching");
        assert_eq!(watching(42), "42 watching");
        assert_eq!(watching(12_345), "12.3k watching");
        let quiet = |game: &str| Stream { user_login: "x".into(), game_name: game.into(), ..Default::default() };
        assert_eq!(stream_items(&quiet(""), None, DEFAULT_APP, 0)[1].subtitle.as_deref(), Some("Nobody watching yet"));
        assert_eq!(stream_items(&quiet("Chess"), None, DEFAULT_APP, 0)[1].subtitle.as_deref(), Some("Chess, nobody watching yet"));
        assert_eq!(stream_items(&quiet("osu!"), None, DEFAULT_APP, 0)[1].subtitle.as_deref(), Some("osu!, nobody watching yet"));
    }

    #[test]
    fn the_sign_in_instruction_names_the_code() {
        let d = Device { device_code: "x".into(), user_code: "ABCDEFGH".into(), verification_uri: "https://www.twitch.tv/activate?public=true&device-code=ABCDEFGH".into(), expires_ms: 0, client_id: None };
        assert_eq!(instruction(&d), "Sign in: on your phone open www.twitch.tv/activate and enter ABCDEFGH, then press Refresh now here.");
        // Off the TV no setting is filled in, so the first one asked for is named.
        assert_eq!(Client::connect(0).err().as_deref(), Some("Add the client ID in the plugin's settings."));
        assert_eq!(sdk::url_encode("urn:ietf:params:oauth:grant-type:device_code"), "urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code");
    }

    #[test]
    fn a_pending_code_is_kept_until_twitch_says_it_is_spent() {
        let tv = sdk::testing::Host::of::<Twitch>();
        let answer = |status: u16, message: &str| HttpResponse { status, body: format!(r#"{{"status":{status},"message":"{message}"}}"#), ..Default::default() };
        let device = Device { device_code: "old".into(), user_code: "OLDCODE1".into(), verification_uri: "https://www.twitch.tv/activate?device-code=OLDCODE1".into(), expires_ms: 1_800_000, client_id: None };
        tv.set("client_id", "abc").at(1000).keep(DEVICE_KEY, serde_json::to_vec(&device).unwrap());
        tv.answer_with("POST", &format!("{ID}/token"), answer(503, "service unavailable"));
        tv.answer_with("POST", &format!("{ID}/token"), answer(400, "authorization_pending"));
        tv.answer_with("POST", &format!("{ID}/token"), answer(400, "invalid device code"));
        tv.answer_with("POST", &format!("{ID}/device"), HttpResponse { status: 200, body: r#"{"device_code":"new","user_code":"NEWCODE2","verification_uri":"https://www.twitch.tv/activate?device-code=NEWCODE2","expires_in":1800}"#.into(), ..Default::default() });
        let kept = || serde_json::from_slice::<Device>(&tv.kept(DEVICE_KEY).unwrap()).unwrap().user_code;

        // A server error and a code still waiting both leave the person with the code they are typing.
        for _ in 0..2 {
            assert!(device_step("abc", 1000).err().unwrap().contains("OLDCODE1"));
            assert_eq!(kept(), "OLDCODE1");
        }
        // A code Twitch no longer takes is replaced.
        assert!(device_step("abc", 1000).err().unwrap().contains("NEWCODE2"));
        assert_eq!(kept(), "NEWCODE2");
        assert_eq!(tv.requests().iter().filter(|r| r.url.ends_with("/device")).count(), 1);
    }

    #[test]
    fn a_code_for_another_client_id_is_replaced() {
        let tv = sdk::testing::Host::of::<Twitch>();
        let pending = |client: &str| format!(r#"{{"device_code":"old","user_code":"OLDCODE1","verification_uri":"https://www.twitch.tv/activate?device-code=OLDCODE1","expires_ms":1800000{client}}}"#);
        tv.set("client_id", "abc").at(1000);
        tv.answer_with("POST", &format!("{ID}/token"), HttpResponse { status: 400, body: r#"{"status":400,"message":"authorization_pending"}"#.into(), ..Default::default() });
        tv.answer_with("POST", &format!("{ID}/device"), HttpResponse { status: 200, body: r#"{"device_code":"new","user_code":"NEWCODE2","verification_uri":"https://www.twitch.tv/activate?device-code=NEWCODE2","expires_in":1800}"#.into(), ..Default::default() });

        // A code kept with no Client ID beside it is taken as issued for the current one.
        tv.keep(DEVICE_KEY, pending(""));
        assert!(device_step("abc", 1000).err().unwrap().contains("OLDCODE1"));
        tv.keep(DEVICE_KEY, pending(r#","client_id":"abc""#));
        assert!(device_step("abc", 1000).err().unwrap().contains("OLDCODE1"));
        // After the Client ID changes, the old code can never work, so a new one is shown.
        tv.keep(DEVICE_KEY, pending(r#","client_id":"other""#));
        assert!(device_step("abc", 1000).err().unwrap().contains("NEWCODE2"));
        let kept: Device = serde_json::from_slice(&tv.kept(DEVICE_KEY).unwrap()).unwrap();
        assert_eq!(kept.client_id.as_deref(), Some("abc"));
        assert_eq!(tv.requests().iter().filter(|r| r.url.ends_with("/token")).count(), 2);
    }

    #[test]
    fn signed_out_it_asks_for_a_code_again_and_forgets_who_was_signed_in() {
        let tv = sdk::testing::Host::of::<Twitch>();
        tv.set("client_id", "abc").at(1000);
        assert!(!tv.sign_out());
        tv.keep(TOKEN_KEY, r#"{"access":"tok","refresh":"r","expires_ms":9000000000000}"#).keep(USER_KEY, "1234").keep(AVATARS_KEY, "{}");
        assert!(tv.sign_out());
        assert_eq!((tv.kept(TOKEN_KEY), tv.kept(USER_KEY)), (None, None));
        // Pictures of channels are not the account's, and stay.
        assert!(tv.kept(AVATARS_KEY).is_some());
        // The refresh asks for a code with the Client ID, which is a setting and stays.
        tv.answer_with("POST", &format!("{ID}/device"), HttpResponse { status: 200, body: r#"{"device_code":"new","user_code":"NEWCODE2","verification_uri":"https://www.twitch.tv/activate?device-code=NEWCODE2","expires_in":1800}"#.into(), ..Default::default() });
        let said = <Twitch as sdk::Plugin>::refresh(&tv.context()).unwrap_err();
        assert!(said.contains("NEWCODE2"), "{said}");
        assert_eq!(tv.requests().len(), 1);
        assert!(!tv.requests()[0].headers.contains_key("Authorization"));
        assert!(tv.kept(DEVICE_KEY).is_some() && tv.kept(TOKEN_KEY).is_none());
    }

    #[test]
    fn only_a_refused_renewal_asks_for_a_new_sign_in() {
        let token = |expires_ms| Token { access: "old".into(), refresh: "r".into(), expires_ms };
        assert!(matches!(after_renewal(token(10), Err(RenewError::Refused(400)), 0), Renewed::SignInAgain));
        assert!(matches!(after_renewal(token(10), Err(RenewError::Failed("HTTP 503".into())), 0), Renewed::Use(t) if t.access == "old"));
        assert!(matches!(after_renewal(token(10), Err(RenewError::Failed("timed out".into())), 20), Renewed::TryLater(e) if e == "Could not renew the Twitch sign-in. It tries again on the next refresh."));
    }
}
