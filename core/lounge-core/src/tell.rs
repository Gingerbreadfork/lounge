//! Tells an address in the home what happens on this TV, for automations there to act on.
//! Nothing is sent until a person gives an address. The address may be a private one, so it is
//! kept beside the layout and out of backups.

use crate::{now_ms, PlaybackStatus, SessionRecord};
use lounge_plugin_api::HttpRequest;
use lounge_plugins::http::Fetcher;
use lounge_words::t;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ADDRESS: &str = "tell.address";
const LONGEST_ADDRESS: usize = 2000;
const SEND_TIMEOUT_MS: u32 = 5_000;
/// How many events may wait for a slow address before new ones are dropped.
const WAITING: usize = 32;
/// How long playback has to stay as it is before it is told, so a seek is not told as a pause.
const SETTLE: Duration = Duration::from_millis(1500);
/// How often the sender looks whether playback has settled.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// How old an event may be when its turn comes. One held up longer, as by a TV that slept
/// first, is no longer news and is dropped.
const STALE_MS: i64 = 30_000;
/// How long connecting to the address may take. It ends before the whole call's time does, so
/// a server that was never reached is told from one that is slow to answer.
const CONNECT_WITHIN: Duration = Duration::from_secs(3);
/// How long to wait before each further try of an event whose address was not reached.
const AGAIN_AFTER: [Duration; 4] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(10)];

/// Every event there is, in the order the phone lists them.
pub const EVENTS: [&str; 13] =
    ["playing", "paused", "stopped", "awake", "asleep", "screensaver_on", "screensaver_off", "home", "opened", "kids_on", "kids_off", "button", "test"];

/// What is playing, as far as an automation cares.
#[derive(Clone, Default, PartialEq)]
struct Playing {
    /// "playing", "paused" or "stopped".
    status: &'static str,
    title: Option<String>,
    subtitle: Option<String>,
    app: Option<String>,
    package: Option<String>,
}

/// The TV as it was last told. A thing not yet known is told of no change the first time.
#[derive(Default)]
struct Known {
    awake: Option<bool>,
    screensaver: Option<bool>,
    kids: Option<bool>,
    playing: Playing,
    /// A change in playback that has yet to stay put, and when it was first seen.
    settling: Option<(Instant, Playing)>,
}

/// How the last send went, for the phone to say.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub event: String,
    pub at_ms: i64,
    pub ok: bool,
    /// Why it failed, as a sentence.
    pub problem: Option<String>,
}

/// An event in the sender's line, with how often it has been tried and when it is tried next.
struct Waiting {
    queued: Queued,
    tries: usize,
    next: Instant,
}

/// One event on its way to the address.
struct Queued {
    event: String,
    body: String,
    at_ms: i64,
    /// Which address it was meant for, by how many times the address had been set.
    turn: u64,
}

struct Shared {
    tv: String,
    address: Mutex<Option<String>>,
    /// Counts each change of address, so what was queued for an old one is not sent to the new.
    turn: AtomicU64,
    known: Mutex<Known>,
    last: Mutex<Option<Sent>>,
    fetcher: Fetcher,
}

pub(crate) struct Tell {
    shared: Arc<Shared>,
    queue: crossbeam_channel::Sender<Queued>,
}

