//! A stand-in for the TV in a plugin's own tests. While a [`Host`] is alive on a thread, the
//! functions in [`crate::host`] read and write it: settings, the store, the clock, the log and
//! the answers to fetches. With none alive they find nothing and every fetch fails.
//!
//! ```ignore
//! let tv = testing::Host::of::<Mine>();
//! tv.set("server", "http://nas:8096").answer("http://nas:8096/Items", r#"{"Items":[]}"#);
//! assert!(Mine::refresh(&RefreshContext::default()).unwrap().is_empty());
//! assert_eq!(tv.requests()[0].url, "http://nas:8096/Items");
//! ```

use crate::{host_of, HttpRequest, HttpResponse, Manifest, Plugin, RefreshContext};
use std::cell::RefCell;
use std::collections::HashMap;

/// The most bytes the TV keeps under one key of a plugin's store.
pub use crate::host::KV_VALUE_BYTES;

/// How many hours of guide the TV asks a refresh for.
const GUIDE_HOURS: u32 = 12;

thread_local! {
    static HOST: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// What a fetch is answered with: a response, or the error the TV would give.
type Answer = Result<HttpResponse, String>;

/// What the TV says when a call has waited on its fetches all it may, for
/// [`Host::stop_pieces_after`].
pub const SPENT: &str = "fetch budget for this call is used up";
/// What the TV says when a call has read all it may in pieces, for [`Host::stop_pieces_after`].
pub const TOO_MUCH: &str = "The server sent too much: the body is larger than 128 MB.";

/// The most a TV returns from one fetch of a whole answer.
const WHOLE_BYTES: usize = 8 * 1024 * 1024;

/// The body of an answer being read in pieces, and how far the plugin has read.
struct Reading {
    body: Vec<u8>,
    at: usize,
    /// Where the body stops short, and what the TV says then.
    stop: Option<(usize, String)>,
}

pub(crate) struct State {
    manifest: Manifest,
    settings: HashMap<String, String>,
    pub(crate) kv: HashMap<String, Vec<u8>>,
    pub(crate) now_ms: i64,
    pub(crate) logs: Vec<String>,
    /// Answers by method and address, in the order they were given.
    answers: Vec<(String, String, Answer)>,
    requests: Vec<HttpRequest>,
    lounge: Option<String>,
    utc_offset_minutes: i32,
    next_utc_offset: Option<(i64, i32)>,
    clock_24h: bool,
    tier: String,
    /// The plugin's rows the person keeps off the home, sorted.
    hidden_rows: Vec<String>,
    /// The apps on the TV, of which the plugin is told those its manifest is for.
    apps: Vec<String>,
    callback: Option<String>,
    /// The time zones the TV knows, by name.
    zones: HashMap<String, crate::ZoneClock>,
    /// How many times chance was asked for, which is what the next bytes are made from.
    drawn: u64,
    /// The most bytes of a body handed over as one piece.
    piece_bytes: usize,
    /// Whether an answer asked for in pieces comes whole, as from Lounge 1.1.1 and older.
    whole_answers: bool,
    reading: Option<Reading>,
    /// Where the next answer read in pieces stops short, and what the TV says then.
    stop_next: Option<(usize, String)>,
    /// What the plugin said of its answer, each time it said so.
    said: Vec<String>,
}

/// Runs `f` on the stand-in of this thread, or returns nothing when there is none.
pub(crate) fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    HOST.with(|host| host.borrow_mut().as_mut().map(f))
}

pub(crate) fn fetch(request: &HttpRequest) -> Answer {
    with(|host| host.fetch(request)).unwrap_or_else(|| Err("no response from host".into()))
}

/// The answer to a request that asks for its body in pieces, and whether it follows so.
pub(crate) fn fetch_in_pieces(request: &HttpRequest) -> Result<(HttpResponse, bool), String> {
    with(|host| host.open(request)).unwrap_or_else(|| Err("no response from host".into()))
}

/// What the TV answers when asked for the next piece, with its leading byte.
pub(crate) fn piece() -> Option<Vec<u8>> {
    with(|host| host.piece())
}

