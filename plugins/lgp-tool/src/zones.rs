//! Answers a plugin that asks how a time zone's clock runs, as a TV does from Android's time
//! zone data, from the copy of the time zone database built into this tool.

use jiff::tz::{Offset, TimeZoneDatabase};
use jiff::Timestamp;
use lounge_plugin_api::{zone_span, ZoneClock, ZONE_CHANGES};

fn minutes(offset: Offset) -> i32 {
    offset.seconds().div_euclid(60)
}

/// How the clock of `zone` runs over the span a TV asked at `now_ms` answers for. Nothing for
/// a name the database does not hold just as written, as a TV knows a zone by its exact name.
pub fn clock(zone: &str, now_ms: i64) -> Option<ZoneClock> {
    let known = TimeZoneDatabase::bundled().get(zone).ok()?;
    if known.is_unknown() || known.iana_name() != Some(zone) {
        return None;
    }
    let (from_ms, until_ms) = zone_span(now_ms);
    let from = Timestamp::from_millisecond(from_ms).ok()?;
    let first = minutes(known.to_offset(from));
    let (mut changes, mut last) = (Vec::new(), first);
    for change in known.following(from).take_while(|change| change.timestamp().as_millisecond() <= until_ms) {
        // A change of the zone's name or of seconds alone leaves the minutes as they were.
        let now = minutes(change.offset());
        if now != last {
            changes.push((change.timestamp().as_millisecond(), now));
            last = now;
        }
    }
    (changes.len() <= ZONE_CHANGES).then_some(ZoneClock { first, changes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz::TimeZone;
    use lounge_plugin_api::is_zone_name;

    // Friday 25 December 2026 at noon UTC.
    const NOW: i64 = 1_798_200_000_000;
    const HOUR: i64 = 3_600_000;

    #[test]
    fn a_zone_s_clock_is_told_as_a_tv_tells_it() {
        let new_york = clock("America/New_York", NOW).unwrap();
        assert!(new_york.text().starts_with("-300 9961200000 -240 25682400000 -300 "), "{}", new_york.text());
        // The two changes of 2027, and none past ten years on.
        assert!(new_york.text().contains(" 1805007600000 -240 1825567200000 -300 "));
        let last = new_york.changes.last().unwrap().0;
        assert!(last <= zone_span(NOW).1 && last > zone_span(NOW).1 - 366 * 24 * HOUR);
        assert_eq!(clock("Asia/Tokyo", NOW).unwrap().text(), "540");
        assert_eq!(clock("UTC", NOW).unwrap().text(), "0");
        assert_eq!(clock("Etc/GMT+5", NOW).unwrap().text(), "-300");
        // An old name for a zone is answered for like the new.
        assert_eq!(clock("Asia/Calcutta", NOW), clock("Asia/Kolkata", NOW));
        for unknown in ["", "america/new_york", "Nowhere/Known", "Etc/Unknown", "UTC+5", "+05:00", "Eastern Standard Time", "../UTC"] {
            assert_eq!(clock(unknown, NOW), None, "{unknown:?}");
        }
        // The span moves with the moment asked at, and what it already held stays as it was.
        let earlier = clock("America/New_York", NOW - 400 * 24 * HOUR).unwrap();
        assert!(earlier.changes.len() < new_york.changes.len() && new_york.changes.starts_with(&earlier.changes));
    }

    #[test]
    fn the_calendar_plugin_s_windows_names_stand_for_zones_the_database_has() {
        let rows = include_str!("../../calendar/src/windows_zones.txt").lines().filter(|line| !line.starts_with('#'));
        let unknown: Vec<&str> = rows.filter(|row| row.split_once(';').is_none_or(|(_, zone)| clock(zone, NOW).is_none())).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    #[test]
    fn the_calendar_plugin_s_plain_names_are_zones_the_database_has() {
        let names = include_str!("../../calendar/src/plain_zones.txt").lines().filter(|line| !line.starts_with('#'));
        let unknown: Vec<&str> = names.filter(|name| clock(name, NOW).is_none()).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    /// What the database itself says `zone`'s clock reads at `ms`, as minutes from UTC, or
    /// nothing where its offset is not of whole minutes.
    fn said(zone: &TimeZone, ms: i64) -> Option<i32> {
        let offset = zone.to_offset(Timestamp::from_millisecond(ms).unwrap());
        (offset.seconds() % 60 == 0).then(|| minutes(offset))
    }

    /// The moment the database itself says `zone`'s clock reads `wall_ms`, with a skipped time
    /// taken as after the gap and a repeated one as its first.
    fn moment(zone: &TimeZone, wall_ms: i64) -> i64 {
        let reading = TimeZone::UTC.to_datetime(Timestamp::from_millisecond(wall_ms).unwrap());
        zone.to_ambiguous_timestamp(reading).compatible().unwrap().as_millisecond()
    }

    #[test]
    fn every_zone_s_arithmetic_agrees_with_the_database() {
        let (from_ms, until_ms) = zone_span(NOW);
        let around = [-26 * HOUR, -3 * HOUR - 1, -2 * HOUR, -HOUR - 1, -HOUR, -HOUR / 2, -1, 0, 1, HOUR / 4, HOUR / 2, HOUR - 1, HOUR, 2 * HOUR, 3 * HOUR + 1, 26 * HOUR];
        let (mut zones, mut checked) = (0, 0u64);
        for name in TimeZoneDatabase::bundled().available() {
            let name = name.as_str();
            let zone = TimeZoneDatabase::bundled().get(name).unwrap();
            let Some(clock) = clock(name, NOW) else { panic!("{name} is not answered for") };
            assert!(is_zone_name(name) && clock.sound(), "{name}");
            assert_eq!(ZoneClock::parse(&clock.text()).as_ref(), Some(&clock), "{name}");
            zones += 1;
            // A moment's offset, and the moment of the reading the zone's own clock gives it.
            let mut check = |ms: i64| {
                let Some(offset) = said(&zone, ms).filter(|_| (from_ms..=until_ms).contains(&ms)) else { return };
                assert_eq!(clock.offset_at(ms), offset, "{name} at {ms}");
                // The clocks either side might read it too, so each of their readings is tried.
                for minutes in [offset, clock.offset_at(ms - 27 * HOUR), clock.offset_at(ms + 27 * HOUR)] {
                    let wall_ms = ms + i64::from(minutes) * 60_000;
                    let expected = moment(&zone, wall_ms);
                    // A clock of odd seconds nearby is told in whole minutes, and so is left out.
                    let whole = [-27 * HOUR, 0, 27 * HOUR].iter().all(|by| said(&zone, expected + by).is_some());
                    if whole && (from_ms + 30 * HOUR..=until_ms - 30 * HOUR).contains(&expected) {
                        assert_eq!(clock.moment(wall_ms), expected, "{name} reading {wall_ms}");
                        checked += 1;
                    }
                }
            };
            for (at_ms, _) in &clock.changes {
                around.iter().for_each(|by| check(at_ms + by));
            }
            // And through the years between, at a step that lands on every hour of the day.
            let mut ms = from_ms;
            while ms < until_ms {
                check(ms);
                ms += 11 * 24 * HOUR + 7 * HOUR + 13 * 60_000;
            }
        }
        assert!(zones > 400 && checked > 1_000_000, "{zones} zones, {checked} readings");
    }
}
