//! NextPVR: channels become Live now with the guide behind them, half-watched recordings go
//! into Continue watching and the rest fill a row of recordings. The server wants a session
//! signed in with its PIN; the session is kept between refreshes, and play addresses are
//! worked out when something is selected so they always carry a live session.
use lounge_plugin_sdk::{self as sdk, host, t, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub struct NextPvr;

const SESSION_KEY: &str = "session";
const CURSOR_KEY: &str = "cursor";
const WATCHED_KEY: &str = "watched";
const LISTING_FETCHES: usize = 48;
/// When each channel's guide last came, in seconds by channel id.
const ASKED_KEY: &str = "asked";
/// When each channel's guide last failed to come, in seconds by channel id.
const FAILED_KEY: &str = "failed";
/// A channel is due again this long after its guide came, even an empty one.
const REREAD_MS: i64 = 6 * 3_600_000;
/// The guide is kept between refreshes in this many store keys, channels spread over them.
const GUIDE_KEYS: i64 = 16;
/// Set once the per-channel guide keys of earlier versions have been removed.
const GUIDE_MOVED_KEY: &str = "guide_moved";
/// How many channels' old keys that removal has reached, kept between refreshes.
const GUIDE_MOVING_KEY: &str = "guide_moving";
/// Old keys removed per refresh, well inside the host's 1,000 writes for one call.
const MOVE_DELETES: usize = 500;
/// Largest guide value written to one key, under the host's 256 KB.
const GUIDE_KEY_BYTES: usize = 240 * 1024;

impl sdk::Plugin for NextPvr {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.nextpvr".into(),
            name: "NextPVR".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Live channels, the guide and your recordings from a NextPVR server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Epg],
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![RowSpec { id: "recordings".into(), title: t!("Recordings on NextPVR"), style: RowStyle::Landscape }],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:8866")), default: None, ..Default::default() },
                // Translators: a setting and its help. Settings and General are names in NextPVR's own menus.
                SettingSpec { key: "pin".into(), label: t!("PIN"), kind: SettingKind::Password, required: false, help: Some(t!("The server's PIN from Settings, General. New installs use 0000.")), default: Some("0000".into()), ..Default::default() },
                // Translators: a setting that takes a number, and its help, which says which recordings are kept.
                SettingSpec { key: "recordings".into(), label: t!("Recordings to show"), kind: SettingKind::Number, required: false, help: Some(t!("The newest ones.")), default: Some("30".into()), min: Some(1.0), max: Some(100.0), ..Default::default() },
            ],
            homepage: Some("https://nextpvr.com".into()),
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
        let s = Server::connect()?;
        let channels: ChannelList = s.call("channel.list", "")?;
        let mut channels: Vec<Channel> = channels.channels.into_iter().filter(|c| !c.channel_name.is_empty()).collect();
        if channels.is_empty() {
            return Err(t!("NextPVR has no channels yet. Scan for channels in its settings first."));
        }
        if channels.len() > sdk::MAX_ITEMS {
            sdk::warn!("{} channels, of which the TV shows the first {}", channels.len(), sdk::MAX_ITEMS);
            channels.truncate(sdk::MAX_ITEMS);
        }
        let mut items: Vec<Item> = channels.iter().map(|c| s.channel_item(c)).collect();
        match s.call::<RecordingList>("recording.list", "&filter=ready") {
            Ok(list) => {
                let max = host::setting("recordings").and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| n.is_finite()).map_or(30, |n| n.trunc().clamp(1.0, 100.0) as usize);
                let mut recs: Vec<Recording> = list.recordings.into_iter().filter(|r| r.status.as_deref().unwrap_or("ready") == "ready").collect();
                recs.sort_by_key(|r| std::cmp::Reverse(r.start_ms()));
                recs = keep_newest(recs, max);
                let mut watched = Watched::load();
                let count = recs.len();
                for (i, r) in recs.iter().enumerate() {
                    let mut item = s.recording_item(r, (count - i) as i32);
                    item.is_new &= sdk::new_this_week(item.added_ms, ctx.now_ms);
                    if item.kind == ItemKind::Resume {
                        item.last_used_ms = watched.observe(r.id, r.playback_position.unwrap_or(0), ctx.now_ms, r.start_ms());
                    }
                    items.push(item);
                }
                watched.save();
            }
            Err(e) => sdk::warn!("recordings unavailable: {e}"),
        }
        items.truncate(sdk::MAX_ITEMS);
        let recordings = items.len() - channels.len();
        let window_end = ctx.now_ms + i64::from(ctx.window_hours.max(1)) * 3_600_000;
        let schedule = s.listings(&channels, ctx.now_ms, window_end, sdk::MAX_ITEMS - items.len());
        sdk::info!("{} channels, {} programmes, {recordings} recordings", channels.len(), schedule.len());
        items.extend(schedule);
        Ok(items)
    }

    fn resolve(action: &str) -> Result<Action, String> {
        let s = Server::connect()?;
        let unknown = || {
            sdk::warn!("unknown action {action}");
            t!("This tile is out of date. Refresh the plugin, then try again.")
        };
        let (what, rest) = action.split_once(':').ok_or_else(unknown)?;
        let (id, title) = rest.split_once('|').unwrap_or((rest, rest));
        match what {
            "live" => Ok(Action::play(format!("{}/live?channel={id}&client=lounge&sid={}", s.base, s.sid), title)),
            "rec" => {
                // A part-watched recording carries where it was left, as "id@ms".
                let (id, start) = id.split_once('@').map_or((id, None), |(id, at)| (id, at.parse::<i64>().ok()));
                let mut play = Action::play(format!("{}/live?recording={id}&client=lounge&sid={}", s.base, s.sid), title);
                play.start_ms = start;
                Ok(play)
            }
            _ => Err(unknown()),
        }
    }
}

sdk::export_plugin!(NextPvr);

struct Server {
    base: String,
    sid: String,
}

#[derive(Serialize, Deserialize)]
struct SavedSession {
    base: String,
    sid: String,
}

