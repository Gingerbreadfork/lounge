//! The days a repeating event falls on, worked out from its rule.
use crate::ics::{nth_weekday, numbered_weekday, weekday_named};
use crate::time::{civil_from_days, days_from_civil, days_in_month, weekday, TvClock, Wall, DAY_SECS};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

/// When a rule stops, as it is written: a day, a moment, or a reading of the event's own clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Until {
    Day(i64),
    Moment(i64),
    Wall(Wall),
}

impl Until {
    /// The last day this lets an event of whole days fall on. A moment stands for a day, since
    /// calendars write that day's midnight or its last minute, on UTC or on their own clock.
    pub fn last_day(self, tv: &TvClock) -> i64 {
        const QUARTER_MS: i64 = 15 * 60_000;
        const HOUR: i64 = 3600;
        let ms = match self {
            Until::Day(day) => return day,
            Until::Wall(wall) => return wall.day,
            Until::Moment(ms) => ms,
        };
        // Clocks differ from UTC by whole quarters of an hour, so the minute before one ends a day.
        let into_quarter = ms.rem_euclid(QUARTER_MS);
        let ends_the_day = into_quarter >= QUARTER_MS - 60_000;
        let midnight = if ends_the_day { ms - into_quarter + QUARTER_MS } else { ms };
        // It is midnight on the TV's clock, give or take daylight saving, or else on another
        // one, which is then taken to be the midnight nearest on UTC.
        let on_tv = tv.wall(midnight).plus(HOUR);
        let day = if on_tv.secs <= 2 * HOUR { on_tv.day } else { Wall::of(midnight, 0).plus(DAY_SECS / 2).day };
        day - i64::from(ends_the_day)
    }
}

/// A rule an event repeats by.
#[derive(Clone, Debug)]
pub struct Rule {
    every: Every,
    interval: i64,
    pub count: Option<u32>,
    pub until: Option<Until>,
    /// Weekdays, each with which one of the month it is, or zero for every one.
    days: Vec<(i32, u32)>,
    month_days: Vec<i32>,
    months: Vec<u32>,
    /// Which of a period's days are kept, counted from its end when negative.
    places: Vec<i32>,
    week_starts: u32,
}

/// The most periods looked through for one event, so a rule cannot run away.
const MOST_PERIODS: i64 = 40_000;

