//! Calendar: what is coming up in the person's calendars, as a row of small tiles, each of which
//! opens the event whole. A calendar is read from the private iCal link its service gives for
//! it, which Google, iCloud, Outlook and most others have, so nothing is signed in to. A link
//! is a secret: it is never written to the log or kept, and a message names only its host.
mod ics;
mod recur;
mod time;
mod zones;

use ics::{Calendar, When, Zone};
use lounge_plugin_sdk::{self as sdk, host, mark, t, tc, Action, HttpRequest, Item, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingOption, SettingSpec, Sheet, SheetRow, ZoneClock};
use recur::{Rule, Until};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use time::{civil_from_days, weekday, TvClock, Wall, DAY_MS, DAY_SECS};
use zones::Zones;

pub struct Calendars;

const ROW: &str = "coming";
/// The most calendars read, and the most tiles shown.
const MOST_CALENDARS: usize = 8;
const MOST_TILES: usize = 24;
/// Once this much has been worked out in one refresh, the calendars still to come show as they
/// were read before, or are left out.
const MOST_BYTES: usize = 20 << 20;
/// How many days ahead a calendar is worked out for when it is read, which is more than is
/// shown, so that what was worked out still serves on later days when the file has not changed.
const WORKED_OUT_DAYS: i64 = 45;
/// How this plugin reads a file. Raising it has what was worked out before worked out again,
/// though that still stands in while a calendar cannot be read.
const READING: u32 = 3;
/// The most of one calendar's events that are kept between refreshes, and the most bytes they
/// may take, which is under what the TV lets one key hold.
const MOST_KEPT: usize = 300;
const MOST_KEPT_BYTES: usize = 200 << 10;
/// The most characters kept of a title, a place or a calendar's name.
const MOST_WORDS: usize = 200;
/// The most time zones named in one sentence, and the most characters kept of a zone's name.
const MOST_ZONES: usize = 3;
const MOST_ZONE_CHARS: usize = 40;
/// The most zones one calendar names without describing that the TV is asked for.
const MOST_ZONES_ASKED: usize = 16;
/// Where the row as last shown is kept, for the sheet a tile opens.
const SHOWN_KEY: &str = "shown";
/// Where the keys of the calendars kept are listed, so one whose link has gone can be dropped.
const KEPT_KEYS: &str = "kept";
/// The days ahead that can be chosen, the middle one being what is shown unless another is.
const AHEAD: [i64; 3] = [7, 14, 30];
// Monday first, as the days of a week are counted here.
const WEEKDAYS: [&str; 7] = [mark!("Monday"), mark!("Tuesday"), mark!("Wednesday"), mark!("Thursday"), mark!("Friday"), mark!("Saturday"), mark!("Sunday")];

