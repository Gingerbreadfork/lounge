//! HDHomeRun: the tuner's channel lineup becomes Live now and the guide, and a channel plays
//! straight from the tuner in the TV's player. The tuner is found through HDHomeRun's discovery
//! service unless an address is given; the guide comes from their guide service with the
//! device's own key, which costs nothing and needs no account.
use lounge_plugin_sdk::{self as sdk, host, t, Action, Item, ItemKind, Kind, Manifest, RefreshContext, SettingKind, SettingSpec};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

pub struct HdHomeRun;

impl sdk::Plugin for HdHomeRun {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.hdhomerun".into(),
            name: "HDHomeRun".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Over-the-air channels and a guide from an HDHomeRun tuner on your network."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Epg],
            // Tuners are found by discovery, so any on the home network may be reached. Discovery,
            // the guide and its pictures are all under hdhomerun.com.
            fetch_hosts: vec!["$device".into(), "local-network".into(), "*.hdhomerun.com".into()],
            refresh_minutes: 60,
            refresh_seconds: 0,
            rows: vec![],
            settings: vec![
                SettingSpec { key: "device".into(), label: t!("Tuner address"), kind: SettingKind::Url, required: false, help: Some(t!("Leave it empty and the tuner is found automatically. Otherwise use its address, like http://192.168.0.20.")), default: None, ..Default::default() },
                SettingSpec { key: "skip_drm".into(), label: t!("Hide channels marked DRM"), kind: SettingKind::Toggle, required: false, help: Some(t!("They cannot play outside HDHomeRun's own app.")), default: Some("true".into()), ..Default::default() },
            ],
            homepage: Some("https://www.hdhomerun.com".into()),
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
        let base = match host::setting("device").filter(|d| !d.trim().is_empty()) {
            // A tuner answers over plain http whatever it is called.
            Some(d) if !d.contains("://") => format!("http://{}", d.trim().trim_end_matches('/')),
            Some(d) => sdk::server_address(&d),
            None => discover()?,
        };
        let device: Discover = get_json(&format!("{base}/discover.json")).map_err(|e| {
            sdk::warn!("{e}");
            t!("No HDHomeRun answered at {address}. Check the tuner and its address, then try again.", address = sdk::address(&base))
        })?;
        let lineup: Vec<LineupEntry> = get_json(&device.lineup_url.clone().unwrap_or_else(|| format!("{base}/lineup.json"))).map_err(|e| {
            sdk::warn!("{e}");
            t!("The HDHomeRun at {address} didn't send its channels. Check the tuner, then try again.", address = sdk::address(&base))
        })?;
        let skip_drm = host::setting("skip_drm").map(|v| v != "false").unwrap_or(true);
        // What the guide is made from, to tell whether one kept from before still belongs.
        let from = format!("{base} {skip_drm}");
        let mut numbers = HashSet::new();
        let mut channels: Vec<&LineupEntry> = lineup.iter().filter(|c| (!skip_drm || c.drm != Some(1)) && !c.url.is_empty() && numbers.insert(c.guide_number.as_str())).collect();
        if channels.is_empty() {
            return Err(match device.friendly_name.as_deref() {
                // Translators: {tuner} is the name the tuner gives itself, such as HDHomeRun FLEX 4K.
                Some(tuner) => t!("{tuner} has no channels yet. Run a channel scan in the HDHomeRun app first.", tuner = tuner),
                None => t!("The tuner has no channels yet. Run a channel scan in the HDHomeRun app first."),
            });
        }
        channels.truncate(sdk::MAX_ITEMS);
        let window_end = ctx.now_ms + i64::from(ctx.window_hours.max(1)) * 3_600_000;
        let mut schedule = sdk::ScheduleBudget::new(sdk::MAX_ITEMS - channels.len());
        let mut logos: HashMap<String, String> = HashMap::new();
        if let Some(auth) = &device.device_auth {
            // The service sends four hours unless asked for more, and at most a day.
            let url = format!("https://api.hdhomerun.com/api/guide?DeviceAuth={}&Duration={}", sdk::url_encode(auth), ctx.window_hours.clamp(1, 24));
            // Read a channel at a time, since a large lineup's guide runs to megabytes.
            let read = host::get_text(&url).and_then(|body| {
                sdk::for_each_in_array(&body, |g: GuideChannel| {
                    if !numbers.contains(g.guide_number.as_str()) {
                        return;
                    }
                    for p in &g.guide {
                        let (start, end) = (p.start_time * 1000, p.end_time * 1000);
                        if end > ctx.now_ms && start < window_end {
                            schedule.push(schedule_item(&g.guide_number, p, start, end));
                        }
                    }
                    if let Some(logo) = g.image_url {
                        logos.entry(g.guide_number).or_insert(logo);
                    }
                })
                .map_err(|e| {
                    sdk::warn!("unexpected answer from {}: {e}", sdk::redact_url(&url));
                    sdk::unreadable("HDHomeRun", &url)
                })
            });
            match read {
                Ok(()) => sdk::guide_shown_from(ctx, &from),
                Err(e) => {
                    sdk::warn!("guide unavailable: {e}");
                    if sdk::last_guide_still_showing_from(ctx, &from) {
                        return Err(sdk::GUIDE_KEPT.into());
                    }
                    sdk::no_guide_shown();
                }
            }
        } else {
            sdk::no_guide_shown();
        }
        let mut items: Vec<Item> = channels.iter().map(|c| channel_item(c, logos.get(&c.guide_number).cloned())).collect();
        let schedule = schedule.finish();
        sdk::info!("{} channels, {} programmes from {}", channels.len(), schedule.len(), device.friendly_name.as_deref().unwrap_or("the tuner"));
        items.extend(schedule);
        Ok(items)
    }
}

