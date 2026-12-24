use super::*;

const HOUR: i64 = 60 * MINUTE_MS;

/// Milliseconds since the epoch of a date and time in UTC.
fn utc(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
    // Days from the civil calendar, as in Howard Hinnant's algorithm.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * DAY_MS + hour * HOUR + minute * MINUTE_MS
}

/// A right clock in a place with no daylight saving and no offset, its elapsed time in step with it.
fn right(now_ms: i64) -> Clock {
    Clock { now_ms, offset_minutes: 0, next: None, elapsed_ms: now_ms - utc(2027, 2, 1, 0, 0) }
}

fn at(hour: i64, minute: i64) -> Clock {
    right(utc(2027, 3, 1, hour, minute))
}

/// The clock `minutes` on, as time passes.
fn later(clock: &Clock, minutes: i64) -> Clock {
    Clock { now_ms: clock.now_ms + minutes * MINUTE_MS, elapsed_ms: clock.elapsed_ms + minutes * MINUTE_MS, ..*clock }
}

/// The clock set `minutes` on or back, while no time passes.
fn set(clock: &Clock, minutes: i64) -> Clock {
    Clock { now_ms: clock.now_ms + minutes * MINUTE_MS, ..*clock }
}

fn kids(daily: Option<u32>, bedtime: Option<(u32, u32)>) -> Kids {
    Kids { on: true, watched: true, daily_minutes: daily, bedtime: bedtime.map(|(from_minute, to_minute)| KidsBedtime { from_minute, to_minute }), ..Kids::default() }
}

/// Looked at minute by minute for `minutes`, as the worker looks once a minute.
fn run(k: &mut Kids, clock: Clock, minutes: i64) -> Clock {
    let mut clock = clock;
    k.count(&clock);
    for _ in 0..minutes {
        clock = later(&clock, 1);
        k.count(&clock);
    }
    clock
}

/// Written down and read back, as after Lounge starts again in the same start of the TV, or
/// with `rebooted` after the TV itself started again `elapsed_ms` ago.
fn restart(k: &Kids, clock: &Clock, rebooted: Option<i64>) -> (Kids, Clock) {
    let dir = tempfile::tempdir().unwrap();
    let store = lounge_store::Store::open(&dir.path().join("kids.db")).unwrap();
    store.set_meta(ON, if k.on { "1" } else { "" }).unwrap();
    store.set_meta(LIMITS, &limits_meta(k)).unwrap();
    store.set_meta(TIME, &time_meta(k, Some("first".into()))).unwrap();
    let (boot, elapsed) = match rebooted {
        Some(elapsed) => ("second", elapsed),
        None => ("first", clock.elapsed_ms),
    };
    let mut back = Kids::load_with(&store, Some(boot.into()), elapsed);
    back.watched = true;
    (back, Clock { elapsed_ms: elapsed, ..*clock })
}

fn left_minutes(k: &Kids) -> i64 {
    k.left_ms().unwrap() / MINUTE_MS
}

#[test]
fn time_counts_only_while_the_tv_is_watched_and_by_elapsed_time() {
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(10, 0), 20);
    assert_eq!(left_minutes(&k), 40);
    k.asleep = true;
    let c = run(&mut k, c, 120);
    assert_eq!(left_minutes(&k), 40);
    k.asleep = false;
    let c = run(&mut k, c, 10);
    assert_eq!(left_minutes(&k), 30);
    k.screensaver = true;
    let c = run(&mut k, c, 10);
    k.screensaver = false;
    k.on = false;
    let c = run(&mut k, c, 10);
    k.on = true;
    assert_eq!(left_minutes(&k), 30);
    // The wall clock set forward or back counts nothing; only time going by does.
    k.count(&c);
    k.count(&set(&c, 90));
    k.count(&c);
    assert_eq!(left_minutes(&k), 30);
    // The warning comes five minutes before the end.
    let c = run(&mut k, c, 24);
    assert!(k.ending_soon(&c).is_none());
    assert_eq!(k.ending(&c), Some(KidsEnding { at_ms: c.now_ms + 6 * MINUTE_MS, bedtime: false }));
    let c = run(&mut k, c, 1);
    assert_eq!(k.ending_soon(&c).map(|e| e.at_ms), Some(c.now_ms + 5 * MINUTE_MS));
    run(&mut k, c, 5);
    assert_eq!(k.rest().map(|r| r.bedtime), Some(false));
    assert!(k.counting_since.is_none(), "a rest counts nothing");
    // Paused, the limit does not end watching, so nothing is said of it.
    let mut paused = kids(Some(60), None);
    paused.screensaver = true;
    paused.count(&at(10, 0));
    assert!(paused.ending(&at(10, 0)).is_none());
}

