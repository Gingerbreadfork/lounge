//! Runs plugin modules. Every call gets a fresh instance with a fuel budget, a memory and table
//! cap and a deadline, so a misbehaving plugin can burn its own budget and nothing else. Host
//! functions read and write the plugin's linear memory through its own `lg_alloc`.

use crate::api::{self, exports, imports, Action, ChatReply, ChatRequest, HttpRequest, HttpResponse, Item, Manifest, Outcome, RefreshContext, SearchQuery, Sheet, SheetRowKind, Told};
use crate::http::{Opened, Refusal};
use crate::{PluginError, Result};
use lounge_words::{mark, t};
use serde::de::{DeserializeOwned, Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wasmi::{Caller, Config, Engine, Extern, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc, TypedResumableCall, WasmParams, WasmResults};

/// What the host provides to plugins. Implemented by the core (storage) and by the test tool.
pub trait Services: Send + Sync {
    fn kv_get(&self, plugin: &str, key: &str) -> Option<Vec<u8>>;
    /// Stores `value` under `key`. Returns false, storing nothing, when `key` is new and the
    /// plugin already has `max_keys` keys.
    fn kv_set(&self, plugin: &str, key: &str, value: &[u8], max_keys: usize) -> bool;
    fn kv_delete(&self, plugin: &str, key: &str);
    fn secret(&self, plugin: &str, key: &str) -> Option<String>;
    fn setting(&self, plugin: &str, key: &str) -> Option<String>;
    fn log(&self, plugin: &str, level: i32, message: &str);
    /// Already checked against the manifest's allow list by the host.
    fn fetch(&self, plugin: &str, request: &HttpRequest) -> std::result::Result<HttpResponse, String>;
    /// As [Self::fetch], with a failure worded for people as well as for the plugin. A service
    /// that words its failures in English alone need not provide it.
    fn fetch_worded(&self, plugin: &str, request: &HttpRequest) -> std::result::Result<HttpResponse, Refusal> {
        self.fetch(plugin, request).map_err(Refusal::plain)
    }
    /// The answer to `request` with its body still to read, until `until` and of at most `most`
    /// bytes as the server sends them. Already checked against the manifest's allow list by the
    /// host. A service that only fetches whole answers says nothing.
    fn fetch_open(&self, _plugin: &str, _request: &HttpRequest, _until: Instant, _most: u64) -> Option<std::result::Result<Opened, Refusal>> {
        None
    }
    /// Bytes of chance from the system, or nothing when it has none to give. A service that
    /// must answer the same way every time gives its own.
    fn random(&self, _plugin: &str) -> Option<[u8; 32]> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).ok()?;
        Some(bytes)
    }
    /// How the clock of the time zone `zone` runs, or nothing for one not known. The host has
    /// checked that `zone` is shaped like a name of the time zone database.
    fn zone_clock(&self, _plugin: &str, _zone: &str) -> Option<api::ZoneClock> {
        None
    }
    /// Takes the words of the answer the plugin is writing, all of them so far. None takes
    /// them back. A service with nowhere to show them does nothing.
    fn said(&self, _plugin: &str, _words: &str) {}
}