#[derive(Deserialize, Default)]
struct Status {
    #[serde(default)]
    stat: String,
    #[serde(default)]
    sid: Option<String>,
    #[serde(default)]
    salt: Option<String>,
    #[serde(default)]
    msg: Option<String>,
}

#[derive(Deserialize, Default)]
struct ChannelList {
    #[serde(default)]
    channels: Vec<Channel>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Channel {
    #[serde(rename = "channelId", default)]
    pub channel_id: i64,
    #[serde(rename = "channelNumber", default)]
    pub channel_number: i64,
    #[serde(rename = "channelMinor", default)]
    pub channel_minor: i64,
    #[serde(rename = "channelName", default)]
    pub channel_name: String,
    #[serde(rename = "channelIcon", default)]
    pub channel_icon: bool,
}

impl Channel {
    fn number(&self) -> String {
        if self.channel_minor > 0 { format!("{}.{}", self.channel_number, self.channel_minor) } else { self.channel_number.to_string() }
    }
}

#[derive(Deserialize, Default)]
struct ListingList {
    #[serde(default)]
    listings: Vec<Listing>,
}

#[derive(Deserialize, Serialize, Default, Clone, Debug)]
pub struct Listing {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub start: i64,
    #[serde(default)]
    pub end: i64,
    pub season: Option<i64>,
    pub episode: Option<i64>,
}

#[derive(Deserialize, Default)]
struct RecordingList {
    #[serde(default)]
    recordings: Vec<Recording>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Recording {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    pub desc: Option<String>,
    pub subtitle: Option<String>,
    pub channel: Option<String>,
    #[serde(rename = "channelId")]
    pub channel_id: Option<i64>,
    pub status: Option<String>,
    #[serde(rename = "startTime")]
    pub start_time: Option<String>,
    #[serde(rename = "startTimeTicks")]
    pub start_time_ticks: Option<i64>,
    #[serde(rename = "durationSeconds")]
    pub duration_seconds: Option<i64>,
    #[serde(rename = "playbackPosition")]
    pub playback_position: Option<i64>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
}

impl Recording {
    fn start_ms(&self) -> i64 {
        self.start_time_ticks.map(ms_from_any).or_else(|| self.start_time.as_deref().and_then(sdk::parse_iso8601)).unwrap_or(0)
    }

    /// Watched past the first minute and short of the end, so it belongs in Continue watching.
    fn in_progress(&self) -> bool {
        let position_ms = self.playback_position.map(|p| p * 1000).unwrap_or(0);
        match self.duration_seconds.map(|d| d * 1000) {
            Some(d) if d > 0 => position_ms > 60_000 && (position_ms as f64) < d as f64 * 0.95,
            _ => false,
        }
    }
}

/// Of recordings sorted newest first, every part-watched one for Continue watching and the
/// newest `max` of the rest for the row.
fn keep_newest(recs: Vec<Recording>, max: usize) -> Vec<Recording> {
    let mut finished = 0;
    recs.into_iter()
        .filter(|r| {
            r.in_progress() || {
                finished += 1;
                finished <= max
            }
        })
        .collect()
}

/// NextPVR gives times in seconds or milliseconds depending on the call; both land as milliseconds.
pub fn ms_from_any(t: i64) -> i64 {
    if t > 100_000_000_000 { t } else { t * 1000 }
}

impl Server {
    /// Reuses the saved session when the server still accepts it, otherwise signs in with the PIN.
    fn connect() -> Result<Server, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let base = host::server_setting("server", &t!("server address"))?;
        if let Some(saved) = host::kv_get_string(SESSION_KEY).and_then(|s| serde_json::from_str::<SavedSession>(&s).ok()).filter(|s| s.base == base) {
            let s = Server { base: base.clone(), sid: saved.sid };
            if s.call::<Status>("session.verify", "").map(|st| st.stat == "ok").unwrap_or(false) {
                return Ok(s);
            }
        }
        let pin = host::secret("pin").map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).unwrap_or_else(|| "0000".into());
        let init: Status = get_json(&base, "session.initiate", "&ver=1.0&device=lounge")?;
        let (sid, salt) = match (init.sid, init.salt) {
            (Some(sid), Some(salt)) => (sid, salt),
            _ => return Err(t!("NextPVR at {address} didn't start a session. Check the server, then try again.", address = sdk::address(&base))),
        };
        let digest = md5_hex(&format!(":{}:{salt}", md5_hex(&pin)));
        let login: Status = get_json(&base, "session.login", &format!("&sid={sid}&md5={digest}"))?;
        if login.stat != "ok" {
            if let Some(m) = login.msg {
                sdk::warn!("session.login: {m}");
            }
            return Err(t!("NextPVR rejected the PIN. Check it in the plugin's settings."));
        }
        host::kv_set(SESSION_KEY, serde_json::to_string(&SavedSession { base: base.clone(), sid: sid.clone() }).unwrap_or_default().as_bytes());
        Ok(Server { base, sid })
    }

    fn call<T: serde::de::DeserializeOwned>(&self, method: &str, params: &str) -> Result<T, String> {
        get_json(&self.base, method, &format!("&sid={}{params}", self.sid))
    }

