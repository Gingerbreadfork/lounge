//! The clocks of time zones a calendar names without describing, which the TV is asked for by
//! the names the time zone database gives them.

use lounge_plugin_sdk::{self as sdk, host, ZoneClock};
use std::cell::RefCell;
use std::rc::Rc;

/// On each line a name Windows and Outlook give a time zone, then the time zone database's.
const WINDOWS: &str = include_str!("windows_zones.txt");
/// The notice those names are licensed under, kept in the module so it goes wherever they do.
#[used]
static ZONES_LICENSE: &str = include_str!("../ZONES-LICENSE");

/// Zones the time zone database has renamed, each with the older name that a TV with older
/// data knows it by.
const RENAMED: [(&str, &str); 3] = [("Europe/Kyiv", "Europe/Kiev"), ("America/Nuuk", "America/Godthab"), ("Pacific/Kanton", "Pacific/Enderbury")];
/// The database's names with no `/` in them that stand for one place or one set of clocks,
/// one on each line. Bare abbreviations such as EST are left out, since each is used for more
/// than one clock.
const PLAIN: &str = include_str!("plain_zones.txt");
/// The database's names for UTC and for Greenwich's clock, which needs no asking after.
const UTC: [&str; 9] = ["UTC", "GMT", "UCT", "Universal", "Zulu", "Greenwich", "GMT0", "GMT+0", "GMT-0"];
/// The most questions one refresh puts to the TV, which is fewer than the TV answers in one call.
const MOST_ASKED: usize = 48;
/// The longest name a calendar gives a zone that is looked into.
pub const MOST_NAME: usize = 120;

/// The names the time zone database may know the zone a calendar calls `tzid` by, likeliest
/// first: the name as written, what follows a maker's prefix such as
/// `/freeassociation.sourceforge.net/`, or the zone a Windows name stands for.
fn names(tzid: &str) -> Vec<String> {
    let tzid = alone(tzid);
    let mut names: Vec<String> = Vec::new();
    if tzid.len() > MOST_NAME {
        return names;
    }
    let windows = WINDOWS.lines().filter(|line| !line.starts_with('#')).filter_map(|line| line.split_once(';'));
    if let Some((_, zone)) = windows.into_iter().find(|(windows, _)| windows.eq_ignore_ascii_case(tzid)) {
        names.push(zone.to_string());
    } else if let Some(path) = tzid.strip_prefix('/') {
        // A zone's own name is the last two or three parts of such a path, or all of it.
        let parts: Vec<&str> = path.split('/').collect();
        names.extend([3, 2].into_iter().filter(|count| parts.len() >= *count).map(|count| parts[parts.len() - count..].join("/")));
    } else if tzid.contains('/') || PLAIN.lines().any(|plain| plain == tzid && !plain.starts_with('#')) {
        names.push(tzid.to_string());
    }
    for (new, old) in RENAMED {
        if let Some(at) = names.iter().position(|name| name == new) {
            names.insert(at + 1, old.to_string());
        }
    }
    names.retain(|name| sdk::is_zone_name(name));
    names
}

/// `tzid` without the spaces round it, and without a slash set before a name of one part.
fn alone(tzid: &str) -> &str {
    let tzid = tzid.trim();
    tzid.strip_prefix('/').filter(|name| !name.contains('/')).unwrap_or(tzid)
}