impl sdk::Plugin for Calendars {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.calendar".into(),
            name: t!("Calendar"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("What is coming up in your calendars, read from the private links that Google, iCloud, Outlook and others give for them."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["$calendars".into()],
            refresh_minutes: 15,
            rows: vec![RowSpec { id: ROW.into(), title: t!("Coming up in your calendar"), style: RowStyle::Compact }],
            settings: vec![
                SettingSpec {
                    key: "calendars".into(),
                    label: t!("Calendar links"),
                    kind: SettingKind::SecretUrl,
                    required: true,
                    help: Some(t!(
                        "The private iCal link of each calendar, with a space between them. Pasting them on the phone is easiest.\nGoogle Calendar calls it the secret address in iCal format, iCloud the link of a public calendar, and Outlook the ICS link of a published calendar."
                    )),
                    ..Default::default()
                },
                SettingSpec {
                    key: "ahead".into(),
                    label: t!("How far ahead"),
                    kind: SettingKind::Choice,
                    // Translators: each option is at most 32 characters.
                    options: vec![SettingOption::new("7", t!("A week")), SettingOption::new("14", t!("Two weeks")), SettingOption::new("30", t!("A month"))],
                    default: Some("14".into()),
                    ..Default::default()
                },
                SettingSpec { key: "all_day".into(), label: t!("All-day events"), kind: SettingKind::Toggle, default: Some("true".into()), ..Default::default() },
            ],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let Some(setting) = host::secret("calendars").filter(|links| !links.trim().is_empty()) else {
            // With the links gone, nothing of their calendars is kept.
            forget_others(&[]);
            host::kv_delete(SHOWN_KEY);
            // Translators: names the setting inside "Add the {label} in the plugin's settings."
            return Err(sdk::not_set(&t!("calendar link")));
        };
        let mut links = links(&setting)?;
        let more = links.len() > MOST_CALENDARS;
        links.truncate(MOST_CALENDARS);
        let tv = TvClock { offset: ctx.utc_offset_minutes, next: host::next_utc_offset() };
        let (ahead, whole_days) = (ahead(), host::setting("all_day").is_none_or(|on| on.trim() != "false"));
        let mut coming: Vec<Happening> = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        let (mut read, mut bytes) = (0, 0);
        let zones = Zones::default();
        for (from, link) in links.iter().enumerate() {
            let host = sdk::host_of(link).unwrap_or_default();
            let from_here = |happening: Happening| Happening { from, ..happening };
            if bytes > MOST_BYTES {
                // What was worked out before still shows for a calendar there is no room to read.
                match kept_for(link, &tv, ctx.now_ms) {
                    Some(kept) => {
                        sdk::warn!("the calendar at {host} is shown as it was read before, since those before it were as much as one refresh reads");
                        read += 1;
                        coming.extend(kept.coming.into_iter().map(from_here));
                    }
                    None => {
                        sdk::warn!("the calendar at {host} was left out, since those before it were as much as one refresh reads");
                        failed.push(t!("The calendar at {host} was left out this time, since the ones before it were as much as the TV reads at once. Put its link first to have it read before the others.", host = host));
                    }
                }
                continue;
            }
            match worked_out(link, &host, &tv, &zones, ctx.now_ms, &mut bytes) {
                Ok(found) => {
                    read += 1;
                    coming.extend(found.into_iter().map(from_here));
                }
                Err(why) => {
                    sdk::warn!("{why}");
                    failed.push(why);
                }
            }
        }
        forget_others(&links);
        if let (0, Some(why)) = (read, failed.first()) {
            return Err(why.clone());
        }
        sdk::note_failures(failed.iter().map(String::as_str));
        let today = tv.wall(ctx.now_ms).day;
        coming.retain(|happening| happening.within(&tv, ctx.now_ms, ahead) && (whole_days || matches!(happening.span, Span::Times { .. })));
        coming.sort_by_key(|happening| happening.order(&tv, today, ctx.now_ms));
        coming.dedup_by(|later, earlier| later.key == earlier.key);
        sdk::info!("{} coming up in {} days, from {read} of {} calendars", coming.len(), ahead, links.len());
        coming.truncate(MOST_TILES);
        // Translators: {most} is always 8.
        let too_many = more.then(|| t!("Only the first {most} calendar links are read. The rest are left out.", most = MOST_CALENDARS));
        let notes: Vec<String> = too_many.into_iter().chain(on_the_tv_s_clock(&coming, &links)).take(3).collect();
        sdk::note(Some(notes.join("\n").as_str()));
        let shown = Shown { tv, clock_24h: host::clock_24h().unwrap_or(true), coming };
        if let Ok(json) = serde_json::to_vec(&shown) {
            host::kv_set(SHOWN_KEY, &json);
        }
        Ok(tiles(&shown, ctx.now_ms, ahead))
    }

    /// The sheet a tile opens: the event whole, with when it ends, where it is and its notes.
    fn sheet(id: &str) -> Result<Sheet, String> {
        let shown = host::kv_get(SHOWN_KEY).and_then(|kept| serde_json::from_slice::<Shown>(&kept).ok());
        let found = shown.as_ref().and_then(|shown| shown.coming.iter().find(|happening| happening.id() == id).map(|happening| (shown, happening)));
        let now_ms = host::now_ms();
        let today = shown.as_ref().map_or(0, |shown| shown.tv.wall(now_ms).day);
        let over = |happening: &Happening| match happening.span {
            Span::Days { last, .. } => last < today,
            Span::Times { start_ms, end_ms } => end_ms.max(start_ms) < now_ms,
        };
        let Some((shown, happening)) = found.filter(|(_, happening)| !over(happening)) else { return Err(t!("That event has passed or left the calendar.")) };
        let clock_24h = host::clock_24h().unwrap_or(shown.clock_24h);
        let mut rows = vec![SheetRow::text("when", t!("When")).subtitle(in_full(happening, &shown.tv, today, clock_24h))];
        for (id, label, words) in [("where", t!("Where"), &happening.place), ("notes", t!("Notes"), &happening.notes), ("calendar", t!("Calendar"), &happening.calendar)] {
            if !words.is_empty() {
                rows.push(SheetRow::text(id, label).subtitle(words.chars().take(200).collect::<String>()));
            }
        }
        Ok(Sheet { title: happening.shown_title().chars().take(80).collect(), subtitle: None, footnote: None, rows })
    }
}

sdk::export_plugin!(Calendars);

/// What the plugin's page says of each calendar with a time in the row whose zone neither its
/// file describes nor the TV knows.
fn on_the_tv_s_clock(coming: &[Happening], links: &[String]) -> Vec<String> {
    let mut said = Vec::new();
    for (from, link) in links.iter().enumerate() {
        let mut zones: Vec<&str> = Vec::new();
        for happening in coming.iter().filter(|happening| happening.from == from && !happening.zone.is_empty()) {
            if !zones.contains(&happening.zone.as_str()) && zones.len() < MOST_ZONES {
                zones.push(&happening.zone);
            }
        }
        if !zones.is_empty() {
            let host = sdk::host_of(link).unwrap_or_default();
            // Translators: {zone} is the name of a time zone as the calendar writes it, such as America/New_York, or a few of them with commas between.
            said.push(t!("The calendar at {host} names a time zone without describing it ({zone}), so those times are shown as if on the TV's own clock. They are right only if the TV is in that time zone.", host = host, zone = zones.join(", ")));
        }
    }
    said
}

/// How many days ahead are shown. A choice the plugin does not know is read as the usual one.
fn ahead() -> i64 {
    let chosen = host::setting("ahead").and_then(|days| days.trim().parse::<i64>().ok());
    chosen.filter(|days| AHEAD.contains(days)).unwrap_or(AHEAD[1])
}

/// The links in the setting, each once, as addresses to fetch, however many there are. A
/// calendar's own kind of address, which opens with webcal, is fetched as the web address it
/// stands for.
fn links(setting: &str) -> Result<Vec<String>, String> {
    let mut links: Vec<String> = Vec::new();
    for part in setting.split(|c| matches!(c, ' ' | '\n' | '\t') || sdk::words::is_comma(c) || sdk::words::is_semicolon(c)).map(str::trim).filter(|part| !part.is_empty()) {
        let (scheme, rest) = part.split_once("://").unwrap_or(("", part));
        let link = match scheme.to_ascii_lowercase().as_str() {
            "https" | "webcal" | "webcals" => format!("https://{rest}"),
            "http" => format!("http://{rest}"),
            _ => return Err(t!("One of the calendar links does not open with https:// or webcal://. Copy each link whole from the calendar's sharing settings.")),
        };
        if !links.contains(&link) {
            links.push(link);
        }
    }
    if links.is_empty() { Err(sdk::not_set(&t!("calendar link"))) } else { Ok(links) }
}

/// What a calendar holds as last worked out, kept so an unchanged file is not read again and so
/// a calendar still shows while its server cannot be reached.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// What the server called that version of the file, to ask whether it has changed.
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    modified: Option<String>,
    at_ms: i64,
    /// The [READING] it was worked out by.
    #[serde(default)]
    reading: u32,
    /// The first day this was not worked out for.
    until_day: i64,
    /// The TV's clock as it was then, which the times were worked out on.
    tv: TvClock,
    coming: Vec<Happening>,
    /// The [sum_of] the file, to tell whether one fetched again says anything new.
    #[serde(default)]
    sum: Option<u64>,
    /// The zones the file names without describing that the TV was asked for, each with the
    /// [zones::sum] of what it said, or nothing where it knew none.
    #[serde(default)]
    zones: Vec<(String, Option<u64>)>,
}

