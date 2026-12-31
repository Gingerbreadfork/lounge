//! Reads an iCalendar file: its events as they are written, and the time zones it describes.
use crate::time::{civil_from_days, days_from_civil, days_in_month, weekday, Wall};
use std::collections::HashMap;

/// A time as an event gives it.
#[derive(Clone, Debug, PartialEq)]
pub enum When {
    /// A whole day, for an event that lasts all day.
    Date(i64),
    /// A time on no clock in particular, which is read on the TV's.
    Floating(Wall),
    Utc(Wall),
    /// A time on the clock of the zone named.
    Zoned(Wall, String),
}

impl When {
    /// The day and time as written, whatever clock they are on.
    pub fn wall(&self) -> Wall {
        match self {
            When::Date(day) => Wall { day: *day, secs: 0 },
            When::Floating(wall) | When::Utc(wall) | When::Zoned(wall, _) => *wall,
        }
    }

    /// The same clock reading another day.
    pub fn on(&self, day: i64) -> When {
        match self {
            When::Date(_) => When::Date(day),
            When::Floating(wall) => When::Floating(Wall { day, ..*wall }),
            When::Utc(wall) => When::Utc(Wall { day, ..*wall }),
            When::Zoned(wall, zone) => When::Zoned(Wall { day, ..*wall }, zone.clone()),
        }
    }
}

/// One event as the file has it. A repeating event is one of these with a rule.
#[derive(Clone, Debug, Default)]
pub struct Event {
    pub uid: String,
    pub summary: String,
    /// Where it is held, and what is noted about it, each as one line.
    pub place: String,
    pub notes: String,
    pub start: Option<When>,
    pub end: Option<When>,
    pub duration_secs: Option<i64>,
    /// The rule it repeats by, as written.
    pub rule: Option<String>,
    /// Times the rule would give that are left out.
    pub exdates: Vec<When>,
    /// Times it happens beside those the rule gives.
    pub rdates: Vec<When>,
    /// For one meeting of a repeating event that was moved or changed: when it would have been.
    pub recurrence_id: Option<When>,
    pub cancelled: bool,
    /// Whether the file says it lasts all day while giving its days as midnights, as Outlook does.
    all_day: bool,
}

#[derive(Debug, Default)]
pub struct Calendar {
    /// What the calendar is called, where the file says.
    pub name: String,
    pub events: Vec<Event>,
    pub zones: HashMap<String, Zone>,
}

/// A time zone as the file describes it: each of its clocks, standard and daylight.
#[derive(Clone, Debug, Default)]
pub struct Zone {
    observances: Vec<Observance>,
}

/// One clock of a zone: when it first came in, how far it is from UTC, and the day of the year
/// it comes in again.
#[derive(Clone, Debug)]
struct Observance {
    start: Wall,
    from: i32,
    to: i32,
    yearly: Option<Yearly>,
    until_day: Option<i64>,
    also: Vec<Wall>,
}

#[derive(Clone, Debug)]
struct Yearly {
    month: u32,
    day: DayOfMonth,
}

#[derive(Clone, Debug)]
enum DayOfMonth {
    /// The first, second or last of a weekday, counted from the end when negative.
    Nth(i32, u32),
    Fixed(u32),
    /// The weekday that falls among these days of the month, counted from its end when negative.
    Among(Vec<i32>, u32),
}

impl Zone {
    /// How far the zone's clock is from UTC when it reads `wall`, in minutes. A time the clock
    /// skips as it goes forward is read on the clock from before the change.
    pub fn offset_at(&self, wall: Wall) -> Option<i32> {
        let latest = self.observances.iter().filter_map(|o| o.onset_before(wall).map(|onset| (onset, o))).max_by_key(|(onset, _)| *onset);
        match latest {
            Some((onset, clock)) if wall < onset.plus(i64::from(clock.to - clock.from) * 60) => Some(clock.from),
            Some((_, clock)) => Some(clock.to),
            // Before every clock the file describes, the one the earliest of them replaced was in.
            None => self.observances.iter().min_by_key(|o| o.start).map(|o| o.from),
        }
    }

    /// The moment the zone's clock reads `wall`, in epoch milliseconds.
    pub fn moment(&self, wall: Wall) -> Option<i64> {
        Some(wall.at_offset(self.offset_at(wall)?))
    }
}

