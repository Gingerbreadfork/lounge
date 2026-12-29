//! The server.

use super::*;

/// How the plugin proves to Home Assistant who it is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Auth {
    /// A long-lived access token made in a person's profile.
    Token(String),
    /// The half-hour token of a sign-in made on a phone, and a name for the sign-in that stays
    /// the same each time that token is renewed.
    Session(String, String),
}

impl Auth {
    /// The `Authorization` header that goes with every request.
    pub(crate) fn header(&self) -> String {
        match self {
            Auth::Token(token) | Auth::Session(token, _) => format!("Bearer {token}"),
        }
    }
}

/// A sign-in made on a phone, kept between refreshes. Its access token lasts half an hour and
/// is renewed with the other for as long as Home Assistant allows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Session {
    /// The server it was made on, so a new address starts a new sign-in.
    pub(crate) base: String,
    /// The name this TV gave itself, which every renewal has to repeat.
    pub(crate) client: String,
    pub(crate) access: String,
    pub(crate) expires_ms: i64,
    pub(crate) refresh: String,
}

/// A sign-in that has been started on this TV and not yet finished on a phone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Started {
    base: String,
    pub(crate) client: String,
    landing: String,
    /// Sent with the link and checked when it comes back, so only this sign-in can finish it.
    pub(crate) state: String,
    /// Whether Home Assistant last answered it that the user is not let in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    refused: bool,
}

impl Started {
    /// The sign-in to offer for `base`, landing at `landing`: the one already offered while
    /// neither has changed, so the link on screen stays good while someone is using it.
    pub(crate) fn offer(kept: Option<Started>, base: &str, landing: &str, now_ms: i64) -> Started {
        match kept {
            Some(kept) if kept.base == base && kept.landing == landing => kept,
            _ => Started { base: base.into(), client: format!("{}/", origin(landing)), landing: landing.into(), state: fnv(&format!("{now_ms}\n{base}\n{landing}")), refused: false },
        }
    }

    /// The page on Home Assistant where the person signs in.
    pub(crate) fn link(&self) -> String {
        format!("{}/auth/authorize?client_id={}&redirect_uri={}&state={}", self.base, sdk::url_encode(&self.client), sdk::url_encode(&self.landing), self.state)
    }

    /// The code in what the landing page was opened with, when it answers this sign-in.
    pub(crate) fn code(&self, query: &str) -> Option<String> {
        let field = |name: &str| query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name).map(|(_, value)| decoded(value));
        (field("state").as_deref() == Some(self.state.as_str())).then(|| field("code")).flatten().filter(|code| !code.is_empty())
    }
}

/// What Home Assistant answers when it hands out or renews a token.
#[derive(Deserialize)]
struct Granted {
    access_token: String,
    #[serde(default)]
    expires_in: i64,
    #[serde(default)]
    refresh_token: Option<String>,
}

/// What became of asking Home Assistant for a token.
enum Grant {
    Given(Granted),
    /// It will not give one for this code or this sign-in again.
    Ended,
    /// It will give none while the user is switched off or kept to another network.
    Denied,
    Failed(String),
}

/// Asks for a token with the fields of `form`, which no sign-in goes with.
fn grant(base: &str, form: &[(&str, &str)]) -> Grant {
    let body = form.iter().map(|(key, value)| format!("{key}={}", sdk::url_encode(value))).collect::<Vec<_>>().join("&");
    let mut request = HttpRequest { method: "POST".into(), url: format!("{base}/auth/token"), headers: Default::default(), body: Some(body), timeout_ms: GRANT_TIMEOUT_MS, ..Default::default() };
    request.headers.insert("Content-Type".into(), "application/x-www-form-urlencoded".into());
    let response = match host::fetch(&request) {
        Ok(response) => response,
        Err(e) => {
            sdk::warn!("{e}");
            return Grant::Failed(sdk::didnt_answer(SERVICE, base));
        }
    };
    match response.status {
        200 => match serde_json::from_str::<Granted>(&response.body) {
            Ok(granted) if !granted.access_token.is_empty() => Grant::Given(granted),
            _ => Grant::Failed(sdk::unreadable(SERVICE, base)),
        },
        400 | 401 => {
            sdk::warn!("HTTP {} for /auth/token: {}", response.status, said(&response.body));
            Grant::Ended
        }
        403 if banned(&response) => Grant::Failed(sdk::tr(BLOCKED)),
        403 if response.body.contains("access_denied") => {
            sdk::warn!("HTTP 403 for /auth/token: {}", said(&response.body));
            Grant::Denied
        }
        403 => {
            sdk::warn!("HTTP 403 for /auth/token, not in Home Assistant's own words");
            Grant::Failed(turned_away(base))
        }
        404 => Grant::Failed(sdk::wrong_server(SERVICE, base)),
        status => Grant::Failed(sdk::answered_error(SERVICE, base, status)),
    }
}

