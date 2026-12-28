// SPDX-License-Identifier: MPL-2.0

//! Reads and writes files of iCalendar (RFC 5545), as other calendars and the organizers of contests give them.
//!
//! The app also keeps its own appointments like this. What they do is in lines that begin with `X-`, which other programs
//! pass over.

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::repeat::{Rule, date, number};
use super::when;
use super::{Appointment, Deeds, RECORDS, WITH, Zone};
use crate::station::{Mode, Screen};

/// More are not read from one file.
const MOST: usize = 5000;
/// Longest text that is kept, in letters.
const LONGEST: usize = 4000;
/// Bytes in a line of a file, without its end.
const WIDTH: usize = 75;

const TUNE: &str = "X-PERFECT-SDR-TUNE";
const MACRO: &str = "X-PERFECT-SDR-MACRO";
const RECORD: &str = "X-PERFECT-SDR-RECORD";
const SCREEN: &str = "X-PERFECT-SDR-SCREEN";
const RESTS: &str = "X-PERFECT-SDR-RESTS";
/// The time is that of the place where the person is, wherever that is.
const HERE: &str = "X-PERFECT-SDR-HERE";

fn escape(text: &str) -> String {
    let mut done = String::new();
    for c in text.chars() {
        match c {
            '\\' | ';' | ',' => done.extend(['\\', c]),
            '\n' => done += "\\n",
            '\r' => {}
            _ => done.push(c),
        }
    }
    done
}

fn unescape(text: &str) -> String {
    let mut done = String::new();
    let mut letters = text.chars();
    while let Some(c) = letters.next() {
        match c {
            '\\' => match letters.next() {
                Some('n' | 'N') => done.push('\n'),
                Some(other) => done.push(other),
                None => {}
            },
            _ => done.push(c),
        }
    }
    done.trim().chars().take(LONGEST).collect()
}

/// A line of a file, cut where it is too long.
fn put(text: &mut String, line: &str) {
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > WIDTH {
            *text += "\r\n ";
            width = 1;
        }
        text.push(c);
        width += c.len_utf8();
    }
    *text += "\r\n";
}

fn day_text(day: Date) -> String {
    format!("{:04}{:02}{:02}", day.year(), day.month(), day.day())
}

fn time_text(at: DateTime) -> String {
    let date = day_text(at.date());
    format!(
        "{date}T{:02}{:02}{:02}",
        at.hour(),
        at.minute(),
        at.second()
    )
}

fn offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let minutes = seconds.abs() / 60;
    format!("{sign}{:02}{:02}", minutes / 60, minutes % 60)
}

/// When summer time begins and ends in a zone. Other programs need it for a time that is not in UTC.
fn put_zone(text: &mut String, name: &str, zone: &TimeZone, from: f64) {
    put(text, "BEGIN:VTIMEZONE");
    put(text, &format!("TZID:{name}"));
    let from = Timestamp::from_second(from as i64 - 366 * 86_400).unwrap_or(Timestamp::UNIX_EPOCH);
    let mut before = zone.to_offset(from).seconds();
    let mut part = |summer: bool, start: String, before: i32, after: i32| {
        let kind = if summer { "DAYLIGHT" } else { "STANDARD" };
        put(text, &format!("BEGIN:{kind}"));
        put(text, &format!("DTSTART:{start}"));
        put(text, &format!("TZOFFSETFROM:{}", offset_text(before)));
        put(text, &format!("TZOFFSETTO:{}", offset_text(after)));
        put(text, &format!("END:{kind}"));
    };
    let is_summer = zone.to_offset_info(from).dst().is_dst();
    part(is_summer, "19700101T000000".into(), before, before);
    // Twelve years are enough for every appointment that somebody still remembers.
    for change in zone.following(from).take(24) {
        let after = change.offset().seconds();
        let old = SignedDuration::from_secs(before.into());
        let start = TimeZone::UTC.to_datetime(change.timestamp() + old);
        part(change.dst().is_dst(), time_text(start), before, after);
        before = after;
    }
    put(text, "END:VTIMEZONE");
}

