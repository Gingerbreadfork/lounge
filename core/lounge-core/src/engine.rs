//! Turns the graph into a `HomeSnapshot` and resolves actions back into platform calls.

use crate::{
    now_ms, Badge, CoreConfig, CoreError, HomeSnapshot, Inner, ItemRef, Performed, Row, RowInfo, RowSize, SourceInfo, Stage, StageAction,
    StageSpotlight, State, Tile, TileKind, UpdateNotice,
};
use lounge_graph::{DeepLink, Graph, Item, ItemKind, rank::name_key};
use lounge_words::{mark, t, tc, tn, tr};
use std::collections::{HashMap, HashSet};

/// Lookups a build needs more than once, computed once per build.
pub(crate) struct BuildIndex<'a> {
    airing: HashMap<i64, &'a Item>,
    previews: Vec<(i64, String, Vec<&'a Item>)>,
    plugin_names: HashMap<&'a str, &'a str>,
    /// Gives the picture a plugin is known by, for one that has one.
    plugin_icon: &'a dyn Fn(&str) -> Option<String>,
    habits: &'a HashMap<String, [u32; 24]>,
    /// What the Stage strip shows, in order, so Continue watching can start after it.
    stage: Vec<&'a Item>,
    stage_shown: bool,
    /// Plugins whose last refresh failed, so their rows say they show what was kept.
    offline: HashSet<String>,
    /// Plugins whose last refresh worked, and not long ago: what they keep beside the clock is shown.
    current: HashSet<String>,
    clock_24h: bool,
}

impl<'a> BuildIndex<'a> {
    fn new(state: &'a State, now: i64, plugin_icon: &'a dyn Fn(&str) -> Option<String>) -> BuildIndex<'a> {
        let (offline, current) = plugin_refreshes(state, now);
        BuildIndex {
            plugin_icon,
            airing: state.graph.airing_index(now),
            previews: state.graph.preview_channels(),
            plugin_names: state.plugins.iter().map(|p| (p.id.as_str(), p.manifest.name.as_str())).collect(),
            habits: &state.habits,
            stage: if state.kids.on { crate::kids::stage(state, STAGE_CAP) } else { state.graph.stage_candidates(STAGE_CAP) },
            stage_shown: !state.graph.layout.stage_off,
            offline,
            current,
            clock_24h: state.clock_24h,
        }
    }

    fn airing(&self, ch: &Item) -> Option<&'a Item> {
        ch.channel_id.and_then(|id| self.airing.get(&id).copied())
    }

    /// Whether the home shows `id` on its Stage, which it does not on a TV with the Stage off.
    fn on_stage(&self, id: &str) -> bool {
        self.stage_shown && self.stage.iter().any(|it| it.id == id)
    }

    /// The plugin's name as its manifest gives it, or its id when it is not installed.
    fn plugin_name(&self, id: &str) -> String {
        self.plugin_names.get(id).map(|n| n.to_string()).unwrap_or_else(|| id.to_string())
    }
}

/// Of the plugins that are on: those whose last refresh ended in an error or a question, and
/// those whose last refresh worked within twice the time they leave between two.
fn plugin_refreshes(state: &State, now: i64) -> (HashSet<String>, HashSet<String>) {
    if !state.plugins.iter().any(|p| p.enabled) {
        return Default::default();
    }
    let (mut offline, mut current) = (HashSet::new(), HashSet::new());
    for r in state.store.plugin_refreshes().unwrap_or_default().into_iter().filter(|r| r.enabled) {
        let every_minutes = state.plugins.iter().find(|p| p.id == r.id).map_or(60, |p| p.manifest.refresh_minutes_or_default());
        let recent = r.last_success_ms.is_some_and(|at| now - at <= 2 * i64::from(every_minutes) * 60_000);
        if r.last_error.is_some() {
            offline.insert(r.id);
        } else if recent {
            current.insert(r.id);
        }
    }
    (offline, current)
}

pub(crate) const STAGE_CAP: usize = 6;
const NOTICE_TV_LISTINGS: &str = "notice:tv_listings";
/// The row of plugins suggested for the apps on the TV.
const NOTICE_PLUGINS: &str = "notice:plugins";
/// The tile that says notifications are not shown, until access is given or it is dismissed.
const NOTICE_NOTIFICATIONS: &str = "notice:notifications";
/// The offer of Lite mode on a TV that has been slow to draw the home.
pub(crate) const NOTICE_LITE: &str = "notice:lite";
/// How the ids of the notices of a new version start: one that is out, one that is ready and one that is installed.
const NOTICES_VERSION: [&str; 3] = ["notice:available:", "notice:update:", "notice:updated:"];
/// Beside the header of a plugin's row while its last refresh failed (DESIGN.md §8).
const OFFLINE_NOTE: &str = mark!("Offline, showing what we have");

/// The notice that suggests setting a plugin up.
pub(crate) fn plugin_notice(plugin: &str) -> String {
    format!("notice:plugin:{plugin}")
}

/// The core rows and their titles, in default order. Every app is reachable from the All apps
/// screen, which Your apps ends with, so there is no row of them all.
pub(crate) const CORE_ROWS: [(&str, &str); 5] = [
    ("continue", mark!("Continue watching")),
    ("apps", mark!("Your apps")),
    ("games", mark!("Games")),
    ("live", mark!("Live now")),
    ("tvcontrols", mark!("TV controls")),
];

/// The row order as it will be built: the user's order (or the default), with plugin and
/// channel rows the user has not placed appended, and groups of apps not yet placed put under
/// Your apps. Rows that cannot be built now, such as a switched-off plugin's, are left out;
/// their saved places are kept for later.
pub(crate) fn effective_row_order(state: &State) -> Vec<String> {
    let graph = &state.graph;
    let mut order = graph.layout.row_order_or_default();
    let mut extra: Vec<String> = CORE_ROWS.iter().map(|(id, _)| id.to_string()).collect();
    let groups: Vec<String> = graph.layout.groups.iter().map(|g| g.row_id()).collect();
    extra.extend(groups.iter().cloned());
    for p in state.plugins.iter().filter(|p| p.enabled) {
        for r in plugin_rows(state, p) {
            extra.push(format!("plugin:{}:{}", p.id, r.id));
        }
    }
    for (id, _, _) in graph.preview_channels() {
        if graph.layout.enabled_channels.contains(&id) {
            extra.push(format!("channel:{id}"));
        }
    }
    order.retain(|id| extra.contains(id));
    let missing: Vec<String> = extra.into_iter().filter(|id| !order.contains(id) && !groups.contains(id)).collect();
    order.extend(missing);
    for row in groups {
        if !order.contains(&row) {
            // After Your apps and any groups already under it, so new groups keep the order they were made in.
            let apps = order.iter().position(|id| id == "apps").map_or(0, |at| at + 1);
            let at = apps + order[apps..].iter().take_while(|id| id.starts_with("group:")).count();
            order.insert(at, row);
        }
    }
    order
}

/// `order` with `id` moved to `to` among the rows that can be built now; rows saved but not
/// buildable keep a place after them.
pub(crate) fn moved_row_order(state: &State, id: &str, to: usize) -> Vec<String> {
    let mut order = moved(effective_row_order(state), id, to);
    for saved in state.graph.layout.row_order_or_default() {
        if !order.contains(&saved) {
            order.push(saved);
        }
    }
    order
}

/// Whether a row belongs on the home screen: the user's choice, or shown.
pub(crate) fn row_shown(state: &State, row_id: &str) -> bool {
    state.graph.row_choice(row_id).unwrap_or(true)
}

/// `order` with `id` moved to `to`, clamped to the ends; an id not in the order is placed there.
pub(crate) fn moved(mut order: Vec<String>, id: &str, to: usize) -> Vec<String> {
    order.retain(|r| r != id);
    order.insert(to.min(order.len()), id.to_string());
    order
}

/// "3 apps" or "1 app", and "Nothing yet" when there are none.
fn apps_counted(n: usize) -> String {
    if n == 0 { t!("Nothing yet") } else { tn!(n, "{n} app", "{n} apps") }
}

/// The name of a preview channel that gives none.
pub(crate) fn channel_named(id: i64) -> String {
    // Translators: names a channel by its number when nothing more is known about it.
    t!("Channel {number}", number = id)
}

/// Whether `name` has `app` in it as words of its own, in any case: "7PLUS: Featured" says
/// 7plus, and "Curated talks" does not say TED.
fn says(name: &str, app: &str) -> bool {
    let (name, app) = (name.to_lowercase(), app.to_lowercase());
    let (Some(first), Some(last)) = (app.chars().next(), app.chars().next_back()) else { return true };
    name.match_indices(&app).any(|(at, found)| {
        let (before, after) = (name[..at].chars().next_back(), name[at + found.len()..].chars().next());
        !before.is_some_and(|c| lounge_words::carries_on(c, first)) && !after.is_some_and(|c| lounge_words::carries_on(c, last))
    })
}

/// A preview channel's title wherever it is named: its own name after its app's, since an app
/// names its channels as if no other app had any. A name that already says the app stands alone.
pub(crate) fn channel_title(graph: &Graph, id: i64, name: &str, items: &[&Item]) -> String {
    let name = if name.trim().is_empty() { channel_named(id) } else { name.trim().to_string() };
    let app = items.first().and_then(|it| it.owner.as_deref()).and_then(|pkg| graph.get(&format!("app:{pkg}"))).map(|app| app.title.trim());
    match app {
        Some(app) if !app.is_empty() && !says(&name, app) => {
            // Translators: {app} is an app's name and {channel} a row that app publishes, as in "SmartTube: Recommended".
            t!("{app}: {channel}", app = app, channel = name)
        }
        _ => name,
    }
}