#[test]
fn nothing_counts_after_a_start_until_someone_is_seen_watching() {
    let mut k = Kids { on: true, daily_minutes: Some(60), ..Kids::default() };
    // The shell's first word after a start is how the TV stands, which may be hours on the screensaver.
    k.told_device(true, false);
    let c = run(&mut k, at(10, 0), 30);
    assert_eq!(left_minutes(&k), 60);
    // The screensaver starting is no sign; it ending is.
    k.told_device(true, true);
    let c = run(&mut k, c, 10);
    assert_eq!(left_minutes(&k), 60);
    k.told_device(true, false);
    run(&mut k, c, 10);
    assert_eq!(left_minutes(&k), 50);
}

#[test]
fn the_day_turns_in_the_early_morning() {
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(19, 0), 60);
    assert_eq!(k.rest(), Some(KidsRest { bedtime: false, until_ms: utc(2027, 3, 2, 4, 0) }));
    assert_eq!(k.next_change(&c), Some(utc(2027, 3, 2, 4, 0)));
    // Past midnight it is still the evening's day, and at four the time comes back.
    let c = run(&mut k, right(utc(2027, 3, 2, 3, 59)), 1);
    assert!(k.rest().is_none());
    assert_eq!(left_minutes(&k), 60);
    // Watching across the turn counts what came after it to the new day.
    let mut k = kids(Some(60), None);
    run(&mut k, right(utc(2027, 3, 2, 3, 50)), 12);
    assert!((57..=58).contains(&left_minutes(&k)), "{}", left_minutes(&k));
    let _ = c;
}

#[test]
fn bedtime_runs_from_the_evening_into_the_morning() {
    let mut k = kids(None, Some((19 * 60 + 30, 7 * 60)));
    let c = run(&mut k, at(18, 0), 60);
    assert!(k.rest().is_none());
    assert_eq!(k.ending(&c), Some(KidsEnding { at_ms: utc(2027, 3, 1, 19, 30), bedtime: true }));
    assert!(k.ending_soon(&c).is_none());
    let c = run(&mut k, c, 25);
    assert!(k.ending_soon(&c).is_some());
    run(&mut k, c, 5);
    assert_eq!(k.rest(), Some(KidsRest { bedtime: true, until_ms: utc(2027, 3, 2, 7, 0) }));
    let c = run(&mut k, right(utc(2027, 3, 2, 6, 59)), 0);
    assert!(k.rest().is_some());
    run(&mut k, c, 1);
    assert!(k.rest().is_none());
    // Bedtime comes first when the day's time is used up as well, since it says when the TV is back.
    let mut both = kids(Some(30), Some((19 * 60 + 30, 7 * 60)));
    let c = run(&mut both, at(19, 0), 30);
    assert_eq!(both.rest().map(|r| r.bedtime), Some(true));
    let _ = c;
}

#[test]
fn bedtime_keeps_to_the_wall_clock_across_daylight_saving() {
    // Clocks go forward at 01:00 UTC, from an hour ahead of UTC to two, and 02:00 becomes 03:00.
    let change = utc(2027, 3, 28, 1, 0);
    let spring = Clock { next: Some((change, 120)), offset_minutes: 60, ..right(utc(2027, 3, 27, 18, 30)) };
    let mut k = kids(Some(60), Some((20 * 60, 7 * 60)));
    let c = run(&mut k, spring, 30);
    assert_eq!(k.rest(), Some(KidsRest { bedtime: true, until_ms: utc(2027, 3, 28, 5, 0) }));
    // A time the clock skips falls on the moment it skips.
    assert_eq!(spring.instant(utc(2027, 3, 28, 2, 30)), change);
    // The shell tells of the new offset after the change, and the day still turns at four on the new clock.
    let after = Clock { offset_minutes: 120, next: None, ..later(&c, 6 * 60 + 30) };
    k.count(&after);
    assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 28, 2, 0)));
    let morning = later(&after, 4 * 60);
    run(&mut k, morning, 1);
    assert!(k.rest().is_none());
    assert!(left_minutes(&k) >= 58, "{}", left_minutes(&k));
    // Clocks go back at 01:00 UTC, from two hours ahead of UTC to one, and 03:00 becomes 02:00.
    let autumn = Clock { next: Some((utc(2027, 10, 31, 1, 0), 60)), offset_minutes: 120, ..right(utc(2027, 10, 30, 17, 30)) };
    let mut k = kids(None, Some((20 * 60, 7 * 60)));
    let c = run(&mut k, autumn, 30);
    assert_eq!(k.rest(), Some(KidsRest { bedtime: true, until_ms: utc(2027, 10, 31, 6, 0) }));
    // The hour shown twice is the first of the two.
    assert_eq!(autumn.instant(utc(2027, 10, 31, 2, 30)), utc(2027, 10, 31, 0, 30));
    let c = run(&mut k, Clock { offset_minutes: 60, next: None, ..later(&c, 12 * 60 - 1) }, 0);
    assert!(k.rest().is_some(), "still 06:59 on the new clock");
    run(&mut k, c, 1);
    assert!(k.rest().is_none());
}