/// A note that Home Assistant would not renew a sign-in for its user: when, which sign-in, and
/// how many times running. Every such answer counts towards a ban of this TV.
struct Denied {
    at_ms: i64,
    sign_in: String,
    times: u32,
}

impl Denied {
    /// The note kept, when it is of `session`. One that a clock running ahead dated is dated
    /// again, at `now_ms`.
    fn of(session: &Session, now_ms: i64) -> Option<Denied> {
        let kept = host::kv_get_string(DENIED_KEY)?;
        let mut parts = kept.split(' ');
        let mut denied = Denied { at_ms: parts.next()?.parse().ok()?, sign_in: parts.next()?.to_string(), times: parts.next()?.parse().ok()? };
        if denied.sign_in != session.name() {
            return None;
        }
        if dated_ahead(denied.at_ms, now_ms) {
            denied.at_ms = now_ms;
            denied.keep();
        }
        Some(denied)
    }

    /// Whether Home Assistant is left unasked at `now_ms`. A clock that has gone back ends nothing.
    fn stands(&self, now_ms: i64) -> bool {
        now_ms - self.at_ms < if self.times > 1 { REFUSAL_LASTS_MS } else { DENIED_LASTS_MS }
    }

    fn keep(&self) {
        host::kv_set(DENIED_KEY, format!("{} {} {}", self.at_ms, self.sign_in, self.times).as_bytes());
    }
}

impl Session {
    fn load(base: &str) -> Option<Session> {
        host::kv_get_string(SESSION_KEY).and_then(|kept| serde_json::from_str::<Session>(&kept).ok()).filter(|session| session.base == base && !session.refresh.is_empty())
    }

    fn save(&self) {
        host::kv_set(SESSION_KEY, serde_json::to_string(self).unwrap_or_default().as_bytes());
    }

    /// Names this sign-in without holding its tokens, the same after every renewal.
    pub(crate) fn name(&self) -> String {
        fnv(&format!("{}\n{}", self.client, self.refresh))
    }

    /// Marks the access token as spent, so the next request renews it first.
    fn spend() {
        if let Some(mut session) = host::kv_get_string(SESSION_KEY).and_then(|kept| serde_json::from_str::<Session>(&kept).ok()) {
            session.expires_ms = 0;
            session.save();
        }
    }

    /// When a token granted at `now_ms` for `seconds` should be renewed: a minute early.
    pub(crate) fn expiry(now_ms: i64, seconds: i64) -> i64 {
        now_ms + (seconds.clamp(120, 86_400) - 60) * 1000
    }

    /// The sign-in for `base` with a token that is good now: the one kept, renewed when it has
    /// run out, or the one a phone has just finished. With none, the error asks for one.
    fn current(base: &str, now_ms: i64) -> Result<Session, String> {
        // Whether Home Assistant would not let the user in, which the offer of a sign-in then
        // says, and whether it said so of a sign-in just made on a phone.
        let (mut denied, mut turned_away) = (false, false);
        if let Some(mut session) = Session::load(base) {
            if now_ms < session.expires_ms {
                return Ok(session);
            }
            let note = Denied::of(&session, now_ms);
            if note.as_ref().is_some_and(|note| note.stands(now_ms)) {
                denied = true;
            } else {
                match grant(base, &[("grant_type", "refresh_token"), ("refresh_token", &session.refresh), ("client_id", &session.client)]) {
                    Grant::Given(granted) => {
                        session.access = granted.access_token;
                        session.expires_ms = Session::expiry(now_ms, granted.expires_in);
                        session.save();
                        if note.is_some() {
                            host::kv_delete(DENIED_KEY);
                        }
                        // An offer made while the user was not let in is over, with what it noted.
                        if host::kv_get(SIGN_IN_KEY).is_some() {
                            host::kv_delete(SIGN_IN_KEY);
                        }
                        return Ok(session);
                    }
                    // The sign-in is kept, since the user may be let in again.
                    Grant::Denied => {
                        Denied { at_ms: now_ms, sign_in: session.name(), times: note.map_or(1, |note| note.times + 1) }.keep();
                        // A clock that goes back must not make the old token look good again.
                        session.expires_ms = 0;
                        session.save();
                        denied = true;
                    }
                    Grant::Failed(why) => return Err(why),
                    // Signed out in Home Assistant, or left unused for too long.
                    Grant::Ended => host::kv_delete(SESSION_KEY),
                }
            }
        }
        let kept = host::kv_get_string(SIGN_IN_KEY).and_then(|kept| serde_json::from_str::<Started>(&kept).ok());
        if let (Some(started), Some(query)) = (kept.as_ref().filter(|started| started.base == base), host::take_callback()) {
            match started.code(&query).map(|code| grant(base, &[("grant_type", "authorization_code"), ("code", &code), ("client_id", &started.client)])) {
                Some(Grant::Given(Granted { access_token, expires_in, refresh_token: Some(refresh) })) => {
                    let session = Session { base: base.into(), client: started.client.clone(), access: access_token, expires_ms: Session::expiry(now_ms, expires_in), refresh };
                    session.save();
                    host::kv_delete(SIGN_IN_KEY);
                    host::kv_delete(DENIED_KEY);
                    return Ok(session);
                }
                Some(Grant::Failed(why)) => return Err(why),
                Some(Grant::Denied) => (denied, turned_away) = (true, true),
                // A sign-in that was not this one, or a code that has run out: it is offered again.
                _ => sdk::warn!("the sign-in that came back was not finished"),
            }
        }
        let Some(landing) = host::callback() else {
            return Err(if denied { sdk::tr(NOT_LET_IN_NO_COMPANION) } else { sdk::ask(Ask { say: sdk::tr(NO_COMPANION), ..Default::default() }) });
        };
        // Offering asks Home Assistant nothing. The offer notes a sign-in turned away on the
        // phone until one is taken, and a kept sign-in that is denied says so by itself.
        let mut started = Started::offer(kept, base, &landing, now_ms);
        started.refused |= turned_away;
        let say = sdk::tr(if denied || started.refused { NOT_LET_IN } else { SIGN_IN });
        host::kv_set(SIGN_IN_KEY, serde_json::to_string(&started).unwrap_or_default().as_bytes());
        Err(sdk::ask(Ask { say, link: Some(started.link()), code: None, after: Some(sdk::tr(SIGN_IN_AFTER)), watch: true, code_key: None }))
    }
}

