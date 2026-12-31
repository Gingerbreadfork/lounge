//! HDHomeRun: the channel lineup of each tuner becomes Live now and the guide, and a channel
//! plays straight from its tuner in the TV's player. The tuners are found through HDHomeRun's
//! discovery service unless an address is given; the guide comes from their guide service with
//! the devices' own keys, which costs nothing and needs no account.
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
        let typed = host::setting("device").filter(|d| !d.trim().is_empty()).map(|d| match d.contains("://") {
            true => sdk::server_address(&d),
            // A tuner answers over plain http whatever it is called.
            false => format!("http://{}", d.trim().trim_end_matches('/')),
        });
        let bases = match typed {
            Some(base) => vec![base],
            None => discover()?,
        };
        // Every tuner that answers gives its channels. One that is off is passed over while
        // another answers, and said on the plugin's page.
        let mut tuners = Vec::new();
        let mut failures = Vec::new();
        for base in bases.into_iter().take(MOST_TUNERS) {
            let device = get_json::<Discover>(&format!("{base}/discover.json")).map_err(|e| {
                sdk::warn!("{e}");
                t!("No HDHomeRun answered at {address}. Check the tuner and its address, then try again.", address = sdk::address(&base))
            });
            let lineup = device.and_then(|device| {
                let lineup = get_json::<Vec<LineupEntry>>(&device.lineup_url.clone().unwrap_or_else(|| format!("{base}/lineup.json"))).map_err(|e| {
                    sdk::warn!("{e}");
                    t!("The HDHomeRun at {address} didn't send its channels. Check the tuner, then try again.", address = sdk::address(&base))
                })?;
                Ok((device, lineup))
            });
            match lineup {
                Ok((device, lineup)) => tuners.push(Tuner { base, device, lineup }),
                Err(e) => failures.push(e),
            }
        }
        if tuners.is_empty() {
            return Err(failures.swap_remove(0));
        }
        sdk::note_failures(failures.iter().map(String::as_str));
        let skip_drm = host::setting("skip_drm").map(|v| v != "false").unwrap_or(true);
        // Within one tuner the first entry at a number stands for it. A channel another tuner has
        // too is listed once, and a number that is another channel there has an id of its own.
        let mut channels: Vec<(String, &LineupEntry)> = Vec::new();
        let mut at_number: HashMap<&str, Vec<usize>> = HashMap::new();
        // The channels listed from each tuner, by their number.
        let mut listed_from: Vec<HashMap<&str, usize>> = Vec::new();
        for tuner in &tuners {
            let mut own = HashSet::new();
            let mut listed = HashMap::new();
            for c in tuner.lineup.iter().filter(|c| (!skip_drm || c.drm != Some(1)) && !c.url.is_empty()) {
                let same = at_number.entry(c.guide_number.as_str()).or_default();
                if !own.insert(c.guide_number.as_str()) || same.iter().any(|n| same_name(&channels[*n].1.guide_name, &c.guide_name)) {
                    continue;
                }
                let id = match same.first() {
                    Some(first) => {
                        sdk::info!("channel {} is {} and also {}; both are listed", c.guide_number, channels[*first].1.guide_name, c.guide_name);
                        format!("{}~{}", c.guide_number, same.len() + 1)
                    }
                    None => c.guide_number.clone(),
                };
                same.push(channels.len());
                listed.insert(c.guide_number.as_str(), channels.len());
                channels.push((id, c));
            }
            listed_from.push(listed);
        }
        let name = tuners[0].device.friendly_name.as_deref().filter(|_| tuners.len() == 1);
        if channels.is_empty() {
            return Err(match name {
                // Translators: {tuner} is the name the tuner gives itself, such as HDHomeRun FLEX 4K.
                Some(tuner) => t!("{tuner} has no channels yet. Run a channel scan in the HDHomeRun app first.", tuner = tuner),
                None => t!("The tuner has no channels yet. Run a channel scan in the HDHomeRun app first."),
            });
        }
        channels.truncate(sdk::MAX_ITEMS);
        let window_end = ctx.now_ms + i64::from(ctx.window_hours.max(1)) * 3_600_000;
        let mut schedule = sdk::ScheduleBudget::new(sdk::MAX_ITEMS - channels.len());
        let mut logos: HashMap<String, String> = HashMap::new();
        // Each tuner's guide is asked for with its own key and goes by number to the channels
        // listed from that tuner. One that added no channel has nothing to ask for.
        let (mut came, mut failed) = (Vec::new(), Vec::new());
        for (tuner, listed) in tuners.iter().zip(&listed_from) {
            let Some(auth) = tuner.device.device_auth.as_deref().filter(|_| !listed.is_empty()) else { continue };
            // The service sends four hours unless asked for more, and at most a day.
            let url = format!("https://api.hdhomerun.com/api/guide?DeviceAuth={}&Duration={}", sdk::url_encode(auth), ctx.window_hours.clamp(1, 24));
            // Read a channel at a time, since a large lineup's guide runs to megabytes.
            let read = host::get_text(&url).and_then(|body| {
                sdk::for_each_in_array(&body, |g: GuideChannel| {
                    let Some((id, _)) = listed.get(g.guide_number.as_str()).and_then(|n| channels.get(*n)) else { return };
                    for p in &g.guide {
                        let (start, end) = (p.start_time * 1000, p.end_time * 1000);
                        if end > ctx.now_ms && start < window_end {
                            schedule.push(schedule_item(id, p, start, end));
                        }
                    }
                    if let Some(logo) = g.image_url {
                        logos.entry(id.clone()).or_insert(logo);
                    }
                })
                .map_err(|e| {
                    sdk::warn!("unexpected answer from {}: {e}", sdk::redact_url(&url));
                    sdk::unreadable("HDHomeRun", &url)
                })
            });
            match read {
                Ok(()) => came.push(tuner.base.as_str()),
                Err(e) => {
                    sdk::warn!("guide unavailable: {e}");
                    failed.push(tuner.base.as_str());
                }
            }
        }
        // The guide on show is kept while a tuner it came from fails, when that is the first
        // tuner or no other tuner has brought one to show in its place.
        let made_from = |tuners: &[&str]| format!("{} {skip_drm}", tuners.join(" "));
        let noted = host::kv_get_string(GUIDE_TUNERS_KEY).unwrap_or_else(|| tuners[0].base.clone());
        let noted: Vec<&str> = noted.lines().collect();
        if sdk::last_guide_still_showing_from(ctx, &made_from(&noted)) && failed.iter().any(|tuner| noted.contains(tuner)) {
            let another_came = came.iter().any(|tuner| !noted.contains(tuner));
            if failed.contains(&tuners[0].base.as_str()) || !another_came {
                return Err(sdk::GUIDE_KEPT.into());
            }
        }
        // What the guide is made from is noted, to tell whether one kept from before still belongs.
        if came.is_empty() {
            sdk::no_guide_shown();
            host::kv_delete(GUIDE_TUNERS_KEY);
        } else {
            sdk::guide_shown_from(ctx, &made_from(&came));
            if host::kv_get_string(GUIDE_TUNERS_KEY).as_deref() != Some(came.join("\n").as_str()) {
                host::kv_set(GUIDE_TUNERS_KEY, came.join("\n").as_bytes());
            }
        }
        let mut items: Vec<Item> = channels.iter().map(|(id, c)| channel_item(c, id, logos.get(id).cloned())).collect();
        let schedule = schedule.finish();
        let whence = if tuners.len() == 1 { name.unwrap_or("the tuner").to_string() } else { format!("{} tuners", tuners.len()) };
        sdk::info!("{} channels, {} programmes from {whence}", channels.len(), schedule.len());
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

