// SPDX-License-Identifier: MPL-2.0

//! Reads award files and writes them. `awards/README.md` explains them.

use std::collections::HashSet;
use std::fmt::Write;

use toml::{Table, Value};

use super::condition::Condition;
use super::{Award, Part, Satellites, Year, day_number, place};
use crate::lists::{List, cells};
use crate::qso::{Class, Kind, MODES, Proof, band_name, mode_name};

/// The names that a file can have, in the order in which they are written.
pub(super) const NAMES: [&str; 38] = [
    "name",
    "short",
    "about",
    "link",
    "counts",
    "also",
    "field",
    "grid_places",
    "need",
    "levels",
    "need_on",
    "per_band",
    "each_band",
    "band_need",
    "split",
    "bands",
    "without",
    "modes",
    "satellites",
    "repeaters",
    "within",
    "deleted",
    "where",
    "since",
    "until",
    "year",
    "confirm",
    "credit",
    "contacts",
    "per_day",
    "points",
    "list",
    "complete",
    "items_file",
    "numbers",
    "items",
    "same",
    "rows",
];

/// Those of an endorsement.
const ROW_NAMES: [&str; 10] = [
    "label",
    "need",
    "levels",
    "bands",
    "modes",
    "satellites",
    "where",
    "since",
    "until",
    "credit",
];

/// The lists that come with the app, by the names of their files.
const LISTS: [(&str, &str); 2] = [
    ("ffma.csv", include_str!("../../awards/ffma.csv")),
    ("usa-ca.csv", include_str!("../../awards/usa-ca.csv")),
];

/// Reads values out of a table and says what is wrong with them.
struct Reader<'a>(&'a Table);

fn wrong(name: &str, kind: &str) -> String {
    format!("{name} must be {kind}")
}

fn count_of(name: &str, value: &Value) -> Result<usize, String> {
    let number = value.as_integer().and_then(|n| usize::try_from(n).ok());
    let number = number.filter(|n| *n > 0);
    number.ok_or(wrong(name, "a number above 0"))
}

fn band_of(text: &str) -> Result<&'static str, String> {
    band_name(text).ok_or(format!("There is no band \"{text}\""))
}