/// A query's value back as text.
pub(crate) fn decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| value.get(at + 1..at + 3).and_then(|pair| u8::from_str_radix(pair, 16).ok())).flatten();
        match hex {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(if bytes[at] == b'+' { b' ' } else { bytes[at] });
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Server {
    /// The scheme, host and port, with no path.
    pub(crate) base: String,
    pub(crate) auth: Auth,
}

/// When a refresh last had an answer from the server, which is what lets a search ask it.
pub(crate) struct LastRead {
    /// When the states were last read.
    pub(crate) states_ms: i64,
    /// When the rooms were last read by a template with the sign-in in use, if they were.
    pub(crate) rooms_ms: Option<i64>,
}

/// Why a request got no answer to read.
#[derive(Debug, PartialEq)]
pub(crate) enum Failure {
    /// Nothing answered.
    Away,
    /// It did not answer in time.
    Slow,
    /// The sign-in was refused, which Home Assistant counts against this TV's address.
    Refused,
    /// This TV's address is banned.
    Blocked,
    /// A 403 that is not Home Assistant's own, as a proxy in front of it gives.
    TurnedAway,
    /// The answer was larger than the TV lets a plugin read.
    TooLarge,
    /// One of the host's own limits, in its words.
    Limit(String),
}

impl Server {
    /// The server with the access token from the settings, or with a sign-in made on a phone
    /// when there is none.
    pub(crate) fn connect() -> Result<Server, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let address = host::server_setting("server", &tc!("in a sentence", "Home Assistant address"))?;
        let token = host::secret("token").filter(|token| !tidy_token(token).is_empty());
        if token.is_some() {
            let server = Server::open(&address, token.as_deref())?;
            // Every refusal counts towards a ban of this TV, so a refused token is not sent again.
            return if server.barred(REFUSED_KEY) { Err(sdk::tr(REFUSED)) } else { Ok(server) };
        }
        let base = origin(&address);
        let session = Session::current(&base, host::now_ms())?;
        let sign_in = session.name();
        Ok(Server { base, auth: Auth::Session(session.access, sign_in) })
    }

    /// Whether the settings hold an access token or a sign-in is kept for the server, without
    /// asking Home Assistant. With neither, nothing of the home is shown.
    pub(crate) fn signed_in() -> bool {
        if host::secret("token").is_some_and(|token| !tidy_token(&token).is_empty()) {
            return true;
        }
        host::server_setting("server", "").is_ok_and(|address| Session::load(&origin(&address)).is_some())
    }

    /// The server at `address` with the token as pasted.
    pub(crate) fn open(address: &str, token: Option<&str>) -> Result<Server, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let token = token.map(tidy_token).filter(|t| !t.is_empty()).ok_or_else(|| sdk::not_set(&t!("access token")))?;
        Ok(Server { base: origin(address), auth: Auth::Token(token) })
    }

    /// Stands for this server and sign-in without holding either. A sign-in made on a phone
    /// keeps its mark when its token is renewed, so what it was refused is not asked again.
    pub(crate) fn mark(&self) -> String {
        match &self.auth {
            Auth::Token(_) => fnv(&format!("{}\n{}", self.base, self.auth.header())),
            Auth::Session(_, sign_in) => fnv(&format!("{}\nsigned in\n{sign_in}", self.base)),
        }
    }

    /// Whether the note under `key` says this server and sign-in was refused there, and still
    /// stands.
    pub(crate) fn barred(&self, key: &str) -> bool {
        let (kept, now_ms) = (host::kv_get_string(key), host::now_ms());
        if !self.refused(kept.as_deref(), now_ms) {
            return false;
        }
        // One that a clock running ahead dated would outlast its time, so it is dated again.
        let at_ms = kept.as_deref().and_then(|kept| kept.split_once(' ')).and_then(|(at, _)| at.parse::<i64>().ok());
        if at_ms.is_some_and(|at_ms| dated_ahead(at_ms, now_ms)) {
            self.bar(key);
        }
        true
    }

    /// Whether `kept` notes a refusal of this server and sign-in that still stands at `now_ms`.
    /// A clock that has gone back does not end one, and a note with no time on it has ended.
    pub(crate) fn refused(&self, kept: Option<&str>, now_ms: i64) -> bool {
        let Some((at, mark)) = kept.and_then(|kept| kept.split_once(' ')) else { return false };
        mark == self.mark() && at.parse::<i64>().is_ok_and(|at| now_ms - at < REFUSAL_LASTS_MS)
    }

    /// Notes under `key` that this server and sign-in was refused, so it is not asked again
    /// for a while.
    pub(crate) fn bar(&self, key: &str) {
        host::kv_set(key, format!("{} {}", host::now_ms(), self.mark()).as_bytes());
    }

    pub(crate) fn request(&self, method: &str, path: &str, body: Option<String>, timeout_ms: u32) -> HttpRequest {
        let mut request = HttpRequest { method: method.into(), url: format!("{}{path}", self.base), headers: Default::default(), body, timeout_ms, ..Default::default() };
        request.headers.insert("Authorization".into(), self.auth.header());
        if request.body.is_some() {
            request.headers.insert("Content-Type".into(), "application/json".into());
        }
        request
    }

    /// The answer to `request`, whatever its status, unless nothing came or the sign-in failed.
    pub(crate) fn send(&self, request: &HttpRequest) -> Result<HttpResponse, Failure> {
        let response = host::fetch(request).map_err(|e| {
            if e == host::BUDGET_SPENT {
                return Failure::Limit(e);
            }
            if e == host::TOO_LARGE {
                return Failure::TooLarge;
            }
            sdk::warn!("{e}");
            if host::is_slow(&e) { Failure::Slow } else { Failure::Away }
        })?;
        match response.status {
            401 => Err(Failure::Refused),
            403 if banned(&response) => Err(Failure::Blocked),
            403 => {
                sdk::warn!("HTTP 403, not in Home Assistant's own words");
                Err(Failure::TurnedAway)
            }
            _ => Ok(response),
        }
    }

    /// A failure as the sentence a read shows for it. A refused read is remembered.
    pub(crate) fn explain(&self, failure: Failure) -> String {
        match failure {
            Failure::Away | Failure::Slow => sdk::didnt_answer(SERVICE, &self.base),
            // A sign-in is renewed before the next request, and asked for again if that fails.
            Failure::Refused if matches!(self.auth, Auth::Session(..)) => {
                Session::spend();
                sdk::tr(SIGNED_OUT)
            }
            Failure::Refused => {
                self.bar(REFUSED_KEY);
                sdk::tr(REFUSED)
            }
            Failure::Blocked => sdk::tr(BLOCKED),
            Failure::TurnedAway => turned_away(&self.base),
            Failure::TooLarge => sdk::tr(TOO_LARGE),
            Failure::Limit(why) => why,
        }
    }

    /// A status that should have been 200, as a sentence.
    pub(crate) fn wrong_status(&self, status: u16, path: &str) -> String {
        sdk::warn!("HTTP {status} for {path}");
        if status == 404 { sdk::wrong_server(SERVICE, &self.base) } else { sdk::answered_error(SERVICE, &self.base, status) }
    }

    /// Whether `kept` is a note of this server and sign-in, left a short while before `now_ms`:
    /// that its list of states failed, or that it has too many things to read with their sensors.
    pub(crate) fn noted(&self, kept: Option<&str>, now_ms: i64) -> bool {
        let Some((at, mark)) = kept.and_then(|kept| kept.split_once(' ')) else { return false };
        mark == self.mark() && at.parse::<i64>().is_ok_and(|at| (0..LIST_FAILS_LAST_MS).contains(&(now_ms - at)))
    }

    /// Every state of a kind this plugin shows, and the conversation agents, read one at a time
    /// so the list is never held whole.
    pub(crate) fn states(&self, timeout_ms: u32) -> Result<Found, String> {
        let path = "/api/states";
        let now_ms = host::now_ms();
        // A sign-in that may not ask the template is left to ask for the list.
        if self.noted(host::kv_get_string(LIST_FAILS_KEY).as_deref(), now_ms) && !self.barred(NO_ADMIN_KEY) {
            return self.states_around(timeout_ms, now_ms, None);
        }
        let response = match self.send(&self.request("GET", path, None, timeout_ms)) {
            Ok(response) => response,
            Err(Failure::TooLarge) => {
                sdk::warn!("the list of states is larger than a plugin may read, so it is read in parts");
                return self.states_around(timeout_ms, now_ms, Some(sdk::tr(TOO_LARGE)));
            }
            Err(other) => return Err(self.explain(other)),
        };
        // The whole list fails when one state has an attribute Home Assistant cannot write as JSON.
        if in_trouble(&response) {
            sdk::warn!("HTTP 500 for {path}, which Home Assistant answers when it cannot write one of the states as JSON");
            return self.states_around(timeout_ms, now_ms, Some(cannot_list(&self.base)));
        }
        if response.status != 200 {
            return Err(self.wrong_status(response.status, path));
        }
        let mut found = Found::keeping(picks());
        found.take(&response.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            if response.body.trim_start().starts_with('<') { sdk::wrong_server(SERVICE, &self.base) } else { sdk::unreadable(SERVICE, &self.base) }
        })?;
        if found.over {
            sdk::warn!("the home has more than {THINGS_MOST} things besides its sensors, which is more than the plugin holds");
            return Err(sdk::tr(TOO_MANY));
        }
        if found.lean {
            sdk::warn!("the home has more than {THINGS_MOST} things, so its sensors are left out");
        }
        Ok(found)
    }

    /// The states as a template gives them, a page at a time and without the attributes Home
    /// Assistant cannot send. Only an administrator may ask, and a sign-in that may not is not
    /// made to ask twice. `listed` is given when the list was asked for a moment ago and could
    /// not be read: it is what to say to a sign-in that may not ask, whose refusal here is then
    /// of the template alone.
    fn states_around(&self, timeout_ms: u32, now_ms: i64, listed: Option<String>) -> Result<Found, String> {
        if let Some(why) = listed.as_ref().filter(|_| self.barred(NO_ADMIN_KEY)) {
            return Err(why.clone());
        }
        let mut found = Found::keeping(picks());
        // Both readings share these pages, which keeps one refresh within the requests it may make.
        let mut pages = PAGES + 2;
        if !self.pages(&mut found, false, &mut pages, timeout_ms, listed.as_deref())? {
            sdk::warn!("the home has more than {THINGS_MOST} things besides its sensors, which is more than the plugin holds");
            return Err(sdk::tr(TOO_MANY));
        }
        // The sensors are asked for after the rest, so a home with too many things loses them
        // and nothing else. Once they did not fit they are not asked for again for a while.
        let rest = found.entities.len();
        if self.noted(host::kv_get_string(LEAN_KEY).as_deref(), now_ms) {
            found.lean = true;
        } else if !self.pages(&mut found, true, &mut pages, timeout_ms, listed.as_deref())? {
            sdk::warn!("the home has more than {THINGS_MOST} things, so its sensors are left out");
            host::kv_set(LEAN_KEY, format!("{now_ms} {}", self.mark()).as_bytes());
            found.entities.truncate(rest);
            found.lean = true;
        }
        // A thing added or removed between two pages can put another on both.
        let mut seen = HashSet::new();
        found.entities.retain(|entity| seen.insert(entity.id.clone()));
        found.agents.retain(|agent| seen.insert(agent.id.clone()));
        if listed.is_some() {
            host::kv_set(LIST_FAILS_KEY, format!("{now_ms} {}", self.mark()).as_bytes());
        }
        Ok(found)
    }

    /// Reads into `found` the pages of the states template, the sensors or everything else,
    /// and says whether it reached their end, which it does not with more things than `found`
    /// holds or more pages than are `left`. `listed` is as [Server::states_around] takes it.
    fn pages(&self, found: &mut Found, sensors: bool, left: &mut usize, timeout_ms: u32, listed: Option<&str>) -> Result<bool, String> {
        let mut page = 0;
        while *left > 0 {
            *left -= 1;
            let response = match (self.send(&self.states_request(page * PAGE, timeout_ms, sensors)), listed) {
                (Ok(response), _) => response,
                (Err(Failure::Refused), Some(why)) if page == 0 && !sensors => {
                    sdk::warn!("the sign-in is not an administrator's, so Home Assistant will not render the states");
                    self.bar(NO_ADMIN_KEY);
                    return Err(why.to_string());
                }
                // The list is asked for next time, which tells a sign-in that has ended from one
                // that may no longer render templates.
                (Err(Failure::Refused), _) => {
                    host::kv_delete(LIST_FAILS_KEY);
                    return Err(match self.auth {
                        Auth::Session(..) => self.explain(Failure::Refused),
                        Auth::Token(_) => sdk::tr(REFUSED),
                    });
                }
                (Err(other), _) => return Err(self.explain(other)),
            };
            if response.status != 200 {
                sdk::warn!("HTTP {} for the states template: {}", response.status, said(&response.body));
                host::kv_delete(LIST_FAILS_KEY);
                return Err(sdk::answered_error(SERVICE, &self.base, 500));
            }
            let held = found.take(&response.body).map_err(|e| {
                sdk::warn!("unexpected answer for the states template: {e}");
                host::kv_delete(LIST_FAILS_KEY);
                sdk::unreadable(SERVICE, &self.base)
            })?;
            if found.over || found.lean {
                return Ok(false);
            }
            if held < PAGE {
                return Ok(true);
            }
            page += 1;
        }
        Ok(false)
    }

    /// Asks the states template for the page that starts after `skip` states: of the sensors
    /// the plugin reads, or of everything else with the person's favourites.
    pub(crate) fn states_request(&self, skip: usize, timeout_ms: u32, sensors: bool) -> HttpRequest {
        let binary: Vec<&str> = SMOKE.iter().chain(&OPENINGS).copied().chain(["moisture"]).collect();
        let variables = if sensors {
            json!({"dom": NO_KIND, "sensors": READ_OF_SENSORS, "binary": [], "picks": [], "keys": ATTRIBUTES, "skip": skip, "take": PAGE})
        } else {
            json!({"dom": WHOLE_KINDS, "sensors": [], "binary": binary, "picks": picks(), "keys": ATTRIBUTES, "skip": skip, "take": PAGE})
        };
        self.request("POST", "/api/template", Some(json!({"template": STATES_TEMPLATE, "variables": variables}).to_string()), timeout_ms)
    }

    /// The server as [Server::connect] gives it, without asking Home Assistant for anything. A
    /// sign-in whose token has run out is left for a refresh to renew.
    pub(crate) fn at_hand() -> Option<Server> {
        let address = host::server_setting("server", "").ok()?;
        if let Some(token) = host::secret("token").filter(|token| !tidy_token(token).is_empty()) {
            return Server::open(&address, Some(&token)).ok().filter(|server| !server.barred(REFUSED_KEY));
        }
        let base = origin(&address);
        let session = Session::load(&base).filter(|session| host::now_ms() < session.expires_ms)?;
        let sign_in = session.name();
        Some(Server { base, auth: Auth::Session(session.access, sign_in) })
    }

    /// How many searches in a row asked this server and did not get to note its answer, and
    /// when the last of them asked. A note that a clock running ahead dated is dated again, so
    /// the next refresh is later than it.
    fn unnoted(&self, now_ms: i64) -> (u32, i64) {
        let kept = host::kv_get_string(ASKS_KEY).unwrap_or_default();
        let mut parts = kept.splitn(3, ' ');
        let (count, at_ms, mark) = (parts.next().and_then(|n| n.parse::<u32>().ok()), parts.next().and_then(|at| at.parse::<i64>().ok()), parts.next());
        match (count, at_ms) {
            (Some(count), Some(at_ms)) if mark == Some(self.mark().as_str()) => {
                if at_ms > now_ms {
                    host::kv_set(ASKS_KEY, format!("{count} {now_ms} {}", self.mark()).as_bytes());
                }
                (count, at_ms.min(now_ms))
            }
            _ => (0, 0),
        }
    }

    /// The sensors whose name holds `query`, as they stand now, and with a label only those
    /// that carry it. An administrator's sign-in has Home Assistant look, and any other reads
    /// its list of states. Nothing is found when this fails, so it gives no reason.
    pub(crate) fn sensors_named(&self, query: &str, most: usize, label: Option<&str>, read: &LastRead) -> Vec<Entity> {
        let now_ms = host::now_ms();
        let recent = |at_ms: i64| (0..SEARCH_ASKS_MS).contains(&(now_ms - at_ms));
        // A home that has not been read lately is one whose server is likely away.
        if !recent(read.states_ms) {
            return Vec::new();
        }
        // Searches that were replaced before they could note a refusal may each have met one.
        // After a few in a row, the next waits for a refresh to have read the states since.
        let (unnoted, since_ms) = self.unnoted(now_ms);
        let in_doubt = unnoted >= ASKS_MOST;
        if in_doubt && read.states_ms <= since_ms {
            return Vec::new();
        }
        // The rooms are read less often than the states, and stand for as long again.
        let rooms_stand = |at_ms: i64| (0..ROOMS_LAST_MS + SEARCH_ASKS_MS).contains(&(now_ms - at_ms));
        let by_template = read.rooms_ms.is_some_and(rooms_stand) && !self.barred(NO_ADMIN_KEY) && !self.barred(NO_FIND_KEY);
        // The list does not say what carries a label.
        let by_list = label.is_none();
        if !by_template && !by_list {
            return Vec::new();
        }
        // Noted before asking, and taken away once the answer is dealt with.
        host::kv_set(ASKS_KEY, format!("{} {now_ms} {}", if in_doubt { 1 } else { unnoted + 1 }, self.mark()).as_bytes());
        let named = |e: &Entity| matches_words(&e.name(), query);
        let found = by_template.then(|| self.sensors_by_template(query, label, &named)).flatten();
        let mut found = match found {
            Some(found) => found,
            None if by_list => self.sensors_by_list(&named, most),
            None => Vec::new(),
        };
        found.truncate(most);
        host::kv_delete(ASKS_KEY);
        found
    }

    /// The sensors Home Assistant itself finds by name, or nothing when it is the list's turn:
    /// the sign-in may not ask, or the template was turned down.
    fn sensors_by_template(&self, query: &str, label: Option<&str>, named: &impl Fn(&Entity) -> bool) -> Option<Vec<Entity>> {
        let variables = json!({"dom": SENSOR_KINDS, "sensors": [], "binary": [], "picks": [], "named": query, "label": label.unwrap_or(""), "keys": SENSOR_ATTRIBUTES, "skip": 0, "take": PAGE});
        let request = self.request("POST", "/api/template", Some(json!({"template": STATES_TEMPLATE, "variables": variables}).to_string()), READ_TIMEOUT_MS);
        match self.send(&request) {
            Ok(response) if response.status == 200 => {
                let mut found = Vec::new();
                if let Err(e) = sdk::for_each_in_array::<Raw>(&response.body, |raw| found.extend(Entity::read(raw, true).filter(named))) {
                    sdk::warn!("unexpected answer for the sensors template: {e}");
                }
                Some(found)
            }
            Ok(response) => {
                sdk::warn!("HTTP {} for the sensors template: {}", response.status, said(&response.body));
                None
            }
            // Noted at once, so no search asks the template again until the rooms have been
            // read by one. Whether the sign-in has ended or may only not ask, the list says next.
            Err(Failure::Refused) => {
                self.bar(NO_FIND_KEY);
                None
            }
            Err(_) => Some(Vec::new()),
        }
    }

    /// The sensors named among the list of states. A refusal is noted as a refresh notes one.
    fn sensors_by_list(&self, named: &impl Fn(&Entity) -> bool, most: usize) -> Vec<Entity> {
        let response = match self.send(&self.request("GET", "/api/states", None, READ_TIMEOUT_MS)) {
            Ok(response) if response.status == 200 => response,
            Ok(_) => return Vec::new(),
            Err(failure) => {
                self.explain(failure);
                return Vec::new();
            }
        };
        let mut found = Vec::new();
        let sensor = |raw: &Raw| matches!(Domain::of(&raw.entity_id), Some(Domain::Sensor | Domain::BinarySensor));
        let _ = sdk::for_each_in_array::<Raw>(&response.body, |raw| {
            if found.len() < most && sensor(&raw) {
                found.extend(Entity::read(raw, true).filter(named));
            }
        });
        found
    }

    /// One thing's state now, or nothing when Home Assistant no longer has it.
    pub(crate) fn state(&self, entity: &str) -> Result<Option<Entity>, String> {
        let path = format!("/api/states/{entity}");
        let response = self.send(&self.request("GET", &path, None, READ_TIMEOUT_MS)).map_err(|f| self.explain(f))?;
        match response.status {
            200 => {}
            404 if response.body.contains("Entity not found") => return Ok(None),
            status => return Err(self.wrong_status(status, &path)),
        }
        let raw: Raw = serde_json::from_str(&response.body).map_err(|e| {
            sdk::warn!("unexpected answer for {path}: {e}");
            sdk::unreadable(SERVICE, &self.base)
        })?;
        Ok(Entity::read(raw, true))
    }

    pub(crate) fn config(&self) -> Option<Config> {
        let response = self.send(&self.request("GET", "/api/config", None, READ_TIMEOUT_MS)).ok().filter(HttpResponse::ok)?;
        serde_json::from_str(&response.body).ok()
    }

    /// Whether Home Assistant says it has finished starting. A server that will not say counts as running.
    pub(crate) fn running(&self) -> bool {
        self.config().is_none_or(|config| config.state == "RUNNING")
    }

    /// Renders `template` on the server, which only an administrator's token may ask for. With
    /// `slim` it is asked for the sensors of the classes the plugin reads and no others.
    pub(crate) fn render(&self, template: &str, label: &str, slim: bool) -> Result<HttpResponse, Failure> {
        let variables = if slim {
            let binary: Vec<&str> = SMOKE.iter().chain(&OPENINGS).copied().chain(["moisture"]).collect();
            json!({"dom": KINDS_BUT_SENSORS, "label": label, "sensors": READ_OF_SENSORS, "binary": binary})
        } else {
            json!({"dom": KINDS, "label": label})
        };
        self.send(&self.request("POST", "/api/template", Some(json!({"template": template, "variables": variables}).to_string()), 0))
    }

    /// Makes the call and returns the states Home Assistant says it changed. `name` is the thing
    /// it is made on, or nothing when it is made on many lights at once. `just_read` says this
    /// sign-in read something a moment ago, so a refusal here is of the call alone.
    pub(crate) fn call(&self, call: &Call, name: Option<&str>, just_read: bool) -> Result<Vec<Entity>, String> {
        let path = format!("/api/services/{}", call.service);
        let response = self.send(&self.request("POST", &path, Some(call.data.to_string()), PRESS_TIMEOUT_MS)).map_err(|failure| match failure {
            Failure::Slow => match name {
                Some(name) => still_working(name),
                None => t!("Home Assistant is still working on the lights. Look at its tile in a moment."),
            },
            // A token that still reads may not make calls, which is remembered so it is not
            // refused again. One that reads nothing has been taken away. It is only asked which
            // when no read has just worked, since every refusal counts against this TV.
            Failure::Refused => match (!just_read).then(|| self.send(&self.request("GET", "/api/config", None, READ_TIMEOUT_MS))) {
                Some(Err(Failure::Refused)) => self.explain(Failure::Refused),
                _ => {
                    self.bar(NO_CALLS_KEY);
                    sdk::tr(NOT_ALLOWED)
                }
            },
            other => self.explain(other),
        })?;
        match response.status {
            200 => Ok(read_states(&response.body).unwrap_or_default()),
            400..500 => {
                sdk::warn!("HTTP {} for {path}: {}", response.status, said(&response.body));
                Err(match name {
                    Some(name) => turned_down(name),
                    None => t!("Home Assistant turned that down for the lights. Check the device in Home Assistant."),
                })
            }
            status => {
                sdk::warn!("HTTP {status} for {path}: {}", said(&response.body));
                Err(match name {
                    Some(name) => could_not(name),
                    None => t!("Home Assistant couldn't get the lights to do that. Check the device there, then try again."),
                })
            }
        }
    }
}

