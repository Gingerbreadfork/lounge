//! Spotify: what you listened to lately, your playlists, saved albums and podcasts from your
//! Spotify account, and any Spotify links you paste, opened in the Spotify app. Spotify gives
//! third-party apps no sign-in by code, so the sign-in is a link opened on the phone and the
//! address it lands on pasted back; the plugin keeps the session going from there, until
//! Spotify ends it, which it does six months after every sign-in.

use lounge_plugin_sdk::{self as sdk, host, mark, parse_iso8601, t, tn, Action, HttpRequest, HttpResponse, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub struct Spotify;

const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com";
const OEMBED: &str = "https://open.spotify.com/oembed";
const REDIRECT_URI: &str = "http://127.0.0.1:8888/callback";
const SCOPES: &str = "user-read-recently-played playlist-read-private playlist-read-collaborative user-library-read";
const APP_PACKAGE: &str = "com.spotify.tv.android";
const TOKEN_KEY: &str = "token";
const USED_CODE_KEY: &str = "used_code";
const VERIFIER_KEY: &str = "verifier";
const CONTEXTS_KEY: &str = "contexts";
const PICKS_KEY: &str = "picks";
const PAUSE_KEY: &str = "pause_until";
/// Most tiles in Recently played: one per playlist, album or artist listened to.
const RECENT_ITEMS: usize = 20;
/// Most lookups of names and covers in one refresh; the rest come with the next.
const LOOKUPS: usize = 15;
/// How long a name and cover serve before being asked for again; Spotify calls cover
/// addresses temporary.
const KNOWN_FOR_MS: i64 = 7 * 86_400_000;
/// How long a title Spotify refused is left alone before being asked about again.
const REFUSED_FOR_MS: i64 = 86_400_000;
/// How long one sign-in link stays good for, so the link a person opened still matches.
const VERIFIER_FOR_MS: i64 = 86_400_000;
const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;
const PAUSE: &str = mark!("Spotify is asking for a pause between requests. It tries again on the next refresh.");
const PAUSE_OF_AN_HOUR: &str = mark!("Spotify is asking for a pause between requests. It tries again within the hour.");
const LONG_PAUSE: &str = mark!("Spotify is asking for a long pause between requests. It tries again when the pause is over, which can take up to a day.");
/// How often the plugin is refreshed, which is how long after a pause it may be before it asks again.
const REFRESH_MINUTES: u32 = 15;
const QUOTA: &str = mark!("Spotify's daily allowance for this app is used up. It comes back tomorrow.");
// Translators: "Refresh now" is the button on the plugin's page on the TV.
const SIGNED_OUT: &str = mark!("Spotify no longer accepts this sign-in. Press Refresh now to sign in again.");
// Translators: "Refresh now" is the button on the plugin's page on the TV.
const NARROW_SIGN_IN: &str = mark!("Spotify says this sign-in doesn't cover what the plugin reads. Press Refresh now to sign in again.");

impl sdk::Plugin for Spotify {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.spotify".into(),
            name: "Spotify".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Recently played, your playlists, saved albums and podcasts from your Spotify account, or any Spotify links you paste, opened in Spotify."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["api.spotify.com".into(), "accounts.spotify.com".into(), "open.spotify.com".into(), "*.scdn.co".into(), "*.spotifycdn.com".into()],
            refresh_minutes: REFRESH_MINUTES,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "recent".into(), title: t!("Recently played on Spotify"), style: RowStyle::Landscape },
                RowSpec { id: "playlists".into(), title: t!("Your playlists on Spotify"), style: RowStyle::Landscape },
                RowSpec { id: "albums".into(), title: t!("Saved albums on Spotify"), style: RowStyle::Landscape },
                RowSpec { id: "podcasts".into(), title: t!("Your podcasts on Spotify"), style: RowStyle::Landscape },
                RowSpec { id: "picks".into(), title: t!("Your picks on Spotify"), style: RowStyle::Landscape },
            ],
            settings: vec![
                SettingSpec {
                    key: "links".into(),
                    label: t!("Spotify links"),
                    kind: SettingKind::List,
                    required: false,
                    // Translators: "Share" and "Copy link" are menu entries in the Spotify app.
                    help: Some(t!("Playlists, albums, artists or podcasts to keep on the home, one share link per line. Needs no account. Share, Copy link in Spotify gives you one.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "client_id".into(),
                    label: t!("Spotify Client ID"),
                    kind: SettingKind::Text,
                    required: false,
                    // Translators: {redirect} is a web address. "Web API" and "User Management" are names on Spotify's developer dashboard.
                    help: Some(t!(
                        "To show your own listening, playlists, albums and podcasts, make an app at Spotify and paste its Client ID here. At developer.spotify.com/dashboard, signed in with a Premium account, create an app: tick Web API and give it the redirect URI {redirect}, exactly. If another account will listen, add it under User Management. The sign-in link then appears here and on the TV.",
                        redirect = REDIRECT_URI
                    )),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "code".into(),
                    label: t!("Sign-in address"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("Paste the whole address of the page Spotify sends you to after you sign in. After you agree on the sign-in page, the browser goes to a page that can't be reached; that is expected, so copy its address from the address bar.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "recent".into(), label: t!("Recently played row"), kind: SettingKind::Toggle, required: false, help: None, default: Some("true".into()), ..Default::default() },
                SettingSpec { key: "playlists".into(), label: t!("Playlists row"), kind: SettingKind::Toggle, required: false, help: None, default: Some("true".into()), ..Default::default() },
                SettingSpec { key: "albums".into(), label: t!("Saved albums row"), kind: SettingKind::Toggle, required: false, help: None, default: Some("true".into()), ..Default::default() },
                SettingSpec { key: "podcasts".into(), label: t!("Podcasts row"), kind: SettingKind::Toggle, required: false, help: Some(t!("The shows you follow.")), default: Some("true".into()), ..Default::default() },
            ],
            homepage: Some("https://www.spotify.com".into()),
            self_signed_servers: false,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            // The address pasted for the sign-in is a setting, and the note that it was used stays with it.
            sign_in_keys: vec![TOKEN_KEY.into()],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let links = parse_links(&host::setting("links").unwrap_or_default());
        let account = Account::connect(ctx.now_ms)?;
        if account.is_none() && links.is_empty() {
            return sdk::nothing_yet(&t!("Nothing to show yet. Paste some Spotify links, or a Client ID for your account, in the plugin's settings."));
        }
        sdk::note(None);
        let mut items = Vec::new();
        let mut failures = Vec::new();

        if !links.is_empty() {
            let mut picks = Picks::load();
            items.extend(picks.items_for(&links, ctx.now_ms));
            picks.save();
        }

        if let Some(mut client) = account {
            let mut contexts = Contexts::load(ctx.now_ms);
            if toggle("playlists") || toggle("recent") {
                match client.get_json::<Page<Playlist>>("/me/playlists?limit=50") {
                    Ok(page) => {
                        let playlists = page.present();
                        contexts.learn_playlists(&playlists, ctx.now_ms);
                        if toggle("playlists") {
                            let count = playlists.len() as i32;
                            items.extend(playlists.into_iter().enumerate().filter_map(|(i, p)| playlist_item(p, count - i as i32)));
                        }
                    }
                    Err(e) => failures.push(e),
                }
            }
            if toggle("recent") {
                match client.get_json::<Page<Play>>("/me/player/recently-played?limit=50") {
                    Ok(page) => {
                        let listened = listened_to(page.present());
                        contexts.fill(&mut client, &listened, ctx.now_ms);
                        let count = listened.len() as i32;
                        items.extend(listened.into_iter().enumerate().filter_map(|(i, l)| contexts.item_for(&l, count - i as i32)));
                    }
                    Err(e) => failures.push(e),
                }
            }
            contexts.save();
            if toggle("albums") {
                match client.get_json::<Page<SavedAlbum>>("/me/albums?limit=50") {
                    Ok(page) => {
                        let albums = page.present();
                        let count = albums.len() as i32;
                        items.extend(albums.into_iter().enumerate().filter_map(|(i, a)| album_item(a, count - i as i32)));
                    }
                    Err(e) => failures.push(e),
                }
            }
            if toggle("podcasts") {
                match client.get_json::<Page<SavedShow>>("/me/shows?limit=50") {
                    Ok(page) => {
                        let shows = page.present();
                        let count = shows.len() as i32;
                        items.extend(shows.into_iter().enumerate().filter_map(|(i, s)| show_item(s, count - i as i32)));
                    }
                    Err(e) => failures.push(e),
                }
            }
            if let Some(left) = client.token.days_left(ctx.now_ms)
                && left <= 14
            {
                sdk::warn!("Spotify ends this sign-in in {left} days; it asks for a new one every six months");
            }
        }
        for e in &failures {
            sdk::warn!("{e}");
        }
        if items.is_empty()
            && let Some(e) = failures.into_iter().next()
        {
            return Err(e);
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{} tiles from Spotify", items.len());
        Ok(items)
    }
}

sdk::export_plugin!(Spotify);

fn toggle(key: &str) -> bool {
    host::setting(key).map(|v| v != "false").unwrap_or(true)
}

/// Reads a value that Spotify may send as `null` as its default instead.
fn or_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Option::<T>::deserialize(d).map(Option::unwrap_or_default)
}

// ---------------------------------------------------------------------------
// Signing in: a link on the phone, the address pasted back, then refresh tokens
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone)]
struct Token {
    access: String,
    refresh: String,
    expires_ms: i64,
    /// The app the token belongs to; a new Client ID signs in afresh.
    client_id: String,
    /// When the person signed in; Spotify ends the session six months on.
    #[serde(default)]
    signed_in_ms: i64,
}

impl Token {
    fn days_left(&self, now_ms: i64) -> Option<i64> {
        (self.signed_in_ms > 0).then(|| (self.signed_in_ms + 182 * DAY_MS - now_ms) / DAY_MS)
    }
}

#[derive(Serialize, Deserialize)]
struct Verifier {
    value: String,
    client_id: String,
    made_ms: i64,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: i64,
}

#[derive(Deserialize, Default)]
struct OAuthError {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

/// What the person pasted into the sign-in setting.
#[derive(Debug, PartialEq, Eq)]
pub enum Pasted {
    Nothing,
    Code(String),
    Declined,
}

/// The code in a pasted address, a bare code, or that the sign-in was declined.
pub fn pasted_code(value: &str) -> Pasted {
    let value = value.trim();
    if value.is_empty() {
        return Pasted::Nothing;
    }
    let param = |key: &str| {
        value.find(key).map(|i| &value[i + key.len()..]).map(|rest| rest.split(['&', '#', ' ', '\n']).next().unwrap_or("").to_string()).filter(|v| !v.is_empty())
    };
    if let Some(code) = param("code=") {
        return Pasted::Code(code);
    }
    if param("error=").is_some() {
        return Pasted::Declined;
    }
    if value.contains("://") || value.contains('/') || value.contains('?') {
        return Pasted::Nothing;
    }
    Pasted::Code(value.to_string())
}

/// The PKCE verifier behind the current sign-in link, kept for a day so a link already opened
/// still matches. It is made from the TV's chance. A Lounge too old to give any has it hashed
/// from the moment, the app and whatever came before.
fn verifier(client_id: &str, now_ms: i64) -> String {
    if let Some(v) = host::kv_get(VERIFIER_KEY).and_then(|b| serde_json::from_slice::<Verifier>(&b).ok())
        && v.client_id == client_id
        && now_ms - v.made_ms < VERIFIER_FOR_MS
    {
        return v.value;
    }
    let previous = host::kv_get_string(VERIFIER_KEY).unwrap_or_default();
    let seed = host::random().map(|chance| chance.to_vec()).unwrap_or_else(|| format!("{now_ms}:{client_id}:{previous}").into_bytes());
    let mut material = Sha256::digest(&seed).to_vec();
    material.extend(Sha256::digest(&material));
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let value: String = material.iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect();
    host::kv_set(VERIFIER_KEY, serde_json::to_string(&Verifier { value: value.clone(), client_id: client_id.to_string(), made_ms: now_ms }).unwrap_or_default().as_bytes());
    value
}

/// The S256 challenge for a verifier: its SHA-256, in base64url without padding.
pub fn challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

/// The link the person opens on the phone to let the app in.
pub fn authorize_url(client_id: &str, verifier: &str) -> String {
    format!(
        "{ACCOUNTS}/authorize?response_type=code&client_id={}&scope={}&redirect_uri={}&code_challenge_method=S256&code_challenge={}&show_dialog=true",
        sdk::url_encode(client_id),
        sdk::url_encode(SCOPES),
        sdk::url_encode(REDIRECT_URI),
        challenge(verifier)
    )
}

/// What to do to sign in. The sentence names the link without its scheme, since the host cuts
/// an address written with one down to its path; the ask carries the link whole.
fn instruction(client_id: &str, verifier: &str, again: bool) -> String {
    // Translators: "Sign-in address" is the name of one of this plugin's settings.
    let after = t!("After you agree, copy the whole address of the page that can't be reached into the Sign-in address setting.");
    let link = authorize_url(client_id, verifier);
    // Translators: "Plugins" is a page of the phone companion and {link} a web address.
    let open = t!("Sign in on your phone: in the phone companion open Plugins, then Spotify, and tap the link there, or open {link}.", link = link.strip_prefix("https://").unwrap_or(&link));
    let ended = again.then(|| t!("Spotify ends every sign-in after six months, so it is time to sign in again."));
    let say = sdk::words::sentences(&[ended, Some(open), Some(after.clone())].into_iter().flatten().collect::<Vec<_>>());
    sdk::ask(sdk::Ask { say, link: Some(link), code: None, after: Some(after), watch: false, code_key: None })
}

struct Client {
    client_id: String,
    token: Token,
    now_ms: i64,
    /// Set once Spotify has asked for a pause; nothing more is asked this refresh.
    paused: bool,
}

/// The sign-in the settings ask for: none without a Client ID, else a client, with the
/// sentence to show meanwhile as the error.
struct Account;

/// When the pause Spotify last asked for is over.
fn paused_until() -> Option<i64> {
    host::kv_get_string(PAUSE_KEY).and_then(|v| v.parse().ok())
}

/// What to say of a pause with `left_ms` to go: when the plugin asks again, as near as holds
/// whenever in that time the next refresh falls.
fn pause_of(left_ms: i64) -> &'static str {
    let refresh = i64::from(REFRESH_MINUTES);
    match left_ms / 60_000 {
        left if left < refresh => PAUSE,
        left if left < 60 - refresh => PAUSE_OF_AN_HOUR,
        _ => LONG_PAUSE,
    }
}

impl Account {
    fn connect(now_ms: i64) -> Result<Option<Client>, String> {
        let Some(client_id) = host::setting("client_id").map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        let pasted = pasted_code(&host::setting("code").unwrap_or_default());
        let used = host::kv_get_string(USED_CODE_KEY);
        let fresh_code = match &pasted {
            Pasted::Code(code) if used.as_deref() != Some(code.as_str()) => Some(code.clone()),
            _ => None,
        };
        let saved: Option<Token> = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|t: &Token| t.client_id == client_id);
        // With no one signed in and no code to take, the link is offered. That asks Spotify
        // nothing, so a pause does not stand in its way.
        let offers_link = saved.is_none() && fresh_code.is_none();
        if let Some(until) = paused_until().filter(|until| *until > now_ms && !offers_link) {
            return Err(sdk::tr(pause_of(until - now_ms)));
        }
        let token = if let Some(code) = fresh_code {
            exchange_code(&client_id, &code, now_ms)?
        } else {
            match saved {
                Some(t) if t.expires_ms - now_ms > 2 * MINUTE_MS => t,
                Some(t) => match renew(&client_id, &t, now_ms) {
                    Ok(t) => t,
                    Err(Refusal::Refused(why)) => {
                        sdk::warn!("Spotify refused to renew the sign-in ({why})");
                        host::kv_delete(TOKEN_KEY);
                        return Err(instruction(&client_id, &verifier(&client_id, now_ms), true));
                    }
                    Err(Refusal::Failed(e)) if t.expires_ms > now_ms => {
                        sdk::warn!("could not renew the sign-in ({e}); using the current one");
                        t
                    }
                    Err(Refusal::Failed(e)) => {
                        sdk::warn!("could not renew the sign-in ({e})");
                        return Err(couldnt_renew(&e));
                    }
                },
                None if pasted == Pasted::Declined => {
                    return Err(sdk::words::sentences(&[t!("The sign-in was declined on the phone."), instruction(&client_id, &verifier(&client_id, now_ms), false)]));
                }
                None => return Err(instruction(&client_id, &verifier(&client_id, now_ms), false)),
            }
        };
        Ok(Some(Client { client_id, token, now_ms, paused: false }))
    }
}