impl Observance {
    /// The last time this clock came in at or before `wall`.
    fn onset_before(&self, wall: Wall) -> Option<Wall> {
        let fits = |onset: &Wall| *onset >= self.start && *onset <= wall && self.until_day.is_none_or(|until| onset.day <= until);
        let mut onsets: Vec<Wall> = self.also.iter().copied().chain([self.start]).filter(|onset| *onset <= wall).collect();
        if let Some(yearly) = &self.yearly {
            let year = civil_from_days(wall.day).0;
            let last = self.until_day.map(|until| civil_from_days(until).0);
            for year in [Some(year), Some(year - 1), last, last.map(|y| y - 1)].into_iter().flatten() {
                onsets.extend(yearly.day_in(year).map(|day| Wall { day, secs: self.start.secs }).filter(fits));
            }
        }
        onsets.into_iter().max()
    }
}

impl Yearly {
    fn day_in(&self, year: i64) -> Option<i64> {
        match self.day {
            DayOfMonth::Fixed(day) => (day <= days_in_month(year, self.month)).then(|| days_from_civil(year, self.month, day)),
            DayOfMonth::Nth(nth, wanted) => nth_weekday(year, self.month, nth, wanted),
            DayOfMonth::Among(ref days, wanted) => {
                let (first, length) = (days_from_civil(year, self.month, 1), days_in_month(year, self.month) as i32);
                let among = days.iter().map(|n| if *n > 0 { *n } else { length + 1 + n }).filter(|n| (1..=length).contains(n)).map(|n| first + i64::from(n) - 1);
                among.filter(|day| weekday(*day) == wanted).min()
            }
        }
    }
}

/// The `nth` of a weekday in a month, counted from the month's end when `nth` is negative.
pub fn nth_weekday(year: i64, month: u32, nth: i32, wanted: u32) -> Option<i64> {
    let first = days_from_civil(year, month, 1);
    let days = i64::from(days_in_month(year, month));
    let day = if nth > 0 {
        first + i64::from((wanted + 7 - weekday(first)) % 7) + 7 * i64::from(nth - 1)
    } else if nth < 0 {
        let last = first + days - 1;
        last - i64::from((weekday(last) + 7 - wanted) % 7) - 7 * i64::from(-nth - 1)
    } else {
        return None;
    };
    (first..first + days).contains(&day).then_some(day)
}

/// A weekday as a rule writes it, "MO" to "SU", from 0 for Monday.
pub fn weekday_named(two: &str) -> Option<u32> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|name| name.eq_ignore_ascii_case(two)).map(|at| at as u32)
}

/// "1SU", "-1FR" or "MO": which of a weekday, or zero for every one, and the weekday.
pub fn numbered_weekday(text: &str) -> Option<(i32, u32)> {
    let text = text.trim();
    let split = text.len().checked_sub(2)?;
    if !text.is_char_boundary(split) {
        return None;
    }
    let (number, name) = text.split_at(split);
    let nth = if number.is_empty() { 0 } else { number.parse().ok()? };
    Some((nth, weekday_named(name)?))
}

/// One line of the file: its name, what is said about its value, and the value.
struct Line<'a> {
    name: String,
    params: Vec<(String, String)>,
    value: &'a str,
}

impl Line<'_> {
    fn param(&self, key: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Splits a line at the first colon outside quotes, and what comes before it at its semicolons.
fn line(text: &str) -> Option<Line<'_>> {
    let mut quoted = false;
    let mut colon = None;
    let mut breaks = Vec::new();
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                colon = Some(at);
                break;
            }
            ';' if !quoted => breaks.push(at),
            _ => {}
        }
    }
    let colon = colon?;
    let mut parts = Vec::new();
    let mut from = 0;
    for at in breaks.into_iter().chain([colon]) {
        parts.push(&text[from..at]);
        from = at + 1;
    }
    let name = parts.first()?.trim().to_ascii_uppercase();
    let params = parts[1..].iter().filter_map(|part| part.split_once('=')).map(|(key, value)| (key.trim().to_ascii_uppercase(), value.trim().trim_matches('"').to_string())).collect();
    Some(Line { name, params, value: &text[colon + 1..] })
}