    /// The guide needs one call per channel, so each refresh reads the channels that are due soonest
    /// and keeps the rest from last time, in a fixed number of store keys.
    fn listings(&self, channels: &[Channel], now_ms: i64, window_end: i64, budget: usize) -> Vec<Item> {
        if host::kv_get(GUIDE_MOVED_KEY).is_none() {
            let from = host::kv_get_string(GUIDE_MOVING_KEY).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            let (span, done) = move_span(from, channels.len());
            for c in &channels[span] {
                host::kv_delete(&format!("epg:{}", c.channel_id));
            }
            if done {
                host::kv_set(GUIDE_MOVED_KEY, b"1");
                host::kv_delete(GUIDE_MOVING_KEY);
            } else {
                host::kv_set(GUIDE_MOVING_KEY, (from + MOVE_DELETES).to_string().as_bytes());
            }
        }
        let mut cache = GuideCache::load();
        let ids: std::collections::BTreeSet<i64> = channels.iter().map(|c| c.channel_id).collect();
        let now_s = now_ms / 1000;
        let mut asked: BTreeMap<i64, i64> = match host::kv_get(ASKED_KEY).and_then(|v| serde_json::from_slice::<BTreeMap<i64, i64>>(&v).ok()) {
            // A time ahead of the clock means a refresh ran with the clock wrong and cut the present
            // out of the kept guides, so every channel is read again in turn.
            Some(asked) if asked.values().any(|&at| at > now_s) => BTreeMap::new(),
            Some(mut asked) => {
                asked.retain(|id, _| ids.contains(id));
                asked
            }
            // A store from before these times were kept: a kept guide counts as read now.
            None => channels.iter().filter(|c| cache.has(c.channel_id)).map(|c| (c.channel_id, now_s)).collect(),
        };
        let mut failed: BTreeMap<i64, i64> = host::kv_get(FAILED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        failed.retain(|id, at| ids.contains(id) && *at <= now_s);
        let cursor = host::kv_get_string(CURSOR_KEY).and_then(|c| c.parse::<usize>().ok()).unwrap_or(0) % channels.len().max(1);
        let due: Vec<i64> = channels
            .iter()
            .map(|c| {
                let due = due(asked.get(&c.channel_id).map(|s| s * 1000), cache.get(c.channel_id), window_end - now_ms);
                // A channel whose guide failed waits behind every channel that was due before then.
                failed.get(&c.channel_id).map_or(due, |at| due.max(at * 1000))
            })
            .collect();
        let fresh = soonest_due(&due, cursor, LISTING_FETCHES);
        host::kv_set(CURSOR_KEY, ((cursor + fresh.len()) % channels.len().max(1)).to_string().as_bytes());
        let start_s = (now_ms - 3_600_000) / 1000 / 300 * 300;
        let end_s = window_end / 1000 / 300 * 300;
        for &i in &fresh {
            let c = &channels[i];
            match self.call::<ListingList>("channel.listings", &format!("&channel_id={}&start={start_s}&end={end_s}", c.channel_id)) {
                Ok(l) => {
                    asked.insert(c.channel_id, now_s);
                    failed.remove(&c.channel_id);
                    cache.put(c.channel_id, l.listings.iter().filter_map(Cached::from_listing).filter(|l| l.end > now_ms).collect());
                }
                Err(e) => {
                    // A channel the refresh had no fetch left for was not asked, and is due as before.
                    if e != host::BUDGET_SPENT {
                        failed.insert(c.channel_id, now_s);
                    }
                    sdk::warn!("{}: {e}", c.channel_name);
                }
            }
        }
        host::kv_set(ASKED_KEY, &serde_json::to_vec(&asked).unwrap_or_default());
        host::kv_set(FAILED_KEY, &serde_json::to_vec(&failed).unwrap_or_default());
        cache.save(channels, now_ms);
        let mut schedule = sdk::ScheduleBudget::new(budget);
        for c in channels {
            for l in cache.get(c.channel_id) {
                if l.end > now_ms && l.start < window_end {
                    schedule.push(l.to_item(c.channel_id));
                }
            }
        }
        schedule.finish()
    }

    fn channel_item(&self, c: &Channel) -> Item {
        Item {
            id: format!("ch:{}", c.channel_id),
            kind: ItemKind::Channel,
            title: c.channel_name.clone(),
            channel_id: Some(c.channel_id.to_string()),
            channel_name: Some(c.channel_name.clone()),
            channel_number: Some(c.number()),
            logo: if c.channel_icon { Some(format!("{}/service?method=channel.icon&channel_id={}&sid={}", self.base, c.channel_id, self.sid)) } else { None },
            action: Action { resolve: Some(format!("live:{}|{}", c.number(), c.channel_name)), title: Some(c.channel_name.clone()), ..Default::default() },
            ..Default::default()
        }
    }

    fn recording_item(&self, r: &Recording, weight: i32) -> Item {
        let duration_ms = r.duration_seconds.map(|d| d * 1000);
        let position_ms = r.playback_position.map(|p| p * 1000).unwrap_or(0);
        let in_progress = r.in_progress();
        let mut item = Item {
            id: format!("rec:{}", r.id),
            kind: if in_progress { ItemKind::Resume } else { ItemKind::Program },
            title: r.name.clone(),
            subtitle: r.subtitle.clone().filter(|s| !s.is_empty()).or_else(|| r.desc.as_deref().map(first_sentence)).or_else(|| r.channel.clone()),
            season: r.season.map(|n| n.to_string()),
            episode: r.episode.map(|n| n.to_string()),
            duration_ms,
            added_ms: Some(r.start_ms()),
            channel_name: r.channel.clone(),
            thumbnail: Some(format!("{}/service?method=recording.artwork&recording_id={}&sid={}", self.base, r.id, self.sid)),
            action: Action { resolve: Some(format!("rec:{}|{}", r.id, r.name)), title: Some(r.name.clone()), ..Default::default() },
            ..Default::default()
        };
        if in_progress {
            item.position_ms = Some(position_ms);
            item.action.resolve = Some(format!("rec:{}@{position_ms}|{}", r.id, r.name));
            item.progress = duration_ms.map(|d| (position_ms as f32 / d as f32).clamp(0.0, 1.0));
        } else {
            item.row = Some("recordings".into());
            item.weight = weight;
            item.is_new = position_ms == 0;
        }
        item
    }
}

/// A listing as kept between refreshes: what a schedule item needs and nothing more.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cached {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode: Option<i64>,
    pub start: i64,
    pub end: i64,
}

impl Cached {
    fn from_listing(l: &Listing) -> Option<Cached> {
        let subtitle = l.subtitle.clone().filter(|s| !s.is_empty()).or_else(|| l.description.as_deref().map(first_sentence)).filter(|s| !s.is_empty());
        Some(Cached { name: l.name.clone(), subtitle, season: l.season, episode: l.episode, start: ms_from_any(l.start), end: ms_from_any(l.end) }).filter(|c| !c.name.is_empty())
    }

