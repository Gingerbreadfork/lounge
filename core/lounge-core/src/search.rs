//! Plugin search for the TV's search screen: the search plugins are asked on the thread that
//! answers presses, their answers become rows of tiles, and each tile remembers what it opens.

use crate::plugins::{channel_key, PluginJob, ReadyItem, SearchGroup};
use crate::worker::{plugin_link, ArtPlan};
use crate::{Badge, Inner, Row, RowSize, Tile, TileKind};
use lounge_artwork::Style;
use lounge_graph::{DeepLink, Facts};
use lounge_plugin_api::{ItemKind as PluginItemKind, FACT_GENRES, FACT_SUMMARY};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Longest the screen waits for every plugin to answer.
const WAIT: Duration = Duration::from_secs(20);
/// How many results stay openable. Past that the ones found longest ago are forgotten.
const LINKS_KEPT: usize = 600;

/// What a search found behind one tile: what it opens, and what is known of it that is not drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub link: DeepLink,
    pub facts: Option<Facts>,
    pub duration_ms: Option<i64>,
}

/// What searches found, by tile id, so a result stays openable after later searches.
#[derive(Default)]
pub(crate) struct SearchLinks {
    links: HashMap<String, Found>,
    /// The ids in the order they were last found, oldest first.
    order: VecDeque<String>,
}

impl SearchLinks {
    pub fn get(&self, id: &str) -> Option<&DeepLink> {
        self.links.get(id).map(|found| &found.link)
    }

    /// What is known of a result beyond its tile, and how long it runs.
    pub fn about(&self, id: &str) -> Option<(Option<&Facts>, Option<i64>)> {
        self.links.get(id).map(|found| (found.facts.as_ref(), found.duration_ms))
    }

    fn keep(&mut self, found: HashMap<String, Found>) {
        for (id, link) in found {
            if self.links.insert(id.clone(), link).is_some() {
                self.order.retain(|kept| kept != &id);
            }
            self.order.push_back(id);
        }
        while self.order.len() > LINKS_KEPT {
            if let Some(oldest) = self.order.pop_front() {
                self.links.remove(&oldest);
            }
        }
    }
}

pub(crate) fn run(inner: &Inner, query: &str) -> Vec<Row> {
    // In Kids mode a search keeps to what is on the home, which is already only what is allowed.
    if query.chars().count() < 2 || inner.state.lock().kids.on {
        return Vec::new();
    }
    let generation = inner.plugins.search_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (reply, answers) = crossbeam_channel::bounded(1);
    let job = PluginJob::Search { query: query.to_string(), generation, reply };
    if inner.plugins.call(job).is_err() {
        return Vec::new();
    }
    let groups = answers.recv_timeout(WAIT).unwrap_or_default();
    if inner.plugins.search_generation.load(Ordering::SeqCst) != generation {
        return Vec::new();
    }
    rows_for(inner, groups)
}