#[test]
fn more_time_goes_where_the_time_ends() {
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(10, 0), 50);
    k.give_more(15, &c);
    assert_eq!(left_minutes(&k), 25);
    let c = run(&mut k, c, 30);
    assert!(k.rest().is_some());
    k.give_more(15, &c);
    k.count(&c);
    assert!(k.rest().is_none());
    assert_eq!(left_minutes(&k), 15);
    // At bedtime it puts bedtime off from now, for that night alone.
    let mut k = kids(None, Some((19 * 60 + 30, 7 * 60)));
    let c = run(&mut k, at(19, 0), 60);
    assert!(k.rest().is_some());
    k.give_more(30, &c);
    let c = run(&mut k, c, 29);
    assert!(k.rest().is_none());
    let c = run(&mut k, c, 1);
    assert_eq!(k.rest().map(|r| r.until_ms), Some(utc(2027, 3, 2, 7, 0)));
    run(&mut k, right(utc(2027, 3, 2, 19, 30)), 0);
    assert!(k.rest().is_some(), "the next night keeps its time");
    let _ = c;
    // With no limit and no bedtime there is nothing to give, and nothing while the mode is off.
    let mut free = kids(None, None);
    free.give_more(15, &at(10, 0));
    assert_eq!((free.extra_ms, free.moved), (0, None));
}

#[test]
fn a_change_of_limits_while_resting_ends_the_rest_at_once() {
    let mut k = kids(Some(30), None);
    let c = run(&mut k, at(10, 0), 30);
    assert!(k.rest().is_some());
    k.daily_minutes = Some(45);
    k.count(&c);
    assert_eq!(left_minutes(&k), 15);
    assert!(k.rest().is_none());
    let mut k = kids(None, Some((19 * 60, 7 * 60)));
    let c = run(&mut k, at(21, 0), 0);
    assert!(k.rest().is_some());
    k.bedtime = Some(KidsBedtime { from_minute: 22 * 60, to_minute: 7 * 60 });
    k.count(&c);
    assert!(k.rest().is_none());
    assert!(!bedtime_fits(&KidsBedtime { from_minute: 9 * 60, to_minute: 6 * 60 }));
    assert!(!bedtime_fits(&KidsBedtime { from_minute: 20 * 60, to_minute: 13 * 60 }));
}

#[test]
fn a_restart_of_lounge_keeps_the_count_the_clock_and_the_rest() {
    let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
    let c = run(&mut k, at(17, 0), 60);
    let rest = k.rest();
    assert!(rest.is_some());
    let (mut back, c) = restart(&k, &c, None);
    assert_eq!((back.daily_minutes, back.bedtime, back.used_ms, back.rest()), (k.daily_minutes, k.bedtime, k.used_ms, rest));
    assert!(!back.waiting());
    run(&mut back, c, 1);
    assert!(back.rest().is_some());
    // A limit that could not have been written is not taken.
    let dir = tempfile::tempdir().unwrap();
    let store = lounge_store::Store::open(&dir.path().join("kids.db")).unwrap();
    store.set_meta(LIMITS, "0,600,420").unwrap();
    let odd = Kids::load_with(&store, None, 0);
    assert_eq!((odd.daily_minutes, odd.bedtime), (None, None));
}