thread_local! {
    static CALL_BEGAN: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// When the plugin call running on this thread began, or nothing outside one. A service can
/// tell by it a call that began before something changed from one that began after.
pub fn call_began() -> Option<Instant> {
    CALL_BEGAN.get()
}

/// Marks this thread as running a plugin call for as long as it is held.
struct InCall(Option<Instant>);

impl InCall {
    fn begin(at: Instant) -> InCall {
        InCall(CALL_BEGAN.replace(Some(at)))
    }
}

impl Drop for InCall {
    fn drop(&mut self) {
        CALL_BEGAN.set(self.0);
    }
}

/// Says when a call's answer is no longer wanted. The call then ends at its next host call or
/// its next slice of fuel.
pub type Stop = Arc<dyn Fn() -> bool + Send + Sync>;

/// The services `lg_manifest` gets: nothing to read and nowhere to write or fetch. The last
/// error it logs is kept, which is where a panic says what it was.
#[derive(Default)]
struct Silent {
    said: parking_lot::Mutex<Option<String>>,
}

impl Services for Silent {
    fn kv_get(&self, _: &str, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn kv_set(&self, _: &str, _: &str, _: &[u8], _: usize) -> bool {
        true
    }
    fn kv_delete(&self, _: &str, _: &str) {}
    fn secret(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn setting(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn log(&self, _: &str, level: i32, message: &str) {
        if level >= 3 {
            *self.said.lock() = Some(message.chars().take(300).collect());
        }
    }
    fn fetch(&self, _: &str, _: &HttpRequest) -> std::result::Result<HttpResponse, String> {
        Err("nothing may be fetched while the manifest is read".into())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub memory_bytes: usize,
    /// Most entries each of the module's tables may hold.
    pub table_elements: usize,
    pub fuel: u64,
    /// What every host call costs, on top of one unit per byte it moves, so a loop of host calls
    /// runs out of fuel like a loop of instructions.
    pub host_call_fuel: u64,
    /// Longest value a plugin may store under one key.
    pub kv_value_bytes: usize,
    pub kv_keys: usize,
    /// Most `kv_set` and `kv_delete` calls one invocation may make.
    pub kv_writes: u32,
    /// Most `fetch` calls one invocation may make, and the wall-clock budget they share;
    /// fuel meters instructions, this meters the time spent waiting on the network.
    pub max_fetches: u32,
    pub fetch_budget: Duration,
    /// Most time zones one invocation may ask after.
    pub zone_asks: u32,
    /// Most bytes one invocation may be handed of answers it reads in pieces.
    pub pieces_bytes: u64,
    /// Largest value a refresh may hand back.
    pub max_result_bytes: usize,
    /// Largest value any other export may hand back; a manifest, a search or an action is small.
    pub call_result_bytes: usize,
    /// Wall-clock limit for one refresh, and for any other call.
    pub refresh_time: Duration,
    pub call_time: Duration,
    /// Wall-clock limit for one turn with a model, which may think for a while.
    pub chat_time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            memory_bytes: 32 * 1024 * 1024,
            table_elements: 100_000,
            fuel: 20_000_000_000,
            host_call_fuel: 10_000,
            kv_value_bytes: 256 * 1024,
            kv_keys: 256,
            kv_writes: 1_000,
            max_fetches: 64,
            fetch_budget: Duration::from_secs(60),
            zone_asks: api::ZONE_ASKS,
            pieces_bytes: 128 * 1024 * 1024,
            max_result_bytes: 8 * 1024 * 1024,
            call_result_bytes: 256 * 1024,
            refresh_time: Duration::from_secs(180),
            call_time: Duration::from_secs(12),
            chat_time: Duration::from_secs(75),
        }
    }
}

/// Longest key, in bytes, for the key-value store, settings and secrets.
const MAX_KEY_BYTES: usize = 256;
/// Longest log line, in bytes; anything after it is dropped.
const MAX_LOG_BYTES: usize = 4096;
/// Most items read from one answer; the rest are counted but never built. Twice what the TV
/// keeps, so ids a plugin repeats rarely cost it an item.
pub const ITEMS_READ: usize = 4_000;
/// Most items the TV keeps from one refresh.
pub const MAX_ITEMS: usize = 2000;
/// Results the TV asks of each plugin per search.
pub const SEARCH_LIMIT: u32 = 12;
/// Hours of guide the TV asks a refresh for.
pub const WINDOW_HOURS: u32 = 12;
/// The largest picture a tile may show; a wallpaper may be larger.
pub const MAX_ARTWORK_BYTES: usize = 4 * 1024 * 1024;
/// The most an answer to `fetch` may come to as JSON. Ordinary escaping adds little to an 8 MB
/// body, but control characters grow six-fold, and such an answer is refused before it is built.
const MAX_ANSWER_BYTES: usize = 16 * 1024 * 1024;
/// Fuel is handed to a call this much at a time and the clock is read between slices, so a loop
/// that never calls the host still stops at its deadline. A slice is well under a second on a TV.
const FUEL_SLICE: u64 = 10_000_000;

pub struct LoadedPlugin {
    pub id: String,
    pub manifest: Manifest,
    module: Module,
    /// The module's own engine. An engine keeps what it compiled until it is dropped, so each
    /// plugin has one and letting the plugin go frees all of it.
    engine: Engine,
}

pub struct Host {
    config: Config,
    services: Arc<dyn Services>,
    limits: Limits,
}

struct State {
    plugin: String,
    manifest: Manifest,
    services: Arc<dyn Services>,
    limits: StoreLimits,
    kv_value_bytes: usize,
    kv_keys: usize,
    kv_writes_left: u32,
    /// Set once a write finds the store full, so the log says so once per call.
    kv_full: bool,
    host_call_fuel: u64,
    log_lines: u32,
    fetches_left: u32,
    /// How long the call may still spend waiting on its fetches.
    fetch_left: Duration,
    zone_asks_left: u32,
    /// The answer the call is reading in pieces, and how many bytes it may still be handed so.
    pieces: Option<pieces::Pieces>,
    pieces_left: u64,
    pieces_bytes: u64,
    /// Held once more by each thread of the call that is still reading an answer.
    pieces_reading: Arc<()>,
    deadline: Instant,
    /// Fuel not yet handed to the call.
    fuel_reserve: u64,
    /// Set while the host waits on the plugin's `lg_alloc`, which may not call back into the host.
    in_alloc: bool,
    stop: Option<Stop>,
    /// The fetches this call was refused, for saying them in the language in use should the
    /// plugin pass one on.
    refused: Vec<Refusal>,
}

impl State {
    fn stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(|stop| stop())
    }
}

impl Host {
    pub fn new(services: Arc<dyn Services>, limits: Limits) -> Host {
        let mut config = Config::default();
        config.consume_fuel(true);
        // A function is compiled on its first call. Fuel charged for compiling, landing on a nearly
        // spent slice, ends the call where it cannot resume, so compiling is free and running is not.
        config.fuel_cost(wasmi::CustomFuelCosts { bytes_copied_per_fuel: 64, fuel_per_bytes_translated: 0, fuel_per_bytes_validated: 0 });
        Host { config, services, limits }
    }

    /// The sizes a call's memory and tables may reach, with tables held to `table_elements`.
    fn store_limits(&self, table_elements: usize) -> StoreLimits {
        StoreLimitsBuilder::new()
            .memory_size(self.limits.memory_bytes)
            .memories(1)
            .table_elements(table_elements)
            .tables(4)
            .instances(1)
            .build()
    }

    /// Compile a module. Fails for anything that is not valid WebAssembly.
    pub fn load(&self, id: &str, manifest: Manifest, wasm: &[u8]) -> Result<LoadedPlugin> {
        let unrunnable = |cause: String| {
            self.services.log(id, api::LOG_ERROR, &format!("Loading the module failed: {cause}"));
            let said = match named(&manifest.name) {
                Some(name) => t!("{plugin} can't run on this version of Lounge. Ask its publisher for a version that can.", plugin = name),
                None => t!("The plugin can't run on this version of Lounge. Ask its publisher for a version that can."),
            };
            PluginError::Wasm { said, cause }
        };
        let engine = Engine::new(&self.config);
        let module = Module::new(&engine, wasm).map_err(|e| unrunnable(e.to_string()))?;
        for required in [exports::MEMORY, exports::ALLOC, exports::FREE, exports::MANIFEST, exports::REFRESH] {
            if module.get_export(required).is_none() {
                return Err(unrunnable(format!("module does not export {required}")));
            }
        }
        Ok(LoadedPlugin { id: id.to_string(), manifest, module, engine })
    }

    /// The manifest the module itself reports, for cross-checking with `manifest.json`. It runs
    /// before the plugin is trusted with anything, so it reaches neither the network nor storage.
    pub fn manifest_of(&self, plugin: &LoadedPlugin) -> Result<Manifest> {
        self.manifest_as(plugin)
    }

    /// That manifest as the module wrote it, with whatever this host does not know still in it.
    pub fn manifest_json_of(&self, plugin: &LoadedPlugin) -> Result<serde_json::Value> {
        self.manifest_as(plugin)
    }

    fn manifest_as<O: DeserializeOwned>(&self, plugin: &LoadedPlugin) -> Result<O> {
        let heard = Arc::new(Silent::default());
        let silent: Arc<dyn Services> = heard.clone();
        let called = self.call_json_with(&silent, plugin, exports::MANIFEST, None::<&()>, self.limits.call_time, self.limits.call_result_bytes, None);
        match called {
            Ok(Outcome::Ok(m)) => Ok(m),
            Ok(Outcome::Err(e)) => Err(PluginError::Failed(e)),
            Ok(Outcome::Ask(ask)) => Err(PluginError::Failed(ask.say)),
            // A call that stopped has said why in the error it logged, when it logged one.
            Err(PluginError::Trap { said, cause }) => Err(PluginError::Trap { said, cause: heard.said.lock().take().map_or(cause.clone(), |logged| format!("{cause}: {logged}")) }),
            Err(e) => Err(e),
        }
    }

    pub fn refresh(&self, plugin: &LoadedPlugin, ctx: &RefreshContext) -> Result<Vec<Item>> {
        self.refresh_counted(plugin, ctx).map(|(items, _)| items)
    }

    /// A refresh's items, the first [ITEMS_READ] of them, and how many it sent in all.
    pub fn refresh_counted(&self, plugin: &LoadedPlugin, ctx: &RefreshContext) -> Result<(Vec<Item>, usize)> {
        let listing: Listing = self.outcome(self.call_json(plugin, exports::REFRESH, Some(ctx), self.limits.refresh_time, self.limits.max_result_bytes)?)?;
        Ok((listing.items, listing.sent))
    }

    /// Whether the module answers `lg_search`.
    pub fn can_search(&self, plugin: &LoadedPlugin) -> bool {
        plugin.module.get_export(exports::SEARCH).is_some()
    }

    pub fn search(&self, plugin: &LoadedPlugin, query: &str, limit: u32) -> Result<Vec<Item>> {
        self.search_with(plugin, query, limit, None)
    }

    /// As [Self::search], ending early with [PluginError::Stopped] once `stop` says the answer is
    /// no longer wanted.
    pub fn search_until(&self, plugin: &LoadedPlugin, query: &str, limit: u32, stop: Stop) -> Result<Vec<Item>> {
        self.search_with(plugin, query, limit, Some(stop))
    }

    fn search_with(&self, plugin: &LoadedPlugin, query: &str, limit: u32, stop: Option<Stop>) -> Result<Vec<Item>> {
        if !self.can_search(plugin) {
            return Ok(Vec::new());
        }
        let q = SearchQuery { query: query.to_string(), limit };
        let answer = self.call_json_with(&self.services, plugin, exports::SEARCH, Some(&q), self.limits.call_time, self.limits.call_result_bytes, stop)?;
        let listing: Listing = self.outcome(answer)?;
        Ok(listing.items)
    }

    pub fn resolve(&self, plugin: &LoadedPlugin, action: &str) -> Result<Action> {
        self.resolve_within(plugin, action, self.limits.call_time)
    }

    /// As [Host::resolve], for a caller that waits no longer than `within`.
    pub fn resolve_within(&self, plugin: &LoadedPlugin, action: &str, within: Duration) -> Result<Action> {
        if plugin.module.get_export(exports::RESOLVE).is_none() {
            return Err(PluginError::Failed(match named(&plugin.manifest.name) {
                Some(name) => t!("{plugin} can't open that.", plugin = name),
                None => t!("The plugin can't open that."),
            }));
        }
        self.outcome(self.call_json(plugin, exports::RESOLVE, Some(&action.to_string()), within.min(self.limits.call_time), self.limits.call_result_bytes)?)
    }

    /// The sheet the plugin describes under `id`.
    pub fn sheet(&self, plugin: &LoadedPlugin, id: &str) -> Result<Sheet> {
        self.sheet_within(plugin, id, self.limits.call_time)
    }

    /// As [Host::sheet], for a caller that waits no longer than `within`.
    pub fn sheet_within(&self, plugin: &LoadedPlugin, id: &str, within: Duration) -> Result<Sheet> {
        if plugin.module.get_export(exports::SHEET).is_none() {
            return Err(PluginError::Failed(match named(&plugin.manifest.name) {
                Some(name) => t!("{plugin} has nothing more to show here.", plugin = name),
                None => t!("The plugin has nothing more to show here."),
            }));
        }
        self.outcome(self.call_json(plugin, exports::SHEET, Some(&id.to_string()), within.min(self.limits.call_time), self.limits.call_result_bytes)?)
    }

    /// Tells the plugin what the person did to some of its items, in the order it was done.
    /// Returns whether there was anyone to tell: a module without the export is not called.
    pub fn told(&self, plugin: &LoadedPlugin, told: &[Told]) -> Result<bool> {
        if plugin.module.get_export(exports::TOLD).is_none() {
            return Ok(false);
        }
        // Whatever it answers under "ok" is taken as done.
        self.outcome::<IgnoredAny>(self.call_json(plugin, exports::TOLD, Some(&told), self.limits.call_time, self.limits.call_result_bytes)?).map(|_| true)
    }

    /// One turn with the model an assistant plugin speaks to.
    pub fn chat(&self, plugin: &LoadedPlugin, request: &ChatRequest) -> Result<ChatReply> {
        if plugin.module.get_export(exports::CHAT).is_none() {
            return Err(PluginError::Failed(match named(&plugin.manifest.name) {
                Some(name) => t!("{plugin} can't answer questions.", plugin = name),
                None => t!("The plugin can't answer questions."),
            }));
        }
        self.outcome(self.call_json(plugin, exports::CHAT, Some(request), self.limits.chat_time, self.limits.call_result_bytes)?)
    }

    fn outcome<T>(&self, o: Outcome<T>) -> Result<T> {
        match o {
            Outcome::Ok(v) => Ok(v),
            Outcome::Err(e) => Err(PluginError::Failed(e)),
            Outcome::Ask(ask) => Err(PluginError::Asks(ask)),
        }
    }

    fn call_json<I: Serialize, O: DeserializeOwned>(&self, plugin: &LoadedPlugin, export: &str, input: Option<&I>, time: Duration, max_result: usize) -> Result<Outcome<O>> {
        self.call_json_with(&self.services, plugin, export, input, time, max_result, None)
    }

    /// Runs `export`. A call that does not finish becomes a sentence for the screens, and why it
    /// stopped goes to the plugin's log.
    fn call_json_with<I: Serialize, O: DeserializeOwned>(
        &self,
        services: &Arc<dyn Services>,
        plugin: &LoadedPlugin,
        export: &str,
        input: Option<&I>,
        time: Duration,
        max_result: usize,
        stop: Option<Stop>,
    ) -> Result<Outcome<O>> {
        self.run(services, plugin, export, input, time, max_result, stop).map_err(|cause| {
            if cause == NOT_WANTED {
                return PluginError::Stopped;
            }
            self.services.log(&plugin.id, api::LOG_ERROR, &format!("{} stopped: {cause}", call_name(export)));
            PluginError::Trap { said: stopped(&plugin.manifest.name, export), cause }
        })
    }

    /// The call itself; an error says why it stopped, for the log.
    fn run<I: Serialize, O: DeserializeOwned>(
        &self,
        services: &Arc<dyn Services>,
        plugin: &LoadedPlugin,
        export: &str,
        input: Option<&I>,
        time: Duration,
        max_result: usize,
        stop: Option<Stop>,
    ) -> std::result::Result<Outcome<O>, String> {
        let started = Instant::now();
        let _in_call = InCall::begin(started);
        let deadline = started + time;
        // The start function cannot be paused, so it runs on the first slice alone.
        let first_slice = self.limits.fuel.min(FUEL_SLICE);
        let state = State {
            plugin: plugin.id.clone(),
            manifest: plugin.manifest.clone(),
            services: Arc::clone(services),
            limits: self.store_limits(self.limits.table_elements),
            kv_value_bytes: self.limits.kv_value_bytes,
            kv_keys: self.limits.kv_keys,
            kv_writes_left: self.limits.kv_writes,
            kv_full: false,
            host_call_fuel: self.limits.host_call_fuel,
            log_lines: 0,
            fetches_left: self.limits.max_fetches,
            fetch_left: self.limits.fetch_budget,
            zone_asks_left: self.limits.zone_asks,
            pieces: None,
            pieces_left: self.limits.pieces_bytes,
            pieces_bytes: self.limits.pieces_bytes,
            pieces_reading: Arc::new(()),
            deadline,
            fuel_reserve: self.limits.fuel - first_slice,
            in_alloc: false,
            stop,
            refused: Vec::new(),
        };
        let mut store = Store::new(&plugin.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(first_slice).map_err(|e| e.to_string())?;

        let mut linker = Linker::<State>::new(&plugin.engine);
        link_host_functions(&mut linker).map_err(|e| e.to_string())?;
        let instance = linker.instantiate_and_start(&mut store, &plugin.module).map_err(|e| trap_cause(&e))?;
        // A `table.grow` that runs out of fuel resumes from the wrong instruction, so once the
        // plugin runs its tables keep their size and growing one answers -1, as the spec allows.
        store.data_mut().limits = self.store_limits(0);
        let memory = instance.get_memory(&store, exports::MEMORY).ok_or_else(|| "the module has no memory export".to_string())?;

        let packed = match input {
            Some(value) => {
                let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
                let alloc = instance.get_typed_func::<i32, i32>(&store, exports::ALLOC).map_err(|e| e.to_string())?;
                let ptr = call_metered(&mut store, &alloc, bytes.len() as i32, export, time)? as u32;
                memory.write(&mut store, ptr as usize, &bytes).map_err(|e| e.to_string())?;
                let f = instance.get_typed_func::<(i32, i32), i64>(&store, export).map_err(|e| e.to_string())?;
                call_metered(&mut store, &f, (ptr as i32, bytes.len() as i32), export, time)?
            }
            None => {
                let f = instance.get_typed_func::<(), i64>(&store, export).map_err(|e| e.to_string())?;
                call_metered(&mut store, &f, (), export, time)?
            }
        };
        if Instant::now() > deadline {
            return Err(past_limit(export, time));
        }
        let (ptr, len) = api::unpack(packed);
        if len == 0 {
            return Err(format!("{export} returned nothing"));
        }
        // The plugin names the range; it is checked against its memory before a byte is allocated.
        let end = (ptr as usize).checked_add(len as usize);
        if len as usize > max_result || end.is_none_or(|end| end > memory.data_size(&store)) {
            return Err(format!("{export} returned {len} bytes at {ptr}, outside its memory or over the limit"));
        }
        let mut out = vec![0u8; len as usize];
        memory.read(&store, ptr as usize, &mut out).map_err(|e| e.to_string())?;
        if let Ok(free) = instance.get_typed_func::<(i32, i32), ()>(&store, exports::FREE) {
            let _ = call_metered(&mut store, &free, (ptr as i32, len as i32), export, time);
        }
        let used = self.limits.fuel.saturating_sub(store.get_fuel().unwrap_or(0) + store.data().fuel_reserve);
        tracing::debug!("plugin {} {export}: {} fuel", plugin.id, used);
        let outcome = serde_json::from_slice(&out).map_err(|e| format!("{export} answered with JSON the host can't read: {e}"))?;
        Ok(in_words(outcome, &store.data().refused))
    }
}

/// A plugin's answer with each refused fetch it passes on said in the language in use.
fn in_words<O>(outcome: Outcome<O>, refused: &[Refusal]) -> Outcome<O> {
    let say = |text: String| refused.iter().fold(text, |text, refusal| refusal.spoken_in(&text));
    match outcome {
        Outcome::Err(e) => Outcome::Err(say(e)),
        Outcome::Ask(ask) => Outcome::Ask(api::Ask { say: say(ask.say), ..ask }),
        ok => ok,
    }
}

/// A list of items read up to [ITEMS_READ] entries, with a count of every entry sent.
struct Listing {
    items: Vec<Item>,
    sent: usize,
}

impl<'de> Deserialize<'de> for Listing {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Listing, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = Listing;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of items")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Listing, A::Error> {
                let mut items = Vec::new();
                let mut sent = 0;
                loop {
                    let more = if items.len() < ITEMS_READ {
                        seq.next_element::<Item>()?.map(|it| items.push(it)).is_some()
                    } else {
                        seq.next_element::<IgnoredAny>()?.is_some()
                    };
                    if !more {
                        return Ok(Listing { items, sent });
                    }
                    sent += 1;
                }
            }
        }
        d.deserialize_seq(Entries)
    }
}

