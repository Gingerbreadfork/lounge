//! The plugin threads and the jobs they answer: presses, sheets, searches and Ask AI.

use super::lanes::{in_turn, Lane};
use super::{CoreServices, DUE_EVERY, PluginEntry, PluginJob, PluginManager, Receivers, Running, clip_chars, configured, note_found_live, pass_word, push_log, refresh_after_presses, refresh_after_row_changes, refresh_what_is_due, run_refresh, schedule_pace, tell_in_turn};
use crate::Inner;
use lounge_plugin_api::{Action, ChatReply, ChatRequest, Kind, Sheet};
use lounge_plugins::host::kept_sheet;
use lounge_words::{mark, tr};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many plugins refresh at once, so one waiting on a server that is off does not hold up the rest.
const REFRESH_WORKERS: usize = 2;

/// How many sheets given to phones are remembered.
const PHONE_SHEETS_KEPT: usize = 8;

/// Where the store keeps the id of the plugin chosen to answer Ask AI. Unset, Ask AI is off.
pub(crate) const ASK_META: &str = "ask.plugin";

/// The plugin chosen to answer Ask AI, when it is on and has what it needs.
pub(crate) fn answerer(state: &crate::State) -> Option<PluginEntry> {
    let chosen = state.store.meta(ASK_META).ok().flatten().filter(|id| !id.is_empty())?;
    state
        .plugins
        .iter()
        .find(|p| p.id == chosen && p.enabled && p.manifest.kinds.contains(&Kind::Assistant))
        .filter(|p| configured(&p.manifest, &state.store.plugin_settings(&p.id).unwrap_or_default()))
        .cloned()
}

/// A request as an assistant that answers alone is given it: what the person and the assistant
/// said and the language, with Lounge's instructions, the TV's contents and the tools left out.
pub(super) fn words_only(request: ChatRequest) -> ChatRequest {
    use lounge_plugin_api::{ChatMessage, ChatRole};
    let messages = request
        .messages
        .into_iter()
        .filter(|m| matches!(m.role, ChatRole::User | ChatRole::Assistant) && !m.text.trim().is_empty())
        .map(|m| ChatMessage { role: m.role, text: m.text, ..Default::default() })
        .collect();
    ChatRequest { messages, tools: Vec::new(), language: request.language }
}

/// Starts the plugin threads. A few run refreshes, so one plugin waiting on its server does not
/// hold up the rest; one hands presses, sheets, searches and word of what was done to each
/// plugin's own threads; and one, once a minute, queues the refreshes that are due and lets idle
/// modules go.
pub(crate) fn spawn(inner: Arc<Inner>, jobs: Receivers, services: Arc<CoreServices>) {
    let _ = services.inner.set(Arc::downgrade(&inner));
    let answering = |name: &str, rx: crossbeam_channel::Receiver<PluginJob>| {
        let inner = Arc::clone(&inner);
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    crate::guarded("a plugin call", || answer(&inner, job));
                }
            })
            .expect("spawn a plugin thread");
    };
    answering("lounge-plugin-calls", jobs.calls);
    // A question given up on still waits out its model, so the next one has a thread to itself.
    for n in 0..CHAT_WORKERS {
        answering(&format!("lounge-plugin-chat-{n}"), jobs.chats.clone());
    }
    for n in 0..REFRESH_WORKERS {
        let (inner, asked, rest) = (Arc::clone(&inner), jobs.asked.clone(), jobs.refresh.clone());
        std::thread::Builder::new()
            .name(format!("lounge-plugin-refresh-{n}"))
            .spawn(crate::in_background(move || loop {
                let job = crossbeam_channel::select_biased! {
                    recv(asked) -> job => job,
                    recv(rest) -> job => job,
                };
                let Ok(job) = job else { break };
                crate::guarded("a plugin call", || answer(&inner, job));
            }))
            .expect("spawn a plugin refresh thread");
    }
    let weak = Arc::downgrade(&inner);
    let pressed = jobs.pressed;
    std::thread::Builder::new()
        .name("lounge-plugin-press".into())
        .spawn(move || refresh_after_presses(weak, pressed))
        .expect("spawn the plugin press thread");
    let weak = Arc::downgrade(&inner);
    let rows = jobs.rows;
    std::thread::Builder::new()
        .name("lounge-plugin-rows".into())
        .spawn(move || refresh_after_row_changes(weak, rows))
        .expect("spawn the plugin rows thread");
    let weak = Arc::downgrade(&inner);
    let wake = jobs.wake;
    std::thread::Builder::new()
        .name("lounge-plugins".into())
        .spawn(move || {
            let mut idle_checked = Instant::now();
            loop {
                let pace = weak.upgrade().map(|inner| schedule_pace(&inner)).unwrap_or(DUE_EVERY);
                if wake.recv_timeout(pace) == Err(crossbeam_channel::RecvTimeoutError::Disconnected) {
                    break;
                }
                let Some(inner) = weak.upgrade() else { break };
                crate::guarded("the plugin schedule", || {
                    refresh_what_is_due(&inner);
                    if idle_checked.elapsed() >= DUE_EVERY {
                        idle_checked = Instant::now();
                        inner.plugins.forget_idle_modules();
                    }
                });
            }
        })
        .expect("spawn the plugin schedule thread");
}

