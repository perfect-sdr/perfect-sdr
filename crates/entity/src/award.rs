// SPDX-License-Identifier: MPL-2.0

//! Awards, which are files, and what a logbook has of them. `awards/README.md` explains the files.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use toml::{Table, Value};

use crate::country::Countries;
use crate::lists::{Known, List};
use crate::qso::{BANDS, Class, Kind, MODES, Proof, Proofs, Qso, SATELLITE, band_name};
use crate::worked::Status;

/// Which contacts through satellites count.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Satellites {
    Yes,
    No,
    Only,
}

#[derive(Clone, Debug)]
pub struct Award {
    /// The name of its file.
    pub id: String,
    pub name: String,
    pub short: String,
    pub about: String,
    /// Where the rules are.
    pub link: String,
    pub counts: Kind,
    /// How many are needed; without it the award is only a collection.
    pub need: Option<usize>,
    /// Higher classes, from low to high.
    pub levels: Vec<usize>,
    /// Counts each thing once on every band.
    pub per_band: bool,
    /// Needs so many on every one of its bands.
    pub each_band: bool,
    /// An award for each band, with its own number.
    pub band_need: Vec<(&'static str, usize)>,
    /// Only these, or all.
    pub bands: Vec<&'static str>,
    pub modes: Vec<Class>,
    /// Only stations in these DXCC entities.
    pub within: Vec<u16>,
    pub satellites: Satellites,
    /// What counts as confirmed. None if no confirmation is needed.
    pub confirm: Vec<Proof>,
    /// Begins the names of its credits in ADIF.
    pub credit: String,
    /// First day, as 19451115.
    pub since: String,
    /// So many contacts are needed for each thing, on one day if `per_day`.
    pub contacts: usize,
    pub per_day: bool,
    /// Counts the points in the list instead of the things.
    pub points: bool,
    /// Everything that can be collected, if that is known, with names.
    pub items: Vec<(String, String)>,
    /// Things that count as another one.
    pub same: BTreeMap<String, String>,
    /// Where the names are.
    pub list: Option<List>,
}

/// Which part of the logbook is looked at.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Filter {
    pub band: Option<&'static str>,
    pub class: Option<Class>,
    /// A single one of [`MODES`].
    pub mode: Option<&'static str>,
    /// The first and the last day, as 20260101; 0 is open.
    pub from: u32,
    pub to: u32,
    /// What counts as confirmed, instead of what the award says.
    pub proofs: Option<Proofs>,
    /// Leaves out countries that were deleted from the DXCC list.
    pub current_only: bool,
}

/// Where a thing stands with the sponsor of an award. The later is the better.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub enum Stage {
    /// Worked at most, so nothing can be sent in.
    #[default]
    Worked,
    /// Confirmed, and nobody asked for the credit.
    NotSubmitted,
    Submitted,
    Granted,
}

impl Stage {
    pub const ALL: [Stage; 4] = [
        Stage::Worked,
        Stage::NotSubmitted,
        Stage::Submitted,
        Stage::Granted,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Stage::Worked => "Worked",
            Stage::NotSubmitted => "Not submitted",
            Stage::Submitted => "Submitted",
            Stage::Granted => "Granted",
        }
    }
}

/// How it stands with one thing on one band.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub status: Status,
    pub stage: Stage,
    /// The id of the best contact.
    pub contact: String,
    /// Those of the first and the last one by date.
    pub oldest: String,
    pub newest: String,
    /// All of them, the oldest first.
    pub contacts: Vec<String>,
}

/// The numbers of an award or of a part of it. `confirmed` is the sum of the last three.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub worked: usize,
    pub confirmed: usize,
    /// Worked, and not confirmed.
    pub need_qsl: usize,
    /// Not worked, or None if nobody knows all there is.
    pub missing: Option<usize>,
    pub not_submitted: usize,
    pub submitted: usize,
    pub granted: usize,
}

/// A line in the table of totals.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    /// Counts what is behind the line.
    pub filter: Filter,
    pub totals: Totals,
    /// The next number to reach.
    pub need: Option<usize>,
}

/// A number that has to be reached.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    /// A band, or empty for the whole award.
    pub band: &'static str,
    pub worked: usize,
    pub confirmed: usize,
    /// The next number to reach, or the last one.
    pub need: Option<usize>,
}

impl Score {
    /// From 0 to 1.
    pub fn part(&self) -> f32 {
        let need = self.need.unwrap_or(self.confirmed).max(1);
        (self.confirmed as f32 / need as f32).min(1.0)
    }

    pub fn is_done(&self) -> bool {
        self.need.is_some_and(|n| self.confirmed >= n)
    }
}

