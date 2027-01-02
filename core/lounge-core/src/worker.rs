//! The core's single worker thread: ingests records, mutates the graph and store,
//! rebuilds the snapshot and notifies listeners.

use crate::plugins::{channel_key, ReadyItem};
use crate::{
    engine, now_ms, AppRecord, AppUsage, HomeSnapshot, Inner, InputRecord, InputState, LayoutCommand, NowPlaying,
    Permissions, PlaybackStatus, ProgramKind, ProgramRecord, Row, SessionRecord, StageSpotlight, State, Tile,
    WatchNextType,
};
use lounge_plugin_api::{Deed, ItemKind as PluginItemKind, BESIDE_CLOCK_CHARS, FACT_GENRES, FACT_SUMMARY};
use lounge_artwork::{prepare_many, Prepared, Style};
use lounge_graph::{Artwork, DeepLink, Facts, Item, ItemKind};
use lounge_words::t;
use parking_lot::Mutex;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SESSION_HISTORY: usize = 20;
/// How many of each app's own sessions are kept whatever other apps have played since.
const SESSIONS_KEPT_PER_APP: usize = 3;
/// The longest something can be and still be taken for a song.
const SONG_MS: i64 = 15 * 60_000;
/// How long a session that only plays on goes between writes to the database.
const SESSION_WRITE_EVERY_MS: i64 = 60_000;
/// The longest the snapshot goes without a rebuild while the screen is on, so relative times
/// such as "23 minutes left" and what is airing stay true.
const TICK: Duration = Duration::from_secs(60);
const HOUSEKEEPING_EVERY: Duration = Duration::from_secs(6 * 3600);
const FIRST_HOUSEKEEPING: Duration = Duration::from_secs(180);
/// Prepared pictures nothing has used for this long may be deleted.
const ART_KEEP: Duration = Duration::from_secs(24 * 3600);
/// While pictures are still being prepared a few at a time, the home is rebuilt and published at
/// most this often, not after every pass.
const ART_PUBLISH_EVERY: Duration = Duration::from_secs(1);
/// Schedule entries this far ahead get their pictures now; later ones on a later ingest.
const SCHEDULE_ART_AHEAD_MS: i64 = 12 * 3_600_000;

pub(crate) enum Job {
    /// First job after open: read the stored items and usage into the graph.
    LoadGraph,
    IngestApps(Vec<AppRecord>),
    IngestPrograms(Vec<ProgramRecord>),
    IngestInputs(Vec<InputRecord>),
    IngestSessions(Vec<SessionRecord>),
    /// A plugin's refresh finished, with its artwork already on disk. `began` is when it began.
    PluginItems { plugin: String, items: Vec<ReadyItem>, rows: Vec<lounge_plugin_api::PublishedRow>, began: Instant },
    /// Prepare the next few pictures of ingests that had too many to do at once.
    MoreArt,
    Usage(Vec<AppUsage>),
    Command(LayoutCommand),
    Permissions(Permissions),
    UpdateNotice(Option<crate::UpdateNotice>),
    LostNotice(Option<(String, u32)>),
    LiteOffer(bool),
    UtcOffset(i32),
    Rebuild,
    /// Rebuild for the clock alone, as when the screen comes back on.
    Tick,
    /// Something shows a person is watching, which Kids mode's count waits for after a start.
    KidsWatched,
    /// Delete prepared pictures and downloads nothing uses any more.
    Housekeeping,
}

/// A mark of the rows each source's stored items were last replaced with. An ingest that brings
/// the same rows again, as most refreshes do, then leaves the database alone.
#[derive(Default)]
pub(crate) struct StoredRows {
    marks: HashMap<String, blake3::Hash>,
}

impl StoredRows {
    /// Replace the stored items of `source` with `rows`, unless the last replace wrote the same.
    fn replace(&mut self, store: &mut lounge_store::Store, source: &str, rows: &[lounge_store::EncodedItem], now: i64) {
        let mut hasher = blake3::Hasher::new();
        for row in rows {
            for part in [&row.id, &row.kind, &row.json] {
                hasher.update(&(part.len() as u64).to_le_bytes());
                hasher.update(part.as_bytes());
            }
        }
        let mark = hasher.finalize();
        if self.marks.get(source) == Some(&mark) {
            return;
        }
        match store.replace_items_encoded(source, rows, now) {
            Ok(()) => {
                self.marks.insert(source.to_string(), mark);
            }
            Err(e) => {
                self.marks.remove(source);
                tracing::error!("could not store {source}: {e}");
            }
        }
    }

    /// The stored items of `source` were changed some other way, so its next replace is written.
    pub(crate) fn forget(&mut self, source: &str) {
        self.marks.remove(source);
    }
}

/// What the database last held of the media sessions being reported. The shell reports a session
/// at every change while it plays, so playback that only moves on is written once a minute.
#[derive(Default)]
pub(crate) struct StoredSessions {
    rows: HashMap<String, SessionRow>,
    /// The last use written for each app that is playing.
    used: HashMap<String, i64>,
}

struct SessionRow {
    whole: blake3::Hash,
    /// The item without its place and times, which are what playing moves on.
    settled: blake3::Hash,
    progress: Option<f32>,
    written_ms: i64,
    /// The latest report, while the row is behind it.
    unwritten: Option<Item>,
}

impl StoredSessions {
    /// The items whose rows are to be written now, taken as written. `playing` says of each item
    /// whether it is playing. A session no longer reported is forgotten, and its last report is
    /// among them when its row was behind it.
    fn due(&mut self, items: &[Item], playing: &[bool], now: i64) -> Vec<Item> {
        let mut due = Vec::new();
        self.rows.retain(|id, row| {
            let reported = items.iter().any(|it| &it.id == id);
            if !reported {
                due.extend(row.unwritten.take());
            }
            reported
        });
        for (it, &playing) in items.iter().zip(playing) {
            let hash = |it: &Item| serde_json::to_vec(it).map(|json| blake3::hash(&json)).ok();
            let (Some(whole), Some(settled)) = (hash(it), hash(&Item { progress: None, last_used_ms: None, added_ms: None, ..it.clone() })) else {
                due.push(it.clone());
                continue;
            };
            if let Some(row) = self.rows.get_mut(&it.id) {
                if row.whole == whole {
                    row.unwritten = None;
                    continue;
                }
                // Where playing on from the written place would have got to by now.
                let expected = match (row.progress, it.duration_ms) {
                    (Some(at), Some(length)) if length > 0 => Some(at + (now - row.written_ms) as f32 / length as f32),
                    (at, _) => at,
                };
                if playing && row.settled == settled && near(expected, it.progress) && now - row.written_ms < SESSION_WRITE_EVERY_MS {
                    row.unwritten = Some(it.clone());
                    continue;
                }
            }
            self.rows.insert(it.id.clone(), SessionRow { whole, settled, progress: it.progress, written_ms: now, unwritten: None });
            due.push(it.clone());
        }
        due
    }

    /// The entries of `usage` that move an app's last use on by a minute or more from what was
    /// written, taken as written. Apps not in `usage` are forgotten.
    fn usage_due(&mut self, usage: &[(String, i64)]) -> Vec<(String, i64)> {
        self.used.retain(|pkg, _| usage.iter().any(|(p, _)| p == pkg));
        let due: Vec<_> = usage.iter().filter(|(pkg, ms)| self.used.get(pkg).is_none_or(|at| ms - at >= SESSION_WRITE_EVERY_MS)).cloned().collect();
        self.used.extend(due.iter().cloned());
        due
    }

    /// A write failed, or what is stored was changed some other way, so the next report is
    /// written whole.
    fn forget(&mut self) {
        self.rows.clear();
        self.used.clear();
    }
}

/// Ingests whose pictures did not all fit in one pass. Each pass prepares the next few of one
/// of them, writes just the items they dress, and queues the next, so layout commands and other
/// ingests wait for one pass at most.
#[derive(Default)]
pub(crate) struct PendingArt {
    /// By source, what its latest ingest still has to prepare.
    backlogs: HashMap<String, ArtBacklog>,
    /// The backlogs still to have a pass this round, so each has one before any has two.
    turns: VecDeque<String>,
    /// The preview programmes in `State::last_previews` want their pictures.
    previews: bool,
    queued: bool,
}

impl PendingArt {
    /// Takes the backlog whose turn it is. A round starts with every backlog then waiting.
    fn next_turn(&mut self) -> Option<(String, ArtBacklog)> {
        loop {
            if self.turns.is_empty() {
                let mut keys: Vec<String> = self.backlogs.keys().cloned().collect();
                keys.sort();
                self.turns = keys.into();
            }
            let key = self.turns.pop_front()?;
            if let Some(backlog) = self.backlogs.remove(&key) {
                return Some((key, backlog));
            }
        }
    }

    /// Whether a backlog has yet to have its pass this round.
    fn mid_round(&self) -> bool {
        self.turns.iter().any(|key| self.backlogs.contains_key(key))
    }
}