/// A buffer that refuses to grow past `max`.
struct Bounded {
    buf: Vec<u8>,
    max: usize,
}

impl std::io::Write for Bounded {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.buf.len() + data.len() > self.max {
            return Err(std::io::Error::other("over the limit"));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A fetch answer as JSON for the plugin, or a short refusal when it would come to more than `max`.
fn encode_answer(response: &Outcome<HttpResponse>, max: usize) -> std::result::Result<Vec<u8>, serde_json::Error> {
    let mut out = Bounded { buf: Vec::new(), max };
    match serde_json::to_writer(&mut out, response) {
        Ok(()) => Ok(out.buf),
        // The SDK reads "body is larger than" as an answer too big for a plugin.
        Err(_) => serde_json::to_vec(&Outcome::<HttpResponse>::Err("the body is larger than a plugin may read once encoded".into())),
    }
}

/// The plugin's name for a sentence, when its manifest gives one.
fn named(name: &str) -> Option<&str> {
    Some(name.trim()).filter(|name| !name.is_empty())
}

/// What the screens say when a call to `export` did not finish. A failed refresh is tried again
/// within a few minutes.
fn stopped(name: &str, export: &str) -> String {
    match (named(name), export) {
        (Some(name), exports::REFRESH) => t!("{plugin} stopped partway through. It tries again in a few minutes.", plugin = name),
        (None, exports::REFRESH) => t!("The plugin stopped partway through. It tries again in a few minutes."),
        (Some(name), exports::RESOLVE) => t!("{plugin} stopped before it could open this. Try again in a moment.", plugin = name),
        (None, exports::RESOLVE) => t!("The plugin stopped before it could open this. Try again in a moment."),
        (Some(name), exports::SHEET) => t!("{plugin} stopped before it could show this. Try again in a moment.", plugin = name),
        (None, exports::SHEET) => t!("The plugin stopped before it could show this. Try again in a moment."),
        (Some(name), exports::CHAT) => t!("{plugin} stopped before it could answer. Try again in a moment.", plugin = name),
        (None, exports::CHAT) => t!("The plugin stopped before it could answer. Try again in a moment."),
        (Some(name), exports::MANIFEST) => t!("{plugin} stopped while Lounge was installing it. Ask its publisher for a version that works.", plugin = name),
        (None, exports::MANIFEST) => t!("The plugin stopped while Lounge was installing it. Ask its publisher for a version that works."),
        (Some(name), _) => t!("{plugin} stopped partway through.", plugin = name),
        (None, _) => t!("The plugin stopped partway through."),
    }
}

/// How the plugin's log names a call.
fn call_name(export: &str) -> &str {
    match export {
        exports::REFRESH => "Refresh",
        exports::SEARCH => "Search",
        exports::RESOLVE => "Opening a tile",
        exports::SHEET => "Reading a sheet",
        exports::CHAT => "Answering",
        exports::TOLD => "Passing on what was done",
        exports::MANIFEST => "Reading the manifest",
        other => other,
    }
}

const OUT_OF_FUEL: &str = "out of fuel: the plugin took too long";
/// Why a call ended once its [Stop] said so.
const NOT_WANTED: &str = "its answer was no longer wanted";

fn past_limit(export: &str, time: Duration) -> String {
    format!("{export} ran past its {} s limit", time.as_secs())
}

/// Runs `f` a slice of fuel at a time, stopping it once its deadline or its fuel is gone.
fn call_metered<P: WasmParams, R: WasmResults>(store: &mut Store<State>, f: &TypedFunc<P, R>, params: P, export: &str, time: Duration) -> std::result::Result<R, String> {
    let mut call = f.call_resumable(&mut *store, params).map_err(|e| trap_cause(&e))?;
    loop {
        call = match call {
            TypedResumableCall::Finished(results) => return Ok(results),
            TypedResumableCall::HostTrap(t) => return Err(trap_cause(t.host_error())),
            TypedResumableCall::OutOfFuel(paused) => {
                refuel(store, export, time)?;
                paused.resume(&mut *store).map_err(|e| trap_cause(&e))?
            }
        };
    }
}

/// Gives a paused call its next slice, unless its time or its fuel has run out.
fn refuel(store: &mut Store<State>, export: &str, time: Duration) -> std::result::Result<(), String> {
    if store.data().stopped() {
        return Err(NOT_WANTED.into());
    }
    if Instant::now() > store.data().deadline {
        return Err(past_limit(export, time));
    }
    let slice = store.data().fuel_reserve.min(FUEL_SLICE);
    if slice == 0 {
        return Err(OUT_OF_FUEL.into());
    }
    store.data_mut().fuel_reserve -= slice;
    let left = store.get_fuel().map_err(|e| e.to_string())?;
    store.set_fuel(left + slice).map_err(|e| e.to_string())
}

fn trap_cause(e: &wasmi::Error) -> String {
    match e.as_trap_code() {
        Some(wasmi::TrapCode::OutOfFuel) => OUT_OF_FUEL.into(),
        Some(code) => format!("it trapped: {code}"),
        None => e.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Host functions
// ---------------------------------------------------------------------------

fn memory_of(caller: &Caller<'_, State>) -> std::result::Result<Memory, wasmi::Error> {
    caller
        .get_export(exports::MEMORY)
        .and_then(Extern::into_memory)
        .ok_or_else(|| wasmi::Error::new("plugin has no memory export"))
}

/// The bookkeeping every host call starts with: no calls from inside `lg_alloc`, none past the
/// deadline, and fuel for the call and the bytes it moves.
fn enter(caller: &mut Caller<'_, State>, bytes: usize) -> std::result::Result<(), wasmi::Error> {
    let st = caller.data();
    if st.in_alloc {
        return Err(wasmi::Error::new("lg_alloc may not call host functions"));
    }
    if st.stopped() {
        return Err(wasmi::Error::new(NOT_WANTED));
    }
    if Instant::now() > st.deadline {
        return Err(wasmi::Error::new("the plugin ran past its time limit"));
    }
    let cost = st.host_call_fuel.saturating_add(bytes as u64);
    charge(caller, cost)
}

/// Takes `cost` fuel from the call and refills its slice from fuel not yet handed out, so a large
/// host call costs the same whichever slice it lands in. A host call's `lg_alloc` cannot be paused
/// for more fuel, so it starts on a full slice.
fn charge(caller: &mut Caller<'_, State>, cost: u64) -> std::result::Result<(), wasmi::Error> {
    let fuel = caller.get_fuel()?;
    let st = caller.data_mut();
    let Some(left) = (fuel + st.fuel_reserve).checked_sub(cost) else {
        return Err(wasmi::Error::from(wasmi::TrapCode::OutOfFuel));
    };
    let slice = left.min(FUEL_SLICE);
    st.fuel_reserve = left - slice;
    caller.set_fuel(slice)
}

fn read_guest(caller: &Caller<'_, State>, ptr: i32, len: i32) -> std::result::Result<Vec<u8>, wasmi::Error> {
    if len <= 0 {
        return Ok(Vec::new());
    }
    let mem = memory_of(caller)?;
    let mut buf = vec![0u8; len as usize];
    mem.read(caller, ptr as usize, &mut buf).map_err(|e| wasmi::Error::new(e.to_string()))?;
    Ok(buf)
}

/// A key for the key-value store, settings or secrets: whole, valid text, never cut short.
fn read_key(caller: &Caller<'_, State>, ptr: i32, len: i32) -> std::result::Result<String, wasmi::Error> {
    if len as usize > MAX_KEY_BYTES {
        return Err(wasmi::Error::new(format!("a key is longer than {MAX_KEY_BYTES} bytes")));
    }
    String::from_utf8(read_guest(caller, ptr, len)?).map_err(|_| wasmi::Error::new("plugin passed a key that is not valid UTF-8"))
}

/// Up to `max` bytes of text; a character the limit cuts through is dropped, not an error.
fn read_text(caller: &Caller<'_, State>, ptr: i32, len: i32, max: usize) -> std::result::Result<String, wasmi::Error> {
    let cut = len.max(0) as usize > max;
    let bytes = read_guest(caller, ptr, len.min(max as i32))?;
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(e) if cut && e.utf8_error().error_len().is_none() => {
            let valid = e.utf8_error().valid_up_to();
            let mut bytes = e.into_bytes();
            bytes.truncate(valid);
            Ok(String::from_utf8(bytes).unwrap_or_default())
        }
        Err(_) => Err(wasmi::Error::new("plugin passed invalid UTF-8")),
    }
}

/// Allocate in the plugin with its `lg_alloc`, copy `bytes` in and return the packed pointer.
fn write_guest(caller: &mut Caller<'_, State>, bytes: &[u8]) -> std::result::Result<i64, wasmi::Error> {
    if bytes.is_empty() {
        return Ok(0);
    }
    let alloc = caller
        .get_export(exports::ALLOC)
        .and_then(Extern::into_func)
        .ok_or_else(|| wasmi::Error::new("plugin has no lg_alloc"))?
        .typed::<i32, i32>(&*caller)?;
    caller.data_mut().in_alloc = true;
    let ptr = alloc.call(&mut *caller, bytes.len() as i32);
    caller.data_mut().in_alloc = false;
    let ptr = ptr?;
    if ptr <= 0 {
        return Err(wasmi::Error::new("plugin allocation failed"));
    }
    let mem = memory_of(caller)?;
    mem.write(&mut *caller, ptr as usize, bytes).map_err(|e| wasmi::Error::new(e.to_string()))?;
    Ok(api::pack(ptr as u32, bytes.len() as u32))
}

/// Charge for the bytes a call hands back, then copy them into the plugin.
fn hand_back(caller: &mut Caller<'_, State>, bytes: &[u8]) -> std::result::Result<i64, wasmi::Error> {
    charge(caller, bytes.len() as u64)?;
    write_guest(caller, bytes)
}

fn link_host_functions(linker: &mut Linker<State>) -> std::result::Result<(), wasmi::errors::LinkerError> {
    let m = api::HOST_MODULE;

    linker
        .func_wrap(m, imports::NOW, |mut caller: Caller<'_, State>| -> std::result::Result<i64, wasmi::Error> {
            enter(&mut caller, 0)?;
            Ok(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0))
        })?;

