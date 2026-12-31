// SPDX-License-Identifier: MPL-2.0

//! A snapshot of the visible log. The export only receives aggregates and optional coarse routes.
mod poster;
mod view;

use crate::log_tools::{Cached, cached};
use crate::station::Station;
use chrono::{Datelike, Days, Months, NaiveDate, Utc};
use perfect_sdr_logbook::{Contact, Stats};
use perfect_sdr_orbit::Location;
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

const PERIODS: [&str; 6] = ["All time", "Day", "Week", "Month", "Year", "Custom range"];
const START: &str = "Recap start";
const END: &str = "Recap end";

#[derive(Default)]
pub struct Recap {
    share: bool,
    pub tools: bool,
    period: usize,
    offset: i32,
    options: Options,
    sample: bool,
    origin: usize,
    detail: Option<(String, String)>,
    page: usize,
    interval: Option<usize>,
    matches: Cached<(Key, String, String), Vec<String>>,
    map: Cached<Rc<Report>, Option<std::sync::Arc<gpui::RenderImage>>>,
    data: Cached<Key, Report>,
    poster: Cached<(Rc<Report>, Options), Result<poster::Picture, String>>,
}
#[derive(Clone, Copy, Default, PartialEq)]
struct Options {
    theme: usize,
    shape: usize,
    language: Option<usize>,
    show_call: bool,
    routes: bool,
}
#[derive(Clone, PartialEq)]
struct Key {
    origin: usize,
    period: usize,
    today: NaiveDate,
    revision: u64,
    shown: Vec<usize>,
    span: Span,
    sample: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Span {
    All,
    Dates(NaiveDate, NaiveDate),
}

impl Span {
    fn new(day: NaiveDate, period: usize, offset: i32, from: &str, to: &str) -> Option<Self> {
        let shift = |start: NaiveDate, months: u32| {
            let count = Months::new(offset.unsigned_abs().checked_mul(months)?);
            if offset < 0 {
                start.checked_sub_months(count)
            } else {
                start.checked_add_months(count)
            }
        };
        let (start, end) = match period {
            0 => return Some(Self::All),
            1 => {
                let start = day.checked_add_signed(chrono::Duration::days(i64::from(offset)))?;
                (start, start)
            }
            2 => {
                let start = day.checked_add_signed(chrono::Duration::days(
                    7 * i64::from(offset) - i64::from(day.weekday().num_days_from_monday()),
                ))?;
                (start, start.checked_add_days(Days::new(6))?)
            }
            3 | 4 => {
                let n = if period == 3 { 1 } else { 12 };
                let first = if n == 1 {
                    day.with_day(1)?
                } else {
                    day.with_ordinal(1)?
                };
                let start = shift(first, n)?;
                (start, start.checked_add_months(Months::new(n))?.pred_opt()?)
            }
            _ => (from.trim().parse().ok()?, to.trim().parse().ok()?),
        };
        (start <= end && start.year() > 0 && end.year() <= 9999).then_some(Self::Dates(start, end))
    }
    fn contains(self, date: Option<NaiveDate>) -> bool {
        match self {
            Self::All => true,
            Self::Dates(a, b) => date.is_some_and(|d| (a..=b).contains(&d)),
        }
    }
    fn previous(self, period: usize) -> Option<Self> {
        let Self::Dates(a, b) = self else { return None };
        let end = a.pred_opt()?;
        let start = match period {
            3 => a.checked_sub_months(Months::new(1))?,
            4 => a.checked_sub_months(Months::new(12))?,
            _ => end.checked_sub_signed(b - a)?,
        };
        Some(Self::Dates(start, end))
    }
    fn label(self) -> String {
        match self {
            Self::All => String::new(),
            Self::Dates(a, b) if a == b => a.to_string(),
            Self::Dates(a, b)
                if a.ordinal() == 1 && a.year() == b.year() && b.month() == 12 && b.day() == 31 =>
            {
                a.year().to_string()
            }
            Self::Dates(a, b)
                if a.day() == 1
                    && a.month() == b.month()
                    && a.year() == b.year()
                    && b.succ_opt().is_some_and(|d| d.day() == 1) =>
            {
                a.format("%Y-%m").to_string()
            }
            Self::Dates(a, b) => format!("{a} – {b}"),
        }
    }
}

#[derive(PartialEq)]
struct Report {
    stats: Stats,
    span: Span,
    previous: Option<usize>,
    days: BTreeMap<NaiveDate, usize>,
    routes: BTreeSet<(String, String)>,
    longest: Option<u64>,
    total: u64,
    measured: usize,
    sample: bool,
}

fn report(entries: &[Contact], span: Span, period: usize, sample: bool) -> Report {
    let mut days = BTreeMap::new();
    let mut routes = BTreeSet::new();
    let mut longest = None;
    let mut total = 0.;
    let mut measured = 0;
    let prior = span.previous(period);
    let mut previous = prior.map(|_| 0);
    let selected = entries.iter().filter(|c| {
        let date = c.date().parse::<NaiveDate>().ok();
        if prior.is_some_and(|p| p.contains(date)) {
            previous = previous.map(|n| n + 1);
        }
        if !span.contains(date) {
            return false;
        }
        if let Some(d) = date {
            *days.entry(d).or_default() += 1;
        }
        let (a, b) = (c.get("MY_GRIDSQUARE").trim(), c.get("GRIDSQUARE").trim());
        let distance = match (Location::from_grid(a), Location::from_grid(b)) {
            (Some(from), Some(to)) => {
                if let (Some(a), Some(b)) = (a.get(..4), b.get(..4)) {
                    routes.insert((a.to_uppercase(), b.to_uppercase()));
                }
                Some(crate::logbook::between(from, to))
            }
            _ => c
                .get("DISTANCE")
                .parse::<f64>()
                .ok()
                .filter(|d| (0.0..=40100.).contains(d)),
        };
        if let Some(km) = distance {
            measured += 1;
            total += km;
            longest = longest.max(Some(km.round() as u64));
        }
        true
    });
    let stats = Stats::of(selected);
    Report {
        stats,
        span,
        previous,
        days,
        routes,
        longest,
        total: total.round() as u64,
        measured,
        sample,
    }
}

// These fictional operators never supply a fallback location for real contacts.
const ORIGINS: [(&str, &str); 4] = [
    ("Berlin", "JO62"),
    ("Tokyo", "PM95"),
    ("San Francisco", "CM87"),
    ("Istanbul", "KN41"),
];

fn samples(origin: usize) -> Vec<Contact> {
    let stations = [
        ("FN31", "NA", "USA"),
        ("PM74", "AS", "Japan"),
        ("IO91", "EU", "England"),
        ("QF56", "OC", "Australia"),
        ("GG66", "SA", "Brazil"),
        ("JF96", "AF", "South Africa"),
        ("JN58", "EU", "Germany"),
        ("CN89", "NA", "Canada"),
    ];
    let today = Utc::now().date_naive();
    (0..365)
        .map(|i| {
            let mut c = Contact::default();
            let (grid, cont, country) = stations[i % stations.len()];
            for (k, v) in [
                ("MY_GRIDSQUARE", ORIGINS[origin].1),
                ("GRIDSQUARE", grid),
                ("COUNTRY", country),
                ("CONT", cont),
                ("STATION_CALLSIGN", "Q1ABC"),
            ] {
                c.set(k, v);
            }
            c.set("CALL", &format!("Q{}ABC", i % 31));
            c.set(
                "QSO_DATE",
                &(today - Days::new((i * i % 365) as u64))
                    .format("%Y%m%d")
                    .to_string(),
            );
            c.set("TIME_ON", &format!("{:02}00", i % 24));
            c.set_frequency([14.074, 7.05, 14.074, 28.4, 21.2][i % 5] * 1e6);
            c.set_mode(["FT8", "CW", "FT8", "SSB", "SSB"][i % 5]);
            c
        })
        .collect()
}

impl Station {
    fn recap_report(&self, span: Span) -> Rc<Report> {
        let r = &self.log.recap;
        let sample = r.sample && self.contacts.is_empty();
        let shown = self.contacts_shown();
        let key = Key {
            origin: r.origin,
            period: r.period,
            today: Utc::now().date_naive(),
            revision: self.log.revision,
            shown: shown.clone(),
            span,
            sample,
        };
        cached(&r.data, key, || {
            let entries = if sample {
                samples(r.origin)
            } else {
                self.entries_at(shown)
            };
            report(&entries, span, r.period, sample)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_periods_and_previous_period() {
        let day = "2024-03-01".parse().unwrap();
        let month = Span::new(day, 3, -1, "", "").unwrap();
        assert_eq!(month.label(), "2024-02");
        assert!(month.contains("2024-02-29".parse().ok()));
        assert!(!month.contains(Some(day)));
        assert_eq!(month.previous(3).unwrap().label(), "2024-01");
        assert_eq!(
            Span::new(day, 2, 0, "", "").unwrap().label(),
            "2024-02-26 – 2024-03-03"
        );
        assert_eq!(Span::new(day, 4, -1, "", "").unwrap().label(), "2023");
        assert_eq!(Span::new(day, 5, 0, "2024-01-02", "2024-01-01"), None);
        assert!(Span::All.contains(None));
    }

    #[test]
    fn only_dated_contacts_in_range_and_known_distances() {
        let mut a = Contact::default();
        a.set("QSO_DATE", "20240229");
        a.set("DISTANCE", "321");
        let mut b = a.clone();
        b.set("QSO_DATE", "20240131");
        let span = Span::new("2024-02-02".parse().unwrap(), 3, 0, "", "").unwrap();
        let r = report(&[a, b, Contact::default()], span, 3, false);
        assert_eq!(r.stats.contacts, 1);
        assert_eq!(r.previous, Some(1));
        assert_eq!(r.total, 321);
        assert!(r.routes.is_empty());
    }
    #[test]
    fn each_station_uses_its_logged_location() {
        let mut contacts = Vec::new();
        for grid in ["JO62qm", "PM95", "CM87", "", "invalid"] {
            let mut c = Contact::default();
            c.set("MY_GRIDSQUARE", grid);
            c.set("GRIDSQUARE", "IO91");
            contacts.push(c);
        }
        let r = report(&contacts, Span::All, 0, false);
        assert_eq!(r.measured, 3);
        assert_eq!(r.routes.len(), 3);
        for grid in ["JO62", "PM95", "CM87"] {
            assert!(r.routes.contains(&(grid.into(), "IO91".into())));
        }
    }

    #[test]
    fn both_themes_render_in_three_sizes_and_respect_privacy() {
        let mut r = report(&samples(0), Span::All, 0, true);
        assert_eq!(r.stats.contacts, 365);
        assert_eq!(r.routes.len(), 8);
        let mut o = Options::default();
        for theme in 0..2 {
            o.theme = theme;
            for (shape, height) in poster::HEIGHTS.into_iter().enumerate() {
                o.shape = shape;
                o.language = Some(shape);
                let png = poster::make(&r, o).unwrap().png().unwrap();
                let decoded = image::load_from_memory(&png).unwrap();
                assert_eq!((decoded.width(), decoded.height()), (1080, height));
            }
        }
        let hidden = poster::make(&r, o).unwrap().png().unwrap();
        r.stats.own[0].0 = "X<&TEST".into();
        r.routes.clear();
        assert_eq!(hidden, poster::make(&r, o).unwrap().png().unwrap());
        o.show_call = true;
        assert_ne!(hidden, poster::make(&r, o).unwrap().png().unwrap());
    }

    #[gpui::test]
    fn recap_follows_filters_and_keeps_the_log_intact(cx: &mut gpui::TestAppContext) {
        use crate::test::{Device, Running};
        use serde_json::json;
        for device in [Device::Computer, Device::Iphone, Device::Ipad] {
            let mut app = Running::start(cx, device);
            app.look(|s| {
                s.open_log_tools(0);
                s.log.recap.sample = true;
                s.log.recap.share = true;
                s.log.recap.options.theme = 1;
                s.log.recap.options.routes = true;
            });
            app.wait(0.15);
            app.look(|s| {
                assert!(s.contacts.is_empty());
                assert!(s.recap_report(Span::All).sample);
                s.close_dialog();
            });
            for call in ["Q1ABC", "Q2XYZ"] {
                app.tool(
                    "log_contact",
                    json!({"call":call,"frequency_hz":14074000,"mode":"FT8"}),
                );
            }
            app.look(|s| {
                s.open_log_tools(0);
                assert!(!s.log.recap.options.routes);
                assert_eq!(s.recap_report(Span::All).stats.contacts, 2);
                s.texts.insert("Search", "Q1ABC".into());
                let visible = s.recap_report(Span::All);
                assert_eq!(visible.stats.contacts, 1);
                assert!(!visible.sample);
                s.open_bin("Modes", "FT8");
            });
            app.wait(0.2);
            app.look(|s| {
                let report = s.recap_report(Span::All);
                assert_eq!(report.stats.people[0].0, "Q1ABC");
                assert_eq!(s.contacts.len(), 2);
            });
        }
    }
}
