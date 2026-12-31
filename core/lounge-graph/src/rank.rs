//! Deterministic, explainable ordering.

use crate::{DeepLink, Item, ItemKind};
use lounge_words::t;
use std::collections::HashMap;

/// Most recently used first; items never used sort after used ones, alphabetically. Items alike
/// in both go by id, so their order is the same at every start.
pub fn by_recency_then_title(items: &mut [&Item]) {
    items.sort_by(|a, b| {
        match (b.last_used_ms, a.last_used_ms) {
            (Some(x), Some(y)) if x != y => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Greater,
            (None, Some(_)) => std::cmp::Ordering::Less,
            _ => name_key(&a.title).cmp(&name_key(&b.title)).then_with(|| a.id.cmp(&b.id)),
        }
    });
}

/// One item for each title that several sources have to continue, in the place of the first.
/// Of several, the one whose link reaches the title most directly wins: a Watch Next entry beside
/// a playing session that only opens its app, or a server's resume point beside a Trakt entry
/// that only searches for the title.
pub fn dedupe_by_title(items: &mut Vec<&Item>) {
    *items = same_titles(std::mem::take(items))
        .into_iter()
        .filter_map(|same| same.into_iter().reduce(|kept, it| if reach(it) > reach(kept) { it } else { kept }))
        .collect();
}

/// Puts together the items that are one title under several sources, each group in the place of
/// its first. Items of one name whose years differ are different titles. One with no year goes
/// with the first of its name.
pub fn same_titles(items: Vec<&Item>) -> Vec<Vec<&Item>> {
    let mut named: HashMap<String, Vec<usize>> = HashMap::new();
    let mut titles: Vec<(Option<i32>, Vec<&Item>)> = Vec::with_capacity(items.len());
    for it in items {
        let year = title_year(it);
        let namesakes = named.entry(normalise(&it.title)).or_default();
        match namesakes.iter().find(|&&i| years_agree(titles[i].0, year)) {
            Some(&i) => {
                titles[i].0 = titles[i].0.or(year);
                titles[i].1.push(it);
            }
            None => {
                namesakes.push(titles.len());
                titles.push((year, vec![it]));
            }
        }
    }
    titles.into_iter().map(|(_, same)| same).collect()
}

/// The year that tells a title from its namesakes. An app may date an episode by the day it aired
/// and not by its show, so what it says of an episode is not used.
fn title_year(it: &Item) -> Option<i32> {
    let aired = it.source == "tvprovider" && (it.season.is_some() || it.episode.is_some());
    it.facts.as_ref().and_then(|facts| facts.year).filter(|_| !aired)
}

/// Whether two years may be one title's. Services go by a festival or a release, which can be
/// a year apart.
fn years_agree(a: Option<i32>, b: Option<i32>) -> bool {
    a.zip(b).is_none_or(|(a, b)| (a - b).abs() <= 1)
}

/// How directly an item's link reaches its title: only the app, a search for the title, or the
/// title itself.
fn reach(it: &Item) -> u8 {
    match &it.deep_link {
        DeepLink::LaunchApp { .. } => 0,
        DeepLink::Control(c) if c.starts_with("search:") => 1,
        DeepLink::ViewUri(u) if u.contains("action=android.search.action.GLOBAL_SEARCH") => 1,
        _ => 2,
    }
}

/// A name as lists put it in order and titles are told apart by: in lower case, and with ё as
/// the е that Russian often writes for it.
pub fn name_key(name: &str) -> String {
    name.to_lowercase().replace('ё', "е")
}