/// Every row the home could show, in order, with what each holds, for the row editors on the
/// TV and the phone. Rows with nothing in them are listed too: the editor is where you learn why
/// a row is not on the screen.
pub(crate) fn row_infos(state: &State, config: &CoreConfig) -> Vec<RowInfo> {
    let graph = &state.graph;
    let previews = graph.preview_channels();
    effective_row_order(state)
        .into_iter()
        .map(|id| {
            let shown = row_shown(state, &id);
            let chosen = graph.row_choice(&id).is_some();
            let (title, count, detail): (String, usize, String) = if let Some(rest) = id.strip_prefix("plugin:") {
                let (pid, rid) = rest.split_once(':').unwrap_or((rest, ""));
                let plugin = state.plugins.iter().find(|p| p.id == pid);
                let name = plugin.map(|p| p.manifest.name.clone()).unwrap_or_else(|| pid.to_string());
                let title = plugin.and_then(|p| plugin_rows(state, p).into_iter().find(|r| r.id == rid)).map(|r| r.title).unwrap_or_else(|| rid.to_string());
                let n = graph.plugin_row(pid, rid).len();
                let detail = if n == 0 {
                    // Translators: {plugin} is a plugin's name. Its row has nothing in it yet.
                    t!("{plugin}, nothing yet", plugin = name)
                } else {
                    // Translators: {plugin} is a plugin's name, and a title is a film, a show or the like in its row.
                    tn!(n, "{plugin}, {n} title", "{plugin}, {n} titles", plugin = name)
                };
                (title, n, detail)
            } else if let Some(gid) = id.strip_prefix("group:") {
                let n = graph.group_apps(gid).len();
                (graph.group(gid).map(|g| g.name.clone()).unwrap_or_default(), n, apps_counted(n))
            } else if let Some(cid) = id.strip_prefix("channel:") {
                let cid: i64 = cid.parse().unwrap_or(0);
                let found = previews.iter().find(|(id, _, _)| *id == cid);
                let (title, n) = found.map_or_else(|| (channel_named(cid), 0), |(_, name, items)| (channel_title(graph, cid, name, items), items.len()));
                (title, n, if n == 0 { t!("Nothing yet") } else { tn!(n, "{n} programme", "{n} programmes") })
            } else {
                let title = match id.as_str() {
                    "tvcontrols" if !tv_controls_shown(state, config) => t!("Inputs"),
                    other => CORE_ROWS.iter().find(|(i, _)| *i == other).map(|(_, title)| tr(title)).unwrap_or_else(|| other.to_string()),
                };
                let (n, detail) = match id.as_str() {
                    "continue" => {
                        // The row holds what the Stage strip does not already show.
                        let all = graph.continue_watching();
                        let stage = if graph.layout.stage_off { Vec::new() } else { graph.stage_candidates(STAGE_CAP) };
                        let n = all.iter().filter(|it| !stage.iter().any(|s| s.id == it.id)).count();
                        let detail = if n == 0 && !all.is_empty() {
                            // Translators: a title is a film, a show or the like. The Stage is the large area at the top of the home screen.
                            tn!(all.len(), "{n} title, all on the Stage", "{n} titles, all on the Stage")
                        } else if n == 0 {
                            t!("Nothing to continue yet")
                        } else {
                            // Translators: a title is a film, a show or the like.
                            tn!(n, "{n} title", "{n} titles")
                        };
                        (n, detail)
                    }
                    "apps" => {
                        let (pinned, recent) = graph.your_apps_counts();
                        let detail = match (pinned, recent) {
                            // Translators: says what the Your apps row holds when no app is pinned: only the tile that opens All apps.
                            (0, 0) => t!("Only the way to All apps, until you pin one"),
                            _ if !state.permissions.usage && recent > 0 => t!("Allow usage access in Settings to follow what you open"),
                            // Translators: the apps in the Your apps row, all there because they were opened lately.
                            (0, r) => tn!(r, "{n} recent app", "{n} recent apps"),
                            // Translators: the apps in the Your apps row, all there because they are pinned.
                            (p, 0) => tn!(p, "{n} app, pinned only", "{n} apps, pinned only"),
                            (p, r) => {
                                // Translators: how many apps in the Your apps row are pinned.
                                let pinned = tn!(p, "{n} pinned", "{n} pinned");
                                // Translators: how many apps in the Your apps row were opened lately.
                                let recent = tn!(r, "{n} recent", "{n} recent");
                                // Translators: {pinned} is "3 pinned" and {recent} "2 recent", in your language.
                                t!("{pinned}, {recent}", pinned = pinned, recent = recent)
                            }
                        };
                        (pinned + recent, detail)
                    }
                    "games" => {
                        let n = graph.games().len();
                        (n, if n == 0 { t!("No games installed") } else { tn!(n, "{n} game", "{n} games") })
                    }
                    "live" => {
                        let n = graph.channels().len();
                        (n, if n == 0 { t!("No channels yet") } else { tn!(n, "{n} channel", "{n} channels") })
                    }
                    "tvcontrols" => {
                        let n = graph.devices().len();
                        (n, if n == 0 { t!("No inputs found") } else { tn!(n, "{n} input", "{n} inputs") })
                    }
                    _ => (0, String::new()),
                };
                (title, n, detail)
            };
            RowInfo { id, title, shown, chosen, count: count as u32, detail }
        })
        .collect()
}

/// A hidden or pinned item named for an editor; an item that has since gone keeps a readable name.
pub(crate) fn item_ref(graph: &Graph, id: &str) -> ItemRef {
    match graph.get(id) {
        Some(it) => ItemRef { id: id.to_string(), title: it.title.clone(), icon_path: it.artwork.logo.clone() },
        None => gone_ref(graph, id),
    }
}

/// A name for an item that has gone. An app is known by its package; a title only by the app
/// its id names, since what follows is the app's own number for it.
fn gone_ref(graph: &Graph, id: &str) -> ItemRef {
    let named = |title: String, icon_path: Option<String>| ItemRef { id: id.to_string(), title, icon_path };
    if let Some(package) = id.strip_prefix("app:") {
        return named(package.to_string(), None);
    }
    match id.split(':').find_map(|part| graph.get(&format!("app:{part}"))) {
        // Translators: stands in for a film or show whose name is gone. {app} is the app it came from.
        Some(app) => named(t!("A title {app} no longer lists", app = app.title), app.artwork.logo.clone()),
        // Translators: stands in for a film or show whose name is gone.
        None => named(t!("A title that is no longer listed"), None),
    }
}

/// The items the user hid from every row, by title.
pub(crate) fn hidden_items(state: &State) -> Vec<ItemRef> {
    let mut v: Vec<ItemRef> = state.graph.layout.hidden.iter().map(|id| item_ref(&state.graph, id)).collect();
    v.sort_by_cached_key(|r| (name_key(&r.title), r.id.clone()));
    v
}

/// An app or plugin Continue watching draws on, named for a menu or an editor: the plugin for a
/// plugin's own key, the app when it is installed, else the plugin whose titles open in it.
/// `from` is one of its titles, when one is at hand.
fn provider_ref(graph: &Graph, plugin_name: &dyn Fn(&str) -> String, plugin_icon: &dyn Fn(&str) -> Option<String>, provider: &str, from: Option<&Item>) -> ItemRef {
    let named = |title: String, icon_path: Option<String>| ItemRef { id: provider.to_string(), title, icon_path };
    if let Some(id) = provider.strip_prefix("plugin:") {
        return named(plugin_name(id), plugin_icon(id));
    }
    if let Some(app) = graph.get(&format!("app:{provider}")) {
        return named(app.title.clone(), app.artwork.logo.clone());
    }
    let from = from.or_else(|| graph.items().find(|it| it.provider() == Some(provider)));
    match from.and_then(|it| it.source.strip_prefix("plugin:")) {
        Some(id) => named(plugin_name(id), plugin_icon(id)),
        None => named(provider.rsplit('.').next().unwrap_or(provider).to_string(), None),
    }
}

/// Every app and plugin Continue watching draws on, by name, with what each brings and whether
/// it is shown. One left out stays listed while it brings nothing, so it can be shown again.
pub(crate) fn continue_sources(state: &State, plugins: &crate::plugins::PluginManager) -> Vec<SourceInfo> {
    let graph = &state.graph;
    let muted = &graph.layout.muted_providers;
    let plugin_name = |id: &str| state.plugins.iter().find(|p| p.id == id).map(|p| p.manifest.name.clone()).unwrap_or_else(|| id.to_string());
    let plugin_icon = |id: &str| crate::plugins::icon_of(plugins, graph, id, &state.plugins.iter().find(|p| p.id == id)?.manifest.for_apps);
    let source = |provider: &str, count: usize, from: Option<&Item>| {
        let named = provider_ref(graph, &plugin_name, &plugin_icon, provider, from);
        SourceInfo { id: named.id, title: named.title, icon_path: named.icon_path, count: count as u32, shown: !muted.contains(provider) }
    };
    let mut sources: Vec<SourceInfo> = graph.continue_providers().into_iter().map(|(provider, count, from)| source(provider, count, Some(from))).collect();
    let idle: Vec<SourceInfo> = muted.iter().filter(|p| !sources.iter().any(|s| &s.id == *p)).map(|p| source(p, 0, None)).collect();
    sources.extend(idle);
    sources.sort_by_key(|s| (name_key(&s.title), s.id.clone()));
    sources
}

/// The tile for something to continue, saying which app or plugin it comes from.
fn provided(mut tile: Tile, graph: &Graph, index: &BuildIndex, it: &Item) -> Tile {
    if let Some(provider) = it.provider().filter(|_| it.continues()) {
        // A tile says its source by name alone.
        let named = provider_ref(graph, &|id| index.plugin_name(id), &|_| None, provider, Some(it));
        tile.provider = Some(named.id);
        tile.provider_name = Some(named.title);
    }
    tile
}

/// The most tiles a content row carries, so a big source cannot swell every rebuild. The guide
/// and search reach the rest.
pub(crate) const ROW_TILES: usize = 60;
/// The most screensaver pictures the snapshot carries: what the built-in plugins can publish
/// together, with room for another source to take its turns.
const SNAPSHOT_WALLPAPERS: usize = 1_000;
/// Stops across the lowered Stage's light: close enough that a straight gradient between them
/// keeps the eased pools.
const GLOW_STOPS: usize = 25;

