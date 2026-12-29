// SPDX-License-Identifier: MPL-2.0

//! What is behind the numbers of an award: its things, their contacts, and both kinds of modes and bands beside each other.
//!
//! The screens, the files that are saved and the tool `awards` show the same lists, so they are made here once.

use std::collections::HashSet;
use std::rc::Rc;

use perfect_sdr_entity::{
    Award, BANDS, Cell, Class, Filter, Kind, Proof, Proofs, Row, SATELLITE, Stage, Status, Tally,
};

use crate::awards::{ALL, Log, MISSING};
use crate::print::table::Side;
use crate::station::Station;

/// Which part of the open award is shown.
pub const PART: &str = "Award part";
pub const TOTALS: &str = "Totals";
pub const LIST: &str = "List";
pub const CONTACTS: &str = "Contacts";
pub const MATRIX: &str = "Matrix";
pub const MAP: &str = "Map";
pub const PARTS: &[&str] = &[TOTALS, LIST, CONTACTS, MATRIX, MAP];

/// Which contacts of each thing are listed.
pub const EACH: &str = "Award contacts";
pub const OLDEST: &str = "Oldest of each";
pub const NEWEST: &str = "Newest of each";
pub const EACH_CHOICES: &[&str] = &["All contacts", OLDEST, NEWEST];

/// What is looked for in the open list.
pub const FIND: &str = "Find in the award";

pub const NEED_QSL: &str = "Need QSL";
/// The first line of the table of totals.
pub const MIXED: &str = "Mixed";

/// The columns of the table of totals, with what each one lists.
pub const COLUMNS: [&str; 7] = [
    "Worked",
    "Confirmed",
    NEED_QSL,
    MISSING,
    "Not submitted",
    "Submitted",
    "Granted",
];

/// A thing of an award, or with awards that count each band a thing on a band.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    pub key: String,
    /// The usual prefix of a country.
    pub prefix: String,
    pub name: String,
    pub status: Status,
    pub stage: Stage,
    /// The band that counts by itself, or empty.
    pub band: &'static str,
    /// Bands on which it was worked.
    pub bands: Vec<&'static str>,
    /// Ids, the oldest first.
    pub contacts: Vec<String>,
    /// Days such as 20261224 of the first and the last one, or 0.
    pub first: u32,
    pub last: u32,
}

impl Thing {
    /// Submitted and granted say more than confirmed.
    pub fn state(&self) -> &'static str {
        state(self.status, self.stage)
    }
}

/// The best that can be said about a thing or a contact.
pub fn state(status: Status, stage: Stage) -> &'static str {
    match (status, stage) {
        (Status::New, _) => MISSING,
        (Status::Worked, _) => "Worked",
        (_, Stage::Submitted | Stage::Granted) => stage.label(),
        _ => "Confirmed",
    }
}

/// A contact that counts for an award.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub id: String,
    pub at: u64,
    pub call: String,
    pub band: &'static str,
    pub mode: String,
    pub key: String,
    pub name: String,
    pub proofs: Proofs,
    pub status: Status,
    pub stage: Stage,
}

impl Made {
    pub fn date(&self) -> String {
        day_words((self.at / 1_000_000) as u32)
    }

    pub fn time(&self) -> String {
        let time = self.at % 1_000_000;
        format!("{:02}:{:02}", time / 10_000, time / 100 % 100)
    }

    pub fn proof_words(&self) -> String {
        let all: Vec<&str> = self.proofs.iter().map(Proof::label).collect();
        all.join(", ")
    }

    pub fn state(&self) -> &'static str {
        state(self.status, self.stage)
    }
}

/// A line of the matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub key: String,
    pub prefix: String,
    pub name: String,
    pub cells: Vec<Option<Stage>>,
}

pub struct Matrix {
    /// Mixed, the kinds of modes and the bands. Each is also a line of the totals.
    pub columns: Vec<&'static str>,
    pub lines: Vec<Line>,
}

/// The letter of a stage in the matrix.
pub fn letter(stage: Stage) -> &'static str {
    match stage {
        Stage::Worked => "W",
        Stage::NotSubmitted => "C",
        Stage::Submitted => "S",
        Stage::Granted => "G",
    }
}

/// A day as 2026-12-24, or nothing.
pub fn day_words(day: u32) -> String {
    match day {
        0 => String::new(),
        _ => format!(
            "{:04}-{:02}-{:02}",
            day / 10_000,
            day / 100 % 100,
            day % 100
        ),
    }
}

