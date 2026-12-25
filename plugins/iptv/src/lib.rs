//! IPTV plugin: an M3U playlist becomes channels in Live now and the guide; an optional XMLTV
//! feed (plain or gzipped) fills in what is on. Streams open in whatever video player the TV
//! has (`play` action).

use lounge_plugin_sdk::{self as sdk, epoch_ms, host, t, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, SettingKind, SettingSpec};
use serde::{Deserialize, Serialize};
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
/// With fewer programmes than this for each channel, much of the guide on screen is empty.
const FEW_PROGRAMMES: usize = 3;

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
                SettingSpec { key: "playlist_url".into(), label: t!("Playlist address (M3U)"), kind: SettingKind::SecretUrl, required: true, help: Some(t!("The .m3u or .m3u8 playlist your provider gave you.")), default: None, ..Default::default() },
                SettingSpec { key: "epg_url".into(), label: t!("Guide address (XMLTV)"), kind: SettingKind::SecretUrl, required: false, help: Some(t!("Leave it empty to use the guide the playlist names, or an Xtream provider's own. A plain XMLTV guide may be up to 8 MB, and one packed as a .gz file may be larger.")), default: None, ..Default::default() },
                SettingSpec { key: "group".into(), label: t!("Only this group"), kind: SettingKind::Text, required: false, help: Some(t!("Shows only the channels in this group, for very large playlists.")), default: None, ..Default::default() },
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
        let group = host::setting("group").map(|typed| typed.trim().to_string()).filter(|typed| !typed.is_empty());
        // What the channels are read from, the language of a channel with no name included.
        let read_from = sdk::sum(&[playlist_url.as_str(), group.as_deref().unwrap_or_default(), &sdk::words::language(), env!("CARGO_PKG_VERSION")].join("\n"));
        let kept = KeptPlaylist::load(&read_from);
        // Once a day the playlist is asked for whole, so a server that wrongly says nothing has
        // changed is not believed for longer.
        let lately = kept.as_ref().map(|(kept, _)| kept).filter(|kept| (0..WHOLE_EVERY_MS).contains(&(ctx.now_ms - kept.read_ms)));
        let (channels, total, named_guide) = match (playlist(&playlist_url, lately)?, kept) {
            (Fetched::Unchanged, Some((kept, channels))) => {
                sdk::info!("the playlist has not changed, so the channels read before are shown");
                (channels, kept.total, kept.guide)
            }
            (Fetched::Read { text, etag, modified }, kept) => {
                // The groups are counted only when one was typed, to find the one meant.
                let mut sizes = group.as_ref().map(|_| GroupSizes::default());
                let (mut channels, mut total) = read_m3u(&text, group.as_deref(), sdk::MAX_ITEMS, sizes.as_mut());
                let largest = sizes.map(GroupSizes::largest_first).unwrap_or_default();
                if let Some(typed) = group.as_deref().filter(|_| channels.is_empty()) {
                    // A group whose name holds what was typed is taken for the one meant, the largest first.
                    if let Some((meant, _)) = largest.iter().find(|(name, _)| name.to_lowercase().contains(&typed.to_lowercase())) {
                        sdk::info!("no group is named as typed, so the largest that holds it is shown: {meant}");
                        (channels, total) = parse_m3u(&text, Some(meant), sdk::MAX_ITEMS);
                    }
                }
                if channels.is_empty() {
                    return Err(match group {
                        Some(g) => {
                            let no_such = t!("The playlist has no channels in the group \"{group}\". Check the group's name in the plugin's settings.", group = g);
                            let names: Vec<&str> = largest.iter().take(GROUPS_NAMED).map(|(name, _)| name.as_str()).collect();
                            if names.is_empty() { no_such } else { format!("{no_such} {}", t!("The playlist's groups with the most channels are: {groups}.", groups = names.join(", "))) }
                        }
                        None => t!("The playlist has no channels. Check the playlist address in the plugin's settings."),
                    });
                }
                let guide = guide_in_header(&text);
                KeptPlaylist { from: read_from, etag, modified, read_ms: ctx.now_ms, total, guide: guide.clone(), parts: 0, sum: String::new() }.keep(&channels, kept.map(|(kept, _)| kept.sum));
                (channels, total, guide)
            }
            // The server was asked nothing that it could answer so.
            (Fetched::Unchanged, None) => return Err(playlist_error(&playlist_url, Some(304))),
        };
        // At most one of the notes below can apply to a refresh.
        let mut note = None;
        if total > channels.len() {
            sdk::warn!("the playlist has {total} channels and the TV shows the first {}; choose a group in the settings to see others", channels.len());
            // With a group chosen the count is the group's, and the note about room says what to do.
            if group.is_none() {
                note = Some(t!("The playlist has {total} channels and the TV shows the first {shown}. Choose a group in the plugin's settings to see others.", total = total, shown = channels.len()));
            }
        }
        sdk::info!("{} channels in playlist", channels.len());

        let mut items: Vec<Item> = channels.iter().map(Channel::to_item).collect();
        let budget = sdk::MAX_ITEMS - items.len();
        let epg_url = host::secret("epg_url").filter(|v| !v.trim().is_empty()).or(named_guide).or_else(|| xtream_guide(&playlist_url));
        // What the guide is made from, to tell whether one kept from before still belongs.
        let from = format!("{playlist_url}\n{}\n{}", group.as_deref().unwrap_or_default(), epg_url.as_deref().unwrap_or_default());
        match epg_url {
            Some(_) if budget == 0 => {
                sdk::warn!("the channels fill all {} places the TV keeps, so the guide is left out", sdk::MAX_ITEMS);
                sdk::no_guide_shown();
                KeptGuide::forget();
                // A playlist cut short has said already that a group is the way out.
                note = note.or_else(|| Some(t!("So many channels leave no room for the guide. Choose a group with fewer channels in the plugin's settings.")));
            }
            Some(epg_url) => match guide(&epg_url, &channels, ctx, budget) {
                Ok(read) => {
                    sdk::guide_shown_from(ctx, &from);
                    items.extend(read.schedule);
                    if read.cut_short {
                        note = Some(t!("So many channels leave room for only part of the guide. Choose a group with fewer channels in the plugin's settings."));
                    } else if read.matched_none {
                        note = Some(t!("The guide names none of the playlist's channels, so they show without it."));
                    }
                }
                // A guide too large stays so, and keeping the last one would hold the channels back with it.
                Err(e) if e == host::TOO_LARGE => {
                    sdk::warn!("the guide is too large to read, showing the channels without it");
                    sdk::no_guide_shown();
                    note = Some(too_large_guide(&epg_url));
                }
                Err(e) if sdk::last_guide_still_showing_from(ctx, &from) => {
                    sdk::warn!("guide unavailable: {e}");
                    return Err(sdk::GUIDE_KEPT.into());
                }
                Err(e) => {
                    sdk::warn!("guide unavailable, showing the channels without it: {e}");
                    sdk::no_guide_shown();
                    note = Some(t!("The guide didn't come through, so the channels show without it."));
                }
            },
            None => {
                sdk::no_guide_shown();
                KeptGuide::forget();
            }
        }
        sdk::note(note.as_deref());
        Ok(items)
    }
}

