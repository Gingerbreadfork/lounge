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

mod sign_in;
mod lists;
mod details;
mod queue;
mod playlist_rows;
mod feeds;

use sign_in::*;
use lists::*;
use details::*;
use queue::*;
use playlist_rows::*;
use feeds::*;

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
const LISTED_KEY: &str = "listed";
const LISTED_READ_KEY: &str = "listed_read";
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
/// Videos kept per subscribed channel between refreshes, where Videos per channel asks for no
/// more.
const STORED_PER_CHANNEL: usize = 5;
const MOST_ITEMS: usize = 200;
/// The key-value store takes 256 KB a key; the cache stays well under it.
const CACHE_BYTES: usize = 200 * 1024;
const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;
/// A feed asked for less than this long ago is not asked for again, which has each read at
/// every other refresh.
const FEED_REST_MS: i64 = 25 * MINUTE_MS;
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
            // The sign-in, and the account's subscriptions and playlists as they were last read.
            // The feeds kept hold channels from the settings too, and follow the next list read.
            sign_in_keys: vec![TOKEN_KEY.into(), SUBS_LIST_KEY.into(), OWN_ROWS_KEY.into()],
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
            return sdk::nothing_yet(&t!("Nothing to show yet. Add a channel link or id, or a Google Client ID, in the plugin's settings."));
        }
        sdk::note(None);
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
        let mut kept = ListedKept::load(format!("{per_source} {shorts} {days}"), ctx.now_ms);
        // A feed's videos take their place in the row, read this time or kept from the last.
        let mut take = |mut parsed: Vec<Video>| {
            parsed.retain(wanted);
            waiting.extend(parsed.iter().filter(|v| upcoming(v)).map(|v| v.id.clone()));
            parsed.retain(|v| !upcoming(v));
            parsed.truncate(per_source);
            videos.extend(parsed);
        };
        for (i, source) in first.iter().enumerate() {
            if let Some(lately) = kept.lately(source, ctx.now_ms) {
                take(lately);
                continue;
            }
            if budget.left() <= reserve || !budget.spend() {
                unread += 1;
                take(kept.of(source, ctx.now_ms).unwrap_or_default());
                continue;
            }
            // The feeds still to come and the account's lists keep their fetches.
            let keep_back = first.len() - i - 1 + reserve;
            match source_videos(source, per_source, shorts, &upcoming, keep_back, &mut budget) {
                Ok(mut parsed) => {
                    parsed.retain(wanted);
                    kept.keep(source, &parsed[..parsed.len().min(2 * per_source).min(FEED_SIZE)], ctx.now_ms);
                    take(parsed);
                }
                // YouTube now and then has no feed for a channel it knows, so what was read
                // within the day stands in, and only a feed gone for longer is told of.
                Err(e) => match kept.of(source, ctx.now_ms) {
                    Some(before) => {
                        sdk::warn!("{}: {e} Showing what was read before.", source.label());
                        take(before);
                    }
                    None => failures.push((source.label(), e)),
                },
            }
        }
        kept.save(first);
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
                // The channels read last time stand in until the list can be read again. With
                // no list kept they were another sign-in's, and none of them is shown.
                Err(e) => {
                    let kept = if host::kv_get(SUBS_LIST_KEY).is_some() { cache.others(&followed) } else { Vec::new() };
                    subscribed = kept.len();
                    followed.extend(kept);
                    failures.push(("subscriptions".into(), e));
                }
            }
        }
        // A channel named twice, or already read above, is read once.
        let mut seen: std::collections::HashSet<String> = first.iter().filter_map(Followed::listed).map(|f| f.key).collect();
        followed.retain(|f| seen.insert(f.key.clone()));
        if (!followed.is_empty() || !cache.channels.is_empty()) && cache.refresh(&followed, ctx.now_ms, Asked { shorts, per_channel: per_source }, &upcoming, reserve, &mut budget) {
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
            && let Some((_, e)) = failures.first()
        {
            return Err(e.clone());
        }
        // An entry far down the list is told of until it has been read, not only when its turn comes.
        let behind: Vec<String> = rest.iter().filter(|source| cache.failed(source)).map(no_feed).collect();
        sdk::note_failures(failures.iter().map(|(_, e)| e.as_str()).chain(behind.iter().map(String::as_str)));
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
    Action { view: Some(format!("https://www.youtube.com/watch?v={video_id}&list={}", sdk::url_encode(playlist))), fallback_launch: Some(APP_PACKAGE.into()), ..Default::default() }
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
    feed_if_any(source)?.ok_or_else(|| no_feed(source))
}

/// A channel is named as the channels setting has it, which may be by its handle.
fn no_feed(source: &Source) -> String {
    match source {
        Source::Channel(id) | Source::Named(id) => {
            let handle = known_handles().into_iter().find(|(_, known)| known == id).map(|(name, _)| name);
            t!("YouTube gave no feed for channel {id}. If the id is right, it comes with a later refresh.", id = handle.as_ref().unwrap_or(id))
        }
        Source::Playlist(id) => t!("YouTube gave no feed for playlist {id}. If the id is right, it comes with a later refresh.", id = id),
    }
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

#[cfg(test)]
mod tests;