/// A number for the part of a zone's clock that times up to `until_ms` are read on, which
/// stays the same while that part does.
pub fn sum(clock: &ZoneClock, until_ms: i64) -> u64 {
    let mix = |sum: u64, word: i64| (sum ^ word as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    let changes = clock.changes.iter().take_while(|change| change.0 <= until_ms);
    changes.fold(mix(0xcbf2_9ce4_8422_2325, i64::from(clock.first)), |sum, (at_ms, minutes)| mix(mix(sum, *at_ms), i64::from(*minutes)))
}

/// What the TV says, in one refresh, of the zones its calendars name. Each name is asked
/// after once, and only so many are.
#[derive(Default)]
pub struct Zones {
    told: RefCell<Vec<(String, Option<Rc<ZoneClock>>)>>,
}

impl Zones {
    /// The clock of the zone a calendar calls `tzid`, or nothing where the TV knows none by
    /// any name it may have.
    pub fn clock(&self, tzid: &str) -> Option<Rc<ZoneClock>> {
        let name = alone(tzid);
        let name = name.get(..4).filter(|start| start.eq_ignore_ascii_case("Etc/")).map_or(name, |_| &name[4..]);
        if UTC.iter().any(|utc| name.eq_ignore_ascii_case(utc)) {
            return Some(Rc::new(ZoneClock::default()));
        }
        names(tzid).iter().find_map(|name| self.ask(name))
    }

    fn ask(&self, name: &str) -> Option<Rc<ZoneClock>> {
        if let Some((_, told)) = self.told.borrow().iter().find(|(asked, _)| asked == name) {
            return told.clone();
        }
        if self.told.borrow().len() >= MOST_ASKED {
            return None;
        }
        let told = host::zone(name).map(Rc::new);
        self.told.borrow_mut().push((name.to_string(), told.clone()));
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_is_asked_after_by_the_names_the_database_may_have_for_it() {
        let named = |tzid: &str| names(tzid);
        assert_eq!(named("America/New_York"), ["America/New_York"]);
        assert_eq!(named(" America/Argentina/Buenos_Aires "), ["America/Argentina/Buenos_Aires"]);
        assert_eq!(named("Etc/GMT+5"), ["Etc/GMT+5"]);
        assert_eq!((named("EST5EDT"), named("Japan"), named("NZ-CHAT")), (vec!["EST5EDT".to_string()], vec!["Japan".to_string()], vec!["NZ-CHAT".to_string()]));
        // What Windows and Outlook call a zone, whatever its case.
        assert_eq!(named("Eastern Standard Time"), ["America/New_York"]);
        assert_eq!(named("w. europe standard time"), ["Europe/Berlin"]);
        assert_eq!(named("AUS Eastern Standard Time"), ["Australia/Sydney"]);
        // A maker's prefix before the zone's own name, which has two parts or three.
        assert_eq!(named("/freeassociation.sourceforge.net/Europe/Berlin"), ["Europe/Berlin"]);
        assert_eq!(named("/mozilla.org/20050126_1/Europe/Berlin"), ["Europe/Berlin"]);
        // A slash before the zone's own name and nothing more.
        assert_eq!(named("/America/New_York"), ["America/New_York"]);
        assert_eq!(named("/America/Argentina/Buenos_Aires"), ["America/Argentina/Buenos_Aires", "Argentina/Buenos_Aires"]);
        assert_eq!(named("/Europe/Kyiv"), ["Europe/Kyiv", "Europe/Kiev"]);
        assert_eq!(named("/Japan"), ["Japan"]);
        assert_eq!(named("/softwarestudio.org/Olson_20011030_5/America/Indiana/Indianapolis"), ["America/Indiana/Indianapolis", "Indiana/Indianapolis"]);
        // A zone that was renamed is asked after by its older name too.
        assert_eq!(named("Europe/Kyiv"), ["Europe/Kyiv", "Europe/Kiev"]);
        assert_eq!(named("/citadel.org/20250101_1/America/Nuuk"), ["America/Nuuk", "America/Godthab"]);
        // A name on a screen, an abbreviation, a zone made up by its calendar and a name that
        // could be no zone's are asked after by no name.
        let long = format!("Europe/{}", "x".repeat(MOST_NAME));
        for tzid in ["(UTC-05:00) Eastern Time (US & Canada)", "EST", "PST", "IST", "BST", "japan", "Customized Time Zone", "", "/", "/Europe", "//", "Europe/Par is", "../../etc/passwd", "GMT+0100", long.as_str()] {
            assert!(named(tzid).is_empty(), "{tzid:?}: {:?}", named(tzid));
        }
    }

    #[test]
    fn every_plain_name_is_asked_after_as_it_is_written() {
        let plain: Vec<&str> = PLAIN.lines().filter(|line| !line.starts_with('#')).collect();
        assert!(plain.len() > 30 && PLAIN.starts_with("# Names of the time zone database "));
        for name in plain {
            assert!(sdk::is_zone_name(name) && !name.contains('/'), "{name}");
            assert_eq!(names(name), [name]);
        }
        // An abbreviation and a name for UTC are not among them.
        assert!(["EST", "MST", "HST", "UCT", "GMT0", "Zulu"].iter().all(|name| names(name).is_empty()));
    }

    #[test]
    fn every_windows_name_stands_for_a_zone_that_can_be_asked_after() {
        let rows: Vec<(&str, &str)> = WINDOWS.lines().filter(|line| !line.starts_with('#')).map(|line| line.split_once(';').unwrap()).collect();
        assert!(rows.len() > 130 && WINDOWS.starts_with("# Written by tools/windows-zones.py from Unicode CLDR "));
        for (windows, zone) in rows {
            assert!(sdk::is_zone_name(zone) && !windows.contains('/'), "{windows}");
            assert_eq!(names(windows), [zone], "{windows}");
        }
        assert!(ZONES_LICENSE.starts_with("UNICODE LICENSE V3"));
    }

    #[test]
    fn the_database_s_names_for_utc_are_read_as_utc_with_no_asking() {
        let zones = Zones::default();
        for name in ["Zulu", "Greenwich", "UCT", "Universal", "GMT0", "GMT+0", "Etc/Zulu", "etc/greenwich", "/UTC", " /Zulu "] {
            assert_eq!(zones.clock(name).as_deref(), Some(&ZoneClock::default()), "{name}");
        }
        assert!(zones.told.borrow().is_empty());
    }

    #[test]
    fn a_clock_s_sum_follows_only_the_part_that_is_read() {
        let clock = |changes: &[(i64, i32)]| ZoneClock { first: -300, changes: changes.to_vec() };
        let known = sum(&clock(&[(100, -240), (200, -300)]), 250);
        // A change past what is read makes no difference, and nor does where the reading stops.
        assert_eq!(sum(&clock(&[(100, -240), (200, -300), (300, -240)]), 250), known);
        assert_eq!(sum(&clock(&[(100, -240), (200, -300), (300, -240)]), 299), known);
        // A change within it does, whether it moved, is new or is to another offset.
        for other in [clock(&[(100, -240), (201, -300)]), clock(&[(100, -240)]), clock(&[(100, -240), (200, -360)]), clock(&[(100, -240), (200, -300), (250, -240)]), ZoneClock { first: -240, changes: vec![(100, -240), (200, -300)] }] {
            assert_ne!(sum(&other, 250), known, "{other:?}");
        }
        assert_ne!(sum(&clock(&[]), 250), sum(&ZoneClock { first: 0, changes: Vec::new() }, 250));
    }

    #[test]
    fn a_refresh_asks_after_each_name_once_and_only_so_many() {
        let tv = sdk::testing::Host::of::<crate::Calendars>();
        tv.zone("Europe/Berlin", 60, &[]).zone("Europe/Kiev", 120, &[]).zone("Asia/Tokyo", 540, &[]);
        let zones = Zones::default();
        let first = |tzid: &str| zones.clock(tzid).map(|clock| clock.first);
        assert_eq!((first("W. Europe Standard Time"), first("/mozilla.org/20050126_1/Europe/Berlin"), first("Europe/Kyiv"), first("Europe/Rome")), (Some(60), Some(60), Some(120), None));
        assert_eq!(zones.told.borrow().len(), 4);
        for n in 0..MOST_ASKED {
            first(&format!("Made/Up_{n}"));
        }
        assert_eq!(zones.told.borrow().len(), MOST_ASKED);
        // What was told before the last question still stands, and nothing new is asked.
        assert_eq!((first("Europe/Berlin"), first("Asia/Tokyo")), (Some(60), None));
    }
}