sdk::export_plugin!(Iptv);

/// What asking for the playlist brought: its text, with what its server calls this version of
/// it, or word that it is the version kept.
enum Fetched {
    Read { text: String, etag: Option<String>, modified: Option<String> },
    Unchanged,
}

/// The longest name of a version that is kept and sent back.
const VERSION_CHARS: usize = 512;

/// Where the playlist last read is kept, and its channels in as many parts as they need.
const PLAYLIST_KEY: &str = "playlist";
const CHANNELS_KEY: &str = "playlist_channels";
const PART_BYTES: usize = 250_000;
const MOST_PARTS: usize = 8;
/// How long a server is believed that the playlist has not changed.
const WHOLE_EVERY_MS: i64 = 24 * 3_600_000;

/// Where the guide last read is kept, and its programmes in as many parts as they need.
const GUIDE_KEY: &str = "guide";
const PROGRAMMES_KEY: &str = "guide_programmes";
/// How long a server is believed that the guide has not changed. A guide to keep is read this
/// much further than the window, so what is kept still fills the window to the last.
const GUIDE_KEPT_FOR_MS: i64 = 12 * 3_600_000;
/// The most programmes read from a guide to keep, and the most channels a guide is kept for.
const MOST_KEPT_PROGRAMMES: usize = 3 * sdk::MAX_ITEMS;
const MOST_KEPT_CHANNELS: usize = 150;
/// How many times running a guide may have changed when asked about before it is no longer kept.
const MOST_CHANGES: u32 = 3;
/// How long a guide that keeping did not serve is read for the window alone.
const ALONE_FOR_MS: i64 = 24 * 3_600_000;

/// One channel's programmes as the guide gave them, the earliest first.
#[derive(Serialize, Deserialize)]
struct KeptList {
    /// The channel's place in the playlist.
    channel: usize,
    /// Whether the guide may have had later programmes for the channel than these.
    more: bool,
    /// Each programme's start, end, title and description.
    programmes: Vec<(i64, i64, String, Option<String>)>,
}

/// The guide as it was last read, kept when its server names a version of it, so that the next
/// refresh can ask only whether it has changed.
#[derive(Serialize, Deserialize)]
struct KeptGuide {
    /// A sum of the guide's address, the channels and the plugin version it was read with.
    from: String,
    etag: Option<String>,
    modified: Option<String>,
    read_ms: i64,
    /// The time up to which programmes were read.
    until_ms: i64,
    matched_none: bool,
    /// How many times running the server had another version when asked about the one kept.
    changed: u32,
    /// Until when the guide is read for the window alone and nothing of it is kept.
    alone_until_ms: i64,
    /// How many keys the programmes are under, and a sum of them as they were written.
    parts: usize,
    sum: String,
}

impl KeptGuide {
    fn stored() -> Option<KeptGuide> {
        host::kv_get(GUIDE_KEY).and_then(|v| serde_json::from_slice(&v).ok())
    }

    /// The guide kept for what `from` sums, with its programmes, when both are whole.
    fn load(from: &str) -> Option<(KeptGuide, Vec<KeptList>)> {
        let kept = KeptGuide::stored().filter(|kept| kept.from == from && kept.parts <= MOST_PARTS)?;
        let mut json = Vec::new();
        for n in 0..kept.parts {
            json.extend_from_slice(&host::kv_get(&format!("{PROGRAMMES_KEY}_{n}"))?);
        }
        let json = String::from_utf8(json).ok().filter(|json| sdk::sum(json) == kept.sum)?;
        let lists = serde_json::from_str(&json).ok()?;
        Some((kept, lists))
    }

    /// Keeps this with `lists` and says so, or keeps nothing when they are more than the store
    /// should hold. The programmes are written before this, so a write that is cut off leaves a
    /// sum that does not fit.
    fn keep(mut self, lists: &[KeptList]) -> bool {
        let json = serde_json::to_string(lists).unwrap_or_default();
        if json.is_empty() || json.len() > PART_BYTES * MOST_PARTS {
            return false;
        }
        let before = KeptGuide::stored().map_or(0, |kept| kept.parts.min(MOST_PARTS));
        let parts: Vec<&[u8]> = json.as_bytes().chunks(PART_BYTES).collect();
        for (n, part) in parts.iter().enumerate() {
            host::kv_set(&format!("{PROGRAMMES_KEY}_{n}"), part);
        }
        for n in parts.len()..before {
            host::kv_delete(&format!("{PROGRAMMES_KEY}_{n}"));
        }
        (self.parts, self.sum) = (parts.len(), sdk::sum(&json));
        self.write();
        true
    }

    fn write(&self) {
        host::kv_set(GUIDE_KEY, serde_json::to_string(self).unwrap_or_default().as_bytes());
    }

    /// Notes that the guide read from `from` is read for the window alone for a day from `now_ms`,
    /// and lets go of what was kept of it.
    fn alone(from: String, now_ms: i64) {
        KeptGuide::forget();
        KeptGuide { from, etag: None, modified: None, read_ms: now_ms, until_ms: now_ms, matched_none: false, changed: 0, alone_until_ms: now_ms + ALONE_FOR_MS, parts: 0, sum: String::new() }.write();
    }

    /// Whether the guide read from `from` is one noted to be read for the window alone for now.
    fn is_alone(from: &str, now_ms: i64) -> bool {
        KeptGuide::stored().is_some_and(|kept| kept.from == from && (1..=ALONE_FOR_MS).contains(&(kept.alone_until_ms - now_ms)))
    }

    /// Lets go of a guide kept before, where there is one.
    fn forget() {
        let Some(kept) = KeptGuide::stored() else { return };
        host::kv_delete(GUIDE_KEY);
        for n in 0..kept.parts.min(MOST_PARTS) {
            host::kv_delete(&format!("{PROGRAMMES_KEY}_{n}"));
        }
    }
}

