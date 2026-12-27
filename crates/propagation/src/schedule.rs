// SPDX-License-Identifier: MPL-2.0

//! Which shortwave station is on the air where and when, from the schedules of EiBi.
//!
//! Eike Bierwirth collects them twice a year on eibispace.de, one file for each season of the broadcasters, and lets
//! everybody use and pass on the files, also within other software. A line of the file reads
//! `6070;0700-1600;Mo-Fr;D;Channel 292;D;Eu;ro;1;;`: kHz, UTC, days, country, station, language, target area,
//! transmitter site, how long the line lasts, and two dates.

use crate::Point;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Where the files are.
pub const HOME: &str = "www.eibispace.de/dx/";
/// More lines than any season had, against a file that never ends.
const MOST: usize = 50_000;
const DAY: i64 = 1440;

const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Days {
    /// Bit 0 is Monday.
    Week(u8),
    /// The first, second… of a weekday in a month, and the weekday after it on which the program is repeated.
    Nth(u8, u8, Option<u8>),
    Last(u8),
    /// Day and month.
    Date(u32, u32),
    /// Weekdays, but only up to a day of the month.
    Until(u8, u32),
}

/// How sure it is that a station keeps to its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Regular,
    /// Irregular, on trial, or not confirmed by anybody.
    Unsure,
    /// Another frequency that the station rarely uses.
    Alternative,
    /// For the Haj or Ramadan, whose dates the file does not give.
    Special,
}

/// What a receiver has to be set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Am,
    Usb,
    Lsb,
    Morse,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub khz: f64,
    /// Minutes of the day, in UTC. An end that is not after the start is on the next day.
    pub start: u16,
    pub end: u16,
    days: Days,
    /// The days as the file has them, empty for every day.
    pub days_text: String,
    pub mark: Mark,
    pub way: Way,
    /// Country the station belongs to, as a code of the ITU.
    pub country: String,
    pub station: String,
    /// Codes of the languages, separated by commas.
    pub language: String,
    pub target: String,
    site: String,
    /// How long the line lasts, the "persistence" of the file without the 90 for other services.
    lasts: u8,
    /// Day and month from and to which the line is valid.
    from: Option<(u32, u32)>,
    to: Option<(u32, u32)>,
}

/// Year, month and day of a day since 1970.
fn date(day: i64) -> (i64, u32, u32) {
    // Counted from March, so that the leap day is the last of a year.
    let shifted = day + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = (of_year - (153 * month + 2) / 5 + 1) as u32;
    let month = if month < 10 { month + 3 } else { month - 9 } as u32;
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// The day since 1970 of a date.
fn day_of(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = i64::from((153 * ((month + 9) % 12) + 2) / 5 + day) - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// 0 is Monday.
fn weekday(day: i64) -> u8 {
    (day + 3).rem_euclid(7) as u8
}

fn month_length(year: i64, month: u32) -> u32 {
    let next = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    (day_of(next.0, next.1, 1) - day_of(year, month, 1)) as u32
}

/// A season of the broadcasters. They all change their schedules on the last Sundays of March and October.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Season {
    pub summer: bool,
    /// The year in which it starts.
    pub year: i64,
}

impl Season {
    pub fn at(time: f64) -> Self {
        let day = (time / 86400.0).floor() as i64;
        let (year, ..) = date(day);
        let last_sunday = |month| {
            let last = day_of(year, month, 31);
            last - i64::from((weekday(last) + 1) % 7)
        };
        if day < last_sunday(3) {
            Self {
                summer: false,
                year: year - 1,
            }
        } else {
            Self {
                summer: day < last_sunday(10),
                year,
            }
        }
    }

    /// The way broadcasters write it, such as "B26".
    pub fn name(self) -> String {
        format!(
            "{}{:02}",
            if self.summer { 'A' } else { 'B' },
            self.year.rem_euclid(100)
        )
    }

    pub fn file(self) -> String {
        format!("sked-{}.csv", self.name().to_lowercase())
    }
}

/// Days of the week written as "Mo-Fr", "We-Mo", "SaSu", "Tu,Fr" or "1245", as bits.
fn week(text: &str) -> Option<u8> {
    let named = |text: &str| WEEKDAYS.iter().position(|day| *day == text);
    if !text.is_empty() && text.bytes().all(|b| (b'1'..=b'7').contains(&b)) {
        return Some(text.bytes().fold(0, |all, b| all | 1 << (b - b'1')));
    }
    if let Some((first, last)) = text.split_once('-') {
        let (first, last) = (named(first)?, named(last)?);
        let days = (last + 7 - first) % 7;
        return Some((0..=days).fold(0, |all, i| all | 1 << ((first + i) % 7)));
    }
    let letters: Vec<char> = text.chars().filter(|c| *c != ',').collect();
    if letters.is_empty() || !letters.len().is_multiple_of(2) {
        return None;
    }
    letters.chunks(2).try_fold(0, |all, pair| {
        Some(all | 1 << named(&pair.iter().collect::<String>())?)
    })
}

/// "24Dec" as day and month.
fn day_and_month(text: &str) -> Option<(u32, u32)> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let at = text.find(|c: char| !c.is_ascii_digit())?;
    let month = MONTHS.iter().position(|month| *month == &text[at..])?;
    let day = text[..at]
        .parse()
        .ok()
        .filter(|day| (1..=31).contains(day))?;
    Some((day, month as u32 + 1))
}

