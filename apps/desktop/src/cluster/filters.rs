// SPDX-License-Identifier: MPL-2.0

//! Named filters of one's own: the list of them, and the one that is being changed.

use perfect_sdr_cluster::order::{self, Titled};
use perfect_sdr_cluster::text::{self, Kept};
use perfect_sdr_cluster::{BANDS, Filter, Pattern, ready};

use super::{ALL, BAND, OWN_FILTERS, RECEIVED, SET};
use crate::station::*;
use crate::themes;

// What is typed while a filter is changed.
pub const TITLE: &str = "Filter name";
pub const FROM: &str = "Filter from MHz";
pub const TO: &str = "Filter to MHz";
pub const TEXT: &str = "Filter text";
pub const PATTERN: &str = "Filter callsigns";
pub const WORDS: &str = "Filter words";
pub const MOST: &str = "Filter most entries";
pub const ZONES: &str = "Filter heard in zones";
pub const WITHOUT: &str = "Filter left out callsigns";
/// What is looked for in the list of countries, and in the list of filters.
pub const COUNTRY: &str = "Find a country";
pub const FIND: &str = "Find a filter";

pub const TYPED: [&str; 11] = [
    TITLE, FROM, TO, TEXT, PATTERN, WORDS, MOST, ZONES, WITHOUT, COUNTRY, FIND,
];

pub const HELP: &[(&str, &str)] = &[
    (
        "Own filters",
        "Filters with a name that you choose yourself. They can also be chosen for an alarm, and a file of them can be given to others.",
    ),
    (TITLE, "The name under which the filter is chosen."),
    (
        FROM,
        "Only spots above this frequency. Empty means no limit.",
    ),
    (TO, "Only spots below this frequency. Empty means no limit."),
    (
        TEXT,
        "A part of the callsign, the country, the comment, the reference or the place.",
    ),
    (
        PATTERN,
        "Only these callsigns, separated with commas. A star stands for anything: Q1* or */P. Between two slashes stands a regular expression: /^Q[1-3]/ means all that begin with Q1, Q2 or Q3.",
    ),
    (
        WORDS,
        "Only spots with one of these words in the comment, separated with commas, such as up, QSL via.",
    ),
    (
        MOST,
        "So many of the newest spots are shown. Empty means all.",
    ),
    (
        ZONES,
        "Only spots from people and receivers in these CQ zones, such as 14, 15, 20.",
    ),
    (
        WITHOUT,
        "These callsigns are left out, as a station and as one that heard it. A star stands for anything.",
    ),
    (COUNTRY, "The name of a country or its prefix."),
    (FIND, "A part of the name."),
    (
        "New for the logbook",
        "Only stations that would be new for your logbook in one of these: ever, on the band or in the kind of mode. Nothing chosen means all stations.",
    ),
];

/// Which of the two lists of countries gets the next one.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Side {
    /// Where the station is.
    #[default]
    There,
    /// Where it was heard.
    Heard,
}

/// The filter that is being changed.
pub struct Draft {
    pub filter: Filter,
    /// Its title before, unless it is a new one.
    pub before: Option<String>,
    pub side: Side,
}

#[derive(Default)]
pub struct Own {
    pub draft: Option<Draft>,
    /// The filter that is deleted with the next press.
    pub sure: Option<String>,
}

/// What came from a file.
pub struct Loaded {
    pub count: usize,
    pub problems: Vec<String>,
}

/// Puts one into a list, or takes it out if it is there.
pub fn flip<T: PartialEq>(list: &mut Vec<T>, one: T) {
    match list.iter().position(|o| *o == one) {
        Some(place) => _ = list.remove(place),
        None => list.push(one),
    }
}

fn parts(text: &str) -> Vec<String> {
    let all = text.split([',', ';']).map(str::trim);
    all.filter(|p| !p.is_empty()).map(Into::into).collect()
}

fn megahertz(text: &str) -> Result<Option<f64>, String> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return Ok(None);
    }
    let number = text.parse::<f64>().ok().filter(|n| n.is_finite());
    let number = number.filter(|n| *n >= 0.0);
    let hz = number.map(|n| (n * 1e6).round());
    hz.map(Some)
        .ok_or(format!("\"{text}\" is no frequency in MHz, such as 14.1"))
}