pub(crate) fn spawn(inner: Arc<Inner>, rx: crossbeam_channel::Receiver<Job>) {
    std::thread::Builder::new()
        .name("lounge-core".into())
        .spawn(move || {
            let mut utc_offset = inner.config.utc_offset_minutes;
            let mut next_change: Option<i64> = None;
            let mut housekeeping_at = Instant::now() + FIRST_HOUSEKEEPING;
            let mut times_at = Instant::now();
            let mut last_rebuild = Instant::now() - ART_PUBLISH_EVERY;
            let mut art_waited = false;
            loop {
                let screen_on = inner.screen_on.load(Ordering::Relaxed);
                let now = Instant::now();
                let mut wake = housekeeping_at;
                if screen_on {
                    // A boundary is met on the minute it falls in, so a guide whose programmes end
                    // at odd seconds wakes the worker once a minute rather than for each of them.
                    let until_change = next_change
                        .map(|at| (at + 59_999) / 60_000 * 60_000)
                        .map(|at| Duration::from_millis((at - now_ms()).max(0) as u64 + 250))
                        .unwrap_or(TICK)
                        .min(TICK);
                    wake = wake.min(now + until_change);
                }
                // Kids mode's time is looked at whether or not Lounge is on the screen.
                let kids_look = crate::guarded("timing Kids mode", || crate::kids::look_at(&inner)).flatten();
                if let Some(at) = kids_look {
                    wake = wake.min(now + Duration::from_millis((at - now_ms()).max(0) as u64 + 250));
                }
                let first = match rx.recv_timeout(wake.saturating_duration_since(now)) {
                    Ok(job) => {
                        inner.queue_depth.fetch_sub(1, Ordering::Relaxed);
                        Some(job)
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                };
                let mut pending: Vec<Job> = first.into_iter().collect();
                while let Ok(next) = rx.try_recv() {
                    inner.queue_depth.fetch_sub(1, Ordering::Relaxed);
                    pending.push(next);
                }
                // A pass of pictures goes back in the queue when a person or an ingest asked for
                // something meanwhile, so that is published first. Only once in a row, so it is
                // never held off.
                let art = |job: &Job| matches!(job, Job::MoreArt);
                let asked = |job: &Job| !matches!(job, Job::MoreArt | Job::Tick | Job::Usage(_) | Job::IngestSessions(_) | Job::KidsWatched | Job::Housekeeping);
                if !art_waited && pending.iter().any(art) && pending.iter().any(asked) {
                    pending.retain(|job| !art(job));
                    inner.enqueue_job(Job::MoreArt);
                    art_waited = true;
                } else {
                    art_waited = false;
                }
                if Instant::now() >= housekeeping_at {
                    housekeeping_at = Instant::now() + HOUSEKEEPING_EVERY;
                    pending.push(Job::Housekeeping);
                }
                // Nothing arrived: the clock moved on, so what the screen says may have too.
                let mut dirty = pending.is_empty() && screen_on;
                // The stored snapshot is only the first frame after a restart, so what the clock
                // alone changed is published but not written. Kids mode resting is written, so a
                // restart does not let the apps go for a moment.
                let mut persist = pending.iter().any(|job| !matches!(job, Job::Tick | Job::KidsWatched));
                let mut only_art = !pending.is_empty() && pending.iter().all(art);
                if kids_look.is_some_and(|at| now_ms() >= at) && crate::guarded("looking at Kids mode", || crate::kids::look(&inner)).unwrap_or(false) {
                    dirty = true;
                    persist = true;
                    only_art = false;
                }
                for job in pending {
                    // A job that panics is lost on its own; whatever it changed is still published.
                    let finished = crate::guarded("a worker job", || match job {
                        Job::LoadGraph => {
                            if let Some(Err(e)) = crate::guarded("loading the graph", || load_graph(&inner)) {
                                tracing::error!("load graph failed: {e}");
                            }
                            crate::plugins::refresh_due_soon(&inner);
                            mark_loaded(&inner);
                            // The stored snapshot's times and now playing are as old as the last run.
                            dirty = true;
                        }
                        Job::IngestApps(apps) => {
                            if let Err(e) = ingest_apps(&inner, apps) {
                                tracing::error!("ingest apps failed: {e}");
                            }
                            inner.last_ingest_ms.store(now_ms() as u64, Ordering::Relaxed);
                            dirty = true;
                        }
                        Job::IngestPrograms(programs) => {
                            if let Err(e) = ingest_programs(&inner, programs) {
                                tracing::error!("ingest programs failed: {e}");
                            }
                            dirty = true;
                        }
                        Job::IngestInputs(inputs) => {
                            if let Err(e) = ingest_inputs(&inner, inputs) {
                                tracing::error!("ingest inputs failed: {e}");
                            }
                            dirty = true;
                        }
                        Job::PluginItems { plugin, items, rows, began } => {
                            if let Err(e) = ingest_plugin_items(&inner, &plugin, items, rows, began) {
                                tracing::error!("ingest plugin {plugin} failed: {e}");
                            }
                            dirty = true;
                        }
                        Job::MoreArt => {
                            more_art(&inner);
                            dirty = true;
                        }
                        Job::IngestSessions(sessions) => {
                            if let Err(e) = ingest_sessions(&inner, sessions) {
                                tracing::error!("ingest sessions failed: {e}");
                            }
                            dirty = true;
                        }
                        Job::Usage(usage) => {
                            if let Err(e) = apply_usage(&inner, usage) {
                                tracing::error!("usage failed: {e}");
                            }
                            dirty = true;
                        }
                        Job::Command(cmd) => {
                            // Said at every start, so one that is not saved is nothing the person just chose.
                            let by_the_tv = matches!(cmd, LayoutCommand::SetStageShown { .. } | LayoutCommand::SetTvControlsShown { .. });
                            if let Err(e) = apply_command(&inner, cmd) {
                                tracing::error!("command failed: {e}");
                                // The home shows the change until Lounge next starts, so the person is told.
                                if !by_the_tv {
                                    let _ = inner.platform.control("unsaved".into());
                                }
                            }
                            dirty = true;
                        }
                        Job::Permissions(p) => {
                            inner.state.lock().permissions = p;
                            dirty = true;
                        }
                        Job::UpdateNotice(v) => {
                            let mut state = inner.state.lock();
                            if state.update != v {
                                state.update = v;
                                dirty = true;
                            }
                        }
                        Job::LostNotice(lost) => {
                            let mut state = inner.state.lock();
                            // Asked at every check, so the home is built again only for a change.
                            if state.lost != lost {
                                state.lost = lost;
                                dirty = true;
                            }
                        }
                        Job::LiteOffer(shown) => {
                            let mut state = inner.state.lock();
                            let shown = shown && !crate::engine::lite_offer_answered(&state.store);
                            if state.lite_offer != shown {
                                state.lite_offer = shown;
                                dirty = true;
                            }
                        }
                        Job::UtcOffset(m) => {
                            utc_offset = m;
                            dirty = true;
                        }
                        Job::Rebuild => dirty = true,
                        Job::Tick => {
                            // What fell due while the screen was off is fetched now, so a row is
                            // not read stale until the next minute's check.
                            crate::plugins::refresh_what_is_due(&inner);
                            dirty = true;
                        }
                        Job::KidsWatched => {
                            let clock = crate::kids::Clock::of(&inner);
                            crate::kids::watched(&mut inner.state.lock(), &clock);
                        }
                        Job::Housekeeping => housekeeping(&inner),
                    });
                    if finished.is_none() {
                        dirty = true;
                        only_art = false;
                    }
                }
                if Instant::now() >= times_at {
                    times_at = Instant::now() + TICK;
                    if crate::guarded("settling times ahead", || settle_times_ahead(&mut inner.state.lock(), now_ms(), crate::kids::elapsed_ms())).unwrap_or(false) {
                        dirty = true;
                        persist = true;
                        only_art = false;
                    }
                }
                if dirty {
                    // A pass of pictures with more passes queued publishes only at the end of a
                    // round and once the last publish is old enough; the last pass always does.
                    let (more_to_come, mid_round) = if only_art {
                        let state = inner.state.lock();
                        (!state.pending_art.backlogs.is_empty(), state.pending_art.mid_round())
                    } else {
                        (false, false)
                    };
                    if mid_round || (more_to_come && last_rebuild.elapsed() < ART_PUBLISH_EVERY) {
                        continue;
                    }
                    last_rebuild = Instant::now();
                    // A rebuild that panics waits for the next tick rather than retrying at once.
                    next_change = crate::guarded("rebuilding the home", || rebuild(&inner, utc_offset, persist)).flatten();
                }
            }
            tracing::info!("worker thread exiting");
        })
        .expect("spawn core worker");
}

fn load_graph(inner: &Inner) -> Result<(), lounge_store::StoreError> {
    let started = std::time::Instant::now();
    let mut state = inner.state.lock();
    let read = |store: &lounge_store::Store| {
        // These hold what the person chose, and are otherwise read only as they are needed.
        store.check(&["layout", "plugins", "plugin_kv"])?;
        Ok((store.load_items()?, store.load_usage()?, store.load_channels_opened()?))
    };
    let (items, usage, opened) = match read(&state.store) {
        Err(e) if lounge_store::StoreError::is_corrupt(&e) => {
            tracing::error!("database damaged ({e}); rebuilding it from what still reads");
            if state.store.rebuild_in_place()? {
                state.damage = crate::backups::damage(&state.store, &inner.config.data_dir, true);
            }
            read(&state.store)?
        }
        other => other?,
    };
    let count = items.len();
    for it in items {
        state.graph.upsert(it);
    }
    for (pkg, ms) in usage {
        state.graph.set_usage(&pkg, ms);
    }
    for (id, ms) in opened {
        state.graph.set_opened(&id, ms);
    }
    // An app renamed since its row was last stored gets its name now.
    state.graph.name_apps();
    tracing::info!("graph loaded: {count} items in {} ms", started.elapsed().as_millis());
    Ok(())
}

/// Lets callers waiting for the graph go on whether or not it loaded; one that failed to load
/// starts empty and the next ingests fill it.
fn mark_loaded(inner: &Inner) {
    inner.state.lock().loaded = true;
    inner.loaded.notify_all();
}

// ---------------------------------------------------------------------------
// Artwork: every (source file, style) pair is prepared once, in parallel, and remembered
// in the store keyed by the file's size and mtime so unchanged files cost one lookup.
// ---------------------------------------------------------------------------

pub(crate) struct ArtPlan {
    wants: Vec<(String, Style)>,
    index: HashMap<(String, Style), usize>,
    /// How soon each want is on screen, lowest first.
    soon: Vec<u32>,
}

/// A source file and the wants it serves, by index and style.
type Group = (String, Vec<(usize, Style)>);

/// The pictures of one plan: what is ready, and the sources that had to wait, in order.
pub(crate) struct ArtDone {
    pub results: Vec<Option<Prepared>>,
    rest: VecDeque<Group>,
    /// Whether it decoded pictures but could remember none: the next pass would meet the same
    /// sources, so the rest waits for the next ingest instead.
    stalled: bool,
}

impl ArtPlan {
    pub(crate) fn new() -> ArtPlan {
        ArtPlan {
            wants: Vec::new(),
            index: HashMap::new(),
            soon: Vec::new(),
        }
    }

    pub(crate) fn want(&mut self, src: Option<&str>, style: Style) -> Option<usize> {
        let src = src?;
        let key = (src.to_string(), style);
        if let Some(&i) = self.index.get(&key) {
            return Some(i);
        }
        let i = self.wants.len();
        self.wants.push(key.clone());
        self.index.insert(key, i);
        self.soon.push(u32::MAX);
        Some(i)
    }

    /// Mark the wants of `art` as on screen at `rank`, lower sooner. A source is prepared at the
    /// rank of its soonest want, and sources of equal rank in the order asked.
    fn rank(&mut self, art: &ItemArt, rank: u32) {
        for i in art.slots() {
            self.soon[i] = self.soon[i].min(rank);
        }
    }

    /// The sources of the wants that missed, each with the wants it serves, in the order they
    /// are to be prepared.
    fn groups(&self, missed: &[bool]) -> VecDeque<Group> {
        let mut order: Vec<&str> = Vec::new();
        let mut by_src: HashMap<&str, Vec<(usize, Style)>> = HashMap::new();
        for (i, (src, style)) in self.wants.iter().enumerate() {
            if missed[i] {
                let group = by_src.entry(src.as_str()).or_default();
                if group.is_empty() {
                    order.push(src.as_str());
                }
                group.push((i, *style));
            }
        }
        order.sort_by_cached_key(|src| by_src[src].iter().map(|&(i, _)| self.soon[i]).min());
        order.into_iter().map(|src| (src.to_string(), by_src.remove(src).unwrap_or_default())).collect()
    }

    /// Look everything up, then decode at most `sources` of the files that missed, those shown
    /// soonest first. The state lock is taken per lookup, never across the whole plan.
    pub(crate) fn run(self, state: &Mutex<State>, sources: usize) -> ArtDone {
        let (art_dir, pool) = {
            let st = state.lock();
            (st.art_dir.clone(), st.art_pool.clone())
        };
        let looking = std::time::Instant::now();
        let mut signatures: HashMap<&str, Option<(u64, i64)>> = HashMap::new();
        let mut prepared: Vec<Option<Prepared>> = Vec::with_capacity(self.wants.len());
        let mut missed: Vec<bool> = Vec::with_capacity(self.wants.len());
        for (src, style) in &self.wants {
            let sig = *signatures.entry(src.as_str()).or_insert_with(|| lounge_artwork::file_signature(Path::new(src)).ok());
            let Some((len, mtime)) = sig else {
                prepared.push(None);
                missed.push(false);
                continue;
            };
            let json = state.lock().store.artwork_cached_json(&art_key(src, *style), len, mtime).ok().flatten();
            match json.as_deref() {
                // Known not to decode, or not drawn at its shape; tried again only when the file changes.
                Some(j) if j == "null" || (j == NOT_DRAWN && *style == Style::BackdropIfFramed) => {
                    prepared.push(None);
                    missed.push(false);
                }
                Some(j) => match serde_json::from_str::<Prepared>(j) {
                    Ok(p) if lounge_artwork::is_made(Path::new(&p.path)) => {
                        prepared.push(Some(p));
                        missed.push(false);
                    }
                    _ => {
                        prepared.push(None);
                        missed.push(true);
                    }
                },
                None => {
                    prepared.push(None);
                    missed.push(true);
                }
            }
        }
        if self.wants.len() >= 100 {
            tracing::info!("artwork: {} wanted, {} to prepare, looked up in {} ms", self.wants.len(), missed.iter().filter(|m| **m).count(), looking.elapsed().as_millis());
        }
        // Every source that missed is decoded once and all its styles are cut from that decode.
        let mut rest = self.groups(&missed);
        if rest.is_empty() {
            return ArtDone { results: prepared, rest, stalled: false };
        }
        let groups: Vec<Group> = rest.drain(..sources.min(rest.len())).collect();
        let work = |groups: &[Group]| -> Vec<Vec<(usize, Outcome)>> {
            groups
                .par_iter()
                .map(|(src, styles)| {
                    #[cfg(test)]
                    tests::DECODED.lock().push(src.to_string());
                    let wanted: Vec<Style> = styles.iter().map(|(_, s)| *s).collect();
                    // A decoder that panics on a file counts as one that cannot read it, so the
                    // file is not tried again until it changes.
                    let results: Vec<Outcome> =
                        match crate::guarded("preparing a picture", || prepare_many(Path::new(src), &art_dir, &wanted)) {
                            Some(results) => results.into_iter().map(|r| r.map_err(|e| (e.to_string(), remembered_as(&e)))).collect(),
                            None => wanted.iter().map(|_| Err(("the decoder failed on this picture".to_string(), Some("null")))).collect(),
                        };
                    styles.iter().zip(results).map(|((i, _), r)| (*i, r)).collect()
                })
                .collect()
        };
        let done = match &pool {
            Some(pool) => pool.install(|| work(&groups)),
            None => work(&groups),
        };
        release_freed_memory();
        let mut rows = Vec::new();
        // A picture made or found unreadable is progress; one that failed and may work later is not.
        let (mut progress, mut failed) = (false, false);
        for (i, r) in done.into_iter().flatten() {
            let (src, style) = &self.wants[i];
            let Some(Some((len, mtime))) = signatures.get(src.as_str()).copied() else { continue };
            match r {
                Ok(p) => {
                    if let Ok(json) = serde_json::to_string(&p) {
                        rows.push((art_key(src, *style), len, mtime, json));
                        progress = true;
                    }
                    prepared[i] = Some(p);
                }
                Err((e, remember)) => {
                    if remember != Some(NOT_DRAWN) {
                        tracing::warn!("{} for {src}: {e}", style.slug());
                    }
                    match remember {
                        Some(json) => {
                            rows.push((art_key(src, *style), len, mtime, json.to_string()));
                            progress |= json != NOT_DRAWN;
                        }
                        None => failed = true,
                    }
                }
            }
        }
        let saved = match state.lock().store.artwork_put_many(&rows) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("remember artwork: {e}");
                false
            }
        };
        // Noting that a backdrop is not needed does not make up for pictures that could not be written.
        let stalled = !saved || (!progress && (failed || rows.is_empty()));
        ArtDone { results: prepared, rest, stalled }
    }
}

impl ArtDone {
    /// What is left for later passes and the items of `source` it dresses, or `None` when nothing is.
    fn backlog(self, source: &str, items: Vec<(String, ItemArt)>, dress: Dress, persist: fn(&Item) -> bool) -> Option<ArtBacklog> {
        if self.rest.is_empty() || self.stalled {
            return None;
        }
        let mut waiting = vec![false; self.results.len()];
        for &(i, _) in self.rest.iter().flat_map(|(_, styles)| styles) {
            waiting[i] = true;
        }
        let items = items.into_iter().filter(|(_, w)| w.slots().any(|i| waiting[i])).collect();
        Some(ArtBacklog { source: source.to_string(), results: self.results, queue: self.rest, items, dress, persist })
    }
}

/// A prepared picture, or why not and what to remember in its place: a file that does not decode
/// is not tried again until it changes, but a full disk or another I/O error may pass.
type Outcome = Result<Prepared, (String, Option<&'static str>)>;

/// Remembered for a style the picture's shape does not draw. Only that style takes it as an
/// answer; a style that always wants the picture makes it.
const NOT_DRAWN: &str = "\"not drawn\"";

fn remembered_as(e: &lounge_artwork::ArtworkError) -> Option<&'static str> {
    match e {
        lounge_artwork::ArtworkError::Io(_) => None,
        lounge_artwork::ArtworkError::NotDrawn => Some(NOT_DRAWN),
        _ => Some("null"),
    }
}

fn art_key(src: &str, style: Style) -> String {
    format!("{src}#{}", style.slug())
}

/// How many source pictures one pass may decode: a couple of seconds' work on any TV.
fn art_sources(state: &Mutex<State>) -> usize {
    6 * state.lock().art_threads.max(1)
}

/// Returns pages freed after a batch of decodes to the system; otherwise they stay resident for the
/// rest of the session.
fn release_freed_memory() {
    #[cfg(target_os = "android")]
    unsafe {
        unsafe extern "C" {
            fn mallopt(param: libc::c_int, value: libc::c_int) -> libc::c_int;
        }
        const M_PURGE: libc::c_int = -101;
        mallopt(M_PURGE, 0);
    }
}

/// What one ingest still has to prepare, in the order to prepare it, and the items those pictures dress.
struct ArtBacklog {
    /// The source the items belong to.
    source: String,
    results: Vec<Option<Prepared>>,
    queue: VecDeque<Group>,
    items: Vec<(String, ItemArt)>,
    dress: Dress,
    /// Whether a dressed item is written to the store as well as the graph.
    persist: fn(&Item) -> bool,
}

/// The backlog of preview programmes dressed after their channel was switched on. It is kept
/// apart from the backlog of the TV provider's last ingest, so neither replaces the other.
const PREVIEW_ART: &str = "tvprovider previews";

/// Keep what the ingest named `key` has still to prepare and make sure a pass is queued, or
/// forget it when nothing is left.
fn defer(inner: &Inner, key: &str, backlog: Option<ArtBacklog>) {
    {
        let mut state = inner.state.lock();
        let pending = &mut state.pending_art;
        match backlog {
            Some(b) => pending.backlogs.insert(key.to_string(), b),
            None => pending.backlogs.remove(key),
        };
    }
    keep_going(inner);
}

/// Make sure a pass is queued while any backlog waits.
fn keep_going(inner: &Inner) {
    let queue = {
        let mut state = inner.state.lock();
        let pending = &mut state.pending_art;
        !pending.backlogs.is_empty() && !std::mem::replace(&mut pending.queued, true)
    };
    if queue {
        inner.enqueue_job(Job::MoreArt);
    }
}

/// Ask for the pictures of the preview programmes: a channel the person just switched on has
/// had none prepared.
pub(crate) fn want_program_art(inner: &Inner, state: &mut State) {
    state.pending_art.previews = true;
    if !std::mem::replace(&mut state.pending_art.queued, true) {
        inner.enqueue_job(Job::MoreArt);
    }
}

/// The next pass: the preview programmes if they were asked for, else a batch from the backlog
/// whose turn it is.
fn more_art(inner: &Inner) {
    let (previews, turn) = {
        let mut state = inner.state.lock();
        let pending = &mut state.pending_art;
        pending.queued = false;
        let previews = std::mem::take(&mut pending.previews);
        (previews, if previews { None } else { pending.next_turn() })
    };
    if previews {
        dress_previews(inner);
    }
    if let Some((key, backlog)) = turn {
        let rest = next_batch(inner, backlog);
        defer(inner, &key, rest);
    }
    keep_going(inner);
}

/// Prepare the pictures of the preview programmes whose channel is switched on, and dress the
/// items already in the graph with them.
fn dress_previews(inner: &Inner) {
    let (previews, enabled) = {
        let state = inner.state.lock();
        (state.last_previews.clone(), state.graph.layout.enabled_channels.clone())
    };
    let now = now_ms();
    let mut plan = ArtPlan::new();
    let items: Vec<(String, ItemArt)> = previews
        .iter()
        .filter(|p| p.channel_id.is_some_and(|c| enabled.contains(&c)))
        .map(|p| (p.id.clone(), program_art(&mut plan, p, &enabled, now)))
        .collect();
    if items.is_empty() {
        return;
    }
    let done = plan.run(&inner.state, art_sources(&inner.state));
    write_dressed(inner, "tvprovider", &items.iter().collect::<Vec<_>>(), &done.results, dress_content, stored_program);
    defer(inner, PREVIEW_ART, done.backlog("tvprovider", items, dress_content, stored_program));
}

/// Dress the items of `source` that are still in the graph with the pictures ready so far, and
/// write them to the graph and, where `persist` says so, to the store.
fn write_dressed(inner: &Inner, source: &str, items: &[&(String, ItemArt)], results: &[Option<Prepared>], dress: Dress, persist: fn(&Item) -> bool) {
    let dressed: Vec<Item> = {
        let state = inner.state.lock();
        items
            .iter()
            .filter_map(|(id, w)| {
                let mut it = state.graph.get(id)?.clone();
                dress(&mut it, w, results);
                Some(it)
            })
            .collect()
    };
    let (kept, loose): (Vec<Item>, Vec<Item>) = dressed.into_iter().partition(|it| persist(it));
    let encoded = lounge_store::encode_items(&kept);
    let mut state = inner.state.lock();
    let state = &mut *state;
    // Only items still in the graph: those of a plugin turned off meanwhile stay gone.
    let written = encoded.and_then(|mut rows| {
        rows.retain(|r| state.graph.get(&r.id).is_some());
        state.store.upsert_items_encoded(source, &rows, now_ms())
    });
    stored(source, written);
    state.stored_rows.forget(source);
    for it in kept.into_iter().chain(loose) {
        if state.graph.get(&it.id).is_some() {
            state.graph.upsert(it);
        }
    }
}

/// Prepare the next few sources of a backlog and write just the items they dress. Returns the
/// backlog while sources remain and the pass did not stall.
fn next_batch(inner: &Inner, mut backlog: ArtBacklog) -> Option<ArtBacklog> {
    let take = art_sources(&inner.state).min(backlog.queue.len());
    let mut plan = ArtPlan::new();
    let mut slots = Vec::new();
    let mut touched = vec![false; backlog.results.len()];
    for (src, styles) in backlog.queue.drain(..take) {
        for (i, style) in styles {
            touched[i] = true;
            slots.extend(plan.want(Some(src.as_str()), style).map(|j| (i, j)));
        }
    }
    let waiting: Vec<&(String, ItemArt)> = backlog.items.iter().filter(|(_, w)| w.slots().any(|i| touched[i])).collect();
    // Items gone from the graph, such as those of a plugin turned off, want no pictures.
    let present = {
        let state = inner.state.lock();
        waiting.iter().any(|(id, _)| state.graph.get(id).is_some())
    };
    if !waiting.is_empty() && !present {
        return None;
    }
    let mut done = plan.run(&inner.state, take);
    for (i, j) in slots {
        backlog.results[i] = done.results[j].take();
    }
    write_dressed(inner, &backlog.source, &waiting, &backlog.results, backlog.dress, backlog.persist);
    (!done.stalled && !backlog.queue.is_empty()).then_some(backlog)
}