    linker
        .func_wrap(m, imports::LOG, |mut caller: Caller<'_, State>, level: i32, ptr: i32, len: i32| -> std::result::Result<(), wasmi::Error> {
            enter(&mut caller, len.clamp(0, MAX_LOG_BYTES as i32) as usize)?;
            let msg = read_text(&caller, ptr, len, MAX_LOG_BYTES)?;
            let state = caller.data_mut();
            state.log_lines += 1;
            if state.log_lines <= 500 {
                state.services.log(&state.plugin, level, &msg);
            }
            Ok(())
        })?;

    linker
        .func_wrap(m, imports::KV_GET, |mut caller: Caller<'_, State>, ptr: i32, len: i32| -> std::result::Result<i64, wasmi::Error> {
            enter(&mut caller, 0)?;
            let key = read_key(&caller, ptr, len)?;
            let value = caller.data().services.kv_get(&caller.data().plugin, &key);
            match value {
                Some(v) => hand_back(&mut caller, &v),
                None => Ok(0),
            }
        })?;

    linker
        .func_wrap(m, imports::KV_SET, |mut caller: Caller<'_, State>, kp: i32, kl: i32, vp: i32, vl: i32| -> std::result::Result<(), wasmi::Error> {
            enter(&mut caller, vl.max(0) as usize)?;
            let key = read_key(&caller, kp, kl)?;
            if vl as usize > caller.data().kv_value_bytes {
                return Err(wasmi::Error::new("kv value too large"));
            }
            let st = caller.data_mut();
            if st.kv_writes_left == 0 {
                return Err(wasmi::Error::new("too many key-value writes in one call"));
            }
            st.kv_writes_left -= 1;
            let value = read_guest(&caller, vp, vl)?;
            let st = caller.data_mut();
            if !st.services.kv_set(&st.plugin, &key, &value, st.kv_keys) && !st.kv_full {
                st.kv_full = true;
                st.services.log(&st.plugin, api::LOG_WARN, &format!("store is full: {} keys", st.kv_keys));
            }
            Ok(())
        })?;

    linker
        .func_wrap(m, imports::KV_DELETE, |mut caller: Caller<'_, State>, ptr: i32, len: i32| -> std::result::Result<(), wasmi::Error> {
            enter(&mut caller, 0)?;
            let key = read_key(&caller, ptr, len)?;
            let st = caller.data_mut();
            if st.kv_writes_left == 0 {
                return Err(wasmi::Error::new("too many key-value writes in one call"));
            }
            st.kv_writes_left -= 1;
            caller.data().services.kv_delete(&caller.data().plugin, &key);
            Ok(())
        })?;

    linker
        .func_wrap(m, imports::SECRET, |mut caller: Caller<'_, State>, ptr: i32, len: i32| -> std::result::Result<i64, wasmi::Error> {
            enter(&mut caller, 0)?;
            let key = read_key(&caller, ptr, len)?;
            // Only secrets the manifest declared as password settings are readable.
            let declared = caller.data().manifest.settings.iter().any(|s| s.key == key && s.kind.is_secret());
            if !declared {
                return Ok(0);
            }
            let value = caller.data().services.secret(&caller.data().plugin, &key);
            match value {
                Some(v) => hand_back(&mut caller, v.as_bytes()),
                None => Ok(0),
            }
        })?;

    linker
        .func_wrap(m, imports::SETTING, |mut caller: Caller<'_, State>, ptr: i32, len: i32| -> std::result::Result<i64, wasmi::Error> {
            enter(&mut caller, 0)?;
            let key = read_key(&caller, ptr, len)?;
            if key == api::PIECE_SETTING {
                return pieces::next(&mut caller);
            }
            // The words of an answer so far go to the services, and nothing comes back.
            if let Some(words) = key.strip_prefix(api::SAID_SETTING) {
                let st = caller.data();
                st.services.said(&st.plugin, words);
                return Ok(0);
            }
            // These keys are answered by the host itself, whatever the settings hold.
            if key == api::LOUNGE_SETTING {
                return hand_back(&mut caller, crate::LOUNGE_VERSION.as_bytes());
            }
            if key == api::RANDOM_SETTING {
                let chance = caller.data().services.random(&caller.data().plugin);
                return match chance {
                    Some(bytes) => hand_back(&mut caller, hex::encode(bytes).as_bytes()),
                    None => Ok(0),
                };
            }
            // A time zone is answered for by its name alone, and only so many in one call.
            if let Some(zone) = key.strip_prefix(api::ZONE_SETTING) {
                let st = caller.data_mut();
                if !api::is_zone_name(zone) || st.zone_asks_left == 0 {
                    return Ok(0);
                }
                st.zone_asks_left -= 1;
                let clock = st.services.zone_clock(&st.plugin, zone).filter(api::ZoneClock::sound);
                return match clock {
                    Some(clock) => hand_back(&mut caller, clock.text().as_bytes()),
                    None => Ok(0),
                };
            }
            let spec = caller.data().manifest.settings.iter().find(|s| s.key == key);
            // A password is only ever read through `secret`.
            if spec.is_some_and(|s| s.kind.is_secret()) {
                return Ok(0);
            }
            let stored = caller.data().services.setting(&caller.data().plugin, &key);
            // A value kept before an update changed what the setting takes is read as it would be kept now.
            let value = match caller.data().manifest.settings.iter().find(|s| s.key == key) {
                Some(spec) => spec.read(stored.as_deref()),
                None => stored,
            };
            match value {
                Some(v) => hand_back(&mut caller, v.as_bytes()),
                None => Ok(0),
            }
        })?;

    linker
        .func_wrap(m, imports::FETCH, |mut caller: Caller<'_, State>, ptr: i32, len: i32| -> std::result::Result<i64, wasmi::Error> {
            enter(&mut caller, len.clamp(0, MAX_REQUEST_BYTES) as usize)?;
            // A request the host will not read or send is refused in words, and the call goes on.
            let refuse = |caller: &mut Caller<'_, State>, why: &str| {
                let refused: Outcome<HttpResponse> = Outcome::Err(why.to_string());
                let bytes = encode_answer(&refused, MAX_ANSWER_BYTES).map_err(|e| wasmi::Error::new(e.to_string()))?;
                hand_back(caller, &bytes)
            };
            if !(0..=MAX_REQUEST_BYTES).contains(&len) {
                return refuse(&mut caller, api::REQUEST_TOO_LARGE);
            }
            let raw = read_guest(&caller, ptr, len)?;
            let mut request: HttpRequest = serde_json::from_slice(&raw).map_err(|e| wasmi::Error::new(format!("bad request: {e}")))?;
            let asked: api::InPieces = serde_json::from_slice(&raw).unwrap_or_default();
            // Asking for another answer in pieces lets go of the one before, whatever comes of it.
            if asked.in_pieces {
                caller.data_mut().pieces = None;
            }
            let mut in_pieces = false;
            if request.body_base64.as_deref().is_some_and(|body| !api::is_base64(body)) {
                return refuse(&mut caller, "The request's body_base64 is not base64 with its padding.");
            }
            let host = crate::http::host_of(&request.url).unwrap_or_default();
            let budget = {
                let st = caller.data_mut();
                // Only the waiting counts, so the plugin's own work between fetches costs none of it.
                let left = st.fetch_left.min(st.deadline.saturating_duration_since(Instant::now()));
                if st.fetches_left == 0 || left.is_zero() {
                    Err(budget_spent())
                } else {
                    st.fetches_left -= 1;
                    // A request never outlives the call's own budget.
                    let left = left.as_millis().max(1) as u32;
                    // One that names no time of its own keeps the usual one.
                    let usual = crate::http::DEFAULT_TIMEOUT.as_millis() as u32;
                    request.timeout_ms = if request.timeout_ms == 0 { left.min(usual) } else { request.timeout_ms.min(left) };
                    Ok(())
                }
            };
            let answer = if let Err(refusal) = budget {
                Err(refusal)
            } else if !caller.data().manifest.allows_host_with(&host, &|key| caller.data().services.setting(&caller.data().plugin, key)) {
                Err(crate::http::host_refused(&host))
            } else {
                let began = Instant::now();
                let opened = if asked.in_pieces { pieces::open(&mut caller, &request, asked) } else { None };
                let answer = match opened {
                    Some(head) => head.map(|(status, headers)| {
                        in_pieces = true;
                        HttpResponse { status, headers, ..Default::default() }
                    }),
                    None => caller.data().services.fetch_worded(&caller.data().plugin, &request),
                };
                let st = caller.data_mut();
                st.fetch_left = st.fetch_left.saturating_sub(began.elapsed());
                answer
            };
            // The plugin is told in English, which it may look for; the other wording is kept.
            let response: Outcome<HttpResponse> = match answer {
                Ok(r) => Outcome::Ok(r),
                Err(refusal) => {
                    let refused = &mut caller.data_mut().refused;
                    if refusal.spoken != refusal.english && !refused.contains(&refusal) {
                        refused.push(refusal.clone());
                    }
                    Outcome::Err(refusal.english)
                }
            };
            let bytes = match &response {
                // The body follows in pieces, and the answer says so in place of carrying it.
                Outcome::Ok(head) if in_pieces => serde_json::to_vec(&serde_json::json!({"ok": {"status": head.status, "headers": head.headers, "in_pieces": true}})),
                _ => encode_answer(&response, MAX_ANSWER_BYTES),
            }
            .map_err(|e| wasmi::Error::new(e.to_string()))?;
            drop(response);
            hand_back(&mut caller, &bytes)
        })?;

    Ok(())
}