/// The schedule `lists` give for `window`, in at most `budget` items, and whether it is all a
/// whole read of the guide would show. It is not where a channel whose list may have had more
/// is given every programme the list has for the window.
fn fitted(lists: &[KeptList], channels: &[Channel], window: (i64, i64), budget: usize) -> (Vec<Item>, bool) {
    let in_window = |list: &KeptList| list.programmes.iter().filter(|p| p.1 > window.0 && p.0 < window.1).count();
    let mut items = Vec::new();
    for list in lists {
        let Some(channel) = channels.get(list.channel) else { return (Vec::new(), false) };
        let programmes = list.programmes.iter().filter(|p| p.1 > window.0 && p.0 < window.1);
        items.extend(programmes.map(|(start_ms, end_ms, title, description)| Programme { title: title.clone(), description: description.clone(), start_ms: *start_ms, end_ms: *end_ms, open: false }.to_item(channel)));
    }
    let schedule = sdk::fit_schedule(items, budget);
    let mut given: HashMap<&str, usize> = HashMap::new();
    for item in &schedule {
        *given.entry(item.channel_id.as_deref().unwrap_or_default()).or_default() += 1;
    }
    let whole = lists.iter().filter(|list| list.more).all(|list| {
        // A list that reaches past the window has all the window's programmes.
        let past = list.programmes.last().is_some_and(|last| last.0 >= window.1);
        past || given.get(channels[list.channel].id.as_str()).copied().unwrap_or(0) < in_window(list)
    });
    (schedule, whole)
}

/// The playlist as it was last read, kept when its server names a version of it, so that the
/// next refresh can ask only whether it has changed.
#[derive(Serialize, Deserialize)]
struct KeptPlaylist {
    /// A sum of the address, group, language and plugin version the channels were read with.
    from: String,
    etag: Option<String>,
    modified: Option<String>,
    /// When the playlist was last read whole.
    #[serde(default)]
    read_ms: i64,
    /// How many channels the group has, and the guide the playlist's header names.
    total: usize,
    guide: Option<String>,
    /// How many keys the channels are under, and a sum of them as they were written.
    parts: usize,
    sum: String,
}

impl KeptPlaylist {
    fn stored() -> Option<KeptPlaylist> {
        host::kv_get(PLAYLIST_KEY).and_then(|v| serde_json::from_slice(&v).ok())
    }

    /// The playlist kept for what `from` sums, with its channels, when both are whole.
    fn load(from: &str) -> Option<(KeptPlaylist, Vec<Channel>)> {
        let kept = KeptPlaylist::stored().filter(|kept| kept.from == from && kept.parts <= MOST_PARTS)?;
        let mut json = Vec::new();
        for n in 0..kept.parts {
            json.extend_from_slice(&host::kv_get(&format!("{CHANNELS_KEY}_{n}"))?);
        }
        let json = String::from_utf8(json).ok().filter(|json| sdk::sum(json) == kept.sum)?;
        let channels: Vec<Channel> = serde_json::from_str(&json).ok()?;
        Some((kept, channels))
    }

    /// Keeps this with `channels`, or keeps nothing when the server named no version or the
    /// channels are more than the store should hold. Channels with the sum of those `whole` in
    /// the store are not written again. They are written before this, so a write that is cut
    /// off leaves a sum that does not fit.
    fn keep(mut self, channels: &[Channel], whole: Option<String>) {
        let before = KeptPlaylist::stored().map_or(0, |kept| kept.parts.min(MOST_PARTS));
        let json = serde_json::to_string(channels).unwrap_or_default();
        let fits = !json.is_empty() && json.len() <= PART_BYTES * MOST_PARTS;
        let parts: Vec<&[u8]> = if fits && (self.etag.is_some() || self.modified.is_some()) { json.as_bytes().chunks(PART_BYTES).collect() } else { Vec::new() };
        (self.parts, self.sum) = (parts.len(), sdk::sum(&json));
        if parts.is_empty() || whole.as_deref() != Some(self.sum.as_str()) {
            for (n, part) in parts.iter().enumerate() {
                host::kv_set(&format!("{CHANNELS_KEY}_{n}"), part);
            }
            for n in parts.len()..before {
                host::kv_delete(&format!("{CHANNELS_KEY}_{n}"));
            }
        }
        if parts.is_empty() {
            host::kv_delete(PLAYLIST_KEY);
            return;
        }
        host::kv_set(PLAYLIST_KEY, serde_json::to_string(&self).unwrap_or_default().as_bytes());
    }
}

/// Downloads the playlist as text, or learns that it is still the one `kept`. A failure names
/// the playlist's server and what to check, and its cause goes to the log.
fn playlist(url: &str, kept: Option<&KeptPlaylist>) -> Result<Fetched, String> {
    let mut request = HttpRequest { timeout_ms: PLAYLIST_FETCH_MS, ..HttpRequest::get(url) };
    if let Some(etag) = kept.and_then(|kept| kept.etag.as_deref()) {
        request = request.header("If-None-Match", etag);
    }
    if let Some(modified) = kept.and_then(|kept| kept.modified.as_deref()) {
        request = request.header("If-Modified-Since", modified);
    }
    let r = host::fetch(&request).map_err(|e| {
        sdk::warn!("{}", servers_only(&e, url));
        if e == host::TOO_LARGE {
            too_large_playlist()
        } else if host::is_untrusted(&e) {
            sdk::untrusted(&server_of(url))
        } else {
            playlist_error(url, None)
        }
    })?;
    if r.status == 304 && kept.is_some() {
        return Ok(Fetched::Unchanged);
    }
    if !r.ok() {
        return Err(playlist_error(url, Some(r.status)));
    }
    let version = |name: &str| r.header(name).map(str::trim).filter(|v| !v.is_empty() && v.len() <= VERSION_CHARS).map(str::to_string);
    let (etag, modified) = (version("etag"), version("last-modified"));
    let text = if r.body_base64.is_some() { String::from_utf8_lossy(&sdk::body_bytes(r)).into_owned() } else { r.body };
    Ok(Fetched::Read { text, etag, modified })
}

fn too_large_playlist() -> String {
    t!("The playlist is larger than the 8 MB a plugin may read. Ask your provider for a smaller one, such as live channels only.")
}

/// What the plugin's page says of a guide at `url` that is too large to read. Only a guide that
/// is not packed can be asked for as a .gz file instead.
fn too_large_guide(url: &str) -> String {
    if url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase().ends_with(".gz") {
        t!("The guide is larger than the 8 MB a plugin may read, so the channels show without it. Ask your provider for a smaller guide, such as one that covers fewer days.")
    } else {
        t!("The guide is larger than the 8 MB a plugin may read, so the channels show without it. A guide packed as a .gz file may be larger: if your provider has one, put its address in the plugin's settings.")
    }
}