/// When each item of `source` was first seen, so a refresh never makes old things look new.
fn first_seen(state: &State, source: &str) -> HashMap<String, i64> {
    state.graph.items().filter(|it| it.source == source).filter_map(|it| Some((it.id.clone(), it.added_ms?))).collect()
}

fn last_used(state: &State, source: &str) -> HashMap<String, i64> {
    let used = |it: &Item| it.last_used_ms.max(state.graph.opened_ms(&it.id));
    state.graph.items().filter(|it| it.source == source).filter_map(|it| Some((it.id.clone(), used(it)?))).collect()
}

fn pick<'a>(results: &'a [Option<Prepared>], idx: Option<usize>) -> Option<&'a Prepared> {
    idx.and_then(|i| results[i].as_ref())
}

fn aspect(p: Option<&Prepared>) -> f32 {
    match p {
        Some(p) if p.src_width > 0 && p.src_height > 0 => p.src_width as f32 / p.src_height as f32,
        _ => 0.0,
    }
}

/// How soon each of a plugin's items is on screen, lower sooner. Every row's first tiles come
/// before any row's last, with Continue watching led by the Stage and Live now counted as rows.
/// Other items come after what rows show, and hidden ones and screensaver pictures last.
fn screen_ranks(plugin: &str, ready: &[ReadyItem], pins: &[String], hidden: &HashSet<String>, seen: &HashMap<String, i64>, used: &HashMap<String, i64>, now: i64) -> Vec<u32> {
    #[derive(PartialEq, Eq, Hash)]
    enum Shelf<'a> {
        Continue,
        Live,
        Row(&'a str),
    }
    let mut ranks = vec![u32::MAX; ready.len()];
    // Each shelf's items with what the home sorts them by: weight, then a time, then title.
    let mut shelves: HashMap<Shelf, Vec<(usize, i32, i64, &str)>> = HashMap::new();
    for (i, r) in ready.iter().enumerate() {
        let p = &r.item;
        let id = format!("plugin:{plugin}:{}", p.id);
        if hidden.contains(&id) {
            continue;
        }
        if pins.contains(&id) {
            ranks[i] = 0;
        }
        let last_used = p.last_used_ms.or_else(|| used.get(&id).copied());
        if p.kind == PluginItemKind::Resume {
            shelves.entry(Shelf::Continue).or_default().push((i, 0, last_used.unwrap_or(now), &p.title));
        }
        if let Some(row) = &p.row {
            let added = p.added_ms.or_else(|| seen.get(&id).copied()).unwrap_or(now);
            shelves.entry(Shelf::Row(row)).or_default().push((i, p.weight, added, &p.title));
        } else if p.kind == PluginItemKind::Channel {
            // Watched last first, the rest in the plugin's order.
            shelves.entry(Shelf::Live).or_default().push((i, 0, last_used.unwrap_or(i64::MIN), ""));
        } else if !matches!(p.kind, PluginItemKind::Resume | PluginItemKind::Wallpaper) {
            // Seen only through a channel or a search.
            ranks[i] = ranks[i].min(1 + engine::ROW_TILES as u32);
        }
    }
    for (shelf, mut items) in shelves {
        items.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then_with(|| a.3.cmp(b.3)));
        // The newest thing to continue leads the Stage, as soon as a pin.
        let first = if shelf == Shelf::Continue { 0 } else { 1 };
        for (place, (i, ..)) in items.into_iter().enumerate() {
            ranks[i] = ranks[i].min(first + place as u32);
        }
    }
    ranks
}

// ---------------------------------------------------------------------------
// Apps
// ---------------------------------------------------------------------------

pub(crate) fn ingest_apps(inner: &Inner, apps: Vec<AppRecord>) -> Result<(), lounge_store::StoreError> {
    let mut plan = ArtPlan::new();
    let wants: Vec<ItemArt> = apps
        .iter()
        .map(|a| ItemArt {
            landscape: plan.want(a.banner_path.as_deref(), Style::AppBanner),
            hero: plan.want(a.banner_path.as_deref(), Style::HeroBanner),
            backdrop: plan.want(a.banner_path.as_deref(), Style::Backdrop),
            logo: plan.want(a.icon_path.as_deref(), Style::Icon),
            ..Default::default()
        })
        .collect();
    let done = plan.run(&inner.state, art_sources(&inner.state));

    // The names the person gave apps go on as the apps come in, so what is stored carries them too.
    let names = inner.state.lock().graph.layout.app_names.clone();
    let mut items = Vec::with_capacity(apps.len());
    let mut dressed = Vec::with_capacity(apps.len());
    for (app, w) in apps.iter().zip(wants) {
        let mut it = Item::app(&app.package, &app.activity, &app.label);
        lounge_graph::Layout::name_app(&names, &mut it);
        it.last_used_ms = app.last_used_ms;
        it.added_ms = Some(app.installed_ms);
        it.flags.is_game = app.is_game;
        dress_app(&mut it, &w, &done.results);
        dressed.push((it.id.clone(), w));
        items.push(it);
    }
    let rows = lounge_store::encode_items(&items)?;
    let readers = inner.plugins.readers_of_apps();
    let changed: Vec<String> = {
        let mut state = inner.state.lock();
        let state = &mut *state;
        let before: Vec<Vec<String>> = readers.iter().map(|id| crate::plugins::apps_on_tv(state, id)).collect();
        state.stored_rows.replace(&mut state.store, "apps", &rows, now_ms());
        state.graph.replace_source("apps", items);
        // A name given while the apps were being read is put on now.
        state.graph.name_apps();
        match state.store.load_usage() {
            Ok(usage) => {
                for (pkg, ms) in usage {
                    state.graph.set_usage(&pkg, ms);
                }
            }
            Err(e) => tracing::error!("could not read app usage: {e}"),
        }
        readers.iter().zip(before).filter(|(id, before)| crate::plugins::apps_on_tv(state, id) != *before).map(|(id, _)| id.clone()).collect()
    };
    // A plugin that chose by which of its apps are here chooses again once that has changed.
    if !changed.is_empty() {
        for id in &changed {
            inner.plugins.refresh_soon(id);
        }
        inner.plugins.wake_schedule();
    }
    defer(inner, "apps", done.backlog("apps", dressed, dress_app, |_| true));
    Ok(())
}

/// An app's banner fills its wide places and its icon is its logo.
fn dress_app(it: &mut Item, w: &ItemArt, art: &[Option<Prepared>]) {
    let banner = pick(art, w.landscape);
    let icon = pick(art, w.logo);
    it.flags.has_banner = banner.is_some();
    it.art_aspect = aspect(banner);
    it.artwork = Artwork {
        landscape: banner.map(|p| p.path.clone()),
        hero: pick(art, w.hero).map(|p| p.path.clone()),
        backdrop: pick(art, w.backdrop).map(|p| p.path.clone()),
        logo: icon.map(|p| p.path.clone()),
        poster: None,
        palette: banner.or(icon).map(|p| p.palette),
        glow: Vec::new(),
        wallpaper: None,
        focal_y: 0.5,
    };
}

// ---------------------------------------------------------------------------
// TV provider: Watch Next, preview programmes, channels, schedule
// ---------------------------------------------------------------------------

/// Which of a plan's pictures dress one item.
#[derive(Default)]
struct ItemArt {
    poster: Option<usize>,
    landscape: Option<usize>,
    hero: Option<usize>,
    hero_fit: Option<usize>,
    backdrop: Option<usize>,
    logo: Option<usize>,
    wallpaper: Option<usize>,
    /// A channel's logo cut at a tile's size, for when it turns out to be a picture of that shape.
    card: Option<usize>,
}

impl ItemArt {
    fn slots(&self) -> impl Iterator<Item = usize> {
        [self.poster, self.landscape, self.hero, self.hero_fit, self.backdrop, self.logo, self.wallpaper, self.card].into_iter().flatten()
    }
}

/// Sets an item's pictures from those ready so far.
type Dress = fn(&mut Item, &ItemArt, &[Option<Prepared>]);

fn dress_content(it: &mut Item, w: &ItemArt, art: &[Option<Prepared>]) {
    let poster = pick(art, w.poster);
    let landscape = pick(art, w.landscape).or(pick(art, w.card).filter(|card| fills_a_tile(card)));
    let hero = pick(art, w.hero).or(pick(art, w.hero_fit));
    let logo = pick(art, w.logo);
    it.art_aspect = aspect(hero.or(landscape).or(poster));
    it.artwork = Artwork {
        poster: poster.map(|x| x.path.clone()),
        landscape: landscape.map(|x| x.path.clone()),
        hero: hero.map(|x| x.path.clone()),
        backdrop: pick(art, w.backdrop).map(|x| x.path.clone()),
        logo: logo.map(|x| x.path.clone()),
        // An SVG has no colours read from it, so the tile keeps the room's own light.
        palette: landscape.or(poster).or(logo.filter(|x| x.width > 0)).map(|x| x.palette),
        glow: hero.map(|x| x.glow.clone()).unwrap_or_default(),
        wallpaper: pick(art, w.wallpaper).map(|x| x.path.clone()),
        focal_y: hero.map(|x| x.focal_y).unwrap_or(0.5),
    };
}

/// Whether a logo is a picture of a landscape tile's shape, large enough to fill one. Some
/// channels bring such a card where a small mark for a corner is expected.
fn fills_a_tile(logo: &Prepared) -> bool {
    let aspect = aspect(Some(logo));
    logo.src_width >= 300 && (1.5..=2.2).contains(&aspect)
}

fn ingest_programs(inner: &Inner, programs: Vec<ProgramRecord>) -> Result<(), lounge_store::StoreError> {
    let now = now_ms();
    let (enabled_channels, seen) = {
        let state = inner.state.lock();
        (state.graph.layout.enabled_channels.clone(), first_seen(&state, "tvprovider"))
    };
    let mut plan = ArtPlan::new();
    let wants: Vec<ItemArt> = programs.iter().map(|p| program_art(&mut plan, p, &enabled_channels, now)).collect();
    let done = plan.run(&inner.state, art_sources(&inner.state));

    let mut items = Vec::with_capacity(programs.len());
    let mut dressed = Vec::with_capacity(programs.len());
    for (p, w) in programs.iter().zip(wants) {
        let deep_link = match p.kind {
            ProgramKind::Channel | ProgramKind::Schedule => DeepLink::Tune(p.intent_uri.clone().unwrap_or_default()),
            _ => match &p.intent_uri {
                Some(uri) if !uri.is_empty() && !p.package.is_empty() => DeepLink::ViewOrLaunch { uri: uri.clone(), package: p.package.clone() },
                Some(uri) if !uri.is_empty() => DeepLink::ViewUri(uri.clone()),
                _ => DeepLink::LaunchApp {
                    package: p.package.clone(),
                    activity: String::new(),
                },
            },
        };
        let kind = match p.kind {
            ProgramKind::WatchNext => {
                if p.watch_next_type == WatchNextType::Continue || p.position_ms.is_some() {
                    ItemKind::Resume
                } else {
                    ItemKind::Program
                }
            }
            ProgramKind::Preview | ProgramKind::Schedule => ItemKind::Program,
            ProgramKind::Channel => ItemKind::Channel,
        };
        let mut it = Item::content(&p.id, kind, "tvprovider", &p.title, deep_link);
        it.owner = Some(p.package.clone());
        dress_content(&mut it, &w, &done.results);
        it.season = p.season.clone();
        it.episode = p.episode.clone();
        it.duration_ms = p.duration_ms;
        it.facts = Facts::kept(p.year, &p.genres, p.summary.as_deref(), FACT_GENRES, FACT_SUMMARY);
        it.channel_id = p.channel_id;
        it.channel_name = p.channel_name.clone();
        it.weight = p.weight;
        it.flags.is_new = p.watch_next_type == WatchNextType::New;
        match p.kind {
            ProgramKind::WatchNext => {
                it.subtitle = p.subtitle.clone();
                it.flags.watch_next = true;
                it.progress = progress(p.position_ms, p.duration_ms);
                // Without an engagement time there is no telling when it was watched, so it
                // sorts after everything that says.
                it.last_used_ms = p.engaged_ms.filter(|&ms| ms > 0);
                it.added_ms = it.last_used_ms;
            }
            ProgramKind::Preview => {
                it.subtitle = p.subtitle.clone();
                it.progress = progress(p.position_ms, p.duration_ms);
                it.added_ms = Some(seen.get(&p.id).copied().unwrap_or(now));
            }
            ProgramKind::Channel => {
                it.subtitle = p.channel_number.clone();
                it.flags.is_live = true;
            }
            ProgramKind::Schedule => {
                it.subtitle = p.subtitle.clone();
                it.airing_start_ms = p.start_ms;
                it.airing_end_ms = p.end_ms;
            }
        }
        dressed.push((it.id.clone(), w));
        items.push(it);
    }
    // Persisted items are encoded here, before the lock.
    let persisted: Vec<Item> = items.iter().filter(|it| stored_program(it)).cloned().collect();
    let rows = lounge_store::encode_items(&persisted)?;
    {
        let mut state = inner.state.lock();
        let state = &mut *state;
        state.stored_rows.replace(&mut state.store, "tvprovider", &rows, now);
        state.graph.replace_source("tvprovider", items);
        state.last_previews = programs.into_iter().filter(|p| p.kind == ProgramKind::Preview).collect();
    }
    defer(inner, "tvprovider", done.backlog("tvprovider", dressed, dress_content, stored_program));
    // This ingest planned the pictures of every channel switched on, so an earlier pass over the
    // previews has nothing left to add.
    defer(inner, PREVIEW_ART, None);
    Ok(())
}

/// The pictures a programme record wants. Only what can be on screen wants any: preview rows
/// the person switched on, and schedule entries airing in the next few hours.
fn program_art(plan: &mut ArtPlan, p: &ProgramRecord, enabled_channels: &HashSet<i64>, now: i64) -> ItemArt {
    let shown = match p.kind {
        ProgramKind::Preview => p.channel_id.is_some_and(|c| enabled_channels.contains(&c)),
        ProgramKind::Schedule => p.end_ms.is_none_or(|e| e > now) && p.start_ms.is_none_or(|s| s < now + SCHEDULE_ART_AHEAD_MS),
        ProgramKind::WatchNext | ProgramKind::Channel => true,
    };
    if !shown {
        return ItemArt::default();
    }
    // A 16:9 thumbnail is the landscape source when there is one; the poster is used
    // in its own orientation and as the Stage's framed art when it is portrait.
    let wide = p.thumbnail_path.as_deref().or(if p.poster_is_portrait { None } else { p.poster_path.as_deref() });
    let portrait = if p.poster_is_portrait { p.poster_path.as_deref() } else { None };
    let schedule = p.kind == ProgramKind::Schedule;
    let pictureless = p.kind == ProgramKind::Channel && wide.is_none() && p.poster_path.is_none();
    ItemArt {
        poster: if schedule { None } else { plan.want(portrait, Style::Poster) },
        landscape: plan.want(wide.or(p.poster_path.as_deref()), Style::Landscape),
        hero: plan.want(wide, Style::Hero),
        hero_fit: plan.want(if wide.is_none() { portrait } else { None }, Style::HeroFit),
        backdrop: plan.want(wide.or(portrait), backdrop_style(schedule)),
        logo: if schedule { None } else { plan.want(p.logo_path.as_deref(), Style::Logo) },
        wallpaper: None,
        card: if pictureless { plan.want(p.logo_path.as_deref(), Style::Landscape) } else { None },
    }
}

/// The Stage frames content by its own picture's shape, so wide art needs no backdrop. A schedule
/// entry's picture can stand in a framed channel's spotlight whatever its shape.
fn backdrop_style(schedule: bool) -> Style {
    if schedule { Style::Backdrop } else { Style::BackdropIfFramed }
}

/// Schedule rows are regenerated seconds after launch and go stale within hours, so the graph
/// holds them and the database does not.
fn stored_program(it: &Item) -> bool {
    !(it.kind == ItemKind::Program && it.airing_start_ms.is_some())
}