/// What a plugin is told once it has made every request, or waited all the time, one call may.
fn budget_spent() -> Refusal {
    // Translators: a plugin is told this once it has made every request one call may make. The budget is that limit.
    Refusal::new(mark!("fetch budget for this call is used up"), &[])
}

/// Most bytes of a request as the plugin hands it over, its body included.
const MAX_REQUEST_BYTES: i32 = 1 << 20;

/// What a header has to be to go on, as the plugin's log says it.
const HEADER_RULE: &str = "a name is a plain token used once, a value is one line of printable ASCII, the two are at most 4 KB together";

/// Most rows one refresh may publish.
pub const MAX_ROWS: usize = 16;
/// Most characters of a published row's title that are kept.
const ROW_TITLE_CHARS: usize = 60;

/// What the TV keeps of a refresh.
pub struct Kept {
    /// The first item with each id, at most [MAX_ITEMS] of them.
    pub items: Vec<Item>,
    /// The rows the refresh published, at most [MAX_ROWS] of them.
    pub rows: Vec<api::PublishedRow>,
    /// Sentences for the plugin's log about anything left out.
    pub notes: Vec<String>,
}

/// The rows among a refresh's items: the first with each id, titled, at most [MAX_ROWS]. The
/// note names the first few left out and why.
fn published_rows(items: &[Item], notes: &mut Vec<String>) -> Vec<api::PublishedRow> {
    let mut rows: Vec<api::PublishedRow> = Vec::new();
    let mut left_out = Vec::new();
    for it in items.iter().filter(|it| it.kind == api::ItemKind::Row) {
        let title: String = api::heading(&it.title).chars().take(ROW_TITLE_CHARS).collect();
        let why = if it.id.is_empty() || it.id.len() > 64 || it.id.chars().any(char::is_control) {
            Some("its id must be 1 to 64 bytes of plain text")
        } else if title.is_empty() {
            Some("it has no title")
        } else if rows.iter().any(|row| row.id == it.id) {
            Some("its id was already published")
        } else if rows.len() >= MAX_ROWS {
            Some("a refresh publishes no more than that")
        } else {
            None
        };
        match why {
            Some(why) => left_out.push(format!("{:?}: {why}", api::heading(&it.id).chars().take(64).collect::<String>())),
            None => rows.push(api::PublishedRow { id: it.id.clone(), title, style: it.row_style }),
        }
    }
    if !left_out.is_empty() {
        let named: Vec<&str> = left_out.iter().take(3).map(String::as_str).collect();
        notes.push(format!("{} rows were left out, of at most {MAX_ROWS} a refresh may publish. {}", left_out.len(), named.join("; ")));
    }
    rows
}

