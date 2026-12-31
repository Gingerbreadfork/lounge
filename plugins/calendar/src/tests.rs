use super::*;
use sdk::testing::Host;
use sdk::Plugin;
use time::days_from_civil;

const HOME: &str = "https://calendar.example.com/calendar/ical/someone/private-0123abcd/basic.ics";
const WORK: &str = "https://outlook.example.com/owa/calendar/1234/5678/calendar.ics";

/// Sydney in summer: eleven hours ahead of UTC until the first Sunday of April.
const SUMMER: i32 = 660;

const SYDNEY: &str = "BEGIN:VTIMEZONE\r\nTZID:Australia/Sydney\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:+1100\r\nTZOFFSETTO:+1000\r\nDTSTART:19700405T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nTZOFFSETFROM:+1000\r\nTZOFFSETTO:+1100\r\nDTSTART:19701004T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=1SU\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

fn at(year: i64, month: u32, day: u32, hour: i64, minute: i64) -> Wall {
    Wall { day: days_from_civil(year, month, day), secs: hour * 3600 + minute * 60 }
}

/// Two in the afternoon on Thursday 17 December 2026, in Sydney.
fn that_afternoon() -> i64 {
    at(2026, 12, 17, 14, 0).at_offset(SUMMER)
}

fn event(lines: &str) -> String {
    format!("BEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\n", lines.replace('\n', "\r\n"))
}

fn calendar(parts: &[String]) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Calendar//EN\r\n{SYDNEY}{}END:VCALENDAR\r\n", parts.concat())
}

/// A home calendar as Google writes one: single events in UTC, repeating ones on a named clock.
fn home() -> String {
    calendar(&[
        event("UID:dentist@x\nSUMMARY:Dentist\nDTSTART:20261218T223000Z\nDTEND:20261218T233000Z"),
        event("UID:swim@x\nSUMMARY:Swimming\nDTSTART;TZID=Australia/Sydney:20261103T160000\nDTEND;TZID=Australia/Sydney:20261103T170000\nRRULE:FREQ=WEEKLY;BYDAY=TU\nEXDATE;TZID=Australia/Sydney:20261222T160000"),
        event("UID:books@x\nSUMMARY:Book club\nDTSTART;TZID=Australia/Sydney:20260115T190000\nDTEND;TZID=Australia/Sydney:20260115T210000\nRRULE:FREQ=MONTHLY;BYDAY=3TH"),
        event("UID:books@x\nSUMMARY:Book club at Jo's\nRECURRENCE-ID;TZID=Australia/Sydney:20261217T190000\nDTSTART;TZID=Australia/Sydney:20261218T193000\nDTEND;TZID=Australia/Sydney:20261218T213000"),
        event("UID:holidays@x\nSUMMARY:School holidays\nDTSTART;VALUE=DATE:20261215\nDTEND;VALUE=DATE:20261224"),
        event("UID:sam@x\nSUMMARY:Sam's birthday\nDTSTART;VALUE=DATE:19901220\nDTEND;VALUE=DATE:19901221\nRRULE:FREQ=YEARLY"),
        event("UID:lunch@x\nSUMMARY:Lunch\nDTSTART:20261217T023000Z\nDTEND:20261217T033000Z"),
        event("UID:breakfast@x\nSUMMARY:Breakfast\nDTSTART:20261216T210000Z\nDTEND:20261216T220000Z"),
        event("UID:off@x\nSUMMARY:Called off\nDTSTART:20261219T000000Z\nDTEND:20261219T010000Z\nSTATUS:CANCELLED"),
        event("UID:far@x\nSUMMARY:Far off\nDTSTART:20270115T000000Z\nDTEND:20270115T010000Z"),
    ])
}

fn tv() -> Host {
    let tv = Host::of::<Calendars>();
    tv.set("calendars", HOME).utc_offset(SUMMER).clock_24h(true).at(that_afternoon());
    tv.next_utc_offset(at(2027, 4, 4, 3, 0).at_offset(SUMMER), 600);
    tv
}

fn refresh(tv: &Host) -> Result<Vec<Item>, String> {
    Calendars::refresh(&tv.context())
}

fn lines(items: &[Item]) -> Vec<(&str, &str)> {
    items.iter().map(|i| (i.title.as_str(), i.subtitle.as_deref().unwrap_or(""))).collect()
}

fn leaves(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.logo.as_deref().and_then(|named| named.strip_prefix("asset:day-")).map(|file| file.trim_end_matches(".png")).unwrap_or("")).collect()
}

#[test]
fn a_calendar_becomes_what_is_coming_up_soonest_first() {
    let tv = tv();
    tv.answer(HOME, &home());
    let items = refresh(&tv).unwrap();
    assert_eq!(
        lines(&items),
        [
            // A whole day's events come before the timed ones, and one under way says when it ends.
            ("School holidays", "Today"),
            ("Lunch", "Now, until 14:30"),
            // The book club was moved from this evening, so only its new time shows.
            ("Book club at Jo's", "Tomorrow, 19:30"),
            ("Dentist", "Saturday, 09:30"),
            ("Sam's birthday", "Sunday"),
            // Next Tuesday's swimming was taken out, which leaves the one after.
            ("Swimming", "Tuesday, 16:00"),
        ]
    );
    assert_eq!(leaves(&items), ["17", "17", "18", "19", "20", "29"]);
    // In order, in the plugin's one row, and each opens the sheet that goes by its id.
    assert!(items.windows(2).all(|pair| pair[0].weight > pair[1].weight));
    assert!(items.iter().all(|i| i.row.as_deref() == Some(ROW) && i.id.starts_with("event:") && i.action == Action::sheet(&i.id)));
    // The same events keep their ids at the next refresh, and each has its own.
    let again = refresh(&tv).unwrap();
    assert_eq!(items.iter().map(|i| &i.id).collect::<Vec<_>>(), again.iter().map(|i| &i.id).collect::<Vec<_>>());
    let mut ids: Vec<&String> = items.iter().map(|i| &i.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), items.len());
}

#[test]
fn nothing_of_a_link_but_its_host_is_written_down_or_shown() {
    let tv = tv();
    // The TV's own words for a fetch that failed name the whole link.
    let said_by_the_tv = format!("The server at {HOME} took too long to answer. Check it, then try again.");
    tv.fail("GET", HOME, &said_by_the_tv);
    let shown = refresh(&tv).unwrap_err();
    assert_eq!(shown, "calendar.example.com didn't answer. Check the TV's internet connection, then try again.");
    assert!(!tv.logs().is_empty() && tv.logs().iter().all(|line| !line.contains("private-0123abcd") && !line.contains("/calendar/ical")), "{:?}", tv.logs());
    // A link that passes the TV on to a host it was not given says so, and one too large says which.
    tv.set("calendars", WORK).fail("GET", WORK, "This plugin may not reach elsewhere.example.net, which isn't on its allow list. Check the addresses in its settings.");
    assert_eq!(refresh(&tv).unwrap_err(), "outlook.example.com passes the TV on to another address, which this plugin may not open. Use the link the calendar's own service gives.");
    let large = "https://large.example.com/secret-path/basic.ics";
    tv.set("calendars", large).fail("GET", large, host::TOO_LARGE);
    assert_eq!(refresh(&tv).unwrap_err(), "The calendar at large.example.com is larger than the 8 MB a plugin may read.");
    // A calendar on a server of one's own may show a certificate no authority signed.
    let own = "https://nas.example.com/secret-path/own.ics";
    tv.set("calendars", own).fail("GET", own, &format!("Lounge couldn't trust the certificate of {own}: invalid peer certificate: UnknownIssuer."));
    assert_eq!(refresh(&tv).unwrap_err(), sdk::untrusted("nas.example.com"));
    assert!(tv.logs().iter().all(|line| !line.contains("secret-path") && !line.contains("/owa/")), "{:?}", tv.logs());
    // An event's id is made from what the calendar calls it, never from the link.
    let other = "https://ids.example.com/private-0123abcd/basic.ics";
    tv.set("calendars", other).answer(other, &home());
    assert!(refresh(&tv).unwrap().iter().all(|i| !i.id.contains("private") && i.id.len() == 22));
}