/// The error for a playlist that did not arrive, with the server's HTTP `status` if it answered.
fn playlist_error(url: &str, status: Option<u16>) -> String {
    let host = server_of(url);
    match status {
        Some(status) => t!("The playlist server at {host} answered with error {status}. Check the playlist address, then try again.", host = host, status = status),
        None => t!("The playlist server didn't answer at {host}. Check the playlist address, then try again.", host = host),
    }
}

/// The host and port of a playlist's address, since the rest of it holds the account.
fn server_of(url: &str) -> String {
    sdk::address(url).split(['/', '?']).next().unwrap_or_default().to_string()
}

/// `text` with every address in it cut to its server. The rest of a provider's address can hold
/// the account, and a redirect may have changed it from the one in the settings. The address
/// `asked` for is cut first, since one typed with a space in it does not end where others do.
fn servers_only(text: &str, asked: &str) -> String {
    let asked = sdk::redact_url(asked.trim());
    let asked = asked.strip_suffix("?…").unwrap_or(&asked);
    let server = asked.find("://").map_or(asked.len(), |at| asked[at + 3..].find('/').map_or(asked.len(), |slash| at + 3 + slash));
    let text = if server < asked.len() { text.replace(asked, &asked[..server]) } else { text.to_string() };
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("://") {
        let after = &rest[at + 3..];
        let word = &after[..after.find(char::is_whitespace).unwrap_or(after.len())];
        // A sentence's own full stop or colon after the address stays.
        let address = word.trim_end_matches(['.', ':', ',', ';', ')']);
        let authority = &address[..address.find(['/', '?', '#']).unwrap_or(address.len())];
        out.push_str(&rest[..at + 3]);
        out.push_str(authority.rsplit('@').next().unwrap_or_default());
        out.push_str(&word[address.len()..]);
        rest = &after[word.len()..];
    }
    out.push_str(rest);
    out
}

/// How many of a playlist's groups an error names.
const GROUPS_NAMED: usize = 5;

/// How many channels each of a playlist's groups has. Names that differ only in case are one
/// group, under the name seen first.
#[derive(Default)]
pub struct GroupSizes(HashMap<String, (String, usize)>);

impl GroupSizes {
    fn count(&mut self, group: &str) {
        self.0.entry(group.to_lowercase()).or_insert_with(|| (group.to_string(), 0)).1 += 1;
    }

    /// The groups and their sizes, the largest first.
    pub fn largest_first(self) -> Vec<(String, usize)> {
        let mut groups: Vec<(String, usize)> = self.0.into_values().collect();
        groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        groups
    }
}

/// A guide as read: what fits of it, whether that leaves much of it empty, and whether it had
/// programmes and none of them for a channel of the playlist.
struct GuideRead {
    schedule: Vec<Item>,
    cut_short: bool,
    matched_none: bool,
}

impl GuideRead {
    fn of(schedule: Vec<Item>, budget: usize, matched_none: bool) -> GuideRead {
        let shown: HashSet<&str> = schedule.iter().filter_map(|it| it.channel_id.as_deref()).collect();
        let cut_short = schedule.len() >= budget && schedule.len() < FEW_PROGRAMMES * shown.len();
        GuideRead { schedule, cut_short, matched_none }
    }
}

/// Reads `bytes` into a guide of `channels` for `window`, with room for `places` programmes. A
/// guide that stops at a fault keeps what came before it, and says so with false.
fn read_into<'a>(bytes: &[u8], channels: &'a [Channel], window: (i64, i64), places: usize) -> Result<(Guide<'a>, bool), String> {
    let mut guide = Guide::new(channels, window, places);
    guide.deadline_ms = host::now_ms() + GUIDE_MS;
    let outcome = read_guide(bytes, &mut guide, MAX_GUIDE_BYTES);
    if let Err(e) = &outcome {
        if guide.stored == 0 {
            return Err(e.clone());
        }
        sdk::warn!("the guide stopped early ({e}); keeping what came before");
    }
    if guide.seen > 0 && guide.matched == 0 {
        sdk::warn!("no guide channel ids match the playlist's tvg-id values or names");
    }
    Ok((guide, outcome.is_ok()))
}