impl Kept {
    /// The last moment a zone's clock had to be right for what is kept.
    fn zones_until(until_day: i64) -> i64 {
        (until_day + 2) * DAY_MS
    }

    /// Whether the TV says of each zone what it said when this was worked out.
    fn zones_stand(&self, zones: &Zones) -> bool {
        let until_ms = Kept::zones_until(self.until_day);
        self.zones.iter().all(|(zone, sum)| zones.clock(zone).map(|clock| zones::sum(&clock, until_ms)) == *sum)
    }
}

/// Why a calendar's file did not come: its server could not be reached, or it would not give it.
enum Trouble {
    Unreachable(String),
    Refused(String),
}

/// What a fetch brought: the file with what the server calls this version, or word that the
/// version asked about still stands.
enum Fetched {
    File { bytes: Vec<u8>, etag: Option<String>, modified: Option<String> },
    Unchanged,
}

/// What one calendar holds for the days ahead, with the files worked out counted in `bytes`.
/// The file is fetched unless its server says the one worked out before still stands, and
/// worked out unless it says what that one said. What was worked out before also serves, for
/// a day after the server last answered, when it cannot be reached.
fn worked_out(link: &str, host: &str, tv: &TvClock, zones: &Zones, now_ms: i64, bytes: &mut usize) -> Result<Vec<Happening>, String> {
    let (key, seen_key) = (format!("kept:{:016x}", hash(link)), format!("seen:{:016x}", hash(link)));
    let today = tv.wall(now_ms).day;
    let kept = kept_for(link, tv, now_ms);
    let seen = |now_ms: i64| host::kv_set(&seen_key, now_ms.to_string().as_bytes());
    let keep = |kept: &Kept| match serde_json::to_vec(kept) {
        Ok(json) if kept.coming.len() <= MOST_KEPT && json.len() <= MOST_KEPT_BYTES => host::kv_set(&key, &json),
        _ => host::kv_delete(&key),
    };
    // Only what was worked out the way it is now, on the clocks the TV still tells for its
    // zones, is asked about or taken for a file's answer.
    let current = kept.as_ref().is_some_and(|kept| kept.reading == READING && kept.zones_stand(zones));
    let asked = kept.as_ref().filter(|kept| current && (kept.etag.is_some() || kept.modified.is_some()));
    match (file_at(link, host, asked), kept) {
        (Ok(Fetched::Unchanged), Some(kept)) => {
            seen(now_ms);
            Ok(kept.coming)
        }
        (Ok(Fetched::Unchanged), None) => Err(sdk::online_error(host, 304)),
        (Ok(Fetched::File { bytes: file, etag, modified }), kept) => {
            let sum = Some(sum_of(&file));
            // Many servers name no version, so the same file comes at every refresh.
            if let Some(mut kept) = kept.filter(|kept| current && kept.sum == sum) {
                seen(now_ms);
                // A new name for the same file is the one to ask by from here on.
                if kept.etag != etag || kept.modified != modified {
                    (kept.etag, kept.modified) = (etag, modified);
                    keep(&kept);
                }
                return Ok(kept.coming);
            }
            *bytes += file.len();
            let calendar = ics::parse(&file).ok_or_else(|| t!("{host} sent something that is not a calendar. Use the calendar's iCal link, which often ends in .ics.", host = host))?;
            let until_day = today + WORKED_OUT_DAYS;
            let (coming, asked) = upcoming(&calendar, tv, zones, now_ms, WORKED_OUT_DAYS);
            let zones = asked.into_iter().map(|(zone, clock)| (zone, clock.map(|clock| zones::sum(&clock, Kept::zones_until(until_day))))).collect();
            seen(now_ms);
            let fresh = Kept { etag, modified, at_ms: now_ms, reading: READING, until_day, tv: *tv, coming, sum, zones };
            keep(&fresh);
            Ok(fresh.coming)
        }
        (Err(Trouble::Unreachable(why)), Some(kept)) => {
            let last_seen = host::kv_get_string(&seen_key).and_then(|at| at.parse::<i64>().ok()).unwrap_or(kept.at_ms).max(kept.at_ms);
            if (0..DAY_MS).contains(&(now_ms - last_seen)) {
                sdk::warn!("{why} Showing the calendar as it was read before.");
                Ok(kept.coming)
            } else {
                Err(why)
            }
        }
        (Err(Trouble::Unreachable(why) | Trouble::Refused(why)), _) => Err(why),
    }
}