pub(crate) fn normalise(title: &str) -> String {
    let plain: String = title.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
    name_key(&plain.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Why an item is in the spotlight, in the product's voice. `source_name` is what to call the
/// item's source, such as Jellyfin; `habit` counts the app's sittings in each local hour. A plain
/// resume point has no reason beyond its category and its button, so it gets none.
pub fn explanation(item: &Item, now_ms: i64, hour_local: u32, source_name: &str, habit: Option<&[u32; 24]>, clock_24h: bool) -> Option<String> {
    if item.kind == ItemKind::MediaSession {
        return item.last_used_ms.map(|used| played(now_ms - used));
    }
    if item.kind == ItemKind::Resume {
        return None;
    }
    if let Some(added) = item.added_ms {
        let age = now_ms - added;
        if (0..86_400_000).contains(&age) && !matches!(item.source.as_str(), "apps" | "tvprovider" | "sessions" | "inputs") {
            // Translators: {source} is the app or plugin something came from, such as Jellyfin.
            return Some(t!("Added to {source} today", source = source_name));
        }
    }
    if item.progress.is_some() {
        return None;
    }
    if let Some(hour) = habit.and_then(usual_hour) {
        let apart = (hour as i32 - hour_local as i32).rem_euclid(24);
        if apart <= 1 || apart >= 23 {
            return Some(usual_time(item.flags.is_game || item.kind == ItemKind::Game, hour, clock_24h));
        }
    }
    None
}

/// The hour of day an app is usually opened, when there is a real pattern: at least three
/// sittings in that hour and two in five of all sittings.
pub fn usual_hour(habit: &[u32; 24]) -> Option<u32> {
    let total: u32 = habit.iter().sum();
    let (hour, &count) = habit.iter().enumerate().max_by_key(|(h, c)| (**c, std::cmp::Reverse(*h)))?;
    (count >= 3 && count * 5 >= total * 2).then_some(hour as u32)
}

/// "You played this today", for something played `age_ms` ago.
fn played(age_ms: i64) -> String {
    match age_ms / 60_000 {
        m if m < 60 => t!("You played this just now"),
        m if m < 24 * 60 => t!("You played this today"),
        m if m < 48 * 60 => t!("You played this yesterday"),
        _ => t!("You played this recently"),
    }
}

/// "Because you watch at 9 pm": the hour an app is usually opened, as the TV's clock shows it.
/// A 24-hour clock says "21:00"; a 12-hour one says "9 pm", "noon" or "midnight". Chinese has a word
/// for each part of the day and not one for the afternoon, so its hour counts to 23 either way.
fn usual_time(game: bool, hour: u32, clock_24h: bool) -> String {
    if clock_24h {
        let time = format!("{hour:02}:00");
        return if game {
            // Translators: why a game is suggested. {time} is a time of day on a 24-hour clock, such as 21:00.
            t!("Because you play at {time}", time = time)
        } else {
            // Translators: why an app is suggested. {time} is a time of day on a 24-hour clock, such as 21:00.
            t!("Because you watch at {time}", time = time)
        };
    }
    let afternoon = if lounge_words::in_chinese() { hour } else { hour.saturating_sub(12) };
    match (game, hour) {
        // Translators: why a game is suggested.
        (true, 0) => t!("Because you play at midnight"),
        // Translators: why an app is suggested.
        (false, 0) => t!("Because you watch at midnight"),
        // Translators: why a game is suggested.
        (true, 12) => t!("Because you play at noon"),
        // Translators: why an app is suggested.
        (false, 12) => t!("Because you watch at noon"),
        // Translators: why a game is suggested. {hour} is an hour of the morning on a 12-hour clock, 1 to 11.
        (true, h) if h < 12 => t!("Because you play at {hour} am", hour = h),
        // Translators: why an app is suggested. {hour} is an hour of the morning on a 12-hour clock, 1 to 11.
        (false, h) if h < 12 => t!("Because you watch at {hour} am", hour = h),
        // Translators: why a game is suggested. {hour} is an hour of the afternoon or evening on a 12-hour clock, 1 to 11.
        (true, _) => t!("Because you play at {hour} pm", hour = afternoon),
        // Translators: why an app is suggested. {hour} is an hour of the afternoon or evening on a 12-hour clock, 1 to 11.
        (false, _) => t!("Because you watch at {hour} pm", hour = afternoon),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Item;

    fn it(title: &str, used: Option<i64>) -> Item {
        let mut i = Item::app(title, "M", title);
        i.last_used_ms = used;
        i
    }

    #[test]
    fn recency_then_alpha() {
        let a = it("Zeta", None);
        let b = it("Alpha", None);
        let c = it("Mid", Some(5));
        let d = it("Top", Some(9));
        let mut v = vec![&a, &b, &c, &d];
        by_recency_then_title(&mut v);
        let titles: Vec<&str> = v.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, vec!["Top", "Mid", "Alpha", "Zeta"]);
    }

    #[test]
    fn dedupe_ignores_punctuation_and_case() {
        let a = it("The Bear", None);
        let mut b = it("the bear!", None);
        b.id = "other".into();
        let mut v = vec![&a, &b];
        dedupe_by_title(&mut v);
        assert_eq!(v.len(), 1);
    }

    #[test]
    fn a_title_spelt_with_yo_or_with_ye_is_one_title() {
        let a = it("Чёрное зеркало", Some(9));
        let b = it("ЧЕРНОЕ ЗЕРКАЛО", Some(5));
        let other = it("Чёрный список", Some(3));
        let mut v = vec![&a, &b, &other];
        dedupe_by_title(&mut v);
        let titles: Vec<&str> = v.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, vec!["Чёрное зеркало", "Чёрный список"]);
        // An accent that tells two words apart still does.
        assert_ne!(normalise("Pâté"), normalise("Pate"));
    }

    #[test]
    fn yo_stands_with_ye_in_the_alphabet() {
        let names = ["Яндекс Музыка", "ёлки", "Жизнь", "Ежедневник", "Zeta", "Ёж"].map(|name| it(name, None));
        let mut v: Vec<&Item> = names.iter().collect();
        by_recency_then_title(&mut v);
        let titles: Vec<&str> = v.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, vec!["Zeta", "Ёж", "Ежедневник", "ёлки", "Жизнь", "Яндекс Музыка"]);
    }

    #[test]
    fn of_two_with_one_title_the_one_that_resumes_stays() {
        let mut session = it("The Bear", Some(9));
        session.id = "session".into();
        session.deep_link = DeepLink::LaunchApp { package: "tv.app".into(), activity: String::new() };
        let mut watch_next = it("The Bear", Some(5));
        watch_next.id = "wn".into();
        watch_next.deep_link = DeepLink::ViewUri("app://bear/s2e4".into());
        let other = it("Alien", Some(7));
        let mut v = vec![&session, &other, &watch_next];
        dedupe_by_title(&mut v);
        let ids: Vec<&str> = v.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["wn", "app:Alien"]);
    }

    #[test]
    fn a_resume_point_beats_a_search_for_the_same_title() {
        let mut trakt = it("Severance", Some(9));
        trakt.id = "trakt".into();
        trakt.deep_link = DeepLink::Control("search:Severance".into());
        let mut server = it("Severance", Some(5));
        server.id = "jellyfin".into();
        server.deep_link = DeepLink::ViewOrLaunch { uri: "intent:#Intent;end".into(), package: "org.jellyfin.androidtv".into() };
        let mut session = it("Severance", Some(3));
        session.id = "session".into();
        session.deep_link = DeepLink::LaunchApp { package: "tv.app".into(), activity: String::new() };
        let mut v = vec![&trakt, &server, &session];
        dedupe_by_title(&mut v);
        assert_eq!(v.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec!["jellyfin"]);

        let mut v = vec![&session, &trakt];
        dedupe_by_title(&mut v);
        assert_eq!(v.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec!["trakt"]);
    }

    #[test]
    fn habits_need_a_real_pattern() {
        let mut h = [0u32; 24];
        h[21] = 2;
        assert_eq!(usual_hour(&h), None);
        h[21] = 4;
        h[9] = 2;
        assert_eq!(usual_hour(&h), Some(21));
        h[13] = 9;
        assert_eq!(usual_hour(&h), Some(13));
        let even = [1u32; 24];
        assert_eq!(usual_hour(&even), None);
    }

    #[test]
    fn explanations_say_only_what_is_known() {
        let mut app = it("Netflix", Some(1_000));
        let mut habit = [0u32; 24];
        habit[21] = 5;
        assert_eq!(explanation(&app, 2_000, 21, "Apps", Some(&habit), false).as_deref(), Some("Because you watch at 9 pm"));
        assert_eq!(explanation(&app, 2_000, 21, "Apps", Some(&habit), true).as_deref(), Some("Because you watch at 21:00"));
        assert_eq!(explanation(&app, 2_000, 3, "Apps", Some(&habit), false), None);
        assert_eq!(explanation(&app, 2_000, 21, "Apps", None, false), None);
        app.source = "plugin:tv.lounge.jellyfin".into();
        app.added_ms = Some(1_500);
        assert_eq!(explanation(&app, 2_000, 21, "Jellyfin", None, false).as_deref(), Some("Added to Jellyfin today"));
    }

    #[test]
    fn a_plain_resume_point_needs_no_reason() {
        let mut resume = it("The Bear", Some(1_000));
        resume.kind = ItemKind::Resume;
        resume.progress = Some(0.4);
        assert_eq!(explanation(&resume, 2_000, 21, "Netflix", None, false), None);
        let mut program = it("Severance", Some(1_000));
        program.kind = ItemKind::Program;
        program.progress = Some(0.4);
        assert_eq!(explanation(&program, 2_000, 21, "Apple TV", None, false), None);
    }

    #[test]
    fn clock_words() {
        assert_eq!(usual_time(false, 21, false), "Because you watch at 9 pm");
        assert_eq!(usual_time(false, 9, false), "Because you watch at 9 am");
        assert_eq!(usual_time(true, 12, false), "Because you play at noon");
        assert_eq!(usual_time(false, 21, true), "Because you watch at 21:00");
        assert_eq!(usual_time(true, 7, true), "Because you play at 07:00");
        assert_eq!((usual_time(true, 21, false), usual_time(true, 9, false)), ("Because you play at 9 pm".into(), "Because you play at 9 am".into()));
        const SHIPPED: lounge_words::Catalogs = &[("ru", ""), ("zh-CN", ""), ("zh-TW", "")];
        let hours = |tag: &str| lounge_words::in_language(tag, &[SHIPPED], || [9, 21].map(|hour| usual_time(false, hour, false)));
        assert_eq!(hours("ru"), ["Because you watch at 9 am", "Because you watch at 9 pm"]);
        for chinese in ["zh-CN", "zh-TW"] {
            assert_eq!(hours(chinese), ["Because you watch at 9 am", "Because you watch at 21 pm"], "{chinese}");
        }
    }
}