/// What the file says about the days, which can also be a remark about something else.
fn days(text: &str) -> (Days, Mark) {
    const EVERY: Days = Days::Week(0x7f);
    let one = |text: &str| {
        WEEKDAYS
            .iter()
            .position(|day| *day == text)
            .map(|day| day as u8)
    };
    if text.is_empty() || matches!(text, "LSB" | "USB") {
        return (EVERY, Mark::Regular);
    }
    if let Some(days) = week(text) {
        return (Days::Week(days), Mark::Regular);
    }
    if let Some((day, month)) = day_and_month(text) {
        return (Days::Date(day, month), Mark::Regular);
    }
    if text == "alt" {
        return (EVERY, Mark::Alternative);
    }
    if matches!(text, "Haj" | "Ram") {
        return (EVERY, Mark::Special);
    }
    if let Some(day) = text.strip_prefix("Last") {
        let day = one(day).or_else(|| match day.as_bytes() {
            [b @ b'1'..=b'7'] => Some(b - b'1'),
            _ => None,
        });
        if let Some(day) = day {
            return (Days::Last(day), Mark::Regular);
        }
    }
    // "1.Sa", and "1WeFr" with a repetition.
    if let [b @ b'1'..=b'5', ..] = text.as_bytes()
        && let Some(rest) = text.get(1..)
    {
        let rest = rest.trim_start_matches('.');
        if let (Some(day), Some(again)) = (rest.get(..2).and_then(one), rest.get(2..)) {
            return (Days::Nth(b - b'0', day, one(again)), Mark::Regular);
        }
    }
    if let Some((which, last)) = text.split_once('-')
        && let Ok(last) = last.parse()
    {
        // "MF-15": Monday to Friday until the 15th.
        return (
            Days::Until(if which == "MF" { 0x1f } else { 0x7f }, last),
            Mark::Regular,
        );
    }
    // "altFr": every other Friday, and nobody says which.
    if let Some(days) = text.strip_prefix("alt").and_then(week) {
        return (Days::Week(days), Mark::Unsure);
    }
    (EVERY, Mark::Unsure)
}

/// The bands of the broadcasters with the edges they really use, in kHz.
pub const BANDS: [(&str, f64, f64); 14] = [
    ("120 m", 2300.0, 2495.0),
    ("90 m", 3200.0, 3400.0),
    ("75 m", 3900.0, 4000.0),
    ("60 m", 4750.0, 5060.0),
    ("49 m", 5800.0, 6300.0),
    ("41 m", 7200.0, 7650.0),
    ("31 m", 9250.0, 9990.0),
    ("25 m", 11500.0, 12200.0),
    ("22 m", 13550.0, 13900.0),
    ("19 m", 15100.0, 15850.0),
    ("16 m", 17450.0, 17950.0),
    ("15 m", 18850.0, 19050.0),
    ("13 m", 21400.0, 21900.0),
    ("11 m", 25600.0, 26100.0),
];