/// What is kept of a calendar, where it can still be shown. What was worked out on another
/// clock, at a time still to come or not far enough ahead cannot. What was worked out in an
/// older way can, for a calendar that cannot be read.
fn kept_for(link: &str, tv: &TvClock, now_ms: i64) -> Option<Kept> {
    let kept = host::kv_get(&format!("kept:{:016x}", hash(link))).and_then(|kept| serde_json::from_slice::<Kept>(&kept).ok());
    let today = tv.wall(now_ms).day;
    kept.filter(|kept| kept.tv == *tv && kept.until_day >= today + AHEAD[2] && kept.at_ms <= now_ms)
}

/// A number for a calendar's file that stays the same while the file says the same. A line that
/// only says when the file was made is passed over, since Google writes it anew at every fetch.
fn sum_of(file: &[u8]) -> u64 {
    let mix = |sum: u64, word: u64| (sum ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    let (mut sum, mut rest) = (0xcbf2_9ce4_8422_2325u64, file);
    while !rest.is_empty() {
        let end = sdk::find_first_of(rest, b"\n").map_or(rest.len(), |at| at + 1);
        let (line, after) = rest.split_at(end);
        rest = after;
        if line.starts_with(b"DTSTAMP") {
            continue;
        }
        let (words, tail) = line.as_chunks::<8>();
        sum = words.iter().fold(sum, |sum, word| mix(sum, u64::from_le_bytes(*word)));
        let mut last = [0u8; 8];
        last[..tail.len()].copy_from_slice(tail);
        sum = mix(sum, u64::from_le_bytes(last) ^ ((line.len() as u64) << 56));
    }
    sum
}

/// Drops what is kept of calendars whose links are no longer in the setting.
fn forget_others(links: &[String]) {
    let now: Vec<String> = links.iter().map(|link| format!("kept:{:016x}", hash(link))).collect();
    let before: Vec<String> = host::kv_get(KEPT_KEYS).and_then(|keys| serde_json::from_slice(&keys).ok()).unwrap_or_default();
    if before == now {
        return;
    }
    for gone in before.iter().filter(|key| !now.contains(key)) {
        host::kv_delete(gone);
        host::kv_delete(&gone.replacen("kept:", "seen:", 1));
    }
    if let Ok(json) = serde_json::to_vec(&now) {
        host::kv_set(KEPT_KEYS, &json);
    }
}

/// Fetches one calendar's file, asking only whether it has changed when `kept` says what the
/// server called it last time. What goes wrong is said with the host alone, since the rest of a
/// link is its secret: the TV's own words for a failed fetch name the whole link, so they are
/// neither passed on nor logged.
fn file_at(link: &str, host: &str, kept: Option<&Kept>) -> Result<Fetched, Trouble> {
    let mut request = HttpRequest::get(link).header("Accept", "text/calendar");
    if let Some(etag) = kept.and_then(|kept| kept.etag.as_deref()) {
        request = request.header("If-None-Match", etag);
    }
    if let Some(modified) = kept.and_then(|kept| kept.modified.as_deref()) {
        request = request.header("If-Modified-Since", modified);
    }
    let mut response = host::fetch(&request).map_err(|why| {
        if why == host::TOO_LARGE {
            Trouble::Refused(t!("The calendar at {host} is larger than the 8 MB a plugin may read.", host = host))
        } else if why == host::BUDGET_SPENT {
            Trouble::Refused(why)
        } else if host::is_off_the_list(&why) {
            Trouble::Refused(t!("{host} passes the TV on to another address, which this plugin may not open. Use the link the calendar's own service gives.", host = host))
        } else if host::is_untrusted(&why) {
            Trouble::Unreachable(sdk::untrusted(host))
        } else {
            Trouble::Unreachable(sdk::offline(host))
        }
    })?;
    if response.status == 304 && kept.is_some() {
        return Ok(Fetched::Unchanged);
    }
    if [400, 401, 403, 404, 410].contains(&response.status) {
        return Err(Trouble::Refused(t!("{host} no longer gives a calendar at that link. Copy the link from the calendar's sharing settings again.", host = host)));
    }
    if !response.ok() {
        // A server that is busy or asks to be left alone a while may answer again soon.
        let trouble = if response.status >= 500 || [408, 429].contains(&response.status) { Trouble::Unreachable } else { Trouble::Refused };
        return Err(trouble(sdk::online_error(host, response.status)));
    }
    let said = |name: &str| response.headers.iter().find(|(header, _)| header.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim().to_string()).filter(|value| !value.is_empty() && value.len() <= 200);
    let (etag, modified) = (said("etag"), said("last-modified"));
    response.headers.clear();
    Ok(Fetched::File { bytes: sdk::body_bytes(response), etag, modified })
}

/// One time an event happens.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Happening {
    /// Tells it from every other, and is the same at each refresh.
    key: String,
    title: String,
    span: Span,
    /// Where it is held, what is noted about it, and the calendar it is in, each empty when unsaid.
    #[serde(default)]
    place: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    calendar: String,
    /// The zone its time is written in, where neither the file describes that zone nor the TV
    /// knows it, and the time was read on the TV's clock.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    zone: String,
    /// Which of the links it came from, by its place among them.
    #[serde(skip)]
    from: usize,
}