    fn to_item(&self, channel_id: i64) -> Item {
        Item {
            id: format!("prog:{channel_id}:{}", self.start),
            kind: ItemKind::Schedule,
            title: self.name.clone(),
            subtitle: self.subtitle.clone(),
            season: self.season.map(|n| n.to_string()),
            episode: self.episode.map(|n| n.to_string()),
            duration_ms: Some(self.end - self.start),
            channel_id: Some(channel_id.to_string()),
            start_ms: Some(self.start),
            end_ms: Some(self.end),
            ..Default::default()
        }
    }
}

/// The guide kept between refreshes, channels spread over [`GUIDE_KEYS`] store keys by id.
#[derive(Default)]
pub struct GuideCache {
    parts: Vec<BTreeMap<i64, Vec<Cached>>>,
    changed: Vec<bool>,
}

impl GuideCache {
    fn key(part: usize) -> String {
        format!("guide:{part}")
    }

    fn part(channel_id: i64) -> usize {
        channel_id.rem_euclid(GUIDE_KEYS) as usize
    }

    pub fn empty() -> GuideCache {
        GuideCache { parts: vec![BTreeMap::new(); GUIDE_KEYS as usize], changed: vec![false; GUIDE_KEYS as usize] }
    }

    fn load() -> GuideCache {
        let mut cache = GuideCache::empty();
        for (n, part) in cache.parts.iter_mut().enumerate() {
            *part = host::kv_get(&Self::key(n)).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        }
        cache
    }

    pub fn put(&mut self, channel_id: i64, listings: Vec<Cached>) {
        let n = Self::part(channel_id);
        self.parts[n].insert(channel_id, listings);
        self.changed[n] = true;
    }

    /// Whether the channel's guide was read before, even if it came back empty.
    pub fn has(&self, channel_id: i64) -> bool {
        self.parts[Self::part(channel_id)].contains_key(&channel_id)
    }

    pub fn get(&self, channel_id: i64) -> &[Cached] {
        self.parts[Self::part(channel_id)].get(&channel_id).map_or(&[], Vec::as_slice)
    }

    /// Writes the parts that changed, without channels that are gone or listings that are over.
    fn save(&mut self, channels: &[Channel], now_ms: i64) {
        for n in 0..self.parts.len() {
            if self.changed[n] {
                host::kv_set(&Self::key(n), &self.encode(n, channels, now_ms));
            }
        }
    }

    /// One part as stored, kept under [`GUIDE_KEY_BYTES`] by giving up the furthest listings.
    pub fn encode(&mut self, n: usize, channels: &[Channel], now_ms: i64) -> Vec<u8> {
        let part = &mut self.parts[n];
        part.retain(|id, _| channels.iter().any(|c| c.channel_id == *id));
        for listings in part.values_mut() {
            listings.retain(|l| l.end > now_ms);
            listings.sort_by_key(|l| l.start);
        }
        let mut cap = part.values().map(Vec::len).max().unwrap_or(0);
        loop {
            let bytes = serde_json::to_vec(&*part).unwrap_or_default();
            if bytes.len() <= GUIDE_KEY_BYTES || cap == 0 {
                return bytes;
            }
            cap = cap * 3 / 4;
            part.values_mut().for_each(|l| l.truncate(cap));
        }
    }
}

/// When each part-watched recording was last seen to move. NextPVR keeps a position but not
/// when it changed, so the plugin notes the refresh at which it did.
#[derive(Serialize, Deserialize, Default)]
pub struct Watched {
    seen: BTreeMap<i64, (i64, Option<i64>)>,
    #[serde(skip)]
    now: BTreeMap<i64, (i64, Option<i64>)>,
    /// Nothing was stored yet: the plugin's first refresh.
    #[serde(skip)]
    first: bool,
}

impl Watched {
    fn load() -> Watched {
        match host::kv_get(WATCHED_KEY) {
            Some(v) => serde_json::from_slice(&v).unwrap_or_default(),
            None => Watched { first: true, ..Default::default() },
        }
    }

    /// The last time the position was seen to change, or `None` for a recording first started
    /// since the last refresh. On the first refresh nothing is known yet, so a recording takes
    /// the time it was recorded rather than all of them jumping to the front together.
    pub fn observe(&mut self, id: i64, position: i64, now_ms: i64, recorded_ms: i64) -> Option<i64> {
        let last_used = match self.seen.get(&id) {
            Some(&(before, when)) if before == position => when,
            Some(_) => Some(now_ms),
            None if self.first => Some(recorded_ms),
            None => None,
        };
        self.now.insert(id, (position, last_used));
        last_used
    }

    /// Keeps only the recordings observed this time.
    fn save(self) {
        host::kv_set(WATCHED_KEY, serde_json::to_string(&Watched { seen: self.now, ..Default::default() }).unwrap_or_default().as_bytes());
    }
}

/// Calls `method` of NextPVR's service at `base` with `params`. A failure names the server and what
/// to check, and the method and cause go to the log.
fn get_json<T: serde::de::DeserializeOwned>(base: &str, method: &str, params: &str) -> Result<T, String> {
    let r = sdk::fetch_from("NextPVR", base, &HttpRequest::get(format!("{base}/service?method={method}{params}&format=json")))?;
    if !r.ok() {
        sdk::warn!("HTTP {} for {method}", r.status);
        return Err(sdk::answered_error("NextPVR", base, r.status));
    }
    serde_json::from_str(&r.body).map_err(|e| {
        sdk::warn!("unexpected answer to {method}: {e}");
        sdk::unreadable("NextPVR", base)
    })
}

