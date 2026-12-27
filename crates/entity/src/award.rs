// SPDX-License-Identifier: MPL-2.0

//! Awards, which are files, and what a logbook has of them. `awards/README.md` explains the files.

mod condition;
mod file;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

pub use condition::Condition;

use crate::country::Countries;
use crate::lists::{Known, List};
use crate::qso::{BANDS, Class, Kind, MODES, Proof, Proofs, Qso, SATELLITE};
use crate::worked::Status;

/// Which contacts through satellites count.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Satellites {
    #[default]
    Yes,
    No,
    Only,
    /// Only in the line for satellites, not in the sum of all bands.
    Apart,
}

impl Satellites {
    pub const ALL: [Satellites; 4] = [
        Satellites::Yes,
        Satellites::No,
        Satellites::Only,
        Satellites::Apart,
    ];

    /// The name in a file.
    pub fn name(self) -> &'static str {
        match self {
            Satellites::Yes => "yes",
            Satellites::No => "no",
            Satellites::Only => "only",
            Satellites::Apart => "apart",
        }
    }
}

/// Whether an award is for one calendar year.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Year {
    #[default]
    All,
    /// It begins again every year.
    Each,
    Only(u16),
}

/// By what the table of totals is split, if the file does not say it.
const SPLIT: [&str; 3] = ["class", "mode", "band"];

/// An endorsement: a part of an award with its own conditions and number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub label: String,
    /// Without it that of the award.
    pub need: Option<usize>,
    pub levels: Vec<usize>,
    pub bands: Vec<&'static str>,
    pub modes: Vec<Class>,
    pub single_modes: Vec<&'static str>,
    /// Without it as in the award.
    pub satellites: Option<Satellites>,
    pub conditions: Vec<Condition>,
    pub since: String,
    pub until: String,
    /// The name of its credit in ADIF, if it has one.
    pub credit: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Award {
    /// The name of its file.
    pub id: String,
    pub name: String,
    pub short: String,
    pub about: String,
    /// Where the rules are.
    pub link: String,
    pub counts: Kind,
    /// What counts besides, such as zones besides countries.
    pub also: Vec<Kind>,
    /// The field of ADIF that is counted with [`Kind::Field`].
    pub field: String,
    /// How exact grid squares are: 2, 4 or 6 places.
    pub grid_places: usize,
    /// How many are needed; without it the award is only a collection.
    pub need: Option<usize>,
    /// Higher classes, from low to high.
    pub levels: Vec<usize>,
    /// How many are needed instead on a single band or in a mode, by [`BANDS`], [`Class`] or [`MODES`].
    pub need_on: Vec<(&'static str, usize)>,
    /// Counts each thing once on every band.
    pub per_band: bool,
    /// Needs so many on every one of its bands.
    pub each_band: bool,
    /// An award for each band, with its own number.
    pub band_need: Vec<(&'static str, usize)>,
    /// Which lines the table of totals has: some of "class", "mode" and "band".
    pub split: Vec<&'static str>,
    /// Only these, or all.
    pub bands: Vec<&'static str>,
    /// Bands that do not count.
    pub without: Vec<&'static str>,
    /// Only these, or all if there are no single ones either.
    pub modes: Vec<Class>,
    /// Some of [`MODES`] that count too.
    pub single_modes: Vec<&'static str>,
    /// Only stations in these DXCC entities.
    pub within: Vec<u16>,
    pub satellites: Satellites,
    /// Contacts through repeaters on the ground and the internet count too, which few sponsors allow.
    pub repeaters: bool,
    /// Countries count that are not in the DXCC list any more.
    pub deleted: bool,
    /// All of these must be so.
    pub conditions: Vec<Condition>,
    /// First and last day, as 19451115.
    pub since: String,
    pub until: String,
    pub year: Year,
    /// What counts as confirmed. None if no confirmation is needed.
    pub confirm: Vec<Proof>,
    /// Begins the names of its credits in ADIF.
    pub credit: String,
    /// So many contacts are needed for each thing, on one day if `per_day`.
    pub contacts: usize,
    pub per_day: bool,
    /// Counts the points in the list instead of the things.
    pub points: bool,
    /// Everything that can be collected, if that is known, with names.
    pub items: Vec<(String, String)>,
    /// The file beside the award that the items are from.
    pub items_file: String,
    /// Things that count as another one.
    pub same: BTreeMap<String, String>,
    /// Where the names are.
    pub list: Option<List>,
    /// Everything there is stands in that list.
    pub complete: bool,
    /// Endorsements.
    pub parts: Vec<Part>,
}

impl Default for Award {
    /// Collects countries, without a name.
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            short: String::new(),
            about: String::new(),
            link: String::new(),
            counts: Kind::Entity,
            also: Vec::new(),
            field: String::new(),
            grid_places: 4,
            need: None,
            levels: Vec::new(),
            need_on: Vec::new(),
            per_band: false,
            each_band: false,
            band_need: Vec::new(),
            split: SPLIT.to_vec(),
            bands: Vec::new(),
            without: Vec::new(),
            modes: Vec::new(),
            single_modes: Vec::new(),
            within: Vec::new(),
            satellites: Satellites::Yes,
            repeaters: false,
            deleted: true,
            conditions: Vec::new(),
            since: String::new(),
            until: String::new(),
            year: Year::All,
            confirm: Vec::new(),
            credit: String::new(),
            contacts: 1,
            per_day: false,
            points: false,
            items: Vec::new(),
            items_file: String::new(),
            same: BTreeMap::new(),
            list: None,
            complete: false,
            parts: Vec::new(),
        }
    }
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
    /// One of the endorsements in [`Award::parts`], by its place.
    pub part: Option<usize>,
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

/// The numbers of an award or of a part of it. `confirmed` is the sum of the last three. For an award that counts
/// points they are points.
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

/// The file of an award that comes with the app.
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
    "qrp-dxcc",
    "was",
    "5bwas",
    "wac",
    "vucc",
    "ffma",
    "cq-dx",
    "cq-dx-field",
    "cq-dx-marathon",
    "waz",
    "5bwaz",
    "wpx",
    "usa-ca",
    "wituz",
    "wae",
    "grids",
    "edx100",
    "ewas",
    "ez40",
    "epfx300",
    "egrid",
    "dld",
    "iota",
    "pota-hunter",
    "pota-activator",
    "sota-chaser",
    "sota-activator",
    "wwff-hunter",
    "wwff-activator",
    "canadaward",
    "ajd",
    "waja",
    "jcc",
    "jcg",
    "waku",
    "aja",
    "waip",
    "rda",
];

