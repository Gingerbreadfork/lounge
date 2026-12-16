//! Dates and times of day without a calendar library: days counted from 1970, and a wall
//! clock's reading as a day and the seconds into it.

pub const DAY_SECS: i64 = 86_400;
pub const DAY_MS: i64 = 86_400_000;

/// The days from 1970-01-01 to a date.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The date that many days from 1970-01-01, as year, month and day.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// The day of the week, from 0 for Monday to 6 for Sunday.
pub fn weekday(days: i64) -> u32 {
    (days + 3).rem_euclid(7) as u32
}

pub fn days_in_month(year: i64, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    (days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1)) as u32
}

/// What a clock on a wall reads: the day, and the seconds since its midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wall {
    pub day: i64,
    pub secs: i64,
}

impl Wall {
    /// The moment this is read on a clock `offset_minutes` ahead of UTC, in epoch milliseconds.
    pub fn at_offset(self, offset_minutes: i32) -> i64 {
        (self.day * DAY_SECS + self.secs - i64::from(offset_minutes) * 60) * 1000
    }

    /// The reading that many seconds later.
    pub fn plus(self, secs: i64) -> Wall {
        let total = self.day * DAY_SECS + self.secs + secs;
        Wall { day: total.div_euclid(DAY_SECS), secs: total.rem_euclid(DAY_SECS) }
    }

    /// What a clock `offset_minutes` ahead of UTC reads at a moment.
    pub fn of(ms: i64, offset_minutes: i32) -> Wall {
        let secs = ms.div_euclid(1000) + i64::from(offset_minutes) * 60;
        Wall { day: secs.div_euclid(DAY_SECS), secs: secs.rem_euclid(DAY_SECS) }
    }
}

/// The TV's own clock: how far it is from UTC now, and its next change for daylight saving.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TvClock {
    pub offset: i32,
    pub next: Option<(i64, i32)>,
}

impl TvClock {
    pub fn offset_at(&self, ms: i64) -> i32 {
        match self.next {
            Some((change_ms, then)) if ms >= change_ms => then,
            _ => self.offset,
        }
    }

    /// What the TV's clock reads at a moment.
    pub fn wall(&self, ms: i64) -> Wall {
        Wall::of(ms, self.offset_at(ms))
    }

    /// The moment the TV's clock reads `wall`. A time the clock skips as it goes forward is read
    /// on the clock from before the change, and one it shows twice is the first of the two.
    pub fn moment(&self, wall: Wall) -> i64 {
        let before = wall.at_offset(self.offset);
        match self.next {
            Some((change_ms, then)) if before >= change_ms && wall.at_offset(then) >= change_ms => wall.at_offset(then),
            _ => before,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_go_to_days_and_back() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 17), 20_804);
        for days in [-800_000, -1, 0, 59, 11_016, 20_804, 30_000, 900_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        // 1970 began on a Thursday, and 17 December 2026 is one too.
        assert_eq!((weekday(0), weekday(20_804), weekday(-1)), (3, 3, 2));
        assert_eq!((days_in_month(2024, 2), days_in_month(2026, 2), days_in_month(2026, 12)), (29, 28, 31));
    }

    #[test]
    fn a_wall_clock_reads_the_moment_at_its_offset() {
        let noon = Wall { day: 20_804, secs: 12 * 3600 };
        assert_eq!(noon.at_offset(660), (20_804 * DAY_SECS + 3600) * 1000);
        assert_eq!(Wall::of(noon.at_offset(660), 660), noon);
        assert_eq!(Wall::of(-1, 0), Wall { day: -1, secs: 86_399 });
        // A clock that goes back an hour reads the later offset from the change on.
        let change = Wall { day: 20_900, secs: 3 * 3600 }.at_offset(660);
        let tv = TvClock { offset: 660, next: Some((change, 600)) };
        assert_eq!((tv.offset_at(change - 1), tv.offset_at(change)), (660, 600));
        let after = Wall { day: 20_901, secs: 9 * 3600 };
        assert_eq!(tv.wall(tv.moment(after)), after);
        assert_eq!(tv.moment(after), after.at_offset(600));
        // Half past two that night is shown twice, and the first of the two is meant.
        let twice = Wall { day: 20_900, secs: 2 * 3600 + 1800 };
        assert_eq!(tv.moment(twice), twice.at_offset(660));
        // A clock that goes forward at two skips half past two, which is read on the old clock.
        let forward = Wall { day: 21_000, secs: 2 * 3600 }.at_offset(600);
        let spring = TvClock { offset: 600, next: Some((forward, 660)) };
        let skipped = Wall { day: 21_000, secs: 2 * 3600 + 1800 };
        assert_eq!(spring.moment(skipped), skipped.at_offset(600));
        assert_eq!(spring.wall(spring.moment(skipped)), skipped.plus(3600));
        assert_eq!(Wall { day: 5, secs: 86_000 }.plus(1_000), Wall { day: 6, secs: 600 });
    }
}