fn couldnt_renew(why: &str) -> String {
    // Translators: {why} is a sentence or two of its own saying what went wrong.
    t!("Couldn't renew the Spotify sign-in. {why}", why = why)
}

/// Why a renewal did not give a token: Spotify refused the refresh token, or nothing usable
/// came back.
enum Refusal {
    Refused(String),
    Failed(String),
}

fn token_post(fields: &[(&str, &str)]) -> Result<(u16, String), String> {
    let body = fields.iter().map(|(k, v)| format!("{}={}", sdk::url_encode(k), sdk::url_encode(v))).collect::<Vec<_>>().join("&");
    let req = HttpRequest {
        method: "POST".into(),
        url: format!("{ACCOUNTS}/api/token"),
        headers: [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string()), ("Accept".to_string(), "application/json".to_string())].into_iter().collect(),
        body: Some(body),
        timeout_ms: 0,
        ..Default::default()
    };
    let r = sdk::fetch_online("Spotify", &req)?;
    Ok((r.status, r.body))
}

fn save_token(t: TokenAnswer, keep_refresh: &str, client_id: &str, signed_in_ms: i64, now_ms: i64) -> Token {
    let lifetime_ms = if t.expires_in > 0 { t.expires_in * 1000 } else { 3_600_000 };
    let token = Token {
        access: t.access_token,
        refresh: t.refresh_token.filter(|r| !r.is_empty()).unwrap_or_else(|| keep_refresh.to_string()),
        expires_ms: now_ms + lifetime_ms,
        client_id: client_id.to_string(),
        signed_in_ms,
    };
    host::kv_set(TOKEN_KEY, serde_json::to_string(&token).unwrap_or_default().as_bytes());
    token
}