impl State {
    /// A setting as the TV hands it over: never a secret, and the manifest's default when unset.
    pub(crate) fn setting(&mut self, key: &str) -> Option<String> {
        match key {
            crate::CALLBACK_SETTING => self.callback.clone(),
            crate::LOCALE_SETTING => None,
            crate::LOUNGE_SETTING => self.lounge.clone(),
            // A Lounge too old to say its version says nothing of the clock or the device either.
            crate::UTC_OFFSET_SETTING => self.lounge.as_ref().map(|_| self.utc_offset_minutes.to_string()),
            crate::NEXT_UTC_OFFSET_SETTING => self.lounge.as_ref().and(self.next_utc_offset).map(|(at_ms, minutes)| format!("{at_ms} {minutes}")),
            crate::CLOCK_SETTING => self.lounge.as_ref().map(|_| if self.clock_24h { "24" } else { "12" }.to_string()),
            crate::TIER_SETTING => self.lounge.as_ref().map(|_| self.tier.clone()),
            crate::HIDDEN_ROWS_SETTING => self.lounge.as_ref().and_then(|_| serde_json::to_string(&self.hidden_rows).ok()),
            crate::APPS_SETTING => self.lounge.as_ref().and_then(|_| {
                let here: Vec<&String> = self.manifest.for_apps.iter().filter(|package| self.apps.contains(package)).collect();
                serde_json::to_string(&here).ok()
            }),
            // A Lounge too old to say its version has no chance to give either.
            crate::RANDOM_SETTING => self.lounge.is_some().then(|| self.chance()),
            // What is said of an answer is noted and never answered. A Lounge too old to say
            // its version takes no notice.
            _ if key.starts_with(crate::SAID_SETTING) => {
                if self.lounge.is_some() {
                    self.said.push(key[crate::SAID_SETTING.len()..].to_string());
                }
                None
            }
            // A zone is answered for by its name alone, as the TV does, whatever the settings hold.
            _ if key.starts_with(crate::ZONE_SETTING) => {
                let zone = &key[crate::ZONE_SETTING.len()..];
                self.lounge.as_ref().and(self.zones.get(zone)).filter(|clock| crate::is_zone_name(zone) && clock.sound()).map(crate::ZoneClock::text)
            }
            _ => {
                let spec = self.manifest.settings.iter().find(|s| s.key == key);
                if spec.is_some_and(|s| s.kind.is_secret()) {
                    return None;
                }
                self.settings.get(key).cloned().or_else(|| spec.and_then(|s| s.default.clone()))
            }
        }
    }

    /// A secret, which the TV hands over only for a setting the manifest declares as one.
    pub(crate) fn secret(&self, key: &str) -> Option<String> {
        let declared = self.manifest.settings.iter().any(|s| s.key == key && s.kind.is_secret());
        self.settings.get(key).filter(|_| declared).cloned()
    }

    /// 32 bytes as hex that differ at every call and are the same from one run to the next.
    fn chance(&mut self) -> String {
        self.drawn += 1;
        let mut state = self.drawn;
        (0..4)
            .map(|_| {
                state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = state;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                format!("{:016x}", z ^ (z >> 31))
            })
            .collect()
    }

    /// An answer with its body kept back to hand over in pieces, a gzip file unpacked. A TV
    /// that sends no pieces answers whole, and refuses a body over 8 MB.
    fn open(&mut self, request: &HttpRequest) -> Result<(HttpResponse, bool), String> {
        let whole_answers = self.whole_answers || self.lounge.is_none();
        // The TV lets go of the answer it was reading before it asks for another.
        if !whole_answers {
            self.reading = None;
        }
        let response = self.fetch(request)?;
        if whole_answers {
            let size = if response.body_base64.is_some() { response.bytes().len() } else { response.body.len() };
            if size > WHOLE_BYTES {
                return Err(format!("The server at {} sent too much: the body is larger than 8 MB.", crate::redact_url(&request.url)));
            }
            return Ok((response, false));
        }
        let mut body = response.bytes();
        let mut stop = self.stop_next.take();
        if body.starts_with(&[0x1f, 0x8b]) {
            // One member after another, and what follows the last that is no member is passed over.
            let (mut unpacked, mut rest) = (Vec::new(), body.as_slice());
            while rest.starts_with(&[0x1f, 0x8b]) {
                let mut member = flate2::bufread::GzDecoder::new(rest);
                if std::io::Read::read_to_end(&mut member, &mut unpacked).is_err() {
                    stop = stop.or(Some((unpacked.len(), format!("The server at {} sent a file that could not be unpacked.", crate::redact_url(&request.url).trim_end_matches("?…")))));
                    break;
                }
                rest = member.into_inner();
            }
            body = unpacked;
        }
        self.reading = Some(Reading { body, at: 0, stop });
        Ok((HttpResponse { status: response.status, headers: response.headers, ..Default::default() }, true))
    }