/// The names of the lines that are read. A calendar is mostly lines of other names, such as an
/// event's guests and its reminders, and those are passed over whole.
const READ: [&str; 19] = [
    "BEGIN",
    "END",
    "UID",
    "SUMMARY",
    "LOCATION",
    NOTES,
    "DTSTART",
    "DTEND",
    "DURATION",
    "RRULE",
    "EXDATE",
    "RDATE",
    "RECURRENCE-ID",
    "STATUS",
    "TZID",
    "TZOFFSETFROM",
    "TZOFFSETTO",
    "X-MICROSOFT-CDO-ALLDAYEVENT",
    "X-WR-CALNAME",
];
const NOTES: &str = "DESCRIPTION";
/// As much of an event's notes as is read. They can run to pages, and a sheet shows a few lines.
const NOTES_BYTES: usize = 1_200;

/// Calls `each` with every line that is read. A line folded over several is put back together
/// before it is taken as text, since a fold may fall inside one character.
fn lines(file: &[u8], mut each: impl FnMut(&str)) {
    let mut raw = file.split(|byte| *byte == b'\n').map(|line| line.strip_suffix(b"\r").unwrap_or(line)).peekable();
    while let Some(first) = raw.next() {
        let name = &first[..first.iter().position(|byte| matches!(byte, b';' | b':')).unwrap_or(first.len())];
        let read = READ.iter().any(|wanted| wanted.as_bytes().eq_ignore_ascii_case(name.trim_ascii()));
        let most = if name.trim_ascii().eq_ignore_ascii_case(NOTES.as_bytes()) { NOTES_BYTES } else { usize::MAX };
        let mut whole: Option<Vec<u8>> = None;
        while let Some(more) = raw.peek().and_then(|next| next.strip_prefix(b" ").or_else(|| next.strip_prefix(b"\t"))) {
            if read && whole.as_ref().map_or(first.len(), Vec::len) < most {
                whole.get_or_insert_with(|| first.to_vec()).extend_from_slice(more);
            }
            raw.next();
        }
        if read {
            each(&String::from_utf8_lossy(whole.as_deref().unwrap_or(first)));
        }
    }
}

/// "20261217", "20261217T093000" or "20261217T093000Z" on the clock the line names.
fn when(line: &Line, value: &str) -> Option<When> {
    let value = value.trim();
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if value.len() < 8 || !value.is_char_boundary(8) || !digits(&value[..8]) {
        return None;
    }
    let (year, month, day) = (value[..4].parse::<i64>().ok()?, value[4..6].parse::<u32>().ok()?, value[6..8].parse::<u32>().ok()?);
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let Some(time) = value[8..].strip_prefix(['T', 't']) else { return value[8..].is_empty().then_some(When::Date(days)) };
    let (time, utc) = match time.strip_suffix(['Z', 'z']) {
        Some(time) => (time, true),
        None => (time, false),
    };
    if time.len() != 6 || !digits(time) {
        return None;
    }
    let (hour, minute, second) = (time[..2].parse::<i64>().ok()?, time[2..4].parse::<i64>().ok()?, time[4..6].parse::<i64>().ok()?);
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let wall = Wall { day: days, secs: hour * 3600 + minute * 60 + second.min(59) };
    Some(match line.param("TZID") {
        _ if utc => When::Utc(wall),
        Some(zone) if ["UTC", "ETC/UTC", "GMT", "ETC/GMT", "Z", "TZONE://MICROSOFT/UTC"].contains(&zone.to_ascii_uppercase().as_str()) => When::Utc(wall),
        Some(zone) => When::Zoned(wall, zone.to_string()),
        None => When::Floating(wall),
    })
}

/// Several times on one line, with commas between them. A span of time among them is passed over.
fn whens(line: &Line) -> Vec<When> {
    line.value.split(',').filter(|part| !part.contains('/')).filter_map(|part| when(line, part)).collect()
}

/// A length of time such as "PT1H30M", "P1D" or "P2W", in seconds.
fn duration(value: &str) -> Option<i64> {
    let value = value.trim();
    let (sign, rest) = match value.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, value.strip_prefix('+').unwrap_or(value)),
    };
    let rest = rest.strip_prefix(['P', 'p'])?;
    let (mut total, mut number) = (0i64, String::new());
    for c in rest.chars() {
        match c.to_ascii_uppercase() {
            'T' => {}
            c if c.is_ascii_digit() => number.push(c),
            unit => {
                let count: i64 = number.parse().ok()?;
                number.clear();
                total += count
                    * match unit {
                        'W' => 7 * 86_400,
                        'D' => 86_400,
                        'H' => 3_600,
                        'M' => 60,
                        'S' => 1,
                        _ => return None,
                    };
            }
        }
    }
    number.is_empty().then_some(sign * total)
}

