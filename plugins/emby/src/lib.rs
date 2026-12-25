//! Emby plugin: signs in with the user's credentials, publishes resume points and the next
//! episode of each show into Continue watching, the newest library additions and the user's
//! favourites into rows of their own, and searches the library. Items open in the Emby for
//! Android TV app. Emby and Jellyfin share one API, and `lounge_mediabrowser` holds what the
//! two plugins do alike.

use lounge_mediabrowser::{device_id, first_sentence, read_libraries, remember, row_name, same_id, Api, Finished, Library, MediaItem, MAX_ROWS};
use lounge_plugin_sdk::{self as sdk, host, parse_iso8601, t, Action, Deed, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowStyle, RowSpec, SettingKind, SettingSpec, Told};

pub struct Emby;

const APP_PACKAGE: &str = "tv.emby.embyatv";

impl sdk::Plugin for Emby {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.emby".into(),
            name: "Emby".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Continue watching, recently added and favourites from your Emby server."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content, Kind::Search],
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![
                RowSpec { id: "recent".into(), title: t!("Recently added on Emby"), style: RowStyle::Poster },
                RowSpec { id: "favourites".into(), title: t!("Favourites on Emby"), style: RowStyle::Poster },
            ],
            settings: vec![
                SettingSpec { key: "server".into(), label: t!("Server address"), kind: SettingKind::Url, required: true, help: Some(t!("Like http://192.168.0.10:8096")), default: None, ..Default::default() },
                SettingSpec { key: "username".into(), label: t!("Username"), kind: SettingKind::Text, required: true, help: None, default: None, ..Default::default() },
                SettingSpec { key: "password".into(), label: t!("Password"), kind: SettingKind::Password, required: false, help: None, default: None, ..Default::default() },
            ],
            homepage: Some("https://emby.media".into()),
            self_signed_servers: false,
            for_apps: vec![APP_PACKAGE.into()],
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