/// Turns the code the person pasted into a session, or says what went wrong. A code Spotify
/// took, or refused as spent, is remembered so it is not tried again; one refused for another
/// reason is kept for after the fix.
fn exchange_code(client_id: &str, code: &str, now_ms: i64) -> Result<Token, String> {
    let verifier = verifier(client_id, now_ms);
    let (status, body) = token_post(&[("client_id", client_id), ("grant_type", "authorization_code"), ("code", code), ("redirect_uri", REDIRECT_URI), ("code_verifier", &verifier)])?;
    if (200..300).contains(&status) {
        let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| {
            sdk::warn!("unexpected token answer: {e}");
            sdk::unreadable("Spotify", ACCOUNTS)
        })?;
        host::kv_set(USED_CODE_KEY, code.as_bytes());
        host::kv_delete(VERIFIER_KEY);
        return Ok(save_token(t, "", client_id, now_ms, now_ms));
    }
    let e: OAuthError = serde_json::from_str(&body).unwrap_or_default();
    sdk::warn!("the sign-in code was refused: HTTP {status} {} {}", e.error, e.error_description);
    let description = e.error_description.to_lowercase();
    Err(match e.error.as_str() {
        "invalid_client" => t!("Spotify does not know this Client ID. Check it against the app in the developer dashboard."),
        // Translators: {redirect} is a web address.
        "invalid_grant" if description.contains("redirect") => t!("The app's redirect URI must be {redirect}, exactly. Set it in the app's dashboard, then sign in again.", redirect = REDIRECT_URI),
        "invalid_grant" if description.contains("verifier") || description.contains("challenge") => {
            host::kv_set(USED_CODE_KEY, code.as_bytes());
            host::kv_delete(VERIFIER_KEY);
            sdk::words::sentences(&[t!("That sign-in came from an earlier link."), instruction(client_id, &self::verifier(client_id, now_ms), false)])
        }
        "invalid_grant" => {
            host::kv_set(USED_CODE_KEY, code.as_bytes());
            sdk::words::sentences(&[t!("That sign-in address did not work; a code is good for a few minutes and once."), instruction(client_id, &verifier, false)])
        }
        _ => sdk::online_error("Spotify", status),
    })
}