/// The row as it was last shown, with the clock its times were written on.
#[derive(Serialize, Deserialize)]
struct Shown {
    tv: TvClock,
    clock_24h: bool,
    coming: Vec<Happening>,
}

/// When something happens: on whole days, or from one moment to another.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Span {
    Days { first: i64, last: i64 },
    Times { start_ms: i64, end_ms: i64 },
}

impl Default for Span {
    fn default() -> Span {
        Span::Days { first: 0, last: 0 }
    }
}

impl Happening {
    /// Its tile's id, which also names the sheet the tile opens.
    fn id(&self) -> String {
        format!("event:{:016x}", hash(&self.key))
    }

    fn shown_title(&self) -> String {
        if self.title.is_empty() { t!("No title") } else { self.title.clone() }
    }

    /// Whether it falls between now and `ahead` days on. Something with no length is shown
    /// until its moment has passed.
    fn within(&self, tv: &TvClock, now_ms: i64, ahead: i64) -> bool {
        let today = tv.wall(now_ms).day;
        match self.span {
            Span::Days { first, last } => last >= today && first < today + ahead,
            Span::Times { start_ms, end_ms } => (end_ms > now_ms || start_ms >= now_ms) && start_ms < tv.moment(Wall { day: today + ahead, secs: 0 }),
        }
    }