/// By which column a list is sorted.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Sort {
    pub column: &'static str,
    pub down: bool,
}

/// What of an award is looked at. The screen has one, and every call of the tool another.
#[derive(Clone, PartialEq, Debug)]
pub struct View {
    pub base: Filter,
    /// The line of the totals.
    pub row: String,
    /// One of [`ALL`] and [`COLUMNS`].
    pub shown: &'static str,
    /// Only the contacts of this thing.
    pub thing: Option<String>,
    pub each: &'static str,
    pub find: String,
    pub sort: Sort,
    /// Unless a column sorts the list, what the person has comes first: what waits for its confirmation, then what
    /// is confirmed, then what is missing. The screens want that; a file or a tool gets the list as it always was.
    pub own_first: bool,
}

impl View {
    pub fn new(base: Filter) -> Self {
        Self {
            base,
            row: MIXED.into(),
            shown: ALL,
            thing: None,
            each: EACH_CHOICES[0],
            find: String::new(),
            sort: Sort::default(),
            own_first: false,
        }
    }
}

/// Columns of the list of things: name, side and width in letters. The name gets what is left.
pub const THING_COLUMNS: [(&str, Side, f32); 9] = [
    ("Number", Side::Left, 9.0),
    ("Prefix", Side::Left, 6.5),
    ("Name", Side::Left, 0.0),
    ("Band", Side::Left, 7.0),
    ("State", Side::Left, 14.5),
    ("Contacts", Side::Right, 8.5),
    ("First", Side::Left, 10.5),
    ("Last", Side::Left, 10.5),
    ("Bands", Side::Left, 26.0),
];

/// The same for the list of contacts.
pub const CONTACT_COLUMNS: [(&str, Side, f32); 9] = [
    ("Date", Side::Left, 10.5),
    ("UTC", Side::Left, 6.0),
    ("Callsign", Side::Left, 11.0),
    ("Band", Side::Left, 7.0),
    ("Mode", Side::Left, 7.0),
    ("Number", Side::Left, 9.0),
    ("Name", Side::Left, 0.0),
    ("Confirmed by", Side::Left, 15.0),
    ("State", Side::Left, 14.5),
];

/// Numbers come one after the other, 9 before 10, and before what is no number.
fn in_order(key: &str) -> (u32, String) {
    match key.parse() {
        Ok(number) => (number, String::new()),
        Err(_) => (u32::MAX, key.to_string()),
    }
}

/// Whether everything typed is somewhere in it.
fn has_all(find: &str, texts: &[&str]) -> bool {
    let texts: Vec<String> = texts.iter().map(|t| t.to_uppercase()).collect();
    let find = find.to_uppercase();
    let mut words = find.split_whitespace();
    words.all(|w| texts.iter().any(|t| t.contains(w)))
}

/// Whether something belongs to a column of the totals.
fn belongs(shown: &str, status: Status, stage: Stage) -> bool {
    match shown {
        ALL => true,
        "Worked" => status != Status::New,
        "Confirmed" => status == Status::Confirmed,
        NEED_QSL => status == Status::Worked,
        MISSING => status == Status::New,
        shown => status == Status::Confirmed && stage.label() == shown,
    }
}

impl Station {
    /// The table of totals.
    pub fn award_rows(&self, award: &Award, base: Filter) -> Rc<Vec<Row>> {
        let log = self.award_log();
        let key = (award.id.clone(), base);
        if let Some(rows) = log.rows.borrow().get(&key) {
            return rows.clone();
        }
        let names = award.list.and_then(|l| self.names_of(l));
        let rows = award.rows(&log.contacts, base, &self.countries(), names.as_deref());
        let rows = Rc::new(rows);
        log.rows.borrow_mut().insert(key, rows.clone());
        rows
    }

    /// What the line of the totals with this name counts. One that is not there any more is as if none was chosen.
    pub fn row_named(&self, award: &Award, base: Filter, name: &str) -> Row {
        let rows = self.award_rows(award, base);
        let row = rows.iter().find(|r| r.label.eq_ignore_ascii_case(name));
        row.unwrap_or(&rows[0]).clone()
    }