fn renew(client_id: &str, old: &Token, now_ms: i64) -> Result<Token, Refusal> {
    if old.refresh.is_empty() {
        return Err(Refusal::Refused("no refresh token".into()));
    }
    let (status, body) = token_post(&[("client_id", client_id), ("grant_type", "refresh_token"), ("refresh_token", &old.refresh)]).map_err(Refusal::Failed)?;
    if (200..300).contains(&status) {
        let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| {
            sdk::warn!("unexpected renewal answer: {e}");
            Refusal::Failed(sdk::unreadable("Spotify", ACCOUNTS))
        })?;
        return Ok(save_token(t, &old.refresh, client_id, old.signed_in_ms, now_ms));
    }
    let e: OAuthError = serde_json::from_str(&body).unwrap_or_default();
    // Only a refresh token Spotify no longer honours means signing in again; a Client ID it
    // does not know is a setting to fix while the session waits.
    match e.error.as_str() {
        "invalid_grant" => Err(Refusal::Refused(format!("HTTP {status} {}", e.error_description))),
        "invalid_client" => Err(Refusal::Failed(t!("Spotify doesn't know this Client ID. Check it in the plugin's settings."))),
        _ => {
            sdk::warn!("renewal refused: HTTP {status} {} {}", e.error, e.error_description);
            Err(Refusal::Failed(sdk::online_error("Spotify", status)))
        }
    }
}