/// The most of an event's notes that is kept, in characters.
const NOTES_CHARS: usize = 180;

/// Notes as a few plain lines: the escapes and any markup taken out, what a meeting service
/// adds below a line of its own left off, and the rest cut near a word's end. `cut_short` says
/// the file held more than was read.
fn notes(value: &str, cut_short: bool) -> String {
    let plain = text(value);
    let mut out = String::with_capacity(plain.len());
    let mut rest = plain.as_str();
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // A tag opens with a letter, a slash or an exclamation mark; any other is a plain sign.
        let tag = after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!').then(|| after.find('>')).flatten();
        match tag {
            Some(end) => {
                let name: String = after[..end].trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect();
                // A tag that ends a line or a block stands for a space, and one inside a word for nothing.
                if ["br", "p", "div", "li", "tr", "td", "ul", "ol", "h1", "h2", "h3", "h4"].contains(&name.to_ascii_lowercase().as_str()) {
                    out.push(' ');
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    for (written, meant) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&amp;", "&")] {
        out = out.replace(written, meant);
    }
    // Meeting services put their joining details under a line of their own.
    let ends = ["-::~", "________", "~~~~~~~~"].iter().filter_map(|line| out.find(line)).min();
    let whole = ends.is_none();
    let out = out[..ends.unwrap_or(out.len())].split_whitespace().collect::<Vec<_>>().join(" ");
    if out.chars().count() <= NOTES_CHARS {
        return if cut_short && whole && !out.is_empty() { format!("{out}…") } else { out };
    }
    let cut: String = out.chars().take(NOTES_CHARS).collect();
    // The cut falls back to a space only when one is near, since some writing has none.
    let kept = match lounge_plugin_sdk::words::last_word_end(&cut) {
        Some(space) if cut[space..].chars().count() <= 24 => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}…", lounge_plugin_sdk::words::trim_cut(kept, &[',', ';', ':', '.']))
}

/// A title as it is meant: the escapes taken out, and a line break made a space.
fn text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            },
            ('\r' | '\n' | '\t', _) => out.push(' '),
            (c, _) => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "+1100", "-0330" or "+103000" in minutes.
fn offset(value: &str) -> Option<i32> {
    let value = value.trim();
    let (sign, digits) = match value.split_at_checked(1)? {
        ("+", digits) => (1, digits),
        ("-", digits) => (-1, digits),
        _ => return None,
    };
    if digits.len() < 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes) = (digits[..2].parse::<i32>().ok()?, digits[2..4].parse::<i32>().ok()?);
    Some(sign * (hours * 60 + minutes))
}

/// The day of the year a zone's clock comes in, from a rule such as
/// "FREQ=YEARLY;BYMONTH=10;BYDAY=1SU", and the last day the rule holds for.
fn yearly(rule: &str) -> (Option<Yearly>, Option<i64>) {
    let part = |key: &str| rule.split(';').filter_map(|p| p.split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case(key)).map(|(_, v)| v.trim());
    let until = part("UNTIL").and_then(|until| when(&Line { name: String::new(), params: Vec::new(), value: "" }, until)).map(|until| until.wall().day);
    let Some(month) = part("BYMONTH").and_then(|m| m.parse::<u32>().ok()).filter(|m| (1..=12).contains(m)) else { return (None, until) };
    let month_days: Vec<i32> = part("BYMONTHDAY").map(|days| days.split(',').filter_map(|d| d.trim().parse().ok()).filter(|d| *d != 0 && (-31..=31).contains(d)).collect()).unwrap_or_default();
    let day = match (part("BYDAY").and_then(numbered_weekday), month_days.as_slice()) {
        (Some((nth, wanted)), _) if nth != 0 => DayOfMonth::Nth(nth, wanted),
        // The second Sunday written as the Sunday among the 8th to the 14th.
        (Some((_, wanted)), [_, ..]) => DayOfMonth::Among(month_days, wanted),
        (None, [day]) if *day > 0 => DayOfMonth::Fixed(*day as u32),
        _ => return (None, until),
    };
    (Some(Yearly { month, day }), until)
}