#[cfg(test)]
pub(crate) fn build(state: &State, config: &CoreConfig, utc_offset_minutes: i32) -> HomeSnapshot {
    build_with(state, config, utc_offset_minutes, &|_| None)
}

/// The home as it stands, with `plugin_icon` giving the picture a plugin is known by.
pub(crate) fn build_with(state: &State, config: &CoreConfig, utc_offset_minutes: i32, plugin_icon: &dyn Fn(&str) -> Option<String>) -> HomeSnapshot {
    let graph = &state.graph;
    let now = now_ms();
    let hour_local = local_hour(now, utc_offset_minutes);
    let index = BuildIndex::new(state, now, plugin_icon);
    let every_app = graph.every_app();
    let mut rows = Vec::new();
    let mut hidden_rows = Vec::new();
    for row_id in effective_row_order(state) {
        let built = if let Some(rest) = row_id.strip_prefix("plugin:") {
            plugin_row(state, &index, rest)
        } else if let Some(id) = row_id.strip_prefix("channel:") {
            id.parse::<i64>().ok().and_then(|cid| channel_row(graph, &index, cid))
        } else if let Some(id) = row_id.strip_prefix("group:") {
            group_row(graph, id)
        } else {
            build_row(state, &index, &row_id, now, config)
        };
        if let Some(row) = built {
            // A home of apps alone keeps the other rows within reach of search, as a hidden row is.
            if row_shown(state, &row_id) && (!graph.layout.apps_only || app_row(&row_id)) {
                rows.push(row);
            } else {
                hidden_rows.push(row);
            }
        }
    }
    let suggested = if graph.layout.apps_only { Vec::new() } else { plugin_suggestions(state) };
    if !suggested.is_empty() {
        // Under Continue watching, which is where what they bring would show.
        let at = rows.iter().position(|r| r.id == "continue" || r.id == NOTICE_TV_LISTINGS).map_or(0, |i| i + 1);
        rows.insert(at, Row { id: NOTICE_PLUGINS.to_string(), title: t!("Plugins for your apps"), kind: TileKind::Compact, size: RowSize::L, badge: None, tiles: suggested, note: None });
    }
    if !state.permissions.notifications && !graph.layout.dismissed_notices.contains(NOTICE_NOTIFICATIONS) {
        // Under the apps, so it is seen without standing over what the home is for.
        let at = rows.iter().rposition(|r| r.id == "apps" || r.id.starts_with("group:")).map_or(rows.len(), |i| i + 1);
        rows.insert(
            at,
            notice_row(
                NOTICE_NOTIFICATIONS,
                &t!("Notifications"),
                // Translators: the title of a tile with room for about 265 pixels, roughly what "Turn on TV listings" takes; the line under it says why.
                &t!("Turn on notifications"),
                &t!("See what your apps tell you"),
                "permission:notifications",
            ),
        );
    }
    if state.lite_offer && !graph.layout.dismissed_notices.contains(NOTICE_LITE) {
        rows.insert(0, lite_notice());
    }
    if let Some(row) = state.update.as_ref().map(update_notice).filter(|row| !graph.layout.dismissed_notices.contains(&row.id)) {
        rows.insert(0, row);
    }
    if let Some(row) = lost_notice(state) {
        rows.insert(0, row);
    }
    if let (Some(id), Some((title, subtitle, action))) = (crate::backups::shown_notice(state), crate::backups::notice_words(state)) {
        rows.insert(0, notice_row(&id, "Lounge", &title, &subtitle, action));
    }
    HomeSnapshot {
        revision: state.revision,
        generated_at_ms: now,
        stage: build_stage(state, &index, now, hour_local, config),
        rows,
        hidden_rows,
        all_apps: ranked_app_tiles(graph, &every_app),
        now_playing: state.now_playing.clone(),
        wallpapers: graph
            .wallpapers()
            .into_iter()
            .filter_map(|it| {
                let path = it.artwork.wallpaper.clone().or_else(|| it.artwork.hero.clone()).or_else(|| it.artwork.landscape.clone())?;
                let source = it.source.strip_prefix("plugin:").map(|id| index.plugin_name(id)).unwrap_or_else(|| it.source.clone());
                Some(crate::Wallpaper { artwork_path: path, title: it.title.clone(), subtitle: it.subtitle.clone(), source, framed: it.flags.framed })
            })
            .take(SNAPSHOT_WALLPAPERS)
            .collect(),
        kids: false,
        kids_rest: None,
        kids_ending: None,
        beside_clock: clock_note(graph, &index),
    }
}

/// What stands beside the clock: of the readings plugins keep there, the first by its item's id.
/// One from a plugin whose refreshes fail or have stopped is left out, since it may no longer be so.
fn clock_note(graph: &Graph, index: &BuildIndex) -> Option<crate::ClockNote> {
    let current = |it: &&Item| it.source.strip_prefix("plugin:").is_some_and(|plugin| index.current.contains(plugin));
    let it = graph.items().filter(|it| it.beside_clock.is_some()).filter(current).min_by(|a, b| a.id.cmp(&b.id))?;
    let text = it.beside_clock.clone()?;
    let spoken = match it.subtitle.as_deref().filter(|line| says_more(line, &it.title)) {
        Some(line) => [it.title.as_str(), line].join(lounge_words::comma()),
        None => it.title.clone(),
    };
    Some(crate::ClockNote { text, icon_path: it.artwork.logo.clone(), glyph: it.glyph.clone(), spoken })
}

fn build_row(state: &State, index: &BuildIndex, row_id: &str, now: i64, config: &CoreConfig) -> Option<Row> {
    let graph = &state.graph;
    let (title, kind, size, badge, items): (String, TileKind, RowSize, Option<Badge>, Vec<&Item>) = match row_id {
        "continue" => {
            let items = graph.continue_watching();
            if items.is_empty() {
                // Without TV listings there is nothing to show here; say so once, in the row's
                // place, until the user grants access or dismisses it (DESIGN.md §8).
                return if !state.permissions.tv_listings && !graph.layout.dismissed_notices.contains(NOTICE_TV_LISTINGS) {
                    Some(notice_row(
                        NOTICE_TV_LISTINGS,
                        &t!("Continue watching"),
                        // Translators: the title of a tile with room for about 265 pixels, roughly what this English takes; the line under it says why.
                        &t!("Turn on TV listings"),
                        &t!("See what you were watching"),
                        "permission:tv_listings",
                    ))
                } else {
                    None
                };
            }
            // The Stage strip already shows the first of them, so the row starts after it.
            let rest = items.into_iter().filter(|it| !index.on_stage(&it.id)).take(ROW_TILES).collect();
            (t!("Continue watching"), TileKind::Landscape, RowSize::M, None, rest)
        }
        "apps" => {
            // The row ends with the way to every app, and stands even with no pins and no recent
            // apps, so that way is never lost.
            let total = graph.every_app().len();
            if total == 0 {
                return None;
            }
            let mut tiles: Vec<Tile> = graph.your_apps().iter().map(|it| tile_for(graph, it, TileKind::AppBanner)).collect();
            tiles.push(all_apps_tile(total));
            return Some(Row { id: row_id.to_string(), title: t!("Your apps"), kind: TileKind::AppBanner, size: RowSize::M, badge: None, tiles, note: None });
        }
        "games" => (t!("Games"), TileKind::Landscape, RowSize::M, Some(Badge::Controller), graph.games()),
        "live" => {
            let channels = graph.live_now(ROW_TILES, now);
            if channels.is_empty() {
                return None;
            }
            return Some(Row {
                id: row_id.to_string(),
                title: t!("Live now"),
                kind: TileKind::Landscape,
                size: RowSize::M,
                badge: Some(Badge::Live),
                tiles: channels.iter().map(|ch| live_tile(graph, index.airing(ch), ch, now)).collect(),
                note: None,
            });
        }
        "tvcontrols" => {
            // The TV controls card already sits in the Stage strip and the top bar; this row
            // exists for inputs, so a TV with none gets no third copy of the card.
            let devices = graph.devices();
            if devices.is_empty() {
                return None;
            }
            let mut tiles: Vec<Tile> = devices.iter().map(|it| tile_for(graph, it, TileKind::Compact)).collect();
            let controls = tv_controls_shown(state, config);
            if controls {
                tiles.insert(0, tv_controls_tile(config));
            }
            return Some(Row {
                id: row_id.to_string(),
                title: if controls { t!("TV controls") } else { t!("Inputs") },
                kind: TileKind::Compact,
                size: RowSize::M,
                badge: None,
                tiles,
                note: None,
            });
        }
        _ => return None,
    };
    if items.is_empty() {
        return None;
    }
    Some(Row {
        id: row_id.to_string(),
        title,
        kind,
        size,
        badge,
        tiles: items.iter().map(|it| provided(tile_for(graph, it, kind), graph, index, it)).collect(),
        note: None,
    })
}

/// Whether a row holds apps or the TV's own inputs, which is all a home of apps alone shows.
fn app_row(row_id: &str) -> bool {
    matches!(row_id, "apps" | "games" | "tvcontrols") || row_id.starts_with("group:")
}

/// A group of apps as a row, in the group's order. A group with no app to show has no row.
fn group_row(graph: &Graph, id: &str) -> Option<Row> {
    let group = graph.group(id)?;
    let apps = graph.group_apps(id);
    if apps.is_empty() {
        return None;
    }
    Some(Row {
        id: group.row_id(),
        title: group.name.clone(),
        kind: TileKind::AppBanner,
        size: RowSize::M,
        badge: None,
        tiles: apps.iter().map(|it| tile_for(graph, it, TileKind::AppBanner)).collect(),
        note: None,
    })
}

/// Every group of apps with what it holds, in the order they were made.
pub(crate) fn group_infos(state: &State) -> Vec<crate::GroupInfo> {
    state.graph.layout.groups.iter().map(|g| crate::GroupInfo { id: g.id.clone(), name: g.name.clone(), apps: g.apps.clone() }).collect()
}

