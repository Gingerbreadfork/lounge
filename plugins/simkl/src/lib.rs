//! Simkl: what you paused, the next episode of every show and anime you are watching, what
//! you plan to watch and what airs this week, whichever service they live on. Simkl knows the
//! title, not the app, so selecting an item searches for it: Lounge's own search, or the TV's.
//! Sign-in is Simkl's device code, shown on the plugin's page until it has been entered at
//! simkl.com/pin. Lists are read only when Simkl says they changed.
use lounge_plugin_sdk::{self as sdk, host, mark, parse_iso8601, t, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub struct Simkl;

const API: &str = "https://api.simkl.com";
const IMAGES: &str = "https://simkl.in";
const CALENDAR: &str = "https://data.simkl.in/calendar/v2";
const APP_NAME: &str = "lounge";
const TOKEN_KEY: &str = "token";
const DEVICE_KEY: &str = "device";
const ACTIVITIES_KEY: &str = "activities";
const PLAYBACK_KEY: &str = "playback";
const ART_KEY: &str = "art";
const CALENDAR_KEY: &str = "calendar";
const PAUSE_KEY: &str = "pause_until";
const PAUSE: &str = mark!("Simkl is asking for a pause between requests. It tries again on the next refresh.");
const UNKNOWN_CLIENT: &str = mark!("Simkl does not know this Client ID, or has paused it. Check it against your app at simkl.com/settings/developer.");
/// Simkl's device endpoint answers the same for an unknown id and for an app made under its
/// older sign-in, which cannot be moved over.
// Translators: "TV, devices and command line" is a kind of app on Simkl's developer page, in Simkl's own words.
const NOT_A_TV_APP: &str = mark!("Simkl does not accept this Client ID for signing in. Apps made before Simkl's new sign-in do not work: at simkl.com/settings/developer create an app of the type TV, devices and command line, and use its Client ID.");
// Translators: "Refresh now" is the button on the plugin's page on the TV.
const SIGN_IN_AGAIN: &str = mark!("Simkl no longer accepts this sign-in. Press Refresh now for a new code.");
const RENEW_LATER: &str = mark!("Could not renew the Simkl sign-in. It tries again on the next refresh.");
/// Most shows in Up next, and most paused items.
const UP_NEXT: usize = 12;
const PAUSED: usize = 20;
const PLANNED: usize = 24;
const AIRINGS_PER_SHOW: usize = 2;
/// Most entries kept from a list, newest first, so a long list fits the key-value store.
const KEPT_WATCHING: usize = 400;
const KEPT_PLANNED: usize = 300;
/// Most airings kept from the calendar, soonest first.
const KEPT_AIRINGS: usize = 400;
/// What one key-value entry may hold, under the host's 256 KB.
const KV_ROOM: usize = 200 * 1024;
/// Title summaries looked up for their artwork per refresh, and how many are remembered.
const ART_LOOKUPS: usize = 12;
const ART_KEPT: usize = 300;
const ART_FRESH_MS: i64 = 30 * DAY_MS;
const DAY_MS: i64 = 86_400_000;
const WEEK_MS: i64 = 7 * DAY_MS;
const HOUR_MS: i64 = 3_600_000;
/// A list or a calendar file is read whole, so a slow answer ends early.
const FETCH_TIMEOUT_MS: u32 = 15_000;

impl sdk::Plugin for Simkl {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.simkl".into(),
            name: "Simkl".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, up next, plan to watch and the week's new episodes from Simkl, for shows, anime and films across every service."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["api.simkl.com".into(), "simkl.in".into(), "data.simkl.in".into()],
            // Simkl asks TV apps for 15 to 30 minutes, and counts each call but artwork and calendar files against the day.
            refresh_minutes: 20,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "upnext".into(), title: t!("Up next on Simkl"), style: RowStyle::Landscape },
                RowSpec { id: "airing".into(), title: t!("Coming up on Simkl"), style: RowStyle::Landscape },
                RowSpec { id: "planned".into(), title: t!("Plan to watch on Simkl"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec {
                    key: "client_id".into(),
                    label: t!("Client ID"),
                    kind: SettingKind::Text,
                    required: true,
                    // Translators: "TV, devices and command line" is a kind of app on Simkl's developer page, in Simkl's own words.
                    help: Some(t!("At simkl.com/settings/developer create an app of the type TV, devices and command line, any name, and copy its Client ID. Nothing else is needed; the sign-in code then appears on this page.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "upnext".into(), label: t!("Up next row"), kind: SettingKind::Toggle, required: false, help: Some(t!("The next episode of each show and anime you are watching.")), default: Some("true".into()), ..Default::default() },
                SettingSpec { key: "airing".into(), label: t!("Coming up row"), kind: SettingKind::Toggle, required: false, help: Some(t!("Episodes airing in the next week of the shows and anime you watch or plan to watch.")), default: Some("true".into()), ..Default::default() },
                SettingSpec { key: "planned".into(), label: t!("Plan to watch row"), kind: SettingKind::Toggle, required: false, help: None, default: Some("true".into()), ..Default::default() },
                SettingSpec {
                    key: "tv_search".into(),
                    label: t!("Open with the TV's own search"),
                    kind: SettingKind::Toggle,
                    required: false,
                    help: Some(t!("On, a title opens in the TV's own search, which on Google TV lists where it streams. Off, Lounge searches your apps and plugins for it. A result of Lounge's search always opens the TV's search.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
                SettingSpec {
                    key: "catalogue".into(),
                    label: t!("Search all of Simkl"),
                    kind: SettingKind::Toggle,
                    required: false,
                    help: Some(t!("On, Lounge's search asks Simkl's whole catalogue, which counts against your account's daily allowance. Off, it finds titles on your Simkl lists without asking Simkl.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
            ],
            homepage: Some("https://simkl.com".into()),
            self_signed_servers: false,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            // The sign-in and the account's own lists. The pause Simkl asked for stays.
            sign_in_keys: [TOKEN_KEY, ACTIVITIES_KEY, PLAYBACK_KEY].into_iter().map(String::from).chain(Bucket::ALL.into_iter().map(Bucket::key)).collect(),
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let mut client = Client::connect(ctx.now_ms)?;
        let now = ctx.now_ms;
        let open = opener();
        let want = |key: &str| host::setting(key).map(|v| v != "false").unwrap_or(true);
        let (upnext, airing, planned) = (want("upnext"), want("airing"), want("planned"));

        // What changed since last time decides what is read; an unchanged list is kept as it
        // was. While the day's allowance is spent no list is asked for, but artwork and the
        // calendar files still are, since Simkl does not count them against it.
        let paused_until: Option<i64> = host::kv_get_string(PAUSE_KEY).and_then(|v| v.parse().ok()).filter(|&t| t > now);
        let fresh: Option<Activities> = match paused_until {
            Some(until) => {
                sdk::warn!("Simkl's daily allowance is used up; using what is stored until {until}");
                None
            }
            None => Some(client.get_json("/sync/activities", "")?),
        };
        let known: Option<Activities> = host::kv_get(ACTIVITIES_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let known = known.as_ref();
        let mut lists = Lists::default();
        let mut read = 0;
        let mut unread = Vec::new();
        for bucket in Bucket::ALL {
            let wanted = match bucket.status {
                Status::Watching => upnext || airing,
                Status::PlanToWatch => planned || airing,
            };
            let moved = fresh.as_ref().is_some_and(|f| known.is_none_or(|k| bucket.stamp(f) != bucket.stamp(k) || bucket.kind.removed(f) != bucket.kind.removed(k)));
            if !wanted {
                if moved {
                    unread.push(bucket);
                }
                continue;
            }
            let stored = host::kv_get(&bucket.key()).and_then(|v| serde_json::from_slice::<Vec<Title>>(&v).ok());
            let titles = match (stored, fresh.is_some()) {
                (Some(t), _) if !moved => t,
                (None, false) => Vec::new(),
                _ => {
                    let titles = client.list(bucket)?;
                    kv_set_within(&bucket.key(), &titles, |t| t.pop().is_some());
                    read += 1;
                    titles
                }
            };
            lists.put(bucket, titles);
        }

        let stored: Option<Vec<Playback>> = host::kv_get(PLAYBACK_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let playback_moved = fresh.as_ref().is_some_and(|f| known.is_none_or(|k| Domain::playback_stamps(f) != Domain::playback_stamps(k)));
        let playback = match (stored, fresh.is_some()) {
            (Some(p), _) if !playback_moved => p,
            (None, false) => Vec::new(),
            _ => {
                let mut p: Vec<Playback> = client.get_json("/sync/playback", "")?;
                p.retain(|p| p.title().is_some());
                p.sort_by_key(|p| std::cmp::Reverse(p.paused_at.as_deref().and_then(parse_iso8601).unwrap_or(0)));
                p.truncate(PAUSED);
                kv_set_within(PLAYBACK_KEY, &p, |p| p.pop().is_some());
                read += 1;
                p
            }
        };
        // What was read is the state to compare with next time. A list that changed while its
        // rows were off keeps no stamp, so it is read once they are back on.
        if let Some(mut f) = fresh {
            for bucket in unread {
                bucket.forget_stamp(&mut f);
            }
            host::kv_set(ACTIVITIES_KEY, &serde_json::to_vec(&f).unwrap_or_default());
        }

        let mut art = ArtCache::load(now);
        let mut items = Vec::new();
        for p in &playback {
            if let Some(item) = resume_item(p, &lists, &mut art, &client, &open) {
                items.push(item);
            }
        }
        let paused = items.len();
        let paused_episodes: HashSet<(u64, u32, u32)> = playback.iter().filter_map(|p| Some((p.title()?.ids.simkl?, p.episode.as_ref()?.season, p.episode.as_ref()?.number))).collect();
        let paused_titles: HashSet<u64> = playback.iter().filter_map(|p| p.title()?.ids.simkl).collect();

        let mut up_next = 0;
        let mut waiting: HashSet<(u64, Option<u32>, u32)> = HashSet::new();
        if upnext {
            let mut watching: Vec<&Title> = lists.watching().filter(|t| t.next.is_some()).collect();
            watching.sort_by_key(|t| std::cmp::Reverse(t.last_watched_ms.unwrap_or(0)));
            for t in watching {
                if up_next >= UP_NEXT {
                    break;
                }
                let Some(next) = t.next.as_ref().filter(|n| !paused_episodes.contains(&(t.id, n.season.unwrap_or(1), n.episode))) else { continue };
                let look = art.lookup(t.id, t.kind, &client);
                items.push(up_next_item(t, next, look, (UP_NEXT - up_next) as i32, now, &open));
                waiting.insert((t.id, next.season, next.episode));
                up_next += 1;
            }
        }

        let mut airing_count = 0;
        if airing {
            let mut calendar = Calendar::load();
            for kind in [TitleKind::Show, TitleKind::Anime] {
                let followed: HashSet<u64> = lists.all().filter(|t| t.kind == kind).map(|t| t.id).collect();
                match calendar.update(kind, &followed, now) {
                    Ok(()) => {}
                    Err(e) if e == host::BUDGET_SPENT => break,
                    Err(e) => sdk::warn!("calendar: {e}"),
                }
            }
            calendar.save();
            let mut soon: Vec<(&Airing, &Followed)> = calendar
                .feeds
                .values()
                .flat_map(|f| f.entries.iter().filter_map(|a| Some((a, f.shows.get(&a.id)?))))
                // An episode already waiting in Up next is not coming up as well.
                .filter(|(a, _)| a.date_ms >= now && a.date_ms < now + WEEK_MS && !waiting.contains(&(a.id, a.season, a.episode)))
                .collect();
            soon.sort_by_key(|(a, _)| a.date_ms);
            soon.dedup_by_key(|(a, _)| (a.id, a.season, a.episode));
            // A daily show would fill the row on its own, so each keeps its next two.
            let mut seen: HashMap<u64, usize> = HashMap::new();
            soon.retain(|(a, _)| {
                let n = seen.entry(a.id).or_default();
                *n += 1;
                *n <= AIRINGS_PER_SHOW
            });
            let n = soon.len();
            for (i, (a, show)) in soon.iter().enumerate() {
                items.push(airing_item(a, show, now, ctx.utc_offset_minutes, (n - i) as i32, &open));
                airing_count += 1;
            }
        }

        let mut planned_count = 0;
        if planned {
            let mut plans: Vec<&Title> = lists.planned().filter(|t| !paused_titles.contains(&t.id)).collect();
            plans.sort_by_key(|t| std::cmp::Reverse(t.added_ms.unwrap_or(0)));
            for (i, t) in plans.iter().take(PLANNED).enumerate() {
                items.push(planned_item(t, now, (PLANNED - i) as i32, &open));
                planned_count += 1;
            }
        }
        art.save();
        sdk::dedup_ids(&mut items);
        sdk::info!("{read} lists read, {paused} paused, {up_next} up next, {airing_count} coming up, {planned_count} planned");
        Ok(items)
    }

    /// Titles from the stored lists, or from Simkl's catalogue when asked for. Results open
    /// the TV's search, since a result that only searches again is none. Search never signs in
    /// or renews, so a sign-in in progress is left to the refresh.
    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 50) as usize;
        let open = |title: &str| tv_search_action(title);
        if host::setting("catalogue").map(|v| v == "true").unwrap_or(false) {
            let Some(mut client) = Client::signed_in() else { return Ok(Vec::new()) };
            let found: Vec<Found> = match client.get_json("/search/all", &format!("&q={}&limit={limit}", sdk::url_encode(query))) {
                Ok(f) => f,
                Err(e) if e == sdk::tr(SIGN_IN_AGAIN) || e == sdk::tr(RENEW_LATER) => return Ok(Vec::new()),
                Err(e) => return Err(e),
            };
            return Ok(found.iter().filter_map(|f| found_item(f, &open)).take(limit).collect());
        }
        // Russian often writes е for ё, so the two count as one letter.
        let plain = |text: &str| text.to_lowercase().replace('ё', "е");
        let needle = plain(query);
        let mut found = Vec::new();
        for bucket in Bucket::ALL {
            let Some(titles) = host::kv_get(&bucket.key()).and_then(|v| serde_json::from_slice::<Vec<Title>>(&v).ok()) else { continue };
            found.extend(titles.into_iter().filter(|t| plain(&t.title).contains(&needle)).map(|t| listed_item(&t, &open)));
        }
        sdk::dedup_ids(&mut found);
        found.truncate(limit);
        Ok(found)
    }
}

sdk::export_plugin!(Simkl);

/// How a title is opened: Lounge's search, or the TV's own.
fn opener() -> Box<dyn Fn(&str) -> Action> {
    let tv_search = host::setting("tv_search").map(|v| v == "true").unwrap_or(false);
    Box::new(move |title: &str| if tv_search { tv_search_action(title) } else { Action::search(title) })
}

/// Stores `value` under `key`, dropping from it with `shrink` until it fits the room one entry
/// has; a store that is refused would end the whole refresh.
fn kv_set_within<T: Serialize + Clone>(key: &str, value: &[T], mut shrink: impl FnMut(&mut Vec<T>) -> bool) {
    let mut kept = value.to_vec();
    loop {
        let bytes = serde_json::to_vec(&kept).unwrap_or_default();
        if bytes.len() <= KV_ROOM || !shrink(&mut kept) {
            host::kv_set(key, &bytes);
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// Signing in: Simkl's device code, one poll per refresh
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone)]
struct Token {
    access: String,
    refresh: String,
    expires_ms: i64,
    /// The Client ID the token was issued to, so another one starts afresh.
    #[serde(default)]
    client_id: String,
}

impl Token {
    /// Renewal is due a day before the week-long token ends, as Simkl asks.
    fn due(&self, now_ms: i64) -> bool {
        self.expires_ms - now_ms < DAY_MS
    }

    fn load(client_id: &str) -> Option<Token> {
        let t: Token = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok())?;
        if !t.client_id.is_empty() && t.client_id != client_id {
            sdk::info!("the Client ID changed; signing in afresh");
            forget_account();
            return None;
        }
        Some(t)
    }

    fn save(&self) {
        host::kv_set(TOKEN_KEY, serde_json::to_string(self).unwrap_or_default().as_bytes());
    }

    /// Marks the token spent, so the next refresh renews it with the refresh token.
    fn expire(&mut self) {
        self.expires_ms = 0;
        self.save();
    }
}

/// Drops everything kept about the signed-in account, for a sign-in that starts over.
fn forget_account() {
    host::kv_delete(TOKEN_KEY);
    host::kv_delete(DEVICE_KEY);
    host::kv_delete(ACTIVITIES_KEY);
    host::kv_delete(PLAYBACK_KEY);
    host::kv_delete(CALENDAR_KEY);
    host::kv_delete(PAUSE_KEY);
    for bucket in Bucket::ALL {
        host::kv_delete(&bucket.key());
    }
}

#[derive(Serialize, Deserialize)]
struct Device {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_ms: i64,
}

#[derive(Deserialize)]
struct DeviceAnswer {
    device_code: String,
    user_code: String,
    #[serde(default)]
    verification_uri: Option<String>,
    #[serde(default)]
    verification_url: Option<String>,
    expires_in: i64,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

#[derive(Deserialize, Default)]
struct ApiError {
    #[serde(default)]
    error: String,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

fn error_of(body: &str) -> ApiError {
    serde_json::from_str(body).unwrap_or_default()
}

struct Client {
    client_id: String,
    token: Token,
}

impl Client {
    /// A signed-in client, or the one sentence the plugin's page should show to get there.
    fn connect(now_ms: i64) -> Result<Client, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let client_id = host::required_setting("client_id", &t!("client ID"))?.trim().to_string();
        let token = match Token::load(&client_id) {
            Some(t) if !t.due(now_ms) => t,
            Some(t) => match renew(&client_id, &t, now_ms) {
                Ok(fresh) => fresh,
                Err(Renew::Refused) => {
                    forget_account();
                    device_step(&client_id, now_ms)?
                }
                // Anything else may pass, so the current token serves while it lasts.
                Err(Renew::Failed(e)) if t.expires_ms > now_ms => {
                    sdk::warn!("could not renew the sign-in ({e}); using the current one");
                    t
                }
                Err(Renew::Failed(e)) => {
                    sdk::warn!("could not renew the sign-in ({e})");
                    return Err(sdk::tr(RENEW_LATER));
                }
            },
            None => device_step(&client_id, now_ms)?,
        };
        Ok(Client { client_id, token })
    }

    /// The client already signed in, if there is one, without signing in or renewing.
    fn signed_in() -> Option<Client> {
        let client_id = host::setting("client_id")?.trim().to_string();
        let token = Token::load(&client_id).filter(|t| t.expires_ms > host::now_ms())?;
        Some(Client { client_id, token })
    }

    fn url(&self, path: &str, query: &str) -> String {
        format!("{API}{path}?{}{query}", app_query(&self.client_id))
    }

    fn request(&self, path: &str, query: &str, signed: bool) -> HttpRequest {
        let mut r = HttpRequest { timeout_ms: FETCH_TIMEOUT_MS, ..HttpRequest::get(self.url(path, query)) }.header("User-Agent", &user_agent()).header("Accept", "application/json");
        if signed {
            r = r.header("Authorization", &format!("Bearer {}", self.token.access));
        }
        r
    }

    /// A signed request's answer. A sign-in Simkl no longer takes is renewed once and the
    /// request made again, as Simkl asks; a renewal it refuses means a new sign-in next time,
    /// and one that merely failed is tried again on the next refresh.
    fn get_json<T: serde::de::DeserializeOwned>(&mut self, path: &str, query: &str) -> Result<T, String> {
        let mut r = sdk::fetch_online("Simkl", &self.request(path, query, true))?;
        if r.status == 401 && error_of(&r.body).error == "invalid_token" {
            match renew(&self.client_id, &self.token, host::now_ms()) {
                Ok(fresh) => {
                    self.token = fresh;
                    r = sdk::fetch_online("Simkl", &self.request(path, query, true))?;
                }
                Err(Renew::Refused) => {
                    forget_account();
                    return Err(sdk::tr(SIGN_IN_AGAIN));
                }
                Err(Renew::Failed(e)) => {
                    sdk::warn!("could not renew the sign-in ({e})");
                    self.token.expire();
                    return Err(sdk::tr(RENEW_LATER));
                }
            }
        }
        if r.status == 401 {
            // Simkl no longer takes the token for some other reason; the next refresh renews it.
            sdk::warn!("HTTP 401 for {path}: {}", error_of(&r.body).error);
            self.token.expire();
            return Err(sdk::tr(RENEW_LATER));
        }
        read_json(r, path)
    }

    /// A catalogue answer, which Simkl serves from its cache only when no sign-in is sent.
    fn get_public<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_online("Simkl", &self.request(path, "", false))?;
        read_json(r, path)
    }

    /// One list, newest first, cut to what the key-value store holds comfortably.
    fn list(&mut self, bucket: Bucket) -> Result<Vec<Title>, String> {
        let page: ListPage = self.get_json(&format!("/sync/all-items/{}/{}", bucket.kind.api(), bucket.status.api()), "&next_watch_info=yes")?;
        let rows = page.shows.or(page.anime).or(page.movies).unwrap_or_default();
        let mut titles: Vec<Title> = rows.iter().filter_map(|r| Title::from_row(r, bucket)).collect();
        match bucket.status {
            Status::Watching => titles.sort_by_key(|t| std::cmp::Reverse(t.last_watched_ms.unwrap_or(0))),
            Status::PlanToWatch => titles.sort_by_key(|t| std::cmp::Reverse(t.added_ms.unwrap_or(0))),
        }
        titles.truncate(bucket.status.kept());
        Ok(titles)
    }
}

fn app_query(client_id: &str) -> String {
    format!("client_id={}&app-name={APP_NAME}&app-version={}", sdk::url_encode(client_id), env!("CARGO_PKG_VERSION"))
}

fn user_agent() -> String {
    format!("{APP_NAME}/{}", env!("CARGO_PKG_VERSION"))
}

fn read_json<T: serde::de::DeserializeOwned>(r: sdk::HttpResponse, path: &str) -> Result<T, String> {
    match r.status {
        412 => return Err(sdk::tr(UNKNOWN_CLIENT)),
        429 => {
            let e = error_of(&r.body);
            // The day's allowance, as opposed to the second's: nothing more is asked until it
            // comes back, and what is stored serves meanwhile.
            if matches!(e.error.as_str(), "user_limit_exceeded" | "app_limit_exceeded") {
                let wait_ms = r.headers.get("retry-after").and_then(|v| v.trim().parse::<i64>().ok()).map_or(HOUR_MS, |s| s * 1000).clamp(5 * 60_000, DAY_MS);
                host::kv_set(PAUSE_KEY, (host::now_ms() + wait_ms).to_string().as_bytes());
                return Err(t!("Simkl's daily allowance for this account is used up. The rows stay as they are until it comes back."));
            }
            return Err(sdk::tr(PAUSE));
        }
        s if !(200..300).contains(&s) => {
            sdk::warn!("HTTP {s} for {path}: {}", error_of(&r.body).error);
            return Err(sdk::online_error("Simkl", s));
        }
        _ => {}
    }
    serde_json::from_str(&r.body).map_err(|e| {
        sdk::warn!("unexpected answer for {path}: {e}");
        sdk::unreadable("Simkl", API)
    })
}

/// A form post to the sign-in endpoints, which take no sign-in themselves.
fn post_form(path: &str, client_id: &str, fields: &[(&str, &str)]) -> Result<(u16, String), String> {
    let body = fields.iter().map(|(k, v)| format!("{k}={}", sdk::url_encode(v))).collect::<Vec<_>>().join("&");
    let req = HttpRequest { method: "POST".into(), url: format!("{API}{path}?{}", app_query(client_id)), headers: Default::default(), body: Some(body), timeout_ms: FETCH_TIMEOUT_MS, ..Default::default() }
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("User-Agent", &user_agent());
    let r = sdk::fetch_online("Simkl", &req)?;
    Ok((r.status, r.body))
}

/// The token once the sign-in has gone through, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. One poll per refresh is all the host's rhythm
/// allows, and well over the five seconds Simkl asks between polls.
fn device_step(client_id: &str, now_ms: i64) -> Result<Token, String> {
    let pending: Option<Device> = host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|d: &Device| d.expires_ms > now_ms);
    if let Some(d) = pending {
        let (status, body) = post_form("/oauth2/token", client_id, &[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", client_id), ("device_code", &d.device_code)])?;
        if (200..300).contains(&status) {
            let t: TokenAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
            // A new sign-in may be another account, so nothing of the last one is kept.
            forget_account();
            return Ok(save_token(&t, None, client_id, now_ms));
        }
        let e = error_of(&body);
        match e.error.as_str() {
            "expired_token" | "invalid_grant" | "access_denied" => {
                sdk::info!("sign-in code is no longer good ({}); asking for a new one", e.error);
                host::kv_delete(DEVICE_KEY);
            }
            "invalid_client" => return Err(sdk::tr(NOT_A_TV_APP)),
            // Pending, asked to slow down, or an answer that says nothing: the code stands.
            other => {
                if !matches!(other, "authorization_pending" | "slow_down") {
                    sdk::info!("HTTP {status} while waiting for the sign-in ({other}); keeping the code");
                }
                return Err(instruction(&d));
            }
        }
    }
    let (status, body) = post_form("/oauth2/device", client_id, &[("client_id", client_id), ("scope", "media:read")])?;
    if !(200..300).contains(&status) {
        let e = error_of(&body);
        return Err(match (status, e.error.as_str()) {
            (401, _) | (_, "invalid_client") => sdk::tr(NOT_A_TV_APP),
            (412, _) | (_, "client_id_failed") => sdk::tr(UNKNOWN_CLIENT),
            (429, _) => sdk::tr(PAUSE),
            _ => {
                sdk::warn!("HTTP {status} when asked for a sign-in code: {} {}", e.error, e.error_description.or(e.message).unwrap_or_default());
                sdk::online_error("Simkl", status)
            }
        });
    }
    let a: DeviceAnswer = serde_json::from_str(&body).map_err(unreadable_sign_in)?;
    let d = Device {
        device_code: a.device_code,
        user_code: a.user_code,
        verification_uri: a.verification_uri.or(a.verification_url).unwrap_or_else(|| "https://simkl.com/pin".into()),
        expires_ms: now_ms + a.expires_in * 1000,
    };
    host::kv_set(DEVICE_KEY, serde_json::to_string(&d).unwrap_or_default().as_bytes());
    Err(instruction(&d))
}

fn instruction(d: &Device) -> String {
    sdk::sign_in_kept(&d.verification_uri, &d.user_code, DEVICE_KEY)
}

/// The error for a sign-in answer that cannot be read; the cause goes to the log.
fn unreadable_sign_in(e: serde_json::Error) -> String {
    sdk::warn!("unexpected sign-in answer: {e}");
    sdk::unreadable("Simkl", API)
}

enum Renew {
    /// Simkl refused the refresh token, or there is none: it has run out or been revoked.
    Refused,
    Failed(String),
}

fn renew(client_id: &str, old: &Token, now_ms: i64) -> Result<Token, Renew> {
    if old.refresh.is_empty() {
        return Err(Renew::Refused);
    }
    let (status, body) = post_form("/oauth2/token", client_id, &[("grant_type", "refresh_token"), ("client_id", client_id), ("refresh_token", &old.refresh)]).map_err(Renew::Failed)?;
    if (200..300).contains(&status) {
        let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| Renew::Failed(e.to_string()))?;
        return Ok(save_token(&t, Some(&old.refresh), client_id, now_ms));
    }
    let e = error_of(&body);
    match (status, e.error.as_str()) {
        (400, "invalid_grant") | (401, _) => {
            sdk::warn!("Simkl refused to renew the sign-in ({}); signing in again", e.error);
            Err(Renew::Refused)
        }
        _ => Err(Renew::Failed(format!("HTTP {status} {}", e.error))),
    }
}

/// Simkl repeats the refresh token on every renewal, so the one it gave first is kept.
fn save_token(t: &TokenAnswer, refresh: Option<&str>, client_id: &str, now_ms: i64) -> Token {
    let token = Token {
        access: t.access_token.clone(),
        refresh: t.refresh_token.clone().filter(|r| !r.is_empty()).or_else(|| refresh.map(str::to_string)).unwrap_or_default(),
        expires_ms: now_ms + t.expires_in.unwrap_or(WEEK_MS / 1000) * 1000,
        client_id: client_id.to_string(),
    };
    token.save();
    token
}

// ---------------------------------------------------------------------------
// What Simkl keeps lists of, and when each last changed
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Activities {
    #[serde(default)]
    pub all: Option<String>,
    #[serde(default)]
    pub tv_shows: Domain,
    #[serde(default)]
    pub anime: Domain,
    #[serde(default)]
    pub movies: Domain,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Domain {
    #[serde(default)]
    pub all: Option<String>,
    #[serde(default)]
    pub watching: Option<String>,
    #[serde(default)]
    pub plantowatch: Option<String>,
    #[serde(default)]
    pub playback: Option<String>,
    #[serde(default)]
    pub removed_from_list: Option<String>,
}

impl Domain {
    fn playback_stamps(a: &Activities) -> [Option<&String>; 3] {
        [a.tv_shows.playback.as_ref(), a.anime.playback.as_ref(), a.movies.playback.as_ref()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TitleKind {
    Show,
    Anime,
    Movie,
}

impl TitleKind {
    fn api(self) -> &'static str {
        match self {
            TitleKind::Show => "shows",
            TitleKind::Anime => "anime",
            TitleKind::Movie => "movies",
        }
    }

    /// The catalogue path for one title's summary.
    fn summary(self) -> &'static str {
        match self {
            TitleKind::Show => "tv",
            TitleKind::Anime => "anime",
            TitleKind::Movie => "movies",
        }
    }

    fn domain(self, a: &Activities) -> &Domain {
        match self {
            TitleKind::Show => &a.tv_shows,
            TitleKind::Anime => &a.anime,
            TitleKind::Movie => &a.movies,
        }
    }

    fn removed(self, a: &Activities) -> Option<&String> {
        self.domain(a).removed_from_list.as_ref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Watching,
    PlanToWatch,
}

impl Status {
    fn api(self) -> &'static str {
        match self {
            Status::Watching => "watching",
            Status::PlanToWatch => "plantowatch",
        }
    }

    fn kept(self) -> usize {
        match self {
            Status::Watching => KEPT_WATCHING,
            Status::PlanToWatch => KEPT_PLANNED,
        }
    }
}

/// One of Simkl's lists: a kind of title in a status.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bucket {
    pub kind: TitleKind,
    pub status: Status,
}

impl Bucket {
    const ALL: [Bucket; 5] = [
        Bucket { kind: TitleKind::Show, status: Status::Watching },
        Bucket { kind: TitleKind::Anime, status: Status::Watching },
        Bucket { kind: TitleKind::Show, status: Status::PlanToWatch },
        Bucket { kind: TitleKind::Anime, status: Status::PlanToWatch },
        Bucket { kind: TitleKind::Movie, status: Status::PlanToWatch },
    ];

    fn key(self) -> String {
        format!("list:{}:{}", self.kind.api(), self.status.api())
    }

    /// When Simkl says this list last changed.
    fn stamp(self, a: &Activities) -> Option<&String> {
        let d = self.kind.domain(a);
        match self.status {
            Status::Watching => d.watching.as_ref(),
            Status::PlanToWatch => d.plantowatch.as_ref(),
        }
    }

    /// Gives the list a stamp Simkl never does, so it counts as changed whatever comes next.
    fn forget_stamp(self, a: &mut Activities) {
        let d = match self.kind {
            TitleKind::Show => &mut a.tv_shows,
            TitleKind::Anime => &mut a.anime,
            TitleKind::Movie => &mut a.movies,
        };
        let stamp = match self.status {
            Status::Watching => &mut d.watching,
            Status::PlanToWatch => &mut d.plantowatch,
        };
        *stamp = Some(String::new());
    }
}

/// The lists as read, by bucket.
#[derive(Default)]
struct Lists {
    by_bucket: Vec<(Bucket, Vec<Title>)>,
}

impl Lists {
    fn put(&mut self, bucket: Bucket, titles: Vec<Title>) {
        self.by_bucket.push((bucket, titles));
    }

    fn all(&self) -> impl Iterator<Item = &Title> {
        self.by_bucket.iter().flat_map(|(_, t)| t.iter())
    }

    fn watching(&self) -> impl Iterator<Item = &Title> {
        self.by_bucket.iter().filter(|(b, _)| b.status == Status::Watching).flat_map(|(_, t)| t.iter())
    }

    fn planned(&self) -> impl Iterator<Item = &Title> {
        self.by_bucket.iter().filter(|(b, _)| b.status == Status::PlanToWatch).flat_map(|(_, t)| t.iter())
    }

    fn find(&self, id: u64) -> Option<&Title> {
        self.all().find(|t| t.id == id)
    }
}

// ---------------------------------------------------------------------------
// What Simkl sends
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Ids {
    #[serde(default)]
    pub simkl: Option<u64>,
    #[serde(default)]
    pub simkl_id: Option<u64>,
}

impl Ids {
    fn id(&self) -> Option<u64> {
        self.simkl.or(self.simkl_id).filter(|&id| id > 0)
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Media {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: Option<u32>,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub fanart: Option<String>,
    /// Minutes.
    #[serde(default)]
    pub runtime: Option<u32>,
    #[serde(default)]
    pub ids: Ids,
    #[serde(default)]
    pub anime_type: Option<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct NextInfo {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub season: Option<u32>,
    #[serde(default)]
    pub episode: Option<u32>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Row {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub last_watched_at: Option<String>,
    #[serde(default)]
    pub added_to_watchlist_at: Option<String>,
    #[serde(default)]
    pub next_to_watch: Option<String>,
    #[serde(default)]
    pub next_to_watch_info: Option<NextInfo>,
    #[serde(default)]
    pub watched_episodes_count: Option<u32>,
    #[serde(default)]
    pub total_episodes_count: Option<u32>,
    #[serde(default)]
    pub show: Option<Media>,
    #[serde(default)]
    pub movie: Option<Media>,
    #[serde(default)]
    pub anime_type: Option<String>,
}

#[derive(Deserialize, Default)]
struct ListPage {
    #[serde(default)]
    shows: Option<Vec<Row>>,
    #[serde(default)]
    anime: Option<Vec<Row>>,
    #[serde(default)]
    movies: Option<Vec<Row>>,
}

/// The next episode of a show, as Simkl works it out. An anime counts its episodes straight
/// through and has no season.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Next {
    #[serde(default)]
    pub season: Option<u32>,
    pub episode: u32,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub date_ms: Option<i64>,
}

/// "S02E04" as Simkl writes the next episode, or "E12" for an anime.
pub fn parse_next(code: &str) -> Option<(Option<u32>, u32)> {
    let code = code.trim().to_ascii_uppercase();
    let (season, episode) = code.split_once('E')?;
    let season = season.trim_start_matches('S');
    let season = if season.is_empty() { None } else { Some(season.parse().ok()?) };
    Some((season, episode.parse().ok()?))
}

/// A title on one of the lists, as kept between refreshes.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Title {
    pub id: u64,
    pub kind: TitleKind,
    pub title: String,
    #[serde(default)]
    pub year: Option<u32>,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub runtime: Option<u32>,
    #[serde(default)]
    pub anime_type: Option<String>,
    #[serde(default)]
    pub next: Option<Next>,
    #[serde(default)]
    pub last_watched_ms: Option<i64>,
    #[serde(default)]
    pub added_ms: Option<i64>,
}

impl Title {
    pub fn from_row(r: &Row, bucket: Bucket) -> Option<Title> {
        let m = match bucket.kind {
            TitleKind::Movie => r.movie.as_ref()?,
            _ => r.show.as_ref()?,
        };
        let id = m.ids.id()?;
        if m.title.trim().is_empty() {
            return None;
        }
        let next = match (bucket.kind, &r.next_to_watch, &r.next_to_watch_info) {
            (TitleKind::Movie, ..) | (_, None, _) => None,
            (kind, Some(code), info) => {
                let (season, episode) = match info.as_ref().and_then(|i| Some((i.season, i.episode?))) {
                    Some(pair) => pair,
                    None => parse_next(code)?,
                };
                Some(Next {
                    season: season.filter(|_| kind != TitleKind::Anime),
                    episode,
                    title: episode_title(info.as_ref().and_then(|i| i.title.as_deref())),
                    date_ms: info.as_ref().and_then(|i| i.date.as_deref()).and_then(parse_iso8601),
                })
            }
        };
        Some(Title {
            id,
            kind: bucket.kind,
            title: m.title.trim().to_string(),
            year: m.year,
            poster: m.poster.clone().filter(|p| !p.is_empty()),
            runtime: m.runtime,
            anime_type: r.anime_type.clone().or_else(|| m.anime_type.clone()),
            next,
            last_watched_ms: r.last_watched_at.as_deref().and_then(parse_iso8601),
            added_ms: r.added_to_watchlist_at.as_deref().and_then(parse_iso8601),
        })
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct PlaybackEpisode {
    #[serde(default)]
    pub season: u32,
    #[serde(default)]
    pub number: u32,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct PlaybackTitle {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: Option<u32>,
    #[serde(default)]
    pub ids: PlaybackIds,
    #[serde(default)]
    pub anime_type: Option<String>,
}

/// Ids kept between refreshes, so they serialise as they came.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct PlaybackIds {
    #[serde(default)]
    pub simkl: Option<u64>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Playback {
    #[serde(default)]
    pub progress: f32,
    #[serde(default)]
    pub paused_at: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub movie: Option<PlaybackTitle>,
    #[serde(default)]
    pub show: Option<PlaybackTitle>,
    #[serde(default)]
    pub anime: Option<PlaybackTitle>,
    #[serde(default)]
    pub episode: Option<PlaybackEpisode>,
}

impl Playback {
    fn title(&self) -> Option<&PlaybackTitle> {
        self.movie.as_ref().or(self.show.as_ref()).or(self.anime.as_ref()).filter(|t| !t.title.trim().is_empty())
    }

    fn title_kind(&self) -> TitleKind {
        if self.movie.is_some() {
            TitleKind::Movie
        } else if self.anime.is_some() {
            TitleKind::Anime
        } else {
            TitleKind::Show
        }
    }
}

/// A title's summary from the catalogue: the artwork the lists leave out.
#[derive(Deserialize, Default)]
struct Summary {
    #[serde(default)]
    poster: Option<String>,
    #[serde(default)]
    fanart: Option<String>,
    #[serde(default)]
    runtime: Option<u32>,
}

#[derive(Deserialize, Default, Debug)]
pub struct Found {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: Option<u32>,
    #[serde(default)]
    pub endpoint_type: Option<String>,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub ids: Ids,
}

// ---------------------------------------------------------------------------
// Artwork, remembered per title
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Art {
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub fanart: Option<String>,
    #[serde(default)]
    pub runtime: Option<u32>,
    pub fetched_ms: i64,
}

struct ArtCache {
    map: BTreeMap<u64, Art>,
    now_ms: i64,
    lookups_left: usize,
}

impl ArtCache {
    fn load(now_ms: i64) -> ArtCache {
        let map = host::kv_get(ART_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        ArtCache { map, now_ms, lookups_left: ART_LOOKUPS }
    }

    /// The title's artwork, looked up once a month while lookups are left this refresh. A
    /// title the catalogue does not know is remembered as having none, rather than asked again.
    fn lookup(&mut self, id: u64, kind: TitleKind, client: &Client) -> Art {
        if let Some(a) = self.map.get(&id).filter(|a| self.now_ms - a.fetched_ms < ART_FRESH_MS) {
            return a.clone();
        }
        if self.lookups_left == 0 {
            return self.map.get(&id).cloned().unwrap_or_default();
        }
        self.lookups_left -= 1;
        match client.get_public::<serde_json::Value>(&format!("/{}/{id}", kind.summary())) {
            Ok(v) => {
                let s: Summary = serde_json::from_value(v).unwrap_or_default();
                let art = Art { poster: s.poster, fanart: s.fanart, runtime: s.runtime, fetched_ms: self.now_ms };
                self.map.insert(id, art.clone());
                art
            }
            Err(e) => {
                if e == host::BUDGET_SPENT {
                    self.lookups_left = 0;
                }
                sdk::info!("summary {id}: {e}");
                self.map.get(&id).cloned().unwrap_or_default()
            }
        }
    }

    fn save(mut self) {
        if self.map.len() > ART_KEPT {
            let mut by_age: Vec<(i64, u64)> = self.map.iter().map(|(id, a)| (a.fetched_ms, *id)).collect();
            by_age.sort_unstable();
            for (_, id) in by_age.iter().take(self.map.len() - ART_KEPT) {
                self.map.remove(id);
            }
        }
        host::kv_set(ART_KEY, &serde_json::to_vec(&self.map).unwrap_or_default());
    }
}

/// A poster path as Simkl gives it, at a size that suits a poster tile.
pub fn poster_url(path: &str) -> String {
    format!("{IMAGES}/posters/{path}_m.webp")
}

/// A fanart path at the size of a landscape tile.
pub fn fanart_url(path: &str) -> String {
    format!("{IMAGES}/fanart/{path}_mobile.webp")
}

// ---------------------------------------------------------------------------
// The calendar: what airs soon, from Simkl's public files
// ---------------------------------------------------------------------------

/// One airing of a followed title. An anime episode has no season.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Airing {
    pub id: u64,
    pub date_ms: i64,
    #[serde(default)]
    pub season: Option<u32>,
    pub episode: u32,
    #[serde(default)]
    pub title: Option<String>,
}

/// A followed title as the calendar describes it, kept once however many airings it has.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Followed {
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub fanart: Option<String>,
    #[serde(default)]
    pub network: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Feed {
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    /// The set of followed titles the entries were filtered for, so a change refilters.
    #[serde(default)]
    pub followed: u64,
    #[serde(default)]
    pub entries: Vec<Airing>,
    #[serde(default)]
    pub shows: BTreeMap<u64, Followed>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Calendar {
    #[serde(default)]
    pub feeds: BTreeMap<String, Feed>,
}

#[derive(Deserialize)]
struct CalendarFile<'a> {
    #[serde(default)]
    calendar: Vec<CalendarEntry>,
    #[serde(borrow, default)]
    metadata: HashMap<String, &'a serde_json::value::RawValue>,
}

#[derive(Deserialize)]
struct CalendarEntry {
    simkl_id: u64,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    episode: Option<CalendarEpisode>,
}

#[derive(Deserialize, Default)]
struct CalendarEpisode {
    #[serde(default)]
    season: Option<u32>,
    #[serde(default)]
    episode: Option<u32>,
    #[serde(default)]
    title: Option<String>,
}

impl Calendar {
    fn load() -> Calendar {
        host::kv_get(CALENDAR_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
    }

    /// Stores the calendar, dropping the farthest airings until it fits.
    fn save(&mut self) {
        loop {
            let bytes = serde_json::to_vec(self).unwrap_or_default();
            if bytes.len() <= KV_ROOM {
                host::kv_set(CALENDAR_KEY, &bytes);
                return;
            }
            let Some(feed) = self.feeds.values_mut().max_by_key(|f| f.entries.len()).filter(|f| !f.entries.is_empty()) else {
                host::kv_set(CALENDAR_KEY, &bytes);
                return;
            };
            feed.entries.truncate(feed.entries.len() * 3 / 4);
            feed.prune_shows();
        }
    }

    /// Reads one calendar file when it, or what is followed, has changed since last time.
    fn update(&mut self, kind: TitleKind, followed: &HashSet<u64>, now_ms: i64) -> Result<(), String> {
        let name = match kind {
            TitleKind::Anime => "anime",
            _ => "tv",
        };
        let feed = self.feeds.entry(name.to_string()).or_default();
        let followed_hash = followed_hash(followed);
        if followed.is_empty() {
            *feed = Feed { followed: followed_hash, ..Feed::default() };
            return Ok(());
        }
        let url = format!("{CALENDAR}/{name}.json?{}", app_query(&host::setting("client_id").unwrap_or_default()));
        let mut req = HttpRequest { timeout_ms: FETCH_TIMEOUT_MS, ..HttpRequest::get(url) }.header("User-Agent", &user_agent());
        if feed.followed == followed_hash {
            if let Some(e) = &feed.etag {
                req = req.header("If-None-Match", e);
            }
            if let Some(m) = &feed.last_modified {
                req = req.header("If-Modified-Since", m);
            }
        }
        let r = sdk::fetch_online("Simkl", &req)?;
        if r.status == 304 {
            return Ok(());
        }
        if !r.ok() {
            return Err(sdk::online_error("Simkl", r.status));
        }
        let (entries, shows) = parse_calendar(&r.body, followed, now_ms).map_err(|e| {
            sdk::warn!("calendar {name}: {e}");
            sdk::unreadable("Simkl", CALENDAR)
        })?;
        *feed = Feed { etag: r.headers.get("etag").cloned(), last_modified: r.headers.get("last-modified").cloned(), followed: followed_hash, entries, shows };
        feed.prune_shows();
        Ok(())
    }
}

impl Feed {
    fn prune_shows(&mut self) {
        let used: HashSet<u64> = self.entries.iter().map(|a| a.id).collect();
        self.shows.retain(|id, _| used.contains(id));
    }
}

fn followed_hash(followed: &HashSet<u64>) -> u64 {
    let mut ids: Vec<u64> = followed.iter().copied().collect();
    ids.sort_unstable();
    ids.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, id| (h ^ id).wrapping_mul(0x0100_0000_01b3))
}

/// The coming week's airings of followed titles in a calendar file, soonest first, with each
/// title's details once. The file covers a month, so only what the row can show is kept.
pub fn parse_calendar(json: &str, followed: &HashSet<u64>, now_ms: i64) -> Result<(Vec<Airing>, BTreeMap<u64, Followed>), String> {
    let file: CalendarFile = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut shows: BTreeMap<u64, Followed> = BTreeMap::new();
    let mut out = Vec::new();
    for e in file.calendar.into_iter().filter(|e| followed.contains(&e.simkl_id)) {
        let Some(date_ms) = e.date.as_deref().and_then(parse_iso8601) else { continue };
        if date_ms < now_ms - DAY_MS || date_ms > now_ms + 8 * DAY_MS {
            continue;
        }
        let ep = e.episode.unwrap_or_default();
        let Some(episode) = ep.episode else { continue };
        if let std::collections::btree_map::Entry::Vacant(slot) = shows.entry(e.simkl_id) {
            let meta: Followed = file.metadata.get(&e.simkl_id.to_string()).and_then(|raw| serde_json::from_str(raw.get()).ok()).unwrap_or_default();
            if meta.title.trim().is_empty() {
                continue;
            }
            slot.insert(Followed { title: meta.title.trim().to_string(), network: meta.network.filter(|n| !n.trim().is_empty()), ..meta });
        }
        out.push(Airing { id: e.simkl_id, date_ms, season: ep.season, episode, title: episode_title(ep.title.as_deref()) });
    }
    out.sort_by_key(|a| a.date_ms);
    out.truncate(KEPT_AIRINGS);
    let used: HashSet<u64> = out.iter().map(|a| a.id).collect();
    shows.retain(|id, _| used.contains(id));
    Ok((out, shows))
}

// ---------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------

/// The TV's own search for a title: the intent its global search provider answers. A space
/// goes as `%20`, since `Intent.parseUri` does not read `+` as one.
pub fn tv_search_action(title: &str) -> Action {
    Action { view: Some(format!("intent:#Intent;action=android.search.action.GLOBAL_SEARCH;S.query={};end", sdk::url_encode(title))), ..Default::default() }
}

/// The season and episode a tile shows: both for a show, the episode alone for an anime, whose
/// number then goes among the subtitle's facts since the tile writes it only with a season.
fn numbering(kind: TitleKind, season: Option<u32>, episode: u32, facts: &mut Vec<String>) -> (Option<String>, Option<String>) {
    match (kind, season) {
        (TitleKind::Anime, _) | (_, None) => {
            // Translators: an anime episode by its number, among the facts under a title.
            facts.insert(0, t!("Episode {number}", number = episode));
            (None, Some(episode.to_string()))
        }
        (_, Some(s)) => (Some(s.to_string()), Some(episode.to_string())),
    }
}

fn resume_item(p: &Playback, lists: &Lists, art: &mut ArtCache, client: &Client, open: &dyn Fn(&str) -> Action) -> Option<Item> {
    let t = p.title()?;
    let id = t.ids.simkl.filter(|&id| id > 0)?;
    let kind = p.title_kind();
    let listed = lists.find(id);
    let look = art.lookup(id, kind, client);
    let progress = (p.progress / 100.0).clamp(0.0, 1.0);
    let runtime = listed.and_then(|l| l.runtime).or(look.runtime).filter(|&r| r > 0);
    let duration_ms = runtime.map(|r| i64::from(r) * 60_000);
    let poster = listed.and_then(|l| l.poster.as_deref()).or(look.poster.as_deref()).map(poster_url);
    let mut facts: Vec<String> = Vec::new();
    let (item_id, season, episode) = match (&p.episode, p.kind.as_str()) {
        (Some(e), _) => {
            facts.extend(episode_title(e.title.as_deref()));
            let season = (kind != TitleKind::Anime).then_some(e.season);
            let (s, n) = numbering(kind, season, e.number, &mut facts);
            (format!("resume:{id}:{}:{}", e.season, e.number), s, n)
        }
        (None, "movie") => {
            facts.extend(t.year.map(|y| y.to_string()));
            (format!("resume:{id}"), None, None)
        }
        _ => return None,
    };
    Some(Item {
        id: item_id,
        kind: ItemKind::Resume,
        title: t.title.trim().to_string(),
        subtitle: (!facts.is_empty()).then(|| facts.join(sdk::words::comma())),
        season,
        episode,
        duration_ms,
        position_ms: duration_ms.map(|d| (d as f32 * progress) as i64),
        progress: Some(progress),
        last_used_ms: p.paused_at.as_deref().and_then(parse_iso8601),
        poster,
        thumbnail: look.fanart.as_deref().map(fanart_url),
        action: open(t.title.trim()),
        ..Default::default()
    })
}

pub fn up_next_item(t: &Title, next: &Next, art: Art, weight: i32, now_ms: i64, open: &dyn Fn(&str) -> Action) -> Item {
    let mut facts: Vec<String> = next.title.iter().cloned().collect();
    let (season, episode) = numbering(t.kind, next.season, next.episode, &mut facts);
    Item {
        id: format!("next:{}", t.id),
        kind: ItemKind::Program,
        title: t.title.clone(),
        subtitle: (!facts.is_empty()).then(|| facts.join(sdk::words::comma())),
        season,
        episode,
        added_ms: t.last_watched_ms,
        is_new: sdk::new_this_week(next.date_ms, now_ms),
        poster: t.poster.as_deref().or(art.poster.as_deref()).map(poster_url),
        thumbnail: art.fanart.as_deref().map(fanart_url),
        row: Some("upnext".into()),
        weight,
        action: open(&t.title),
        ..Default::default()
    }
}

fn title_facts(t: &Title) -> Vec<String> {
    let mut facts: Vec<String> = Vec::new();
    if let Some(y) = t.year {
        facts.push(y.to_string());
    }
    if t.kind == TitleKind::Anime {
        facts.push(t!("Anime"));
    }
    facts
}

pub fn planned_item(t: &Title, now_ms: i64, weight: i32, open: &dyn Fn(&str) -> Action) -> Item {
    let facts = title_facts(t);
    Item {
        id: format!("plan:{}", t.id),
        kind: ItemKind::Program,
        title: t.title.clone(),
        subtitle: (!facts.is_empty()).then(|| facts.join(sdk::words::comma())),
        added_ms: t.added_ms,
        is_new: sdk::new_this_week(t.added_ms, now_ms),
        poster: t.poster.as_deref().map(poster_url),
        row: Some("planned".into()),
        weight,
        action: open(&t.title),
        ..Default::default()
    }
}

/// A title from a stored list as a search result.
pub fn listed_item(t: &Title, open: &dyn Fn(&str) -> Action) -> Item {
    let facts = title_facts(t);
    Item {
        id: format!("found:{}", t.id),
        kind: ItemKind::Program,
        title: t.title.clone(),
        subtitle: (!facts.is_empty()).then(|| facts.join(sdk::words::comma())),
        poster: t.poster.as_deref().map(poster_url),
        action: open(&t.title),
        ..Default::default()
    }
}

pub fn airing_item(a: &Airing, show: &Followed, now_ms: i64, utc_offset_minutes: i32, weight: i32, open: &dyn Fn(&str) -> Action) -> Item {
    let mut facts = vec![day_word(a.date_ms, now_ms, utc_offset_minutes)];
    facts.extend(a.title.clone());
    facts.extend(show.network.clone());
    let kind = if a.season.is_some() { TitleKind::Show } else { TitleKind::Anime };
    let (season, episode) = numbering(kind, a.season, a.episode, &mut facts);
    if kind == TitleKind::Anime {
        // The day comes first, then the episode.
        facts.swap(0, 1);
    }
    Item {
        id: match a.season {
            Some(s) => format!("air:{}:{s}:{}", a.id, a.episode),
            None => format!("air:{}:{}", a.id, a.episode),
        },
        kind: ItemKind::Program,
        title: show.title.clone(),
        subtitle: Some(facts.join(sdk::words::comma())),
        season,
        episode,
        start_ms: Some(a.date_ms),
        poster: show.poster.as_deref().map(poster_url),
        thumbnail: show.fanart.as_deref().map(fanart_url),
        row: Some("airing".into()),
        weight,
        action: open(&show.title),
        ..Default::default()
    }
}

pub fn found_item(f: &Found, open: &dyn Fn(&str) -> Action) -> Option<Item> {
    let id = f.ids.id()?;
    if f.title.trim().is_empty() {
        return None;
    }
    let mut facts: Vec<String> = Vec::new();
    if let Some(y) = f.year {
        facts.push(y.to_string());
    }
    match f.endpoint_type.as_deref() {
        Some("anime") => facts.push(t!("Anime")),
        Some("movies") => facts.push(t!("Film")),
        _ => {}
    }
    Some(Item {
        id: format!("found:{id}"),
        kind: ItemKind::Program,
        title: f.title.trim().to_string(),
        subtitle: (!facts.is_empty()).then(|| facts.join(sdk::words::comma())),
        poster: f.poster.as_deref().map(poster_url),
        action: open(f.title.trim()),
        ..Default::default()
    })
}

/// An episode title worth a line: not a placeholder, and not the number the tile shows anyway.
pub fn episode_title(title: Option<&str>) -> Option<String> {
    let t = title?.trim();
    if t.is_empty() || matches!(t.to_ascii_uppercase().as_str(), "TBA" | "TBD" | "TBC") {
        return None;
    }
    let generic = t.strip_prefix("Episode ").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
    (!generic).then(|| t.to_string())
}

/// "Today", "Tomorrow", "Yesterday" or the weekday, in the TV's own time; a week or more on,
/// "next" and the weekday.
pub fn day_word(at_ms: i64, now_ms: i64, utc_offset_minutes: i32) -> String {
    // Translators: a weekday that starts the line under a title, as in "Saturday, Episode 1101".
    const NAMES: [&str; 7] = [mark!("Thursday"), mark!("Friday"), mark!("Saturday"), mark!("Sunday"), mark!("Monday"), mark!("Tuesday"), mark!("Wednesday")];
    // Translators: that weekday a week or more ahead, at the start of the line under a title.
    const NEXT: [&str; 7] = [mark!("Next Thursday"), mark!("Next Friday"), mark!("Next Saturday"), mark!("Next Sunday"), mark!("Next Monday"), mark!("Next Tuesday"), mark!("Next Wednesday")];
    let day = |ms: i64| (ms + i64::from(utc_offset_minutes) * 60_000).div_euclid(DAY_MS);
    let weekday = day(at_ms).rem_euclid(7) as usize;
    match day(at_ms) - day(now_ms) {
        // Translators: the day words start the line under a title, as in "Tomorrow, Honeydew, Hulu".
        0 => t!("Today"),
        1 => t!("Tomorrow"),
        -1 => t!("Yesterday"),
        2..=6 => sdk::tr(NAMES[weekday]),
        _ => sdk::tr(NEXT[weekday]),
    }
}

#[cfg(test)]
mod tests;