#[test]
fn a_tile_opens_the_event_whole() {
    let tv = tv();
    tv.answer(
        HOME,
        &format!(
            "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Family\r\n{SYDNEY}{}{}{}{}END:VCALENDAR\r\n",
            event("UID:a\nSUMMARY:Dentist\nDTSTART:20261218T223000Z\nDTEND:20261218T233000Z\nLOCATION:12 High St\\, Leichhardt\nDESCRIPTION:Bring the <b>forms</b>.\\nCall 555 0100 to change."),
            event("UID:b\nSUMMARY:School holidays\nDTSTART;VALUE=DATE:20261215\nDTEND;VALUE=DATE:20261224"),
            event("UID:c\nSUMMARY:Night shift\nDTSTART:20261217T100000Z\nDTEND:20261217T200000Z"),
            event("UID:d\nDTSTART;VALUE=DATE:20261228"),
        ),
    );
    let items = refresh(&tv).unwrap();
    let sheet_of = |title: &str| Calendars::sheet(&items.iter().find(|i| i.title == title).unwrap().id).unwrap();
    let rows = |sheet: &Sheet| sheet.rows.iter().map(|row| format!("{}: {}", row.title, row.subtitle.as_deref().unwrap_or(""))).collect::<Vec<_>>();
    let dentist = sheet_of("Dentist");
    assert_eq!(dentist.title, "Dentist");
    assert_eq!(rows(&dentist), ["When: Saturday 19, 09:30 – 10:30", "Where: 12 High St, Leichhardt", "Notes: Bring the forms. Call 555 0100 to change.", "Calendar: Family"]);
    // Whole days say their first and last, and a night that ends tomorrow says both ends.
    assert_eq!(rows(&sheet_of("School holidays"))[..1], ["When: Tuesday 15 – Wednesday 23"]);
    assert_eq!(rows(&sheet_of("Night shift"))[..1], ["When: Today, 21:00 – Tomorrow, 07:00"]);
    // An event that says little has a sheet of what there is.
    assert_eq!((sheet_of("No title").title.as_str(), rows(&sheet_of("No title"))), ("No title", vec!["When: Monday 28".to_string(), "Calendar: Family".to_string()]));
    assert!(dentist.rows.iter().all(|row| row.kind == sdk::SheetRowKind::Text));
    assert_eq!(Calendars::sheet("event:0000000000000000").unwrap_err(), "That event has passed or left the calendar.");
    // The sheet follows the TV's clock as it is now, and an event that is over has none.
    tv.clock_24h(false);
    assert_eq!(rows(&sheet_of("Dentist"))[0], "When: Saturday 19, 9:30 am – 10:30 am");
    let in_chinese = sdk::words::in_language("zh-CN", &[<Calendars as sdk::Plugin>::locales()], || rows(&sheet_of("Night shift"))[0].clone());
    assert!(in_chinese.contains("今天下午 9:00") && in_chinese.contains("明天上午 7:00"), "{in_chinese}");
    tv.at(that_afternoon() + 3 * DAY_MS);
    assert_eq!(Calendars::sheet(&items.iter().find(|i| i.title == "Dentist").unwrap().id).unwrap_err(), "That event has passed or left the calendar.");
    assert_eq!(rows(&sheet_of("School holidays"))[0], "When: Tuesday 15 – Wednesday 23");
}

#[test]
fn an_event_that_ends_at_midnight_ends_that_day() {
    let tv = tv();
    tv.answer(HOME, &calendar(&[event("UID:a\nSUMMARY:Late film\nDTSTART;TZID=Australia/Sydney:20261217T220000\nDTEND;TZID=Australia/Sydney:20261218T000000")]));
    let items = refresh(&tv).unwrap();
    assert_eq!(Calendars::sheet(&items[0].id).unwrap().rows[0].subtitle.as_deref(), Some("Today, 22:00 – 00:00"));
}

#[test]
fn all_day_events_can_be_left_out() {
    let tv = tv();
    tv.answer(HOME, &home());
    tv.set("all_day", "false");
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Lunch", "Now, until 14:30"), ("Book club at Jo's", "Tomorrow, 19:30"), ("Dentist", "Saturday, 09:30"), ("Swimming", "Tuesday, 16:00")]);
    tv.set("all_day", "true");
    assert_eq!(refresh(&tv).unwrap().len(), 6);
}

#[test]
fn a_file_the_server_says_is_unchanged_is_not_read_again() {
    let tv = tv();
    let versioned = |body: &str, etag: &str| sdk::HttpResponse { status: 200, body: body.into(), headers: [("ETag".to_string(), etag.to_string()), ("last-modified".to_string(), "Wed, 16 Dec 2026 14:28:52 GMT".to_string())].into(), ..Default::default() };
    // The answers to one address are given in turn: the file, word that it stands, then a new file.
    tv.answer_with("GET", HOME, versioned(&home(), "\"v1\""));
    tv.answer_with("GET", HOME, sdk::HttpResponse { status: 304, ..Default::default() });
    tv.answer_with("GET", HOME, versioned(&calendar(&[event("UID:new\nSUMMARY:New\nDTSTART:20261218T223000Z")]), "\"v2\""));
    let first = refresh(&tv).unwrap();
    assert!(tv.requests()[0].headers.keys().all(|name| !name.eq_ignore_ascii_case("If-None-Match")));
    // Half an hour on the lunch is over, and the rest is as it was, without the file.
    tv.at(that_afternoon() + 31 * 60_000);
    let second = refresh(&tv).unwrap();
    assert_eq!((tv.requests()[1].headers["If-None-Match"].as_str(), tv.requests()[1].headers["If-Modified-Since"].as_str()), ("\"v1\"", "Wed, 16 Dec 2026 14:28:52 GMT"));
    assert_eq!(lines(&second), lines(&first).into_iter().filter(|(title, _)| *title != "Lunch").collect::<Vec<_>>());
    assert_eq!(lines(&refresh(&tv).unwrap()), [("New", "Saturday, 09:30")]);
    assert_eq!(tv.requests()[2].headers["If-None-Match"], "\"v1\"");
    // Nothing of the link is in what is kept, and what is kept goes when the link does.
    let key = format!("kept:{:016x}", hash(HOME));
    assert!(tv.kept(&key).is_some_and(|kept| !String::from_utf8_lossy(&kept).contains("private-0123abcd")));
    tv.set("calendars", WORK).answer(WORK, &calendar(&[]));
    refresh(&tv).unwrap();
    assert!(tv.kept(&key).is_none() && tv.kept(&format!("kept:{:016x}", hash(WORK))).is_some());
}

#[test]
fn what_was_kept_serves_on_later_days_and_not_on_another_clock() {
    let tv = tv();
    let versioned = |body: &str| sdk::HttpResponse { status: 200, body: body.into(), headers: [("etag".to_string(), "\"v1\"".to_string())].into(), ..Default::default() };
    let unchanged = || sdk::HttpResponse { status: 304, ..Default::default() };
    tv.answer_with("GET", HOME, versioned(&home())).answer_with("GET", HOME, unchanged()).answer_with("GET", HOME, unchanged()).answer_with("GET", HOME, versioned(&home()));
    refresh(&tv).unwrap();
    // Four days on, what has passed is gone, the days are named afresh and the far end has moved on.
    tv.at(that_afternoon() + 4 * DAY_MS);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("School holidays", "Today"), ("Swimming", "Tuesday, 16:00")]);
    // A day after the server last said the file stood, it cannot be reached, and the copy still serves.
    tv.at(that_afternoon() + 4 * DAY_MS + 23 * 3_600_000);
    refresh(&tv).unwrap();
    tv.fail("GET", HOME, "timed out");
    let requests = tv.requests().len();
    // On another clock the copy is not asked about: the file is fetched whole.
    tv.utc_offset(600);
    refresh(&tv).unwrap();
    assert!(tv.requests()[requests].headers.keys().all(|name| !name.eq_ignore_ascii_case("If-None-Match")));
    tv.at(that_afternoon() + 5 * DAY_MS + 22 * 3_600_000);
    assert!(refresh(&tv).is_ok() && tv.logs().iter().any(|line| line.contains("as it was read before")));
}