pub fn band(khz: f64) -> Option<&'static str> {
    BANDS
        .iter()
        .find(|(_, from, to)| (*from..=*to).contains(&khz))
        .map(|(name, ..)| *name)
}

/// Whether the line is about a service that talks in one sideband: ships, aircraft, weather charts and spies. The
/// file rarely says so, because it is the rule for them.
fn talks_in_sideband(khz: f64, station: &str, language: &str) -> bool {
    const WORDS: [&str; 19] = [
        "Volmet",
        "Fax",
        "Coastg",
        "Spy Numbers",
        "USCG",
        "Aeradio",
        "Meteo",
        " Navy",
        "Air Force",
        "Military",
        "Kystradio",
        "Maritime",
        "Marine R.",
        "LDOC",
        " Wx",
        "Rescue",
        "HF Trading",
        "Meterolog",
        "CROSS ",
    ];
    if khz < 1800.0 {
        return false;
    }
    if station.contains("USB") || WORDS.iter().any(|word| station.contains(word)) {
        return true;
    }
    // A coast station is called "Lyngby Radio" or "VFF Iqaluit Radio", a broadcaster "Radio Prague".
    let calls = station.split(' ').next().is_some_and(|first| {
        first.len() == 3
            && first.bytes().all(|b| b.is_ascii_uppercase())
            && first.starts_with(|c| c != 'R')
    });
    // "WRMI Radio Miami" and other broadcasters of the USA have four letters.
    let program = ["Arirang", "Free ", "Indy ", "Birinchi", "Ballsmacker"]
        .iter()
        .any(|name| station.starts_with(name))
        || station
            .split(' ')
            .next()
            .is_some_and(|first| first.len() == 4 && first.bytes().all(|b| b.is_ascii_uppercase()));
    let place = station.find(" Radio").is_some_and(|at| at > 0) && !program;
    band(khz).is_none() && language != "M" && (calls || place)
}

fn way(khz: f64, days: &str, station: &str, language: &str) -> Way {
    match (days, language) {
        ("LSB", _) => Way::Lsb,
        ("USB", _) | (_, "-TY" | "-HF") => Way::Usb,
        (_, "-CW") => Way::Morse,
        (_, "-TS") => Way::Am,
        _ if talks_in_sideband(khz, station, language) => Way::Usb,
        _ => Way::Am,
    }
}

fn minutes(text: &str) -> Option<u16> {
    let number: u16 = text.parse().ok().filter(|_| text.len() == 4)?;
    let (hour, minute) = (number / 100, number % 100);
    (minute < 60 && hour * 60 + minute <= DAY as u16).then_some(hour * 60 + minute)
}

/// "0401" as the 4th of January. Dates in brackets say when somebody last heard the station.
fn day_month(text: &str) -> Option<(u32, u32)> {
    let number: u32 = text.parse().ok().filter(|_| text.len() == 4)?;
    let (day, month) = (number / 100, number % 100);
    ((1..=31).contains(&day) && (1..=12).contains(&month)).then_some((day, month))
}

/// Text of a file nobody has checked: no line ends or other control characters, and not endless.
fn clean(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect()
}

impl Entry {
    fn read(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.trim_end_matches(['\r', '\n']).split(';').collect();
        let [
            khz,
            times,
            on,
            country,
            station,
            language,
            target,
            site,
            lasts,
            from,
            to,
            ..,
        ] = fields[..]
        else {
            return None;
        };
        let khz: f64 = khz
            .trim()
            .parse()
            .ok()
            .filter(|khz| (1.0..=30_000.0).contains(khz))?;
        let (start, end) = times.trim().split_once('-')?;
        let (on, station, language) = (on.trim(), clean(station), clean(language));
        let (days, mark) = days(on);
        Some(Self {
            khz,
            start: minutes(start)?,
            end: minutes(end)?,
            days,
            days_text: match on {
                "LSB" | "USB" => String::new(),
                digits if digits.parse::<u32>().is_ok() => digits
                    .bytes()
                    .filter_map(|b| WEEKDAYS.get(usize::from(b.wrapping_sub(b'1'))).copied())
                    .collect::<Vec<_>>()
                    .join(","),
                other => clean(other),
            },
            mark,
            way: way(khz, on, &station, &language),
            country: clean(country),
            station,
            language,
            target: clean(target),
            site: clean(site),
            lasts: lasts.trim().parse::<u8>().unwrap_or(0) % 10,
            from: day_month(from.trim()),
            to: day_month(to.trim()),
        })
    }