fn is_ready(title: &str) -> bool {
    let mut ready = ready().into_iter();
    ready.any(|f| f.title.eq_ignore_ascii_case(title))
}

impl Station {
    /// The filters that are used now: what was chosen on the screen with the band, and the named one.
    pub fn filters_now(&self) -> [Filter; 2] {
        let mut quick = self.spot_filter();
        let band = match self.option(BAND) {
            RECEIVED => self.received_band(),
            name => BANDS.iter().position(|b| b.name == name),
        };
        quick.bands = band.into_iter().collect();
        [quick, self.named_filter(self.option(SET))]
    }

    /// The titles of the own filters that fit what is looked for.
    pub fn own_filters(&self) -> Vec<String> {
        let wanted = self.text(FIND).trim().to_lowercase();
        let titles = self.cluster.kept.filters.iter().map(|f| f.title.clone());
        titles
            .filter(|t| t.to_lowercase().contains(&wanted))
            .collect()
    }

    fn filter_place(&self, title: &str) -> Option<usize> {
        let all = &self.cluster.kept.filters;
        all.iter().position(|f| f.title == title)
    }

    fn filters_changed(&mut self) {
        let own = self.cluster.kept.filters.iter();
        OWN_FILTERS.set(own.map(|f| themes::keep(&f.title)).collect());
        self.write_kept();
    }

    pub fn use_spot_filter(&mut self, title: &str) {
        self.set_option(SET, themes::keep(title));
        self.unsaved = true;
    }

    /// Opens a new filter, an own one by its title, or a ready one as the beginning of a new one.
    pub fn begin_filter(&mut self, title: Option<&str>) {
        let own = title.filter(|t| self.filter_place(t).is_some());
        let mut filter = title.map(|t| self.named_filter(t)).unwrap_or_default();
        if own.is_none() {
            filter.title.clear();
        }
        let hz = |hz: Option<f64>| hz.map_or(String::new(), |hz| (hz / 1e6).to_string());
        let zones: Vec<_> = filter.by_cq.iter().map(u8::to_string).collect();
        for (name, text) in [
            (TITLE, filter.title.clone()),
            (FROM, hz(filter.low)),
            (TO, hz(filter.high)),
            (TEXT, filter.text.clone()),
            (PATTERN, filter.call.text().into()),
            (WORDS, filter.words.join(", ")),
            (MOST, filter.most.map_or(String::new(), |m| m.to_string())),
            (ZONES, zones.join(", ")),
            (WITHOUT, filter.without.join(", ")),
            (COUNTRY, String::new()),
        ] {
            self.texts.insert(name, text);
        }
        self.cluster.list.own.sure = None;
        self.cluster.list.own.draft = Some(Draft {
            filter,
            before: own.map(Into::into),
            side: Side::There,
        });
    }

    pub fn leave_filter(&mut self) {
        self.cluster.list.own.draft = None;
        self.editing = None;
    }

    /// Changes something of the filter that is open.
    pub fn draft(&mut self, change: impl FnOnce(&mut Filter)) {
        if let Some(draft) = &mut self.cluster.list.own.draft {
            change(&mut draft.filter);
        }
    }

    /// What is wrong with the typed callsigns, if anything is.
    pub fn pattern_problem(&self) -> Option<String> {
        Pattern::read(self.text(PATTERN)).err()
    }