#[test]
fn what_was_worked_out_too_long_ago_to_reach_far_enough_ahead_is_not_shown() {
    let tv = tv();
    let versioned = sdk::HttpResponse { status: 200, body: home(), headers: [("etag".to_string(), "\"v1\"".to_string())].into(), ..Default::default() };
    tv.answer_with("GET", HOME, versioned).answer_with("GET", HOME, sdk::HttpResponse { status: 304, ..Default::default() }).fail("GET", HOME, "timed out");
    refresh(&tv).unwrap();
    // Fifteen days on it still reaches a month ahead, and the server is asked only whether it stands.
    tv.at(that_afternoon() + 15 * DAY_MS);
    refresh(&tv).unwrap();
    assert!(tv.requests()[1].headers.contains_key("If-None-Match"));
    // The day after it does not: the file is asked for whole, and with the server away half a
    // day after it last answered, a copy that ends short of the month is not shown in its place.
    tv.at(that_afternoon() + 15 * DAY_MS + DAY_MS / 2);
    assert_eq!(refresh(&tv).unwrap_err(), "calendar.example.com didn't answer. Check the TV's internet connection, then try again.");
    assert!(tv.requests()[2].headers.keys().all(|name| !name.eq_ignore_ascii_case("If-None-Match")));
}

#[test]
fn a_busy_calendar_is_kept_only_while_it_fits_and_cleared_links_leave_nothing() {
    let tv = tv();
    // Six meetings a day for weeks, each with long words, are more than one key may hold.
    let long = "x".repeat(400);
    let busy: Vec<String> = (0..6).map(|n| event(&format!("UID:{long}{n}\nSUMMARY:{long}\nLOCATION:{long}\nDESCRIPTION:{long}\nDTSTART;TZID=Australia/Sydney:20261201T{:02}0000\nRRULE:FREQ=DAILY", 8 + n))).collect();
    tv.answer(HOME, &format!("BEGIN:VCALENDAR\r\nX-WR-CALNAME:{long}\r\n{SYDNEY}{}END:VCALENDAR\r\n", busy.concat()));
    let items = refresh(&tv).unwrap();
    let key = format!("kept:{:016x}", hash(HOME));
    assert!(items.len() == MOST_TILES && tv.kept(&key).is_none_or(|kept| kept.len() <= MOST_KEPT_BYTES));
    assert_eq!(items[0].title.chars().count(), MOST_WORDS);
    // A calendar of ordinary size is kept, and goes with what was shown when the links do.
    let other = "https://calendar.example.com/other/basic.ics";
    tv.set("calendars", other).answer(other, &home());
    refresh(&tv).unwrap();
    let kept = [format!("kept:{:016x}", hash(other)), format!("seen:{:016x}", hash(other)), SHOWN_KEY.to_string()];
    assert!(kept.iter().all(|key| tv.kept(key).is_some()));
    tv.set("calendars", " ");
    assert_eq!(refresh(&tv).unwrap_err(), "Add the calendar link in the plugin's settings.");
    assert!(kept.iter().all(|key| tv.kept(key).is_none()), "{:?}", kept.iter().map(|key| tv.kept(key).is_some()).collect::<Vec<_>>());
}

#[test]
fn a_calendar_that_cannot_be_reached_shows_as_it_was_read_for_a_day() {
    let tv = tv();
    tv.answer(HOME, &home()).fail("GET", HOME, "timed out");
    let first = refresh(&tv).unwrap();
    tv.at(that_afternoon() + 60_000);
    assert_eq!(lines(&refresh(&tv).unwrap()), lines(&first));
    assert!(tv.logs().iter().any(|line| line.contains("Showing the calendar as it was read before")), "{:?}", tv.logs());
    // A day on, what was read is too old to stand in.
    tv.at(that_afternoon() + DAY_MS);
    assert_eq!(refresh(&tv).unwrap_err(), "calendar.example.com didn't answer. Check the TV's internet connection, then try again.");
    // A server that asks to be left alone a while is one that cannot be reached for now.
    let busy = "https://busy.example.com/secret/basic.ics";
    tv.at(that_afternoon()).set("calendars", busy);
    tv.answer(busy, &home()).answer_with("GET", busy, sdk::HttpResponse { status: 429, ..Default::default() });
    assert_eq!(refresh(&tv).unwrap().len(), refresh(&tv).unwrap().len());
    // A link that is refused is not covered by what was read before.
    let gone = "https://gone.example.com/secret/basic.ics";
    tv.at(that_afternoon()).set("calendars", gone);
    tv.answer(gone, &home()).answer_with("GET", gone, sdk::HttpResponse { status: 404, ..Default::default() });
    refresh(&tv).unwrap();
    assert!(refresh(&tv).unwrap_err().contains("no longer gives a calendar"));
}

#[test]
fn how_far_ahead_is_the_person_s_choice() {
    let tv = tv();
    tv.answer(HOME, &home());
    let titles = |items: &[Item]| items.iter().map(|i| i.title.clone()).collect::<Vec<_>>();
    tv.set("ahead", "7");
    assert_eq!(titles(&refresh(&tv).unwrap()), ["School holidays", "Lunch", "Book club at Jo's", "Dentist", "Sam's birthday"]);
    tv.set("ahead", "30");
    assert_eq!(titles(&refresh(&tv).unwrap())[5..], ["Swimming", "Swimming", "Swimming", "Far off"]);
    tv.set_as_typed("ahead", "400");
    assert_eq!(refresh(&tv).unwrap().len(), 6);
}

#[test]
fn a_twelve_hour_clock_is_written_as_the_tv_shows_it() {
    let tv = tv();
    tv.clock_24h(false).answer(
        HOME,
        &calendar(&[
            event("UID:a\nSUMMARY:Film\nDTSTART;TZID=Australia/Sydney:20261217T193000\nDTEND;TZID=Australia/Sydney:20261217T220000"),
            event("UID:b\nSUMMARY:Noon\nDTSTART;TZID=Australia/Sydney:20261218T120000"),
            event("UID:c\nSUMMARY:Midnight\nDTSTART;TZID=Australia/Sydney:20261219T000000"),
            event("UID:d\nSUMMARY:Lunch\nDTSTART;TZID=Australia/Sydney:20261217T133000\nDTEND;TZID=Australia/Sydney:20261217T143000"),
        ]),
    );
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Lunch", "Now, until 2:30 pm"), ("Film", "Today, 7:30 pm"), ("Noon", "Tomorrow, 12:00 pm"), ("Midnight", "Saturday, 12:00 am")]);
}

#[test]
fn times_follow_the_tv_s_clock_through_a_change_of_daylight_saving() {
    let tv = tv();
    // The Tuesday before the clocks go back.
    tv.at(at(2027, 3, 30, 9, 0).at_offset(SUMMER));
    tv.answer(
        HOME,
        &calendar(&[
            // Ten at night in UTC is nine the next morning once Sydney is ten hours ahead.
            event("UID:a\nSUMMARY:After the change\nDTSTART:20270405T230000Z"),
            event("UID:b\nSUMMARY:Before the change\nDTSTART:20270401T220000Z"),
            event("UID:c\nSUMMARY:On no clock\nDTSTART:20270406T170000"),
            event("UID:d\nSUMMARY:Each week\nDTSTART;TZID=Australia/Sydney:20270301T080000\nRRULE:FREQ=WEEKLY"),
        ]),
    );
    assert_eq!(
        lines(&refresh(&tv).unwrap()),
        [("Before the change", "Friday, 09:00"), ("Each week", "Monday, 08:00"), ("After the change", "Tuesday, 09:00"), ("On no clock", "Tuesday, 17:00"), ("Each week", "Monday, 08:00")]
    );
}