impl Client {
    /// One answer from the API. A session Spotify no longer accepts is renewed once; a request
    /// for a pause stops everything else this refresh.
    fn get(&mut self, path: &str) -> Result<HttpResponse, String> {
        if self.paused {
            return Err(sdk::tr(pause_of(paused_until().map_or(0, |until| until - self.now_ms))));
        }
        for attempt in 0..2 {
            let r = sdk::fetch_online("Spotify", &HttpRequest::get(format!("{API}{path}")).header("Authorization", &format!("Bearer {}", self.token.access)).header("Accept", "application/json"))?;
            match r.status {
                401 if attempt == 0 => match renew(&self.client_id, &self.token, self.now_ms) {
                    Ok(t) => self.token = t,
                    Err(Refusal::Refused(why)) => {
                        sdk::warn!("Spotify refused to renew the sign-in ({why})");
                        host::kv_delete(TOKEN_KEY);
                        return Err(sdk::tr(SIGNED_OUT));
                    }
                    Err(Refusal::Failed(e)) => return Err(couldnt_renew(&e)),
                },
                401 => return Err(sdk::tr(SIGNED_OUT)),
                429 => {
                    self.paused = true;
                    let wait_s = r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("retry-after")).and_then(|(_, v)| v.trim().parse::<i64>().ok()).unwrap_or(60);
                    let wait_ms = wait_s.clamp(1, 86_400) * 1000;
                    host::kv_set(PAUSE_KEY, (self.now_ms + wait_ms).to_string().as_bytes());
                    return Err(sdk::tr(if r.body.to_uppercase().contains("QUOTA") { QUOTA } else { pause_of(wait_ms) }));
                }
                _ => return Ok(r),
            }
        }
        Err(sdk::tr(SIGNED_OUT))
    }

    fn get_json<T: serde::de::DeserializeOwned>(&mut self, path: &str) -> Result<T, String> {
        let r = self.get(path)?;
        let what = path.split('?').next().unwrap_or(path);
        match r.status {
            200..=299 => serde_json::from_str(&r.body).map_err(|e| {
                sdk::warn!("unexpected answer for {what}: {e}");
                sdk::unreadable("Spotify", API)
            }),
            403 => {
                let why = refused_why(&r.body);
                // A sign-in that covers too little is given up, so the next refresh asks for a new one.
                if why == NARROW_SIGN_IN {
                    host::kv_delete(TOKEN_KEY);
                }
                Err(sdk::tr(why))
            }
            s => {
                sdk::warn!("HTTP {s} for {what}");
                Err(sdk::online_error("Spotify", s))
            }
        }
    }

    /// As [`Client::get_json`], but nothing for a title Spotify does not have or will not
    /// give this app, which is how it answers for its own playlists in development mode.
    fn get_optional<T: serde::de::DeserializeOwned>(&mut self, path: &str) -> Result<Option<T>, String> {
        let r = self.get(path)?;
        match r.status {
            200..=299 => serde_json::from_str(&r.body).map(Some).map_err(|e| e.to_string()),
            403 | 404 => Ok(None),
            s => Err(format!("HTTP {s}")),
        }
    }
}

/// Spotify's 403 says why in plain text, or in JSON with a message. The sentence comes back
/// as written here, for [`sdk::tr`] to say.
fn refused_why(body: &str) -> &'static str {
    #[derive(Deserialize, Default)]
    struct ApiError {
        #[serde(default)]
        error: Inner,
    }
    #[derive(Deserialize, Default)]
    struct Inner {
        #[serde(default)]
        message: String,
    }
    let said = serde_json::from_str::<ApiError>(body).map(|e| e.error.message).ok().filter(|m| !m.is_empty()).unwrap_or_else(|| body.trim().chars().take(200).collect());
    sdk::warn!("HTTP 403: {said}");
    let lower = said.to_lowercase();
    if lower.contains("registered") {
        // Translators: "User Management" is a page of Spotify's developer dashboard.
        mark!("Spotify's app is in development mode and this account is not on its list. Add the account under User Management in the app's dashboard.")
    } else if lower.contains("premium") {
        mark!("Spotify needs the account that made the app to have Premium. Make the app with a Premium account, then paste its Client ID in the plugin's settings.")
    } else if lower.contains("scope") {
        NARROW_SIGN_IN
    } else {
        mark!("Spotify refused the request. Check the app in the developer dashboard.")
    }
}

/// base64url without padding, as PKCE wants its challenge.
pub fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[n as usize & 63] as char);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// What Spotify sends
// ---------------------------------------------------------------------------

/// A page of a list. Spotify puts `null` in place of what it will not give this app, such as
/// its own playlists in development mode, so each entry may be missing.
#[derive(Deserialize, Default)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct Page<T> {
    #[serde(default, deserialize_with = "or_default")]
    pub items: Vec<Option<T>>,
}

