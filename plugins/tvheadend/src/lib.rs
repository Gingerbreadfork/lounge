//! Tvheadend: channels become Live now with the guide behind them, finished recordings a row
//! of their own, and the guide answers search. Everything plays in the TV's player straight
//! from the server. The API is read with the user's password, answering the server's Digest or
//! Basic challenge; streams and pictures, which the TV fetches on its own, carry the persistent
//! token from the user's Tvheadend settings.
use lounge_plugin_sdk::{self as sdk, host, t, tn, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use md5::{Digest, Md5};
use serde::Deserialize;
use std::cell::RefCell;

pub struct Tvheadend;

const PAGE: usize = 1000;
const MAX_PAGES: usize = 8;

impl sdk::Plugin for Tvheadend {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.tvheadend".into(),
            name: "Tvheadend".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Live channels, the guide and your recordings from a Tvheadend server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Epg, Kind::Search],
            fetch_hosts: vec!["$server".into(), "*".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![RowSpec { id: "recordings".into(), title: t!("Recordings on Tvheadend"), style: RowStyle::Landscape }],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:9981")), default: None, ..Default::default() },
                SettingSpec { key: "username".into(), label: t!("Username"), kind: SettingKind::Text, required: false, help: Some(t!("Leave both empty if the server allows anonymous access.")), default: None, ..Default::default() },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: false, help: None, default: None, ..Default::default() },
                SettingSpec {
                    key: "token".into(),
                    label: t!("Persistent auth token"),
                    kind: SettingKind::Password,
                    required: false,
                    // Translators: Configuration, Users, Access entries and Persistent authentication are names in Tvheadend's own menus.
                    help: Some(t!("Lets the TV play streams without a password. In Tvheadend go to Configuration, Users, Access entries, open your user and turn on Persistent authentication; the token appears there.")),
                    default: None,
                    ..Default::default()
                },
                // Translators: a setting and its help. Configuration and Stream are menus in Tvheadend, and pass is a profile's name, kept as it is.
                SettingSpec { key: "profile".into(), label: t!("Stream profile"), kind: SettingKind::Text, required: false, help: Some(t!("A profile from Configuration, Stream. The default, pass, sends the channel as it is.")), default: Some("pass".into()), ..Default::default() },
                SettingSpec { key: "tag".into(), label: t!("Only channels tagged"), kind: SettingKind::Text, required: false, help: Some(t!("A channel tag name such as TV. Empty means every enabled channel.")), default: None, ..Default::default() },
                // Translators: a setting that takes a number, and its help, which says which recordings are kept.
                SettingSpec { key: "recordings".into(), label: t!("Recordings to show"), kind: SettingKind::Number, required: false, help: Some(t!("The newest ones.")), default: Some("40".into()), min: Some(1.0), max: Some(100.0), ..Default::default() },
            ],
            homepage: Some("https://tvheadend.org".into()),
            self_signed_servers: false,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let s = Server::from_settings()?;
        let tag_uuid = s.tag_uuid()?;
        let mut channels = s.channels(tag_uuid.as_deref())?;
        if channels.is_empty() {
            return Err(t!("Tvheadend has no enabled channels. Map some services to channels in Tvheadend first."));
        }
        if channels.len() > sdk::MAX_ITEMS {
            sdk::warn!("{} channels, of which the TV shows the first {}; choose a channel tag in the settings", channels.len(), sdk::MAX_ITEMS);
            channels.truncate(sdk::MAX_ITEMS);
        }
        let mut items: Vec<Item> = channels.iter().map(|c| s.channel_item(c)).collect();
        let max_recordings = host::setting("recordings").and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| n.is_finite()).map_or(40, |n| n.trunc().clamp(1.0, 100.0) as usize);
        match s.get_json::<Grid<Recording>>(&format!("/api/dvr/entry/grid_finished?limit={max_recordings}&sort=start&dir=desc")) {
            Ok(grid) => {
                let count = grid.entries.len();
                items.extend(grid.entries.iter().enumerate().map(|(i, r)| s.recording_item(r, (count - i) as i32)));
            }
            Err(e) => sdk::warn!("recordings unavailable: {e}"),
        }
        items.truncate(sdk::MAX_ITEMS);
        let recordings = items.len() - channels.len();

        let uuids: std::collections::HashSet<&str> = channels.iter().map(|c| c.uuid.as_str()).collect();
        let window_end = ctx.now_ms + i64::from(ctx.window_hours.max(1)) * 3_600_000;
        let mut schedule = sdk::ScheduleBudget::new(sdk::MAX_ITEMS - items.len());
        let from = s.made_from(max_recordings);
        // The tag narrows the guide on the server, so its pages reach further ahead.
        let tag = tag_uuid.as_deref().map(|t| format!("&channelTag={}", sdk::url_encode(t))).unwrap_or_default();
        'pages: for page in 0..MAX_PAGES {
            let grid: Grid<Event> = match s.get_json(&format!("/api/epg/events/grid?start={}&limit={PAGE}&sort=start&dir=ASC{tag}", page * PAGE)) {
                Ok(grid) => {
                    if page == 0 {
                        sdk::guide_shown_from(ctx, &from);
                    }
                    grid
                }
                Err(e) => {
                    sdk::warn!("guide unavailable: {e}");
                    if page == 0 {
                        if sdk::last_guide_still_showing_from(ctx, &from) {
                            return Err(sdk::GUIDE_KEPT.into());
                        }
                        sdk::no_guide_shown();
                    }
                    break;
                }
            };
            let got = grid.entries.len();
            for e in grid.entries {
                if e.start * 1000 >= window_end {
                    break 'pages;
                }
                if e.stop > e.start && e.stop * 1000 > ctx.now_ms && uuids.contains(e.channel_uuid.as_str()) {
                    schedule.push(s.event_item(&e, None));
                }
            }
            if got < PAGE {
                break;
            }
        }
        let schedule = schedule.finish();
        sdk::info!("{} channels, {} programmes, {recordings} recordings", channels.len(), schedule.len());
        items.extend(schedule);
        // The TV fetches streams and pictures itself, and only the token lets it in as this user.
        // A server that asked the plugin for no password asks the TV for none either.
        let no_token = (s.login.is_some() && s.url_auth.is_empty() && s.auth.borrow().is_some()).then(|| {
            // Translators: shown on the plugin's page. The persistent auth token is one of this plugin's settings; name it as its label does.
            t!("Without a persistent auth token, Tvheadend may refuse the streams and pictures the TV asks for. Add the token in the plugin's settings.")
        });
        sdk::note(no_token.as_deref());
        Ok(items)
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let s = Server::from_settings()?;
        // The server finds a tag by its name too, but knows only plain Latin letters in any case,
        // so search needs a lookup just for a name with others.
        let tag = if s.tag.as_ref().is_some_and(|t| !t.is_ascii()) { s.tag_uuid()? } else { s.tag.clone() };
        let tag = tag.map(|t| format!("&channelTag={}", sdk::url_encode(&t))).unwrap_or_default();
        let grid: Grid<Event> = s.get_json(&format!("/api/epg/events/grid?title={}&limit=200&sort=start&dir=ASC{tag}", sdk::url_encode(&literal(query))))?;
        let now = host::now_ms();
        Ok(first_airings(grid.entries, limit.clamp(1, 40) as usize).iter().map(|e| s.search_item(e, now)).collect())
    }
}

