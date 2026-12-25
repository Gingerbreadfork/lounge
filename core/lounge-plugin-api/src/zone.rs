//! How a named time zone's clock runs, as the TV tells a plugin that asks.

/// The setting key that returns how the clock of a time zone runs, when the zone's name in the
/// time zone database follows it, as in `$zone:America/New_York`. The answer is what
/// [ZoneClock::parse] reads. Nothing for a name the TV does not know, and on Lounge 1.1.1 and older.
pub const ZONE_SETTING: &str = "$zone:";

/// The longest name of a time zone that is answered for, in bytes.
pub const ZONE_NAME_BYTES: usize = 64;

/// The most changes one zone's answer may hold.
pub const ZONE_CHANGES: usize = 512;

/// The most time zones one call of a plugin may ask after. Further questions get nothing.
pub const ZONE_ASKS: u32 = 64;

/// The furthest a clock may be from UTC, in minutes.
const FURTHEST_MINUTES: i32 = 18 * 60;

/// How far past now an answer reaches, in milliseconds: ten years.
const AHEAD_MS: i64 = 3_652 * 86_400_000;

/// Whether `name` is shaped like a name of the time zone database, such as `Europe/Paris` or
/// `Etc/GMT+5`: letters, digits and `_ - +` in parts with `/` between, a letter first.
pub fn is_zone_name(name: &str) -> bool {
    let shaped = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'));
    name.len() <= ZONE_NAME_BYTES && name.starts_with(|first: char| first.is_ascii_alphabetic()) && name.split('/').all(shaped)
}

/// The span an answer covers when asked at `now_ms`, as its first and last moments in epoch
/// milliseconds: from the start of 1970 to ten years on.
pub fn zone_span(now_ms: i64) -> (i64, i64) {
    (0, now_ms.max(0).saturating_add(AHEAD_MS))
}

/// How a time zone's clock runs: how far it is from UTC before its first change, and each
/// change. After the last change the clock stays as that change left it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZoneClock {
    /// Minutes from UTC before the first change.
    pub first: i32,
    /// Each change in order: its moment in epoch milliseconds and the minutes from UTC from then on.
    pub changes: Vec<(i64, i32)>,
}

impl ZoneClock {
    /// Whether there are no more changes than an answer may hold, they are in order, and every
    /// clock is within 18 hours of UTC.
    pub fn sound(&self) -> bool {
        let near = |minutes: i32| (-FURTHEST_MINUTES..=FURTHEST_MINUTES).contains(&minutes);
        self.changes.len() <= ZONE_CHANGES && near(self.first) && self.changes.iter().all(|change| near(change.1)) && self.changes.windows(2).all(|pair| pair[0].0 < pair[1].0)
    }

    /// Reads an answer: numbers with spaces between, the first clock's minutes from UTC and then
    /// a moment and the minutes from then on for each change, as in `60 1806195600000 120`.
    /// Nothing for anything else.
    pub fn parse(text: &str) -> Option<ZoneClock> {
        let mut numbers = text.split_ascii_whitespace();
        let first = numbers.next()?.parse().ok()?;
        let mut changes = Vec::new();
        while let Some(at_ms) = numbers.next() {
            changes.push((at_ms.parse().ok()?, numbers.next()?.parse().ok()?));
        }
        Some(ZoneClock { first, changes }).filter(ZoneClock::sound)
    }

    /// The answer as [Self::parse] reads it.
    pub fn text(&self) -> String {
        let mut text = self.first.to_string();
        for (at_ms, minutes) in &self.changes {
            text.push_str(&format!(" {at_ms} {minutes}"));
        }
        text
    }

    /// The minutes from UTC of the clock in force from the change before `index`.
    fn minutes(&self, index: usize) -> i32 {
        if index == 0 { self.first } else { self.changes[index - 1].1 }
    }