/// Mixes keys quickly. The words come from the person's own log, so nobody can make them collide on purpose.
#[derive(Default)]
struct Quick(u64);

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(word));
        }
    }

    fn write_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, word: usize) {
        self.write_u64(word as u64);
    }

    fn write_isize(&mut self, word: isize) {
        self.write_u64(word as u64);
    }

    fn write_u8(&mut self, byte: u8) {
        self.write_u64(u64::from(byte));
    }

    fn finish(&self) -> u64 {
        // The table looks at the upper bits too.
        self.0 ^ self.0 >> 32
    }
}

type Quickly = BuildHasherDefault<Quick>;

/// A contact that counts for a thing.
struct Hit<'a> {
    /// The place of the thing in [`Found::keys`].
    key: usize,
    q: &'a Qso,
    confirmed: bool,
}

/// Everything of a logbook that can count, before it is split into the lines of the table.
struct Found<'a> {
    keys: Vec<String>,
    /// Whether each of the keys is one of those that everybody knows.
    is_known: Vec<bool>,
    /// All there is, if somebody knows that.
    universe: Vec<String>,
    hits: Vec<Hit<'a>>,
}

/// Finds the counties of a list although logs write them in many ways.
struct Spelling<'a>(HashMap<String, &'a str>);

impl<'a> Spelling<'a> {
    fn new(award: &'a Award) -> Self {
        let items = award.items.iter().map(|i| (&i.0, i.0.as_str()));
        let same = award.same.iter().map(|(k, v)| (k, v.as_str()));
        // Of two that look alike the list wins.
        Self(
            same.chain(items)
                .map(|(k, v)| (Self::plain(k), v))
                .collect(),
        )
    }

    /// Without what people leave out: "MO,St. Louis" and "MO, Saint Louis" are the same.
    fn plain(key: &str) -> String {
        let key = key
            .to_uppercase()
            .replace(['.', '\'', '\u{2019}'], "")
            .replace('Ñ', "N");
        let (state, name) = key.split_once(',').unwrap_or(("", &key));
        let name = name.replace('-', " ");
        let name = name.trim();
        let short = [("SAINTE ", "STE "), ("SAINT ", "ST ")];
        let name = match short
            .iter()
            .find_map(|(long, s)| Some((s, name.strip_prefix(long)?)))
        {
            Some((short, rest)) => format!("{short}{rest}"),
            None => name.into(),
        };
        format!("{},{}", state.trim(), name.replace(' ', ""))
    }

    fn find(&self, key: &str) -> Option<&'a str> {
        let plain = Self::plain(key);
        if let Some(found) = self.0.get(&plain) {
            return Some(found);
        }
        // Whole words were joined above, so these are looked for at the end. The longer ones come first.
        let kinds = [
            "CITYANDBOROUGH",
            "CENSUSAREA",
            "MUNICIPALITY",
            "BOROUGH",
            "COUNTY",
            "PARISH",
            "CITY",
            "CNTY",
            "CO",
        ];
        let mut without = kinds.into_iter().filter_map(|k| plain.strip_suffix(k));
        without.find_map(|name| self.0.get(name).copied())
    }
}