/// A plugin's rows in order: its manifest's, as its last refresh titled them, then the rows
/// that refresh made.
pub(crate) fn plugin_rows(state: &State, plugin: &crate::plugins::PluginEntry) -> Vec<lounge_plugin_api::RowSpec> {
    plugin.manifest.rows_with(state.published_rows.get(&plugin.id).map(Vec::as_slice).unwrap_or_default())
}

/// One plugin row ("<plugin id>:<row id>") with the items the plugin put there, if the plugin is on.
fn plugin_row(state: &State, index: &BuildIndex, key: &str) -> Option<Row> {
    let graph = &state.graph;
    // Plugin ids never hold a colon; row ids may.
    let (pid, rid) = key.split_once(':')?;
    let p = state.plugins.iter().find(|p| p.id == pid && p.enabled)?;
    let spec = plugin_rows(state, p).into_iter().find(|r| r.id == rid)?;
    let items = graph.plugin_row(&p.id, &spec.id);
    if items.is_empty() {
        return None;
    }
    let kind = match spec.style {
        lounge_plugin_api::RowStyle::Poster => TileKind::Poster,
        lounge_plugin_api::RowStyle::Compact => TileKind::Compact,
        lounge_plugin_api::RowStyle::Landscape => TileKind::Landscape,
    };
    Some(Row {
        id: format!("plugin:{key}"),
        title: spec.title,
        kind,
        size: RowSize::M,
        badge: None,
        tiles: items.iter().take(ROW_TILES).map(|it| tile_for(graph, it, kind)).collect(),
        note: index.offline.contains(&p.id).then(|| tr(OFFLINE_NOTE)),
    })
}

/// A preview channel the user switched on, poster or landscape by what it publishes.
fn channel_row(graph: &Graph, index: &BuildIndex, channel_id: i64) -> Option<Row> {
    if !graph.layout.enabled_channels.contains(&channel_id) {
        return None;
    }
    let (id, name, items) = index.previews.iter().find(|(id, _, _)| *id == channel_id)?;
    let (id, name, items) = (*id, name.clone(), items.clone());
    if items.is_empty() {
        return None;
    }
    let portrait = items.iter().filter(|it| it.art_aspect > 0.0 && it.art_aspect < 0.9).count() * 2 > items.len();
    let kind = if portrait { TileKind::Poster } else { TileKind::Landscape };
    Some(Row {
        id: format!("channel:{id}"),
        title: channel_title(graph, id, &name, &items),
        kind,
        size: RowSize::M,
        badge: None,
        tiles: items.iter().take(ROW_TILES).map(|it| tile_for(graph, it, kind)).collect(),
        note: None,
    })
}

/// A notice tile for each plugin that is off while an app it is for is on the TV, until the
/// plugin is turned on or the notice dismissed. Pressing one opens the plugin's page. An app that
/// already fills Continue watching is offered its plugin only for the rows the plugin adds.
fn plugin_suggestions(state: &State) -> Vec<Tile> {
    let graph = &state.graph;
    let continuing = graph.continue_watching();
    state
        .plugins
        .iter()
        .filter(|p| !p.enabled)
        .filter_map(|p| {
            let id = plugin_notice(&p.id);
            if graph.layout.dismissed_notices.contains(&id) {
                return None;
            }
            // An app the person hid is one they do not want to hear about.
            let (package, app) = p
                .manifest
                .for_apps
                .iter()
                .find_map(|package| graph.get(&format!("app:{package}")).map(|app| (package.as_str(), app)))
                .filter(|(_, app)| !graph.is_hidden(&app.id))?;
            let fills = continuing.iter().any(|it| it.provider() == Some(package));
            let subtitle = if fills { what_it_adds(&p.manifest)? } else { t!("See what you were watching") };
            Some(Tile {
                id,
                kind: TileKind::Compact,
                // Translators: {plugin} is a plugin's name. The tile opens the plugin's page so it can be turned on.
                title: t!("Set up {plugin}", plugin = p.manifest.name),
                subtitle: Some(subtitle),
                artwork_path: None,
                icon_path: app.artwork.logo.clone(),
                light_argb: lounge_graph::color::HOUSELIGHT,
                progress: None,
                badge: None,
                action: format!("control:plugin:{}", p.id),
                pinned: false,
                stage_pinned: false,
                borrowed_art: false,
                art_title: None,
                opened_rank: None,
                installed_rank: None,
                provider: None,
                provider_name: None,
                hidden: false,
                time_left: None,
                glyph: None,
                on: None,
                more: None,
                also_called: None,
                part: false,
                wrap_title: false,
            })
        })
        .collect()
}

/// What a plugin's rows add, as "Adds recently added and favourites"; none when it has no rows.
fn what_it_adds(manifest: &lounge_plugin_api::Manifest) -> Option<String> {
    let rows: Vec<String> = manifest.rows.iter().map(|r| row_words(&r.title, &manifest.name)).filter(|w| !w.is_empty()).collect();
    if rows.is_empty() {
        return None;
    }
    // Translators: says what turning a plugin on brings. {rows} lists the titles of its rows, as in "Adds recently added and favourites".
    Some(t!("Adds {rows}", rows = lounge_words::list(&rows)))
}