fn progress(position_ms: Option<i64>, duration_ms: Option<i64>) -> Option<f32> {
    match (position_ms, duration_ms) {
        (Some(p), Some(d)) if d > 0 && p > 0 => Some((p as f32 / d as f32).clamp(0.0, 1.0)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Plugins: items a plugin published, artwork already downloaded by the plugin thread
// ---------------------------------------------------------------------------

fn ingest_plugin_items(inner: &Inner, plugin: &str, ready: Vec<ReadyItem>, published: Vec<lounge_plugin_api::PublishedRow>, began: Instant) -> Result<(), lounge_store::StoreError> {
    let source = format!("plugin:{plugin}");
    let enabled = |state: &State| state.plugins.iter().any(|p| p.id == plugin && p.enabled) && !inner.plugins.signed_out_since(plugin, began);
    // A refresh that finishes after the plugin was turned off, removed or signed out is dropped.
    let (seen, used) = {
        let state = inner.state.lock();
        if !enabled(&state) {
            return Ok(());
        }
        (first_seen(&state, &source), last_used(&state, &source))
    };
    let mut ids = HashSet::new();
    let ready: Vec<ReadyItem> = ready.into_iter().filter(|r| ids.insert(r.item.id.clone())).collect();
    let mut plan = ArtPlan::new();
    let wants: Vec<ItemArt> = ready
        .iter()
        .map(|r| {
            // `poster` is portrait art, `thumbnail` is 16:9; whichever exists feeds the other size.
            let wide = r.thumbnail.as_deref();
            let portrait = r.poster.as_deref();
            if r.item.kind == PluginItemKind::Wallpaper {
                let style = Style::wallpaper(r.item.framed, inner.config.uhd_wallpapers());
                return ItemArt { wallpaper: plan.want(wide.or(portrait), style), ..Default::default() };
            }
            let pictureless = r.item.kind == PluginItemKind::Channel && wide.is_none() && portrait.is_none();
            ItemArt {
                poster: plan.want(portrait, Style::Poster),
                landscape: plan.want(wide.or(portrait), Style::Landscape),
                hero: plan.want(wide, Style::Hero),
                hero_fit: plan.want(if wide.is_none() { portrait } else { None }, Style::HeroFit),
                backdrop: plan.want(wide.or(portrait), backdrop_style(r.item.kind == PluginItemKind::Schedule)),
                logo: plan.want(r.logo.as_deref(), Style::Logo),
                wallpaper: None,
                card: if pictureless { plan.want(r.logo.as_deref(), Style::Landscape) } else { None },
            }
        })
        .collect();
    let (pins, hidden) = {
        let state = inner.state.lock();
        (state.graph.layout.stage_pins.clone(), state.graph.layout.hidden.clone())
    };
    for (w, rank) in wants.iter().zip(screen_ranks(plugin, &ready, &pins, &hidden, &seen, &used, now_ms())) {
        plan.rank(w, rank);
    }
    let done = plan.run(&inner.state, art_sources(&inner.state));
    let now = now_ms();

    let mut items = Vec::with_capacity(ready.len());
    let mut dressed = Vec::with_capacity(ready.len());
    for (r, w) in ready.iter().zip(wants) {
        let p = &r.item;
        if p.title.trim().is_empty() || p.id.trim().is_empty() {
            continue;
        }
        let Some(deep_link) = plugin_link(plugin, p) else { continue };
        let Some(kind) = home_kind(p) else { continue };
        let id = format!("plugin:{plugin}:{}", p.id);
        let a = &p.action;
        let mut it = Item::content(&id, kind, &source, &p.title, deep_link);
        it.owner = a.fallback_launch.clone().or_else(|| a.launch.clone());
        it.subtitle = p.subtitle.clone();
        it.season = p.season.clone();
        it.episode = p.episode.clone();
        it.duration_ms = p.duration_ms;
        it.facts = Facts::kept(p.year, &p.genres, p.summary.as_deref(), FACT_GENRES, FACT_SUMMARY);
        it.progress = p.progress.or_else(|| progress(p.position_ms, p.duration_ms));
        it.last_used_ms = p.last_used_ms;
        it.added_ms = p.added_ms.or_else(|| seen.get(&id).copied()).or(Some(now));
        it.weight = p.weight;
        it.row = p.row.clone();
        it.flags.is_new = p.is_new;
        it.flags.framed = p.framed;
        it.flags.wrap_title = p.wrap_title;
        it.glyph = p.glyph.as_deref().map(|g| g.trim().to_ascii_lowercase()).filter(|g| !g.is_empty() && g.len() <= 32);
        it.on = p.on;
        it.tint = p.tint.as_deref().and_then(crate::screensavers::parse_color).map(lounge_graph::color::light_from_tint);
        it.more = p.more.as_deref().map(str::trim).filter(|m| !m.is_empty() && m.len() <= 256).map(str::to_string);
        it.beside_clock = p.beside_clock.as_deref().and_then(clock_reading);
        it.channel_id = p.channel_id.as_deref().map(|c| channel_key(plugin, c));
        it.channel_name = p.channel_name.clone();
        dress_content(&mut it, &w, &done.results);
        match p.kind {
            PluginItemKind::Resume => {
                it.flags.watch_next = true;
                if kind == ItemKind::Program {
                    // A next episode was not added today just because Lounge first saw it now.
                    it.added_ms = p.added_ms;
                }
                // Without a time from the plugin, the time it was first seen stands, so it does not
                // jump to the front of Continue watching with every refresh.
                if it.last_used_ms.is_none() {
                    it.last_used_ms = Some(used.get(&id).copied().unwrap_or(now));
                }
            }
            PluginItemKind::Channel => {
                it.subtitle = p.channel_number.clone();
                it.flags.is_live = true;
            }
            PluginItemKind::Schedule => {
                it.airing_start_ms = p.start_ms;
                it.airing_end_ms = p.end_ms;
            }
            PluginItemKind::Program | PluginItemKind::Wallpaper | PluginItemKind::Screensaver | PluginItemKind::Row | PluginItemKind::Unknown => {}
        }
        dressed.push((it.id.clone(), w));
        items.push(it);
    }
    let rows = lounge_store::encode_items(&items)?;
    {
        let mut state = inner.state.lock();
        if !enabled(&state) {
            return Ok(());
        }
        let state = &mut *state;
        state.stored_rows.replace(&mut state.store, &source, &rows, now);
        state.graph.replace_source(&source, items);
        // The rows change with the items that name them, so no home is built from one without the other.
        crate::plugins::keep_published_rows(state, plugin, published);
    }
    defer(inner, &source, done.backlog(&source, dressed, dress_content, |_| true));
    Ok(())
}

/// Where a plugin item lives at home, or `None` for one that never shows there. A resume item with
/// no position yet is a show's next episode: it joins Continue watching as up next, the way a
/// Watch Next entry for the next episode does, rather than as something to continue.
fn home_kind(p: &lounge_plugin_api::Item) -> Option<ItemKind> {
    Some(match p.kind {
        PluginItemKind::Resume if p.position_ms.is_none() && p.progress.is_none() => ItemKind::Program,
        PluginItemKind::Resume => ItemKind::Resume,
        PluginItemKind::Channel => ItemKind::Channel,
        PluginItemKind::Wallpaper => ItemKind::Wallpaper,
        PluginItemKind::Program | PluginItemKind::Schedule => ItemKind::Program,
        PluginItemKind::Screensaver | PluginItemKind::Row | PluginItemKind::Unknown => return None,
    })
}

/// The link for an action's stream at `url`, with the headers a player may be handed.
pub(crate) fn play_link(a: &lounge_plugin_api::Action, url: &str, title: String) -> DeepLink {
    DeepLink::Play { url: url.to_string(), title, start_ms: a.start_ms, headers: a.play_headers(), audio: a.media == lounge_plugin_api::Media::Audio }
}

/// The control that opens a plugin's sheet. A plugin id never holds a colon, so it splits cleanly.
pub(crate) fn sheet_control(plugin: &str, sheet: &str) -> String {
    format!("sheet:{plugin}:{sheet}")
}

/// The control that shows a picture a plugin keeps renewing: the plugin, a title, then the address.
pub(crate) fn live_control(plugin: &str, title: &str, url: &str) -> String {
    let line = |s: &str| s.replace('\n', " ");
    format!("live:{plugin}\n{}\n{}", line(title), line(url))
}

/// The plugin, title and address a live control holds.
pub(crate) fn live_parts(control: &str) -> Option<(&str, &str, &str)> {
    let mut lines = control.strip_prefix("live:")?.splitn(3, '\n');
    Some((lines.next()?, lines.next()?, lines.next()?))
}

/// What selecting a plugin item does. Wallpapers do nothing; a schedule entry without an action
/// plays through its channel; a programme put in a row without one is a tile to read, which
/// opens nothing; anything else needs an action of its own.
pub(crate) fn plugin_link(plugin: &str, p: &lounge_plugin_api::Item) -> Option<DeepLink> {
    let a = &p.action;
    Some(if let Some(url) = &a.play {
        play_link(a, url, a.title.clone().unwrap_or_else(|| p.title.clone()))
    } else if let (Some(uri), Some(pkg)) = (&a.view, &a.fallback_launch) {
        DeepLink::ViewOrLaunch { uri: uri.clone(), package: pkg.clone() }
    } else if let Some(uri) = &a.view {
        DeepLink::ViewUri(uri.clone())
    } else if let Some(pkg) = &a.launch {
        DeepLink::LaunchApp { package: pkg.clone(), activity: String::new() }
    } else if let Some(action) = &a.resolve {
        DeepLink::PluginResolve { plugin: plugin.to_string(), action: action.clone() }
    } else if let Some(query) = &a.search {
        DeepLink::Control(format!("search:{query}"))
    } else if let Some(sheet) = &a.sheet {
        DeepLink::Control(sheet_control(plugin, sheet))
    } else if let Some(url) = &a.live {
        DeepLink::Control(live_control(plugin, a.title.as_deref().unwrap_or(&p.title), url))
    } else if p.kind == PluginItemKind::Wallpaper || (p.kind == PluginItemKind::Schedule && p.channel_id.is_some()) || (p.kind == PluginItemKind::Program && p.row.is_some()) {
        DeepLink::None
    } else {
        return None;
    })
}

// ---------------------------------------------------------------------------
// TV inputs: connected and standby ports become Input items; unplugged ports are not shown
// ---------------------------------------------------------------------------

fn ingest_inputs(inner: &Inner, inputs: Vec<InputRecord>) -> Result<(), lounge_store::StoreError> {
    let now = now_ms();
    let mut items: Vec<Item> = inputs
        .iter()
        .filter(|i| i.state != InputState::Disconnected)
        .map(|i| {
            // An input the TV gave no name is named for what it is, in the language in use.
            let label = match (i.label.trim().is_empty(), i.kind.as_str()) {
                (false, _) => i.label.clone(),
                (true, "hdmi") => "HDMI".to_string(),
                // Translators: names the TV's own tuner among its inputs.
                (true, "tuner") => t!("Live TV"),
                // Translators: one of the TV's inputs, such as an HDMI port, when its kind is not known.
                (true, _) => t!("Input"),
            };
            let name = i.custom_label.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| label.clone());
            let mut it = Item::content(&format!("input:{}", i.id), ItemKind::Input, "inputs", &name, DeepLink::SwitchInput(i.id.clone()));
            it.owner = Some(i.package.clone());
            let kind_label = match i.kind.as_str() {
                "hdmi" => "HDMI".to_string(),
                "tuner" => t!("Live TV"),
                "av" => "AV".to_string(),
                _ => t!("Input"),
            };
            let subtitle = match (&i.custom_label, i.state) {
                // Translators: {input} is an input's name, such as HDMI 2. Standby says the device plugged into it is asleep.
                (Some(c), InputState::Standby) if c != &label => t!("{input}, standby", input = label),
                (Some(c), _) if c != &label => label.clone(),
                // Translators: says the device plugged into an input is asleep.
                (_, InputState::Standby) => t!("Standby"),
                _ => kind_label,
            };
            // "Live TV · Live TV" says nothing twice.
            it.subtitle = Some(subtitle).filter(|s| s != &name);
            it.flags.connected = i.state == InputState::Connected;
            // Connected ports first, then by port number, so the row reads like the back of the TV.
            it.weight = (if i.state == InputState::Connected { 1000 } else { 0 }) - i.hdmi_port.unwrap_or(99);
            it
        })
        .collect();
    items.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.title.cmp(&b.title)));
    let mut state = inner.state.lock();
    stored("inputs", state.store.replace_items("inputs", &items, now));
    state.graph.replace_source("inputs", items);
    Ok(())
}

// ---------------------------------------------------------------------------
// Media sessions: now playing, and observed playback as resume items
// ---------------------------------------------------------------------------

/// Whether a session plays a song or a station, which is nothing to continue. The kind of sound it
/// claims does not tell, since many players call a film music too. `cover` is the shape of its
/// picture, which is what tells an album's track from an episode in an app that is not for music.
fn is_song(s: &SessionRecord, cover: f32) -> bool {
    if s.audio_app {
        return s.duration_ms.is_none_or(|ms| ms <= SONG_MS);
    }
    maybe_track(s) && square(cover)
}

/// Whether a picture of this shape is square, as an album's cover is.
fn square(aspect: f32) -> bool {
    (0.9..=1.1).contains(&aspect)
}

/// Whether a session is one of many an app makes in a row, with no place to go back to. A live
/// channel has no length. A track is short, with no picture or a square one.
fn passing(it: &Item) -> bool {
    it.duration_ms.is_none_or(|ms| ms <= SONG_MS && (it.art_aspect == 0.0 || square(it.art_aspect)))
}

/// Whether a session in an app that is not for music may be a track: short, and naming an album,
/// which some apps fill in for an episode too.
fn maybe_track(s: &SessionRecord) -> bool {
    !s.audio_app && s.album.as_deref().is_some_and(|a| !a.trim().is_empty()) && s.duration_ms.is_some_and(|ms| ms <= SONG_MS)
}

fn session_id(s: &SessionRecord, title: &str) -> String {
    format!("session:{}:{}", s.package, session_key(title))
}

fn ingest_sessions(inner: &Inner, sessions: Vec<SessionRecord>) -> Result<(), lounge_store::StoreError> {
    let titled: Vec<&SessionRecord> = sessions.iter().filter(|s| s.title.as_deref().is_some_and(|t| !t.trim().is_empty())).collect();
    let mut covers = ArtPlan::new();
    let measured: Vec<_> = titled.iter().map(|s| covers.want(s.art_path.as_deref().filter(|_| maybe_track(s)), Style::Landscape)).collect();
    let covers = covers.run(&inner.state, art_sources(&inner.state)).results;
    let are_songs: Vec<bool> = titled.iter().zip(measured).map(|(s, cover)| is_song(s, aspect(pick(&covers, cover)))).collect();
    let mut plan = ArtPlan::new();
    let wants: Vec<_> = titled
        .iter()
        .zip(&are_songs)
        .map(|(s, song)| {
            // Only what can be continued goes on the Stage, which the larger pictures are for.
            let staged = s.art_path.as_deref().filter(|_| !song);
            (
                plan.want(s.art_path.as_deref(), Style::Landscape),
                plan.want(staged, Style::Hero),
                plan.want(staged, Style::HeroFit),
                plan.want(staged, Style::BackdropIfFramed),
            )
        })
        .collect();
    let art = plan.run(&inner.state, art_sources(&inner.state)).results;
    let now = now_ms();

    let mut items = Vec::new();
    let mut songs: Vec<(&SessionRecord, String)> = Vec::new();
    let mut moving = Vec::new();
    // Only something playing counts as using its app; a session paused yesterday does not.
    let mut playing: Vec<(String, i64)> = Vec::new();
    let mut now_playing: Option<(NowPlaying, (bool, i64))> = None;
    for ((s, song), (landscape, hero, hero_fit, backdrop)) in titled.iter().zip(are_songs).zip(wants) {
        let title = s.title.clone().unwrap_or_default();
        let landscape = pick(&art, landscape);
        let art_aspect = aspect(landscape);
        // Wide art fills the Stage; square or portrait art (album covers) is framed.
        let hero = if art_aspect >= 1.2 { pick(&art, hero) } else { pick(&art, hero_fit) };
        let light = landscape
            .map(|p| lounge_graph::light_from_palette(&p.palette))
            .unwrap_or(lounge_graph::color::HOUSELIGHT);

        if s.status == PlaybackStatus::Playing {
            playing.push((s.package.clone(), s.updated_ms.min(now)));
        }
        // The chip shows what is playing; failing that, the most recently touched session.
        let rank = (s.status == PlaybackStatus::Playing, s.updated_ms);
        if s.status != PlaybackStatus::Stopped && now_playing.as_ref().is_none_or(|(_, r)| rank > *r) {
            now_playing = Some((
                NowPlaying {
                    package: s.package.clone(),
                    app_label: s.app_label.clone(),
                    title: title.clone(),
                    subtitle: s.subtitle.clone(),
                    art_path: landscape.map(|p| p.path.clone()),
                    light_argb: light,
                    duration_ms: s.duration_ms,
                    position_ms: s.position_ms,
                    status: s.status,
                    can_pause: s.can_pause,
                    can_play: s.can_play,
                    can_skip_next: s.can_skip_next,
                    can_skip_previous: s.can_skip_previous,
                    updated_ms: s.updated_ms,
                    can_seek: s.can_seek,
                    up_next: s.up_next.clone(),
                },
                rank,
            ));
        }
        if song {
            songs.push((*s, session_id(s, &title)));
            continue;
        }

        let mut it = Item::content(
            &session_id(s, &title),
            ItemKind::MediaSession,
            "sessions",
            &title,
            DeepLink::LaunchApp {
                package: s.package.clone(),
                activity: String::new(),
            },
        );
        it.owner = Some(s.package.clone());
        it.subtitle = s.subtitle.clone().or_else(|| Some(s.app_label.clone()));
        it.progress = progress(s.position_ms, s.duration_ms);
        it.duration_ms = s.duration_ms.filter(|&ms| ms > 0);
        it.last_used_ms = Some(s.updated_ms);
        it.added_ms = Some(s.updated_ms);
        moving.push(s.status == PlaybackStatus::Playing);
        it.art_aspect = art_aspect;
        it.artwork = Artwork {
            landscape: landscape.map(|p| p.path.clone()),
            hero: hero.map(|p| p.path.clone()),
            backdrop: pick(&art, backdrop).map(|p| p.path.clone()),
            logo: None,
            poster: None,
            palette: landscape.map(|p| p.palette),
            glow: hero.map(|p| p.glow.clone()).unwrap_or_default(),
            wallpaper: None,
            focal_y: hero.map(|p| p.focal_y).unwrap_or(0.5),
        };
        items.push(it);
    }

    let offset = inner.utc_offset_minutes.load(Ordering::Relaxed);
    let mut state = inner.state.lock();
    // The shell reports a session at every change while it plays, so only playback that starts
    // counts as a sitting; playback that carries on just moves the app's last use.
    let (started, going_on): (Vec<_>, Vec<_>) = playing.into_iter().partition(|(pkg, _)| !state.playing.contains(pkg));
    state.playing = started.iter().chain(&going_on).map(|(pkg, _)| pkg.clone()).collect();
    let state = &mut *state;
    keep_lengths(state, &mut items);
    let last = last_passing(&mut items, &mut moving);
    let due = state.stored_sessions.due(&items, &moving, now);
    if !due.is_empty()
        && let Err(e) = state.store.upsert_items(&due, now)
    {
        tracing::error!("could not store sessions: {e}");
        state.stored_sessions.forget();
    }
    record_usage(state, &started, offset);
    extend_usage(state, &going_on);
    state.stored_sessions.used.extend(started.iter().cloned());
    forget_songs(state, &songs, &started);
    for it in items {
        state.graph.upsert(it);
    }
    forget_earlier_passing(state, &last);
    // The history only grows when a row is written.
    if !due.is_empty() {
        match state.store.prune_source("sessions", SESSION_HISTORY, SESSIONS_KEPT_PER_APP) {
            Ok(removed) => {
                for id in removed {
                    state.graph.remove(&id);
                    state.stored_sessions.rows.remove(&id);
                }
            }
            Err(e) => tracing::error!("could not prune sessions: {e}"),
        }
    }
    state.now_playing = now_playing.map(|(np, _)| np);
    Ok(())
}