/// What the TV keeps of a refresh, and sentences for the plugin's log about the rest. Rows
/// are told apart from items first, so a row and an item may share an id.
pub fn kept(items: Vec<Item>, sent: usize) -> Kept {
    let mut notes = Vec::new();
    let rows = published_rows(&items, &mut notes);
    let read = items.len();
    let items: Vec<Item> = items.into_iter().filter(|it| it.kind != api::ItemKind::Row).collect();
    let all = items.len();
    let items: Vec<Item> = items.into_iter().filter(|it| it.kind != api::ItemKind::Unknown).collect();
    if items.len() < all {
        notes.push(format!("{} items were left out: they are of a kind this Lounge does not know, so they need a newer one", all - items.len()));
    }
    // Rows are not items, so they take none of the items' places.
    let sent = sent - (read - all).min(sent);
    let (mut items, repeats) = unique_by_id(items);
    if repeats > 0 {
        notes.push(format!("{repeats} items repeated an id and were left out; ids must be unique"));
    }
    if items.len() > MAX_ITEMS || sent > ITEMS_READ {
        notes.push(format!("{sent} items sent; only the first {MAX_ITEMS} are kept"));
        items.truncate(MAX_ITEMS);
    }
    let unsent: usize = items.iter().filter(|it| !it.picture_headers.is_empty()).map(|it| it.picture_headers.len() - it.sent_with_pictures().len()).sum();
    if unsent > 0 {
        notes.push(format!(
            "{unsent} headers for pictures were left out; {HEADER_RULE}, an item carries at most {}, and those that frame the request, such as Host and Range, are the TV's own to send",
            api::MAX_PLAY_HEADERS
        ));
    }
    let left_out: usize = items.iter().map(|it| it.action.headers.len() - it.action.play_headers().len()).sum();
    if left_out > 0 {
        notes.push(format!("{left_out} headers on play actions were left out; {HEADER_RULE}, and an action carries at most {}", api::MAX_PLAY_HEADERS));
    }
    Kept { items, rows, notes }
}