    /// What the screen shows of the open award.
    pub fn award_view(&self) -> View {
        let list = self.option(PART) != CONTACTS;
        View {
            base: self.award_filter(),
            row: self.awards.look.row.clone(),
            shown: self.option(crate::awards::SHOWN),
            thing: self.awards.look.thing.clone(),
            each: self.option(EACH),
            find: self.text(FIND).trim().to_string(),
            sort: match list {
                true => self.awards.look.sorts[0],
                false => self.awards.look.sorts[1],
            },
            own_first: true,
        }
    }

    /// A press on a column of a list sorts by it, a second one the other way round.
    pub fn sort_award(&mut self, column: &'static str) {
        let which = usize::from(self.option(PART) == CONTACTS);
        let sort = &mut self.awards.look.sorts[which];
        *sort = Sort {
            column,
            down: sort.column == column && !sort.down,
        };
    }

    fn prefix_of(&self, award: &Award, key: &str) -> String {
        match award.counts {
            Kind::Entity => {
                let countries = self.countries();
                let entity = key.parse().ok().and_then(|n| countries.known(n));
                entity.map_or(String::new(), |e| e.prefix.clone())
            }
            _ => String::new(),
        }
    }

    /// The things of a line of the totals. The same view gives the same list until the logbook changes.
    pub fn award_things(&self, award: &Award, view: &View) -> Rc<Vec<Thing>> {
        let log = self.award_log();
        // Neither changes this list.
        let view = View {
            thing: None,
            each: EACH_CHOICES[0],
            ..view.clone()
        };
        let asked = (award.id.clone(), view.clone());
        if let Some((_, list)) = log.things.borrow().as_ref().filter(|t| t.0 == asked) {
            return list.clone();
        }
        let row = self.row_named(award, view.base, &view.row);
        let list = Rc::new(self.make_things(award, &row.filter, &view, &log));
        *log.things.borrow_mut() = Some((asked, list.clone()));
        list
    }

