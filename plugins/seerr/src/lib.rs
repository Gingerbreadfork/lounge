//! Seerr plugin, which also reads Jellyseerr and Overseerr: what has been requested and is still
//! to come, saying whether it waits for approval or is on its way, and what has lately become
//! available. A tile searches for its title, so it opens in whichever app has it. Lounge's search
//! also finds films and shows on the server, and a result opens a sheet that can request it.

use lounge_plugin_sdk::{self as sdk, host, mark, parse_iso8601, t, tc, tn, Action, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Sheet, SheetRow};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

pub struct Seerr;

const SERVICE: &str = "Seerr";
/// How many requests each row asks for.
const TAKE: u32 = 20;
/// Titles and artwork looked up before, by media type and TMDB id.
const TITLES_KEY: &str = "titles";
/// How long something stays in Now available after it arrived.
const AVAILABLE_FOR_MS: i64 = 30 * DAY_MS;
const DAY_MS: i64 = 24 * 3_600_000;
/// How many titles already known are looked up again in one refresh, for a new name or poster.
const LOOK_AGAIN: usize = 8;
const IMAGES: &str = "https://image.tmdb.org/t/p";
const KEY_REFUSED: &str = mark!("Seerr didn't accept the API key. Check it in the plugin's settings.");
/// Search results kept for their sheets, newest first.
const FOUND_KEY: &str = "found";
const FOUND_KEPT: usize = 48;
/// What a press learned about a title, which only a press writes.
const PRESSED_KEY: &str = "pressed";
const REQUESTS_OFF: &str = mark!("To request from here, turn on \"Request titles from the TV\" in the plugin's settings.");
const BLOCKLISTED: &str = mark!("This title is on Seerr's blocklist, so it can't be requested.");
const GONE: &str = mark!("Seerr no longer knows this title.");

