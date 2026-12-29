//! Stremio: what you paused, what is up next and the library of your Stremio account, read from
//! Stremio's own API, with episode names and pictures filled in from Cinemeta. Items open on
//! their page in the Stremio app; search asks Cinemeta, so a title found here opens there too.
//! Sign-in is a code entered on the phone at link.stremio.com, or an email and password.

use lounge_plugin_sdk::{self as sdk, host, mark, parse_iso8601, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec, Told};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::{BTreeMap, HashMap, HashSet};

pub struct Stremio;

const API: &str = "https://api.strem.io/api";
const LINK_API: &str = "https://link.stremio.com/api/v2";
const CINEMETA: &str = "https://v3-cinemeta.strem.io";
const APP_PACKAGE: &str = "com.stremio.one";
const KEY_KEY: &str = "auth_key";
const OWNER_KEY: &str = "auth_for";
const LINK_KEY: &str = "link_code";
const META_KEY: &str = "meta_v2";
const NEW_EPISODES_KEY: &str = "new_episodes";
/// The episode each show's new-episode tile last showed. Only a refresh writes it.
const NEW_SHOWN_KEY: &str = "new_shown";
/// The episode each show was marked as watched through in Lounge. Only `told` writes it.
const NEW_SEEN_KEY: &str = "new_seen";
/// The parts of the library the home shows, as they were last read.
const LIBRARY_KEY: &str = "library_kept";
/// Marks of the library items already read, eight bytes each, over as many keys as they need.
const SEEN_KEY: &str = "library_seen";
/// Most marks under one key, and most keys of them.
const SEEN_IN_A_KEY: usize = 32_000;
const SEEN_KEYS: usize = 8;
/// How many library items are asked for at once, and the most such requests in one refresh.
/// What is left of a longer library is read by the refreshes after it.
const READ_AT_ONCE: usize = 1_000;
const MOST_READS: usize = 30;
const RESUME_ITEMS: usize = 24;
const LIBRARY_ITEMS: usize = 60;
/// Most shows asked about for new episodes, Stremio's own number.
const NEW_EPISODE_SHOWS: usize = 100;
/// Most episodes kept for each show between answers about new episodes.
const NEW_EPISODES_KEPT: usize = 5;
/// How long the last answer about new episodes serves; Stremio asks about as often.
const NEW_EPISODES_EVERY_MS: i64 = 6 * 3_600_000;
/// How long a sign-in code is shown before a new one is made.
const LINK_CODE_MS: i64 = 30 * 60_000;
/// Most Cinemeta lookups in one refresh; the rest come with the next, from the cache onwards.
const LOOKUPS: usize = 20;
/// The key-value store takes 256 KB a key; the cache stays well under it.
const CACHE_BYTES: usize = 200 * 1024;
/// The owner of a sign-in made with a code rather than an email.
const LINKED: &str = "link";
const REJECTED: &str = mark!("Stremio rejected the email or password. Check them in the plugin's settings.");
// Translators: "Refresh now" is the button on the plugin's page on the TV.
const SIGNED_OUT: &str = mark!("Stremio no longer knows this sign-in. Press Refresh now to sign in again.");