sdk::export_plugin!(Tvheadend);

struct Server {
    base: String,
    /// User name and password for the API.
    login: Option<(String, String)>,
    /// How the server last asked to be answered; later requests answer it straight away.
    auth: RefCell<Option<Auth>>,
    url_auth: String,
    profile: String,
    tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Auth {
    Basic,
    Digest(Challenge),
}

/// A Digest challenge (RFC 7616) the plugin can answer: MD5 or MD5-sess, with or without
/// `qop=auth`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Challenge {
    pub realm: String,
    pub nonce: String,
    pub opaque: Option<String>,
    pub qop_auth: bool,
    pub sess: bool,
    /// Requests answered with this nonce so far.
    pub count: u32,
}

/// What a `WWW-Authenticate` header asks for: Digest when it is offered with an algorithm the
/// plugin speaks, else Basic, else nothing. An unsupported Digest algorithm is returned as the
/// error.
fn read_challenge(header: &str) -> Result<Option<Auth>, String> {
    let mut basic = false;
    let mut unsupported = None;
    for (scheme, params) in challenges(header) {
        if scheme.eq_ignore_ascii_case("basic") {
            basic = true;
        } else if scheme.eq_ignore_ascii_case("digest") {
            let get = |k: &str| params.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone());
            let algorithm = get("algorithm").unwrap_or_else(|| "MD5".into());
            let sess = algorithm.eq_ignore_ascii_case("MD5-sess");
            if !sess && !algorithm.eq_ignore_ascii_case("MD5") {
                unsupported = Some(algorithm);
                continue;
            }
            let qop = get("qop");
            if qop.as_deref().is_some_and(|q| !q.split(',').any(|o| o.trim().eq_ignore_ascii_case("auth"))) {
                unsupported = Some(format!("qop={}", qop.unwrap_or_default()));
                continue;
            }
            let Some(nonce) = get("nonce") else { continue };
            let challenge = Challenge { realm: get("realm").unwrap_or_default(), nonce, opaque: get("opaque"), qop_auth: qop.is_some(), sess, count: 0 };
            return Ok(Some(Auth::Digest(challenge)));
        }
    }
    match (basic, unsupported) {
        (true, _) => Ok(Some(Auth::Basic)),
        // Translators: {algorithm} is a technical name as the server sent it, such as SHA-256.
        (false, Some(what)) => Err(t!("Tvheadend asks for Digest sign-in with {algorithm}, which the plugin cannot answer. In Tvheadend's general settings, set the digest hash type to MD5.", algorithm = what)),
        (false, None) => Ok(None),
    }
}