type Modes = (Vec<Class>, Vec<&'static str>);

impl Reader<'_> {
    fn words(&self, name: &str) -> Result<String, String> {
        match self.0.get(name) {
            None => Ok(String::new()),
            Some(Value::String(t)) => Ok(t.trim().to_string()),
            Some(_) => Err(wrong(name, "text")),
        }
    }

    fn needed(&self, name: &str) -> Result<String, String> {
        match self.words(name)? {
            t if t.is_empty() => Err(format!("{name} is missing")),
            t => Ok(t),
        }
    }

    fn truth(&self, name: &str) -> Result<bool, String> {
        match self.0.get(name) {
            None => Ok(false),
            Some(Value::Boolean(b)) => Ok(*b),
            Some(_) => Err(wrong(name, "true or false")),
        }
    }

    fn number(&self, name: &str) -> Result<Option<usize>, String> {
        self.0.get(name).map(|v| count_of(name, v)).transpose()
    }

    fn list(&self, name: &str) -> Result<&[Value], String> {
        match self.0.get(name) {
            None => Ok(&[]),
            Some(Value::Array(a)) => Ok(a),
            Some(_) => Err(wrong(name, "a list")),
        }
    }

    /// One text is enough where only one is wanted.
    fn texts(&self, name: &str) -> Result<Vec<&str>, String> {
        if let Some(Value::String(one)) = self.0.get(name) {
            return Ok(vec![one]);
        }
        let all = self.list(name)?.iter();
        let all = all.map(|v| v.as_str().ok_or(wrong(name, "a list of texts")));
        all.collect()
    }

    fn numbers(&self, name: &str) -> Result<Vec<usize>, String> {
        let all = self.list(name)?.iter().map(|v| count_of(name, v));
        let mut all = all.collect::<Result<Vec<_>, _>>()?;
        all.sort_unstable();
        Ok(all)
    }

    fn table(&self, name: &str) -> Result<Vec<(&str, &Value)>, String> {
        match self.0.get(name) {
            None => Ok(Vec::new()),
            Some(Value::Table(t)) => Ok(t.iter().map(|(k, v)| (k.as_str(), v)).collect()),
            Some(_) => Err(wrong(name, "a table")),
        }
    }

    fn named(&self, name: &str) -> Result<Vec<(String, String)>, String> {
        let all = self.table(name)?.into_iter().map(|(k, v)| {
            let text = v.as_str().ok_or(wrong(name, "a table of texts"))?;
            Ok((k.to_uppercase(), text.to_string()))
        });
        all.collect()
    }

    fn bands(&self, name: &str) -> Result<Vec<&'static str>, String> {
        self.texts(name)?.into_iter().map(band_of).collect()
    }

    fn modes(&self) -> Result<Modes, String> {
        let mut all: Modes = Default::default();
        for text in self.texts("modes")? {
            if let Some(class) = Class::named(text) {
                all.0.push(class);
            } else if let Some(mode) = mode_name(text) {
                all.1.push(mode);
            } else {
                let known = MODES.join(", ");
                return Err(format!(
                    "modes can be Phone, CW, Digital and one of {known}, not \"{text}\""
                ));
            }
        }
        Ok(all)
    }

    /// A day such as 1945-11-15, which is kept as 19451115.
    fn day(&self, name: &str) -> Result<String, String> {
        let day = self.words(name)?.replace('-', "");
        match day.is_empty() || day.len() == 8 && day.bytes().all(|b| b.is_ascii_digit()) {
            true => Ok(day),
            false => Err(wrong(name, "a date such as 1945-11-15")),
        }
    }

    fn satellites(&self) -> Result<Option<Satellites>, String> {
        let words = self.words("satellites")?;
        let found = Satellites::ALL.into_iter().find(|s| s.name() == words);
        match (words.is_empty(), found) {
            (true, _) => Ok(None),
            (_, Some(found)) => Ok(Some(found)),
            _ => Err(wrong("satellites", "yes, no, only or apart")),
        }
    }

    fn conditions(&self) -> Result<Vec<Condition>, String> {
        self.texts("where")?
            .into_iter()
            .map(Condition::read)
            .collect()
    }

    fn only(&self, names: &[&str], what: &str) -> Result<(), String> {
        match self.0.keys().find(|k| !names.contains(&k.as_str())) {
            Some(name) => Err(format!(
                "There is no \"{name}\" in {what}. Possible: {}",
                names.join(", ")
            )),
            None => Ok(()),
        }
    }
}

fn part(value: &Value) -> Result<Part, String> {
    let table = value
        .as_table()
        .ok_or(wrong("rows", "tables, each below [[rows]]"))?;
    let read = Reader(table);
    read.only(&ROW_NAMES, "a row")?;
    let (modes, single_modes) = read.modes()?;
    Ok(Part {
        label: read.needed("label")?,
        need: read.number("need")?,
        levels: read.numbers("levels")?,
        bands: read.bands("bands")?,
        modes,
        single_modes,
        satellites: read.satellites()?,
        conditions: read.conditions()?,
        since: read.day("since")?,
        until: read.day("until")?,
        credit: read.words("credit")?.to_uppercase(),
    })
}

/// Reads a list of what there is: a line for each, its key first, then its name if it has one, as in a CSV file. Lines
/// that begin with # are remarks.
pub(super) fn items(text: &str) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let lines = text.trim_start_matches('\u{feff}').lines();
    let lines = lines.filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
    let line = |line: &str| {
        let by_tab = line.contains('\t');
        let mut parts = match by_tab {
            true => line.split('\t').map(String::from).collect(),
            false => cells(line),
        }
        .into_iter();
        let key = parts.next()?.trim().to_uppercase();
        Some((key, parts.next().unwrap_or_default().trim().to_string()))
    };
    let all = lines.filter_map(line).filter(|i| !i.0.is_empty());
    all.filter(|i| seen.insert(i.0.clone())).collect()
}

impl Award {
    /// Reads a file that stands for itself, or uses a list that comes with the app.
    pub fn read(id: &str, text: &str) -> Result<Self, String> {
        Self::read_with(id, text, |_| None)
    }