impl sdk::Plugin for Seerr {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.seerr".into(),
            name: "Seerr".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("What has been requested and is on its way, and what has just become available, from Seerr, Jellyseerr or Overseerr."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["$server".into(), "image.tmdb.org".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![
                // Landscape tiles carry a second line, which says where each request stands.
                RowSpec { id: "requested".into(), title: t!("Requested on Seerr"), style: RowStyle::Landscape },
                RowSpec { id: "available".into(), title: t!("Now available on Seerr"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:5055")), default: None, ..Default::default() },
                SettingSpec {
                    key: "api_key".into(),
                    label: t!("API key"),
                    kind: SettingKind::Password,
                    required: true,
                    // Translators: "Settings, General" is where the key is in Seerr's own menus. The phone companion is Lounge's page on a phone.
                    help: Some(t!("In Seerr, Jellyseerr or Overseerr under Settings, General. It is easiest pasted from the phone companion.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "requests".into(),
                    label: t!("Request titles from the TV"),
                    kind: SettingKind::Toggle,
                    required: false,
                    // Translators: the API key acts as Seerr's administrator, whose requests need no approval.
                    help: Some(t!("Anyone at the TV can then ask the server for a film or show, and Seerr approves it at once as the administrator's own request.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
            ],
            homepage: Some("https://docs.seerr.dev".into()),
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
        let s = Session::connect()?;
        let to_come: Page = s.get_json(&format!("/api/v1/request?take={TAKE}&filter=unavailable&sort=added"))?;
        let arrived: Page = s.get_json(&format!("/api/v1/request?take={TAKE}&filter=available&sort=modified"))?;
        let to_come: Vec<Request> = to_come.results.into_iter().filter(|r| r.status != DECLINED).collect();
        let arrived: Vec<Request> = arrived.results.into_iter().filter(|r| r.status != DECLINED && recent(r, ctx.now_ms)).collect();

        let mut titles = Titles::load();
        let mut asked = HashSet::new();
        let mut again = 0;
        for r in to_come.iter().chain(&arrived) {
            let Some(key) = r.media.key() else { continue };
            let known = titles.0.get(&key);
            if known.is_some_and(|t| !t.stale(ctx.now_ms)) || !asked.insert(key.clone()) {
                continue;
            }
            if known.is_some() {
                if again == LOOK_AGAIN {
                    continue;
                }
                again += 1;
            }
            match s.title(&r.media, ctx.now_ms) {
                Ok(Some(title)) => {
                    titles.0.insert(key, title);
                }
                // A title Seerr no longer gives keeps what was known, until it is due again.
                Ok(None) => {
                    if let Some(t) = titles.0.get_mut(&key) {
                        t.at = ctx.now_ms;
                    }
                }
                Err(e) if e == sdk::tr(KEY_REFUSED) => return Err(e),
                // What was found so far is kept, and the rest is looked up at the next refresh.
                Err(e) => {
                    sdk::warn!("some titles wait for the next refresh: {e}");
                    break;
                }
            }
        }
        // Only the titles still on show are kept, so the store stays small.
        let shown: HashSet<String> = to_come.iter().chain(&arrived).filter_map(|r| r.media.key()).collect();
        titles.0.retain(|k, _| shown.contains(k));
        titles.save();

        // A name next to each request says something only when more than one person asks.
        let several = to_come.iter().chain(&arrived).filter_map(|r| r.requested_by.as_ref().and_then(|p| p.id)).collect::<HashSet<_>>().len() > 1;
        let mut items = Vec::new();
        // Requests for one title, such as two seasons asked for by two people, share its tile.
        let mut by_title: Vec<(String, Vec<&Request>)> = Vec::new();
        for r in &to_come {
            let Some(key) = r.media.key() else { continue };
            match by_title.iter_mut().find(|(k, _)| *k == key) {
                Some((_, same)) => same.push(r),
                None => by_title.push((key, vec![r])),
            }
        }
        let count = by_title.len() as i32;
        for (i, (key, requests)) in by_title.iter().enumerate() {
            items.extend(titles.0.get(key).map(|t| requested_item(requests, key, t, several, count - i as i32)));
        }
        let count = arrived.len() as i32;
        for (i, r) in arrived.iter().enumerate() {
            items.extend(titles.of(r).map(|(key, t)| available_item(r, &key, t, several, count - i as i32, ctx.now_ms)));
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{} items from {}", items.len(), sdk::redact_url(&s.server));
        Ok(items)
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let s = Session::connect()?;
        let sent = host::now_ms();
        let page: SearchPage = s.get_json(&format!("/api/v1/search?query={}&page=1{}", query_encode(query), language_query('&')))?;
        Ok(found_in(page, sent, limit))
    }

    fn sheet(id: &str) -> Result<Sheet, String> {
        let Some(key) = id.strip_prefix("title:").filter(|k| parse_key(k).is_some()) else {
            sdk::warn!("unknown sheet {id}");
            return Err(sdk::tr(GONE));
        };
        let mut kept = Kept::load();
        let mut found = match kept.get(key) {
            Some(f) => f.clone(),
            None => {
                let f = Session::connect()?.look_up(key)?.ok_or_else(|| sdk::tr(GONE))?;
                kept.put(f.clone());
                kept.save();
                f
            }
        };
        Pressed::load().apply(&mut found, host::now_ms());
        Ok(title_sheet(&found, requests_on()))
    }

    /// Sends a request, which only the second press of a sheet's confirm row does.
    fn resolve(action: &str) -> Result<Action, String> {
        let Some(key) = action.strip_prefix("request:").filter(|k| parse_key(k).is_some()) else {
            sdk::warn!("unknown action {action}");
            return Err(sdk::tr(GONE));
        };
        if !requests_on() {
            return Err(sdk::tr(REQUESTS_OFF));
        }
        let s = Session::connect()?;
        let kept = Kept::load();
        let mut found = match kept.get(key) {
            Some(f) => f.clone(),
            None => s.look_up(key)?.ok_or_else(|| sdk::tr(GONE))?,
        };
        let mut pressed = Pressed::load();
        pressed.apply(&mut found, host::now_ms());
        if !found.can_request() {
            return Ok(Action::default());
        }
        let mut press = Press { key: key.to_string(), status: None, asked: false, blocked: false, at: host::now_ms() };
        let said = match s.ask_for(&found)? {
            Asked::Sent(status) => {
                sdk::info!("requested {key}");
                press.status = Some(if status == APPROVED { PROCESSING } else { MEDIA_PENDING });
                None
            }
            // Seerr already has every part of it, so what it holds now is read once to show.
            Asked::AlreadyThere => {
                press.asked = true;
                press.status = s.look_up(key).ok().flatten().and_then(|f| f.status);
                Some(if found.is_show() { t!("Every season of this show is already there or asked for.") } else { t!("Someone has already asked for this film.") })
            }
            // Said rather than returned as an error, since the row that would show it goes.
            Asked::Blocked => {
                press.blocked = true;
                Some(sdk::tr(BLOCKLISTED))
            }
        };
        pressed.put(press);
        pressed.prune(&kept, host::now_ms());
        pressed.save();
        Ok(Action { say: said, ..Default::default() })
    }
}

sdk::export_plugin!(Seerr);

/// A request's own status: waiting for approval, approved, declined, failed or completed.
const PENDING: i64 = 1;
const APPROVED: i64 = 2;
const DECLINED: i64 = 3;
const FAILED: i64 = 4;
/// The media's status: asked for and waiting for approval, approved and on its way, some of
/// what was asked for arrived, all of it arrived. Unknown is 1, and 6 and 7 mean deleted or
/// blocklisted, which differ between the servers.
const MEDIA_PENDING: i64 = 2;
const PROCESSING: i64 = 3;
const PARTLY_AVAILABLE: i64 = 4;
const AVAILABLE: i64 = 5;

/// Whether the owner lets the TV request from the server. Search only reads, so it needs no leave.
fn requests_on() -> bool {
    host::setting("requests").is_some_and(|v| v == "true")
}

/// A film's or show's key split into its media type and TMDB id.
fn parse_key(key: &str) -> Option<(&str, i64)> {
    let (kind, id) = key.split_once(':')?;
    let id = id.parse().ok().filter(|id| *id > 0)?;
    matches!(kind, "movie" | "tv").then_some((kind, id))
}

/// `text` for a query string, with every byte but letters, digits and `-._~` escaped, as
/// Seerr's own pages send a search.
fn query_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// What sending a request came to.
enum Asked {
    /// Seerr made the request, with this status.
    Sent(i64),
    /// Seerr already has it all, there or asked for.
    AlreadyThere,
    /// The title is on Seerr's blocklist.
    Blocked,
}

struct Session {
    server: String,
    key: String,
}

impl Session {
    fn connect() -> Result<Session, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let server = host::server_setting("server", &t!("server address"))?;
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let key = host::secret("api_key").map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).ok_or_else(|| sdk::not_set(&tc!("inside a sentence", "API key")))?;
        Ok(Session { server, key })
    }

    fn request(&self, path: &str) -> HttpRequest {
        HttpRequest::get(format!("{}{path}", self.server)).header("X-Api-Key", &self.key).header("Accept", "application/json")
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_from(SERVICE, &self.server, &self.request(path))?;
        match r.status {
            401 | 403 => return Err(sdk::tr(KEY_REFUSED)),
            404 => return Err(sdk::wrong_server(SERVICE, &self.server)),
            _ if !r.ok() => {
                sdk::warn!("HTTP {} for {path}", r.status);
                return Err(sdk::answered_error(SERVICE, &self.server, r.status));
            }
            _ => {}
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable(SERVICE, &self.server)
        })
    }

    /// A film's or show's title and artwork, or nothing when Seerr no longer knows it.
    fn title(&self, media: &Media, now_ms: i64) -> Result<Option<Title>, String> {
        let Some(id) = media.tmdb_id else { return Ok(None) };
        // Seerr answers 500 for a title TMDB fails on, so any status is no title this time.
        Ok(self.details(if media.media_type == "tv" { "tv" } else { "movie" }, id)?.ok().and_then(|d| d.title(now_ms)))
    }

    /// A film or show as a search result would give it, with where it stands now.
    fn look_up(&self, key: &str) -> Result<Option<Found>, String> {
        let Some((kind, id)) = parse_key(key) else { return Ok(None) };
        let d = match self.details(kind, id)? {
            Ok(d) => d,
            Err(404) => return Ok(None),
            Err(status) => return Err(sdk::answered_error(SERVICE, &self.server, status)),
        };
        let status = d.media_info.as_ref().and_then(|m| m.status);
        Ok(d.title(0).map(|t| Found { key: key.to_string(), name: t.name, year: t.year, poster: t.poster, backdrop: t.backdrop, status, asked: false, blocked: false, at: host::now_ms() }))
    }

    /// Seerr's page on a film or show, or the status of an answer that is not one.
    fn details(&self, kind: &str, id: i64) -> Result<Result<Details, u16>, String> {
        let path = format!("/api/v1/{kind}/{id}{}", language_query('?'));
        let r = sdk::fetch_from(SERVICE, &self.server, &self.request(&path))?;
        if !r.ok() {
            sdk::warn!("HTTP {} for {path}", r.status);
            return if matches!(r.status, 401 | 403) { Err(sdk::tr(KEY_REFUSED)) } else { Ok(Err(r.status)) };
        }
        serde_json::from_str(&r.body).map(Ok).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable(SERVICE, &self.server)
        })
    }

    /// Asks Seerr for a whole film, or for every season of a show. A refusal comes back as a
    /// sentence that says what the server said, and nothing is sent again.
    fn ask_for(&self, found: &Found) -> Result<Asked, String> {
        let Some((kind, id)) = parse_key(&found.key) else { return Err(sdk::tr(GONE)) };
        let body = if kind == "tv" {
            serde_json::json!({ "mediaType": "tv", "mediaId": id, "seasons": "all", "is4k": false })
        } else {
            serde_json::json!({ "mediaType": "movie", "mediaId": id, "is4k": false })
        };
        let path = "/api/v1/request";
        let request = HttpRequest { method: "POST".into(), body: Some(body.to_string()), ..self.request(path) }.header("Content-Type", "application/json");
        let r = sdk::fetch_from(SERVICE, &self.server, &request)?;
        let said = serde_json::from_str::<Refusal>(&r.body).ok().and_then(|f| f.message).unwrap_or_default();
        match r.status {
            201 => {
                let made: Made = serde_json::from_str(&r.body).unwrap_or_default();
                Ok(Asked::Sent(made.status))
            }
            // 202 is Seerr's answer when no season of a show is left to ask for.
            202 | 409 => {
                sdk::info!("HTTP {} for POST {path}: {said}", r.status);
                Ok(Asked::AlreadyThere)
            }
            403 if !said.is_empty() => {
                sdk::warn!("HTTP 403 for POST {path}: {said}");
                let lower = said.to_ascii_lowercase();
                if lower.contains("blacklist") || lower.contains("blocklist") {
                    return Ok(Asked::Blocked);
                }
                Err(refused(&lower))
            }
            401 | 403 => Err(sdk::tr(KEY_REFUSED)),
            404 => Err(sdk::wrong_server(SERVICE, &self.server)),
            status if !r.ok() => {
                sdk::warn!("HTTP {status} for POST {path}: {said}");
                Err(sdk::answered_error(SERVICE, &self.server, status))
            }
            status => {
                sdk::warn!("HTTP {status} for POST {path}: {said}");
                Ok(Asked::Sent(PENDING))
            }
        }
    }
}

/// What a person can do about a request Seerr refused, from the reason it gave in lower case.
fn refused(said: &str) -> String {
    if said.contains("csrf") {
        // Translators: "Enable CSRF Protection" is the setting as Seerr's own menus name it, under "Settings, Network", or "Settings, General" on servers without a Network page. Use the names Seerr shows in your language.
        t!("Seerr refuses requests from the TV while \"Enable CSRF Protection\" is on. Turn it off under Settings, Network, or Settings, General where there is no Network.")
    } else if said.contains("quota") {
        t!("Seerr's limit on requests has been reached. Raise it under Users in Seerr, or try again later.")
    } else {
        t!("The Seerr user behind the API key may not request this. Allow it under Users in Seerr.")
    }
}

/// The tile of a title asked for in one or more requests. A request waiting for approval speaks
/// for it, else the one furthest along; it names every season asked for and everyone who asked.
fn requested_item(requests: &[&Request], key: &str, t: &Title, several: bool, weight: i32) -> Item {
    let r = requests.iter().find(|r| r.status == PENDING).or_else(|| requests.iter().find(|r| r.status != FAILED)).unwrap_or(&requests[0]);
    let seasons = seasons_text(requests);
    let state = r.state(seasons.is_none());
    let words = [seasons, Some(state), several.then(|| requesters(requests)).flatten()];
    Item {
        id: format!("requested:{key}"),
        kind: ItemKind::Program,
        title: t.name.clone(),
        subtitle: Some(sentence(words)),
        poster: t.poster.as_ref().map(|p| format!("{IMAGES}/w500{p}")),
        thumbnail: t.backdrop.as_ref().map(|b| format!("{IMAGES}/w1280{b}")),
        row: Some("requested".into()),
        weight,
        action: search(&t.name),
        ..Default::default()
    }
}

/// Something that has arrived, dated by when it did so the New badge shows for a week.
fn available_item(r: &Request, key: &str, t: &Title, several: bool, weight: i32, now_ms: i64) -> Item {
    let arrived = r.arrived_ms();
    let words = [t.year.clone(), several.then(|| r.requester(t.year.is_none())).flatten()];
    Item {
        id: format!("available:{key}"),
        kind: ItemKind::Program,
        title: t.name.clone(),
        subtitle: Some(sentence(words)).filter(|s| !s.is_empty()),
        added_ms: arrived,
        is_new: sdk::new_this_week(arrived, now_ms),
        poster: t.poster.as_ref().map(|p| format!("{IMAGES}/w500{p}")),
        thumbnail: t.backdrop.as_ref().map(|b| format!("{IMAGES}/w1280{b}")),
        row: Some("available".into()),
        weight,
        action: search(&t.name),
        ..Default::default()
    }
}

/// Lounge's own search for the title, which finds it in whichever app or plugin has it.
fn search(title: &str) -> Action {
    Action { search: Some(title.to_string()), title: Some(title.to_string()), ..Default::default() }
}

/// Facts joined with commas. Each is already worded for its place in the line.
fn sentence<const N: usize>(words: [Option<String>; N]) -> String {
    words.into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The seasons asked for across a show's requests, which start the tile's second line.
fn seasons_text(requests: &[&Request]) -> Option<String> {
    let seasons: BTreeSet<i64> = requests.iter().flat_map(|r| r.seasons.iter().map(|s| s.season_number)).collect();
    match seasons.len() {
        0 => None,
        // Translators: the one season of a show that was requested, by its number.
        1 => Some(t!("Season {number}", number = seasons.first().copied().unwrap_or_default())),
        // Translators: how many seasons of a show were requested, always two or more.
        n => Some(tn!(n, "{n} season", "{n} seasons")),
    }
}

/// Everyone who asked for a title, after a comma.
fn requesters(requests: &[&Request]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for name in requests.iter().filter_map(|r| r.requested_by.as_ref()?.display_name.as_deref()).map(str::trim).filter(|n| !n.is_empty()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    // Translators: after a comma, as in "2008, requested by sam". {name} may be several names, as in "sam and alex".
    (!names.is_empty()).then(|| t!("requested by {name}", name = sdk::words::list(&names)))
}

/// The films and shows in a search's answer, up to `limit`, kept for their sheets. They are
/// dated when the search was sent, so a press made while it waited stays newer.
fn found_in(page: SearchPage, sent_ms: i64, limit: u32) -> Vec<Item> {
    let titles = Titles::load();
    let found: Vec<Found> = page.results.into_iter().filter_map(|v| serde_json::from_value::<Hit>(v).ok()).filter_map(|h| h.found(&titles, sent_ms)).take(limit.clamp(1, 20) as usize).collect();
    if !found.is_empty() {
        let mut kept = Kept::load();
        for f in found.iter().rev() {
            kept.put(f.clone());
        }
        kept.save();
    }
    found.iter().map(found_item).collect()
}

/// A search result, which opens the title's sheet.
fn found_item(f: &Found) -> Item {
    let words = [f.year.clone(), f.standing(f.year.is_none())];
    Item {
        id: format!("found:{}", f.key),
        kind: ItemKind::Program,
        title: f.name.clone(),
        subtitle: Some(sentence(words)).filter(|s| !s.is_empty()),
        year: f.year.as_deref().and_then(|y| y.parse().ok()),
        poster: f.poster.as_ref().map(|p| format!("{IMAGES}/w500{p}")),
        thumbnail: f.backdrop.as_ref().map(|b| format!("{IMAGES}/w1280{b}")),
        action: Action::sheet(format!("title:{}", f.key)),
        ..Default::default()
    }
}

/// A title's sheet: where it stands on the server and, while it can be asked for, a row that
/// asks for it on a second press, or a pointer to the setting while requesting is off.
fn title_sheet(f: &Found, requests: bool) -> Sheet {
    let standing = match f.standing(true) {
        Some(words) => Some(words),
        // Translators: the state of a film or show on the Seerr server, on a line of its own.
        None if f.asked => Some(t!("Already requested")),
        // Deleted or blocklisted, which the servers number differently, so nothing is said.
        None if matches!(f.status, Some(6 | 7)) || f.blocked => None,
        // Translators: the state of a film or show on the Seerr server, on a line of its own.
        None => Some(t!("Not requested yet")),
    };
    let mut rows: Vec<SheetRow> = standing.map(|words| SheetRow::text("standing", words)).into_iter().collect();
    let mut footnote = None;
    if f.blocked {
        footnote = Some(sdk::tr(BLOCKLISTED));
    } else if f.can_request() && !requests {
        footnote = Some(sdk::tr(REQUESTS_OFF));
    } else if f.can_request() {
        let resolve = format!("request:{}", f.key);
        rows.push(if f.is_show() {
            // Translators: a button, and the question its first press asks. A show is requested with all its seasons.
            SheetRow::confirm("request", t!("Request this show"), t!("Yes, request every season"), resolve)
        } else {
            // Translators: a button, and the question its first press asks.
            SheetRow::confirm("request", t!("Request this film"), t!("Yes, request this film"), resolve)
        });
    }
    Sheet { title: f.name.clone(), subtitle: f.year.clone(), footnote, rows }
}

/// The query that asks for a title in the language in use, after `lead`. Unasked, Seerr
/// answers in its own.
fn language_query(lead: char) -> String {
    match sdk::words::language().as_str() {
        sdk::words::SOURCE => String::new(),
        tag => format!("{lead}language={tag}"),
    }
}

/// Where the titles are kept. Each language keeps its own, since a title is named in each.
fn titles_key() -> String {
    match sdk::words::language().as_str() {
        sdk::words::SOURCE => TITLES_KEY.to_string(),
        tag => format!("{TITLES_KEY}:{tag}"),
    }
}

/// Whether a request that has arrived did so within the last month.
fn recent(r: &Request, now_ms: i64) -> bool {
    r.arrived_ms().is_none_or(|at| now_ms - at <= AVAILABLE_FOR_MS)
}

#[derive(Deserialize, Default)]
struct Page {
    #[serde(default)]
    results: Vec<Request>,
}

#[derive(Deserialize, Default, Clone)]
pub struct Request {
    #[serde(default)]
    status: i64,
    #[serde(default)]
    media: Media,
    #[serde(rename = "requestedBy")]
    requested_by: Option<Person>,
    #[serde(default)]
    seasons: Vec<Season>,
    #[serde(rename = "is4k", default)]
    is_4k: bool,
}

impl Request {
    /// Where the request stands, in a few words, worded to start the tile's second line when
    /// `first` and to follow a comma otherwise.
    fn state(&self, first: bool) -> String {
        let (status, downloads) = if self.is_4k { (self.media.status_4k, &self.media.download_status_4k) } else { (self.media.status, &self.media.download_status) };
        let size: f64 = downloads.iter().map(|d| d.size).filter(|s| s.is_finite() && *s > 0.0).sum();
        let left: f64 = downloads.iter().map(|d| d.size_left).filter(|s| s.is_finite() && *s >= 0.0).sum();
        let percent = if size > 0.0 { (((size - left.min(size)) / size) * 100.0).round() as i64 } else { 0 };
        match (self.status, first) {
            // Translators: the state of a request for a film or a show, at the start of the line under its title.
            (PENDING, true) => t!("Waiting for approval"),
            // Translators: the same state after a comma, as in "Season 1, waiting for approval".
            (PENDING, false) => t!("waiting for approval"),
            (FAILED, true) => t!("The request failed"),
            // Translators: after a comma, as in "Season 1, the request failed".
            (FAILED, false) => t!("the request failed"),
            // Translators: {percent} is how much of the download is done, as in "Downloading, 40%".
            (_, true) if size > 0.0 => t!("Downloading, {percent}%", percent = percent),
            // Translators: after a comma, as in "2 seasons, downloading, 40%".
            (_, false) if size > 0.0 => t!("downloading, {percent}%", percent = percent),
            // Translators: some of the episodes or seasons asked for have arrived.
            (_, true) if status == Some(PARTLY_AVAILABLE) => t!("Partly available"),
            // Translators: after a comma, as in "2 seasons, partly available".
            (_, false) if status == Some(PARTLY_AVAILABLE) => t!("partly available"),
            // Translators: the request is approved and what was asked for has not arrived yet.
            (_, true) => t!("On its way"),
            // Translators: after a comma, as in "Season 1, on its way".
            (_, false) => t!("on its way"),
        }
    }

    /// Who asked, worded to start the line when `first` and to follow a comma otherwise.
    fn requester(&self, first: bool) -> Option<String> {
        let name = self.requested_by.as_ref()?.display_name.as_ref().filter(|n| !n.trim().is_empty())?.trim();
        Some(if first {
            // Translators: {name} is the Seerr user who asked for the film or show.
            t!("Requested by {name}", name = name)
        } else {
            // Translators: after a comma, as in "2008, requested by sam". {name} may be several names, as in "sam and alex".
            t!("requested by {name}", name = name)
        })
    }

    /// When the media arrived. Seerr can write `mediaAddedAt` when the request is made, so the
    /// later of it and the media's last change is taken.
    fn arrived_ms(&self) -> Option<i64> {
        let added = self.media.media_added_at.as_deref().and_then(parse_iso8601);
        let changed = self.media.updated_at.as_deref().and_then(parse_iso8601);
        added.max(changed)
    }
}

#[derive(Deserialize, Default, Clone)]
struct Media {
    #[serde(rename = "tmdbId")]
    tmdb_id: Option<i64>,
    #[serde(rename = "mediaType", default)]
    media_type: String,
    status: Option<i64>,
    #[serde(rename = "status4k")]
    status_4k: Option<i64>,
    #[serde(rename = "mediaAddedAt")]
    media_added_at: Option<String>,
    #[serde(rename = "updatedAt")]
    updated_at: Option<String>,
    #[serde(rename = "downloadStatus", default)]
    download_status: Vec<Download>,
    #[serde(rename = "downloadStatus4k", default)]
    download_status_4k: Vec<Download>,
}

impl Media {
    /// The key a film or show is known by here, which two requests for it share.
    fn key(&self) -> Option<String> {
        self.tmdb_id.map(|id| format!("{}:{id}", if self.media_type == "tv" { "tv" } else { "movie" }))
    }
}

#[derive(Deserialize, Default, Clone)]
struct Download {
    #[serde(default)]
    size: f64,
    #[serde(rename = "sizeLeft", default)]
    size_left: f64,
}

#[derive(Deserialize, Default, Clone)]
struct Person {
    id: Option<i64>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
struct Season {
    #[serde(rename = "seasonNumber", default)]
    season_number: i64,
}

#[derive(Deserialize)]
struct Details {
    title: Option<String>,
    name: Option<String>,
    #[serde(rename = "posterPath")]
    poster_path: Option<String>,
    #[serde(rename = "backdropPath")]
    backdrop_path: Option<String>,
    #[serde(rename = "releaseDate")]
    release_date: Option<String>,
    #[serde(rename = "firstAirDate")]
    first_air_date: Option<String>,
    #[serde(rename = "mediaInfo")]
    media_info: Option<MediaInfo>,
}

impl Details {
    fn title(self, now_ms: i64) -> Option<Title> {
        self.title.or(self.name).filter(|t| !t.is_empty()).map(|t| Title {
            name: t,
            poster: self.poster_path.filter(|p| p.starts_with('/')),
            backdrop: self.backdrop_path.filter(|p| p.starts_with('/')),
            year: year_of(self.release_date.or(self.first_air_date)),
            at: now_ms,
        })
    }
}

/// The year a date such as "2008-04-10" starts with.
fn year_of(date: Option<String>) -> Option<String> {
    date?.get(..4).filter(|y| y.bytes().all(|b| b.is_ascii_digit())).map(str::to_string)
}

/// What Seerr holds of a film or show. Its status is for the plain request, not the 4K one.
#[derive(Deserialize, Default, Clone)]
struct MediaInfo {
    status: Option<i64>,
}

#[derive(Deserialize, Default)]
struct SearchPage {
    /// Films, shows and people, each read on its own so one odd entry costs only itself.
    #[serde(default)]
    results: Vec<serde_json::Value>,
}

/// One search result. A person or a collection has no media type of film or show.
#[derive(Deserialize, Default)]
struct Hit {
    id: Option<i64>,
    #[serde(rename = "mediaType", default)]
    media_type: String,
    title: Option<String>,
    name: Option<String>,
    #[serde(rename = "posterPath")]
    poster_path: Option<String>,
    #[serde(rename = "backdropPath")]
    backdrop_path: Option<String>,
    #[serde(rename = "releaseDate")]
    release_date: Option<String>,
    #[serde(rename = "firstAirDate")]
    first_air_date: Option<String>,
    #[serde(rename = "mediaInfo")]
    media_info: Option<MediaInfo>,
}

impl Hit {
    /// The result as a film or show, named and pictured as the refresh shows it when it does.
    fn found(self, titles: &Titles, at: i64) -> Option<Found> {
        if !matches!(self.media_type.as_str(), "movie" | "tv") {
            return None;
        }
        let key = format!("{}:{}", self.media_type, self.id?);
        let status = self.media_info.and_then(|m| m.status);
        if let Some(t) = titles.0.get(&key) {
            return Some(Found { key, name: t.name.clone(), year: t.year.clone(), poster: t.poster.clone(), backdrop: t.backdrop.clone(), status, asked: false, blocked: false, at });
        }
        let name = self.title.or(self.name).filter(|n| !n.trim().is_empty())?;
        Some(Found {
            key,
            name,
            year: year_of(self.release_date.or(self.first_air_date)),
            poster: self.poster_path.filter(|p| p.starts_with('/')),
            backdrop: self.backdrop_path.filter(|p| p.starts_with('/')),
            status,
            asked: false,
            blocked: false,
            at,
        })
    }
}

/// A film or show found by a search, kept for its sheet.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Found {
    /// The media type and TMDB id, as [`Media::key`] gives them.
    key: String,
    name: String,
    year: Option<String>,
    poster: Option<String>,
    backdrop: Option<String>,
    /// The media's status on the server, or nothing when nobody has asked for it.
    status: Option<i64>,
    /// Whether Seerr said there is nothing of it left to ask for, as a press learned.
    #[serde(default)]
    asked: bool,
    /// Whether Seerr refused it as blocklisted, as a press learned.
    #[serde(default)]
    blocked: bool,
    /// When the server said where it stands.
    #[serde(default)]
    at: i64,
}

impl Found {
    fn is_show(&self) -> bool {
        self.key.starts_with("tv:")
    }

    /// Whether a request would ask for something: a title nobody has asked for, or a show
    /// with seasons still missing.
    fn can_request(&self) -> bool {
        !self.asked && !self.blocked && (!matches!(self.status, Some(MEDIA_PENDING | PROCESSING | PARTLY_AVAILABLE | AVAILABLE)) || (self.status == Some(PARTLY_AVAILABLE) && self.is_show()))
    }

    /// Where it stands on the server, worded to start a line when `first` and to follow a comma
    /// otherwise, or nothing when nobody has asked for it.
    fn standing(&self, first: bool) -> Option<String> {
        Some(match (self.status?, first) {
            (MEDIA_PENDING, true) => t!("Waiting for approval"),
            (MEDIA_PENDING, false) => t!("waiting for approval"),
            (PROCESSING, true) => t!("On its way"),
            (PROCESSING, false) => t!("on its way"),
            (PARTLY_AVAILABLE, true) => t!("Partly available"),
            (PARTLY_AVAILABLE, false) => t!("partly available"),
            // Translators: the film or show is on the server, ready to watch.
            (AVAILABLE, true) => t!("Available to watch"),
            // Translators: after a comma, as in "2008, available to watch".
            (AVAILABLE, false) => t!("available to watch"),
            _ => return None,
        })
    }
}

/// The search results kept for their sheets, newest first.
struct Kept(Vec<Found>);

impl Kept {
    fn load() -> Kept {
        Kept(host::kv_get(FOUND_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default())
    }

    fn save(&self) {
        host::kv_set(FOUND_KEY, serde_json::to_string(&self.0).unwrap_or_default().as_bytes());
    }

    fn get(&self, key: &str) -> Option<&Found> {
        self.0.iter().find(|f| f.key == key)
    }

    /// Keeps `found` first, in place of what was kept of it before.
    fn put(&mut self, found: Found) {
        self.0.retain(|f| f.key != found.key);
        self.0.insert(0, found);
        self.0.truncate(FOUND_KEPT);
    }
}

/// What one press learned about a title.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Press {
    key: String,
    /// Where it stands after the press, when that is known.
    status: Option<i64>,
    asked: bool,
    blocked: bool,
    at: i64,
}

/// What presses learned, newest first. Kept apart from the search results, so a search
/// running at the same time cannot put an older copy back over it.
struct Pressed(Vec<Press>);

impl Pressed {
    fn load() -> Pressed {
        Pressed(host::kv_get(PRESSED_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default())
    }

    fn save(&self) {
        host::kv_set(PRESSED_KEY, serde_json::to_string(&self.0).unwrap_or_default().as_bytes());
    }

    fn put(&mut self, press: Press) {
        self.0.retain(|p| p.key != press.key);
        self.0.insert(0, press);
        self.0.truncate(FOUND_KEPT);
    }

    /// `found` as the last press left it, while that press is newer than what search said of it.
    fn apply(&self, found: &mut Found, now_ms: i64) {
        let Some(p) = self.0.iter().find(|p| p.key == found.key && p.at >= found.at && !ahead(p.at, now_ms)) else { return };
        found.asked = p.asked;
        found.blocked = p.blocked;
        if p.status.is_some() || p.asked {
            found.status = p.status;
        }
    }

    /// Lets go of what a newer search result has replaced, and of anything a day old.
    fn prune(&mut self, kept: &Kept, now_ms: i64) {
        self.0.retain(|p| now_ms - p.at <= DAY_MS && !ahead(p.at, now_ms) && kept.get(&p.key).is_none_or(|f| p.at >= f.at));
    }
}

/// Whether a press is dated more than a day ahead, by a clock that has since been put right.
fn ahead(at: i64, now_ms: i64) -> bool {
    at - now_ms > DAY_MS
}

/// The request Seerr made.
#[derive(Deserialize, Default)]
struct Made {
    #[serde(default)]
    status: i64,
}

/// Seerr's reason for an answer that is not a request made.
#[derive(Deserialize)]
struct Refusal {
    message: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Title {
    name: String,
    poster: Option<String>,
    backdrop: Option<String>,
    year: Option<String>,
    /// When it was looked up.
    #[serde(default)]
    at: i64,
}

impl Title {
    /// Whether to look it up again: a week on, or a day on while it still has no poster, as a
    /// title asked for before its release often lacks one.
    fn stale(&self, now_ms: i64) -> bool {
        let age = now_ms - self.at;
        age > 7 * DAY_MS || (self.poster.is_none() && age > DAY_MS)
    }
}

/// The titles looked up so far, kept between refreshes so each is asked for once.
struct Titles(HashMap<String, Title>);

impl Titles {
    fn load() -> Titles {
        Titles(host::kv_get(&titles_key()).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default())
    }

    fn save(&self) {
        host::kv_set(&titles_key(), serde_json::to_string(&self.0).unwrap_or_default().as_bytes());
    }

    fn of(&self, r: &Request) -> Option<(String, &Title)> {
        let key = r.media.key()?;
        let title = self.0.get(&key)?;
        Some((key, title))
    }
}

#[cfg(test)]
mod tests;