impl<T> Page<T> {
    pub fn present(self) -> Vec<T> {
        self.items.into_iter().flatten().collect()
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct ImageRef {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub width: Option<u32>,
}

/// The largest picture, which for Spotify is a 640-pixel square; of pictures with no stated
/// size the first, which Spotify lists largest first.
pub fn largest(images: &[ImageRef]) -> Option<String> {
    images.iter().rev().filter(|i| i.url.starts_with("https://")).max_by_key(|i| i.width.unwrap_or(0)).map(|i| i.url.clone())
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Named {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uri: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Album {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uri: String,
    #[serde(default, deserialize_with = "or_default")]
    pub images: Vec<ImageRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub artists: Vec<Named>,
}

impl Album {
    fn artist_names(&self) -> String {
        self.artists.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(sdk::words::name_comma())
    }
}

impl PartialEq for Album {
    fn eq(&self, other: &Album) -> bool {
        self.uri == other.uri
    }
}

impl Eq for Album {}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Track {
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub album: Album,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Context {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub uri: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Play {
    #[serde(default, deserialize_with = "or_default")]
    pub track: Track,
    #[serde(default)]
    pub played_at: Option<String>,
    #[serde(default)]
    pub context: Option<Context>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Owner {
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Count {
    #[serde(default)]
    pub total: Option<u32>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Playlist {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uri: String,
    #[serde(default, deserialize_with = "or_default")]
    pub images: Vec<ImageRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub owner: Owner,
    /// The songs, under the name Spotify gave the field before 2026.
    #[serde(default, deserialize_with = "or_default")]
    pub tracks: Count,
    /// The songs, under the name Spotify gives the field since 2026.
    #[serde(default, deserialize_with = "or_default")]
    pub items: Count,
}

impl Playlist {
    fn song_count(&self) -> Option<u32> {
        self.items.total.or(self.tracks.total)
    }

    fn subtitle(&self) -> String {
        playlist_subtitle(self.owner.display_name.as_deref(), self.song_count())
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct SavedAlbum {
    #[serde(default)]
    pub added_at: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub album: Album,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Show {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub total_episodes: Option<u32>,
    #[serde(default, deserialize_with = "or_default")]
    pub images: Vec<ImageRef>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct SavedShow {
    #[serde(default, deserialize_with = "or_default")]
    pub show: Show,
}

#[derive(Deserialize, Default, Clone)]
struct Artist {
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "or_default")]
    images: Vec<ImageRef>,
}

#[derive(Deserialize, Default)]
struct Oembed {
    #[serde(default)]
    title: String,
    #[serde(default)]
    thumbnail_url: Option<String>,
}

/// The public card for a Spotify link, which needs no account: a title and a cover.
fn oembed(uri: &str) -> Result<Option<Oembed>, String> {
    let r = sdk::fetch_online("Spotify", &HttpRequest::get(format!("{OEMBED}?url={}", sdk::url_encode(uri))).header("Accept", "application/json"))?;
    match r.status {
        200..=299 => serde_json::from_str::<Oembed>(&r.body).map(Some).map_err(|e| e.to_string()),
        400 | 404 => Ok(None),
        s => Err(format!("HTTP {s}")),
    }
}

// ---------------------------------------------------------------------------
// Recently played: the playlists, albums and artists behind the tracks
// ---------------------------------------------------------------------------

/// Something listened to lately: the context the tracks were played from, or the album of a
/// track played on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listened {
    /// A Spotify URI, which is also what opens it.
    pub uri: String,
    pub last_played_ms: i64,
    /// What is known without asking: an album's name, cover and artists.
    pub album: Option<Album>,
}

/// Groups plays by what they were played from, newest first.
pub fn listened_to(plays: Vec<Play>) -> Vec<Listened> {
    let mut by_uri: BTreeMap<String, Listened> = BTreeMap::new();
    for p in plays {
        let played_ms = p.played_at.as_deref().and_then(parse_iso8601).unwrap_or(0);
        let (uri, album) = match p.context.filter(|c| !c.uri.is_empty()) {
            Some(c) if c.kind == "album" => (c.uri, Some(p.track.album)),
            Some(c) => (c.uri, None),
            None if !p.track.album.uri.is_empty() => (p.track.album.uri.clone(), Some(p.track.album)),
            None => continue,
        };
        let entry = by_uri.entry(uri.clone()).or_insert(Listened { uri, last_played_ms: 0, album: None });
        entry.last_played_ms = entry.last_played_ms.max(played_ms);
        if entry.album.is_none() {
            entry.album = album;
        }
    }
    let mut listened: Vec<Listened> = by_uri.into_values().collect();
    listened.sort_by_key(|l| std::cmp::Reverse(l.last_played_ms));
    listened.truncate(RECENT_ITEMS);
    listened
}

/// What a context is called and looks like, as found once, or that nothing would say.
#[derive(Serialize, Deserialize, Default, Clone)]
struct KnownContext {
    name: String,
    subtitle: Option<String>,
    image: Option<String>,
    fetched_ms: i64,
    #[serde(default)]
    refused: bool,
}

/// Names and covers for the playlists and artists listened to, from the person's own
/// playlists, Spotify's API or its public cards, kept between refreshes so each is asked
/// about once in a while.
#[derive(Default)]
struct Contexts {
    known: BTreeMap<String, KnownContext>,
    now_ms: i64,
}

impl Contexts {
    /// Where the names are kept. Each language keeps its own, since a tile's second line is worded in it.
    fn key() -> String {
        match sdk::words::language().as_str() {
            sdk::words::SOURCE => CONTEXTS_KEY.to_string(),
            language => format!("{CONTEXTS_KEY}:{language}"),
        }
    }

    fn load(now_ms: i64) -> Contexts {
        Contexts { known: host::kv_get(&Contexts::key()).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default(), now_ms }
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_vec(&self.known) {
            host::kv_set(&Contexts::key(), &json);
        }
    }

    /// The person's own playlists name themselves, at no cost.
    fn learn_playlists(&mut self, playlists: &[Playlist], now_ms: i64) {
        for p in playlists.iter().filter(|p| !p.uri.is_empty() && !p.name.is_empty()) {
            self.known.insert(p.uri.clone(), KnownContext { name: p.name.clone(), subtitle: Some(p.subtitle()), image: largest(&p.images), fetched_ms: now_ms, refused: false });
        }
    }

    fn is_due(&self, uri: &str) -> bool {
        match self.known.get(uri) {
            None => true,
            Some(k) if k.refused => self.now_ms - k.fetched_ms > REFUSED_FOR_MS,
            Some(k) => self.now_ms - k.fetched_ms > KNOWN_FOR_MS,
        }
    }

    /// Asks about the contexts not known: Spotify's API first, its public card when the API
    /// will not say, a few a refresh.
    fn fill(&mut self, client: &mut Client, listened: &[Listened], now_ms: i64) {
        self.known.retain(|uri, _| listened.iter().any(|l| &l.uri == uri));
        let mut lookups = 0;
        for l in listened.iter().filter(|l| l.album.is_none()) {
            if lookups >= LOOKUPS || client.paused {
                break;
            }
            if !self.is_due(&l.uri) {
                continue;
            }
            let found = if let Some(id) = l.uri.strip_prefix("spotify:playlist:") {
                lookups += 1;
                match client.get_optional::<Playlist>(&format!("/playlists/{}?fields=name,uri,images,owner(display_name),items(total),tracks(total)", sdk::url_encode(id))) {
                    Ok(Some(p)) => Some(KnownContext { name: p.name.clone(), subtitle: Some(p.subtitle()), image: largest(&p.images), fetched_ms: now_ms, refused: false }),
                    Ok(None) => None,
                    Err(e) => {
                        sdk::warn!("playlist {id}: {e}");
                        continue;
                    }
                }
            } else if let Some(id) = l.uri.strip_prefix("spotify:artist:") {
                lookups += 1;
                match client.get_optional::<Artist>(&format!("/artists/{}", sdk::url_encode(id))) {
                    Ok(Some(a)) => Some(KnownContext { name: a.name, subtitle: Some(t!("Artist")), image: largest(&a.images), fetched_ms: now_ms, refused: false }),
                    Ok(None) => None,
                    Err(e) => {
                        sdk::warn!("artist {id}: {e}");
                        continue;
                    }
                }
            } else if l.uri.ends_with(":collection") {
                lookups += 1;
                let count = client.get_json::<Count>("/me/tracks?limit=1").ok().and_then(|c| c.total);
                // Translators: Spotify's own name for the songs a person has liked, as the Spotify app shows it.
                Some(KnownContext { name: t!("Liked Songs"), subtitle: count.map(songs), image: None, fetched_ms: now_ms, refused: false })
            } else {
                continue;
            };
            // What the API would not give, the public card for the link usually will.
            let found = match found {
                Some(k) => k,
                None => {
                    lookups += 1;
                    match oembed(&l.uri) {
                        Ok(Some(card)) if !card.title.is_empty() => KnownContext { name: card.title, subtitle: Some(sdk::tr(kind_word(&l.uri))), image: card.thumbnail_url, fetched_ms: now_ms, refused: false },
                        Ok(_) => KnownContext { fetched_ms: now_ms, refused: true, ..Default::default() },
                        Err(e) => {
                            sdk::warn!("card for {}: {e}", l.uri);
                            continue;
                        }
                    }
                }
            };
            self.known.insert(l.uri.clone(), found);
        }
    }

    /// The tile for something listened to, once its name is known.
    fn item_for(&self, l: &Listened, weight: i32) -> Option<Item> {
        let (name, subtitle, image) = match (&l.album, self.known.get(&l.uri)) {
            (Some(album), _) => (album.name.clone(), Some(album.artist_names()).filter(|a| !a.is_empty()), largest(&album.images)),
            (None, Some(k)) if !k.refused => (k.name.clone(), k.subtitle.clone(), k.image.clone()),
            _ => return None,
        };
        if name.is_empty() {
            return None;
        }
        Some(Item {
            id: format!("recent:{}", l.uri),
            kind: ItemKind::Program,
            title: name.clone(),
            subtitle,
            last_used_ms: (l.last_played_ms > 0).then_some(l.last_played_ms),
            thumbnail: image.clone(),
            logo: image,
            row: Some("recent".into()),
            weight,
            action: open(&l.uri, &name),
            ..Default::default()
        })
    }
}

fn songs(n: u32) -> String {
    tn!(n, "{n} song", "{n} songs")
}

fn playlist_subtitle(owner: Option<&str>, count: Option<u32>) -> String {
    match (owner.filter(|o| !o.is_empty()), count) {
        // Translators: {owner} is the name of the person whose playlist it is.
        (Some(owner), Some(count)) => tn!(count, "{owner}, {n} song", "{owner}, {n} songs", owner = owner),
        (Some(owner), None) => owner.to_string(),
        (None, Some(count)) => songs(count),
        (None, None) => t!("Playlist"),
    }
}

// ---------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------

fn playlist_item(p: Playlist, weight: i32) -> Option<Item> {
    if p.uri.is_empty() || p.name.is_empty() {
        return None;
    }
    let image = largest(&p.images);
    Some(Item {
        id: format!("playlist:{}", p.id),
        kind: ItemKind::Program,
        title: p.name.clone(),
        subtitle: Some(p.subtitle()),
        thumbnail: image.clone(),
        logo: image,
        row: Some("playlists".into()),
        weight,
        action: open(&p.uri, &p.name),
        ..Default::default()
    })
}

fn album_item(s: SavedAlbum, weight: i32) -> Option<Item> {
    let a = s.album;
    if a.uri.is_empty() || a.name.is_empty() {
        return None;
    }
    let image = largest(&a.images);
    Some(Item {
        id: format!("album:{}", a.id),
        kind: ItemKind::Program,
        title: a.name.clone(),
        subtitle: Some(a.artist_names()).filter(|n| !n.is_empty()),
        added_ms: s.added_at.as_deref().and_then(parse_iso8601),
        thumbnail: image.clone(),
        logo: image,
        row: Some("albums".into()),
        weight,
        action: open(&a.uri, &a.name),
        ..Default::default()
    })
}

fn show_item(s: SavedShow, weight: i32) -> Option<Item> {
    let show = s.show;
    if show.uri.is_empty() || show.name.is_empty() {
        return None;
    }
    let image = largest(&show.images);
    let subtitle = show.publisher.clone().filter(|p| !p.is_empty()).or_else(|| show.total_episodes.map(|n| tn!(n, "{n} episode", "{n} episodes")));
    Some(Item {
        id: format!("show:{}", show.id),
        kind: ItemKind::Program,
        title: show.name.clone(),
        subtitle,
        thumbnail: image.clone(),
        logo: image,
        row: Some("podcasts".into()),
        weight,
        action: open(&show.uri, &show.name),
        ..Default::default()
    })
}

/// Opens a Spotify URI in whichever Spotify is on the TV, or starts the TV app.
fn open(uri: &str, title: &str) -> Action {
    Action { view: Some(uri.to_string()), fallback_launch: Some(APP_PACKAGE.into()), title: Some(title.to_string()), ..Default::default() }
}

/// What kind of thing a Spotify URI names, as a tile's second line.
fn kind_word(uri: &str) -> &'static str {
    match uri.split(':').nth(1).unwrap_or("") {
        "playlist" => mark!("Playlist"),
        "album" => mark!("Album"),
        "artist" => mark!("Artist"),
        "show" => mark!("Podcast"),
        "episode" => mark!("Episode"),
        "track" => mark!("Song"),
        _ => "Spotify",
    }
}

// ---------------------------------------------------------------------------
// Pasted links: the public card for each, no account needed
// ---------------------------------------------------------------------------

/// Spotify URIs from pasted share links or URIs, one or more a line, in the order given.
pub fn parse_links(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for piece in raw.split(|c| matches!(c, ' ' | '\n') || sdk::words::is_comma(c) || sdk::words::is_semicolon(c)).map(str::trim).filter(|s| !s.is_empty()) {
        let uri = if let Some(rest) = piece.strip_prefix("spotify:") {
            let mut parts = rest.split(':');
            match (parts.next(), parts.next()) {
                (Some(kind), Some(id)) if !id.is_empty() => Some(format!("spotify:{kind}:{}", id_token(id))),
                _ => None,
            }
        } else if let Some(i) = piece.find("open.spotify.com/") {
            let path = &piece[i + "open.spotify.com/".len()..];
            let mut segments = path.split('/').filter(|s| !s.is_empty());
            let mut kind = segments.next().unwrap_or("");
            if kind.starts_with("intl-") {
                kind = segments.next().unwrap_or("");
            }
            let id = id_token(segments.next().unwrap_or(""));
            (!id.is_empty() && !kind.is_empty()).then(|| format!("spotify:{kind}:{id}"))
        } else {
            None
        };
        if let Some(uri) = uri.filter(|u| matches!(u.split(':').nth(1), Some("playlist" | "album" | "artist" | "show" | "episode" | "track")))
            && !out.contains(&uri)
        {
            out.push(uri);
        }
    }
    out
}

fn id_token(s: &str) -> String {
    s.chars().take_while(|c| c.is_ascii_alphanumeric()).collect()
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct KnownPick {
    title: String,
    image: Option<String>,
    fetched_ms: i64,
    #[serde(default)]
    refused: bool,
}

/// The cards for the links the person pasted, kept between refreshes.
#[derive(Default)]
struct Picks {
    known: BTreeMap<String, KnownPick>,
}

impl Picks {
    fn load() -> Picks {
        Picks { known: host::kv_get(PICKS_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default() }
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_vec(&self.known) {
            host::kv_set(PICKS_KEY, &json);
        }
    }

    fn items_for(&mut self, links: &[String], now_ms: i64) -> Vec<Item> {
        self.known.retain(|uri, _| links.contains(uri));
        let mut lookups = 0;
        let count = links.len() as i32;
        let mut items = Vec::new();
        for (i, uri) in links.iter().enumerate() {
            let due = match self.known.get(uri) {
                None => true,
                Some(k) if k.refused => now_ms - k.fetched_ms > REFUSED_FOR_MS,
                Some(k) => now_ms - k.fetched_ms > KNOWN_FOR_MS,
            };
            if due && lookups < LOOKUPS {
                lookups += 1;
                match oembed(uri) {
                    Ok(Some(card)) if !card.title.is_empty() => {
                        self.known.insert(uri.clone(), KnownPick { title: card.title, image: card.thumbnail_url, fetched_ms: now_ms, refused: false });
                    }
                    Ok(_) => {
                        sdk::warn!("Spotify has nothing for {uri}; check the link in the plugin's settings");
                        self.known.insert(uri.clone(), KnownPick { fetched_ms: now_ms, refused: true, ..Default::default() });
                    }
                    Err(e) => sdk::warn!("card for {uri}: {e}"),
                }
            }
            let Some(k) = self.known.get(uri).filter(|k| !k.refused && !k.title.is_empty()) else { continue };
            items.push(Item {
                id: format!("pick:{uri}"),
                kind: ItemKind::Program,
                title: k.title.clone(),
                subtitle: Some(sdk::tr(kind_word(uri))),
                thumbnail: k.image.clone(),
                logo: k.image.clone(),
                row: Some("picks".into()),
                weight: count - i as i32,
                action: open(uri, &k.title),
                ..Default::default()
            });
        }
        items
    }
}

#[cfg(test)]
mod tests;