/// Takes songs out of what was stored to continue. When an audio app starts on one, its other short
/// sessions are songs too and go with it.
fn forget_songs(state: &mut State, songs: &[(&SessionRecord, String)], started: &[(String, i64)]) {
    let mut gone: Vec<String> = songs.iter().map(|(_, id)| id).filter(|id| state.graph.get(id).is_some()).cloned().collect();
    let starting: Vec<&str> = songs.iter().filter(|(s, _)| s.audio_app).map(|(s, _)| s.package.as_str()).filter(|p| started.iter().any(|(pkg, _)| pkg == p)).collect();
    if !starting.is_empty() {
        let short = |it: &&Item| {
            it.kind == ItemKind::MediaSession
                && it.owner.as_deref().is_some_and(|p| starting.contains(&p))
                && it.duration_ms.is_none_or(|ms| ms <= SONG_MS)
        };
        gone.extend(state.graph.items().filter(short).map(|it| it.id.clone()));
    }
    forget_sessions(state, gone);
}

/// A report that comes without its length, as while a player buffers, keeps the length and the
/// place its session had.
fn keep_lengths(state: &State, items: &mut [Item]) {
    for it in items.iter_mut().filter(|it| it.duration_ms.is_none()) {
        if let Some(had) = state.graph.get(&it.id).filter(|had| had.duration_ms.is_some()) {
            it.duration_ms = had.duration_ms;
            it.progress = had.progress;
        }
    }
}

/// Of the passing sessions an app reports together, leaves the one that plays, or failing that
/// the one used last, and names it for each such app.
fn last_passing(items: &mut Vec<Item>, moving: &mut Vec<bool>) -> Vec<(String, String)> {
    let mut last: Vec<(String, String, (bool, Option<i64>))> = Vec::new();
    for (it, &moves) in items.iter().zip(moving.iter()).filter(|(it, _)| passing(it)) {
        let Some(package) = it.owner.clone() else { continue };
        let rank = (moves, it.last_used_ms);
        match last.iter_mut().find(|(of, ..)| *of == package) {
            Some(kept) if rank > kept.2 => *kept = (package, it.id.clone(), rank),
            Some(_) => {}
            None => last.push((package, it.id.clone(), rank)),
        }
    }
    let stays = |it: &Item| !passing(it) || it.owner.as_ref().is_none_or(|package| last.iter().any(|(of, id, _)| of == package && *id == it.id));
    (*items, *moving) = std::mem::take(items).into_iter().zip(std::mem::take(moving)).filter(|(it, _)| stays(it)).unzip();
    last.into_iter().map(|(package, id, _)| (package, id)).collect()
}

/// Keeps one passing session for each app that just reported one: the one it reported. Each live
/// channel or track would otherwise stay as something to continue. One pinned to the Stage stays.
fn forget_earlier_passing(state: &mut State, last: &[(String, String)]) {
    let pinned = &state.graph.layout.stage_pins;
    let earlier = |it: &&Item| last.iter().any(|(package, id)| it.owner.as_deref() == Some(package) && *id != it.id);
    let gone: Vec<String> = state.graph.items().filter(|it| it.kind == ItemKind::MediaSession && passing(it) && !pinned.contains(&it.id)).filter(earlier).map(|it| it.id.clone()).collect();
    forget_sessions(state, gone);
}

/// Takes sessions out of the store, the graph and what is remembered of their rows.
fn forget_sessions(state: &mut State, gone: Vec<String>) {
    if gone.is_empty() {
        return;
    }
    if let Err(e) = state.store.remove_items(&gone) {
        tracing::error!("could not remove sessions: {e}");
    }
    for id in gone {
        state.graph.remove(&id);
        state.stored_sessions.rows.remove(&id);
    }
}

/// What names a title in its session's id: its slug, or a hash of it when it has no letter or
/// digit to make one from.
fn session_key(title: &str) -> String {
    let key = slug(title);
    if key.is_empty() { blake3::hash(title.as_bytes()).to_hex()[..16].to_string() } else { key }
}

fn slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').chars().take(64).collect()
}

// ---------------------------------------------------------------------------

fn apply_usage(inner: &Inner, usage: Vec<AppUsage>) -> Result<(), lounge_store::StoreError> {
    let pairs: Vec<(String, i64)> = usage.into_iter().map(|u| (u.package, u.last_used_ms)).collect();
    let offset = inner.utc_offset_minutes.load(Ordering::Relaxed);
    let mut state = inner.state.lock();
    record_usage(&mut state, &pairs, offset);
    Ok(())
}

/// Remember when apps were used, in the store, the graph and the habits behind explanations.
fn record_usage(state: &mut State, usage: &[(String, i64)], utc_offset_minutes: i32) {
    if usage.is_empty() {
        return;
    }
    let counted = state.store.set_usage(usage, |ms| engine::local_hour(ms, utc_offset_minutes)).unwrap_or_else(|e| {
        tracing::error!("could not store app usage: {e}");
        Vec::new()
    });
    for (pkg, ms) in usage {
        state.graph.set_usage(pkg, *ms);
    }
    for (pkg, hour) in counted {
        state.habits.entry(pkg).or_insert([0; 24])[hour as usize % 24] += 1;
    }
}

/// Move apps' last use on without counting a new sitting.
fn extend_usage(state: &mut State, usage: &[(String, i64)]) {
    let due = state.stored_sessions.usage_due(usage);
    if !due.is_empty()
        && let Err(e) = state.store.touch_usage(&due)
    {
        tracing::error!("could not store app usage: {e}");
        state.stored_sessions.forget();
    }
    for (pkg, ms) in usage {
        state.graph.set_usage(pkg, *ms);
    }
}

/// How far ahead of the clock a noted time may be and still be taken as it stands, and how far
/// the clock may stray from the time gone by and still be the same clock.
const AHEAD_SLACK_MS: i64 = 60_000;
/// How long the clock stays behind noted times before they are the ones taken to be wrong. A TV
/// that starts without the time reads its firmware's date until the network gives it the day.
const AHEAD_WAIT_MS: i64 = 60 * 60_000;

/// Looks for app uses and channel openings noted at a time still to come, which a clock that
/// was ahead and has been put right leaves behind. Once the clock has kept step behind them for
/// [`AHEAD_WAIT_MS`] of `elapsed`, the time since the TV started, they are moved back to end
/// where it was first found behind them. Returns whether any moved.
pub(crate) fn settle_times_ahead(state: &mut State, now: i64, elapsed: i64) -> bool {
    // A clock that cannot be right yet puts nothing in doubt.
    if now < crate::kids::WRITTEN_MS {
        state.ahead_since = None;
        return false;
    }
    let ahead_of = now + AHEAD_SLACK_MS;
    match state.store.newest_time_after(ahead_of) {
        Ok(Some(_)) => {}
        Ok(None) => {
            state.ahead_since = None;
            return false;
        }
        Err(e) => {
            tracing::debug!("could not look for times ahead of the clock: {e}");
            return false;
        }
    }
    // A clock that was set meanwhile is another clock, and the wait starts again with it.
    let in_step = |(read, at): &(i64, i64)| elapsed >= *at && (now - (read + (elapsed - at))).abs() <= AHEAD_SLACK_MS;
    let (since, at) = *state.ahead_since.insert(state.ahead_since.filter(in_step).unwrap_or((now, elapsed)));
    if elapsed - at < AHEAD_WAIT_MS {
        return false;
    }
    state.ahead_since = None;
    match state.store.pull_back_times(ahead_of, since) {
        Ok(moved) => {
            tracing::info!("{} app uses and {} channel openings noted while the clock was ahead were moved back", moved.apps.len(), moved.channels.len());
            for (package, at) in &moved.apps {
                state.graph.put_usage(package, *at);
            }
            for (id, at) in &moved.channels {
                state.graph.set_opened(id, *at);
            }
            // An app that plays through the move has its use written again from where it stands.
            state.stored_sessions.forget();
            !moved.apps.is_empty() || !moved.channels.is_empty()
        }
        Err(e) => {
            tracing::error!("could not move back times noted while the clock was ahead: {e}");
            false
        }
    }
}

/// Logs a store write that failed. The graph is updated either way, so a store that cannot be
/// written does not keep what arrived off the home; the next write that works catches it up.
fn stored(what: &str, result: Result<(), lounge_store::StoreError>) {
    if let Err(e) = result {
        tracing::error!("could not store {what}: {e}");
    }
}

fn apply_command(inner: &Inner, cmd: LayoutCommand) -> Result<(), lounge_store::StoreError> {
    let mut state = inner.state.lock();
    let hidden_before = crate::plugins::hidden_rows_of_all(&state);
    match cmd {
        // A plugin whose item it is hears of what changed, for its service to know too.
        LayoutCommand::HideItem { id } => {
            if state.graph.hide(&id) {
                crate::plugins::tell(inner, &state, &id, Deed::Hidden);
            }
        }
        LayoutCommand::UnhideItem { id } => {
            if state.graph.unhide(&id) {
                crate::plugins::tell(inner, &state, &id, Deed::Shown);
            }
        }
        LayoutCommand::MuteProvider { provider } => state.graph.mute_provider(&provider),
        LayoutCommand::UnmuteProvider { provider } => state.graph.unmute_provider(&provider),
        LayoutCommand::MarkWatched { id } => {
            for marked in state.graph.mark_watched(&id) {
                crate::plugins::tell(inner, &state, &marked, Deed::Watched);
            }
        }
        LayoutCommand::UnmarkWatched { id } => {
            for unmarked in state.graph.unmark_watched(&id) {
                crate::plugins::tell(inner, &state, &unmarked, Deed::Unwatched);
            }
        }
        LayoutCommand::PinApp { package } => state.graph.pin_app(&package),
        LayoutCommand::UnpinApp { package } => state.graph.unpin_app(&package),
        LayoutCommand::MoveApp { package, to_index } => state.graph.move_app(&package, to_index as usize),
        LayoutCommand::PinToStage { id } => {
            let pins = &mut state.graph.layout.stage_pins;
            if !pins.contains(&id) {
                // The Stage shows no more pins than it has places, so a new one replaces the oldest.
                if pins.len() >= crate::engine::STAGE_CAP {
                    pins.remove(0);
                }
                pins.push(id);
            }
        }
        LayoutCommand::UnpinFromStage { id } => state.graph.layout.stage_pins.retain(|p| p != &id),
        LayoutCommand::SetRowOrder { row_ids } => state.graph.set_row_order(row_ids),
        LayoutCommand::ShowRow { row_id } => state.graph.set_row_shown(&row_id, true),
        LayoutCommand::HideRow { row_id } => state.graph.set_row_shown(&row_id, false),
        LayoutCommand::MoveRow { row_id, to_index } => {
            let order = crate::engine::moved_row_order(&state, &row_id, to_index as usize);
            state.graph.set_row_order(order);
        }
        LayoutCommand::SetRecentApps { count } => state.graph.layout.recent_apps = count.min(60),
        LayoutCommand::SetAppsOnly { on } => state.graph.layout.apps_only = on,
        LayoutCommand::SetStageShown { on } => {
            // The TV says this at every start, so one that changes nothing writes nothing.
            if state.graph.layout.stage_off != on {
                return Ok(());
            }
            state.graph.layout.stage_off = !on;
        }
        LayoutCommand::SetTvControlsShown { on } => {
            // Said at every start too, like the Stage.
            if state.graph.layout.tv_controls_off != on {
                return Ok(());
            }
            state.graph.layout.tv_controls_off = !on;
        }
        LayoutCommand::CreateGroup { name, package } => state.graph.create_group(&name, package.as_deref()),
        LayoutCommand::RenameGroup { group_id, name } => state.graph.rename_group(&group_id, &name),
        LayoutCommand::RenameApp { package, name } => state.graph.rename_app(&package, name.as_deref()),
        LayoutCommand::DeleteGroup { group_id } => state.graph.delete_group(&group_id),
        LayoutCommand::AddToGroup { group_id, package } => state.graph.add_to_group(&group_id, &package),
        LayoutCommand::RemoveFromGroup { group_id, package } => state.graph.remove_from_group(&group_id, &package),
        LayoutCommand::MoveInGroup { group_id, package, to_index } => state.graph.move_in_group(&group_id, &package, to_index as usize),
        LayoutCommand::ResetLayout => state.graph.reset_layout(),
        LayoutCommand::DismissNotice { id } => {
            if id == crate::engine::NOTICE_LITE {
                crate::engine::answer_lite_offer(&mut state);
            } else if id.starts_with(crate::backups::NOTICE) {
                crate::backups::put_right(&mut state);
            }
            state.graph.layout.dismissed_notices.insert(id);
        }
        LayoutCommand::EnableChannel { channel_id } => {
            state.graph.layout.enabled_channels.insert(channel_id);
            // Its programmes had no pictures while the row was off; a pass prepares them now.
            want_program_art(inner, &mut state);
        }
        LayoutCommand::DisableChannel { channel_id } => {
            state.graph.layout.enabled_channels.remove(&channel_id);
        }
    }
    state.graph.layout.normalise();
    let layout = state.graph.layout.clone();
    let saved = state.store.save_layout(&layout);
    // A plugin that reads its hidden rows refreshes, so what it moves between rows comes back.
    let changed = crate::plugins::hidden_rows_changed(&state, &hidden_before);
    drop(state);
    for plugin in changed {
        inner.plugins.rows_hidden_or_shown(&plugin);
    }
    saved
}

