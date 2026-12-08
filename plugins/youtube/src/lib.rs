//! YouTube: the public feed of each channel or playlist you list becomes a "New on YouTube"
//! row, newest first, opened in the YouTube app. With a Google sign-in, made with a code on
//! the phone, the row takes in your subscriptions as well, and your playlists and liked videos
//! get rows of their own; turned on, up to six playlists each get a row of their videos. Any
//! one playlist can have its videos as a row. The feeds are the ones YouTube publishes for
//! every channel, so the sign-in only ever asks the API which channels you follow and how long
//! their videos are.
use lounge_plugin_sdk::{self as sdk, host, mark, t, tc, tn, Action, HttpRequest, Item, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub struct YouTube;

const APP_PACKAGE: &str = "com.google.android.youtube.tv";
const API: &str = "https://www.googleapis.com/youtube/v3";
const DEVICE_CODE_URL: &str = "https://oauth2.googleapis.com/device/code";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/youtube.readonly";
const TOKEN_KEY: &str = "token";
const DEVICE_KEY: &str = "device";
const SUBS_KEY: &str = "subscriptions";
const SUBS_LIST_KEY: &str = "subscribed";
const DETAILS_KEY: &str = "details";
const QUEUE_KEY: &str = "queue";
const ART_KEY: &str = "hd_art";
const HANDLES_KEY: &str = "handles";
const OWN_ROWS_KEY: &str = "playlist_rows";
/// The account's playlists that get a row of their own. The setting's help names this number.
const PLAYLIST_ROWS: usize = 6;
/// Of those, the ones read in one refresh; the others show what was kept from before.
const PLAYLIST_READS: usize = 2;
/// The longest id the TV takes for a row.
const ROW_ID_BYTES: usize = 64;
/// Feeds from the channels setting read on every refresh. The rest of that list takes turns
/// with the subscriptions for what is left.
const MAX_FEEDS: usize = 40;
/// Fetches spent in one refresh, inside the host's 64.
const FETCH_BUDGET: usize = 60;
/// Fetches kept back from feeds for the account's lists and a few pictures.
const ART_RESERVE: usize = 12;
/// Handles looked up in one refresh; the rest are learned over the next ones.
const LOOKUPS: usize = 20;
const ART_CHECKS: usize = 20;
/// Pages of fifty subscriptions read, so a very long list does not use the refresh up.
const MAX_SUB_PAGES: usize = 6;
/// How long the list of subscriptions is kept before YouTube is asked for it again.
const SUBS_LIST_FOR_MS: i64 = 6 * 60 * MINUTE_MS;
/// Entries in one of YouTube's feeds when it is full.
const FEED_SIZE: usize = 15;
/// The feeds of a channel's long videos and of its live streams, named by what replaces the
/// UC of its id.
const WITHOUT_SHORTS: [&str; 2] = ["UULF", "UULV"];
/// Videos asked about in one call for their lengths.
const DETAILS_PER_CALL: usize = 50;
/// Videos kept per subscribed channel between refreshes.
const STORED_PER_CHANNEL: usize = 5;
const MOST_ITEMS: usize = 200;
/// The key-value store takes 256 KB a key; the cache stays well under it.
const CACHE_BYTES: usize = 200 * 1024;
const MINUTE_MS: i64 = 60_000;
// Translators: "Refresh now" is the button on the plugin's page on the TV.
const SIGNED_OUT: &str = mark!("Google no longer accepts this sign-in. Press Refresh now to sign in again.");
const QUOTA: &str = mark!("YouTube's daily allowance for this app is used up. It comes back at midnight, Pacific time.");
const API_OFF: &str = mark!("The YouTube Data API v3 is not enabled for this Google Cloud project. Enable it, then try again.");
const REFUSED_SECRET: &str = mark!("Google refused the Client secret. Check it, and that it belongs to the same OAuth client as the Client ID.");

impl sdk::Plugin for YouTube {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.youtube".into(),
            name: "YouTube".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("New videos from the channels you follow, and with a Google sign-in your subscriptions, playlists and liked videos."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["www.youtube.com".into(), "m.youtube.com".into(), "*.ytimg.com".into(), "oauth2.googleapis.com".into(), "www.googleapis.com".into()],
            refresh_minutes: 15,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "new".into(), title: t!("New on YouTube"), style: RowStyle::Landscape },
                // Translators: the title of a row of one playlist's videos, until the playlist's own name is known.
                RowSpec { id: "queue".into(), title: t!("Playlist on YouTube"), style: RowStyle::Landscape },
                RowSpec { id: "playlists".into(), title: t!("Your playlists on YouTube"), style: RowStyle::Landscape },
                RowSpec { id: "liked".into(), title: t!("Liked on YouTube"), style: RowStyle::Landscape },
            ],
            settings: vec![
                SettingSpec {
                    key: "channels".into(),
                    label: t!("Channels"),
                    kind: SettingKind::List,
                    required: false,
                    help: Some(t!("The channels and playlists to follow, as links, @handles or ids, one per line or separated by commas. A channel's id starts with UC and a playlist's with PL. A Google Takeout export of your subscriptions, the CSV file, can be pasted in whole. Not needed with a sign-in below.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "queue".into(),
                    label: t!("Playlist as a row"),
                    kind: SettingKind::Text,
                    required: false,
                    // Translators: "Watch later" is YouTube's own playlist of that name.
                    help: Some(t!("A playlist's link or id. Its videos get a row of their own, in the playlist's order, so a playlist you add to on your phone works as a list for the TV. YouTube does not hand out Watch later. A private playlist needs the sign-in below.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "client_id".into(),
                    label: t!("Google Client ID"),
                    kind: SettingKind::Text,
                    required: false,
                    // Translators: numbered steps, one a line, which the phone shows as a list; keep the line breaks, the numbers and the addresses. "Enable", "Get started", "External", "Publish app" and "TVs and Limited Input devices" are names in the Google Cloud console.
                    help: Some(t!(
                        "To show your subscriptions, playlists and liked videos, make a Google Cloud project of your own and paste its Client ID and Client secret here.\n1. Make a project at console.cloud.google.com/projectcreate.\n2. Open console.cloud.google.com/apis/library/youtube.googleapis.com, the page of the YouTube Data API v3, and press Enable.\n3. At console.developers.google.com/auth/overview press Get started and choose External.\n4. At console.developers.google.com/auth/audience press Publish app.\n5. At console.developers.google.com/auth/clients make a client of the type TVs and Limited Input devices, and copy its secret at once, since Google shows it only then.\n6. Paste the Client ID and the secret here. This page then shows a code to enter on your phone."
                    )),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "client_secret".into(), label: t!("Google Client secret"), kind: SettingKind::Password, required: false, help: None, default: None, ..Default::default() },
                SettingSpec {
                    key: "subscriptions".into(),
                    label: t!("Subscriptions"),
                    kind: SettingKind::Toggle,
                    required: false,
                    // Translators: "New on YouTube" is the title of this plugin's first row.
                    help: Some(t!("New videos from the channels you subscribe to, in New on YouTube.")),
                    default: Some("true".into()),
                    ..Default::default()
                },
                SettingSpec {
                    key: "playlists".into(),
                    label: t!("Playlists row"),
                    kind: SettingKind::Toggle,
                    required: false,
                    // Translators: "Watch later" is YouTube's own playlist of that name.
                    help: Some(t!("Your own playlists. Watch later is not one YouTube hands out.")),
                    default: Some("true".into()),
                    ..Default::default()
                },
                SettingSpec {
                    key: "playlist_rows".into(),
                    label: t!("A row per playlist"),
                    kind: SettingKind::Toggle,
                    required: false,
                    // Translators: "Playlists row" is the label of this plugin's setting that shows the row of playlists.
                    help: Some(t!("With a sign-in and the Playlists row setting turned on, up to six of your playlists each get a row of their videos instead of a tile.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
                SettingSpec { key: "liked".into(), label: t!("Liked videos row"), kind: SettingKind::Toggle, required: false, help: None, default: Some("false".into()), ..Default::default() },
                SettingSpec {
                    key: "per_source".into(),
                    label: t!("Videos per channel"),
                    kind: SettingKind::Number,
                    required: false,
                    help: None,
                    default: Some("4".into()),
                    min: Some(1.0),
                    max: Some(15.0),
                    ..Default::default()
                },
                SettingSpec {
                    key: "days".into(),
                    // Translators: the label of a field that takes a number, which stands where the … is.
                    label: t!("Only the last … days"),
                    kind: SettingKind::Number,
                    required: false,
                    help: Some(t!("0 shows the feed's newest videos whatever their age.")),
                    default: Some("30".into()),
                    min: Some(0.0),
                    max: Some(3_650.0),
                    ..Default::default()
                },
                SettingSpec { key: "shorts".into(), label: t!("Include Shorts"), kind: SettingKind::Toggle, required: false, help: None, default: Some("false".into()), ..Default::default() },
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
        let mut budget = Budget::new(FETCH_BUDGET);
        let sources = match host::setting("channels") {
            Some(raw) => parse_sources(&raw)?,
            None => Vec::new(),
        };
        let queue = match host::setting("queue").filter(|v| !v.trim().is_empty()) {
            Some(raw) => Some(parse_playlist(&raw)?),
            None => None,
        };
        let account = Account::connect(ctx.now_ms, &mut budget)?;
        let rows_on = account.is_some() && toggle("playlists", true) && toggle("playlist_rows", false);
        if !rows_on {
            host::kv_delete(OWN_ROWS_KEY);
        }
        if sources.is_empty() && account.is_none() && queue.is_none() {
            return Err(t!("Nothing to show yet. Add a channel link or id, or a Google Client ID, in the plugin's settings."));
        }
        let per_source = number_setting("per_source", 4).clamp(1, 15) as usize;
        let days = number_setting("days", 30).clamp(0, 3_650);
        let since = if days == 0 { 0 } else { ctx.now_ms - days * 86_400_000 };
        let shorts = host::setting("shorts").is_some_and(|v| v == "true");
        let wanted = |v: &Video| v.published_ms >= since && (shorts || !v.short);
        // The playlists' own rows take a few of the fetches the feeds would otherwise have.
        let reserve = ART_RESERVE + if rows_on { PLAYLIST_READS } else { 0 };
        // Videos the account's API said had yet to start take no place among a channel's
        // newest, and are asked about again until they have.
        let known = if account.is_some() { kept_details() } else { BTreeMap::new() };
        let upcoming = |v: &Video| known.get(&v.id).is_some_and(|d| d.upcoming);
        let mut waiting: Vec<String> = Vec::new();
        let mut videos = Vec::new();
        let mut failures = Vec::new();
        let sources = resolve_named(sources, reserve, &mut budget, &mut failures);
        let (first, rest) = sources.split_at(sources.len().min(MAX_FEEDS));
        let mut unread = 0;
        for (i, source) in first.iter().enumerate() {
            if budget.left() <= reserve || !budget.spend() {
                unread += 1;
                continue;
            }
            // The feeds still to come and the account's lists keep their fetches.
            let keep_back = first.len() - i - 1 + reserve;
            match source_videos(source, per_source, shorts, &upcoming, keep_back, &mut budget) {
                Ok(mut parsed) => {
                    parsed.retain(wanted);
                    waiting.extend(parsed.iter().filter(|v| upcoming(v)).map(|v| v.id.clone()));
                    parsed.retain(|v| !upcoming(v));
                    parsed.truncate(per_source);
                    videos.extend(parsed);
                }
                Err(e) => failures.push((source.label(), e)),
            }
        }
        if unread > 0 {
            failures.push((format!("{unread} feeds left unread"), host::BUDGET_SPENT.to_string()));
        }

        // A long list's later entries and the account's subscriptions are read a few at a time.
        let mut items = Vec::new();
        let mut followed: Vec<Followed> = rest.iter().filter_map(Followed::listed).collect();
        let mut cache = SubsCache::load();
        let mut subscribed = 0;
        if let Some(client) = account.as_ref().filter(|_| toggle("subscriptions", true)) {
            match subscriptions_kept(client, ctx.now_ms, &mut budget) {
                Ok(subs) => {
                    subscribed = subs.len();
                    followed.extend(subs.into_iter().map(Followed::subscribed));
                }
                // The channels read last time stand in until the list can be read again.
                Err(e) => {
                    let kept = cache.others(&followed);
                    subscribed = kept.len();
                    followed.extend(kept);
                    failures.push(("subscriptions".into(), e));
                }
            }
        }
        // A channel named twice, or already read above, is read once.
        let mut seen: std::collections::HashSet<String> = first.iter().filter_map(Followed::listed).map(|f| f.key).collect();
        followed.retain(|f| seen.insert(f.key.clone()));
        if !followed.is_empty() || !cache.channels.is_empty() {
            cache.refresh(&followed, ctx.now_ms, shorts, &upcoming, reserve, &mut budget);
            cache.save(ctx.now_ms);
        }
        for channel in cache.channels.values() {
            waiting.extend(channel.videos.iter().filter(|v| wanted(v) && upcoming(v)).map(|v| v.id.clone()));
            videos.extend(channel.videos.iter().filter(|v| wanted(v) && !upcoming(v)).take(per_source).cloned());
        }
        let mut own: Vec<OwnRow> = Vec::new();
        if let Some(client) = &account {
            let mut listed: Option<Vec<Playlist>> = None;
            if toggle("playlists", true) {
                match client.playlists(&mut budget) {
                    Ok(playlists) => listed = Some(playlists),
                    Err(e) => failures.push(("playlists".into(), e)),
                }
            }
            if rows_on {
                own = own_rows(client, listed.as_deref(), queue.as_deref(), ctx.now_ms, &mut budget);
            }
            items.extend(playlist_tiles(listed.as_deref().unwrap_or_default()));
            if toggle("liked", false) {
                match client.liked(&mut budget, ctx.now_ms) {
                    Ok(liked) => items.extend(liked),
                    Err(e) => failures.push(("liked videos".into(), e)),
                }
            }
        }
        let mut queued = Queue::default();
        if let Some(list) = &queue {
            match Queue::read(list, account.as_ref(), ctx.now_ms, &mut budget) {
                Ok(read) => queued = read,
                Err(e) => failures.push((format!("playlist {list}"), e)),
            }
        }
        for (label, e) in &failures {
            sdk::warn!("{label}: {e}");
        }
        if videos.is_empty()
            && items.is_empty()
            && queued.videos.is_empty()
            && own.is_empty()
            && let Some((_, e)) = failures.into_iter().next()
        {
            return Err(e);
        }
        let mut videos = newest_first(videos);
        videos.truncate(MOST_ITEMS);
        // What only the account's API knows: how long each runs, and which have yet to start.
        let details = match &account {
            Some(client) => {
                let shown = videos.iter().chain(queued.videos.iter().map(|q| &q.video)).map(|v| v.id.as_str());
                let mut ids: Vec<&str> = shown.chain(waiting.iter().map(String::as_str)).collect();
                // The playlists' rows go last, so they never hold back a stream yet to start.
                let mut seen: std::collections::HashSet<&str> = ids.iter().copied().collect();
                let in_rows: Vec<&str> = own.iter().flat_map(|row| &row.videos).map(|q| q.video.id.as_str()).filter(|id| seen.insert(id)).collect();
                ids.extend(in_rows);
                details(client, &known, ids.into_iter(), &mut budget)
            }
            None => BTreeMap::new(),
        };
        let started = |v: &Video| !details.get(&v.id).is_some_and(|d| d.upcoming);
        videos.retain(started);
        queued.videos.retain(|q| started(&q.video));
        for row in &mut own {
            row.videos.retain(|q| started(&q.video));
        }
        own.retain(|row| !row.videos.is_empty());
        // A playlist shown in a row of its own needs no tile.
        if rows_on {
            let in_rows = |id: &str| own.iter().any(|row| row.id == id) || (queue.as_deref() == Some(id) && !queued.videos.is_empty());
            items.retain(|item| !item.id.strip_prefix("playlist:").is_some_and(in_rows));
        }
        let recent = ctx.now_ms - 3 * 86_400_000;
        let count = videos.len();
        let unpictured = queued.videos.iter().chain(own.iter().flat_map(|row| &row.videos)).filter(|q| q.picture.is_none()).map(|q| q.video.clone());
        let pictured: Vec<Video> = videos.iter().cloned().chain(unpictured).collect();
        let hd = hd_art(&pictured, budget.left().min(ART_CHECKS));
        sdk::info!(
            "{count} videos from {} feeds and {subscribed} subscriptions, {} from the playlist, {} with large pictures, {} other tiles",
            sources.len(),
            queued.videos.len(),
            hd.values().filter(|v| **v).count(),
            items.len()
        );
        let picture = |id: &str| thumbnail(id, hd.get(id) == Some(&true));
        // A playlist's videos as tiles of `row`, in the playlist's order.
        let in_order = |videos: Vec<Queued>, row: &str, list: &str| -> Vec<Item> {
            let count = videos.len();
            videos
                .into_iter()
                .enumerate()
                .map(|(i, q)| {
                    let detail = details.get(&q.video.id);
                    Item {
                        id: format!("{row}:{}", q.video.id),
                        subtitle: Some(subtitle(&q.video.channel, detail)).filter(|s| !s.is_empty()),
                        duration_ms: detail.and_then(Detail::length_ms),
                        added_ms: Some(q.video.published_ms).filter(|ms| *ms > 0),
                        thumbnail: Some(q.picture.unwrap_or_else(|| picture(&q.video.id))),
                        row: Some(row.into()),
                        weight: (count - i) as i32,
                        action: watch_in(&q.video.id, list),
                        title: q.video.title,
                        ..Default::default()
                    }
                })
                .collect()
        };
        // The playlist's own name goes over its row.
        items.extend(queued.title.as_deref().map(|name| Item::new_row("queue", queue_title(name))));
        items.extend(in_order(queued.videos, "queue", queue.as_deref().unwrap_or_default()));
        for row in own {
            let id = row_id(&row.id);
            items.push(Item::new_row(id.clone(), queue_title(&row.title)).styled(RowStyle::Landscape));
            items.extend(in_order(row.videos, &id, &row.id));
        }
        items.extend(videos.into_iter().enumerate().map(|(i, v)| {
            let detail = details.get(&v.id);
            Item {
                id: format!("video:{}", v.id),
                subtitle: Some(subtitle(&v.channel, detail)),
                duration_ms: detail.and_then(Detail::length_ms),
                added_ms: Some(v.published_ms),
                is_new: v.published_ms >= recent,
                thumbnail: Some(picture(&v.id)),
                row: Some("new".into()),
                weight: (count - i) as i32,
                action: watch(&v.id),
                title: v.title,
                ..Default::default()
            }
        }));
        sdk::dedup_ids(&mut items);
        Ok(items)
    }
}

sdk::export_plugin!(YouTube);

fn toggle(key: &str, default: bool) -> bool {
    host::setting(key).map(|v| v == "true").unwrap_or(default)
}

fn watch(video_id: &str) -> Action {
    Action { view: Some(format!("https://www.youtube.com/watch?v={video_id}")), fallback_launch: Some(APP_PACKAGE.into()), ..Default::default() }
}

/// A video opened as part of a playlist, so the app goes on to the next one.
fn watch_in(video_id: &str, playlist: &str) -> Action {
    Action { view: Some(format!("https://www.youtube.com/watch?v={video_id}&list={}", url_encode(playlist))), fallback_launch: Some(APP_PACKAGE.into()), ..Default::default() }
}

/// Videos newest first, each once.
fn newest_first(mut videos: Vec<Video>) -> Vec<Video> {
    videos.sort_by_key(|v| std::cmp::Reverse(v.published_ms));
    let mut seen = std::collections::HashSet::new();
    videos.retain(|v| seen.insert(v.id.clone()));
    videos
}

/// A tile's second line: the channel, and how long the video runs or that it is live.
fn subtitle(channel: &str, detail: Option<&Detail>) -> String {
    match detail {
        // Translators: a tile's second line. {channel} is a YouTube channel's name; the video is a live stream on air now.
        Some(d) if d.live && !channel.is_empty() => t!("{channel}, live now", channel = channel),
        // Translators: a tile's second line, for a live stream on air now whose channel is not known.
        Some(d) if d.live => t!("Live now"),
        Some(d) if d.seconds > 0 && !channel.is_empty() => {
            // Translators: a tile's second line. {channel} is a YouTube channel's name and {length} how long the video runs, such as "48 minutes".
            t!("{channel}, {length}", channel = channel, length = length_text(d.seconds * 1000))
        }
        Some(d) if d.seconds > 0 => length_text(d.seconds * 1000),
        _ => channel.to_string(),
    }
}

/// A length in words: "48 minutes", "2 hours 25 minutes", "1 hour".
pub fn length_text(ms: i64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    let hours = |h: i64| tn!(h, "{n} hour", "{n} hours");
    let minutes_of = |m: i64| tn!(m, "{n} minute", "{n} minutes");
    match (minutes / 60, minutes % 60) {
        (0, m) => minutes_of(m.max(1)),
        (h, 0) => hours(h),
        // Translators: a length of time. {hours} is a count of hours, such as "2 hours", and {minutes} a count of minutes, such as "25 minutes".
        (h, m) => t!("{hours} {minutes}", hours = hours(h), minutes = minutes_of(m)),
    }
}

/// The fetches one refresh may still make.
struct Budget {
    left: usize,
}

impl Budget {
    fn new(left: usize) -> Budget {
        Budget { left }
    }

    fn left(&self) -> usize {
        self.left
    }

    /// Takes one fetch; false once there are none, which a caller treats as "next time".
    fn spend(&mut self) -> bool {
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        true
    }
}

/// A source's feed, or what went wrong reading it as a sentence for the TV. YouTube answers
/// 404 for an id it does not know, and now and then for one it does, so the sentence allows
/// for both.
fn feed(source: &Source) -> Result<String, String> {
    feed_if_any(source)?.ok_or_else(|| match source {
        Source::Channel(id) | Source::Named(id) => t!("YouTube gave no feed for channel {id}. If the id is right, it comes with a later refresh.", id = id),
        Source::Playlist(id) => t!("YouTube gave no feed for playlist {id}. If the id is right, it comes with a later refresh.", id = id),
    })
}

/// A source's feed, or nothing when YouTube has none under that id.
fn feed_if_any(source: &Source) -> Result<Option<String>, String> {
    let r = sdk::fetch_online("YouTube", &HttpRequest::get(source.feed_url()))?;
    match r.status {
        404 => Ok(None),
        s if !(200..300).contains(&s) => Err(sdk::online_error("YouTube", s)),
        _ => Ok(Some(if r.body_base64.is_some() { String::from_utf8_lossy(&sdk::body_bytes(r)).into_owned() } else { r.body })),
    }
}

/// A source's videos, newest first. A channel's feed holds its newest uploads of every kind, so
/// with Shorts left out and too few others among them, its feeds of long videos and of live
/// streams are read as well, while more than `keep_back` fetches are left. Videos that
/// `upcoming` says have yet to start do not count among those others.
fn source_videos(source: &Source, want: usize, shorts: bool, upcoming: &dyn Fn(&Video) -> bool, keep_back: usize, budget: &mut Budget) -> Result<Vec<Video>, String> {
    let mut videos = parse_feed(&feed(source)?);
    let Source::Channel(id) = source else { return Ok(videos) };
    if shorts {
        return Ok(videos);
    }
    let read = videos.len();
    videos.retain(|v| !v.short);
    let ready = videos.iter().filter(|v| !upcoming(v)).count();
    if !crowded(read, ready, want) {
        return Ok(videos);
    }
    for prefix in WITHOUT_SHORTS {
        let Some(list) = id.strip_prefix("UC").map(|rest| format!("{prefix}{rest}")) else { break };
        if budget.left() <= keep_back || !budget.spend() {
            break;
        }
        match feed_if_any(&Source::Playlist(list)) {
            Ok(Some(xml)) => videos.extend(parse_feed(&xml)),
            // A channel with no live streams has no feed of them.
            Ok(None) => {}
            Err(e) => sdk::warn!("channel {id}: {e}"),
        }
    }
    Ok(newest_first(videos))
}

/// Whether Shorts and videos yet to start took so much of a full feed that fewer than `want`
/// others were left.
fn crowded(read: usize, kept: usize, want: usize) -> bool {
    read >= FEED_SIZE && kept < read && kept < want
}

/// Cuts a list after its first `most` videos that can be played. Those yet to start that come
/// before them stay, so they are asked about again, up to twice `most` in all.
fn keep_ready(videos: &mut Vec<Video>, most: usize, upcoming: &dyn Fn(&Video) -> bool) {
    let mut ready = 0;
    let end = videos.iter().position(|v| {
        ready += usize::from(!upcoming(v));
        ready > most
    });
    videos.truncate(end.unwrap_or(videos.len()).min(2 * most));
}

/// The 1280×720 picture when YouTube has one, else the 480×360 one every video has.
fn thumbnail(id: &str, hd: bool) -> String {
    format!("https://i.ytimg.com/vi/{id}/{}.jpg", if hd { "hq720" } else { "hqdefault" })
}

/// Which videos have the large picture. YouTube answers 404 for the ones that do not, so each
/// is asked once and the answer kept; a few unchecked ones per refresh fall back to the small
/// picture until next time.
fn hd_art(videos: &[Video], most_checks: usize) -> BTreeMap<String, bool> {
    let mut known: BTreeMap<String, bool> = host::kv_get_string(ART_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    known.retain(|id, _| videos.iter().any(|v| &v.id == id));
    let mut checks = 0;
    for v in videos {
        if known.contains_key(&v.id) || checks >= most_checks {
            continue;
        }
        checks += 1;
        let mut req = HttpRequest::get(thumbnail(&v.id, true));
        req.method = "HEAD".into();
        match host::fetch(&req) {
            Ok(r) if r.status == 200 || r.status == 404 => {
                known.insert(v.id.clone(), r.status == 200);
            }
            _ => {}
        }
    }
    if checks > 0 {
        host::kv_set(ART_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
    }
    known
}

fn number_setting(key: &str, default: i64) -> i64 {
    host::setting(key).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

// ---------------------------------------------------------------------------
// Signing in to Google: a code on the phone, one step per refresh
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: String,
    expires_ms: i64,
}

/// Kept under the code's key once Google refused the account, so a refresh asks again only
/// after "Get a new code" deletes it or the Client ID changes.
#[derive(Serialize, Deserialize)]
struct Refused {
    refused: String,
    client_id: String,
}

#[derive(Serialize, Deserialize)]
struct Device {
    device_code: String,
    user_code: String,
    verification_url: String,
    expires_ms: i64,
}

#[derive(Deserialize)]
struct DeviceAnswer {
    device_code: String,
    user_code: String,
    verification_url: String,
    #[serde(default)]
    expires_in: i64,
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

/// A signed-in client for the account's own lists.
struct Client {
    token: String,
}

/// The sign-in the settings ask for: none without a Client ID, else a client once the code
/// has been entered, with the sentence to show meanwhile as the error.
struct Account;

impl Account {
    fn connect(now_ms: i64, budget: &mut Budget) -> Result<Option<Client>, String> {
        let Some(client_id) = host::setting("client_id").map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        let secret = host::secret("client_secret").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(secret_not_set)?;
        let saved: Option<Token> = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let token = match saved {
            Some(t) if t.expires_ms - now_ms > 5 * MINUTE_MS => t,
            Some(t) => {
                match renew(&client_id, &secret, &t, now_ms, budget) {
                    Ok(t) => t,
                    Err(Refusal::Refused(why)) => {
                        sdk::warn!("Google refused to renew the sign-in ({why}); signing in again");
                        host::kv_delete(TOKEN_KEY);
                        device_step(&client_id, &secret, now_ms, budget)?
                    }
                    Err(Refusal::Failed(e)) if t.expires_ms > now_ms => {
                        sdk::warn!("could not renew the sign-in ({e}); using the current one");
                        t
                    }
                    Err(Refusal::Failed(e)) => {
                        sdk::warn!("could not renew the sign-in ({e})");
                        return Err(t!("Could not renew the Google sign-in. It tries again on the next refresh."));
                    }
                }
            }
            None => device_step(&client_id, &secret, now_ms, budget)?,
        };
        Ok(Some(Client { token: token.access }))
    }
}

fn secret_not_set() -> String {
    // Translators: names the setting inside "Add the {label} in the plugin's settings."
    sdk::not_set(&tc!("in a sentence", "Google Client secret"))
}

/// Why a renewal did not give a token: Google refused the refresh token, or nothing usable
/// came back.
enum Refusal {
    Refused(String),
    Failed(String),
}

fn post_form(url: &str, fields: &[(&str, &str)], budget: &mut Budget) -> Result<(u16, String), String> {
    if !budget.spend() {
        return Err(host::BUDGET_SPENT.into());
    }
    let body = fields.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect::<Vec<_>>().join("&");
    let req = HttpRequest {
        method: "POST".into(),
        url: url.into(),
        headers: [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string()), ("Accept".to_string(), "application/json".to_string())].into_iter().collect(),
        body: Some(body),
        timeout_ms: 0,
        ..Default::default()
    };
    let r = sdk::fetch_online("Google", &req)?;
    Ok((r.status, r.body))
}

fn oauth_error(body: &str) -> OAuthError {
    serde_json::from_str(body).unwrap_or_default()
}

fn save_token(t: TokenAnswer, keep_refresh: &str, now_ms: i64) -> Token {
    let lifetime_ms = if t.expires_in > 0 { t.expires_in * 1000 } else { 3_600_000 };
    let token = Token { access: t.access_token, refresh: t.refresh_token.filter(|r| !r.is_empty()).unwrap_or_else(|| keep_refresh.to_string()), expires_ms: now_ms + lifetime_ms };
    host::kv_set(TOKEN_KEY, serde_json::to_string(&token).unwrap_or_default().as_bytes());
    token
}

// Translators: "TVs and Limited Input devices" is the name of the type in the Google Cloud console.
const UNKNOWN_CLIENT: &str = mark!("Google does not know this Client ID. Check it, and that the OAuth client is of the type TVs and Limited Input devices.");

/// The token once the code has been entered, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. One poll per refresh is all the host's rhythm
/// allows, and Google's codes last long enough for that.
fn device_step(client_id: &str, secret: &str, now_ms: i64, budget: &mut Budget) -> Result<Token, String> {
    let refused: Option<Refused> = host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok());
    if let Some(r) = refused.filter(|r| r.client_id == client_id) {
        return Err(refused_account(&r.refused));
    }
    let pending: Option<Device> = host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|d: &Device| d.expires_ms > now_ms);
    if let Some(d) = pending {
        let (status, body) = post_form(TOKEN_URL, &[("client_id", client_id), ("client_secret", secret), ("device_code", &d.device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")], budget)?;
        if (200..300).contains(&status) {
            let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| {
                sdk::warn!("unexpected token answer: {e}");
                sdk::unreadable("Google", TOKEN_URL)
            })?;
            host::kv_delete(DEVICE_KEY);
            // Another account may have signed in, with other subscriptions and playlists.
            host::kv_delete(SUBS_LIST_KEY);
            host::kv_delete(OWN_ROWS_KEY);
            return Ok(save_token(t, "", now_ms));
        }
        let e = oauth_error(&body);
        match e.error.as_str() {
            "authorization_pending" | "slow_down" => return Err(instruction(&d)),
            "access_denied" => {
                host::kv_delete(DEVICE_KEY);
                // Translators: "Refresh now" is the button on the plugin's page on the TV.
                return Err(t!("The sign-in was declined on the phone. Press Refresh now for a new code."));
            }
            // Google gave this Client ID its code, so it is the secret it does not take.
            "invalid_client" => return Err(sdk::tr(REFUSED_SECRET)),
            // Rules of the account's or the project's organisation, which no wait changes.
            "admin_policy_enforced" | "org_internal" => {
                sdk::warn!("Google refused the account: {} {}", e.error, e.error_description);
                let said = refused_account(&e.error);
                host::kv_set(DEVICE_KEY, &serde_json::to_vec(&Refused { refused: e.error, client_id: client_id.into() }).unwrap_or_default());
                return Err(said);
            }
            "expired_token" | "invalid_grant" => {
                sdk::info!("the sign-in code is no longer good ({}); asking for a new one", e.error);
                host::kv_delete(DEVICE_KEY);
            }
            // Anything else may pass, and the person may be typing the code in.
            _ => {
                sdk::warn!("HTTP {status} while waiting for the sign-in: {} {}; keeping the code", e.error, e.error_description);
                return Err(instruction(&d));
            }
        }
    }
    let (status, body) = post_form(DEVICE_CODE_URL, &[("client_id", client_id), ("scope", SCOPE)], budget)?;
    if !(200..300).contains(&status) {
        let e = oauth_error(&body);
        sdk::warn!("HTTP {status} when asked for a sign-in code: {} {}", e.error, e.error_description);
        return Err(if e.error == "invalid_client" || status == 401 { sdk::tr(UNKNOWN_CLIENT) } else { sdk::online_error("Google", status) });
    }
    let a: DeviceAnswer = serde_json::from_str(&body).map_err(|e| {
        sdk::warn!("unexpected sign-in code answer: {e}");
        sdk::unreadable("Google", DEVICE_CODE_URL)
    })?;
    let d = Device { device_code: a.device_code, user_code: a.user_code, verification_url: a.verification_url, expires_ms: now_ms + a.expires_in.max(300) * 1000 };
    host::kv_set(DEVICE_KEY, serde_json::to_string(&d).unwrap_or_default().as_bytes());
    Err(instruction(&d))
}

/// Why Google keeps the account out, for `org_internal` or `admin_policy_enforced`. The page's
/// button for a new code starts over.
fn refused_account(error: &str) -> String {
    let say = if error == "org_internal" {
        // Translators: "External" is a name in the Google Cloud console. "Get a new code" is the button on the plugin's page that starts the sign-in over.
        t!("This Google Cloud project lets only accounts of its own organisation sign in. Set its audience to External or use such an account, then press Get a new code.")
    } else {
        // Translators: "Get a new code" is the button on the plugin's page that starts the sign-in over.
        t!("This Google account's organisation does not allow this sign-in. Press Get a new code and sign in with another Google account.")
    };
    sdk::ask(sdk::Ask { say, code_key: Some(DEVICE_KEY.into()), ..Default::default() })
}

fn instruction(d: &Device) -> String {
    sdk::sign_in_kept(&d.verification_url, &d.user_code, DEVICE_KEY)
}

fn renew(client_id: &str, secret: &str, old: &Token, now_ms: i64, budget: &mut Budget) -> Result<Token, Refusal> {
    if old.refresh.is_empty() {
        return Err(Refusal::Refused("no refresh token".into()));
    }
    let (status, body) = post_form(TOKEN_URL, &[("client_id", client_id), ("client_secret", secret), ("refresh_token", &old.refresh), ("grant_type", "refresh_token")], budget).map_err(Refusal::Failed)?;
    if (200..300).contains(&status) {
        let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| Refusal::Failed(e.to_string()))?;
        return Ok(save_token(t, &old.refresh, now_ms));
    }
    let e = oauth_error(&body);
    // A refresh token Google has let lapse, which a consent screen left in Testing does after
    // a week, means signing in again.
    if matches!(status, 400 | 401) {
        return Err(Refusal::Refused(format!("HTTP {status} {} {}", e.error, e.error_description)));
    }
    Err(Refusal::Failed(format!("HTTP {status}")))
}

/// Marks the saved token as spent, so the next refresh renews it.
fn expire_token() {
    if let Some(mut t) = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice::<Token>(&v).ok()) {
        t.expires_ms = 0;
        host::kv_set(TOKEN_KEY, serde_json::to_string(&t).unwrap_or_default().as_bytes());
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The account's lists
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
struct Page<T> {
    #[serde(default)]
    items: Vec<T>,
    #[serde(rename = "nextPageToken", default)]
    next: Option<String>,
}

#[derive(Deserialize, Default)]
struct ApiError {
    #[serde(default)]
    error: ApiErrorBody,
}

#[derive(Deserialize, Default)]
struct ApiErrorBody {
    #[serde(default)]
    message: String,
    #[serde(default)]
    errors: Vec<ApiErrorDetail>,
}

#[derive(Deserialize, Default)]
struct ApiErrorDetail {
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize, Default)]
struct Subscription {
    #[serde(default)]
    snippet: SubscriptionSnippet,
}

#[derive(Deserialize, Default)]
struct SubscriptionSnippet {
    #[serde(default)]
    title: String,
    #[serde(rename = "resourceId", default)]
    resource: ResourceId,
}

#[derive(Deserialize, Default)]
struct ResourceId {
    #[serde(rename = "channelId", default)]
    channel_id: Option<String>,
}

#[derive(Deserialize, Default)]
struct Playlist {
    #[serde(default)]
    id: String,
    #[serde(default)]
    snippet: PlaylistSnippet,
    #[serde(rename = "contentDetails", default)]
    details: PlaylistDetails,
}

#[derive(Deserialize, Default)]
struct PlaylistSnippet {
    #[serde(default)]
    title: String,
    #[serde(default)]
    thumbnails: Thumbnails,
}

#[derive(Deserialize, Default)]
struct PlaylistDetails {
    #[serde(rename = "itemCount", default)]
    item_count: Option<u32>,
}

#[derive(Deserialize, Default)]
struct LikedVideo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    snippet: VideoSnippet,
    #[serde(rename = "contentDetails", default)]
    content: ContentDetails,
}

#[derive(Deserialize, Default)]
struct ContentDetails {
    /// The length as ISO 8601 writes one, such as PT1H2M3S.
    #[serde(default)]
    duration: String,
}

#[derive(Deserialize, Default)]
struct VideoDetails {
    #[serde(default)]
    id: String,
    #[serde(default)]
    snippet: BroadcastSnippet,
    #[serde(rename = "contentDetails", default)]
    content: ContentDetails,
}

#[derive(Deserialize, Default)]
struct BroadcastSnippet {
    /// "live" for a stream on air, "upcoming" for one announced, "none" otherwise.
    #[serde(rename = "liveBroadcastContent", default)]
    broadcast: String,
}

#[derive(Deserialize, Default)]
struct PlaylistItem {
    #[serde(default)]
    snippet: PlaylistItemSnippet,
    #[serde(rename = "contentDetails", default)]
    details: PlaylistItemDetails,
}

#[derive(Deserialize, Default)]
struct PlaylistItemSnippet {
    #[serde(default)]
    title: String,
    #[serde(rename = "videoOwnerChannelTitle", default)]
    channel: String,
    #[serde(default)]
    thumbnails: Thumbnails,
}

#[derive(Deserialize, Default)]
struct PlaylistItemDetails {
    #[serde(rename = "videoId", default)]
    video_id: String,
    /// Missing for a video that was deleted or made private.
    #[serde(rename = "videoPublishedAt", default)]
    published: Option<String>,
}

#[derive(Deserialize, Default)]
struct VideoSnippet {
    #[serde(default)]
    title: String,
    #[serde(rename = "channelTitle", default)]
    channel: String,
    #[serde(rename = "publishedAt", default)]
    published: Option<String>,
    #[serde(default)]
    thumbnails: Thumbnails,
}

#[derive(Deserialize, Default)]
struct Thumbnails {
    #[serde(default)]
    maxres: Option<Thumb>,
    #[serde(default)]
    standard: Option<Thumb>,
    #[serde(default)]
    high: Option<Thumb>,
    #[serde(default)]
    medium: Option<Thumb>,
    #[serde(default)]
    default: Option<Thumb>,
}

#[derive(Deserialize, Default)]
struct Thumb {
    #[serde(default)]
    url: String,
}

impl Thumbnails {
    /// The largest picture YouTube has; the 1280-wide one is only there for videos that have it.
    fn best(&self) -> Option<String> {
        [&self.maxres, &self.standard, &self.high, &self.medium, &self.default].into_iter().flatten().map(|t| t.url.clone()).find(|u| !u.is_empty())
    }
}

/// A subscribed channel, as the API names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscribed {
    pub channel_id: String,
    pub title: String,
}

impl Client {
    /// One page of the API, or the sentence for what stopped it.
    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str, budget: &mut Budget) -> Result<T, String> {
        if !budget.spend() {
            return Err(host::BUDGET_SPENT.into());
        }
        let r = sdk::fetch_online("YouTube", &HttpRequest::get(format!("{API}/{path}")).header("Authorization", &format!("Bearer {}", self.token)).header("Accept", "application/json"))?;
        let name = path.split('?').next().unwrap_or(path);
        match r.status {
            200..=299 => serde_json::from_str(&r.body).map_err(|e| {
                sdk::warn!("unexpected answer for {name}: {e}");
                sdk::unreadable("YouTube", API)
            }),
            401 => {
                expire_token();
                Err(sdk::tr(SIGNED_OUT))
            }
            s => {
                let e: ApiError = serde_json::from_str(&r.body).unwrap_or_default();
                let reason = e.error.errors.first().map(|d| d.reason.as_str()).unwrap_or("");
                sdk::warn!("HTTP {s} for {name}: {reason} {}", e.error.message);
                Err(match reason {
                    "quotaExceeded" | "dailyLimitExceeded" | "rateLimitExceeded" => sdk::tr(QUOTA),
                    "accessNotConfigured" => sdk::tr(API_OFF),
                    "playlistNotFound" => t!("YouTube has no such playlist, or it is private and belongs to another account. Check the playlist in the plugin's settings."),
                    _ => sdk::online_error("YouTube", s),
                })
            }
        }
    }

    /// The channels the account subscribes to, a few pages at most.
    fn subscriptions(&self, budget: &mut Budget) -> Result<Vec<Subscribed>, String> {
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..MAX_SUB_PAGES {
            let token = page_token.as_deref().map(|t| format!("&pageToken={}", url_encode(t))).unwrap_or_default();
            let page: Page<Subscription> = self.get_json(&format!("subscriptions?part=snippet&mine=true&maxResults=50&order=alphabetical{token}"), budget)?;
            out.extend(page.items.into_iter().filter_map(|s| Some(Subscribed { channel_id: s.snippet.resource.channel_id.filter(|c| !c.is_empty())?, title: s.snippet.title })));
            page_token = page.next.filter(|t| !t.is_empty());
            if page_token.is_none() {
                break;
            }
        }
        if page_token.is_some() {
            sdk::info!("the account has more than {} subscriptions; the rest are not followed", out.len());
        }
        Ok(out)
    }

    /// A playlist's name, asked for once in a while and kept. Nothing when it cannot be had,
    /// which leaves the row its plain title.
    fn playlist_title(&self, list: &str, now_ms: i64, budget: &mut Budget) -> Option<String> {
        let kept: Option<KeptTitle> = host::kv_get(QUEUE_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        if let Some(kept) = kept.filter(|k| k.id == list && (0..SUBS_LIST_FOR_MS).contains(&(now_ms - k.fetched_ms))) {
            return Some(kept.title);
        }
        let fields = url_encode("items(snippet/title)");
        let page: Page<Playlist> = self.get_json(&format!("playlists?part=snippet&fields={fields}&id={}", url_encode(list)), budget).ok()?;
        let title = page.items.into_iter().next().map(|p| p.snippet.title).filter(|t| !t.is_empty())?;
        let kept = KeptTitle { id: list.to_string(), title, fetched_ms: now_ms };
        host::kv_set(QUEUE_KEY, &serde_json::to_vec(&kept).unwrap_or_default());
        Some(kept.title)
    }

    /// The account's own playlists, in YouTube's order.
    fn playlists(&self, budget: &mut Budget) -> Result<Vec<Playlist>, String> {
        Ok(self.get_json::<Page<Playlist>>("playlists?part=snippet,contentDetails&mine=true&maxResults=50", budget)?.items)
    }

    /// A playlist's first fifty entries in its own order, less those deleted or made private.
    fn playlist_items(&self, list: &str, budget: &mut Budget) -> Result<Vec<Queued>, String> {
        let page: Page<PlaylistItem> = self.get_json(&format!("playlistItems?part=snippet,contentDetails&maxResults=50&playlistId={}", url_encode(list)), budget)?;
        Ok(page.items.into_iter().filter_map(Queued::listed).collect())
    }

    /// The videos the account liked, most recent like first.
    fn liked(&self, budget: &mut Budget, now_ms: i64) -> Result<Vec<Item>, String> {
        let page: Page<LikedVideo> = self.get_json("videos?part=snippet,contentDetails&myRating=like&maxResults=50", budget)?;
        let count = page.items.len() as i32;
        let recent = now_ms - 3 * 86_400_000;
        Ok(page
            .items
            .into_iter()
            .enumerate()
            .filter(|(_, v)| !v.id.is_empty())
            .map(|(i, v)| {
                let published_ms = v.snippet.published.as_deref().and_then(sdk::parse_iso8601);
                let detail = Detail { seconds: iso_duration_seconds(&v.content.duration), ..Default::default() };
                Item {
                    id: format!("liked:{}", v.id),
                    title: v.snippet.title.clone(),
                    subtitle: Some(subtitle(&v.snippet.channel, Some(&detail))).filter(|c| !c.is_empty()),
                    duration_ms: detail.length_ms(),
                    added_ms: published_ms,
                    is_new: published_ms.is_some_and(|p| p >= recent),
                    thumbnail: v.snippet.thumbnails.best().or_else(|| Some(thumbnail(&v.id, false))),
                    row: Some("liked".into()),
                    weight: count - i as i32,
                    action: watch(&v.id),
                    ..Default::default()
                }
            })
            .collect())
    }
}

/// The account's playlists as tiles, in YouTube's order.
fn playlist_tiles(listed: &[Playlist]) -> Vec<Item> {
    let count = listed.len() as i32;
    listed
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.id.is_empty())
        .map(|(i, p)| Item {
            id: format!("playlist:{}", p.id),
            title: p.snippet.title.clone(),
            subtitle: p.details.item_count.map(|n| tn!(n, "{n} video", "{n} videos")),
            thumbnail: p.snippet.thumbnails.best(),
            row: Some("playlists".into()),
            weight: count - i as i32,
            action: Action { view: Some(format!("https://www.youtube.com/playlist?list={}", url_encode(&p.id))), fallback_launch: Some(APP_PACKAGE.into()), ..Default::default() },
            ..Default::default()
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
struct KeptTitle {
    id: String,
    title: String,
    fetched_ms: i64,
}

#[derive(Serialize, Deserialize)]
struct SubsList {
    fetched_ms: i64,
    channels: Vec<Subscribed>,
}

/// The account's subscriptions. YouTube is asked once in a while and the list kept, so most
/// refreshes spend their fetches on feeds.
fn subscriptions_kept(client: &Client, now_ms: i64, budget: &mut Budget) -> Result<Vec<Subscribed>, String> {
    let kept: Option<SubsList> = host::kv_get(SUBS_LIST_KEY).and_then(|v| serde_json::from_slice(&v).ok());
    if let Some(list) = kept.filter(|l| (0..SUBS_LIST_FOR_MS).contains(&(now_ms - l.fetched_ms))) {
        return Ok(list.channels);
    }
    let list = SubsList { fetched_ms: now_ms, channels: client.subscriptions(budget)? };
    host::kv_set(SUBS_LIST_KEY, &serde_json::to_vec(&list).unwrap_or_default());
    Ok(list.channels)
}

// ---------------------------------------------------------------------------
// What only the API knows of a video
// ---------------------------------------------------------------------------

/// How long a video runs and whether it is a stream on air or yet to start.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
struct Detail {
    #[serde(default)]
    seconds: i64,
    #[serde(default)]
    live: bool,
    #[serde(default)]
    upcoming: bool,
}

impl Detail {
    fn of(v: &VideoDetails) -> Detail {
        Detail { seconds: iso_duration_seconds(&v.content.duration), live: v.snippet.broadcast == "live", upcoming: v.snippet.broadcast == "upcoming" }
    }

    fn length_ms(&self) -> Option<i64> {
        (self.seconds > 0 && !self.live).then_some(self.seconds * 1000)
    }

    /// Whether it will read the same next time: a stream on air or yet to start will not.
    fn settled(&self) -> bool {
        !self.live && !self.upcoming
    }
}

/// The seconds in a length such as PT1H2M3S or P1DT30M. A stream on air has P0D, which is none.
fn iso_duration_seconds(s: &str) -> i64 {
    let (mut total, mut number, mut in_time) = (0i64, 0i64, false);
    for c in s.chars() {
        match c {
            '0'..='9' => number = number * 10 + i64::from(c as u8 - b'0'),
            'T' => in_time = true,
            _ => {
                total += number
                    * match (c, in_time) {
                        ('W', false) => 604_800,
                        ('D', false) => 86_400,
                        ('H', true) => 3_600,
                        ('M', true) => 60,
                        ('S', true) => 1,
                        _ => 0,
                    };
                number = 0;
            }
        }
    }
    total
}

/// What earlier refreshes were told of the videos.
fn kept_details() -> BTreeMap<String, Detail> {
    host::kv_get_string(DETAILS_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// What the API says of each of the videos, starting from what was `kept`. A refresh asks only
/// about videos it has not asked about, and streams that had not ended.
fn details<'a>(client: &Client, kept: &BTreeMap<String, Detail>, ids: impl Iterator<Item = &'a str>, budget: &mut Budget) -> BTreeMap<String, Detail> {
    let ids: Vec<&str> = ids.collect();
    let mut known = kept.clone();
    known.retain(|id, _| ids.contains(&id.as_str()));
    let ask: Vec<&str> = ids.iter().copied().filter(|id| !known.get(*id).is_some_and(Detail::settled)).collect();
    let fields = url_encode("items(id,snippet/liveBroadcastContent,contentDetails/duration)");
    let mut asked = false;
    for chunk in ask.chunks(DETAILS_PER_CALL) {
        if budget.left() == 0 {
            break;
        }
        match client.get_json::<Page<VideoDetails>>(&format!("videos?part=snippet,contentDetails&maxResults=50&fields={fields}&id={}", chunk.join(",")), budget) {
            Ok(page) => {
                asked = true;
                // A video YouTube no longer knows is not asked about again.
                for id in chunk {
                    known.insert(id.to_string(), Detail::default());
                }
                for v in &page.items {
                    known.insert(v.id.clone(), Detail::of(v));
                }
            }
            Err(e) => {
                sdk::warn!("video lengths: {e}");
                break;
            }
        }
    }
    if asked {
        host::kv_set(DETAILS_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
    }
    known
}

// ---------------------------------------------------------------------------
// One playlist as a row
// ---------------------------------------------------------------------------

/// A playlist's videos in the playlist's order, with its name.
#[derive(Default)]
struct Queue {
    title: Option<String>,
    videos: Vec<Queued>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Queued {
    video: Video,
    /// The picture the API names for it, when the API was asked.
    #[serde(default)]
    picture: Option<String>,
}

impl Queue {
    /// Read through the account when there is one, which also reaches its private playlists,
    /// and from the playlist's public feed otherwise.
    fn read(list: &str, account: Option<&Client>, now_ms: i64, budget: &mut Budget) -> Result<Queue, String> {
        let Some(client) = account else { return Queue::from_feed(list, budget) };
        match client.playlist_items(list, budget) {
            Ok(videos) => Ok(Queue { title: client.playlist_title(list, now_ms, budget), videos }),
            // A public playlist is still in its feed when the API will not answer.
            Err(e) => Queue::from_feed(list, budget).map_err(|_| e),
        }
    }

    fn from_feed(list: &str, budget: &mut Budget) -> Result<Queue, String> {
        if !budget.spend() {
            return Err(host::BUDGET_SPENT.into());
        }
        let xml = feed(&Source::Playlist(list.to_string()))?;
        let videos = parse_feed(&xml).into_iter().map(|video| Queued { video, picture: None }).collect();
        Ok(Queue { title: feed_title(&xml), videos })
    }
}

impl Queued {
    /// An entry of the playlist, unless its video was deleted or made private.
    fn listed(item: PlaylistItem) -> Option<Queued> {
        let published_ms = sdk::parse_iso8601(item.details.published.as_deref()?)?;
        if item.details.video_id.is_empty() || item.snippet.title.is_empty() {
            return None;
        }
        let picture = item.snippet.thumbnails.best();
        Some(Queued { video: Video { id: item.details.video_id, title: item.snippet.title, channel: item.snippet.channel, published_ms, short: false }, picture })
    }
}

/// The playlist a setting names by its id or by a link that carries it.
pub fn parse_playlist(raw: &str) -> Result<String, String> {
    let named = raw.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter_map(parse_piece).find_map(|source| match source {
        Source::Playlist(id) => Some(id),
        _ => None,
    });
    if named.as_deref() == Some("WL") {
        // Translators: "Watch later" is YouTube's own playlist of that name.
        return Err(t!("YouTube does not hand out Watch later. Name a playlist of your own in the plugin's settings."));
    }
    // Translators: {piece} is what was typed into the "Playlist as a row" setting.
    named.ok_or_else(|| t!("\"{piece}\" is not a playlist's id or link. Check the playlist in the plugin's settings.", piece = raw.trim()))
}

/// The row's title from the playlist's name, which is cut short so the ending still fits.
fn queue_title(name: &str) -> String {
    let name: String = name.chars().take(40).collect();
    // Translators: the title of a row of one playlist's videos. {playlist} is the playlist's name, as its owner wrote it.
    t!("{playlist} on YouTube", playlist = name.trim())
}

/// A feed's own title, which for a playlist's feed is the playlist's name.
fn feed_title(xml: &str) -> Option<String> {
    let head = xml.split("<entry>").next()?;
    let start = head.find("<title>")? + "<title>".len();
    let end = start + head[start..].find("</title>")?;
    let title = quick_xml::escape::unescape(&head[start..end]).ok()?.trim().to_string();
    (!title.is_empty()).then_some(title)
}

// ---------------------------------------------------------------------------
// A row for each of the account's first playlists, read in turn
// ---------------------------------------------------------------------------

/// What was last read of a playlist that has a row.
#[derive(Serialize, Deserialize, Default)]
struct KeptList {
    /// When it was last asked for, whether or not it came.
    read_ms: i64,
    /// Its count of videos in the account's list of playlists when a read last came.
    #[serde(default)]
    count: Option<u32>,
    /// Whether the last read that came had no video left to show.
    #[serde(default)]
    empty: bool,
    /// Its name and its place among the rows, for a refresh that cannot read the list.
    #[serde(default)]
    title: String,
    #[serde(default)]
    place: usize,
    #[serde(default)]
    videos: Vec<Queued>,
}

/// A playlist's row as this refresh shows it.
struct OwnRow {
    id: String,
    title: String,
    videos: Vec<Queued>,
}

fn row_id(list: &str) -> String {
    format!("list:{list}")
}

/// Whether a playlist could have a row: it has a name and videos, an id the TV takes, and is
/// not the one the "Playlist as a row" setting already shows.
fn may_have_row(p: &Playlist, queue: Option<&str>) -> bool {
    !p.id.is_empty() && !p.snippet.title.trim().is_empty() && p.details.item_count != Some(0) && Some(p.id.as_str()) != queue && row_id(&p.id).len() <= ROW_ID_BYTES
}

/// What was kept of a playlist when its last read that came found nothing to show.
fn found_empty<'a>(p: &Playlist, kept: &'a BTreeMap<String, KeptList>) -> Option<&'a KeptList> {
    kept.get(&p.id).filter(|k| k.empty)
}

/// The playlists that get rows: the first few in YouTube's order that may have one and were
/// not found empty.
fn with_rows<'a>(listed: &'a [Playlist], queue: Option<&str>, kept: &BTreeMap<String, KeptList>) -> Vec<&'a Playlist> {
    listed.iter().filter(|p| may_have_row(p, queue) && found_empty(p, kept).is_none()).take(PLAYLIST_ROWS).collect()
}

/// Playlists found empty whose count of videos has changed since, placed where a read that
/// finds videos would give them a row.
fn to_recheck<'a>(listed: &'a [Playlist], queue: Option<&str>, kept: &BTreeMap<String, KeptList>) -> Vec<&'a Playlist> {
    let mut out = Vec::new();
    let mut rows = 0;
    for p in listed.iter().filter(|p| may_have_row(p, queue)) {
        if rows == PLAYLIST_ROWS {
            break;
        }
        match found_empty(p, kept) {
            Some(k) if k.count != p.details.item_count => out.push(p),
            Some(_) => {}
            None => rows += 1,
        }
    }
    out
}

/// Rows for the account's first playlists. A refresh reads `PLAYLIST_READS` of them and of those
/// to recheck: at most one whose count of videos changed, the rest those asked for longest ago. The others show
/// what was kept, and so do all of them when the account's list of playlists was not read.
fn own_rows(client: &Client, listed: Option<&[Playlist]>, queue: Option<&str>, now_ms: i64, budget: &mut Budget) -> Vec<OwnRow> {
    let stored = host::kv_get(OWN_ROWS_KEY);
    let mut kept: BTreeMap<String, KeptList> = stored.as_deref().and_then(|v| serde_json::from_slice(v).ok()).unwrap_or_default();
    let Some(listed) = listed else {
        let mut rows: Vec<(usize, OwnRow)> = kept
            .into_iter()
            .filter(|(id, k)| Some(id.as_str()) != queue && !k.title.is_empty() && !k.videos.is_empty())
            .map(|(id, k)| (k.place, OwnRow { id, title: k.title, videos: k.videos }))
            .collect();
        rows.sort_by_key(|(place, _)| *place);
        if !rows.is_empty() {
            sdk::info!("{} playlists' rows shown as last read", rows.len());
        }
        return rows.into_iter().map(|(_, row)| row).collect();
    };
    let mut due = with_rows(listed, queue, &kept);
    due.extend(to_recheck(listed, queue, &kept));
    // A time noted while the clock was ahead counts as never read.
    due.sort_by_key(|p| kept.get(&p.id).map(|k| k.read_ms).filter(|ms| *ms <= now_ms).unwrap_or(0));
    let changed = due.iter().position(|p| kept.get(&p.id).is_some_and(|k| k.count != p.details.item_count));
    let mut reads: Vec<&Playlist> = changed.map(|at| due.remove(at)).into_iter().collect();
    reads.extend(due.into_iter().take(PLAYLIST_READS - reads.len()));
    for p in reads {
        if budget.left() == 0 {
            break;
        }
        let entry = kept.entry(p.id.clone()).or_default();
        entry.read_ms = now_ms;
        match client.playlist_items(&p.id, budget) {
            Ok(videos) => {
                entry.count = p.details.item_count;
                entry.empty = videos.is_empty();
                entry.videos = videos;
            }
            // A playlist that did not come keeps last time's videos and waits its turn again.
            Err(e) => sdk::warn!("playlist {}: {e}", p.id),
        }
    }
    // Playlists found empty are remembered, so they keep out of the rows until a read finds
    // videos in them.
    let chosen = with_rows(listed, queue, &kept);
    kept.retain(|id, k| listed.iter().any(|p| &p.id == id) && (k.empty || chosen.iter().any(|c| &c.id == id)));
    for (place, p) in chosen.iter().enumerate() {
        if let Some(k) = kept.get_mut(&p.id) {
            k.title = p.snippet.title.clone();
            k.place = place;
        }
    }
    if kept.is_empty() {
        if stored.is_some() {
            host::kv_delete(OWN_ROWS_KEY);
        }
    } else {
        match fitted_lists(&mut kept) {
            Some(json) if stored.as_deref() != Some(&json[..]) => host::kv_set(OWN_ROWS_KEY, &json),
            Some(_) => {}
            None => {
                sdk::warn!("too much in the playlists' rows to remember between refreshes; starting over");
                host::kv_delete(OWN_ROWS_KEY);
            }
        }
    }
    chosen
        .into_iter()
        .filter_map(|p| {
            let videos = kept.get(&p.id).map(|k| k.videos.clone()).filter(|v| !v.is_empty())?;
            Some(OwnRow { id: p.id.clone(), title: p.snippet.title.clone(), videos })
        })
        .collect()
}

/// The kept playlists as they fit the store, with fewer videos each when they do not.
fn fitted_lists(kept: &mut BTreeMap<String, KeptList>) -> Option<Vec<u8>> {
    for most in [50, 25, 10] {
        for k in kept.values_mut() {
            k.videos.truncate(most);
        }
        if let Some(json) = serde_json::to_vec(kept).ok().filter(|json| json.len() <= CACHE_BYTES) {
            return Some(json);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Subscriptions' feeds, spread over refreshes
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default, Clone)]
struct CachedChannel {
    title: String,
    fetched_ms: i64,
    /// When the feed was last asked for, whether or not it came.
    #[serde(default)]
    attempted_ms: i64,
    #[serde(default)]
    videos: Vec<Video>,
}

/// A feed read in turn: a subscribed channel, or an entry far down the channels setting.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Followed {
    /// What the cache knows it by: a channel's id, or `list:` and a playlist's.
    key: String,
    title: String,
}

impl Followed {
    fn subscribed(s: Subscribed) -> Followed {
        Followed { key: s.channel_id, title: s.title }
    }

    /// An entry of the channels setting; a handle that could not be looked up names no feed.
    fn listed(source: &Source) -> Option<Followed> {
        let key = match source {
            Source::Channel(id) => id.clone(),
            Source::Playlist(id) => format!("list:{id}"),
            Source::Named(_) => return None,
        };
        Some(Followed { key, title: source.label() })
    }

    fn source(&self) -> Source {
        match self.key.strip_prefix("list:") {
            Some(id) => Source::Playlist(id.to_string()),
            None => Source::Channel(self.key.clone()),
        }
    }
}

/// The newest videos of each followed feed, from the public feeds. A refresh reads the feeds
/// not asked for longest, as many as the budget allows, and keeps the rest from last time, so
/// a long list still fits the host's fetches.
#[derive(Serialize, Deserialize, Default)]
struct SubsCache {
    channels: BTreeMap<String, CachedChannel>,
}

impl SubsCache {
    fn load() -> SubsCache {
        host::kv_get(SUBS_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
    }

    fn save(&self, now_ms: i64) {
        match self.fitted(now_ms) {
            Some(json) => host::kv_set(SUBS_KEY, &json),
            None => {
                sdk::warn!("too many channels to remember between refreshes; starting over");
                host::kv_delete(SUBS_KEY);
            }
        }
    }

    /// The cache as it fits the store: with fewer videos a feed, and then with none for the
    /// feeds read longest ago. Every feed keeps its entry, so each still gets its turn and its
    /// videos come back when it is read again.
    fn fitted(&self, now_ms: i64) -> Option<Vec<u8>> {
        let mut trimmed = SubsCache { channels: self.channels.clone() };
        let fits = |cache: &SubsCache| serde_json::to_vec(cache).ok().filter(|json| json.len() <= CACHE_BYTES);
        for per_channel in [STORED_PER_CHANNEL, 3, 2, 1] {
            for c in trimmed.channels.values_mut() {
                c.videos.truncate(per_channel);
            }
            if let Some(json) = fits(&trimmed) {
                return Some(json);
            }
        }
        // A time noted while the clock was ahead counts as never read.
        let mut oldest: Vec<(i64, String)> = trimmed.channels.iter().map(|(key, c)| (if c.fetched_ms > now_ms { 0 } else { c.fetched_ms }, key.clone())).collect();
        oldest.sort();
        for batch in oldest.chunks(oldest.len().div_ceil(8).max(1)) {
            for (_, key) in batch {
                if let Some(c) = trimmed.channels.get_mut(key) {
                    c.videos.clear();
                }
            }
            if let Some(json) = fits(&trimmed) {
                return Some(json);
            }
        }
        None
    }

    /// The feeds kept from earlier that `followed` does not name.
    fn others(&self, followed: &[Followed]) -> Vec<Followed> {
        self.channels.iter().filter(|(key, _)| !followed.iter().any(|f| &f.key == *key)).map(|(key, c)| Followed { key: key.clone(), title: c.title.clone() }).collect()
    }

    /// Reads the feeds due, those not asked for longest first, keeping `reserve` fetches back,
    /// and forgets feeds no longer followed. What is kept of a feed follows `shorts`, so after
    /// that setting changes each channel catches up when its turn comes.
    fn refresh(&mut self, followed: &[Followed], now_ms: i64, shorts: bool, upcoming: &dyn Fn(&Video) -> bool, reserve: usize, budget: &mut Budget) {
        self.channels.retain(|key, _| followed.iter().any(|f| &f.key == key));
        let mut due: Vec<&Followed> = followed.iter().collect();
        // A time noted while the clock was ahead counts as never read.
        let noted = |ms: i64| if ms > now_ms { 0 } else { ms };
        due.sort_by_key(|f| self.channels.get(&f.key).map_or(0, |c| noted(c.attempted_ms).max(noted(c.fetched_ms))));
        let mut read = 0;
        for s in due {
            if budget.left() <= reserve || !budget.spend() {
                break;
            }
            read += 1;
            let entry = self.channels.entry(s.key.clone()).or_default();
            entry.title = s.title.clone();
            entry.attempted_ms = now_ms;
            match source_videos(&s.source(), STORED_PER_CHANNEL, shorts, upcoming, reserve, budget) {
                Ok(mut videos) => {
                    keep_ready(&mut videos, STORED_PER_CHANNEL, upcoming);
                    entry.videos = videos;
                    entry.fetched_ms = now_ms;
                }
                // A feed that did not come keeps last time's videos and waits its turn again.
                Err(e) => sdk::warn!("{}: {e}", s.title),
            }
        }
        sdk::info!("{read} of {} followed feeds read this time", followed.len());
    }
}

/// A channel or a playlist, as the user wrote it. A channel named by its handle or an old-style
/// link is looked up on its page before its feed can be read.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    Channel(String),
    Playlist(String),
    Named(String),
}

impl Source {
    fn feed_url(&self) -> String {
        match self {
            Source::Channel(id) => format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"),
            Source::Playlist(id) => format!("https://www.youtube.com/feeds/videos.xml?playlist_id={id}"),
            Source::Named(name) => page_url(name),
        }
    }

    fn label(&self) -> String {
        match self {
            Source::Channel(id) => format!("channel {id}"),
            Source::Playlist(id) => format!("playlist {id}"),
            Source::Named(name) => format!("channel {name}"),
        }
    }
}

/// Accepts channel ids, `/channel/UC…` links, @handles, `/c/` and `/user/` links, playlist ids
/// and `list=` links, separated by line breaks, spaces, commas or semicolons. A line that names
/// a source may carry other words; one that names nothing is refused, naming it so the user can
/// fix it. A row of a Google Takeout subscriptions export is an id, the channel's link and its
/// title, and is read as that whatever the field it was pasted into did with the line breaks.
pub fn parse_sources(raw: &str) -> Result<Vec<Source>, String> {
    let mut out = Vec::new();
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let before = out.len();
        let mut unknown: Option<&str> = None;
        let pieces: Vec<&str> = line.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()).collect();
        for (i, piece) in pieces.iter().enumerate() {
            // After an id and the link to the same channel comes that channel's title, whose
            // words name nothing unless one is plainly a link or a handle.
            let title = i >= 2 && channel_link(pieces[i - 1]).is_some_and(|id| pieces[i - 2].ends_with(&id));
            let found = out.len();
            out.extend(piece.split_whitespace().filter(|word| !title || word.starts_with('@') || word.contains('/')).filter_map(parse_piece));
            if out.len() == found && !title {
                unknown = unknown.or(Some(piece));
            }
        }
        // An export's heading names nothing and is no mistake.
        let heading = line.get(..10).is_some_and(|h| h.eq_ignore_ascii_case("channel id"));
        if out.len() == before
            && !heading
            && let Some(piece) = unknown
        {
            // Translators: {piece} is what was typed into the Channels setting.
            return Err(t!("\"{piece}\" is not a channel or playlist id or link. Check the channels in the plugin's settings.", piece = piece));
        }
    }
    out.dedup();
    Ok(out)
}

/// The channel id in a `/channel/` link.
fn channel_link(piece: &str) -> Option<String> {
    let id = id_token(piece.split("/channel/").nth(1)?);
    (!id.is_empty()).then_some(id)
}

fn parse_piece(piece: &str) -> Option<Source> {
    // A bare id pasted from a share link can carry "?si=…" after it.
    let token = id_token(piece);
    if let Some(id) = find_param(piece, "list=") {
        Some(Source::Playlist(id))
    } else if let Some(id) = find_param(piece, "channel_id=") {
        Some(Source::Channel(id))
    } else if let Some(rest) = piece.split("/channel/").nth(1) {
        Some(Source::Channel(id_token(rest)))
    } else if let Some(rest) = piece.split("/playlist/").nth(1) {
        Some(Source::Playlist(id_token(rest)))
    } else if token.starts_with("UC") && token.len() == 24 && !piece.contains('/') {
        Some(Source::Channel(token))
    } else if ["PL", "UU", "OL", "FL", "RD"].iter().any(|p| token.starts_with(p)) && token.len() >= 13 && !piece.contains('/') {
        Some(Source::Playlist(token))
    } else if let Some(rest) = piece.strip_prefix('@').or_else(|| piece.split("/@").nth(1)) {
        let handle = name_token(rest);
        (!handle.is_empty()).then(|| Source::Named(format!("@{handle}")))
    } else if let Some(rest) = piece.split("/c/").nth(1) {
        let name = name_token(rest);
        (!name.is_empty()).then(|| Source::Named(format!("c/{name}")))
    } else if let Some(rest) = piece.split("/user/").nth(1) {
        let name = name_token(rest);
        (!name.is_empty()).then(|| Source::Named(format!("user/{name}")))
    } else {
        None
    }
}

fn page_url(name: &str) -> String {
    let mut path = String::new();
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b'@' => path.push(b as char),
            _ => path.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://www.youtube.com/{path}")
}

/// Turns channels named by a handle or an old-style link into channel ids from the channel's own
/// page, each looked up once and remembered. A refresh looks up at most `LOOKUPS` and keeps
/// `reserve` fetches back; a channel not found this time is left out and said so.
fn resolve_named(sources: Vec<Source>, reserve: usize, budget: &mut Budget, failures: &mut Vec<(String, String)>) -> Vec<Source> {
    let mut known: BTreeMap<String, String> = host::kv_get_string(HANDLES_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut learned = false;
    let (mut looked_up, mut waiting) = (0, 0);
    let mut out = Vec::new();
    for source in sources {
        let Source::Named(name) = source else {
            out.push(source);
            continue;
        };
        if let Some(id) = known.get(&name) {
            out.push(Source::Channel(id.clone()));
            continue;
        }
        if looked_up == LOOKUPS || budget.left() <= reserve || !budget.spend() {
            waiting += 1;
            continue;
        }
        looked_up += 1;
        match channel_page_id(&name) {
            Ok(id) => {
                known.insert(name, id.clone());
                learned = true;
                out.push(Source::Channel(id));
            }
            Err(e) => failures.push((format!("channel {name}"), e)),
        }
    }
    if waiting > 0 {
        failures.push((format!("{waiting} channels left to look up"), host::BUDGET_SPENT.to_string()));
    }
    if learned {
        host::kv_set(HANDLES_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
    }
    out
}

/// The channel id on the page at youtube.com/{name}. The consent cookie keeps YouTube from
/// answering with its cookie notice instead of the page, and a desktop browser's name keeps it
/// from sending the TV to the mobile site.
fn channel_page_id(name: &str) -> Result<String, String> {
    let req = HttpRequest::get(page_url(name))
        .header("Accept", "text/html")
        .header("Accept-Language", "en")
        .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36")
        .header("Cookie", "SOCS=CAI; CONSENT=YES+");
    let r = sdk::fetch_online("YouTube", &req)?;
    match r.status {
        // Translators: {name} is a channel's handle or the end of its link, such as @mkbhd.
        404 => Err(t!("YouTube has no channel {name}. Check the channels in the plugin's settings.", name = name)),
        s if !(200..300).contains(&s) => Err(sdk::online_error("YouTube", s)),
        _ => {
            let html = if r.body_base64.is_some() { String::from_utf8_lossy(&sdk::body_bytes(r)).into_owned() } else { r.body };
            channel_id_in(&html).ok_or_else(|| t!("YouTube's page for {name} doesn't say which channel it is. Use the channel's id, which starts with UC, instead.", name = name))
        }
    }
}

/// The page's own channel id: its canonical link, else its identifier, else its external id.
pub fn channel_id_in(html: &str) -> Option<String> {
    let canonical = html.find("rel=\"canonical\" href=\"").and_then(|start| {
        let link = &html[start..];
        let end = link[23..].find('"')? + 23;
        let channel = link[..end].find("/channel/")? + 9;
        Some(id_token(&link[channel..end]))
    });
    let marked = |marker: &str| html.find(marker).map(|start| id_token(&html[start + marker.len()..]));
    [canonical, marked("itemprop=\"identifier\" content=\""), marked("\"externalId\":\"")].into_iter().flatten().find(|id| id.starts_with("UC") && id.len() == 24)
}

fn find_param(s: &str, key: &str) -> Option<String> {
    let start = s.find(key)? + key.len();
    Some(id_token(&s[start..]))
}

fn id_token(s: &str) -> String {
    s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect()
}

/// A handle or channel name as it appears in a link, which may carry dots.
fn name_token(s: &str) -> String {
    s.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub published_ms: i64,
    /// A vertical Short rather than a video.
    #[serde(default)]
    pub short: bool,
}

/// Videos from YouTube's Atom feed, in feed order (newest first).
pub fn parse_feed(xml: &str) -> Vec<Video> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut current: Option<Video> = None;
    let mut feed_author = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if name == "entry" {
                    current = Some(Video { id: String::new(), title: String::new(), channel: feed_author.clone(), published_ms: 0, short: false });
                }
                path.push(name);
                text.clear();
            }
            Ok(Event::Text(t)) => {
                let raw = t.into_inner();
                text.push_str(&quick_xml::escape::unescape(raw.as_ref()).map(|c| c.into_owned()).unwrap_or_else(|_| raw.into_owned()));
            }
            Ok(Event::GeneralRef(r)) => text.push_str(&entity(&r)),
            // An entry's own link goes to /shorts/ when it is a Short.
            Ok(Event::Empty(e)) if e.name().as_ref() == "link" && path.last().is_some_and(|p| p == "entry") => {
                let href = e.try_get_attribute("href").ok().flatten().map(|a| a.value.into_owned()).unwrap_or_default();
                if let Some(v) = current.as_mut() {
                    v.short |= href.contains("/shorts/");
                }
            }
            Ok(Event::End(_)) => {
                let value = text.trim().to_string();
                text.clear();
                let in_entry = path.iter().any(|p| p == "entry");
                let tag = path.last().map(String::as_str).unwrap_or("");
                let parent = path.iter().rev().nth(1).map(String::as_str).unwrap_or("");
                if !value.is_empty() {
                    match (in_entry, tag, parent) {
                        (true, "yt:videoId", _) => current.as_mut().map(|v| v.id = value),
                        (true, "title", "entry") => current.as_mut().map(|v| v.title = value),
                        (true, "name", "author") => current.as_mut().map(|v| v.channel = value),
                        (true, "published", "entry") => current.as_mut().map(|v| v.published_ms = sdk::parse_iso8601(&value).unwrap_or(0)),
                        (false, "name", "author") => {
                            feed_author = value;
                            None
                        }
                        _ => None,
                    };
                }
                if tag == "entry" {
                    out.extend(current.take().filter(|v| !v.id.is_empty() && !v.title.is_empty()));
                }
                path.pop();
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

/// The text an entity reference stands for: `&amp;`, `&#8217;` and friends.
fn entity(r: &quick_xml::events::BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    match r.as_ref() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        _ => "",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns:media="http://search.yahoo.com/mrss/" xmlns="http://www.w3.org/2005/Atom">
 <title>Marques Brownlee</title>
 <author><name>Marques Brownlee</name><uri>https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ</uri></author>
 <entry>
  <id>yt:video:scwlR0QHGOk</id>
  <yt:videoId>scwlR0QHGOk</yt:videoId>
  <title>The NEW Tesla Roadster: My Honest Reaction</title>
  <author><name>Marques Brownlee</name></author>
  <published>2026-10-17T02:09:23+00:00</published>
  <media:group><media:title>The NEW Tesla Roadster: My Honest Reaction</media:title><media:thumbnail url="https://i4.ytimg.com/vi/scwlR0QHGOk/hqdefault.jpg" width="480" height="360"/></media:group>
 </entry>
 <entry>
  <yt:videoId>sh0rtsVid01</yt:videoId>
  <title>One minute on the new phone</title>
  <link rel="alternate" href="https://www.youtube.com/shorts/sh0rtsVid01"/>
  <published>2026-10-12T10:00:00+00:00</published>
 </entry>
 <entry>
  <yt:videoId>abc123DEF45</yt:videoId>
  <link rel="alternate" href="https://www.youtube.com/watch?v=abc123DEF45"/>
  <title>Second &amp; last, it&#8217;s here</title>
  <author><name>Marques Brownlee</name></author>
  <published>2026-10-10T10:00:00+00:00</published>
 </entry>
</feed>"#;

    #[test]
    fn feed_entries_are_read_in_order() {
        let v = parse_feed(FEED);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].id, "scwlR0QHGOk");
        assert_eq!(v[0].title, "The NEW Tesla Roadster: My Honest Reaction");
        assert_eq!(v[0].channel, "Marques Brownlee");
        assert_eq!(v[0].published_ms, 1792202963000);
        assert_eq!(v.iter().map(|v| v.short).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(v[2].title, "Second & last, it\u{2019}s here");
    }

    #[test]
    fn sources_come_in_every_shape() {
        let s = parse_sources("UCBJycsmduvYEL83R_U4JriQ, https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ/videos\nhttps://www.youtube.com/playlist?list=PLx1234567890abc\nPLx1234567890abc").unwrap();
        assert_eq!(s, vec![Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()), Source::Playlist("PLx1234567890abc".into())]);
        assert_eq!(parse_sources("PLx1234567890abc?si=Zx9").unwrap(), vec![Source::Playlist("PLx1234567890abc".into())]);
        assert_eq!(parse_sources("not a thing").unwrap_err(), "\"not a thing\" is not a channel or playlist id or link. Check the channels in the plugin's settings.");
        // A line that names a channel may carry other words, as an export's title column does.
        assert_eq!(parse_sources("UCBJycsmduvYEL83R_U4JriQ, not a thing").unwrap(), vec![Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into())]);
    }

    #[test]
    fn handles_and_old_links_are_channels_to_look_up() {
        let s = parse_sources("https://www.youtube.com/@mkbhd/videos\n@Veritasium\nhttps://youtube.com/c/SomeName?si=1\nhttps://www.youtube.com/user/oldname").unwrap();
        assert_eq!(s, vec![Source::Named("@mkbhd".into()), Source::Named("@Veritasium".into()), Source::Named("c/SomeName".into()), Source::Named("user/oldname".into())]);
        assert_eq!(Source::Named("@mkbhd".into()).feed_url(), "https://www.youtube.com/@mkbhd");
        assert_eq!(page_url("@a b"), "https://www.youtube.com/@a%20b");
        assert_eq!(Source::Named("c/x".into()).label(), "channel c/x");
        assert!(parse_sources("@").is_err());
        // Line breaks pasted into a one-line field arrive as spaces.
        let spaced = parse_sources("@one @two https://www.youtube.com/@three").unwrap();
        assert_eq!(spaced, vec![Source::Named("@one".into()), Source::Named("@two".into()), Source::Named("@three".into())]);
    }

    #[test]
    fn a_takeout_export_can_be_pasted_whole() {
        let csv = "Channel Id,Channel Url,Channel Title\nUCBJycsmduvYEL83R_U4JriQ,http://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ,Marques Brownlee\nUCHnyfMqiRRG1u-2MsSQLbXA,http://www.youtube.com/channel/UCHnyfMqiRRG1u-2MsSQLbXA,\"Smith, John\"\n";
        let s = parse_sources(csv).unwrap();
        assert_eq!(s, vec![Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()), Source::Channel("UCHnyfMqiRRG1u-2MsSQLbXA".into())]);
        // A one-line field turns the line breaks into spaces, or drops them.
        assert_eq!(parse_sources(&csv.replace('\n', " ")).unwrap(), s);
        assert_eq!(parse_sources(&csv.replace('\n', "")).unwrap(), s);
        // The export may sit under or above other entries, which are read as well.
        let mixed = vec![Source::Named("@veritasium".into()), Source::Channel("UCBJycsmduvYEL83R_U4JriQ".into()), Source::Channel("UCHnyfMqiRRG1u-2MsSQLbXA".into()), Source::Named("@mkbhd".into())];
        assert_eq!(parse_sources(&format!("@veritasium\n{csv}@mkbhd")).unwrap(), mixed);
        assert_eq!(parse_sources(&format!("@veritasium {} @mkbhd", csv.replace('\n', " ").trim())).unwrap(), mixed);
        // Rows without the heading still name their channels, and a title's words name none.
        let rows = "UCBJycsmduvYEL83R_U4JriQ,http://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ,Me@Work UCHnyfMqiRRG1u-2MsSQLbXA,http://www.youtube.com/channel/UCHnyfMqiRRG1u-2MsSQLbXA,Other";
        assert_eq!(parse_sources(rows).unwrap(), s);
    }

    #[test]
    fn a_channel_page_names_its_channel() {
        let page = r#"<html><link rel="canonical" href="https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ"><meta itemprop="identifier" content="UCother000000000000000x">"#;
        assert_eq!(channel_id_in(page).as_deref(), Some("UCBJycsmduvYEL83R_U4JriQ"));
        assert_eq!(channel_id_in(r#"<link rel="canonical" href="https://m.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ/videos">"#).as_deref(), Some("UCBJycsmduvYEL83R_U4JriQ"));
        assert_eq!(channel_id_in(r#"<link rel="canonical" href="https://www.youtube.com/@mkbhd"><meta itemprop="identifier" content="UCBJycsmduvYEL83R_U4JriQ">"#).as_deref(), Some("UCBJycsmduvYEL83R_U4JriQ"));
        assert_eq!(channel_id_in(r#"<link rel="canonical" href="https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ"#), None);
        assert_eq!(channel_id_in(r#"<meta itemprop="identifier" content="UCHnyfMqiRRG1u-2MsSQLbXA">"#).as_deref(), Some("UCHnyfMqiRRG1u-2MsSQLbXA"));
        assert_eq!(channel_id_in(r#"{"externalId":"UCHnyfMqiRRG1u-2MsSQLbXA","channelId":"UCBJycsmduvYEL83R_U4JriQ"}"#).as_deref(), Some("UCHnyfMqiRRG1u-2MsSQLbXA"));
        assert_eq!(channel_id_in(r#"{"channelId":"UCBJycsmduvYEL83R_U4JriQ"}"#), None);
        assert_eq!(channel_id_in("nothing here"), None);
    }

    #[test]
    fn a_handle_that_cannot_be_looked_up_is_reported_not_fatal() {
        let mut budget = Budget::new(1);
        let mut failures = Vec::new();
        let sources = resolve_named(vec![Source::Named("@one".into()), Source::Channel("UCx".into()), Source::Named("@two".into())], 0, &mut budget, &mut failures);
        assert_eq!(sources, vec![Source::Channel("UCx".into())]);
        assert_eq!(budget.left(), 0);
        assert_eq!(failures.len(), 2);
        assert_eq!(failures[0].0, "channel @one");
        assert_eq!(failures[1].1, host::BUDGET_SPENT);
    }

    #[test]
    fn feed_urls_point_at_youtube() {
        assert_eq!(Source::Channel("UCx".into()).feed_url(), "https://www.youtube.com/feeds/videos.xml?channel_id=UCx");
        assert_eq!(Source::Playlist("PLy".into()).feed_url(), "https://www.youtube.com/feeds/videos.xml?playlist_id=PLy");
    }

    #[test]
    fn the_apis_pages_are_read() {
        let page: Page<Subscription> = serde_json::from_str(
            r#"{"kind":"youtube#subscriptionListResponse","nextPageToken":"CDIQAA","items":[
                {"id":"s1","snippet":{"title":"Marques Brownlee","resourceId":{"kind":"youtube#channel","channelId":"UCBJycsmduvYEL83R_U4JriQ"},"thumbnails":{"default":{"url":"https://yt3.ggpht.com/a"}}}},
                {"id":"s2","snippet":{"title":"Odd","resourceId":{"kind":"youtube#channel"}}}]}"#,
        )
        .unwrap();
        assert_eq!(page.next.as_deref(), Some("CDIQAA"));
        let subs: Vec<Subscribed> = page.items.into_iter().filter_map(|s| Some(Subscribed { channel_id: s.snippet.resource.channel_id.filter(|c| !c.is_empty())?, title: s.snippet.title })).collect();
        assert_eq!(subs, vec![Subscribed { channel_id: "UCBJycsmduvYEL83R_U4JriQ".into(), title: "Marques Brownlee".into() }]);

        let playlists: Page<Playlist> = serde_json::from_str(
            r#"{"items":[{"id":"PLabc","snippet":{"title":"Cooking","thumbnails":{"default":{"url":"d"},"high":{"url":"h"},"maxres":{"url":"m"}}},"contentDetails":{"itemCount":12}},
                        {"id":"PLone","snippet":{"title":"One","thumbnails":{"default":{"url":"d"}}},"contentDetails":{"itemCount":1}}]}"#,
        )
        .unwrap();
        assert_eq!(playlists.items[0].snippet.thumbnails.best().as_deref(), Some("m"));
        assert_eq!(playlists.items[1].snippet.thumbnails.best().as_deref(), Some("d"));
        assert_eq!(playlists.items[0].details.item_count, Some(12));

        let liked: Page<LikedVideo> = serde_json::from_str(r#"{"items":[{"id":"abc123DEF45","snippet":{"title":"Liked one","channelTitle":"Someone","publishedAt":"2026-10-10T10:00:00Z","thumbnails":{"high":{"url":"h"}}}}]}"#).unwrap();
        assert_eq!((liked.items[0].id.as_str(), liked.items[0].snippet.channel.as_str()), ("abc123DEF45", "Someone"));
        assert_eq!(liked.items[0].snippet.published.as_deref().and_then(sdk::parse_iso8601), sdk::parse_iso8601("2026-10-10T10:00:00Z"));

        let e: ApiError = serde_json::from_str(r#"{"error":{"code":403,"message":"The request cannot be completed because you have exceeded your quota.","errors":[{"message":"…","domain":"youtube.quota","reason":"quotaExceeded"}]}}"#).unwrap();
        assert_eq!(e.error.errors[0].reason, "quotaExceeded");
    }

    #[test]
    fn googles_sign_in_answers_are_read() {
        let d: DeviceAnswer = serde_json::from_str(r#"{"device_code":"AH-1Ng","user_code":"GQVQ-JKEC","expires_in":1800,"interval":5,"verification_url":"https://www.google.com/device"}"#).unwrap();
        let device = Device { device_code: d.device_code, user_code: d.user_code, verification_url: d.verification_url, expires_ms: 0 };
        assert_eq!(instruction(&device), "Sign in: on your phone open www.google.com/device and enter GQVQ-JKEC, then press Refresh now here.");
        let t: TokenAnswer = serde_json::from_str(r#"{"access_token":"ya29.a","expires_in":3599,"refresh_token":"1//0g","scope":"https://www.googleapis.com/auth/youtube.readonly","token_type":"Bearer"}"#).unwrap();
        assert_eq!((t.access_token.as_str(), t.refresh_token.as_deref(), t.expires_in), ("ya29.a", Some("1//0g"), 3599));
        let e = oauth_error(r#"{"error":"authorization_pending","error_description":"Precondition Required"}"#);
        assert_eq!(e.error, "authorization_pending");
        assert_eq!(oauth_error("nope").error, "");
        assert_eq!(url_encode("urn:ietf:params:oauth:grant-type:device_code"), "urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code");
    }

    #[test]
    fn subscriptions_are_read_longest_ago_first_within_the_budget() {
        let subs: Vec<Followed> = (1..=5).map(|i| Followed::subscribed(Subscribed { channel_id: format!("UC{i}"), title: format!("Channel {i}") })).collect();
        let mut cache = SubsCache::default();
        cache.channels.insert("UC1".into(), CachedChannel { title: "Channel 1".into(), fetched_ms: 500, ..Default::default() });
        cache.channels.insert("UC2".into(), CachedChannel { title: "Channel 2".into(), fetched_ms: 100, ..Default::default() });
        cache.channels.insert("UCgone".into(), CachedChannel { title: "Unsubscribed".into(), fetched_ms: 900, ..Default::default() });
        // Two fetches above the reserve: the three never-read channels come before the two read ones.
        let mut budget = Budget::new(ART_RESERVE + 2);
        cache.refresh(&subs, 1_000, false, &|_| false, ART_RESERVE, &mut budget);
        assert_eq!(budget.left(), ART_RESERVE);
        assert!(!cache.channels.contains_key("UCgone"));
        // Off the TV the feeds fail, so the entries exist with their titles but no read time.
        let read: Vec<&str> = cache.channels.iter().filter(|(_, c)| c.fetched_ms == 0).map(|(id, _)| id.as_str()).collect();
        assert_eq!(read.len(), 2);
        assert!(read.iter().all(|id| ["UC3", "UC4", "UC5"].contains(id)));
        assert_eq!(cache.channels["UC2"].fetched_ms, 100);
        // A feed that did not come waits its turn: next the channel never asked, then the oldest read.
        let mut budget = Budget::new(ART_RESERVE + 2);
        cache.refresh(&subs, 2_000, false, &|_| false, ART_RESERVE, &mut budget);
        assert_eq!(cache.channels.values().filter(|c| c.attempted_ms == 1_000).count(), 2);
        assert_eq!(cache.channels["UC2"].attempted_ms, 2_000);
        assert_eq!(cache.channels["UC1"].attempted_ms, 0);
    }

    #[test]
    fn a_long_list_s_later_entries_take_turns_like_subscriptions() {
        let listed: Vec<Followed> = [Source::Channel("UCa".into()), Source::Playlist("PLb".into()), Source::Named("@gone".into())].iter().filter_map(Followed::listed).collect();
        assert_eq!(listed.iter().map(|f| (f.key.as_str(), f.title.as_str())).collect::<Vec<_>>(), [("UCa", "channel UCa"), ("list:PLb", "playlist PLb")]);
        assert_eq!(listed[0].source(), Source::Channel("UCa".into()));
        assert_eq!(listed[1].source(), Source::Playlist("PLb".into()));

        // What was kept for subscriptions stands in when their list cannot be read.
        let mut cache = SubsCache::default();
        cache.channels.insert("UCa".into(), CachedChannel { title: "channel UCa".into(), ..Default::default() });
        cache.channels.insert("UCsub".into(), CachedChannel { title: "Subscribed".into(), ..Default::default() });
        let kept = cache.others(&listed);
        assert_eq!(kept, [Followed { key: "UCsub".into(), title: "Subscribed".into() }]);

        // A feed dropped from both lists is forgotten.
        let mut budget = Budget::new(ART_RESERVE);
        cache.refresh(&listed, 1_000, false, &|_| false, ART_RESERVE, &mut budget);
        assert_eq!(cache.channels.keys().map(String::as_str).collect::<Vec<_>>(), ["UCa"]);
    }

    #[test]
    fn a_cache_too_big_to_keep_sheds_videos_not_feeds() {
        let video = |n: usize| Video { id: format!("vid{n:08}"), title: "A video with a title of ordinary length, as most have".into(), channel: format!("Channel number {n}"), published_ms: 1_794_000_000_000, short: false };
        let mut cache = SubsCache::default();
        for n in 0..1_200usize {
            cache.channels.insert(format!("UC{n:022}"), CachedChannel { title: format!("channel UC{n:022}"), fetched_ms: n as i64, attempted_ms: n as i64, videos: vec![video(n); 3] });
        }
        let json = cache.fitted(1_200).unwrap();
        assert!(json.len() <= CACHE_BYTES);
        let kept: SubsCache = serde_json::from_slice(&json).unwrap();
        // Every feed keeps its place in the turn; the ones read last keep their videos.
        assert_eq!(kept.channels.len(), 1_200);
        assert_eq!(kept.channels[&format!("UC{:022}", 1_199)].videos.len(), 1);
        assert!(kept.channels[&format!("UC{:022}", 0)].videos.is_empty());
        assert_eq!(kept.channels[&format!("UC{:022}", 0)].attempted_ms, 0);
        assert!(kept.channels.values().filter(|c| !c.videos.is_empty()).count() >= 300);
    }

    #[test]
    fn a_budget_runs_out_quietly() {
        let mut b = Budget::new(2);
        assert!(b.spend());
        assert!(b.spend());
        assert!(!b.spend());
        assert_eq!(b.left(), 0);
        let client = Client { token: "t".into() };
        assert_eq!(client.get_json::<Page<Playlist>>("playlists?mine=true", &mut b).err().as_deref(), Some(host::BUDGET_SPENT));
    }

    #[test]
    fn without_a_client_id_there_is_no_account() {
        let mut budget = Budget::new(FETCH_BUDGET);
        assert!(Account::connect(0, &mut budget).unwrap().is_none());
        assert_eq!(budget.left(), FETCH_BUDGET);
        assert_eq!(<YouTube as sdk::Plugin>::refresh(&RefreshContext::default()).err().as_deref(), Some("Nothing to show yet. Add a channel link or id, or a Google Client ID, in the plugin's settings."));
        assert!(<YouTube as sdk::Plugin>::manifest().settings.iter().all(|s| !s.required));
    }

    #[test]
    fn the_setup_help_is_a_sentence_and_numbered_steps() {
        let manifest = <YouTube as sdk::Plugin>::manifest();
        let help = manifest.settings.iter().find(|s| s.key == "client_id").and_then(|s| s.help.clone()).unwrap();
        let lines: Vec<&str> = help.lines().collect();
        // The TV shows the first line alone; the phone lists the rest as steps with links.
        assert!(lines[0].ends_with("Client secret here."));
        assert_eq!(lines.len(), 7);
        for (n, step) in lines[1..].iter().enumerate() {
            assert!(step.starts_with(&format!("{}. ", n + 1)), "{step}");
        }
        assert_eq!(lines[1..6].iter().filter(|step| step.contains("google.com/")).count(), 5);
    }

    #[test]
    fn a_feed_full_of_shorts_is_read_past_only_when_it_leaves_too_few() {
        // Seven videos among fifteen entries are enough for four, and not for ten.
        assert!(!crowded(FEED_SIZE, 7, 4));
        assert!(crowded(FEED_SIZE, 7, 10));
        assert!(crowded(FEED_SIZE, 0, 1));
        // A feed that is not full is the whole channel, and one with no Shorts lost nothing.
        assert!(!crowded(9, 2, 4));
        assert!(!crowded(FEED_SIZE, FEED_SIZE, 20));
        assert_eq!(WITHOUT_SHORTS.map(|prefix| Source::Playlist(format!("{prefix}x")).feed_url()), [
            "https://www.youtube.com/feeds/videos.xml?playlist_id=UULFx",
            "https://www.youtube.com/feeds/videos.xml?playlist_id=UULVx"
        ]);
    }

    #[test]
    fn videos_yet_to_start_take_no_place_among_a_channel_s_newest() {
        let video = |id: &str| Video { id: id.into(), title: id.into(), channel: "c".into(), published_ms: 1, short: false };
        let soon = |v: &Video| v.id.starts_with("soon");
        let mut videos: Vec<Video> = ["soon1", "a", "soon2", "b", "c", "d"].map(video).into();
        keep_ready(&mut videos, 2, &soon);
        assert_eq!(videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["soon1", "a", "soon2", "b"]);
        // With nothing yet to start it is a plain cut, and a short list is kept whole.
        let mut plain: Vec<Video> = ["a", "b", "c"].map(video).into();
        keep_ready(&mut plain, 2, &|_| false);
        assert_eq!(plain.len(), 2);
        keep_ready(&mut plain, 5, &|_| false);
        assert_eq!(plain.len(), 2);
        // A feed of nothing but announcements does not grow without end.
        let mut announced: Vec<Video> = (0..15).map(|n| video(&format!("soon{n}"))).collect();
        keep_ready(&mut announced, 5, &soon);
        assert_eq!(announced.len(), 10);
    }

    #[test]
    fn feeds_read_together_come_newest_first_and_once() {
        let video = |id: &str, published_ms: i64| Video { id: id.into(), title: id.into(), channel: "c".into(), published_ms, short: false };
        let merged = newest_first(vec![video("b", 2), video("d", 4), video("a", 1), video("d", 4), video("c", 3)]);
        assert_eq!(merged.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["d", "c", "b", "a"]);
    }

    #[test]
    fn a_length_is_read_and_said_in_words() {
        assert_eq!(iso_duration_seconds("PT1H2M3S"), 3_723);
        assert_eq!(iso_duration_seconds("PT15M"), 900);
        assert_eq!(iso_duration_seconds("PT45S"), 45);
        assert_eq!(iso_duration_seconds("P1DT30M"), 88_200);
        assert_eq!(iso_duration_seconds("P0D"), 0);
        assert_eq!(iso_duration_seconds(""), 0);
        assert_eq!(length_text(48 * 60_000), "48 minutes");
        assert_eq!(length_text(2 * 3_600_000 + 25 * 60_000), "2 hours 25 minutes");
        assert_eq!(length_text(20_000), "1 minute");
        let long = Detail { seconds: 754, ..Default::default() };
        assert_eq!(subtitle("Veritasium", Some(&long)), "Veritasium, 13 minutes");
        assert_eq!(subtitle("", Some(&long)), "13 minutes");
        assert_eq!(subtitle("NASA", Some(&Detail { live: true, ..Default::default() })), "NASA, live now");
        assert_eq!(subtitle("NASA", Some(&Detail::default())), "NASA");
        assert_eq!(subtitle("NASA", None), "NASA");
        assert_eq!((long.length_ms(), Detail::default().length_ms()), (Some(754_000), None));
    }

    #[test]
    fn the_api_says_which_videos_have_yet_to_start() {
        let page: Page<VideoDetails> = serde_json::from_str(
            r#"{"items":[
                {"id":"done","snippet":{"liveBroadcastContent":"none"},"contentDetails":{"duration":"PT12M34S"}},
                {"id":"onair","snippet":{"liveBroadcastContent":"live"},"contentDetails":{"duration":"P0D"}},
                {"id":"soon","snippet":{"liveBroadcastContent":"upcoming"},"contentDetails":{"duration":"P0D"}}]}"#,
        )
        .unwrap();
        let read: Vec<Detail> = page.items.iter().map(Detail::of).collect();
        assert_eq!(read[0], Detail { seconds: 754, live: false, upcoming: false });
        assert_eq!((read[1].live, read[1].upcoming, read[1].length_ms()), (true, false, None));
        assert!(read[2].upcoming);
        // Only a video that is over reads the same next time.
        assert_eq!(read.iter().map(Detail::settled).collect::<Vec<_>>(), [true, false, false]);
    }

    #[test]
    fn a_playlist_is_named_by_its_id_or_a_link() {
        assert_eq!(parse_playlist(" PLx1234567890abc ").as_deref(), Ok("PLx1234567890abc"));
        assert_eq!(parse_playlist("https://www.youtube.com/playlist?list=PLx1234567890abc&si=Zx9").as_deref(), Ok("PLx1234567890abc"));
        assert_eq!(parse_playlist("https://www.youtube.com/watch?v=scwlR0QHGOk&list=PLx1234567890abc").as_deref(), Ok("PLx1234567890abc"));
        assert_eq!(parse_playlist("@mkbhd").unwrap_err(), "\"@mkbhd\" is not a playlist's id or link. Check the playlist in the plugin's settings.");
        assert!(parse_playlist("UCBJycsmduvYEL83R_U4JriQ").is_err());
        assert_eq!(parse_playlist("https://www.youtube.com/playlist?list=WL").unwrap_err(), "YouTube does not hand out Watch later. Name a playlist of your own in the plugin's settings.");
        assert_eq!(watch_in("abc", "PLx").view.as_deref(), Some("https://www.youtube.com/watch?v=abc&list=PLx"));
        assert_eq!(queue_title("For the TV"), "For the TV on YouTube");
        assert_eq!(queue_title(&"long ".repeat(20)), "long long long long long long long long on YouTube");
    }

    #[test]
    fn a_playlist_s_feed_and_its_api_page_give_its_videos() {
        assert_eq!(feed_title(FEED).as_deref(), Some("Marques Brownlee"));
        assert_eq!(feed_title("<feed><title>Tom &amp; Jerry</title><entry><title>One</title></entry></feed>").as_deref(), Some("Tom & Jerry"));
        assert_eq!(feed_title("<feed><entry><title>One</title></entry></feed>"), None);
        let page: Page<PlaylistItem> = serde_json::from_str(
            r#"{"items":[
                {"snippet":{"title":"A talk","videoOwnerChannelTitle":"Strange Loop","thumbnails":{"high":{"url":"https://i.ytimg.com/vi/abc/hqdefault.jpg"}}},"contentDetails":{"videoId":"abc","videoPublishedAt":"2026-10-17T02:09:23Z"}},
                {"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#,
        )
        .unwrap();
        let queued: Vec<Queued> = page.items.into_iter().filter_map(Queued::listed).collect();
        assert_eq!(queued.len(), 1);
        assert_eq!((queued[0].video.id.as_str(), queued[0].video.channel.as_str(), queued[0].video.published_ms), ("abc", "Strange Loop", 1792202963000));
        assert_eq!(queued[0].picture.as_deref(), Some("https://i.ytimg.com/vi/abc/hqdefault.jpg"));
    }

    const LISTING: &str = "https://www.googleapis.com/youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=50";
    const START_MS: i64 = 1_800_000_000_000;

    /// A TV signed in to an account whose subscriptions are not followed.
    fn signed_in() -> sdk::testing::Host {
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret").set("subscriptions", "false");
        tv.keep(TOKEN_KEY, r#"{"access":"a","refresh":"r","expires_ms":9000000000000}"#);
        tv
    }

    /// The same, with a row per playlist turned on.
    fn rows_on() -> sdk::testing::Host {
        let tv = signed_in();
        tv.set("playlist_rows", "true");
        tv
    }

    /// The account's list of playlists: each an id, a name and its count of videos.
    fn listing(lists: &[(&str, u32)]) -> String {
        let items: Vec<String> = lists.iter().map(|(id, n)| format!(r#"{{"id":"{id}","snippet":{{"title":"Name {id}","thumbnails":{{}}}},"contentDetails":{{"itemCount":{n}}}}}"#)).collect();
        format!(r#"{{"items":[{}]}}"#, items.join(","))
    }

    fn items_url(list: &str) -> String {
        format!("{API}/playlistItems?part=snippet,contentDetails&maxResults=50&playlistId={list}")
    }

    /// A page of a playlist's entries, videos `{list}-0` onwards.
    fn entries(list: &str, n: usize) -> String {
        let items: Vec<String> = (0..n)
            .map(|i| format!(r#"{{"snippet":{{"title":"Video {i} of {list}","videoOwnerChannelTitle":"Maker","thumbnails":{{"high":{{"url":"https://i.ytimg.com/vi/{list}-{i}/hqdefault.jpg"}}}}}},"contentDetails":{{"videoId":"{list}-{i}","videoPublishedAt":"2026-10-17T02:09:23Z"}}}}"#))
            .collect();
        format!(r#"{{"items":[{}]}}"#, items.join(","))
    }

    fn refresh_at(n: i64) -> Vec<Item> {
        <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * 15 * MINUTE_MS, ..Default::default() }).unwrap()
    }

    fn rows(items: &[Item]) -> Vec<(String, String)> {
        items.iter().filter(|i| i.kind == sdk::ItemKind::Row).map(|i| (i.id.clone(), i.title.clone())).collect()
    }

    fn tiles_of(items: &[Item], row: &str) -> Vec<String> {
        let mut tiles: Vec<&Item> = items.iter().filter(|i| i.kind != sdk::ItemKind::Row && i.row.as_deref() == Some(row)).collect();
        tiles.sort_by_key(|i| std::cmp::Reverse(i.weight));
        tiles.iter().map(|i| i.id.clone()).collect()
    }

    fn reads(tv: &sdk::testing::Host) -> usize {
        tv.requests().iter().filter(|r| r.url.contains("/playlistItems?")).count()
    }

    #[test]
    fn the_first_playlists_get_rows_read_in_turn() {
        let tv = rows_on();
        let names: Vec<String> = (1..=9).map(|n| format!("PL{n}")).collect();
        let lists: Vec<(&str, u32)> = names.iter().map(|id| (id.as_str(), 3)).collect();
        let mut changed = lists.clone();
        changed[4].1 = 4;
        // Four refreshes see the same playlists; then the fifth's count of videos changes.
        for _ in 0..4 {
            tv.answer(LISTING, &listing(&lists));
        }
        tv.answer(LISTING, &listing(&changed));
        // The first playlist loses a video between its first read and its second.
        tv.answer(&items_url("PL1"), &entries("PL1", 3)).answer(&items_url("PL1"), &entries("PL1", 2));
        for id in &names[1..] {
            tv.answer(&items_url(id), &entries(id, 3));
        }

        let items = refresh_at(0);
        assert_eq!(reads(&tv), PLAYLIST_READS);
        assert_eq!(rows(&items), [("list:PL1".to_string(), "Name PL1 on YouTube".to_string()), ("list:PL2".into(), "Name PL2 on YouTube".into())]);
        assert_eq!(tiles_of(&items, "list:PL1"), ["list:PL1:PL1-0", "list:PL1:PL1-1", "list:PL1:PL1-2"]);
        let first = items.iter().find(|i| i.id == "list:PL1:PL1-0").unwrap();
        assert_eq!(first.title, "Video 0 of PL1");
        assert_eq!(first.action.view.as_deref(), Some("https://www.youtube.com/watch?v=PL1-0&list=PL1"));
        assert_eq!(first.thumbnail.as_deref(), Some("https://i.ytimg.com/vi/PL1-0/hqdefault.jpg"));
        // Playlists not yet read stay as tiles meanwhile.
        assert_eq!(tiles_of(&items, "playlists"), names[2..].iter().map(|id| format!("playlist:{id}")).collect::<Vec<_>>());

        // Each refresh reads two more, and the rows read before keep their videos.
        for n in 1..3 {
            let before = reads(&tv);
            let items = refresh_at(n);
            assert_eq!(reads(&tv) - before, PLAYLIST_READS);
            assert_eq!(tiles_of(&items, "list:PL1").len(), 3);
        }
        let items = refresh_at(3);
        let ids: Vec<String> = rows(&items).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, names[..PLAYLIST_ROWS].iter().map(|id| row_id(id)).collect::<Vec<_>>());
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL7", "playlist:PL8", "playlist:PL9"]);
        // The fourth refresh comes round to the first playlist again.
        assert_eq!(tiles_of(&items, "list:PL1"), ["list:PL1:PL1-0", "list:PL1:PL1-1"]);
        assert_eq!(reads(&tv), 4 * PLAYLIST_READS);

        // A playlist whose count changed is read before its turn.
        let before = tv.requests().len();
        refresh_at(4);
        let read: Vec<String> = tv.requests()[before..].iter().filter(|r| r.url.contains("/playlistItems?")).map(|r| r.url.clone()).collect();
        assert_eq!(read, [items_url("PL5"), items_url("PL3")]);
    }

    const LIKED: &str = "https://www.googleapis.com/youtube/v3/videos?part=snippet,contentDetails&myRating=like&maxResults=50";

    /// What a refresh kept of one playlist's row.
    fn kept_row(list: &str) -> String {
        format!(r#"{{"{list}":{{"read_ms":1,"count":3,"title":"Name {list}","place":0,"videos":[{{"video":{{"id":"{list}-0","title":"Old","channel":"Maker","published_ms":1}}}}]}}}}"#)
    }

    #[test]
    fn turned_off_the_playlists_are_tiles_in_one_row_and_read_no_further() {
        assert_eq!(<YouTube as sdk::Plugin>::manifest().settings.iter().find(|s| s.key == "playlist_rows").and_then(|s| s.default.clone()).as_deref(), Some("false"));
        for set in [None, Some("false")] {
            let tv = signed_in();
            if let Some(value) = set {
                tv.set("playlist_rows", value);
            }
            tv.keep(OWN_ROWS_KEY, kept_row("PL1"));
            tv.set("liked", "true");
            tv.answer(LISTING, &listing(&[("PL1", 3), ("PL2", 0), ("PL3", 5)]));
            tv.answer(LIKED, r#"{"items":[{"id":"lk1","snippet":{"title":"Liked one","channelTitle":"Someone","publishedAt":"2026-10-10T10:00:00Z","thumbnails":{}},"contentDetails":{"duration":"PT4M"}}]}"#);
            let items = refresh_at(0);
            // The same fetches as without the feature, and the playlists' tiles ahead of the liked ones.
            assert_eq!(tv.requests().iter().map(|r| r.url.as_str()).collect::<Vec<_>>(), [LISTING, LIKED]);
            assert!(rows(&items).is_empty());
            assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["playlist:PL1", "playlist:PL2", "playlist:PL3", "liked:lk1"]);
            // What was kept for the rows is gone.
            assert_eq!(tv.kept(OWN_ROWS_KEY), None);
        }
    }

    #[test]
    fn a_list_of_playlists_not_read_leaves_the_rows_as_they_were() {
        let tv = rows_on();
        tv.answer(LISTING, &listing(&[("PL1", 2), ("PL2", 2), ("PL3", 2)])).fail("GET", LISTING, "no answer");
        for id in ["PL1", "PL2", "PL3"] {
            tv.answer(&items_url(id), &entries(id, 2));
        }
        let first = refresh_at(0);
        let kept = tv.kept(OWN_ROWS_KEY);
        assert!(kept.is_some());
        let again = refresh_at(1);
        assert_eq!(rows(&again), rows(&first));
        assert_eq!(rows(&again)[0], ("list:PL1".to_string(), "Name PL1 on YouTube".to_string()));
        assert_eq!(tiles_of(&again, "list:PL2"), tiles_of(&first, "list:PL2"));
        assert_eq!(reads(&tv), PLAYLIST_READS);
        assert_eq!(tv.kept(OWN_ROWS_KEY), kept);
        assert!(tv.logs().iter().any(|line| line.contains("shown as last read")), "{:?}", tv.logs());
    }

    #[test]
    fn playlists_that_change_at_every_refresh_leave_the_others_their_turn() {
        let tv = rows_on();
        let names: Vec<String> = (1..=PLAYLIST_ROWS).map(|n| format!("PL{n}")).collect();
        // Three refreshes read all six; from then on the first two change every time.
        for n in 0..8 {
            let lists: Vec<(&str, u32)> = names.iter().enumerate().map(|(i, id)| (id.as_str(), if i < 2 { 3 + n.max(2) } else { 3 })).collect();
            tv.answer(LISTING, &listing(&lists));
        }
        for id in &names {
            tv.answer(&items_url(id), &entries(id, 3));
        }
        for n in 0..3 {
            refresh_at(n);
        }
        let before = tv.requests().len();
        for n in 3..8 {
            refresh_at(n);
        }
        let read: std::collections::BTreeSet<String> = tv.requests()[before..].iter().filter(|r| r.url.contains("/playlistItems?")).map(|r| r.url.clone()).collect();
        assert_eq!(read, names.iter().map(|id| items_url(id)).collect());
    }

    #[test]
    fn the_playlists_rows_are_asked_about_after_the_streams_yet_to_start() {
        let tv = rows_on();
        tv.set("channels", "UCBJycsmduvYEL83R_U4JriQ").set("days", "0");
        tv.keep(DETAILS_KEY, r#"{"soon1":{"upcoming":true}}"#);
        tv.answer(
            "https://www.youtube.com/feeds/videos.xml?channel_id=UCBJycsmduvYEL83R_U4JriQ",
            r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom"><author><name>Maker</name></author>
            <entry><yt:videoId>soon1</yt:videoId><title>Soon</title><published>2026-10-18T02:09:23+00:00</published></entry>
            <entry><yt:videoId>new1</yt:videoId><title>New</title><published>2026-10-17T02:09:23+00:00</published></entry></feed>"#,
        );
        tv.answer(LISTING, &listing(&[("PL1", 2)]));
        let entry = |id: &str| format!(r#"{{"snippet":{{"title":"Video {id}","thumbnails":{{}}}},"contentDetails":{{"videoId":"{id}","videoPublishedAt":"2026-10-17T02:09:23Z"}}}}"#);
        tv.answer(&items_url("PL1"), &format!(r#"{{"items":[{},{}]}}"#, entry("PL1-0"), entry("new1")));
        refresh_at(0);
        let asked: Vec<String> = tv.requests().iter().filter_map(|r| r.url.split_once("/videos?")?.1.split_once("&id=").map(|(_, ids)| ids.to_string())).collect();
        // The new video, then the stream yet to start, then the playlist's own, each once.
        assert_eq!(asked, ["new1,soon1,PL1-0"]);
    }

    #[test]
    fn a_sign_out_or_a_new_sign_in_forgets_the_rows() {
        {
            let tv = rows_on();
            tv.answer(LISTING, &listing(&[("PL1", 2)])).answer(&items_url("PL1"), &entries("PL1", 2));
            refresh_at(0);
            assert!(tv.kept(OWN_ROWS_KEY).is_some());
            tv.set("client_id", "");
            assert!(<YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).is_err());
            assert_eq!(tv.kept(OWN_ROWS_KEY), None);
        }
        // A code entered on the phone signs in an account that may not be the one before.
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret").set("subscriptions", "false").set("playlist_rows", "true");
        tv.keep(DEVICE_KEY, r#"{"device_code":"dc","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
        tv.keep(OWN_ROWS_KEY, kept_row("PL1"));
        tv.answer_with("POST", TOKEN_URL, sdk::HttpResponse { status: 200, body: r#"{"access_token":"b","expires_in":3600,"refresh_token":"r2"}"#.into(), ..Default::default() });
        // With the list of playlists unread, rows kept from before would be shown.
        tv.fail("GET", LISTING, "no answer");
        let _ = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() });
        assert!(tv.requests().iter().any(|r| r.url == LISTING));
        assert_eq!(tv.kept(OWN_ROWS_KEY), None);
    }

    #[test]
    fn a_playlist_with_nothing_to_show_gives_its_place_up() {
        let tv = rows_on();
        let names: Vec<String> = (1..=PLAYLIST_ROWS + 1).map(|n| format!("PL{n}")).collect();
        let lists: Vec<(&str, u32)> = names.iter().map(|id| (id.as_str(), 2)).collect();
        tv.answer(LISTING, &listing(&lists));
        tv.answer(&items_url("PL1"), r#"{"items":[{"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#);
        for id in &names[1..] {
            tv.answer(&items_url(id), &entries(id, 2));
        }
        for n in 0..3 {
            refresh_at(n);
        }
        let items = refresh_at(3);
        assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), names[1..].iter().map(|id| row_id(id)).collect::<Vec<_>>());
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"]);
        assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 1);
    }

    #[test]
    fn the_playlist_named_as_a_row_is_shown_once() {
        let tv = rows_on();
        tv.set("queue", "https://www.youtube.com/playlist?list=PL2");
        tv.answer(LISTING, &listing(&[("PL1", 2), ("PL2", 2), ("PL3", 2)]));
        for id in ["PL1", "PL2", "PL3"] {
            tv.answer(&items_url(id), &entries(id, 2));
        }
        tv.answer(&format!("{API}/playlists?part=snippet&fields={}&id=PL2", url_encode("items(snippet/title)")), r#"{"items":[{"snippet":{"title":"Name PL2"}}]}"#);
        let items = refresh_at(0);
        // The setting's row and the two others, with no tiles left over.
        assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["queue", "list:PL1", "list:PL3"]);
        assert_eq!(tiles_of(&items, "queue"), ["queue:PL2-0", "queue:PL2-1"]);
        assert!(tiles_of(&items, "playlists").is_empty());
        assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL2")).count(), 1);

        // Turned off, the playlist is a tile as well as the setting's row.
        tv.set("playlist_rows", "false");
        let items = refresh_at(1);
        assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["queue"]);
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1", "playlist:PL2", "playlist:PL3"]);
    }

    #[test]
    fn an_empty_playlist_has_no_row() {
        let tv = rows_on();
        // The first is empty by its count, the second holds only videos no longer there.
        tv.answer(LISTING, &listing(&[("PL1", 0), ("PL2", 1), ("PL3", 2)]));
        tv.answer(&items_url("PL2"), r#"{"items":[{"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#);
        tv.answer(&items_url("PL3"), &entries("PL3", 2));
        let items = refresh_at(0);
        assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 0);
        assert_eq!(rows(&items).into_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["list:PL3"]);
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1", "playlist:PL2"]);
    }

    #[test]
    fn the_playlists_rows_fit_the_store() {
        // Titles and names as long as YouTube allows, in scripts that take three and four bytes a letter.
        let long = |n: usize| "日本語のタイトル🎵𝄞한국어".chars().cycle().take(n).collect::<String>();
        let video = |n: usize| Queued {
            video: Video { id: format!("v{n:010}"), title: long(100), channel: long(100), published_ms: 1, short: false },
            picture: Some(format!("https://i.ytimg.com/vi/v{n:010}/maxresdefault.jpg")),
        };
        let list = |place: usize| KeptList { read_ms: 1, count: Some(50), title: long(150), place, videos: (0..50).map(video).collect(), ..Default::default() };
        let mut kept: BTreeMap<String, KeptList> = (0..PLAYLIST_ROWS).map(|n| (format!("PL{n:032}"), list(n))).collect();
        assert!(serde_json::to_vec(&kept).unwrap().len() > CACHE_BYTES);
        let json = fitted_lists(&mut kept).unwrap();
        assert!(json.len() <= CACHE_BYTES);
        let back: BTreeMap<String, KeptList> = serde_json::from_slice(&json).unwrap();
        assert_eq!(back.len(), PLAYLIST_ROWS);
        assert!(back.values().all(|k| !k.videos.is_empty() && k.title == long(150)));
        assert!(row_id(&format!("PL{:032}", 0)).len() <= ROW_ID_BYTES);
    }

    /// A page of a playlist whose entries are all private.
    const PRIVATE: &str = r#"{"items":[{"snippet":{"title":"Private video","thumbnails":{}},"contentDetails":{"videoId":"gone"}}]}"#;

    fn row_ids(items: &[Item]) -> Vec<String> {
        rows(items).into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn a_read_that_fails_leaves_a_playlist_found_empty_to_be_read_again() {
        let tv = rows_on();
        // The first playlist holds only a private video, then gains one that can be played.
        tv.answer(LISTING, &listing(&[("PL1", 1), ("PL2", 2)])).answer(LISTING, &listing(&[("PL1", 2), ("PL2", 2)]));
        tv.answer(&items_url("PL1"), PRIVATE).fail("GET", &items_url("PL1"), "no answer").answer(&items_url("PL1"), &entries("PL1", 1));
        tv.answer(&items_url("PL2"), &entries("PL2", 2));
        assert_eq!(row_ids(&refresh_at(0)), ["list:PL2"]);
        // Its count changed, and the read that would show it fails.
        let items = refresh_at(1);
        assert_eq!(row_ids(&items), ["list:PL2"]);
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"]);
        // The next refresh reads it again and finds the video.
        let items = refresh_at(2);
        assert_eq!(row_ids(&items), ["list:PL1", "list:PL2"]);
        assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 3);
    }

    #[test]
    fn a_playlist_found_empty_takes_a_place_only_once_it_has_videos() {
        let tv = rows_on();
        let names: Vec<String> = (1..=PLAYLIST_ROWS + 1).map(|n| format!("PL{n}")).collect();
        let lists = |first: u32| -> String { listing(&names.iter().enumerate().map(|(i, id)| (id.as_str(), if i == 0 { first } else { 2 })).collect::<Vec<_>>()) };
        for _ in 0..4 {
            tv.answer(LISTING, &lists(1));
        }
        tv.answer(LISTING, &lists(2)).answer(LISTING, &lists(3));
        // The first holds only private videos until the last refresh.
        tv.answer(&items_url("PL1"), PRIVATE).answer(&items_url("PL1"), PRIVATE).answer(&items_url("PL1"), &entries("PL1", 1));
        for id in &names[1..] {
            tv.answer(&items_url(id), &entries(id, 2));
        }
        for n in 0..3 {
            refresh_at(n);
        }
        let others: Vec<String> = names[1..].iter().map(|id| row_id(id)).collect();
        assert_eq!(row_ids(&refresh_at(3)), others);
        // Its count changes and it still has nothing to show: the six rows stay.
        let items = refresh_at(4);
        assert_eq!(row_ids(&items), others);
        assert_eq!(tiles_of(&items, "list:PL7").len(), 2);
        assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL1")).count(), 2);
        // Once a read finds a video it has its row, and the seventh is a tile again.
        let items = refresh_at(5);
        assert_eq!(row_ids(&items), names[..PLAYLIST_ROWS].iter().map(|id| row_id(id)).collect::<Vec<_>>());
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL7"]);
        assert_eq!(tv.requests().iter().filter(|r| r.url == items_url("PL7")).count(), 1);
    }

    #[test]
    fn a_clock_put_back_still_reads_every_playlist_in_turn() {
        let tv = rows_on();
        let names: Vec<String> = (1..=PLAYLIST_ROWS).map(|n| format!("PL{n}")).collect();
        tv.answer(LISTING, &listing(&names.iter().map(|id| (id.as_str(), 2)).collect::<Vec<_>>()));
        for id in &names {
            tv.answer(&items_url(id), &entries(id, 2));
        }
        for n in 1_000..1_003 {
            refresh_at(n);
        }
        let before = tv.requests().len();
        for n in 0..3 {
            refresh_at(n);
        }
        let read: std::collections::BTreeSet<String> = tv.requests()[before..].iter().filter(|r| r.url.contains("/playlistItems?")).map(|r| r.url.clone()).collect();
        assert_eq!(read, names.iter().map(|id| items_url(id)).collect());
    }

    #[test]
    fn a_clock_put_back_still_reads_every_feed_in_turn() {
        let subs: Vec<Followed> = (1..=4).map(|i| Followed::subscribed(Subscribed { channel_id: format!("UC{i}"), title: format!("Channel {i}") })).collect();
        let mut cache = SubsCache::default();
        for f in &subs {
            cache.channels.insert(f.key.clone(), CachedChannel { title: f.title.clone(), fetched_ms: 10_000, attempted_ms: 10_000, ..Default::default() });
        }
        for now in [1_000, 2_000] {
            let mut budget = Budget::new(ART_RESERVE + 2);
            cache.refresh(&subs, now, false, &|_| false, ART_RESERVE, &mut budget);
        }
        assert_eq!(cache.channels.values().map(|c| c.attempted_ms).collect::<Vec<_>>(), [1_000, 1_000, 2_000, 2_000]);
    }

    #[test]
    fn a_playlist_of_streams_yet_to_start_stays_a_tile() {
        let tv = rows_on();
        tv.set("queue", "https://www.youtube.com/playlist?list=PL2");
        tv.keep(DETAILS_KEY, r#"{"soon1":{"upcoming":true},"soon2":{"upcoming":true}}"#);
        tv.answer(LISTING, &listing(&[("PL1", 1), ("PL2", 1)]));
        let only = |id: &str| format!(r#"{{"items":[{{"snippet":{{"title":"Soon","thumbnails":{{}}}},"contentDetails":{{"videoId":"{id}","videoPublishedAt":"2026-10-17T02:09:23Z"}}}}]}}"#);
        tv.answer(&items_url("PL1"), &only("soon1")).answer(&items_url("PL2"), &only("soon2"));
        let items = refresh_at(0);
        assert!(rows(&items).is_empty());
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1", "playlist:PL2"]);
    }

    #[test]
    fn a_refresh_keeps_within_its_fetches_with_the_rows_on_or_off() {
        for on in [false, true] {
            let tv = signed_in();
            tv.set("playlist_rows", if on { "true" } else { "false" }).set("liked", "true").set("days", "0");
            let channels: Vec<String> = (0..60).map(|n| format!("UC{n:022}")).collect();
            tv.set("channels", &channels.join("\n"));
            for id in &channels {
                tv.answer(&Source::Channel(id.clone()).feed_url(), FEED);
            }
            let names: Vec<String> = (1..=9).map(|n| format!("PL{n}")).collect();
            tv.answer(LISTING, &listing(&names.iter().map(|id| (id.as_str(), 3)).collect::<Vec<_>>()));
            for id in &names {
                tv.answer(&items_url(id), &entries(id, 3));
            }
            for n in 0..3 {
                let before = tv.requests().len();
                refresh_at(n);
                let made = &tv.requests()[before..];
                assert!(made.len() <= FETCH_BUDGET, "{} fetches", made.len());
                assert_eq!(made.iter().filter(|r| r.url.contains("/playlistItems?")).count(), if on { PLAYLIST_READS } else { 0 });
            }
        }
    }

    fn google(status: u16, body: &str) -> sdk::HttpResponse {
        sdk::HttpResponse { status, body: body.into(), ..Default::default() }
    }

    const NEW_CODE: &str = r#"{"device_code":"dc","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_in":1800,"interval":5}"#;

    #[test]
    fn a_passing_error_while_the_code_is_typed_keeps_the_code() {
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret").set("subscriptions", "false");
        tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
        tv.answer_with("POST", TOKEN_URL, google(428, r#"{"error":"authorization_pending","error_description":"Precondition Required"}"#))
            .answer_with("POST", TOKEN_URL, google(503, "Service Unavailable"))
            .answer_with("POST", TOKEN_URL, google(200, r#"{"access_token":"ya29.a","expires_in":3599,"refresh_token":"1//0g"}"#));
        tv.answer(LISTING, &listing(&[("PL1", 2)]));
        let refresh = |n: i64| <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * MINUTE_MS, ..Default::default() });
        let code = "Sign in: on your phone open www.google.com/device and enter ABCD-EFGH, then press Refresh now here.";
        // A code, then Google waiting for it, then a server error: the same code each time.
        for n in 0..3 {
            assert_eq!(refresh(n).err().as_deref(), Some(code));
        }
        assert_eq!(tv.requests().iter().filter(|r| r.url == DEVICE_CODE_URL).count(), 1);
        // The code entered, the refresh goes on signed in.
        let items = refresh(3).unwrap();
        assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"]);
        assert_eq!(tv.requests().iter().filter(|r| r.url == DEVICE_CODE_URL).count(), 1);
        assert_eq!(tv.kept(DEVICE_KEY), None);
        assert!(tv.kept(TOKEN_KEY).is_some());
    }

    #[test]
    fn a_code_google_no_longer_takes_is_replaced() {
        for (status, error) in [(400, "expired_token"), (400, "invalid_grant"), (403, "access_denied")] {
            let tv = sdk::testing::Host::of::<YouTube>();
            tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret");
            tv.keep(DEVICE_KEY, r#"{"device_code":"old","user_code":"OLD-CODE","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
            tv.answer_with("POST", TOKEN_URL, google(status, &format!(r#"{{"error":"{error}"}}"#)));
            tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
            let said = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap_err();
            assert!(!said.contains("OLD-CODE"), "{error}: {said}");
            assert!(tv.kept(DEVICE_KEY).is_none_or(|kept| !String::from_utf8_lossy(&kept).contains("OLD-CODE")), "{error}");
        }
    }

    #[test]
    fn many_handles_to_look_up_keep_the_refresh_within_its_fetches() {
        let tv = sdk::testing::Host::of::<YouTube>();
        let handles: Vec<String> = (0..50).map(|n| format!("@maker{n}")).collect();
        let channels: Vec<String> = (0..30).map(|n| format!("UC{n:022}")).collect();
        tv.set("channels", &handles.iter().chain(&channels).cloned().collect::<Vec<_>>().join("\n")).set("days", "0");
        for (n, handle) in handles.iter().enumerate() {
            let id = format!("UCh{n:021}");
            tv.answer(&page_url(handle), &format!(r#"<link rel="canonical" href="https://www.youtube.com/channel/{id}">"#));
            tv.answer(&Source::Channel(id).feed_url(), FEED);
        }
        for id in &channels {
            tv.answer(&Source::Channel(id.clone()).feed_url(), FEED);
        }
        for n in 0..3 {
            let before = tv.requests().len();
            let _ = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * 15 * MINUTE_MS, ..Default::default() });
            let made = tv.requests().len() - before;
            assert!(made <= FETCH_BUDGET, "refresh {n}: {made} fetches");
        }
        let learned: BTreeMap<String, String> = serde_json::from_slice(&tv.kept(HANDLES_KEY).unwrap()).unwrap();
        assert_eq!(learned.len(), handles.len());
    }

    #[test]
    fn handles_to_look_up_leave_the_account_its_lists() {
        let tv = signed_in();
        let handles: Vec<String> = (0..80).map(|n| format!("@maker{n}")).collect();
        tv.set("channels", &handles.join("\n")).set("days", "0");
        for (n, handle) in handles.iter().enumerate() {
            let id = format!("UCh{n:021}");
            tv.answer(&page_url(handle), &format!(r#"<link rel="canonical" href="https://www.youtube.com/channel/{id}">"#));
            tv.answer(&Source::Channel(id).feed_url(), FEED);
        }
        tv.answer(LISTING, &listing(&[("PL1", 2)]));
        for n in 0..4 {
            let before = tv.requests().len();
            let items = refresh_at(n);
            let made = &tv.requests()[before..];
            assert!(made.len() <= FETCH_BUDGET, "refresh {n}: {} fetches", made.len());
            assert_eq!(tiles_of(&items, "playlists"), ["playlist:PL1"], "refresh {n}");
            assert!(tiles_of(&items, "new").len() > 0, "refresh {n}");
        }
        let learned: BTreeMap<String, String> = serde_json::from_slice(&tv.kept(HANDLES_KEY).unwrap()).unwrap();
        assert_eq!(learned.len(), handles.len());
        // What was not read is said once, not once a feed.
        assert!(tv.logs().iter().filter(|line| line.contains(host::BUDGET_SPENT)).count() <= 2 * 4, "{:?}", tv.logs());
    }

    #[test]
    fn an_account_its_organisation_keeps_out_waits_for_another() {
        for error in ["admin_policy_enforced", "org_internal"] {
            let tv = sdk::testing::Host::of::<YouTube>();
            tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret");
            tv.keep(DEVICE_KEY, r#"{"device_code":"old","user_code":"OLD-CODE","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
            tv.answer_with("POST", TOKEN_URL, google(403, &format!(r#"{{"error":"{error}"}}"#)));
            tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
            let refresh = |n: i64| <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS + n * MINUTE_MS, ..Default::default() }).unwrap_err();
            let refused = if error == "org_internal" {
                "This Google Cloud project lets only accounts of its own organisation sign in. Set its audience to External or use such an account, then press Get a new code."
            } else {
                "This Google account's organisation does not allow this sign-in. Press Get a new code and sign in with another Google account."
            };
            // Refused, and said so on every refresh after without asking Google again.
            for n in 0..3 {
                assert_eq!(refresh(n), refused, "{error}");
            }
            assert_eq!(tv.requests().len(), 1, "{error}");
            // The page's "Get a new code" deletes the code's key, and a code comes for another account.
            host::kv_delete(DEVICE_KEY);
            assert!(refresh(3).contains("ABCD-EFGH"), "{error}");
            assert_eq!(tv.requests().iter().filter(|r| r.url == DEVICE_CODE_URL).count(), 1, "{error}");
        }
    }

    #[test]
    fn another_client_id_after_a_refusal_asks_for_a_code() {
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("client_id", "id.apps.googleusercontent.com").set("client_secret", "secret");
        tv.keep(DEVICE_KEY, r#"{"device_code":"old","user_code":"OLD-CODE","verification_url":"https://www.google.com/device","expires_ms":9000000000000}"#);
        tv.answer_with("POST", TOKEN_URL, google(403, r#"{"error":"org_internal"}"#));
        tv.answer_with("POST", DEVICE_CODE_URL, google(200, NEW_CODE));
        assert!(<YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap_err().contains("organisation"));
        tv.set("client_id", "other.apps.googleusercontent.com");
        assert!(<YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap_err().contains("ABCD-EFGH"));
    }

    #[test]
    fn the_numbers_are_bounded_where_they_are_typed() {
        let manifest = <YouTube as sdk::Plugin>::manifest();
        let bounds = |key: &str| manifest.settings.iter().find(|s| s.key == key).map(|s| (s.min, s.max, s.default.clone()));
        assert_eq!(bounds("per_source"), Some((Some(1.0), Some(15.0), Some("4".into()))));
        assert_eq!(bounds("days"), Some((Some(0.0), Some(3_650.0), Some("30".into()))));
        // A Lounge that does not know the bounds hands the number over as typed.
        let tv = sdk::testing::Host::of::<YouTube>();
        tv.set("channels", "UCBJycsmduvYEL83R_U4JriQ").set("per_source", "99").set("days", "-5");
        tv.answer("https://www.youtube.com/feeds/videos.xml?channel_id=UCBJycsmduvYEL83R_U4JriQ", FEED);
        let items = <YouTube as sdk::Plugin>::refresh(&RefreshContext { now_ms: START_MS, ..Default::default() }).unwrap();
        // Days below 0 read as 0, every age, and the two long videos are shown.
        assert_eq!(tiles_of(&items, "new"), ["video:scwlR0QHGOk", "video:abc123DEF45"]);
    }

    #[test]
    fn a_feed_noted_while_the_clock_was_ahead_sheds_its_videos_first() {
        let video = |n: usize| Video { id: format!("vid{n:08}"), title: "A video with a title of ordinary length, as most have".into(), channel: format!("Channel number {n}"), published_ms: 1_794_000_000_000, short: false };
        let mut cache = SubsCache::default();
        for n in 0..1_200usize {
            cache.channels.insert(format!("UC{n:022}"), CachedChannel { title: format!("channel UC{n:022}"), fetched_ms: 1_000 + n as i64, attempted_ms: 1_000 + n as i64, videos: vec![video(n); 3] });
        }
        let ahead = format!("UC{:022}", 1_100);
        cache.channels.get_mut(&ahead).unwrap().fetched_ms = 9_000_000_000_000;
        let kept: SubsCache = serde_json::from_slice(&cache.fitted(1_000_000).unwrap()).unwrap();
        assert!(kept.channels[&ahead].videos.is_empty());
        assert_eq!(kept.channels[&format!("UC{:022}", 1_101)].videos.len(), 1);
    }

    #[test]
    fn the_rows_help_fits_the_tv_whole_in_every_language() {
        let manifest = <YouTube as sdk::Plugin>::manifest();
        let help = manifest.settings.iter().find(|s| s.key == "playlist_rows").and_then(|s| s.help.clone()).unwrap();
        assert!(help.chars().count() <= 160, "{} characters", help.chars().count());
        // The help names the setting to turn on by its own label.
        let label = manifest.settings.iter().find(|s| s.key == "playlists").map(|s| s.label.clone()).unwrap();
        assert!(help.contains(&format!("the {label} setting")), "{help}");
        // A catalog's translation of `english`, which words.py writes on one line.
        let said = |po: &str, english: &str| -> String {
            let at = po.find(&format!("msgid \"{english}\"\n")).unwrap_or_else(|| panic!("{english} is not in the catalog"));
            let line = po[at..].lines().nth(1).unwrap();
            line.strip_prefix("msgstr \"").and_then(|l| l.strip_suffix('"')).unwrap().replace("\\\"", "\"")
        };
        let catalogs = [
            include_str!("../locales/cs.po"),
            include_str!("../locales/de.po"),
            include_str!("../locales/es.po"),
            include_str!("../locales/fil.po"),
            include_str!("../locales/fr.po"),
            include_str!("../locales/hu.po"),
            include_str!("../locales/id.po"),
            include_str!("../locales/it.po"),
            include_str!("../locales/nl.po"),
            include_str!("../locales/pl.po"),
            include_str!("../locales/pt-BR.po"),
            include_str!("../locales/pt-PT.po"),
            include_str!("../locales/ro.po"),
            include_str!("../locales/tr.po"),
        ];
        for po in catalogs {
            let (text, label) = (said(po, &help), said(po, &label));
            assert!(text.chars().count() <= 160, "{text}: {} characters", text.chars().count());
            assert!(text.contains(&label), "{text} does not name {label}");
        }
    }
}
