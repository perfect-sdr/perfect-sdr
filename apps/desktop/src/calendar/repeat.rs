// SPDX-License-Identifier: MPL-2.0

//! On which days an appointment comes again. The rules are those of iCalendar (RFC 5545), as far as nets and contests need
//! them.

use super::days;
use jiff::civil::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Every {
    Day,
    Week,
    Month,
    Year,
}

impl Every {
    const NAMES: [(Every, &str); 4] = [
        (Every::Day, "DAILY"),
        (Every::Week, "WEEKLY"),
        (Every::Month, "MONTHLY"),
        (Every::Year, "YEARLY"),
    ];
}

/// As iCalendar writes them, Monday first.
const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
/// An appointment that is meant to come so often does not end in the life of its owner.
const LONGEST: i64 = 366 * 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub every: Every,
    /// Only every second or third of them.
    pub step: u32,
    /// Days of the week, 0 is Monday. In a month the first number says which: 1 is the first, -1 the last, 0 all of them.
    pub days: Vec<(i8, u32)>,
    /// Days of the month. -1 is the last one.
    pub dates: Vec<i8>,
    pub months: Vec<i8>,
    /// The last day on which it can begin.
    pub until: Option<i64>,
}

/// The number of a day, counted from 1970.
pub fn number(date: Date) -> i64 {
    let (year, month, day) = (date.year(), date.month(), date.day());
    days::number(year.into(), month.into(), day.into())
}

pub fn date(number: i64) -> Date {
    let (year, month, day) = days::date(number);
    let small = |n: i64| i8::try_from(n).unwrap_or(1);
    Date::new(
        i16::try_from(year).unwrap_or(9999),
        small(month),
        small(day),
    )
    .unwrap_or(Date::MAX)
}

impl Rule {
    pub fn new(every: Every) -> Self {
        Self {
            every,
            step: 1,
            days: Vec::new(),
            dates: Vec::new(),
            months: Vec::new(),
            until: None,
        }
    }

    /// Whether it comes on this day, if it began on the other one.
    pub fn holds(&self, first: i64, day: i64) -> bool {
        if day < first || self.until.is_some_and(|until| day > until) {
            return false;
        }
        // The first one always counts, also if the rule does not name its day.
        if day == first {
            return true;
        }
        let (was, is) = (date(first), date(day));
        let step = i64::from(self.step.max(1));
        let of_week = |all: &[(i8, u32)]| all.iter().any(|d| d.1 == days::weekday(day));
        let of_month = |all: &[(i8, u32)]| {
            let left = i64::from(is.days_in_month() - is.day());
            let from_end = -(left / 7 + 1);
            let from_start = i64::from((is.day() - 1) / 7 + 1);
            all.iter().any(|(which, d)| {
                let which = i64::from(*which);
                *d == days::weekday(day) && (which == 0 || which == from_start || which == from_end)
            })
        };
        let dates = |all: &[i8]| {
            let from_end = is.day() - is.days_in_month() - 1;
            all.contains(&is.day()) || all.contains(&from_end)
        };
        // The same day of the month, or what the rule says instead.
        let within = || match (self.days.is_empty(), self.dates.is_empty()) {
            (true, true) => is.day() == was.day(),
            (true, false) => dates(&self.dates),
            (false, true) => of_month(&self.days),
            (false, false) => of_month(&self.days) && dates(&self.dates),
        };
        let months = self.months.is_empty() || self.months.contains(&is.month());
        match self.every {
            Every::Day => {
                (day - first) % step == 0 && months && (self.days.is_empty() || of_week(&self.days))
            }
            Every::Week => {
                let monday = |day: i64| day - i64::from(days::weekday(day));
                let fits = match self.days.is_empty() {
                    true => days::weekday(first) == days::weekday(day),
                    false => of_week(&self.days),
                };
                (monday(day) - monday(first)) / 7 % step == 0 && months && fits
            }
            Every::Month => {
                let month = |d: Date| i64::from(d.year()) * 12 + i64::from(d.month());
                (month(is) - month(was)) % step == 0 && months && within()
            }
            Every::Year => {
                let here = match self.months.is_empty() {
                    true => is.month() == was.month(),
                    false => months,
                };
                i64::from(is.year() - was.year()) % step == 0 && here && within()
            }
        }
    }