    /// Marks played at the server what the person marked as watched among the things to continue.
    fn told(told: &[Told]) -> Result<(), String> {
        let mut marked: Vec<&str> = told
            .iter()
            .filter(|done| done.what == Deed::Watched)
            .filter_map(|done| done.item.strip_prefix("resume:").or_else(|| done.item.strip_prefix("next:")))
            .filter(|id| !id.is_empty())
            .collect();
        marked.sort_unstable();
        marked.dedup();
        if marked.is_empty() {
            return Ok(());
        }
        let session = Session::kept()?;
        let mut failed = Vec::new();
        for id in &marked {
            let path = format!("/Users/{}/PlayedItems/{}", session.user_id, sdk::url_encode_plus(id));
            let request = HttpRequest { method: "POST".into(), ..session.request(&path) };
            match host::fetch(&request) {
                Ok(answer) if answer.ok() => {}
                Ok(answer) => failed.push(format!("HTTP {} for {id}", answer.status)),
                Err(e) => failed.push(format!("{id} not sent: {e}")),
            }
        }
        sdk::info!("marked {} of {} as played at {}", marked.len() - failed.len(), marked.len(), sdk::redact_url(&session.server));
        if failed.is_empty() { Ok(()) } else { Err(format!("Emby did not mark everything as played: {}", failed.join("; "))) }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let session = Session::connect()?;
        let mut items = Vec::new();
        for it in session.resume()? {
            items.push(session.resume_item(&it));
        }
        let next_up = session.next_up()?;
        if !next_up.is_empty() {
            let finished = session.finished()?;
            for it in next_up {
                items.push(session.next_up_item(&it, &finished));
            }
        }
        // Everything the refresh cannot do without comes before the rows of each library, which
        // may use up the refresh's fetches.
        let favourites = session.favourites()?;
        let latest_path = format!(
            "/Users/{}/Items/Latest?Limit=20&IncludeItemTypes=Movie,Series&Fields=Overview,Genres,DateCreated,DateLastMediaAdded&EnableImageTypes=Primary,Backdrop",
            session.user_id
        );
        let libraries = session.libraries();
        if libraries.len() < 2 {
            for (i, it) in session.get_json::<Vec<MediaItem>>(&latest_path)?.iter().enumerate() {
                items.push(session.newest_item(it, i, ctx.now_ms));
            }
        } else {
            if libraries.len() > MAX_ROWS {
                sdk::info!("{} libraries of films and shows; rows are made for the first {MAX_ROWS}", libraries.len());
            }
            let libraries = &libraries[..libraries.len().min(MAX_ROWS)];
            for (library, newest) in read_libraries(libraries, |library| session.get_json(&format!("{latest_path}&ParentId={}", sdk::url_encode_plus(&library.id)))) {
                let row = format!("library:{}", library.id);
                items.push(Item::new_row(&row, library_title(&library.name)).styled(RowStyle::Poster));
                for (i, it) in newest.iter().enumerate() {
                    let mut item = session.newest_item(it, i, ctx.now_ms);
                    item.row = Some(row.clone());
                    items.push(item);
                }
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
    /// good one it finds nothing, and the next refresh signs in again. A genre or a year in the
    /// search also brings what the library files under it.
    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let Ok(session) = Session::kept() else { return Ok(Vec::new()) };
        Ok(session.find(query, limit)?.iter().map(|it| session.latest_item(it)).collect())
    }
}

sdk::export_plugin!(Emby);

struct Session {
    server: String,
    token: String,
    user_id: String,
    device_id: String,
    /// The ids of the libraries the user leaves out of what is newest.
    latest_excludes: Vec<String>,
}

/// A library row's heading, with the library's name cut short to fit.
fn library_title(name: &str) -> String {
    let name = row_name(name);
    // Translators: a row's title on the TV's home. {library} is the name of a library on the Emby server, such as Movies.
    t!("Recently added in {library} on Emby", library = name)
}

/// Whether the saved session is for this server and user. A session saved with the spaces
/// typed around the username is the same user's.
fn session_is_for(server: &str, username: &str) -> bool {
    host::kv_get_string("session_for").is_some_and(|kept| kept.split_once('\n').is_some_and(|(kept_server, kept_user)| kept_server == server && kept_user.trim() == username))
}

impl Session {
    /// Reuse the cached token; sign in again when there is none or the server rejects it.
    fn connect() -> Result<Session, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let server = host::server_setting("server", &t!("server address"))?;
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let username = host::required_setting("username", &t!("username"))?.trim().to_string();
        let device_id = device_id();
        // The saved session belongs to one server and user; another of either signs in afresh.
        let owner = format!("{server}\n{username}");
        if session_is_for(&server, &username)
            && let (Some(token), Some(user_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"))
        {
            let mut s = Session { server: server.clone(), token, user_id, device_id: device_id.clone(), latest_excludes: Vec::new() };
            if let Some(user) = s.still_signed_in()? {
                s.latest_excludes = user.latest_excludes;
                return Ok(s);
            }
        }
        let auth = Session::sign_in(&server, &username, &device_id, || t!("Emby rejected the username or password. Check them in the plugin's settings."))?;
        remember(&auth, &owner);
        Ok(Session { server, token: auth.access_token, user_id: auth.user.id, device_id, latest_excludes: auth.user.configuration.latest_excludes })
    }

    /// The session a refresh left in the store, read and never changed, for a call that may run
    /// alongside a refresh.
    fn kept() -> Result<Session, String> {
        let server = host::setting("server").map(|s| sdk::server_address(&s)).ok_or("the server address is not set")?;
        let username = host::setting("username").map(|u| u.trim().to_string()).ok_or("the username is not set")?;
        let none = "there is no sign-in in use; the next refresh makes one";
        if !session_is_for(&server, &username) {
            return Err(none.into());
        }
        let (Some(token), Some(user_id), Some(device_id)) = (host::kv_get_string("token"), host::kv_get_string("user_id"), host::kv_get_string("device_id")) else {
            return Err(none.into());
        };
        Ok(Session { server, token, user_id, device_id, latest_excludes: Vec::new() })
    }

    /// The user's libraries that may hold films and shows, in the server's order, without those
    /// the user leaves out of what is newest and any whose id is too long for a row's. When the
    /// server will not list them, the list last read for this server and user stands in, and
    /// without one the newest share one row.
    fn libraries(&self) -> Vec<Library> {
        let listed = self.listed_libraries("?IncludeExternalContent=false", |l| !l.id.is_empty() && l.id.len() <= 56);
        listed.into_iter().filter(|l| !self.latest_excludes.iter().any(|left_out| same_id(left_out, &l.id))).collect()
    }

    /// The item's poster: an episode's is its show's, and anything else's only where the server
    /// says it has one. Emby's reference gives no way to ask for the tag of an episode's show, so
    /// that one is not checked.
    fn poster(&self, it: &MediaItem) -> Option<String> {
        match it.series_id.as_deref().filter(|_| it.kind == "Episode") {
            Some(series) => Some(self.image(series, "Primary", "maxHeight=600")),
            None => it.image_tags.contains_key("Primary").then(|| self.image(&it.id, "Primary", "maxHeight=600")),
        }
    }

    /// The token as the TV sends it with an item's pictures, which are all on this server. It
    /// stays out of the addresses, so a new token does not download every picture again.
    fn picture_headers(&self, poster: &Option<String>, thumbnail: &Option<String>) -> std::collections::BTreeMap<String, String> {
        if poster.is_none() && thumbnail.is_none() {
            return Default::default();
        }
        [("X-Emby-Token".to_string(), self.token.clone())].into()
    }

    /// Opens the Emby app at its home, since the app has no link to an item.
    fn open(&self, item: &MediaItem) -> Action {
        Action { launch: Some(APP_PACKAGE.into()), title: Some(item.name.clone()), ..Default::default() }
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
            picture_headers: self.picture_headers(&poster, &thumbnail),
            poster,
            thumbnail,
            action: self.open(it),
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

    /// The next episode of a show, dated by the last time an episode of its series was finished.
    fn next_up_item(&self, it: &MediaItem, finished: &Finished) -> Item {
        let mut item = self.resume_item(it);
        item.id = format!("next:{}", it.id);
        item.last_used_ms = finished.at(it.series_id.as_deref());
        item
    }

    fn latest_item(&self, it: &MediaItem) -> Item {
        let is_episode = it.kind == "Episode";
        let poster = self.poster(it);
        let thumbnail = (!it.backdrop_tags.is_empty()).then(|| self.image(&it.id, "Backdrop/0", "maxWidth=1280"));
        with_facts(it, Item {
            id: format!("latest:{}", it.id),
            kind: ItemKind::Program,
            title: if is_episode { it.series_name.clone().unwrap_or_else(|| it.name.clone()) } else { it.name.clone() },
            subtitle: if is_episode { Some(it.name.clone()) } else { it.year.map(|y| y.to_string()) },
            season: it.season.map(|n| n.to_string()),
            episode: it.episode.map(|n| n.to_string()),
            duration_ms: it.runtime_ticks.map(|t| t / 10_000).filter(|&d| d > 0),
            added_ms: it.added_ms(),
            picture_headers: self.picture_headers(&poster, &thumbnail),
            poster,
            thumbnail,
            row: Some("recent".into()),
            action: self.open(it),
            ..Default::default()
        })
    }
}

impl Api for Session {
    const SERVICE: &'static str = "Emby";
    const ROOT: &'static str = "/emby";
    const AUTHORIZATION: &'static str = "X-Emby-Authorization";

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
    // An episode's year is its own, not its show's, so it is left out.
    item.year = it.year.filter(|_| it.kind != "Episode").and_then(|y| i32::try_from(y).ok());
    item.genres = it.genres.iter().take(sdk::FACT_GENRES).cloned().collect();
    item.summary = it.overview.as_deref().map(str::trim).filter(|o| !o.is_empty()).map(|o| o.chars().take(sdk::FACT_SUMMARY).collect());
    item
}

#[cfg(test)]
mod tests;
