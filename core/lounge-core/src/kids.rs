//! Kids mode: a home of the apps a parent allowed, left with a code of four arrow presses.
//! Which apps are allowed is part of the layout, so a backup carries it. Whether the mode is on,
//! its code, a reset under way, its time each day and bedtime, and the time used today belong to
//! this TV alone and are kept beside the layout.

use crate::{HomeSnapshot, Inner, State};
use lounge_words::t;
use std::collections::HashSet;
use std::sync::atomic::Ordering;

const ON: &str = "kids.on";
const CODE: &str = "kids.code";
const RESET_AT: &str = "kids.reset_at";
const TRIES_MADE: &str = "kids.tries";
const LIMITS: &str = "kids.limits";
const TIME: &str = "kids.time";

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;
/// When each day's time starts again, in minutes after midnight. An evening's watching counts to
/// its own day, and the time comes back in the morning rather than at midnight.
pub const DAY_TURNS_MINUTE: u32 = 4 * 60;
/// How long before the time ends the child is told.
const WARN_MS: i64 = 5 * MINUTE_MS;
/// The longest stretch counted at once.
const LONGEST_STEP_MS: i64 = 3 * MINUTE_MS;
/// While Kids mode is on its time is looked at this often.
pub(crate) const LOOK_EVERY_MS: i64 = MINUTE_MS;
const MOST_MINUTES: u32 = 24 * 60;
/// The most more time given at once, in minutes.
const MOST_MORE_MINUTES: u32 = 4 * 60;
/// When this version of Lounge was written. A clock before it has not been set, as on a TV that
/// starts with no network and reads its firmware's date.
const WRITTEN_MS: i64 = 1_796_083_200_000;
/// How far a reading may stray from the believed clock and still agree with it.
const AGREE_MS: i64 = 3 * MINUTE_MS;
/// How long a reading ahead of the believed clock keeps step before it is believed. Network time
/// arriving after a start is the usual case, so the wait is short.
const AHEAD_WAIT_MS: i64 = 2 * MINUTE_MS;
/// How long a reading behind the believed clock keeps step before it is believed.
const BEHIND_WAIT_MS: i64 = 60 * MINUTE_MS;
/// How far the believed clock moves on before it is written down again for its own sake.
const KEEP_CLOCK_MS: i64 = 15 * MINUTE_MS;
/// How much more waiting on a reading is written down at a time.
const KEEP_WAIT_MS: i64 = 5 * MINUTE_MS;
/// How long a wait on the clock goes before the screen tells of it, longer than a reading ahead takes.
const SHOW_WAIT_MS: i64 = 5 * MINUTE_MS;

/// How many arrow presses a code has.
pub const CODE_LENGTH: usize = 4;
/// How many wrong codes are taken before the next has to wait.
const TRIES: u32 = 3;
/// How long each round of wrong codes has to wait, the last for every round after it.
const WAITS_MS: [i64; 4] = [60_000, 5 * 60_000, 15 * 60_000, 60 * 60_000];
/// How long without a wrong code or a wait before the wrong ones are forgotten.
const FORGIVEN_AFTER_MS: i64 = 3_600_000;
/// How long a forgotten code takes to clear itself.
pub const RESET_MS: i64 = 24 * 3_600_000;

/// Kids mode as this TV holds it.
#[derive(Default)]
pub(crate) struct Kids {
    pub on: bool,
    /// The code, kept only as a sum of it.
    code: Option<String>,
    /// When a code reported forgotten ends the mode.
    pub reset_at_ms: Option<i64>,
    /// Wrong codes since the last right one or the last wait.
    wrong: u32,
    /// How many times the tries have run out.
    rounds: usize,
    wait_until_ms: i64,
    /// When the last wrong code was entered.
    last_wrong_ms: i64,
    /// How long may be watched each day, in minutes.
    daily_minutes: Option<u32>,
    bedtime: Option<KidsBedtime>,
    /// The time watched since the day began, measured in elapsed time, and more time given for it.
    used_ms: i64,
    extra_ms: i64,
    /// When the day being counted ends, as the believed clock reads it.
    day_ends_ms: Option<i64>,
    /// The time zone that end was worked out in, so a move to another is noticed.
    day_offset: Option<i32>,
    /// Bedtime put off by more time given: the night it is for, and when it starts that night.
    moved: Option<(i64, i64)>,
    /// The believed clock: a reading, and the elapsed time it was taken at.
    believed: Option<(i64, i64)>,
    /// The TV started again since the believed reading, so how much time went by is not known.
    unanchored: bool,
    /// A reading that disagrees with the believed clock, while it is waited on.
    doubt: Option<Doubt>,
    /// Since when, in elapsed time, the limits have waited on the clock.
    waiting_since: Option<i64>,
    /// The rest under way.
    resting: Option<Resting>,
    /// Since when, in elapsed time, the time counts.
    counting_since: Option<i64>,
    /// What was last written down, to tell when it is due again.
    kept: Option<Kept>,
    /// What the TV is doing, as the shell last said.
    asleep: bool,
    screensaver: bool,
    /// Whether the shell has said what the TV is doing since Lounge started.
    told: bool,
    /// Whether anything a person does since Lounge started shows someone is watching. Until then
    /// nothing counts, since a start can come in the middle of hours on the screensaver.
    watched: bool,
}

/// A reading of the clock that disagrees with the believed one, and how long it has kept step.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Doubt {
    reading_ms: i64,
    /// The elapsed time it was read at.
    at: i64,
    waited_ms: i64,
    /// It was read before the TV started again, so whether it kept step since cannot be told.
    before_start: bool,
}

/// A rest under way. Whatever the clock says later, it ends by `deadline`, the elapsed time it
/// had left when it began.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Resting {
    bedtime: bool,
    /// The night of a bedtime.
    night: i64,
    /// When it ends, as the believed clock read it as it began.
    until_ms: i64,
    deadline: i64,
}

/// What was last written down of the time.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    count: String,
    believed_ms: i64,
    waited_ms: i64,
}

/// Bedtime, from a time in the evening to one in the morning, each in minutes after midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsBedtime {
    pub from_minute: u32,
    pub to_minute: u32,
}

/// Kids mode resting: the day's time is used up, or it is bedtime.
#[derive(Clone, Debug, PartialEq, uniffi::Record, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsRest {
    pub bedtime: bool,
    /// When the time comes back: the end of bedtime, or the turn of the day.
    pub until_ms: i64,
}

/// When Kids mode's time next ends, and whether bedtime is what ends it.
#[derive(Clone, Debug, PartialEq, uniffi::Record, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsEnding {
    pub at_ms: i64,
    pub bedtime: bool,
}

/// Kids mode as the screen and the phone are told of it.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsStatus {
    pub on: bool,
    /// A code has been set, which the mode needs before it starts.
    pub has_code: bool,
    /// The packages of the apps children may open.
    pub apps: Vec<String>,
    /// When a code reported forgotten ends the mode.
    pub reset_at_ms: Option<i64>,
    /// Until when no code is taken, after too many wrong ones.
    pub wait_until_ms: Option<i64>,
    /// How long may be watched each day, in minutes, when there is a limit.
    #[uniffi(default = None)]
    pub daily_minutes: Option<u32>,
    #[uniffi(default = None)]
    pub bedtime: Option<KidsBedtime>,
    /// The time left today, when there is a daily limit.
    #[uniffi(default = None)]
    pub left_ms: Option<i64>,
    /// When the bedtime under way or the next one starts, and when it ends.
    #[uniffi(default = None)]
    pub bedtime_starts_ms: Option<i64>,
    #[uniffi(default = None)]
    pub bedtime_ends_ms: Option<i64>,
    /// Whether the mode is resting now, and until when.
    #[uniffi(default = None)]
    pub rest: Option<KidsRest>,
    /// A time limit waits on the TV's clock, which changed and has not yet kept good time long enough.
    #[uniffi(default = false)]
    pub clock_waiting: bool,
    /// A time limit is set but the TV's clock has never read a time that could be right, so
    /// there are no limits.
    #[uniffi(default = false)]
    pub clock_unset: bool,
    /// The TV started again and its clock has not been confirmed since, so the time each day
    /// rests nothing and bedtime does not start until it is.
    #[uniffi(default = false)]
    pub clock_after_start: bool,
}

/// The TV's clock: the time now, its offset from UTC and its next daylight-saving change.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Clock {
    pub now_ms: i64,
    pub offset_minutes: i32,
    /// When the offset next changes, and what it is from then.
    pub next: Option<(i64, i32)>,
    /// Milliseconds since the TV started, counted through its sleep as well.
    pub elapsed_ms: i64,
}

impl Clock {
    pub fn of(inner: &Inner) -> Clock {
        Clock { now_ms: crate::now_ms(), offset_minutes: inner.utc_offset_minutes.load(Ordering::Relaxed), next: *inner.next_utc_offset.lock(), elapsed_ms: elapsed_ms() }
    }

    /// Whether the clock could be right: not earlier than this version of Lounge was written.
    fn set(&self) -> bool {
        self.now_ms >= WRITTEN_MS
    }

    /// The same clock reading `now_ms`.
    fn reading(&self, now_ms: i64) -> Clock {
        Clock { now_ms, ..*self }
    }

    fn offset_ms(&self, at_ms: i64) -> i64 {
        let minutes = match self.next {
            Some((change, after)) if at_ms >= change => after,
            _ => self.offset_minutes,
        };
        minutes as i64 * MINUTE_MS
    }