    /// The day its tile stands for: the day it starts, or today for one under way.
    fn day(&self, tv: &TvClock, today: i64) -> i64 {
        match self.span {
            Span::Days { first, .. } => first.max(today),
            Span::Times { start_ms, .. } => tv.wall(start_ms).day.max(today),
        }
    }

    /// Where it comes in the row: by day, a whole day's events before the timed ones.
    fn order(&self, tv: &TvClock, today: i64, now_ms: i64) -> (i64, u8, i64, String) {
        let (timed, at) = match self.span {
            Span::Days { .. } => (0, 0),
            Span::Times { start_ms, .. } => (1, start_ms.max(now_ms)),
        };
        (self.day(tv, today), timed, at, self.key.clone())
    }
}

/// Turns a time as an event gives it into a moment, on the TV's clock where the event names no
/// other. A zone the file does not describe is read on the clock the TV tells for it, and on
/// the TV's own where it knows none.
struct Clocks<'a> {
    tv: &'a TvClock,
    zones: &'a HashMap<String, Zone>,
    told: &'a Zones,
    /// What the TV said of each zone it was asked for, by the name the file gives the zone.
    asked: RefCell<Asked>,
}

impl Clocks<'_> {
    fn moment(&self, when: &When) -> i64 {
        match when {
            When::Date(_) | When::Floating(_) => self.tv.moment(when.wall()),
            When::Utc(wall) => wall.at_offset(0),
            When::Zoned(wall, zone) => match self.zones.get(zone).and_then(|zone| zone.moment(*wall)) {
                Some(moment) => moment,
                None => self.told(zone).map_or_else(|| self.tv.moment(*wall), |clock| clock.moment(wall.at_offset(0))),
            },
        }
    }

    /// The clock the TV tells for a zone the file does not describe, where it knows one. Only
    /// so many of a file's zones are asked after.
    fn told(&self, zone: &str) -> Option<Rc<ZoneClock>> {
        if let Some((_, clock)) = self.asked.borrow().iter().find(|(asked, _)| asked == zone) {
            return clock.clone();
        }
        if self.asked.borrow().len() >= MOST_ZONES_ASKED || zone.len() > zones::MOST_NAME {
            return None;
        }
        let clock = self.told.clock(zone);
        self.asked.borrow_mut().push((zone.to_string(), clock.clone()));
        clock
    }

    /// Whether `other` names the meeting at `time`. A day named for a meeting with a time stands
    /// for any time on that day as the meeting is written.
    fn same(&self, time: &When, other: &When) -> bool {
        match (time, other) {
            (When::Date(day), other) => *day == self.day_of(other),
            (time, When::Date(day)) => time.wall().day == *day,
            _ => self.moment(time) == self.moment(other),
        }
    }

    /// The day a time stands for beside an event of whole days. One written on UTC is a day's
    /// midnight where the calendar was made, and is read as a rule's last day is.
    fn day_of(&self, when: &When) -> i64 {
        match when {
            When::Utc(wall) => Until::Moment(wall.at_offset(0)).last_day(self.tv),
            other => other.wall().day,
        }
    }
}

/// The zones a calendar's times were read by that its file does not describe, by the name the
/// file gives each, with the clock the TV told for it or nothing where it knew none.
type Asked = Vec<(String, Option<Rc<ZoneClock>>)>;