/// Build and publish the snapshot, and store it when `persist`. Returns when what is airing next
/// changes, if anything does.
fn rebuild(inner: &Inner, utc_offset_minutes: i32, persist: bool) -> Option<i64> {
    let started = std::time::Instant::now();
    let clock = crate::kids::Clock::of(inner);
    let (snapshot, next_change) = {
        let mut state = inner.state.lock();
        state.revision += 1;
        // A code reported forgotten ends Kids mode once its day is up.
        crate::kids::expire(&mut state, &clock);
        let plugin_icon = |id: &str| crate::plugins::icon_of(&inner.plugins, &state.graph, id, &state.plugins.iter().find(|p| p.id == id)?.manifest.for_apps);
        let snapshot = engine::build_with(&state, &inner.config, utc_offset_minutes, &plugin_icon);
        let snapshot = if state.kids.on { crate::kids::home(snapshot, &state, &clock) } else { snapshot };
        inner.tell.kids(snapshot.kids);
        (snapshot, state.graph.next_airing_change(now_ms()))
    };
    inner
        .last_build_micros
        .store(started.elapsed().as_micros() as u64, Ordering::Relaxed);
    // A rebuild that changed nothing the screen shows costs nothing further: no persist, no
    // listener, no recomposition. Revision and time stamp are not part of "what the screen shows".
    let news = {
        let prev = inner.snapshot.read();
        if prev.revision == 0 {
            News::Other
        } else if same_on_screen(&prev, &snapshot) {
            News::None
        } else if same_but_bars(&prev, &snapshot) {
            News::Bars
        } else {
            News::Other
        }
    };
    if news == News::None {
        return next_change;
    }
    // Kept whole, pictures included, since a screensaver started with the app reads it first.
    // The stored copy is only the first frame after a restart, so bars alone are not written.
    if persist && news == News::Other {
        match serde_json::to_string(&snapshot) {
            Ok(json) => {
                if let Err(e) = inner.state.lock().store.save_snapshot(snapshot.revision, &json) {
                    tracing::warn!("persist snapshot: {e}");
                }
            }
            Err(e) => tracing::warn!("serialise snapshot: {e}"),
        }
    }
    let listeners = {
        let listeners = inner.listeners.lock();
        *inner.snapshot.write() = snapshot.clone();
        listeners.clone()
    };
    for l in listeners {
        l.on_snapshot(snapshot.clone());
    }
    if let Some(c) = inner.companion.lock().as_ref() {
        c.notify();
    }
    next_change
}

/// What a rebuild changed of what the screen shows.
#[derive(PartialEq)]
enum News {
    None,
    /// Only how far progress bars have got.
    Bars,
    Other,
}

/// A plugin's reading for beside the clock as it is kept: trimmed, on one line and short enough
/// to sit there, or none.
pub(crate) fn clock_reading(text: &str) -> Option<String> {
    let text = text.trim();
    let fits = !text.is_empty() && text.chars().count() <= BESIDE_CLOCK_CHARS && !text.chars().any(char::is_control);
    fits.then(|| text.to_string())
}

/// Whether two snapshots show the same, allowing for playback that moved on as expected: the shell
/// reports a session at every change while it plays, and the chip already runs the position on
/// from its time stamp, so only a jump, a pause or a change of what plays is news.
fn same_on_screen(prev: &HomeSnapshot, next: &HomeSnapshot) -> bool {
    same_with(prev, next, false)
}

/// Whether two snapshots show the same but for how far their progress bars have got and the
/// time left that is written beside them.
fn same_but_bars(prev: &HomeSnapshot, next: &HomeSnapshot) -> bool {
    same_with(prev, next, true)
}

/// With `any_bar`, two bars are the same wherever they have got to.
fn same_with(prev: &HomeSnapshot, next: &HomeSnapshot, any_bar: bool) -> bool {
    prev.kids == next.kids
        && prev.kids_rest == next.kids_rest
        && same_ending(prev.kids_ending.as_ref(), next.kids_ending.as_ref())
        && same_tiles(&prev.stage.strip, &next.stage.strip, any_bar)
        && same_by(&prev.stage.spotlights, &next.stage.spotlights, |a, b| same_spotlight(a, b, any_bar))
        && same_by(&prev.rows, &next.rows, |a, b| same_row(a, b, any_bar))
        && same_by(&prev.hidden_rows, &next.hidden_rows, |a, b| same_row(a, b, any_bar))
        && same_tiles(&prev.all_apps, &next.all_apps, any_bar)
        && same_playing(prev.now_playing.as_ref(), next.now_playing.as_ref())
        && prev.wallpapers == next.wallpapers
        && prev.beside_clock == next.beside_clock
}

/// The end of Kids mode's time moves by the moment it is counted at, which is no news.
fn same_ending(a: Option<&crate::KidsEnding>, b: Option<&crate::KidsEnding>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.bedtime == b.bedtime && (a.at_ms - b.at_ms).abs() < 30_000,
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Every field is named, so one added later has to be weighed here.
fn same_spotlight(a: &StageSpotlight, b: &StageSpotlight, any_bar: bool) -> bool {
    let StageSpotlight {
        id,
        kind,
        category,
        title,
        lines,
        progress,
        artwork_path,
        backdrop_path,
        icon_path,
        light_argb,
        primary,
        secondary,
        explanation,
        framed,
        art_aspect,
        glow_argb,
        focal_y,
        source,
        source_icon_path,
    } = a;
    // Under a title with a bar, the last line says how much is left of it.
    let same_lines = match (lines.split_last(), b.lines.split_last()) {
        (Some((_, was)), Some((_, is))) if any_bar && progress.is_some() => was == is,
        _ => *lines == b.lines,
    };
    same_bar(*progress, b.progress, any_bar)
        && same_lines
        && *id == b.id
        && *kind == b.kind
        && *category == b.category
        && *title == b.title
        && *artwork_path == b.artwork_path
        && *backdrop_path == b.backdrop_path
        && *icon_path == b.icon_path
        && *light_argb == b.light_argb
        && *primary == b.primary
        && *secondary == b.secondary
        && *explanation == b.explanation
        && *framed == b.framed
        && *art_aspect == b.art_aspect
        && *glow_argb == b.glow_argb
        && *focal_y == b.focal_y
        && *source == b.source
        && *source_icon_path == b.source_icon_path
}

fn same_row(a: &Row, b: &Row, any_bar: bool) -> bool {
    let Row { id, title, kind, size, badge, tiles, note } = a;
    *id == b.id && *title == b.title && *kind == b.kind && *size == b.size && *badge == b.badge && *note == b.note && same_tiles(tiles, &b.tiles, any_bar)
}

fn same_by<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
}

fn same_tiles(a: &[Tile], b: &[Tile], any_bar: bool) -> bool {
    same_by(a, b, |a, b| {
        // A subtitle that is the time left moves on with the bar.
        let left = |t: &Tile| t.progress.is_some() && t.time_left.is_some() && t.subtitle == t.time_left;
        same_bar(a.progress, b.progress, any_bar)
            && a.id == b.id
            && a.kind == b.kind
            && a.title == b.title
            && (a.subtitle == b.subtitle || (any_bar && left(a) && left(b)))
            && a.artwork_path == b.artwork_path
            && a.icon_path == b.icon_path
            && a.light_argb == b.light_argb
            && a.badge == b.badge
            && a.action == b.action
            && a.pinned == b.pinned
            && a.stage_pinned == b.stage_pinned
            && a.borrowed_art == b.borrowed_art
            && a.art_title == b.art_title
            && a.opened_rank == b.opened_rank
            && a.installed_rank == b.installed_rank
            && a.provider == b.provider
            && a.provider_name == b.provider_name
            && a.hidden == b.hidden
            && a.glyph == b.glyph
            && a.on == b.on
            && a.more == b.more
            && a.wrap_title == b.wrap_title
    })
}

/// Whether two bars count as the same: wherever they have got to with `any_bar`, and otherwise
/// when they would draw the same.
fn same_bar(a: Option<f32>, b: Option<f32>, any_bar: bool) -> bool {
    if any_bar { a.is_some() == b.is_some() } else { near(a, b) }
}

/// Progress bars within a hundredth of each other draw the same.
fn near(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() < 0.01,
        (None, None) => true,
        _ => false,
    }
}

/// The same session, with its position within two seconds of where the last report would put it
/// by now.
fn same_playing(prev: Option<&NowPlaying>, next: Option<&NowPlaying>) -> bool {
    let (Some(a), Some(b)) = (prev, next) else { return prev.is_none() && next.is_none() };
    let NowPlaying { package, app_label, title, subtitle, art_path, light_argb, duration_ms, position_ms, status, can_pause, can_play, can_skip_next, can_skip_previous, updated_ms, can_seek, up_next } =
        a;
    let same_but_place = *package == b.package
        && *app_label == b.app_label
        && *title == b.title
        && *subtitle == b.subtitle
        && *art_path == b.art_path
        && *light_argb == b.light_argb
        && *duration_ms == b.duration_ms
        && *status == b.status
        && *can_pause == b.can_pause
        && *can_play == b.can_play
        && *can_skip_next == b.can_skip_next
        && *can_skip_previous == b.can_skip_previous
        && *can_seek == b.can_seek
        && *up_next == b.up_next;
    if !same_but_place {
        return false;
    }
    match (*position_ms, b.position_ms) {
        (Some(pa), Some(pb)) => {
            let expected = if *status == PlaybackStatus::Playing { pa + (b.updated_ms - updated_ms) } else { pa };
            (pb - expected).abs() <= 2_000
        }
        (None, None) => true,
        _ => false,
    }
}