    /// The local time at `at_ms`, as milliseconds the way the clock on the wall reads them.
    fn local(&self, at_ms: i64) -> i64 {
        at_ms + self.offset_ms(at_ms)
    }

    /// The moment the clock shows `local_ms`. A time the clock skips falls on the moment it skips
    /// at, and a time it shows twice is the first of the two.
    fn instant(&self, local_ms: i64) -> i64 {
        let before = local_ms - self.offset_minutes as i64 * MINUTE_MS;
        let Some((change, after)) = self.next else { return before };
        if before < change {
            return before;
        }
        let later = local_ms - after as i64 * MINUTE_MS;
        if later >= change { later } else { change }
    }

    /// The next turn of the day after now.
    fn next_turn(&self) -> i64 {
        let day = (self.local(self.now_ms) - DAY_TURNS_MINUTE as i64 * MINUTE_MS).div_euclid(DAY_MS);
        self.instant((day + 1) * DAY_MS + DAY_TURNS_MINUTE as i64 * MINUTE_MS)
    }
}

/// Milliseconds since the TV started, through its sleep, which is what keeps across a restart of Lounge.
fn elapsed_ms() -> i64 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: clock_gettime only writes the timespec it is given.
        if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) } == 0 {
            // The fields are narrower on a 32-bit TV.
            #[allow(clippy::unnecessary_cast)]
            return t.tv_sec as i64 * 1000 + t.tv_nsec as i64 / 1_000_000;
        }
    }
    static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    STARTED.get_or_init(std::time::Instant::now).elapsed().as_millis() as i64
}

/// What tells one start of the TV from another, where the system says.
fn boot_id() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok().map(|id| id.trim().to_string()).filter(|id| !id.is_empty() && !id.contains(','))
}

/// What became of a code entered to leave Kids mode.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum KidsLeave {
    Left,
    Wrong { tries_left: u32 },
    Wait { until_ms: i64 },
}