/// What a calendar holds from now until `ahead` days on, each time a repeating event falls in
/// that span as one of its own, with the zones the TV was asked for.
fn upcoming(calendar: &Calendar, tv: &TvClock, told: &Zones, now_ms: i64, ahead: i64) -> (Vec<Happening>, Asked) {
    let clocks = Clocks { tv, zones: &calendar.zones, told, asked: RefCell::default() };
    let today = tv.wall(now_ms).day;
    let end_day = today + ahead;
    // The meetings of a repeating event that were moved or called off, which stand in its place.
    let mut moved: HashMap<&str, Vec<&When>> = HashMap::new();
    for event in &calendar.events {
        if let Some(original) = &event.recurrence_id {
            moved.entry(event.uid.as_str()).or_default().push(original);
        }
    }
    let mut unknown_zones: Vec<&str> = Vec::new();
    let mut coming = Vec::new();
    for event in &calendar.events {
        let Some(start) = event.start.as_ref().filter(|_| !event.cancelled) else { continue };
        let undescribed = match start {
            When::Zoned(_, zone) if !calendar.zones.contains_key(zone) && clocks.told(zone).is_none() => zone.as_str(),
            _ => "",
        };
        let whole_days = matches!(start, When::Date(_));
        // How long it lasts: in days for an event of whole days, else in milliseconds.
        let length = match (&event.end, event.duration_secs) {
            (Some(When::Date(end)), _) if whole_days => end - start.wall().day,
            (_, Some(secs)) if whole_days => secs / DAY_SECS,
            _ if whole_days => 1,
            (Some(end), _) => clocks.moment(end) - clocks.moment(start),
            (_, Some(secs)) => secs * 1000,
            _ => 0,
        }
        .max(if whole_days { 1 } else { 0 });
        let reach = if whole_days { length } else { length / DAY_MS + 2 };
        let repeats = event.recurrence_id.is_none();
        let rule = event.rule.as_deref().filter(|_| repeats).map(|rule| (rule, Rule::parse(rule)));
        let mut times: Vec<When> = match &rule {
            Some((_, Some(rule))) => rule.days(start.wall().day, today - reach - 1, end_day + 2).into_iter().map(|day| start.on(day)).collect(),
            Some((written, None)) => {
                // An event's title is the person's own, so the log names only the rule.
                sdk::warn!("an event repeats by a rule this plugin does not work out ({}), so only its first time is shown", written.chars().take(120).collect::<String>());
                vec![start.clone()]
            }
            None => vec![start.clone()],
        };
        let until = rule.as_ref().and_then(|(_, rule)| rule.as_ref()).and_then(|rule| rule.until);
        times.retain(|time| match until {
            Some(until) if whole_days => time.wall().day <= until.last_day(tv),
            Some(Until::Day(day)) => time.wall().day <= day,
            Some(Until::Moment(ms)) => clocks.moment(time) <= ms,
            Some(Until::Wall(wall)) => time.wall() <= wall,
            None => true,
        });
        if repeats {
            // A day added to an event of whole days is taken as that day, however it is written.
            let added = event.rdates.iter().map(|extra| if whole_days { When::Date(clocks.day_of(extra)) } else { extra.clone() });
            let added: Vec<When> = added.filter(|extra| !times.iter().any(|time| clocks.same(time, extra))).collect();
            times.extend(added);
            let replaced = moved.get(event.uid.as_str());
            times.retain(|time| !event.exdates.iter().any(|out| clocks.same(time, out)) && !replaced.is_some_and(|moved| moved.iter().any(|original| clocks.same(time, original))));
        }
        for time in times {
            let (span, at) = if whole_days {
                let first = clocks.day_of(&time);
                (Span::Days { first, last: first + length - 1 }, first)
            } else {
                let start_ms = clocks.moment(&time);
                (Span::Times { start_ms, end_ms: start_ms + length }, start_ms)
            };
            let named = if event.uid.is_empty() { &event.summary } else { &event.uid };
            let short = |words: &str| words.chars().take(MOST_WORDS).collect::<String>();
            let zone = undescribed.chars().take(MOST_ZONE_CHARS).collect();
            let happening = Happening { key: format!("{:016x}|{at}", hash(named)), title: short(&event.summary), span, place: short(&event.place), notes: event.notes.clone(), calendar: short(&calendar.name), zone, from: 0 };
            if happening.within(tv, now_ms, ahead) {
                coming.push(happening);
                if !undescribed.is_empty() && !unknown_zones.contains(&undescribed) {
                    unknown_zones.push(undescribed);
                }
            }
        }
    }
    if !unknown_zones.is_empty() {
        sdk::warn!("the calendar does not describe {}, which the TV does not know either, so times there are read on the TV's own clock", unknown_zones.join(", "));
    }
    (coming, clocks.asked.into_inner())
}

/// The row: a tile for each thing coming up, soonest first, or one that says there is nothing.
/// A tile opens a sheet with the event whole.
fn tiles(shown: &Shown, now_ms: i64, ahead: i64) -> Vec<Item> {
    let tv = &shown.tv;
    let today = tv.wall(now_ms).day;
    if shown.coming.is_empty() {
        let within = match ahead {
            7 => t!("In the next week"),
            30 => t!("In the next month"),
            _ => t!("In the next two weeks"),
        };
        return vec![Item { id: "nothing".into(), title: t!("Nothing coming up"), subtitle: Some(within), logo: Some(leaf(today)), row: Some(ROW.into()), ..Default::default() }];
    }
    let count = shown.coming.len();
    shown
        .coming
        .iter()
        .enumerate()
        .map(|(i, happening)| Item {
            id: happening.id(),
            title: happening.shown_title(),
            subtitle: Some(said(happening, tv, today, now_ms, shown.clock_24h)),
            logo: Some(leaf(happening.day(tv, today))),
            row: Some(ROW.into()),
            weight: (count - i) as i32,
            action: Action::sheet(happening.id()),
            ..Default::default()
        })
        .collect()
}