    /// The filter that is open with everything that was typed.
    fn whole_draft(&self) -> Result<Filter, String> {
        let draft = self.cluster.list.own.draft.as_ref();
        let draft = draft.ok_or("No filter is open")?;
        let title = self.text(TITLE).trim().to_string();
        if title.is_empty() {
            return Err("The filter needs a name".into());
        }
        let own = self.cluster.kept.filters.iter();
        let taken = own
            .filter(|f| Some(&f.title) != draft.before.as_ref())
            .any(|f| f.title.eq_ignore_ascii_case(&title));
        if taken || is_ready(&title) {
            return Err(format!("There is another filter with the name {title}"));
        }
        let (low, high) = (megahertz(self.text(FROM))?, megahertz(self.text(TO))?);
        if low.zip(high).is_some_and(|(low, high)| low > high) {
            return Err("The filter ends below its beginning".into());
        }
        let most = match self.text(MOST).trim() {
            "" => None,
            text => match text.parse::<usize>() {
                Ok(most) if most > 0 => Some(most),
                _ => return Err(format!("\"{text}\" is no number of entries")),
            },
        };
        let zone = |z: String| match z.parse::<u8>() {
            Ok(zone @ 1..=40) => Ok(zone),
            _ => Err(format!("\"{z}\" is no CQ zone from 1 to 40")),
        };
        let by_cq: Result<Vec<u8>, _> = parts(self.text(ZONES)).into_iter().map(zone).collect();
        let without = self.text(WITHOUT).to_uppercase().replace(' ', ",");
        Ok(Filter {
            title,
            low,
            high,
            most,
            by_cq: by_cq?,
            text: self.text(TEXT).trim().into(),
            call: Pattern::read(self.text(PATTERN))?,
            words: parts(self.text(WORDS)),
            without: parts(&without),
            ..draft.filter.clone()
        })
    }

    pub fn save_filter(&mut self) -> Result<(), String> {
        let filter = self.whole_draft()?;
        let before = self.cluster.list.own.draft.take().and_then(|d| d.before);
        self.editing = None;
        self.put_filter(filter, before.as_deref());
        Ok(())
    }

    /// Puts a filter in the place of the one with this title, or behind the others.
    fn put_filter(&mut self, filter: Filter, before: Option<&str>) {
        let title = filter.title.clone();
        match before.and_then(|b| self.filter_place(b)) {
            Some(place) => self.cluster.kept.filters[place] = filter,
            None => _ = order::add(&mut self.cluster.kept.filters, filter),
        }
        // What was chosen or belongs to an alarm goes on under the new name.
        if let Some(before) = before.filter(|b| *b != title) {
            for rule in &mut self.cluster.kept.rules {
                if rule.filter == before {
                    rule.filter = title.clone();
                }
            }
            if self.option(SET) == before {
                self.use_spot_filter(&title);
            }
        }
        self.filters_changed();
    }

    pub fn copy_filter(&mut self, title: &str) {
        let place = self.filter_place(title);
        if place.is_some_and(|p| order::copy(&mut self.cluster.kept.filters, p).is_some()) {
            self.filters_changed();
        }
    }

    pub fn move_filter(&mut self, title: &str, back: bool) {
        let Some(place) = self.filter_place(title) else {
            return;
        };
        let all = &mut self.cluster.kept.filters;
        match back {
            true => order::up(all, place),
            false => order::down(all, place),
        };
        self.filters_changed();
    }

    /// Deletes a filter with the second press.
    pub fn press_delete_filter(&mut self, title: &str) {
        if self.cluster.list.own.sure.as_deref() != Some(title) {
            self.cluster.list.own.sure = Some(title.into());
            return;
        }
        self.cluster.list.own.sure = None;
        let done = self.delete_filter(title);
        self.or_say(done);
    }

    pub fn delete_filter(&mut self, title: &str) -> Result<(), String> {
        let place = self.filter_place(title);
        let place = place.ok_or(format!("There is no own filter {title}"))?;
        let rule = self.cluster.kept.rules.iter().find(|r| r.filter == title);
        if let Some(rule) = rule {
            // It would never ring again, and nobody would know why.
            return Err(format!("The alarm {} needs this filter", rule.title));
        }
        order::remove(&mut self.cluster.kept.filters, place);
        if self.option(SET) == title {
            self.use_spot_filter(ALL);
        }
        self.filters_changed();
        Ok(())
    }

    /// The own filters as a file for others.
    pub fn filters_as_text(&self) -> String {
        text::write(&Kept {
            filters: self.cluster.kept.filters.clone(),
            ..Kept::default()
        })
    }

    /// Adds the filters of a file. One with the same name gets a number.
    pub fn load_filters(&mut self, text: &str) -> Loaded {
        let (kept, problems) = text::read(text);
        let count = kept.filters.len();
        for mut filter in kept.filters {
            if is_ready(&filter.title) {
                let title = format!("{} 2", filter.title);
                filter.set_title(title);
            }
            order::add(&mut self.cluster.kept.filters, filter);
        }
        if count > 0 {
            self.filters_changed();
        }
        Loaded { count, problems }
    }