    fn make_things(&self, award: &Award, filter: &Filter, view: &View, log: &Log) -> Vec<Thing> {
        let tally = self.tally(award, *filter);
        let names = award.list.and_then(|l| self.names_of(l));
        let countries = self.countries();
        let thing = |key: &str| Thing {
            key: key.into(),
            prefix: self.prefix_of(award, key),
            name: award.name_of(key, &countries, names.as_deref()),
            ..Thing::default()
        };
        let day = |id: &str| log.contact(id).map_or(0, |q| q.date);
        let of_cells = |key: &str, band: &'static str, cells: Vec<(&'static str, &Cell)>| {
            let best = cells.iter().map(|c| (c.1.status, c.1.stage)).max();
            let (status, stage) = best.unwrap_or_default();
            let mut contacts: Vec<String> = Vec::new();
            for (_, cell) in &cells {
                contacts.extend(cell.contacts.iter().cloned());
            }
            if cells.len() > 1 {
                contacts.sort_by_key(|id| log.contact(id).map_or(0, |q| q.at));
            }
            Thing {
                status,
                stage,
                band,
                bands: cells.iter().map(|c| c.0).collect(),
                first: contacts.first().map_or(0, |id| day(id)),
                last: contacts.last().map_or(0, |id| day(id)),
                contacts,
                ..thing(key)
            }
        };
        let mut all: Vec<Thing> = Vec::new();
        for (key, cells) in &tally.items {
            // In the order of the bands and not of their names.
            let known = tally.bands.iter().filter_map(|b| Some((*b, cells.get(b)?)));
            if award.counts_cells() {
                all.extend(known.map(|(band, cell)| of_cells(key, band, vec![(band, cell)])));
            } else {
                let unknown = cells.get("").map(|c| ("", c));
                all.push(of_cells(key, "", known.chain(unknown).collect()));
            }
        }
        // Nobody knows what is missing of something that has no end.
        if tally.totals().missing.is_some() {
            all.extend(self.missing_things(award, filter, &tally).into_iter().map(
                |(key, band)| Thing {
                    band,
                    ..thing(&key)
                },
            ));
        }
        let find = view.find.as_str();
        all.retain(|t| {
            belongs(view.shown, t.status, t.stage)
                && has_all(find, &[&t.key, &t.prefix, &t.name, t.band, t.state()])
        });
        // Numbers of countries say nothing to anybody.
        let by_name = award.items.is_empty() && all.iter().all(|t| !t.name.is_empty());
        let usual = |t: &Thing| match by_name {
            true => (0, t.name.clone()),
            false => in_order(&t.key),
        };
        let place = |band: &str| {
            let all = BANDS.iter().chain([&SATELLITE]);
            all.clone().position(|b| *b == band).unwrap_or(99)
        };
        all.sort_by_cached_key(|t| (usual(t), place(t.band)));
        match view.sort.column {
            "Number" => all.sort_by_cached_key(|t| in_order(&t.key)),
            "Prefix" => all.sort_by(|a, b| a.prefix.cmp(&b.prefix)),
            "Name" => all.sort_by(|a, b| a.name.cmp(&b.name)),
            "Band" => all.sort_by_key(|t| place(t.band)),
            "State" => all.sort_by_key(|t| (t.status, t.stage)),
            "Contacts" => all.sort_by_key(|t| t.contacts.len()),
            "First" => all.sort_by_key(|t| t.first),
            "Last" => all.sort_by_key(|t| t.last),
            "Bands" => all.sort_by_key(|t| t.bands.len()),
            _ if view.own_first => all.sort_by_key(|t| match t.status {
                Status::Worked => 0,
                Status::Confirmed => 1,
                Status::New => 2,
            }),
            _ => {}
        }
        if view.sort.down {
            all.reverse();
        }
        all
    }

    /// What is not worked, and on which band if each of them counts.
    fn missing_things(
        &self,
        award: &Award,
        filter: &Filter,
        tally: &Tally,
    ) -> Vec<(String, &'static str)> {
        if !award.counts_cells() {
            return tally.missing.iter().map(|key| (key.clone(), "")).collect();
        }
        let of_part = filter.part.and_then(|p| award.parts.get(p));
        let of_part = of_part.map(|p| &p.bands).filter(|b| !b.is_empty());
        let bands = match filter.band {
            Some(band) => vec![band],
            None => of_part.unwrap_or(&award.bands).clone(),
        };
        let countries = self.countries();
        // One that is gone cannot be missing on the other bands.
        let is_there = |key: &str| match award.counts {
            Kind::Entity | Kind::CqCountry => {
                key.parse().map_or(true, |n| countries.entity(n).is_some())
            }
            _ => true,
        };
        let mut all = Vec::new();
        for band in bands {
            let worked = tally.items.iter().filter(|(key, _)| is_there(key));
            let worked = worked.filter(|(_, cells)| !cells.contains_key(band));
            let keys = worked.map(|(key, _)| key).chain(&tally.missing);
            all.extend(keys.map(|key| (key.clone(), band)));
        }
        all
    }

    /// The contacts behind the things of a view. Of `Submitted` these are the ones that were submitted.
    pub fn award_contacts(&self, award: &Award, view: &View) -> Rc<Vec<Made>> {
        let log = self.award_log();
        let asked = (award.id.clone(), view.clone());
        if let Some((_, list)) = log.made.borrow().as_ref().filter(|t| t.0 == asked) {
            return list.clone();
        }
        let list = Rc::new(self.make_contacts(award, view, &log));
        *log.made.borrow_mut() = Some((asked, list.clone()));
        list
    }

    fn make_contacts(&self, award: &Award, view: &View, log: &Log) -> Vec<Made> {
        let row = self.row_named(award, view.base, &view.row);
        let mut things = View {
            find: String::new(),
            sort: Sort::default(),
            ..view.clone()
        };
        if view.thing.is_some() {
            // One that was chosen shows everything that it has.
            things.shown = ALL;
        }
        let mut all: Vec<Made> = Vec::new();
        for thing in self.make_things(award, &row.filter, &things, log) {
            if view.thing.as_ref().is_some_and(|t| *t != thing.key) {
                continue;
            }
            let made = thing.contacts.iter().filter_map(|id| {
                let q = log.contact(id)?;
                let (status, stage) = award.standing(q, &row.filter);
                let proofs: Vec<Proof> = Proof::ALL.into_iter().filter(|p| q.has(*p)).collect();
                Some(Made {
                    id: id.clone(),
                    at: q.at,
                    call: q.contact.get("CALL").to_uppercase(),
                    band: q.band.unwrap_or(""),
                    mode: q.contact.mode().to_string(),
                    key: thing.key.clone(),
                    name: thing.name.clone(),
                    proofs: Proofs::of(&proofs),
                    status,
                    stage,
                })
            });
            // A thing that was submitted may have other contacts that were not.
            let shown = match things.shown {
                NEED_QSL | "Worked" => ALL,
                shown => shown,
            };
            let mut made: Vec<Made> = made.filter(|m| belongs(shown, m.status, m.stage)).collect();
            match view.each {
                OLDEST => made.truncate(1),
                NEWEST => _ = made.drain(..made.len().saturating_sub(1)),
                _ => {}
            }
            all.extend(made);
        }
        all.retain(|m| {
            let (proofs, date) = (m.proof_words(), m.date());
            has_all(
                &view.find,
                &[
                    &m.call,
                    &m.name,
                    &m.key,
                    m.band,
                    &m.mode,
                    &date,
                    &proofs,
                    m.state(),
                ],
            )
        });
        let place = |band: &str| BANDS.iter().position(|b| *b == band).unwrap_or(99);
        match view.sort.column {
            "Callsign" => all.sort_by(|a, b| a.call.cmp(&b.call)),
            "Band" => all.sort_by_key(|m| place(m.band)),
            "Mode" => all.sort_by(|a, b| a.mode.cmp(&b.mode)),
            "Number" => all.sort_by_cached_key(|m| in_order(&m.key)),
            "Name" => all.sort_by(|a, b| a.name.cmp(&b.name)),
            "Confirmed by" => all.sort_by_cached_key(Made::proof_words),
            "State" => all.sort_by_key(|m| (m.status, m.stage)),
            "UTC" => all.sort_by_key(|m| m.at % 1_000_000),
            "Date" => all.sort_by_key(|m| m.at),
            // The newest first, as in the logbook.
            _ => all.sort_by_key(|m| std::cmp::Reverse(m.at)),
        }
        if view.sort.down {
            all.reverse();
        }
        all
    }

    /// How many lines each choice of [`SHOWN`](crate::awards::SHOWN) has in the open part.
    pub fn award_line_counts(
        &self,
        award: &Award,
        view: &View,
        part: &str,
    ) -> Rc<Vec<(&'static str, usize)>> {
        let log = self.award_log();
        let view = View {
            sort: Sort::default(),
            shown: ALL,
            ..view.clone()
        };
        let asked = (format!("{part} {}", award.id), view.clone());
        if let Some((_, counts)) = log.counts.borrow().as_ref().filter(|c| c.0 == asked) {
            return counts.clone();
        }
        let choices = std::iter::once(ALL).chain(COLUMNS);
        let counts: Vec<(&'static str, usize)> = if part == CONTACTS {
            let count = |shown| {
                let view = View {
                    shown,
                    ..view.clone()
                };
                (shown, self.make_contacts(award, &view, &log).len())
            };
            choices.map(count).collect()
        } else {
            let filter = match part {
                MATRIX => view.base,
                _ => self.row_named(award, view.base, &view.row).filter,
            };
            let things = self.make_things(award, &filter, &view, &log);
            let count = |shown| {
                let of = things.iter().filter(|t| belongs(shown, t.status, t.stage));
                // The matrix and the map have one line or place for what an award counts on each band.
                let count = match part {
                    MATRIX | MAP => of.map(|t| &t.key).collect::<HashSet<_>>().len(),
                    _ => of.count(),
                };
                (shown, count)
            };
            choices.map(count).collect()
        };
        let counts = Rc::new(counts);
        *log.counts.borrow_mut() = Some((asked, counts.clone()));
        counts
    }

    /// Things down, and across everything, the kinds of modes and all bands with a contact.
    pub fn award_matrix(&self, award: &Award, view: &View) -> Rc<Matrix> {
        let log = self.award_log();
        // The columns are the lines of the totals.
        let view = View {
            row: MIXED.into(),
            thing: None,
            each: EACH_CHOICES[0],
            ..view.clone()
        };
        let asked = (award.id.clone(), view.clone());
        if let Some((_, matrix)) = log.matrix.borrow().as_ref().filter(|t| t.0 == asked) {
            return matrix.clone();
        }
        let base = view.base;
        let mut columns: Vec<(&'static str, Rc<Tally>)> = vec![(MIXED, self.tally(award, base))];
        if base.class.is_none() && base.mode.is_none() {
            for class in Class::ALL {
                let filter = Filter {
                    class: Some(class),
                    ..base
                };
                columns.push((class.label(), self.tally(award, filter)));
            }
        }
        if base.band.is_none() {
            for band in columns[0].1.bands.clone() {
                let filter = Filter {
                    band: Some(band),
                    ..base
                };
                columns.push((band, self.tally(award, filter)));
            }
        }
        let mut seen = HashSet::new();
        let things = self.make_things(award, &base, &view, &log);
        let lines = things
            .into_iter()
            .filter(|t| seen.insert(t.key.clone()))
            .map(|t| Line {
                cells: columns
                    .iter()
                    .map(|(_, tally)| {
                        let there = tally.items.contains_key(&t.key);
                        there.then(|| tally.stage(&t.key))
                    })
                    .collect(),
                key: t.key,
                prefix: t.prefix,
                name: t.name,
            })
            .collect();
        let matrix = Rc::new(Matrix {
            columns: columns.iter().map(|c| c.0).collect(),
            lines,
        });
        *log.matrix.borrow_mut() = Some((asked, matrix.clone()));
        matrix
    }

    /// The number of lines for each choice of [`SHOWN`](crate::awards::SHOWN) in this line of the totals.
    pub fn award_counts(&self, row: &Row) -> Vec<(&'static str, usize)> {
        let t = row.totals;
        let missing = t.missing.unwrap_or(0);
        let numbers = [
            t.worked,
            t.confirmed,
            t.need_qsl,
            missing,
            t.not_submitted,
            t.submitted,
            t.granted,
        ];
        std::iter::once((ALL, t.worked + missing))
            .chain(COLUMNS.into_iter().zip(numbers))
            .collect()
    }

    /// The years with contacts, the newest first.
    pub fn award_years(&self) -> Vec<u32> {
        let log = self.award_log();
        let mut years: Vec<u32> = log.contacts.iter().map(|q| q.date / 10_000).collect();
        years.sort_unstable_by(|a, b| b.cmp(a));
        years.dedup();
        years.retain(|y| *y > 0);
        years
    }

    /// Opens the list behind a number of the totals.
    pub fn open_award_number(&mut self, row: &str, shown: &'static str) {
        self.look_at_row(row);
        self.set_option(crate::awards::SHOWN, shown);
        self.set_option(PART, LIST);
        self.texts.insert(FIND, String::new());
    }

    pub fn look_at_row(&mut self, row: &str) {
        self.awards.look.row = row.into();
        self.awards.look.thing = None;
        self.awards.look.chosen.clear();
    }

    /// Opens the contacts of a thing.
    pub fn open_award_thing(&mut self, key: &str) {
        self.awards.look.thing = Some(key.into());
        self.awards.look.chosen.clear();
        self.set_option(EACH, EACH_CHOICES[0]);
        self.set_option(PART, CONTACTS);
        self.texts.insert(FIND, String::new());
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        PART,
        "Totals has a line for everything, for each kind of mode, for single modes and for each band. Click a number to see what is behind it. List shows countries, zones or whatever the award counts, Contacts the contacts for them, Matrix all of it by mode and band, and Map where all of it is.",
    ),
    (
        EACH,
        "All contacts, or for each country, zone and so on only the first or only the last one.",
    ),
    (
        FIND,
        "A part of the name, number, callsign, band or mode. Several words all have to fit.",
    ),
    (
        crate::awards::PROOFS,
        "Every award says which confirmations it takes. Here you can look at the numbers with others, for example only with LoTW. This changes the counting on this screen and nothing in your logbook.",
    ),
    (
        crate::awards::DAYS,
        "Counts only contacts of one year, or between two days in UTC.",
    ),
    (
        crate::awards::DELETED,
        "Countries that are not on the DXCC list any more still count for the total number if you worked them in their time. Without them you see how many of the present countries you have.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_numbers_as_numbers() {
        let mut keys = vec!["10", "KN41", "9", "JO40"];
        keys.sort_by_key(|k| in_order(k));
        assert_eq!(keys, ["9", "10", "JO40", "KN41"]);
    }

    #[test]
    fn finds_all_words() {
        let texts = ["Fed. Rep. of Germany", "230", "20 m"];
        assert!(has_all("ger 20", &texts) && has_all("", &texts));
        assert!(!has_all("ger 40", &texts));
    }

    #[test]
    fn a_column_lists_what_it_counts() {
        let fits = |shown| belongs(shown, Status::Confirmed, Stage::Submitted);
        let shown: Vec<_> = COLUMNS.into_iter().filter(|c| fits(c)).collect();
        assert_eq!(shown, ["Worked", "Confirmed", "Submitted"]);
        assert!(belongs(NEED_QSL, Status::Worked, Stage::Worked));
        assert!(belongs(MISSING, Status::New, Stage::Worked));
        assert_eq!(day_words(20261224), "2026-12-24");
    }
}