/// What a press says when its tile's plugin has been turned off or removed since the tile was drawn.
pub(crate) const NOT_RUNNING: &str = mark!("Its plugin is turned off or no longer installed. Turn the plugin on, then try again.");

/// How long a screen waits for a plugin to answer a press or describe a sheet. The phone page
/// waits a little longer, in `companion/src/lib/api.ts`.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(15);

/// How much of that wait is left, or `None` once the screen has stopped waiting.
fn wait_left(asked: Instant) -> Option<Duration> {
    ANSWER_WAIT.checked_sub(asked.elapsed()).filter(|left| !left.is_zero())
}

fn running(inner: &Inner, plugin: &str) -> Result<PluginEntry, String> {
    inner.state.lock().plugins.iter().find(|p| p.id == plugin && p.enabled).cloned().ok_or_else(|| tr(NOT_RUNNING))
}

/// How many turns with a model run at once.
const CHAT_WORKERS: usize = 2;
/// How long the screen waits on one turn with a model.
const CHAT_WAIT: Duration = Duration::from_secs(80);
const MODEL_SLOW: &str = mark!("The AI model took too long to answer. Try again in a moment.");
const NO_MODEL: &str = mark!("No AI model is set up. Turn on Ask AI in Settings and say which model to use.");

fn answer(inner: &Arc<Inner>, job: PluginJob) {
    match job {
        PluginJob::Chat { asked, .. } if asked.elapsed() >= CHAT_WAIT => {}
        PluginJob::Chat { request, reply, turn, .. } => {
            let entry = answerer(&inner.state.lock());
            // What the plugin says while it answers is kept until the turn ends, however it ends.
            let followed = inner.plugins.services.follow(turn);
            let result = match entry {
                Some(e) if e.manifest.answers_alone => inner.plugins.chat(&e, &words_only(request)),
                Some(e) => inner.plugins.chat(&e, &request),
                None => Err(tr(NO_MODEL)),
            };
            drop(followed);
            let _ = reply.send(result);
        }
        PluginJob::Refresh(id) => {
            if let Some(running) = Running::from_queue(&inner.plugins, &id) {
                if running.asked_for {
                    crate::at_normal_priority(|| run_refresh(inner, &id));
                } else {
                    run_refresh(inner, &id);
                }
            }
        }
        PluginJob::Told(plugin) => {
            // Each plugin is told on a thread of its own, so one that waits on its service
            // holds up no other. One already being told takes this word when it is done.
            if !inner.plugins.telling.lock().insert(plugin.clone()) {
                return;
            }
            let (own, named) = (Arc::clone(inner), plugin.clone());
            let started = std::thread::Builder::new().name("lounge-plugin-told".into()).spawn(crate::in_background(move || tell_in_turn(&own.plugins, &named, || pass_word(&own, &named))));
            if started.is_err() {
                inner.plugins.telling.lock().remove(&plugin);
                inner.plugins.forget_word(&plugin);
            }
        }
        PluginJob::Resolve { plugin, action, reply, asked } => in_turn(inner, Lane::Press, &plugin.clone(), move |inner| {
            let Some(left) = wait_left(asked) else { return };
            let result = running(inner, &plugin).and_then(|e| inner.plugins.resolve(&e, &action, left));
            // It did the work itself, so what its tiles say is out of date.
            if result.as_ref().is_ok_and(Action::did_the_work) {
                inner.plugins.refresh_after_press(&plugin);
            }
            let _ = reply.send(result);
        }),
        PluginJob::Sheet { plugin, id, reply, asked } => in_turn(inner, Lane::Sheet, &plugin.clone(), move |inner| {
            let Some(left) = wait_left(asked) else { return };
            let _ = reply.send(running(inner, &plugin).and_then(|e| inner.plugins.sheet(&e, &id, left)));
        }),
        PluginJob::Search { query, turn, reply } => {
            if turn.replaced() {
                return;
            }
            let entries: Vec<PluginEntry> = {
                let state = inner.state.lock();
                state
                    .plugins
                    .iter()
                    .filter(|p| p.enabled && p.manifest.kinds.contains(&Kind::Search))
                    .filter(|p| configured(&p.manifest, &state.store.plugin_settings(&p.id).unwrap_or_default()))
                    .cloned()
                    .collect()
            };
            for (place, entry) in entries.into_iter().enumerate() {
                let (query, turn, reply) = (query.clone(), turn.clone(), reply.clone());
                in_turn(inner, Lane::Search(turn.asker), &entry.id.clone(), move |inner| {
                    let asked = Instant::now();
                    let Some(group) = inner.plugins.search(place, &entry, &query, &turn) else { return };
                    note_found_live(inner, std::slice::from_ref(&group), asked);
                    let _ = reply.send(group);
                });
            }
        }
    }
}