impl Rule {
    /// Reads a rule such as "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE". None for one that repeats in a
    /// way this does not work out, such as by the hour or by the week of the year.
    pub fn parse(rule: &str) -> Option<Rule> {
        let mut read = Rule { every: Every::Day, interval: 1, count: None, until: None, days: Vec::new(), month_days: Vec::new(), months: Vec::new(), places: Vec::new(), week_starts: 0 };
        let mut said_how_often = false;
        for part in rule.split(';').filter(|part| !part.trim().is_empty()) {
            let (key, value) = part.split_once('=')?;
            let value = value.trim();
            let numbers = |least: i32, most: i32| value.split(',').map(|n| n.trim().parse::<i32>().ok().filter(|n| *n != 0 && (least..=most).contains(n))).collect::<Option<Vec<i32>>>();
            match key.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    read.every = match value.to_ascii_uppercase().as_str() {
                        "DAILY" => Every::Day,
                        "WEEKLY" => Every::Week,
                        "MONTHLY" => Every::Month,
                        "YEARLY" => Every::Year,
                        _ => return None,
                    };
                    said_how_often = true;
                }
                "INTERVAL" => read.interval = value.parse().ok().filter(|n| (1..=1_000).contains(n))?,
                "COUNT" => read.count = Some(value.parse().ok()?),
                "UNTIL" => read.until = Some(until(value)?),
                "BYDAY" => read.days = value.split(',').map(numbered_weekday).collect::<Option<_>>()?,
                "BYMONTHDAY" => read.month_days = numbers(-31, 31)?,
                "BYMONTH" => read.months = numbers(1, 12)?.into_iter().map(|m| m as u32).collect(),
                "BYSETPOS" => read.places = numbers(-366, 366)?,
                "WKST" => read.week_starts = weekday_named(value)?,
                _ => return None,
            }
        }
        // A numbered weekday of the whole year is not worked out.
        let of_the_year = read.every == Every::Year && read.months.is_empty() && read.days.iter().any(|(nth, _)| *nth != 0);
        (said_how_often && !of_the_year).then_some(read)
    }

    /// The days the event falls on from `from` up to but not `to`, in order, for an event first
    /// held on `first`. The first day always counts as one, whether or not the rule gives it.
    pub fn days(&self, first: i64, from: i64, to: i64) -> Vec<i64> {
        let mut out = Vec::new();
        let mut held = 0u32;
        // With a count every one is counted from the first, and without one the past is skipped.
        let begin = if self.count.is_some() { 0 } else { self.period_of(first, from).saturating_sub(1).max(0) };
        for period in begin..begin + MOST_PERIODS {
            let (starts, mut days) = self.in_period(first, period);
            if starts >= to {
                break;
            }
            days.retain(|day| *day >= first);
            if period == 0 && !days.contains(&first) {
                days.insert(0, first);
            }
            for day in days {
                if self.count.is_some_and(|count| held >= count) {
                    return out;
                }
                held += 1;
                if day >= to {
                    return out;
                }
                if day >= from {
                    out.push(day);
                }
            }
        }
        out
    }

    /// Which period `day` falls in, counted from the event's first.
    fn period_of(&self, first: i64, day: i64) -> i64 {
        let (year, month, _) = civil_from_days(first);
        let (to_year, to_month, _) = civil_from_days(day);
        match self.every {
            Every::Day => (day - first).div_euclid(self.interval),
            Every::Week => (day - self.week_of(first)).div_euclid(7 * self.interval),
            Every::Month => ((to_year - year) * 12 + i64::from(to_month) - i64::from(month)).div_euclid(self.interval),
            Every::Year => (to_year - year).div_euclid(self.interval),
        }
    }

    /// The first day of the week `day` is in, as the rule starts its weeks.
    fn week_of(&self, day: i64) -> i64 {
        day - i64::from((weekday(day) + 7 - self.week_starts) % 7)
    }

    /// The day a period starts and the days in it the rule gives, in order.
    fn in_period(&self, first: i64, period: i64) -> (i64, Vec<i64>) {
        let (year, month, day_of_month) = civil_from_days(first);
        let in_month = |day: &i64| self.months.is_empty() || self.months.contains(&civil_from_days(*day).1);
        let (starts, mut days) = match self.every {
            Every::Day => {
                let day = first + period * self.interval;
                let fits = (self.days.is_empty() || self.days.iter().any(|(_, wanted)| *wanted == weekday(day))) && (self.month_days.is_empty() || self.month_days.iter().any(|n| day_in_month(day, *n)));
                (day, if fits { vec![day] } else { Vec::new() })
            }
            Every::Week => {
                let week = self.week_of(first) + period * 7 * self.interval;
                let wanted: Vec<u32> = if self.days.is_empty() { vec![weekday(first)] } else { self.days.iter().map(|(_, wanted)| *wanted).collect() };
                (week, wanted.into_iter().map(|wanted| week + i64::from((wanted + 7 - self.week_starts) % 7)).collect())
            }
            Every::Month => {
                let months = year * 12 + i64::from(month) - 1 + period * self.interval;
                let (y, m) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
                (days_from_civil(y, m, 1), self.in_month(y, m, day_of_month))
            }
            Every::Year => {
                let y = year + period * self.interval;
                // Days named with no month are meant in every month of the year.
                let months = match (self.months.is_empty(), self.days.is_empty() && self.month_days.is_empty()) {
                    (false, _) => self.months.clone(),
                    (true, true) => vec![month],
                    (true, false) => (1..=12).collect(),
                };
                (days_from_civil(y, 1, 1), months.into_iter().flat_map(|m| self.in_month(y, m, day_of_month)).collect())
            }
        };
        days.retain(in_month);
        days.sort_unstable();
        days.dedup();
        if !self.places.is_empty() {
            let count = days.len() as i32;
            let mut kept: Vec<i64> = self.places.iter().filter_map(|place| if *place > 0 { place - 1 } else { count + place }.try_into().ok().and_then(|at: usize| days.get(at).copied())).collect();
            kept.sort_unstable();
            kept.dedup();
            days = kept;
        }
        (starts, days)
    }

    /// The days of one month the rule gives: its days of the month, its weekdays, or both
    /// together, and without either the day of the month the event was first held on.
    fn in_month(&self, year: i64, month: u32, day_of_month: u32) -> Vec<i64> {
        let length = days_in_month(year, month);
        let first = days_from_civil(year, month, 1);
        let on_weekday = |day: &i64| {
            self.days.iter().any(|(nth, wanted)| match nth {
                0 => weekday(*day) == *wanted,
                nth => nth_weekday(year, month, *nth, *wanted) == Some(*day),
            })
        };
        if !self.month_days.is_empty() {
            let numbered = self.month_days.iter().filter_map(|n| if *n > 0 { Some(*n) } else { Some(length as i32 + 1 + n) }.filter(|n| (1..=length as i32).contains(n)).map(|n| first + i64::from(n) - 1));
            return numbered.filter(|day| self.days.is_empty() || on_weekday(day)).collect();
        }
        if !self.days.is_empty() {
            return (first..first + i64::from(length)).filter(on_weekday).collect();
        }
        if day_of_month <= length { vec![first + i64::from(day_of_month) - 1] } else { Vec::new() }
    }
}

