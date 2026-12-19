//! IPTV plugin: an M3U playlist becomes channels in Live now and the guide; an optional XMLTV
//! feed (plain or gzipped) fills in what is on. Streams open in whatever video player the TV
//! has (`play` action). An Xtream provider's `get.php` address is read through the provider's
//! API instead, one group at a time, so a list too large to download whole still works.

use lounge_plugin_sdk::{self as sdk, epoch_ms, host, t, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, SettingKind, SettingSpec};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::io::Read;

pub struct Iptv;

/// Most bytes a gzipped guide may unpack to; reading stops there.
const MAX_GUIDE_BYTES: usize = 48 * 1024 * 1024;
/// How long reading the guide may take before what has been read so far is used.
const GUIDE_MS: i64 = 20_000;
/// How long the playlist may take to arrive. A refresh's fetches share one deadline, so this
/// leaves the guide a fair share even after a slow playlist has been read.
const PLAYLIST_FETCH_MS: u32 = 30_000;
/// How long the guide may take to arrive; the TV cuts it to what is left before the deadline.
const GUIDE_FETCH_MS: u32 = 60_000;
/// Longest text read from one guide field, in bytes.
const MAX_FIELD_BYTES: usize = 1024;
/// Longest description shown under a programme, in characters.
const DESCRIPTION_CHARS: usize = 140;
/// Most groups read from an Xtream provider in one refresh, one fetch each, which leaves the
/// refresh's other fetches for the list of groups and the guide.
const XTREAM_GROUPS: usize = 40;

impl sdk::Plugin for Iptv {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.iptv".into(),
            name: t!("IPTV playlist"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Channels from an M3U playlist, with programme information from an XMLTV guide."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Epg],
            fetch_hosts: vec!["$playlist_url".into(), "$epg_url".into(), "*".into()],
            refresh_minutes: 60,
            refresh_seconds: 0,
            rows: Vec::new(),
            settings: vec![
                SettingSpec { key: "playlist_url".into(), label: t!("Playlist address (M3U)"), kind: SettingKind::SecretUrl, required: true, help: Some(t!("The .m3u or .m3u8 playlist your provider gave you. With an Xtream address, the one with get.php, and groups chosen below, the channels are read through the provider's API, one group at a time.")), default: None, ..Default::default() },
                SettingSpec { key: "epg_url".into(), label: t!("Guide address (XMLTV)"), kind: SettingKind::SecretUrl, required: false, help: Some(t!("Leave it empty to use the guide the playlist names, or an Xtream provider's own. Plain or .gz XMLTV both work.")), default: None, ..Default::default() },
                SettingSpec { key: "group".into(), label: t!("Only these groups"), kind: SettingKind::Text, required: false, help: Some(t!("Shows only the channels in these groups, separated by commas, for very large playlists. A name that matches no group whole picks every group whose name holds it. A group whose name has a comma must be alone here.")), default: None, ..Default::default() },
                SettingSpec { key: "channels".into(), label: t!("Only these channels"), kind: SettingKind::List, required: false, help: Some(t!("One per line. A channel stays when its name holds one of these, whatever the case, spaces and signs, so \"bein sports 1\" keeps \"VIP: BEIN SPORTS 1 HD\".")), default: None, ..Default::default() },
            ],
            homepage: None,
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
        // Provider links often carry the account's user name and password, so both are secrets.
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let playlist_url = host::secret("playlist_url").filter(|v| !v.trim().is_empty()).ok_or_else(|| sdk::not_set(&t!("playlist address")))?;
        let keep = Keep::new(host::setting("group").as_deref(), host::setting("channels").as_deref());
        // An Xtream provider is read group by group through its API, and only with groups named:
        // a whole provider's list can be too large to read, and the playlist still serves then.
        let account = xtream_account(&playlist_url);
        let (channels, total, named_guide) = match account.as_ref().filter(|_| keep.group.is_some()) {
            Some(account) => {
                let (channels, total) = xtream_channels(account, &keep, sdk::MAX_ITEMS)?;
                (channels, total, None)
            }
            None => {
                let text = playlist(&playlist_url).map_err(|e| match account {
                    // Translators: added after the error of a playlist that did not arrive. {setting} is the name of the groups setting.
                    Some(_) => format!("{e} {}", t!("Name groups in \"{setting}\" to read the channels through the provider's API instead.", setting = t!("Only these groups"))),
                    None => e,
                })?;
                let (channels, total) = parse_m3u_kept(&text, &keep, sdk::MAX_ITEMS);
                (channels, total, guide_in_header(&text))
            }
        };
        if channels.is_empty() {
            return Err(match (keep.group.as_deref(), keep.names.is_empty()) {
                (Some(g), true) => t!("The playlist has no channels in the group \"{group}\". Check the group's name in the plugin's settings.", group = g),
                (_, false) => t!("The playlist has no channels with the names in the plugin's settings. Check the names, then try again."),
                (None, true) => t!("The playlist has no channels. Check the playlist address in the plugin's settings."),
            });
        }
        if total > channels.len() {
            sdk::warn!("the playlist has {total} channels and the TV shows the first {}; choose groups or channel names in the settings to see others", channels.len());
        }
        sdk::info!("{} channels in playlist", channels.len());

        let mut items: Vec<Item> = channels.iter().map(Channel::to_item).collect();
        let budget = sdk::MAX_ITEMS - items.len();
        let epg_url = host::secret("epg_url").filter(|v| !v.trim().is_empty()).or(named_guide).or_else(|| xtream_guide(&playlist_url));
        match epg_url {
            Some(_) if budget == 0 => sdk::warn!("the channels fill all {} places the TV keeps, so the guide is left out", sdk::MAX_ITEMS),
            Some(epg_url) => match guide(&epg_url, &channels, ctx, budget) {
                Ok(schedule) => {
                    sdk::guide_shown(ctx);
                    items.extend(schedule);
                }
                Err(e) if sdk::last_guide_still_showing(ctx) => {
                    sdk::warn!("guide unavailable: {e}");
                    return Err(sdk::GUIDE_KEPT.into());
                }
                Err(e) => sdk::warn!("guide unavailable, showing the channels without it: {e}"),
            },
            None => {}
        }
        Ok(items)
    }
}

sdk::export_plugin!(Iptv);

/// Downloads the playlist as text. A failure names the playlist's server and what to check, and
/// its cause goes to the log.
fn playlist(url: &str) -> Result<String, String> {
    fetch_text(url).map_err(|e| if e == host::TOO_LARGE { too_large_playlist() } else { e })
}

/// Downloads `url` as text for the playlist or the Xtream API. [`host::TOO_LARGE`] and
/// [`host::BUDGET_SPENT`] come back unchanged, for the caller to say in its own words; any other
/// failure names the server and what to check.
fn fetch_text(url: &str) -> Result<String, String> {
    let r = host::fetch(&HttpRequest { timeout_ms: PLAYLIST_FETCH_MS, ..HttpRequest::get(url) }).map_err(|e| {
        sdk::warn!("{e}");
        if e == host::TOO_LARGE || e == host::BUDGET_SPENT { e } else { playlist_error(url, None) }
    })?;
    if !r.ok() {
        return Err(playlist_error(url, Some(r.status)));
    }
    Ok(if r.body_base64.is_some() { String::from_utf8_lossy(&sdk::body_bytes(r)).into_owned() } else { r.body })
}

fn too_large_playlist() -> String {
    t!("The playlist is larger than the 8 MB a plugin may read. Ask your provider for a smaller one, such as live channels only.")
}

/// The error for a playlist that did not arrive, with the server's HTTP `status` if it answered.
/// Only the host and port are named, since the rest of the address holds the account.
fn playlist_error(url: &str, status: Option<u16>) -> String {
    let at = sdk::address(url);
    let host = at.split(['/', '?']).next().unwrap_or_default();
    match status {
        Some(status) => t!("The playlist server at {host} answered with error {status}. Check the playlist address, then try again.", host = host, status = status),
        None => t!("The playlist server didn't answer at {host}. Check the playlist address, then try again.", host = host),
    }
}

/// Fetches the guide and reads it as it unpacks, keeping only what fits in `budget` items.
fn guide(url: &str, channels: &[Channel], ctx: &RefreshContext, budget: usize) -> Result<Vec<Item>, String> {
    let response = host::fetch(&HttpRequest { timeout_ms: GUIDE_FETCH_MS, ..HttpRequest::get(url) })?;
    if !response.ok() {
        return Err(format!("the guide answered with error {}", response.status));
    }
    let bytes = sdk::body_bytes(response);
    let window = (ctx.now_ms, ctx.now_ms + i64::from(ctx.window_hours.max(1)) * 3_600_000);
    let mut guide = Guide::new(channels, window, budget);
    guide.deadline_ms = host::now_ms() + GUIDE_MS;
    let outcome = read_guide(&bytes, &mut guide, MAX_GUIDE_BYTES);
    drop(bytes);
    if let Err(e) = outcome {
        if guide.stored == 0 {
            return Err(e);
        }
        sdk::warn!("the guide stopped early ({e}); keeping what came before");
    }
    if guide.seen > 0 && guide.matched == 0 {
        sdk::warn!("no guide channel ids match the playlist's tvg-id values or names");
    }
    let (seen, aliases) = (guide.seen, guide.aliases.len());
    let schedule = guide.into_items();
    sdk::info!("{} of {seen} guide programmes fit, for {} channels ({aliases} guide channels matched by name)", schedule.len(), channels.len());
    Ok(schedule)
}

/// Reads a plain or gzipped XMLTV document into `guide`, unpacking at most `cap` bytes.
pub fn read_guide(bytes: &[u8], guide: &mut Guide, cap: usize) -> Result<(), String> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return parse_xmltv(bytes, guide);
    }
    let mut input = Capped { inner: flate2::read::MultiGzDecoder::new(bytes), left: cap, over: false };
    parse_xmltv(&mut input, guide).map_err(|e| if input.over { format!("it unpacks to more than {} MB", cap >> 20) } else { e })
}

/// Passes on at most `left` bytes and then fails, so a guide that unpacks without end stops.
struct Capped<R> {
    inner: R,
    left: usize,
    over: bool,
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            if self.inner.read(&mut [0u8])? == 0 {
                return Ok(0);
            }
            self.over = true;
            return Err(std::io::Error::other("the guide is too large"));
        }
        let n = buf.len().min(self.left);
        let got = self.inner.read(&mut buf[..n])?;
        self.left -= got;
        Ok(got)
    }
}

/// One playlist entry. `id` is unique in the playlist and stays the same between refreshes:
/// the tvg-id, else the name as a slug, else a hash of the stream address, with "~2", "~3" and
/// so on added when one repeats.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub id: String,
    /// The tvg-id as written, which guide programmes refer to; repeats share it.
    pub tvg_id: Option<String>,
    pub name: String,
    /// The name the guide knows the channel by, when the playlist gives one besides its title.
    pub tvg_name: Option<String>,
    pub number: Option<String>,
    pub logo: Option<String>,
    pub group: Option<String>,
    pub url: String,
    /// Headers the playlist asks a player to send for the stream.
    pub headers: BTreeMap<String, String>,
    /// Marked as radio in the playlist, so sound alone.
    pub radio: bool,
}