/// Fetches the guide and reads it as it unpacks, keeping only what fits in `budget` items. A
/// guide whose server names a version of it is kept, and for half a day the server is only
/// asked whether it has changed.
fn guide(url: &str, channels: &[Channel], ctx: &RefreshContext, budget: usize) -> Result<GuideRead, String> {
    let window = (ctx.now_ms, ctx.now_ms + i64::from(ctx.window_hours.max(1)) * 3_600_000);
    // What a kept guide was read from, for a playlist short enough to keep a guide for. Of a
    // channel only what the guide is matched by counts, so a stream address that is another
    // at every asking does not make another guide of it.
    let matched_by = |c: &Channel| serde_json::to_string(&(&c.id, &c.tvg_id, &c.name, &c.tvg_name, &c.group)).unwrap_or_default();
    let from = (channels.len() <= MOST_KEPT_CHANNELS).then(|| sdk::sum(&[url, &channels.iter().map(matched_by).collect::<Vec<_>>().join("\n"), env!("CARGO_PKG_VERSION")].join("\n")));
    let alone = from.as_deref().is_some_and(|from| KeptGuide::is_alone(from, ctx.now_ms));
    let from = from.filter(|_| !alone);
    // A kept guide is asked about only while it is believed and has all the window would show.
    let kept = from.as_deref().and_then(KeptGuide::load).filter(|(kept, _)| (0..GUIDE_KEPT_FOR_MS).contains(&(ctx.now_ms - kept.read_ms)) && window.1 <= kept.until_ms);
    let kept = kept.and_then(|(kept, lists)| match fitted(&lists, channels, window, budget) {
        (schedule, true) => Some((kept, schedule)),
        _ => None,
    });
    let mut request = HttpRequest { timeout_ms: GUIDE_FETCH_MS, ..HttpRequest::get(url) };
    if let Some(etag) = kept.as_ref().and_then(|(kept, _)| kept.etag.as_deref()) {
        request = request.header("If-None-Match", etag);
    }
    if let Some(modified) = kept.as_ref().and_then(|(kept, _)| kept.modified.as_deref()) {
        request = request.header("If-Modified-Since", modified);
    }
    let response = host::fetch(&request).map_err(|e| servers_only(&e, url))?;
    let version = |name: &str| response.header(name).map(str::trim).filter(|v| !v.is_empty() && v.len() <= VERSION_CHARS).map(str::to_string);
    let (etag, modified) = (version("etag"), version("last-modified"));
    // A server that sends the version asked about all the same has said as much as one that says it is unchanged.
    let again = |kept: &KeptGuide| response.ok() && (etag.is_some() || modified.is_some()) && (&kept.etag, &kept.modified) == (&etag, &modified);
    // How many times running the guide has changed when asked about, this time counted.
    let mut changed = 0;
    if let Some((mut kept, schedule)) = kept {
        if response.status == 304 || again(&kept) {
            sdk::info!("the guide has not changed, so the programmes read before are shown");
            if kept.changed > 0 {
                kept.changed = 0;
                kept.write();
            }
            return Ok(GuideRead::of(schedule, budget, kept.matched_none));
        }
        changed = kept.changed + 1;
    }
    if !response.ok() {
        return Err(format!("the guide answered with error {}", response.status));
    }
    let bytes = sdk::body_bytes(response);
    if let Some(from) = from.filter(|_| etag.is_some() || modified.is_some()) {
        let until_ms = window.1 + GUIDE_KEPT_FOR_MS;
        let (guide, whole) = read_into(&bytes, channels, (window.0, until_ms), MOST_KEPT_PROGRAMMES)?;
        let (matched_none, seen, aliases) = (guide.seen > 0 && guide.matched == 0, guide.seen, guide.aliases.len());
        let (lists, same) = guide.into_lists(window.1 - window.0);
        let (schedule, all) = fitted(&lists, channels, window, budget);
        if whole && same && all {
            drop(bytes);
            let kept = KeptGuide { from: from.clone(), etag, modified, read_ms: ctx.now_ms, until_ms, matched_none, changed, alone_until_ms: 0, parts: 0, sum: String::new() };
            // A guide that changes at every asking, or is more than the store should hold, is not worth reading this far ahead.
            if changed >= MOST_CHANGES || !kept.keep(&lists) {
                KeptGuide::alone(from, ctx.now_ms);
            }
            sdk::info!("{} of {seen} guide programmes fit, for {} channels ({aliases} guide channels matched by name)", schedule.len(), channels.len());
            return Ok(GuideRead::of(schedule, budget, matched_none));
        }
        // A guide that kept lists cannot answer for is read for the window alone, now and for a day.
        KeptGuide::alone(from, ctx.now_ms);
    } else if !alone {
        KeptGuide::forget();
    }
    let (guide, _) = read_into(&bytes, channels, window, budget)?;
    drop(bytes);
    let (matched_none, seen, aliases) = (guide.seen > 0 && guide.matched == 0, guide.seen, guide.aliases.len());
    let schedule = guide.into_items();
    sdk::info!("{} of {seen} guide programmes fit, for {} channels ({aliases} guide channels matched by name)", schedule.len(), channels.len());
    Ok(GuideRead::of(schedule, budget, matched_none))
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    let (base, query) = playlist_url.trim().split_once("/get.php?")?;
    let param = |name: &str| query.split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='));
    Some(format!("{base}/xmltv.php?username={}&password={}", param("username")?, param("password")?))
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
    read_m3u(text, only_group, limit, None)
}

