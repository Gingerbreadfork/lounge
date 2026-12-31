//! Channels DVR: the server's channels become Live now with the guide behind them, half-watched
//! recordings go into Continue watching, and the rest fill a row of recordings. Everything plays
//! in the TV's player from the server, which needs no login on the local network.
use lounge_plugin_sdk::{self as sdk, host, t, Action, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use serde::Deserialize;
use std::collections::HashSet;

pub struct Channels;

impl sdk::Plugin for Channels {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.channels".into(),
            name: "Channels DVR".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Live channels, the guide and your recordings from a Channels DVR server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Epg],
            fetch_hosts: vec!["$server".into(), "*".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![RowSpec { id: "recordings".into(), title: t!("Recordings on Channels DVR"), style: RowStyle::Landscape }],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:8089")), default: None, ..Default::default() },
                SettingSpec { key: "favorites_only".into(), label: t!("Only favourite channels"), kind: SettingKind::Toggle, required: false, help: None, default: Some("false".into()), ..Default::default() },
                // Translators: a setting that takes a number, and its help, which says which recordings are kept.
                SettingSpec { key: "recordings".into(), label: t!("Recordings to show"), kind: SettingKind::Number, required: false, help: Some(t!("The newest ones.")), default: Some("30".into()), min: Some(1.0), max: Some(100.0), ..Default::default() },
            ],
            homepage: Some("https://getchannels.com/dvr-server/".into()),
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
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let base = host::server_setting("server", &t!("server address"))?;
        let favorites_only = host::setting("favorites_only").map(|v| v == "true").unwrap_or(false);
        let max_recordings = host::setting("recordings").and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| n.is_finite()).map_or(30, |n| n.trunc().clamp(1.0, 100.0) as usize);
        // What the refresh is made from, to tell whether a guide kept from before still belongs.
        let from = format!("{base} {favorites_only} {max_recordings}");
        let mut numbers = HashSet::new();
        let mut channels: Vec<Channel> = lineup(&base)?
            .into_iter()
            .filter(|c| !c.hidden && (c.favorite || !favorites_only) && !c.number().is_empty() && numbers.insert(c.number()))
            .collect();
        if channels.is_empty() {
            return Err(t!("Channels DVR has no channels to show. Add a source in its settings, or turn off the favourites filter."));
        }
        if channels.len() > sdk::MAX_ITEMS {
            sdk::warn!("{} channels, of which the TV shows the first {}; turn on the favourites filter to choose", channels.len(), sdk::MAX_ITEMS);
            channels.truncate(sdk::MAX_ITEMS);
        }
        let mut items: Vec<Item> = channels.iter().map(|c| channel_item(&base, c)).collect();

        match host::get_text(&format!("{base}/dvr/files")).and_then(|body| newest_recordings(&body, max_recordings)) {
            Ok(files) => {
                let count = files.len();
                // A recording names its channel by number; the lineup has the name.
                let names: std::collections::HashMap<String, &str> = channels.iter().map(|c| (c.number(), c.name.as_str())).collect();
                items.extend(files.iter().enumerate().map(|(i, f)| {
                    let mut item = recording_item(&base, f, (count - i) as i32);
                    item.is_new &= sdk::new_this_week(item.added_ms, ctx.now_ms);
                    if let Some(name) = item.channel_name.as_deref().and_then(|n| names.get(n.trim())).filter(|n| !n.is_empty()) {
                        item.channel_name = Some(name.to_string());
                    }
                    item
                }));
            }
            Err(e) if e == host::TOO_LARGE => sdk::warn!("the recordings list is larger than the 8 MB a plugin may read, so recordings are left out; the channels and guide are not affected"),
            Err(e) => sdk::warn!("recordings unavailable: {e}"),
        }
        items.truncate(sdk::MAX_ITEMS);
        let recordings = items.len() - channels.len();

        let window_end = ctx.now_ms + i64::from(ctx.window_hours.max(1)) * 3_600_000;
        let mut schedule = sdk::ScheduleBudget::new(sdk::MAX_ITEMS - items.len());
        // The guide from an hour back, so programmes already on are in it, to the end of the window.
        let from_s = (ctx.now_ms - 3_600_000) / 1000;
        let read = host::get_text(&format!("{base}/devices/ANY/guide?time={from_s}&duration={}", window_end / 1000 - from_s)).and_then(|body| {
            sdk::for_each_in_array(&body, |g: GuideEntry| {
                let number = g.channel.number();
                if !numbers.contains(&number) {
                    return;
                }
                for a in &g.airings {
                    let (start, end) = (a.time * 1000, (a.time + a.duration) * 1000);
                    if end > ctx.now_ms && start < window_end {
                        schedule.push(schedule_item(&number, a, start, end));
                    }
                }
            })
        });
        match read {
            Ok(_) => sdk::guide_shown_from(ctx, &from),
            Err(e) => {
                sdk::warn!("guide unavailable: {e}");
                if sdk::last_guide_still_showing_from(ctx, &from) {
                    return Err(sdk::GUIDE_KEPT.into());
                }
                sdk::no_guide_shown();
            }
        }
        let schedule = schedule.finish();
        sdk::info!("{} channels, {} programmes, {recordings} recordings", channels.len(), schedule.len());
        items.extend(schedule);
        Ok(items)
    }
}