    /// The next piece of the body being read, the end, or why it stops, as the TV frames them.
    fn piece(&mut self) -> Vec<u8> {
        let failed = |why: &str| [&[crate::PIECE_FAILED], why.as_bytes()].concat();
        let Some(reading) = &mut self.reading else { return failed("No answer is being read in pieces.") };
        let until = reading.stop.as_ref().map_or(reading.body.len(), |(at, _)| (*at).min(reading.body.len()));
        if reading.at >= until {
            let last = match &reading.stop {
                Some((_, why)) => failed(why),
                None => vec![crate::PIECE_END],
            };
            self.reading = None;
            return last;
        }
        let end = until.min(reading.at + self.piece_bytes.max(1));
        let piece = [&[crate::PIECE_MORE], &reading.body[reading.at..end]].concat();
        reading.at = end;
        piece
    }

    fn fetch(&mut self, request: &HttpRequest) -> Answer {
        self.requests.push(request.clone());
        // The TV reads a request of so many bytes as the plugin hands it over, and no more.
        if serde_json::to_vec(request).map_or(0, |json| json.len()) > 1 << 20 {
            return Err(crate::REQUEST_TOO_LARGE.to_string());
        }
        let host = host_of(&request.url).unwrap_or_default();
        let settings = &self.settings;
        if !self.manifest.allows_host_with(&host, &|key| settings.get(key).cloned()) {
            // In the TV's own words for it, which `host::is_off_the_list` knows.
            return Err(format!("This plugin may not reach {host}, which {}: it is not among the plugin's fetch_hosts, so the TV would refuse this fetch", lounge_plugin_api::OFF_THE_LIST));
        }
        let method = if request.method.is_empty() { "GET" } else { &request.method };
        let meant = |answer: &(String, String, Answer)| answer.0.eq_ignore_ascii_case(method) && answer.1 == request.url;
        let Some(at) = self.answers.iter().position(meant) else {
            return Err(format!("the test gave no answer for {method} {}", request.url));
        };
        // Answers to one address are given in turn, and the last of them from then on.
        if self.answers.iter().filter(|answer| meant(answer)).count() > 1 { self.answers.remove(at).2 } else { self.answers[at].2.clone() }
    }
}

/// The TV, for one test. It stands in on the thread that made it until it is dropped.
pub struct Host {
    /// Kept to the thread it was made on, where the plugin's calls find it.
    here: std::marker::PhantomData<*const ()>,
}

impl Host {
    /// A TV with the plugin `P` installed and nothing set. The Lounge it says it is has the
    /// SDK's own version. Panics when the plugin's manifest is one a TV would refuse, or when
    /// the thread already has a stand-in.
    pub fn of<P: Plugin>() -> Host {
        if HOST.with(|host| host.borrow().is_some()) {
            panic!("this thread already has a testing::Host; drop it before making another");
        }
        let manifest = crate::__manifest::<P>();
        if let Err(problem) = manifest.validate() {
            panic!("a TV would refuse this plugin's manifest: {problem}");
        }
        let state = State {
            manifest,
            settings: HashMap::new(),
            kv: HashMap::new(),
            now_ms: 0,
            logs: Vec::new(),
            answers: Vec::new(),
            requests: Vec::new(),
            lounge: Some(env!("CARGO_PKG_VERSION").to_string()),
            utc_offset_minutes: 0,
            next_utc_offset: None,
            clock_24h: false,
            tier: "a".into(),
            hidden_rows: Vec::new(),
            apps: Vec::new(),
            callback: None,
            zones: HashMap::new(),
            drawn: 0,
            piece_bytes: crate::PIECE_BYTES,
            whole_answers: false,
            reading: None,
            stop_next: None,
            said: Vec::new(),
        };
        HOST.with(|host| *host.borrow_mut() = Some(state));
        Host { here: std::marker::PhantomData }
    }

    fn change(&self, f: impl FnOnce(&mut State)) -> &Host {
        with(f);
        self
    }