/// Whether a note dated `at_ms` was dated by a clock that ran ahead. It lies after `now_ms`,
/// and `now_ms` is not itself behind the latest date Home Assistant gave, as the clock of a TV
/// that has just started can be.
fn dated_ahead(at_ms: i64, now_ms: i64) -> bool {
    at_ms > now_ms && Snap::stored().latest_ms().is_some_and(|latest| latest <= now_ms)
}

/// Whether a 403 is the one Home Assistant gives an address it has banned.
pub(crate) fn banned(response: &HttpResponse) -> bool {
    response.status == 403 && response.body.trim() == BANNED
}

/// Whether Home Assistant itself answered that it could not finish the request.
pub(crate) fn in_trouble(response: &HttpResponse) -> bool {
    response.status == 500 && response.body.contains(IN_TROUBLE)
}

/// An address cut to its scheme, host and port, so a pasted page address still works.
pub(crate) fn origin(address: &str) -> String {
    let (scheme, rest) = address.split_once("://").unwrap_or(("http", address));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    format!("{scheme}://{authority}")
}

/// A token as pasted, without the word that goes before it in a header or any line breaks.
pub(crate) fn tidy_token(token: &str) -> String {
    let token = token.trim();
    let bare = if token.get(..7).is_some_and(|word| word.eq_ignore_ascii_case("bearer ")) { &token[7..] } else { token };
    bare.split_whitespace().collect()
}

/// FNV-1a over `text`, as sixteen hex digits.
pub(crate) fn fnv(text: &str) -> String {
    fnv_of(text.as_bytes())
}

pub(crate) fn fnv_of(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{hash:016x}")
}

/// What Home Assistant said went wrong, for the log.
pub(crate) fn said(body: &str) -> String {
    #[derive(Deserialize)]
    struct Message {
        message: String,
    }
    let text = serde_json::from_str::<Message>(body).map(|m| m.message).unwrap_or_else(|_| body.trim().to_string());
    text.chars().take(200).collect()
}