/// The server's channel lineup, or its older channel list when the lineup is not there.
fn lineup(base: &str) -> Result<Vec<Channel>, String> {
    let newer = match listed(base, "/devices/ANY/channels") {
        Ok(channels) => return Ok(channels),
        Err(why) => why,
    };
    let older = match listed(base, "/api/channels") {
        Ok(channels) => return Ok(channels),
        Err(why) => why,
    };
    Err(match (newer, older) {
        // What a server said of itself is passed on before the fact that another list was not there.
        (NoList::Answered(said), _) | (_, NoList::Answered(said)) => said,
        (NoList::NotThere, NoList::NotThere) => sdk::wrong_server("Channels DVR", base),
        // One list was not there and the other gave no answer: a server is there, and not answering well.
        (NoList::Silent(e), NoList::NotThere) | (NoList::NotThere, NoList::Silent(e)) => {
            sdk::warn!("{e}");
            sdk::didnt_answer("Channels DVR", base)
        }
        (NoList::Silent(e), NoList::Silent(_)) => {
            sdk::warn!("{e}");
            t!("No Channels DVR answered at {address}. Check the server and its address, then try again.", address = sdk::address(base))
        }
    })
}

/// Why one of the server's lists of channels could not be had.
enum NoList {
    /// Nothing answered at the address.
    Silent(String),
    /// The server answered that it has no such list.
    NotThere,
    /// The server answered something else, said as a sentence for the page.
    Answered(String),
}

/// The list of channels at `path`, read or told apart by how it failed.
fn listed(base: &str, path: &str) -> Result<Vec<Channel>, NoList> {
    let url = format!("{base}{path}");
    let answer = host::fetch(&sdk::HttpRequest::get(&url)).map_err(|e| match e {
        // A server that answered with a certificate Lounge does not trust, or with too much, did answer.
        e if host::is_untrusted(&e) => NoList::Answered(sdk::untrusted(base)),
        e if e == host::TOO_LARGE => NoList::Answered(t!("Channels DVR's list of channels is larger than the 8 MB a plugin may read. In Channels DVR, remove a source with very many channels, then try again.")),
        e => NoList::Silent(e),
    })?;
    if answer.status == 404 {
        return Err(NoList::NotThere);
    }
    if !answer.ok() {
        return Err(NoList::Answered(sdk::answered_error("Channels DVR", base, answer.status)));
    }
    let body = if answer.body_base64.is_some() { String::from_utf8_lossy(&sdk::body_bytes(answer)).into_owned() } else { answer.body };
    // A web page is some other server's answer.
    if body.trim_start().starts_with('<') {
        return Err(NoList::Answered(sdk::wrong_server("Channels DVR", base)));
    }
    // A list written as null is an empty one.
    read_json::<Option<Vec<Channel>>>(&body, &url).map(Option::unwrap_or_default).map_err(NoList::Answered)
}

/// Most part-watched recordings kept for Continue watching.
const MAX_STARTED: usize = 40;