impl Channel {
    fn to_item(&self) -> Item {
        let mut action = Action::play(&self.url, &self.name);
        action.headers = self.headers.clone();
        if self.radio {
            action = action.audio();
        }
        Item {
            id: format!("ch:{}", self.id),
            kind: ItemKind::Channel,
            title: self.name.clone(),
            subtitle: self.group.clone(),
            logo: self.logo.clone(),
            channel_id: Some(self.id.clone()),
            channel_name: Some(self.name.clone()),
            channel_number: self.number.clone(),
            action,
            ..Default::default()
        }
    }

    fn guide_id(&self) -> &str {
        self.tvg_id.as_deref().unwrap_or(&self.id)
    }
}

/// The guide a playlist names in its header, as `url-tvg` or `x-tvg-url`; the first of a list.
fn guide_in_header(text: &str) -> Option<String> {
    let header = text.lines().map(|l| l.trim_start_matches('\u{feff}').trim()).find(|l| !l.is_empty())?.strip_prefix("#EXTM3U")?;
    let attrs = parse_attrs(header);
    let urls = attrs.get("url-tvg").or_else(|| attrs.get("x-tvg-url"))?;
    urls.split(',').map(str::trim).find(|u| u.starts_with("http://") || u.starts_with("https://")).map(str::to_string)
}

/// An Xtream provider's guide, beside its playlist with the same account.
fn xtream_guide(playlist_url: &str) -> Option<String> {
    let account = xtream_account(playlist_url)?;
    Some(format!("{}/xmltv.php?{}", account.base, account.sign_in()))
}

/// An Xtream Codes account, read from the `get.php` playlist address its provider gives. The
/// user name and password stay as the address writes them, so an encoded one goes back the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Xtream {
    /// The server, such as `http://iptv.example.com:8080`, with no path or slash after it.
    pub base: String,
    pub username: String,
    pub password: String,
    /// The stream format the address asks for: `ts`, or `m3u8` for `output=m3u8` or `hls`.
    pub extension: &'static str,
}

impl Xtream {
    fn sign_in(&self) -> String {
        format!("username={}&password={}", self.username, self.password)
    }

    /// The address of one of the provider's API calls, with the account and `extra` query text.
    fn api(&self, action: &str, extra: &str) -> String {
        format!("{}/player_api.php?{}&action={action}{extra}", self.base, self.sign_in())
    }

    /// The address a player opens for live stream `id`.
    fn stream(&self, id: &str) -> String {
        format!("{}/live/{}/{}/{id}.{}", self.base, self.username, self.password, self.extension)
    }
}

/// The account in an Xtream `get.php` address, or `None` for any other playlist address.
pub fn xtream_account(playlist_url: &str) -> Option<Xtream> {
    let (base, query) = playlist_url.trim().split_once("/get.php?")?;
    let param = |name: &str| query.split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=')).filter(|v| !v.is_empty());
    let extension = match param("output").map(str::to_ascii_lowercase).as_deref() {
        Some("m3u8" | "hls") => "m3u8",
        _ => "ts",
    };
    Some(Xtream { base: base.trim_end_matches('/').to_string(), username: param("username")?.to_string(), password: param("password")?.to_string(), extension })
}

/// The channels an Xtream provider has in the groups `keep` names, read through its API one group
/// at a time. A group that does not answer is left out and the others still show. Also returns
/// how many channels `keep` lets through before `limit`.
fn xtream_channels(account: &Xtream, keep: &Keep, limit: usize) -> Result<(Vec<Channel>, usize), String> {
    let groups: Vec<XtreamGroup> = fetch_list(&account.api("get_live_categories", "")).map_err(|e| if e == host::TOO_LARGE { too_large_playlist() } else { e })?;
    let chosen = keep.pick_groups(groups.iter().filter_map(|g| g.name()));
    let wanted: Vec<&XtreamGroup> = groups.iter().filter(|g| g.name().is_some_and(|n| chosen.contains(&n.to_lowercase()))).collect();
    if wanted.len() > XTREAM_GROUPS {
        sdk::warn!("{} groups match the settings and the TV reads the first {XTREAM_GROUPS}", wanted.len());
    }
    let mut ids = Ids::default();
    let mut out = Vec::new();
    let mut total = 0;
    let mut failed = None;
    for group in wanted.into_iter().take(XTREAM_GROUPS) {
        let (Some(id), Some(name)) = (text(&group.category_id), group.name()) else { continue };
        let streams: Vec<XtreamStream> = match fetch_list(&account.api("get_live_streams", &format!("&category_id={id}"))) {
            Ok(streams) => streams,
            Err(e) if e == host::BUDGET_SPENT => {
                sdk::warn!("the refresh ran out of fetches before the group {name}; the groups after it wait for the next refresh");
                failed.get_or_insert(e);
                break;
            }
            Err(e) if e == host::TOO_LARGE => {
                sdk::warn!("the group {name} is over 8 MB");
                failed = Some(t!("The group \"{group}\" is too large to read. Choose smaller groups in the plugin's settings.", group = name));
                continue;
            }
            Err(e) => {
                sdk::warn!("the group {name} did not answer: {e}");
                failed = Some(e);
                continue;
            }
        };
        for stream in &streams {
            let Some(channel) = xtream_channel(account, stream, Some(name.to_string()), &mut ids) else { continue };
            if !keep.keeps_name(&channel.name) {
                continue;
            }
            total += 1;
            if out.len() < limit {
                out.push(channel);
            }
        }
    }
    match failed {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok((out, total)),
    }
}

/// One group of a `get_live_categories` answer. Providers write ids as strings or numbers.
#[derive(serde::Deserialize)]
struct XtreamGroup {
    #[serde(default)]
    category_id: Value,
    #[serde(default)]
    category_name: Value,
}

impl XtreamGroup {
    fn name(&self) -> Option<&str> {
        self.category_name.as_str().map(str::trim).filter(|n| !n.is_empty())
    }
}

/// One entry of a `get_live_streams` answer, keeping only the fields a channel needs, so a long
/// answer costs little memory.
#[derive(serde::Deserialize)]
struct XtreamStream {
    #[serde(default)]
    stream_id: Value,
    #[serde(default)]
    name: Value,
    #[serde(default)]
    num: Value,
    #[serde(default)]
    epg_channel_id: Value,
    #[serde(default)]
    stream_icon: Value,
    #[serde(default)]
    stream_type: Value,
}

/// One entry of a `get_live_streams` answer as a channel, or `None` for one with no stream id.
fn xtream_channel(account: &Xtream, stream: &XtreamStream, group: Option<String>, ids: &mut Ids) -> Option<Channel> {
    let stream_id = text(&stream.stream_id)?;
    ids.index += 1;
    let given = text(&stream.name);
    let tvg_id = text(&stream.epg_channel_id);
    let url = account.stream(&stream_id);
    let base = tvg_id.clone().or_else(|| given.as_deref().map(slug).filter(|s| !s.is_empty())).unwrap_or_else(|| url_hash(&url));
    // Translators: the name shown for a playlist channel that has none. {number} is its place in the playlist.
    let name = given.unwrap_or_else(|| t!("Channel {number}", number = ids.index));
    Some(Channel {
        id: unique_id(&mut ids.used, &mut ids.next, base),
        tvg_id,
        tvg_name: None,
        name,
        number: text(&stream.num).or_else(|| Some(ids.index.to_string())),
        logo: text(&stream.stream_icon).filter(|s| s.starts_with("http")),
        group,
        url,
        headers: BTreeMap::new(),
        radio: text(&stream.stream_type).is_some_and(|t| t == "radio_streams"),
    })
}

/// A JSON string or number as trimmed text, or `None` for anything else or an empty string.
/// Providers write ids as either.
fn text(value: &Value) -> Option<String> {
    let s = match value {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

/// Fetches one of an Xtream provider's lists. A provider that turns the account away answers with
/// an object, not a list, and that reads as a refusal. A spent fetch budget or a list over 8 MB
/// comes back as [`host::BUDGET_SPENT`] or [`host::TOO_LARGE`], as [`fetch_text`] gives them.
fn fetch_list<T: serde::de::DeserializeOwned>(url: &str) -> Result<Vec<T>, String> {
    let body = fetch_text(url)?;
    match serde_json::from_str::<Vec<T>>(&body) {
        Ok(list) => Ok(list),
        Err(_) if body.trim_start().starts_with('{') => {
            let at = sdk::address(url);
            let host = at.split(['/', '?']).next().unwrap_or_default();
            Err(t!("The Xtream server at {host} turned the account away. Check the user name and password in the playlist address.", host = host))
        }
        Err(e) => {
            sdk::warn!("the Xtream answer is not a list: {e}");
            Err(playlist_error(url, None))
        }
    }
}

/// The ids already given to channels, so a refresh hands each one out once.
#[derive(Default)]
struct Ids {
    used: HashSet<String>,
    next: HashMap<String, u32>,
    index: usize,
}

/// What the settings keep of a playlist: some of its groups, and of those the channels whose
/// names hold one of `names`.
#[derive(Debug, Default)]
pub struct Keep {
    /// The groups setting as written, or `None` when it is empty.
    pub group: Option<String>,
    /// The channel names to keep, folded with [`folded`]; empty keeps every name.
    pub names: Vec<String>,
}

impl Keep {
    pub fn new(group: Option<&str>, names: Option<&str>) -> Self {
        Keep {
            group: group.map(str::trim).filter(|g| !g.is_empty()).map(str::to_string),
            names: names.unwrap_or_default().lines().map(folded).filter(|n| !n.is_empty()).collect(),
        }
    }

    /// Of the playlist's groups, the ones the setting names, in lower case. A group named whole,
    /// commas and all, comes first; then each name between commas picks the group of that name,
    /// or every group whose folded name holds it. With no groups setting, every group.
    pub fn pick_groups<'a>(&self, groups: impl Iterator<Item = &'a str>) -> HashSet<String> {
        let all: Vec<String> = groups.map(str::to_lowercase).collect();
        let Some(setting) = self.group.as_deref() else { return all.into_iter().collect() };
        let whole = setting.to_lowercase();
        if all.contains(&whole) {
            return HashSet::from([whole]);
        }
        let mut chosen = HashSet::new();
        for wanted in setting.split(',').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()) {
            if all.contains(&wanted) {
                chosen.insert(wanted);
                continue;
            }
            let needle = folded(&wanted);
            if needle.is_empty() {
                continue;
            }
            chosen.extend(all.iter().filter(|g| folded(g).contains(&needle)).cloned());
        }
        chosen
    }

    /// Whether a channel of this name stays. A wanted name that ends in a digit must not run on
    /// into another digit in the name as written, so "bein sports 1" keeps "beIN Sports 1 HD" and
    /// not "beIN Sports 10", and "ligue 1+" still keeps "Ligue 1+ 2".
    pub fn keeps_name(&self, name: &str) -> bool {
        if self.names.is_empty() {
            return true;
        }
        // The name folded as `folded` does it, each letter with where its source ends in `name`.
        let letters: Vec<(char, usize)> = name.char_indices().flat_map(|(i, c)| c.to_lowercase().map(move |l| (l, i + c.len_utf8()))).filter(|(c, _)| c.is_alphanumeric()).collect();
        self.names.iter().any(|wanted| {
            let wanted: Vec<char> = wanted.chars().collect();
            let numbered = wanted.last().is_some_and(|c| c.is_ascii_digit());
            letters.windows(wanted.len()).any(|run| {
                run.iter().map(|(c, _)| *c).eq(wanted.iter().copied()) && !(numbered && name[run[run.len() - 1].1..].starts_with(|c: char| c.is_ascii_digit()))
            })
        })
    }
}