/// [`parse_m3u`], which also counts every group's channels into `sizes` when given.
fn read_m3u(text: &str, only_group: Option<&str>, limit: usize, mut sizes: Option<&mut GroupSizes>) -> (Vec<Channel>, usize) {
    let mut out = Vec::new();
    let mut used = HashSet::new();
    let mut next = HashMap::new();
    let mut total = 0;
    let mut pending: Option<(HashMap<String, String>, String)> = None;
    let mut options: BTreeMap<String, String> = BTreeMap::new();
    let mut index = 0usize;
    let mut extgrp: Option<String> = None;
    let only_group = only_group.map(|group| group.trim().to_lowercase());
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
            let group = attrs.get("group-title").map(|g| g.trim().to_string()).filter(|g| !g.is_empty()).or_else(|| extgrp.clone());
            if let (Some(sizes), Some(group)) = (sizes.as_deref_mut(), group.as_deref()) {
                sizes.count(group);
            }
            if only_group.as_deref().is_some_and(|want| !group.as_deref().is_some_and(|g| g.to_lowercase() == want)) {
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

/// A channel's name after any brackets it starts with, and the place the first of them names:
/// "[UK] BBC One" is "BBC One" in "uk". A name without such brackets comes back whole, with none.
fn split_place(name: &str) -> (&str, Option<String>) {
    let (mut rest, mut place) = (name.trim_start(), None);
    loop {
        let close = match rest.chars().next() {
            Some('[') => ']',
            Some('(') => ')',
            _ => return (rest, place),
        };
        let Some((inside, after)) = rest[1..].split_once(close) else { return (rest, place) };
        rest = after.trim_start();
        // Brackets that name no place still set the name apart from one written without any.
        place = place.filter(|p: &String| !p.is_empty()).or_else(|| Some(place_in(inside)));
    }
}

/// The country, or other origin, that `text` stands for, or nothing for a word on quality.
fn place_in(text: &str) -> String {
    let word: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    match word.as_str() {
        "sd" | "hd" | "fhd" | "uhd" | "4k" | "vip" | "tv" | "en" => String::new(),
        "gb" => "uk".into(),
        "usa" => "us".into(),
        _ => word,
    }
}

/// The country a guide gives a channel: the code at the end of its name, as in "Gold (UK)", or
/// at the end of its id, as in "Gold.uk" and "Gold.us2".
fn country_of(guide_id: &str, display_name: &str) -> String {
    let in_name = display_name.split(['(', '[']).nth(1).map(place_in);
    let id = guide_id.split('@').next().unwrap_or_default();
    let in_id = id.rsplit_once('.').map(|(_, end)| place_in(end.trim_end_matches(|c: char| c.is_ascii_digit())));
    [in_name, in_id].into_iter().flatten().find(|code| code.len() == 2 && code.chars().all(char::is_alphabetic)).unwrap_or_default()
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
    /// The stop the guide gave it, which for one with none is no end at all.
    fn stop(&self) -> i64 {
        if self.open { OPEN_END } else { self.end_ms }
    }

    /// Whether a programme that started with this one and stops at `stop` may be on when this
    /// one is over: it stops later, or only one of the two says when it stops.
    fn outlasted_by(&self, stop: i64) -> bool {
        self.open != (stop == OPEN_END) || stop > self.stop()
    }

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
    /// Names written after a place in brackets, each with the places and their buckets.
    by_place: FastMap<String, Vec<(String, usize)>>,
    /// Guide channel ids in lower case, for guides that write them differently.
    by_folded_id: FastMap<String, usize>,
    /// Guide channel ids that match no tvg-id exactly, matched to a bucket by its id in another
    /// case or by display name; true for a match by name.
    aliases: FastMap<String, (usize, bool)>,
    /// Buckets whose own id the guide has, which take nothing by name.
    own_id: Vec<bool>,
    /// Buckets that show another's programmes when they get none themselves: the channel written
    /// without a place, and the one with the place the guide gives it.
    followers: Vec<(usize, usize)>,
    /// Playlist entries with no tvg-id that are written as an earlier entry is, each with that
    /// earlier entry, as indices into `channels`.
    repeats: Vec<(usize, usize)>,
    /// Programme channel ids found to match no playlist channel.
    unmatched: FastSet<String>,
    /// Indices into `channels` for each bucket; several when a tvg-id repeats.
    buckets: Vec<Vec<usize>>,
    programmes: Vec<Vec<Programme>>,
    stored: usize,
    /// How many programmes a bucket can still use, known after the first trim.
    keep: usize,
    /// Buckets that had more programmes than they could use, so the later ones were let go.
    cut: Vec<bool>,
    /// Whether two programmes of one bucket started together and the one let go ran on after
    /// the one kept, or only one of the two had a stop. A guide read once the one kept is over
    /// would show the other.
    outlasted: bool,
    /// Whether a programme with no stop that started before the window was let go on account
    /// of one with a stop. One with no stop ends where the next begins, and a guide read once
    /// that next one is over does not read it, so the one before it seems to run on.
    runs_on: bool,
    /// Buckets that had programmes under their own id and under a name as well, of which the
    /// ones under the id are kept. Which there are depends on how far ahead the guide is read.
    both_ways: Vec<bool>,
    /// When reading stops, in epoch ms.
    pub deadline_ms: i64,
    window: (i64, i64),
    budget: usize,
    /// Programmes read, and how many of them belong to a playlist channel.
    pub seen: usize,
    pub matched: usize,
    /// What bytes over 127 stand for in text that is not UTF-8, or none for a guide that says
    /// it is UTF-8.
    upper: Option<Vec<char>>,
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
        let mut by_place: FastMap<String, Vec<(String, usize)>> = FastMap::default();
        let mut buckets: Vec<Vec<usize>> = Vec::new();
        // The entries written alike but for case, by name, group and tvg-name: which came first,
        // the tvg-id seen among them, and whether they carry more than one.
        let mut alike: FastMap<[String; 3], (usize, Option<String>, bool)> = FastMap::default();
        let mut repeats: Vec<(usize, [String; 3])> = Vec::new();
        let written = |text: &str| text.trim().to_lowercase();
        for (i, c) in channels.iter().enumerate() {
            let bucket = *by_id.entry(c.guide_id()).or_insert_with(|| {
                buckets.push(Vec::new());
                buckets.len() - 1
            });
            buckets[bucket].push(i);
            // An entry with no tvg-id that is written just as an earlier one is taken for the
            // same channel. One with no tvg-name says its own name by it.
            let how = [written(&c.name), written(c.group.as_deref().unwrap_or_default()), written(c.tvg_name.as_deref().unwrap_or(&c.name))];
            let (first, id, several) = alike.entry(how.clone()).or_insert((i, None, false));
            match (c.tvg_id.as_deref().map(str::to_lowercase), id.as_deref()) {
                (Some(own), Some(seen)) => *several |= own != seen,
                (Some(own), None) => *id = Some(own),
                (None, _) if *first != i => repeats.push((i, how)),
                (None, _) => {}
            }
            by_folded_id.entry(c.guide_id().to_lowercase()).or_insert(bucket);
            for (name, place) in std::iter::once(&c.name).chain(&c.tvg_name).map(|n| split_place(n)) {
                let name = normalise(name);
                match place {
                    _ if name.is_empty() => {}
                    None => {
                        by_name.entry(name).or_insert(bucket);
                    }
                    Some(place) => {
                        let places = by_place.entry(name).or_default();
                        if places.iter().all(|(p, _)| *p != place) {
                            places.push((place, bucket));
                        }
                    }
                }
            }
        }
        // Entries that carry two tvg-ids between them are not one channel, so none of them follows.
        let repeats = repeats.into_iter().filter_map(|(i, how)| alike.get(&how).filter(|(_, _, several)| !several).map(|(first, _, _)| (i, *first))).collect();
        let programmes = vec![Vec::new(); buckets.len()];
        let (own_id, cut, both_ways) = (vec![false; buckets.len()], vec![false; buckets.len()], vec![false; buckets.len()]);
        Guide { channels, by_id, by_folded_id, by_name, by_place, own_id, followers: Vec::new(), repeats, aliases: FastMap::default(), unmatched: FastSet::default(), buckets, programmes, stored: 0, keep: usize::MAX, cut, outlasted: false, runs_on: false, both_ways, deadline_ms: i64::MAX, window, budget, seen: 0, matched: 0, upper: Some(WINDOWS_1252.chars().collect()) }
    }

    fn alias(&mut self, guide_id: &str, display_name: &str) {
        if self.by_id.contains_key(guide_id) {
            return;
        }
        if let Some(&bucket) = self.by_folded_id.get(&guide_id.to_lowercase()) {
            self.aliases.entry(guide_id.to_string()).or_insert((bucket, false));
        } else if let Some(bucket) = self.named(guide_id, display_name) {
            self.aliases.entry(guide_id.to_string()).or_insert((bucket, true));
        }
    }

    /// The bucket of the playlist channel with this name: the one from the same place, then one
    /// written without a place, then the only one there is, unless the two are of different countries.
    fn named(&mut self, guide_id: &str, display_name: &str) -> Option<usize> {
        let (rest, place) = split_place(display_name);
        let name = normalise(rest);
        let plain = self.by_name.get(&name).copied();
        let Some(places) = self.by_place.get(&name) else { return plain };
        let place = place.filter(|p| !p.is_empty()).unwrap_or_else(|| country_of(guide_id, rest));
        if let Some(&(_, bucket)) = places.iter().find(|(p, _)| !p.is_empty() && *p == place) {
            if let Some(plain) = plain.filter(|plain| places.iter().all(|(_, b)| b != plain)) {
                self.followers.push((plain, bucket));
            }
            return Some(bucket);
        }
        plain.or(match places.as_slice() {
            [(p, bucket)] if p.len() != 2 || place.is_empty() => Some(*bucket),
            _ => None,
        })
    }

    /// The bucket whose guide id is `guide_id` in another case, for a guide with no `<channel>`
    /// element to alias it. The answer is kept, so each id is folded once.
    fn fold(&mut self, guide_id: &str) -> Option<usize> {
        if self.unmatched.contains(guide_id) {
            return None;
        }
        let bucket = self.by_folded_id.get(&guide_id.to_lowercase()).copied();
        if let Some(b) = bucket {
            self.aliases.insert(guide_id.to_string(), (b, false));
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
        let channel = if channel.contains(&b'&') { Cow::Owned(decode(channel, MAX_FIELD_BYTES, self.upper.as_deref())) } else { text_of(channel, self.upper.as_deref()) };
        let (bucket, by_name) = match self.by_id.get(&*channel) {
            Some(&bucket) => (bucket, false),
            None => match self.aliases.get(&*channel) {
                Some(&alias) => alias,
                None => (self.fold(&channel)?, false),
            },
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
        // An id match wins over a match by name, whichever the guide lists first.
        if by_name && self.own_id[bucket] {
            self.both_ways[bucket] = true;
            return None;
        }
        if !by_name && !self.own_id[bucket] {
            self.own_id[bucket] = true;
            self.both_ways[bucket] |= !self.programmes[bucket].is_empty();
            self.stored -= self.programmes[bucket].len();
            self.programmes[bucket].clear();
        }
        // Once a bucket holds as many earlier programmes as it can use, later ones are not read.
        // One with no stop that this one ends before the window does not count among them.
        let from = self.window.0;
        let list = &mut self.programmes[bucket];
        if list.len() >= self.keep && list.iter().filter(|p| p.start_ms <= start_ms && !(p.open && p.start_ms < start_ms && start_ms <= from)).count() >= self.keep {
            // Not kept, but it still says when the one before it ends.
            if let Some(before) = list.iter_mut().filter(|p| p.start_ms < start_ms).max_by_key(|p| p.start_ms).filter(|p| p.open) {
                before.end_ms = before.end_ms.min(start_ms);
            }
            self.cut[bucket] = true;
            return None;
        }
        Some(Pending { bucket, start_ms, end_ms, title: None, sub_title: None, desc: None })
    }

    fn add(&mut self, p: Pending) {
        let Some(title) = p.title else { return };
        if self.keep != usize::MAX
            && let Some(kept) = self.programmes[p.bucket].iter().find(|q| q.start_ms == p.start_ms)
        {
            self.outlasted |= kept.outlasted_by(p.end_ms);
            return;
        }
        // A programme with no stop ends where the next begins, so of those that begin before
        // the window opens only the latest can still be on.
        let from = self.window.0;
        if p.start_ms <= from {
            let list = &mut self.programmes[p.bucket];
            let mut after = list.iter().filter(|q| q.start_ms <= from && q.start_ms >= p.start_ms);
            if p.end_ms == OPEN_END && after.clone().next().is_some() {
                self.runs_on |= after.any(|q| !q.open);
                return;
            }
            let before = list.len();
            list.retain(|q| !(q.open && q.start_ms < p.start_ms));
            self.runs_on |= p.end_ms != OPEN_END && list.len() < before;
            self.stored -= before - list.len();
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
        let mut outlasted = self.outlasted;
        for list in &mut self.programmes {
            list.sort_by_key(|p| p.start_ms);
            list.dedup_by(|later, kept| {
                let together = later.start_ms == kept.start_ms;
                outlasted |= together && kept.outlasted_by(later.stop());
                together
            });
            for i in 0..list.len() {
                // With its successor since dropped, a programme keeps the end that one gave it.
                if let (true, Some(next)) = (list[i].open, list.get(i + 1).map(|next| next.start_ms)) {
                    list[i].end_ms = list[i].end_ms.min(next);
                }
            }
            list.retain(|p| p.end_ms > from);
        }
        self.outlasted = outlasted;
        let counts: Vec<usize> = self.programmes.iter().zip(&self.buckets).flat_map(|(list, twins)| std::iter::repeat_n(list.len(), twins.len())).collect();
        self.keep = sdk::fair_share(&counts, self.budget) + 1;
        for (list, cut) in self.programmes.iter_mut().zip(&mut self.cut) {
            *cut |= list.len() > self.keep;
            list.truncate(self.keep);
        }
        self.stored = self.programmes.iter().map(Vec::len).sum();
    }

    /// Schedule items for every playlist channel, at most `budget` of them, shared evenly.
    pub fn into_items(self) -> Vec<Item> {
        let (channels, budget) = (self.channels, self.budget);
        let mut items = Vec::new();
        for (channel, _, list) in self.lists(0).0 {
            items.extend(list.iter().map(|p| p.to_item(&channels[channel])));
        }
        sdk::fit_schedule(items, budget)
    }

    /// Every channel's programmes as they are to be kept, in the order their items go in, and
    /// whether a guide read for any `window_ms` of the time this one was read for would give
    /// the same channels the same programmes.
    fn into_lists(self, window_ms: i64) -> (Vec<KeptList>, bool) {
        let (lists, same) = self.lists(window_ms);
        let kept = lists.into_iter().map(|(channel, more, list)| KeptList { channel, more, programmes: list.into_iter().map(|p| (p.start_ms, p.end_ms, p.title, p.description)).collect() });
        (kept.collect(), same)
    }

    /// Whether the bucket's programmes leave `window_ms` or more of the time read for with none
    /// of them in it, so that a guide read for that stretch alone would find the bucket empty.
    /// A programme with no stop is taken in whenever it started, and a list that was cut may go on.
    fn leaves_empty(&self, bucket: usize, window_ms: i64) -> bool {
        let mut spans: Vec<(i64, i64)> = self.programmes[bucket].iter().map(|p| (p.start_ms, p.stop())).collect();
        spans.sort_unstable();
        let mut on_until = self.window.0;
        for (start, end) in spans {
            if start.saturating_sub(on_until) >= window_ms {
                return true;
            }
            on_until = on_until.max(end);
        }
        !self.cut[bucket] && self.window.1.saturating_sub(on_until) >= window_ms
    }

    /// The programmes of every playlist channel that has any, each with the channel's place in
    /// the playlist and whether there were later ones that were let go, in the order their items
    /// go in. With them, whether a guide read for any `window_ms` of the time this one was read
    /// for would give the same channels the same programmes. It would not where a channel has
    /// another's programmes to show for want of its own, by its name or as an entry that
    /// follows or repeats another, and its own leave such a stretch empty, nor where a
    /// programme let go for one that started with it ran on after it, nor where a channel
    /// has a programme with a stop after one without.
    fn lists(mut self, window_ms: i64) -> (Vec<(usize, bool, Vec<Programme>)>, bool) {
        let mut same = (0..self.buckets.len()).all(|bucket| !(self.both_ways[bucket] && self.leaves_empty(bucket, window_ms)));
        for (plain, bucket) in std::mem::take(&mut self.followers) {
            if self.programmes[plain].is_empty() {
                let channels = std::mem::take(&mut self.buckets[plain]);
                self.buckets[bucket].extend(channels);
            } else {
                same &= self.programmes[bucket].is_empty() || !self.leaves_empty(plain, window_ms);
            }
        }
        // A repeated entry with nothing of its own shows what the entry it repeats shows,
        // wherever that one has programmes. What the guide itself matched stands.
        let mut home = vec![0; self.channels.len()];
        for (bucket, entries) in self.buckets.iter().enumerate() {
            entries.iter().for_each(|entry| home[*entry] = bucket);
        }
        let apart: Vec<(usize, usize, usize)> = std::mem::take(&mut self.repeats).into_iter().map(|(repeat, first)| (repeat, home[repeat], home[first])).filter(|(_, from, to)| from != to && !self.programmes[*to].is_empty()).collect();
        same &= apart.iter().all(|(_, from, _)| self.programmes[*from].is_empty() || !self.leaves_empty(*from, window_ms));
        let repeats: Vec<(usize, usize)> = apart.into_iter().filter(|(_, from, _)| self.programmes[*from].is_empty()).map(|(repeat, _, to)| (repeat, to)).collect();
        // A programme with no stop is as good as any while none with a stop starts after it:
        // the last of a channel has nothing after it and is left out however the guide is read.
        let stop_after_none = |list: &Vec<Programme>| {
            let first_open = list.iter().filter(|p| p.open).map(|p| p.start_ms).min();
            first_open.is_some_and(|open| list.iter().any(|p| !p.open && p.start_ms > open))
        };
        same &= !self.runs_on && !self.programmes.iter().any(stop_after_none);
        self.trim();
        same &= !self.outlasted;
        // A last programme with no stop has no known end, so it is left out.
        for list in &mut self.programmes {
            list.retain(|p| p.end_ms != OPEN_END);
        }
        let mut lists = Vec::new();
        for ((list, twins), cut) in self.programmes.iter().zip(&self.buckets).zip(&self.cut) {
            lists.extend(twins.iter().filter(|_| !list.is_empty()).map(|&t| (t, *cut, list.clone())));
        }
        // The repeats come after every other channel, so with fewer places than channels, each
        // channel with programmes of its own gets one first.
        for (repeat, bucket) in repeats {
            lists.push((repeat, self.cut[bucket], self.programmes[bucket].clone()));
        }
        (lists, same)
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
                            *slot = Some(clean(&decode(content, MAX_FIELD_BYTES, guide.upper.as_deref()))).filter(|v| !v.is_empty());
                        }
                    }
                    guide.add(p);
                }
                None if !is_programme => {
                    let id = Attributes(&element[..tag_end]).find(|(name, _)| *name == b"id").map(|(_, v)| decode(v, MAX_FIELD_BYTES, guide.upper.as_deref()));
                    if let Some(id) = id {
                        for (_, content) in Children(element, tag_end + 1).filter(|(name, _)| *name == b"display-name") {
                            let name = clean(&decode(content, MAX_FIELD_BYTES, guide.upper.as_deref()));
                            guide.alias(&id, &name);
                        }
                    }
                }
                None => {}
            }
            s.pos += len;
        } else {
            let declares = head.starts_with(b"<?xml");
            let tag_end = s.tag_end()?;
            if let Some((_, encoding)) = Attributes(&s.buf[s.pos..s.pos + tag_end]).find(|(name, _)| declares && *name == b"encoding") {
                guide.upper = upper_half(&String::from_utf8_lossy(encoding));
            }
            s.pos += tag_end + 1;
        }
    }
    Ok(())
}