/// What a logbook has of an award.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    /// Each thing that was worked, with its bands.
    pub items: BTreeMap<String, BTreeMap<&'static str, Cell>>,
    /// The bands that are in it, from long to short waves.
    pub bands: Vec<&'static str>,
    /// The first is the one that says most about the award. There are more if it has several bands to reach.
    pub scores: Vec<Score>,
    /// Keys of what is known and not worked.
    pub missing: Vec<String>,
    totals: Totals,
}

impl Tally {
    /// The numbers of a line of the table. An award that counts each band by itself counts cells.
    pub fn totals(&self) -> Totals {
        self.totals
    }

    /// The best stage of a thing on any band.
    pub fn stage(&self, key: &str) -> Stage {
        let cells = self.items.get(key).into_iter().flat_map(BTreeMap::values);
        cells.map(|c| c.stage).max().unwrap_or_default()
    }

    pub fn status(&self, key: &str) -> Status {
        let cells = self.items.get(key).into_iter().flat_map(BTreeMap::values);
        cells.map(|c| c.status).max().unwrap_or_default()
    }

    /// The first class was reached.
    pub fn is_done(&self, award: &Award) -> bool {
        match award.need {
            _ if award.each_band => {
                !self.scores.is_empty() && self.scores.iter().all(Score::is_done)
            }
            _ if !award.band_need.is_empty() => self.scores.iter().any(Score::is_done),
            Some(need) => self.scores.first().is_some_and(|s| s.confirmed >= need),
            None => false,
        }
    }
}

/// The awards that come with the app.
pub fn built_in() -> Vec<Award> {
    let read = |(id, text): (&str, &str)| match Award::read(id, text) {
        Ok(award) => award,
        Err(e) => unreachable!("{id}: {e}"),
    };
    FILES.iter().copied().map(read).collect()
}

/// The file of an award that comes with the app, to make another one of it.
pub fn built_in_text(id: &str) -> Option<&'static str> {
    FILES.iter().find(|f| f.0 == id).map(|f| f.1)
}

macro_rules! files {
    ($($name:literal),* $(,)?) => {
        /// In the order in which they are shown.
        const FILES: &[(&str, &str)] = &[$(($name, include_str!(concat!("../awards/", $name, ".toml")))),*];
    };
}
files![
    "dxcc",
    "dxcc-challenge",
    "5bdxcc",
    "was",
    "5bwas",
    "wac",
    "waz",
    "wituz",
    "wae",
    "wpx",
    "vucc",
    "grids",
    "dld",
    "iota",
    "pota-hunter",
    "pota-activator",
    "sota-chaser",
    "sota-activator",
    "wwff-hunter",
    "wwff-activator",
    "usa-ca",
    "canadaward",
    "waja",
    "waip",
    "rda",
];

/// The names that a file can have.
const NAMES: [&str; 24] = [
    "name",
    "short",
    "about",
    "link",
    "counts",
    "need",
    "levels",
    "per_band",
    "each_band",
    "band_need",
    "bands",
    "modes",
    "within",
    "satellites",
    "confirm",
    "credit",
    "since",
    "contacts",
    "per_day",
    "points",
    "items",
    "numbers",
    "same",
    "list",
];

impl Award {
    /// Reads a file.
    pub fn read(id: &str, text: &str) -> Result<Self, String> {
        let all: Table = text
            .parse()
            .map_err(|e: toml::de::Error| e.message().to_string())?;
        if let Some(name) = all.keys().find(|k| !NAMES.contains(&k.as_str())) {
            return Err(format!(
                "There is no \"{name}\" in an award. Possible: {}",
                NAMES.join(", ")
            ));
        }
        let wrong = |name: &str, kind: &str| format!("{name} must be {kind}");
        let words = |name: &str| match all.get(name) {
            None => Ok(String::new()),
            Some(Value::String(t)) => Ok(t.trim().to_string()),
            Some(_) => Err(wrong(name, "text")),
        };
        let needed = |name: &str| match words(name)? {
            t if t.is_empty() => Err(format!("{name} is missing")),
            t => Ok(t),
        };
        let truth = |name: &str| match all.get(name) {
            None => Ok(false),
            Some(Value::Boolean(b)) => Ok(*b),
            Some(_) => Err(wrong(name, "true or false")),
        };
        let count = |name: &str, value: &Value| {
            let number = value.as_integer().and_then(|n| usize::try_from(n).ok());
            number
                .filter(|n| *n > 0)
                .ok_or(wrong(name, "a number above 0"))
        };
        let number = |name: &str| all.get(name).map(|v| count(name, v)).transpose();
        let list = |name: &str| match all.get(name) {
            None => Ok(Vec::new()),
            Some(Value::Array(a)) => Ok(a.clone()),
            Some(_) => Err(wrong(name, "a list")),
        };
        let texts = |name: &str| {
            let text = |v: Value| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or(wrong(name, "a list of texts"))
            };
            list(name)?
                .into_iter()
                .map(text)
                .collect::<Result<Vec<_>, _>>()
        };
        let pairs = |name: &str| match all.get(name) {
            None => Ok(Vec::new()),
            Some(Value::Table(t)) => Ok(t
                .iter()
                .map(|(k, v)| (k.to_uppercase(), v.clone()))
                .collect()),
            Some(_) => Err(wrong(name, "a table")),
        };
        let band = |t: &str| band_name(t).ok_or(format!("There is no band \"{t}\""));
        let named = |pairs: Vec<(String, Value)>, name: &str| {
            let text = |(k, v): (String, Value)| Some((k, v.as_str()?.to_string()));
            let all: Option<Vec<_>> = pairs.into_iter().map(text).collect();
            all.ok_or(wrong(name, "a table of texts"))
        };