pub fn md5_hex(s: &str) -> String {
    let digest = Md5::digest(s.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The first sentence of `s` when it ends within 120 bytes, or all of `s` when it fits in 120
/// bytes. Longer text is cut at the last whitespace before byte 120 and ends with an ellipsis,
/// so the result is at most 120 characters, which can be up to 122 bytes.
fn first_sentence(s: &str) -> String {
    const LIMIT: usize = 120;
    let s = s.trim();
    if let Some(end) = s.find(". ").filter(|&i| i < LIMIT) {
        return s[..=end].to_string();
    }
    if s.len() <= LIMIT {
        return s.to_string();
    }
    let space = s.char_indices().take_while(|(i, _)| *i < LIMIT).filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i).last();
    let cut = space.unwrap_or_else(|| s.char_indices().map(|(i, _)| i).take_while(|i| *i < LIMIT).last().unwrap_or(0));
    format!("{}…", s[..cut].trim_end())
}

/// When a channel's guide should next be read: at once if it never came, otherwise [`REREAD_MS`]
/// after it last came, or sooner once its kept guide stops covering the window.
fn due(asked_ms: Option<i64>, kept: &[Cached], window_ms: i64) -> i64 {
    let Some(asked) = asked_ms else { return i64::MIN };
    let reread = asked + REREAD_MS;
    kept.iter().map(|l| l.end - window_ms).max().map_or(reread, |short| short.min(reread))
}

/// The `n` channels that are due soonest; equals go in turn from `cursor`.
fn soonest_due(due: &[i64], cursor: usize, n: usize) -> Vec<usize> {
    let len = due.len();
    let mut order: Vec<usize> = (0..len).collect();
    order.sort_by_key(|&i| (due[i], (i + len - cursor % len.max(1)) % len.max(1)));
    order.truncate(n);
    order
}

/// The channels whose old guide keys this refresh removes, and whether that finishes the job.
fn move_span(from: usize, channels: usize) -> (std::ops::Range<usize>, bool) {
    let start = from.min(channels);
    let end = (start + MOVE_DELETES).min(channels);
    (start..end, end == channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_synopsis_is_cut_between_words() {
        assert_eq!(first_sentence("Tonight. And more."), "Tonight.");
        assert_eq!(first_sentence(" A short one with no end "), "A short one with no end");
        let long = format!("{} unfinished", "word ".repeat(23));
        let cut = first_sentence(&long);
        assert_eq!(cut, format!("{}…", "word ".repeat(23).trim_end()));
        let wide = format!("{} ééé tail", "é".repeat(58));
        assert_eq!(first_sentence(&format!("{}\u{a0}ééé tail", "é".repeat(58))), format!("{}…", "é".repeat(58)));
        assert_eq!(first_sentence(&"word\n".repeat(30)), format!("{}…", "word\n".repeat(24).trim_end()));
        assert_eq!(first_sentence(&"word\t".repeat(30)), format!("{}…", "word\t".repeat(24).trim_end()));
        assert_eq!(first_sentence(&wide), format!("{}…", "é".repeat(58)));
        let one_word = "x".repeat(119) + "éé";
        assert_eq!(first_sentence(&one_word), "x".repeat(119) + "…");
        assert_eq!(first_sentence(&"x".repeat(200)), "x".repeat(119) + "…");
        assert!(first_sentence(&"Long words ".repeat(20)).chars().count() <= 120);
        let late_end = format!("{}. After.", "word ".repeat(30).trim_end());
        assert!(first_sentence(&late_end).ends_with("word…"));
    }

    #[test]
    fn a_missing_address_says_where_to_add_it() {
        assert_eq!(<NextPvr as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Add the server address in the plugin's settings."));
    }

    #[test]
    fn the_tv_keeps_the_recordings_setting_within_what_the_plugin_reads() {
        let m = <NextPvr as sdk::Plugin>::manifest();
        let s = m.settings.iter().find(|s| s.key == "recordings").unwrap();
        assert_eq!([s.read(Some("500")), s.read(Some("0")), s.read(Some("12")), s.read(None)].map(Option::unwrap), ["100", "1", "12", "30"]);
    }

    #[test]
    fn part_watched_recordings_stay_past_the_rows_limit() {
        let rec = |id: i64, position: i64| -> Recording {
            serde_json::from_value(serde_json::json!({"id": id, "name": "R", "durationSeconds": 1800, "playbackPosition": position})).unwrap()
        };
        let kept = keep_newest(vec![rec(5, 0), rec(4, 0), rec(3, 0), rec(2, 600), rec(1, 0)], 2);
        assert_eq!(kept.iter().map(|r| r.id).collect::<Vec<_>>(), [5, 4, 2]);
    }

    #[test]
    fn the_channels_due_first_are_read_first() {
        assert_eq!(soonest_due(&[10, 5, 5, 20, 0], 2, 2), [4, 2]);
        assert_eq!(soonest_due(&[7, 7, 7, 7], 3, 3), [3, 0, 1]);
        assert!(soonest_due(&[], 0, 4).is_empty());
    }

    #[test]
    fn a_channel_is_due_by_when_it_was_asked_or_when_its_guide_falls_short() {
        let hour = 3_600_000;
        let ends = |end: i64| Cached { name: "News".into(), subtitle: None, season: None, episode: None, start: end - hour, end };
        assert_eq!(due(None, &[], 12 * hour), i64::MIN);
        // An empty answer waits its turn like any other.
        assert_eq!(due(Some(100 * hour), &[], 12 * hour), 106 * hour);
        // A guide reaching well past the window waits as long.
        assert_eq!(due(Some(100 * hour), &[ends(200 * hour)], 12 * hour), 106 * hour);
        // One that covers only four hours of a twelve-hour window is due before either.
        assert_eq!(due(Some(100 * hour), &[ends(103 * hour), ends(104 * hour)], 12 * hour), 92 * hour);
    }

    #[test]
    fn the_asked_times_fit_one_key_for_every_channel_shown() {
        let asked: BTreeMap<i64, i64> = (0..sdk::MAX_ITEMS as i64).map(|n| (i64::MIN + n, 9_999_999_999)).collect();
        assert!(serde_json::to_vec(&asked).unwrap().len() < 256 * 1024);
    }

    #[test]
    fn old_guide_keys_go_a_slice_at_a_time() {
        assert_eq!(move_span(0, 120), (0..120, true));
        assert_eq!(move_span(0, 1_200), (0..500, false));
        assert_eq!(move_span(500, 1_200), (500..1_000, false));
        assert_eq!(move_span(1_000, 1_200), (1_000..1_200, true));
        assert_eq!(move_span(1_500, 1_200), (1_200..1_200, true));
    }

    fn server() -> Server {
        Server { base: "http://npvr:8866".into(), sid: "S1".into() }
    }

    #[test]
    fn the_login_digest_matches_nextpvr() {
        assert_eq!(md5_hex("0000"), "4a7d1ed414474e4033ac29ccb8653d9b");
        assert_eq!(md5_hex(&format!(":{}:abc", md5_hex("0000"))), md5_hex(":4a7d1ed414474e4033ac29ccb8653d9b:abc"));
    }

    #[test]
    fn channels_resolve_to_live_streams() {
        let list: ChannelList = serde_json::from_str(r#"{"stat": "ok", "channels": [{"channelId": 3, "channelNumber": 7, "channelMinor": 1, "channelName": "ABC", "channelIcon": true}]}"#).unwrap();
        let item = server().channel_item(&list.channels[0]);
        assert_eq!(item.channel_number.as_deref(), Some("7.1"));
        assert_eq!(item.logo.as_deref(), Some("http://npvr:8866/service?method=channel.icon&channel_id=3&sid=S1"));
        assert_eq!(item.action.resolve.as_deref(), Some("live:7.1|ABC"));
    }

    #[test]
    fn listings_land_in_milliseconds_either_way() {
        assert_eq!(ms_from_any(1760800000), 1760800000000);
        assert_eq!(ms_from_any(1760800000000), 1760800000000);
        let l: ListingList = serde_json::from_str(r#"{"listings": [{"id": 1, "name": "News", "start": 1760800000000, "end": 1760803600000, "season": 2, "episode": 5, "description": "Tonight. More."}]}"#).unwrap();
        assert_eq!(l.listings[0].season, Some(2));
    }

    #[test]
    fn recordings_split_into_resume_and_row() {
        let list: RecordingList = serde_json::from_str(r#"{"recordings": [
            {"id": 10, "name": "Film", "status": "ready", "startTimeTicks": 1760700000, "durationSeconds": 7200, "playbackPosition": 1800, "channel": "BBC One"},
            {"id": 11, "name": "Show", "subtitle": "Pilot", "status": "ready", "startTime": "2026-10-17T20:00:00Z", "durationSeconds": 1800, "playbackPosition": 0}
        ]}"#).unwrap();
        let s = server();
        let a = s.recording_item(&list.recordings[0], 2);
        assert_eq!(a.kind, ItemKind::Resume);
        assert_eq!(a.progress, Some(0.25));
        assert_eq!(a.action.resolve.as_deref(), Some("rec:10@1800000|Film"));
        assert_eq!(a.last_used_ms, None);
        let b = s.recording_item(&list.recordings[1], 1);
        assert_eq!(b.kind, ItemKind::Program);
        assert_eq!(b.added_ms, sdk::parse_iso8601("2026-10-17T20:00:00Z"));
        assert!(b.is_new);
    }

    #[test]
    fn watching_is_dated_when_the_position_moves() {
        let mut w = Watched { first: true, ..Default::default() };
        assert_eq!(w.observe(10, 1800, 1_000, 500), Some(500));
        let mut w = Watched { seen: w.now, ..Default::default() };
        assert_eq!(w.observe(10, 1800, 2_000, 500), Some(500));
        let mut w = Watched { seen: w.now, ..Default::default() };
        assert_eq!(w.observe(10, 2400, 3_000, 500), Some(3_000));
        let mut w = Watched { seen: w.now, ..Default::default() };
        assert_eq!(w.observe(10, 2400, 4_000, 500), Some(3_000));
        assert_eq!(w.observe(11, 60, 4_000, 700), None);
        // A later refresh with nothing part-watched before still dates a new one by now, not by when it was recorded.
        assert_eq!(Watched::default().observe(12, 60, 5_000, 700), None);
        let json = serde_json::to_string(&Watched { seen: w.now, ..Default::default() }).unwrap();
        let back: Watched = serde_json::from_str(&json).unwrap();
        assert_eq!(back.seen[&10], (2400, Some(3_000)));
    }

    fn listing(start_s: i64, description: &str) -> Cached {
        Cached::from_listing(&Listing { id: 1, name: "News".into(), subtitle: None, description: Some(description.into()), start: start_s, end: start_s + 1800, season: Some(2), episode: None }).unwrap()
    }

    #[test]
    fn the_guide_lives_in_a_fixed_number_of_keys() {
        let channels: Vec<Channel> = (0..600).map(|i| Channel { channel_id: i, channel_number: i, channel_name: format!("C{i}"), ..Default::default() }).collect();
        let mut cache = GuideCache::empty();
        for c in &channels {
            cache.put(c.channel_id, (0..60).map(|n| listing(1_760_800_000 + n * 1800, &format!("{} Tonight. Later.", "Long words ".repeat(20)))).collect());
        }
        cache.put(-5, vec![listing(1_760_800_000, "x")]);
        assert_eq!(cache.parts.len(), GUIDE_KEYS as usize);
        assert!(cache.get(7)[0].subtitle.as_ref().is_some_and(|s| s.chars().count() <= 120));
        assert_eq!(cache.get(7)[0].to_item(7).id, "prog:7:1760800000000");
        let now = 1_760_800_000_000 + 3_600_000;
        for n in 0..GUIDE_KEYS as usize {
            let bytes = cache.encode(n, &channels, now);
            assert!(bytes.len() <= GUIDE_KEY_BYTES, "part {n}: {}", bytes.len());
            let back: BTreeMap<i64, Vec<Cached>> = serde_json::from_slice(&bytes).unwrap();
            assert!(back.values().all(|l| !l.is_empty() && l.iter().all(|x| x.end > now)));
            assert!(!back.contains_key(&-5));
        }
    }

    const BASE: &str = "http://npvr:8866";
    const T0: i64 = 1_765_000_800_000;
    const HALF_HOUR: i64 = 1_800_000;

    fn service(method: &str, params: &str) -> String {
        format!("{BASE}/service?method={method}&sid=S1{params}&format=json")
    }

    /// A signed-in server with these channels.
    fn stand_in(ids: &[i64]) -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<NextPvr>();
        let channels: Vec<_> = ids.iter().map(|id| serde_json::json!({"channelId": id, "channelNumber": id, "channelName": format!("C{id}")})).collect();
        tv.set("server", BASE)
            .keep(SESSION_KEY, format!(r#"{{"base":"{BASE}","sid":"S1"}}"#))
            .answer(&service("session.verify", ""), r#"{"stat":"ok"}"#)
            .answer(&service("channel.list", ""), &serde_json::json!({"channels": channels}).to_string())
            .answer(&service("recording.list", "&filter=ready"), r#"{"recordings":[]}"#);
        tv
    }

    /// The address of one channel's guide asked for at `now` with a twelve-hour window.
    fn guide_url(id: i64, now: i64) -> String {
        let start_s = (now - 3_600_000) / 1000 / 300 * 300;
        let end_s = (now + 12 * 3_600_000) / 1000 / 300 * 300;
        service("channel.listings", &format!("&channel_id={id}&start={start_s}&end={end_s}"))
    }

    /// A guide of `halves` half-hour programmes from an hour before `now`.
    fn guide(now: i64, halves: i64) -> String {
        let start_s = (now - 3_600_000) / 1000 / 300 * 300;
        let listings: Vec<_> = (0..halves).map(|n| serde_json::json!({"id": n, "name": "News", "start": start_s + n * 1800, "end": start_s + (n + 1) * 1800})).collect();
        serde_json::json!({"listings": listings}).to_string()
    }

    /// Answers every channel's guide at `now`: four hours of programmes for `listed`, nothing for the rest.
    fn answer_guides(tv: &sdk::testing::Host, ids: &[i64], listed: &[i64], now: i64) {
        for id in ids {
            tv.answer(&guide_url(*id, now), &guide(now, if listed.contains(id) { 10 } else { 0 }));
        }
    }

    fn on_now(items: &[Item], id: i64, now: i64) -> bool {
        items.iter().any(|i| i.kind == ItemKind::Schedule && i.channel_id == Some(id.to_string()) && i.start_ms <= Some(now) && i.end_ms > Some(now))
    }

    fn asked_for(tv: &sdk::testing::Host, from: usize) -> Vec<i64> {
        tv.requests()[from..]
            .iter()
            .filter_map(|r| r.url.split("&channel_id=").nth(1))
            .filter_map(|rest| rest.split('&').next()?.parse().ok())
            .collect()
    }

    fn refresh_at(tv: &sdk::testing::Host, now: i64) -> Vec<Item> {
        tv.at(now);
        <NextPvr as sdk::Plugin>::refresh(&RefreshContext { now_ms: now, window_hours: 12, ..Default::default() }).unwrap()
    }

    #[test]
    fn a_recordings_setting_with_a_fraction_counts_its_whole_part() {
        let tv = stand_in(&[1]);
        let recs: Vec<_> = (1..=3).map(|i| serde_json::json!({"id": i, "name": format!("R{i}"), "status": "ready", "startTimeTicks": 1_760_000_000 + i, "durationSeconds": 1800})).collect();
        tv.set("recordings", "2.5").answer(&service("recording.list", "&filter=ready"), &serde_json::json!({"recordings": recs}).to_string());
        answer_guides(&tv, &[1], &[], T0);
        // The stand-in gives its empty list once more first.
        refresh_at(&tv, T0);
        let items = refresh_at(&tv, T0);
        assert_eq!(items.iter().filter(|i| i.row.as_deref() == Some("recordings")).count(), 2);
    }

    #[test]
    fn channels_with_a_guide_keep_being_read_past_many_empty_ones() {
        let empty: Vec<i64> = (1..=60).collect();
        let listed: Vec<i64> = (101..=110).collect();
        let mut ids: Vec<i64> = empty.iter().chain(&listed).copied().collect();
        let tv = stand_in(&ids);
        let mut times_asked: BTreeMap<i64, usize> = BTreeMap::new();
        for r in 0..20 {
            let now = T0 + r * HALF_HOUR;
            if r == 9 {
                // A channel added on the server is read at the next refresh. The stand-in gives the
                // old list once more first, so it reaches the plugin at refresh 10.
                ids.push(200);
                tv.answer(&service("channel.list", ""), &serde_json::json!({"channels": ids.iter().map(|id| serde_json::json!({"channelId": id, "channelNumber": id, "channelName": format!("C{id}")})).collect::<Vec<_>>()}).to_string());
            }
            answer_guides(&tv, &ids, &listed, now);
            let before = tv.requests().len();
            let items = refresh_at(&tv, now);
            let asked = asked_for(&tv, before);
            assert!(asked.len() <= LISTING_FETCHES, "refresh {r} asked for {} guides", asked.len());
            if r == 10 {
                assert!(asked.contains(&200), "the new channel waited");
            }
            for id in &asked {
                *times_asked.entry(*id).or_default() += 1;
            }
            if r == 0 {
                continue;
            }
            for id in &listed {
                assert!(on_now(&items, *id, now), "refresh {r}: channel {id} has a gap in its guide");
            }
        }
        // Empty channels still take their turn.
        assert!(empty.iter().all(|id| times_asked.get(id).copied().unwrap_or(0) >= 3), "{times_asked:?}");
        assert!(tv.kept(ASKED_KEY).is_some_and(|v| v.len() < 256 * 1024));
    }

    #[test]
    fn a_store_from_before_the_asked_times_still_refreshes() {
        let empty: Vec<i64> = (1..=60).collect();
        let listed: Vec<i64> = (101..=110).collect();
        let ids: Vec<i64> = empty.iter().chain(&listed).copied().collect();
        let tv = stand_in(&ids);
        // A store with every channel's guide kept, empty ones as [], and no asked times.
        let mut cache = GuideCache::empty();
        for id in &empty {
            cache.put(*id, Vec::new());
        }
        for id in &listed {
            cache.put(*id, vec![Cached { name: "News".into(), subtitle: None, season: None, episode: None, start: T0 - HALF_HOUR, end: T0 + 2 * HALF_HOUR }]);
        }
        let channels: Vec<Channel> = ids.iter().map(|&id| Channel { channel_id: id, ..Default::default() }).collect();
        for n in 0..GUIDE_KEYS as usize {
            tv.keep(&GuideCache::key(n), cache.encode(n, &channels, T0));
        }
        tv.keep(GUIDE_MOVED_KEY, "1").keep(CURSOR_KEY, "0");
        for (r, asked) in [None, Some("not json")].into_iter().enumerate() {
            let now = T0 + r as i64 * HALF_HOUR;
            if let Some(v) = asked {
                tv.keep(ASKED_KEY, v);
            }
            answer_guides(&tv, &ids, &listed, now);
            let before = tv.requests().len();
            refresh_at(&tv, now);
            let asked = asked_for(&tv, before);
            assert!(listed.iter().all(|id| asked.contains(id)), "refresh {r}: {asked:?}");
        }
    }

    #[test]
    fn every_guide_is_read_again_once_the_clock_comes_back() {
        let ids: Vec<i64> = (1..=120).collect();
        let tv = stand_in(&ids);
        // One refresh at the right time, then one with the clock a day ahead.
        for now in [T0, T0 + 24 * 3_600_000] {
            answer_guides(&tv, &ids, &ids, now);
            refresh_at(&tv, now);
        }
        let mut read = std::collections::BTreeSet::new();
        for r in 1..=3 {
            let now = T0 + r * HALF_HOUR;
            answer_guides(&tv, &ids, &ids, now);
            let before = tv.requests().len();
            let items = refresh_at(&tv, now);
            read.extend(asked_for(&tv, before));
            if r == 3 {
                let gaps: Vec<_> = ids.iter().filter(|id| !on_now(&items, **id, now)).collect();
                assert!(gaps.is_empty(), "nothing on now for {} channels: {gaps:?}", gaps.len());
            }
        }
        assert_eq!(read.len(), ids.len());
    }

    /// Sixty channels with a day's guide, where 41 to 48 answer with `fail` at the first refresh.
    /// Gives the channels whose guide was asked for at the second refresh.
    fn asked_after_failing(fail: impl Fn(&sdk::testing::Host, &str)) -> Vec<i64> {
        let ids: Vec<i64> = (1..=60).collect();
        let tv = stand_in(&ids);
        for id in &ids {
            if (41..=48).contains(id) {
                fail(&tv, &guide_url(*id, T0));
            } else {
                tv.answer(&guide_url(*id, T0), &guide(T0, 48));
            }
        }
        refresh_at(&tv, T0);
        assert_eq!(asked_for(&tv, 0), (1..=48).collect::<Vec<_>>());
        for id in &ids {
            tv.answer(&guide_url(*id, T0 + HALF_HOUR), &guide(T0 + HALF_HOUR, 48));
        }
        let before = tv.requests().len();
        refresh_at(&tv, T0 + HALF_HOUR);
        asked_for(&tv, before)
    }

    #[test]
    fn a_channel_the_refresh_had_no_fetch_left_for_is_read_at_the_next() {
        let asked = asked_after_failing(|tv, url| {
            tv.fail("GET", url, host::BUDGET_SPENT);
        });
        assert!((41..=48).all(|id| asked.contains(&id)), "{asked:?}");
    }

    #[test]
    fn a_guide_that_did_not_come_is_asked_for_at_the_next_refresh() {
        let failures: [(&str, &dyn Fn(&sdk::testing::Host, &str)); 3] = [
            ("an error", &|tv, url| {
                tv.answer_with("GET", url, sdk::HttpResponse { status: 500, ..Default::default() });
            }),
            ("an unreadable answer", &|tv, url| {
                tv.answer(url, "<html>");
            }),
            ("no answer", &|tv, url| {
                tv.fail("GET", url, "timed out");
            }),
        ];
        for (what, fail) in failures {
            let asked = asked_after_failing(fail);
            assert!((41..=48).all(|id| asked.contains(&id)), "after {what}: {asked:?}");
        }
    }

    #[test]
    fn channels_that_always_fail_leave_room_for_the_rest() {
        let failing: Vec<i64> = (1..=60).collect();
        let listed: Vec<i64> = (61..=100).collect();
        let ids: Vec<i64> = failing.iter().chain(&listed).copied().collect();
        let tv = stand_in(&ids);
        let mut times_asked: BTreeMap<i64, usize> = BTreeMap::new();
        for r in 0..32 {
            let now = T0 + r * HALF_HOUR;
            for id in &failing {
                tv.answer_with("GET", &guide_url(*id, now), sdk::HttpResponse { status: 500, ..Default::default() });
            }
            for id in &listed {
                tv.answer(&guide_url(*id, now), &guide(now, 48));
            }
            let before = tv.requests().len();
            let items = refresh_at(&tv, now);
            for id in asked_for(&tv, before) {
                *times_asked.entry(id).or_default() += 1;
            }
            if r >= 2 {
                assert!(listed.iter().all(|id| on_now(&items, *id, now)), "refresh {r}");
            }
        }
        // Sixteen hours in, each guide that comes was read again after six hours.
        assert!(listed.iter().all(|id| times_asked.get(id).copied().unwrap_or(0) >= 2), "{times_asked:?}");
        assert!(failing.iter().all(|id| times_asked.get(id).copied().unwrap_or(0) >= 10), "{times_asked:?}");
    }
}
