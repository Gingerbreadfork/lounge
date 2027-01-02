//! Jellyfin plugin: signs in with Quick Connect or the user's credentials, publishes resume points and the next
//! episode of each show into Continue watching, the newest library additions and the user's
//! favourites into rows of their own, and searches the library. Items open on their page in the
//! Jellyfin Android TV app, or in another Jellyfin app the TV has or the settings name.
//! CrustyFin is started without a title.

use lounge_mediabrowser::{auth_header, device_id, first_sentence, read_libraries, remember, row_name, same_id, Api, AuthResponse, Finished, ItemsResponse, Library, MediaItem, MAX_ROWS};
use lounge_plugin_sdk::{self as sdk, host, parse_iso8601, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowStyle, RowSpec, SettingKind, SettingOption, SettingSpec, Told};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub struct Jellyfin;

const APP_PACKAGE: &str = "org.jellyfin.androidtv";

/// The app a title opens in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum App {
    #[default]
    Jellyfin,
    Wholphin,
    Moonfin,
    Fladder,
    Streamyfin,
    Calypso,
    CrustyFin,
}

impl App {
    /// Every app, in the order one is taken when the settings leave the choice to Lounge.
    /// CrustyFin is last, since it cannot be sent to a title.
    const ALL: [App; 7] = [App::Jellyfin, App::Wholphin, App::Moonfin, App::Fladder, App::Streamyfin, App::Calypso, App::CrustyFin];

    /// The app the settings name, or the first one that is on the TV when they leave it to Lounge.
    fn chosen() -> App {
        App::of(host::setting("open_with").as_deref(), host::installed_apps().as_deref())
    }

    /// The named app while it is on the TV or the TV does not say what it has, else the first
    /// of them that is there. With none there it is the named one, or Jellyfin's own.
    fn of(setting: Option<&str>, installed: Option<&[String]>) -> App {
        let named = setting.map(str::trim).and_then(|key| App::ALL.into_iter().find(|app| app.name().eq_ignore_ascii_case(key)));
        let Some(installed) = installed else { return named.unwrap_or_default() };
        let here = |app: &App| installed.iter().any(|a| a == app.package());
        named.filter(here).or_else(|| App::ALL.into_iter().find(here)).or(named).unwrap_or_default()
    }

    /// The app's name, which is also what the setting keeps in lower case.
    fn name(self) -> &'static str {
        match self {
            App::Jellyfin => "Jellyfin",
            App::Wholphin => "Wholphin",
            App::Moonfin => "Moonfin",
            App::Fladder => "Fladder",
            App::Streamyfin => "Streamyfin",
            App::Calypso => "Calypso",
            App::CrustyFin => "CrustyFin",
        }
    }

    fn package(self) -> &'static str {
        match self {
            App::Jellyfin => APP_PACKAGE,
            App::Wholphin => "com.github.damontecres.wholphin",
            App::Moonfin => "org.moonfin.androidtv",
            App::Fladder => "nl.jknaapen.fladder",
            App::Streamyfin => "com.fredrikburmester.streamyfin",
            App::Calypso => "tv.calypso.app",
            App::CrustyFin => "io.github.denindavis01.crustyfin",
        }
    }
}
const QUICK_KEY: &str = "quick";

fn quick_off() -> String {
    // Translators: Quick Connect, Dashboard and General are names in Jellyfin's own pages.
    t!("Quick Connect is turned off on this Jellyfin server. Turn it on in the Dashboard under General, or enter a username and password in the plugin's settings.")
}

