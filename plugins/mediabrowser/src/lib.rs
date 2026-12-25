//! What the Jellyfin and Emby plugins share. Both servers still speak the API of the one they
//! grew from, so the requests, the answers and the sign-in differ only in a few names.

use lounge_plugin_sdk::{self as sdk, host, HttpRequest, HttpResponse};

mod items;
mod libraries;
mod search;

pub use items::*;
pub use libraries::*;
pub use search::*;

/// The client header. It names this TV by an id of its own, since the server signs out an older
/// session of the same user and id.
pub fn auth_header(device_id: &str) -> String {
    format!("MediaBrowser Client=\"Lounge\", Device=\"Android TV\", DeviceId=\"{device_id}\", Version=\"{}\"", env!("CARGO_PKG_VERSION"))
}

/// This TV's device id, made the first time from the TV's chance and kept as it is, since the
/// sign-in was made with it. A Lounge with no chance to give gets one from the clock.
pub fn device_id() -> String {
    host::kv_get_string("device_id").unwrap_or_else(|| {
        let id = match host::random() {
            Some(bytes) => format!("lounge-{}", bytes[..16].iter().map(|b| format!("{b:02x}")).collect::<String>()),
            None => format!("lounge-{:x}", host::now_ms()),
        };
        host::kv_set("device_id", id.as_bytes());
        id
    })
}

/// The keys of the store that hold a sign-in and what was read of the server with it, for a
/// manifest's `sign_in_keys`. The device id is this TV's own and stays.
pub const SIGN_IN_KEYS: [&str; 6] = ["token", "user_id", "session_for", LIBRARIES_KEY, NEXT_LIBRARY_KEY, GENRES_KEY];

/// Keeps a sign-in for the server and user it was made for.
pub fn remember(auth: &AuthResponse, owner: &str) {
    host::kv_set("token", auth.access_token.as_bytes());
    host::kv_set("user_id", auth.user.id.as_bytes());
    host::kv_set("session_for", owner.as_bytes());
}

/// How many favourites the row of them holds.
pub const FAVOURITES: i64 = 60;

/// A plugin's session with its server. The plugin says how its server differs and where the
/// session keeps its parts; the requests, and the reading of their answers, are made here.
pub trait Api {
    /// The server's name, as messages give it.
    const SERVICE: &'static str;
    /// What comes between the server's address and the path of a request.
    const ROOT: &'static str;
    /// The header that carries the client header and the token.
    const AUTHORIZATION: &'static str;

    fn server(&self) -> &str;
    fn user(&self) -> &str;
    fn device(&self) -> &str;
    fn token(&self) -> &str;

    /// Signs in with a username and the password in the plugin's settings. `refused` is the
    /// message for a server that turns them down.
    fn sign_in(server: &str, username: &str, device_id: &str, refused: impl FnOnce() -> String) -> Result<AuthResponse, String> {
        let password = host::secret("password").unwrap_or_default();
        let body = serde_json::json!({ "Username": username, "Pw": password }).to_string();
        let req = HttpRequest {
            method: "POST".into(),
            url: format!("{server}{}/Users/AuthenticateByName", Self::ROOT),
            headers: [("Content-Type".to_string(), "application/json".to_string()), (Self::AUTHORIZATION.to_string(), auth_header(device_id))].into_iter().collect(),
            body: Some(body),
            timeout_ms: 0,
            ..Default::default()
        };
        let response = sdk::fetch_from(Self::SERVICE, server, &req)?;
        match response.status {
            401 => return Err(refused()),
            404 => return Err(sdk::wrong_server(Self::SERVICE, server)),
            _ if !response.ok() => return Err(sdk::answered_error(Self::SERVICE, server, response.status)),
            _ => {}
        }
        serde_json::from_str(&response.body).map_err(|e| {
            sdk::warn!("unexpected sign-in response: {e}");
            sdk::wrong_server(Self::SERVICE, server)
        })
    }

    /// The user's settings while the server still takes the kept token. When it no longer does,
    /// or no longer has the user, the token is forgotten and there is nothing. Any other answer
    /// may come from a proxy or a server that is starting, and leaves the token as it is.
    fn still_signed_in(&self) -> Result<Option<UserConfiguration>, String> {
        let probe = sdk::fetch_from(Self::SERVICE, self.server(), &self.request(&format!("/Users/{}", self.user())))?;
        if probe.ok() {
            return Ok(Some(serde_json::from_str::<User>(&probe.body).unwrap_or_default().configuration));
        }
        if probe.status == 401 || (probe.status == 404 && self.answers()) {
            host::kv_delete("token");
            host::kv_delete("user_id");
            return Ok(None);
        }
        Err(sdk::answered_error(Self::SERVICE, self.server(), probe.status))
    }

    /// Whether the server itself is answering, and not something in front of it.
    fn answers(&self) -> bool {
        let info = HttpRequest::get(format!("{}{}/System/Info/Public", self.server(), Self::ROOT)).header("Accept", "application/json");
        sdk::fetch_from(Self::SERVICE, self.server(), &info).is_ok_and(|r| r.ok() && serde_json::from_str::<serde_json::Value>(&r.body).is_ok_and(|info| info["Id"].is_string()))
    }