#[test]
fn a_stale_clock_after_the_tv_starts_again_then_set_right() {
    let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
    let evening = run(&mut k, at(19, 0), 60);
    assert_eq!(k.rest().map(|r| r.bedtime), Some(false));
    // The TV is unplugged and started again the next morning, reading its firmware's date.
    let (mut k, boot) = restart(&k, &evening, Some(MINUTE_MS));
    let firmware = Clock { now_ms: utc(2026, 6, 1, 22, 0), ..boot };
    let firmware = run(&mut k, firmware, 70);
    assert!(k.waiting());
    assert!(k.rest().is_none(), "no rest at an hour the TV cannot know");
    assert!(left_minutes(&k) <= 0, "nothing given back while waiting");
    // Network time arrives: a clock ahead after a start is time that went by while the TV was off.
    let morning = Clock { now_ms: utc(2027, 3, 2, 8, 0), ..firmware };
    let morning = run(&mut k, morning, 1);
    assert!(k.waiting() && left_minutes(&k) < 0, "not believed at a single reading");
    run(&mut k, morning, 2);
    assert!(!k.waiting());
    assert!(k.rest().is_none());
    assert!(left_minutes(&k) >= 57, "the night passed four, so the day turned");
    // Started again the same evening instead, the day has not turned and the rest comes back.
    let (mut k, boot) = restart(&kids_used_up(), &evening, Some(MINUTE_MS));
    run(&mut k, Clock { now_ms: utc(2027, 3, 1, 20, 30), ..boot }, 3);
    assert!(!k.waiting());
    assert!(left_minutes(&k) <= 0);
    assert_eq!(k.rest(), Some(KidsRest { bedtime: false, until_ms: utc(2027, 3, 2, 4, 0) }));
}

fn kids_used_up() -> Kids {
    let mut k = kids(Some(60), None);
    run(&mut k, at(19, 0), 60);
    k
}

#[test]
fn a_stale_clock_after_the_build_that_reads_as_night_starts_no_bedtime() {
    let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
    let c = run(&mut k, at(14, 0), 10);
    // Real time 15:00; the TV has no network and its clock reads a night in January.
    let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
    let stale = Clock { now_ms: utc(2027, 1, 15, 22, 0), ..boot };
    let stale = run(&mut k, stale, 120);
    assert!(k.waiting());
    assert!(k.rest().is_none());
    // Time watched still counts.
    assert!(left_minutes(&k) < 50);
    // A grown-up changing a limit takes the clock as it reads.
    k.believe(&stale, false);
    assert!(!k.waiting());
}

#[test]
fn a_tv_whose_clock_is_never_right_has_no_limits() {
    let mut k = kids(Some(30), Some((19 * 60, 7 * 60)));
    let firmware = right(utc(2025, 1, 1, 21, 0));
    run(&mut k, firmware, 120);
    assert!(k.believed.is_none());
    assert!(k.rest().is_none() && k.ending(&firmware).is_none());
    assert_eq!(left_minutes(&k), 30);
}

#[test]
fn one_stray_reading_changes_nothing() {
    let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
    let c = run(&mut k, at(17, 0), 55);
    let believed = k.believed;
    k.count(&set(&later(&c, 1), 365 * 24 * 60));
    assert!(k.waiting());
    let c = run(&mut k, later(&c, 2), 0);
    assert!(!k.waiting());
    assert_eq!(left_minutes(&k), 3);
    assert_eq!(k.believed.map(|b| b.0 - (b.1 - believed.unwrap().1)), believed.map(|b| b.0));
    run(&mut k, c, 3);
    assert_eq!(k.rest().map(|r| r.bedtime), Some(false));
    // Bedtime still keeps to the hour.
    run(&mut k, at(19, 30), 0);
    assert_eq!(k.rest().map(|r| r.bedtime), Some(true));
}

#[test]
fn a_bad_reading_during_either_rest_changes_nothing() {
    for (daily, hour) in [(Some(60), 17), (None, 20)] {
        let mut k = kids(daily, Some((19 * 60 + 30, 7 * 60)));
        let c = run(&mut k, at(hour, 0), 60);
        let rest = k.rest();
        assert!(rest.is_some());
        for jump in [DAY_MS, -DAY_MS] {
            k.count(&Clock { now_ms: c.now_ms + jump, ..later(&c, 1) });
            assert_eq!(k.rest(), rest, "the rest carries on");
            let back = run(&mut k, later(&c, 2), 0);
            assert!(!k.waiting());
            assert_eq!(k.rest(), rest);
            let _ = back;
        }
    }
}