    /// Fills in a setting, a password included, as the person would.
    pub fn set(&self, key: &str, value: &str) -> &Host {
        self.change(|host| {
            // Kept as the TV keeps it: trimmed unless a password, gone when empty, a choice one of
            // its options and a number within its bounds.
            let spec = host.manifest.settings.iter().find(|s| s.key == key);
            let tidy = if spec.is_some_and(|s| s.kind == lounge_plugin_api::SettingKind::Password) { value } else { value.trim() };
            let kept = match (spec, tidy.is_empty()) {
                (_, true) => None,
                (Some(spec), false) => Some(spec.kept(tidy).unwrap_or_else(|| panic!("a TV would refuse {tidy:?} for the setting {key:?}"))),
                (None, false) => Some(tidy.to_string()),
            };
            match kept {
                Some(kept) => drop(host.settings.insert(key.to_string(), kept)),
                None => drop(host.settings.remove(key)),
            }
        })
    }

    /// Sets a setting to `value` just as given, as a Lounge from before settings had options and
    /// bounds kept whatever was typed. For testing that a plugin copes with such a value.
    pub fn set_as_typed(&self, key: &str, value: &str) -> &Host {
        self.change(|host| drop(host.settings.insert(key.to_string(), value.to_string())))
    }

    /// Sets the clock, in milliseconds since the epoch. It stands at 0 until then.
    pub fn at(&self, now_ms: i64) -> &Host {
        self.change(|host| host.now_ms = now_ms)
    }

    /// Puts a value in the plugin's store, as an earlier call would have left it.
    pub fn keep(&self, key: &str, value: impl AsRef<[u8]>) -> &Host {
        self.change(|host| drop(host.kv.insert(key.to_string(), value.as_ref().to_vec())))
    }

    /// Answers a GET of `url` with `body` and status 200. Several answers for one address are
    /// given in turn, and the last of them from then on.
    pub fn answer(&self, url: &str, body: &str) -> &Host {
        self.answer_with("GET", url, HttpResponse { status: 200, body: body.to_string(), ..Default::default() })
    }

    /// Answers a request of `method` to `url` with `response`.
    pub fn answer_with(&self, method: &str, url: &str, mut response: HttpResponse) -> &Host {
        // The TV hands header names over in lower case.
        response.headers = std::mem::take(&mut response.headers).into_iter().map(|(name, value)| (name.to_ascii_lowercase(), value)).collect();
        self.change(|host| host.answers.push((method.to_string(), url.to_string(), Ok(response))))
    }

    /// Fails a request of `method` to `url` with `error`, as a server that does not answer would.
    pub fn fail(&self, method: &str, url: &str, error: &str) -> &Host {
        self.change(|host| host.answers.push((method.to_string(), url.to_string(), Err(error.to_string()))))
    }

    /// Hands a body read in pieces over `bytes` at a time, to cut it wherever a test likes. A
    /// TV's pieces hold up to 64 KB, as these do until then.
    pub fn pieces_of(&self, bytes: usize) -> &Host {
        self.change(|host| host.piece_bytes = bytes)
    }

    /// Answers as Lounge 1.1.1 and older do: an answer asked for in pieces comes whole, a gzip
    /// file as the server sent it, and one over 8 MB asked for so is refused.
    pub fn whole_answers(&self) -> &Host {
        self.change(|host| host.whole_answers = true)
    }

    /// Stops the next answer read in pieces once `bytes` of its body are handed over, with
    /// `why` as the TV words it: [`SPENT`], [`TOO_MUCH`] or a server's failure.
    pub fn stop_pieces_after(&self, bytes: usize, why: &str) -> &Host {
        self.change(|host| host.stop_next = Some((bytes, why.to_string())))
    }

    /// The version of Lounge this TV says it is, or `None` for Lounge 0.9.8 and older, which
    /// say nothing, give no chance and send no pieces either.
    pub fn lounge(&self, version: Option<&str>) -> &Host {
        self.change(|host| host.lounge = version.map(str::to_string))
    }

    /// How far the TV's clock is from UTC, in minutes. It is at UTC until then.
    pub fn utc_offset(&self, minutes: i32) -> &Host {
        self.change(|host| host.utc_offset_minutes = minutes)
    }

    /// When the TV's clock next changes for daylight saving and its minutes from UTC from then
    /// on. It never changes until then.
    pub fn next_utc_offset(&self, at_ms: i64, minutes: i32) -> &Host {
        self.change(|host| host.next_utc_offset = Some((at_ms, minutes)))
    }

    /// Whether the TV shows a 24-hour clock. It shows twelve hours until then.
    pub fn clock_24h(&self, on: bool) -> &Host {
        self.change(|host| host.clock_24h = on)
    }

    /// The apps on the TV, by package name. There are none until then, and the plugin is only
    /// ever told of the ones its manifest is for.
    pub fn apps(&self, packages: &[&str]) -> &Host {
        self.change(|host| host.apps = packages.iter().map(|p| p.to_string()).collect())
    }