    /// Whether the station sends at all, or the line is only kept for the record.
    pub fn is_active(&self) -> bool {
        self.lasts != 8
    }

    pub fn is_all_day(&self) -> bool {
        self.end == self.start || (self.start == 0 && i64::from(self.end) == DAY)
    }

    /// Whether a transmission starts on this day since 1970.
    fn starts_on(&self, day: i64) -> bool {
        let (year, month, of_month) = date(day);
        let week = weekday(day);
        let today = match self.days {
            Days::Week(days) => days & (1 << week) != 0,
            Days::Nth(nth, first, again) => {
                let is_nth = |day: i64| {
                    let (_, _, of_month) = date(day);
                    weekday(day) == first && (of_month - 1) / 7 + 1 == u32::from(nth)
                };
                let after = again.map(|again| i64::from((again + 7 - first) % 7));
                is_nth(day)
                    || after
                        .is_some_and(|after| week == again.unwrap_or(first) && is_nth(day - after))
            }
            Days::Last(last) => week == last && of_month + 7 > month_length(year, month),
            Days::Date(on, in_month) => (on, in_month) == (of_month, month),
            Days::Until(days, last) => days & (1 << week) != 0 && of_month <= last,
        };
        today && self.lasts_on(day, (month, of_month))
    }

    fn lasts_on(&self, day: i64, today: (u32, u32)) -> bool {
        let summer = || Season::at(day as f64 * 86400.0).summer;
        let swapped = |(day, month)| (month, day);
        match (self.lasts, self.from.map(swapped), self.to.map(swapped)) {
            (8, ..) => false,
            (4, ..) if summer() => false,
            (5, ..) if !summer() => false,
            // The turn of the year can be in between.
            (_, Some(from), Some(to)) if from <= to => (from..=to).contains(&today),
            (_, Some(from), Some(to)) => today >= from || today <= to,
            (6, Some(date), None) | (6, None, Some(date)) => {
                // One end is missing, which is then the end of the season.
                let season = |(month, day): (u32, u32)| {
                    (month + 12 - if summer() { 3 } else { 10 }) % 12 * 31 + day
                };
                (season(today) >= season(date)) == self.from.is_some() || today == date
            }
            _ => true,
        }
    }

    pub fn is_on(&self, time: f64) -> bool {
        if matches!(self.mark, Mark::Alternative | Mark::Special) {
            return false;
        }
        let minute = (time / 60.0).floor() as i64;
        let (day, minute) = (minute.div_euclid(DAY), minute.rem_euclid(DAY));
        let (start, end) = (i64::from(self.start), i64::from(self.end));
        if self.is_all_day() {
            return self.starts_on(day);
        }
        if end > start {
            return (start..end).contains(&minute) && self.starts_on(day);
        }
        (minute >= start && self.starts_on(day)) || (minute < end && self.starts_on(day - 1))
    }

    /// "0700-1600", as everybody writes the times of broadcasts.
    pub fn times(&self) -> String {
        let at = |minutes: u16| format!("{:02}{:02}", minutes / 60, minutes % 60);
        format!("{}-{}", at(self.start), at(self.end))
    }

    pub fn country_name(&self) -> &str {
        codes()
            .countries
            .get(self.country.as_str())
            .copied()
            .unwrap_or(&self.country)
    }