/// The newest part-watched recordings and the newest `max` of the other finished ones, read from
/// the server's list one at a time so a large library is never held whole.
pub fn newest_recordings(json: &str, max: usize) -> Result<Vec<Recording>, String> {
    let newest_first = |files: &mut Vec<Recording>, keep: usize| {
        files.sort_by_key(|f| std::cmp::Reverse(f.airing.time));
        files.truncate(keep);
    };
    let (mut started, mut kept) = (Vec::new(), Vec::new());
    sdk::for_each_in_array(json, |r: Recording| {
        if r.completed && !r.cancelled && !r.delete && r.duration > 60.0 {
            let (list, keep) = if r.in_progress() { (&mut started, MAX_STARTED) } else { (&mut kept, max) };
            list.push(r);
            if list.len() >= 2 * keep {
                newest_first(list, keep);
            }
        }
    })
    .map_err(|e| format!("unexpected recordings list: {e}"))?;
    newest_first(&mut started, MAX_STARTED);
    newest_first(&mut kept, max);
    started.extend(kept);
    Ok(started)
}

sdk::export_plugin!(Channels);

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Channel {
    #[serde(rename = "GuideNumber", alias = "Number", default, deserialize_with = "or_empty")]
    pub number: String,
    #[serde(rename = "GuideName", alias = "Name", default, deserialize_with = "or_empty")]
    pub name: String,
    #[serde(rename = "Logo", default)]
    pub logo: Option<String>,
    #[serde(rename = "Favorite", default, deserialize_with = "flag")]
    pub favorite: bool,
    #[serde(rename = "Hidden", default, deserialize_with = "flag")]
    pub hidden: bool,
    #[serde(rename = "HD", default, deserialize_with = "flag")]
    pub hd: bool,
}

/// A name or a list that the server may leave out or write as null, read then as empty.
fn or_empty<'de, D: serde::Deserializer<'de>, T: Deserialize<'de> + Default>(from: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(from)?.unwrap_or_default())
}

/// A yes or no as the server writes it: true or false in the guide, 1 or 0 in the list of
/// channels. Nothing at all is a no.
fn flag<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Said(bool),
        Counted(f64),
        Written(String),
    }
    Ok(match Option::<Flag>::deserialize(from)? {
        Some(Flag::Said(yes)) => yes,
        Some(Flag::Counted(n)) => n != 0.0,
        Some(Flag::Written(word)) => matches!(word.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"),
        None => false,
    })
}