#[test]
fn a_clock_set_a_day_ahead_cannot_hold_the_tv_past_the_real_turn_of_the_day() {
    for corrected in [false, true] {
        let mut k = kids(Some(60), None);
        let c = run(&mut k, at(17, 0), 55);
        // Set a day ahead: believed once it has kept step a little, and the time used stays used.
        let ahead = run(&mut k, set(&c, 24 * 60), 3);
        assert!(!k.waiting());
        assert!(left_minutes(&k) <= 5);
        let ahead = run(&mut k, ahead, 5);
        let rest = k.rest().expect("the day is used up");
        assert_eq!(rest.until_ms, utc(2027, 3, 3, 4, 0));
        // The TV sleeps, and the rest ends at the real turn of the day by elapsed time.
        k.asleep = true;
        let night = later(&ahead, 10 * 60 - 63);
        k.count(&night);
        assert!(k.rest().is_some(), "still the night");
        let morning = later(&night, 4 * 60);
        k.asleep = false;
        let reading = if corrected { set(&morning, -24 * 60) } else { morning };
        run(&mut k, reading, 1);
        assert!(k.rest().is_none(), "the morning is free");
        assert_eq!(k.waiting(), corrected);
        assert!(left_minutes(&k) >= 59);
        if corrected {
            // Believed after an hour, and the day ends at the real clock's next turn.
            run(&mut k, later(&reading, 1), 61);
            assert!(!k.waiting());
            assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 3, 4, 0)));
        }
    }
}

#[test]
fn a_clock_put_back_a_day_for_an_hour_then_right_gives_nothing_back() {
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(15, 0), 60);
    assert!(k.rest().is_some());
    let back = run(&mut k, set(&c, -24 * 60), 30);
    assert!(k.waiting() && k.rest().is_some());
    let back = run(&mut k, back, 31);
    assert!(!k.waiting(), "believed after an hour");
    assert!(k.rest().is_some() && left_minutes(&k) <= 0);
    // The back clock's next turn, which falls at the same moment as the real one.
    assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 1, 4, 0)));
    let fixed = run(&mut k, set(&back, 24 * 60), 3);
    assert!(!k.waiting());
    assert!(k.rest().is_some() && left_minutes(&k) <= 0, "nothing given back");
    // The rest still ends at the real turn of the day.
    run(&mut k, right(utc(2027, 3, 2, 4, 0)), 1);
    let _ = fixed;
    assert!(k.rest().is_none());
    assert!(left_minutes(&k) >= 58, "{}", left_minutes(&k));
}

#[test]
fn a_wait_on_the_clock_outlives_restarts_of_lounge() {
    let mut k = kids(Some(60), Some((19 * 60 + 30, 7 * 60)));
    let mut c = run(&mut k, at(10, 0), 10);
    c = set(&c, -24 * 60);
    for _ in 0..2 {
        c = run(&mut k, c, 50);
        let (back, clock) = restart(&k, &c, None);
        k = back;
        c = clock;
    }
    run(&mut k, c, 1);
    assert!(!k.waiting(), "a hundred minutes of waiting across two restarts");
    // Started again from cold, the wait is not lost either.
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(10, 0), 10);
    let c = run(&mut k, set(&c, 30), 1);
    let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
    assert!(k.doubt.is_some_and(|d| d.before_start && d.waited_ms == MINUTE_MS));
    run(&mut k, Clock { now_ms: c.now_ms + 5 * MINUTE_MS, ..boot }, 1);
    assert!(!k.waiting());
}

#[test]
fn a_time_zone_moved_across_the_turn_of_the_day() {
    // Set up eight hours east by mistake, then put right: eight hours west of UTC.
    let mut k = kids(Some(60), None);
    let c = Clock { offset_minutes: 480, ..at(21, 30) };
    let c = run(&mut k, c, 60);
    assert!(k.rest().is_some());
    let west = run(&mut k, Clock { offset_minutes: -480, ..c }, 1);
    assert!(k.rest().is_some(), "nothing given back by the move");
    assert_eq!(k.day_ends_ms, Some(utc(2027, 3, 2, 12, 0)), "the next four o'clock where the TV is");
    let rest = k.rest().unwrap();
    assert!(rest.until_ms - west.now_ms <= 14 * HOUR);
    run(&mut k, later(&west, 13 * 60 + 30), 1);
    assert!(k.rest().is_none());
    assert!(left_minutes(&k) >= 58, "{}", left_minutes(&k));
    // Moved east across four o'clock: nothing given at the move, and the rest still ends when it would have.
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(2, 0), 60);
    assert_eq!(k.rest().map(|r| r.until_ms), Some(utc(2027, 3, 1, 4, 0)));
    let east = run(&mut k, Clock { offset_minutes: 120, ..c }, 1);
    assert!(k.rest().is_some());
    run(&mut k, east, 60);
    assert!(k.rest().is_none(), "ended by its elapsed time");
    assert!(left_minutes(&k) >= 59);
}