/// Delete prepared pictures no item uses and that have not been written for a day, forget the
/// store's memory of them, and drop art folders of plugins that are gone.
fn housekeeping(inner: &Inner) {
    let started = Instant::now();
    let (art_dir, used, installed) = {
        let state = inner.state.lock();
        let used: HashSet<PathBuf> = state.graph.items().flat_map(|it| artwork_paths(&it.artwork)).map(PathBuf::from).collect();
        let installed: Vec<String> = state.plugins.iter().map(|p| p.id.clone()).collect();
        (state.art_dir.clone(), used, installed)
    };
    let cutoff = std::time::SystemTime::now() - ART_KEEP;
    let mut removed = 0usize;
    if let Ok(entries) = std::fs::read_dir(&art_dir) {
        for e in entries.flatten() {
            let path = e.path();
            if used.contains(&path) {
                continue;
            }
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cutoff);
            if old && std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    // A damaged page among the stored pictures, or in their index, would have them prepared
    // again at every pass. They are a cache, so they start afresh.
    let rows = {
        let state = inner.state.lock();
        match state.store.mend_artwork() {
            Ok(true) => tracing::error!("the stored pictures were damaged and start afresh"),
            Ok(false) => {}
            Err(e) => tracing::warn!("the stored pictures are damaged and could not be started afresh ({e})"),
        }
        state.store.artwork_rows().unwrap_or_default()
    };
    let forget: Vec<String> = rows
        .into_iter()
        .filter(|(key, json)| lost(key, json))
        .map(|(key, _)| key)
        .collect();
    if !forget.is_empty()
        && let Err(e) = inner.state.lock().store.artwork_forget(&forget)
    {
        tracing::warn!("forget artwork: {e}");
    }
    inner.plugins.prune_orphan_art(&installed);
    tracing::info!("housekeeping: {removed} pictures and {} records removed in {} ms", forget.len(), started.elapsed().as_millis());
}

fn artwork_paths(a: &Artwork) -> impl Iterator<Item = &String> {
    [&a.poster, &a.landscape, &a.hero, &a.backdrop, &a.logo, &a.wallpaper].into_iter().flatten()
}

/// Whether a stored picture's record has lost the file it was made from or the picture made.
fn lost(key: &str, json: &str) -> bool {
    let source_gone = key.rsplit_once('#').is_none_or(|(src, _)| !Path::new(src).exists());
    let output_gone = serde_json::from_str::<Prepared>(json).is_ok_and(|p| !lounge_artwork::is_made(Path::new(&p.path)));
    source_gone || output_gone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_that_changes_is_a_change_to_the_home() {
        let note = |text: &str| crate::ClockNote { text: text.into(), icon_path: None, glyph: None, spoken: text.into() };
        let with = |reading: Option<crate::ClockNote>| HomeSnapshot { beside_clock: reading, ..HomeSnapshot::empty() };
        assert!(same_on_screen(&with(Some(note("18°C"))), &with(Some(note("18°C")))));
        assert!(!same_on_screen(&with(Some(note("18°C"))), &with(Some(note("19°C")))));
        assert!(!same_but_bars(&with(Some(note("18°C"))), &with(None)));
    }

    #[test]
    fn a_reading_for_beside_the_clock_is_short_and_on_one_line() {
        assert_eq!(clock_reading(" 18°C "), Some("18°C".into()));
        assert_eq!(clock_reading("\u{2212}12°F"), Some("\u{2212}12°F".into()));
        // Characters count, not bytes.
        assert_eq!(clock_reading("零下十二摄氏度左右吧"), Some("零下十二摄氏度左右吧".into()));
        assert_eq!(clock_reading("1013 hPa now"), Some("1013 hPa now".into()));
        for unfit in ["", "   ", "1013 hPa here", "18°C\nrain", "a\tb"] {
            assert_eq!(clock_reading(unfit), None, "{unfit:?}");
        }
    }

    #[test]
    fn a_record_is_lost_with_its_source_or_with_the_picture_made() {
        let dir = tempfile::tempdir().unwrap();
        let (source, made) = (dir.path().join("cover.jpg"), dir.path().join("made.jpg"));
        std::fs::write(&source, b"source").unwrap();
        std::fs::write(&made, b"made").unwrap();
        let key = format!("{}#poster", source.display());
        let json = serde_json::json!({ "path": made, "width": 2, "height": 3, "palette": { "dominant": 0, "vibrant": null, "muted": null } }).to_string();
        assert!(serde_json::from_str::<Prepared>(&json).is_ok());
        assert!(!lost(&key, &json));
        // A picture left empty by a power cut is as good as gone.
        std::fs::write(&made, b"").unwrap();
        assert!(lost(&key, &json));
        std::fs::remove_file(&made).unwrap();
        assert!(lost(&key, &json));
        std::fs::write(&made, b"made").unwrap();
        std::fs::remove_file(&source).unwrap();
        assert!(lost(&key, &json));
    }

    #[test]
    fn slug_is_stable_and_safe() {
        assert_eq!(slug("The Bear: S2 E4 — \"Honeydew\""), "the-bear-s2-e4-honeydew");
        assert_eq!(slug("   "), "");
    }

    #[test]
    fn a_session_that_plays_on_is_written_once_a_minute() {
        // A song of 200 seconds, so each second is half a hundredth of it.
        let item = |place_ms: i64, at: i64| {
            let mut it = Item::content("session:music.app:heat", ItemKind::MediaSession, "sessions", "Heat", DeepLink::None);
            it.duration_ms = Some(200_000);
            it.progress = Some(place_ms as f32 / 200_000.0);
            it.last_used_ms = Some(at);
            it.added_ms = Some(at);
            it
        };
        let mut stored = StoredSessions::default();
        let t0 = 1_000_000;
        assert_eq!(stored.due(&[item(20_000, t0)], &[true], t0).len(), 1);
        for second in 1..60 {
            assert!(stored.due(&[item(20_000 + second * 1_000, t0 + second * 1_000)], &[true], t0 + second * 1_000).is_empty(), "{second}");
        }
        assert_eq!(stored.due(&[item(80_000, t0 + 60_000)], &[true], t0 + 60_000).len(), 1);
        // A jump is written at once, and so is a pause wherever it lands.
        assert_eq!(stored.due(&[item(150_000, t0 + 62_000)], &[true], t0 + 62_000).len(), 1);
        assert_eq!(stored.due(&[item(151_000, t0 + 63_000)], &[false], t0 + 63_000).len(), 1);
        assert!(stored.due(&[item(151_000, t0 + 63_000)], &[false], t0 + 69_000).is_empty());
        // A session that went away is written when it comes back.
        assert!(stored.due(&[], &[], t0 + 71_000).is_empty());
        assert_eq!(stored.due(&[item(151_000, t0 + 63_000)], &[false], t0 + 72_000).len(), 1);
        // One that goes away while its row is behind leaves its last report to be written.
        assert_eq!(stored.due(&[item(151_000, t0 + 80_000)], &[true], t0 + 80_000).len(), 1);
        assert!(stored.due(&[item(155_000, t0 + 84_000)], &[true], t0 + 84_000).is_empty());
        let last = stored.due(&[], &[], t0 + 85_000);
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].last_used_ms, Some(t0 + 84_000));
        assert!(stored.due(&[], &[], t0 + 86_000).is_empty());
    }

    #[test]
    fn an_app_s_last_use_is_written_once_a_minute_while_it_plays() {
        let mut stored = StoredSessions::default();
        let at = |ms: i64| vec![("film.app".to_string(), ms)];
        assert_eq!(stored.usage_due(&at(0)), at(0));
        assert!(stored.usage_due(&at(30_000)).is_empty());
        assert_eq!(stored.usage_due(&at(60_000)), at(60_000));
        assert!(stored.usage_due(&[]).is_empty());
        assert_eq!(stored.usage_due(&at(61_000)), at(61_000));
    }

    #[test]
    fn titles_of_symbols_alone_get_ids_of_their_own() {
        assert_eq!(session_key("The Bear"), "the-bear");
        assert_eq!(session_key("???"), session_key("???"));
        assert_ne!(session_key("???"), session_key("♪"));
        assert!(!session_key("…").is_empty());
    }

    #[test]
    fn a_channel_s_logo_is_its_picture_when_it_is_a_tile_s_shape() {
        let cut = |path: &str, src: (u32, u32)| {
            Some(Prepared { path: path.into(), width: 0, height: 0, palette: lounge_graph::color::Palette { dominant: 0, vibrant: None, muted: None }, src_width: src.0, src_height: src.1, focal_y: 0.5, glow: Vec::new() })
        };
        let dressed = |src: (u32, u32)| {
            let mut it = Item::content("chan:1", ItemKind::Channel, "tvprovider", "Nosey", DeepLink::None);
            dress_content(&mut it, &ItemArt { logo: Some(0), card: Some(1), ..Default::default() }, &[cut("/art/x-logo.jpg", src), cut("/art/x-land.jpg", src)]);
            (it.artwork.landscape, it.artwork.logo)
        };
        // A 16:9 card fills the tile, whatever size it came in above a small one.
        for card in [(1920, 1080), (1280, 720), (500, 280), (300, 168), (1256, 592)] {
            assert_eq!(dressed(card), (Some("/art/x-land.jpg".into()), Some("/art/x-logo.jpg".into())), "{card:?}");
        }
        // A square mark, a long wordmark and a picture too small to fill a tile stay logos.
        for mark in [(512, 512), (600, 200), (160, 90), (200, 300)] {
            assert_eq!(dressed(mark), (None, Some("/art/x-logo.jpg".into())), "{mark:?}");
        }
        // A picture of the channel's own comes first.
        let mut it = Item::content("chan:1", ItemKind::Channel, "tvprovider", "Nosey", DeepLink::None);
        dress_content(&mut it, &ItemArt { landscape: Some(0), card: Some(1), ..Default::default() }, &[cut("/art/own-land.jpg", (1280, 720)), cut("/art/x-land.jpg", (1280, 720))]);
        assert_eq!(it.artwork.landscape.as_deref(), Some("/art/own-land.jpg"));
    }

    #[test]
    fn a_wide_picture_s_backdrop_is_answered_once_and_still_made_when_always_wanted() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("wide.png");
        image::RgbaImage::from_pixel(320, 180, image::Rgba([90, 40, 20, 255])).save(&src).unwrap();
        let src = src.to_string_lossy().into_owned();
        let mut state = crate::engine::tests::state(lounge_graph::Graph::default(), Vec::new());
        state.art_dir = dir.path().join("art");
        let state = Mutex::new(state);
        // With no sources to decode, anything that missed is left in the rest.
        let run = |styles: &[Style], sources: usize| {
            let mut plan = ArtPlan::new();
            for &style in styles {
                plan.want(Some(&src), style);
            }
            plan.run(&state, sources)
        };
        let done = run(&[Style::Landscape, Style::BackdropIfFramed], 6);
        assert!(done.results[0].is_some() && done.results[1].is_none() && !done.stalled);
        let done = run(&[Style::BackdropIfFramed], 0);
        assert!(done.rest.is_empty() && done.results[0].is_none(), "a wide picture was cut again for a backdrop it does not draw");

        let done = run(&[Style::Backdrop], 0);
        assert_eq!(done.rest.len(), 1, "the remembered answer stood for a style that always wants the picture");
        let made = run(&[Style::Backdrop], 6).results[0].clone().expect("the backdrop");
        assert_eq!(run(&[Style::BackdropIfFramed], 0).results[0], Some(made));
    }

    #[test]
    fn a_next_episode_is_up_next_not_continued() {
        let item = |position_ms, progress| lounge_plugin_api::Item { kind: PluginItemKind::Resume, position_ms, progress, ..Default::default() };
        assert_eq!(home_kind(&item(None, None)), Some(ItemKind::Program));
        assert_eq!(home_kind(&item(Some(60_000), None)), Some(ItemKind::Resume));
        assert_eq!(home_kind(&item(None, Some(0.4))), Some(ItemKind::Resume));
        assert_eq!(home_kind(&lounge_plugin_api::Item { kind: PluginItemKind::Screensaver, ..Default::default() }), None);
    }

    #[test]
    fn a_programme_in_a_row_without_an_action_is_a_tile_to_read() {
        let item = |kind, row: Option<&str>, channel: Option<&str>| lounge_plugin_api::Item { kind, row: row.map(Into::into), channel_id: channel.map(Into::into), ..Default::default() };
        assert_eq!(plugin_link("weather", &item(PluginItemKind::Program, Some("forecast"), None)), Some(DeepLink::None));
        // With no row it shows nowhere, and something to continue has to open.
        assert_eq!(plugin_link("weather", &item(PluginItemKind::Program, None, None)), None);
        assert_eq!(plugin_link("jellyfin", &item(PluginItemKind::Resume, Some("recent"), None)), None);
        assert_eq!(plugin_link("iptv", &item(PluginItemKind::Schedule, None, Some("abc.au"))), Some(DeepLink::None));
    }

    #[test]
    fn progress_needs_both_numbers() {
        assert_eq!(progress(Some(500), Some(1000)), Some(0.5));
        assert_eq!(progress(Some(500), None), None);
        assert_eq!(progress(Some(5000), Some(1000)), Some(1.0));
    }

    fn ready(id: &str, kind: PluginItemKind, row: Option<&str>, weight: i32, added_ms: i64, thumbnail: String) -> ReadyItem {
        ReadyItem {
            item: lounge_plugin_api::Item { id: id.into(), kind, title: id.into(), row: row.map(Into::into), weight, added_ms: Some(added_ms), ..Default::default() },
            poster: None,
            thumbnail: Some(thumbnail),
            logo: None,
        }
    }

    #[test]
    fn pictures_are_prepared_in_the_order_the_home_shows_them() {
        let item = |id: &str, kind, row, weight, added_ms| ready(id, kind, row, weight, added_ms, format!("/pictures/{id}.jpg"));
        let used = |mut r: ReadyItem, ms| {
            r.item.last_used_ms = Some(ms);
            r
        };
        // Listed by the plugin with what has no row first and what it continues last.
        let mut ready = vec![
            item("wallpaper", PluginItemKind::Wallpaper, None, 0, 0),
            item("guide", PluginItemKind::Schedule, None, 0, 0),
            item("ch0", PluginItemKind::Channel, None, 0, 0),
            used(item("ch1", PluginItemKind::Channel, None, 0, 0), 100),
        ];
        ready.extend((0..62).map(|n| item(&format!("film{n}"), PluginItemKind::Program, Some("films"), 0, 1_000 - n)));
        ready.push(item("show0", PluginItemKind::Program, Some("shows"), 0, 500));
        ready.push(item("show1", PluginItemKind::Program, Some("shows"), 5, 400));
        ready.push(item("next", PluginItemKind::Resume, None, 0, 0));
        ready.push(used(item("older", PluginItemKind::Resume, None, 0, 0), -5));
        let pins = vec!["plugin:films:film5".to_string()];
        let hidden = HashSet::from(["plugin:films:film1".to_string()]);

        let mut plan = ArtPlan::new();
        let wants: Vec<ItemArt> = ready.iter().map(|r| ItemArt { landscape: plan.want(r.thumbnail.as_deref(), Style::Landscape), ..Default::default() }).collect();
        for (w, rank) in wants.iter().zip(screen_ranks("films", &ready, &pins, &hidden, &HashMap::new(), &HashMap::new(), 0)) {
            plan.rank(w, rank);
        }
        let order: Vec<String> = plan.groups(&vec![true; ready.len()]).into_iter().map(|(src, _)| src.trim_start_matches("/pictures/").trim_end_matches(".jpg").to_string()).collect();

        // The Stage's first, then the first tiles of every row in turn: the channel watched last,
        // the heavier show, the older thing to continue.
        assert_eq!(order[..9], ["film5", "next", "ch1", "film0", "show1", "older", "ch0", "film2", "show0"]);
        // What no row shows comes after every row's tiles, then the screensaver's and the hidden.
        assert_eq!(order[order.len() - 4..], ["guide", "film61", "wallpaper", "film1"]);
        assert_eq!(order.iter().collect::<HashSet<_>>().len(), ready.len());
    }

    #[test]
    fn a_plugin_s_ingest_prepares_its_rows_before_its_screensaver() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        core.inner.state.lock().plugins.push(crate::plugins::PluginEntry {
            id: "films".into(),
            manifest: lounge_plugin_api::Manifest { id: "films".into(), name: "Films".into(), ..Default::default() },
            enabled: true,
        });
        let pictures = dir.path().join("pictures");
        std::fs::create_dir_all(&pictures).unwrap();
        let picture = |name: &str, n: u8| {
            let path = pictures.join(format!("{name}.png"));
            image::RgbaImage::from_pixel(64, 36, image::Rgba([40, 80, 20 * n, 255])).save(&path).unwrap();
            path.to_string_lossy().into_owned()
        };
        let one_pass = art_sources(&core.inner.state);
        let mut items = vec![ready("wallpaper", PluginItemKind::Wallpaper, None, 0, 0, picture("wallpaper", 0))];
        let films = one_pass as u8 + 2;
        items.extend((0..films).map(|n| ready(&format!("film{n}"), PluginItemKind::Program, Some("films"), 0, 1_000 - i64::from(n), picture(&format!("film{n}"), n + 1))));
        core.inner.enqueue_job(Job::PluginItems { plugin: "films".into(), items, rows: Vec::new(), began: Instant::now() });
        let started = Instant::now();
        while decoded_under(dir.path()).len() < usize::from(films) + 1 {
            assert!(started.elapsed() < Duration::from_secs(30), "{:?}", decoded_under(dir.path()));
            std::thread::sleep(Duration::from_millis(20));
        }
        let decoded = decoded_under(dir.path());
        assert!(decoded[..one_pass].iter().all(|src| src.contains("film")), "{decoded:?}");
        assert!(decoded.last().unwrap().contains("wallpaper"), "{decoded:?}");
    }

    /// Every source a pass decoded, in order, for all the tests running at once.
    pub(super) static DECODED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn decoded_under(dir: &Path) -> Vec<String> {
        let dir = dir.to_string_lossy();
        DECODED.lock().iter().filter(|src| src.starts_with(&*dir)).cloned().collect()
    }

    struct Quiet;

    impl crate::Platform for Quiet {
        fn launch_app(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn view_uri(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn switch_input(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn tune(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn control(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn open_app_info(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn media_command(&self, _: String, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn request_permission(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn play_stream(&self, _: String, _: String, _: Option<i64>, _: HashMap<String, String>, _: bool) -> Result<(), crate::PlatformError> { Ok(()) }
        fn send_key(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn type_text(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn preferences(&self) -> Result<HashMap<String, String>, crate::PlatformError> { Ok(Default::default()) }
        fn restore_preferences(&self, _: HashMap<String, String>) -> Result<(), crate::PlatformError> { Ok(()) }
        fn tv_controls(&self) -> Result<crate::TvControls, crate::PlatformError> { Ok(crate::TvControls::default()) }
        fn run_tv_control(&self, _: String) -> Result<(), crate::PlatformError> { Ok(()) }
        fn phone_view(&self, _: String) -> Result<String, crate::PlatformError> { Ok("{}".into()) }
        fn zone_clock(&self, _: String, _: i64, _: i64) -> Result<Option<crate::ZoneClock>, crate::PlatformError> { Ok(None) }
    }

    fn open(dir: &Path) -> Arc<crate::Core> {
        let config = crate::CoreConfig {
            data_dir: dir.join("data").to_string_lossy().into_owned(),
            cache_dir: dir.join("cache").to_string_lossy().into_owned(),
            tier: crate::DeviceTier::B,
            utc_offset_minutes: 0,
            has_tv_controls: false,
            device_name: "TV".into(),
            screen_width: 1920,
            screen_height: 1080,
        };
        crate::Core::open(config, Arc::new(Quiet)).unwrap()
    }

    /// `count` apps with an icon each and as many programmes to continue with a thumbnail each,
    /// so the apps and the TV provider each leave a backlog of pictures.
    fn ingest_pictures(core: &crate::Core, dir: &Path, count: u8) {
        let pictures = dir.join("pictures");
        std::fs::create_dir_all(&pictures).unwrap();
        let picture = |name: String, width: u32, n: u8| {
            let path = pictures.join(name);
            image::RgbaImage::from_pixel(width, 36, image::Rgba([40, 80, 3 * n, 255])).save(&path).unwrap();
            Some(path.to_string_lossy().into_owned())
        };
        let apps = (0..count)
            .map(|n| AppRecord {
                package: format!("app{n}.tv"),
                activity: format!("app{n}.tv.Main"),
                label: format!("App {n}"),
                banner_path: None,
                icon_path: picture(format!("icon{n}.png"), 36, n),
                last_used_ms: None,
                installed_ms: 1,
                is_game: false,
                is_leanback: true,
            })
            .collect();
        let programs = (0..count)
            .map(|n| ProgramRecord {
                id: format!("film{n}"),
                kind: ProgramKind::WatchNext,
                package: "films.tv".into(),
                title: format!("Film {n}"),
                subtitle: None,
                season: None,
                episode: None,
                watch_next_type: WatchNextType::Continue,
                position_ms: Some(60_000),
                duration_ms: Some(600_000),
                engaged_ms: Some(now_ms() - i64::from(n)),
                poster_path: None,
                poster_is_portrait: false,
                thumbnail_path: picture(format!("film{n}.png"), 64, n),
                logo_path: None,
                intent_uri: Some(format!("intent://films.tv/{n}")),
                channel_id: None,
                channel_name: None,
                channel_number: None,
                input_id: None,
                start_ms: None,
                end_ms: None,
                weight: 0,
                year: None,
                genres: Vec::new(),
                summary: None,
            })
            .collect();
        core.ingest_apps(apps);
        core.ingest_programs(programs);
    }

    /// Three apps on a TV whose clock reads `now`: one used a week ago, and one used while the
    /// clock read a year ahead, an hour before a channel was opened.
    fn used_while_ahead(now: i64) -> State {
        let day = 86_400_000;
        let mut graph = lounge_graph::Graph::default();
        graph.replace_source("apps", ["old.tv", "ahead.tv", "today.tv"].map(|package| Item::app(package, "Main", package)).into());
        let mut state = engine::tests::state(graph, Vec::new());
        record_usage(&mut state, &[("old.tv".into(), now - 7 * day), ("ahead.tv".into(), now + 365 * day)], 0);
        let at = state.graph.note_opened("plugin:tv:channel:1", now + 365 * day + 3_600_000);
        state.store.set_channel_opened("plugin:tv:channel:1", at).unwrap();
        state
    }

    /// The apps that have been used, the last used first.
    fn by_last_use(state: &State) -> Vec<String> {
        let mut apps: Vec<&Item> = state.graph.every_app().into_iter().filter(|app| app.last_used_ms.is_some()).collect();
        lounge_graph::rank::by_recency_then_title(&mut apps);
        apps.iter().map(|app| app.id.clone()).collect()
    }

    #[test]
    fn what_was_used_while_the_clock_was_ahead_gives_way_once_the_clock_has_stayed_right() {
        let (minute, now) = (60_000, crate::kids::WRITTEN_MS + 30 * 86_400_000);
        // The TV has been on for a day. The clock and the time since it started go on together.
        let up = 86_400_000;
        let mut state = used_while_ahead(now);
        // The app used ahead was playing then, and plays on.
        extend_usage(&mut state, &[("ahead.tv".into(), now + 365 * 86_400_000)]);
        // The clock has been put right. Nothing moves at once, and an app used now is still second.
        assert!(!settle_times_ahead(&mut state, now, up));
        record_usage(&mut state, &[("today.tv".into(), now + minute)], 0);
        assert!(!settle_times_ahead(&mut state, now + 59 * minute, up + 59 * minute));
        assert_eq!(by_last_use(&state), ["app:ahead.tv", "app:today.tv", "app:old.tv"]);
        assert_eq!(state.graph.opened_ms("plugin:tv:channel:1"), Some(now + 365 * 86_400_000 + 3_600_000));
        // After an hour behind them, the times ahead are the ones taken to be wrong.
        assert!(settle_times_ahead(&mut state, now + 61 * minute, up + 61 * minute));
        assert_eq!(by_last_use(&state), ["app:today.tv", "app:ahead.tv", "app:old.tv"]);
        let stored = |state: &State| {
            let mut stored = state.store.load_usage().unwrap();
            stored.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
            stored
        };
        assert_eq!(stored(&state), [("today.tv".to_string(), now + minute), ("ahead.tv".to_string(), now - 1 - 3_600_000), ("old.tv".to_string(), now - 7 * 86_400_000)]);
        // The channel was opened last, so it lands just before the clock was found behind, and the app an hour before it.
        assert_eq!((state.graph.opened_ms("plugin:tv:channel:1"), state.store.load_channels_opened().unwrap()), (Some(now - 1), vec![("plugin:tv:channel:1".to_string(), now - 1)]));
        // What plays on through the move is written from where it stands now.
        extend_usage(&mut state, &[("ahead.tv".into(), now + 62 * minute)]);
        assert_eq!(stored(&state)[0], ("ahead.tv".to_string(), now + 62 * minute));
        // An app used again counts as a sitting, which a time ahead of it held off.
        let before = state.habits.get("ahead.tv").map_or(0, |hours| hours.iter().sum::<u32>());
        record_usage(&mut state, &[("ahead.tv".into(), now + 90 * minute)], 0);
        assert_eq!(state.habits["ahead.tv"].iter().sum::<u32>(), before + 1);
        assert_eq!(by_last_use(&state)[0], "app:ahead.tv");
        assert!(!settle_times_ahead(&mut state, now + 3 * 60 * minute, up + 3 * 60 * minute));
    }

    #[test]
    fn a_clock_that_is_behind_for_a_while_or_right_moves_nothing() {
        let (minute, day, now) = (60_000, 86_400_000, crate::kids::WRITTEN_MS + 400 * 86_400_000);
        let stored = |state: &State| {
            let mut usage = state.store.load_usage().unwrap();
            usage.sort();
            (usage, state.store.load_channels_opened().unwrap())
        };
        // A TV that starts without the time reads a day long past until the network gives it today's.
        let mut state = used_while_ahead(now - 366 * day);
        let before = stored(&state);
        for (clock, up) in [(now - 200 * day, 0), (now - 200 * day + 40 * minute, 40 * minute), (now, 41 * minute), (now + 3 * 60 * minute, 4 * 60 * minute)] {
            assert!(!settle_times_ahead(&mut state, clock, up));
        }
        assert_eq!((stored(&state), state.ahead_since), (before.clone(), None));
        // A clock that goes back again starts the wait again.
        for (clock, up) in [(now - 200 * day, 0), (now - 200 * day + 50 * minute, 50 * minute), (now - 300 * day, 51 * minute), (now - 300 * day + 50 * minute, 101 * minute)] {
            assert!(!settle_times_ahead(&mut state, clock, up));
        }
        assert_eq!((stored(&state), state.ahead_since), (before.clone(), Some((now - 300 * day, 51 * minute))));
        // A clock that has not been set at all puts nothing in doubt, however long it runs.
        for (clock, up) in [(0, 0), (2 * 60 * minute, 2 * 60 * minute), (crate::kids::WRITTEN_MS - 1, 3 * 60 * minute)] {
            assert!(!settle_times_ahead(&mut state, clock, up));
        }
        assert_eq!((stored(&state), state.ahead_since), (before, None));
    }

    #[test]
    fn the_hour_starts_again_when_the_clock_is_set_and_is_not_counted_by_the_clock() {
        let (minute, day, now) = (60_000, 86_400_000, crate::kids::WRITTEN_MS + 400 * 86_400_000);
        // An app noted a year ahead, on a TV that starts on its firmware's date and gets the day a minute later.
        let mut state = used_while_ahead(now);
        assert!(!settle_times_ahead(&mut state, now - 180 * day, 0));
        record_usage(&mut state, &[("today.tv".into(), now + minute)], 0);
        assert!(!settle_times_ahead(&mut state, now + minute, minute));
        assert_eq!((by_last_use(&state)[0].as_str(), state.ahead_since), ("app:ahead.tv", Some((now + minute, minute))));
        // The hour is counted from the day the network gave, by the time the TV has been on.
        assert!(!settle_times_ahead(&mut state, now + 60 * minute, 60 * minute));
        assert!(settle_times_ahead(&mut state, now + 62 * minute, 62 * minute));
        // What was noted ahead lands before the use noted since, and after the one a week old.
        assert_eq!(by_last_use(&state), ["app:today.tv", "app:ahead.tv", "app:old.tv"]);
        let at = |package: &str| state.store.load_usage().unwrap().into_iter().find(|(p, _)| p == package).unwrap().1;
        assert!(now - 7 * day < at("ahead.tv") && at("ahead.tv") <= now + minute);
        drop(state);

        // A clock that runs without the TV's time going by, as one set forward does, is not waited out.
        let mut state = used_while_ahead(now);
        assert!(!settle_times_ahead(&mut state, now, 0));
        assert!(!settle_times_ahead(&mut state, now + 2 * 60 * minute, 5 * minute));
        assert_eq!(state.ahead_since, Some((now + 2 * 60 * minute, 5 * minute)));
        // Neither is a wait that the time the TV has been on says is over while the clock stood still.
        assert!(!settle_times_ahead(&mut state, now + 2 * 60 * minute, 90 * minute));
        assert_eq!(state.ahead_since, Some((now + 2 * 60 * minute, 90 * minute)));
    }

    #[test]
    fn the_worker_looks_for_times_ahead_of_the_clock() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        // An app was noted a year ahead before this start.
        let mut store = lounge_store::Store::open(&data.join(crate::DB_FILE)).unwrap();
        store.touch_usage(&[("ahead.tv".to_string(), now_ms() + 365 * 86_400_000)]).unwrap();
        drop(store);
        let core = open(dir.path());
        let started = Instant::now();
        while core.inner.state.lock().ahead_since.is_none() {
            assert!(started.elapsed() < Duration::from_secs(30), "the times ahead were never looked for");
            std::thread::sleep(Duration::from_millis(20));
        }
        // Found, and left for the hour to pass.
        assert_eq!(core.inner.state.lock().store.load_usage().unwrap().len(), 1);
        assert!(core.inner.state.lock().store.newest_time_after(now_ms() + 86_400_000).unwrap().is_some());
    }

    /// A home with a row of apps, things to continue on the Stage and something playing.
    fn busy_home() -> HomeSnapshot {
        let mut graph = lounge_graph::Graph::default();
        graph.replace_source("apps", (0..40).map(|n| Item::app(&format!("app{n}.tv"), "Main", &format!("App {n}"))).collect());
        let films = (0..8).map(|n| {
            let mut it = Item::content(&format!("film{n}"), ItemKind::Resume, "tvprovider", &format!("Film {n}"), DeepLink::ViewUri(format!("app://film{n}")));
            it.owner = Some("app0.tv".into());
            it.last_used_ms = Some(now_ms() - 60_000 * (n + 1));
            it.progress = Some(0.1);
            it.subtitle = Some(format!("Part {n}"));
            it
        });
        graph.replace_source("tvprovider", films.collect());
        let mut state = engine::tests::state(graph, Vec::new());
        state.now_playing = Some(NowPlaying {
            package: "music.app".into(),
            app_label: "Music".into(),
            title: "Heat".into(),
            subtitle: Some("Ember".into()),
            art_path: None,
            light_argb: 0,
            duration_ms: Some(200_000),
            position_ms: Some(10_000),
            status: PlaybackStatus::Playing,
            can_pause: true,
            can_play: true,
            can_skip_next: false,
            can_skip_previous: false,
            updated_ms: 1_000,
            can_seek: false,
            up_next: Vec::new(),
        });
        let config = crate::CoreConfig { data_dir: String::new(), cache_dir: String::new(), tier: crate::DeviceTier::B, utc_offset_minutes: 0, has_tv_controls: false, device_name: "TV".into(), screen_width: 1920, screen_height: 1080 };
        engine::build_with(&state, &config, 0, &|_| None)
    }

    #[test]
    fn two_homes_are_compared_without_copying_either() {
        let prev = busy_home();
        assert!(!prev.rows.is_empty() && !prev.stage.spotlights.is_empty() && !prev.all_apps.is_empty());
        let next = prev.clone();
        let (same, times, _) = crate::counted::taken(|| same_on_screen(&prev, &next));
        assert!(same);
        assert_eq!(times, 0, "comparing took memory");
        // A home that differs only at its end is read to that end, and that copies nothing either.
        let mut renamed = prev.clone();
        renamed.all_apps.last_mut().unwrap().title.push('!');
        let (same, times, _) = crate::counted::taken(|| same_on_screen(&prev, &renamed) || same_but_bars(&prev, &renamed));
        assert!(!same);
        assert_eq!(times, 0, "comparing took memory");
    }

    #[test]
    fn what_differs_between_two_homes_is_news_and_a_bar_that_moved_on_is_not() {
        let prev = busy_home();
        let changed = |change: &dyn Fn(&mut HomeSnapshot)| {
            let mut next = prev.clone();
            change(&mut next);
            (same_on_screen(&prev, &next), same_but_bars(&prev, &next))
        };
        assert_eq!(changed(&|_| ()), (true, true));
        assert_eq!(changed(&|s| s.rows[0].title.push('!')), (false, false));
        assert_eq!(changed(&|s| s.rows[0].note = Some("Offline".into())), (false, false));
        assert_eq!(changed(&|s| s.rows[0].tiles[0].title.push('!')), (false, false));
        assert_eq!(changed(&|s| s.stage.spotlights[0].title.push('!')), (false, false));
        assert_eq!(changed(&|s| s.stage.spotlights[0].explanation = Some("Because".into())), (false, false));
        assert_eq!(changed(&|s| s.stage.spotlights[0].secondary = Some(crate::StageAction { label: "More".into(), action: "more".into() })), (false, false));
        assert_eq!(changed(&|s| s.stage.spotlights[0].glow_argb.push(1)), (false, false));
        assert_eq!(changed(&|s| s.now_playing.as_mut().unwrap().title.push('!')), (false, false));
        assert_eq!(changed(&|s| s.now_playing.as_mut().unwrap().can_seek = true), (false, false));
        assert_eq!(changed(&|s| s.now_playing.as_mut().unwrap().up_next.push("Next song".into())), (false, false));
        assert_eq!(changed(&|s| s.now_playing.as_mut().unwrap().can_skip_next = true), (false, false));
        assert_eq!(changed(&|s| s.now_playing.as_mut().unwrap().can_play = false), (false, false));
        // Playback an expected second further on is the same picture.
        let moved_on = |s: &mut HomeSnapshot| {
            let playing = s.now_playing.as_mut().unwrap();
            (playing.position_ms, playing.updated_ms) = (Some(11_000), 2_000);
        };
        assert_eq!(changed(&moved_on), (true, true));
        assert_eq!(changed(&|s| s.now_playing.as_mut().unwrap().position_ms = Some(90_000)), (false, false));
        // A bar that has moved is news of bars alone, with the line that says how much is left.
        let spot = prev.stage.spotlights.iter().position(|s| s.progress.is_some() && !s.lines.is_empty()).expect("a spotlight with a bar");
        let bar = |s: &mut HomeSnapshot| {
            s.stage.spotlights[spot].progress = Some(0.5);
            *s.stage.spotlights[spot].lines.last_mut().unwrap() = "50 min left".into();
        };
        assert_eq!(changed(&bar), (false, true));
        // Any line above it is news of its own.
        if prev.stage.spotlights[spot].lines.len() > 1 {
            assert_eq!(changed(&|s| s.stage.spotlights[spot].lines[0].push('!')), (false, false));
        }
    }

    /// Hands each snapshot the worker publishes to the test and holds the worker until the test
    /// lets it go, so the test reads the pictures prepared at that moment.
    struct Gate {
        seen: std::sync::mpsc::Sender<HomeSnapshot>,
        go: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl crate::SnapshotListener for Gate {
        fn on_snapshot(&self, s: HomeSnapshot) {
            if std::thread::current().name() == Some("lounge-core") && self.seen.send(s).is_ok() {
                let _ = self.go.lock().recv();
            }
        }
    }

    /// A core whose worker is held at the snapshot it last published.
    struct Gated {
        go: std::sync::mpsc::Sender<()>,
        snapshots: std::sync::mpsc::Receiver<HomeSnapshot>,
        core: Arc<crate::Core>,
        dir: tempfile::TempDir,
    }

    impl Gated {
        /// Opens a core and holds it at a snapshot, so whatever is sent next arrives together.
        fn open() -> Gated {
            let dir = tempfile::tempdir().unwrap();
            let core = open(dir.path());
            let (seen, snapshots) = std::sync::mpsc::channel();
            let (go, wait) = std::sync::mpsc::channel();
            core.add_listener(Arc::new(Gate { seen, go: Mutex::new(wait) }));
            let held = AppRecord { package: "held.tv".into(), activity: "held.tv.Main".into(), label: "Held".into(), banner_path: None, icon_path: None, last_used_ms: None, installed_ms: 1, is_game: false, is_leanback: true };
            core.ingest_apps(vec![held]);
            let g = Gated { go, snapshots, core, dir };
            let mut s = g.snapshots.recv_timeout(Duration::from_secs(30)).expect("a snapshot");
            while !s.all_apps.iter().any(|t| t.id == "app:held.tv") {
                s = g.next();
            }
            g
        }

        /// Lets the worker go on to its next snapshot.
        fn next(&self) -> HomeSnapshot {
            self.go.send(()).unwrap();
            self.snapshots.recv_timeout(Duration::from_secs(30)).expect("a snapshot")
        }

        fn decoded(&self) -> usize {
            decoded_under(self.dir.path()).len()
        }
    }

    #[test]
    fn a_command_is_shown_before_the_next_pass_of_pictures_once_in_a_row() {
        let g = Gated::open();
        ingest_pictures(&g.core, g.dir.path(), 40);
        let one_pass = art_sources(&g.core.inner.state);
        g.next();
        let pinned = |s: &HomeSnapshot, n: u8| s.all_apps.iter().any(|t| t.id == format!("app:app{n}.tv") && t.stage_pinned);
        // A pass is queued for each backlog. The first command is shown before any of them.
        let before = g.decoded();
        g.core.command(LayoutCommand::PinToStage { id: "app:app0.tv".into() });
        assert!(pinned(&g.next(), 0));
        assert_eq!(g.decoded(), before);
        // A second one straight after waits for one pass, so pictures are not held off.
        g.core.command(LayoutCommand::PinToStage { id: "app:app1.tv".into() });
        assert!(pinned(&g.next(), 1));
        assert_eq!(g.decoded(), before + one_pass);
    }

    #[test]
    fn pictures_are_published_once_a_round() {
        let g = Gated::open();
        let count = 24;
        ingest_pictures(&g.core, g.dir.path(), count);
        let one_pass = art_sources(&g.core.inner.state);
        g.next();
        let mut done = vec![g.decoded()];
        while *done.last().unwrap() < 2 * usize::from(count) {
            // Held past the time between publishes, so only the round decides.
            std::thread::sleep(ART_PUBLISH_EVERY + Duration::from_millis(100));
            g.next();
            done.push(g.decoded());
        }
        let steps: Vec<usize> = done.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps.iter().all(|&step| step == 2 * one_pass), "{done:?}");
    }

    #[test]
    fn pictures_that_cannot_be_written_stop_after_one_pass() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        let art = dir.path().join("cache").join("art");
        std::fs::create_dir_all(&art).unwrap();
        std::fs::set_permissions(&art, std::fs::Permissions::from_mode(0o555)).unwrap();
        // Whoever may write anywhere cannot be shown a folder that refuses.
        if std::fs::File::create(art.join("probe")).is_ok() {
            return;
        }
        let one_pass = art_sources(&core.inner.state);
        ingest_pictures(&core, dir.path(), 40);
        // The worker has come to rest once nothing waits and nothing more has been decoded for a while.
        let started = Instant::now();
        let (mut seen, mut quiet) = (0, Instant::now());
        while quiet.elapsed() < Duration::from_secs(1) {
            assert!(started.elapsed() < Duration::from_secs(60), "the worker never came to rest");
            let decoded = decoded_under(dir.path()).len();
            if decoded != seen || core.inner.queue_depth.load(Ordering::Relaxed) > 0 {
                (seen, quiet) = (decoded, Instant::now());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::set_permissions(&art, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Wide programmes need no backdrop, and noting that must not keep their backlog going.
        let films = decoded_under(dir.path()).iter().filter(|s| s.contains("film")).count();
        assert!(films <= one_pass, "{films} of 40 programmes decoded with nothing written, a pass being {one_pass}");
    }

    #[test]
    fn every_picture_waiting_is_prepared_once_and_shown() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        let count = 30;
        ingest_pictures(&core, dir.path(), count);
        let total = 2 * usize::from(count);
        let started = Instant::now();
        let pictured = |s: &HomeSnapshot| {
            let icons = s.all_apps.iter().filter(|t| t.icon_path.is_some()).count();
            let films = s.stage.strip.iter().chain(s.rows.iter().flat_map(|r| &r.tiles)).filter(|t| t.id.contains("film") && t.artwork_path.is_some()).count();
            icons + films
        };
        while pictured(&core.snapshot()) < total || core.inner.queue_depth.load(Ordering::Relaxed) > 0 {
            assert!(started.elapsed() < Duration::from_secs(60), "{} of {total} pictures shown", pictured(&core.snapshot()));
            std::thread::sleep(Duration::from_millis(20));
        }
        let decoded = decoded_under(dir.path());
        let once: HashSet<&String> = decoded.iter().collect();
        assert_eq!((decoded.len(), once.len()), (total, total));
        assert!(core.inner.state.lock().pending_art.backlogs.is_empty());
    }
}