/// A row's title as words inside a sentence: "Recently added on Jellyfin" from Jellyfin becomes
/// "recently added". English writes the first word small there, unless it has capitals of its
/// own, such as YouTube; other languages keep the title as written.
fn row_words(title: &str, plugin: &str) -> String {
    let mut words = title.trim();
    // Translators: how a row's title ends with its plugin's name, as in "Recently added on Jellyfin". That ending is left out where the plugin is already named. Keep {row} first.
    let endings = [t!("{row} on {plugin}", plugin = plugin), t!("{row} from {plugin}", plugin = plugin), t!("{row} in {plugin}", plugin = plugin)];
    for ending in &endings {
        let Some(suffix) = ending.strip_prefix("{row}") else { continue };
        let cut = words.len().saturating_sub(suffix.len());
        if cut > 0 && words.get(cut..).is_some_and(|tail| tail.to_lowercase() == suffix.to_lowercase()) {
            words = &words[..cut];
            break;
        }
    }
    let first = words.split_whitespace().next().unwrap_or("");
    if lounge_words::language() != lounge_words::SOURCE || first.chars().skip(1).any(char::is_uppercase) {
        return words.to_string();
    }
    let mut chars = words.chars();
    chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

/// The id of the notice of what Lounge lost, while there is one to show.
pub(crate) fn lost_notice_id(state: &State) -> Option<String> {
    state.lost.as_ref().map(|(what, round)| format!("notice:lost:{what}:{round}"))
}

/// Whether `id` is a notice about this TV alone: what Lounge lost on it, settings among it, its version, or the offer of Lite mode.
pub(crate) fn is_tv_notice(id: &str) -> bool {
    id.starts_with("notice:lost:") || id.starts_with(crate::backups::NOTICE) || id == NOTICE_LITE || NOTICES_VERSION.iter().any(|start| id.starts_with(start))
}

/// The notices dismissed once `incoming` comes from a phone or a backup. This TV's own notices
/// stay as this TV has them, but for one on show now, which the person may dismiss there; any
/// other such id is from another TV or another install and would hide a notice unseen.
pub(crate) fn merged_dismissals(state: &State, incoming: impl IntoIterator<Item = String>) -> HashSet<String> {
    let lost = lost_notice_id(state);
    let damage = crate::backups::shown_notice(state);
    let version = state.update.as_ref().map(|notice| update_notice(notice).id);
    let shown = |id: &String| Some(id) == lost.as_ref() || Some(id) == version.as_ref() || Some(id) == damage.as_ref() || (state.lite_offer && id == NOTICE_LITE);
    let mut merged: HashSet<String> = incoming.into_iter().filter(|id| !is_tv_notice(id) || shown(id)).collect();
    merged.extend(state.graph.layout.dismissed_notices.iter().filter(|id| is_tv_notice(id)).cloned());
    merged
}

/// Where the store notes that the offer of Lite mode was dismissed, apart from the layout so a reset keeps it.
const LITE_ANSWERED: &str = "lite_offer_answered";

/// Whether the offer of Lite mode was dismissed on this TV.
pub(crate) fn lite_offer_answered(store: &lounge_store::Store) -> bool {
    store.meta(LITE_ANSWERED).ok().flatten().is_some_and(|v| v == "1")
}

/// Notes the offer of Lite mode as dismissed for good and takes it down.
pub(crate) fn answer_lite_offer(state: &mut State) {
    if let Err(e) = state.store.set_meta(LITE_ANSWERED, "1") {
        tracing::warn!("the answer to the offer of Lite mode was not saved: {e}");
    }
    state.lite_offer = false;
}

/// The offer of Lite mode, for a TV that has been slow to draw the home on several days.
fn lite_notice() -> Row {
    notice_row(
        NOTICE_LITE,
        "Lounge",
        // Translators: the title of a tile with room for about 20 characters before it runs across; as short as the language allows. Lounge takes the blame, never the TV.
        &t!("Lounge feels slow?"),
        // Translators: under that title, with room for about 26 characters. "Lite mode" is the name of the setting, as it is in Settings, Look.
        &t!("Press to try Lite mode"),
        "control:lite",
    )
}

/// The notice that Lounge has lost the home screen or Button presses, or that a home screen it
/// switched off is back, at the very top until it is put right or dismissed. A new round has a new id, so a dismissed one comes back only then.
fn lost_notice(state: &State) -> Option<Row> {
    let id = lost_notice_id(state)?;
    if state.graph.layout.dismissed_notices.contains(&id) {
        return None;
    }
    let (title, subtitle) = match state.lost.as_ref()?.0.as_str() {
        "home" => (
            // Translators: the title of a tile with room for about 265 pixels: Lounge has stopped being what the Home button opens.
            t!("Not the home screen now"),
            // Translators: under that title; the press opens the page that puts it right.
            t!("Press to see how to put it back"),
        ),
        "home_back_on" => (
            // Translators: the title of a tile with room for about 265 pixels: a home screen that was switched off, such as the TV's own, is switched on again while Lounge is still the home screen.
            t!("Another home screen is back"),
            // Translators: under that title; the press opens the page that puts it right.
            t!("Press to see how to switch it off"),
        ),
        "buttons" => (
            // Translators: the title of a tile with room for about 265 pixels. "Button presses" is the name of the setting that lets remote buttons do new jobs.
            t!("Button presses has stopped"),
            // Translators: under that title; the press opens the page that puts it right.
            t!("Press to see how to turn it back on"),
        ),
        _ => return None,
    };
    Some(notice_row(&id, "Lounge", &title, &subtitle, "control:access"))
}

/// The notice of a new version. Each step has an id of its own, so dismissing one leaves the next to be shown.
fn update_notice(notice: &UpdateNotice) -> Row {
    match notice {
        UpdateNotice::Available { version } => {
            // Translators: a new version can be had. {version} is a version number, as in "Lounge 1.2 is out". The title of a tile with room for about 265 pixels.
            let title = t!("Lounge {version} is out", version = version);
            notice_row(&format!("notice:available:{version}"), "Lounge", &title, &t!("See what's new and get it"), "control:updates")
        }
        UpdateNotice::Ready { version } => {
            // Translators: {version} is a version number, as in "Lounge 1.2 is ready".
            let title = t!("Lounge {version} is ready", version = version);
            notice_row(&format!("notice:update:{version}"), "Lounge", &title, &t!("Press to install the update"), "control:update")
        }
        UpdateNotice::Installed { version } => {
            // Translators: Lounge has been updated. {version} is a version number, as in "Updated to 1.2". The title of a tile with room for about 265 pixels.
            let title = t!("Updated to {version}", version = version);
            notice_row(&format!("notice:updated:{version}"), "Lounge", &title, &t!("See what's new"), "control:whatsnew")
        }
    }
}

fn notice_row(id: &str, row_title: &str, title: &str, subtitle: &str, action: &str) -> Row {
    Row {
        id: id.to_string(),
        title: row_title.to_string(),
        kind: TileKind::Compact,
        size: RowSize::L,
        badge: None,
        tiles: vec![Tile {
            id: id.to_string(),
            kind: TileKind::Compact,
            title: title.to_string(),
            subtitle: Some(subtitle.to_string()),
            artwork_path: None,
            icon_path: None,
            light_argb: lounge_graph::color::HOUSELIGHT,
            progress: None,
            badge: None,
            action: action.to_string(),
            pinned: false,
            stage_pinned: false,
            borrowed_art: false,
            art_title: None,
            opened_rank: None,
            installed_rank: None,
            provider: None,
            provider_name: None,
            hidden: false,
            time_left: None,
            glyph: None,
            on: None,
            more: None,
            also_called: None,
            part: false,
            wrap_title: false,
        }],
        note: None,
    }
}

/// Every app as a tile, A to Z, each carrying its place by last opened and by arrival so the
/// screen can reorder without the times themselves, which move while something plays.
fn ranked_app_tiles(graph: &Graph, apps: &[&Item]) -> Vec<Tile> {
    let mut by_opened: Vec<usize> = (0..apps.len()).collect();
    by_opened.sort_by(|&a, &b| apps[b].last_used_ms.cmp(&apps[a].last_used_ms).then(a.cmp(&b)));
    let mut by_added: Vec<usize> = (0..apps.len()).collect();
    by_added.sort_by(|&a, &b| apps[b].added_ms.cmp(&apps[a].added_ms).then(a.cmp(&b)));
    let mut opened_rank = vec![0u32; apps.len()];
    let mut installed_rank = vec![0u32; apps.len()];
    for (rank, &i) in by_opened.iter().enumerate() {
        opened_rank[i] = rank as u32;
    }
    for (rank, &i) in by_added.iter().enumerate() {
        installed_rank[i] = rank as u32;
    }
    apps.iter()
        .enumerate()
        .map(|(i, it)| {
            let mut tile = tile_for(graph, it, TileKind::AppBanner);
            tile.opened_rank = Some(opened_rank[i]);
            tile.installed_rank = Some(installed_rank[i]);
            tile
        })
        .collect()
}

/// The last tile of Your apps: opens the All apps screen.
fn all_apps_tile(count: usize) -> Tile {
    Tile {
        id: "control:allapps".to_string(),
        kind: TileKind::AppBanner,
        // Translators: the title of a small tile with room for about 140 pixels, about nine letters. Where the screen's usual name is longer, use a shorter word for it here.
        title: tc!("a small tile", "All apps"),
        subtitle: Some(apps_counted(count)),
        artwork_path: None,
        icon_path: None,
        light_argb: lounge_graph::color::HOUSELIGHT,
        progress: None,
        badge: None,
        action: "control:allapps".to_string(),
        pinned: false,
        stage_pinned: false,
        borrowed_art: false,
        art_title: None,
        opened_rank: None,
        installed_rank: None,
        provider: None,
        provider_name: None,
        hidden: false,
        time_left: None,
        glyph: None,
        on: None,
        more: None,
        also_called: None,
        part: false,
        wrap_title: false,
    }
}

/// Whether the home offers its own ways into TV controls: the TV has them and they are not turned off.
fn tv_controls_shown(state: &State, config: &CoreConfig) -> bool {
    config.has_tv_controls && !state.graph.layout.tv_controls_off
}

fn tv_controls_tile(config: &CoreConfig) -> Tile {
    Tile {
        id: "device:tv".to_string(),
        kind: TileKind::Compact,
        // Translators: the title of a small tile with room for about 140 pixels, about nine letters. Where the sheet's usual name is longer, use a shorter word for it here.
        title: tc!("a small tile", "TV controls"),
        subtitle: Some(config.device_name.clone()),
        artwork_path: None,
        icon_path: None,
        light_argb: lounge_graph::color::HOUSELIGHT,
        progress: None,
        badge: None,
        action: "control:tv:open".to_string(),
        pinned: false,
        stage_pinned: false,
        borrowed_art: false,
        art_title: None,
        opened_rank: None,
        installed_rank: None,
        provider: None,
        provider_name: None,
        hidden: false,
        time_left: None,
        glyph: None,
        on: None,
        more: None,
        also_called: None,
        part: false,
        wrap_title: false,
    }
}

/// A channel tile shows what is on it now: programme title, time left, elapsed progress.
fn live_tile(graph: &Graph, airing: Option<&Item>, ch: &Item, now: i64) -> Tile {
    let mut tile = tile_for(graph, ch, TileKind::Landscape);
    tile.badge = Some(Badge::Live);
    match airing {
        Some(prog) => {
            tile.title = prog.title.clone();
            tile.time_left = prog.airing_end_ms.map(|end| left_text(end - now));
            tile.subtitle = Some(tile.time_left.clone().unwrap_or_else(|| channel_label(ch)));
            tile.progress = elapsed(prog, now);
            if prog.artwork.landscape.is_some() {
                tile.artwork_path = prog.artwork.landscape.clone();
            }
        }
        None => tile.subtitle = channel_number(ch),
    }
    // A channel whose logo fills the tile as its picture does not wear it in the corner too. The
    // picture is the channel's, lent to the programme, and already says the channel's name, so
    // the tile does not say it again.
    if tile.artwork_path.is_some() && tile.artwork_path == ch.artwork.landscape {
        tile.icon_path = None;
        tile.borrowed_art = true;
        tile.art_title = past_the_name(&tile.title, &ch.title).map(str::to_string);
    }
    tile
}

/// What a title says beyond its channel's name, when it starts with that name: "Wicked Tuna:
/// Big Fish" on Wicked Tuna says "Big Fish", and "COPS" on COPS says nothing more. After a
/// name of one word a space is not enough unless an episode's number follows, since "Wild
/// Kratts" on a channel called Wild is a title of its own.
fn past_the_name<'a>(title: &'a str, name: &str) -> Option<&'a str> {
    let name = name.trim();
    let (head, rest) = title.split_at_checked(name.len())?;
    if name.is_empty() || head.to_lowercase() != name.to_lowercase() {
        return None;
    }
    let spaced = rest.trim_start();
    if let Some(after) = spaced.strip_prefix([':', '-', '–', '—', '|', '：', '｜']) {
        return Some(after.trim_start());
    }
    let after_a_space = spaced.len() < rest.len() && (name.contains(char::is_whitespace) || numbers_an_episode(spaced));
    (spaced.is_empty() || after_a_space).then_some(spaced)
}

/// Whether text opens with a season or episode number: "S5 E3", "Season 2", "Ep 4", "12".
fn numbers_an_episode(text: &str) -> bool {
    let word = text.split_whitespace().next().unwrap_or("").trim_end_matches([':', ',', '.']).to_ascii_lowercase();
    let numbered = |prefix: &str| word.strip_prefix(prefix).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    matches!(word.as_str(), "season" | "series" | "episode" | "ep" | "part") || ["", "s", "e", "ep"].into_iter().any(numbered)
}

/// "2 ABC": number and name together, under a programme title.
fn channel_label(ch: &Item) -> String {
    match &ch.subtitle {
        Some(number) if !number.is_empty() => format!("{number} {}", ch.title),
        _ => ch.title.clone(),
    }
}

/// "Channel 2" under the channel's own name, when nothing is known about what is on.
fn channel_number(ch: &Item) -> Option<String> {
    match &ch.subtitle {
        // Translators: names a channel by its number when nothing more is known about it.
        Some(number) if !number.is_empty() => Some(t!("Channel {number}", number = number)),
        _ => None,
    }
}

fn elapsed(prog: &Item, now: i64) -> Option<f32> {
    let (s, e) = (prog.airing_start_ms?, prog.airing_end_ms?);
    if e <= s {
        return None;
    }
    Some(((now - s) as f32 / (e - s) as f32).clamp(0.0, 1.0))
}