#[test]
fn more_time_given_while_the_clock_is_waited_on() {
    let mut k = kids(None, Some((19 * 60 + 30, 7 * 60)));
    let c = run(&mut k, at(19, 0), 40);
    assert!(k.rest().is_some());
    let doubted = run(&mut k, set(&c, -6), 1);
    assert!(k.waiting());
    k.give_more(30, &doubted);
    let doubted = run(&mut k, doubted, 20);
    assert!(k.rest().is_none());
    // Believed at last, bedtime keeps to the hour again.
    run(&mut k, doubted, 45);
    assert!(!k.waiting());
    assert!(k.rest().is_some_and(|r| r.bedtime));
}

#[test]
fn the_time_is_written_when_it_changes_and_not_for_its_own_sake() {
    let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
    k.asleep = true;
    let mut c = at(9, 0);
    let mut writes = 0;
    for _ in 0..600 {
        c = later(&c, 1);
        k.count(&c);
        if k.keep_due(&c) {
            k.kept = Some(Kept::of(&k));
            writes += 1;
        }
    }
    assert!(writes <= 41, "{writes} writes in ten hours asleep");
    // While the time counts, each minute's count is written.
    k.asleep = false;
    let mut counted = 0;
    for _ in 0..10 {
        c = later(&c, 1);
        k.count(&c);
        if k.keep_due(&c) {
            k.kept = Some(Kept::of(&k));
            counted += 1;
        }
    }
    assert!(counted >= 9);
}

/// What a grown-up changing a time setting does to the time, without the store.
fn grown_up(k: &mut Kids, clock: &Clock) {
    k.count(clock);
    k.grown_up_takes(clock);
    k.resting = None;
    k.count(clock);
}

#[test]
fn a_grown_up_after_the_tv_starts_again_charges_no_past_day_to_today() {
    for left_on in [true, false] {
        let mut k = kids(Some(60), None);
        let evening = run(&mut k, at(19, 0), 60);
        assert!(k.rest().is_some());
        k.on = left_on;
        // Unplugged overnight; the next morning the clock is right from the first reading.
        let (mut k, boot) = restart(&k, &evening, Some(MINUTE_MS));
        let morning = Clock { now_ms: utc(2027, 3, 2, 7, 30), ..boot };
        k.count(&morning);
        k.on = true;
        grown_up(&mut k, &later(&morning, 1));
        assert!(!k.waiting());
        assert!(k.rest().is_none(), "a new day, not the evening's rest");
        assert!(left_minutes(&k) >= 59);
    }
    // The same evening it still rests.
    let mut k = kids(Some(60), None);
    let evening = run(&mut k, at(19, 0), 60);
    let (mut k, boot) = restart(&k, &evening, Some(MINUTE_MS));
    grown_up(&mut k, &Clock { now_ms: utc(2027, 3, 1, 20, 30), ..boot });
    assert!(k.rest().is_some_and(|r| !r.bedtime));
    assert!(left_minutes(&k) <= 0);
    // Behind with nothing to place it by, days of watching are not charged to a new one.
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(10, 0), 5);
    let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
    let mut stale = Clock { now_ms: utc(2027, 1, 15, 12, 0), ..boot };
    for _ in 0..3 {
        stale = run(&mut k, stale, 40);
        stale = later(&stale, 23 * 60);
    }
    assert!(k.waiting() && left_minutes(&k) < 0);
    grown_up(&mut k, &stale);
    assert!(!k.waiting());
    assert!(k.rest().is_none());
    assert_eq!(left_minutes(&k), 60);
}

#[test]
fn nothing_counts_once_the_mode_is_off() {
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(10, 0), 10);
    let c = later(&c, 2);
    k.on = false;
    k.count(&c);
    assert_eq!(left_minutes(&k), 50);
}

#[test]
fn a_wait_on_the_clock_is_told_only_when_it_is_worth_telling() {
    // Network time arriving after a cold boot is believed before anything is said.
    let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
    let c = run(&mut k, at(10, 0), 5);
    let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
    let early = Clock { now_ms: utc(2027, 3, 1, 12, 0), ..boot };
    k.count(&early);
    assert!(k.waiting() && !k.waiting_shown(&early));
    run(&mut k, early, 3);
    assert!(!k.waiting());
    // A clock behind is told at once.
    let mut k = kids(Some(60), None);
    let c = run(&mut k, at(10, 0), 5);
    let back = run(&mut k, set(&c, -30), 1);
    assert!(k.waiting_shown(&back));
    // With no right reading after a start, it is told once the short wait is past.
    let (mut k, boot) = restart(&kids_used_up(), &c, Some(MINUTE_MS));
    let unset = Clock { now_ms: MINUTE_MS, ..boot };
    let unset = run(&mut k, unset, 3);
    assert!(!k.waiting_shown(&unset));
    let unset = run(&mut k, unset, 3);
    assert!(k.waiting_shown(&unset));
}