/// The picture of a calendar's leaf for a day, which shows the day of the month.
fn leaf(day: i64) -> String {
    sdk::asset(&format!("day-{:02}.png", civil_from_days(day).2))
}

/// A tile's second line: the day, and the time for an event that has one, as in "Today, 15:30".
fn said(happening: &Happening, tv: &TvClock, today: i64, now_ms: i64, clock_24h: bool) -> String {
    let day = happening.day(tv, today);
    let name = sdk::tr(WEEKDAYS[weekday(day) as usize]);
    match happening.span {
        // A day with no time says the event lasts all of it.
        Span::Days { .. } => match day - today {
            0 => t!("Today"),
            1 => t!("Tomorrow"),
            _ => name,
        },
        Span::Times { start_ms, end_ms } if start_ms <= now_ms => {
            let ends = tv.wall(end_ms);
            if ends.day == today && end_ms > now_ms {
                // Translators: for something under way. {time} is when it ends, as in "Now, until 16:30".
                t!("Now, until {time}", time = clock(ends, clock_24h))
            } else {
                // Translators: for something under way.
                t!("Now")
            }
        }
        Span::Times { start_ms, .. } => {
            let time = clock(tv.wall(start_ms), clock_24h);
            let when = match day - today {
                // Translators: {time} is a time of day, as in "Today, 15:30".
                0 => t!("Today, {time}", time = time),
                1 => t!("Tomorrow, {time}", time = time),
                // Translators: {day} is a weekday's name and {time} a time of day, as in "Friday, 09:00".
                _ => t!("{day}, {time}", day = name, time = time),
            };
            sdk::words::close_up(&when)
        }
    }
}

/// When an event is, in full, for its sheet: "Today, 15:30 – 16:30", "Friday 18", or
/// "Friday 18 – Sunday 20" for one of several days.
fn in_full(happening: &Happening, tv: &TvClock, today: i64, clock_24h: bool) -> String {
    let day = |day: i64| match day - today {
        0 => t!("Today"),
        1 => t!("Tomorrow"),
        // Translators: a weekday with the day of the month, as in "Friday 18".
        _ => tc!("a date", "{weekday} {number}", weekday = sdk::tr(WEEKDAYS[weekday(day) as usize]), number = civil_from_days(day).2),
    };
    // Translators: from one time or day to another, as in "15:30 – 16:30" and "Friday 18 – Sunday 20".
    let span = |from: String, to: String| tc!("from one to another", "{from} – {to}", from = from, to = to);
    match happening.span {
        Span::Days { first, last } if first == last => day(first),
        Span::Days { first, last } => span(day(first), day(last)),
        Span::Times { start_ms, end_ms } => {
            let (starts, ends) = (tv.wall(start_ms), tv.wall(end_ms));
            let at = |wall: Wall, time: String| sdk::words::close_up(&t!("{day}, {time}", day = day(wall.day), time = time));
            if end_ms <= start_ms {
                at(starts, clock(starts, clock_24h))
            } else if starts.day == ends.day || ends == (Wall { day: starts.day + 1, secs: 0 }) {
                at(starts, span(clock(starts, clock_24h), clock(ends, clock_24h)))
            } else {
                span(at(starts, clock(starts, clock_24h)), at(ends, clock(ends, clock_24h)))
            }
        }
    }
}

/// A time of day as the TV's clock shows it: "15:30", or "3:30 pm" on a 12-hour clock.
fn clock(wall: Wall, clock_24h: bool) -> String {
    let (hour, minute) = (wall.secs / 3600, wall.secs % 3600 / 60);
    if clock_24h {
        return format!("{hour:02}:{minute:02}");
    }
    let time = format!("{}:{minute:02}", (hour + 11) % 12 + 1);
    if hour < 12 {
        // Translators: a time before noon on a 12-hour clock, as in "9:30 am".
        tc!("before noon", "{time} am", time = time)
    } else {
        // Translators: a time from noon on, on a 12-hour clock, as in "3:30 pm".
        tc!("from noon", "{time} pm", time = time)
    }
}

/// A number for a text, the same on every TV and at every refresh.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

#[cfg(test)]
mod tests;