        let counts = needed("counts")?;
        let counts = Kind::named(&counts)
            .ok_or_else(|| format!("counts cannot be \"{counts}\". Possible: {}", Kind::names()))?;
        let modes = texts("modes")?;
        let modes = modes
            .iter()
            .map(|m| Class::named(m).ok_or("modes can be Phone, CW and Digital"));
        let proof = |t: &String| {
            let proof = Proof::ALL
                .into_iter()
                .find(|p| p.label().eq_ignore_ascii_case(t));
            proof.ok_or("confirm can have card, LoTW, eQSL and DCL")
        };
        let within = list("within")?.into_iter();
        let within = within.map(|v| v.as_integer().and_then(|n| u16::try_from(n).ok()));
        let within: Option<Vec<u16>> = within.collect();
        let mut items = named(pairs("items")?, "items")?;
        items.sort();
        if let Some(last) = number("numbers")? {
            items.extend((1..=last.min(1000)).map(|n| (n.to_string(), String::new())));
        }
        let levels = list("levels")?;
        let mut levels = levels
            .iter()
            .map(|v| count("levels", v))
            .collect::<Result<Vec<_>, _>>()?;
        levels.sort_unstable();
        let since = words("since")?.replace('-', "");
        if !since.is_empty() && (since.len() != 8 || since.bytes().any(|b| !b.is_ascii_digit())) {
            return Err(wrong("since", "a date such as 1945-11-15"));
        }
        let mut band_need = Vec::new();
        for (name, value) in pairs("band_need")? {
            band_need.push((band(&name)?, count("band_need", &value)?));
        }
        band_need.sort_by_key(|b| place(b.0));
        let source = words("list")?;
        let award = Self {
            id: id.into(),
            name: needed("name")?,
            short: needed("short")?,
            about: words("about")?,
            link: words("link")?,
            counts,
            need: number("need")?,
            levels,
            per_band: truth("per_band")?,
            each_band: truth("each_band")?,
            band_need,
            bands: texts("bands")?
                .iter()
                .map(|t| band(t))
                .collect::<Result<_, _>>()?,
            modes: modes.collect::<Result<_, _>>()?,
            within: within.ok_or(wrong("within", "a list of DXCC numbers"))?,
            satellites: match words("satellites")?.as_str() {
                "" | "yes" => Satellites::Yes,
                "no" => Satellites::No,
                "only" => Satellites::Only,
                _ => return Err(wrong("satellites", "yes, no or only")),
            },
            confirm: texts("confirm")?
                .iter()
                .map(proof)
                .collect::<Result<_, _>>()?,
            credit: words("credit")?.to_uppercase(),
            since,
            contacts: number("contacts")?.unwrap_or(1),
            per_day: truth("per_day")?,
            points: truth("points")?,
            items,
            same: named(pairs("same")?, "same")?.into_iter().collect(),
            list: match source.is_empty() {
                true => None,
                false => Some(List::named(&source).ok_or("list can be IOTA, POTA, SOTA or WWFF")?),
            },
        };
        if award.each_band && (award.bands.is_empty() || award.need.is_none()) {
            return Err("With each_band there must be bands and need".into());
        }
        if award.points && award.list.is_none() {
            return Err("Points come from a list, so list must be there".into());
        }
        if award.link.contains(char::is_whitespace)
            || !award.link.is_empty() && !award.link.starts_with("https://")
        {
            return Err(wrong("link", "an address with https://"));
        }
        Ok(award)
    }

    /// Whether a contact can count at all.
    fn takes(&self, q: &Qso, filter: Filter) -> bool {
        let satellite = q.band == Some(SATELLITE);
        let fits = match self.satellites {
            Satellites::Yes => true,
            Satellites::No => !satellite,
            Satellites::Only => satellite,
        };
        let band = |b: &'static str| q.band == Some(b);
        let of_band = self.band_need.is_empty() || self.band_need.iter().any(|b| band(b.0));
        fits && !q.relayed
            && of_band
            && (self.bands.is_empty() || self.bands.iter().any(|b| band(b)))
            && (self.modes.is_empty() || q.class.is_some_and(|c| self.modes.contains(&c)))
            && (self.within.is_empty() || q.entity.is_some_and(|e| self.within.contains(&e)))
            && q.day() >= self.since.as_str()
            && filter.band.is_none_or(band)
            && filter.class.is_none_or(|c| q.class == Some(c))
            && filter.mode.is_none_or(|m| q.mode == Some(m))
            && q.date >= filter.from
            && (filter.to == 0 || q.date <= filter.to)
    }

    fn is_confirmed(&self, q: &Qso, filter: &Filter) -> bool {
        if let Some(proofs) = filter.proofs {
            return q.has_any(proofs);
        }
        self.confirm.is_empty()
            || self.confirm.iter().any(|p| q.has(*p))
            || !self.credit.is_empty() && q.has_credit(&self.credit)
    }

    /// Whether each thing counts again on each band.
    fn counts_cells(&self) -> bool {
        self.per_band || self.each_band || !self.band_need.is_empty()
    }

    /// The names that ADIF has for the credits of a contact in this part of the award.
    pub fn credits(&self, q: &Qso, row: &Filter) -> Vec<String> {
        if self.credit.is_empty() {
            return Vec::new();
        }
        let end = match row {
            _ if row.band.is_some() || self.counts_cells() => match q.band {
                Some(SATELLITE) => "_SATELLITE",
                _ => "_BAND",
            },
            _ if row.class.is_some() || row.mode.is_some() => "_MODE",
            _ => "",
        };
        vec![format!("{}{end}", self.credit)]
    }

    /// In which stage a confirmed contact is.
    fn stage_of(&self, q: &Qso, filter: &Filter) -> Stage {
        let credits = self.credits(q, filter);
        let has = |field: &str| credits.iter().any(|c| q.names_credit(field, c));
        if has("CREDIT_GRANTED") {
            Stage::Granted
        } else if has("CREDIT_SUBMITTED") {
            Stage::Submitted
        } else {
            Stage::NotSubmitted
        }
    }

    /// All lines of the table of totals: everything, the kinds of modes, single modes, and the bands.
    pub fn rows(
        &self,
        log: &[Qso],
        base: Filter,
        countries: &Countries,
        list: Option<&BTreeMap<String, Known>>,
    ) -> Vec<Row> {
        let row = |label: &str, filter: Filter| {
            let tally = self.count(log, filter, countries, list);
            Row {
                label: label.into(),
                filter,
                totals: tally.totals(),
                need: tally.scores.first().and_then(|s| s.need),
            }
        };
        let mut all = vec![row("Mixed", base)];
        if base.class.is_none() && base.mode.is_none() {
            for class in Class::ALL {
                let filter = Filter {
                    class: Some(class),
                    ..base
                };
                all.push(row(class.label(), filter));
            }
            for mode in MODES.into_iter().filter(|m| *m != "CW") {
                let filter = Filter {
                    mode: Some(mode),
                    ..base
                };
                let row = row(mode, filter);
                if row.totals.worked > 0 {
                    all.push(row);
                }
            }
        }
        if base.band.is_none() {
            for band in BANDS.into_iter().chain([SATELLITE]) {
                let filter = Filter {
                    band: Some(band),
                    ..base
                };
                let row = row(band, filter);
                if row.totals.worked > 0 {
                    all.push(row);
                }
            }
        }
        all
    }

    /// Everything that can be collected, as far as it is known.
    fn universe(&self, countries: &Countries) -> Vec<String> {
        match self.counts {
            _ if !self.items.is_empty() => self.items.iter().map(|i| i.0.clone()).collect(),
            Kind::Entity => {
                let all = countries.entities().iter().map(|e| e.number);
                let all = all.filter(|n| self.within.is_empty() || self.within.contains(n));
                all.map(|n| n.to_string()).collect()
            }
            Kind::European => {
                let all = countries.entities().iter().chain(countries.parts());
                all.filter(|e| e.continent == "EU" || e.prefix == "IG9")
                    .map(|e| e.prefix.clone())
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// The name of a thing, if there is a better one than its key.
    pub fn name_of(
        &self,
        key: &str,
        countries: &Countries,
        list: Option<&BTreeMap<String, Known>>,
    ) -> String {
        if let Some(item) = self.items.iter().find(|i| i.0 == key) {
            return item.1.clone();
        }
        match self.counts {
            Kind::Entity => {
                let entity = key.parse().ok().and_then(|n| countries.entity(n));
                entity.map_or(format!("Deleted country {key}"), |e| e.name.clone())
            }
            Kind::European => {
                let mut all = countries.parts().iter().chain(countries.entities());
                all.find(|e| e.prefix == key)
                    .map_or(String::new(), |e| e.name.clone())
            }
            _ => list
                .and_then(|l| l.get(key))
                .map_or(String::new(), |k| k.name.clone()),
        }
    }

    /// Counts what a logbook has. `list` is that of [`Award::list`], if the person has loaded it.
    pub fn count<'a>(
        &self,
        log: impl IntoIterator<Item = &'a Qso>,
        filter: Filter,
        countries: &Countries,
        list: Option<&BTreeMap<String, Known>>,
    ) -> Tally {
        let universe = self.universe(countries);
        let closed: Option<HashSet<&str>> =
            (!self.items.is_empty()).then(|| universe.iter().map(String::as_str).collect());
        // Contacts of each thing, by band.
        let mut found: BTreeMap<String, Vec<(&Qso, bool)>> = BTreeMap::new();
        for q in log.into_iter().filter(|q| self.takes(q, filter)) {
            for key in q.keys(self.counts) {
                let key = self.same.get(&key).cloned().unwrap_or(key);
                let is_entity = filter.current_only && self.counts == Kind::Entity;
                if is_entity && key.parse().is_ok_and(|n| countries.entity(n).is_none()) {
                    continue;
                }
                // A state that does not exist is a mistake in the logbook.
                if closed.as_ref().is_none_or(|c| c.contains(key.as_str())) {
                    found
                        .entry(key)
                        .or_default()
                        .push((q, self.is_confirmed(q, &filter)));
                }
            }
        }
        if self.contacts > 1 {
            // Somebody who is called twice on a band on one day counts once.
            found.retain(|_, all| {
                let mut days: BTreeMap<&str, HashSet<_>> = BTreeMap::new();
                for (q, _) in all {
                    let day = if self.per_day { q.day() } else { "" };
                    let of_day = if self.per_day { "" } else { q.day() };
                    let one = (
                        q.contact.get("CALL").to_uppercase(),
                        q.band,
                        q.class,
                        of_day,
                    );
                    days.entry(day).or_default().insert(one);
                }
                days.values().any(|d| d.len() >= self.contacts)
            });
        }
        let mut tally = Tally::default();
        let (mut worked_points, mut confirmed_points) = (0, 0);
        for (key, mut all) in found {
            all.sort_by_key(|(q, _)| q.at);
            if self.points {
                let worth = list
                    .and_then(|l| l.get(&key))
                    .map_or(0, |k| k.points as usize);
                let days = |confirmed: bool| {
                    let of = all.iter().filter(|(_, c)| *c || !confirmed);
                    of.map(|(q, _)| q.day()).collect::<BTreeSet<_>>().len()
                };
                worked_points += worth * days(false);
                confirmed_points += worth * days(true);
            }
            let cells = tally.items.entry(key).or_default();
            for (q, confirmed) in all {
                let (status, stage) = if confirmed {
                    (Status::Confirmed, self.stage_of(q, &filter))
                } else {
                    (Status::Worked, Stage::Worked)
                };
                let cell: &mut Cell = cells.entry(q.band.unwrap_or("")).or_default();
                if (status, stage) > (cell.status, cell.stage) {
                    (cell.status, cell.stage) = (status, stage);
                    cell.contact = q.id.clone();
                }
                if cell.contacts.is_empty() {
                    cell.oldest = q.id.clone();
                }
                cell.newest = q.id.clone();
                cell.contacts.push(q.id.clone());
            }
        }
        let bands: BTreeSet<usize> = tally
            .items
            .values()
            .flat_map(|c| c.keys())
            .map(|b| place(b))
            .collect();
        let name = |i: usize| {
            BANDS
                .get(i)
                .copied()
                .or((i == BANDS.len()).then_some(SATELLITE))
        };
        tally.bands = bands.into_iter().filter_map(name).collect();
        let all_there_is = universe.len();
        tally.missing = universe
            .into_iter()
            .filter(|k| !tally.items.contains_key(k))
            .collect();

        let on_band = |band: &'static str, need: usize| {
            let cells = tally.items.values().filter_map(|c| c.get(band));
            Score {
                band,
                worked: cells.clone().count(),
                confirmed: cells.filter(|c| c.status == Status::Confirmed).count(),
                need: Some(need),
            }
        };
        let seen = |band: &&&str| filter.band.is_none_or(|b| b == **band);
        tally.scores = if self.each_band {
            let need = self.need.unwrap_or(1);
            self.bands
                .iter()
                .filter(seen)
                .map(|b| on_band(b, need))
                .collect()
        } else if !self.band_need.is_empty() {
            let all = self.band_need.iter().filter(|b| seen(&&b.0));
            let mut all: Vec<Score> = all.map(|(b, need)| on_band(b, *need)).collect();
            // The one that is closest says most.
            all.sort_by(|a, b| b.part().total_cmp(&a.part()));
            all
        } else {
            let status =
                |c: &BTreeMap<_, Cell>| c.values().map(|c| c.status).max().unwrap_or_default();
            let (worked, confirmed) = if self.points {
                (worked_points, confirmed_points)
            } else if self.per_band {
                let cells = tally
                    .items
                    .values()
                    .flat_map(BTreeMap::iter)
                    .filter(|c| !c.0.is_empty());
                let confirmed = cells.clone().filter(|c| c.1.status == Status::Confirmed);
                (cells.count(), confirmed.count())
            } else {
                let confirmed = tally
                    .items
                    .values()
                    .filter(|c| status(c) == Status::Confirmed);
                (tally.items.len(), confirmed.count())
            };
            let steps = self.need.iter().chain(&self.levels);
            let need = steps
                .clone()
                .find(|n| **n > confirmed)
                .or(steps.last())
                .copied();
            vec![Score {
                band: "",
                worked,
                confirmed,
                need,
            }]
        };
        let best = |cells: &BTreeMap<&str, Cell>| cells.values().map(|c| c.stage).max();
        let stages: Vec<Stage> = if self.counts_cells() {
            let cells = tally.items.values().flat_map(BTreeMap::iter);
            cells
                .filter(|c| !c.0.is_empty())
                .map(|c| c.1.stage)
                .collect()
        } else {
            tally.items.values().filter_map(best).collect()
        };
        let of = |stage| stages.iter().filter(|s| **s == stage).count();
        tally.totals = Totals {
            worked: stages.len(),
            confirmed: stages.len() - of(Stage::Worked),
            need_qsl: of(Stage::Worked),
            missing: (all_there_is > 0).then_some(tally.missing.len()),
            not_submitted: of(Stage::NotSubmitted),
            submitted: of(Stage::Submitted),
            granted: of(Stage::Granted),
        };
        tally
    }
}