/// A date such as 1945-11-15 or 19451115 as a number, or 0.
fn day_number(text: &str) -> u32 {
    text.replace('-', "").parse().unwrap_or(0)
}

/// What stands before the keys of a kind that counts besides, because "14" could be anything.
fn sign_of(kind: Kind) -> &'static str {
    match kind {
        Kind::CqZone => "Zone",
        Kind::ItuZone => "ITU zone",
        Kind::Continent => "Continent",
        Kind::State => "State",
        Kind::County => "County",
        Kind::Entity | Kind::European | Kind::CqCountry => "Country",
        Kind::Grid | Kind::OwnGrid => "Square",
        Kind::Prefix => "Prefix",
        Kind::Call => "Callsign",
        _ => "Number",
    }
}

const CONTINENTS: [(&str, &str); 6] = [
    ("AF", "Africa"),
    ("AS", "Asia"),
    ("EU", "Europe"),
    ("NA", "North America"),
    ("OC", "Oceania"),
    ("SA", "South America"),
];

impl Award {
    /// Whether each thing counts again on each band.
    pub fn counts_cells(&self) -> bool {
        self.per_band || self.each_band || !self.band_need.is_empty()
    }

    fn part(&self, filter: &Filter) -> Option<&Part> {
        self.parts.get(filter.part?)
    }

    /// Whether a contact can count at all. Satellites and what makes a line of the table come in [`Self::fits`].
    fn takes(&self, q: &Qso, days: (u32, u32)) -> bool {
        (self.repeaters || !q.relayed)
            && q.date >= days.0
            && (days.1 == 0 || q.date <= days.1)
            && (self.band_need.is_empty() || self.band_need.iter().any(|b| q.band == Some(b.0)))
            && (self.bands.is_empty() || q.band.is_some_and(|b| self.bands.contains(&b)))
            && !q.band.is_some_and(|b| self.without.contains(&b))
            && takes_mode(&self.modes, &self.single_modes, q)
            && (self.within.is_empty() || q.entity.is_some_and(|e| self.within.contains(&e)))
            && self.conditions.iter().all(|c| c.fits(q))
    }

    /// Whether it belongs into this line of the table.
    fn fits(&self, q: &Qso, filter: &Filter) -> bool {
        let part = self.part(filter);
        if let Some(part) = part {
            let (since, until) = (day_number(&part.since), day_number(&part.until));
            let fits = (part.bands.is_empty() || q.band.is_some_and(|b| part.bands.contains(&b)))
                && takes_mode(&part.modes, &part.single_modes, q)
                && q.date >= since
                && (until == 0 || q.date <= until)
                && part.conditions.iter().all(|c| c.fits(q));
            if !fits {
                return false;
            }
        }
        let satellite = q.band == Some(SATELLITE);
        let fits = match part.and_then(|p| p.satellites).unwrap_or(self.satellites) {
            Satellites::Yes => true,
            Satellites::No => !satellite,
            Satellites::Only => satellite,
            Satellites::Apart => !satellite || filter.band == Some(SATELLITE),
        };
        fits && filter.band.is_none_or(|b| q.band == Some(b))
            && filter.class.is_none_or(|c| q.class == Some(c))
            && filter.mode.is_none_or(|m| q.mode == Some(m))
    }

    /// The first and the last day that count, 0 is open.
    fn days(&self, filter: &Filter) -> (u32, u32) {
        let year = match self.year {
            Year::Only(year) => days_of(u32::from(year)),
            _ => (0, 0),
        };
        let froms = [day_number(&self.since), filter.from, year.0];
        let tos = [day_number(&self.until), filter.to, year.1];
        let from = froms.into_iter().max().unwrap_or(0);
        (from, tos.into_iter().filter(|d| *d > 0).min().unwrap_or(0))
    }

