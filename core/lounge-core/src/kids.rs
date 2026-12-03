//! Kids mode: a home of the apps a parent allowed, left with a code of four arrow presses.
//! Which apps are allowed is part of the layout, so a backup carries it. Whether the mode is on,
//! its code and a reset under way belong to this TV alone and are kept beside the layout.

use crate::{HomeSnapshot, State};
use lounge_words::t;
use std::collections::HashSet;

const ON: &str = "kids.on";
const CODE: &str = "kids.code";
const RESET_AT: &str = "kids.reset_at";
const TRIES_MADE: &str = "kids.tries";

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
        let read = |key: &str| store.meta(key).ok().flatten().filter(|v| !v.is_empty());
        // The tries are kept too, so restarting the app does not start the waits over.
        let tries: Vec<i64> = read(TRIES_MADE).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
        let made = |at: usize| tries.get(at).copied().unwrap_or(0);
        Kids {
            on: read(ON).is_some(),
            code: read(CODE),
            reset_at_ms: read(RESET_AT).and_then(|v| v.parse().ok()),
            wrong: made(0).clamp(0, TRIES as i64) as u32,
            rounds: made(1).clamp(0, WAITS_MS.len() as i64) as usize,
            wait_until_ms: made(2),
            last_wrong_ms: made(3),
        }
    }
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

/// Until when no code is taken, if a wait is running. One that reaches further ahead than the
/// longest wait lasts was set by a clock that has since been put back, and counts as over.
fn waiting_until(k: &Kids, now_ms: i64) -> Option<i64> {
    Some(k.wait_until_ms).filter(|&until| until > now_ms && until - now_ms <= WAITS_MS[WAITS_MS.len() - 1])
}

pub(crate) fn status(state: &State, now_ms: i64) -> KidsStatus {
    let k = &state.kids;
    KidsStatus {
        on: k.on,
        has_code: k.code.is_some(),
        apps: state.graph.layout.kids_apps.clone(),
        reset_at_ms: k.reset_at_ms.filter(|_| k.on),
        wait_until_ms: waiting_until(k, now_ms),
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

/// Turns Kids mode on. It needs a code to leave it by and an app to show.
pub(crate) fn start(state: &mut State) -> Result<(), String> {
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
    if !state.kids.on {
        return KidsLeave::Left;
    }
    if let Some(until_ms) = waiting_until(&state.kids, now_ms) {
        return KidsLeave::Wait { until_ms };
    }
    if state.kids.code.as_deref() == Some(sum(code).as_str()) {
        end(state);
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
/// opens in one of them. Nothing asks for an access, an update or a plugin to be set up.
pub(crate) fn home(mut home: HomeSnapshot, state: &State) -> HomeSnapshot {
    let allowed = allowed(state);
    let keeps = |id: &str| allows(state, &allowed, id);
    home.kids = true;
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