/// What to tell a plugin's log about items that name a row neither its manifest nor its
/// refresh has, which are shown nowhere.
pub fn rowless(manifest: &Manifest, kept: &Kept) -> Option<String> {
    let known = |row: &str| manifest.rows.iter().any(|r| r.id == row) || kept.rows.iter().any(|r| r.id == row);
    let mut strays: Vec<&str> = kept.items.iter().filter_map(|it| it.row.as_deref()).filter(|row| !known(row)).collect();
    let items = strays.len();
    strays.sort_unstable();
    strays.dedup();
    let named: Vec<String> = strays.iter().take(3).map(|row| format!("{row:?}")).collect();
    (items > 0).then(|| format!("{items} items name a row that is neither in the manifest nor published by this refresh, so they are shown nowhere: {}", named.join(", ")))
}

/// Most rows of a sheet the TV keeps.
pub const MAX_SHEET_ROWS: usize = 60;

/// What the TV keeps of a sheet: the first titled row with each id, at most [MAX_SHEET_ROWS] of
/// them, with their texts cut to length, and sentences for the plugin's log about the rest. A
/// row that lacks what its kind needs is kept as words to read.
pub fn kept_sheet(mut sheet: Sheet) -> (Sheet, Vec<String>) {
    let mut notes = Vec::new();
    let before = sheet.rows.len();
    let mut seen = std::collections::HashSet::new();
    sheet.rows.retain(|r| !r.id.trim().is_empty() && !r.title.trim().is_empty() && seen.insert(r.id.clone()));
    if sheet.rows.len() < before {
        notes.push(format!("{} sheet rows had no id or title, or repeated an id, and were left out", before - sheet.rows.len()));
    }
    if sheet.rows.len() > MAX_SHEET_ROWS {
        notes.push(format!("{} sheet rows sent; only the first {MAX_SHEET_ROWS} are kept", sheet.rows.len()));
        sheet.rows.truncate(MAX_SHEET_ROWS);
    }
    let cut = |text: &mut String, max: usize| {
        let trimmed = text.trim();
        *text = if trimmed.chars().count() > max { trimmed.chars().take(max).collect() } else { trimmed.to_string() };
    };
    let cut_some = |text: &mut Option<String>, max: usize| {
        if let Some(t) = text {
            cut(t, max);
        }
        if text.as_ref().is_some_and(String::is_empty) {
            *text = None;
        }
    };
    cut(&mut sheet.title, 80);
    cut_some(&mut sheet.subtitle, 200);
    cut_some(&mut sheet.footnote, 300);
    for row in &mut sheet.rows {
        cut(&mut row.title, 80);
        cut_some(&mut row.subtitle, 200);
        cut_some(&mut row.value, 24);
        cut_some(&mut row.ask, 80);
        for action in [&mut row.resolve, &mut row.down, &mut row.up, &mut row.sheet] {
            if action.as_ref().is_some_and(|a| a.is_empty() || a.len() > 1024) {
                *action = None;
            }
        }
        let whole = match row.kind {
            SheetRowKind::Press => row.resolve.is_some(),
            SheetRowKind::Step => row.down.is_some() || row.up.is_some(),
            SheetRowKind::Open => row.sheet.is_some(),
            SheetRowKind::Confirm => row.resolve.is_some() && row.ask.is_some(),
            SheetRowKind::Group | SheetRowKind::Text => true,
        };
        if !whole {
            notes.push(format!("sheet row {:?} lacks what its kind needs and is shown as text", row.id));
            row.kind = SheetRowKind::Text;
        }
    }
    (sheet, notes)
}

/// What the TV keeps of a search: the first titled item with each id, never a screensaver or
/// wallpaper, at most [SEARCH_LIMIT] of them.
pub fn kept_results(items: Vec<Item>) -> Vec<Item> {
    let (mut items, _) = unique_by_id(items);
    items.retain(|it| !it.title.trim().is_empty() && !matches!(it.kind, api::ItemKind::Screensaver | api::ItemKind::Wallpaper | api::ItemKind::Row | api::ItemKind::Unknown));
    items.truncate(SEARCH_LIMIT as usize);
    items
}

/// The first item with each id, and how many repeats were left out.
pub fn unique_by_id(items: Vec<Item>) -> (Vec<Item>, usize) {
    let before = items.len();
    let mut seen = std::collections::HashSet::new();
    let kept: Vec<Item> = items.into_iter().filter(|it| seen.insert(it.id.clone())).collect();
    let dropped = before - kept.len();
    (kept, dropped)
}
mod pieces;
#[cfg(test)]
mod tests;