/// How many writes come due over `minutes`, looking once a minute and twice when `twice`.
fn writes(k: &mut Kids, clock: Clock, minutes: i64, twice: bool) -> usize {
    let mut c = clock;
    let mut writes = 0;
    for _ in 0..minutes {
        for _ in 0..if twice { 2 } else { 1 } {
            c = Clock { now_ms: c.now_ms + 30_000, elapsed_ms: c.elapsed_ms + 30_000, ..c };
            k.count(&c);
            if k.keep_due(&c) {
                k.kept = Some(Kept::of(k));
                writes += 1;
            }
        }
        if !twice {
            c = Clock { now_ms: c.now_ms + 30_000, elapsed_ms: c.elapsed_ms + 30_000, ..c };
        }
    }
    writes
}

#[test]
fn a_doubted_clock_writes_no_more_than_a_believed_one() {
    // Asleep after a start, the clock behind the last believed one.
    let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
    let c = run(&mut k, at(9, 0), 5);
    let (mut k, boot) = restart(&k, &c, Some(MINUTE_MS));
    k.asleep = true;
    let n = writes(&mut k, Clock { now_ms: utc(2027, 1, 15, 12, 0), ..boot }, 600, true);
    assert!(k.waiting());
    assert!(n <= 41, "{n} writes in ten hours");
    // An hour's wait on a clock put back.
    let mut k = kids(Some(60), Some((21 * 60, 7 * 60)));
    k.asleep = true;
    let c = run(&mut k, at(9, 0), 5);
    let n = writes(&mut k, set(&c, -6), 59, false);
    assert!(n <= 16, "{n} writes in the hour's wait");
}

fn forgotten(clock: &Clock) -> Kids {
    let mut k = kids(None, None);
    k.count(clock);
    k.waits.reset_left_ms = Some(RESET_MS);
    k.count(clock);
    k
}

#[test]
fn a_reset_is_not_ended_by_a_clock_that_starts_wrong_and_is_then_set_right() {
    let start = at(18, 0);
    let mut k = forgotten(&start);
    let asked_for = k.reset_at_ms.unwrap();
    assert_eq!(asked_for, start.now_ms + RESET_MS);
    let evening = run(&mut k, start, 120);
    assert_eq!(k.reset_at_ms, Some(asked_for), "the moment shown stands while the clock keeps time");

    // The power goes for ten minutes, and the TV starts on a date years back until the network answers.
    let (mut k, _) = restart(&k, &evening, Some(MINUTE_MS));
    let stale = Clock { now_ms: utc(2024, 1, 1, 0, 0), elapsed_ms: MINUTE_MS, ..evening };
    let stale = run(&mut k, stale, 5);
    assert_eq!(k.waits.reset_left_ms, Some(RESET_MS - 125 * MINUTE_MS));
    let right_again = Clock { now_ms: evening.now_ms + 16 * MINUTE_MS, ..stale };
    let right_again = run(&mut k, right_again, 10);
    // The ten minutes off are counted once the clock is believed, and the end is where it was.
    assert!((k.reset_at_ms.unwrap() - asked_for).abs() <= 2 * MINUTE_MS, "{}", k.reset_at_ms.unwrap() - asked_for);
    run(&mut k, right_again, 21 * 60);
    assert!(k.waits.reset_left_ms.unwrap() > 0);
    run(&mut k, later(&right_again, 21 * 60), 60);
    assert_eq!(k.waits.reset_left_ms, Some(0));
}

#[test]
fn a_reset_ends_on_a_tv_whose_clock_is_never_right() {
    let stale = Clock { now_ms: utc(2024, 1, 1, 0, 0), elapsed_ms: MINUTE_MS, ..at(0, 0) };
    let mut k = forgotten(&stale);
    // Set by hand to any date, it neither ends early nor starts over.
    let clock = run(&mut k, stale, 12 * 60);
    let clock = run(&mut k, set(&clock, 400 * 24 * 60), 6 * 60);
    assert_eq!(k.waits.reset_left_ms, Some(6 * HOUR));
    run(&mut k, set(&clock, -800 * 24 * 60), 6 * 60);
    assert_eq!(k.waits.reset_left_ms, Some(0));
}