    /// The device's tier, `a`, `b` or `c`. It is `a` until then. Panics for any other.
    pub fn tier(&self, tier: &str) -> &Host {
        assert!(["a", "b", "c"].contains(&tier), "a tier is a, b or c, not {tier:?}");
        self.change(|host| host.tier = tier.to_string())
    }

    /// Hides the plugin's row `id`, declared or made at a refresh, as the person would on the
    /// TV. Every row is shown until then.
    pub fn hide_row(&self, id: &str) -> &Host {
        self.change(|host| {
            if let Err(at) = host.hidden_rows.binary_search_by(|row| row.as_str().cmp(id)) {
                host.hidden_rows.insert(at, id.to_string());
            }
        })
    }

    /// Shows the plugin's row `id` again.
    pub fn show_row(&self, id: &str) -> &Host {
        self.change(|host| host.hidden_rows.retain(|row| row != id))
    }

    /// The address of the plugin's sign-in page, as a TV with the phone companion on gives it.
    pub fn callback(&self, address: &str) -> &Host {
        self.change(|host| host.callback = Some(address.to_string()))
    }

    /// A time zone the TV knows: how far its clock is from UTC before its first change, then
    /// each change as its moment in epoch milliseconds and the minutes from UTC from then on.
    /// The TV knows none until then, as Lounge 1.1.1 and older know none at all, and it does
    /// not count the zones a call asks after.
    pub fn zone(&self, name: &str, first: i32, changes: &[(i64, i32)]) -> &Host {
        self.change(|host| drop(host.zones.insert(name.to_string(), crate::ZoneClock { first, changes: changes.to_vec() })))
    }

    /// Signs the plugin out, as Sign out on its page does: the TV deletes what the store holds
    /// under the manifest's `sign_in_keys`, and a sign-in that landed and was not yet read.
    /// False when none of those keys held a value, which leaves the page without the row. An
    /// empty value is the same as none.
    pub fn sign_out(&self) -> bool {
        with(|host| {
            let held = host.manifest.sign_in_keys.iter().filter(|key| host.kv.remove(key.as_str()).is_some_and(|value| !value.is_empty())).count();
            host.kv.remove(crate::CALLBACK_KEY);
            held > 0
        })
        .unwrap_or(false)
    }

    /// What the TV hands `refresh`: this stand-in's clock, UTC offset and tier, the 12 hours of
    /// guide the TV asks for, and no earlier refresh.
    pub fn context(&self) -> RefreshContext {
        with(|host| RefreshContext { now_ms: host.now_ms, utc_offset_minutes: host.utc_offset_minutes, tier: host.tier.clone(), since_ms: None, window_hours: GUIDE_HOURS })
            .unwrap_or_default()
    }

    /// Every request the plugin has made, first to last, the refused ones included.
    pub fn requests(&self) -> Vec<HttpRequest> {
        with(|host| host.requests.clone()).unwrap_or_default()
    }

    /// Every line the plugin has logged, as "info: …".
    pub fn logs(&self) -> Vec<String> {
        with(|host| host.logs.clone()).unwrap_or_default()
    }

    /// What the plugin told the TV of its answer with [`crate::host::say`], first to last: the
    /// words so far each time, and an empty string where it took them back.
    pub fn said(&self) -> Vec<String> {
        with(|host| host.said.clone()).unwrap_or_default()
    }

