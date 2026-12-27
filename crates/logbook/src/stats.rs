// SPDX-License-Identifier: MPL-2.0

//! Numbers about the contacts of a logbook.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::contact::BANDS;
use crate::{Contact, ModeGroup};

/// A name and how many contacts there are with it.
pub type Count = (String, usize);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub contacts: usize,
    /// Different callsigns.
    pub callsigns: usize,
    pub confirmed: usize,
    /// Different squares of four places.
    pub grids: usize,
    /// Of [`Stats::contacts`], those in Morse code, with voice and with data.
    pub groups: [usize; 3],
    /// From the longest wave to the shortest.
    pub bands: Vec<Count>,
    /// The others have the most frequent ones first.
    pub modes: Vec<Count>,
    pub countries: Vec<Count>,
    pub continents: Vec<Count>,
    pub satellites: Vec<Count>,
    pub contests: Vec<Count>,
    pub own: Vec<Count>,
    /// Who was worked most often.
    pub people: Vec<Count>,
    /// From the first year to the last, also those without contacts.
    pub years: Vec<Count>,
    /// As `2026-12`, from the first month to the last, also those without contacts. At most the last 24.
    pub months: Vec<Count>,
    /// By the hour in UTC.
    pub hours: [usize; 24],
    /// First and last day, as `2026-12-24`.
    pub days: Option<(String, String)>,
    /// The day with the most contacts.
    pub best_day: Option<Count>,
}

fn most_first(counts: HashMap<String, usize>) -> Vec<Count> {
    let mut counts: Vec<Count> = counts.into_iter().filter(|c| !c.0.is_empty()).collect();
    counts.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
}

impl Stats {
    pub fn of<'a>(contacts: impl IntoIterator<Item = &'a Contact>) -> Self {
        let mut stats = Self::default();
        let mut counts: [HashMap<String, usize>; 8] = Default::default();
        let mut grids = HashSet::new();
        let mut days: BTreeMap<String, usize> = BTreeMap::new();
        for c in contacts {
            stats.contacts += 1;
            stats.confirmed += usize::from(c.is_confirmed());
            stats.groups[match c.mode_group() {
                ModeGroup::Cw => 0,
                ModeGroup::Phone => 1,
                ModeGroup::Data => 2,
            }] += 1;
            if let Some(square) = c.get("GRIDSQUARE").get(..4) {
                grids.insert(square.to_uppercase());
            }
            let texts = [
                c.band(),
                c.mode().into(),
                c.get("COUNTRY").into(),
                c.get("CONT").to_uppercase(),
                c.get("SAT_NAME").into(),
                c.get("CONTEST_ID").into(),
                c.get("STATION_CALLSIGN").to_uppercase(),
                c.get("CALL").to_uppercase(),
            ];
            for (count, text) in counts.iter_mut().zip(texts) {
                *count.entry(text).or_default() += 1;
            }
            if let Some(hour) = c.time().get(..2).and_then(|h| h.parse::<usize>().ok()) {
                stats.hours[hour] += 1;
            }
            let date = c.date();
            if !date.is_empty() {
                *days.entry(date).or_default() += 1;
            }
        }
        let [
            bands,
            modes,
            countries,
            continents,
            satellites,
            contests,
            own,
            people,
        ] = counts.map(most_first);
        stats.callsigns = people.len();
        stats.grids = grids.len();
        stats.bands = bands;
        let place = |band: &str| {
            let band = band.replace(' ', "");
            BANDS.iter().position(|b| b.0 == band)
        };
        stats
            .bands
            .sort_by_key(|b| place(&b.0).unwrap_or(BANDS.len()));
        stats.modes = modes;
        stats.countries = countries;
        stats.continents = continents;
        stats.satellites = satellites;
        stats.contests = contests;
        stats.own = own;
        stats.people = people;
        let ends = days.keys().next().zip(days.keys().next_back());
        if let Some((first, last)) = ends {
            let number = |text: &str| text.parse::<usize>().unwrap_or_default();
            let year = |date: &str| number(&date[..4]);
            let month = |date: &str| year(date) * 12 + number(&date[5..7]) - 1;
            let mut years = vec![0; year(last) - year(first) + 1];
            let from = month(first).max(month(last).saturating_sub(23));
            let mut months = vec![0; month(last) - from + 1];
            for (date, count) in &days {
                years[year(date) - year(first)] += count;
                if let Some(place) = month(date).checked_sub(from) {
                    months[place] += count;
                }
            }
            let named = |(i, n): (usize, usize)| ((year(first) + i).to_string(), n);
            stats.years = years.into_iter().enumerate().map(named).collect();
            let named = |(i, n): (usize, usize)| {
                let month = from + i;
                (format!("{}-{:02}", month / 12, month % 12 + 1), n)
            };
            stats.months = months.into_iter().enumerate().map(named).collect();
            stats.days = Some((first.clone(), last.clone()));
        }
        // Of days with the same number the first one.
        let best = days.into_iter().rev().max_by_key(|d| d.1);
        stats.best_day = best;
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(call: &str, date: &str, time: &str, hz: f64, mode: &str) -> Contact {
        let mut c = Contact::default();
        c.set("CALL", call);
        c.set("QSO_DATE", date);
        c.set("TIME_ON", time);
        c.set_frequency(hz);
        c.set_mode(mode);
        c
    }

    #[test]
    fn counts() {
        let mut all = vec![
            contact("Q1ABC", "20241130", "2147", 14.2e6, "USB"),
            contact("Q1ABC", "20261224", "0815", 145.5e6, "FM"),
            contact("Q2XYZ", "20261224", "0830", 7.03e6, "CW"),
            contact("Q3DEF", "20260101", "", 14.074e6, "FT8"),
        ];
        all[1].set("GRIDSQUARE", "JO40ab");
        all[2].set("GRIDSQUARE", "JO40");
        all[2].set("LOTW_QSL_RCVD", "Y");
        let s = Stats::of(&all);
        assert_eq!(
            (s.contacts, s.callsigns, s.confirmed, s.grids),
            (4, 3, 1, 1)
        );
        assert_eq!(s.groups, [1, 2, 1]);
        let bands: Vec<_> = s.bands.iter().map(|b| (b.0.as_str(), b.1)).collect();
        assert_eq!(bands, [("40 m", 1), ("20 m", 2), ("2 m", 1)]);
        assert_eq!(s.people[0], ("Q1ABC".into(), 2));
        let years: Vec<_> = s.years.iter().map(|b| (b.0.as_str(), b.1)).collect();
        assert_eq!(years, [("2024", 1), ("2025", 0), ("2026", 3)]);
        assert_eq!(s.months.len(), 24);
        assert_eq!(s.months[0], ("2025-01".into(), 0));
        assert_eq!(s.months[12], ("2026-01".into(), 1));
        assert_eq!(s.months[23], ("2026-12".into(), 2));
        assert_eq!((s.hours[8], s.hours[21]), (2, 1));
        assert_eq!(s.best_day, Some(("2026-12-24".into(), 2)));
        assert_eq!(s.days, Some(("2024-11-30".into(), "2026-12-24".into())));
        assert!(s.countries.is_empty());
        assert_eq!(Stats::of(&[]), Stats::default());
    }
}