/// All these appointments as a file.
pub fn write(all: &[Appointment], now: f64) -> String {
    let mut text = String::new();
    for line in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//Perfect SDR//Calendar//EN",
        "CALSCALE:GREGORIAN",
    ] {
        put(&mut text, line);
    }
    let mut zones: Vec<(String, TimeZone)> = Vec::new();
    for one in all.iter().filter(|a| !a.whole_day) {
        let zone = one.zone();
        if let Some(name) = zone.iana_name().filter(|n| *n != "UTC")
            && zones.iter().all(|z| z.0 != name)
        {
            zones.push((name.into(), zone.clone()));
        }
    }
    let first = all.iter().map(|a| when::moment(a.start, &a.zone()));
    let first = first.fold(now, f64::min);
    for (name, zone) in &zones {
        put_zone(&mut text, name, zone, first);
    }
    let stamp = format!("{}Z", time_text(when::there(now, &TimeZone::UTC)));
    for one in all {
        put_one(&mut text, one, &stamp);
    }
    put(&mut text, "END:VCALENDAR");
    text
}

fn put_one(text: &mut String, one: &Appointment, stamp: &str) {
    let zone = one.zone();
    // Whether the start, an exception and so on are in UTC, in a zone or without one.
    let named = match &one.zone {
        Zone::Utc => None,
        _ => zone.iana_name().filter(|n| *n != "UTC"),
    };
    let when = |name: &str, at: DateTime| match (one.whole_day, &one.zone, named) {
        (true, ..) => format!("{name};VALUE=DATE:{}", day_text(at.date())),
        (_, Zone::Utc, _) => format!("{name}:{}Z", time_text(at)),
        (_, _, Some(zone)) => format!("{name};TZID={zone}:{}", time_text(at)),
        (_, _, None) => format!("{name}:{}", time_text(at)),
    };
    put(text, "BEGIN:VEVENT");
    put(text, &format!("UID:{}", escape(&one.uid)));
    put(text, &format!("DTSTAMP:{stamp}"));
    put(text, &when("DTSTART", one.start));
    match one.whole_day {
        true => put(text, &format!("DURATION:P{}D", (one.minutes / 1440).max(1))),
        false => put(text, &format!("DURATION:PT{}M", one.minutes)),
    }
    if let Some(rule) = &one.repeat {
        let mut line = format!("RRULE:{}", rule.write());
        if let Some(until) = rule.until {
            let last = date(until).to_datetime(one.start.time());
            line += &match (one.whole_day, &one.zone) {
                (true, _) => format!(";UNTIL={}", day_text(last.date())),
                (_, Zone::Here) if named.is_none() => format!(";UNTIL={}", time_text(last)),
                _ => {
                    let utc = when::there(when::moment(last, &zone), &TimeZone::UTC);
                    format!(";UNTIL={}Z", time_text(utc))
                }
            };
        }
        put(text, &line);
    }
    for day in &one.except {
        put(
            text,
            &when("EXDATE", date(*day).to_datetime(one.start.time())),
        );
    }
    put(text, &format!("SUMMARY:{}", escape(&one.title)));
    if !one.note.is_empty() {
        put(text, &format!("DESCRIPTION:{}", escape(&one.note)));
    }
    if one.zone == Zone::Here {
        put(text, &format!("{HERE}:TRUE"));
    }
    if let Some((hz, mode)) = one.deeds.tune {
        put(
            text,
            &format!("{TUNE}:{hz:.0} {} {}", mode.label(), one.deeds.with),
        );
    }
    if !one.deeds.run.is_empty() {
        put(text, &format!("{MACRO}:{}", escape(&one.deeds.run)));
    }
    if one.deeds.record != RECORDS[0] {
        put(text, &format!("{RECORD}:{}", one.deeds.record));
    }
    if let Some(screen) = one.deeds.screen {
        put(text, &format!("{SCREEN}:{}", screen.label()));
    }
    if one.rests {
        put(text, &format!("{RESTS}:TRUE"));
    }
    if let Some(minutes) = one.remind {
        for line in [
            "BEGIN:VALARM".to_string(),
            "ACTION:DISPLAY".to_string(),
            format!("DESCRIPTION:{}", escape(&one.title)),
            format!("TRIGGER:-PT{minutes}M"),
            "END:VALARM".to_string(),
        ] {
            put(text, &line);
        }
    }
    put(text, "END:VEVENT");
}