    /// What the plugin's store holds under `key`.
    pub fn kept(&self, key: &str) -> Option<Vec<u8>> {
        with(|host| host.kv.get(key).cloned()).flatten()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        HOST.with(|host| *host.borrow_mut() = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{host, Item, SettingKind, SettingSpec};

    struct Shelf;

    impl Plugin for Shelf {
        fn manifest() -> Manifest {
            Manifest {
                id: "tv.example.shelf".into(),
                name: "Shelf".into(),
                version: "1".into(),
                fetch_hosts: vec!["$server".into()],
                for_apps: vec!["tv.first".into(), "tv.second".into()],
                settings: vec![
                    SettingSpec { key: "server".into(), label: "Server address".into(), kind: SettingKind::Url, required: true, ..Default::default() },
                    SettingSpec { key: "password".into(), label: "Password".into(), kind: SettingKind::Password, ..Default::default() },
                    SettingSpec { key: "shelf".into(), label: "Shelf".into(), default: Some("all".into()), ..Default::default() },
                ],
                sign_in_keys: vec!["token".into(), "account".into()],
                ..Default::default()
            }
        }

        fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
            let server = host::server_setting("server", "server address")?;
            let shelf = host::setting("shelf").unwrap_or_default();
            let titles = host::get_text(&format!("{server}/titles?shelf={shelf}"))?;
            host::kv_set("seen", host::now_ms().to_string().as_bytes());
            crate::info!("read {} titles", titles.lines().count());
            Ok(titles.lines().map(|title| Item { id: title.to_lowercase(), title: title.to_string(), ..Default::default() }).collect())
        }
    }

    #[test]
    fn a_plugin_is_run_against_a_tv_that_is_not_there() {
        // With no stand-in the host is silent, as it always was off the TV.
        assert_eq!((host::now_ms(), host::setting("server"), host::random()), (0, None, None));
        assert_eq!(host::get_text("http://nas/titles").unwrap_err(), "no response from host");

        let tv = Host::of::<Shelf>();
        assert!(Shelf::refresh(&RefreshContext::default()).unwrap_err().contains("server address"));
        tv.set("server", "http://nas:8096").at(1_767_225_600_000).answer("http://nas:8096/titles?shelf=all", "Alien\nBrazil");
        let items = Shelf::refresh(&RefreshContext::default()).unwrap();
        assert_eq!(items.iter().map(|item| item.title.as_str()).collect::<Vec<_>>(), ["Alien", "Brazil"]);
        assert_eq!(tv.requests().len(), 1);
        assert_eq!(tv.logs(), ["info: read 2 titles"]);
        assert_eq!(tv.kept("seen").as_deref(), Some(b"1767225600000".as_slice()));

        // A setting reads as on the TV: a password only through `secret`, a default when unset.
        tv.set("password", "hunter2").set("shelf", "films");
        assert_eq!((host::setting("password"), host::secret("password"), host::secret("server")), (None, Some("hunter2".into()), None));
        assert!(Shelf::refresh(&RefreshContext::default()).unwrap_err().contains("gave no answer for GET http://nas:8096/titles"));

        // A host the manifest does not name is refused, and the request is still on record.
        assert!(host::get_text("https://elsewhere.example/").unwrap_err().contains("fetch_hosts"));
        assert_eq!(tv.requests().last().unwrap().url, "https://elsewhere.example/");
        drop(tv);
        assert_eq!(host::now_ms(), 0);
    }

    #[test]
    #[should_panic(expected = "already has a testing::Host")]
    fn a_thread_has_one_tv_at_a_time() {
        let _first = Host::of::<Shelf>();
        let _second = Host::of::<Shelf>();
    }

    #[test]
    fn answers_to_one_address_come_in_turn_and_a_failure_is_an_answer_too() {
        let tv = Host::of::<Shelf>();
        tv.set("server", "http://nas").answer("http://nas/a", "first").answer("http://nas/a", "second").fail("POST", "http://nas/a", "The server didn't answer.");
        let get = || host::get_text("http://nas/a").unwrap();
        assert_eq!((get(), get(), get()), ("first".to_string(), "second".to_string(), "second".to_string()));
        let post = HttpRequest { method: "POST".into(), ..HttpRequest::get("http://nas/a") };
        assert_eq!(host::fetch(&post).unwrap_err(), "The server didn't answer.");
        tv.answer_with("POST", "http://nas/b", HttpResponse { status: 503, ..Default::default() });
        assert_eq!(host::fetch(&HttpRequest { method: "POST".into(), ..HttpRequest::get("http://nas/b") }).unwrap().status, 503);
    }

    #[test]
    fn a_certificate_that_is_not_trusted_is_told_from_a_server_that_is_off() {
        let tv = Host::of::<Shelf>();
        let server = "https://nas:8920";
        tv.set("server", server)
            .fail("GET", "https://nas:8920/a", "Lounge couldn't trust the certificate of https://nas:8920/a: invalid peer certificate: UnknownIssuer.")
            // Lounge 1.0.6 and older word it as a server that is off.
            .fail("GET", "https://nas:8920/b", "Nothing answered at https://nas:8920/b: io: invalid peer certificate: UnknownIssuer.")
            .fail("GET", "https://nas:8920/c", "Nothing answered at https://nas:8920/c. Check that it is on and reachable, then try again.");
        let told = |path: &str| crate::fetch_from("Shelf", server, &HttpRequest::get(format!("{server}/{path}"))).unwrap_err();
        let advice = "Lounge couldn't trust the certificate of the server at nas:8920. Use the server's http:// address, or give it a certificate from a public authority.";
        assert_eq!((told("a").as_str(), told("b").as_str(), told("c")), (advice, advice, crate::didnt_answer("Shelf", server)));
    }

    #[test]
    fn bytes_are_sent_where_the_lounge_can_send_them_and_a_request_has_a_size() {
        let tv = Host::of::<Shelf>();
        tv.set("server", "http://nas").answer_with("POST", "http://nas/upload", HttpResponse { status: 201, ..Default::default() });
        let upload = |bytes: &[u8]| HttpRequest { method: "POST".into(), ..HttpRequest::get("http://nas/upload") }.with_bytes(bytes);
        assert_eq!(host::fetch(&upload(&[0, 255, 128])).unwrap().status, 201);
        assert_eq!(tv.requests()[0].body_bytes(), [0, 255, 128]);
        // One too large for the TV to read is refused as the TV refuses it, through the SDK's own sentences too.
        let large = upload(&vec![7u8; 900_000]);
        assert_eq!(host::fetch(&large).unwrap_err(), host::REQUEST_TOO_LARGE);
        assert_eq!(crate::fetch_from("Shelf", "nas", &large).unwrap_err(), host::REQUEST_TOO_LARGE);
        // A Lounge that would drop the bytes is never handed them.
        tv.lounge(None);
        assert_eq!(host::fetch(&upload(&[1])).unwrap_err(), host::BYTES_NEED_NEWER);
        assert_eq!(tv.requests().len(), 3);
    }

    #[test]
    fn the_tv_says_its_version_and_gives_chance_unless_it_is_too_old() {
        let tv = Host::of::<Shelf>();
        assert_eq!(host::lounge_version().as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert!(host::lounge_at_least("0.9") && !host::lounge_at_least("999"));
        let (first, second) = (host::random().unwrap(), host::random().unwrap());
        assert_ne!(first, second);
        tv.lounge(Some("1.2.0"));
        assert!(host::lounge_at_least("1.2") && !host::lounge_at_least("1.2.1"));
        assert!(!host::lounge_at_least("1.2-beta") && !host::lounge_at_least(""));
        // Where and what the TV is can be asked in any call.
        assert_eq!((host::utc_offset_minutes(), host::tier().as_deref()), (Some(0), Some("a")));
        tv.utc_offset(-300).tier("c");
        assert_eq!((host::utc_offset_minutes(), host::tier().as_deref()), (Some(-300), Some("c")));
        assert_eq!((host::next_utc_offset(), host::clock_24h(), host::utc_offset_at(5_000, -300)), (None, Some(false), -300));
        tv.next_utc_offset(4_000, -240).clock_24h(true);
        assert_eq!((host::next_utc_offset(), host::clock_24h()), (Some((4_000, -240)), Some(true)));
        assert_eq!((host::utc_offset_at(3_999, -300), host::utc_offset_at(4_000, -300)), (-300, -240));
        tv.lounge(None);
        assert_eq!((host::lounge_version(), host::lounge_at_least("0.1"), host::random()), (None, false, None));
        assert_eq!((host::utc_offset_minutes(), host::tier()), (None, None));
        tv.callback("http://192.168.0.20:8787/signin/tv.example.shelf/key");
        assert!(host::callback().unwrap().ends_with("/key"));
    }

    #[test]
    fn the_tv_answers_for_the_time_zones_it_knows() {
        let tv = Host::of::<Shelf>();
        assert_eq!(host::zone("Europe/Paris"), None);
        tv.zone("Europe/Paris", 60, &[(1_806_195_600_000, 120)]).zone("Asia/Tokyo", 540, &[]).zone("Not a zone", 0, &[]).zone("Out/Of_Order", 0, &[(9, 60), (5, 0)]);
        let paris = host::zone("Europe/Paris").unwrap();
        assert_eq!((paris.offset_at(1_806_195_599_999), paris.offset_at(1_806_195_600_000)), (60, 120));
        assert_eq!(host::setting("$zone:Asia/Tokyo").as_deref(), Some("540"));
        // A name that is not shaped like a zone's is never asked after, however long it is.
        assert_eq!((host::zone("Not a zone"), host::zone("Out/Of_Order"), host::zone(&"z".repeat(1_000)), host::zone("Europe/Rome")), (None, None, None, None));
        // A setting cannot stand in for a zone.
        tv.set_as_typed("$zone:Europe/Rome", "60");
        assert_eq!(host::zone("Europe/Rome"), None);
        tv.lounge(None);
        assert_eq!(host::zone("Europe/Paris"), None);
    }

    #[test]
    fn what_a_plugin_says_of_its_answer_is_kept_in_order_and_cut_to_fit() {
        let tv = Host::of::<Shelf>();
        host::say("It is");
        host::say("It is 14 degrees.");
        host::say("");
        assert_eq!(tv.said(), ["It is", "It is 14 degrees.", ""]);
        // Words too long for one telling are cut where a character ends.
        host::say(&"é".repeat(200));
        host::say(&format!("a{}", "é".repeat(200)));
        let said = tv.said();
        assert_eq!((said[3].as_str(), said[4].len()), ("é".repeat(125).as_str(), crate::SAID_BYTES - 1));
        // Nothing is said to be a setting, and a setting cannot stand in for it.
        assert_eq!(host::setting("$said:It is"), None);
        tv.set_as_typed("$said:It is", "a setting");
        assert_eq!(host::setting("$said:It is"), None);
        // A Lounge too old to say its version takes no notice.
        let before = tv.said().len();
        tv.lounge(None);
        host::say("Unheard.");
        assert_eq!(tv.said().len(), before);
    }

    #[test]
    fn a_plugin_is_told_only_of_the_apps_its_manifest_is_for() {
        let tv = Host::of::<Shelf>();
        assert_eq!(host::installed_apps(), Some(Vec::new()));
        tv.apps(&["tv.unrelated", "tv.second", "tv.first"]);
        assert_eq!(host::installed_apps(), Some(vec!["tv.first".to_string(), "tv.second".to_string()]));
        // A Lounge too old to say its version does not say what is on the TV either.
        tv.lounge(None);
        assert_eq!(host::installed_apps(), None);
    }

    #[test]
    fn a_secret_that_must_be_there_asks_for_itself() {
        let tv = Host::of::<Shelf>();
        assert_eq!(host::required_secret("password", "password").unwrap_err(), "Add the password in the plugin's settings.");
        tv.set("password", "  ");
        assert_eq!(host::required_secret("password", "password").unwrap_err(), "Add the password in the plugin's settings.");
        tv.set("password", "hunter2");
        assert_eq!(host::required_secret("password", "password").as_deref(), Ok("hunter2"));
        // A setting that is not a password is never a secret.
        tv.set("shelf", "films");
        assert!(host::required_secret("shelf", "shelf").is_err());
    }

    #[test]
    fn signing_out_deletes_the_keys_the_manifest_names_and_no_other() {
        let tv = Host::of::<Shelf>();
        // With nothing kept under them there is nothing to sign out of.
        tv.keep("seen", "1").keep("account", "");
        assert!(!tv.sign_out());
        tv.keep("token", "abc").keep(crate::CALLBACK_KEY, "code=1").set("shelf", "films");
        assert!(tv.sign_out());
        assert_eq!((tv.kept("token"), tv.kept(crate::CALLBACK_KEY), tv.kept("seen")), (None, None, Some(b"1".to_vec())));
        assert_eq!(host::setting("shelf").as_deref(), Some("films"));
        assert!(!tv.sign_out());
    }

    #[test]
    fn the_context_is_the_stand_in_s_own_clock_and_place() {
        let tv = Host::of::<Shelf>();
        assert_eq!(tv.context(), RefreshContext { tier: "a".into(), window_hours: 12, ..Default::default() });
        tv.at(1_767_225_600_000).utc_offset(600).tier("c");
        let ctx = tv.context();
        assert_eq!((ctx.now_ms, ctx.utc_offset_minutes, ctx.tier.as_str(), ctx.since_ms, ctx.window_hours), (1_767_225_600_000, 600, "c", None, 12));
        assert_eq!(ctx.now_ms, host::now_ms());
    }

    #[test]
    fn the_tv_says_which_of_the_plugin_s_rows_are_hidden() {
        let tv = Host::of::<Shelf>();
        assert!(host::hidden_rows().is_empty());
        tv.hide_row("room:kitchen, hall").hide_row("films").hide_row("films");
        assert_eq!(host::hidden_rows(), ["films", "room:kitchen, hall"]);
        tv.show_row("films");
        assert_eq!(host::hidden_rows(), ["room:kitchen, hall"]);
        // A Lounge too old to say leaves every row as shown.
        tv.lounge(None);
        assert!(host::hidden_rows().is_empty());
    }
}