impl sdk::Plugin for Jellyfin {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.jellyfin".into(),
            name: "Jellyfin".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, recently added and favourites from your Jellyfin server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "recent".into(), title: t!("Recently added on Jellyfin"), style: RowStyle::Poster },
                RowSpec { id: "favourites".into(), title: t!("Favourites on Jellyfin"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:8096")), default: None, ..Default::default() },
                SettingSpec {
                    key: "username".into(),
                    label: t!("Username"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("Leave empty to sign in with Quick Connect: this page shows a code to enter in Jellyfin on a phone or computer that is already signed in.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: false, help: None, default: None, ..Default::default() },
                SettingSpec {
                    key: "open_with".into(),
                    label: t!("Open with"),
                    kind: SettingKind::Choice,
                    // Translators: at most 32 characters. The other options are apps' names.
                    options: std::iter::once(SettingOption::new("auto", t!("The app on this TV")))
                        .chain(App::ALL.into_iter().map(|app| SettingOption::new(app.name().to_ascii_lowercase(), app.name())))
                        .collect(),
                    default: Some("auto".into()),
                    help: Some(followed(
                        // Translators: Wholphin is an app, and "Sign in automatically" is a setting in it; use the name the app itself shows in your language.
                        t!("The app titles open in. It must be signed in to this server. Wholphin needs \"Sign in automatically\" on and a profile without a PIN."),
                        // Translators: CrustyFin is an app. This follows the sentences about the app titles open in.
                        &t!("CrustyFin opens at its start, not at the title."),
                    )),
                    ..Default::default()
                },
            ],
            homepage: Some("https://jellyfin.org".into()),
            self_signed_servers: false,
            for_apps: App::ALL.into_iter().map(|app| app.package().into()).collect(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            told: true,
            sign_in_keys: lounge_mediabrowser::SIGN_IN_KEYS.map(String::from).to_vec(),
            ..Default::default()
        }
    }

    /// A mark on a thing to continue is passed on as played, so the server moves on to what follows.
    fn told(told: &[Told]) -> Result<(), String> {
        let marked: Vec<&str> = told
            .iter()
            .filter(|done| done.what == Deed::Watched)
            .filter_map(|done| done.item.strip_prefix("resume:").or_else(|| done.item.strip_prefix("next:")))
            .collect();
        if marked.is_empty() {
            return Ok(());
        }
        let session = Session::kept()?;
        let failed: Vec<String> = marked.iter().filter_map(|id| session.mark_played(id).err()).collect();
        sdk::info!("marked {} of {} as played on {}", marked.len() - failed.len(), marked.len(), sdk::redact_url(&session.server));
        if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        // Translators: "Refresh now" is the button on the plugin's page on the TV.
        let Some(session) = Session::connect(true)? else { return Err(t!("Jellyfin isn't signed in yet. Press Refresh now to sign in.")) };
        let mut items = Vec::new();
        let resume = session.resume()?;
        let next_up = session.next_up()?;
        let shows = session.show_years(resume.iter().chain(&next_up));
        for it in &resume {
            items.push(shows.give(it, session.resume_item(it)));
        }
        if !next_up.is_empty() {
            let finished = session.finished()?;
            for it in &next_up {
                items.push(shows.give(it, session.next_up_item(it, &finished)));
            }
        }
        // Everything the refresh cannot do without comes before the rows of each library, which
        // may use up the refresh's fetches.
        let favourites = session.favourites()?;
        let latest = |of: &str| {
            session.get_json::<Vec<MediaItem>>(&format!("/Users/{}/Items/Latest?{of}Limit=20&Fields=Overview,Genres,DateCreated,DateLastMediaAdded&EnableImageTypes=Primary,Backdrop", session.user_id))
        };
        let mut libraries = session.libraries();
        if libraries.len() > MAX_ROWS {
            sdk::info!("{} libraries of films and shows; rows for the first {MAX_ROWS}", libraries.len());
            libraries.truncate(MAX_ROWS);
        }
        if libraries.len() > 1 {
            // A library is asked as Jellyfin's own home asks it, without naming kinds: some
            // servers answer nothing when a library of shows is asked for series.
            for (library, newest) in read_libraries(&libraries, |library| latest(&format!("ParentId={}&", sdk::url_encode_plus(&library.id)))) {
                items.push(Item::new_row(library.id.clone(), library_title(&library.name)).styled(RowStyle::Poster));
                // A mixed library may answer with photos or music too, which have no place in the row.
                for (i, it) in newest.iter().filter(|it| matches!(it.kind.as_str(), "Movie" | "Series" | "Season" | "Episode")).enumerate() {
                    let mut item = session.newest_item(it, i, ctx.now_ms);
                    item.row = Some(library.id.clone());
                    items.push(item);
                }
            }
        } else {
            for (i, it) in latest(ALL_LIBRARIES)?.iter().enumerate() {
                items.push(session.newest_item(it, i, ctx.now_ms));
            }
        }
        let count = favourites.len() as i32;
        for (i, it) in favourites.iter().enumerate() {
            items.push(session.favourite_item(it, count - i as i32));
        }
        sdk::dedup_ids(&mut items);
        sdk::info!("{} items from {}", items.len(), sdk::redact_url(&session.server));
        Ok(items)
    }

    /// A search uses the sign-in a refresh left and never makes, renews or forgets one. Without a
    /// good one it finds nothing, and the next refresh signs in again.
    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let Ok(session) = Session::kept() else { return Ok(Vec::new()) };
        Ok(session.find(query, limit)?.iter().map(|it| session.latest_item(it)).collect())
    }
}

sdk::export_plugin!(Jellyfin);

/// The newest of every library at once is asked for as films and episodes, which keeps music and
/// photos out. A show's new episodes come back as the show, and a lone one as itself.
const ALL_LIBRARIES: &str = "IncludeItemTypes=Movie,Episode&";

/// A library row's heading, with the library's name cut short to fit.
fn library_title(name: &str) -> String {
    let name = row_name(name);
    // Translators: a row's title on the TV's home. {library} is the name of a library on the Jellyfin server, such as Movies.
    t!("Recently added in {library} on Jellyfin", library = name)
}

struct Session {
    server: String,
    token: String,
    user_id: String,
    device_id: String,
    /// The ids of the libraries the user leaves out of what is newest.
    latest_excludes: Vec<String>,
    /// The app this session's titles open in.
    app: App,
}

/// A Quick Connect request waiting to be approved where the person is signed in.
#[derive(Serialize, Deserialize)]
struct Quick {
    server: String,
    secret: String,
    code: String,
}

/// What the server says of a Quick Connect request.
#[derive(Deserialize, Default)]
pub struct QuickAnswer {
    #[serde(rename = "Secret", default)]
    pub secret: String,
    #[serde(rename = "Code", default)]
    pub code: String,
    #[serde(rename = "Authenticated", default)]
    pub authenticated: bool,
}

fn quick_request(method: &str, url: String, device_id: &str, body: Option<String>) -> HttpRequest {
    let mut headers: std::collections::BTreeMap<String, String> = [("Authorization".to_string(), auth_header(device_id)), ("Accept".to_string(), "application/json".to_string())].into_iter().collect();
    if body.is_some() {
        headers.insert("Content-Type".to_string(), "application/json".to_string());
    }
    HttpRequest { method: method.into(), url, headers, body, timeout_ms: 0, ..Default::default() }
}

/// The session once the code has been approved, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. A refresh asks about the code once.
fn quick_connect(server: &str, device_id: &str) -> Result<AuthResponse, String> {
    let unreadable = |e: serde_json::Error| {
        sdk::warn!("unexpected Quick Connect answer: {e}");
        sdk::wrong_server("Jellyfin", server)
    };
    let pending: Option<Quick> = host::kv_get(QUICK_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|q: &Quick| q.server == server);
    if let Some(quick) = pending {
        let ask = quick_request("GET", format!("{server}/QuickConnect/Connect?secret={}", sdk::url_encode_plus(&quick.secret)), device_id, None);
        // A server that does not answer, or answers badly for a moment, leaves the code good,
        // so it stays on the screen.
        let Ok(r) = sdk::fetch_from("Jellyfin", server, &ask) else { return Err(instruction(&quick.code)) };
        match r.status {
            200 => {
                let answer: QuickAnswer = serde_json::from_str(&r.body).map_err(unreadable)?;
                if !answer.authenticated {
                    return Err(instruction(&quick.code));
                }
                let take = quick_request("POST", format!("{server}/Users/AuthenticateWithQuickConnect"), device_id, Some(serde_json::json!({ "Secret": quick.secret }).to_string()));
                let r = sdk::fetch_from("Jellyfin", server, &take)?;
                // An approved request is kept until it has been taken, or the server refuses it.
                if r.status >= 500 {
                    return Err(sdk::answered_error("Jellyfin", server, r.status));
                }
                host::kv_delete(QUICK_KEY);
                if !r.ok() {
                    return Err(sdk::answered_error("Jellyfin", server, r.status));
                }
                return serde_json::from_str(&r.body).map_err(unreadable);
            }
            401 => return Err(quick_off()),
            // The code has run out; a new one follows.
            404 => host::kv_delete(QUICK_KEY),
            s if s >= 500 => {
                sdk::warn!("HTTP {s} when asked about the Quick Connect code");
                return Err(instruction(&quick.code));
            }
            s => return Err(sdk::answered_error("Jellyfin", server, s)),
        }
    }
    // Servers before 10.9 start a request with GET.
    let start = |method: &str| sdk::fetch_from("Jellyfin", server, &quick_request(method, format!("{server}/QuickConnect/Initiate"), device_id, None));
    let mut r = start("POST")?;
    if r.status == 405 {
        r = start("GET")?;
    }
    match r.status {
        401 => return Err(quick_off()),
        404 => return Err(sdk::wrong_server("Jellyfin", server)),
        _ if !r.ok() => return Err(sdk::answered_error("Jellyfin", server, r.status)),
        _ => {}
    }
    let answer: QuickAnswer = serde_json::from_str(&r.body).map_err(unreadable)?;
    if answer.secret.is_empty() || answer.code.is_empty() {
        return Err(sdk::wrong_server("Jellyfin", server));
    }
    let quick = Quick { server: server.to_string(), secret: answer.secret, code: answer.code };
    host::kv_set(QUICK_KEY, serde_json::to_string(&quick).unwrap_or_default().as_bytes());
    Err(instruction(&quick.code))
}

/// The code is entered in Jellyfin's own settings, which the server's address does not lead
/// to, so the ask has no link. Jellyfin's TV app has no place to enter one.
fn instruction(code: &str) -> String {
    sdk::ask(sdk::Ask {
        // Translators: {code} is a short code. Settings and Quick Connect are names in Jellyfin. "Refresh now" is the button on the plugin's page on the TV.
        say: t!("Sign in: on a phone or computer signed in to Jellyfin, open Settings, then Quick Connect, and enter {code}, then press Refresh now here.", code = code),
        link: None,
        code: Some(code.to_string()),
        // Translators: shown on the TV with the code.
        after: Some(t!("On a phone or computer signed in to Jellyfin, open Settings, then Quick Connect, and enter this code.")),
        watch: true,
        code_key: Some(QUICK_KEY.into()),
    })
}

impl Session {
    /// Reuse the cached token; sign in again when there is none or the server rejects it. With
    /// no username that is by Quick Connect, which only `may_ask` starts; without it there is
    /// no session yet.
    fn connect(may_ask: bool) -> Result<Option<Session>, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let server = host::server_setting("server", &t!("server address"))?;
        let username = host::setting("username").map(|u| u.trim().to_string()).unwrap_or_default();
        let device_id = device_id();
        // The saved session belongs to one server and user; another of either signs in afresh.
        let owner = format!("{server}\n{username}");
        if host::kv_get_string("session_for").as_deref() == Some(owner.as_str())
            && let (Some(token), Some(user_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"))
        {
            let mut s = Session { server: server.clone(), token, user_id, device_id: device_id.clone(), latest_excludes: Vec::new(), app: App::chosen() };
            if let Some(user) = s.still_signed_in()? {
                s.latest_excludes = user.latest_excludes;
                return Ok(Some(s));
            }
        }
        if username.is_empty() {
            if !may_ask {
                return Ok(None);
            }
            let auth = quick_connect(&server, &device_id)?;
            return Ok(Some(Session::keep(server, auth, &owner, device_id)));
        }
        let auth = Session::sign_in(&server, &username, &device_id, || t!("Jellyfin rejected the username or password. Check them in the plugin's settings."))?;
        Ok(Some(Session::keep(server, auth, &owner, device_id)))
    }

    /// The sign-in a refresh left, for a call that may run beside a refresh. It reads the store
    /// and never writes it, so it neither signs in nor forgets a token.
    fn kept() -> Result<Session, String> {
        const NONE: &str = "there is no sign-in in use; the next refresh makes one";
        let server = host::setting("server").filter(|s| !s.trim().is_empty()).map(|s| sdk::server_address(&s)).ok_or("the server address is not set")?;
        let username = host::setting("username").map(|u| u.trim().to_string()).unwrap_or_default();
        if host::kv_get_string("session_for").as_deref() != Some(format!("{server}\n{username}").as_str()) {
            return Err(NONE.into());
        }
        let (Some(token), Some(user_id), Some(device_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"), host::kv_get_string("device_id")) else {
            return Err(NONE.into());
        };
        Ok(Session { server, token, user_id, device_id, latest_excludes: Vec::new(), app: App::chosen() })
    }

    /// Marks an item played for the signed-in user, at the older address or, when the server
    /// does not know it, at the newer one.
    fn mark_played(&self, item_id: &str) -> Result<(), String> {
        let id = sdk::url_encode_plus(item_id);
        let post = |path: String| {
            let request = HttpRequest { method: "POST".into(), ..self.request(&path) };
            sdk::fetch_from("Jellyfin", &self.server, &request).map_err(|_| format!("Jellyfin did not answer when asked to mark {item_id} as played"))
        };
        let mut answer = post(format!("/Users/{}/PlayedItems/{id}", self.user_id))?;
        if answer.status == 404 {
            answer = post(format!("/UserPlayedItems/{id}?userId={}", self.user_id))?;
        }
        if answer.ok() { Ok(()) } else { Err(format!("Jellyfin answered HTTP {} when asked to mark {item_id} as played", answer.status)) }
    }

    /// Remembers a sign-in for the server and user it was made for.
    fn keep(server: String, auth: AuthResponse, owner: &str, device_id: String) -> Session {
        remember(&auth, owner);
        Session { server, token: auth.access_token, user_id: auth.user.id, device_id, latest_excludes: auth.user.configuration.latest_excludes, app: App::chosen() }
    }

    /// The item's poster, where the server says it has one. An episode of a show has its show's,
    /// and so has a season with none of its own.
    fn poster(&self, it: &MediaItem) -> Option<String> {
        let own = || it.image_tags.contains_key("Primary").then(|| self.image(&it.id, "Primary", "maxHeight=600"));
        let shows = || it.series_id.as_deref().filter(|_| it.series_image_tag.is_some()).map(|series| self.image(series, "Primary", "maxHeight=600"));
        match it.kind.as_str() {
            "Episode" if it.series_id.is_some() => shows(),
            "Season" => own().or_else(shows),
            _ => own(),
        }
    }

    /// The user's libraries that may hold films and shows, in the server's order, without those
    /// the user leaves out of what is newest. When the server will not list them, the list last
    /// read for this server and user stands in, and without one the newest share one row.
    fn libraries(&self) -> Vec<Library> {
        let listed = self.listed_libraries("", |view| (1..=64).contains(&view.id.len()) && !view.name.trim().is_empty());
        let left_out = |library: &Library| self.latest_excludes.iter().any(|id| same_id(id, &library.id));
        // A view that groups libraries shows the newest of all of them, even one left out. The
        // one row leaves such a library out, so it is used instead.
        let hidden_left_out = self.latest_excludes.iter().any(|id| !listed.iter().any(|library| same_id(id, &library.id)));
        if hidden_left_out && listed.iter().any(|library| library.kind == "UserView") {
            sdk::info!("a view groups libraries and one may be left out of the newest; the newest share one row");
            return Vec::new();
        }
        listed.into_iter().filter(|library| !left_out(library)).collect()
    }

    /// The year each show of these episodes came out, in one request. Without it an episode
    /// has no year, since its own is not its show's.
    fn show_years<'a>(&self, episodes: impl Iterator<Item = &'a MediaItem>) -> ShowYears {
        let mut ids: Vec<&str> = episodes.filter(|it| it.kind == "Episode").filter_map(|it| it.series_id.as_deref()).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return ShowYears::default();
        }
        let path = format!("/Users/{}/Items?Ids={}&EnableImages=false&EnableUserData=false&EnableTotalRecordCount=false", self.user_id, ids.iter().map(|id| sdk::url_encode_plus(id)).collect::<Vec<_>>().join(","));
        match self.get_json::<ItemsResponse>(&path) {
            Ok(shows) => ShowYears(shows.items.into_iter().filter_map(|s| Some((s.id, i32::try_from(s.year?).ok()?))).collect()),
            Err(_) => ShowYears::default(),
        }
    }

    fn resume_item(&self, it: &MediaItem) -> Item {
        let is_episode = it.kind == "Episode";
        let title = if is_episode { it.series_name.clone().unwrap_or_else(|| it.name.clone()) } else { it.name.clone() };
        let subtitle = if is_episode { Some(it.name.clone()) } else { it.overview.as_ref().map(|o| first_sentence(o)) };
        let duration_ms = it.runtime_ticks.map(|t| t / 10_000);
        let position_ms = it.user_data.as_ref().and_then(|u| u.position_ticks).map(|t| t / 10_000).filter(|&p| p > 0);
        let progress = match (position_ms, duration_ms) {
            (Some(p), Some(d)) if d > 0 => Some((p as f32 / d as f32).clamp(0.0, 1.0)),
            _ => None,
        };
        let thumbnail = if is_episode {
            it.image_tags.contains_key("Primary").then(|| self.image(&it.id, "Primary", "maxWidth=960"))
        } else {
            (!it.backdrop_tags.is_empty()).then(|| self.image(&it.id, "Backdrop/0", "maxWidth=1280"))
        };
        let poster = self.poster(it);
        with_facts(it, Item {
            id: format!("resume:{}", it.id),
            kind: ItemKind::Resume,
            title,
            subtitle,
            season: it.season.map(|n| n.to_string()),
            episode: it.episode.map(|n| n.to_string()),
            duration_ms,
            position_ms,
            progress,
            last_used_ms: it.user_data.as_ref().and_then(|u| u.last_played.as_deref()).and_then(parse_iso8601),
            poster,
            thumbnail,
            action: open(it, self.app),
            ..Default::default()
        })
    }

    /// The next episode of a show, dated by the last time an episode of its series was finished.
    fn next_up_item(&self, it: &MediaItem, finished: &Finished) -> Item {
        let mut item = self.resume_item(it);
        item.id = format!("next:{}", it.id);
        item.last_used_ms = finished.at(it.series_id.as_deref());
        item
    }

    fn latest_item(&self, it: &MediaItem) -> Item {
        let (is_episode, of_a_show) = (it.kind == "Episode", it.is_part_of_a_show());
        // A season's own number is where an episode's is. Lounge words a season by it, and one
        // without a number, as Specials is, keeps its name.
        let numbered = it.kind == "Season" && it.episode.is_some_and(|n| n > 0);
        with_facts(it, Item {
            id: format!("latest:{}", it.id),
            kind: ItemKind::Program,
            // An episode or a season goes under its show's name, with its own beneath.
            title: if of_a_show { it.series_name.clone().unwrap_or_else(|| it.name.clone()) } else { it.name.clone() },
            subtitle: if numbered { None } else if of_a_show { Some(it.name.clone()) } else { it.year.map(|y| y.to_string()) },
            season: if numbered { it.episode } else { it.season.filter(|_| is_episode) }.map(|n| n.to_string()),
            episode: it.episode.filter(|_| is_episode).map(|n| n.to_string()),
            duration_ms: it.runtime_ticks.map(|t| t / 10_000).filter(|&d| d > 0),
            added_ms: it.added_ms(),
            poster: self.poster(it),
            thumbnail: (!it.backdrop_tags.is_empty()).then(|| self.image(&it.id, "Backdrop/0", "maxWidth=1280")),
            row: Some("recent".into()),
            action: open(it, self.app),
            ..Default::default()
        })
    }

    /// An item at `place` in what the server lists as newest. Its weight keeps the server's order,
    /// since a show stands there by its newest episode.
    fn newest_item(&self, it: &MediaItem, place: usize, now_ms: i64) -> Item {
        let mut item = self.latest_item(it);
        item.is_new = sdk::new_this_week(item.added_ms, now_ms);
        item.weight = -(place as i32);
        item
    }

    /// A favourite movie or show; `weight` keeps the row in the order the server gave.
    fn favourite_item(&self, it: &MediaItem, weight: i32) -> Item {
        let mut item = self.latest_item(it);
        item.id = format!("fav:{}", it.id);
        item.row = Some("favourites".into());
        item.weight = weight;
        item
    }
}

impl Api for Session {
    const SERVICE: &'static str = "Jellyfin";
    const ROOT: &'static str = "";
    /// Every Jellyfin reads `Authorization`; newer servers ignore `X-Emby-Authorization` and
    /// `api_key` unless legacy authorization is switched on.
    const AUTHORIZATION: &'static str = "Authorization";

    fn server(&self) -> &str {
        &self.server
    }

    fn user(&self) -> &str {
        &self.user_id
    }

    fn device(&self) -> &str {
        &self.device_id
    }

    fn token(&self) -> &str {
        &self.token
    }
}

/// Adds what the server knows of `it` that no tile draws.
fn with_facts(it: &MediaItem, mut item: Item) -> Item {
    // An episode's or a season's year is its own, not its show's, so it is left out.
    item.year = it.year.filter(|_| !it.is_part_of_a_show()).and_then(|y| i32::try_from(y).ok());
    item.genres = it.genres.iter().take(sdk::FACT_GENRES).cloned().collect();
    item.summary = it.overview.as_deref().map(str::trim).filter(|o| !o.is_empty()).map(|o| o.chars().take(sdk::FACT_SUMMARY).collect());
    item
}

/// The year each show came out, by the show's id.
#[derive(Default)]
struct ShowYears(HashMap<String, i32>);

impl ShowYears {
    /// Gives an episode its show's year, which is how Lounge tells two shows of one name apart.
    fn give(&self, it: &MediaItem, mut item: Item) -> Item {
        if it.kind == "Episode" {
            item.year = it.series_id.as_ref().and_then(|s| self.0.get(s)).copied();
        }
        item
    }
}

/// Opens the item's page in `app`. Jellyfin's start screen takes an item id the way the app's own
/// Watch Next entries pass it; the others take a view of an address of their own. CrustyFin takes
/// nothing from another app, so it is only started.
fn open(item: &MediaItem, app: App) -> Action {
    let id = sdk::url_encode_plus(&item.id);
    let view = match app {
        App::CrustyFin => return Action { launch: Some(app.package().into()), title: Some(item.name.clone()), ..Default::default() },
        App::Jellyfin => format!("intent:#Intent;component={APP_PACKAGE}/org.jellyfin.androidtv.ui.startup.StartupActivity;S.ItemId={id};end"),
        // Wholphin reads the id as a UUID, which goes with its dashes.
        App::Wholphin => own("wholphin", &format!("view?itemId={}", sdk::url_encode_plus(&dashed(&item.id))), app),
        App::Moonfin => own("moonfin", &format!("item?id={id}"), app),
        App::Fladder => own("fladder", &format!("details?id={id}"), app),
        App::Streamyfin => {
            // A season lands on its show with that season picked, which takes both.
            let season = match (item.kind.as_str(), &item.series_id, item.episode) {
                ("Season", Some(series), Some(number)) => format!("&seriesId={}&seasonIndex={number}", sdk::url_encode_plus(series)),
                _ => String::new(),
            };
            own("streamyfin", &format!("topshelf/item?id={id}&type={}{season}", sdk::url_encode_plus(&item.kind)), app)
        }
        // The id is part of the path, where Calypso reads a plus as a plus.
        App::Calypso => own("calypso", &format!("title/{}", sdk::url_encode(&item.id)), app),
    };
    Action { view: Some(view), fallback_launch: Some(app.package().into()), title: Some(item.name.clone()), ..Default::default() }
}

/// `text` with `next` after it. A script written without spaces, which ends a sentence with `。`, gets none between them.
fn followed(mut text: String, next: &str) -> String {
    if !text.ends_with('。') {
        text.push(' ');
    }
    text + next
}

/// A view of `scheme://rest` that only `app` is asked to open.
fn own(scheme: &str, rest: &str, app: App) -> String {
    format!("intent://{rest}#Intent;scheme={scheme};package={};end", app.package())
}

/// A Jellyfin id of 32 hex digits as the UUID it is, in five groups; any other id as it came.
fn dashed(id: &str) -> String {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return id.to_string();
    }
    format!("{}-{}-{}-{}-{}", &id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..])
}

#[cfg(test)]
mod tests;