/// The challenges in a `WWW-Authenticate` value: each scheme with its parameters. A token not
/// followed by `=` starts the next challenge.
fn challenges(header: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let b = header.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b',' {
            i += 1;
        }
        let token = header[start..i].to_string();
        let mut j = i;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if token.is_empty() {
            i += 1;
            continue;
        }
        if j >= b.len() || b[j] != b'=' {
            out.push((token, Vec::new()));
            continue;
        }
        j += 1;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        let mut value = String::new();
        if j < b.len() && b[j] == b'"' {
            j += 1;
            let mut escaped = false;
            for c in header[j..].chars() {
                j += c.len_utf8();
                match (c, escaped) {
                    (_, true) => {
                        value.push(c);
                        escaped = false;
                    }
                    ('\\', false) => escaped = true,
                    ('"', false) => break,
                    _ => value.push(c),
                }
            }
        } else {
            let end = header[j..].find(',').map_or(header.len(), |e| j + e);
            value = header[j..end].trim().to_string();
            j = end;
        }
        i = j;
        match out.last_mut() {
            Some((_, params)) => params.push((token, value)),
            None => out.push((String::new(), vec![(token, value)])),
        }
    }
    out
}

fn md5_hex(s: &str) -> String {
    Md5::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Challenge {
    /// The `Authorization` value answering this challenge for one request.
    pub fn answer(&self, username: &str, password: &str, method: &str, uri: &str, cnonce: &str) -> String {
        let nc = format!("{:08x}", self.count.max(1));
        let mut ha1 = md5_hex(&format!("{username}:{}:{password}", self.realm));
        if self.sess {
            ha1 = md5_hex(&format!("{ha1}:{}:{cnonce}", self.nonce));
        }
        let ha2 = md5_hex(&format!("{method}:{uri}"));
        let response = if self.qop_auth { md5_hex(&format!("{ha1}:{}:{nc}:{cnonce}:auth:{ha2}", self.nonce)) } else { md5_hex(&format!("{ha1}:{}:{ha2}", self.nonce)) };
        let mut out = format!(
            "Digest username={}, realm={}, nonce={}, uri={}, algorithm={}, response=\"{response}\"",
            quoted(username),
            quoted(&self.realm),
            quoted(&self.nonce),
            quoted(uri),
            if self.sess { "MD5-sess" } else { "MD5" }
        );
        if self.qop_auth {
            out.push_str(&format!(", qop=auth, nc={nc}, cnonce={}", quoted(cnonce)));
        }
        if let Some(opaque) = &self.opaque {
            out.push_str(&format!(", opaque={}", quoted(opaque)));
        }
        out
    }
}

/// The path and query of `url`, which Digest signs.
fn request_target(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.find('/').map_or("/", |i| &rest[i..])
}

#[derive(Deserialize, Default)]
struct Grid<T> {
    #[serde(default)]
    entries: Vec<T>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Channel {
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "channel_number")]
    pub number: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub icon_public_url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A channel number as Tvheadend sends it: an integer, or a string such as "7.1" for a subchannel.
/// Zero and anything else count as no number, so one odd channel cannot fail the whole list.
fn channel_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Number {
        Int(i64),
        Float(f64),
        Text(String),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Option::<Number>::deserialize(d)? {
        Some(Number::Int(n)) if n > 0 => Some(n.to_string()),
        Some(Number::Float(n)) if n > 0.0 => Some(n.to_string()),
        Some(Number::Text(t)) if !matches!(t.trim(), "" | "0") => Some(t.trim().to_string()),
        _ => None,
    })
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Event {
    #[serde(rename = "eventId", default)]
    pub event_id: i64,
    #[serde(rename = "channelUuid", default)]
    pub channel_uuid: String,
    #[serde(rename = "channelName")]
    pub channel_name: Option<String>,
    #[serde(rename = "channelNumber")]
    pub channel_number: Option<String>,
    #[serde(default)]
    pub start: i64,
    #[serde(default)]
    pub stop: i64,
    #[serde(default)]
    pub title: String,
    pub subtitle: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    #[serde(rename = "seasonNumber")]
    pub season_number: Option<i64>,
    #[serde(rename = "episodeNumber")]
    pub episode_number: Option<i64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Recording {
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub disp_title: String,
    pub disp_subtitle: Option<String>,
    pub disp_description: Option<String>,
    #[serde(default)]
    pub start: i64,
    #[serde(default)]
    pub stop: i64,
    pub channelname: Option<String>,
    pub channel_icon: Option<String>,
    pub image: Option<String>,
    pub url: Option<String>,
}

impl Server {
    fn from_settings() -> Result<Server, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let base = host::server_setting("server", &t!("server address"))?;
        let username = host::setting("username").map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
        let password = host::secret("password").unwrap_or_default();
        let token = host::secret("token").map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let url_auth = token.map(|token| format!("auth={token}")).unwrap_or_default();
        let profile = host::setting("profile").map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).unwrap_or_else(|| "pass".into());
        let tag = host::setting("tag").map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        Ok(Server { base, login: username.map(|u| (u, password)), auth: RefCell::new(None), url_auth, profile, tag })
    }

    /// Every setting a refresh is made from, as one string, to tell whether any has changed.
    fn made_from(&self, max_recordings: usize) -> String {
        let (user, password) = self.login.clone().unwrap_or_default();
        [&self.base, &user, &password, &self.url_auth, &self.profile, self.tag.as_deref().unwrap_or_default(), &max_recordings.to_string()].join("\n")
    }

    fn request(&self, url: &str) -> HttpRequest {
        let req = HttpRequest::get(url).header("Accept", "application/json");
        let mut auth = self.auth.borrow_mut();
        let (Some((user, password)), Some(auth)) = (&self.login, auth.as_mut()) else { return req };
        let value = match auth {
            Auth::Basic => format!("Basic {}", base64(format!("{user}:{password}").as_bytes())),
            Auth::Digest(c) => {
                c.count += 1;
                let cnonce = &md5_hex(&format!("{}:{}:{}", host::now_ms(), c.count, c.nonce))[..16];
                c.answer(user, password, "GET", request_target(url), cnonce)
            }
        };
        req.header("Authorization", &value)
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let url = format!("{}{}", self.base, path);
        let mut r = sdk::fetch_from("Tvheadend", &self.base, &self.request(&url))?;
        if r.status == 401 && self.login.is_some() {
            let asked = read_challenge(r.headers.get("www-authenticate").map(String::as_str).unwrap_or(""))?;
            if asked.is_some() {
                *self.auth.borrow_mut() = asked;
                r = sdk::fetch_from("Tvheadend", &self.base, &self.request(&url))?;
            }
        }
        let path = path.split('?').next().unwrap_or(path);
        match r.status {
            401 => return Err(self.rejected()),
            403 => return Err(t!("Tvheadend refused this user. Check that its access entry allows the web interface.")),
            s if !(200..300).contains(&s) => {
                sdk::warn!("HTTP {s} for {path}");
                return Err(sdk::answered_error("Tvheadend", &self.base, s));
            }
            _ => {}
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable("Tvheadend", &self.base)
        })
    }

    fn rejected(&self) -> String {
        let tried = match (&self.login, &*self.auth.borrow()) {
            (None, _) => return t!("Tvheadend wants a username and password. Enter them in the plugin's settings."),
            (Some(_), None) => return t!("Tvheadend refused the request without saying how to sign in. In Tvheadend's general settings, check the authentication type."),
            (Some(_), Some(Auth::Digest(_))) => "Digest",
            (Some(_), Some(Auth::Basic)) => "Basic",
        };
        sdk::warn!("sign-in with HTTP {tried} was refused");
        t!("Tvheadend rejected the username or password. Check them in the plugin's settings.")
    }

    /// The id of the channel tag the settings name, matched in any case; the server's own
    /// filters take an id or the exact name.
    fn tag_uuid(&self) -> Result<Option<String>, String> {
        let Some(name) = &self.tag else { return Ok(None) };
        let tags: Grid<Tag> = self.get_json("/api/channeltag/grid?limit=500")?;
        match tags.entries.into_iter().find(|t| t.name.to_lowercase() == name.to_lowercase()) {
            Some(t) => Ok(Some(t.uuid)),
            None => Err(t!("Tvheadend has no channel tag called \"{name}\". Check the tag's name in the plugin's settings.", name = name)),
        }
    }

    fn channels(&self, tag_uuid: Option<&str>) -> Result<Vec<Channel>, String> {
        let grid: Grid<Channel> = self.get_json("/api/channel/grid?limit=2000&sort=number&dir=asc")?;
        Ok(grid.entries.into_iter().filter(|c| c.enabled != Some(false) && !c.name.is_empty()).filter(|c| tag_uuid.is_none_or(|t| c.tags.iter().any(|x| x == t))).collect())
    }

    /// An address the TV can fetch on its own, with the token on the end.
    fn public_url(&self, path: &str) -> String {
        let path = path.trim_start_matches('/');
        let joiner = if path.contains('?') { '&' } else { '?' };
        if self.url_auth.is_empty() { format!("{}/{path}", self.base) } else { format!("{}/{path}{joiner}{}", self.base, self.url_auth) }
    }

    fn picture(&self, p: &Option<String>) -> Option<String> {
        p.as_deref().filter(|p| !p.is_empty()).map(|p| if p.starts_with("http") { p.to_string() } else { self.public_url(p) })
    }

    fn channel_item(&self, c: &Channel) -> Item {
        Item {
            id: format!("ch:{}", c.uuid),
            kind: ItemKind::Channel,
            title: c.name.clone(),
            channel_id: Some(c.uuid.clone()),
            channel_name: Some(c.name.clone()),
            channel_number: c.number.clone(),
            logo: self.picture(&c.icon_public_url),
            action: Action::play(self.public_url(&format!("stream/channel/{}?profile={}", c.uuid, sdk::url_encode(&self.profile))), c.name.clone()),
            ..Default::default()
        }
    }

    fn event_item(&self, e: &Event, kind: Option<ItemKind>) -> Item {
        let is_search = kind.is_some();
        Item {
            id: format!("prog:{}:{}", e.channel_uuid, e.start),
            kind: kind.unwrap_or(ItemKind::Schedule),
            title: e.title.clone(),
            subtitle: e.subtitle.clone().or_else(|| e.summary.clone()).or_else(|| e.description.as_deref().map(first_sentence)).or_else(|| if is_search { e.channel_name.clone() } else { None }),
            season: e.season_number.map(|n| n.to_string()),
            episode: e.episode_number.map(|n| n.to_string()),
            duration_ms: Some((e.stop - e.start) * 1000),
            channel_id: Some(e.channel_uuid.clone()),
            channel_name: e.channel_name.clone(),
            channel_number: e.channel_number.clone(),
            start_ms: Some(e.start * 1000),
            end_ms: Some(e.stop * 1000),
            thumbnail: self.picture(&e.image),
            action: if is_search { Action::play(self.public_url(&format!("stream/channel/{}?profile={}", e.channel_uuid, sdk::url_encode(&self.profile))), e.title.clone()) } else { Action::default() },
            ..Default::default()
        }
    }

    /// A search result. Choosing it tunes the channel to whatever is on now, so it says which
    /// channel and when the programme airs. For one still to come it also says that, and the
    /// player is given the channel's name, not the programme's.
    fn search_item(&self, e: &Event, now_ms: i64) -> Item {
        let mut item = self.event_item(e, Some(ItemKind::Program));
        let when = airs(e.start * 1000, now_ms);
        let channel = e.channel_name.as_deref().filter(|c| !c.is_empty());
        let later = e.start * 1000 > now_ms;
        item.subtitle = Some(match (channel, later) {
            // Translators: {when} is a phrase such as "On now" or "Starts in 20 minutes", and {channel} is a channel's name.
            (Some(c), false) => t!("{when}, {channel}", when = when, channel = c),
            // Translators: a search result for a programme still to come. {when} is a phrase such as "Starts in 20 minutes", and {channel} is a channel's name. The last sentence says what a press on the result does: it plays that channel at once, with whatever is on it now.
            (Some(c), true) => t!("{when}, {channel}. Opens the channel now.", when = when, channel = c),
            (None, false) => when,
            // Translators: a search result for a programme still to come. {when} is a phrase such as "Starts in 20 minutes". The last sentence says what a press on the result does: it plays the channel at once, with whatever is on it now.
            (None, true) => t!("{when}. Opens the channel now.", when = when),
        });
        if let Some(channel) = channel.filter(|_| later) {
            item.action.title = Some(channel.to_string());
        }
        item
    }

    fn recording_item(&self, r: &Recording, weight: i32) -> Item {
        let path = r.url.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| format!("dvrfile/{}", r.uuid));
        Item {
            id: format!("rec:{}", r.uuid),
            kind: ItemKind::Program,
            title: r.disp_title.clone(),
            subtitle: r.disp_subtitle.clone().filter(|s| !s.is_empty()).or_else(|| r.channelname.clone()),
            duration_ms: Some((r.stop - r.start) * 1000),
            added_ms: Some(r.stop * 1000),
            channel_name: r.channelname.clone(),
            logo: self.picture(&r.channel_icon),
            thumbnail: self.picture(&r.image),
            row: Some("recordings".into()),
            weight,
            action: Action::play(self.public_url(&path), r.disp_title.clone()),
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Default)]
struct Tag {
    #[serde(default)]
    uuid: String,
    #[serde(default)]
    name: String,
}