    /// Lets it end after so many times.
    pub fn count(&mut self, first: i64, count: u32) {
        let all = (first..first + LONGEST).filter(|day| self.holds(first, *day));
        let last = all.take(count.max(1) as usize).last();
        self.until = Some(last.unwrap_or(first));
    }

    /// As in a file: `FREQ=WEEKLY;BYDAY=MO,WE`. The end is written as a day.
    pub fn write(&self) -> String {
        let name = Every::NAMES.iter().find(|n| n.0 == self.every);
        let mut text = format!("FREQ={}", name.map_or("DAILY", |n| n.1));
        if self.step > 1 {
            text += &format!(";INTERVAL={}", self.step);
        }
        let list = |all: &[i8]| -> String {
            let all: Vec<String> = all.iter().map(i8::to_string).collect();
            all.join(",")
        };
        if !self.months.is_empty() {
            text += &format!(";BYMONTH={}", list(&self.months));
        }
        if !self.dates.is_empty() {
            text += &format!(";BYMONTHDAY={}", list(&self.dates));
        }
        if !self.days.is_empty() {
            let one = |(which, day): &(i8, u32)| match which {
                0 => DAYS[*day as usize % 7].to_string(),
                _ => format!("{which}{}", DAYS[*day as usize % 7]),
            };
            let all: Vec<String> = self.days.iter().map(one).collect();
            text += &format!(";BYDAY={}", all.join(","));
        }
        text
    }

    /// Reads a rule. `until` makes a day of the last time, which can be written in UTC. An error names what is not
    /// understood.
    pub fn read(
        text: &str,
        first: i64,
        until: impl Fn(&str) -> Option<i64>,
    ) -> Result<Self, String> {
        let mut rule = None;
        let mut rest = Vec::new();
        for part in text.trim().split(';').filter(|p| !p.is_empty()) {
            let (name, value) = part.split_once('=').ok_or(part)?;
            if name.eq_ignore_ascii_case("FREQ") {
                let every = Every::NAMES
                    .iter()
                    .find(|n| n.1.eq_ignore_ascii_case(value));
                rule = Some(Self::new(every.ok_or(part)?.0));
            } else {
                rest.push((name.to_ascii_uppercase(), value, part));
            }
        }
        let mut rule = rule.ok_or("no FREQ")?;
        let mut count = None;
        for (name, value, part) in rest {
            let numbers = |least: i8, most: i8| -> Result<Vec<i8>, String> {
                let one = |n: &str| n.trim().parse::<i8>().ok();
                let one = |n| one(n).filter(|n| *n != 0 && (least..=most).contains(n));
                value
                    .split(',')
                    .map(|n| one(n).ok_or(part.into()))
                    .collect()
            };
            match name.as_str() {
                "INTERVAL" => {
                    let step = value.parse().ok().filter(|n| (1..=1000).contains(n));
                    rule.step = step.ok_or(part)?;
                }
                "COUNT" => count = Some(value.parse().map_err(|_| part)?),
                "UNTIL" => rule.until = Some(until(value).ok_or(part)?),
                "BYMONTH" => rule.months = numbers(1, 12)?,
                "BYMONTHDAY" => rule.dates = numbers(-31, 31)?,
                "BYDAY" => {
                    for day in value.split(',').map(str::trim) {
                        let split = day.len().checked_sub(2).ok_or(part)?;
                        let (which, name) = day.split_at_checked(split).ok_or(part)?;
                        let name = DAYS.iter().position(|d| d.eq_ignore_ascii_case(name));
                        let which = match which {
                            "" => 0,
                            _ => which
                                .parse()
                                .ok()
                                .filter(|n| (-5..=5).contains(n))
                                .ok_or(part)?,
                        };
                        rule.days.push((which, name.ok_or(part)? as u32));
                    }
                }
                // Another first day of the week only matters if weeks are left out.
                "WKST" if value.eq_ignore_ascii_case("MO") => {}
                "WKST" if rule.step == 1 || rule.every != Every::Week => {}
                _ => return Err(part.into()),
            }
        }
        // That would be the first Monday of a whole year.
        let of_year = rule.every == Every::Year && rule.months.is_empty();
        if of_year && !(rule.days.is_empty() && rule.dates.is_empty()) {
            return Err(text.trim().into());
        }
        if let Some(count) = count {
            rule.count(first, count);
        }
        Ok(rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> i64 {
        number(super::super::when::read_date(text).unwrap())
    }

    /// The days from the first one on, at most eight.
    fn comes(rule: &str, first: &str) -> Vec<String> {
        let first = day(first);
        let until = |text: &str| {
            let date = format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..8]);
            Some(day(&date))
        };
        let rule = Rule::read(rule, first, until).unwrap();
        // What was written says the same.
        let again = Rule::read(&rule.write(), first, until).unwrap();
        assert_eq!((&again.days, again.step), (&rule.days, rule.step));
        let all = (first..first + 4000).filter(|d| rule.holds(first, *d));
        all.take(8).map(|d| date(d).to_string()).collect()
    }