/// `s` in lower case with only its letters and digits, so names compare whatever their spacing,
/// case and signs.
pub fn folded(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect()
}

/// The groups an M3U playlist names, as `group-title` or `#EXTGRP:`, in the order they come.
fn m3u_groups(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in text.lines().map(|l| l.trim_start_matches('\u{feff}').trim()) {
        let group = if let Some(rest) = line.strip_prefix("#EXTINF:") {
            parse_attrs(split_extinf(rest).0).remove("group-title")
        } else {
            line.strip_prefix("#EXTGRP:").map(|g| g.trim().to_string())
        };
        if let Some(group) = group.filter(|g| !g.is_empty() && seen.insert(g.to_lowercase())) {
            out.push(group);
        }
    }
    out
}

/// Films and series an Xtream playlist lists beside its channels, which play as files, not live.
fn is_on_demand(url: &str) -> bool {
    let path = url.split(['?', '#', '|']).next().unwrap_or(url).to_ascii_lowercase();
    path.contains("/movie/") || path.contains("/series/")
}

/// The header a `#EXTVLCOPT:` line asks a player to send: a user agent or a referrer.
fn vlc_header(option: &str) -> Option<(String, String)> {
    let (name, value) = option.split_once('=')?;
    let header = match name.trim().to_ascii_lowercase().as_str() {
        "http-user-agent" => "User-Agent",
        "http-referrer" | "http-referer" => "Referer",
        _ => return None,
    };
    let value = value.trim();
    (!value.is_empty()).then(|| (header.to_string(), value.to_string()))
}

/// A stream's address and the headers written after it as `|Name=value&Name=value`, the way
/// Kodi's playlists carry them. An address whose tail does not read that way is left whole.
fn split_piped(line: &str) -> (&str, BTreeMap<String, String>) {
    let Some((url, tail)) = line.split_once('|') else { return (line, BTreeMap::new()) };
    let mut headers = BTreeMap::new();
    for pair in tail.split('&') {
        let Some((name, value)) = pair.split_once('=') else { return (line, BTreeMap::new()) };
        set_header(&mut headers, percent_decoded(name.trim()), percent_decoded(value.trim()));
    }
    (url, headers)
}

/// Sets a header, taking the place of one of the same name in any case.
fn set_header(headers: &mut BTreeMap<String, String>, name: String, value: String) {
    headers.retain(|kept, _| !kept.eq_ignore_ascii_case(&name));
    headers.insert(name, value);
}

/// `text` with each `%XX` turned back into the byte it stands for.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |b: Option<&u8>| b.and_then(|&b| (b as char).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse an extended M3U, keeping the first `limit` channels in `only_group` (every group when
/// `None`); also returns how many channels the group has. Attributes on `#EXTINF` (`tvg-id`,
/// `tvg-name`, `tvg-logo`, `tvg-chno`, `group-title`, `radio`) are optional, and an `#EXTGRP:`
/// line names the group of every entry after it that has no `group-title`. Headers for the
/// player come from `#EXTVLCOPT:` lines under the entry and from a `|` tail on its address.
pub fn parse_m3u(text: &str, only_group: Option<&str>, limit: usize) -> (Vec<Channel>, usize) {
    parse_m3u_kept(text, &Keep::new(only_group, None), limit)
}

/// [`parse_m3u`] keeping what `keep` names: its groups, and channels by name.
pub fn parse_m3u_kept(text: &str, keep: &Keep, limit: usize) -> (Vec<Channel>, usize) {
    let mut out = Vec::new();
    let mut used = HashSet::new();
    let mut next = HashMap::new();
    let mut total = 0;
    let mut pending: Option<(HashMap<String, String>, String)> = None;
    let mut options: BTreeMap<String, String> = BTreeMap::new();
    let mut index = 0usize;
    let mut extgrp: Option<String> = None;
    let chosen = keep.group.is_some().then(|| keep.pick_groups(m3u_groups(text).iter().map(String::as_str)));
    for raw in text.lines() {
        // A byte order mark can open the file even where #EXTM3U is missing.
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (attrs, name) = split_extinf(rest);
            pending = Some((parse_attrs(attrs), name.to_string()));
            options.clear();
        } else if let Some(option) = line.strip_prefix("#EXTVLCOPT:") {
            options.extend(vlc_header(option));
        } else if let Some(name) = line.strip_prefix("#EXTGRP:") {
            // An empty one leaves the group as it was.
            if !name.trim().is_empty() {
                extgrp = Some(name.trim().to_string());
            }
        } else if line.starts_with('#') {
            continue;
        } else if let Some((attrs, name)) = pending.take() {
            let (url, piped) = split_piped(line);
            // What follows the address is said of this stream alone, so it wins over an option line.
            let mut headers = std::mem::take(&mut options);
            for (name, value) in piped {
                set_header(&mut headers, name, value);
            }
            if is_on_demand(line) {
                continue;
            }
            index += 1;
            let given = if name.is_empty() { attrs.get("tvg-name").cloned().filter(|n| !n.is_empty()) } else { Some(name) };
            let tvg_id = attrs.get("tvg-id").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            // A channel with no name keeps one id whatever language its name is shown in.
            let named = given.as_deref().map_or_else(|| format!("channel-{index}"), slug);
            let base = tvg_id.clone().unwrap_or_else(|| Some(named).filter(|s| !s.is_empty()).unwrap_or_else(|| url_hash(line)));
            // Translators: the name shown for a playlist channel that has none. {number} is its place in the playlist.
            let name = given.unwrap_or_else(|| t!("Channel {number}", number = index));
            let id = unique_id(&mut used, &mut next, base);
            let group = attrs.get("group-title").cloned().filter(|g| !g.is_empty()).or_else(|| extgrp.clone());
            if chosen.as_ref().is_some_and(|chosen| !group.as_deref().is_some_and(|g| chosen.contains(&g.to_lowercase()))) {
                continue;
            }
            if !keep.keeps_name(&name) {
                continue;
            }
            total += 1;
            if out.len() < limit {
                out.push(Channel {
                    id,
                    tvg_id,
                    tvg_name: attrs.get("tvg-name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && *n != name),
                    name,
                    number: attrs.get("tvg-chno").cloned().filter(|s| !s.is_empty()).or_else(|| Some(index.to_string())),
                    logo: attrs.get("tvg-logo").cloned().filter(|s| s.starts_with("http")),
                    group,
                    url: url.to_string(),
                    headers,
                    radio: attrs.get("radio").is_some_and(|r| r.eq_ignore_ascii_case("true")),
                });
            }
        }
    }
    (out, total)
}

/// Splits what follows `#EXTINF:` into the duration with its attributes, and the title, which
/// is everything after the first comma outside quotes.
fn split_extinf(rest: &str) -> (&str, &str) {
    let mut quote: Option<char> = None;
    for (i, c) in rest.char_indices() {
        match (c, quote) {
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            (',', None) => return (&rest[..i], rest[i + 1..].trim()),
            _ => {}
        }
    }
    match rest.rfind(',') {
        Some(i) => (&rest[..i], rest[i + 1..].trim()),
        None => (rest, ""),
    }
}

fn parse_attrs(s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = &s[key_start..i];
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        let value = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
            let quote = bytes[i];
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let v = &s[start..i.min(bytes.len())];
            i += 1;
            v
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &s[start..i]
        };
        if !key.is_empty() {
            out.insert(key.to_ascii_lowercase(), value.to_string());
        }
    }
    out
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// A hash of the stream address that stays the same across builds and platforms.
fn url_hash(url: &str) -> String {
    let mut hash = Fnv::default();
    std::hash::Hasher::write(&mut hash, url.as_bytes());
    format!("url-{:016x}", std::hash::Hasher::finish(&hash))
}

/// `base` the first time, then `base~2`, `base~3` and so on, skipping any already taken.
/// `next` keeps each base's next suffix, so many channels sharing one base stay cheap.
fn unique_id(used: &mut HashSet<String>, next: &mut HashMap<String, u32>, base: String) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    let n = next.entry(base.clone()).or_insert(2);
    loop {
        let id = format!("{base}~{n}");
        *n += 1;
        if used.insert(id.clone()) {
            return id;
        }
    }
}

pub fn normalise(name: &str) -> String {
    let lower = name.to_lowercase();
    let cut = lower.split(['(', '[']).next().unwrap_or("");
    cut.chars().filter(|c| c.is_alphanumeric()).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Programme {
    pub title: String,
    pub description: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    /// The guide gave no stop, so it ends where the next programme on its channel starts.
    open: bool,
}

/// The end of a programme with no stop and no programme after it yet.
const OPEN_END: i64 = i64::MAX;

impl Programme {
    fn to_item(&self, ch: &Channel) -> Item {
        Item {
            id: format!("prog:{}:{}", ch.id, self.start_ms),
            kind: ItemKind::Schedule,
            title: self.title.clone(),
            subtitle: self.description.clone(),
            duration_ms: Some(self.end_ms - self.start_ms),
            channel_id: Some(ch.id.clone()),
            channel_name: Some(ch.name.clone()),
            channel_number: ch.number.clone(),
            start_ms: Some(self.start_ms),
            end_ms: Some(self.end_ms),
            ..Default::default()
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end()) }
}

/// Programmes gathered from a guide for the playlist's channels. Programmes are kept per
/// bucket, the playlist channels that share one guide id, and trimmed as they arrive so no
/// more are held than could be shown.
pub struct Guide<'a> {
    channels: &'a [Channel],
    by_id: FastMap<&'a str, usize>,
    by_name: FastMap<String, usize>,
    /// Guide channel ids in lower case, for guides that write them differently.
    by_folded_id: FastMap<String, usize>,
    /// Guide channel ids that match no tvg-id exactly, matched to a bucket by its id in another
    /// case or by display name.
    aliases: FastMap<String, usize>,
    /// Programme channel ids found to match no playlist channel.
    unmatched: FastSet<String>,
    /// Indices into `channels` for each bucket; several when a tvg-id repeats.
    buckets: Vec<Vec<usize>>,
    programmes: Vec<Vec<Programme>>,
    stored: usize,
    /// How many programmes a bucket can still use, known after the first trim.
    keep: usize,
    /// When reading stops, in epoch ms.
    pub deadline_ms: i64,
    window: (i64, i64),
    budget: usize,
    /// Programmes read, and how many of them belong to a playlist channel.
    pub seen: usize,
    pub matched: usize,
}

/// A programme whose element is still being read.
struct Pending {
    bucket: usize,
    start_ms: i64,
    end_ms: i64,
    title: Option<String>,
    sub_title: Option<String>,
    desc: Option<String>,
}