    /// The years in which there is something for an award that begins again every year, the last one first.
    pub fn years<'a>(&self, log: impl IntoIterator<Item = &'a Qso>) -> Vec<u32> {
        let days = self.days(&Filter::default());
        let all = log
            .into_iter()
            .filter(|q| q.date > 0 && self.takes(q, days));
        let all: BTreeSet<u32> = all.map(|q| q.date / 10_000).collect();
        all.into_iter().rev().collect()
    }

    /// With the last year in the log, if the award is for one year and none was chosen.
    fn with_year(&self, log: &[&Qso], filter: Filter) -> Filter {
        if self.year != Year::Each || filter.from != 0 || filter.to != 0 {
            return filter;
        }
        let Some(year) = self.years(log.iter().copied()).first().copied() else {
            return filter;
        };
        let (from, to) = days_of(year);
        Filter { from, to, ..filter }
    }

    fn is_confirmed(&self, q: &Qso, filter: &Filter, confirm: Proofs) -> bool {
        let has_credit = !self.credit.is_empty() && q.has_credits();
        if let Some(proofs) = filter.proofs {
            return q.has_any(proofs) || has_credit && q.has_credit_by(&self.credit, proofs);
        }
        confirm.is_empty() || q.has_any(confirm) || has_credit && q.has_credit(&self.credit)
    }

    /// The names that ADIF has for the credits of a contact in this part of the award.
    pub fn credits(&self, q: &Qso, row: &Filter) -> Vec<String> {
        if let Some(part) = self.part(row) {
            let own = Some(part.credit.clone()).filter(|c| !c.is_empty());
            return own.into_iter().collect();
        }
        if self.credit.is_empty() {
            return Vec::new();
        }
        let satellite = q.band == Some(SATELLITE);
        let end = match row {
            _ if row.band.is_some() || self.counts_cells() => match satellite {
                true => "_SATELLITE",
                false => "_BAND",
            },
            _ if row.class.is_some() || row.mode.is_some() => "_MODE",
            // The only award for which ADIF says it.
            _ if self.credit == "CQWAZ" => "_MIXED",
            _ => "",
        };
        vec![format!("{}{end}", self.credit)]
    }

    /// In which stage a confirmed contact is.
    fn stage_of(&self, q: &Qso, filter: &Filter) -> Stage {
        if !q.has_credits() {
            return Stage::NotSubmitted;
        }
        let credits = self.credits(q, filter);
        let has = |granted| credits.iter().any(|c| q.names_credit(c, granted));
        match (has(true), has(false)) {
            (true, _) => Stage::Granted,
            (_, true) => Stage::Submitted,
            _ => Stage::NotSubmitted,
        }
    }

    /// Whether a contact is confirmed for a line of the table, and where its credit stands.
    pub fn standing(&self, q: &Qso, filter: &Filter) -> (Status, Stage) {
        match self.is_confirmed(q, filter, Proofs::of(&self.confirm)) {
            true => (Status::Confirmed, self.stage_of(q, filter)),
            false => (Status::Worked, Stage::Worked),
        }
    }

    /// Everything that can be collected, as far as it is known.
    fn universe(
        &self,
        countries: &Countries,
        list: Option<&BTreeMap<String, Known>>,
    ) -> Vec<String> {
        let numbers = |last: u8| (1..=last).map(|n| n.to_string()).collect();
        let all_of = |kind: Kind| -> Vec<String> {
            match kind {
                Kind::Entity => {
                    let all = countries.entities().iter().map(|e| e.number);
                    let all = all.filter(|n| self.within.is_empty() || self.within.contains(n));
                    all.map(|n| n.to_string()).collect()
                }
                Kind::European | Kind::CqCountry => {
                    let all = countries.entities().iter().chain(countries.parts());
                    let all = all.filter(|e| kind == Kind::CqCountry || e.continent == "EU");
                    all.map(|e| e.prefix.clone()).collect()
                }
                Kind::CqZone => numbers(40),
                Kind::Continent => CONTINENTS.map(|c| c.0.into()).to_vec(),
                _ => Vec::new(),
            }
        };
        let mut all = match list.filter(|_| self.complete) {
            Some(list) => list
                .iter()
                .filter(|k| !k.1.gone)
                .map(|k| k.0.clone())
                .collect(),
            None if !self.items.is_empty() => self.items.iter().map(|i| i.0.clone()).collect(),
            None => all_of(self.counts),
        };
        for kind in &self.also {
            let more = all_of(*kind).into_iter();
            all.extend(more.map(|key| format!("{} {key}", sign_of(*kind))));
        }
        all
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
        let of_kind = |kind: Kind, key: &str| {
            let of_number = || {
                let number: Option<u16> = key.parse().ok();
                match number.and_then(|n| countries.known(n)) {
                    Some(e) if countries.entity(e.number).is_none() => {
                        format!("{} (deleted)", e.name)
                    }
                    Some(e) => e.name.clone(),
                    None => format!("Deleted country {key}"),
                }
            };
            match kind {
                Kind::Entity => of_number(),
                Kind::European | Kind::CqCountry => {
                    let mut all = countries.parts().iter().chain(countries.entities());
                    match all.find(|e| e.prefix == key) {
                        Some(country) => country.name.clone(),
                        None if key.bytes().all(|b| b.is_ascii_digit()) => of_number(),
                        None => String::new(),
                    }
                }
                Kind::Continent => {
                    let known = CONTINENTS.iter().find(|c| c.0 == key);
                    known.map_or("", |c| c.1).into()
                }
                _ => String::new(),
            }
        };
        for kind in &self.also {
            let rest = key
                .strip_prefix(sign_of(*kind))
                .and_then(|k| k.strip_prefix(' '));
            if let Some(rest) = rest {
                return of_kind(*kind, rest);
            }
        }
        match list.and_then(|l| l.get(key)) {
            Some(known) => known.name.clone(),
            None => of_kind(self.counts, key),
        }
    }

    /// What a contact is worth, as the log says it.
    fn keys(&self, q: &Qso, kind: Kind) -> Vec<String> {
        match kind {
            Kind::Field => q.listed(&self.field),
            Kind::Grid => q.grids(false, self.grid_places),
            Kind::OwnGrid => q.grids(true, self.grid_places),
            Kind::County => {
                let mut all = q.keys(kind);
                let state = q.contact.get("STATE").trim();
                if !state.is_empty() && !self.items.is_empty() {
                    // Some logs have only "Middlesex", with the state in its own field.
                    let alone = all.iter_mut().filter(|c| !c.contains(','));
                    alone.for_each(|c| *c = format!("{state},{c}"));
                }
                all
            }
            kind => q.keys(kind),
        }
    }

    fn gather<'a>(
        &self,
        log: &[&'a Qso],
        filter: &Filter,
        countries: &Countries,
        list: Option<&BTreeMap<String, Known>>,
    ) -> Found<'a> {
        let universe = self.universe(countries, list);
        let known: HashSet<&str> = universe.iter().map(String::as_str).collect();
        // Where the award says what there is, everything else is a mistake in the log.
        let closed: Option<HashSet<&str>> =
            (!self.items.is_empty()).then(|| self.items.iter().map(|i| i.0.as_str()).collect());
        let counties = self.counts == Kind::County && !self.items.is_empty();
        let spelling = counties.then(|| Spelling::new(self));
        let is_country = |k: Kind| matches!(k, Kind::Entity | Kind::CqCountry);
        let current_only = filter.current_only || !self.deleted;
        let is_deleted = |key: &str| key.parse().is_ok_and(|n| countries.entity(n).is_none());

        let find = |raw: String, kind: Kind, is_main: bool| -> Option<String> {
            if current_only && is_country(kind) && is_deleted(&raw) {
                return None;
            }
            if !is_main {
                return Some(format!("{} {raw}", sign_of(kind)));
            }
            if let Some(spelling) = &spelling {
                return spelling.find(&raw).map(String::from);
            }
            let key = self.same.get(&raw).cloned().unwrap_or(raw);
            let counts = closed.as_ref().is_none_or(|c| c.contains(key.as_str()));
            counts.then_some(key)
        };

        let (mut keys, mut is_known): (Vec<String>, Vec<bool>) = Default::default();
        let mut places: HashMap<String, usize> = HashMap::new();
        // The same words stand in the log a thousand times.
        let mut seen: HashMap<(Kind, String), Option<usize>, Quickly> = HashMap::default();
        let mut hits = Vec::new();
        let days = self.days(filter);
        let confirm = Proofs::of(&self.confirm);
        // A contact with a country that was gone already is a mistake or a pirate.
        let ends = countries
            .deleted()
            .iter()
            .filter_map(|e| Some((e.number, e.end?)));
        let ends: HashMap<u16, u32, Quickly> = ends.collect();
        let is_too_late = |q: &Qso| {
            let end = q.entity.and_then(|n| ends.get(&n));
            end.is_some_and(|end| q.date > *end)
        };
        let kinds = std::iter::once(self.counts).chain(self.also.iter().copied());
        let kinds: Vec<(usize, Kind)> = kinds.enumerate().collect();
        for q in log.iter().copied().filter(|q| self.takes(q, days)) {
            let mut confirmed = None;
            for (at, kind) in &kinds {
                if is_country(*kind) && is_too_late(q) {
                    continue;
                }
                for raw in self.keys(q, *kind) {
                    let said = (*kind, raw);
                    let key = match seen.get(&said) {
                        Some(key) => *key,
                        None => {
                            let key = find(said.1.clone(), *kind, *at == 0).map(|key| {
                                *places.entry(key).or_insert_with_key(|key| {
                                    keys.push(key.clone());
                                    is_known.push(known.contains(key.as_str()));
                                    keys.len() - 1
                                })
                            });
                            seen.insert(said, key);
                            key
                        }
                    };
                    let Some(key) = key else { continue };
                    let is = || self.is_confirmed(q, filter, confirm);
                    let confirmed = *confirmed.get_or_insert_with(is);
                    hits.push(Hit { key, q, confirmed });
                }
            }
        }
        Found {
            keys,
            is_known,
            universe,
            hits,
        }
    }

    /// What counts in one line of the table.
    fn of_row<'f, 'a>(&self, found: &'f Found<'a>, filter: &Filter) -> Vec<&'f Hit<'a>> {
        let all = found.hits.iter().filter(|h| self.fits(h.q, filter));
        if self.contacts <= 1 {
            return all.collect();
        }
        let all: Vec<&Hit> = all.collect();
        // Somebody who is called twice on a band on one day counts once.
        let mut days: HashMap<(usize, u32), HashSet<_>> = HashMap::new();
        for hit in &all {
            let q = hit.q;
            let (day, of_day) = if self.per_day {
                (q.date, 0)
            } else {
                (0, q.date)
            };
            let one = (
                q.contact.get("CALL").to_uppercase(),
                q.band,
                q.class,
                of_day,
            );
            days.entry((hit.key, day)).or_default().insert(one);
        }
        let enough = days.iter().filter(|d| d.1.len() >= self.contacts);
        let enough: HashSet<usize> = enough.map(|d| d.0.0).collect();
        all.into_iter()
            .filter(|h| enough.contains(&h.key))
            .collect()
    }

    fn status_of(&self, hit: &Hit, filter: &Filter) -> (Status, Stage) {
        match hit.confirmed {
            true => (Status::Confirmed, self.stage_of(hit.q, filter)),
            false => (Status::Worked, Stage::Worked),
        }
    }

    /// Points for days with contacts: all, and only the confirmed ones.
    fn points_of(
        &self,
        found: &Found,
        hits: &[&Hit],
        list: Option<&BTreeMap<String, Known>>,
    ) -> (usize, usize) {
        let mut days: HashSet<(usize, u32, bool)> = HashSet::new();
        for hit in hits {
            days.insert((hit.key, hit.q.date, false));
            if hit.confirmed {
                days.insert((hit.key, hit.q.date, true));
            }
        }
        let worth = |key: usize| {
            list.and_then(|l| l.get(&found.keys[key]))
                .map_or(0, |k| k.points as usize)
        };
        let sum = |confirmed: bool| {
            let of = days.iter().filter(|d| d.2 == confirmed);
            of.map(|d| worth(d.0)).sum()
        };
        (sum(false), sum(true))
    }

    fn totals_of(
        &self,
        found: &Found,
        hits: &[&Hit],
        filter: &Filter,
        list: Option<&BTreeMap<String, Known>>,
    ) -> Totals {
        if self.points {
            let (worked, confirmed) = self.points_of(found, hits, list);
            return Totals {
                worked,
                confirmed,
                need_qsl: worked - confirmed,
                missing: None,
                not_submitted: confirmed,
                ..Default::default()
            };
        }
        let cells = self.counts_cells();
        // One more for contacts without a band, which count on none.
        let width = if cells { BANDS.len() + 2 } else { 1 };
        let mut best: Vec<Option<Stage>> = vec![None; found.keys.len() * width];
        for hit in hits {
            let band = match cells {
                true => place(hit.q.band.unwrap_or("")).min(width - 1),
                false => 0,
            };
            if cells && band == width - 1 {
                continue;
            }
            let stage = self.status_of(hit, filter).1;
            let cell = &mut best[hit.key * width + band];
            *cell = Some(stage).max(*cell);
        }
        let of = |stage| best.iter().filter(|s| **s == Some(stage)).count();
        let known = best
            .iter()
            .enumerate()
            .filter(|(i, s)| s.is_some() && found.is_known[i / width]);
        let part = self.part(filter).map(|p| p.bands.len()).filter(|n| *n > 0);
        let bands = match (cells, filter.band) {
            (false, _) | (_, Some(_)) => 1,
            _ => part.unwrap_or(self.bands.len()),
        };
        let all = found.universe.len() * bands;
        let need_qsl = of(Stage::Worked);
        let [not_submitted, submitted, granted] =
            [Stage::NotSubmitted, Stage::Submitted, Stage::Granted].map(of);
        let confirmed = not_submitted + submitted + granted;
        Totals {
            worked: need_qsl + confirmed,
            confirmed,
            need_qsl,
            missing: (all > 0).then(|| all.saturating_sub(known.count())),
            not_submitted,
            submitted,
            granted,
        }
    }

    /// The next number to reach in a line of the table, or the last one.
    fn need_in(&self, filter: &Filter, confirmed: usize) -> Option<usize> {
        let (first, levels) = match self.part(filter) {
            Some(part) if part.need.is_some() => (part.need, &part.levels),
            _ => {
                let class = filter.class.map(Class::label);
                let names = [filter.band, filter.mode, class].into_iter().flatten();
                let own = |name| self.need_on.iter().find(|n| n.0 == name).map(|n| n.1);
                let bands = self.band_need.iter().find(|b| Some(b.0) == filter.band);
                let own = names.into_iter().find_map(own).or(bands.map(|b| b.1));
                match own {
                    Some(own) => (Some(own), &self.levels),
                    // A number for the sum of all bands says nothing about one.
                    None if self.per_band && filter.band.is_some() => return None,
                    None if self.each_band && filter.band.is_none() => {
                        (self.need.map(|n| n * self.bands.len()), &self.levels)
                    }
                    None => (self.need, &self.levels),
                }
            }
        };
        let first = first?;
        let steps = std::iter::once(first).chain(levels.iter().copied().filter(|n| *n > first));
        steps.clone().find(|n| *n > confirmed).or(steps.last())
    }

    /// All lines of the table of totals: everything, the kinds of modes, single modes, the bands, the endorsements that
    /// the file names, and for an award of one year the other years.
    pub fn rows(
        &self,
        log: &[Qso],
        base: Filter,
        countries: &Countries,
        list: Option<&BTreeMap<String, Known>>,
    ) -> Vec<Row> {
        let log: Vec<&Qso> = log.iter().collect();
        let chosen = base;
        let base = self.with_year(&log, base);
        let found = self.gather(&log, &base, countries, list);
        let row_of = |label: &str, filter: Filter, found: &Found| {
            let hits = self.of_row(found, &filter);
            let totals = self.totals_of(found, &hits, &filter, list);
            Row {
                label: label.into(),
                filter,
                totals,
                need: self.need_in(&filter, totals.confirmed),
            }
        };
        let row = |label: &str, filter: Filter| row_of(label, filter, &found);
        let splits = |by: &str| self.split.contains(&by) && base.part.is_none();
        let bands: HashSet<&str> = found.hits.iter().filter_map(|h| h.q.band).collect();
        let modes: HashSet<&str> = found.hits.iter().filter_map(|h| h.q.mode).collect();
        let has_number = |name: &str| self.need_on.iter().any(|n| n.0 == name);

        let mut all = Vec::new();
        if self.band_need.is_empty() || base.band.is_some() {
            all.push(row("Mixed", base));
        }
        let any_mode = base.class.is_none() && base.mode.is_none();
        let every = self.modes.is_empty() && self.single_modes.is_empty();
        if any_mode && splits("class") && (every || self.modes.len() > 1) {
            let own = Class::ALL
                .into_iter()
                .filter(|c| every || self.modes.contains(c));
            all.extend(own.map(|class| {
                let class_ = Some(class);
                row(
                    class.label(),
                    Filter {
                        class: class_,
                        ..base
                    },
                )
            }));
        }
        if any_mode && splits("mode") {
            let own = MODES.into_iter().filter(|m| {
                // CW is both, a kind and a single one.
                *m != "CW" && (modes.contains(m) || has_number(m))
            });
            let own: Vec<&'static str> = own.collect();
            let is_same = own.len() == 1 && self.modes.is_empty() && self.single_modes.len() == 1;
            for mode in own.into_iter().filter(|_| !is_same) {
                let filter = Filter {
                    mode: Some(mode),
                    ..base
                };
                all.push(row(mode, filter));
            }
        }
        if base.band.is_none() && splits("band") {
            let of_file: Vec<&str> = match self.band_need.is_empty() {
                true => self.bands.clone(),
                false => self.band_need.iter().map(|b| b.0).collect(),
            };
            // A long list of bands is there to leave out others, not to show empty lines.
            let short = !of_file.is_empty() && of_file.len() <= 12;
            for band in BANDS.into_iter().chain([SATELLITE]) {
                let named = short && of_file.contains(&band) || has_number(band);
                if named && of_file.len() != 1 || bands.contains(band) && of_file.len() != 1 {
                    let row = row(
                        band,
                        Filter {
                            band: Some(band),
                            ..base
                        },
                    );
                    // Through satellites it may be worth nothing here.
                    if named || row.totals.worked > 0 {
                        all.push(row);
                    }
                }
            }
        }
        for (at, part) in self.parts.iter().enumerate() {
            let on_band = base
                .band
                .is_none_or(|b| part.bands.is_empty() || part.bands.contains(&b));
            if base.part.is_none() && on_band {
                all.push(row(
                    &part.label,
                    Filter {
                        part: Some(at),
                        ..base
                    },
                ));
            }
        }
        if self.year == Year::Each && chosen.from == 0 && chosen.to == 0 {
            for year in self.years(log.iter().copied()).into_iter().skip(1) {
                let (from, to) = days_of(year);
                let filter = Filter { from, to, ..base };
                let found = self.gather(&log, &filter, countries, list);
                all.push(row_of(&year.to_string(), filter, &found));
            }
        }
        if all.is_empty() {
            all.push(row("Mixed", base));
        }
        all
    }

    /// Counts what a logbook has. `list` is that of [`Award::list`], if the person has loaded it.
    pub fn count<'a>(
        &self,
        log: impl IntoIterator<Item = &'a Qso>,
        filter: Filter,
        countries: &Countries,
        list: Option<&BTreeMap<String, Known>>,
    ) -> Tally {
        let log: Vec<&Qso> = log.into_iter().collect();
        let filter = self.with_year(&log, filter);
        let found = self.gather(&log, &filter, countries, list);
        let hits = self.of_row(&found, &filter);
        let mut tally = Tally {
            totals: self.totals_of(&found, &hits, &filter, list),
            ..Default::default()
        };

        let mut of_key: Vec<Vec<&Hit>> = vec![Vec::new(); found.keys.len()];
        for hit in &hits {
            of_key[hit.key].push(hit);
        }
        let mut bands = BTreeSet::new();
        for (key, mut all) in found.keys.iter().zip(of_key).filter(|k| !k.1.is_empty()) {
            all.sort_by_key(|h| h.q.at);
            let cells = tally.items.entry(key.clone()).or_default();
            for hit in all {
                let (status, stage) = self.status_of(hit, &filter);
                let id = &hit.q.id;
                let band = hit.q.band.unwrap_or("");
                bands.insert(place(band));
                let cell: &mut Cell = cells.entry(band).or_default();
                if (status, stage) > (cell.status, cell.stage) {
                    (cell.status, cell.stage) = (status, stage);
                    cell.contact.clone_from(id);
                }
                if cell.contacts.is_empty() {
                    cell.oldest.clone_from(id);
                }
                cell.contacts.push(id.clone());
            }
            for cell in cells.values_mut() {
                cell.newest = cell.contacts.last().cloned().unwrap_or_default();
            }
        }
        let name = |i: usize| {
            let satellite = (i == BANDS.len()).then_some(SATELLITE);
            BANDS.get(i).copied().or(satellite)
        };
        tally.bands = bands.into_iter().filter_map(name).collect();
        let missing = found.universe.into_iter();
        tally.missing = missing.filter(|k| !tally.items.contains_key(k)).collect();

        let on_band = |band: &'static str, need: usize| {
            let cells = tally.items.values().filter_map(|c| c.get(band));
            Score {
                band,
                worked: cells.clone().count(),
                confirmed: cells.filter(|c| c.status == Status::Confirmed).count(),
                need: Some(need),
            }
        };
        let seen = |band: &str| filter.band.is_none_or(|b| b == band);
        tally.scores = if self.each_band && filter.part.is_none() {
            let need = self.need.unwrap_or(1);
            let own = self.bands.iter().filter(|b| seen(b));
            own.map(|b| on_band(b, need)).collect()
        } else if !self.band_need.is_empty() && filter.part.is_none() {
            let all = self.band_need.iter().filter(|b| seen(b.0));
            let mut all: Vec<Score> = all.map(|(b, need)| on_band(b, *need)).collect();
            // The one that is closest says most.
            all.sort_by(|a, b| b.part().total_cmp(&a.part()));
            all
        } else {
            vec![Score {
                band: "",
                worked: tally.totals.worked,
                confirmed: tally.totals.confirmed,
                need: self.need_in(&filter, tally.totals.confirmed),
            }]
        };
        tally
    }
}