#[test]
fn a_calendar_from_outlook_names_its_zones_its_own_way() {
    let tv = tv();
    let outlook = "BEGIN:VCALENDAR\r\nMETHOD:PUBLISH\r\nPRODID:Microsoft Exchange Server 2010\r\nVERSION:2.0\r\nX-WR-CALNAME:Calendar\r\nBEGIN:VTIMEZONE\r\nTZID:AUS Eastern Standard Time\r\nBEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+1100\r\nTZOFFSETTO:+1000\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=4\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+1000\r\nTZOFFSETTO:+1100\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=10\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\nBEGIN:VTIMEZONE\r\nTZID:W. Europe Standard Time\r\nBEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:040000008200E00074C5B7101A82E008\r\nSUMMARY:Stand-up\r\nDTSTART;TZID=AUS Eastern Standard Time:20261221T090000\r\nDTEND;TZID=AUS Eastern Standard Time:20261221T091500\r\nCLASS:PUBLIC\r\nBEGIN:VALARM\r\nSUMMARY:Reminder\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:2\r\nSUMMARY:Call with Berlin\r\nDTSTART;TZID=\"W. Europe Standard Time\":20261221T100000\r\nDTEND;TZID=\"W. Europe Standard Time\":20261221T110000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:3\r\nSUMMARY:Review\r\nDTSTART;TZID=Customized Time Zone:20261222T110000\r\nDTEND;TZID=Customized Time Zone:20261222T120000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:5\r\nSUMMARY:Conference\r\nDTSTART;TZID=AUS Eastern Standard Time:20261223T000000\r\nDTEND;TZID=AUS Eastern Standard Time:20261225T000000\r\nX-MICROSOFT-CDO-ALLDAYEVENT:TRUE\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:4\r\nSUMMARY:Pay day\r\nDTSTART;VALUE=DATE:20260130\r\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    tv.set("calendars", WORK).answer(WORK, outlook);
    assert_eq!(
        lines(&refresh(&tv).unwrap()),
        [
            ("Stand-up", "Monday, 09:00"),
            // Ten in the morning in Berlin is eight in the evening in Sydney.
            ("Call with Berlin", "Monday, 20:00"),
            // A zone the file does not describe is read on the TV's own clock, and the log says so.
            ("Review", "Tuesday, 11:00"),
            // Midnight to midnight with Outlook's mark is an event of whole days.
            ("Conference", "Wednesday"),
        ]
    );
    assert!(tv.logs().iter().any(|line| line.contains("does not describe Customized Time Zone")), "{:?}", tv.logs());
    let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    assert_eq!(note().as_deref(), Some("The calendar at outlook.example.com names a time zone without describing it (Customized Time Zone), so those times are shown as if on the TV's own clock. They are right only if the TV is in that time zone."));
    // Once that meeting has passed, no time shown is in doubt and the page says no more.
    tv.at(at(2026, 12, 22, 12, 30).at_offset(SUMMER));
    refresh(&tv).unwrap();
    assert_eq!(note(), None);
    tv.at(that_afternoon());
    tv.set("ahead", "30");
    assert_eq!(lines(&refresh(&tv).unwrap())[4], ("Pay day", "Thursday"));
}

#[test]
fn each_calendar_is_told_of_the_zone_it_does_not_describe() {
    let tv = tv();
    let in_zone = |title: &str, zone: &str, day: u32| calendar(&[event(&format!("UID:{title}\nSUMMARY:{title}\nDTSTART;TZID={zone}:202612{day}T110000"))]);
    tv.set("calendars", &format!("{HOME} {WORK}")).answer(HOME, &in_zone("Call", "America/New_York", 18)).answer(WORK, &in_zone("Visit", "Asia/Tokyo", 19));
    assert_eq!(refresh(&tv).unwrap().len(), 2);
    let note = String::from_utf8(tv.kept(sdk::NOTE_KEY).unwrap()).unwrap();
    let said: Vec<&str> = note.lines().map(|line| line.split(", so").next().unwrap()).collect();
    assert_eq!(said, ["The calendar at calendar.example.com names a time zone without describing it (America/New_York)", "The calendar at outlook.example.com names a time zone without describing it (Asia/Tokyo)"]);
}

/// New York's clock as a TV tells it: five hours behind UTC, and four in summer.
fn new_york(tv: &Host) {
    let utc = |month: u32, day: u32, hour: i64| at(if month < 12 { 2027 } else { 2026 }, month, day, hour, 0).at_offset(0);
    tv.zone("America/New_York", -300, &[(at(2026, 3, 8, 7, 0).at_offset(0), -240), (at(2026, 11, 1, 6, 0).at_offset(0), -300), (utc(3, 14, 7), -240), (utc(11, 7, 6), -300)]);
}

#[test]
fn a_zone_the_file_does_not_describe_is_read_on_the_clock_the_tv_tells_for_it() {
    let tv = tv();
    // Nine in the morning in New York, and a rule that is logged each time the file is worked out.
    let file = calendar(&[
        event("UID:call@x\nSUMMARY:Call\nDTSTART;TZID=America/New_York:20261218T090000\nDTEND;TZID=America/New_York:20261218T100000"),
        event("UID:pills@x\nSUMMARY:Tablets\nDTSTART:20270301T000000Z\nRRULE:FREQ=HOURLY;INTERVAL=8"),
    ]);
    let whole = || sdk::HttpResponse { status: 200, body: file.clone(), headers: [("etag".to_string(), "\"v1\"".to_string())].into(), ..Default::default() };
    let unchanged = || sdk::HttpResponse { status: 304, ..Default::default() };
    tv.answer_with("GET", HOME, whole()).answer_with("GET", HOME, whole()).answer_with("GET", HOME, unchanged()).answer_with("GET", HOME, unchanged()).answer_with("GET", HOME, whole());
    let worked_out = || tv.logs().iter().filter(|line| line.contains("does not work out")).count();
    let asked_whether_changed = || tv.requests().last().unwrap().headers.keys().any(|name| name.eq_ignore_ascii_case("If-None-Match"));
    let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    let mut minutes = 0;
    let mut later = || {
        minutes += 15;
        tv.at(that_afternoon() + minutes * 60_000);
        refresh(&tv).unwrap()
    };
    // A Lounge that tells no zones reads the time on its own clock, and the page says so.
    assert_eq!(lines(&later()), [("Call", "Tomorrow, 09:00")]);
    assert!(note().unwrap().contains("(America/New_York)"));
    // Once the TV tells the zone, the file is read again without asking whether it changed:
    // nine in New York is one the next morning in Sydney, and there is nothing left to say.
    new_york(&tv);
    assert_eq!(lines(&later()), [("Call", "Saturday, 01:00")]);
    assert_eq!((worked_out(), asked_whether_changed(), note()), (2, false, None));
    assert_eq!(tv.logs().iter().filter(|line| line.contains("the TV does not know")).count(), 1, "{:?}", tv.logs());
    // That happens once: from then on the file is only asked about.
    assert_eq!(lines(&later()), [("Call", "Saturday, 01:00")]);
    assert_eq!((worked_out(), asked_whether_changed()), (2, true));
    // What the TV tells reaches further as time passes, and a change past what was read is none.
    tv.zone("America/New_York", -300, &[(at(2026, 3, 8, 7, 0).at_offset(0), -240), (at(2026, 11, 1, 6, 0).at_offset(0), -300), (at(2027, 3, 14, 7, 0).at_offset(0), -240), (at(2027, 11, 7, 6, 0).at_offset(0), -300), (at(2028, 3, 12, 7, 0).at_offset(0), -240)]);
    assert_eq!(lines(&later()), [("Call", "Saturday, 01:00")]);
    assert_eq!((worked_out(), asked_whether_changed()), (2, true));
    // A change to the clock the times were read on has them read again.
    tv.zone("America/New_York", -300, &[(at(2026, 3, 8, 7, 0).at_offset(0), -240)]);
    assert_eq!(lines(&later()), [("Call", "Saturday, 00:00")]);
    assert_eq!((worked_out(), asked_whether_changed()), (3, false));
}

#[test]
fn a_moved_meeting_of_a_series_in_such_a_zone_shows_once() {
    let tv = tv();
    let file = calendar(&[
        event("UID:sync@x\nSUMMARY:Sync\nDTSTART;TZID=America/New_York:20261204T090000\nDTEND;TZID=America/New_York:20261204T093000\nRRULE:FREQ=WEEKLY;BYDAY=FR"),
        // The one that moved says when it would have been as a moment on UTC.
        event("UID:sync@x\nSUMMARY:Sync, later\nRECURRENCE-ID:20261218T140000Z\nDTSTART;TZID=America/New_York:20261218T110000\nDTEND;TZID=America/New_York:20261218T113000"),
    ]);
    tv.answer(HOME, &file);
    // Read on the TV's own clock, the meeting that moved is not found among the series.
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Sync", "Tomorrow, 09:00"), ("Sync, later", "Tomorrow, 11:00"), ("Sync", "Friday, 09:00")]);
    new_york(&tv);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Sync, later", "Saturday, 03:00"), ("Sync", "Saturday, 01:00")]);
}