/// What the upper half of each older encoding stands for, byte by byte.
const WINDOWS_1252: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}Ž\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}žŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const WINDOWS_1250: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const LATIN_2: &str = "\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";

/// The letters in which the Turkish encodings differ from Windows-1252, each by its byte.
const TURKISH: [(u8, char); 6] = [(0xd0, 'Ğ'), (0xdd, 'İ'), (0xde, 'Ş'), (0xf0, 'ğ'), (0xfd, 'ı'), (0xfe, 'ş')];

/// The upper half of the encoding a guide names, or none for UTF-8. A guide that says Latin-1,
/// or names one not known here, is read as Windows-1252.
fn upper_half(encoding: &str) -> Option<Vec<char>> {
    let named = encoding.to_ascii_lowercase();
    let upper = match named.as_str() {
        e if e.contains("utf-8") || e.contains("utf8") => return None,
        e if e.contains("8859-2") => LATIN_2,
        e if e.contains("1250") => WINDOWS_1250,
        _ => WINDOWS_1252,
    };
    let mut upper: Vec<char> = upper.chars().collect();
    if named.contains("8859-9") || named.contains("1254") {
        for (byte, letter) in TURKISH {
            upper[usize::from(byte) - 0x80] = letter;
        }
    }
    Some(upper)
}

/// `bytes` as text. Bytes that are not UTF-8 are read by `upper`, the upper half of an encoding
/// of one byte a character, and without one become replacement characters.
fn text_of<'a>(bytes: &'a [u8], upper: Option<&[char]>) -> Cow<'a, str> {
    match (std::str::from_utf8(bytes), upper) {
        (Ok(text), _) => Cow::Borrowed(text),
        (Err(_), Some(upper)) => Cow::Owned(bytes.iter().map(|&byte| if byte < 0x80 { byte as char } else { upper[usize::from(byte) - 0x80] }).collect()),
        (Err(_), None) => String::from_utf8_lossy(bytes),
    }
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
/// markup inside dropped. Bytes that are not UTF-8 are read as [`text_of`] reads them.
fn decode(raw: &[u8], max: usize, upper: Option<&[char]>) -> String {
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
        out.push_str(&text_of(&raw[i..next], upper));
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
            out.push_str(&text_of(&text[..cut], upper));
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
mod tests;