/// The most tuners read in one refresh.
const MOST_TUNERS: usize = 4;
/// The tuners the guide on show came from, a line each. Without it that is the first tuner.
const GUIDE_TUNERS_KEY: &str = "guide_tuners";

/// A tuner that answered, with what it says of itself and its channels.
struct Tuner {
    base: String,
    device: Discover,
    lineup: Vec<LineupEntry>,
}

/// Asks HDHomeRun's discovery service which tuners share this network's address.
fn discover() -> Result<Vec<String>, String> {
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
    let mut bases: Vec<String> = Vec::new();
    for base in found.into_iter().filter(|f| f.lineup_url.is_some()).filter_map(|f| f.base_url.or_else(|| f.local_ip.map(|ip| format!("http://{ip}")))) {
        let base = base.trim_end_matches('/').to_string();
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    if bases.is_empty() {
        return Err(t!("No HDHomeRun tuner was found on this network. Enter its address in the plugin's settings."));
    }
    Ok(bases)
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

/// Whether two names at one number are one channel's: the same letters and digits, whether or
/// not either says HD, SD or DT.
fn same_name(a: &str, b: &str) -> bool {
    let plain = |name: &str| {
        let lower = name.to_lowercase();
        let words: String = lower.split(|c: char| !c.is_alphanumeric()).filter(|word| !matches!(*word, "hd" | "sd" | "dt")).collect();
        ["hd", "sd", "dt"].iter().find_map(|end| words.strip_suffix(end).filter(|rest| !rest.is_empty()).map(str::to_string)).unwrap_or(words)
    };
    plain(a) == plain(b)
}

/// A channel as the lineup gives it, under `id`, which is its number unless another channel
/// has that number too.
pub fn channel_item(c: &LineupEntry, id: &str, logo: Option<String>) -> Item {
    Item {
        id: format!("ch:{id}"),
        kind: ItemKind::Channel,
        title: c.guide_name.clone(),
        channel_id: Some(id.to_string()),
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
mod tests {
    use super::*;

    #[test]
    fn a_long_synopsis_is_cut_between_words() {
        assert_eq!(first_sentence("Tonight. And more."), "Tonight.");
        assert_eq!(first_sentence(" A short one with no end "), "A short one with no end");
        let long = format!("{} unfinished", "word ".repeat(23));
        let cut = first_sentence(&long);
        assert_eq!(cut, format!("{}…", "word ".repeat(23).trim_end()));
        assert_eq!(first_sentence(&format!("{}\u{a0}éééééé tail", "é".repeat(115))), format!("{}…", "é".repeat(115)));
        assert_eq!(first_sentence(&"word\n".repeat(30)), format!("{}…", "word\n".repeat(24).trim_end()));
        assert_eq!(first_sentence(&"word\t".repeat(30)), format!("{}…", "word\t".repeat(24).trim_end()));
        // Letters are counted, however many bytes each takes.
        assert_eq!(first_sentence(&"é".repeat(120)), "é".repeat(120));
        assert_eq!(first_sentence("今晚播出。明天重播。"), "今晚播出。");
        assert_eq!(first_sentence(&format!("BBC {}", "地球".repeat(100))), format!("BBC {}地…", "地球".repeat(57)));
        assert_eq!(first_sentence(&"слово ".repeat(30)), format!("{}…", "слово ".repeat(20).trim_end()));
        assert_eq!(first_sentence(&format!("{}. Потом.", "слово ".repeat(15).trim_end())), format!("{}.", "слово ".repeat(15).trim_end()));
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
        let ch = channel_item(&lineup[0], "7.1", guide[0].image_url.clone());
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

    /// A network where discovery finds two tuners and a recorder.
    fn two_found() -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<HdHomeRun>();
        tv.answer(
            "https://ipv4-api.hdhomerun.com/discover",
            r#"[{"DeviceID":"1","LocalIP":"192.168.0.20","BaseURL":"http://192.168.0.20","LineupURL":"http://192.168.0.20/lineup.json"},
                {"StorageID":"s","LocalIP":"192.168.0.9","BaseURL":"http://192.168.0.9","StorageURL":"http://192.168.0.9/recorded_files.json"},
                {"DeviceID":"2","LocalIP":"192.168.0.21","LineupURL":"http://192.168.0.21/lineup.json"}]"#,
        );
        tv
    }

    /// The same network with the second tuner answering: two channels, one of which the first has too.
    fn two_tuners() -> sdk::testing::Host {
        let tv = two_found();
        tv.answer("http://192.168.0.21/discover.json", r#"{"FriendlyName": "HDHomeRun FLEX", "DeviceAuth": "two"}"#);
        tv.answer("http://192.168.0.21/lineup.json", r#"[{"GuideNumber": "7.1", "GuideName": "ABC", "URL": "http://192.168.0.21:5004/auto/v7.1"}, {"GuideNumber": "9.1", "GuideName": "Nine", "URL": "http://192.168.0.21:5004/auto/v9.1"}]"#);
        tv
    }

    fn channels(tv: &sdk::testing::Host) -> Result<Vec<(String, String)>, String> {
        let items = <HdHomeRun as sdk::Plugin>::refresh(&tv.context())?;
        Ok(items.into_iter().filter(|i| i.kind == ItemKind::Channel).map(|i| (i.title, i.action.play.unwrap_or_default())).collect())
    }

    fn note(tv: &sdk::testing::Host) -> Option<String> {
        tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap())
    }

    #[test]
    fn a_tuner_that_is_off_is_passed_over_for_one_that_answers() {
        let tv = two_tuners();
        tv.fail("GET", "http://192.168.0.20/discover.json", "Nothing answered at http://192.168.0.20/discover.json.");
        tv.answer("https://api.hdhomerun.com/api/guide?DeviceAuth=two&Duration=12", "[]");
        let pair = |name: &str, url: &str| (name.to_string(), url.to_string());
        assert_eq!(channels(&tv).unwrap(), [pair("ABC", "http://192.168.0.21:5004/auto/v7.1"), pair("Nine", "http://192.168.0.21:5004/auto/v9.1")]);
        // The plugin's page says which one did not answer.
        assert_eq!(note(&tv).as_deref(), Some("No HDHomeRun answered at 192.168.0.20. Check the tuner and its address, then try again."));
        assert!(!tv.requests().iter().any(|r| r.url.contains("192.168.0.9")), "a recorder is no tuner");
        drop(tv);

        // With none of them answering the refresh fails, and names the first.
        let tv = two_found();
        tv.fail("GET", "http://192.168.0.20/discover.json", "Nothing answered.").fail("GET", "http://192.168.0.21/discover.json", "Nothing answered.");
        assert_eq!(channels(&tv).unwrap_err(), "No HDHomeRun answered at 192.168.0.20. Check the tuner and its address, then try again.");
    }

    const AT: i64 = 1_765_000_800;

    /// A channel of a lineup: its number, its name and whether it is marked DRM.
    type Listed<'a> = (&'a str, &'a str, bool);
    /// A channel of a guide with one programme, an hour after the one before: its number, its
    /// name and the programme's title.
    type Guided<'a> = (&'a str, &'a str, &'a str);

    /// A TV on a network where discovery finds these tuners, each with its lineup and the guide
    /// its key brings. The first is at 192.168.0.20 with the key k0, the next at .21 with k1.
    fn network(tuners: &[(&[Listed], &[Guided])]) -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<HdHomeRun>();
        tv.at(AT * 1000);
        network_on(&tv, tuners);
        tv
    }

    /// The answers of [`network`], added to those `tv` already has.
    fn network_on<'a>(tv: &'a sdk::testing::Host, tuners: &[(&[Listed], &[Guided])]) -> &'a sdk::testing::Host {
        let found: Vec<String> = (0..tuners.len()).map(|n| format!(r#"{{"BaseURL":"http://192.168.0.{0}","LineupURL":"http://192.168.0.{0}/lineup.json"}}"#, 20 + n)).collect();
        tv.answer("https://ipv4-api.hdhomerun.com/discover", &format!("[{}]", found.join(",")));
        for (n, (lineup, guide)) in tuners.iter().enumerate() {
            let base = format!("http://192.168.0.{}", 20 + n);
            let lineup: Vec<serde_json::Value> = lineup.iter().map(|(number, name, drm)| serde_json::json!({"GuideNumber": number, "GuideName": name, "DRM": i64::from(*drm), "URL": format!("{base}:5004/auto/v{number}")})).collect();
            let guide: Vec<serde_json::Value> =
                guide.iter().enumerate().map(|(hour, (number, name, title))| serde_json::json!({"GuideNumber": number, "GuideName": name, "ImageURL": format!("https://img/{title}.png"), "Guide": [{"StartTime": AT + 3600 * hour as i64, "EndTime": AT + 3600 * (hour as i64 + 1), "Title": title}]})).collect();
            tv.answer(&format!("{base}/discover.json"), &format!(r#"{{"DeviceAuth": "k{n}"}}"#));
            tv.answer(&format!("{base}/lineup.json"), &serde_json::Value::from(lineup).to_string());
            tv.answer(&format!("https://api.hdhomerun.com/api/guide?DeviceAuth=k{n}&Duration=12"), &serde_json::Value::from(guide).to_string());
        }
        tv
    }

    /// The channels a refresh lists, as "id name", and what is on each, as "channel title".
    fn shown(tv: &sdk::testing::Host) -> (Vec<String>, Vec<String>) {
        let items = <HdHomeRun as sdk::Plugin>::refresh(&tv.context()).unwrap();
        let channels = items.iter().filter(|i| i.kind == ItemKind::Channel).map(|i| format!("{} {}", i.id, i.title)).collect();
        let mut on: Vec<String> = items.iter().filter(|i| i.kind == ItemKind::Schedule).map(|i| format!("{} {}", i.channel_id.as_deref().unwrap(), i.title)).collect();
        on.sort();
        (channels, on)
    }

    /// The keys the guide was asked for with, in the order of the requests.
    fn guides_asked(tv: &sdk::testing::Host) -> Vec<String> {
        tv.requests().iter().filter_map(|r| r.url.strip_prefix("https://api.hdhomerun.com/api/guide?DeviceAuth=")).map(|rest| rest.trim_end_matches("&Duration=12").to_string()).collect()
    }

    #[test]
    fn every_tuner_found_gives_its_channels_and_each_its_own_guide() {
        let first: (&[Listed], &[Guided]) = (&[("2.1", "Two", false), ("7.1", "ABC", false)], &[("2.1", "Two", "Film"), ("7.1", "ABC", "Seven")]);
        let second: (&[Listed], &[Guided]) = (&[("7.1", "ABC", false), ("9.1", "Nine", false)], &[("7.1", "ABC", "Seven elsewhere"), ("9.1", "Nine", "News")]);
        let tv = network(&[first, second]);
        // A channel both have is listed once, from the tuner found first, with that tuner's guide.
        assert_eq!(shown(&tv), (vec!["ch:2.1 Two".into(), "ch:7.1 ABC".into(), "ch:9.1 Nine".into()], vec!["2.1 Film".into(), "7.1 Seven".into(), "9.1 News".into()]));
        assert_eq!(guides_asked(&tv), ["k0", "k1"]);
        assert_eq!(note(&tv), None);
        assert!(tv.logs().iter().any(|line| line == "info: 3 channels, 3 programmes from 2 tuners"), "{:?}", tv.logs());
        let pictured: Vec<Option<String>> = <HdHomeRun as sdk::Plugin>::refresh(&tv.context()).unwrap().into_iter().filter(|i| i.kind == ItemKind::Channel).map(|i| i.logo).collect();
        assert_eq!(pictured, ["Film", "Seven", "News"].map(|title| Some(format!("https://img/{title}.png"))));

        // A typed address is the only tuner asked, and a tuner that gives itself no name is still one tuner.
        tv.set("device", "192.168.0.21");
        assert_eq!(shown(&tv), (vec!["ch:7.1 ABC".into(), "ch:9.1 Nine".into()], vec!["7.1 Seven elsewhere".into(), "9.1 News".into()]));
        assert_eq!(guides_asked(&tv).last().map(String::as_str), Some("k1"));
        assert!(tv.logs().iter().any(|line| line == "info: 2 channels, 2 programmes from the tuner"), "{:?}", tv.logs());
    }

    #[test]
    fn a_number_two_tuners_give_to_different_channels_is_kept_for_both() {
        let first: (&[Listed], &[Guided]) = (&[("1", "Das Erste", false), ("2", "arte", false)], &[("1", "ARD", "Tagesschau"), ("2", "arte", "Karambolage")]);
        let second: (&[Listed], &[Guided]) = (&[("1", "ZDF", false), ("2", "ARTE HD", false)], &[("1", "ZDF", "heute"), ("2", "arte", "Elsewhere")]);
        let tv = network(&[first, second]);
        // Each channel at 1 has what its own tuner's guide has at 1, whatever the guide calls it.
        assert_eq!(shown(&tv), (vec!["ch:1 Das Erste".into(), "ch:2 arte".into(), "ch:1~2 ZDF".into()], vec!["1 Tagesschau".into(), "1~2 heute".into(), "2 Karambolage".into()]));
        assert!(tv.logs().iter().any(|line| line == "info: channel 1 is Das Erste and also ZDF; both are listed"), "{:?}", tv.logs());
        drop(tv);

        // A third tuner's entry is compared with every channel at the number.
        let third: (&[Listed], &[Guided]) = (&[("1", "zdf-hd", false)], &[("1", "ZDF", "heute too")]);
        let tv = network(&[first, second, third]);
        assert_eq!(shown(&tv).0, ["ch:1 Das Erste", "ch:2 arte", "ch:1~2 ZDF"]);
        assert_eq!(guides_asked(&tv), ["k0", "k1"]);
        drop(tv);
        let third: (&[Listed], &[Guided]) = (&[("1", "RTL", false)], &[("1", "RTL", "Punkt 12")]);
        let tv = network(&[first, second, third]);
        assert_eq!(shown(&tv), (vec!["ch:1 Das Erste".into(), "ch:2 arte".into(), "ch:1~2 ZDF".into(), "ch:1~3 RTL".into()], vec!["1 Tagesschau".into(), "1~2 heute".into(), "1~3 Punkt 12".into(), "2 Karambolage".into()]));
    }

    #[test]
    fn a_channel_never_shows_what_another_tuner_s_guide_has_at_its_number() {
        // The guide knows 7.1 by the second tuner's name for it, and the first still shows the news.
        let first: (&[Listed], &[Guided]) = (&[("7.1", "WABC-DT", false)], &[("7.1", "ABC 7", "News")]);
        let second: (&[Listed], &[Guided]) = (&[("7.1", "ABC 7", false)], &[("7.1", "ABC 7", "News")]);
        assert_eq!(shown(&network(&[first, second])), (vec!["ch:7.1 WABC-DT".into(), "ch:7.1~2 ABC 7".into()], vec!["7.1 News".into(), "7.1~2 News".into()]));

        // Only the second tuner's guide has number 1, so the first tuner's channel there shows nothing.
        let first: (&[Listed], &[Guided]) = (&[("1", "Das Erste", false), ("2", "arte", false)], &[("2", "arte", "Karambolage")]);
        let second: (&[Listed], &[Guided]) = (&[("1", "RTL", false)], &[("1", "RTL", "Punkt 12")]);
        assert_eq!(shown(&network(&[first, second])).1, ["1~2 Punkt 12", "2 Karambolage"]);

        // A channel marked DRM is left out, and its programmes do not go to another tuner's channel at its number.
        let first: (&[Listed], &[Guided]) = (&[("5", "Pay", true), ("6", "Six", false)], &[("5", "Pay", "Film"), ("6", "Six", "Quiz")]);
        let second: (&[Listed], &[Guided]) = (&[("5", "Free", false)], &[("5", "Free", "Talk")]);
        let tv = network(&[first, second]);
        assert_eq!(shown(&tv), (vec!["ch:6 Six".into(), "ch:5 Free".into()], vec!["5 Talk".into(), "6 Quiz".into()]));
        // With the setting off both are listed, each with its own.
        tv.set("skip_drm", "false");
        assert_eq!(shown(&tv), (vec!["ch:5 Pay".into(), "ch:6 Six".into(), "ch:5~2 Free".into()], vec!["5 Film".into(), "5~2 Talk".into(), "6 Quiz".into()]));
    }

    #[test]
    fn one_channel_written_two_ways_is_one_channel_with_its_guide() {
        assert!(same_name("WABC-HD", "wabc") && same_name("WABCDT", "WABC HD") && same_name("ABC 7", "abc7") && same_name("ARTE", "arte SD"));
        assert!(!same_name("Das Erste", "ZDF") && !same_name("ESPN", "ESPN 2") && !same_name("WABC", "WABC2"));
        // Two tuners name the channel at 7.1 each in its own way, and the guide in a third.
        let first: (&[Listed], &[Guided]) = (&[("7.1", "WABC-HD", false)], &[("7.1", "ABC 7", "News")]);
        let second: (&[Listed], &[Guided]) = (&[("7.1", "WABC", false)], &[("7.1", "ABC 7", "News")]);
        let tv = network(&[first, second]);
        assert_eq!(shown(&tv), (vec!["ch:7.1 WABC-HD".into()], vec!["7.1 News".into()]));
        // The second tuner added no channel, so its guide is not asked for.
        assert_eq!(guides_asked(&tv), ["k0"]);
        drop(tv);

        // One tuner lists the number twice under two names, and the first stands for it. Its guide
        // goes by number alone, even where it has the number twice.
        let only: (&[Listed], &[Guided]) = (&[("7.1", "WABC", false), ("7.1", "Other", false)], &[("7.1", "ABC 7", "News"), ("7.1", "Other", "Late film")]);
        let tv = network(&[only]);
        assert_eq!(shown(&tv), (vec!["ch:7.1 WABC".into()], vec!["7.1 Late film".into(), "7.1 News".into()]));
    }

    /// Two tuners with a channel and a guide each, the first at 2.1 and the second at 9.1.
    fn two_with_guides() -> sdk::testing::Host {
        let first: (&[Listed], &[Guided]) = (&[("2.1", "Two", false)], &[("2.1", "Two", "Film")]);
        let second: (&[Listed], &[Guided]) = (&[("9.1", "Nine", false)], &[("9.1", "Nine", "News")]);
        network(&[first, second])
    }

    fn guide_fails(tv: &sdk::testing::Host, key: &str) {
        tv.fail("GET", &format!("https://api.hdhomerun.com/api/guide?DeviceAuth={key}&Duration=12"), "Nothing answered.");
    }

    #[test]
    fn a_kept_guide_belongs_to_the_tuners_it_came_from() {
        let refresh = |tv: &sdk::testing::Host| <HdHomeRun as sdk::Plugin>::refresh(&tv.context()).map(|items| items.len());
        let noted = |tv: &sdk::testing::Host| (tv.kept("sdk:guide_from").map(|sum| String::from_utf8(sum).unwrap()), tv.kept(GUIDE_TUNERS_KEY).map(|tuners| String::from_utf8(tuners).unwrap()));
        let made_from = |tuners: &str| Some(sdk::sum(&format!("{tuners} true")));
        // One tuner's guide is noted as made from its address and the setting, with nothing more.
        let only: (&[Listed], &[Guided]) = (&[("2.1", "Two", false)], &[("2.1", "Two", "Film")]);
        let tv = network(&[only]);
        guide_fails(&tv, "k0");
        assert_eq!(refresh(&tv), Ok(2));
        assert_eq!(noted(&tv), (made_from("http://192.168.0.20"), Some("http://192.168.0.20".into())));
        // A guide noted with no word of its tuners is the first tuner's, and is kept when that one's fails.
        host::kv_delete(GUIDE_TUNERS_KEY);
        assert_eq!(refresh(&tv).unwrap_err(), sdk::GUIDE_KEPT);
        // A setting changed since is another guide, so the channels go on without one.
        tv.set("skip_drm", "false");
        assert_eq!(refresh(&tv), Ok(1));
        assert_eq!(noted(&tv), (None, None));
        drop(tv);

        // With both guides on show, the second failing keeps them, since nothing new came to show.
        let tv = two_with_guides();
        guide_fails(&tv, "k1");
        assert_eq!(refresh(&tv), Ok(4));
        assert_eq!(noted(&tv), (made_from("http://192.168.0.20 http://192.168.0.21"), Some("http://192.168.0.20\nhttp://192.168.0.21".into())));
        assert_eq!(refresh(&tv).unwrap_err(), sdk::GUIDE_KEPT);
        drop(tv);

        // So does the first failing, though the second comes.
        let tv = two_with_guides();
        guide_fails(&tv, "k0");
        assert_eq!(refresh(&tv), Ok(4));
        assert_eq!(refresh(&tv).unwrap_err(), sdk::GUIDE_KEPT);
        assert_eq!(guides_asked(&tv), ["k0", "k1", "k0", "k1"]);
        drop(tv);

        // And the first failing in the refresh where the second tuner has gone.
        let tv = two_with_guides();
        guide_fails(&tv, "k0");
        tv.fail("GET", "http://192.168.0.21/discover.json", "Nothing answered.");
        assert_eq!(refresh(&tv), Ok(4));
        assert_eq!(refresh(&tv).unwrap_err(), sdk::GUIDE_KEPT);
    }

    #[test]
    fn a_guide_that_fails_does_not_hold_back_one_that_has_something_new() {
        let first: (&[Listed], &[Guided]) = (&[("2.1", "Two", false)], &[("2.1", "Two", "Film")]);
        let second: (&[Listed], &[Guided]) = (&[("9.1", "Nine", false)], &[("9.1", "Nine", "News")]);
        // The first tuner's guide fails once and then comes, and the second's comes once and then fails.
        let tv = sdk::testing::Host::of::<HdHomeRun>();
        tv.at(AT * 1000);
        guide_fails(&tv, "k0");
        guide_fails(network_on(&tv, &[first, second]), "k1");
        // With no guide on show yet, the first one failing leaves the second to be shown.
        assert_eq!(shown(&tv).1, ["9.1 News"]);
        assert_eq!(tv.kept(GUIDE_TUNERS_KEY), Some(b"http://192.168.0.21".to_vec()));
        // When that one fails and the first tuner's comes at last, there is something new to show.
        assert_eq!(shown(&tv).1, ["2.1 Film"]);
        assert_eq!(tv.kept(GUIDE_TUNERS_KEY), Some(b"http://192.168.0.20".to_vec()));
        drop(tv);

        // A tuner whose guide never came has none on show, so its failing again holds nothing back.
        let tv = sdk::testing::Host::of::<HdHomeRun>();
        tv.at(AT * 1000);
        guide_fails(&tv, "k1");
        guide_fails(&tv, "k1");
        network_on(&tv, &[first, second]);
        assert_eq!((shown(&tv).1, shown(&tv).1), (vec!["2.1 Film".to_string()], vec!["2.1 Film".to_string()]));
    }

    #[test]
    fn the_first_tuner_s_guide_is_kept_though_a_new_tuner_brings_one() {
        let first: (&[Listed], &[Guided]) = (&[("2.1", "Two", false)], &[("2.1", "Two", "Film")]);
        let second: (&[Listed], &[Guided]) = (&[("9.1", "Nine", false)], &[("9.1", "Nine", "News")]);
        // The second tuner is off at first. When it is back, the first tuner's guide fails.
        let tv = sdk::testing::Host::of::<HdHomeRun>();
        tv.at(AT * 1000).fail("GET", "http://192.168.0.21/discover.json", "Nothing answered.");
        guide_fails(network_on(&tv, &[first, second]), "k0");
        assert_eq!(shown(&tv).1, ["2.1 Film"]);
        assert_eq!(<HdHomeRun as sdk::Plugin>::refresh(&tv.context()).unwrap_err(), sdk::GUIDE_KEPT);
        assert_eq!(guides_asked(&tv), ["k0", "k0", "k1"]);
    }

    #[test]
    fn the_requests_of_a_refresh_grow_with_the_tuners_and_stay_few() {
        let lineup = |n: usize| -> Vec<(String, String)> { vec![(format!("{n}.1"), format!("Channel {n}"))] };
        for tuners in 1..=4 {
            let lineups: Vec<Vec<(String, String)>> = (0..tuners).map(lineup).collect();
            let listed: Vec<Vec<Listed>> = lineups.iter().map(|lineup| lineup.iter().map(|(number, name)| (number.as_str(), name.as_str(), false)).collect()).collect();
            let network_of: Vec<(&[Listed], &[Guided])> = listed.iter().map(|lineup| (lineup.as_slice(), &[][..])).collect();
            let tv = network(&network_of);
            assert_eq!(shown(&tv).0.len(), tuners);
            // The search for tuners, then each tuner's own word and lineup, then each one's guide.
            assert_eq!(tv.requests().len(), 1 + 3 * tuners, "{tuners} tuners");
        }
        // Tuners with the same lineup cost one guide between them.
        let same: (&[Listed], &[Guided]) = (&[("7.1", "ABC", false)], &[("7.1", "ABC", "News")]);
        let tv = network(&[same, same, same]);
        assert_eq!(shown(&tv), (vec!["ch:7.1 ABC".into()], vec!["7.1 News".into()]));
        assert_eq!((tv.requests().len(), guides_asked(&tv)), (8, vec!["k0".to_string()]));
    }

    #[test]
    fn no_more_than_four_tuners_are_asked_and_one_found_twice_is_asked_once() {
        let tv = sdk::testing::Host::of::<HdHomeRun>();
        let found: Vec<String> = [20, 20, 21, 22, 23, 24].iter().map(|n| format!(r#"{{"BaseURL":"http://192.168.0.{n}/","LocalIP":"192.168.0.{n}","LineupURL":"http://192.168.0.{n}/lineup.json"}}"#)).collect();
        tv.answer("https://ipv4-api.hdhomerun.com/discover", &format!("[{}]", found.join(",")));
        for n in 20..=24 {
            tv.answer(&format!("http://192.168.0.{n}/discover.json"), "{}");
            tv.answer(&format!("http://192.168.0.{n}/lineup.json"), &format!(r#"[{{"GuideNumber": "{n}", "GuideName": "Channel {n}", "URL": "http://192.168.0.{n}:5004/auto/v{n}"}}]"#));
        }
        assert_eq!(channels(&tv).unwrap().into_iter().map(|(name, _)| name).collect::<Vec<_>>(), ["Channel 20", "Channel 21", "Channel 22", "Channel 23"]);
        let asked: Vec<String> = tv.requests().into_iter().map(|r| r.url).filter(|url| url.ends_with("/discover.json")).collect();
        assert_eq!(asked, ["http://192.168.0.20/discover.json", "http://192.168.0.21/discover.json", "http://192.168.0.22/discover.json", "http://192.168.0.23/discover.json"]);
    }

    #[test]
    fn episode_strings() {
        assert_eq!(parse_episode("S02E04"), (Some("2".into()), Some("4".into())));
        assert_eq!(parse_episode("E04"), (None, None));
        assert_eq!(parse_episode("Part 2"), (None, None));
    }
}