    pub fn languages(&self) -> String {
        let name = |code| codes().languages.get(code).copied().unwrap_or(code);
        self.language
            .split(',')
            .map(|code| name(code.trim()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn target_name(&self) -> String {
        target(&self.target)
    }

    /// Where the transmitter is, and the place on the map if the file names one site.
    pub fn site(&self) -> (String, Option<Point>) {
        let (host, code) = match self.site.strip_prefix('/') {
            Some(abroad) => abroad.split_once('-').unwrap_or((abroad, "")),
            None => (self.country.as_str(), self.site.as_str()),
        };
        let all = codes();
        let country = all.countries.get(host).copied().unwrap_or(host);
        let site = match (all.sites.get(&(host, code)), all.only.get(host)) {
            (Some(site), _) => Some(site),
            (None, Some(Some(site))) if code.is_empty() => Some(site),
            _ => None,
        };
        match site {
            Some(("", place)) => (country.into(), Some(*place)),
            Some((name, place)) => (format!("{name}, {country}"), Some(*place)),
            None => (country.into(), None),
        }
    }
}

/// Reads a file, whose bytes are Latin-1. Lines nobody can understand are left out.
pub fn read(file: &[u8]) -> Vec<Entry> {
    read_text(
        &file
            .iter()
            .map(|byte| char::from(*byte))
            .collect::<String>(),
    )
}

/// The same for a file that has been turned into UTF-8. The entries are sorted by frequency.
pub fn read_text(text: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = text
        .lines()
        .take(MOST)
        .filter_map(Entry::read)
        .filter(Entry::is_active)
        .collect();
    all.sort_by(|a, b| a.khz.total_cmp(&b.khz).then(a.start.cmp(&b.start)));
    all
}

/// Whether a language of the files has this name.
pub fn is_language(name: &str) -> bool {
    codes().languages.values().any(|language| *language == name)
}

fn target(code: &str) -> String {
    const AREAS: [(&str, &str); 23] = [
        ("Af", "Africa"),
        ("Am", "Americas"),
        ("As", "Asia"),
        ("Car", "Caribbean"),
        ("Cau", "Caucasus"),
        ("CIS", "Former Soviet Union"),
        ("CNA", "Central North America"),
        ("ENA", "Eastern North America"),
        ("Eu", "Europe"),
        ("FE", "Far East"),
        ("Glo", "World"),
        ("In", "India"),
        ("LAm", "Latin America"),
        ("ME", "Middle East"),
        ("NAO", "North Atlantic"),
        ("Oc", "Oceania"),
        ("SAO", "South Atlantic"),
        ("SEA", "Southeast Asia"),
        ("SEE", "Southeast Europe"),
        ("Sib", "Siberia"),
        ("Tib", "Tibet"),
        ("WIO", "Western Indian Ocean"),
        ("WNA", "Western North America"),
    ];
    const PARTS: [(&str, &str); 5] = [
        ("C", "Central"),
        ("E", "East"),
        ("N", "North"),
        ("S", "South"),
        ("W", "West"),
    ];
    let area = |code: &str| {
        AREAS
            .iter()
            .find(|(short, _)| *short == code)
            .map(|(_, name)| *name)
    };
    if let Some(name) = area(code) {
        return name.into();
    }
    for (letter, part) in PARTS {
        if let Some(name) = code.strip_prefix(letter).and_then(area) {
            // "Americas" are both of them.
            return format!(
                "{part} {}",
                if name == "Americas" { "America" } else { name }
            );
        }
    }
    codes()
        .countries
        .get(code)
        .map_or(code.into(), |name| (*name).into())
}

type Site = (&'static str, Point);

/// What the short codes of the file stand for.
struct Codes {
    languages: HashMap<&'static str, &'static str>,
    countries: HashMap<&'static str, &'static str>,
    /// By country and code.
    sites: HashMap<(&'static str, &'static str), Site>,
    /// The site of a country that has no other.
    only: HashMap<&'static str, Option<Site>>,
}

fn codes() -> &'static Codes {
    static CODES: OnceLock<Codes> = OnceLock::new();
    CODES.get_or_init(|| {
        let mut all = Codes {
            languages: HashMap::new(),
            countries: HashMap::new(),
            sites: HashMap::new(),
            only: HashMap::new(),
        };
        for line in include_str!("../data/broadcast-codes.tsv").lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["L", code, name] => drop(all.languages.insert(code, name)),
                ["C", code, name] => drop(all.countries.insert(code, name)),
                ["S", country, code, name, latitude, longitude] => {
                    let (Ok(latitude), Ok(longitude)) = (latitude.parse(), longitude.parse())
                    else {
                        continue;
                    };
                    let site = (name, (latitude, longitude));
                    all.sites.insert((country, code), site);
                    all.only
                        .entry(country)
                        .and_modify(|only| *only = None)
                        .or_insert(Some(site));
                }
                _ => {}
            }
        }
        all
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds since 1970 of a UTC time.
    fn at(year: i64, month: u32, day: u32, clock: u32) -> f64 {
        (day_of(year, month, day) * 86400 + i64::from(clock / 100 * 3600 + clock % 100 * 60)) as f64
    }

    fn entry(line: &str) -> Entry {
        Entry::read(line).unwrap_or_else(|| panic!("{line} is not understood"))
    }

    fn on_days(line: &str, (year, month): (i64, u32)) -> Vec<u32> {
        let entry = entry(line);
        let days = 1..=month_length(year, month);
        days.filter(|day| entry.is_on(at(year, month, *day, 1200)))
            .collect()
    }

    #[test]
    fn the_calendar_is_right() {
        assert_eq!(day_of(1970, 1, 1), 0);
        assert_eq!(day_of(2026, 12, 27), 20_814);
        assert_eq!(date(20_814), (2026, 12, 27));
        assert_eq!(weekday(day_of(2026, 12, 27)), 6);
        for day in (-200_000..200_000).step_by(17) {
            let (year, month, of_month) = date(day);
            assert_eq!(day_of(year, month, of_month), day);
        }
    }

    #[test]
    fn a_season_begins_on_the_last_sunday() {
        let name = |year, month, day| Season::at(at(year, month, day, 1200)).name();
        assert_eq!(name(2026, 3, 28), "B25");
        assert_eq!(name(2026, 3, 29), "A26");
        assert_eq!(name(2026, 10, 24), "A26");
        assert_eq!(name(2026, 10, 25), "B26");
        assert_eq!(name(2027, 1, 5), "B26");
        assert_eq!(Season::at(at(2027, 1, 5, 0)).file(), "sked-b26.csv");
        // A month whose last day is the Sunday.
        assert_eq!(name(2027, 10, 30), "A27");
        assert_eq!(name(2027, 10, 31), "B27");
    }

    #[test]
    fn a_line_says_who_sends_where_and_when() {
        let line = entry("6070;0700-1600;Mo-Fr;D;Channel 292;D,E;Eu;r;1;;[1126]");
        assert_eq!((line.khz, line.start, line.end), (6070.0, 420, 960));
        assert_eq!(
            (line.country_name(), line.station.as_str()),
            ("Germany", "Channel 292")
        );
        assert_eq!(
            (line.languages().as_str(), line.target_name().as_str()),
            ("German, English", "Europe")
        );
        assert_eq!((line.times().as_str(), line.way), ("0700-1600", Way::Am));
        let (site, place) = line.site();
        assert!(
            site.ends_with("Germany") && place.is_some(),
            "{site} {place:?}"
        );
        // 28 December 2026 is a Monday.
        assert!(line.is_on(at(2026, 12, 28, 700)));
        assert!(!line.is_on(at(2026, 12, 28, 659)));
        assert!(!line.is_on(at(2026, 12, 28, 1600)));
        assert!(!line.is_on(at(2026, 12, 27, 1200)));
    }

    #[test]
    fn a_program_across_midnight_belongs_to_the_day_it_starts() {
        let line = entry("5000;2200-0200;Sa;D;Test;D;Eu;;1;;");
        // 26 December 2026 is a Saturday.
        assert!(line.is_on(at(2026, 12, 26, 2300)));
        assert!(line.is_on(at(2026, 12, 27, 100)));
        assert!(!line.is_on(at(2026, 12, 26, 100)));
        assert!(!line.is_on(at(2026, 12, 27, 2300)));
        assert!(!line.is_on(at(2026, 12, 27, 200)));
        let all_day = entry("5000;0000-2400;;D;Test;D;Eu;;1;;");
        assert!(all_day.is_on(at(2026, 12, 26, 0)) && all_day.is_on(at(2026, 12, 26, 2359)));
        let to_midnight = entry("5000;2300-2400;;D;Test;D;Eu;;1;;");
        assert!(
            to_midnight.is_on(at(2026, 12, 26, 2359)) && !to_midnight.is_on(at(2026, 12, 27, 0))
        );
    }

    #[test]
    fn every_way_to_write_the_days_is_understood() {
        let line = |days: &str| format!("5000;0000-2400;{days};D;Test;D;Eu;;1;;");
        // January 2027 starts on a Friday.
        let january = |days: &str| on_days(&line(days), (2027, 1));
        assert_eq!(january("").len(), 31);
        assert_eq!(january("Su"), [3, 10, 17, 24, 31]);
        assert_eq!(january("Mo-Fr").len(), 21);
        assert_eq!(january("Sa-Mo")[..4], [2, 3, 4, 9]);
        assert_eq!(january("SaSu")[..3], [2, 3, 9]);
        assert_eq!(january("Tu,Fr")[..3], [1, 5, 8]);
        assert_eq!(january("156")[..4], [1, 2, 4, 8]);
        assert_eq!(january("1.Sa"), [2]);
        assert_eq!(january("2.Su"), [10]);
        assert_eq!(january("1WeFr"), [6, 8]);
        assert_eq!(january("Last7"), [31]);
        assert_eq!(january("7Jan"), [7]);
        assert_eq!(january("MF-15"), [1, 4, 5, 6, 7, 8, 11, 12, 13, 14, 15]);
        assert_eq!(january("altFr"), [1, 8, 15, 22, 29]);
        assert_eq!(january("irr").len(), 31);
        assert!(january("alt").is_empty() && january("Ram").is_empty());
        assert_eq!(entry(&line("irr")).mark, Mark::Unsure);
        assert_eq!(entry(&line("altFr")).mark, Mark::Unsure);
        assert_eq!(entry(&line("156")).days_text, "Mo,Fr,Sa");
        assert_eq!(on_days(&line("Last7"), (2027, 2)), [28]);
        // The first Wednesday, whose Friday is in the next month's count.
        assert_eq!(on_days(&line("1WeFr"), (2026, 12)), [2, 4]);
    }

    #[test]
    fn a_line_can_last_for_a_part_of_the_season() {
        let grimeton = entry("17.2;0730-0830;24Dec;S;SAQ Grimeton;-CW;Glo;gr;6;1712;2412");
        assert_eq!(grimeton.way, Way::Morse);
        assert!(grimeton.is_on(at(2026, 12, 24, 800)) && !grimeton.is_on(at(2026, 12, 23, 800)));
        let line = |rest: &str| format!("5000;0000-2400;;D;Test;D;Eu;;{rest}");
        assert_eq!(
            on_days(&line("6;2712;0301"), (2026, 12)),
            [27, 28, 29, 30, 31]
        );
        assert_eq!(on_days(&line("6;2712;0301"), (2027, 1)), [1, 2, 3]);
        assert_eq!(on_days(&line("6;3001;"), (2027, 1)), [30, 31]);
        assert_eq!(on_days(&line("6;;0201"), (2027, 1)), [1, 2]);
        assert_eq!(on_days(&line("6;;0201"), (2026, 12)).len(), 31);
        assert_eq!(on_days(&line("1;1501;"), (2027, 1)).len(), 31);
        assert_eq!(on_days(&line("1;;[1125]"), (2027, 1)).len(), 31);
        assert!(on_days(&line("5;;"), (2027, 1)).is_empty());
        assert!(on_days(&line("4;;"), (2027, 7)).is_empty());
        assert_eq!(on_days(&line("5;;"), (2027, 7)).len(), 31);
        assert!(on_days(&line("8;;"), (2027, 1)).is_empty());
        assert!(on_days(&line("98;;"), (2027, 1)).is_empty());
    }

    #[test]
    fn the_transmitter_can_be_abroad() {
        let relay = entry("15000;0500-0600;;USA;Voice of America;E;WAf;/BOT;1;;");
        assert!(relay.site().0.ends_with("Botswana"), "{:?}", relay.site());
        assert_eq!(relay.target_name(), "West Africa");
        assert_eq!(
            (target("NAm").as_str(), target("Am").as_str()),
            ("North America", "Americas")
        );
        let (name, place) = entry("15000;0500-0600;;USA;Test;E;D;/PHL-t;1;;").site();
        assert!(name.ends_with(", Philippines") && place.is_some(), "{name}");
        let unknown = entry("15000;0500-0600;;XYZ;Test;QQQ;Zzz;q9;1;;");
        assert_eq!(unknown.site(), ("XYZ".into(), None));
        assert_eq!(
            (unknown.languages().as_str(), unknown.target_name().as_str()),
            ("QQQ", "Zzz")
        );
    }

    #[test]
    fn the_way_to_listen_follows_the_service() {
        let way = |line: &str| entry(line).way;
        assert_eq!(
            way("5505;0000-2400;;IRL;Shannon Volmet;E;Eu;s;1;;"),
            Way::Usb
        );
        assert_eq!(
            way("4125;0000-2400;;CAN;VFF Iqaluit Radio;E;NAm;i;1;;"),
            Way::Usb
        );
        assert_eq!(
            way("7780;0000-0600;;USA;WRMI Radio Miami Int.;E;Eu;o;1;;"),
            Way::Am
        );
        assert_eq!(way("9400;0000-0600;;TWN;Sound of Hope;M;CHN;;1;;"), Way::Am);
        assert_eq!(way("6920;0000-0600;LSB;USA;Pirate;E;Eu;o;1;;"), Way::Lsb);
        assert_eq!(way("4996;0000-2400;;RUS;RWM Moscow;-TS;Eu;m;1;;"), Way::Am);
        assert_eq!(band(6070.0), Some("49 m"));
        assert_eq!(band(7000.0), None);
    }

    #[test]
    fn a_broken_file_gives_the_lines_that_are_whole() {
        let file = b"kHz:75;Time(UTC):93;Days:59;ITU:49;Station:201;Lng:49;Target:62;Remarks:135;P:35;Start:60;Stop:60;\r\n\
            9500;0000-0100;;B;R\xe1dio Teste;P;B;;1;;\r\n\
            <html>;;;;;;;;;;\n\
            5000;0000;;D;Test;D;Eu;;1;;\n\
            5000;9999-0100;;D;Test;D;Eu;;1;;\n\
            99999;0000-0100;;D;Test;D;Eu;;1;;\n\
            6000;0000-0100;;D;Old;D;Eu;;8;;\n\
            4800;0000-0100;\xff\xfe;D;First;D;Eu;;1;;\n";
        let all = read(file);
        let names: Vec<&str> = all.iter().map(|entry| entry.station.as_str()).collect();
        assert_eq!(names, ["First", "R\u{e1}dio Teste"]);
        assert!(read(b"").is_empty());
    }

    /// Reads a file of a season on this computer: `SKED=sked-b26.csv cargo test -- --ignored whole_file`.
    #[test]
    #[ignore = "needs a downloaded file"]
    fn the_whole_file_is_understood() {
        let all = read(&std::fs::read(std::env::var("SKED").unwrap()).unwrap());
        let mut unknown: HashMap<String, usize> = HashMap::new();
        for entry in &all {
            for code in entry.language.split(',').filter(|code| !code.is_empty()) {
                if !codes().languages.contains_key(code) {
                    *unknown.entry(format!("language {code}")).or_default() += 1;
                }
            }
            if !codes().countries.contains_key(entry.country.as_str()) {
                *unknown
                    .entry(format!("country {}", entry.country))
                    .or_default() += 1;
            }
            if !entry.target.is_empty() && entry.target_name() == entry.target {
                *unknown
                    .entry(format!("target {}", entry.target))
                    .or_default() += 1;
            }
            if entry.site().1.is_none() {
                *unknown
                    .entry(format!("site {}:{}", entry.country, entry.site))
                    .or_default() += 1;
            }
        }
        let mut unknown: Vec<_> = unknown.into_iter().collect();
        unknown.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let on = all
            .iter()
            .filter(|entry| entry.is_on(at(2026, 12, 27, 1800)))
            .count();
        println!("{} entries, {on} on the air", all.len());
        println!("{unknown:?}");
        let usb: std::collections::BTreeSet<_> = all
            .iter()
            .filter(|e| e.way == Way::Usb && !e.language.starts_with('-'))
            .map(|e| &e.station)
            .collect();
        println!("{usb:?}");
        assert!(all.len() > 5000 && on > 100);
    }
}