    #[test]
    fn comes_every_day_and_week() {
        assert_eq!(
            comes("FREQ=DAILY;COUNT=3", "2026-12-30"),
            ["2026-12-30", "2026-12-31", "2027-01-01"]
        );
        assert_eq!(
            comes(
                "FREQ=DAILY;INTERVAL=10;UNTIL=20270115T000000Z",
                "2026-12-30"
            ),
            ["2026-12-30", "2027-01-09"]
        );
        // 2026-12-24 is a Thursday.
        assert_eq!(
            comes("FREQ=WEEKLY;COUNT=2", "2026-12-24"),
            ["2026-12-24", "2026-12-31"]
        );
        assert_eq!(
            comes("FREQ=WEEKLY;BYDAY=MO,TH;COUNT=4", "2026-12-24"),
            ["2026-12-24", "2026-12-28", "2026-12-31", "2027-01-04"]
        );
        assert_eq!(
            comes(
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH;WKST=MO;COUNT=4",
                "2026-12-24"
            ),
            ["2026-12-24", "2027-01-04", "2027-01-07", "2027-01-18"]
        );
    }

    #[test]
    fn comes_every_month() {
        // A month without a 31st has none.
        assert_eq!(
            comes("FREQ=MONTHLY;COUNT=4", "2026-12-31"),
            ["2026-12-31", "2027-01-31", "2027-03-31", "2027-05-31"]
        );
        assert_eq!(
            comes("FREQ=MONTHLY;BYDAY=1SA;COUNT=3", "2026-12-05"),
            ["2026-12-05", "2027-01-02", "2027-02-06"]
        );
        assert_eq!(
            comes("FREQ=MONTHLY;BYDAY=-1SU;COUNT=3", "2026-12-27"),
            ["2026-12-27", "2027-01-31", "2027-02-28"]
        );
        assert_eq!(
            comes("FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3", "2026-12-31"),
            ["2026-12-31", "2027-01-31", "2027-02-28"]
        );
    }

    #[test]
    fn comes_every_year() {
        // A contest on the last weekend of October.
        assert_eq!(
            comes("FREQ=YEARLY;BYMONTH=10;BYDAY=-1SA;COUNT=3", "2026-10-31"),
            ["2026-10-31", "2027-10-30", "2028-10-28"]
        );
        assert_eq!(
            comes("FREQ=YEARLY;COUNT=2", "2028-02-29"),
            ["2028-02-29", "2032-02-29"]
        );
    }

    #[test]
    fn says_what_it_does_not_understand() {
        for (rule, part) in [
            ("FREQ=HOURLY", "FREQ=HOURLY"),
            ("FREQ=DAILY;BYHOUR=3", "BYHOUR=3"),
            ("FREQ=MONTHLY;BYDAY=MO,TU;BYSETPOS=1", "BYSETPOS=1"),
            ("FREQ=WEEKLY;BYDAY=XX", "BYDAY=XX"),
            ("FREQ=WEEKLY;BYDAY=é", "BYDAY=é"),
            ("FREQ=DAILY;INTERVAL=0", "INTERVAL=0"),
            ("FREQ=YEARLY;BYDAY=1MO", "FREQ=YEARLY;BYDAY=1MO"),
            ("BYDAY=MO", "no FREQ"),
        ] {
            assert_eq!(
                Rule::read(rule, 0, |_| None),
                Err(part.to_string()),
                "{rule}"
            );
        }
    }
}