/// The app whose pictures stand in for a session that brought none of its own: a live stream
/// from 7plus has no key art, so its tile wears the 7plus banner.
pub(crate) fn lender<'a>(graph: &'a Graph, it: &Item) -> Option<&'a Item> {
    if it.kind != ItemKind::MediaSession || it.artwork.landscape.is_some() {
        return None;
    }
    graph.get(&format!("app:{}", it.owner.as_deref()?)).filter(|app| app.artwork.landscape.is_some())
}

pub(crate) fn tile_for(graph: &Graph, it: &Item, kind: TileKind) -> Tile {
    let lent = lender(graph, it);
    let art = lent.map(|app| &app.artwork).unwrap_or(&it.artwork);
    let artwork = match kind {
        TileKind::Poster => art.poster.clone().or_else(|| art.landscape.clone()),
        TileKind::Landscape | TileKind::AppBanner => art.landscape.clone().or_else(|| art.poster.clone()),
        TileKind::Compact => None,
    };
    let badge = if it.flags.is_live {
        Some(Badge::Live)
    } else if it.flags.is_new {
        Some(Badge::New)
    } else if matches!(it.kind, ItemKind::Input | ItemKind::Device) && it.flags.connected {
        Some(Badge::Connected)
    } else {
        None
    };
    let subtitle = match it.kind {
        ItemKind::Resume | ItemKind::MediaSession => Some(content_meta(graph, it)),
        ItemKind::Program if it.flags.watch_next => Some(content_meta(graph, it)),
        // An episode in a row leads with where it falls: "S2 E3, Honeydew".
        ItemKind::Program => match (&it.season, &it.episode, &it.subtitle) {
            // Translators: a season and an episode by number, as short as they are written, then the episode's name: "S2 E4, Honeydew".
            (Some(s), Some(e), Some(sub)) => Some(t!("S{season} E{episode}, {title}", season = s, episode = e, title = sub)),
            // Translators: a season and an episode by number, as short as they are written: "S2 E4".
            (Some(s), Some(e), None) => Some(t!("S{season} E{episode}", season = s, episode = e)),
            // A season with no name of its own goes by its number.
            (Some(s), None, None) => Some(t!("Season {season}", season = s)),
            _ => it.subtitle.clone(),
        },
        _ => it.subtitle.clone(),
    }
    .filter(|line| says_more(line, &it.title));
    Tile {
        id: it.id.clone(),
        kind,
        title: it.title.clone(),
        subtitle,
        artwork_path: artwork,
        icon_path: art.logo.clone(),
        light_argb: lent.map(|app| app.light()).unwrap_or_else(|| it.light()),
        progress: it.progress,
        badge,
        action: match &it.deep_link {
            // Said outright, so search can leave out a tile that would only open search again,
            // and a screen knows a tile opens a sheet before it is pressed.
            DeepLink::Control(c) if c.starts_with("search:") || c.starts_with("sheet:") => format!("control:{c}"),
            // A plugin's tile to read has no action, so a screen can tell it opens nothing.
            DeepLink::None if it.kind == ItemKind::Program && it.channel_id.is_none() && it.source.starts_with("plugin:") => String::new(),
            _ => format!("open:{}", it.id),
        },
        // Only an app itself is pinned; a programme from a pinned app is not.
        pinned: it.kind == ItemKind::App && it.package().is_some_and(|p| graph.layout.pinned_apps.iter().any(|x| x == p)),
        stage_pinned: graph.layout.stage_pins.iter().any(|x| x == &it.id),
        borrowed_art: lent.is_some(),
        art_title: None,
        opened_rank: None,
        installed_rank: None,
        provider: None,
        provider_name: None,
        // The screens draw and say this themselves; as a second line it would be searched like a title.
        hidden: graph.is_hidden(&it.id),
        time_left: it.progress.and_then(|p| remaining_text(it, p)),
        glyph: it.glyph.clone(),
        on: it.on,
        more: it.more.as_ref().and_then(|m| it.source.strip_prefix("plugin:").map(|plugin| format!("{plugin}:{m}"))),
        also_called: it.own_title.clone(),
        part: it.kind == ItemKind::Program && (it.season.is_some() || it.episode.is_some()),
        wrap_title: it.flags.wrap_title,
    }
}

/// "S2 E4, Netflix": where you are, and which app has it (commas, never dots: DESIGN.md §4.2).
/// Whether a line under a title adds to it: one that is empty or only repeats the title does not.
fn says_more(line: &str, title: &str) -> bool {
    let line = line.trim();
    !line.is_empty() && line.to_lowercase() != title.trim().to_lowercase()
}

fn content_meta(graph: &Graph, it: &Item) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(se) = season_episode_short(it) {
        parts.push(se);
    } else if it.kind == ItemKind::MediaSession {
        if let Some(s) = &it.subtitle {
            parts.push(s.clone());
        }
    }
    if let Some(app) = app_label(graph, it) {
        if parts.last() != Some(&app) {
            parts.push(app);
        }
    }
    parts.join(lounge_words::comma())
}

fn app_label(graph: &Graph, it: &Item) -> Option<String> {
    let pkg = it.package()?;
    Some(
        graph
            .get(&format!("app:{pkg}"))
            .map(|app| app.title.clone())
            .unwrap_or_else(|| pkg.rsplit('.').next().unwrap_or(pkg).to_string()),
    )
}

fn season_episode_short(it: &Item) -> Option<String> {
    match (&it.season, &it.episode) {
        // Translators: a season and an episode by number, as short as they are written: "S2 E4".
        (Some(s), Some(e)) => Some(t!("S{season} E{episode}", season = s, episode = e)),
        (None, Some(e)) => Some(t!("Episode {episode}", episode = e)),
        (Some(s), None) => Some(t!("Season {season}", season = s)),
        (None, None) => None,
    }
}

/// "Season 2, Episode 4: Honeydew": where an episode falls and what it is called, as far as
/// each is known.
fn episode_line(it: &Item) -> Option<String> {
    Some(match (&it.season, &it.episode, &it.subtitle) {
        // Translators: {title} is the episode's name.
        (Some(s), Some(e), Some(sub)) => t!("Season {season}, Episode {episode}: {title}", season = s, episode = e, title = sub),
        (Some(s), Some(e), None) => t!("Season {season}, Episode {episode}", season = s, episode = e),
        // Translators: {title} is the episode's name.
        (None, Some(e), Some(sub)) => t!("Episode {episode}: {title}", episode = e, title = sub),
        (None, Some(e), None) => t!("Episode {episode}", episode = e),
        // Translators: {title} is the name of what is on.
        (Some(s), None, Some(sub)) => t!("Season {season}: {title}", season = s, title = sub),
        (Some(s), None, None) => t!("Season {season}", season = s),
        (None, None, sub) => return sub.clone(),
    })
}

fn build_stage(state: &State, index: &BuildIndex, now: i64, hour_local: u32, config: &CoreConfig) -> Stage {
    let graph = &state.graph;
    let candidates = &index.stage;
    let mut spotlights = Vec::with_capacity(candidates.len() + 1);
    let mut strip = Vec::with_capacity(candidates.len() + 1);
    for &it in candidates {
        spotlights.push(spotlight_for(graph, index, it, now, hour_local));
        let kind = if it.kind == ItemKind::App { TileKind::AppBanner } else { TileKind::Landscape };
        let tile = if it.kind == ItemKind::Channel { live_tile(graph, index.airing(it), it, now) } else { provided(tile_for(graph, it, kind), graph, index, it) };
        strip.push(tile);
    }
    // With Your apps off the home, the strip ends with the way to every app instead.
    if !row_shown(state, "apps") && !graph.every_app().is_empty() {
        let tile = all_apps_tile(graph.every_app().len());
        spotlights.push(StageSpotlight {
            id: tile.id.clone(),
            kind: crate::SpotlightKind::App,
            category: t!("Your apps"),
            title: t!("All apps"),
            // Translators: "there" is the All apps screen. OK is the remote's centre button.
            lines: vec![tile.subtitle.clone().unwrap_or_default(), t!("Hold OK on an app there to pin it")],
            progress: None,
            artwork_path: None,
            backdrop_path: None,
            icon_path: None,
            light_argb: lounge_graph::color::HOUSELIGHT,
            primary: StageAction { label: t!("Open"), action: tile.action.clone() },
            secondary: None,
            explanation: None,
            framed: true,
            art_aspect: 0.0,
            glow_argb: Vec::new(),
            focal_y: 0.5,
            source: None,
            source_icon_path: None,
        });
        strip.push(tile);
    }
    if tv_controls_shown(state, config) {
        spotlights.push(StageSpotlight {
            id: "device:tv".to_string(),
            kind: crate::SpotlightKind::Device,
            category: t!("Your TV"),
            title: t!("TV controls"),
            lines: vec![t!("Turn the TV on, switch inputs and change the sound")],
            progress: None,
            artwork_path: None,
            backdrop_path: None,
            icon_path: None,
            light_argb: lounge_graph::color::HOUSELIGHT,
            primary: StageAction {
                label: t!("Open TV controls"),
                action: "control:tv:open".to_string(),
            },
            secondary: None,
            explanation: None,
            framed: true,
            art_aspect: 0.0,
            glow_argb: Vec::new(),
            focal_y: 0.5,
            source: None,
            source_icon_path: None,
        });
        strip.push(tv_controls_tile(config));
    }
    Stage { spotlights, strip }
}