/// The earliest airing of each programme on each channel, from events sorted by start.
fn first_airings(events: Vec<Event>, limit: usize) -> Vec<Event> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Event> = events.into_iter().filter(|e| seen.insert((e.title.to_lowercase(), e.channel_uuid.clone()))).collect();
    out.truncate(limit);
    out
}

/// "On now", "Starts in 20 minutes", "Starts in 3 hours", "Starts in 2 days".
fn airs(start_ms: i64, now_ms: i64) -> String {
    let minutes = (start_ms - now_ms + 59_999) / 60_000;
    match minutes {
        // Translators: said of a programme that is being broadcast at this moment.
        ..=0 => t!("On now"),
        1..=59 => tn!(minutes, "Starts in {n} minute", "Starts in {n} minutes"),
        60..=1_439 => tn!(minutes / 60, "Starts in {n} hour", "Starts in {n} hours"),
        _ => tn!(minutes / 1_440, "Starts in {n} day", "Starts in {n} days"),
    }
}

/// The first sentence of `s` when it ends within 120 characters, or all of `s` when it fits in
/// 120. Longer text is cut at the last whitespace within them and ends with an ellipsis, so the
/// result is at most 120 characters.
fn first_sentence(s: &str) -> String {
    const LIMIT: usize = 120;
    let s = s.trim();
    let end = s.char_indices().nth(LIMIT).map_or(s.len(), |(i, _)| i);
    let sentence = sdk::words::first_sentence(s);
    if sentence.len() < s.len() && sentence.len() <= end {
        return sentence.to_string();
    }
    if end == s.len() {
        return s.to_string();
    }
    let within = &s[..end];
    let cut = sdk::words::last_word_end(within).or_else(|| within.char_indices().next_back().map(|(i, _)| i)).unwrap_or(0);
    format!("{}…", sdk::words::trim_cut(within[..cut].trim_end(), &[]))
}

/// `s` escaped so that Tvheadend, which reads a title search as a regular expression, matches
/// it as written. The characters are those Tvheadend's own web interface escapes.
fn literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if r"-/\^$*+?.()|[]{}".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn base64(bytes: &[u8]) -> String {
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

#[cfg(test)]
mod tests;