/// Whether `day` is the `n`th of its month, counted from the month's end when `n` is negative.
fn day_in_month(day: i64, n: i32) -> bool {
    let (year, month, day_of_month) = civil_from_days(day);
    let wanted = if n > 0 { n } else { days_in_month(year, month) as i32 + 1 + n };
    wanted == day_of_month as i32
}

/// "20261231", "20261231T235959" or "20261231T235959Z".
fn until(value: &str) -> Option<Until> {
    let digits = |part: &str| part.len() >= 2 && part.bytes().all(|b| b.is_ascii_digit());
    let value = value.trim();
    if value.len() < 8 || !value.is_char_boundary(8) || !digits(&value[..8]) {
        return None;
    }
    let (year, month, day) = (value[..4].parse::<i64>().ok()?, value[4..6].parse::<u32>().ok()?, value[6..8].parse::<u32>().ok()?);
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let Some(time) = value[8..].strip_prefix(['T', 't']) else { return value[8..].is_empty().then_some(Until::Day(days)) };
    let (time, utc) = match time.strip_suffix(['Z', 'z']) {
        Some(time) => (time, true),
        None => (time, false),
    };
    if time.len() != 6 || !digits(time) {
        return None;
    }
    let wall = Wall { day: days, secs: time[..2].parse::<i64>().ok()? * 3600 + time[2..4].parse::<i64>().ok()? * 60 + time[4..6].parse::<i64>().ok()? };
    Some(if utc { Until::Moment(wall.at_offset(0)) } else { Until::Wall(wall) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i64, month: u32, day: u32) -> i64 {
        days_from_civil(year, month, day)
    }

    /// The dates a rule gives in a span, as "month-day" for one year or "year-month-day".
    fn dates(rule: &str, first: i64, from: i64, to: i64) -> Vec<String> {
        Rule::parse(rule).unwrap().days(first, from, to).into_iter().map(civil_from_days).map(|(y, m, d)| format!("{y}-{m:02}-{d:02}")).collect()
    }

    #[test]
    fn days_and_weeks_repeat() {
        let first = day(2026, 12, 1);
        let (from, to) = (day(2026, 12, 14), day(2026, 12, 22));
        assert_eq!(dates("FREQ=DAILY;INTERVAL=3", first, from, to), ["2026-12-16", "2026-12-19"]);
        assert_eq!(dates("FREQ=DAILY;BYDAY=SA,SU", first, from, to), ["2026-12-19", "2026-12-20"]);
        // 1 December 2026 is a Tuesday, so a weekly event with no days named is on Tuesdays.
        assert_eq!(dates("FREQ=WEEKLY", first, from, to), ["2026-12-15"]);
        assert_eq!(dates("FREQ=WEEKLY;BYDAY=MO,WE,FR", first, from, to), ["2026-12-14", "2026-12-16", "2026-12-18", "2026-12-21"]);
        assert_eq!(dates("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH", first, from, to), ["2026-12-15", "2026-12-17"]);
        // Where a week starts decides which Wednesday goes with a Sunday in a fortnight.
        let sunday = day(2026, 12, 6);
        assert_eq!(dates("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,WE", sunday, sunday, day(2027, 1, 1)), ["2026-12-06", "2026-12-16", "2026-12-20", "2026-12-30"]);
        assert_eq!(dates("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,WE;WKST=SU", sunday, sunday, day(2027, 1, 1)), ["2026-12-06", "2026-12-09", "2026-12-20", "2026-12-23"]);
    }

    #[test]
    fn months_and_years_repeat() {
        let (from, to) = (day(2026, 12, 1), day(2027, 4, 1));
        assert_eq!(dates("FREQ=MONTHLY", day(2026, 1, 31), from, to), ["2026-12-31", "2027-01-31", "2027-03-31"]);
        assert_eq!(dates("FREQ=MONTHLY;BYMONTHDAY=1,-1", day(2026, 1, 1), from, day(2027, 2, 1)), ["2026-12-01", "2026-12-31", "2027-01-01", "2027-01-31"]);
        assert_eq!(dates("FREQ=MONTHLY;BYDAY=2TU", day(2026, 1, 13), from, to), ["2026-12-08", "2027-01-12", "2027-02-09", "2027-03-09"]);
        assert_eq!(dates("FREQ=MONTHLY;BYDAY=-1FR", day(2026, 1, 30), from, day(2027, 2, 1)), ["2026-12-25", "2027-01-29"]);
        // The last weekday of the month, as Outlook writes it.
        assert_eq!(dates("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", day(2026, 1, 30), from, day(2027, 3, 1)), ["2026-12-31", "2027-01-29", "2027-02-26"]);
        assert_eq!(dates("FREQ=MONTHLY;INTERVAL=3;BYMONTHDAY=15", day(2026, 1, 15), from, day(2027, 8, 1)), ["2027-01-15", "2027-04-15", "2027-07-15"]);
        // A birthday on the 29th of February comes only in leap years.
        assert_eq!(dates("FREQ=YEARLY", day(2024, 2, 29), day(2025, 1, 1), day(2033, 1, 1)), ["2028-02-29", "2032-02-29"]);
        assert_eq!(dates("FREQ=YEARLY", day(1990, 12, 25), day(2026, 1, 1), day(2028, 1, 1)), ["2026-12-25", "2027-12-25"]);
        assert_eq!(dates("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", day(2020, 11, 26), day(2026, 1, 1), day(2028, 1, 1)), ["2026-11-26", "2027-11-25"]);
        assert_eq!(dates("FREQ=YEARLY;BYMONTH=3,9;BYMONTHDAY=1", day(2020, 3, 1), day(2026, 1, 1), day(2027, 1, 1)), ["2026-03-01", "2026-09-01"]);
        // Days named with no month fall in every month.
        assert_eq!(dates("FREQ=YEARLY;BYMONTHDAY=15", day(2020, 3, 15), day(2026, 11, 1), day(2027, 2, 1)), ["2026-11-15", "2026-12-15", "2027-01-15"]);
        assert_eq!(dates("FREQ=YEARLY;BYDAY=MO", day(2020, 3, 2), day(2026, 12, 17), day(2027, 1, 1)), ["2026-12-21", "2026-12-28"]);
    }

    #[test]
    fn a_count_is_counted_from_the_first_day() {
        let first = day(2026, 12, 1);
        assert_eq!(dates("FREQ=DAILY;COUNT=3", first, first, day(2027, 1, 1)), ["2026-12-01", "2026-12-02", "2026-12-03"]);
        assert_eq!(dates("FREQ=WEEKLY;COUNT=4;BYDAY=TU,TH", first, day(2026, 12, 8), day(2027, 1, 1)), ["2026-12-08", "2026-12-10"]);
        assert!(dates("FREQ=DAILY;COUNT=10", day(2020, 1, 1), day(2026, 12, 1), day(2027, 1, 1)).is_empty());
        // The first day is held whether or not the rule gives it, and counts as one.
        assert_eq!(dates("FREQ=WEEKLY;COUNT=3;BYDAY=FR", first, first, day(2027, 1, 1)), ["2026-12-01", "2026-12-04", "2026-12-11"]);
        // A rule from long ago is worked out without walking every day since.
        assert_eq!(dates("FREQ=DAILY", day(1971, 1, 1), day(2026, 12, 17), day(2026, 12, 19)), ["2026-12-17", "2026-12-18"]);
    }

    #[test]
    fn a_rule_that_is_not_worked_out_is_refused() {
        for rule in ["FREQ=HOURLY", "FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO", "FREQ=YEARLY;BYDAY=20MO", "BYDAY=MO", "FREQ=DAILY;INTERVAL=0", "FREQ=WEEKLY;BYDAY=XX", "FREQ=MONTHLY;BYMONTHDAY=40", "FREQ=DAILY;BYHOUR=9"] {
            assert!(Rule::parse(rule).is_none(), "{rule}");
        }
        let read = Rule::parse("FREQ=WEEKLY;UNTIL=20261231T235959Z;BYDAY=MO").unwrap();
        assert_eq!(read.until, Some(Until::Moment(Wall { day: day(2026, 12, 31), secs: 86_399 }.at_offset(0))));
        assert_eq!(Rule::parse("FREQ=DAILY;UNTIL=20261231").unwrap().until, Some(Until::Day(day(2026, 12, 31))));
        assert_eq!(Rule::parse("FREQ=DAILY;UNTIL=20261231T090000").unwrap().until, Some(Until::Wall(Wall { day: day(2026, 12, 31), secs: 32_400 })));
    }
}