sdk::export_plugin!(HdHomeRun);

#[derive(Deserialize, Default)]
struct Discover {
    #[serde(rename = "FriendlyName")]
    friendly_name: Option<String>,
    #[serde(rename = "DeviceAuth")]
    device_auth: Option<String>,
    #[serde(rename = "LineupURL")]
    lineup_url: Option<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct LineupEntry {
    #[serde(rename = "GuideNumber", default)]
    pub guide_number: String,
    #[serde(rename = "GuideName", default)]
    pub guide_name: String,
    #[serde(rename = "URL", default)]
    pub url: String,
    #[serde(rename = "HD")]
    pub hd: Option<i64>,
    #[serde(rename = "DRM")]
    pub drm: Option<i64>,
    #[serde(rename = "Favorite")]
    pub favorite: Option<i64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct GuideChannel {
    #[serde(rename = "GuideNumber", default)]
    pub guide_number: String,
    #[serde(rename = "GuideName", default)]
    pub guide_name: String,
    #[serde(rename = "ImageURL")]
    pub image_url: Option<String>,
    #[serde(rename = "Guide", default)]
    pub guide: Vec<Programme>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Programme {
    #[serde(rename = "StartTime", default)]
    pub start_time: i64,
    #[serde(rename = "EndTime", default)]
    pub end_time: i64,
    #[serde(rename = "Title", default)]
    pub title: String,
    #[serde(rename = "EpisodeTitle")]
    pub episode_title: Option<String>,
    #[serde(rename = "EpisodeNumber")]
    pub episode_number: Option<String>,
    #[serde(rename = "Synopsis")]
    pub synopsis: Option<String>,
    #[serde(rename = "ImageURL")]
    pub image_url: Option<String>,
}

/// Asks HDHomeRun's discovery service which tuners share this network's address.
fn discover() -> Result<String, String> {
    #[derive(Deserialize)]
    struct Found {
        #[serde(rename = "BaseURL")]
        base_url: Option<String>,
        #[serde(rename = "LocalIP")]
        local_ip: Option<String>,
        #[serde(rename = "LineupURL")]
        lineup_url: Option<String>,
    }
    let found: Vec<Found> = get_json("https://ipv4-api.hdhomerun.com/discover").map_err(|e| {
        sdk::warn!("{e}");
        t!("Could not look for tuners. Check the TV's internet connection, or enter the tuner's address in the plugin's settings.")
    })?;
    found
        .into_iter()
        .filter(|f| f.lineup_url.is_some())
        .find_map(|f| f.base_url.or_else(|| f.local_ip.map(|ip| format!("http://{ip}"))))
        .ok_or_else(|| t!("No HDHomeRun tuner was found on this network. Enter its address in the plugin's settings."))
}

fn get_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    parse(url, &host::get_text(url)?)
}

fn parse<T: serde::de::DeserializeOwned>(url: &str, body: &str) -> Result<T, String> {
    serde_json::from_str(body).map_err(|e| {
        sdk::warn!("unexpected answer from {}: {e}", sdk::redact_url(url));
        sdk::unreadable("HDHomeRun", url)
    })
}

pub fn channel_item(c: &LineupEntry, logo: Option<String>) -> Item {
    Item {
        id: format!("ch:{}", c.guide_number),
        kind: ItemKind::Channel,
        title: c.guide_name.clone(),
        channel_id: Some(c.guide_number.clone()),
        channel_name: Some(c.guide_name.clone()),
        channel_number: Some(c.guide_number.clone()),
        logo,
        weight: if c.favorite == Some(1) { 10 } else { 0 },
        action: Action::play(c.url.clone(), c.guide_name.clone()),
        ..Default::default()
    }
}

pub fn schedule_item(channel: &str, p: &Programme, start_ms: i64, end_ms: i64) -> Item {
    let (season, episode) = p.episode_number.as_deref().map(parse_episode).unwrap_or((None, None));
    Item {
        id: format!("prog:{channel}:{}", p.start_time),
        kind: ItemKind::Schedule,
        title: p.title.clone(),
        subtitle: p.episode_title.clone().or_else(|| p.synopsis.as_deref().map(first_sentence)),
        season,
        episode,
        channel_id: Some(channel.to_string()),
        start_ms: Some(start_ms),
        end_ms: Some(end_ms),
        thumbnail: p.image_url.clone(),
        ..Default::default()
    }
}

/// "S02E04" → ("2", "4"); other shapes give nothing rather than nonsense.
pub fn parse_episode(s: &str) -> (Option<String>, Option<String>) {
    let s = s.trim().to_ascii_uppercase();
    let rest = match s.strip_prefix('S') {
        Some(r) => r,
        None => return (None, None),
    };
    let (season, episode) = match rest.split_once('E') {
        Some(x) => x,
        None => return (None, None),
    };
    match (season.parse::<u32>(), episode.parse::<u32>()) {
        (Ok(sn), Ok(ep)) => (Some(sn.to_string()), Some(ep.to_string())),
        _ => (None, None),
    }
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
    fn lineup_and_guide_become_channels_and_programmes() {
        let lineup: Vec<LineupEntry> = serde_json::from_str(r#"[
            {"GuideNumber": "7.1", "GuideName": "ABC", "URL": "http://192.168.0.20:5004/auto/v7.1", "HD": 1, "Favorite": 1},
            {"GuideNumber": "9.2", "GuideName": "Shop", "URL": "http://192.168.0.20:5004/auto/v9.2", "DRM": 1}
        ]"#).unwrap();
        let guide: Vec<GuideChannel> = serde_json::from_str(r#"[{"GuideNumber": "7.1", "GuideName": "ABC", "ImageURL": "https://img.hdhomerun.com/channels/7.png",
            "Guide": [{"StartTime": 1760800000, "EndTime": 1760803600, "Title": "News", "EpisodeNumber": "S12E04", "Synopsis": "Tonight. And more.", "ImageURL": "https://img/news.jpg"}]}]"#).unwrap();
        let ch = channel_item(&lineup[0], guide[0].image_url.clone());
        assert_eq!(ch.kind, ItemKind::Channel);
        assert_eq!(ch.channel_number.as_deref(), Some("7.1"));
        assert_eq!(ch.action.play.as_deref(), Some("http://192.168.0.20:5004/auto/v7.1"));
        assert_eq!(ch.weight, 10);
        assert!(lineup[1].drm == Some(1));
        let p = &guide[0].guide[0];
        let s = schedule_item("7.1", p, p.start_time * 1000, p.end_time * 1000);
        assert_eq!(s.kind, ItemKind::Schedule);
        assert_eq!((s.season.as_deref(), s.episode.as_deref()), (Some("12"), Some("4")));
        assert_eq!(s.subtitle.as_deref(), Some("Tonight."));
        assert_eq!((s.start_ms, s.end_ms), (Some(1760800000000), Some(1760803600000)));
    }

    #[test]
    fn reaches_hdhomerun_services_and_no_other_public_host() {
        let m = <HdHomeRun as sdk::Plugin>::manifest();
        m.validate().unwrap();
        for host in ["ipv4-api.hdhomerun.com", "api.hdhomerun.com", "img.hdhomerun.com", "192.168.0.20", "hdhomerun.local"] {
            assert!(m.allows_host(host), "{host}");
        }
        assert!(!m.allows_host("example.com"));
    }

    #[test]
    fn errors_never_show_the_device_key() {
        let e = parse::<Vec<GuideChannel>>("https://api.hdhomerun.com/api/guide?DeviceAuth=SECRETKEY", "<html>").unwrap_err();
        assert_eq!(e, "HDHomeRun at api.hdhomerun.com/api/guide?… sent a reply this plugin can't read.");
    }

    #[test]
    fn the_guide_is_asked_for_the_whole_window() {
        let tv = sdk::testing::Host::of::<HdHomeRun>();
        let now = 1_765_000_800_000;
        let hour = 3600;
        let at = now / 1000;
        tv.set("device", "http://192.168.0.20")
            .answer("http://192.168.0.20/discover.json", r#"{"FriendlyName": "HDHomeRun FLEX", "DeviceAuth": "key"}"#)
            .answer("http://192.168.0.20/lineup.json", r#"[{"GuideNumber": "7.1", "GuideName": "ABC", "URL": "http://192.168.0.20:5004/auto/v7.1"}]"#)
            .answer(
                "https://api.hdhomerun.com/api/guide?DeviceAuth=key&Duration=12",
                &serde_json::json!([{"GuideNumber": "9.9", "ImageURL": "https://img/other.png"}, {"GuideNumber": "7.1", "ImageURL": "https://img/abc.png", "Guide": [
                    {"StartTime": at, "EndTime": at + hour, "Title": "News"},
                    {"StartTime": at + 8 * hour, "EndTime": at + 9 * hour, "Title": "Late film"}
                ]}])
                .to_string(),
            );
        tv.at(now);
        let items = <HdHomeRun as sdk::Plugin>::refresh(&RefreshContext { now_ms: now, window_hours: 12, ..Default::default() }).unwrap();
        let titles: Vec<&str> = items.iter().filter(|i| i.kind == ItemKind::Schedule).map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["News", "Late film"]);
        assert_eq!(items[0].logo.as_deref(), Some("https://img/abc.png"));
    }

    #[test]
    fn episode_strings() {
        assert_eq!(parse_episode("S02E04"), (Some("2".into()), Some("4".into())));
        assert_eq!(parse_episode("E04"), (None, None));
        assert_eq!(parse_episode("Part 2"), (None, None));
    }
}