impl Channel {
    fn number(&self) -> String {
        self.number.trim().to_string()
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct GuideEntry {
    #[serde(rename = "Channel", default)]
    pub channel: Channel,
    #[serde(rename = "Airings", default, deserialize_with = "or_empty")]
    pub airings: Vec<Airing>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Airing {
    #[serde(rename = "Time", default)]
    pub time: i64,
    #[serde(rename = "Duration", default)]
    pub duration: i64,
    #[serde(rename = "Title", default, deserialize_with = "or_empty")]
    pub title: String,
    #[serde(rename = "EpisodeTitle")]
    pub episode_title: Option<String>,
    #[serde(rename = "Summary")]
    pub summary: Option<String>,
    #[serde(rename = "Image")]
    pub image: Option<String>,
    #[serde(rename = "SeasonNumber")]
    pub season_number: Option<i64>,
    #[serde(rename = "EpisodeNumber")]
    pub episode_number: Option<i64>,
    #[serde(rename = "Channel", default, deserialize_with = "or_empty")]
    pub channel: String,
    #[serde(rename = "Genres", default, deserialize_with = "or_empty")]
    pub genres: Vec<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Recording {
    #[serde(rename = "ID", default)]
    pub id: String,
    #[serde(rename = "Airing", default)]
    pub airing: Airing,
    #[serde(rename = "Completed", default, deserialize_with = "flag")]
    pub completed: bool,
    #[serde(rename = "Cancelled", default, deserialize_with = "flag")]
    pub cancelled: bool,
    #[serde(rename = "Delete", default, deserialize_with = "flag")]
    pub delete: bool,
    #[serde(rename = "Watched", default, deserialize_with = "flag")]
    pub watched: bool,
    #[serde(rename = "Duration", default)]
    pub duration: f64,
    #[serde(rename = "PlaybackTime", default)]
    pub playback_time: f64,
    /// Epoch milliseconds.
    #[serde(rename = "CreatedAt", default)]
    pub created_at: i64,
    /// Epoch milliseconds; changes when the playback position does.
    #[serde(rename = "UpdatedAt", default)]
    pub updated_at: i64,
}

impl Recording {
    /// Watched past the first minute and short of the end, so it belongs in Continue watching.
    fn in_progress(&self) -> bool {
        let position_ms = self.playback_time * 1000.0;
        !self.watched && position_ms > 60_000.0 && position_ms < self.duration * 1000.0 * 0.95
    }
}

/// What the server at `url` answered, read as JSON.
fn read_json<T: serde::de::DeserializeOwned>(body: &str, url: &str) -> Result<T, String> {
    serde_json::from_str(body).map_err(|e| {
        sdk::warn!("unexpected answer from {}: {e}", sdk::redact_url(url));
        sdk::unreadable("Channels DVR", url)
    })
}

/// Epoch milliseconds from a stamp in milliseconds, or in seconds as older servers send.
pub fn epoch_ms(stamp: i64) -> Option<i64> {
    match stamp {
        s if s <= 0 => None,
        s if s < 100_000_000_000 => Some(s * 1000),
        s => Some(s),
    }
}

pub fn channel_item(base: &str, c: &Channel) -> Item {
    let number = c.number();
    Item {
        id: format!("ch:{number}"),
        kind: ItemKind::Channel,
        title: c.name.clone(),
        channel_id: Some(number.clone()),
        channel_name: Some(c.name.clone()),
        channel_number: Some(number.clone()),
        logo: c.logo.clone().filter(|l| !l.is_empty()),
        weight: if c.favorite { 10 } else { 0 },
        action: Action::play(format!("{base}/devices/ANY/channels/{number}/stream.mpg"), c.name.clone()),
        ..Default::default()
    }
}

pub fn schedule_item(channel: &str, a: &Airing, start_ms: i64, end_ms: i64) -> Item {
    Item {
        id: format!("prog:{channel}:{}", a.time),
        kind: ItemKind::Schedule,
        title: a.title.clone(),
        subtitle: a.episode_title.clone().filter(|s| !s.is_empty()).or_else(|| a.summary.as_deref().map(first_sentence)),
        season: a.season_number.map(|n| n.to_string()),
        episode: a.episode_number.map(|n| n.to_string()),
        duration_ms: Some(end_ms - start_ms),
        channel_id: Some(channel.to_string()),
        start_ms: Some(start_ms),
        end_ms: Some(end_ms),
        thumbnail: a.image.clone().filter(|i| !i.is_empty()),
        ..Default::default()
    }
}

/// A finished recording: a resume point when it was started and not finished, otherwise a tile
/// in the Recordings row.
pub fn recording_item(base: &str, r: &Recording, weight: i32) -> Item {
    let a = &r.airing;
    let duration_ms = (r.duration * 1000.0) as i64;
    let position_ms = (r.playback_time * 1000.0) as i64;
    let in_progress = r.in_progress();
    let mut item = Item {
        id: format!("rec:{}", r.id),
        kind: if in_progress { ItemKind::Resume } else { ItemKind::Program },
        title: a.title.clone(),
        subtitle: a.episode_title.clone().filter(|s| !s.is_empty()).or_else(|| a.summary.as_deref().map(first_sentence)),
        season: a.season_number.map(|n| n.to_string()),
        episode: a.episode_number.map(|n| n.to_string()),
        duration_ms: Some(duration_ms),
        added_ms: epoch_ms(r.created_at).or(epoch_ms(a.time)),
        thumbnail: a.image.clone().filter(|i| !i.is_empty()),
        channel_name: if a.channel.is_empty() { None } else { Some(a.channel.clone()) },
        genres: a.genres.iter().map(|g| g.trim()).filter(|g| !g.is_empty()).take(sdk::FACT_GENRES).map(String::from).collect(),
        summary: a.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(sdk::FACT_SUMMARY).collect()),
        action: Action::play(format!("{base}/dvr/files/{}/stream.mpg", r.id), a.title.clone()),
        ..Default::default()
    };
    if in_progress {
        item.position_ms = Some(position_ms);
        item.action.start_ms = Some(position_ms);
        item.progress = Some((position_ms as f32 / duration_ms as f32).clamp(0.0, 1.0));
        item.last_used_ms = epoch_ms(r.updated_at);
    } else {
        item.row = Some("recordings".into());
        item.weight = weight;
        item.is_new = !r.watched && position_ms == 0;
    }
    item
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

#[cfg(test)]
mod tests;