    /// How far the zone's clock is from UTC at a moment, in minutes.
    pub fn offset_at(&self, ms: i64) -> i32 {
        self.minutes(self.changes.partition_point(|change| change.0 <= ms))
    }

    /// The moment the zone's clock reads `wall_ms`, a reading counted in milliseconds as if it
    /// were on UTC. A time the clock skips as it goes forward is read on the clock from before
    /// the change, and one it shows twice is the first of the two.
    pub fn moment(&self, wall_ms: i64) -> i64 {
        let reach = i64::from(FURTHEST_MINUTES) * 60_000;
        let at = |index: usize| wall_ms.saturating_sub(i64::from(self.minutes(index)) * 60_000);
        // A clock that ended more than 18 hours before this reading cannot show it.
        let mut index = self.changes.partition_point(|change| change.0 <= wall_ms.saturating_sub(reach));
        loop {
            let begins = if index == 0 { i64::MIN } else { self.changes[index - 1].0 };
            let ends = self.changes.get(index).map_or(i64::MAX, |change| change.0);
            if at(index) < begins {
                return at(index.saturating_sub(1));
            }
            if index == self.changes.len() || at(index) < ends {
                return at(index);
            }
            index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;
    // Sunday 14 March 2027 at 07:00 UTC and Sunday 7 November 2027 at 06:00 UTC.
    const SPRING: i64 = 1_805_007_600_000;
    const AUTUMN: i64 = 1_825_567_200_000;

    fn new_york() -> ZoneClock {
        ZoneClock { first: -300, changes: vec![(SPRING, -240), (AUTUMN, -300)] }
    }

    #[test]
    fn a_zone_s_name_is_shaped_like_one_of_the_database() {
        for name in ["Europe/Paris", "America/Argentina/ComodRivadavia", "Etc/GMT+5", "Etc/GMT-14", "EST5EDT", "UTC", "America/Port-au-Prince", "a"] {
            assert!(is_zone_name(name), "{name}");
        }
        let long = format!("A/{}", "b".repeat(ZONE_NAME_BYTES - 1));
        for name in ["", "/Europe/Paris", "Europe/Paris/", "Europe//Paris", "../etc/passwd", "Europe/../Paris", "Europe\\Paris", "Europe/Par is", "Europe/Paris\n", "Europe/Paris\0", "5/Paris", "+05:00", "Europe/Pariſ", "W. Europe Standard Time", long.as_str()] {
            assert!(!is_zone_name(name), "{name:?}");
        }
        assert!(is_zone_name(&long[..ZONE_NAME_BYTES]));
    }

    #[test]
    fn an_answer_is_read_back_as_it_was_written() {
        let clock = new_york();
        assert_eq!(clock.text(), "-300 1805007600000 -240 1825567200000 -300");
        assert_eq!(ZoneClock::parse(&clock.text()), Some(clock));
        assert_eq!(ZoneClock::parse(" 540\n"), Some(ZoneClock { first: 540, changes: Vec::new() }));
        let many = |count: usize| ZoneClock { first: 0, changes: (0..count as i64).map(|at| (at, 60)).collect() }.text();
        assert!(ZoneClock::parse(&many(ZONE_CHANGES)).is_some());
        for wrong in ["", "soon", "60 1806195600000", "60 5 120 5 60", "60 9 120 5 60", "1081", "0 5 -1081", "0 5 six", "0 5.5 60", many(ZONE_CHANGES + 1).as_str()] {
            assert_eq!(ZoneClock::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn a_span_runs_from_1970_to_ten_years_on() {
        assert_eq!(zone_span(1_798_000_000_000), (0, 1_798_000_000_000 + 3_652 * 24 * HOUR));
        assert_eq!(zone_span(-5).1, 3_652 * 24 * HOUR);
        assert_eq!(zone_span(i64::MAX).1, i64::MAX);
    }

    #[test]
    fn a_clock_is_as_far_from_utc_as_its_last_change_says() {
        let clock = new_york();
        assert_eq!((clock.offset_at(i64::MIN), clock.offset_at(SPRING - 1), clock.offset_at(SPRING)), (-300, -300, -240));
        assert_eq!((clock.offset_at(AUTUMN - 1), clock.offset_at(AUTUMN), clock.offset_at(i64::MAX)), (-240, -300, -300));
        assert_eq!(ZoneClock { first: 345, changes: Vec::new() }.offset_at(0), 345);
    }

    #[test]
    fn a_reading_is_the_moment_its_clock_shows_it() {
        let clock = new_york();
        // The clock's reading of a moment, counted as if it were on UTC.
        let wall = |ms: i64| ms + i64::from(clock.offset_at(ms)) * 60_000;
        for ms in [0, SPRING - 1, SPRING, SPRING + HOUR, AUTUMN - 2 * HOUR, AUTUMN - HOUR - 1, AUTUMN + HOUR, AUTUMN + 5 * HOUR] {
            assert_eq!(clock.moment(wall(ms)), ms, "{ms}");
        }
        // Half past two is skipped that morning in March, and is read on the clock from before.
        let skipped = SPRING - 5 * HOUR + HOUR / 2;
        assert_eq!(clock.moment(skipped), SPRING + HOUR / 2);
        assert_eq!(wall(clock.moment(skipped)), skipped + HOUR);
        // Half past one comes twice that morning in November, and the first of the two is meant.
        let twice = AUTUMN - 5 * HOUR + HOUR / 2;
        assert_eq!(clock.moment(twice), AUTUMN - HOUR / 2);
        assert_eq!((wall(AUTUMN - HOUR / 2), wall(AUTUMN + HOUR / 2)), (twice, twice));
        // A clock that never changes, and readings no clock could hold, neither loop nor overflow.
        let fixed = ZoneClock { first: -600, changes: Vec::new() };
        assert_eq!(fixed.moment(0), 10 * HOUR);
        assert_eq!((fixed.moment(i64::MAX), clock.moment(i64::MIN)), (i64::MAX, i64::MIN + 5 * HOUR));
    }

    #[test]
    fn a_clock_far_ahead_of_utc_is_looked_for_far_enough_back() {
        // Fourteen hours ahead of UTC until its summer ends, and thirteen from then on.
        let change = 1_000 * HOUR;
        let apia = ZoneClock { first: 840, changes: vec![(change, 780)] };
        // The half hour before the change comes twice, and the first of the two is meant.
        let twice = change + 14 * HOUR - HOUR / 2;
        assert_eq!(apia.moment(twice), change - HOUR / 2);
        assert_eq!(apia.moment(twice - HOUR), change - HOUR - HOUR / 2);
        assert_eq!(apia.moment(twice + HOUR), change + HOUR + HOUR / 2);
        // The same far behind UTC, where a reading is of a later moment.
        let behind = ZoneClock { first: -660, changes: vec![(change, -720)] };
        assert_eq!(behind.moment(change - 11 * HOUR - HOUR / 2), change - HOUR / 2);
        assert_eq!(behind.moment(change - 11 * HOUR + HOUR / 2), change + HOUR + HOUR / 2);
    }

    #[test]
    fn a_clock_that_jumps_a_day_is_read_like_any_other() {
        // Samoa left out 30 December 2011, going from ten hours behind UTC to fourteen ahead.
        let jump = 1_325_239_200_000;
        let samoa = ZoneClock { first: -600, changes: vec![(jump, 840)] };
        let noon_of_the_lost_day = jump - 10 * HOUR + 12 * HOUR;
        assert_eq!(samoa.moment(noon_of_the_lost_day), jump + 12 * HOUR);
        assert_eq!(samoa.moment(jump + 14 * HOUR), jump);
        assert_eq!(samoa.moment(jump - 10 * HOUR - 1), jump - 1);
    }
}