/// The position of a band, with satellites behind the others.
fn place(band: &str) -> usize {
    match BANDS.iter().position(|b| *b == band) {
        Some(at) => at,
        None if band == SATELLITE => BANDS.len(),
        None => usize::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qso::test::qso;

    fn award(id: &str) -> Award {
        built_in().into_iter().find(|a| a.id == id).unwrap()
    }

    fn count(id: &str, log: &[&str]) -> Tally {
        let log: Vec<Qso> = log.iter().map(|t| qso(t)).collect();
        award(id).count(&log, Filter::default(), &Countries::default(), None)
    }

    /// Worked and confirmed.
    fn first(tally: &Tally) -> (usize, usize) {
        (tally.scores[0].worked, tally.scores[0].confirmed)
    }

    #[test]
    fn all_files_can_be_read() {
        let all = built_in();
        assert_eq!(all.len(), FILES.len());
        let mut names: Vec<&str> = all.iter().map(|a| a.short.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len());
        for a in &all {
            assert!(!a.about.is_empty() && !a.link.is_empty(), "{}", a.id);
            assert!(!a.about.contains(['\n', '\u{2014}']), "{}", a.id);
        }
        // Nobody forgot to put one into the list.
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/awards");
        let files = std::fs::read_dir(folder).unwrap().flatten();
        let files = files.filter(|f| f.path().extension().is_some_and(|e| e == "toml"));
        assert_eq!(files.count(), all.len());
    }

    #[test]
    fn counts_countries() {
        let tally = count(
            "dxcc",
            &[
                "CALL=DL1ABC BAND=20m MODE=SSB QSO_DATE=20260101 QSL_RCVD=Y",
                "CALL=DL2ABC BAND=40m MODE=CW QSO_DATE=20260101 EQSL_QSL_RCVD=Y",
                "CALL=OE1ABC BAND=40m MODE=CW QSO_DATE=20260101 EQSL_QSL_RCVD=Y",
                "CALL=F1ABC BAND=40m MODE=CW QSO_DATE=20260101 CREDIT_GRANTED=DXCC_BAND:card",
                "CALL=G1ABC BAND=2m MODE=FM QSO_DATE=20260101 PROP_MODE=ECH QSL_RCVD=Y",
                "CALL=I1ABC BAND=20m MODE=CW QSO_DATE=19400101 QSL_RCVD=Y",
            ],
        );
        assert_eq!(first(&tally), (3, 2));
        assert_eq!(tally.scores[0].need, Some(100));
        assert_eq!(tally.missing.len(), 337);
        assert_eq!(tally.bands, ["40 m", "20 m"]);
        assert_eq!(tally.items["230"]["40 m"].status, Status::Worked);
        assert_eq!(
            (tally.status("230"), tally.status("206")),
            (Status::Confirmed, Status::Worked)
        );
        assert_eq!(tally.status("1"), Status::New);
    }

    #[test]
    fn looks_only_at_a_band_or_a_mode() {
        let log = [
            qso("CALL=DL1ABC BAND=20m MODE=SSB QSO_DATE=20260101"),
            qso("CALL=OE1ABC BAND=40m MODE=CW QSO_DATE=20260101"),
        ];
        let countries = Countries::default();
        let items = |band, class| {
            let tally = award("dxcc").count(
                &log,
                Filter {
                    band,
                    class,
                    ..Default::default()
                },
                &countries,
                None,
            );
            tally.items.into_keys().collect::<Vec<_>>()
        };
        assert_eq!(items(Some("20 m"), None), ["230"]);
        assert_eq!(items(None, Some(Class::Cw)), ["206"]);
        assert!(items(Some("20 m"), Some(Class::Cw)).is_empty());
    }

    #[test]
    fn a_contact_is_in_one_stage() {
        let log = [
            qso("CALL=DL1ABC BAND=20m MODE=SSB QSO_DATE=20260103 LOTW_QSL_RCVD=Y"),
            qso(
                "CALL=DL2ABC BAND=20m MODE=CW QSO_DATE=20260101 QSL_RCVD=Y CREDIT_SUBMITTED=DXCC:lotw&card",
            ),
            qso(
                "CALL=F1ABC BAND=20m MODE=FT8 QSO_DATE=20260102 CREDIT_GRANTED=DXCC:lotw,DXCC_BAND",
            ),
            qso("CALL=G1ABC BAND=40m MODE=USB QSO_DATE=20260102 EQSL_QSL_RCVD=Y"),
        ];
        let (award, countries) = (award("dxcc"), Countries::default());
        let rows = award.rows(&log, Filter::default(), &countries, None);
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Mixed", "Phone", "CW", "Digital", "SSB", "FT8", "40 m", "20 m"
            ]
        );
        let t = rows[0].totals;
        assert_eq!((t.worked, t.confirmed, t.need_qsl), (3, 2, 1));
        assert_eq!((t.not_submitted, t.submitted, t.granted), (0, 1, 1));
        assert_eq!(t.missing, Some(337));
        // Asked for the country, not for the band.
        let t = rows[7].totals;
        assert_eq!((t.not_submitted, t.submitted, t.granted), (1, 0, 1));
        let tally = award.count(&log, Filter::default(), &countries, None);
        assert_eq!(tally.stage("230"), Stage::Submitted);
        let cell = &tally.items["230"]["20 m"];
        assert!(cell.oldest.contains("DL2ABC") && cell.newest.contains("DL1ABC"));
        assert_eq!((cell.contacts.len(), &cell.contact), (2, &cell.oldest));
        let only = |filter| award.count(&log, filter, &countries, None).totals();
        let days = Filter {
            from: 20260102,
            to: 20260102,
            ..Default::default()
        };
        assert_eq!(only(days).worked, 2);
        let eqsl = Filter {
            proofs: Some(Proofs::of(&[Proof::Eqsl])),
            ..Default::default()
        };
        assert_eq!(only(eqsl).confirmed, 1);
    }

    #[test]
    fn counts_states_and_no_mistakes() {
        let tally = count(
            "was",
            &[
                "CALL=W1AW STATE=ct BAND=20m QSO_DATE=20260101 LOTW_QSL_RCVD=Y",
                "CALL=W3ABC STATE=DC BAND=20m QSO_DATE=20260101",
                "CALL=W3ABD STATE=MD BAND=20m QSO_DATE=20260101",
                "CALL=KL7ABC STATE=AK BAND=20m QSO_DATE=20260101",
                "CALL=W4ABC STATE=XX BAND=20m QSO_DATE=20260101",
                "CALL=VK6ABC STATE=WA BAND=20m QSO_DATE=20260101",
            ],
        );
        assert_eq!(tally.items.keys().collect::<Vec<_>>(), ["AK", "CT", "MD"]);
        assert_eq!((first(&tally), tally.missing.len()), ((3, 1), 47));
        let countries = Countries::default();
        assert_eq!(award("was").name_of("CT", &countries, None), "Connecticut");
        assert_eq!(
            award("dxcc").name_of("230", &countries, None),
            "Fed. Rep. of Germany"
        );
        assert!(
            award("dxcc")
                .name_of("229", &countries, None)
                .contains("229")
        );
    }

    #[test]
    fn bands_can_count_for_themselves() {
        let log = [
            "CALL=DL1ABC BAND=20m QSO_DATE=20260101 QSL_RCVD=Y",
            "CALL=DL1ABC BAND=40m QSO_DATE=20260101",
            "CALL=DL1ABC BAND=2m QSO_DATE=20260101",
        ];
        assert_eq!(first(&count("dxcc-challenge", &log)), (2, 1));
        let five = count("5bdxcc", &log);
        assert_eq!(five.scores.len(), 5);
        let twenty = five.scores.iter().find(|s| s.band == "20 m").unwrap();
        assert_eq!(
            (twenty.worked, twenty.confirmed, twenty.need),
            (1, 1, Some(100))
        );
        assert!(!five.is_done(&award("5bdxcc")));
        let squares = count(
            "vucc",
            &[
                "CALL=DL1ABC BAND=3cm QSO_DATE=20260101 GRIDSQUARE=JO40 QSL_RCVD=Y",
                "CALL=DL1ABC BAND=2m QSO_DATE=20260101 GRIDSQUARE=JO40 QSL_RCVD=Y",
                "CALL=DL1ABC SAT_NAME=QO-100 QSO_DATE=20260101 GRIDSQUARE=JO40 QSL_RCVD=Y",
                "CALL=DL1ABC BAND=20m QSO_DATE=20260101 GRIDSQUARE=JO41 QSL_RCVD=Y",
            ],
        );
        assert_eq!(
            (squares.scores[0].band, squares.scores[0].need),
            ("3 cm", Some(5))
        );
        assert_eq!(squares.items.len(), 1);
    }

    #[test]
    fn knows_when_a_class_is_reached() {
        let calls = ["DL1A", "W1A", "ZS1A", "JA1A", "VK1A", "PY1A"];
        let log: Vec<String> = calls
            .iter()
            .map(|c| format!("CALL={c} BAND=20m QSO_DATE=20260101 LOTW_QSL_RCVD=Y"))
            .collect();
        let log: Vec<&str> = log.iter().map(String::as_str).collect();
        let tally = count("wac", &log);
        assert_eq!(first(&tally), (6, 6));
        assert!(tally.is_done(&award("wac")) && tally.missing.is_empty());
        assert!(!count("wac", &log[1..]).is_done(&award("wac")));
        assert_eq!(tally.scores[0].part(), 1.0);
    }

    #[test]
    fn an_activation_needs_enough_contacts_on_one_day() {
        let log = |count: usize, day: &str| -> Vec<String> {
            let line =
                |i| format!("CALL=DL{i}ABC BAND=20m MODE=SSB QSO_DATE={day} MY_POTA_REF=DE-0001");
            (0..count).map(line).collect()
        };
        let worked = |log: Vec<String>| {
            let log: Vec<&str> = log.iter().map(String::as_str).collect();
            count("pota-activator", &log).items.len()
        };
        assert_eq!(worked(log(9, "20260101")), 0);
        assert_eq!(worked([log(5, "20260101"), log(5, "20260102")].concat()), 0);
        assert_eq!(worked([log(5, "20260101"), log(5, "20260101")].concat()), 0);
        assert_eq!(worked(log(10, "20260101")), 1);
    }

    #[test]
    fn summits_have_points() {
        let list = BTreeMap::from([(
            "XX/AA-001".into(),
            Known {
                name: "Hill".into(),
                points: 8,
            },
        )]);
        let log = [
            qso("CALL=DL1ABC BAND=20m QSO_DATE=20260101 SOTA_REF=XX/AA-001"),
            qso("CALL=DL2ABC BAND=40m QSO_DATE=20260101 SOTA_REF=XX/AA-001"),
            qso("CALL=DL2ABC BAND=40m QSO_DATE=20260102 SOTA_REF=XX/AA-001"),
            qso("CALL=DL2ABC BAND=40m QSO_DATE=20260102 SOTA_REF=XX/AA-002"),
        ];
        let award = award("sota-chaser");
        let countries = Countries::default();
        let tally = award.count(&log, Filter::default(), &countries, Some(&list));
        assert_eq!((first(&tally), tally.items.len()), ((16, 16), 2));
        assert_eq!(award.name_of("XX/AA-001", &countries, Some(&list)), "Hill");
        assert_eq!(award.name_of("XX/AA-002", &countries, Some(&list)), "");
    }

    #[test]
    fn says_what_is_wrong_with_a_file() {
        let good = "name = \"A\"\nshort = \"B\"\ncounts = \"grid\"\n";
        let own = Award::read("own", good).unwrap();
        assert_eq!(
            (own.need, own.contacts, own.satellites),
            (None, 1, Satellites::Yes)
        );
        for (line, says) in [
            ("nonsense = 1", "nonsense"),
            ("need = 0", "need"),
            ("need = \"x\"", "need"),
            ("bands = [\"21 m\"]", "21 m"),
            ("bands = 1", "bands"),
            ("modes = [\"FT8\"]", "modes"),
            ("within = [\"DL\"]", "within"),
            ("confirm = [\"phone\"]", "confirm"),
            ("satellites = \"some\"", "satellites"),
            ("since = \"1945\"", "since"),
            ("each_band = true", "each_band"),
            ("points = true", "list"),
            ("list = \"other\"", "list"),
            ("items = { A = 1 }", "items"),
            ("link = \"http://x\"", "link"),
            ("name = ", ""),
        ] {
            let error = Award::read("own", &format!("{good}{line}\n")).err();
            assert!(
                error.as_ref().is_some_and(|e| e.contains(says)),
                "{line}: {error:?}"
            );
        }
        assert!(Award::read("own", "").unwrap_err().contains("counts"));
        assert!(
            Award::read("own", "counts = \"fish\"")
                .unwrap_err()
                .contains("fish")
        );
    }
}