#[test]
fn a_zone_is_known_by_the_names_calendars_give_it() {
    let tv = tv();
    new_york(&tv);
    // The TV knows Kyiv by its older name alone, and has a clock for the letters EST.
    tv.zone("Europe/Berlin", 60, &[]).zone("Europe/Kiev", 120, &[]).zone("EST", -300, &[]).zone("Japan", 540, &[]);
    let on = |title: &str, zone: &str, hour: u32| event(&format!("UID:{title}\nSUMMARY:{title}\nDTSTART;TZID={zone}:20261218T{hour:02}0000"));
    let file = calendar(&[
        on("Windows", "Eastern Standard Time", 9),
        on("Prefixed", "/freeassociation.sourceforge.net/Europe/Berlin", 10),
        on("After a slash", "/Europe/Berlin", 8),
        on("A place", "Japan", 17),
        on("Renamed", "Europe/Kyiv", 12),
        on("Outlook's UTC", "\"tzone://Microsoft/Utc\"", 11),
        // A name on a screen and an abbreviation could each be more than one zone's.
        on("On a screen", "\"(UTC-05:00) Eastern Time (US & Canada)\"", 13),
        on("Abbreviated", "EST", 14),
        on("Too long", &format!("Europe/{}", "x".repeat(300)), 15),
    ]);
    tv.answer(HOME, &file);
    assert_eq!(
        lines(&refresh(&tv).unwrap()),
        [("On a screen", "Tomorrow, 13:00"), ("Abbreviated", "Tomorrow, 14:00"), ("Too long", "Tomorrow, 15:00"), ("After a slash", "Tomorrow, 18:00"), ("A place", "Tomorrow, 19:00"), ("Prefixed", "Tomorrow, 20:00"), ("Renamed", "Tomorrow, 21:00"), ("Outlook's UTC", "Tomorrow, 22:00"), ("Windows", "Saturday, 01:00")]
    );
    let note = String::from_utf8(tv.kept(sdk::NOTE_KEY).unwrap()).unwrap();
    assert!(note.contains(&format!("((UTC-05:00) Eastern Time (US & Canada), EST, Europe/{})", "x".repeat(33))), "{note}");
}