    fn request(&self, path: &str) -> HttpRequest {
        HttpRequest::get(format!("{}{}{}", self.server(), Self::ROOT, path))
            .header(Self::AUTHORIZATION, &format!("{}, Token=\"{}\"", auth_header(self.device()), self.token()))
            .header("Accept", "application/json")
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let r = sdk::fetch_from(Self::SERVICE, self.server(), &self.request(path))?;
        self.read_json(path, r)
    }

    /// The server's answer read as JSON. `what` names the request in the log, so it is the
    /// path only where the path holds nothing the person typed.
    fn read_json<T: serde::de::DeserializeOwned>(&self, what: &str, r: HttpResponse) -> Result<T, String> {
        if !r.ok() {
            sdk::warn!("HTTP {} for {what}", r.status);
            return Err(sdk::answered_error(Self::SERVICE, self.server(), r.status));
        }
        serde_json::from_str(&r.body).map_err(|e| {
            sdk::warn!("unexpected response for {what}: {e}");
            sdk::unreadable(Self::SERVICE, self.server())
        })
    }

    /// The address of an item's picture. Pictures are asked for as JPEG: a poster kept as PNG is
    /// many times the bytes and far slower to decode.
    fn image(&self, item_id: &str, kind: &str, size: &str) -> String {
        format!("{}{}/Items/{item_id}/Images/{kind}?{size}&quality=90&format=jpg", self.server(), Self::ROOT)
    }

    /// What the user has started and not finished.
    fn resume(&self) -> Result<Vec<MediaItem>, String> {
        let resume: ItemsResponse = self.get_json(&format!(
            "/Users/{}/Items/Resume?Limit=24&Recursive=true&MediaTypes=Video&Fields=Overview,Genres,ParentId,SeriesInfo,RunTimeTicks&EnableImageTypes=Primary,Backdrop,Thumb&EnableTotalRecordCount=false",
            self.user()
        ))?;
        Ok(resume.items)
    }

    /// The next episode of each show the user watches, leaving out any already started.
    fn next_up(&self) -> Result<Vec<MediaItem>, String> {
        let next_up: ItemsResponse = self.get_json(&format!("/Shows/NextUp?UserId={}&Limit=24&EnableResumable=false&EnableImageTypes=Primary,Backdrop,Thumb&EnableTotalRecordCount=false", self.user()))?;
        Ok(not_started(next_up.items))
    }

    /// When the user last finished an episode of each show, from their latest plays.
    fn finished(&self) -> Result<Finished, String> {
        let played: ItemsResponse = self.get_json(&format!(
            "/Users/{}/Items?Recursive=true&IncludeItemTypes=Episode&IsPlayed=true&SortBy=DatePlayed&SortOrder=Descending&Limit=200&EnableImages=false&EnableTotalRecordCount=false",
            self.user()
        ))?;
        Ok(Finished::from_plays(&played.items))
    }

    /// The user's favourite films and shows in alphabetical order. With more of them than the
    /// row holds, it is the ones newest to the library, newest first, so the row does not stay
    /// at the start of the alphabet.
    fn favourites(&self) -> Result<Vec<MediaItem>, String> {
        let listed = |order: &str| {
            format!("/Users/{}/Items?Recursive=true&IsFavorite=true&IncludeItemTypes=Movie,Series&{order}&Limit={FAVOURITES}&Fields=Overview,Genres,DateCreated&EnableImageTypes=Primary,Backdrop", self.user())
        };
        let by_name: ItemsResponse = self.get_json(&listed("SortBy=SortName"))?;
        if by_name.total.is_none_or(|total| total <= FAVOURITES) {
            return Ok(by_name.items);
        }
        // Without the newest the row stays as it would have been.
        let newest = self.get_json::<ItemsResponse>(&listed("SortBy=DateCreated,SortName&SortOrder=Descending&EnableTotalRecordCount=false"));
        Ok(newest.map_or(by_name.items, |newest| newest.items))
    }

    /// The user's libraries that may hold films and shows and that `fits` takes, in the server's
    /// order, listed with `query` after the path. When the server will not list them, the list
    /// last read for this server and user stands in, and without one there are none.
    fn listed_libraries(&self, query: &str, fits: impl Fn(&Library) -> bool) -> Vec<Library> {
        let owner = format!("{}\n{}", self.server(), self.user());
        match self.get_json::<LibrariesResponse>(&format!("/Users/{}/Views{query}", self.user())) {
            Ok(views) => {
                let listed: Vec<Library> = views
                    .items
                    .into_iter()
                    .filter(|view| view.holds_films_or_shows() && fits(view))
                    .take(KEPT_LIBRARIES)
                    .map(|view| Library { name: view.name.trim().chars().take(KEPT_NAME_CHARS).collect(), ..view })
                    .collect();
                let kept = KeptLibraries { owner, libraries: listed };
                let bytes = serde_json::to_vec(&kept).unwrap_or_default();
                if host::kv_get(LIBRARIES_KEY).as_deref() != Some(bytes.as_slice()) {
                    host::kv_set(LIBRARIES_KEY, &bytes);
                }
                kept.libraries
            }
            Err(_) => match host::kv_get(LIBRARIES_KEY).and_then(|v| serde_json::from_slice::<KeptLibraries>(&v).ok()).filter(|kept| kept.owner == owner) {
                Some(kept) => {
                    sdk::info!("the libraries could not be listed; the {} listed before stand in", kept.libraries.len());
                    kept.libraries
                }
                None => Vec::new(),
            },
        }
    }