fn rows_for(inner: &Inner, groups: Vec<SearchGroup>) -> Vec<Row> {
    let mut plan = ArtPlan::new();
    let mut wants = Vec::new();
    for g in &groups {
        let kind = row_kind(&g.items);
        let picks: Vec<Option<usize>> = g
            .items
            .iter()
            .map(|r| match kind {
                TileKind::Poster => plan.want(r.poster.as_deref().or(r.thumbnail.as_deref()), Style::Poster),
                TileKind::Compact => plan.want(r.logo.as_deref(), Style::Logo),
                _ => plan.want(r.thumbnail.as_deref().or(r.poster.as_deref()), Style::Landscape),
            })
            .collect();
        wants.push((kind, picks));
    }
    let art = plan.run(&inner.state, 48).results;

    let mut links: HashMap<String, Found> = HashMap::new();
    let mut rows = Vec::new();
    {
        let state = inner.state.lock();
        for (g, (kind, picks)) in groups.iter().zip(wants) {
            let mut tiles = Vec::new();
            for (r, pick) in g.items.iter().zip(picks) {
                let it = &r.item;
                let link = match plugin_link(&g.plugin, it) {
                    // A result that only opens search again is no result.
                    Some(DeepLink::Control(c)) if c.starts_with("search:") => None,
                    // A programme with no action of its own plays through its channel.
                    Some(DeepLink::None) => it
                        .channel_id
                        .as_deref()
                        .and_then(|c| state.graph.channel_for(channel_key(&g.plugin, c)))
                        .map(|ch| ch.deep_link.clone()),
                    other => other,
                };
                let Some(link) = link else { continue };
                let id = format!("search:{}:{}", g.plugin, it.id);
                let prepared = pick.and_then(|i| art[i].as_ref());
                tiles.push(Tile {
                    id: id.clone(),
                    kind,
                    title: it.title.clone(),
                    subtitle: it.subtitle.clone().or_else(|| it.channel_name.clone()),
                    artwork_path: prepared.filter(|_| kind != TileKind::Compact).map(|p| p.path.clone()),
                    icon_path: prepared.filter(|_| kind == TileKind::Compact).map(|p| p.path.clone()),
                    light_argb: it
                        .tint
                        .as_deref()
                        .filter(|_| it.on != Some(false))
                        .and_then(crate::screensavers::parse_color)
                        .map(lounge_graph::color::light_from_tint)
                        .or_else(|| prepared.map(|p| lounge_graph::light_from_palette(&p.palette)))
                        .unwrap_or(lounge_graph::color::HOUSELIGHT),
                    progress: it.progress,
                    badge: (it.kind == PluginItemKind::Channel).then_some(Badge::Live),
                    action: format!("open:{id}"),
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
                    glyph: it.glyph.as_deref().map(|g| g.trim().to_ascii_lowercase()).filter(|g| !g.is_empty() && g.len() <= 32),
                    on: it.on,
                    more: None,
                    also_called: None,
                    part: false,
                    wrap_title: it.wrap_title,
                });
                links.insert(id, Found { link, facts: Facts::kept(it.year, &it.genres, it.summary.as_deref(), FACT_GENRES, FACT_SUMMARY), duration_ms: it.duration_ms });
            }
            if !tiles.is_empty() {
                rows.push(Row { id: format!("search:plugin:{}", g.plugin), title: g.plugin_name.clone(), kind, size: RowSize::M, badge: None, tiles, note: None });
            }
        }
    }
    // What earlier searches found stays openable for a while: an answer from Ask AI may still
    // show a result after a later search.
    inner.search_links.lock().keep(links);
    rows
}

/// Posters when most results have one, compact tiles when most have only a logo, else landscape.
fn row_kind(items: &[ReadyItem]) -> TileKind {
    let most = |n: usize| n * 2 > items.len();
    if most(items.iter().filter(|r| r.poster.is_some()).count()) {
        TileKind::Poster
    } else if most(items.iter().filter(|r| r.poster.is_none() && r.thumbnail.is_none() && (r.logo.is_some() || r.item.glyph.is_some())).count()) {
        TileKind::Compact
    } else {
        TileKind::Landscape
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(poster: bool, thumbnail: bool, logo: bool) -> ReadyItem {
        let pic = |has: bool, name: &str| has.then(|| format!("/art/{name}.png"));
        ReadyItem { item: Default::default(), poster: pic(poster, "p"), thumbnail: pic(thumbnail, "t"), logo: pic(logo, "l") }
    }

    #[test]
    fn what_was_found_longest_ago_is_forgotten_first() {
        let found = |ids: std::ops::Range<usize>| ids.map(|n| (format!("search:p:{n}"), Found { link: DeepLink::None, facts: None, duration_ms: None })).collect::<HashMap<_, _>>();
        let has = |kept: &SearchLinks, ids: std::ops::Range<usize>| ids.filter(|n| kept.get(&format!("search:p:{n}")).is_some()).count();
        let mut kept = SearchLinks::default();
        kept.keep(found(0..10));
        kept.keep(found(10..LINKS_KEPT));
        assert_eq!(has(&kept, 0..LINKS_KEPT), LINKS_KEPT);
        // Found again, the first ten are the newest, so ten of the others make way.
        kept.keep(found(0..10));
        kept.keep(found(LINKS_KEPT..LINKS_KEPT + 10));
        assert_eq!(has(&kept, 0..10), 10);
        assert_eq!(has(&kept, LINKS_KEPT..LINKS_KEPT + 10), 10);
        assert_eq!(has(&kept, 10..LINKS_KEPT), LINKS_KEPT - 20);
        assert_eq!((kept.links.len(), kept.order.len()), (LINKS_KEPT, LINKS_KEPT));
    }

    #[test]
    fn a_row_takes_the_shape_most_of_its_results_have_pictures_for() {
        assert_eq!(row_kind(&[result(true, false, false), result(true, true, false), result(false, true, false)]), TileKind::Poster);
        assert_eq!(row_kind(&[result(false, false, true), result(false, false, true), result(false, true, false)]), TileKind::Compact, "stations with only their logo");
        assert_eq!(row_kind(&[result(false, true, true), result(false, true, true)]), TileKind::Landscape, "a logo beside a thumbnail is not the picture");
        assert_eq!(row_kind(&[result(false, false, false)]), TileKind::Landscape);
    }
}