fn spotlight_for(graph: &Graph, index: &BuildIndex, it: &Item, now: i64, hour_local: u32) -> StageSpotlight {
    let airing = index.airing(it);
    // Translators: a button that goes on with what was being watched.
    let go_on = || t!("Continue");
    // Translators: a button that starts a programme, a film or a channel.
    let watch = || t!("Watch");
    // Translators: a button that starts a game.
    let play = || tc!("games", "Play");
    // Translators: a button that opens an app or a picture.
    let open = || t!("Open");
    // Translators: a button that switches the TV to an input, such as an HDMI port.
    let switch = || t!("Switch");
    let (category, primary_label) = match it.kind {
        // With no length there is no place to go on from, and OK only opens the app.
        ItemKind::MediaSession if it.duration_ms.is_none() => (t!("Continue watching"), open()),
        ItemKind::Resume | ItemKind::MediaSession => (t!("Continue watching"), go_on()),
        ItemKind::Channel => (t!("Live now"), watch()),
        ItemKind::Game => (t!("Games"), play()),
        // Translators: stands above a picture on the Stage, saying what kind of thing it is.
        ItemKind::Wallpaper => (t!("Pictures"), open()),
        ItemKind::Input | ItemKind::Device => (t!("Inputs"), switch()),
        ItemKind::Program => {
            if !it.flags.watch_next {
                // Translators: stands above a programme on the Stage, as something to watch this evening.
                (t!("Tonight"), watch())
            } else if it.flags.is_new {
                // Translators: stands above a film or show on the Stage that an app has newly added.
                (t!("New for you"), watch())
            } else {
                // Translators: stands above the next episode or film in line, on the Stage.
                (t!("Up next"), watch())
            }
        }
        ItemKind::App => {
            if it.flags.is_game {
                (t!("Games"), play())
            } else if it.last_used_ms.is_some() {
                // Translators: stands above an app on the Stage that was opened lately.
                (t!("Jump back in"), open())
            } else {
                (t!("Your apps"), open())
            }
        }
    };

    let mut title = it.title.clone();
    let mut progress = it.progress;
    let lent = lender(graph, it);
    let mut artwork = lent.map(|app| app.artwork.clone()).unwrap_or_else(|| it.artwork.clone());
    let mut lines = Vec::new();
    // Where OK will take you sits in its own chip, not among the lines (DESIGN.md §5.1).
    let mut source = app_label(graph, it);
    let mut source_icon = it.package().and_then(|pkg| graph.get(&format!("app:{pkg}"))).and_then(|app| app.artwork.logo.clone());
    if let Some(rest) = it.source.strip_prefix("plugin:") {
        source = Some(index.plugin_name(rest));
        source_icon = (index.plugin_icon)(rest);
    }
    match it.kind {
        ItemKind::Channel => {
            // The channel's spotlight is what it is showing now; the chip is the channel itself.
            source = Some(channel_label(it));
            source_icon = it.artwork.logo.clone();
            if let Some(prog) = airing {
                title = prog.title.clone();
                progress = elapsed(prog, now);
                if prog.artwork.hero.is_some() || prog.artwork.landscape.is_some() {
                    artwork.hero = prog.artwork.hero.clone();
                    artwork.landscape = prog.artwork.landscape.clone();
                    artwork.backdrop = prog.artwork.backdrop.clone().or(artwork.backdrop);
                    artwork.glow = prog.artwork.glow.clone();
                    artwork.focal_y = prog.artwork.focal_y;
                }
                // The programme's own line (an episode title, the game being played), then how long is left.
                if let Some(s) = prog.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
                    lines.push(s.to_string());
                }
                if let Some(end) = prog.airing_end_ms {
                    lines.push(left_text(end - now));
                }
            }
        }
        ItemKind::Resume | ItemKind::Program | ItemKind::Wallpaper => {
            lines.extend(episode_line(it));
            if let Some(p) = it.progress {
                if let Some(remaining) = remaining_text(it, p) {
                    lines.push(remaining);
                }
            }
        }
        ItemKind::MediaSession => {
            if let Some(s) = &it.subtitle {
                if Some(s) != source.as_ref() {
                    lines.push(s.clone());
                }
            }
        }
        ItemKind::App | ItemKind::Game => {
            source = None;
            source_icon = None;
            if let Some(s) = &it.subtitle {
                lines.push(s.clone());
            }
            if let Some(used) = it.last_used_ms {
                lines.push(ago_text(now - used));
            }
        }
        ItemKind::Input | ItemKind::Device => {
            source = None;
            source_icon = None;
            if let Some(s) = &it.subtitle {
                lines.push(s.clone());
            }
        }
    }

    lines.retain(|line| says_more(line, &title));

    let secondary = match it.kind {
        ItemKind::App | ItemKind::Game => Some(StageAction {
            label: t!("App info"),
            action: format!("info:{}", it.id),
        }),
        _ => None,
    };
    let kind = match it.kind {
        ItemKind::App => {
            if it.flags.is_game {
                crate::SpotlightKind::Game
            } else {
                crate::SpotlightKind::App
            }
        }
        ItemKind::Game => crate::SpotlightKind::Game,
        ItemKind::Channel => crate::SpotlightKind::Channel,
        ItemKind::Input | ItemKind::Device => crate::SpotlightKind::Device,
        ItemKind::Program | ItemKind::Resume | ItemKind::MediaSession | ItemKind::Wallpaper => crate::SpotlightKind::Content,
    };
    // A borrowed banner sits in its frame like the app's own would; blown up it would be a logo wall.
    let framed = matches!(it.kind, ItemKind::App | ItemKind::Game | ItemKind::Input | ItemKind::Device) || it.framed_art() || lent.is_some();
    let kind = if lent.is_some() { crate::SpotlightKind::App } else { kind };
    StageSpotlight {
        id: it.id.clone(),
        kind,
        category,
        title,
        lines,
        progress,
        artwork_path: artwork.hero.clone().or_else(|| artwork.landscape.clone()).or_else(|| artwork.poster.clone()),
        backdrop_path: artwork.backdrop.clone(),
        icon_path: artwork.logo.clone(),
        light_argb: lent.map(|app| app.light()).unwrap_or_else(|| it.light()),
        primary: StageAction {
            label: primary_label,
            action: format!("open:{}", it.id),
        },
        secondary,
        explanation: {
            let source_name = it.source.strip_prefix("plugin:").map(|id| index.plugin_name(id)).unwrap_or_else(|| it.source.clone());
            let habit = it.package().and_then(|p| index.habits.get(p));
            lounge_graph::rank::explanation(it, now, hour_local, &source_name, habit, index.clock_24h)
        },
        framed,
        art_aspect: it.art_aspect,
        glow_argb: if framed { Vec::new() } else { lounge_graph::color::glow_stops(&artwork.glow, GLOW_STOPS) },
        focal_y: artwork.focal_y,
        source,
        source_icon_path: source_icon,
    }
}

fn remaining_text(it: &Item, progress: f32) -> Option<String> {
    let total = match (it.duration_ms, it.airing_start_ms, it.airing_end_ms) {
        (Some(d), _, _) if d > 0 => d as f32,
        (_, Some(s), Some(e)) if e > s => (e - s) as f32,
        _ => return None,
    };
    let left_ms = ((1.0 - progress.clamp(0.0, 1.0)) * total) as i64;
    Some(left_text(left_ms))
}

/// "23 minutes left", "1 hour 20 minutes left": durations are spelled out (DESIGN.md §10).
fn left_text(left_ms: i64) -> String {
    let minutes = (left_ms as f64 / 60_000.0).round() as i64;
    if minutes <= 0 {
        return t!("Almost finished");
    }
    match (minutes / 60, minutes % 60) {
        (0, m) => tn!(m, "{n} minute left", "{n} minutes left"),
        (h, 0) => tn!(h, "{n} hour left", "{n} hours left"),
        (h, m) => {
            // Translators: fills {hours} in "{hours} {minutes} left".
            let hours = tn!(h, "{n} hour", "{n} hours");
            // Translators: fills {minutes} in "{hours} {minutes} left".
            let minutes = tn!(m, "{n} minute", "{n} minutes");
            // Translators: how much of a programme is left. {hours} is "1 hour" and {minutes} "20 minutes", in your language.
            t!("{hours} {minutes} left", hours = hours, minutes = minutes)
        }
    }
}

fn ago_text(ms: i64) -> String {
    let minutes = (ms / 60_000).max(0);
    match minutes {
        m if m < 2 => t!("Opened just now"),
        m if m < 60 => tn!(m, "Opened {n} minute ago", "Opened {n} minutes ago"),
        m if m < 120 => t!("Opened an hour ago"),
        m if m < 1440 => tn!(m / 60, "Opened {n} hour ago", "Opened {n} hours ago"),
        m if m < 2880 => t!("Opened yesterday"),
        m => tn!(m / 1440, "Opened {n} day ago", "Opened {n} days ago"),
    }
}

pub(crate) fn local_hour(now_ms: i64, utc_offset_minutes: i32) -> u32 {
    let local = now_ms + utc_offset_minutes as i64 * 60_000;
    (((local / 3_600_000) % 24 + 24) % 24) as u32
}

/// Actions are `<verb>:<target>`; verbs: `open`, `info`, `control`, `permission`, `media`.
pub(crate) fn perform(inner: &Inner, action: &str) -> Result<Performed, CoreError> {
    perform_for(inner, action, false).map(|did| Performed { say: did.say })
}