impl<'a> Guide<'a> {
    /// Programmes overlapping `window` (start and end in epoch ms) for `channels`, to fill at
    /// most `budget` items.
    pub fn new(channels: &'a [Channel], window: (i64, i64), budget: usize) -> Guide<'a> {
        let mut by_id = FastMap::default();
        let mut by_folded_id = FastMap::default();
        let mut by_name = FastMap::default();
        let mut buckets: Vec<Vec<usize>> = Vec::new();
        for (i, c) in channels.iter().enumerate() {
            let bucket = *by_id.entry(c.guide_id()).or_insert_with(|| {
                buckets.push(Vec::new());
                buckets.len() - 1
            });
            buckets[bucket].push(i);
            by_folded_id.entry(c.guide_id().to_lowercase()).or_insert(bucket);
            for name in std::iter::once(&c.name).chain(&c.tvg_name).map(|n| normalise(n)) {
                if !name.is_empty() {
                    by_name.entry(name).or_insert(bucket);
                }
            }
        }
        let programmes = vec![Vec::new(); buckets.len()];
        Guide { channels, by_id, by_folded_id, by_name, aliases: FastMap::default(), unmatched: FastSet::default(), buckets, programmes, stored: 0, keep: usize::MAX, deadline_ms: i64::MAX, window, budget, seen: 0, matched: 0 }
    }

    fn alias(&mut self, guide_id: &str, display_name: &str) {
        if self.by_id.contains_key(guide_id) {
            return;
        }
        if let Some(&bucket) = self.by_folded_id.get(&guide_id.to_lowercase()).or_else(|| self.by_name.get(&normalise(display_name))) {
            self.aliases.entry(guide_id.to_string()).or_insert(bucket);
        }
    }

    /// The bucket whose guide id is `guide_id` in another case, for a guide with no `<channel>`
    /// element to alias it. The answer is kept, so each id is folded once.
    fn fold(&mut self, guide_id: &str) -> Option<usize> {
        if self.unmatched.contains(guide_id) {
            return None;
        }
        let bucket = self.by_folded_id.get(&guide_id.to_lowercase()).copied();
        if let Some(b) = bucket {
            self.aliases.insert(guide_id.to_string(), b);
        } else {
            self.unmatched.insert(guide_id.to_string());
        }
        bucket
    }

    /// The programme a `<programme …>` start tag opens, when it belongs to a playlist channel
    /// and overlaps the window.
    fn start(&mut self, tag: &[u8]) -> Option<Pending> {
        self.seen += 1;
        let (mut channel, mut start, mut stop) = (None, None, None);
        for (name, value) in Attributes(tag) {
            match name {
                b"channel" => channel = Some(value),
                b"start" => start = Some(value),
                b"stop" => stop = Some(value),
                _ => {}
            }
        }
        let channel = channel?;
        let channel = if channel.contains(&b'&') { Cow::Owned(decode(channel, MAX_FIELD_BYTES)) } else { String::from_utf8_lossy(channel) };
        let bucket = match self.by_id.get(&*channel).or_else(|| self.aliases.get(&*channel)) {
            Some(&bucket) => bucket,
            None => self.fold(&channel)?,
        };
        self.matched += 1;
        // Most programmes in a guide are on other channels or outside the window, so a time is
        // read only once it can still matter.
        let time = |value: Option<&[u8]>| value.and_then(|v| std::str::from_utf8(v).ok()).and_then(parse_xmltv_time);
        let start_ms = time(start)?;
        if start_ms >= self.window.1 {
            return None;
        }
        // XMLTV's stop is optional; such a programme is closed off once the next one is known.
        let end_ms = time(stop).unwrap_or(OPEN_END);
        if end_ms <= self.window.0 || end_ms <= start_ms {
            return None;
        }
        // Once a bucket holds as many earlier programmes as it can use, later ones are not read.
        let list = &self.programmes[bucket];
        if list.len() >= self.keep && list.iter().filter(|p| p.start_ms <= start_ms).count() >= self.keep {
            return None;
        }
        Some(Pending { bucket, start_ms, end_ms, title: None, sub_title: None, desc: None })
    }

    fn add(&mut self, p: Pending) {
        let Some(title) = p.title else { return };
        if self.keep != usize::MAX && self.programmes[p.bucket].iter().any(|q| q.start_ms == p.start_ms) {
            return;
        }
        let description = p.desc.or(p.sub_title).map(|d| truncate(&d, DESCRIPTION_CHARS));
        self.programmes[p.bucket].push(Programme { title, description, start_ms: p.start_ms, end_ms: p.end_ms, open: p.end_ms == OPEN_END });
        self.stored += 1;
        if self.stored > 2 * self.budget + self.buckets.len() + 256 {
            self.trim();
        }
    }

    /// Sorts each bucket and drops what can no longer be shown. The fair share per channel only
    /// shrinks as programmes arrive, and a channel never ends up with more than one past it, so
    /// anything beyond that is safe to drop now.
    fn trim(&mut self) {
        let from = self.window.0;
        for list in &mut self.programmes {
            list.sort_by_key(|p| p.start_ms);
            list.dedup_by_key(|p| p.start_ms);
            for i in 0..list.len() {
                if list[i].open {
                    list[i].end_ms = list.get(i + 1).map_or(OPEN_END, |next| next.start_ms);
                }
            }
            list.retain(|p| p.end_ms > from);
        }
        let counts: Vec<usize> = self.programmes.iter().zip(&self.buckets).flat_map(|(list, twins)| std::iter::repeat_n(list.len(), twins.len())).collect();
        self.keep = sdk::fair_share(&counts, self.budget) + 1;
        for list in &mut self.programmes {
            list.truncate(self.keep);
        }
        self.stored = self.programmes.iter().map(Vec::len).sum();
    }

    /// Schedule items for every playlist channel, at most `budget` of them, shared evenly.
    pub fn into_items(mut self) -> Vec<Item> {
        self.trim();
        // A last programme with no stop has no known end, so it is left out.
        for list in &mut self.programmes {
            list.retain(|p| p.end_ms != OPEN_END);
        }
        let mut items = Vec::new();
        for (list, twins) in self.programmes.iter().zip(&self.buckets) {
            for &t in twins {
                items.extend(list.iter().map(|p| p.to_item(&self.channels[t])));
            }
        }
        sdk::fit_schedule(items, self.budget)
    }
}

/// Reads an XMLTV document into `guide` as it streams in. Elements are found with a plain byte
/// scan, and only the parts of channels and wanted programmes that matter are decoded, which
/// keeps a large guide affordable. On a fault, what came before it is kept and the fault
/// returned.
pub fn parse_xmltv<R: Read>(input: R, guide: &mut Guide) -> Result<(), String> {
    let mut s = Stream { input, buf: Vec::with_capacity(2 * CHUNK), pos: 0, done: false };
    while let Some(lt) = s.find(0, b"<")? {
        s.pos += lt;
        while s.buf.len() - s.pos < 16 && s.more()? {}
        let head = &s.buf[s.pos..];
        if head.starts_with(b"<!--") {
            let end = s.find(4, b"-->")?.ok_or("the guide ends inside a comment")?;
            s.pos += end + 3;
        } else if head.starts_with(b"<![CDATA[") {
            let end = s.find(9, b"]]>")?.ok_or("the guide ends inside a CDATA section")?;
            s.pos += end + 3;
        } else if is_tag(head, b"programme") || is_tag(head, b"channel") {
            let is_programme = is_tag(head, b"programme");
            if guide.seen % 1024 == 1023 && host::now_ms() > guide.deadline_ms {
                return Err(format!("reading it took more than {} seconds", GUIDE_MS / 1000));
            }
            let tag_end = s.tag_end()?;
            let pending = if is_programme { guide.start(&s.buf[s.pos..s.pos + tag_end]) } else { None };
            let len = if s.buf[s.pos + tag_end - 1] == b'/' {
                tag_end + 1
            } else {
                let close: &[u8] = if is_programme { b"</programme" } else { b"</channel" };
                let at = s.find(tag_end, close)?.ok_or("the guide ends part-way through an element")?;
                s.find(at, b">")?.ok_or("the guide ends part-way through an element")? + 1
            };
            let element = &s.buf[s.pos..s.pos + len];
            match pending {
                Some(mut p) => {
                    for (name, content) in Children(element, tag_end + 1) {
                        let slot = match name {
                            b"title" => &mut p.title,
                            b"sub-title" => &mut p.sub_title,
                            b"desc" => &mut p.desc,
                            _ => continue,
                        };
                        if slot.is_none() {
                            *slot = Some(clean(&decode(content, MAX_FIELD_BYTES))).filter(|v| !v.is_empty());
                        }
                    }
                    guide.add(p);
                }
                None if !is_programme => {
                    let id = Attributes(&element[..tag_end]).find(|(name, _)| *name == b"id").map(|(_, v)| decode(v, MAX_FIELD_BYTES));
                    if let Some(id) = id {
                        for (_, content) in Children(element, tag_end + 1).filter(|(name, _)| *name == b"display-name") {
                            guide.alias(&id, &clean(&decode(content, MAX_FIELD_BYTES)));
                        }
                    }
                }
                None => {}
            }
            s.pos += len;
        } else {
            s.pos += s.tag_end()? + 1;
        }
    }
    Ok(())
}

const CHUNK: usize = 64 * 1024;
/// Largest single element the scanner holds while looking for its end.
const MAX_ELEMENT: usize = 1 << 20;

/// A window on the document as it arrives. Offsets handed out are relative to `pos`, which
/// stay valid when consumed bytes are dropped from the front.
struct Stream<R> {
    input: R,
    buf: Vec<u8>,
    pos: usize,
    done: bool,
}

impl<R: Read> Stream<R> {
    /// Reads the next chunk; false at the end of the document.
    fn more(&mut self) -> Result<bool, String> {
        if self.done {
            return Ok(false);
        }
        if self.buf.len() - self.pos > MAX_ELEMENT {
            return Err("an element in the guide is larger than 1 MB".into());
        }
        if self.pos > CHUNK {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        let len = self.buf.len();
        self.buf.resize(len + CHUNK, 0);
        let read = loop {
            match self.input.read(&mut self.buf[len..]) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                other => break other,
            }
        };
        let n = read.map_err(|e| {
            self.buf.truncate(len);
            e.to_string()
        })?;
        self.buf.truncate(len + n);
        self.done = n == 0;
        Ok(n > 0)
    }

    /// Where `needle` next starts, at or after `from`, reading on as needed.
    fn find(&mut self, mut from: usize, needle: &[u8]) -> Result<Option<usize>, String> {
        loop {
            let hay = &self.buf[self.pos..];
            if let Some(i) = find_bytes(hay.get(from..).unwrap_or_default(), needle) {
                return Ok(Some(from + i));
            }
            from = from.max((hay.len() + 1).saturating_sub(needle.len()));
            if !self.more()? {
                return Ok(None);
            }
        }
    }