/// Reads a file. None when it is not a calendar at all.
pub fn parse(file: &[u8]) -> Option<Calendar> {
    let file = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file).trim_ascii_start();
    let opening = file.split(|byte| *byte == b'\n').next()?;
    if !opening.trim_ascii().eq_ignore_ascii_case(b"BEGIN:VCALENDAR") {
        return None;
    }
    let mut calendar = Calendar::default();
    let mut inside: Vec<String> = Vec::new();
    let mut event = Event::default();
    let (mut zone_name, mut zone, mut clock) = (String::new(), Zone::default(), None::<Observance>);
    lines(file, |raw| {
        let Some(line) = line(raw) else { return };
        let value = line.value.trim();
        match (line.name.as_str(), inside.last().map(String::as_str)) {
            ("BEGIN", _) => {
                let what = value.to_ascii_uppercase();
                match what.as_str() {
                    "VEVENT" => event = Event::default(),
                    "VTIMEZONE" => (zone_name, zone) = (String::new(), Zone::default()),
                    "STANDARD" | "DAYLIGHT" => clock = Some(Observance { start: Wall { day: 0, secs: 0 }, from: 0, to: 0, yearly: None, until_day: None, also: Vec::new() }),
                    _ => {}
                }
                inside.push(what);
            }
            ("END", Some(open)) => {
                // An end that matches nothing open is passed over.
                if !open.eq_ignore_ascii_case(value) {
                    return;
                }
                match open {
                    "VEVENT" if event.start.is_some() => {
                        let mut event = std::mem::take(&mut event);
                        // Midnight to midnight with the all-day mark is an event of whole days.
                        if event.all_day && event.start.as_ref().is_some_and(|start| start.wall().secs == 0) {
                            event.start = event.start.map(|start| When::Date(start.wall().day));
                            event.end = event.end.map(|end| When::Date(end.wall().day));
                        }
                        calendar.events.push(event);
                    }
                    // A zone described with no clock in it is not described.
                    "VTIMEZONE" if !zone_name.is_empty() && !zone.observances.is_empty() => {
                        calendar.zones.insert(std::mem::take(&mut zone_name), std::mem::take(&mut zone));
                    }
                    "STANDARD" | "DAYLIGHT" => zone.observances.extend(clock.take()),
                    _ => {}
                }
                inside.pop();
            }
            ("UID", Some("VEVENT")) => event.uid = value.to_string(),
            ("SUMMARY", Some("VEVENT")) => event.summary = text(line.value),
            ("LOCATION", Some("VEVENT")) => event.place = text(line.value),
            ("DESCRIPTION", Some("VEVENT")) => event.notes = notes(line.value, raw.len() >= NOTES_BYTES),
            ("X-WR-CALNAME", Some("VCALENDAR")) => calendar.name = text(line.value),
            ("DTSTART", Some("VEVENT")) => event.start = when(&line, value),
            ("DTEND", Some("VEVENT")) => event.end = when(&line, value),
            ("DURATION", Some("VEVENT")) => event.duration_secs = duration(value),
            ("RRULE", Some("VEVENT")) => event.rule = Some(value.to_string()),
            ("EXDATE", Some("VEVENT")) => event.exdates.extend(whens(&line)),
            ("RDATE", Some("VEVENT")) => event.rdates.extend(whens(&line)),
            ("RECURRENCE-ID", Some("VEVENT")) => event.recurrence_id = when(&line, value),
            ("STATUS", Some("VEVENT")) => event.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            ("X-MICROSOFT-CDO-ALLDAYEVENT", Some("VEVENT")) => event.all_day = value.eq_ignore_ascii_case("TRUE"),
            ("TZID", Some("VTIMEZONE")) => zone_name = value.to_string(),
            (name, Some("STANDARD" | "DAYLIGHT")) => {
                let Some(clock) = clock.as_mut() else { return };
                match name {
                    "DTSTART" => clock.start = when(&line, value).map_or(clock.start, |start| start.wall()),
                    "TZOFFSETFROM" => clock.from = offset(value).unwrap_or(clock.from),
                    "TZOFFSETTO" => clock.to = offset(value).unwrap_or(clock.to),
                    "RRULE" => (clock.yearly, clock.until_day) = yearly(value),
                    "RDATE" => clock.also.extend(whens(&line).iter().map(When::wall)),
                    _ => {}
                }
            }
            _ => {}
        }
    });
    Some(calendar)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i64, month: u32, day: u32, hour: i64, minute: i64) -> Wall {
        Wall { day: days_from_civil(year, month, day), secs: hour * 3600 + minute * 60 }
    }

    const SYDNEY: &str = "BEGIN:VTIMEZONE\r\nTZID:Australia/Sydney\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:+1100\r\nTZOFFSETTO:+1000\r\nTZNAME:AEST\r\nDTSTART:19700405T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nTZOFFSETFROM:+1000\r\nTZOFFSETTO:+1100\r\nTZNAME:AEDT\r\nDTSTART:19701004T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=1SU\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

    #[test]
    fn a_file_gives_its_events_as_written() {
        let file = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Home\r\n{SYDNEY}BEGIN:VEVENT\r\nUID:a@x\r\nSUMMARY:Dentist\\, then lunch\\nwith  Sam and a very long title that is folded over\r\n  two lines\r\nDTSTART;TZID=Australia/Sydney:20261218T093000\r\nDTEND;TZID=Australia/Sydney:20261218T103000\r\nLOCATION:12 High St\\, Leichhardt\r\nDESCRIPTION:<p>Bring the <b>forms</b> &amp; the old X-rays.</p>\\nCall 555 0100\r\n  to change.\r\nBEGIN:VALARM\r\nTRIGGER:-PT15M\r\nDESCRIPTION:Reminder\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b@x\r\nSUMMARY:Bin day\r\nDTSTART;VALUE=DATE:20261217\r\nRRULE:FREQ=WEEKLY;BYDAY=TH\r\nEXDATE;VALUE=DATE:20261224,20261231\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c@x\r\nDTSTART:20261219T010000Z\r\nDURATION:PT1H30M\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:no-start\r\nSUMMARY:Lost\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let calendar = parse(file.as_bytes()).unwrap();
        assert_eq!(calendar.events.len(), 3);
        let dentist = &calendar.events[0];
        assert_eq!(dentist.summary, "Dentist, then lunch with Sam and a very long title that is folded over two lines");
        assert_eq!((calendar.name.as_str(), dentist.place.as_str(), dentist.notes.as_str()), ("Home", "12 High St, Leichhardt", "Bring the forms & the old X-rays. Call 555 0100 to change."));
        assert_eq!(dentist.start, Some(When::Zoned(at(2026, 12, 18, 9, 30), "Australia/Sydney".into())));
        assert_eq!(dentist.end.as_ref().map(When::wall), Some(at(2026, 12, 18, 10, 30)));
        let bins = &calendar.events[1];
        assert_eq!((bins.start.clone(), bins.rule.as_deref()), (Some(When::Date(days_from_civil(2026, 12, 17))), Some("FREQ=WEEKLY;BYDAY=TH")));
        assert_eq!(bins.exdates, [When::Date(days_from_civil(2026, 12, 24)), When::Date(days_from_civil(2026, 12, 31))]);
        let cancelled = &calendar.events[2];
        assert_eq!((cancelled.start.clone(), cancelled.duration_secs, cancelled.cancelled), (Some(When::Utc(at(2026, 12, 19, 1, 0))), Some(5_400), true));
        assert!(calendar.zones.contains_key("Australia/Sydney"));
    }

    #[test]
    fn what_is_not_a_calendar_is_told_apart() {
        assert!(parse(b"<!DOCTYPE html><html>Sign in</html>").is_none());
        assert!(parse(b"").is_none());
        assert!(parse("\u{feff}\r\nBEGIN:VCALENDAR\nEND:VCALENDAR\n".as_bytes()).is_some_and(|c| c.events.is_empty()));
    }

    #[test]
    fn a_zone_s_clock_follows_its_daylight_saving() {
        let calendar = parse(format!("BEGIN:VCALENDAR\r\n{SYDNEY}END:VCALENDAR\r\n").as_bytes()).unwrap();
        let sydney = &calendar.zones["Australia/Sydney"];
        // Summer in December, winter in June, and the change on the first Sundays of April and October.
        assert_eq!(sydney.offset_at(at(2026, 12, 18, 9, 30)), Some(660));
        assert_eq!(sydney.offset_at(at(2026, 6, 18, 9, 30)), Some(600));
        assert_eq!((sydney.offset_at(at(2027, 4, 4, 2, 59)), sydney.offset_at(at(2027, 4, 4, 3, 0))), (Some(660), Some(600)));
        assert_eq!((sydney.offset_at(at(2026, 10, 4, 1, 59)), sydney.offset_at(at(2026, 10, 4, 3, 0))), (Some(600), Some(660)));
        assert_eq!(sydney.moment(at(2026, 12, 18, 9, 30)), Some(at(2026, 12, 17, 22, 30).at_offset(0)));
        // Before the first clock the file describes, the one it replaced was in.
        assert_eq!(sydney.offset_at(at(1969, 1, 1, 0, 0)), Some(660));
        // Half past two on the night the clock goes forward is skipped, and read on the old clock.
        assert_eq!(sydney.moment(at(2026, 10, 4, 2, 30)), Some(at(2026, 10, 4, 2, 30).at_offset(600)));
        // Half past two on the night it goes back comes twice, and the first is meant.
        assert_eq!(sydney.moment(at(2027, 4, 4, 2, 30)), Some(at(2027, 4, 4, 2, 30).at_offset(660)));
    }

    #[test]
    fn a_fold_inside_a_character_and_other_ways_of_writing_are_read() {
        // The fold falls between the two bytes of the e with an accent.
        let split = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Caf\xc3\r\n \xa9 with Zo\xc3\xab\r\nDTSTART:20261218T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        assert_eq!(parse(split).unwrap().events[0].summary, "Caf\u{e9} with Zo\u{eb}");
        // Outlook once wrote an event of whole days as midnight to midnight with a mark beside it.
        let marked = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART;TZID=Nowhere:20261218T000000\nDTEND;TZID=Nowhere:20261220T000000\nX-MICROSOFT-CDO-ALLDAYEVENT:TRUE\nEND:VEVENT\nEND:VCALENDAR\n";
        let event = &parse(marked.as_bytes()).unwrap().events[0];
        assert_eq!((event.start.clone(), event.end.clone()), (Some(When::Date(days_from_civil(2026, 12, 18))), Some(When::Date(days_from_civil(2026, 12, 20)))));
        // A zone whose change is written as the Sunday among the 8th to the 14th of March.
        let listed = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Eastern\nBEGIN:DAYLIGHT\nDTSTART:20070311T020000\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nRRULE:FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=8,9,10,11,12,13,14;BYDAY=SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nDTSTART:20071104T020000\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nRRULE:FREQ=YEARLY;BYMONTH=11;BYMONTHDAY=1,2,3,4,5,6,7;BYDAY=SU\nEND:STANDARD\nEND:VTIMEZONE\nEND:VCALENDAR\n";
        let eastern = &parse(listed.as_bytes()).unwrap().zones["Eastern"];
        assert_eq!((eastern.offset_at(at(2027, 3, 14, 1, 59)), eastern.offset_at(at(2027, 3, 14, 3, 0)), eastern.offset_at(at(2027, 11, 7, 2, 0))), (Some(-300), Some(-240), Some(-300)));
    }

    #[test]
    fn a_zone_with_one_clock_or_a_rule_that_ended_is_read_too() {
        let fixed = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:India Standard Time\nBEGIN:STANDARD\nDTSTART:16010101T000000\nTZOFFSETFROM:+0530\nTZOFFSETTO:+0530\nEND:STANDARD\nEND:VTIMEZONE\nEND:VCALENDAR\n";
        assert_eq!(parse(fixed.as_bytes()).unwrap().zones["India Standard Time"].offset_at(at(2026, 12, 18, 9, 0)), Some(330));
        // A zone that stopped changing its clock in 2014 stays on the last one.
        let ended = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Europe/Moscow\nBEGIN:DAYLIGHT\nDTSTART:19930328T020000\nTZOFFSETFROM:+0300\nTZOFFSETTO:+0400\nRRULE:FREQ=YEARLY;UNTIL=20100328T000000Z;BYMONTH=3;BYDAY=-1SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nDTSTART:19931031T030000\nTZOFFSETFROM:+0400\nTZOFFSETTO:+0300\nRRULE:FREQ=YEARLY;UNTIL=20101031T000000Z;BYMONTH=10;BYDAY=-1SU\nEND:STANDARD\nBEGIN:STANDARD\nDTSTART:20141026T020000\nTZOFFSETFROM:+0400\nTZOFFSETTO:+0300\nEND:STANDARD\nEND:VTIMEZONE\nEND:VCALENDAR\n";
        let moscow = &parse(ended.as_bytes()).unwrap().zones["Europe/Moscow"];
        assert_eq!((moscow.offset_at(at(2005, 7, 1, 12, 0)), moscow.offset_at(at(2005, 12, 1, 12, 0)), moscow.offset_at(at(2026, 7, 1, 12, 0))), (Some(240), Some(180), Some(180)));
    }

    #[test]
    fn small_parts_are_read_as_written() {
        assert_eq!((nth_weekday(2026, 10, 1, 6), nth_weekday(2026, 10, -1, 6), nth_weekday(2026, 2, 5, 0)), (Some(days_from_civil(2026, 10, 4)), Some(days_from_civil(2026, 10, 25)), None));
        assert_eq!((numbered_weekday("1SU"), numbered_weekday("-1FR"), numbered_weekday("mo"), numbered_weekday("XX"), numbered_weekday("S")), (Some((1, 6)), Some((-1, 4)), Some((0, 0)), None, None));
        assert_eq!((duration("PT1H30M"), duration("P1D"), duration("P2W"), duration("-PT15M"), duration("P1DT12H"), duration("1H")), (Some(5_400), Some(86_400), Some(1_209_600), Some(-900), Some(129_600), None));
        assert_eq!((offset("+1100"), offset("-0330"), offset("+103000"), offset("1100")), (Some(660), Some(-210), Some(630), None));
        // Long notes are cut at a word's end, and only their start is read from the file.
        let long = notes(&"A meeting about many things, with words. ".repeat(40), false);
        assert!(long.chars().count() <= 181 && long.ends_with('…') && !long.contains(".…"), "{long}");
        let pages = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART:20261218T090000Z\nDESCRIPTION:Start{}\nEND:VEVENT\nEND:VCALENDAR\n", "\n more words here".repeat(5_000));
        assert!(parse(pages.as_bytes()).unwrap().events[0].notes.starts_with("Startmore words"));
        // Markup goes and plain signs stay, with a space only where a line or a block ended.
        assert_eq!(notes("<p>Bring the <b>forms</b>.</p><br>Call <a href=\"tel:5550100\">555 0100</a>", false), "Bring the forms. Call 555 0100");
        assert_eq!(notes("Bring snacks <3 and games. If x < 5 and y > 3 then call", false), "Bring snacks <3 and games. If x < 5 and y > 3 then call");
        assert_eq!(notes("Tom &amp; Jo&#39;s &quot;do&quot; &lt;soon&gt;", false), "Tom & Jo's \"do\" <soon>");
        // What a meeting service adds under its own line is left off.
        assert_eq!(notes("Agenda attached\\n-::~:~::~:~:~:~::~:~::-\\nJoin with Google Meet: https://meet.example/abc", false), "Agenda attached");
        assert_eq!(notes("Weekly sync ________________________________ Microsoft Teams meeting Join on your computer", false), "Weekly sync");
        // Writing with no spaces is cut where it stands, and notes the file held more of say so.
        let japanese = notes(&format!("Agenda: {}", "会議の議題について話し合います。".repeat(30)), false);
        assert!(japanese.chars().count() == NOTES_CHARS + 1 && japanese.starts_with("Agenda: 会議") && japanese.ends_with('…'), "{japanese}");
        let chinese = notes(&format!("{} 会议室", "议".repeat(NOTES_CHARS - 3)), false);
        assert_eq!(chinese, format!("{} 会议…", "议".repeat(NOTES_CHARS - 3)));
        assert_eq!((notes("Short and whole", false), notes("Short and cut", true)), ("Short and whole".into(), "Short and cut…".into()));
        let quoted = line("DTSTART;TZID=\"AUS Eastern Standard Time: Sydney\";VALUE=DATE-TIME:20261218T093000").unwrap();
        assert_eq!((quoted.name.as_str(), quoted.param("TZID"), quoted.value), ("DTSTART", Some("AUS Eastern Standard Time: Sydney"), "20261218T093000"));
        let plain = Line { name: String::new(), params: Vec::new(), value: "" };
        assert_eq!(when(&plain, "20261218T093000"), Some(When::Floating(at(2026, 12, 18, 9, 30))));
        for bad in ["2026", "20261318", "20260230", "20261218T2500", "20261218X", "2026121é"] {
            assert_eq!(when(&plain, bad), None, "{bad}");
        }
    }
}