    /// The names of the server's genres, read again once a day. A read that fails or lists none
    /// leaves the names kept before, or none. After two failures in a row the next try waits a while, so
    /// a server that will not list them does not hold up every search.
    fn genres(&self) -> Vec<String> {
        let owner = format!("{}\n{}", self.server(), self.user());
        let kept: Option<KeptGenres> = host::kv_get(GENRES_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|kept: &KeptGenres| kept.owner == owner);
        let now = host::now_ms();
        if let Some(kept) = kept.as_ref().filter(|kept| (0..GENRES_KEPT_MS).contains(&(now - kept.at_ms))) {
            return kept.names.clone();
        }
        let path = format!("/Genres?userId={}&IncludeItemTypes=Movie,Series&EnableImages=false&EnableTotalRecordCount=false", self.user());
        let request = HttpRequest { timeout_ms: GENRES_WAIT_MS, ..self.request(&path) };
        match sdk::fetch_from(Self::SERVICE, self.server(), &request).and_then(|answer| self.read_json::<GenresResponse>(&path, answer)) {
            Ok(listed) => {
                let names: Vec<String> = listed.items.into_iter().map(|genre| genre.name).filter(|name| !name.trim().is_empty()).take(KEPT_GENRES).collect();
                // A server still reading its library lists none, so an empty list is asked for again
                // soon, and the names kept before serve until then.
                let at_ms = if names.is_empty() { now - GENRES_KEPT_MS + GENRES_RETRY_MS } else { now };
                let names = if names.is_empty() { kept.map(|kept| kept.names).unwrap_or_default() } else { names };
                let keep = KeptGenres { owner, at_ms, names, failed: false };
                host::kv_set(GENRES_KEY, serde_json::to_string(&keep).unwrap_or_default().as_bytes());
                keep.names
            }
            Err(_) => {
                // One failure may be a server waking up, so the next search asks again. After a
                // second the names are dated to serve until the next try is due.
                let wait = if kept.as_ref().is_some_and(|kept| kept.failed) { GENRES_RETRY_MS } else { 0 };
                let names = kept.map(|kept| kept.names).unwrap_or_default();
                let keep = KeptGenres { owner, at_ms: now - GENRES_KEPT_MS + wait, names, failed: true };
                host::kv_set(GENRES_KEY, serde_json::to_string(&keep).unwrap_or_default().as_bytes());
                keep.names
            }
        }
    }

    /// What a search finds with the kept sign-in, which it never renews or forgets: what is so
    /// named, then what the library files under a genre or a year the search names. A refused
    /// sign-in finds nothing, and the next refresh signs in again.
    fn find(&self, query: &str, limit: u32) -> Result<Vec<MediaItem>, String> {
        let limit = limit.clamp(1, 50) as usize;
        let started = host::now_ms();
        let path = format!(
            "/Users/{}/Items?searchTerm={}&Recursive=true&IncludeItemTypes=Movie,Series,Episode&Limit={limit}&Fields=Overview,Genres,SeriesInfo&EnableTotalRecordCount=false",
            self.user(),
            sdk::url_encode_plus(query),
        );
        let answer = sdk::fetch_from(Self::SERVICE, self.server(), &self.request(&path))?;
        if answer.status == 401 {
            sdk::warn!("the kept sign-in was refused at search; the next refresh signs in again");
            return Ok(Vec::new());
        }
        let mut found: ItemsResponse = self.read_json("a search by name", answer)?;
        // What a genre or a year brings comes after what is so named, best rated first. A slow
        // server is asked no more.
        let room = found.items.len() < limit && host::now_ms() - started < NAMES_SLOW_MS;
        if let Some(kind) = room.then(|| kind_filter(query, || self.genres())).flatten() {
            let path = format!(
                "/Users/{}/Items?{kind}&Recursive=true&IncludeItemTypes=Movie,Series&SortBy=CommunityRating,SortName&SortOrder=Descending&Limit={limit}&Fields=Overview,Genres,SeriesInfo&EnableTotalRecordCount=false",
                self.user(),
            );
            let request = HttpRequest { timeout_ms: KIND_WAIT_MS, ..self.request(&path) };
            match sdk::fetch_from(Self::SERVICE, self.server(), &request).and_then(|answer| self.read_json::<ItemsResponse>("a search by genre and year", answer)) {
                Ok(of_kind) => {
                    for it in of_kind.items {
                        if found.items.len() < limit && !found.items.iter().any(|named| named.id == it.id) {
                            found.items.push(it);
                        }
                    }
                }
                Err(e) => sdk::warn!("the search by genre and year failed: {e}"),
            }
        }
        Ok(found.items)
    }
}