    /// Where the tag starting at `pos` closes with `>`, skipping any inside quoted values.
    fn tag_end(&mut self) -> Result<usize, String> {
        let (mut at, mut quote) = (1, None);
        loop {
            let hay = &self.buf[self.pos..];
            while at < hay.len() {
                let found = match quote {
                    Some(q) => sdk::find_first_of(&hay[at..], &[q]),
                    None => sdk::find_first_of(&hay[at..], b">\"'"),
                };
                let Some(i) = found else {
                    at = hay.len();
                    break;
                };
                at += i;
                match (hay[at], quote) {
                    (b'>', None) => return Ok(at),
                    (q, None) => quote = Some(q),
                    (_, Some(_)) => quote = None,
                }
                at += 1;
            }
            if !self.more()? {
                return Err("the guide ends inside a tag".into());
            }
        }
    }
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = sdk::find_first_of(&hay[from..], &needle[..1]) {
        let at = from + i;
        if hay[at..].starts_with(needle) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// Whether `head` starts the element `name`, not merely one whose name begins with it.
fn is_tag(head: &[u8], name: &[u8]) -> bool {
    head.get(1..=name.len()) == Some(name) && head.get(name.len() + 1).is_some_and(|c| c.is_ascii_whitespace() || matches!(c, b'>' | b'/'))
}

/// The attributes of a start tag given without its closing `>`, as raw names and values.
struct Attributes<'a>(&'a [u8]);

impl<'a> Iterator for Attributes<'a> {
    type Item = (&'a [u8], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let s = self.0;
        let skip_space = |mut i: usize| {
            while i < s.len() && s[i].is_ascii_whitespace() {
                i += 1;
            }
            i
        };
        // The element's name comes first and is passed over like an attribute without a value.
        let mut i = 0;
        loop {
            i = skip_space(i);
            let name_start = i;
            while i < s.len() && !s[i].is_ascii_whitespace() && !matches!(s[i], b'=' | b'/' | b'<') {
                i += 1;
            }
            let name = &s[name_start..i];
            i = skip_space(i);
            if i >= s.len() {
                self.0 = &[];
                return None;
            }
            if s[i] != b'=' {
                i += usize::from(i == name_start);
                continue;
            }
            i = skip_space(i + 1);
            let (value, rest) = match s.get(i) {
                Some(&q @ (b'"' | b'\'')) => {
                    let end = s[i + 1..].iter().position(|&c| c == q).map_or(s.len(), |e| i + 1 + e);
                    (&s[i + 1..end], (end + 1).min(s.len()))
                }
                _ => {
                    let end = s[i..].iter().position(u8::is_ascii_whitespace).map_or(s.len(), |e| i + e);
                    (&s[i..end], end)
                }
            };
            self.0 = &s[rest..];
            return Some((name, value));
        }
    }
}

/// The child elements of `element` from `from` on, as names and raw contents. Self-closing
/// children have empty contents.
struct Children<'a>(&'a [u8], usize);

impl<'a> Iterator for Children<'a> {
    type Item = (&'a [u8], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let el = self.0;
        loop {
            let at = self.1 + el.get(self.1..)?.iter().position(|&b| b == b'<')?;
            let head = &el[at..];
            if let Some(skip) = [(&b"<!--"[..], &b"-->"[..]), (b"<![CDATA[", b"]]>")].iter().find(|(open, _)| head.starts_with(open)).map(|(_, close)| close) {
                self.1 = find_bytes(&el[at..], skip).map_or(el.len(), |e| at + e + skip.len());
                continue;
            }
            if matches!(head.get(1), Some(b'/' | b'!' | b'?')) {
                self.1 = at + 1;
                continue;
            }
            let name_end = head.iter().position(|c| c.is_ascii_whitespace() || matches!(c, b'>' | b'/')).unwrap_or(head.len());
            let name = &head[1..name_end];
            let open_end = at + tag_close(head)?;
            if el[open_end - 1] == b'/' {
                self.1 = open_end + 1;
                return Some((name, &[]));
            }
            let mut close = Vec::with_capacity(name.len() + 2);
            close.extend_from_slice(b"</");
            close.extend_from_slice(name);
            let content_start = open_end + 1;
            let content_end = find_bytes(&el[content_start..], &close).map_or(el.len(), |e| content_start + e);
            self.1 = content_end + el[content_end..].iter().position(|&b| b == b'>').map_or(el.len() - content_end, |e| e + 1);
            return Some((name, &el[content_start..content_end]));
        }
    }
}

/// Where the tag at the start of `head` closes with `>`, skipping any inside quoted values.
fn tag_close(head: &[u8]) -> Option<usize> {
    let mut quote = None;
    for (i, &c) in head.iter().enumerate().skip(1) {
        match (c, quote) {
            (b'>', None) => return Some(i),
            (b'"' | b'\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            _ => {}
        }
    }
    None
}

/// Up to about `max` bytes of text content, with entities and CDATA sections decoded and any
/// markup inside dropped. Bytes that are not UTF-8 become replacement characters.
fn decode(raw: &[u8], max: usize) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() && out.len() < max {
        let end = raw[i..].iter().position(|&b| b == b'<' || b == b'&').map_or(raw.len(), |n| i + n);
        let room = max - out.len();
        let next = if end - i > room {
            // Cut where the room runs out, but never in the middle of a character.
            let mut at = i + room;
            while at > i && raw[at] & 0xC0 == 0x80 {
                at -= 1;
            }
            match (at == i, out.is_empty()) {
                (true, false) => break,
                (true, true) => i + room,
                _ => at,
            }
        } else {
            end
        };
        out.push_str(&String::from_utf8_lossy(&raw[i..next]));
        i = next;
        let rest = &raw[i.min(raw.len())..];
        if rest.starts_with(b"<![CDATA[") {
            let end = find_bytes(&rest[9..], b"]]>").map_or(rest.len(), |e| 9 + e);
            let text = &rest[9..end];
            // Only what there is room for, cut between characters; the rest of the section is skipped.
            let mut cut = text.len().min(max.saturating_sub(out.len()));
            while cut > 0 && cut < text.len() && text[cut] & 0xC0 == 0x80 {
                cut -= 1;
            }
            out.push_str(&String::from_utf8_lossy(&text[..cut]));
            i += (end + 3).min(rest.len());
        } else if rest.starts_with(b"<") {
            i += tag_close(rest).map_or(rest.len(), |e| e + 1);
        } else if rest.starts_with(b"&") {
            let end = rest.iter().take(12).position(|&b| b == b';');
            match end.and_then(|e| entity(&rest[1..e])) {
                Some(c) => {
                    out.push(c);
                    i += end.unwrap_or(0) + 1;
                }
                None => {
                    out.push('&');
                    i += 1;
                }
            }
        }
    }
    out
}

/// The character an entity stands for: `amp`, `#8217`, `#x2019` and friends.
fn entity(name: &[u8]) -> Option<char> {
    Some(match name {
        b"amp" => '&',
        b"lt" => '<',
        b"gt" => '>',
        b"quot" => '"',
        b"apos" => '\'',
        b"nbsp" => ' ',
        [b'#', b'x' | b'X', hex @ ..] => char::from_u32(u32::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?)?,
        [b'#', dec @ ..] => char::from_u32(std::str::from_utf8(dec).ok()?.parse().ok()?)?,
        _ => return None,
    })
}

/// FNV-1a: far cheaper than the default hasher inside the sandbox, and guide ids need no
/// defence against collisions.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl std::hash::Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<Fnv>>;
type FastSet<K> = HashSet<K, BuildHasherDefault<Fnv>>;

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "20261019001500 +0000", "20261019011500 +01:00" or "202610190015" → epoch ms. A missing or
/// named zone means UTC.
pub fn parse_xmltv_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits < 12 {
        return None;
    }
    let num = |at: usize| u32::from(b[at] - b'0') * 10 + u32::from(b[at + 1] - b'0');
    let year = i64::from(num(0) * 100 + num(2));
    let (month, day, hour, minute) = (num(4), num(6), num(8), num(10));
    let second = if digits >= 14 { num(12) } else { 0 };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 24 || minute > 59 || second > 60 {
        return None;
    }
    let zone = s[digits..].trim_start().as_bytes();
    let offset = match zone {
        [sign @ (b'+' | b'-'), rest @ ..] => {
            let mut d = rest.iter().filter(|&&c| c != b':').take_while(|c| c.is_ascii_digit()).map(|c| i32::from(c - b'0'));
            let (h1, h2, m1, m2) = (d.next(), d.next(), d.next(), d.next());
            let v = match (h1, h2, m1, m2, d.next()) {
                (Some(h1), Some(h2), None, None, None) => (h1 * 10 + h2) * 60,
                (Some(h1), Some(h2), Some(m1), Some(m2), None) => (h1 * 10 + h2) * 60 + m1 * 10 + m2,
                _ => return None,
            };
            if *sign == b'-' { -v } else { v }
        }
        _ => 0,
    };
    Some(epoch_ms(year, month, day, hour, minute, second, offset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const HOUR: i64 = 3_600_000;

    fn channel(id: &str, name: &str) -> Channel {
        Channel { id: id.into(), tvg_id: Some(id.into()), name: name.into(), tvg_name: None, number: None, logo: None, group: None, url: format!("http://s/{id}"), headers: BTreeMap::new(), radio: false }
    }

    fn at(stamp: &str) -> i64 {
        parse_xmltv_time(stamp).unwrap()
    }

    fn read(xml: &str, channels: &[Channel], window: (i64, i64), budget: usize) -> Vec<Item> {
        let mut guide = Guide::new(channels, window, budget);
        read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
        guide.into_items()
    }

    #[test]
    fn a_failed_playlist_names_only_its_server() {
        let url = "http://me:secret@iptv.example.com:8080/get.php?username=me&password=secret";
        assert_eq!(playlist_error(url, Some(403)), "The playlist server at iptv.example.com:8080 answered with error 403. Check the playlist address, then try again.");
        assert_eq!(playlist_error("https://lists.example.org/me.m3u", None), "The playlist server didn't answer at lists.example.org. Check the playlist address, then try again.");
        assert_eq!(playlist(url).err().as_deref(), Some("The playlist server didn't answer at iptv.example.com:8080. Check the playlist address, then try again."));
    }

    #[test]
    fn a_programme_without_a_stop_ends_where_the_next_one_starts() {
        let xml = r#"<tv>
<programme start="20260101180000 +0000" channel="abc"><title>News</title></programme>
<programme start="20260101190000 +0000" channel="abc"><title>Quiz</title></programme>
<programme start="20260101193000 +0000" channel="abc"><title>Late</title></programme>
<programme start="20260101120000 +0000" channel="abc"><title>Over</title></programme>
<programme start="20260101150000 +0000" channel="abc"><title>Afternoon</title></programme>
</tv>"#;
        let items = read(xml, &[channel("abc", "ABC")], (at("20260101170000 +0000"), at("20260102050000 +0000")), 100);
        let got: Vec<(&str, i64, i64)> = items.iter().map(|i| (i.title.as_str(), i.start_ms.unwrap(), i.end_ms.unwrap())).collect();
        assert_eq!(
            got,
            vec![
                ("Afternoon", at("20260101150000 +0000"), at("20260101180000 +0000")),
                ("News", at("20260101180000 +0000"), at("20260101190000 +0000")),
                ("Quiz", at("20260101190000 +0000"), at("20260101193000 +0000")),
            ]
        );
    }

    #[test]
    fn parses_extended_m3u() {
        let m3u = r#"#EXTM3U
#EXTINF:-1 tvg-id="abc.au" tvg-name="ABC" tvg-logo="https://x/abc.png" group-title="News",ABC TV
https://example.com/abc.m3u8
#EXTINF:-1 group-title="Sport",Sport One
https://example.com/sport.m3u8
#EXTINF:-1 tvg-chno="7",Seven
https://example.com/seven.m3u8
"#;
        let (chans, total) = parse_m3u(m3u, None, 100);
        assert_eq!((chans.len(), total), (3, 3));
        assert_eq!(chans[0].id, "abc.au");
        assert_eq!(chans[0].logo.as_deref(), Some("https://x/abc.png"));
        assert_eq!(chans[0].number.as_deref(), Some("1"));
        assert_eq!(chans[1].id, "sport-one");
        assert_eq!(chans[1].tvg_id, None);
        assert_eq!(chans[2].number.as_deref(), Some("7"));
        assert_eq!(parse_m3u(m3u, Some("sport"), 100).0.len(), 1);
        let (first, total) = parse_m3u(m3u, None, 2);
        assert_eq!((first.len(), total), (2, 3));
    }

    #[test]
    fn a_playlist_s_headers_and_radio_channels_reach_the_player() {
        let m3u = "#EXTM3U\n\
            #EXTINF:-1 tvg-id=\"one\",One\n\
            #EXTVLCOPT:http-user-agent=Mozilla/5.0 (TV)\n\
            #EXTVLCOPT:http-referrer=https://one.example/watch\n\
            #EXTVLCOPT:network-caching=1000\n\
            http://s/one.m3u8\n\
            #EXTINF:-1 tvg-id=\"two\",Two\n\
            http://s/two.m3u8|User-Agent=Player%2F2.0&Referer=https://two.example/\n\
            #EXTINF:-1 tvg-id=\"three\" radio=\"true\",Three\n\
            http://s/three.mp3\n\
            #EXTINF:-1 tvg-id=\"four\",Four\n\
            http://s/four?list=a|b\n";
        let (channels, _) = parse_m3u(m3u, None, 10);
        let headers = |c: &Channel| c.headers.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>();
        assert_eq!(headers(&channels[0]), ["Referer: https://one.example/watch", "User-Agent: Mozilla/5.0 (TV)"]);
        // The address is left clean for the player, and its headers go beside it.
        assert_eq!(channels[1].url, "http://s/two.m3u8");
        assert_eq!(headers(&channels[1]), ["Referer: https://two.example/", "User-Agent: Player/2.0"]);
        // One channel's headers are not carried to the next.
        assert!(channels[2].headers.is_empty() && channels[2].radio);
        // A bar that does not open a list of headers is part of the address.
        assert_eq!((channels[3].url.as_str(), channels[3].headers.len()), ("http://s/four?list=a|b", 0));
        // A header named on an option line and again after the address, in another case, is sent once.
        let (both, _) = parse_m3u("#EXTM3U\n#EXTINF:-1 tvg-id=\"five\",Five\n#EXTVLCOPT:http-user-agent=FromOption\nhttp://s/five.m3u8|user-agent=FromTail\n", None, 10);
        assert_eq!(headers(&both[0]), ["user-agent: FromTail"]);

        let action = channels[1].to_item().action;
        assert_eq!(action.play.as_deref(), Some("http://s/two.m3u8"));
        assert_eq!(action.headers.get("User-Agent").map(String::as_str), Some("Player/2.0"));
        assert_eq!(channels[2].to_item().action.media, sdk::Media::Audio);
        assert_eq!(channels[0].to_item().action.media, sdk::Media::Video);
    }

    #[test]
    fn titles_run_from_the_first_comma_after_the_attributes() {
        let m3u = r#"#EXTINF:-1 tvg-id="sky1" group-title="Sport, UK",Sky Sports 1, HD
http://s/1
#EXTINF:-1,Plain, with a comma
http://s/2
#EXTINF:-1 tvg-name="Fallback name" group-title="x",
http://s/3
"#;
        let (chans, _) = parse_m3u(m3u, None, 10);
        assert_eq!(chans[0].name, "Sky Sports 1, HD");
        assert_eq!(chans[0].group.as_deref(), Some("Sport, UK"));
        assert_eq!(chans[1].name, "Plain, with a comma");
        assert_eq!(chans[2].name, "Fallback name");
        assert_eq!(parse_m3u(m3u, Some("sport, uk"), 10).0.len(), 1);
    }

    #[test]
    fn a_playlist_can_name_its_own_guide() {
        assert_eq!(guide_in_header("#EXTM3U url-tvg=\"https://epg.example/a.xml.gz,https://epg.example/b.xml\"\n#EXTINF:-1,One\nhttp://s/1").as_deref(), Some("https://epg.example/a.xml.gz"));
        assert_eq!(guide_in_header("\u{feff}#EXTM3U x-tvg-url=\"http://g.example/epg.xml\"").as_deref(), Some("http://g.example/epg.xml"));
        assert_eq!(guide_in_header("#EXTM3U\n#EXTINF:-1 url-tvg=\"http://no\",One\n"), None);
        assert_eq!(xtream_guide("http://tv.example:8080/get.php?username=u1&password=p1&type=m3u_plus&output=ts").as_deref(), Some("http://tv.example:8080/xmltv.php?username=u1&password=p1"));
        assert_eq!(xtream_guide("http://tv.example/list.m3u"), None);
    }

    #[test]
    fn a_long_field_is_cut_between_characters() {
        let text = "é".repeat(10);
        let out = decode(text.as_bytes(), 5);
        assert_eq!(out, "éé");
        assert!(!decode(&[0x80; 12], 5).is_empty());
        assert_eq!(decode("<![CDATA[ééééé]]>ééé".as_bytes(), 5), "éé");
        assert_eq!(decode("a<![CDATA[b<c]]>d".as_bytes(), 16), "ab<cd");
    }

    #[test]
    fn an_xtream_address_gives_its_account() {
        let account = xtream_account(" http://tv.example:8080/get.php?username=u%201&password=p1&type=m3u_plus&output=hls ").unwrap();
        assert_eq!(account, Xtream { base: "http://tv.example:8080".into(), username: "u%201".into(), password: "p1".into(), extension: "m3u8" });
        assert_eq!(account.api("get_live_streams", "&category_id=33"), "http://tv.example:8080/player_api.php?username=u%201&password=p1&action=get_live_streams&category_id=33");
        assert_eq!(account.stream("609347"), "http://tv.example:8080/live/u%201/p1/609347.m3u8");
        assert_eq!(xtream_account("http://tv.example/get.php?username=u1&password=p1").unwrap().extension, "ts");
        assert_eq!(xtream_account("http://tv.example/get.php?username=u1"), None);
        assert_eq!(xtream_account("http://tv.example/get.php?username=&password=p1"), None);
        assert_eq!(xtream_account("http://tv.example/list.m3u"), None);
    }

    #[test]
    fn xtream_streams_become_channels() {
        // Shaped like a real provider's answer: ids as numbers or strings, empty guide ids.
        let list: Vec<XtreamStream> = serde_json::from_str(
            r#"[{"num":45887,"name":"CO: WIN SPORTS","stream_type":"live","stream_id":609347,"stream_icon":"http://logos.example/1.png","epg_channel_id":"","category_id":"33","added":"1698666836","category_ids":[33]},
                {"num":"45888","name":"CO: WIN SPORTS","stream_type":"live","stream_id":"609348","stream_icon":"","epg_channel_id":"win.co","category_id":"33"},
                {"num":1,"name":"Radio Uno","stream_type":"radio_streams","stream_id":5,"category_id":"33"},
                {"name":"No id","stream_type":"live"}]"#,
        )
        .unwrap();
        let account = xtream_account("http://tv.example/get.php?username=u1&password=p1").unwrap();
        let mut ids = Ids::default();
        let channels: Vec<Channel> = list.iter().filter_map(|s| xtream_channel(&account, s, Some("LA| COLOMBIA".into()), &mut ids)).collect();
        assert_eq!(channels.len(), 3);
        assert_eq!((channels[0].id.as_str(), channels[0].number.as_deref(), channels[0].logo.as_deref()), ("co-win-sports", Some("45887"), Some("http://logos.example/1.png")));
        assert_eq!(channels[0].url, "http://tv.example/live/u1/p1/609347.ts");
        assert_eq!(channels[0].group.as_deref(), Some("LA| COLOMBIA"));
        assert_eq!((channels[1].id.as_str(), channels[1].tvg_id.as_deref(), channels[1].logo.as_deref()), ("win.co", Some("win.co"), None));
        assert!(channels[2].radio);
    }

    const XTREAM: &str = "http://tv.example/get.php?username=u1&password=p1";
    const XTREAM_API: &str = "http://tv.example/player_api.php?username=u1&password=p1";
    const XTREAM_GROUPS_ANSWER: &str = r#"[{"category_id":"33","category_name":"LA| COLOMBIA","parent_id":0},{"category_id":7,"category_name":"FR| FRANCE SPORT ⱽᴵᴾ ᴿᴬᵂ"},{"category_id":"9","category_name":"FR| CINEMA"}]"#;

    fn refreshed() -> Result<Vec<Item>, String> {
        <Iptv as sdk::Plugin>::refresh(&RefreshContext::default())
    }

    #[test]
    fn named_groups_of_an_xtream_provider_are_read_one_at_a_time() {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", XTREAM)
            .set("group", "la| colombia, france sport")
            .set("channels", "win sports\nbein sports 1")
            .answer(&format!("{XTREAM_API}&action=get_live_categories"), XTREAM_GROUPS_ANSWER)
            .answer(&format!("{XTREAM_API}&action=get_live_streams&category_id=33"), r#"[{"name":"CO: WIN SPORTS","stream_id":1},{"name":"CO: CARACOL","stream_id":2}]"#)
            .answer(&format!("{XTREAM_API}&action=get_live_streams&category_id=7"), r#"[{"name":"VIP: BEIN SPORTS 1 ᴿᴬᵂ","stream_id":3},{"name":"VIP: BEIN SPORTS 10","stream_id":4}]"#)
            .answer("http://tv.example/xmltv.php?username=u1&password=p1", "<tv></tv>");
        let items = refreshed().unwrap();
        let titles: Vec<&str> = items.iter().filter(|i| i.kind == ItemKind::Channel).map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["CO: WIN SPORTS", "VIP: BEIN SPORTS 1 ᴿᴬᵂ"]);
        let urls: Vec<String> = tv.requests().iter().map(|r| r.url.clone()).collect();
        assert!(!urls.iter().any(|u| u.contains("category_id=9")), "{urls:?}");
        assert_eq!(urls.last().map(String::as_str), Some("http://tv.example/xmltv.php?username=u1&password=p1"));
    }

    #[test]
    fn a_group_that_fails_leaves_the_others_on_screen() {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", XTREAM)
            .set("group", "la| colombia, fr| cinema")
            .answer(&format!("{XTREAM_API}&action=get_live_categories"), XTREAM_GROUPS_ANSWER)
            .fail("GET", &format!("{XTREAM_API}&action=get_live_streams&category_id=33"), "The server didn't answer.")
            .answer(&format!("{XTREAM_API}&action=get_live_streams&category_id=9"), r#"[{"name":"Cine Uno","stream_id":8}]"#)
            .answer("http://tv.example/xmltv.php?username=u1&password=p1", "<tv></tv>");
        let items = refreshed().unwrap();
        assert_eq!(items.iter().filter(|i| i.kind == ItemKind::Channel).map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Cine Uno"]);
    }

    #[test]
    fn a_group_too_large_to_read_says_to_choose_smaller_ones() {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", XTREAM)
            .set("group", "la| colombia")
            .answer(&format!("{XTREAM_API}&action=get_live_categories"), XTREAM_GROUPS_ANSWER)
            .fail("GET", &format!("{XTREAM_API}&action=get_live_streams&category_id=33"), host::TOO_LARGE);
        assert_eq!(refreshed().unwrap_err(), "The group \"LA| COLOMBIA\" is too large to read. Choose smaller groups in the plugin's settings.");
    }

    #[test]
    fn an_xtream_provider_that_turns_the_account_away_says_so() {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", XTREAM).set("group", "la| colombia").answer(&format!("{XTREAM_API}&action=get_live_categories"), r#"{"user_info":{"auth":0}}"#);
        assert_eq!(refreshed().unwrap_err(), "The Xtream server at tv.example turned the account away. Check the user name and password in the playlist address.");
    }

    #[test]
    fn an_xtream_address_with_no_group_still_reads_the_playlist() {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", XTREAM).answer(XTREAM, "#EXTM3U\n#EXTINF:-1 group-title=\"News\",One\nhttp://s/1\n").answer("http://tv.example/xmltv.php?username=u1&password=p1", "<tv></tv>");
        let items = refreshed().unwrap();
        assert_eq!(items.iter().filter(|i| i.kind == ItemKind::Channel).count(), 1);
        assert_eq!(tv.requests()[0].url, XTREAM);
    }

    #[test]
    fn an_xtream_playlist_that_fails_points_to_the_groups() {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", XTREAM).answer_with("GET", XTREAM, sdk::HttpResponse { status: 884, ..Default::default() });
        let error = refreshed().unwrap_err();
        assert!(error.starts_with("The playlist server at tv.example answered with error 884."), "{error}");
        assert!(error.ends_with("Name groups in \"Only these groups\" to read the channels through the provider's API instead."), "{error}");
    }

    #[test]
    fn groups_are_picked_whole_by_name_or_by_part() {
        let groups = ["LA| COLOMBIA", "FR| FRANCE SPORT ⱽᴵᴾ ᴿᴬᵂ", "FR| SPORT", "Sport, UK", "ES| CABEL TV SPORTS"];
        let pick = |setting: &str| {
            let mut chosen: Vec<String> = Keep::new(Some(setting), None).pick_groups(groups.iter().copied()).into_iter().collect();
            chosen.sort();
            chosen
        };
        assert_eq!(pick("fr| sport"), vec!["fr| sport"]);
        assert_eq!(pick("Sport, UK"), vec!["sport, uk"]);
        assert_eq!(pick("la| colombia, france sport"), vec!["fr| france sport ⱽᴵᴾ ᴿᴬᵂ", "la| colombia"]);
        assert_eq!(pick("cabel"), vec!["es| cabel tv sports"]);
        assert!(pick("nothing like it").is_empty());
        assert_eq!(Keep::new(Some("  "), None).group, None);
        assert_eq!(Keep::new(None, None).pick_groups(groups.iter().copied()).len(), groups.len());
    }

    #[test]
    fn channels_are_kept_by_part_of_their_name() {
        let keep = Keep::new(None, Some("bein sports 1\n\n  WIN-SPORTS \n"));
        assert!(keep.keeps_name("VIP: BEIN SPORTS 1 ᴿᴬᵂ"));
        assert!(keep.keeps_name("CO: WIN SPORTS PLUS HD"));
        assert!(!keep.keeps_name("VIP: BEIN SPORTS 2 ᴿᴬᵂ"));
        assert!(!keep.keeps_name("VIP: BEIN SPORTS 10"));
        assert!(keep.keeps_name("CO: WIN SPORTS 2"));
        assert!(Keep::new(None, Some("ligue 1+")).keeps_name("VIP: LIGUE 1+ 10 ᴿᴬᵂ"));
        assert!(!Keep::new(None, Some("ligue 1")).keeps_name("Ligue 12"));
        assert!(Keep::new(None, Some("\n")).keeps_name("anything"));
        let m3u = "#EXTM3U\n#EXTINF:-1 group-title=\"Sport\",beIN Sports 1\nhttp://s/1\n#EXTINF:-1 group-title=\"Sport\",Eurosport\nhttp://s/2\n#EXTINF:-1 group-title=\"News\",beIN Sports 1 News\nhttp://s/3\n";
        let (channels, total) = parse_m3u_kept(m3u, &Keep::new(Some("sport"), Some("bein sports")), 10);
        assert_eq!((channels.len(), total), (1, 1));
        assert_eq!(channels[0].name, "beIN Sports 1");
    }

    #[test]
    fn odd_playlists_still_parse() {
        let m3u = "\u{feff}#EXTINF:-1\ttvg-id='one.uk' group-title='News, UK',One\nhttp://s/1\n\
            #EXTINF:-1 tvg-id=\"two\",Two\nhttp://s/2\n";
        let (channels, _) = parse_m3u(m3u, Some("News, UK"), 10);
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].tvg_id.as_deref(), Some("one.uk"));
        assert_eq!(channels[0].name, "One");
    }

    #[test]
    fn films_and_series_are_not_channels() {
        let m3u = "#EXTM3U\n\
            #EXTINF:-1 tvg-id=\"one\" group-title=\"News\",One\nhttp://x.tv:8080/live/u/p/1.ts\n\
            #EXTINF:-1 group-title=\"VOD | Drama\",A Film (2019)\nhttp://x.tv:8080/movie/u/p/77.mkv\n\
            #EXTINF:-1 group-title=\"Series\",A Show S01 E01\nhttp://x.tv:8080/series/u/p/78.mp4\n\
            #EXTINF:-1 group-title=\"News\",Two\nhttp://x.tv:8080/u/p/2\n";
        let (channels, total) = parse_m3u(m3u, None, 100);
        assert_eq!(channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
        assert_eq!(total, 2);
        assert_eq!(channels[1].number.as_deref(), Some("2"));
    }

    #[test]
    fn channel_ids_are_unique_and_stable() {
        let m3u = r#"#EXTM3U
#EXTINF:-1 tvg-id="bbc1.uk" group-title="UK",BBC One
http://s/bbc1
#EXTINF:-1 tvg-id="bbc1.uk" group-title="HD",BBC One HD
http://s/bbc1hd
#EXTINF:-1 tvg-id="bbc1.uk~2" group-title="HD",Imposter
http://s/odd
#EXTINF:-1,!!!
http://s/a
#EXTINF:-1,???
http://s/b
#EXTINF:-1,★
http://s/a
#EXTINF:-1,News
http://s/n1
#EXTINF:-1,News
http://s/n2
"#;
        let (chans, _) = parse_m3u(m3u, None, 100);
        let ids: Vec<&str> = chans.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(&ids[..3], ["bbc1.uk", "bbc1.uk~2", "bbc1.uk~2~2"]);
        assert!(ids[3].starts_with("url-") && ids[4].starts_with("url-") && ids[3] != ids[4]);
        assert_eq!(ids[5], format!("{}~2", ids[3]));
        assert_eq!(&ids[6..], ["news", "news~2"]);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
        assert_eq!(chans[1].tvg_id.as_deref(), Some("bbc1.uk"));
        let again: Vec<String> = parse_m3u(m3u, None, 100).0.into_iter().map(|c| c.id).collect();
        assert_eq!(ids, again);
        let hd: Vec<String> = parse_m3u(m3u, Some("HD"), 100).0.into_iter().map(|c| c.id).collect();
        assert_eq!(hd, ["bbc1.uk~2", "bbc1.uk~2~2"]);
        let items: Vec<Item> = chans.iter().map(Channel::to_item).collect();
        assert_eq!(items.iter().map(|i| &i.id).collect::<HashSet<_>>().len(), items.len());
    }

    #[test]
    fn thousands_of_channels_sharing_an_id_are_numbered_quickly() {
        let mut m3u = String::from("#EXTM3U\n");
        for i in 0..8000 {
            m3u.push_str(&format!("#EXTINF:-1 tvg-id=\"none\",Channel {i}\nhttp://s/{i}\n"));
        }
        let started = std::time::Instant::now();
        let (chans, total) = parse_m3u(&m3u, None, usize::MAX);
        let took = started.elapsed();
        assert_eq!(total, 8000);
        assert_eq!(chans[0].id, "none");
        for (i, c) in chans.iter().enumerate().skip(1) {
            assert_eq!(c.id, format!("none~{}", i + 1));
        }
        assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    }

    #[test]
    fn xmltv_times_take_every_offset_style() {
        let utc = 1_792_368_900_000;
        assert_eq!(parse_xmltv_time("20261019001500 +0000"), Some(utc));
        assert_eq!(parse_xmltv_time("20261019101500 +1000"), Some(utc));
        assert_eq!(parse_xmltv_time("20261019011500 +01:00"), Some(utc));
        assert_eq!(parse_xmltv_time("20261019011500+01:00"), Some(utc));
        assert_eq!(parse_xmltv_time("20261018191500 -05:00"), Some(utc));
        assert_eq!(parse_xmltv_time("20261019011500 +01"), Some(utc));
        assert_eq!(parse_xmltv_time("20261019001500"), Some(utc));
        assert_eq!(parse_xmltv_time("202610190015"), Some(utc));
        assert_eq!(parse_xmltv_time("20261019001500 UTC"), Some(utc));
        for bad in ["20261019001500 +1é00", "20261019001500 +", "2026101900", "20261319001500", "２０２６1019001500", ""] {
            assert_eq!(parse_xmltv_time(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn programmes_keep_entities_cdata_and_prefer_desc() {
        let abc = channel("abc.au", "ABC TV");
        let xml = r#"<?xml version="1.0"?><tv>
<channel id="abc.au"><display-name>ABC</display-name></channel>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au">
  <title lang="en">Law &amp; Order</title><title lang="fr">New York, police judiciaire</title>
  <sub-title>The &#8220;Pilot&#8221;</sub-title>
  <desc>Detectives &amp; <![CDATA[lawyers <in> court]]> take   on
     a case.</desc>
</programme>
<programme start="20261019003000 +01:00" stop="20261019010000 +0000" channel="abc.au"><title>Q&amp;A</title><sub-title>Only a sub-title</sub-title></programme>
<programme start="20261019010000 +0000" stop="20261019013000 +0000" channel="abc.au"><title><![CDATA[Tom & Jerry]]></title></programme>
<programme start="20261019013000 +0000" stop="20261019020000 +0000" channel="abc.au"><title>AT&T Presents</title></programme>
</tv>"#;
        let items = read(xml, std::slice::from_ref(&abc), (at("20261018230000"), at("20261019060000")), 100);
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Q&A", "Law & Order", "Tom & Jerry", "AT&T Presents"]);
        assert_eq!(items[0].subtitle.as_deref(), Some("Only a sub-title"));
        assert_eq!(items[0].start_ms, Some(at("20261018233000")));
        assert_eq!(items[1].subtitle.as_deref(), Some("Detectives & lawyers <in> court take on a case."));
        assert_eq!(items[1].id, format!("prog:abc.au:{}", at("20261019000000")));
        assert_eq!(items[1].channel_id.as_deref(), Some("abc.au"));
        assert!(items[1].action.is_empty());
    }

    #[test]
    fn only_programmes_in_the_window_are_kept() {
        let abc = channel("abc.au", "ABC TV");
        let xml = r#"<tv>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>Over</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="abc.au"><title>On now</title></programme>
<programme start="20261019010000 +0000" stop="20261019013000 +0000" channel="abc.au"><title>Next</title></programme>
<programme start="20261019070000 +0000" stop="20261019073000 +0000" channel="abc.au"><title>Tomorrow</title></programme>
<programme start="20261019013000 +0000" stop="20261019020000 +0000" channel="other"><title>Elsewhere</title></programme>
<programme start="20261019013000 +0000" channel="abc.au"><title>No stop</title></programme>
</tv>"#;
        let items = read(xml, std::slice::from_ref(&abc), (at("20261019004500"), at("20261019064500")), 100);
        assert_eq!(items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["On now", "Next"]);
    }

    #[test]
    fn guide_ids_that_differ_are_matched_by_display_name() {
        let abc = channel("abc.au", "ABC TV");
        let xml = r#"<tv><channel id="guide-7"><display-name>ABC TV (1080p)</display-name></channel>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="guide-7"><title>Matched</title></programme></tv>"#;
        let channels = [abc];
        let mut guide = Guide::new(&channels, (at("20261018230000"), at("20261019060000")), 100);
        read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
        assert_eq!(guide.aliases.len(), 1);
        let items = guide.into_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].channel_id.as_deref(), Some("abc.au"));
    }

    #[test]
    fn the_guide_finds_a_channel_by_tvg_name_or_its_id_in_another_case() {
        let m3u = "#EXTINF:-1 tvg-name=\"BBC One\",UK: BBC One HD\nhttp://s/1\n#EXTINF:-1 tvg-id=\"ITV1.uk\",ITV\nhttp://s/2\n";
        let (chans, _) = parse_m3u(m3u, None, 10);
        let xml = r#"<tv><channel id="bbc1"><display-name>BBC One</display-name></channel><channel id="itv1.uk"><display-name>ITV1</display-name></channel>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="bbc1"><title>News</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="itv1.uk"><title>Quiz</title></programme></tv>"#;
        let mut guide = Guide::new(&chans, (at("20261018230000"), at("20261019060000")), 100);
        read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
        let titles: Vec<String> = guide.into_items().into_iter().map(|i| i.title).collect();
        assert_eq!(titles, ["News", "Quiz"]);
    }

    #[test]
    fn a_guide_without_channel_elements_finds_an_id_in_another_case() {
        let channels = [channel("ITV1.uk", "ITV"), channel("bbc1.uk", "BBC One")];
        let xml = r#"<tv><programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="itv1.uk"><title>Quiz</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="itv1.uk"><title>Quiz again</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="BBC1.UK"><title>News</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="Other.uk"><title>Elsewhere</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="Other.uk"><title>Elsewhere again</title></programme></tv>"#;
        let mut guide = Guide::new(&channels, (at("20261018230000"), at("20261019060000")), 100);
        read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap();
        assert_eq!((guide.seen, guide.matched), (5, 3));
        let mut found: Vec<(String, String)> = guide.into_items().into_iter().map(|i| (i.channel_id.unwrap(), i.title)).collect();
        found.sort();
        let want = [("ITV1.uk", "Quiz"), ("ITV1.uk", "Quiz again"), ("bbc1.uk", "News")];
        assert_eq!(found, want.map(|(c, t)| (c.to_string(), t.to_string())));
    }

    #[test]
    fn channels_sharing_a_tvg_id_both_get_the_guide() {
        let m3u = "#EXTINF:-1 tvg-id=\"abc.au\",ABC\nhttp://s/sd\n#EXTINF:-1 tvg-id=\"abc.au\",ABC HD\nhttp://s/hd\n";
        let (chans, _) = parse_m3u(m3u, None, 10);
        let xml = r#"<tv><programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>News</title></programme>
<programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>News again</title></programme></tv>"#;
        let items = read(xml, &chans, (at("20261018230000"), at("20261019060000")), 100);
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        let start = at("20261019000000");
        assert_eq!(ids, [format!("prog:abc.au:{start}"), format!("prog:abc.au~2:{start}")]);
        assert_eq!(items[0].title, "News");
    }

    /// A guide written channel by channel, as most are, with far more than fits.
    fn big_guide(channels: usize, per_channel: usize) -> String {
        let mut xml = String::from("<tv>\n");
        let base = at("20261019000000");
        for c in 0..channels {
            for p in 0..per_channel {
                let start = base + p as i64 * HOUR / 2;
                let stamp = |ms: i64| {
                    let mins = (ms - base) / 60_000;
                    format!("20261019{:02}{:02}00 +0000", mins / 60, mins % 60)
                };
                xml.push_str(&format!("<programme start=\"{}\" stop=\"{}\" channel=\"c{c}\"><title>P{p}</title><desc>About programme {p}.</desc></programme>\n", stamp(start), stamp(start + HOUR / 2)));
            }
        }
        xml.push_str("</tv>\n");
        xml
    }

    #[test]
    fn the_budget_is_spread_over_every_channel_by_start_time() {
        let channels: Vec<Channel> = (0..50).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
        let xml = big_guide(50, 40);
        let items = read(&xml, &channels, (at("20261019000000"), at("20261019235900")), 120);
        assert_eq!(items.len(), 120);
        let expected = [at("20261019000000"), at("20261019003000"), at("20261019010000")];
        for c in &channels {
            let starts: Vec<i64> = items.iter().filter(|i| i.channel_id.as_deref() == Some(&c.id)).map(|i| i.start_ms.unwrap()).collect();
            assert!(starts == expected[..2] || starts == expected, "{}: {starts:?}", c.id);
        }
        let mut uneven = Guide::new(&channels, (at("20261019000000"), at("20261019235900")), 1000);
        read_guide(xml.as_bytes(), &mut uneven, MAX_GUIDE_BYTES).unwrap();
        assert!(uneven.stored <= 2 * 1000 + 50 + 256);
        assert_eq!(uneven.into_items().len(), 1000);
    }

    #[test]
    fn gzipped_guides_are_read_as_they_unpack() {
        let channels: Vec<Channel> = (0..5).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
        let xml = big_guide(5, 40);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(xml.as_bytes()).unwrap();
        let gz = gz.finish().unwrap();
        let window = (at("20261019000000"), at("20261019235900"));
        let mut guide = Guide::new(&channels, window, 1000);
        read_guide(&gz, &mut guide, MAX_GUIDE_BYTES).unwrap();
        assert_eq!(guide.into_items().len(), 200);

        let mut capped = Guide::new(&channels, window, 1000);
        let err = read_guide(&gz, &mut capped, xml.len() / 2).unwrap_err();
        assert!(err.contains("unpacks to more than"), "{err}");
        let kept = capped.into_items().len();
        assert!(kept > 50 && kept < 200, "{kept}");

        let mut broken = Guide::new(&channels, window, 1000);
        assert!(read_guide(&gz[..gz.len() / 2], &mut broken, MAX_GUIDE_BYTES).is_err());
        assert!(!broken.into_items().is_empty());
    }

    #[test]
    fn reading_stops_at_the_deadline_with_what_came_before() {
        let channels: Vec<Channel> = (0..50).map(|c| channel(&format!("c{c}"), &format!("Channel {c}"))).collect();
        let mut guide = Guide::new(&channels, (at("20261019000000"), at("20261019235900")), 500);
        guide.deadline_ms = -1;
        let err = read_guide(big_guide(50, 40).as_bytes(), &mut guide, MAX_GUIDE_BYTES).unwrap_err();
        assert!(err.contains("seconds"), "{err}");
        assert_eq!(guide.seen, 1023);
        assert!(!guide.into_items().is_empty());
    }

    #[test]
    fn a_malformed_guide_keeps_what_came_before_the_fault() {
        let abc = channel("abc.au", "ABC TV");
        let xml = r#"<tv><programme start="20261019000000 +0000" stop="20261019003000 +0000" channel="abc.au"><title>Fine</title></programme>
<programme start="20261019003000 +0000" stop="20261019010000 +0000" channel="abc.au"><title>Cut off</title></programme><!-- never closed"#;
        let channels = [abc];
        let mut guide = Guide::new(&channels, (at("20261018230000"), at("20261019060000")), 100);
        assert!(read_guide(xml.as_bytes(), &mut guide, MAX_GUIDE_BYTES).is_err());
        assert_eq!(guide.into_items().iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Fine", "Cut off"]);
    }

    #[test]
    fn an_extgrp_line_names_the_group_until_the_next_one() {
        let m3u = "#EXTM3U\n\
            #EXTGRP:News\n\
            #EXTINF:-1,One\nhttp://s/1\n\
            #EXTINF:-1 group-title=\"Kids\",Two\nhttp://s/2\n\
            #EXTINF:-1,Three\nhttp://s/3\n\
            #EXTINF:-1,Four\n#EXTGRP:Sport\nhttp://s/4\n\
            #EXTINF:-1,Five\nhttp://s/5\n";
        let (channels, _) = parse_m3u(m3u, None, 10);
        let groups: Vec<_> = channels.iter().map(|c| (c.name.as_str(), c.group.as_deref())).collect();
        assert_eq!(groups, [("One", Some("News")), ("Two", Some("Kids")), ("Three", Some("News")), ("Four", Some("Sport")), ("Five", Some("Sport"))]);
        let (news, total) = parse_m3u(m3u, Some("news"), 10);
        assert_eq!((news.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), total), (vec!["One", "Three"], 2));
    }

    #[test]
    fn the_group_matches_in_any_case_of_any_letter() {
        let m3u = "#EXTM3U\n#EXTINF:-1 group-title=\"Événements\",One\nhttp://s/1\n#EXTINF:-1 group-title=\"Autres\",Two\nhttp://s/2\n";
        let (channels, total) = parse_m3u(m3u, Some("ÉVÉNEMENTS"), 10);
        assert_eq!((channels.len(), total), (1, 1));
        assert_eq!(channels[0].name, "One");
    }

    #[test]
    fn the_playlist_and_guide_may_take_longer_than_one_usual_fetch() {
        let tv = sdk::testing::Host::of::<Iptv>();
        tv.set("playlist_url", "http://lists.example/me.m3u")
            .set("epg_url", "http://lists.example/guide.xml")
            .answer("http://lists.example/me.m3u", "#EXTM3U\n#EXTINF:-1 tvg-id=\"one\",One\nhttp://s/1\n")
            .answer("http://lists.example/guide.xml", "<tv></tv>");
        <Iptv as sdk::Plugin>::refresh(&RefreshContext::default()).unwrap();
        let requests = tv.requests();
        assert_eq!(requests.iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), ["http://lists.example/me.m3u", "http://lists.example/guide.xml"]);
        let (playlist, guide) = (requests[0].timeout_ms, requests[1].timeout_ms);
        // Each may take longer than a usual fetch, and the playlist leaves the guide its share.
        assert!(playlist > 20_000 && playlist <= 30_000, "{playlist}");
        assert!(guide > 20_000 && guide <= 60_000, "{guide}");
    }
}