impl PluginManager {
    /// What a press on one of a plugin's tiles comes to. Blocks while the plugin answers.
    pub fn press(&self, plugin: &str, action: &str) -> Result<Action, String> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.call(PluginJob::Resolve { plugin: plugin.to_string(), action: action.to_string(), reply: reply_tx, asked: Instant::now() })?;
        reply_rx.recv_timeout(ANSWER_WAIT).map_err(|_| self.slow_to_answer(plugin))?
    }

    /// What is said of a plugin that took too long over a press or a sheet, on the TV and the phone alike.
    fn slow_to_answer(&self, plugin: &str) -> String {
        let name = self.services.name_of(plugin).unwrap_or_else(|| plugin.to_string());
        // Translators: {plugin} is a plugin's name, such as Jellyfin.
        lounge_words::t!("{plugin} didn't answer in time. Try again in a moment.", plugin = name)
    }

    /// The sheet a plugin describes under `id`. Blocks while the plugin answers.
    pub fn read_sheet(&self, plugin: &str, id: &str) -> Result<Sheet, String> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.call(PluginJob::Sheet { plugin: plugin.to_string(), id: id.to_string(), reply: reply_tx, asked: Instant::now() })?;
        reply_rx.recv_timeout(ANSWER_WAIT).map_err(|_| self.slow_to_answer(plugin))?
    }

    /// One turn with the model the assistant plugin speaks to. Blocks while it answers. With
    /// a name for the turn, the words written so far can be read with [Self::said_in].
    pub fn ask_model(&self, request: ChatRequest, turn: Option<String>) -> Result<ChatReply, String> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.call(PluginJob::Chat { request, reply: reply_tx, asked: Instant::now(), turn })?;
        reply_rx.recv_timeout(CHAT_WAIT).map_err(|_| tr(MODEL_SLOW))?
    }

    /// The words the model has written so far in the running turn of that name, empty once it
    /// took them back.
    pub fn said_in(&self, turn: &str) -> Option<String> {
        self.services.said_in(turn)
    }

    /// Remembers a sheet as a phone was given it.
    pub fn note_phone_sheet(&self, plugin: &str, id: &str, sheet: crate::PluginSheet) {
        let key = (plugin.to_string(), id.to_string());
        let mut sheets = self.phone_sheets.lock();
        sheets.retain(|(k, _)| *k != key);
        sheets.push((key, sheet));
        if sheets.len() > PHONE_SHEETS_KEPT {
            sheets.remove(0);
        }
    }

    /// A sheet as a phone was last given it.
    pub fn phone_sheet(&self, plugin: &str, id: &str) -> Option<crate::PluginSheet> {
        self.phone_sheets.lock().iter().find(|((p, i), _)| p == plugin && i == id).map(|(_, sheet)| sheet.clone())
    }

    /// Queue a call to a plugin. A press never waits on a search, on a sheet that is slow to
    /// read, or on another plugin.
    pub fn call(&self, job: PluginJob) -> Result<(), String> {
        let tx = match job {
            PluginJob::Chat { .. } => &self.chat_tx,
            _ => &self.calls_tx,
        };
        tx.send(job).map_err(|_| "plugin thread is gone".to_string())
    }

    fn resolve(&self, entry: &PluginEntry, action: &str, within: Duration) -> Result<Action, String> {
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        let mut resolved = self.host.resolve_within(&plugin, action, within).map_err(|e| self.logs.cut(&entry.id, &e.to_string()))?;
        // What it says is shown as written, so it is cut down as an error is.
        resolved.say = resolved.say.as_deref().map(|say| clip_chars(&self.logs.cut(&entry.id, say.trim()), 200).to_string()).filter(|say| !say.is_empty());
        Ok(resolved)
    }

    fn chat(&self, entry: &PluginEntry, request: &ChatRequest) -> Result<ChatReply, String> {
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        self.host.chat(&plugin, request).map_err(|e| {
            let said = self.logs.cut(&entry.id, &e.to_string());
            push_log(&self.logs, &entry.id, 3, &format!("answering failed: {said}"));
            said
        })
    }

    fn sheet(&self, entry: &PluginEntry, id: &str, within: Duration) -> Result<Sheet, String> {
        let plugin = self.loaded(&entry.id, &entry.manifest)?;
        let (sheet, notes) = kept_sheet(self.host.sheet_within(&plugin, id, within).map_err(|e| self.logs.cut(&entry.id, &e.to_string()))?);
        for n in &notes {
            push_log(&self.logs, &entry.id, 2, n);
        }
        Ok(sheet)
    }
}