#[test]
fn a_reset_counts_the_nights_a_tv_is_switched_off_at_the_wall() {
    let start = at(20, 0);
    let mut k = forgotten(&start);
    let bed = run(&mut k, start, 60);
    // Off at nine, and on again at eight in the morning with the clock right a minute in.
    let (mut k, _) = restart(&k, &bed, Some(MINUTE_MS));
    let morning = Clock { now_ms: bed.now_ms + 11 * HOUR, elapsed_ms: MINUTE_MS, ..bed };
    run(&mut k, morning, 5);
    let left = k.waits.reset_left_ms.unwrap();
    assert!((left - (12 * HOUR - 5 * MINUTE_MS)).abs() <= 2 * MINUTE_MS, "{}", left / MINUTE_MS);
}

#[test]
fn a_wait_after_wrong_codes_is_not_ended_by_pulling_the_plug() {
    let clock = at(18, 0);
    let mut k = kids(None, None);
    k.count(&clock);
    k.waits.code_left_ms = HOUR;
    k.waits.quiet_ms = 0;
    k.count(&clock);
    let (mut k, _) = restart(&k, &clock, Some(MINUTE_MS));
    let stale = Clock { now_ms: utc(2024, 1, 1, 0, 0), elapsed_ms: MINUTE_MS, ..clock };
    let stale = run(&mut k, stale, 30);
    assert_eq!(k.waits.code_left_ms, HOUR / 2);
    run(&mut k, stale, 90);
    assert_eq!((k.waits.code_left_ms, k.wait_until_ms), (0, None));
    assert_eq!(k.waits.quiet_ms, HOUR, "the quiet time counts from the end of the wait");
}

#[test]
fn a_reset_under_way_is_written_down_as_it_goes() {
    let clock = at(12, 0);
    let mut k = forgotten(&clock);
    let written = writes(&mut k, clock, 60, false);
    assert!((3..=6).contains(&written), "{written}");
}

#[test]
fn a_clock_put_ahead_before_the_plug_is_pulled_ends_no_wait_and_gives_no_new_day() {
    let clock = at(18, 0);
    let mut k = forgotten(&clock);
    k.daily_minutes = Some(60);
    k.count(&clock);
    k.waits.code_left_ms = HOUR;
    k.waits.quiet_ms = 0;
    k.used_ms = 60 * MINUTE_MS;
    let ahead = set(&clock, 24 * 60);
    k.count(&ahead);
    let (mut k, c) = restart(&k, &ahead, Some(MINUTE_MS));
    let c = run(&mut k, c, 5);
    assert!(k.waits.reset_left_ms.unwrap() > RESET_MS - 10 * MINUTE_MS);
    assert!(k.waits.code_left_ms > HOUR - 10 * MINUTE_MS);
    assert!(left_minutes(&k) <= 0);
    // Time really off after that still counts.
    let (mut k, c) = restart(&k, &later(&c, 180), Some(MINUTE_MS));
    run(&mut k, c, 5);
    assert_eq!(k.waits.code_left_ms, 0);
    assert!(k.waits.reset_left_ms.unwrap() < RESET_MS - 3 * HOUR);
}

#[test]
fn the_time_used_is_written_once_a_minute_while_it_counts_and_at_once_when_it_stops() {
    let seconds_on = |c: &Clock, seconds: i64| Clock { now_ms: c.now_ms + seconds * 1_000, elapsed_ms: c.elapsed_ms + seconds * 1_000, ..*c };
    let mut k = kids(Some(60), None);
    let mut c = at(10, 0);
    k.count(&c);
    k.kept = Some(Kept::of(&k));
    // A player reports every few seconds while a child watches, and each report counts the time.
    for _ in 0..11 {
        c = seconds_on(&c, 5);
        k.count(&c);
        assert!(!k.keep_due(&c), "{} ms used", k.used_ms);
    }
    c = seconds_on(&c, 5);
    k.count(&c);
    assert!(k.keep_due(&c), "a minute on");
    k.kept = Some(Kept::of(&k));
    // The TV sleeps a few seconds later, and what was watched since is written then.
    c = seconds_on(&c, 5);
    k.asleep = true;
    k.count(&c);
    assert!(k.counting_since.is_none() && k.keep_due(&c));
    k.kept = Some(Kept::of(&k));
    c = seconds_on(&c, 5);
    k.count(&c);
    assert!(!k.keep_due(&c), "asleep, nothing more is used");
}