impl sdk::Plugin for Stremio {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.stremio".into(),
            name: "Stremio".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, new episodes and your library from your Stremio account, opened in Stremio."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["api.strem.io".into(), "link.stremio.com".into(), "v3-cinemeta.strem.io".into(), "*".into()],
            refresh_minutes: 15,
            refresh_seconds: 0,
            rows: vec![RowSpec { id: "library".into(), title: t!("Library on Stremio"), style: RowStyle::Poster }],
            settings: vec![
                SettingSpec {
                    key: "email".into(),
                    label: t!("Email"),
                    kind: SettingKind::Text,
                    required: false,
                    // Translators: "both" are the email and the password, the two settings this sits between.
                    help: Some(t!("Leave both empty to sign in with a code on your phone instead; this page shows the code. Accounts made with Facebook or Apple have no password, so they sign in that way.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: false, help: Some(t!("Only with an email above.")), default: None, ..Default::default() },
                SettingSpec {
                    key: "new_episodes".into(),
                    label: t!("New episodes"),
                    kind: SettingKind::Toggle,
                    required: false,
                    // Translators: "Continue watching" is the row on Lounge's home screen.
                    help: Some(t!("A show in your library with an episode out since you last watched it joins Continue watching as up next.")),
                    default: Some("true".into()),
                    ..Default::default()
                },
                SettingSpec { key: "library".into(), label: t!("Library row"), kind: SettingKind::Toggle, required: false, help: Some(t!("The movies and shows in your Stremio library, most recently watched first.")), default: Some("true".into()), ..Default::default() },
            ],
            homepage: Some("https://www.stremio.com".into()),
            self_signed_servers: false,
            for_apps: vec![APP_PACKAGE.into()],
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            told: true,
            // The sign-in, the library read with it, and the new episodes found and marked under it.
            sign_in_keys: [KEY_KEY, OWNER_KEY, LIBRARY_KEY, NEW_EPISODES_KEY, NEW_SHOWN_KEY, NEW_SEEN_KEY].into_iter().map(String::from).chain((0..SEEN_KEYS).map(seen_key)).collect(),
            ..Default::default()
        }
    }

    /// A new-episode tile marked as watched is noted here only, so the next refresh moves on
    /// to the episode after it. Nothing is sent to Stremio.
    fn told(told: &[Told]) -> Result<(), String> {
        let shown: BTreeMap<String, Seen> = kv_json(NEW_SHOWN_KEY).unwrap_or_default();
        let mut seen: BTreeMap<String, Seen> = kv_json(NEW_SEEN_KEY).unwrap_or_default();
        let mut noted = false;
        for done in told.iter().filter(|done| done.what == Deed::Watched) {
            let Some(show) = done.item.strip_prefix("new:") else { continue };
            let Some(episode) = shown.get(show) else {
                sdk::info!("{} was marked, but no refresh has shown it since", done.item);
                continue;
            };
            // A bare time would stand for every episode of that release.
            if episode.video.is_empty() {
                sdk::info!("{} was marked, but the episode it showed is not known; it is noted once a refresh has run", done.item);
                continue;
            }
            if seen.get(show).is_none_or(|was| was.place() < episode.place()) {
                seen.insert(show.to_string(), episode.clone());
            }
            noted = true;
        }
        if noted {
            while seen.len() > NEW_EPISODE_SHOWS {
                let Some(oldest) = seen.iter().min_by(|(_, a), (_, b)| a.place().cmp(&b.place())).map(|(id, _)| id.clone()) else { break };
                seen.remove(&oldest);
            }
            host::kv_set(NEW_SEEN_KEY, serde_json::to_string(&seen).unwrap_or_default().as_bytes());
        }
        Ok(())
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let (library, total) = read_library(ctx.now_ms)?;
        let mut meta = MetaCache::load();
        let mut items = Vec::new();

        let mut watching = library.leading(List::Watching);
        watching.truncate(RESUME_ITEMS);
        let mut lookups = 0;
        for it in &watching {
            let video = it.video_id().filter(|_| it.kind == "series");
            if lookups < LOOKUPS && meta.needs(&it.id, video) {
                lookups += meta.fetch(&it.kind, &it.id, video);
            }
            items.push(resume_item(it, &meta));
        }
        meta.keep(watching.iter().map(|it| it.id.as_str()));
        meta.save();

        let mut fresh = 0;
        if host::setting("new_episodes").map(|v| v != "false").unwrap_or(true) {
            let mut shows: Vec<&LibraryItem> = library.leading(List::Shows).into_iter().filter(|it| !watching.iter().any(|w| w.id == it.id)).collect();
            shows.truncate(NEW_EPISODE_SHOWS);
            let seen: BTreeMap<String, Seen> = kv_json(NEW_SEEN_KEY).unwrap_or_default();
            match NewEpisodes::for_shows(&shows, &seen, ctx.now_ms) {
                Ok(latest) => {
                    let mut shown = BTreeMap::new();
                    for it in &shows {
                        if let Some((item, video)) = latest.item_for(it, &seen, ctx.now_ms) {
                            shown.insert(it.id.clone(), Seen::of(video));
                            items.push(item);
                            fresh += 1;
                        }
                    }
                    host::kv_set(NEW_SHOWN_KEY, serde_json::to_string(&shown).unwrap_or_default().as_bytes());
                }
                // What is already gathered is worth more than the new episodes that did not come.
                Err(e) => sdk::warn!("new episodes: {e}"),
            }
        }

        let mut listed = 0;
        if host::setting("library").map(|v| v != "false").unwrap_or(true) {
            let mut saved = library.leading(List::Saved);
            saved.truncate(LIBRARY_ITEMS);
            let count = saved.len() as i32;
            for (i, it) in saved.iter().enumerate() {
                items.push(library_item(it, count - i as i32));
                listed += 1;
            }
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{total} items in the library, {} to continue, {fresh} with a new episode, {listed} listed", watching.len());
        Ok(items)
    }

    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        cinemeta_search(query, limit as usize, &|m| open(&m.kind, &m.id, None, &m.name))
    }
}

sdk::export_plugin!(Stremio);

// ---------------------------------------------------------------------------
// Stremio's API: one sign-in, then the library items that changed
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ApiAnswer<T> {
    result: Option<T>,
    error: Option<ApiError>,
}

#[derive(Deserialize, Debug)]
struct ApiError {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct AuthResult {
    #[serde(rename = "authKey")]
    auth_key: String,
}

#[derive(Deserialize)]
struct LinkCode {
    code: String,
}

#[derive(Serialize, Deserialize)]
struct PendingLink {
    code: String,
    expires_ms: i64,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct LibraryItem {
    #[serde(rename = "_id", default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub removed: bool,
    #[serde(default)]
    pub temp: bool,
    #[serde(rename = "_ctime", default)]
    pub ctime: Option<String>,
    #[serde(rename = "_mtime", default)]
    pub mtime: Option<String>,
    #[serde(default)]
    pub state: State,
    #[serde(rename = "behaviorHints", default)]
    pub hints: Hints,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct State {
    #[serde(rename = "lastWatched", default)]
    pub last_watched: Option<String>,
    #[serde(rename = "timeOffset", default)]
    pub time_offset: u64,
    #[serde(default)]
    pub duration: u64,
    #[serde(default)]
    pub video_id: Option<String>,
    #[serde(rename = "noNotif", default)]
    pub no_notif: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Hints {
    #[serde(rename = "isLive", default)]
    pub is_live: bool,
    #[serde(rename = "defaultVideoId", default)]
    pub default_video_id: Option<String>,
}

impl LibraryItem {
    /// Stremio's own rule for its Continue watching row, less live channels, which have no
    /// position to come back to.
    fn in_continue_watching(&self) -> bool {
        self.kind != "other" && (!self.removed || self.temp) && self.state.time_offset > 0 && !self.is_live()
    }

    /// Stremio moves a show to its next episode with a position of 1 ms: not started yet.
    fn is_up_next(&self) -> bool {
        self.state.time_offset <= 1
    }

    fn in_library(&self) -> bool {
        self.kind != "other" && !self.removed && !self.temp
    }

    /// Stremio's own rule for the shows it watches for new episodes, among those watched at
    /// least once; one never started would otherwise come up with every episode it ever had.
    fn wants_new_episodes(&self) -> bool {
        self.kind == "series" && !self.removed && !self.temp && !self.state.no_notif && self.hints.default_video_id.is_none() && self.last_watched_ms().is_some()
    }

    fn is_live(&self) -> bool {
        self.hints.is_live || self.kind == "tv"
    }

    fn video_id(&self) -> Option<&str> {
        self.state.video_id.as_deref().map(str::trim).filter(|v| !v.is_empty())
    }

    fn last_watched_ms(&self) -> Option<i64> {
        self.state.last_watched.as_deref().and_then(parse_iso8601)
    }

    fn last_used_ms(&self) -> Option<i64> {
        self.last_watched_ms().or_else(|| self.modified_ms())
    }

    fn added_ms(&self) -> Option<i64> {
        self.ctime.as_deref().and_then(parse_iso8601)
    }

    fn modified_ms(&self) -> Option<i64> {
        self.mtime.as_deref().and_then(parse_iso8601)
    }

    fn poster(&self) -> Option<String> {
        self.poster.as_deref().filter(|p| !p.trim().is_empty()).map(larger_metahub_poster)
    }
}

fn post(path: &str, body: serde_json::Value) -> Result<String, String> {
    let req = HttpRequest {
        method: "POST".into(),
        url: format!("{API}/{path}"),
        headers: [("Content-Type".to_string(), "application/json".to_string()), ("Accept".to_string(), "application/json".to_string())].into_iter().collect(),
        body: Some(body.to_string()),
        timeout_ms: 0,
        ..Default::default()
    };
    let r = sdk::fetch_online("Stremio", &req)?;
    if !r.ok() {
        sdk::warn!("HTTP {} for {path}", r.status);
        return Err(sdk::online_error("Stremio", r.status));
    }
    Ok(r.body)
}

/// Reads Stremio's envelope, whose errors come back with HTTP 200.
fn answer<T: serde::de::DeserializeOwned>(body: &str, path: &str) -> Result<Result<T, ApiError>, String> {
    let a: ApiAnswer<T> = serde_json::from_str(body).map_err(|e| {
        sdk::warn!("unexpected answer for {path}: {e}");
        sdk::unreadable("Stremio", API)
    })?;
    match (a.result, a.error) {
        (Some(r), _) => Ok(Ok(r)),
        (None, Some(e)) => Ok(Err(e)),
        (None, None) => {
            sdk::warn!("neither a result nor an error for {path}");
            Err(sdk::unreadable("Stremio", API))
        }
    }
}

/// How the person signs in: with the email and password they typed, or with a code.
enum SignIn {
    Password(String),
    Code,
}

fn sign_in_method() -> SignIn {
    match host::setting("email").map(|e| e.trim().to_string()).filter(|e| !e.is_empty()) {
        Some(email) => SignIn::Password(email),
        None => SignIn::Code,
    }
}

fn save_auth_key(key: &str, owner: &str) {
    host::kv_set(KEY_KEY, key.as_bytes());
    host::kv_set(OWNER_KEY, owner.as_bytes());
    host::kv_delete(LINK_KEY);
}

/// The saved sign-in for this method, or a fresh one.
fn auth_key(method: &SignIn, now_ms: i64) -> Result<String, String> {
    let owner = match method {
        SignIn::Password(email) => email.as_str(),
        SignIn::Code => LINKED,
    };
    if host::kv_get_string(OWNER_KEY).as_deref() == Some(owner)
        && let Some(key) = host::kv_get_string(KEY_KEY)
    {
        return Ok(key);
    }
    sign_in(method, now_ms)
}

fn sign_in(method: &SignIn, now_ms: i64) -> Result<String, String> {
    match method {
        SignIn::Password(email) => sign_in_with_password(email),
        SignIn::Code => link_step(now_ms),
    }
}

fn sign_in_with_password(email: &str) -> Result<String, String> {
    let password = host::secret("password").filter(|p| !p.is_empty()).ok_or_else(|| t!("Add the password in the plugin's settings. To sign in with a code instead, leave the email empty too."))?;
    let body = post("login", serde_json::json!({ "type": "Login", "email": email, "password": password, "facebook": false }))?;
    match answer::<AuthResult>(&body, "login")? {
        Ok(auth) => {
            save_auth_key(&auth.auth_key, email);
            Ok(auth.auth_key)
        }
        Err(e) => {
            sdk::warn!("sign-in refused: {} (code {})", e.message, e.code);
            Err(sdk::tr(REJECTED))
        }
    }
}

fn link_get(path: &str) -> Result<String, String> {
    let r = sdk::fetch_online("Stremio", &HttpRequest::get(format!("{LINK_API}/{path}")).header("Accept", "application/json"))?;
    if !r.ok() {
        sdk::warn!("HTTP {} for the sign-in code", r.status);
        return Err(sdk::online_error("Stremio", r.status));
    }
    Ok(r.body)
}

/// The sign-in once the code has been entered, so the refresh goes on, or else the sentence
/// the plugin's page shows meanwhile. Stremio answers an unentered code the way it answers an
/// unknown one, so the code is kept for a while and then made again.
fn link_step(now_ms: i64) -> Result<String, String> {
    let pending: Option<PendingLink> = host::kv_get(LINK_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|p: &PendingLink| p.expires_ms > now_ms);
    if let Some(p) = pending {
        let body = link_get(&format!("read?type=Read&code={}", encode_component(&p.code)))?;
        match answer::<AuthResult>(&body, "read")? {
            Ok(auth) => {
                save_auth_key(&auth.auth_key, LINKED);
                return Ok(auth.auth_key);
            }
            Err(_) => return Err(instruction(&p.code)),
        }
    }
    let body = link_get("create?type=Create")?;
    match answer::<LinkCode>(&body, "create")? {
        Ok(link) => {
            let p = PendingLink { code: link.code, expires_ms: now_ms + LINK_CODE_MS };
            host::kv_set(LINK_KEY, serde_json::to_string(&p).unwrap_or_default().as_bytes());
            Err(instruction(&p.code))
        }
        Err(e) => {
            sdk::warn!("no sign-in code: {} (code {})", e.message, e.code);
            Err(sdk::online_error("Stremio", 400))
        }
    }
}

/// Stremio's link carries the code, so there is none to enter: the person signs in on the page.
fn instruction(code: &str) -> String {
    sdk::ask(sdk::Ask {
        // Translators: {code} ends the web address. "Refresh now" is the button on the plugin's page on the TV.
        say: t!("Sign in: on your phone open link.stremio.com/{code} and sign in to Stremio, then press Refresh now here.", code = code),
        link: Some(format!("https://link.stremio.com/{code}")),
        code: None,
        // Translators: the step to take once link.stremio.com is open on the phone.
        after: Some(t!("Sign in to Stremio on that page.")),
        watch: true,
        code_key: Some(LINK_KEY.into()),
    })
}

/// Stremio's envelope around a list, with each entry left as it was written.
#[derive(Deserialize)]
struct Entries<'a> {
    #[serde(borrow, default)]
    result: Option<Vec<&'a RawValue>>,
    #[serde(default)]
    error: Option<ApiError>,
}

/// One of the three lists the home is made from, each cut from the library by its own rule
/// and in its own order.
#[derive(Clone, Copy)]
enum List {
    Watching,
    Shows,
    Saved,
}

impl List {
    const ALL: [List; 3] = [List::Watching, List::Shows, List::Saved];

    /// How many of the list a refresh may use. A show being watched is left out of the shows,
    /// so that list has as many to spare.
    fn used(self) -> usize {
        match self {
            List::Watching => RESUME_ITEMS,
            List::Shows => NEW_EPISODE_SHOWS + RESUME_ITEMS,
            List::Saved => LIBRARY_ITEMS,
        }
    }

    /// How many are kept between refreshes. The spare ones let items leave the list before the
    /// whole library has to be read again.
    fn kept(self) -> usize {
        self.used() * 3 / 2
    }

    fn holds(self, it: &LibraryItem) -> bool {
        match self {
            List::Watching => it.in_continue_watching(),
            List::Shows => it.wants_new_episodes(),
            List::Saved => it.in_library(),
        }
    }

    /// Where an item comes in the list: the highest first, and by id among equals.
    fn place(self, it: &LibraryItem) -> i64 {
        match self {
            List::Watching => it.last_used_ms(),
            List::Shows => it.modified_ms(),
            List::Saved => it.last_used_ms().or_else(|| it.added_ms()),
        }
        .unwrap_or(i64::MIN)
    }
}

/// The head of each list, kept between refreshes. Every library item that has been read and
/// comes before a list's `floor` is among `items`, so the lists can be told from these alone.
#[derive(Serialize, Deserialize, Default)]
struct KeptLibrary {
    /// A sum of the sign-in the library was read with.
    of: String,
    /// The last item kept of each list that has more than are kept, by place and id.
    floors: [Option<(i64, String)>; 3],
    items: Vec<LibraryItem>,
    /// How many keys the marks of the items read are under, and a sum of those marks.
    seen_keys: usize,
    seen_sum: u64,
}

impl KeptLibrary {
    /// Whether an item of `list` with this place and id comes at or before the last one kept.
    fn within(&self, list: List, place: i64, id: &str) -> bool {
        match &self.floors[list as usize] {
            Some((last, last_id)) => (std::cmp::Reverse(place), id) <= (std::cmp::Reverse(*last), last_id.as_str()),
            None => true,
        }
    }

    /// The head of `list`, in its order.
    fn leading(&self, list: List) -> Vec<&LibraryItem> {
        let mut items: Vec<(i64, &LibraryItem)> = self.items.iter().filter(|it| list.holds(it)).map(|it| (list.place(it), it)).filter(|(place, it)| self.within(list, *place, &it.id)).collect();
        items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
        items.into_iter().map(|(_, it)| it).collect()
    }

    /// Takes in the items `read`, in place of what was kept of the ids that `came`, and cuts
    /// every list back to what is kept.
    fn take(&mut self, came: &HashSet<&str>, read: Vec<LibraryItem>) {
        self.items.retain(|it| !came.contains(it.id.as_str()));
        self.items.extend(read);
        for list in List::ALL {
            let leading = self.leading(list);
            if leading.len() > list.kept() {
                let last = leading[list.kept() - 1];
                self.floors[list as usize] = Some((list.place(last), last.id.clone()));
            }
        }
        let leads: Vec<bool> = self.items.iter().map(|it| List::ALL.into_iter().any(|list| list.holds(it) && self.within(list, list.place(it), &it.id))).collect();
        let mut leads = leads.into_iter();
        self.items.retain(|_| leads.next().unwrap_or(false));
    }

    /// Whether each list still has all a refresh may use of it, or is whole.
    fn enough(&self) -> bool {
        List::ALL.iter().all(|list| self.floors[*list as usize].is_none() || self.leading(*list).len() >= list.used())
    }

    /// What was kept for the sign-in summed as `of`, with the marks of the items read, in
    /// order. Without both as they were written together there is nothing.
    fn load(of: &str) -> (KeptLibrary, Vec<u64>) {
        // The keys the marks were under are passed on, so the next save clears those it leaves.
        let nothing = |seen_keys| (KeptLibrary { of: of.to_string(), seen_keys, ..Default::default() }, Vec::new());
        let Some(kept) = kv_json::<KeptLibrary>(LIBRARY_KEY).filter(|kept| kept.seen_keys <= SEEN_KEYS) else { return nothing(0) };
        let mut seen: Vec<u64> = Vec::new();
        for n in 0..kept.seen_keys {
            seen.extend(host::kv_get(&seen_key(n)).unwrap_or_default().as_chunks::<8>().0.iter().map(|mark| u64::from_le_bytes(*mark)));
        }
        if kept.of != of || sum_of(&seen) != kept.seen_sum {
            return nothing(kept.seen_keys);
        }
        (kept, seen)
    }

    /// Keeps this with the marks of the items read. The marks are written first, so a write
    /// that is cut off leaves a sum that does not fit and the library is read from nothing.
    fn save(&mut self, seen: &[u64]) {
        if seen.len() > SEEN_KEYS * SEEN_IN_A_KEY {
            sdk::warn!("the library has more items than are remembered as read; the rest are read at every refresh");
        }
        let seen = &seen[..seen.len().min(SEEN_KEYS * SEEN_IN_A_KEY)];
        let keys = seen.len().div_ceil(SEEN_IN_A_KEY);
        for (n, part) in seen.chunks(SEEN_IN_A_KEY).enumerate() {
            let mut bytes = Vec::with_capacity(part.len() * 8);
            for mark in part {
                bytes.extend_from_slice(&mark.to_le_bytes());
            }
            if host::kv_get(&seen_key(n)).as_deref() != Some(bytes.as_slice()) {
                host::kv_set(&seen_key(n), &bytes);
            }
        }
        for n in keys..self.seen_keys.min(SEEN_KEYS) {
            host::kv_delete(&seen_key(n));
        }
        (self.seen_keys, self.seen_sum) = (keys, sum_of(seen));
        save_within_limit(LIBRARY_KEY, self);
    }
}

fn seen_key(n: usize) -> String {
    format!("{SEEN_KEY}_{n}")
}

/// The mark of a library item as it was at `changed_ms`. One that changes gets another mark.
fn mark_of(id: &str, changed_ms: i64) -> u64 {
    (fnv(id) ^ changed_ms as u64).wrapping_mul(FNV_PRIME)
}

/// A sum of marks that tells one list of them from another.
fn sum_of(marks: &[u64]) -> u64 {
    marks.iter().fold(marks.len() as u64, |sum, mark| (sum ^ mark).wrapping_mul(FNV_PRIME))
}

/// The parts of the account's library the home shows, with how many items the library has. A
/// sign-in Stremio has forgotten is made again once.
fn read_library(now_ms: i64) -> Result<(KeptLibrary, usize), String> {
    let method = sign_in_method();
    let mut key = auth_key(&method, now_ms)?;
    for attempt in 0..2 {
        match up_to_date(&key)? {
            Ok(library) => return Ok(library),
            // Code 1 is a session Stremio has forgotten; anything else is not mended by signing in.
            Err(e) if e.code == 1 && attempt == 0 => {
                sdk::warn!("the saved sign-in is no longer valid; signing in again");
                host::kv_delete(KEY_KEY);
                host::kv_delete(OWNER_KEY);
                key = sign_in(&method, now_ms)?;
            }
            Err(e) if e.code == 1 => return Err(sdk::tr(SIGNED_OUT)),
            Err(e) => {
                sdk::warn!("the library was refused: {} (code {})", e.message, e.code);
                return Err(sdk::online_error("Stremio", 400));
            }
        }
    }
    Err(sdk::tr(SIGNED_OUT))
}

/// What is kept of the library, brought up to date. Stremio lists every item with when it last
/// changed, and only those not yet read as they are now are asked for. What was read is kept
/// even when a later request fails, so a long library is read over several refreshes.
fn up_to_date(key: &str) -> Result<Result<(KeptLibrary, usize), ApiError>, String> {
    let asked = post("datastoreMeta", serde_json::json!({ "authKey": key, "collection": "libraryItem" })).and_then(|body| answer::<Vec<(String, f64)>>(&body, "datastoreMeta"));
    let listed = match asked {
        Ok(Ok(listed)) => listed,
        // A forgotten session, no connection and a refresh out of fetches end any other request too.
        Ok(Err(e)) if e.code == 1 => return Ok(Err(e)),
        Err(e) if e == host::BUDGET_SPENT || e == sdk::offline("Stremio") => return Err(e),
        Ok(Err(e)) => {
            sdk::warn!("Stremio would not list the library ({}, code {}); reading it whole", e.message, e.code);
            return whole_library(key);
        }
        Err(e) => {
            sdk::warn!("Stremio's list of the library did not come ({e}); reading it whole");
            return whole_library(key);
        }
    };
    let marks: Vec<u64> = listed.iter().map(|(id, changed)| mark_of(id, *changed as i64)).collect();
    let (mut kept, mut seen) = KeptLibrary::load(&sdk::sum(key));
    let mut from_the_start = false;
    loop {
        let unread: Vec<usize> = (0..listed.len()).filter(|n| seen.binary_search(&marks[*n]).is_err()).collect();
        let mut read: Vec<u64> = marks.iter().copied().filter(|mark| seen.binary_search(mark).is_ok()).collect();
        read.sort_unstable();
        read.dedup();
        if unread.is_empty() && read.len() == seen.len() && !from_the_start {
            return Ok(Ok((kept, listed.len())));
        }
        if read.len() != seen.len() {
            // Something read before is no longer listed, or is listed as changed.
            let ids: HashSet<&str> = listed.iter().map(|(id, _)| id.as_str()).collect();
            kept.items.retain(|it| ids.contains(it.id.as_str()));
        }
        let outcome = read_items(key, &listed, &marks, &unread, &mut kept, &mut read);
        read.sort_unstable();
        read.dedup();
        if matches!(outcome, Ok(Ok(()))) && !kept.enough() && !from_the_start {
            // A list has lost items and what would follow them was never kept.
            sdk::info!("a list ran short of what is kept; reading the library from the start");
            (kept, seen) = (KeptLibrary { of: std::mem::take(&mut kept.of), seen_keys: kept.seen_keys, ..Default::default() }, Vec::new());
            from_the_start = true;
            continue;
        }
        kept.save(&read);
        return match outcome {
            Ok(Ok(())) => Ok(Ok((kept, listed.len()))),
            Ok(Err(e)) => Ok(Err(e)),
            Err(e) => Err(e),
        };
    }
}

/// Reads the `unread` of the `listed` items into `kept`, a request at a time, and adds the
/// mark of each one read to `read`. An answer too large to take is asked for again in halves.
/// After the most requests of one refresh it stops as a refresh out of fetches does.
fn read_items(key: &str, listed: &[(String, f64)], marks: &[u64], unread: &[usize], kept: &mut KeptLibrary, read: &mut Vec<u64>) -> Result<Result<(), ApiError>, String> {
    let mut at_once = READ_AT_ONCE;
    let (mut at, mut unreadable, mut missing, mut requests) = (0, 0, 0, 0);
    while at < unread.len() {
        if requests == MOST_READS {
            sdk::info!("{} of the library's items are still to read; the next refresh goes on", unread.len() - at);
            return Err(host::BUDGET_SPENT.into());
        }
        requests += 1;
        let asked = &unread[at..unread.len().min(at + at_once)];
        let ids: Vec<&str> = asked.iter().map(|n| listed[*n].0.as_str()).collect();
        let body = match post("datastoreGet", serde_json::json!({ "authKey": key, "collection": "libraryItem", "ids": ids, "all": false })) {
            Ok(body) => body,
            Err(e) if e == host::TOO_LARGE && asked.len() > 1 => {
                at_once = asked.len().div_ceil(2);
                continue;
            }
            Err(e) => return Err(e),
        };
        let entries = match entries_in(&body)? {
            Ok(entries) => entries,
            Err(e) => return Ok(Err(e)),
        };
        // Only an item the answer holds counts as read, so one it leaves out is asked for again
        // and what is kept of it stays. One that was not asked for, or came twice, is passed over.
        let ids: HashSet<&str> = ids.into_iter().collect();
        let mut came: HashSet<&str> = HashSet::new();
        let mut items = Vec::new();
        for entry in entries {
            let item = serde_json::from_str::<LibraryItem>(entry.get()).ok();
            let id = item.as_ref().map(|item| item.id.clone()).or_else(|| serde_json::from_str::<Named>(entry.get()).ok().map(|named| named.id));
            if id.and_then(|id| ids.get(id.as_str()).copied()).is_none_or(|id| !came.insert(id)) {
                continue;
            }
            match item {
                Some(item) => items.push(item),
                None => unreadable += 1,
            }
        }
        missing += asked.len() - came.len();
        kept.take(&came, items);
        read.extend(asked.iter().filter(|n| came.contains(listed[**n].0.as_str())).map(|n| marks[*n]));
        at += asked.len();
    }
    if unreadable + missing > 0 {
        sdk::warn!("{unreadable} library entries could not be read, and {missing} that were asked for did not come and are asked for again");
    }
    Ok(Ok(()))
}

/// A library entry by its id alone, for one that cannot be read otherwise.
#[derive(Deserialize)]
struct Named {
    #[serde(rename = "_id")]
    id: String,
}

/// The entries in Stremio's answer to a request for library items, each as it was written.
fn entries_in(body: &str) -> Result<Result<Vec<&RawValue>, ApiError>, String> {
    let entries: Entries = serde_json::from_str(body).map_err(|e| {
        sdk::warn!("unexpected answer for datastoreGet: {e}");
        sdk::unreadable("Stremio", API)
    })?;
    match (entries.result, entries.error) {
        (Some(entries), _) => Ok(Ok(entries)),
        (None, Some(e)) => Ok(Err(e)),
        (None, None) => {
            sdk::warn!("neither a result nor an error for datastoreGet");
            Err(sdk::unreadable("Stremio", API))
        }
    }
}

/// The lists from the whole library in one answer, for when Stremio will not say what has
/// changed. Nothing of it is kept, so the next refresh asks what has changed again.
fn whole_library(key: &str) -> Result<Result<(KeptLibrary, usize), ApiError>, String> {
    let body = post("datastoreGet", serde_json::json!({ "authKey": key, "collection": "libraryItem", "ids": [], "all": true }))?;
    let entries = match entries_in(&body)? {
        Ok(entries) => entries,
        Err(e) => return Ok(Err(e)),
    };
    let mut ids = HashSet::new();
    let mut items = parse_items(&entries);
    if items.len() < entries.len() {
        sdk::warn!("{} library entries could not be read", entries.len() - items.len());
    }
    items.retain(|item| ids.insert(item.id.clone()));
    let mut library = KeptLibrary::default();
    library.take(&HashSet::new(), items);
    Ok(Ok((library, entries.len())))
}

/// Items one at a time, so one entry this plugin cannot read costs only itself.
fn parse_items(entries: &[&RawValue]) -> Vec<LibraryItem> {
    entries.iter().filter_map(|entry| serde_json::from_str::<LibraryItem>(entry.get()).ok()).filter(|it| !it.id.is_empty()).collect()
}

// ---------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------

fn resume_item(it: &LibraryItem, meta: &MetaCache) -> Item {
    let video_id = it.video_id();
    let episode = video_id.filter(|_| it.kind == "series").and_then(episode_of);
    let known = meta.get(&it.id);
    let video = video_id.and_then(|v| known.and_then(|m| m.videos.get(v)));
    // An episode Stremio has only moved on to has no position; the host shows it as up next.
    let (duration_ms, position_ms) = if it.is_up_next() { (None, None) } else { ((it.state.duration > 0).then_some(it.state.duration as i64), Some(it.state.time_offset as i64)) };
    let progress = duration_ms.map(|d| (it.state.time_offset as f32 / d as f32).clamp(0.0, 1.0));
    Item {
        id: format!("resume:{}", it.id),
        kind: ItemKind::Resume,
        title: it.name.clone(),
        subtitle: video.map(|v| v.title.clone()).filter(|t| !t.is_empty()),
        season: episode.map(|(s, _)| s.to_string()),
        episode: episode.map(|(_, e)| e.to_string()),
        duration_ms,
        position_ms,
        progress,
        last_used_ms: it.last_used_ms(),
        poster: it.poster().or_else(|| known.and_then(|m| m.poster.clone())),
        thumbnail: video.and_then(|v| v.thumbnail.clone()).or_else(|| known.and_then(|m| m.background.clone())),
        action: open(&it.kind, &it.id, video_id, &it.name),
        ..Default::default()
    }
}

fn library_item(it: &LibraryItem, weight: i32) -> Item {
    Item {
        id: format!("lib:{}", it.id),
        kind: ItemKind::Program,
        title: it.name.clone(),
        added_ms: it.added_ms(),
        poster: it.poster(),
        row: Some("library".into()),
        weight,
        action: open(&it.kind, &it.id, None, &it.name),
        ..Default::default()
    }
}

/// The season and episode in a Stremio video id such as `tt0903747:2:4`.
fn episode_of(video_id: &str) -> Option<(u32, u32)> {
    let mut parts = video_id.rsplit(':');
    let episode = parts.next()?.parse().ok()?;
    let season = parts.next()?.parse().ok()?;
    parts.next()?;
    Some((season, episode))
}

/// Opens the item's page in Stremio, the way Stremio's own deep links name it: with the video
/// to the streams for it, without to the list of episodes. The intent names the app, since
/// another app on the TV may answer `stremio://` links too.
fn open(kind: &str, id: &str, video_id: Option<&str>, title: &str) -> Action {
    let mut path = format!("/detail/{}/{}", encode_component(kind), encode_component(id));
    if let Some(v) = video_id {
        path.push('/');
        path.push_str(&encode_component(v));
    }
    Action {
        view: Some(format!("intent://{path}#Intent;scheme=stremio;package={APP_PACKAGE};end")),
        fallback_launch: Some(APP_PACKAGE.into()),
        title: Some(title.to_string()),
        ..Default::default()
    }
}

/// Percent-encodes as a URI component, as Stremio does for the ids in its links.
fn encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Stremio keeps the small metahub poster; the medium one suits a TV.
fn larger_metahub_poster(url: &str) -> String {
    match url.strip_prefix("https://images.metahub.space/poster/small/") {
        Some(rest) => format!("https://images.metahub.space/poster/medium/{rest}"),
        None => url.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Cinemeta: episode names, pictures, new episodes and search
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct MetaAnswer {
    meta: Option<CinemetaMeta>,
}

#[derive(Deserialize, Default)]
struct CinemetaMeta {
    #[serde(default)]
    poster: Option<String>,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    videos: Vec<CinemetaVideo>,
}

#[derive(Deserialize, Default, Clone)]
pub struct CinemetaVideo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    pub season: Option<u32>,
    #[serde(default)]
    pub episode: Option<u32>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub released: Option<String>,
}

impl CinemetaVideo {
    /// Cinemeta names an episode in `name`; other add-ons use `title`.
    fn title(&self) -> String {
        self.name.clone().or_else(|| self.title.clone()).unwrap_or_default()
    }

    fn released_ms(&self) -> Option<i64> {
        self.released.as_deref().and_then(parse_iso8601)
    }
}

/// What a Cinemeta lookup gave: the title's details, nothing for a title it has never heard
/// of, or an error for an answer that may be better next time.
fn cinemeta_meta(kind: &str, id: &str) -> Result<Option<CinemetaMeta>, String> {
    let url = format!("{CINEMETA}/meta/{}/{}.json", encode_component(kind), encode_component(id));
    let r = sdk::fetch_online("Cinemeta", &HttpRequest::get(&url))?;
    match r.status {
        404 => Ok(None),
        s if !(200..300).contains(&s) => Err(format!("HTTP {s}")),
        _ => serde_json::from_str::<MetaAnswer>(&r.body).map(|a| a.meta).map_err(|e| e.to_string()),
    }
}

#[derive(Deserialize)]
struct CatalogAnswer {
    #[serde(default)]
    metas: Vec<CatalogMeta>,
}

#[derive(Deserialize, Default, Clone)]
pub struct CatalogMeta {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(rename = "releaseInfo", default)]
    pub release_info: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct KnownMeta {
    poster: Option<String>,
    background: Option<String>,
    /// The episode last asked about, by video id; a show is only ever at one.
    #[serde(default)]
    videos: BTreeMap<String, KnownVideo>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct KnownVideo {
    title: String,
    thumbnail: Option<String>,
}

/// What Cinemeta has said about the items being watched, kept between refreshes so each title
/// is asked about once, and once more for each new episode.
#[derive(Default)]
struct MetaCache {
    known: HashMap<String, KnownMeta>,
}

impl MetaCache {
    fn load() -> MetaCache {
        MetaCache { known: host::kv_get(META_KEY).and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default() }
    }

    fn save(&self) {
        save_within_limit(META_KEY, &self.known);
    }

    fn get(&self, id: &str) -> Option<&KnownMeta> {
        self.known.get(id)
    }

    /// Whether Cinemeta should be asked: an IMDb title not seen yet, or seen without this episode.
    fn needs(&self, id: &str, video_id: Option<&str>) -> bool {
        if !id.starts_with("tt") {
            return false;
        }
        match (self.known.get(id), video_id) {
            (None, _) => true,
            (Some(m), Some(v)) => !m.videos.contains_key(v),
            (Some(_), None) => false,
        }
    }

    /// Asks Cinemeta about one title and returns the fetches that took. Only an answer is
    /// kept, so a lookup that failed is tried again next time.
    fn fetch(&mut self, kind: &str, id: &str, video_id: Option<&str>) -> usize {
        let meta = match cinemeta_meta(kind, id) {
            Ok(meta) => meta.unwrap_or_default(),
            Err(e) => {
                sdk::warn!("Cinemeta did not answer for {id}: {e}");
                return 1;
            }
        };
        let entry = self.known.entry(id.to_string()).or_default();
        entry.poster = meta.poster.map(|p| larger_metahub_poster(&p)).or(entry.poster.take());
        entry.background = meta.background.or(entry.background.take());
        if let Some(v) = video_id {
            let video = meta.videos.into_iter().find(|c| c.id == v).map(|c| KnownVideo { title: c.title(), thumbnail: c.thumbnail }).unwrap_or_default();
            entry.videos.clear();
            entry.videos.insert(v.to_string(), video);
        }
        1
    }

    /// Forgets titles no longer being watched, so the store stays the size of the row.
    fn keep<'a>(&mut self, ids: impl Iterator<Item = &'a str>) {
        let wanted: Vec<String> = ids.map(str::to_string).collect();
        self.known.retain(|id, _| wanted.iter().any(|w| w == id));
    }
}

const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// FNV-1a, a short stable hash.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(FNV_PRIME))
}

fn kv_json<T: serde::de::DeserializeOwned>(key: &str) -> Option<T> {
    host::kv_get(key).and_then(|v| serde_json::from_slice(&v).ok())
}

/// Saves `value` under `key` when it fits the store's limit for one value, and otherwise
/// drops it, since a value too large would end the whole refresh.
fn save_within_limit<T: Serialize>(key: &str, value: &T) {
    match serde_json::to_vec(value) {
        Ok(json) if json.len() <= CACHE_BYTES => host::kv_set(key, &json),
        Ok(json) => {
            sdk::warn!("{key}: {} bytes is too much to keep; starting over", json.len());
            host::kv_delete(key);
        }
        Err(_) => {}
    }
}

#[derive(Deserialize)]
struct LastVideosAnswer {
    #[serde(default, rename = "metasDetailed", alias = "metas")]
    metas_detailed: Vec<LastVideosMeta>,
}

#[derive(Deserialize, Default)]
struct LastVideosMeta {
    #[serde(default)]
    id: String,
    #[serde(default)]
    videos: Vec<CinemetaVideo>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct NewVideo {
    pub id: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub title: String,
    pub thumbnail: Option<String>,
    pub released_ms: i64,
}

/// The latest episodes of the shows in the library, from one Cinemeta call that answers for
/// up to a hundred shows at once and serves for some hours.
#[derive(Serialize, Deserialize, Default)]
pub struct NewEpisodes {
    fetched_ms: i64,
    /// The ids asked about, so a changed library asks again.
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    latest: HashMap<String, Vec<NewVideo>>,
}

/// An episode of a show, as a new-episode tile showed it and as it was marked.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(from = "StoredSeen")]
struct Seen {
    video: String,
    released_ms: i64,
    season: Option<u32>,
    episode: Option<u32>,
}

/// A mark as kept, or as a bare release time, which stands for every episode of that release.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredSeen {
    Episode { video: String, released_ms: i64, season: Option<u32>, episode: Option<u32> },
    Release(i64),
}

impl From<StoredSeen> for Seen {
    fn from(stored: StoredSeen) -> Seen {
        match stored {
            StoredSeen::Episode { video, released_ms, season, episode } => Seen { video, released_ms, season, episode },
            StoredSeen::Release(released_ms) => Seen { video: String::new(), released_ms, season: Some(u32::MAX), episode: Some(u32::MAX) },
        }
    }
}

impl Seen {
    fn of(v: &NewVideo) -> Seen {
        Seen { video: v.id.clone(), released_ms: v.released_ms, season: v.season, episode: v.episode }
    }

    fn place(&self) -> (i64, u32, u32, &str) {
        (self.released_ms, self.season.unwrap_or(0), self.episode.unwrap_or(0), &self.video)
    }
}

impl NewVideo {
    /// Where the episode comes in the order tiles show them: by release, then by number, then
    /// by id.
    fn place(&self) -> (i64, u32, u32, &str) {
        (self.released_ms, self.season.unwrap_or(0), self.episode.unwrap_or(0), &self.id)
    }
}

impl NewEpisodes {
    fn for_shows(shows: &[&LibraryItem], seen: &BTreeMap<String, Seen>, now_ms: i64) -> Result<NewEpisodes, String> {
        // Sorted, so watching a show, which moves it to the front, does not ask again.
        let mut ids: Vec<String> = shows.iter().map(|it| it.id.clone()).collect();
        ids.sort();
        if ids.is_empty() {
            return Ok(NewEpisodes::default());
        }
        let mut in_date = host::kv_get(NEW_EPISODES_KEY)
            .and_then(|v| serde_json::from_slice::<NewEpisodes>(&v).ok())
            .filter(|kept| kept.ids == ids && now_ms - kept.fetched_ms < NEW_EPISODES_EVERY_MS);
        if let Some(kept) = in_date {
            if !kept.marked_past_all(seen) {
                return Ok(kept);
            }
            in_date = Some(kept);
        }
        let url = format!("{CINEMETA}/catalog/series/last-videos/lastVideosIds={}.json", ids.iter().map(|id| encode_component(id)).collect::<Vec<_>>().join(","));
        let answer = sdk::fetch_online("Cinemeta", &HttpRequest::get(&url)).and_then(|r| if r.ok() { Ok(r.body) } else { Err(format!("HTTP {}", r.status)) });
        let a: LastVideosAnswer = match answer.and_then(|body| serde_json::from_str(&body).map_err(|e| format!("unexpected answer: {e}"))) {
            Ok(a) => a,
            // Only the marked show waits for the next answer.
            Err(e) => match in_date {
                Some(kept) => {
                    sdk::warn!("new episodes past a mark: {e}");
                    return Ok(kept);
                }
                None => return Err(e),
            },
        };
        let mut fresh = NewEpisodes { fetched_ms: now_ms, ids, latest: HashMap::new() };
        for m in a.metas_detailed.into_iter().filter(|m| !m.id.is_empty()) {
            // Nothing is new for a show never watched.
            let Some(since_ms) = shows.iter().find(|it| it.id == m.id).and_then(|it| it.last_watched_ms()) else { continue };
            let videos = latest_videos(m.videos, since_ms, seen.get(&m.id), now_ms + NEW_EPISODES_EVERY_MS);
            fresh.latest.insert(m.id, videos);
        }
        save_within_limit(NEW_EPISODES_KEY, &fresh);
        Ok(fresh)
    }

    /// Whether a show's marks have passed every episode kept for it while it kept the most it
    /// can, so more may follow.
    fn marked_past_all(&self, seen: &BTreeMap<String, Seen>) -> bool {
        seen.iter().any(|(id, mark)| self.latest.get(id).is_some_and(|videos| videos.len() >= NEW_EPISODES_KEPT && videos.last().is_some_and(|last| mark.place() >= last.place())))
    }

    /// The first episode out since the show was last watched and after the one marked, as an
    /// up-next tile, with that episode.
    fn item_for(&self, it: &LibraryItem, seen: &BTreeMap<String, Seen>, now_ms: i64) -> Option<(Item, &NewVideo)> {
        let since_ms = it.last_watched_ms()?;
        let mark = seen.get(&it.id);
        let video = self.latest.get(&it.id)?.iter().find(|v| v.released_ms > since_ms && v.released_ms <= now_ms && mark.is_none_or(|m| v.place() > m.place()))?;
        let item = Item {
            id: format!("new:{}", it.id),
            kind: ItemKind::Resume,
            title: it.name.clone(),
            subtitle: Some(video.title.clone()).filter(|t| !t.is_empty()),
            season: video.season.map(|s| s.to_string()),
            episode: video.episode.map(|e| e.to_string()),
            // Lounge's mark holds while the id and this time are the same, so episodes of one
            // release are set apart by their own ids, within a few minutes.
            last_used_ms: Some(video.released_ms + (fnv(&video.id) % 600_000) as i64),
            added_ms: Some(video.released_ms),
            is_new: sdk::new_this_week(Some(video.released_ms), now_ms),
            poster: it.poster(),
            thumbnail: video.thumbnail.clone(),
            action: open(&it.kind, &it.id, Some(&video.id), &it.name),
            ..Default::default()
        };
        Some((item, video))
    }
}

/// A show's first few dated episodes out after `since_ms`, after the one marked and by
/// `until_ms`, specials left out, in the order tiles show them: all it takes to know what came
/// out since it was last watched. Episodes scheduled for later wait for the next answer.
fn latest_videos(videos: Vec<CinemetaVideo>, since_ms: i64, mark: Option<&Seen>, until_ms: i64) -> Vec<NewVideo> {
    let mut videos: Vec<NewVideo> = videos
        .into_iter()
        .filter(|v| v.season.unwrap_or(1) > 0)
        .filter_map(|v| Some(NewVideo { released_ms: v.released_ms()?, title: v.title(), id: v.id, season: v.season, episode: v.episode, thumbnail: v.thumbnail }))
        .filter(|v| v.released_ms > since_ms && v.released_ms <= until_ms && mark.is_none_or(|m| v.place() > m.place()))
        .collect();
    videos.sort_by(|a, b| a.place().cmp(&b.place()));
    videos.truncate(NEW_EPISODES_KEPT);
    videos
}

/// Movies and shows matching `query` in Cinemeta's catalogue, each opened with `open`.
pub fn cinemeta_search(query: &str, limit: usize, open: &dyn Fn(&CatalogMeta) -> Action) -> Result<Vec<Item>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut found_by_kind = Vec::new();
    for kind in ["movie", "series"] {
        let mut items = Vec::new();
        let url = format!("{CINEMETA}/catalog/{kind}/top/search={}.json", encode_component(query));
        // The address holds the words searched for, so a failure is logged without it.
        let r = host::fetch(&HttpRequest::get(&url)).map_err(|e| {
            if [host::TOO_LARGE, host::BUDGET_SPENT].contains(&e.as_str()) {
                return e;
            }
            sdk::warn!("a search for {kind} got no answer from Cinemeta");
            sdk::offline("Cinemeta")
        })?;
        if !r.ok() {
            sdk::warn!("HTTP {} searching {kind}", r.status);
            continue;
        }
        let found: CatalogAnswer = serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected search answer: {e}");
            sdk::unreadable("Cinemeta", CINEMETA)
        })?;
        for m in found.metas.into_iter().filter(|m| !m.id.is_empty()) {
            items.push(Item {
                id: format!("found:{}:{}", m.kind, m.id),
                kind: ItemKind::Program,
                title: m.name.clone(),
                subtitle: m.release_info.clone().filter(|r| !r.is_empty()),
                poster: m.poster.as_deref().map(larger_metahub_poster),
                thumbnail: m.background.clone(),
                action: open(&m),
                ..Default::default()
            });
        }
        found_by_kind.push(items);
    }
    let mut items = rank_matches(found_by_kind, query);
    items.truncate(limit.max(1));
    Ok(items)
}

/// Cinemeta ranks loosely, so the best matches come first, and within each rank films and
/// shows take turns in Cinemeta's own order. That way a show matching as well as many films
/// still survives the cut.
fn rank_matches(found_by_kind: Vec<Vec<Item>>, query: &str) -> Vec<Item> {
    let q = folded(query);
    let mut ranked = Vec::new();
    for (kind, items) in found_by_kind.into_iter().enumerate() {
        let mut so_far = [0usize; 4];
        for it in items {
            let rank = match_rank(&it.title, &q);
            ranked.push(((rank, so_far[rank], kind), it));
            so_far[rank] += 1;
        }
    }
    ranked.sort_by_key(|(key, _)| *key);
    ranked.into_iter().map(|(_, it)| it).collect()
}

/// Text in lower case, and with ё as the е that Russian often writes for it.
fn folded(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// 0 for the title asked for, 1 for it behind a leading article, 2 for a title that begins
/// with the query with or without its article, 3 for anything else.
fn match_rank(title: &str, query: &str) -> usize {
    let t = folded(title);
    let bare = without_article(&t);
    if t == query {
        0
    } else if bare == Some(query) {
        1
    } else if t.starts_with(query) || bare.is_some_and(|b| b.starts_with(query)) {
        2
    } else {
        3
    }
}

/// A lowercased title without a leading English "the", "a" or "an" as a word of its own. It
/// only ever lifts a rank, so a title in another language opening with such a word loses nothing.
fn without_article(title: &str) -> Option<&str> {
    ["the ", "a ", "an "].iter().find_map(|a| title.strip_prefix(a)).map(str::trim_start).filter(|rest| !rest.is_empty())
}

#[cfg(test)]
mod tests;