/// The first and the last day of a year.
fn days_of(year: u32) -> (u32, u32) {
    (year * 10_000 + 101, year * 10_000 + 1231)
}

/// Whether a contact is in one of these modes, or no mode is asked for.
fn takes_mode(classes: &[Class], single: &[&str], q: &Qso) -> bool {
    classes.is_empty() && single.is_empty()
        || q.class.is_some_and(|c| classes.contains(&c))
        || q.mode.is_some_and(|m| single.contains(&m))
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
mod files_tests;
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
        let was = award("dxcc").name_of("229", &countries, None);
        assert!(was.ends_with("(deleted)"), "{was}");
        let nobody = award("dxcc").name_of("999", &countries, None);
        assert!(nobody.contains("999"));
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
                ..Default::default()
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
            ("modes = [\"Fish\"]", "modes"),
            ("also = [\"fish\"]", "also"),
            ("field = \"ARRL_SECT\"", "field"),
            ("grid_places = 3", "grid_places"),
            ("need_on = { Fish = 1 }", "Fish"),
            ("without = [\"21 m\"]", "21 m"),
            ("split = [\"day\"]", "split"),
            ("deleted = \"some\"", "deleted"),
            ("where = [\"TX_PWR much\"]", "condition"),
            ("until = \"tomorrow\"", "until"),
            ("since = \"2026-02-01\"\nuntil = \"2026-01-01\"", "until"),
            ("year = \"some\"", "year"),
            ("complete = true", "complete"),
            ("items_file = \"none.csv\"", "none.csv"),
            ("items_file = \"ffma.csv\"\nnumbers = 3", "Either"),
            ("rows = 1", "rows"),
            ("[[rows]]\nneed = 5", "label"),
            ("[[rows]]\nlabel = \"A\"\nfish = 5", "fish"),
            ("[[rows]]\nlabel = \"A\"\n[[rows]]\nlabel = \"a\"", "label"),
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