/// Whether `address` is one that can be called: http or https with a host and no spaces.
fn callable(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    let rest = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://"));
    address.len() <= LONGEST_ADDRESS && rest.is_some_and(|r| r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[')) && !address.chars().any(char::is_whitespace)
}

impl Shared {
    /// The event as it is sent: its name, then the TV as `known` has it, then what belongs to
    /// the event alone.
    fn body(&self, known: &Known, event: &str, more: &[(&str, &str)]) -> String {
        let mut said = serde_json::Map::new();
        said.insert("event".into(), event.into());
        said.insert("tv".into(), self.tv.clone().into());
        said.insert("awake".into(), known.awake.unwrap_or(true).into());
        said.insert("screensaver".into(), known.screensaver.unwrap_or(false).into());
        said.insert("kids".into(), known.kids.unwrap_or(false).into());
        let playing = &known.playing;
        said.insert("playback".into(), (if playing.status.is_empty() { "stopped" } else { playing.status }).into());
        for (name, value) in [("title", &playing.title), ("subtitle", &playing.subtitle), ("app", &playing.app), ("package", &playing.package)] {
            said.insert(name.into(), value.clone().map_or(serde_json::Value::Null, Into::into));
        }
        for (name, value) in more {
            said.insert((*name).into(), (*value).into());
        }
        serde_json::Value::Object(said).to_string()
    }

    /// Calls the address with one event and keeps how it went.
    fn send(&self, event: &str, body: String) -> Sent {
        self.try_send(event, body).0
    }

    /// Calls the address with one event and keeps how it went. Says too whether the address was
    /// not reached at all, as while the TV's network is still coming up.
    fn try_send(&self, event: &str, body: String) -> (Sent, bool) {
        let Some(address) = self.address.lock().clone() else {
            return (Sent { event: event.into(), at_ms: now_ms(), ok: false, problem: Some(t!("No address is set.")) }, false);
        };
        let request = HttpRequest {
            method: "POST".into(),
            url: address,
            headers: [("Content-Type".to_string(), "application/json".to_string())].into(),
            body: Some(body),
            timeout_ms: SEND_TIMEOUT_MS,
            ..Default::default()
        };
        let answered = self.fetcher.fetch_worded(&request, &|_| true);
        // Only a call that reached nothing is safe to make again: one that was cut off may have arrived.
        let unreached = answered.as_ref().is_err_and(|refusal| refusal.unreached);
        let problem = match answered {
            Ok(answer) if answer.status < 300 => None,
            // Following it would lose what was sent, so the person is told to give the new address.
            Ok(answer) if answer.status < 400 => Some(t!("The address has moved. Put in the one it moved to.")),
            Ok(answer) => Some(lounge_words::fill(&t!("The address answered with error {status}."), &[("status", &answer.status)])),
            Err(refusal) => Some(refusal.spoken),
        };
        let sent = Sent { event: event.into(), at_ms: now_ms(), ok: problem.is_none(), problem };
        if let Some(problem) = &sent.problem {
            tracing::warn!("tell: {event} was not taken ({})", for_the_log(problem, &request.url));
        }
        *self.last.lock() = Some(sent.clone());
        (sent, unreached)
    }

    /// Tries an event whose turn has come, and says whether it is done with: sent, refused, too
    /// old to be news, or out of tries. One that reaches nothing is left for another try a
    /// little later, since a TV that has just woken may not have its network yet.
    fn attempt(&self, waiting: &mut Waiting) -> bool {
        let queued = &waiting.queued;
        if queued.turn != self.turn.load(Ordering::Relaxed) || now_ms() - queued.at_ms > STALE_MS {
            tracing::info!("tell: {} was left unsent, it had waited too long", queued.event);
            return true;
        }
        if !self.try_send(&queued.event, queued.body.clone()).1 {
            return true;
        }
        // No wait for a try that would come too late to be made.
        let Some(wait) = AGAIN_AFTER.get(waiting.tries).filter(|wait| now_ms() - queued.at_ms + wait.as_millis() as i64 <= STALE_MS) else { return true };
        waiting.tries += 1;
        waiting.next = Instant::now() + *wait;
        false
    }

    /// Playback that has stayed put long enough to be told, as the events it makes. Something
    /// that gave way to another app is told as stopped first, under its own name.
    fn settled(&self) -> Vec<(&'static str, String)> {
        let mut known = self.known.lock();
        if known.settling.as_ref().is_none_or(|(since, _)| since.elapsed() < SETTLE) {
            return Vec::new();
        }
        let Some((_, next)) = known.settling.take() else { return Vec::new() };
        let mut told = Vec::new();
        let was_on = matches!(known.playing.status, "playing" | "paused");
        if was_on && (next.status == "stopped" || next.package != known.playing.package) {
            let was = std::mem::take(&mut known.playing);
            known.playing = Playing { status: "stopped", app: was.app, package: was.package, ..Playing::default() };
            told.push(("stopped", self.body(&known, "stopped", &[])));
        }
        // Once its ending is told, a thing that stopped is no longer said to be of any app.
        known.playing = if next.status == "stopped" { Playing { status: "stopped", ..Playing::default() } } else { next };
        if known.playing.status != "stopped" {
            told.push((known.playing.status, self.body(&known, known.playing.status, &[])));
        }
        told
    }
}

impl Tell {
    pub fn start(store: &lounge_store::Store, tv: String) -> Tell {
        let address = store.meta(ADDRESS).ok().flatten().filter(|a| callable(a));
        let shared = Arc::new(Shared {
            tv,
            address: Mutex::new(address),
            turn: AtomicU64::new(0),
            known: Mutex::default(),
            last: Mutex::default(),
            fetcher: Fetcher::connecting_within(CONNECT_WITHIN).staying_put(),
        });
        let (queue, waiting) = crossbeam_channel::bounded::<Queued>(WAITING);
        let sender = shared.clone();
        // Sent from a thread of its own, so a slow address holds nothing else up.
        let spawned = std::thread::Builder::new().name("lounge-tell".into()).spawn(crate::in_background(move || {
            // Events are told in the order they came. While the first waits for another try the
            // rest wait behind it, and the thread goes on listening.
            let mut line: VecDeque<Waiting> = VecDeque::new();
            loop {
                let pause = line.front().map_or(LOOK_EVERY, |first| first.next.saturating_duration_since(Instant::now()).min(LOOK_EVERY));
                match waiting.recv_timeout(pause) {
                    // A button press is a command and not a state: it is sent now or not at all.
                    Ok(queued) if queued.event == "button" => {
                        if queued.turn == sender.turn.load(Ordering::Relaxed) {
                            sender.send(&queued.event, queued.body);
                        }
                    }
                    Ok(queued) if line.len() < WAITING => line.push_back(Waiting { queued, tries: 0, next: Instant::now() }),
                    Ok(queued) => tracing::warn!("tell: {} was dropped, the address is not keeping up", queued.event),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                        for (event, body) in sender.settled() {
                            if sender.address.lock().is_some() {
                                sender.send(event, body);
                            }
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
                if line.front_mut().is_some_and(|first| first.next <= Instant::now() && sender.attempt(first)) {
                    line.pop_front();
                }
            }
        }));
        if let Err(e) = spawned {
            tracing::warn!("tell: no thread to send from ({e})");
        }
        Tell { shared, queue }
    }

    pub fn address(&self) -> Option<String> {
        self.shared.address.lock().clone()
    }

    pub fn last(&self) -> Option<Sent> {
        self.shared.last.lock().clone()
    }

    /// Sets the address, or with nothing takes it away. An error is a sentence for the screen.
    pub fn set_address(&self, store: &lounge_store::Store, address: Option<&str>) -> Result<(), String> {
        let address = address.map(str::trim).filter(|a| !a.is_empty());
        if address.is_some_and(|a| !callable(a)) {
            return Err(t!("An address starts with http:// or https:// and has no spaces."));
        }
        // The scheme is kept in lower case, which is how the request is made.
        let address = address.map(|a| match a.split_once("://") {
            Some((scheme, rest)) => format!("{}://{rest}", scheme.to_ascii_lowercase()),
            None => a.to_string(),
        });
        store.set_meta(ADDRESS, address.as_deref().unwrap_or("")).map_err(|e| {
            tracing::warn!("tell: the address was not kept ({e})");
            t!("The TV couldn't keep that address. Try again.")
        })?;
        *self.shared.address.lock() = address;
        self.shared.turn.fetch_add(1, Ordering::Relaxed);
        *self.shared.last.lock() = None;
        Ok(())
    }

    /// Queues one event for the address, if there is one.
    fn event(&self, event: &str, more: &[(&str, &str)]) {
        if self.shared.address.lock().is_none() {
            return;
        }
        let body = self.shared.body(&self.shared.known.lock(), event, more);
        let queued = Queued { event: event.to_string(), body, at_ms: now_ms(), turn: self.shared.turn.load(Ordering::Relaxed) };
        if self.queue.try_send(queued).is_err() {
            tracing::warn!("tell: {event} was dropped, the address is not keeping up");
        }
    }

    /// Sends a test event now and says how it went.
    pub fn test(&self) -> Sent {
        let body = self.shared.body(&self.shared.known.lock(), "test", &[]);
        self.shared.send("test", body)
    }

    /// The media sessions as they stand, the one that matters most first. A change that stays
    /// put is told a moment later.
    pub fn sessions(&self, sessions: &[SessionRecord]) {
        let mut known = self.shared.known.lock();
        let first = known.playing.status.is_empty();
        // What was last playing is what a pause or an ending is about. Something else that has
        // sat paused all along is not news.
        let ours = known.settling.as_ref().map_or(&known.playing, |(_, next)| next).package.clone();
        let of = |s: &SessionRecord, status: &'static str| Playing {
            status,
            title: s.title.clone().filter(|t| !t.trim().is_empty()),
            subtitle: s.subtitle.clone().filter(|t| !t.trim().is_empty()),
            app: Some(s.app_label.clone()),
            package: Some(s.package.clone()),
        };
        let playing = sessions.iter().find(|s| s.status == PlaybackStatus::Playing);
        let paused = sessions.iter().find(|s| s.status == PlaybackStatus::Paused && (first || ours.as_deref() == Some(s.package.as_str())));
        let now = match (playing, paused) {
            (Some(s), _) => of(s, "playing"),
            (None, Some(s)) => of(s, "paused"),
            (None, None) => Playing { status: "stopped", ..Playing::default() },
        };
        if first {
            // The first report after a start says how things are, which is no change to tell of.
            known.playing = now;
        } else if now == known.playing {
            known.settling = None;
        } else if known.settling.as_ref().is_none_or(|(_, waiting)| *waiting != now) {
            known.settling = Some((Instant::now(), now));
        }
    }

    /// Whether the TV is awake and whether its screensaver is up, as the shell last saw them.
    pub fn device(&self, awake: bool, screensaver: bool) {
        let (was_awake, was_screensaver) = {
            let mut known = self.shared.known.lock();
            (known.awake.replace(awake), known.screensaver.replace(screensaver))
        };
        if was_screensaver.is_some_and(|was| was != screensaver) {
            self.event(if screensaver { "screensaver_on" } else { "screensaver_off" }, &[]);
        }
        if was_awake.is_some_and(|was| was != awake) {
            self.event(if awake { "awake" } else { "asleep" }, &[]);
        }
    }

    pub fn kids(&self, on: bool) {
        let was = self.shared.known.lock().kids.replace(on);
        if was.is_some_and(|was| was != on) {
            self.event(if on { "kids_on" } else { "kids_off" }, &[]);
        }
    }

    /// Lounge's home screen came to the front, which a sleeping TV does not show.
    pub fn home(&self) {
        let slept = self.shared.known.lock().awake.replace(true) == Some(false);
        if slept {
            self.event("awake", &[]);
        }
        self.event("home", &[]);
    }

    /// Something was opened on the TV through Lounge: its title, and the app it opens in where
    /// that is known.
    pub fn opened(&self, title: &str, app: Option<&str>, package: Option<&str>) {
        let mut more = vec![("opened", title)];
        more.extend(app.map(|a| ("opened_app", a)));
        more.extend(package.map(|p| ("opened_package", p)));
        self.event("opened", &more);
    }

    /// A button on the remote that was given the job of telling the home.
    pub fn button(&self, name: &str) {
        self.event("button", &[("button", name)]);
    }
}

/// What went wrong with a call to `url`, fit for the log: a webhook's path is its secret, so the
/// address in it is cut down to its server.
fn for_the_log(problem: &str, url: &str) -> String {
    problem.replace(&lounge_plugins::http::redact(url), &lounge_plugins::http::server_alone(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_names_the_server_and_not_the_secret_path() {
        let url = "http://homeassistant.local:8123/api/webhook/a-long-secret?x=1";
        let said = format!("{} didn't answer. Check the address, then try again.", lounge_plugins::http::redact(url));
        assert_eq!(for_the_log(&said, url), "http://homeassistant.local:8123 didn't answer. Check the address, then try again.");
        assert_eq!(for_the_log("The address answered with error 404.", url), "The address answered with error 404.");
    }

    #[test]
    fn only_a_web_address_with_a_host_can_be_called() {
        assert!(callable("http://homeassistant.local:8123/api/webhook/lounge"));
        assert!(callable("https://example.org/hook?token=abc"));
        assert!(callable("HTTP://192.168.1.10:8123/api/webhook/x"));
        assert!(callable("http://[fe80::1]:8123/hook"));
        for bad in ["", "homeassistant.local", "ftp://example.org", "http://", "http:///path", "http://?x", "http://exa mple.org"] {
            assert!(!callable(bad), "{bad}");
        }
    }
}