fn sum(code: &str) -> String {
    blake3::derive_key("lounge kids mode code", code.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `code` is four arrow presses, each written U, D, L or R.
pub(crate) fn well_formed(code: &str) -> bool {
    code.len() == CODE_LENGTH && code.bytes().all(|b| matches!(b, b'U' | b'D' | b'L' | b'R'))
}

impl Kids {
    pub fn load(store: &lounge_store::Store) -> Kids {
        Kids::load_with(store, boot_id(), elapsed_ms())
    }

    /// Reads Kids mode back from the store, in the start of the TV `boot` names, `elapsed_ms` into it.
    fn load_with(store: &lounge_store::Store, boot: Option<String>, elapsed_ms: i64) -> Kids {
        let read = |key: &str| store.meta(key).ok().flatten().filter(|v| !v.is_empty());
        // The tries are kept too, so restarting the app does not start the waits over.
        let tries: Vec<i64> = read(TRIES_MADE).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
        let made = |at: usize| tries.get(at).copied().unwrap_or(0);
        let limits: Vec<Option<i64>> = read(LIMITS).map(|v| v.split(',').map(|n| n.parse().ok()).collect()).unwrap_or_default();
        let limit = |at: usize| limits.get(at).copied().flatten().and_then(|n| u32::try_from(n).ok());
        let bedtime = match (limit(1), limit(2)) {
            (Some(from_minute), Some(to_minute)) => Some(KidsBedtime { from_minute, to_minute }).filter(bedtime_fits),
            _ => None,
        };
        let mut kids = Kids {
            on: read(ON).is_some(),
            code: read(CODE),
            reset_at_ms: read(RESET_AT).and_then(|v| v.parse().ok()),
            wrong: made(0).clamp(0, TRIES as i64) as u32,
            rounds: made(1).clamp(0, WAITS_MS.len() as i64) as usize,
            wait_until_ms: made(2),
            last_wrong_ms: made(3),
            daily_minutes: limit(0).filter(|&m| daily_fits(m)),
            bedtime,
            ..Kids::default()
        };
        if let Some(time) = read(TIME) {
            kids.read_time(&time, boot, elapsed_ms);
        }
        kids
    }

    /// Takes the time as `time_meta` wrote it. After the TV has started again the elapsed time
    /// since starts over, so the believed clock is taken as it was last read and doubted, and a
    /// rest under way is let go until a clock is believed again.
    fn read_time(&mut self, time: &str, boot: Option<String>, elapsed_ms: i64) {
        let parts: Vec<&str> = time.split(',').collect();
        if parts.first() != Some(&"1") {
            return;
        }
        let n = |at: usize| parts.get(at).and_then(|v| v.parse::<i64>().ok());
        let yes = |at: usize| parts.get(at) == Some(&"1");
        self.used_ms = n(1).unwrap_or(0).max(0);
        self.extra_ms = n(2).unwrap_or(0).max(0);
        self.day_ends_ms = n(3);
        self.day_offset = n(4).and_then(|o| i32::try_from(o).ok());
        self.moved = n(5).zip(n(6));
        let believed = n(7).zip(n(8));
        let stored_boot = parts.get(18).filter(|id| !id.is_empty()).map(|id| id.to_string());
        let same_start = match (&stored_boot, &boot) {
            (Some(was), Some(is)) => was == is && believed.is_none_or(|(_, at)| at <= elapsed_ms),
            _ => believed.is_none_or(|(_, at)| at <= elapsed_ms),
        };
        let doubt = n(10).zip(n(11)).map(|(reading_ms, at)| Doubt { reading_ms, at, waited_ms: n(12).unwrap_or(0).max(0), before_start: yes(13) });
        if same_start {
            self.believed = believed;
            self.unanchored = yes(9);
            self.doubt = doubt;
            if let (Some(night), Some(until_ms), Some(deadline)) = (n(15), n(16), n(17)) {
                self.resting = Some(Resting { bedtime: yes(14), night, until_ms, deadline });
            }
        } else {
            self.believed = believed.map(|(reading, _)| (reading, elapsed_ms));
            self.unanchored = believed.is_some();
            self.doubt = doubt.map(|d| Doubt { before_start: true, ..d });
        }
    }

    fn watching(&self) -> bool {
        self.on && !self.asleep && !self.screensaver
    }

    fn limited(&self) -> bool {
        self.daily_minutes.is_some() || self.bedtime.is_some()
    }

    /// The believed clock as it reads now.
    fn believed_clock(&self, clock: &Clock) -> Option<Clock> {
        self.believed.map(|(reading, at)| clock.reading(reading + (clock.elapsed_ms - at)))
    }

    /// Whether the limits wait on the clock: a reading disagrees with the believed one, or the TV
    /// started again and no reading has agreed since.
    fn waiting(&self) -> bool {
        self.doubt.is_some() || self.unanchored
    }

    /// Whether waiting on the clock is worth telling a grown-up of: a reading behind the believed
    /// one, which waits long, or any wait that has gone on longer than a reading ahead takes.
    fn waiting_shown(&self, clock: &Clock) -> bool {
        let behind = self.doubt.zip(self.believed_clock(clock)).is_some_and(|(d, b)| d.reading_ms < b.now_ms);
        self.waiting() && (behind || self.waiting_since.is_some_and(|since| clock.elapsed_ms - since >= SHOW_WAIT_MS))
    }

    /// A grown-up changing a time setting takes the clock as it reads. After the TV started again,
    /// a clock ahead is time that went by, so a day that should have turned turns; one behind has
    /// nothing to place it by, and with a grown-up there a new day starts.
    fn grown_up_takes(&mut self, clock: &Clock) {
        if !self.waiting() || !clock.set() {
            return;
        }
        let ahead = self.believed_clock(clock).is_none_or(|b| clock.now_ms >= b.now_ms);
        let after_start = self.unanchored;
        self.believe(clock, after_start && ahead);
        if after_start && !ahead {
            self.new_day(clock);
        }
    }

    /// Weighs the clock as it reads now against the believed one. A reading that agrees is
    /// believed, and one that keeps step long enough is believed in its place.
    fn observe(&mut self, clock: &Clock) {
        let (reading, at) = (clock.now_ms, clock.elapsed_ms);
        if !clock.set() {
            self.doubt = None;
            return;
        }
        let Some(now) = self.believed_clock(clock).map(|b| b.now_ms) else {
            // With nothing believed yet there is nothing for a reading to disagree with.
            self.believed = Some((reading, at));
            return;
        };
        if (reading - now).abs() <= AGREE_MS {
            self.believed = Some((reading, at));
            self.doubt = None;
            self.unanchored = false;
            return;
        }
        let waited = match self.doubt {
            Some(d) if d.before_start && reading >= d.reading_ms => d.waited_ms,
            Some(d) if !d.before_start && at >= d.at && (reading - (d.reading_ms + (at - d.at))).abs() <= AGREE_MS => d.waited_ms + (at - d.at),
            _ => 0,
        };
        // After the TV started again, a clock behind the last believed one cannot be told from a
        // stale one, so it is never believed by waiting and nothing of the wait is kept.
        if self.unanchored && reading < now {
            self.doubt = Some(Doubt { reading_ms: reading, at, waited_ms: 0, before_start: false });
            return;
        }
        self.doubt = Some(Doubt { reading_ms: reading, at, waited_ms: waited, before_start: false });
        if waited >= if reading > now { AHEAD_WAIT_MS } else { BEHIND_WAIT_MS } {
            // A clock ahead after a start is time that went by while the TV was off.
            let passed = self.unanchored && reading > now;
            self.believe(clock, passed);
        }
    }

    /// Takes the clock as it reads now. Unless time is known to have gone by, what was used stays
    /// used and the day ends at the clock's next turn.
    fn believe(&mut self, clock: &Clock, passed: bool) {
        self.believed = Some((clock.now_ms, clock.elapsed_ms));
        self.doubt = None;
        self.unanchored = false;
        if !passed && self.day_ends_ms.is_some() {
            self.day_ends_ms = Some(clock.next_turn());
            self.day_offset = Some(clock.offset_minutes);
            self.moved = None;
        }
    }

    /// Turns the day when the believed clock passes its end. A move to another time zone moves
    /// the end to that zone's next turn and gives nothing back. Nothing turns while the clock is
    /// waited on.
    fn keep_day(&mut self, clock: &Clock) {
        if self.waiting() {
            return;
        }
        let Some(b) = self.believed_clock(clock) else { return };
        match self.day_ends_ms {
            Some(end) if b.now_ms >= end => self.new_day(&b),
            Some(_) if self.day_offset.is_some_and(|o| o != clock.offset_minutes) => self.day_ends_ms = Some(b.next_turn()),
            None => self.day_ends_ms = Some(b.next_turn()),
            _ => {}
        }
        self.day_offset = Some(clock.offset_minutes);
    }

    fn new_day(&mut self, believed: &Clock) {
        self.used_ms = 0;
        self.extra_ms = 0;
        self.day_ends_ms = Some(believed.next_turn());
    }

    /// The time left today while there is a daily limit, below zero when more than that was used.
    fn left_ms(&self) -> Option<i64> {
        self.daily_minutes.map(|m| m as i64 * MINUTE_MS + self.extra_ms - self.used_ms)
    }

    /// The bedtime under way or the next one by `clock`: its night, when it starts and when it
    /// ends. A night is the number of the evening's date, and the morning before the end still
    /// belongs to it.
    fn night(&self, clock: &Clock) -> Option<(i64, i64, i64)> {
        let bedtime = self.bedtime?;
        let local = clock.local(clock.now_ms);
        let minute = (local.rem_euclid(DAY_MS) / MINUTE_MS) as u32;
        let date = local.div_euclid(DAY_MS);
        let night = if minute < bedtime.to_minute { date - 1 } else { date };
        let starts = match self.moved {
            Some((moved, at)) if moved == night => at,
            _ => clock.instant(night * DAY_MS + bedtime.from_minute as i64 * MINUTE_MS),
        };
        let ends = clock.instant((night + 1) * DAY_MS + bedtime.to_minute as i64 * MINUTE_MS);
        Some((night, starts, ends))
    }

    /// The rest the believed clock calls for now: bedtime first, since it says when the TV is
    /// back, and the day's time used up. Bedtime does not start while the clock is waited on, and
    /// nothing starts after the TV started again until a clock is believed.
    fn due_rest(&self, clock: &Clock) -> Option<Resting> {
        let b = self.believed_clock(clock).filter(|_| self.on)?;
        if let Some((night, _, ends)) = self.night(&b).filter(|&(_, starts, ends)| !self.waiting() && starts <= b.now_ms && b.now_ms < ends) {
            return Some(Resting { bedtime: true, night, until_ms: ends, deadline: clock.elapsed_ms + (ends - b.now_ms) });
        }
        if !self.unanchored && self.left_ms().is_some_and(|left| left <= 0) {
            let end = self.day_ends_ms?;
            return Some(Resting { bedtime: false, night: 0, until_ms: end, deadline: clock.elapsed_ms + (end - b.now_ms).max(0) });
        }
        None
    }

    /// Starts, keeps or ends the rest. A rest under way carries on while the clock is waited on,
    /// and always ends by its deadline: a bedtime is then over for that night, and the day turns.
    fn keep_rest(&mut self, clock: &Clock) {
        if let Some(r) = self.resting {
            if clock.elapsed_ms >= r.deadline {
                self.resting = None;
                if r.bedtime {
                    self.moved = Some((r.night, i64::MAX));
                } else if let Some(b) = self.believed_clock(clock) {
                    self.new_day(&b);
                }
            } else if !self.on {
                self.resting = None;
            } else if self.waiting() {
                return;
            } else if let Some(due) = self.due_rest(clock).filter(|due| due.bedtime == r.bedtime) {
                // The clock may have moved its end, as a move of time zone does, but never later.
                self.resting = Some(Resting { until_ms: due.until_ms, deadline: r.deadline.min(due.deadline), ..r });
                return;
            } else {
                self.resting = None;
            }
        }
        self.resting = self.due_rest(clock);
    }

    fn rest(&self) -> Option<KidsRest> {
        self.resting.filter(|_| self.on).map(|r| KidsRest { bedtime: r.bedtime, until_ms: r.until_ms })
    }

    /// When the time next ends if watching goes on from now, while the mode is not resting, on the
    /// TV's own clock, which is what the screen counts down by. The daily limit ends it only while
    /// the time counts, and never past the turn of the day.
    fn ending(&self, clock: &Clock) -> Option<KidsEnding> {
        if !self.on || self.resting.is_some() {
            return None;
        }
        let b = self.believed_clock(clock)?;
        let by_limit = self
            .left_ms()
            .filter(|_| self.counting_since.is_some())
            .map(|left| b.now_ms + left.max(0))
            .filter(|&at| self.day_ends_ms.is_none_or(|end| at < end));
        let by_bedtime = self.night(&b).filter(|&(_, starts, ends)| !self.waiting() && starts < ends && starts >= b.now_ms).map(|(_, starts, _)| starts);
        let (at, bedtime) = match (by_limit, by_bedtime) {
            (Some(limit), Some(bed)) if limit < bed => (limit, false),
            (_, Some(bed)) => (bed, true),
            (Some(limit), None) => (limit, false),
            (None, None) => return None,
        };
        Some(KidsEnding { at_ms: clock.now_ms + (at - b.now_ms), bedtime })
    }

    /// The ending, once it is close enough for the child to be told.
    fn ending_soon(&self, clock: &Clock) -> Option<KidsEnding> {
        self.ending(clock).filter(|ending| ending.at_ms - clock.now_ms <= WARN_MS)
    }

    /// The next moment on the TV's own clock that the time may change what the home shows.
    fn next_change(&self, clock: &Clock) -> Option<i64> {
        if !self.on {
            return None;
        }
        let b = self.believed_clock(clock)?;
        let mine = |at: i64| clock.now_ms + (at - b.now_ms);
        let night = self.night(&b);
        let ending = self.ending(clock).map(|e| e.at_ms);
        [
            self.resting.map(|r| clock.now_ms + (r.deadline - clock.elapsed_ms)),
            self.resting.map(|r| mine(r.until_ms)),
            self.day_ends_ms.map(mine),
            night.map(|(_, starts, _)| starts).filter(|&s| s != i64::MAX).map(mine),
            night.map(|(_, _, ends)| mine(ends)),
            ending.map(|at| at - WARN_MS),
            ending,
        ]
        .into_iter()
        .flatten()
        .filter(|&at| at > clock.now_ms)
        .min()
    }

    /// Takes what the shell says the TV is doing. True when that changed.
    fn told_device(&mut self, awake: bool, screensaver: bool) -> bool {
        let changed = self.asleep == awake || self.screensaver != screensaver;
        self.asleep = !awake;
        self.screensaver = screensaver;
        if std::mem::replace(&mut self.told, true) && awake && !screensaver {
            self.watched = true;
        }
        changed
    }

    /// The part of what is written down that must be written whenever it changes.
    fn count_meta(&self) -> String {
        let meta = time_meta(self, None);
        // Leave out the believed reading and the doubted one, which move on by themselves; that a
        // reading is doubted is kept.
        let parts: Vec<&str> = meta.split(',').collect();
        let kept: Vec<&str> = parts.iter().enumerate().filter(|(i, _)| ![7, 8, 10, 11, 12].contains(i)).map(|(_, p)| *p).collect();
        format!("{},{}", kept.join(","), self.doubt.is_some())
    }

    /// Whether the time is due to be written down: when the count or the rest changes, or when the
    /// believed clock or a wait on a reading has moved on by a few minutes since it was last written.
    fn keep_due(&self, clock: &Clock) -> bool {
        let Some(kept) = &self.kept else { return self.limited() || self.used_ms > 0 };
        if kept.count != self.count_meta() {
            return true;
        }
        let believed = self.believed_clock(clock).map(|b| b.now_ms).unwrap_or(kept.believed_ms);
        let waited = self.doubt.map_or(0, |d| d.waited_ms);
        self.limited() && ((believed - kept.believed_ms).abs() >= KEEP_CLOCK_MS || waited - kept.waited_ms >= KEEP_WAIT_MS)
    }

    /// Weighs the clock, turns the day, adds the time watched since it was last counted, keeps the
    /// rest, and starts or stops the count as things stand now. Says whether any time was added.
    fn count(&mut self, clock: &Clock) -> bool {
        self.observe(clock);
        self.keep_day(clock);
        if self.waiting() {
            self.waiting_since.get_or_insert(clock.elapsed_ms);
        } else {
            self.waiting_since = None;
        }
        let mut counted = false;
        // Nothing counts once the mode is off, not even the moments since the last look.
        if let Some(since) = self.counting_since.take().filter(|_| self.on) {
            let step = (clock.elapsed_ms - since).clamp(0, LONGEST_STEP_MS);
            if step > 0 {
                self.used_ms += step;
                counted = true;
            }
        }
        self.keep_rest(clock);
        if self.watching() && self.watched && self.daily_minutes.is_some() && self.believed.is_some() && self.resting.is_none() {
            self.counting_since = Some(clock.elapsed_ms);
        }
        counted
    }

    /// More time: from now while resting, and otherwise from the moment watching would end. What
    /// a daily limit lacks is added to today's time, and a bedtime in the way is put off.
    fn give_more(&mut self, minutes: u32, clock: &Clock) {
        if !self.on {
            return;
        }
        let Some(b) = self.believed_clock(clock) else { return };
        let now = b.now_ms;
        let left = self.left_ms();
        let night = self.night(&b).filter(|&(_, starts, ends)| !self.waiting() && starts < ends);
        let from = if self.resting.is_some() {
            now
        } else {
            match [left.map(|l| now + l.max(0)), night.map(|(_, starts, _)| starts)].into_iter().flatten().min() {
                Some(at) => at.max(now),
                None => return,
            }
        };
        let until = from + minutes as i64 * MINUTE_MS;
        if let Some(left) = left.filter(|&left| left < until - now) {
            self.extra_ms += until - now - left;
        }
        if let Some((night, _, _)) = night.filter(|&(_, starts, ends)| starts < until && now < ends) {
            self.moved = Some((night, until));
        }
        // A bedtime under way is put off by its own night, which holds while the clock is waited on.
        if let Some(r) = self.resting.take().filter(|r| r.bedtime) {
            self.moved = Some((r.night, until));
        }
    }
}

fn daily_fits(minutes: u32) -> bool {
    (1..=MOST_MINUTES).contains(&minutes)
}

/// Whether a bedtime starts in the afternoon or evening and ends by noon, so it spans midnight.
fn bedtime_fits(b: &KidsBedtime) -> bool {
    (12 * 60..24 * 60).contains(&b.from_minute) && b.to_minute < 12 * 60
}

fn keep(state: &State) {
    let k = &state.kids;
    let saved = state
        .store
        .set_meta(ON, if k.on { "1" } else { "" })
        .and_then(|_| state.store.set_meta(CODE, k.code.as_deref().unwrap_or("")))
        .and_then(|_| state.store.set_meta(RESET_AT, &k.reset_at_ms.map(|at| at.to_string()).unwrap_or_default()))
        .and_then(|_| state.store.set_meta(TRIES_MADE, &format!("{},{},{},{}", k.wrong, k.rounds, k.wait_until_ms, k.last_wrong_ms)));
    if let Err(e) = saved {
        tracing::warn!("could not keep Kids mode as it stands ({e})");
    }
}

/// Writes down the time each day, bedtime, the time used and the believed clock, so a restart or
/// a power cut neither gives the day's time back nor starts a wait on the clock over.
fn keep_time(state: &mut State, clock: &Clock) {
    let (time, limits) = (time_meta(&state.kids, boot_id()), limits_meta(&state.kids));
    let saved = state.store.set_meta(LIMITS, &limits).and_then(|_| state.store.set_meta(TIME, &time));
    match saved {
        Ok(()) => {
            let k = &state.kids;
            state.kids.kept = Some(Kept {
                count: k.count_meta(),
                believed_ms: k.believed_clock(clock).map_or(0, |b| b.now_ms),
                waited_ms: k.doubt.map_or(0, |d| d.waited_ms),
            });
        }
        Err(e) => tracing::warn!("could not keep Kids mode's time ({e})"),
    }
}

fn limits_meta(k: &Kids) -> String {
    let or_empty = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
    format!("{},{},{}", or_empty(k.daily_minutes), or_empty(k.bedtime.map(|b| b.from_minute)), or_empty(k.bedtime.map(|b| b.to_minute)))
}

/// The time used, the believed clock, a wait on a reading and the rest under way, as kept in the
/// store, with the start of the TV they belong to.
fn time_meta(k: &Kids, boot: Option<String>) -> String {
    let n = |v: Option<i64>| v.map(|v| v.to_string()).unwrap_or_default();
    let flag = |v: bool| if v { "1" } else { "0" };
    let d = k.doubt;
    let r = k.resting;
    let fields = [
        "1".to_string(),
        k.used_ms.to_string(),
        k.extra_ms.to_string(),
        n(k.day_ends_ms),
        n(k.day_offset.map(i64::from)),
        n(k.moved.map(|m| m.0)),
        n(k.moved.map(|m| m.1)),
        n(k.believed.map(|b| b.0)),
        n(k.believed.map(|b| b.1)),
        flag(k.unanchored).to_string(),
        n(d.map(|d| d.reading_ms)),
        n(d.map(|d| d.at)),
        n(d.map(|d| d.waited_ms)),
        flag(d.is_some_and(|d| d.before_start)).to_string(),
        r.map(|r| flag(r.bedtime).to_string()).unwrap_or_default(),
        n(r.map(|r| r.night)),
        n(r.map(|r| r.until_ms)),
        n(r.map(|r| r.deadline)),
        boot.unwrap_or_default(),
    ];
    fields.join(",")
}

/// Weighs the clock and counts the time watched up to now, and writes it down when that is due.
pub(crate) fn account(state: &mut State, clock: &Clock) {
    state.kids.count(clock);
    if state.kids.keep_due(clock) {
        keep_time(state, clock);
    }
}

/// A person did something that shows they are at the TV.
pub(crate) fn watched(state: &mut State, clock: &Clock) {
    if !state.kids.watched {
        state.kids.watched = true;
        account(state, clock);
    }
}

/// Whether Kids mode rests now, its time up for today or bedtime under way.
pub(crate) fn rest(state: &State) -> Option<KidsRest> {
    state.kids.rest()
}

/// The first word after a start only says how the TV stands, which is no sign anyone watches;
/// any word after it comes from the TV waking or its screensaver ending or starting.
pub(crate) fn device(state: &mut State, awake: bool, screensaver: bool, clock: &Clock) -> bool {
    account(state, clock);
    let changed = state.kids.told_device(awake, screensaver);
    account(state, clock);
    changed && state.kids.on
}

/// A grown-up changing a limit takes the clock as it reads, so limits waiting on a clock the TV
/// cannot confirm by itself go on again. What was used stays used.
fn grown_up_sets(state: &mut State, clock: &Clock, change: impl FnOnce(&mut Kids)) {
    account(state, clock);
    state.kids.grown_up_takes(clock);
    change(&mut state.kids);
    state.kids.resting = None;
    account(state, clock);
    keep_time(state, clock);
}

/// Sets how long may be watched each day, or with None takes the limit away.
pub(crate) fn set_daily(state: &mut State, minutes: Option<u32>, clock: &Clock) -> Result<(), String> {
    let minutes = minutes.filter(|&m| m > 0);
    if minutes.is_some_and(|m| !daily_fits(m)) {
        return Err(t!("Kids mode can't use that time."));
    }
    grown_up_sets(state, clock, |k| k.daily_minutes = minutes);
    Ok(())
}

/// Sets bedtime, or with None takes it away. A bedtime put off for tonight is forgotten either way.
pub(crate) fn set_bedtime(state: &mut State, bedtime: Option<KidsBedtime>, clock: &Clock) -> Result<(), String> {
    if bedtime.is_some_and(|b| !bedtime_fits(&b)) {
        return Err(t!("Kids mode can't use that time."));
    }
    grown_up_sets(state, clock, |k| {
        k.bedtime = bedtime;
        k.moved = None;
    });
    Ok(())
}

/// Gives more time: added to today's, or bedtime put off by as long when it is in the way.
pub(crate) fn more_time(state: &mut State, minutes: u32, clock: &Clock) -> Result<(), String> {
    if !(1..=MOST_MORE_MINUTES).contains(&minutes) {
        return Err(t!("Kids mode can't use that time."));
    }
    account(state, clock);
    state.kids.give_more(minutes, clock);
    account(state, clock);
    keep_time(state, clock);
    Ok(())
}

/// While Kids mode is on with a limit, when to look at its time next on the TV's own clock: within
/// a minute, and at the next moment it changes the home.
pub(crate) fn look_at(inner: &Inner) -> Option<i64> {
    let clock = Clock::of(inner);
    let state = inner.state.lock();
    if !state.kids.on || !state.kids.limited() {
        return None;
    }
    let soon = clock.now_ms + LOOK_EVERY_MS;
    Some(state.kids.next_change(&clock).map_or(soon, |at| at.min(soon)))
}

/// Counts the time and says whether the home shown is behind what Kids mode's time says now.
pub(crate) fn look(inner: &Inner) -> bool {
    let clock = Clock::of(inner);
    let (rest, soon) = {
        let mut state = inner.state.lock();
        account(&mut state, &clock);
        (state.kids.rest(), state.kids.ending_soon(&clock))
    };
    let shown = inner.snapshot.read();
    shown.kids_rest.is_some() != rest.is_some() || shown.kids_ending.is_some() != soon.is_some()
}

/// Until when no code is taken, if a wait is running. One that reaches further ahead than the
/// longest wait lasts was set by a clock that has since been put back, and counts as over.
fn waiting_until(k: &Kids, now_ms: i64) -> Option<i64> {
    Some(k.wait_until_ms).filter(|&until| until > now_ms && until - now_ms <= WAITS_MS[WAITS_MS.len() - 1])
}

pub(crate) fn status(state: &State, clock: &Clock) -> KidsStatus {
    let k = &state.kids;
    let night = k.believed_clock(clock).filter(|_| !k.waiting()).and_then(|b| k.night(&b)).filter(|&(_, starts, ends)| starts < ends);
    KidsStatus {
        on: k.on,
        has_code: k.code.is_some(),
        apps: state.graph.layout.kids_apps.clone(),
        reset_at_ms: k.reset_at_ms.filter(|_| k.on),
        wait_until_ms: waiting_until(k, clock.now_ms),
        daily_minutes: k.daily_minutes,
        bedtime: k.bedtime,
        left_ms: k.left_ms().map(|left| left.max(0)),
        bedtime_starts_ms: night.map(|(_, starts, _)| starts),
        bedtime_ends_ms: night.map(|(_, _, ends)| ends),
        rest: k.rest(),
        clock_waiting: k.limited() && k.believed.is_some() && k.waiting_shown(clock),
        clock_unset: k.limited() && k.believed.is_none(),
        clock_after_start: k.limited() && k.unanchored && k.waiting_shown(clock),
    }
}

/// Sets the code. An error is a sentence for the screen.
pub(crate) fn set_code(state: &mut State, code: &str) -> Result<(), String> {
    if !well_formed(code) {
        return Err(t!("A code is four arrow presses."));
    }
    state.kids.code = Some(sum(code));
    state.kids.reset_at_ms = None;
    state.kids.wrong = 0;
    state.kids.rounds = 0;
    state.kids.wait_until_ms = 0;
    keep(state);
    Ok(())
}

/// Turns Kids mode on. It needs a code to leave it by and an app to show. The grown-up starting
/// it takes the clock as it reads, as when they change a limit.
pub(crate) fn start(state: &mut State, clock: &Clock) -> Result<(), String> {
    if state.kids.code.is_none() {
        return Err(t!("Set a code first, so Kids mode can be left again."));
    }
    let allowed = allowed(state);
    if !state.graph.every_app().iter().any(|app| app.package().is_some_and(|p| allowed.contains(p))) {
        return Err(t!("Choose at least one app for Kids mode first."));
    }
    state.kids.on = true;
    state.kids.reset_at_ms = None;
    keep(state);
    if state.kids.limited() {
        grown_up_sets(state, clock, |_| {});
    }
    Ok(())
}

/// Turns Kids mode off without the code, for a paired phone or a reset that has run its time.
pub(crate) fn end(state: &mut State) {
    state.kids.on = false;
    state.kids.reset_at_ms = None;
    state.kids.wrong = 0;
    state.kids.rounds = 0;
    state.kids.wait_until_ms = 0;
    keep(state);
}

/// Tries a code entered on the TV to leave Kids mode.
pub(crate) fn leave(state: &mut State, code: &str, now_ms: i64) -> KidsLeave {
    let checked = check(state, code, now_ms);
    if checked == KidsLeave::Left && state.kids.on {
        end(state);
    }
    checked
}

/// Tries a code entered on the TV, counting a wrong one as `leave` does, and leaves the mode as
/// it is. `Left` says the code was right.
pub(crate) fn check(state: &mut State, code: &str, now_ms: i64) -> KidsLeave {
    if !state.kids.on {
        return KidsLeave::Left;
    }
    if let Some(until_ms) = waiting_until(&state.kids, now_ms) {
        return KidsLeave::Wait { until_ms };
    }
    if state.kids.code.as_deref() == Some(sum(code).as_str()) {
        state.kids.wrong = 0;
        state.kids.rounds = 0;
        state.kids.wait_until_ms = 0;
        keep(state);
        return KidsLeave::Left;
    }
    // A child's presses from earlier in the day should not cost a parent an hour now. Each
    // quiet hour takes one round off, so sitting one out does not start the waits from the top.
    let quiet_hours = (now_ms - state.kids.last_wrong_ms.max(state.kids.wait_until_ms)) / FORGIVEN_AFTER_MS;
    if quiet_hours >= 1 {
        state.kids.wrong = 0;
        state.kids.rounds = state.kids.rounds.saturating_sub(quiet_hours as usize);
    }
    state.kids.wrong += 1;
    state.kids.last_wrong_ms = now_ms;
    if state.kids.wrong < TRIES {
        keep(state);
        return KidsLeave::Wrong { tries_left: TRIES - state.kids.wrong };
    }
    // The tries have run out. Each time they do, the wait is longer.
    let wait = WAITS_MS[state.kids.rounds.min(WAITS_MS.len() - 1)];
    state.kids.rounds += 1;
    state.kids.wrong = 0;
    state.kids.wait_until_ms = now_ms + wait;
    keep(state);
    KidsLeave::Wait { until_ms: state.kids.wait_until_ms }
}

/// Starts the day's wait after which a forgotten code clears itself and the mode ends.
pub(crate) fn forgot(state: &mut State, now_ms: i64) {
    if state.kids.on && state.kids.reset_at_ms.is_none() {
        state.kids.reset_at_ms = Some(now_ms + RESET_MS);
        keep(state);
    }
}

pub(crate) fn cancel_reset(state: &mut State) {
    if state.kids.reset_at_ms.take().is_some() {
        keep(state);
    }
}

/// Ends the mode and forgets the code once a reset has run its time. True when it just did.
pub(crate) fn expire(state: &mut State, now_ms: i64) -> bool {
    // A reset further off than a reset lasts was set by a clock since put back. It runs from now.
    if state.kids.reset_at_ms.is_some_and(|at| at - now_ms > RESET_MS) {
        state.kids.reset_at_ms = Some(now_ms + RESET_MS);
        keep(state);
    }
    if !state.kids.on || !state.kids.reset_at_ms.is_some_and(|at| at <= now_ms) {
        return false;
    }
    state.kids.code = None;
    end(state);
    true
}

/// The packages children may open.
pub(crate) fn allowed(state: &State) -> HashSet<&str> {
    state.graph.layout.kids_apps.iter().map(String::as_str).collect()
}

/// Whether the thing a tile stands for opens in an allowed app. An app is allowed by its
/// package, and anything else by the app it opens in. What opens in no app is left out.
pub(crate) fn allows(state: &State, allowed: &HashSet<&str>, tile_id: &str) -> bool {
    match tile_id.strip_prefix("app:") {
        Some(package) => allowed.contains(package),
        None => state.graph.get(tile_id).and_then(|it| it.package()).is_some_and(|p| allowed.contains(p)),
    }
}

/// The home as children see it: the allowed apps in one row, and of everything else only what
/// opens in one of them. Nothing asks for an access, an update or a plugin to be set up. While
/// the mode rests there is nothing at all, and the screen says why.
pub(crate) fn home(mut home: HomeSnapshot, state: &State, clock: &Clock) -> HomeSnapshot {
    home.kids = true;
    home.kids_rest = state.kids.rest();
    home.kids_ending = state.kids.ending_soon(clock);
    if home.kids_rest.is_some() {
        home.stage.spotlights.clear();
        home.stage.strip.clear();
        home.rows.clear();
        home.hidden_rows.clear();
        home.all_apps.clear();
        home.now_playing = None;
        return home;
    }
    let allowed = allowed(state);
    let keeps = |id: &str| allows(state, &allowed, id);
    home.stage.spotlights.retain(|s| keeps(&s.id));
    // The second button leads to the app's page in the TV's settings, where it can be removed.
    for spotlight in &mut home.stage.spotlights {
        spotlight.secondary = None;
    }
    home.stage.strip.retain(|tile| keeps(&tile.id));
    home.all_apps.retain(|tile| keeps(&tile.id));
    // An app hidden from the grown-ups' home and allowed here is shown here as any other.
    for app in &mut home.all_apps {
        app.hidden = false;
    }
    home.hidden_rows.clear();
    home.now_playing = home.now_playing.filter(|playing| allowed.contains(playing.package.as_str()));
    let apps = home.all_apps.clone();
    home.rows.retain_mut(|row| {
        // Live TV has no list of what is allowed, so it is no part of Kids mode.
        if row.id.starts_with("notice:") || row.id == "live" {
            return false;
        }
        if row.id == "apps" {
            // Every allowed app is in reach here, so nothing needs the screen of all apps.
            row.tiles = apps.clone();
        } else {
            row.tiles.retain(|tile| keeps(&tile.id));
        }
        row.note = None;
        !row.tiles.is_empty()
    });
    if !home.rows.iter().any(|row| row.id == "apps") && !apps.is_empty() {
        let at = home.rows.iter().position(|row| row.id != "continue").unwrap_or(home.rows.len());
        home.rows.insert(at, crate::Row { id: "apps".into(), title: t!("Your apps"), kind: crate::TileKind::AppBanner, size: crate::RowSize::M, badge: None, tiles: apps, note: None });
    }
    home
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * MINUTE_MS;

    /// Milliseconds since the epoch of a date and time in UTC.
    fn utc(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
        // Days from the civil calendar, as in Howard Hinnant's algorithm.
        let y = if month <= 2 { year - 1 } else { year };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (month + 9) % 12;
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        days * DAY_MS + hour * HOUR + minute * MINUTE_MS
    }

    /// A right clock in a place with no daylight saving and no offset, its elapsed time in step with it.
    fn right(now_ms: i64) -> Clock {
        Clock { now_ms, offset_minutes: 0, next: None, elapsed_ms: now_ms - utc(2027, 2, 1, 0, 0) }
    }

    fn at(hour: i64, minute: i64) -> Clock {
        right(utc(2027, 3, 1, hour, minute))
    }

    /// The clock `minutes` on, as time passes.
    fn later(clock: &Clock, minutes: i64) -> Clock {
        Clock { now_ms: clock.now_ms + minutes * MINUTE_MS, elapsed_ms: clock.elapsed_ms + minutes * MINUTE_MS, ..*clock }
    }

    /// The clock set `minutes` on or back, while no time passes.
    fn set(clock: &Clock, minutes: i64) -> Clock {
        Clock { now_ms: clock.now_ms + minutes * MINUTE_MS, ..*clock }
    }

    fn kids(daily: Option<u32>, bedtime: Option<(u32, u32)>) -> Kids {
        Kids { on: true, watched: true, daily_minutes: daily, bedtime: bedtime.map(|(from_minute, to_minute)| KidsBedtime { from_minute, to_minute }), ..Kids::default() }
    }

    /// Looked at minute by minute for `minutes`, as the worker looks once a minute.
    fn run(k: &mut Kids, clock: Clock, minutes: i64) -> Clock {
        let mut clock = clock;
        k.count(&clock);
        for _ in 0..minutes {
            clock = later(&clock, 1);
            k.count(&clock);
        }
        clock
    }

    /// Written down and read back, as after Lounge starts again in the same start of the TV, or
    /// with `rebooted` after the TV itself started again `elapsed_ms` ago.
    fn restart(k: &Kids, clock: &Clock, rebooted: Option<i64>) -> (Kids, Clock) {
        let dir = tempfile::tempdir().unwrap();
        let store = lounge_store::Store::open(&dir.path().join("kids.db")).unwrap();
        store.set_meta(ON, if k.on { "1" } else { "" }).unwrap();
        store.set_meta(LIMITS, &limits_meta(k)).unwrap();
        store.set_meta(TIME, &time_meta(k, Some("first".into()))).unwrap();
        let (boot, elapsed) = match rebooted {
            Some(elapsed) => ("second", elapsed),
            None => ("first", clock.elapsed_ms),
        };
        let mut back = Kids::load_with(&store, Some(boot.into()), elapsed);
        back.watched = true;
        (back, Clock { elapsed_ms: elapsed, ..*clock })
    }

    fn left_minutes(k: &Kids) -> i64 {
        k.left_ms().unwrap() / MINUTE_MS
    }

    #[test]
    fn time_counts_only_while_the_tv_is_watched_and_by_elapsed_time() {
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(10, 0), 20);
        assert_eq!(left_minutes(&k), 40);
        k.asleep = true;
        let c = run(&mut k, c, 120);
        assert_eq!(left_minutes(&k), 40);
        k.asleep = false;
        let c = run(&mut k, c, 10);
        assert_eq!(left_minutes(&k), 30);
        k.screensaver = true;
        let c = run(&mut k, c, 10);
        k.screensaver = false;
        k.on = false;
        let c = run(&mut k, c, 10);
        k.on = true;
        assert_eq!(left_minutes(&k), 30);
        // The wall clock set forward or back counts nothing; only time going by does.
        k.count(&c);
        k.count(&set(&c, 90));
        k.count(&c);
        assert_eq!(left_minutes(&k), 30);
        // The warning comes five minutes before the end.
        let c = run(&mut k, c, 24);
        assert!(k.ending_soon(&c).is_none());
        assert_eq!(k.ending(&c), Some(KidsEnding { at_ms: c.now_ms + 6 * MINUTE_MS, bedtime: false }));
        let c = run(&mut k, c, 1);
        assert_eq!(k.ending_soon(&c).map(|e| e.at_ms), Some(c.now_ms + 5 * MINUTE_MS));
        let c = run(&mut k, c, 5);
        assert_eq!(k.rest().map(|r| r.bedtime), Some(false));
        assert!(k.counting_since.is_none(), "a rest counts nothing");
        // Paused, the limit does not end watching, so nothing is said of it.
        let mut paused = kids(Some(60), None);
        paused.screensaver = true;
        paused.count(&at(10, 0));
        assert!(paused.ending(&at(10, 0)).is_none());
    }

    #[test]
    fn nothing_counts_after_a_start_until_someone_is_seen_watching() {
        let mut k = Kids { on: true, daily_minutes: Some(60), ..Kids::default() };
        // The shell's first word after a start is how the TV stands, which may be hours on the screensaver.
        k.told_device(true, false);
        let c = run(&mut k, at(10, 0), 30);
        assert_eq!(left_minutes(&k), 60);
        // The screensaver starting is no sign; it ending is.
        k.told_device(true, true);
        let c = run(&mut k, c, 10);
        assert_eq!(left_minutes(&k), 60);
        k.told_device(true, false);
        run(&mut k, c, 10);
        assert_eq!(left_minutes(&k), 50);
    }

    #[test]
    fn the_day_turns_in_the_early_morning() {
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(19, 0), 60);
        assert_eq!(k.rest(), Some(KidsRest { bedtime: false, until_ms: utc(2027, 3, 2, 4, 0) }));
        assert_eq!(k.next_change(&c), Some(utc(2027, 3, 2, 4, 0)));
        // Past midnight it is still the evening's day, and at four the time comes back.
        let c = run(&mut k, right(utc(2027, 3, 2, 3, 59)), 1);
        assert!(k.rest().is_none());
        assert_eq!(left_minutes(&k), 60);
        // Watching across the turn counts what came after it to the new day.
        let mut k = kids(Some(60), None);
        run(&mut k, right(utc(2027, 3, 2, 3, 50)), 12);
        assert!((57..=58).contains(&left_minutes(&k)), "{}", left_minutes(&k));
        let _ = c;
    }

    #[test]
    fn bedtime_runs_from_the_evening_into_the_morning() {
        let mut k = kids(None, Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut k, at(18, 0), 60);
        assert!(k.rest().is_none());
        assert_eq!(k.ending(&c), Some(KidsEnding { at_ms: utc(2027, 3, 1, 19, 30), bedtime: true }));
        assert!(k.ending_soon(&c).is_none());
        let c = run(&mut k, c, 25);
        assert!(k.ending_soon(&c).is_some());
        let c = run(&mut k, c, 5);
        assert_eq!(k.rest(), Some(KidsRest { bedtime: true, until_ms: utc(2027, 3, 2, 7, 0) }));
        let c = run(&mut k, right(utc(2027, 3, 2, 6, 59)), 0);
        assert!(k.rest().is_some());
        run(&mut k, c, 1);
        assert!(k.rest().is_none());
        // Bedtime comes first when the day's time is used up as well, since it says when the TV is back.
        let mut both = kids(Some(30), Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut both, at(19, 0), 30);
        assert_eq!(both.rest().map(|r| r.bedtime), Some(true));
        let _ = c;
    }

    #[test]
    fn bedtime_keeps_to_the_wall_clock_across_daylight_saving() {
        // Clocks go forward at 01:00 UTC, from an hour ahead of UTC to two, and 02:00 becomes 03:00.
        let change = utc(2027, 3, 28, 1, 0);
        let spring = Clock { next: Some((change, 120)), offset_minutes: 60, ..right(utc(2027, 3, 27, 18, 30)) };
        let mut k = kids(Some(60), Some((20 * 60, 7 * 60)));
        let c = run(&mut k, spring, 30);
        assert_eq!(k.rest(), Some(KidsRest { bedtime: true, until_ms: utc(2027, 3, 28, 5, 0) }));
        // A time the clock skips falls on the moment it skips.
        assert_eq!(spring.instant(utc(2027, 3, 28, 2, 30)), change);
        // The shell tells of the new offset after the change, and the day still turns at four on the new clock.
        let after = Clock { offset_minutes: 120, next: None, ..later(&c, 6 * 60 + 30) };
        k.count(&after);
        assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 28, 2, 0)));
        let morning = later(&after, 4 * 60);
        run(&mut k, morning, 1);
        assert!(k.rest().is_none());
        assert!(left_minutes(&k) >= 58, "{}", left_minutes(&k));
        // Clocks go back at 01:00 UTC, from two hours ahead of UTC to one, and 03:00 becomes 02:00.
        let autumn = Clock { next: Some((utc(2027, 10, 31, 1, 0), 60)), offset_minutes: 120, ..right(utc(2027, 10, 30, 17, 30)) };
        let mut k = kids(None, Some((20 * 60, 7 * 60)));
        let c = run(&mut k, autumn, 30);
        assert_eq!(k.rest(), Some(KidsRest { bedtime: true, until_ms: utc(2027, 10, 31, 6, 0) }));
        // The hour shown twice is the first of the two.
        assert_eq!(autumn.instant(utc(2027, 10, 31, 2, 30)), utc(2027, 10, 31, 0, 30));
        let c = run(&mut k, Clock { offset_minutes: 60, next: None, ..later(&c, 12 * 60 - 1) }, 0);
        assert!(k.rest().is_some(), "still 06:59 on the new clock");
        run(&mut k, c, 1);
        assert!(k.rest().is_none());
    }

    #[test]
    fn more_time_goes_where_the_time_ends() {
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(10, 0), 50);
        k.give_more(15, &c);
        assert_eq!(left_minutes(&k), 25);
        let c = run(&mut k, c, 30);
        assert!(k.rest().is_some());
        k.give_more(15, &c);
        k.count(&c);
        assert!(k.rest().is_none());
        assert_eq!(left_minutes(&k), 15);
        // At bedtime it puts bedtime off from now, for that night alone.
        let mut k = kids(None, Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut k, at(19, 0), 60);
        assert!(k.rest().is_some());
        k.give_more(30, &c);
        let c = run(&mut k, c, 29);
        assert!(k.rest().is_none());
        let c = run(&mut k, c, 1);
        assert_eq!(k.rest().map(|r| r.until_ms), Some(utc(2027, 3, 2, 7, 0)));
        run(&mut k, right(utc(2027, 3, 2, 19, 30)), 0);
        assert!(k.rest().is_some(), "the next night keeps its time");
        let _ = c;
        // With no limit and no bedtime there is nothing to give, and nothing while the mode is off.
        let mut free = kids(None, None);
        free.give_more(15, &at(10, 0));
        assert_eq!((free.extra_ms, free.moved), (0, None));
    }

    #[test]
    fn a_change_of_limits_while_resting_ends_the_rest_at_once() {
        let mut k = kids(Some(30), None);
        let c = run(&mut k, at(10, 0), 30);
        assert!(k.rest().is_some());
        k.daily_minutes = Some(45);
        k.count(&c);
        assert_eq!(left_minutes(&k), 15);
        assert!(k.rest().is_none());
        let mut k = kids(None, Some((19 * 60, 7 * 60)));
        let c = run(&mut k, at(21, 0), 0);
        assert!(k.rest().is_some());
        k.bedtime = Some(KidsBedtime { from_minute: 22 * 60, to_minute: 7 * 60 });
        k.count(&c);
        assert!(k.rest().is_none());
        assert!(!bedtime_fits(&KidsBedtime { from_minute: 9 * 60, to_minute: 6 * 60 }));
        assert!(!bedtime_fits(&KidsBedtime { from_minute: 20 * 60, to_minute: 13 * 60 }));
    }

    #[test]
    fn a_restart_of_lounge_keeps_the_count_the_clock_and_the_rest() {
        let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut k, at(17, 0), 60);
        let rest = k.rest();
        assert!(rest.is_some());
        let (mut back, c) = restart(&k, &c, None);
        assert_eq!((back.daily_minutes, back.bedtime, back.used_ms, back.rest()), (k.daily_minutes, k.bedtime, k.used_ms, rest));
        assert!(!back.waiting());
        run(&mut back, c, 1);
        assert!(back.rest().is_some());
        // A limit that could not have been written is not taken.
        let dir = tempfile::tempdir().unwrap();
        let store = lounge_store::Store::open(&dir.path().join("kids.db")).unwrap();
        store.set_meta(LIMITS, "0,600,420").unwrap();
        let odd = Kids::load_with(&store, None, 0);
        assert_eq!((odd.daily_minutes, odd.bedtime), (None, None));
    }

    #[test]
    fn a_stale_clock_after_the_tv_starts_again_then_set_right() {
        let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
        let evening = run(&mut k, at(19, 0), 60);
        assert_eq!(k.rest().map(|r| r.bedtime), Some(false));
        // The TV is unplugged and started again the next morning, reading its firmware's date.
        let (mut k, boot) = restart(&k, &evening, Some(MINUTE_MS));
        let firmware = Clock { now_ms: utc(2026, 6, 1, 22, 0), ..boot };
        let firmware = run(&mut k, firmware, 70);
        assert!(k.waiting());
        assert!(k.rest().is_none(), "no rest at an hour the TV cannot know");
        assert!(left_minutes(&k) <= 0, "nothing given back while waiting");
        // Network time arrives: a clock ahead after a start is time that went by while the TV was off.
        let morning = Clock { now_ms: utc(2027, 3, 2, 8, 0), ..firmware };
        let morning = run(&mut k, morning, 1);
        assert!(k.waiting() && left_minutes(&k) < 0, "not believed at a single reading");
        run(&mut k, morning, 2);
        assert!(!k.waiting());
        assert!(k.rest().is_none());
        assert!(left_minutes(&k) >= 57, "the night passed four, so the day turned");
        // Started again the same evening instead, the day has not turned and the rest comes back.
        let (mut k, boot) = restart(&kids_used_up(), &evening, Some(MINUTE_MS));
        run(&mut k, Clock { now_ms: utc(2027, 3, 1, 20, 30), ..boot }, 3);
        assert!(!k.waiting());
        assert!(left_minutes(&k) <= 0);
        assert_eq!(k.rest(), Some(KidsRest { bedtime: false, until_ms: utc(2027, 3, 2, 4, 0) }));
    }

    fn kids_used_up() -> Kids {
        let mut k = kids(Some(60), None);
        run(&mut k, at(19, 0), 60);
        k
    }

    #[test]
    fn a_stale_clock_after_the_build_that_reads_as_night_starts_no_bedtime() {
        let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut k, at(14, 0), 10);
        // Real time 15:00; the TV has no network and its clock reads a night in January.
        let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
        let stale = Clock { now_ms: utc(2027, 1, 15, 22, 0), ..boot };
        let stale = run(&mut k, stale, 120);
        assert!(k.waiting());
        assert!(k.rest().is_none());
        // Time watched still counts.
        assert!(left_minutes(&k) < 50);
        // A grown-up changing a limit takes the clock as it reads.
        k.believe(&stale, false);
        assert!(!k.waiting());
    }

    #[test]
    fn a_tv_whose_clock_is_never_right_has_no_limits() {
        let mut k = kids(Some(30), Some((19 * 60, 7 * 60)));
        let firmware = right(utc(2025, 1, 1, 21, 0));
        run(&mut k, firmware, 120);
        assert!(k.believed.is_none());
        assert!(k.rest().is_none() && k.ending(&firmware).is_none());
        assert_eq!(left_minutes(&k), 30);
    }

    #[test]
    fn one_stray_reading_changes_nothing() {
        let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut k, at(17, 0), 55);
        let believed = k.believed;
        k.count(&set(&later(&c, 1), 365 * 24 * 60));
        assert!(k.waiting());
        let c = run(&mut k, later(&c, 2), 0);
        assert!(!k.waiting());
        assert_eq!(left_minutes(&k), 3);
        assert_eq!(k.believed.map(|b| b.0 - (b.1 - believed.unwrap().1)), believed.map(|b| b.0));
        let c = run(&mut k, c, 3);
        assert_eq!(k.rest().map(|r| r.bedtime), Some(false));
        // Bedtime still keeps to the hour.
        run(&mut k, at(19, 30), 0);
        assert_eq!(k.rest().map(|r| r.bedtime), Some(true));
    }

    #[test]
    fn a_bad_reading_during_either_rest_changes_nothing() {
        for (daily, hour) in [(Some(60), 17), (None, 20)] {
            let mut k = kids(daily, Some((19 * 60 + 30, 7 * 60)));
            let c = run(&mut k, at(hour, 0), 60);
            let rest = k.rest();
            assert!(rest.is_some());
            for jump in [DAY_MS, -DAY_MS] {
                k.count(&Clock { now_ms: c.now_ms + jump, ..later(&c, 1) });
                assert_eq!(k.rest(), rest, "the rest carries on");
                let back = run(&mut k, later(&c, 2), 0);
                assert!(!k.waiting());
                assert_eq!(k.rest(), rest);
                let _ = back;
            }
        }
    }

    #[test]
    fn a_clock_set_a_day_ahead_cannot_hold_the_tv_past_the_real_turn_of_the_day() {
        for corrected in [false, true] {
            let mut k = kids(Some(60), None);
            let c = run(&mut k, at(17, 0), 55);
            // Set a day ahead: believed once it has kept step a little, and the time used stays used.
            let ahead = run(&mut k, set(&c, 24 * 60), 3);
            assert!(!k.waiting());
            assert!(left_minutes(&k) <= 5);
            let ahead = run(&mut k, ahead, 5);
            let rest = k.rest().expect("the day is used up");
            assert_eq!(rest.until_ms, utc(2027, 3, 3, 4, 0));
            // The TV sleeps, and the rest ends at the real turn of the day by elapsed time.
            k.asleep = true;
            let night = later(&ahead, 10 * 60 - 63);
            k.count(&night);
            assert!(k.rest().is_some(), "still the night");
            let morning = later(&night, 4 * 60);
            k.asleep = false;
            let reading = if corrected { set(&morning, -24 * 60) } else { morning };
            run(&mut k, reading, 1);
            assert!(k.rest().is_none(), "the morning is free");
            assert_eq!(k.waiting(), corrected);
            assert!(left_minutes(&k) >= 59);
            if corrected {
                // Believed after an hour, and the day ends at the real clock's next turn.
                run(&mut k, later(&reading, 1), 61);
                assert!(!k.waiting());
                assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 3, 4, 0)));
            }
        }
    }

    #[test]
    fn a_clock_put_back_a_day_for_an_hour_then_right_gives_nothing_back() {
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(15, 0), 60);
        assert!(k.rest().is_some());
        let back = run(&mut k, set(&c, -24 * 60), 30);
        assert!(k.waiting() && k.rest().is_some());
        let back = run(&mut k, back, 31);
        assert!(!k.waiting(), "believed after an hour");
        assert!(k.rest().is_some() && left_minutes(&k) <= 0);
        // The back clock's next turn, which falls at the same moment as the real one.
        assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 1, 4, 0)));
        let fixed = run(&mut k, set(&back, 24 * 60), 3);
        assert!(!k.waiting());
        assert!(k.rest().is_some() && left_minutes(&k) <= 0, "nothing given back");
        // The rest still ends at the real turn of the day.
        run(&mut k, right(utc(2027, 3, 2, 4, 0)), 1);
        let _ = fixed;
        assert!(k.rest().is_none());
        assert!(left_minutes(&k) >= 58, "{}", left_minutes(&k));
    }

    #[test]
    fn a_wait_on_the_clock_outlives_restarts_of_lounge() {
        let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
        let mut c = run(&mut k, at(10, 0), 10);
        c = set(&c, -24 * 60);
        for _ in 0..2 {
            c = run(&mut k, c, 50);
            let (back, clock) = restart(&k, &c, None);
            k = back;
            c = clock;
        }
        run(&mut k, c, 1);
        assert!(!k.waiting(), "a hundred minutes of waiting across two restarts");
        // Started again from cold, the wait is not lost either.
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(10, 0), 10);
        let c = run(&mut k, set(&c, 30), 1);
        let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
        assert!(k.doubt.is_some_and(|d| d.before_start && d.waited_ms == MINUTE_MS));
        run(&mut k, Clock { now_ms: c.now_ms + 5 * MINUTE_MS, ..boot }, 1);
        assert!(!k.waiting());
    }

    #[test]
    fn a_time_zone_moved_across_the_turn_of_the_day() {
        // Set up eight hours east by mistake, then put right: eight hours west of UTC.
        let mut k = kids(Some(60), None);
        let c = Clock { offset_minutes: 480, ..at(21, 30) };
        let c = run(&mut k, c, 60);
        assert!(k.rest().is_some());
        let west = run(&mut k, Clock { offset_minutes: -480, ..c }, 1);
        assert!(k.rest().is_some(), "nothing given back by the move");
        assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 2, 12, 0)), "the next four o'clock where the TV is");
        let rest = k.rest().unwrap();
        assert!(rest.until_ms - west.now_ms <= 14 * HOUR);
        run(&mut k, later(&west, 13 * 60 + 30), 1);
        assert!(k.rest().is_none());
        assert!(left_minutes(&k) >= 58, "{}", left_minutes(&k));
        // Moved east across four o'clock: nothing given at the move, and the rest still ends when it would have.
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(2, 0), 60);
        assert_eq!(k.rest().map(|r| r.until_ms), Some(utc(2027, 3, 1, 4, 0)));
        let east = run(&mut k, Clock { offset_minutes: 120, ..c }, 1);
        assert!(k.rest().is_some());
        run(&mut k, east, 60);
        assert!(k.rest().is_none(), "ended by its elapsed time");
        assert!(left_minutes(&k) >= 59);
    }

    #[test]
    fn more_time_given_while_the_clock_is_waited_on() {
        let mut k = kids(None, Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut k, at(19, 0), 40);
        assert!(k.rest().is_some());
        let doubted = run(&mut k, set(&c, -6), 1);
        assert!(k.waiting());
        k.give_more(30, &doubted);
        let doubted = run(&mut k, doubted, 20);
        assert!(k.rest().is_none());
        // Believed at last, bedtime keeps to the hour again.
        run(&mut k, doubted, 45);
        assert!(!k.waiting());
        assert!(k.rest().is_some_and(|r| r.bedtime));
    }

    #[test]
    fn the_time_is_written_when_it_changes_and_not_for_its_own_sake() {
        let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
        k.asleep = true;
        let mut c = at(9, 0);
        let mut writes = 0;
        for _ in 0..600 {
            c = later(&c, 1);
            k.count(&c);
            if k.keep_due(&c) {
                k.kept = Some(Kept { count: k.count_meta(), believed_ms: c.now_ms, waited_ms: 0 });
                writes += 1;
            }
        }
        assert!(writes <= 41, "{writes} writes in ten hours asleep");
        // While the time counts, each minute's count is written.
        k.asleep = false;
        let mut counted = 0;
        for _ in 0..10 {
            c = later(&c, 1);
            k.count(&c);
            if k.keep_due(&c) {
                k.kept = Some(Kept { count: k.count_meta(), believed_ms: c.now_ms, waited_ms: 0 });
                counted += 1;
            }
        }
        assert!(counted >= 9);
    }

    /// What a grown-up changing a time setting does to the time, without the store.
    fn grown_up(k: &mut Kids, clock: &Clock) {
        k.count(clock);
        k.grown_up_takes(clock);
        k.resting = None;
        k.count(clock);
    }

    #[test]
    fn a_grown_up_after_the_tv_starts_again_charges_no_past_day_to_today() {
        for left_on in [true, false] {
            let mut k = kids(Some(60), None);
            let evening = run(&mut k, at(19, 0), 60);
            assert!(k.rest().is_some());
            k.on = left_on;
            // Unplugged overnight; the next morning the clock is right from the first reading.
            let (mut k, boot) = restart(&k, &evening, Some(MINUTE_MS));
            let morning = Clock { now_ms: utc(2027, 3, 2, 7, 30), ..boot };
            k.count(&morning);
            k.on = true;
            grown_up(&mut k, &later(&morning, 1));
            assert!(!k.waiting());
            assert!(k.rest().is_none(), "a new day, not the evening's rest");
            assert!(left_minutes(&k) >= 59);
        }
        // The same evening it still rests.
        let mut k = kids(Some(60), None);
        let evening = run(&mut k, at(19, 0), 60);
        let (mut k, boot) = restart(&k, &evening, Some(MINUTE_MS));
        grown_up(&mut k, &Clock { now_ms: utc(2027, 3, 1, 20, 30), ..boot });
        assert!(k.rest().is_some_and(|r| !r.bedtime));
        assert!(left_minutes(&k) <= 0);
        // Behind with nothing to place it by, days of watching are not charged to a new one.
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(10, 0), 5);
        let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
        let mut stale = Clock { now_ms: utc(2027, 1, 15, 12, 0), ..boot };
        for _ in 0..3 {
            stale = run(&mut k, stale, 40);
            stale = later(&stale, 23 * 60);
        }
        assert!(k.waiting() && left_minutes(&k) < 0);
        grown_up(&mut k, &stale);
        assert!(!k.waiting());
        assert!(k.rest().is_none());
        assert_eq!(left_minutes(&k), 60);
    }

    #[test]
    fn nothing_counts_once_the_mode_is_off() {
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(10, 0), 10);
        let c = later(&c, 2);
        k.on = false;
        k.count(&c);
        assert_eq!(left_minutes(&k), 50);
    }

    #[test]
    fn a_wait_on_the_clock_is_told_only_when_it_is_worth_telling() {
        // Network time arriving after a cold boot is believed before anything is said.
        let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
        let c = run(&mut k, at(10, 0), 5);
        let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
        let early = Clock { now_ms: utc(2027, 3, 1, 12, 0), ..boot };
        k.count(&early);
        assert!(k.waiting() && !k.waiting_shown(&early));
        run(&mut k, early, 3);
        assert!(!k.waiting());
        // A clock behind is told at once.
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(10, 0), 5);
        let back = run(&mut k, set(&c, -30), 1);
        assert!(k.waiting_shown(&back));
        // With no right reading after a start, it is told once the short wait is past.
        let (mut k, boot) = restart(&kids_used_up(), &c, Some(MINUTE_MS));
        let unset = Clock { now_ms: MINUTE_MS, ..boot };
        let unset = run(&mut k, unset, 3);
        assert!(!k.waiting_shown(&unset));
        let unset = run(&mut k, unset, 3);
        assert!(k.waiting_shown(&unset));
    }

    /// How many writes come due over `minutes`, looking once a minute and twice when `twice`.
    fn writes(k: &mut Kids, clock: Clock, minutes: i64, twice: bool) -> usize {
        let mut c = clock;
        let mut writes = 0;
        for _ in 0..minutes {
            for _ in 0..if twice { 2 } else { 1 } {
                c = Clock { now_ms: c.now_ms + 30_000, elapsed_ms: c.elapsed_ms + 30_000, ..c };
                k.count(&c);
                if k.keep_due(&c) {
                    k.kept = Some(Kept { count: k.count_meta(), believed_ms: k.believed_clock(&c).map_or(0, |b| b.now_ms), waited_ms: k.doubt.map_or(0, |d| d.waited_ms) });
                    writes += 1;
                }
            }
            if !twice {
                c = Clock { now_ms: c.now_ms + 30_000, elapsed_ms: c.elapsed_ms + 30_000, ..c };
            }
        }
        writes
    }

    #[test]
    fn a_doubted_clock_writes_no_more_than_a_believed_one() {
        // Asleep after a start, the clock behind the last believed one.
        let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
        let c = run(&mut k, at(9, 0), 5);
        let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
        k.asleep = true;
        let n = writes(&mut k, Clock { now_ms: utc(2027, 1, 15, 12, 0), ..boot }, 600, true);
        assert!(k.waiting());
        assert!(n <= 41, "{n} writes in ten hours");
        // An hour's wait on a clock put back.
        let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
        k.asleep = true;
        let c = run(&mut k, at(9, 0), 5);
        let n = writes(&mut k, set(&c, -6), 59, false);
        assert!(n <= 16, "{n} writes in the hour's wait");
    }
}