/// As [perform]. With `here`, a sheet or a live picture is not opened on the TV: it is handed
/// back for the phone that pressed to show.
pub(crate) fn perform_for(inner: &Inner, action: &str, here: bool) -> Result<Did, CoreError> {
    wait_for_graph(inner);
    let (verb, target) = action
        .split_once(':')
        .ok_or_else(|| CoreError::UnknownAction {
            action: action.to_string(),
        })?;
    let unknown = || CoreError::UnknownAction {
        action: action.to_string(),
    };
    let platform_err = |e: crate::PlatformError| CoreError::Platform { detail: e.to_string() };
    {
        // In Kids mode a press opens what the mode allows and works what is playing, no more.
        let state = inner.state.lock();
        if state.kids.on {
            if verb == "open" && crate::kids::rest(&state).is_some() {
                return Err(CoreError::Kids { detail: t!("Kids mode's time is up for now.") });
            }
            let allowed = match verb {
                "open" => crate::kids::allows(&state, &crate::kids::allowed(&state), target),
                "media" => true,
                _ => false,
            };
            if !allowed {
                return Err(CoreError::Kids { detail: t!("That isn't part of Kids mode.") });
            }
        }
    }
    match verb {
        "open" => {
            let (link, told) = {
                let state = inner.state.lock();
                if let Some(plugin) = plugin_of(target, state.graph.get(target).map(|it| it.source.as_str())) {
                    *inner.opened_plugin.lock() = Some(plugin);
                }
                // What the home is told was opened: the thing, and the app it opens in.
                let told = state.graph.get(target).map(|it| {
                    let package = it.package().map(str::to_string);
                    // The app is named as its maker names it, which is what an automation knows it by.
                    let app = package.as_deref().and_then(|p| {
                        state.graph.every_app().into_iter().find(|a| a.package() == Some(p)).map(|a| a.own_title.clone().unwrap_or_else(|| a.title.clone()))
                    });
                    (it.title.clone(), app, package)
                });
                let link = match state.graph.get(target) {
                    // A schedule entry with nothing of its own to open plays through its channel.
                    Some(it) if it.deep_link == DeepLink::None && it.channel_id.is_some() => {
                        it.channel_id.and_then(|c| state.graph.channel_for(c)).map(|ch| ch.deep_link.clone()).unwrap_or(DeepLink::None)
                    }
                    Some(it) => it.deep_link.clone(),
                    None => inner.search_links.lock().get(target).cloned().ok_or_else(unknown)?,
                };
                (link, told)
            };
            let did = dispatch_for(inner, link.clone(), here)?;
            // What a phone shows on its own screen was not opened on the TV.
            if did.shows.is_none() {
                note_channel(inner, target, &link);
                if let Some((title, app, package)) = told {
                    inner.tell.opened(&title, app.as_deref(), package.as_deref());
                }
            }
            Ok(did)
        }
        "info" => {
            let package = {
                let state = inner.state.lock();
                state
                    .graph
                    .get(target)
                    .and_then(|it| it.package().map(|p| p.to_string()))
                    .ok_or_else(unknown)?
            };
            inner.platform.open_app_info(package).map_err(platform_err).map(done)
        }
        // A live picture is only ever opened by its own tile, never by a control from outside.
        "control" if target.starts_with("live:") => Err(unknown()),
        "control" if here && target.starts_with("sheet:") => Ok(Did { say: None, shows: Some(target.to_string()) }),
        "control" => inner.platform.control(target.to_string()).map_err(platform_err).map(done),
        // A link shared from the phone: Android picks the app that owns it.
        "url" if target.starts_with("http://") || target.starts_with("https://") => {
            inner.platform.view_uri(target.to_string()).map_err(platform_err).map(done)
        }
        // The notice of settings lost with a damaged database.
        "damage" => crate::backups::answer(inner, target).map(|say| Did { say, shows: None }).map_err(|detail| CoreError::Platform { detail }),
        "permission" => inner.platform.request_permission(target.to_string()).map_err(platform_err).map(done),
        "media" => {
            let (package, command) = target.rsplit_once(':').ok_or_else(unknown)?;
            inner
                .platform
                .media_command(package.to_string(), command.to_string())
                .map_err(platform_err)
                .map(done)
        }
        _ => Err(unknown()),
    }
}

/// Remembers the channel that opening `target` led to, for Live now and the guide. The home is
/// not rebuilt for it: that happens on the way back from the channel. Kids mode leaves no trace.
fn note_channel(inner: &Inner, target: &str, link: &DeepLink) {
    let mut state = inner.state.lock();
    if state.kids.on {
        return;
    }
    let Some(id) = state.graph.channel_opened(target, link).map(|ch| ch.id.clone()) else { return };
    let at = state.graph.note_opened(&id, now_ms());
    if let Err(e) = state.store.set_channel_opened(&id, at) {
        tracing::error!("could not store the channel opened: {e}");
    }
}

/// A press that worked and has nothing to say.
fn done(_: ()) -> Did {
    Did::default()
}

/// What a press did, and what it left for the one who pressed to show.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Did {
    pub say: Option<String>,
    /// A sheet or a live picture, as the control that opens it, kept back for a phone.
    pub shows: Option<String>,
}

/// Whether a control opens something a phone can show on its own screen.
fn phone_shows(control: &str) -> bool {
    control.starts_with("sheet:") || control.starts_with("live:")
}

/// Asks a plugin for a new address for the live picture it is showing at `url`. Only a picture
/// a tile or a sheet opened can be asked about, with the action that opened it.
pub(crate) fn live_again(inner: &Inner, plugin: &str, url: &str) -> Result<String, CoreError> {
    let none = || CoreError::Plugin { detail: t!("The picture has no address now.") };
    let action = inner.plugins.live_action(plugin, url).filter(|action| !action.is_empty()).ok_or_else(none)?;
    let pressed = std::time::Instant::now();
    let resolved = inner.plugins.press(plugin, &action).map_err(|detail| CoreError::Plugin { detail })?;
    let fresh = resolved.live.clone().ok_or_else(none)?;
    crate::plugins::note_live(inner, plugin, &fresh, &action, resolved.sent_with_live(), pressed);
    Ok(fresh)
}

/// The plugin an opened item came from: a home item's source, or a plugin search tile's id.
fn plugin_of(target: &str, source: Option<&str>) -> Option<String> {
    match source {
        Some(source) => source.strip_prefix("plugin:").map(str::to_string),
        None => target.strip_prefix("search:").and_then(|t| t.split_once(':')).map(|(plugin, _)| plugin.to_string()),
    }
}

/// Block briefly until the worker has loaded the stored graph.
pub(crate) fn wait_for_graph(inner: &Inner) {
    let mut state = inner.state.lock();
    if !state.loaded {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !state.loaded {
            if inner.loaded.wait_until(&mut state, deadline).timed_out() {
                break;
            }
        }
    }
}

pub(crate) fn dispatch(inner: &Inner, link: DeepLink) -> Result<Performed, CoreError> {
    dispatch_for(inner, link, false).map(|did| Performed { say: did.say })
}

/// As [dispatch]. With `here`, a sheet or a live picture is handed back, not opened on the TV.
pub(crate) fn dispatch_for(inner: &Inner, link: DeepLink, here: bool) -> Result<Did, CoreError> {
    let platform_err = |e: crate::PlatformError| CoreError::Platform { detail: e.to_string() };
    match link {
        DeepLink::LaunchApp { package, activity } => {
            inner.platform.launch_app(package.clone(), activity).map_err(platform_err)?;
            // An app opened from here counts as used even when usage access is off.
            inner.enqueue_job(crate::worker::Job::Usage(vec![crate::AppUsage { package, last_used_ms: now_ms() }]));
            Ok(Did::default())
        }
        DeepLink::ViewUri(uri) => inner.platform.view_uri(uri).map_err(platform_err).map(done),
        DeepLink::ViewOrLaunch { uri, package } => match inner.platform.view_uri(uri) {
            Ok(()) => Ok(Did::default()),
            Err(_) => inner.platform.launch_app(package, String::new()).map_err(platform_err).map(done),
        },
        DeepLink::Play { url, title, start_ms, headers, audio } => {
            inner.platform.play_stream(url, title, start_ms, headers.into_iter().collect(), audio).map_err(platform_err).map(done)
        }
        DeepLink::PluginResolve { plugin, action } => {
            let pressed = std::time::Instant::now();
            let resolved = inner.plugins.press(&plugin, &action).map_err(|detail| CoreError::Plugin { detail })?;
            let link = if let Some(url) = &resolved.play {
                crate::worker::play_link(&resolved, url, resolved.title.clone().unwrap_or_default())
            } else if let (Some(uri), Some(pkg)) = (resolved.view.clone(), resolved.fallback_launch.clone()) {
                DeepLink::ViewOrLaunch { uri, package: pkg }
            } else if let Some(uri) = resolved.view {
                DeepLink::ViewUri(uri)
            } else if let Some(pkg) = resolved.launch {
                DeepLink::LaunchApp { package: pkg, activity: String::new() }
            } else if let Some(query) = resolved.search {
                DeepLink::Control(format!("search:{query}"))
            } else if let Some(sheet) = &resolved.sheet {
                DeepLink::Control(crate::worker::sheet_control(&plugin, sheet))
            } else if let Some(url) = &resolved.live {
                // The action stays here, so only the core can ask the plugin for the address again.
                crate::plugins::note_live(inner, &plugin, url, &action, resolved.sent_with_live(), pressed);
                DeepLink::Control(crate::worker::live_control(&plugin, resolved.title.as_deref().unwrap_or_default(), url))
            } else {
                DeepLink::None
            };
            let on_phone = here && matches!(&link, DeepLink::Control(c) if phone_shows(c));
            if matches!(&link, DeepLink::LaunchApp { .. } | DeepLink::ViewUri(_) | DeepLink::ViewOrLaunch { .. } | DeepLink::Play { .. }) {
                // Another app comes up, where what the plugin shows may change, so the plugin is
                // refreshed on the way back. A row of its sheet counts as its tile does.
                *inner.opened_plugin.lock() = Some(plugin.clone());
            } else if link == DeepLink::None || on_phone {
                // Nothing was opened on the TV, so there is nothing to come back from.
                let mut opened = inner.opened_plugin.lock();
                if opened.as_deref() == Some(plugin.as_str()) {
                    *opened = None;
                }
            }
            let say = resolved.say;
            dispatch_for(inner, link, here).map(|did| Did { say, ..did })
        }
        DeepLink::None => Ok(Did::default()),
        DeepLink::SwitchInput(id) => inner.platform.switch_input(id).map_err(platform_err).map(done),
        DeepLink::Tune(uri) => inner.platform.tune(uri).map_err(platform_err).map(done),
        DeepLink::Control(cmd) if here && phone_shows(&cmd) => {
            // A picture a tile names outright has no action behind it. It is noted as shown, so
            // the phone may fetch it, and it cannot be asked for anew.
            if let Some((plugin, _, url)) = crate::worker::live_parts(&cmd) {
                if inner.plugins.live_action(plugin, url).is_none() {
                    crate::plugins::note_live(inner, plugin, url, "", Default::default(), std::time::Instant::now());
                }
            }
            Ok(Did { say: None, shows: Some(cmd) })
        }
        DeepLink::Control(cmd) => inner.platform.control(cmd).map_err(platform_err).map(done),
    }
}

#[cfg(test)]
pub(crate) mod tests;