    /// Puts filters from another program in the place of those with the same names.
    pub fn replace_filters(&mut self, text: &str) -> Result<usize, String> {
        let (kept, problems) = text::read(text);
        if !problems.is_empty() {
            return Err(problems.join(". "));
        }
        let count = kept.filters.len();
        if count == 0 {
            return Err("There is no filter in this text".into());
        }
        if let Some(ready) = kept.filters.iter().find(|f| is_ready(&f.title)) {
            return Err(format!("{} is a ready filter", ready.title));
        }
        for filter in kept.filters {
            let title = filter.title.clone();
            self.put_filter(filter, Some(&title));
        }
        Ok(count)
    }

    /// Countries that fit what is typed, as prefix and name. Without letters there are none, they would be too many.
    pub fn countries_found(&self) -> Vec<(String, String)> {
        /// So many have room.
        const FOUND: usize = 12;
        let wanted = self.text(COUNTRY).trim().to_lowercase();
        if wanted.is_empty() {
            return Vec::new();
        }
        let countries = self.countries();
        let all = countries.entities().iter();
        let mut found: Vec<(bool, String, String)> = all
            .filter_map(|e| {
                let name = crate::words::t(e.name.clone()).to_lowercase();
                let same = e.prefix.to_lowercase() == wanted;
                let fits =
                    same || name.contains(&wanted) || e.name.to_lowercase().contains(&wanted);
                fits.then(|| (!same, e.name.clone(), e.prefix.clone()))
            })
            .collect();
        found.sort();
        found.truncate(FOUND);
        found.into_iter().map(|(_, name, p)| (p, name)).collect()
    }

    /// The name of the country with a main prefix.
    pub fn country_behind(&self, prefix: &str) -> String {
        let countries = self.countries();
        let found = countries.entities().iter().find(|e| e.prefix == prefix);
        found.map_or(prefix.into(), |e| e.name.clone())
    }

    /// What a filter lets through, in one line.
    pub fn filter_words(&self, title: &str) -> String {
        let f = self.named_filter(title);
        let mut all: Vec<String> = Vec::new();
        all.extend(f.bands.iter().map(|b| BANDS[*b].name.to_string()));
        let mhz = |hz: f64| (hz / 1e6).to_string();
        match (f.low, f.high) {
            (Some(low), Some(high)) => all.push(format!("{} to {} MHz", mhz(low), mhz(high))),
            (Some(low), None) => all.push(format!("from {} MHz", mhz(low))),
            (None, Some(high)) => all.push(format!("to {} MHz", mhz(high))),
            _ => {}
        }
        all.extend(f.kinds.iter().map(|k| k.label().to_string()));
        all.extend(f.programs.iter().map(|p| p.label().to_string()));
        all.extend(f.sources.iter().map(|s| s.label().to_string()));
        all.extend(f.continents);
        all.extend(f.countries);
        all.extend(Some(f.call.text().to_string()).filter(|t| !t.is_empty()));
        all.extend(Some(f.text).filter(|t| !t.is_empty()));
        all.extend(f.words);
        if !f.wants.is_empty() || f.not_worked_here {
            all.push("New for the logbook".into());
        }
        let all: Vec<_> = all.into_iter().map(|w| crate::words::t(w)).collect();
        all.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_frequency() {
        assert_eq!(megahertz(" "), Ok(None));
        assert_eq!(megahertz("14,1"), Ok(Some(14.1e6)));
        for wrong in ["x", "-1", "nan", "inf"] {
            assert!(megahertz(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn something_goes_in_and_out() {
        let mut all = vec![1, 2];
        flip(&mut all, 3);
        flip(&mut all, 1);
        assert_eq!(all, [2, 3]);
        assert_eq!(parts(" up, QSL via ;,"), ["up", "QSL via"]);
    }

    #[test]
    fn a_ready_name_is_taken() {
        assert!(is_ready("all") && !is_ready("Mine"));
    }
}