/// A line taken apart: its name, what is said about the value, and the value.
struct Line {
    name: String,
    about: Vec<(String, String)>,
    value: String,
}

impl Line {
    fn read(text: &str) -> Option<Self> {
        // A colon or semicolon inside of quotes belongs to the text.
        let mut parts = vec![String::new()];
        let mut quoted = false;
        let mut value = None;
        for (at, c) in text.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ';' if !quoted => parts.push(String::new()),
                ':' if !quoted => {
                    value = Some(text[at + 1..].to_string());
                    break;
                }
                _ => parts.last_mut()?.push(c),
            }
        }
        let mut parts = parts.into_iter();
        let name = parts.next()?.trim().to_ascii_uppercase();
        let about = parts.filter_map(|p| {
            let (name, value) = p.split_once('=')?;
            Some((name.trim().to_ascii_uppercase(), value.trim().to_string()))
        });
        Some(Self {
            name,
            about: about.collect(),
            value: value?,
        })
    }

    fn said(&self, name: &str) -> Option<&str> {
        let one = self.about.iter().find(|a| a.0 == name);
        one.map(|a| a.1.as_str())
    }
}

/// `20261224` and `20261224T193000Z`.
fn read_when(text: &str) -> Option<(DateTime, bool, bool)> {
    let text = text.trim();
    let (text, utc) = match text.strip_suffix(['Z', 'z']) {
        Some(text) => (text, true),
        None => (text, false),
    };
    let numbers = |text: &str, from: usize, to: usize| -> Option<i16> {
        let part = text.get(from..to)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let small = |text: &str, from, to| numbers(text, from, to).and_then(|n| i8::try_from(n).ok());
    let (day, time) = match text.split_once(['T', 't']) {
        Some((day, time)) => (day, Some(time)),
        None => (text, None),
    };
    if day.len() != 8 {
        return None;
    }
    let year = numbers(day, 0, 4).filter(|y| (1900..=9000).contains(y))?;
    let day = Date::new(year, small(day, 4, 6)?, small(day, 6, 8)?).ok()?;
    let Some(time) = time else {
        return Some((day.to_datetime(Time::midnight()), false, true));
    };
    let second = small(time, 4, 6).unwrap_or(0).min(59);
    let time = Time::new(small(time, 0, 2)?, small(time, 2, 4)?, second, 0).ok()?;
    Some((day.to_datetime(time), utc, false))
}

/// `-PT1H30M` in minutes.
fn read_length(text: &str) -> Option<i64> {
    let text = text.trim().to_ascii_uppercase();
    let (sign, text) = match text.strip_prefix('-') {
        Some(text) => (-1, text),
        None => (1, text.strip_prefix('+').unwrap_or(&text)),
    };
    let mut seconds: i64 = 0;
    let mut number = String::new();
    for c in text.strip_prefix('P')?.chars() {
        let unit = match c {
            '0'..='9' => {
                number.push(c);
                continue;
            }
            'T' => continue,
            'W' => 7 * 86_400,
            'D' => 86_400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        let count: i64 = number.parse().ok()?;
        seconds = seconds.checked_add(count.checked_mul(unit)?)?;
        number.clear();
    }
    Some(sign * seconds / 60)
}

/// The zone with this name. Some programs put a path of their own in front of it.
fn find_zone(name: &str) -> Option<String> {
    let name = name.trim();
    let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
    (0..parts.len()).find_map(|i| {
        let name = parts[i..].join("/");
        TimeZone::get(&name).ok()?.iana_name().map(String::from)
    })
}

/// What was read from a file.
#[derive(Debug, Default)]
pub struct Read {
    pub all: Vec<Appointment>,
    /// Those that could not be read, or only in part, with the reason.
    pub problems: Vec<String>,
}

fn one(lines: &[Line], alarms: &[Line], problems: &mut Vec<String>) -> Option<Appointment> {
    let find = |name: &str| lines.iter().find(|l| l.name == name);
    let text = |name: &str| find(name).map_or(String::new(), |l| unescape(&l.value));
    let title = text("SUMMARY").replace('\n', " ");
    let title = if title.is_empty() {
        "Appointment".to_string()
    } else {
        title
    };
    if text("STATUS").eq_ignore_ascii_case("CANCELLED") {
        return None;
    }
    let mut complain = |why: String| problems.push(format!("{title}: {why}"));
    let start = find("DTSTART")?;
    let Some((at, utc, whole_day)) = read_when(&start.value) else {
        complain(format!("the start {} is no date", start.value));
        return None;
    };
    let zone = match (utc, start.said("TZID")) {
        (true, _) => Zone::Utc,
        _ if text(HERE) == "TRUE" => Zone::Here,
        (_, None) => Zone::Here,
        (_, Some(name)) => match find_zone(name) {
            Some(name) if name == "UTC" => Zone::Utc,
            Some(name) => Zone::Named(name),
            None => {
                complain(format!(
                    "the time zone {name} is not known, the local time is taken"
                ));
                Zone::Here
            }
        },
    };
    let mut appointment = Appointment {
        uid: text("UID"),
        note: text("DESCRIPTION"),
        zone,
        start: at,
        whole_day,
        ..Appointment::new(title.clone())
    };
    let rules = appointment.zone();
    // The day of a time that can be written in UTC, where the appointment is.
    let day_of = |value: &str| {
        let (at, utc, _) = read_when(value)?;
        let at = match utc {
            true => when::there(when::moment(at, &TimeZone::UTC), &rules),
            false => at,
        };
        Some(number(at.date()))
    };
    let usual = if whole_day { 1440 } else { 0 };
    let length = match (find("DURATION"), find("DTEND")) {
        (Some(length), _) => read_length(&length.value),
        (_, Some(end)) => read_when(&end.value).map(|(end, utc, _)| {
            let zone = match (utc, end_zone(lines)) {
                (true, _) => TimeZone::UTC,
                (_, Some(zone)) => zone,
                _ => rules.clone(),
            };
            ((when::moment(end, &zone) - when::moment(at, &rules)) / 60.0) as i64
        }),
        _ => None,
    };
    let length = length.unwrap_or(usual).clamp(0, 60 * 24 * 366);
    appointment.minutes = u32::try_from(length).unwrap_or(0);
    if let Some(rule) = find("RRULE") {
        match Rule::read(&rule.value, number(at.date()), day_of) {
            Ok(rule) => appointment.repeat = Some(rule),
            Err(part) => complain(format!("it is only there once, {part} is not understood")),
        }
    }
    let dates = lines.iter().filter(|l| l.name == "EXDATE");
    let dates = dates.flat_map(|l| l.value.split(','));
    appointment.except = dates.filter_map(day_of).collect();
    // One such as -PT15M is before the start. A certain time is not for an appointment that comes again.
    let before = alarms.iter().find(|l| l.name == "TRIGGER");
    let before = before.and_then(|l| read_length(&l.value));
    let before = before.filter(|m| (-60 * 24 * 28..=0).contains(m));
    appointment.remind = before.and_then(|m| u32::try_from(-m).ok());
    let known = |all: &[&'static str], name: &str| all.iter().copied().find(|a| *a == name);
    let tune = text(TUNE);
    let mut tune = tune.split(' ');
    let hz = tune.next().and_then(|t| t.parse::<f64>().ok());
    let mode = tune
        .next()
        .and_then(|m| Mode::ALL.into_iter().find(|k| k.label() == m));
    let with = tune.next().and_then(|w| known(&WITH[1..], w));
    if let (Some(hz), Some(mode), Some(with)) = (hz.filter(|h| h.is_finite()), mode, with) {
        (appointment.deeds.tune, appointment.deeds.with) = (Some((hz, mode)), with);
    }
    let screen = text(SCREEN);
    appointment.deeds = Deeds {
        run: text(MACRO),
        record: known(RECORDS, &text(RECORD)).unwrap_or(RECORDS[0]),
        screen: Screen::ALL.into_iter().find(|s| s.label() == screen),
        ..appointment.deeds
    };
    appointment.rests = text(RESTS) == "TRUE";
    Some(appointment)
}

fn end_zone(lines: &[Line]) -> Option<TimeZone> {
    let end = lines.iter().find(|l| l.name == "DTEND")?;
    TimeZone::get(&find_zone(end.said("TZID")?)?).ok()
}

/// Every appointment of a file.
pub fn read(text: &str) -> Result<Read, String> {
    if !text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_uppercase()
        .starts_with("BEGIN:VCALENDAR")
    {
        return Err("This is no calendar file (.ics)".into());
    }
    // A line that begins with a space goes on with the one before.
    let mut whole: Vec<String> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        match (line.strip_prefix([' ', '\t']), whole.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => whole.push(line.into()),
        }
    }
    let mut done = Read::default();
    let mut inside: Vec<String> = Vec::new();
    let (mut lines, mut alarms) = (Vec::new(), Vec::new());
    let mut moved: Vec<(String, i64)> = Vec::new();
    for line in whole.iter().filter_map(|l| Line::read(l)) {
        match line.name.as_str() {
            "BEGIN" => {
                inside.push(line.value.trim().to_ascii_uppercase());
                if inside.last().is_some_and(|i| i == "VEVENT") {
                    (lines, alarms) = (Vec::new(), Vec::new());
                }
            }
            "END" => {
                if inside.pop().is_none_or(|i| i != "VEVENT") {
                    continue;
                }
                if done.all.len() >= MOST {
                    done.problems
                        .push(format!("Only the first {MOST} are taken"));
                    break;
                }
                let Some(mut new) = one(&lines, &alarms, &mut done.problems) else {
                    continue;
                };
                // One of a row that was moved to another time stands for itself, and the row leaves it out.
                let instead = lines.iter().find(|l: &&Line| l.name == "RECURRENCE-ID");
                if let Some(day) = instead.and_then(|l| read_when(&l.value)) {
                    let at = match day.1 {
                        true => when::there(when::moment(day.0, &TimeZone::UTC), &new.zone()),
                        false => day.0,
                    };
                    let day = number(at.date());
                    moved.push((new.uid.clone(), day));
                    new.uid = format!("{}/{day}", new.uid);
                }
                done.all.push(new);
            }
            _ => match inside.last().map(String::as_str) {
                Some("VEVENT") => lines.push(line),
                Some("VALARM") => alarms.push(line),
                _ => {}
            },
        }
    }
    for (uid, day) in moved {
        for one in done.all.iter_mut().filter(|a| a.uid == uid) {
            one.except.push(day);
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::{clock_at, date_at};

    fn utc(time: f64) -> String {
        format!("{} {}", date_at(time), &clock_at(time)[..5])
    }

    const CONTEST: &str = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//Example//Contests//EN\r
BEGIN:VTIMEZONE\r
TZID:Europe/Berlin\r
BEGIN:STANDARD\r
DTSTART:19961027T030000\r
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r
TZOFFSETFROM:+0200\r
TZOFFSETTO:+0100\r
END:STANDARD\r
END:VTIMEZONE\r
BEGIN:VEVENT\r
UID:contest-1@example.org\r
DTSTART:20261128T000000Z\r
DTEND:20261129T235900Z\r
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=-1SA\r
SUMMARY:Example Contest\\, CW\r
DESCRIPTION:All bands but 30\\, 17 and\r
  12 m.\\nReport and zone.\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
TRIGGER:-P1DT1H\r
END:VALARM\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:net-1@example.org\r
DTSTART;TZID=\"/example.org/Europe/Berlin\":20261001T200000\r
DTEND;TZID=Europe/Berlin:20261001T210000\r
RRULE:FREQ=WEEKLY;UNTIL=20261231T225959Z\r
EXDATE;TZID=Europe/Berlin:20261224T200000\r
SUMMARY:Evening net\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:net-1@example.org\r
RECURRENCE-ID;TZID=Europe/Berlin:20261217T200000\r
DTSTART;TZID=Europe/Berlin:20261218T190000\r
SUMMARY:Evening net\\, one day later\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:day@example.org\r
DTSTART;VALUE=DATE:20261224\r
SUMMARY:Holiday\r
END:VEVENT\r
END:VCALENDAR\r
";

    #[test]
    fn reads_contests_and_nets() {
        let read = read(CONTEST).unwrap();
        assert_eq!(read.problems, [""; 0]);
        let [contest, net, moved, day] = &read.all[..] else {
            panic!("{read:?}");
        };
        assert_eq!(contest.title, "Example Contest, CW");
        assert_eq!(
            contest.note,
            "All bands but 30, 17 and 12 m.\nReport and zone."
        );
        assert_eq!((contest.minutes, contest.remind), (2879, Some(1500)));
        let from = when::moment("2027-01-01T00:00".parse().unwrap(), &TimeZone::UTC);
        assert_eq!(
            utc(contest.starts(from, from + 366.0 * 86_400.0)[0]),
            "2027-11-27 00:00"
        );
        // The hour in UTC changes with summer time, the one of the clock does not.
        let from = when::moment("2026-10-15T00:00".parse().unwrap(), &TimeZone::UTC);
        let all = net.starts(from, from + 120.0 * 86_400.0);
        let all: Vec<String> = all.into_iter().map(utc).collect();
        assert_eq!(
            all[..3],
            ["2026-10-15 18:00", "2026-10-22 18:00", "2026-10-29 19:00"]
        );
        // Without the 17th, which was moved, and Christmas Eve.
        assert_eq!(all.last().unwrap(), "2026-12-31 19:00");
        assert!(
            !all.iter()
                .any(|d| d.contains("12-17") || d.contains("12-24")),
            "{all:?}"
        );
        assert_eq!(
            (moved.title.as_str(), net.minutes),
            ("Evening net, one day later", 60)
        );
        assert!(day.whole_day && day.minutes == 1440);
    }

    #[test]
    fn writes_what_it_reads() {
        let mut all = read(CONTEST).unwrap().all;
        let mut own = Appointment::new(
            "Net with a \\ and; a very long name, "
                .repeat(5)
                .trim()
                .into(),
        );
        own.uid = "own".into();
        own.note = "First line\nsecond line, ä ö ü ş ı €".into();
        own.start = "2026-12-24T19:30".parse().unwrap();
        own.minutes = 45;
        own.remind = Some(15);
        own.deeds = Deeds {
            tune: Some((14_250_000.0, Mode::Usb)),
            with: "Both",
            run: "Quiet; please".into(),
            record: "Sound",
            screen: Some(Screen::Spots),
        };
        own.rests = true;
        all.push(own);
        let text = write(&all, 1_798_085_100.0);
        assert!(text.lines().all(|l| l.trim_end().len() <= WIDTH), "{text}");
        assert!(
            text.contains("BEGIN:DAYLIGHT\r\nDTSTART:20270328T020000\r\nTZOFFSETFROM:+0100"),
            "{text}"
        );
        let again = read(&text).unwrap();
        assert_eq!(again.problems, [""; 0]);
        assert_eq!(again.all, all);
    }

    #[test]
    fn says_what_is_wrong() {
        assert!(read("Hello").is_err());
        let text = |lines: &str| {
            format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:X\n{lines}\nEND:VEVENT\nEND:VCALENDAR")
        };
        let odd = read(&text("DTSTART:20261224T100000Z\nRRULE:FREQ=SECONDLY")).unwrap();
        assert_eq!(odd.all.len(), 1);
        assert!(
            odd.problems[0].contains("FREQ=SECONDLY"),
            "{:?}",
            odd.problems
        );
        let odd = read(&text("DTSTART:tomorrow")).unwrap();
        assert!(odd.all.is_empty() && odd.problems.len() == 1);
        let odd = read(&text("DTSTART;TZID=Moon:20261224T100000")).unwrap();
        assert_eq!(
            (odd.all[0].zone.clone(), odd.problems.len()),
            (Zone::Here, 1)
        );
        // Nothing in a file may stop the reader.
        for end in 0..CONTEST.len() {
            let _ = read(&CONTEST[..end]);
        }
        let _ = read(&text(
            "DTSTART:20261224T100000Z\nDURATION:P99999999999999999999W",
        ));
        let _ = read(&text(
            "DTSTART:20261224T100000Z\nDURATION:P9999999999999999W",
        ));
    }
}