    /// Reads a file. `beside` gives the text of a list that is beside it, by its name.
    pub fn read_with(
        id: &str,
        text: &str,
        beside: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, String> {
        let all: Table = text
            .parse()
            .map_err(|e: toml::de::Error| e.message().to_string())?;
        let read = Reader(&all);
        read.only(&NAMES, "an award")?;
        let kind = |text: &str, name: &str| {
            Kind::named(text)
                .ok_or_else(|| format!("{name} cannot be \"{text}\". Possible: {}", Kind::names()))
        };
        let counts = kind(&read.needed("counts")?, "counts")?;
        let also = read.texts("also")?.into_iter().map(|t| kind(t, "also"));
        let (modes, single_modes) = read.modes()?;
        let proof = |t: &str| {
            let mut all = Proof::ALL.into_iter();
            all.find(|p| p.label().eq_ignore_ascii_case(t))
                .ok_or("confirm can have card, LoTW, eQSL and DCL")
        };
        let within = read.list("within")?.iter();
        let within = within.map(|v| v.as_integer().and_then(|n| u16::try_from(n).ok()));
        let within: Option<Vec<u16>> = within.collect();
        let mut items = read.named("items")?;
        items.sort();
        let items_file = read.words("items_file")?;
        if !items_file.is_empty() && (all.contains_key("items") || all.contains_key("numbers")) {
            return Err("Either items_file, items or numbers says what there is".into());
        }
        let listed = match items_file.is_empty() {
            true => Vec::new(),
            false => {
                let own = || {
                    LISTS
                        .iter()
                        .find(|l| l.0 == items_file)
                        .map(|l| l.1.to_string())
                };
                let text = beside(&items_file).or_else(own);
                let text =
                    text.ok_or(format!("The file \"{items_file}\" is not beside the award"))?;
                let listed = self::items(&text);
                if listed.is_empty() {
                    return Err(format!("There is nothing in the file \"{items_file}\""));
                }
                listed
            }
        };
        let numbers = read.number("numbers")?;
        let mut band_need = Vec::new();
        for (name, value) in read.table("band_need")? {
            band_need.push((band_of(name)?, count_of("band_need", value)?));
        }
        band_need.sort_by_key(|b| place(b.0));
        let mut need_on = Vec::new();
        for (name, value) in read.table("need_on")? {
            let known = band_name(name)
                .or(Class::named(name).map(Class::label))
                .or(mode_name(name))
                .ok_or(format!("There is no band or mode \"{name}\""))?;
            need_on.push((known, count_of("need_on", value)?));
        }
        let source = read.words("list")?;
        let split = match all.contains_key("split") {
            false => super::SPLIT.to_vec(),
            true => {
                let one = |t: &str| super::SPLIT.into_iter().find(|s| *s == t);
                let all: Option<Vec<_>> = read.texts("split")?.into_iter().map(one).collect();
                all.ok_or(wrong("split", "a list with some of class, mode and band"))?
            }
        };
        let award = Self {
            id: id.into(),
            name: read.needed("name")?,
            short: read.needed("short")?,
            about: read.words("about")?,
            link: read.words("link")?,
            counts,
            also: also.collect::<Result<_, _>>()?,
            field: read.words("field")?.to_uppercase(),
            grid_places: match read.number("grid_places")? {
                None => 4,
                Some(n @ (2 | 4 | 6)) => n,
                _ => return Err(wrong("grid_places", "2, 4 or 6")),
            },
            need: read.number("need")?,
            levels: read.numbers("levels")?,
            need_on,
            per_band: read.truth("per_band")?,
            each_band: read.truth("each_band")?,
            band_need,
            split,
            bands: read.bands("bands")?,
            without: read.bands("without")?,
            modes,
            single_modes,
            within: within.ok_or(wrong("within", "a list of DXCC numbers"))?,
            satellites: read.satellites()?.unwrap_or_default(),
            repeaters: read.truth("repeaters")?,
            deleted: match read.words("deleted")?.as_str() {
                "" | "yes" => true,
                "no" => false,
                _ => return Err(wrong("deleted", "yes or no")),
            },
            conditions: read.conditions()?,
            since: read.day("since")?,
            until: read.day("until")?,
            year: match all.get("year") {
                None => Year::All,
                Some(Value::String(t)) if t == "each" => Year::Each,
                Some(Value::Integer(n @ 1900..=9999)) => Year::Only(*n as u16),
                _ => return Err(wrong("year", "\"each\" or a number such as 2026")),
            },
            confirm: read
                .texts("confirm")?
                .into_iter()
                .map(proof)
                .collect::<Result<_, _>>()?,
            credit: read.words("credit")?.to_uppercase(),
            contacts: read.number("contacts")?.unwrap_or(1),
            per_day: read.truth("per_day")?,
            points: read.truth("points")?,
            list: match source.is_empty() {
                true => None,
                false => {
                    let names = List::ALL.map(List::label).join(", ");
                    Some(List::named(&source).ok_or(format!("list can be {names}"))?)
                }
            },
            complete: read.truth("complete")?,
            items: {
                items.extend(listed);
                if let Some(last) = numbers {
                    items.extend((1..=last.min(1000)).map(|n| (n.to_string(), String::new())));
                }
                items
            },
            items_file,
            same: read
                .named("same")?
                .into_iter()
                .map(|(k, v)| (k, v.to_uppercase()))
                .collect(),
            parts: read
                .list("rows")?
                .iter()
                .map(part)
                .collect::<Result<_, _>>()?,
        };
        award.check()?;
        Ok(award)
    }

    /// What does not fit together, though each line for itself is right.
    fn check(&self) -> Result<(), String> {
        if self.each_band && (self.bands.is_empty() || self.need.is_none()) {
            return Err("With each_band there must be bands and need".into());
        }
        if self.points && self.list.is_none() {
            return Err("Points come from a list, so list must be there".into());
        }
        if self.complete && self.list.is_none() {
            return Err("With complete there must be a list".into());
        }
        let by_field = self.counts == Kind::Field || self.also.contains(&Kind::Field);
        if by_field == self.field.is_empty() {
            return Err(
                "field names the field of ADIF for counts = \"field\", and only for it".into(),
            );
        }
        let days = [day_number(&self.since), day_number(&self.until)];
        if days[1] != 0 && days[0] > days[1] {
            return Err("until is before since".into());
        }
        let mut labels: Vec<String> = self.parts.iter().map(|p| p.label.to_lowercase()).collect();
        labels.sort();
        if labels.windows(2).any(|l| l[0] == l[1]) {
            return Err("Two rows have the same label".into());
        }
        if self.link.contains(char::is_whitespace)
            || !self.link.is_empty() && !self.link.starts_with("https://")
        {
            return Err(wrong("link", "an address with https://"));
        }
        Ok(())
    }

    /// The file of this award, which [`Award::read`] reads as the same award.
    pub fn text(&self) -> String {
        let mut lines = String::new();
        let mut add = |name: &str, value: Value| {
            let _ = writeln!(lines, "{name} = {value}");
        };
        let text = |t: &str| Value::String(t.into());
        let list = |all: Vec<Value>| Value::Array(all);
        let number = |n: usize| Value::Integer(n as i64);
        for (name, words) in [
            ("name", &self.name),
            ("short", &self.short),
            ("about", &self.about),
            ("link", &self.link),
        ] {
            if !words.is_empty() {
                add(name, text(words));
            }
        }
        add("counts", text(self.counts.name()));
        if !self.also.is_empty() {
            add(
                "also",
                list(self.also.iter().map(|k| text(k.name())).collect()),
            );
        }
        if !self.field.is_empty() {
            add("field", text(&self.field));
        }
        if self.grid_places != 4 {
            add("grid_places", number(self.grid_places));
        }
        if let Some(need) = self.need {
            add("need", number(need));
        }
        if !self.levels.is_empty() {
            add(
                "levels",
                list(self.levels.iter().map(|n| number(*n)).collect()),
            );
        }
        for (name, on) in [
            ("per_band", self.per_band),
            ("each_band", self.each_band),
            ("repeaters", self.repeaters),
            ("per_day", self.per_day),
            ("points", self.points),
            ("complete", self.complete),
        ] {
            if on {
                add(name, Value::Boolean(true));
            }
        }
        if self.split != super::SPLIT {
            add("split", list(self.split.iter().map(|t| text(t)).collect()));
        }
        limits(
            &mut add,
            &self.bands,
            &self.modes,
            &self.single_modes,
            &self.conditions,
        );
        if !self.without.is_empty() {
            add(
                "without",
                list(self.without.iter().map(|b| text(b)).collect()),
            );
        }
        if self.satellites != Satellites::Yes {
            add("satellites", text(self.satellites.name()));
        }
        if !self.within.is_empty() {
            let all = self.within.iter().map(|n| number(usize::from(*n)));
            add("within", list(all.collect()));
        }
        if !self.deleted {
            add("deleted", text("no"));
        }
        for (name, day) in [("since", &self.since), ("until", &self.until)] {
            if !day.is_empty() {
                add(name, text(&dashed(day)));
            }
        }
        match self.year {
            Year::All => {}
            Year::Each => add("year", text("each")),
            Year::Only(year) => add("year", number(usize::from(year))),
        }
        if !self.confirm.is_empty() {
            add(
                "confirm",
                list(self.confirm.iter().map(|p| text(p.label())).collect()),
            );
        }
        if !self.credit.is_empty() {
            add("credit", text(&self.credit));
        }
        if self.contacts > 1 {
            add("contacts", number(self.contacts));
        }
        if let Some(source) = self.list {
            add("list", text(source.label()));
        }
        // What is in the list beside the award need not be here too.
        let mut items = self.items.as_slice();
        if !self.items_file.is_empty() {
            add("items_file", text(&self.items_file));
            items = &[];
        }
        let is_number = |(at, item): (usize, &(String, String))| {
            item.1.is_empty() && item.0 == (at + 1).to_string()
        };
        if !items.is_empty() && items.iter().enumerate().all(is_number) {
            add("numbers", number(items.len()));
            items = &[];
        }
        let mut table = |name: &str, all: Vec<(&str, Value)>| {
            if !all.is_empty() {
                let _ = write!(lines, "\n[{name}]\n");
            }
            for (key, value) in all {
                let _ = writeln!(lines, "{} = {value}", key_text(key));
            }
        };
        let counts = |all: &[(&'static str, usize)]| {
            all.iter()
                .map(|(b, n)| (*b, number(*n)))
                .collect::<Vec<_>>()
        };
        table("need_on", counts(&self.need_on));
        table("band_need", counts(&self.band_need));
        table(
            "items",
            items.iter().map(|(k, v)| (k.as_str(), text(v))).collect(),
        );
        table(
            "same",
            self.same
                .iter()
                .map(|(k, v)| (k.as_str(), text(v)))
                .collect(),
        );
        for part in &self.parts {
            lines.push_str("\n[[rows]]\n");
            let mut add = |name: &str, value: Value| {
                let _ = writeln!(lines, "{name} = {value}");
            };
            add("label", text(&part.label));
            if let Some(need) = part.need {
                add("need", number(need));
            }
            if !part.levels.is_empty() {
                add(
                    "levels",
                    list(part.levels.iter().map(|n| number(*n)).collect()),
                );
            }
            limits(
                &mut add,
                &part.bands,
                &part.modes,
                &part.single_modes,
                &part.conditions,
            );
            if let Some(satellites) = part.satellites {
                add("satellites", text(satellites.name()));
            }
            for (name, day) in [("since", &part.since), ("until", &part.until)] {
                if !day.is_empty() {
                    add(name, text(&dashed(day)));
                }
            }
            if !part.credit.is_empty() {
                add("credit", text(&part.credit));
            }
        }
        lines
    }
}

/// What an award and an endorsement both can have.
fn limits(
    add: &mut impl FnMut(&str, Value),
    bands: &[&'static str],
    modes: &[Class],
    single_modes: &[&'static str],
    conditions: &[Condition],
) {
    let mut list = |name: &str, all: Vec<String>| {
        if !all.is_empty() {
            add(
                name,
                Value::Array(all.into_iter().map(Value::String).collect()),
            );
        }
    };
    list("bands", bands.iter().map(|b| b.to_string()).collect());
    let modes = modes
        .iter()
        .map(|m| m.label())
        .chain(single_modes.iter().copied());
    list("modes", modes.map(String::from).collect());
    list(
        "where",
        conditions.iter().map(Condition::to_string).collect(),
    );
}

/// 19451115 as 1945-11-15.
fn dashed(day: &str) -> String {
    match (day.get(..4), day.get(4..6), day.get(6..)) {
        (Some(year), Some(month), Some(day)) => format!("{year}-{month}-{day}"),
        _ => day.into(),
    }
}

/// A key with quotation marks where TOML wants them.
fn key_text(key: &str) -> String {
    let is_bare = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    match !key.is_empty() && key.chars().all(is_bare) {
        true => key.into(),
        false => Value::String(key.into()).to_string(),
    }
}