#[test]
fn a_zone_described_with_no_clock_in_it_is_taken_as_not_described() {
    let tv = tv();
    let call = event("UID:call@x\nSUMMARY:Call\nDTSTART;TZID=America/New_York:20261218T090000");
    tv.answer(HOME, &format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nEND:VTIMEZONE\r\n{call}END:VCALENDAR\r\n"));
    let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    // Where the TV does not know the zone either, the page says whose clock the time is on.
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Call", "Tomorrow, 09:00")]);
    assert!(note().unwrap().contains("(America/New_York)"));
    new_york(&tv);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Call", "Saturday, 01:00")]);
    assert_eq!(note(), None);
}

#[test]
fn the_file_s_own_account_of_a_zone_is_taken_before_the_tv_s() {
    let usual = {
        let tv = tv();
        tv.answer(HOME, &home());
        refresh(&tv).unwrap()
    };
    // A TV that takes Sydney for a place on UTC changes nothing a file says of Sydney itself.
    let tv = tv();
    tv.zone("Australia/Sydney", 0, &[]).answer(HOME, &home());
    assert_eq!(refresh(&tv).unwrap(), usual);
    assert!(usual.len() > 3);
}

#[test]
fn only_so_many_of_a_calendar_s_zones_are_asked_after() {
    let tv = tv();
    let events: Vec<String> = (0..MOST_ZONES_ASKED + 4)
        .map(|n| {
            tv.zone(&format!("Made/Up_{n}"), 0, &[]);
            event(&format!("UID:{n}\nSUMMARY:Meeting {n}\nDTSTART;TZID=Made/Up_{n}:20261218T090000"))
        })
        .collect();
    tv.answer(HOME, &calendar(&events));
    let shown = refresh(&tv).unwrap();
    let at_hour = |hour: &str| shown.iter().filter(|item| item.subtitle.as_deref() == Some(hour)).count();
    // Nine on UTC is eight in the evening in Sydney, and the rest are left on the TV's clock.
    assert_eq!((at_hour("Tomorrow, 20:00"), at_hour("Tomorrow, 09:00")), (MOST_ZONES_ASKED, 4));
    let note = String::from_utf8(tv.kept(sdk::NOTE_KEY).unwrap()).unwrap();
    let named: Vec<&str> = note.split(['(', ')']).nth(1).unwrap().split(", ").collect();
    assert!(named.len() == MOST_ZONES && named.iter().all(|zone| ["Made/Up_16", "Made/Up_17", "Made/Up_18", "Made/Up_19"].contains(zone)), "{note}");
}

#[test]
fn several_calendars_share_the_row_and_one_that_fails_leaves_the_rest() {
    let tv = tv();
    let both = format!("{HOME}  webcal://outlook.example.com/owa/calendar/1234/5678/calendar.ics\n{HOME}");
    tv.set("calendars", &both);
    let home = calendar(&[event("UID:a\nSUMMARY:Dentist\nDTSTART:20261218T223000Z"), event("UID:shared\nSUMMARY:Dinner\nDTSTART:20261218T080000Z")]);
    let work = calendar(&[event("UID:b\nSUMMARY:Stand-up\nDTSTART:20261217T220000Z"), event("UID:shared\nSUMMARY:Dinner\nDTSTART:20261218T080000Z")]);
    // The answers to one address are given in turn: both calendars, then one, then neither.
    let gone = || sdk::HttpResponse { status: 404, ..Default::default() };
    tv.answer(HOME, &home).answer(HOME, &home).answer_with("GET", HOME, gone());
    tv.answer(WORK, &work).answer_with("GET", WORK, gone());
    // The same dinner in both calendars is shown once.
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Stand-up", "Tomorrow, 09:00"), ("Dinner", "Tomorrow, 19:00"), ("Dentist", "Saturday, 09:30")]);
    assert_eq!(tv.requests().into_iter().map(|r| r.url).collect::<Vec<_>>(), [HOME, WORK]);
    assert_eq!(tv.kept(sdk::NOTE_KEY), None);
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Dinner", "Tomorrow, 19:00"), ("Dentist", "Saturday, 09:30")]);
    assert!(tv.logs().iter().any(|line| line.contains("outlook.example.com no longer gives a calendar")), "{:?}", tv.logs());
    let note = String::from_utf8(tv.kept(sdk::NOTE_KEY).unwrap()).unwrap();
    assert_eq!(note, "outlook.example.com no longer gives a calendar at that link. Copy the link from the calendar's sharing settings again.");
    // With none of them read, the first one's trouble is what the person is told.
    assert_eq!(refresh(&tv).unwrap_err(), "calendar.example.com no longer gives a calendar at that link. Copy the link from the calendar's sharing settings again.");
}

#[test]
fn what_goes_wrong_is_said_without_the_link() {
    let tv = tv();
    // The answers to one address are given in turn.
    tv.answer(HOME, "<!DOCTYPE html><html><body>Sign in to continue</body></html>");
    tv.answer_with("GET", HOME, sdk::HttpResponse { status: 404, ..Default::default() });
    tv.answer_with("GET", HOME, sdk::HttpResponse { status: 503, ..Default::default() });
    assert_eq!(refresh(&tv).unwrap_err(), "calendar.example.com sent something that is not a calendar. Use the calendar's iCal link, which often ends in .ics.");
    assert_eq!(refresh(&tv).unwrap_err(), "calendar.example.com no longer gives a calendar at that link. Copy the link from the calendar's sharing settings again.");
    assert_eq!(refresh(&tv).unwrap_err(), "calendar.example.com answered with error 503. Try again later.");
    tv.set("calendars", "calendar.example.com/basic.ics");
    assert_eq!(refresh(&tv).unwrap_err(), "One of the calendar links does not open with https:// or webcal://. Copy each link whole from the calendar's sharing settings.");
    tv.set("calendars", "  ");
    assert_eq!(refresh(&tv).unwrap_err(), "Add the calendar link in the plugin's settings.");
}

#[test]
fn an_empty_stretch_says_so_on_one_tile() {
    let tv = tv();
    tv.answer(HOME, &calendar(&[event("UID:far@x\nSUMMARY:Far off\nDTSTART:20270315T000000Z")]));
    let within = |ahead: &str| {
        tv.set("ahead", ahead);
        let items = refresh(&tv).unwrap();
        assert_eq!((items.len(), items[0].id.as_str(), items[0].title.as_str(), leaves(&items)[0]), (1, "nothing", "Nothing coming up", "17"));
        items[0].subtitle.clone().unwrap()
    };
    assert_eq!((within("7"), within("14"), within("30")), ("In the next week".into(), "In the next two weeks".into(), "In the next month".into()));
}

#[test]
fn events_are_read_as_they_are_meant() {
    let tv = tv();
    let served = std::cell::Cell::new(0);
    // Each calendar is served at a link of its own, since an address keeps the answers it was given.
    let shown = |parts: &[String]| {
        served.set(served.get() + 1);
        let link = format!("https://calendar.example.com/{}/basic.ics", served.get());
        tv.set("calendars", &link).answer(&link, &calendar(parts));
        refresh(&tv).unwrap().into_iter().map(|i| format!("{}: {}", i.title, i.subtitle.unwrap_or_default())).collect::<Vec<_>>()
    };
    // A length of time stands in for an end, and a reminder with no length shows until its moment.
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Film\nDTSTART:20261217T020000Z\nDURATION:PT2H"), event("UID:b\nSUMMARY:Call Mum\nDTSTART:20261217T040000Z")]), ["Film: Now, until 15:00", "Call Mum: Today, 15:00"]);
    // Something under way that ends another day says only that it is on now.
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Night shift\nDTSTART:20261217T010000Z\nDTEND:20261217T200000Z")]), ["Night shift: Now"]);
    // A rule that ends on a day, at a moment or after a count stops there.
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Course\nDTSTART;TZID=Australia/Sydney:20261201T180000\nRRULE:FREQ=WEEKLY;UNTIL=20261222T070000Z")]), ["Course: Tuesday, 18:00"]);
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Course\nDTSTART;TZID=Australia/Sydney:20261201T180000\nRRULE:FREQ=WEEKLY;UNTIL=20261222T065959Z")]).len(), 1);
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Course\nDTSTART;VALUE=DATE:20261203\nRRULE:FREQ=WEEKLY;COUNT=4")]), ["Course: Today", "Course: Thursday"]);
    // A day added beside the rule's, and a rule this does not work out, which shows its first time.
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Market\nDTSTART;VALUE=DATE:20261205\nRRULE:FREQ=MONTHLY;BYDAY=1SA\nRDATE;VALUE=DATE:20261219")]), ["Market: Saturday"]);
    // A time added to a meeting with a time keeps its time.
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Class\nDTSTART:20261201T070000Z\nRRULE:FREQ=WEEKLY;COUNT=2\nRDATE:20261218T203000Z")]), ["Class: Saturday, 07:30"]);
    assert_eq!(shown(&[event("UID:a\nSUMMARY:Pills\nDTSTART;TZID=Australia/Sydney:20261218T080000\nRRULE:FREQ=HOURLY;INTERVAL=8")]), ["Pills: Tomorrow, 08:00"]);
    assert!(tv.logs().iter().any(|line| line.contains("does not work out (FREQ=HOURLY;INTERVAL=8)")), "{:?}", tv.logs());
    // No event's title is written to the log.
    assert!(tv.logs().iter().all(|line| !["Pills", "Market", "Course"].iter().any(|title| line.contains(title))), "{:?}", tv.logs());
    // An event with no title still has a tile, and one with no identifier is told apart by its title.
    assert_eq!(shown(&[event("UID:a\nDTSTART:20261218T000000Z"), event("SUMMARY:One\nDTSTART:20261218T010000Z"), event("SUMMARY:Two\nDTSTART:20261218T010000Z")]), ["No title: Tomorrow, 11:00", "One: Tomorrow, 12:00", "Two: Tomorrow, 12:00"]);
    // A moved meeting that was then called off leaves nothing behind.
    assert!(shown(&[
        event("UID:a\nSUMMARY:Review\nDTSTART;TZID=Australia/Sydney:20261211T100000\nRRULE:FREQ=WEEKLY;COUNT=2"),
        event("UID:a\nSUMMARY:Review\nRECURRENCE-ID;TZID=Australia/Sydney:20261218T100000\nDTSTART;TZID=Australia/Sydney:20261218T110000\nSTATUS:CANCELLED"),
    ])[0]
    .starts_with("Nothing coming up"));
}

/// The days of the month a daily event of whole days from the 18th is shown on, as a TV
/// `offset` minutes ahead of UTC shows it on the 17th.
fn days_shown(offset: i32, rule: &str) -> Vec<String> {
    days_of(offset, &[event(&format!("UID:a\nSUMMARY:Away\nDTSTART;VALUE=DATE:20261218\nRRULE:{rule}"))])
}

/// The days of the month a calendar's events are shown on, as a TV `offset` minutes ahead of
/// UTC shows them on the 17th.
fn days_of(offset: i32, events: &[String]) -> Vec<String> {
    let tv = Host::of::<Calendars>();
    tv.set("calendars", HOME).utc_offset(offset).at(at(2026, 12, 17, 14, 0).at_offset(offset));
    tv.answer(HOME, &calendar(events));
    leaves(&refresh(&tv).unwrap()).into_iter().map(str::to_string).collect()
}

/// Clocks from Hawaii to New Zealand, some of them half an hour off the rest.
const CLOCKS: [i32; 12] = [-600, -480, -300, -210, 0, 60, 120, 330, 480, 540, SUMMER, 780];

#[test]
fn an_event_of_whole_days_keeps_its_last_day_on_every_clock() {
    let last = ["18", "19", "20"];
    for tv in CLOCKS {
        // The day itself, a time on no clock, and the count of days, which are the same everywhere.
        for rule in ["FREQ=DAILY;UNTIL=20261220", "FREQ=DAILY;UNTIL=20261220T000000", "FREQ=DAILY;UNTIL=20261220T235959", "FREQ=DAILY;COUNT=3", "FREQ=DAILY;COUNT=5;UNTIL=20261220"] {
            assert_eq!(days_shown(tv, rule), last, "{rule} at {tv}");
        }
        // The day written as if it were on UTC, from its start or to its end.
        for rule in ["FREQ=DAILY;UNTIL=20261220T000000Z", "FREQ=DAILY;UNTIL=20261220T235959Z", "FREQ=DAILY;UNTIL=20261220T235900Z"] {
            assert_eq!(days_shown(tv, rule), last, "{rule} at {tv}");
        }
    }
}

#[test]
fn a_day_called_off_as_a_moment_on_utc_is_left_out_of_an_event_of_whole_days() {
    let midnight = |day: u32, offset: i32| {
        let utc = Wall::of(at(2026, 12, day, 0, 0).at_offset(offset), 0);
        let (year, month, day) = time::civil_from_days(utc.day);
        format!("{year}{month:02}{day:02}T{:02}{:02}00Z", utc.secs / 3600, utc.secs / 60 % 60)
    };
    // The 19th, written as its midnight where the calendar was made, in a line of its own or as a
    // meeting moved away from that day.
    for (tv, maker) in [(SUMMER, SUMMER), (60, 60), (0, 0), (-300, -300), (330, 330), (-300, SUMMER), (SUMMER, -300), (60, 540), (0, 120)] {
        assert_eq!(days_shown(tv, &format!("FREQ=DAILY;COUNT=4\nEXDATE:{}", midnight(19, maker))), ["18", "20", "21"], "made at {maker}, shown at {tv}");
    }
    for (tv, maker) in [(SUMMER, SUMMER), (60, 60), (-300, SUMMER), (SUMMER, -300)] {
        let series = event("UID:a\nSUMMARY:Away\nDTSTART;VALUE=DATE:20261218\nRRULE:FREQ=DAILY;COUNT=4");
        let moved = event(&format!("UID:a\nSUMMARY:Away\nRECURRENCE-ID:{}\nDTSTART;VALUE=DATE:20261223", midnight(19, maker)));
        assert_eq!(days_of(tv, &[series, moved]), ["18", "20", "21", "23"], "made at {maker}, shown at {tv}");
    }
    // A day added the same way falls on the day meant, and one the rule gives already is not added twice.
    for (tv, maker) in [(SUMMER, SUMMER), (60, 60), (-300, -300), (-300, SUMMER), (SUMMER, -300)] {
        assert_eq!(days_shown(tv, &format!("FREQ=DAILY;COUNT=2\nRDATE:{},{}", midnight(19, maker), midnight(22, maker))), ["18", "19", "22"], "made at {maker}, shown at {tv}");
    }
    // A day called off as a day still is.
    assert_eq!(days_shown(SUMMER, "FREQ=DAILY;COUNT=4\nEXDATE;VALUE=DATE:20261220"), ["18", "19", "21"]);
    // A day added as its midnight and called off or moved as a day does not show.
    for (tv, maker) in [(SUMMER, SUMMER), (60, 60), (-300, -300), (-300, SUMMER), (SUMMER, -300)] {
        assert_eq!(days_shown(tv, &format!("FREQ=DAILY;COUNT=2\nRDATE:{}\nEXDATE;VALUE=DATE:20261222", midnight(22, maker))), ["18", "19"], "made at {maker}, shown at {tv}");
        let series = event(&format!("UID:a\nSUMMARY:Away\nDTSTART;VALUE=DATE:20261218\nRRULE:FREQ=DAILY;COUNT=2\nRDATE:{}", midnight(22, maker)));
        let moved = event("UID:a\nSUMMARY:Away\nRECURRENCE-ID;VALUE=DATE:20261222\nDTSTART;VALUE=DATE:20261224");
        assert_eq!(days_of(tv, &[series, moved]), ["18", "19", "24"], "made at {maker}, shown at {tv}");
    }
}

#[test]
fn a_day_called_off_for_a_meeting_with_a_time_is_the_day_the_meeting_is_written_on() {
    // Seven in the evening on a TV an hour ahead of UTC, written on UTC and on a clock of its own.
    for start in ["DTSTART:20261218T180000Z", "DTSTART;TZID=Australia/Sydney:20261218T220000"] {
        let shown = |more: &str, also: &str| days_of(60, &[event(&format!("UID:a\nSUMMARY:Class\n{start}\nRRULE:FREQ=DAILY;COUNT=4{more}")), also.to_string()]);
        assert_eq!(shown("", ""), ["18", "19", "20", "21"], "{start}");
        assert_eq!(shown("\nEXDATE;VALUE=DATE:20261220", ""), ["18", "19", "21"], "{start}");
        // A meeting moved away from a day named as a day leaves that day, and shows where it went.
        let moved = event("UID:a\nSUMMARY:Class\nRECURRENCE-ID;VALUE=DATE:20261220\nDTSTART:20261223T180000Z");
        assert_eq!(shown("", &moved), ["18", "19", "21", "23"], "{start}");
    }
}

#[test]
fn an_event_of_whole_days_ends_on_the_day_its_maker_meant() {
    let written = |wall: Wall, offset: i32| {
        let utc = Wall::of(wall.at_offset(offset), 0);
        let (year, month, day) = time::civil_from_days(utc.day);
        format!("FREQ=DAILY;UNTIL={year}{month:02}{day:02}T{:02}{:02}{:02}Z", utc.secs / 3600, utc.secs / 60 % 60, utc.secs % 60)
    };
    let (starts, ends) = (at(2026, 12, 20, 0, 0), at(2026, 12, 20, 23, 59).plus(59));
    for tv in CLOCKS {
        // The last day's midnight or last second on the TV's own clock, or an hour from it where
        // daylight saving comes between.
        for wall in [starts, ends] {
            for maker in [tv, tv - 60, tv + 60] {
                assert_eq!(days_shown(tv, &written(wall, maker)), ["18", "19", "20"], "{} at {tv}", written(wall, maker));
            }
        }
    }
    // Made in New York, London, Berlin, Delhi, Tokyo or Sydney and shown somewhere else.
    for tv in [-480, -300, 0, 60, 330, 540, 600] {
        for maker in [-300, 0, 60, 330, 540, SUMMER] {
            for wall in [starts, ends] {
                assert_eq!(days_shown(tv, &written(wall, maker)), ["18", "19", "20"], "{} at {tv}", written(wall, maker));
            }
        }
    }
}

#[test]
fn what_an_older_plugin_worked_out_is_worked_out_again() {
    let tv = tv();
    let versioned = || sdk::HttpResponse { status: 200, body: home(), headers: [("etag".to_string(), "\"v1\"".to_string())].into(), ..Default::default() };
    tv.answer_with("GET", HOME, versioned()).answer_with("GET", HOME, versioned()).answer_with("GET", HOME, versioned()).fail("GET", HOME, "timed out");
    let first = refresh(&tv).unwrap();
    let key = format!("kept:{:016x}", hash(HOME));
    // What a plugin from before the count kept, and what the released one keeps.
    let kept_by = |reading: Option<u32>| {
        let mut kept: serde_json::Value = serde_json::from_slice(&tv.kept(&key).unwrap()).unwrap();
        let fields = kept.as_object_mut().unwrap();
        assert_eq!(fields.remove("reading"), Some(READING.into()));
        fields.extend(reading.map(|reading| ("reading".to_string(), reading.into())));
        tv.keep(&key, serde_json::to_vec(&kept).unwrap());
    };
    for (at, reading) in [None, Some(1)].into_iter().enumerate() {
        kept_by(reading);
        refresh(&tv).unwrap();
        assert!(tv.requests()[at + 1].headers.keys().all(|name| !name.eq_ignore_ascii_case("If-None-Match")), "{reading:?}");
    }
    // It still shows while the calendar's server cannot be reached.
    kept_by(Some(1));
    assert_eq!(refresh(&tv).unwrap(), first);
    assert!(tv.logs().iter().any(|line| line.contains("as it was read before")), "{:?}", tv.logs());
}

#[test]
fn a_long_calendar_shows_its_soonest_and_no_more() {
    let tv = tv();
    tv.answer(HOME, &calendar(&[event("UID:a\nSUMMARY:Morning\nDTSTART;TZID=Australia/Sydney:20200101T060000\nRRULE:FREQ=DAILY"), event("UID:b\nSUMMARY:Evening\nDTSTART;TZID=Australia/Sydney:20200101T200000\nRRULE:FREQ=DAILY")]));
    tv.set("ahead", "30");
    let items = refresh(&tv).unwrap();
    assert_eq!(items.len(), MOST_TILES);
    assert_eq!(lines(&items)[..3], [("Evening", "Today, 20:00"), ("Morning", "Tomorrow, 06:00"), ("Evening", "Tomorrow, 20:00")]);
}

#[test]
fn a_lounge_that_says_nothing_of_its_clock_gets_a_24_hour_one() {
    let tv = tv();
    tv.lounge(None).answer(HOME, &calendar(&[event("UID:a\nSUMMARY:Film\nDTSTART;TZID=Australia/Sydney:20261217T193000"), event("UID:b\nSUMMARY:After the change\nDTSTART:20270405T230000Z")]));
    assert_eq!((host::clock_24h(), host::next_utc_offset()), (None, None));
    assert_eq!(lines(&refresh(&tv).unwrap()), [("Film", "Today, 19:30")]);
}

#[test]
fn calendars_past_what_one_refresh_reads_are_said_to_be_left_out() {
    let tv = tv();
    let links: Vec<String> = (1..=3).map(|n| format!("https://big{n}.example.com/secret/basic.ics")).collect();
    tv.set("calendars", &links.join(" "));
    // A calendar is mostly lines the plugin passes over, which is what makes one large.
    let padded = |title: &str| format!("BEGIN:VCALENDAR\r\nX-PAD:{}\r\n{}END:VCALENDAR\r\n", "a".repeat(11 << 20), event(&format!("UID:{title}\nSUMMARY:{title}\nDTSTART:20261218T223000Z")));
    let versioned = |title: &str| sdk::HttpResponse { status: 200, body: padded(title), headers: [("etag".to_string(), "\"v1\"".to_string())].into(), ..Default::default() };
    let unchanged = || sdk::HttpResponse { status: 304, ..Default::default() };
    tv.answer_with("GET", &links[0], versioned("One")).answer_with("GET", &links[0], unchanged()).answer_with("GET", &links[0], versioned("One again"));
    tv.answer_with("GET", &links[1], versioned("Two")).answer_with("GET", &links[1], unchanged()).answer_with("GET", &links[1], versioned("Two again"));
    tv.answer(&links[2], &padded("Three"));
    let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
    assert_eq!(lines(&refresh(&tv).unwrap()), [("One", "Saturday, 09:30"), ("Two", "Saturday, 09:30")]);
    assert_eq!(tv.requests().len(), 2);
    assert_eq!(note().as_deref(), Some("The calendar at big3.example.com was left out this time, since the ones before it were as much as the TV reads at once. Put its link first to have it read before the others."));
    // With the first two unchanged there is room for the third, and the page says no more.
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    assert_eq!(note(), None);
    // Once read, it shows as it was when there is no room to read it again, whichever plugin read it.
    let key = format!("kept:{:016x}", hash(&links[2]));
    let mut kept: serde_json::Value = serde_json::from_slice(&tv.kept(&key).unwrap()).unwrap();
    kept["reading"] = 1.into();
    tv.keep(&key, serde_json::to_vec(&kept).unwrap());
    assert_eq!(refresh(&tv).unwrap().len(), 3);
    assert_eq!((tv.requests().len(), note()), (7, None));
    assert!(tv.logs().iter().all(|line| !line.contains("secret")), "{:?}", tv.logs());
}

#[test]
fn links_past_the_most_that_are_read_are_said_to_be_left_out() {
    let tv = tv();
    let links: Vec<String> = (1..=MOST_CALENDARS + 1).map(|n| format!("https://c{n}.example.com/secret/basic.ics")).collect();
    tv.set("calendars", &links.join(" "));
    for (n, link) in links.iter().enumerate() {
        tv.answer(link, &calendar(&[event(&format!("UID:{n}\nSUMMARY:Event {n}\nDTSTART:20261218T223000Z"))]));
    }
    assert_eq!(refresh(&tv).unwrap().len(), MOST_CALENDARS);
    assert_eq!(tv.kept(sdk::NOTE_KEY).as_deref(), Some(b"Only the first 8 calendar links are read. The rest are left out.".as_slice()));
    tv.set("calendars", &links[1..].join(" "));
    assert_eq!(refresh(&tv).unwrap().len(), MOST_CALENDARS);
    assert_eq!(tv.kept(sdk::NOTE_KEY), None);
}

#[test]
fn links_are_read_forgivingly() {
    assert_eq!(links("webcal://p01.example.com/published/2/abc").unwrap(), ["https://p01.example.com/published/2/abc"]);
    assert_eq!(links(" HTTPS://a.example/x.ics, http://nas.local/cal.ics;WEBCALS://b.example/y ").unwrap(), ["https://a.example/x.ics", "http://nas.local/cal.ics", "https://b.example/y"]);
    assert_eq!(links("https://a.example/x.ics，https://b.example/y").unwrap(), ["https://a.example/x.ics", "https://b.example/y"]);
    let many: Vec<String> = (0..12).map(|n| format!("https://c{n}.example/cal.ics")).collect();
    assert_eq!(links(&many.join(" ")).unwrap().len(), 12);
    assert!(links("ftp://a.example/x.ics").is_err() && links("basic.ics").is_err());
    let tv = Host::of::<Calendars>();
    assert_eq!(ahead(), 14);
    tv.set("ahead", " 30 ");
    assert_eq!(ahead(), 30);
}

#[test]
fn the_manifest_is_sound_and_every_day_has_its_leaf() {
    let manifest = Calendars::manifest();
    manifest.validate().unwrap();
    let setting = |key: &str| (key == "calendars").then(|| format!("{HOME} webcal://p01.example.com/published/2/abc"));
    for host in ["calendar.example.com", "p01.example.com"] {
        assert!(manifest.allows_host_with(host, &setting), "{host}");
    }
    assert!(!manifest.allows_host_with("elsewhere.example.com", &setting));
    let ahead = manifest.settings.iter().find(|s| s.key == "ahead").unwrap();
    assert_eq!(ahead.options.iter().map(|o| o.value.parse::<i64>().unwrap()).collect::<Vec<_>>(), AHEAD);
    let carried = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    for day in 1..=31 {
        assert!(carried.join(format!("day-{day:02}.png")).is_file(), "day {day}");
    }
    assert_eq!(leaf(days_from_civil(2026, 12, 5)), "asset:day-05.png");
}

#[test]
fn each_language_names_the_days_and_fits_the_tile() {
    for (tag, _) in Calendars::locales() {
        let shipped = [Calendars::locales()];
        let tv = TvClock { offset: SUMMER, next: None };
        let today = days_from_civil(2026, 12, 17);
        let now = that_afternoon();
        let said_for = |span: Span, clock_24h: bool| sdk::words::in_language(tag, &shipped, || said(&Happening { span, ..Default::default() }, &tv, today, now, clock_24h));
        let fits = |line: String| assert!(line.chars().count() <= 22, "{tag}: {line}");
        for ahead in 0..7 {
            let start_ms = at(2026, 12, 17, 22, 30).at_offset(SUMMER) + ahead * DAY_MS;
            // A compact tile's second line fits about this much.
            fits(said_for(Span::Times { start_ms, end_ms: start_ms }, false));
            fits(said_for(Span::Days { first: today + ahead, last: today + ahead }, true));
        }
        // Something under way, ending at half past ten at night on a 12-hour clock.
        fits(said_for(Span::Times { start_ms: now - 1, end_ms: at(2026, 12, 17, 22, 30).at_offset(SUMMER) }, false));
        for ahead in AHEAD {
            let nothing = sdk::words::in_language(tag, &shipped, || tiles(&Shown { tv, clock_24h: true, coming: Vec::new() }, now, ahead)).remove(0);
            fits(nothing.subtitle.unwrap());
            fits(nothing.title);
        }
    }
}

#[test]
fn a_file_that_says_what_the_last_one_did_is_not_worked_out_again() {
    let tv = tv();
    // As Google sends it: no version named, and every event stamped with the time of the fetch.
    let file = |stamp: &str, extra: &str| calendar(&[event(&format!("UID:pills@x\nDTSTAMP:{stamp}\nSUMMARY:Tablets\nDTSTART;TZID=Australia/Sydney:20261218T080000\nRRULE:FREQ=HOURLY;INTERVAL=8")), extra.to_string()]);
    tv.answer(HOME, &file("20261217T030000Z", "")).answer(HOME, &file("20261217T031500Z", "")).answer(HOME, &file("20261217T033000Z", &event("UID:new@x\nDTSTAMP:20261217T033000Z\nSUMMARY:New\nDTSTART:20261218T223000Z")));
    // The log has a line for each time the file's repeat rules were worked out.
    let worked_out = || tv.logs().iter().filter(|line| line.contains("does not work out")).count();
    let first = refresh(&tv).unwrap();
    tv.at(that_afternoon() + 15 * 60_000);
    assert_eq!((refresh(&tv).unwrap(), worked_out(), tv.requests().len()), (first, 1, 2));
    // A file that says something new is.
    tv.at(that_afternoon() + 30 * 60_000);
    assert_eq!((lines(&refresh(&tv).unwrap()), worked_out()), (vec![("Tablets", "Tomorrow, 08:00"), ("New", "Saturday, 09:30")], 2));
    // A server that gives the same words a new name is asked by that name from then on.
    let named = |etag: &str| sdk::HttpResponse { status: 200, body: file("20261217T040000Z", ""), headers: [("etag".to_string(), etag.to_string())].into(), ..Default::default() };
    tv.set("calendars", WORK).answer_with("GET", WORK, named("\"v1\"")).answer_with("GET", WORK, named("\"v2\"")).answer_with("GET", WORK, sdk::HttpResponse { status: 304, ..Default::default() });
    (0..3).for_each(|_| drop(refresh(&tv).unwrap()));
    assert_eq!((tv.requests().last().unwrap().headers["If-None-Match"].as_str(), worked_out()), ("\"v2\"", 3));
    assert_ne!(sum_of(b"SUMMARY:One\r\nDTSTAMP:1\r\n"), sum_of(b"SUMMARY:Two\r\nDTSTAMP:1\r\n"));
    assert_eq!(sum_of(b"SUMMARY:One\r\nDTSTAMP:1\r\nEND:VEVENT"), sum_of(b"SUMMARY:One\r\nDTSTAMP:20261217T033000Z\r\nEND:VEVENT"));
    assert_ne!(sum_of(b"A:1\nB:2\n"), sum_of(b"A:1\nB:\n2"));
}
