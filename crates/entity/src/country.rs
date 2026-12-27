// SPDX-License-Identifier: MPL-2.0

//! Finds the country of a callsign in the country file of AD1C, see `data/README.md`.

use std::collections::HashMap;

use crate::exception::Exception;

const FILE: &str = include_str!("../data/cty.csv");
/// The entities that ARRL has taken from its list, and the first days of some that are on it. See `data/README.md`.
const DELETED: &str = include_str!("../data/deleted.csv");
const STARTS: &str = include_str!("../data/starts.csv");

/// A DXCC entity, or a part of one that counts for itself in some awards of CQ and DARC.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    /// The number of ARRL, as in ADIF. A part has that of the entity it belongs to.
    pub number: u16,
    pub name: String,
    /// The usual prefix, which is also a short name.
    pub prefix: String,
    /// Two letters, such as EU.
    pub continent: String,
    pub cq: u8,
    pub itu: u8,
    /// Degrees, north and east positive.
    pub latitude: f64,
    pub longitude: f64,
    /// The first and the last day on which contacts count for it, such as 19901002, if the list of ARRL has one.
    pub start: Option<u32>,
    pub end: Option<u32>,
}

/// What differs for some callsigns of an entity.
#[derive(Clone, Debug, Default)]
struct Mark {
    entity: usize,
    part: Option<usize>,
    cq: Option<u8>,
    itu: Option<u8>,
    continent: Option<String>,
    place: Option<(f64, f64)>,
}

/// Where a callsign is, as far as its letters tell.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub entity: &'a Entity,
    /// Such as Sicily or Shetland.
    pub part: Option<&'a Entity>,
    pub continent: &'a str,
    pub cq: u8,
    pub itu: u8,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone)]
pub struct Countries {
    /// Sorted by name.
    entities: Vec<Entity>,
    /// Sorted by name too.
    deleted: Vec<Entity>,
    /// Prefixes that belonged to a deleted entity while it was there.
    earlier: Vec<(String, u16)>,
    /// What the person knows better.
    own: Vec<Exception>,
    /// Callsigns with the number that somebody typed for a contact.
    typed: HashMap<String, u16>,
    parts: Vec<Entity>,
    calls: HashMap<String, Mark>,
    prefixes: HashMap<String, Mark>,
    /// The date of the file, such as 20261224.
    version: String,
}

/// Takes what stands between two signs out of a text.
fn cut(text: &mut String, open: char, shut: char) -> Option<String> {
    let start = text.find(open)?;
    let end = start + 1 + text[start + 1..].find(shut)?;
    let inside = text[start + 1..end].to_string();
    text.replace_range(start..=end, "");
    Some(inside)
}

/// What is added to a callsign without another country being meant.
fn says_nothing(part: &str) -> bool {
    matches!(
        part,
        "P" | "M"
            | "A"
            | "B"
            | "QRP"
            | "QRPP"
            | "LH"
            | "LGT"
            | "LS"
            | "FF"
            | "PM"
            | "R"
            | "T"
            | "J"
            | "BCN"
    )
}

/// The callsign or prefix that tells the place, or nothing for somebody at sea or in the air.
fn telling(call: &str) -> Option<String> {
    let mut parts: Vec<&str> = call.split('/').filter(|p| !p.is_empty()).collect();
    if parts.iter().skip(1).any(|p| matches!(*p, "MM" | "AM")) {
        return None;
    }
    // On Mount Athos.
    if parts.len() == 2 && parts[1] == "A" && parts[0].starts_with("SV") {
        return Some("SV/A".into());
    }
    while parts.len() > 1 && parts.last().is_some_and(|p| says_nothing(p)) {
        parts.pop();
    }
    let [first, .., last] = parts[..] else {
        return parts.first().map(|p| p.to_string());
    };
    // Another district: W1AW/4 is as W4AW.
    if last.len() == 1 && last.as_bytes()[0].is_ascii_digit() {
        let mut digits = first.char_indices().filter(|c| c.1.is_ascii_digit());
        let after_letter = digits.rfind(|c| c.0 > 0);
        return Some(match after_letter {
            Some((at, _)) => format!("{}{last}{}", &first[..at], &first[at + 1..]),
            None => first.into(),
        });
    }
    let shorter = if last.len() < first.len() {
        last
    } else {
        first
    };
    Some(shorter.into())
}

/// Today in UTC, such as 20261224.
fn today() -> u32 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    day_of(since.map_or(0, |s| s.as_secs() / 86_400))
}

/// The day so many days after the beginning of 1970.
fn day_of(days: u64) -> u32 {
    // Years that start in March put the leap day at the end.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (month, later) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    ((era * 400 + year + later) * 10_000 + month * 100 + date) as u32
}

/// A callsign without what is added to it when somebody is only on the way.
fn at_home(call: &str) -> &str {
    let mut call = call;
    while let Some((rest, last)) = call.rsplit_once('/')
        && says_nothing(last)
    {
        call = rest;
    }
    call
}

/// The table of deleted entities, and the prefixes of each.
fn read_deleted() -> (Vec<Entity>, Vec<(String, u16)>) {
    let (mut all, mut prefixes) = (Vec::new(), Vec::new());
    for line in DELETED.lines().skip(1) {
        // Names with a comma stand in quotation marks.
        let (number, rest) = line.split_once(',').unwrap_or_default();
        let (name, rest) = match rest.strip_prefix('"') {
            Some(rest) => rest.split_once("\",").unwrap_or_default(),
            None => rest.split_once(',').unwrap_or_default(),
        };
        let cells: Vec<&str> = rest.split(',').collect();
        let [prefix, continent, cq, itu, north, east, start, end, calls] = cells[..] else {
            continue;
        };
        let number = number.parse().unwrap_or(0);
        let degrees = |t: &str| t.parse().unwrap_or(0.0);
        all.push(Entity {
            number,
            name: name.into(),
            prefix: prefix.into(),
            continent: continent.into(),
            cq: cq.parse().unwrap_or(0),
            itu: itu.parse().unwrap_or(0),
            latitude: degrees(north),
            longitude: degrees(east),
            start: start.parse().ok(),
            end: end.parse().ok(),
        });
        prefixes.extend(calls.split_whitespace().map(|p| (p.to_string(), number)));
    }
    all.sort_by(|a, b| a.name.cmp(&b.name));
    // The longest one counts.
    prefixes.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
    (all, prefixes)
}

impl Default for Countries {
    fn default() -> Self {
        Self::read(FILE).expect("the country file that comes with the app is complete")
    }
}

impl Countries {
    /// Reads a country file in the CSV form.
    pub fn read(text: &str) -> Result<Self, String> {
        let (deleted, earlier) = read_deleted();
        let starts: HashMap<u16, u32> = STARTS
            .lines()
            .filter_map(|l| l.split_once(','))
            .filter_map(|(number, day)| Some((number.parse().ok()?, day.parse().ok()?)))
            .collect();
        let mut new = Self {
            entities: Vec::new(),
            deleted,
            earlier,
            own: Vec::new(),
            typed: HashMap::new(),
            parts: Vec::new(),
            calls: HashMap::new(),
            prefixes: HashMap::new(),
            version: String::new(),
        };
        let mut lines = Vec::new();
        for (i, line) in text.lines().enumerate().filter(|l| !l.1.trim().is_empty()) {
            let wrong = || format!("Line {} is not one of a country file", i + 1);
            let fields: Vec<&str> = line.trim().splitn(10, ',').collect();
            let [
                prefix,
                name,
                number,
                continent,
                cq,
                itu,
                north,
                west,
                _,
                all,
            ] = fields[..]
            else {
                return Err(wrong());
            };
            let is_part = prefix.starts_with('*');
            let number = number.parse().map_err(|_| wrong())?;
            let entity = Entity {
                number,
                name: name.into(),
                prefix: prefix.trim_start_matches('*').to_uppercase(),
                continent: continent.into(),
                cq: cq.parse().map_err(|_| wrong())?,
                itu: itu.parse().map_err(|_| wrong())?,
                latitude: north.parse().map_err(|_| wrong())?,
                // West is positive there.
                longitude: 0.0 - west.parse::<f64>().map_err(|_| wrong())?,
                start: starts.get(&number).copied().filter(|_| !is_part),
                end: None,
            };
            match is_part {
                true => new.parts.push(entity),
                false => new.entities.push(entity),
            }
            lines.push((is_part, all));
        }
        if new.entities.len() < 300 {
            return Err(format!(
                "There are only {} countries in it",
                new.entities.len()
            ));
        }
        let (mut entity, mut part) = (0, 0);
        // A part comes last, because its callsigns can also be in the list of the whole.
        let mut later = Vec::new();
        for (is_part, all) in lines {
            let mark = if is_part {
                part += 1;
                let number = new.parts[part - 1].number;
                let whole = new.entities.iter().position(|e| e.number == number);
                Mark {
                    entity: whole.ok_or("A part of no country is in it")?,
                    part: Some(part - 1),
                    ..Mark::default()
                }
            } else {
                entity += 1;
                Mark {
                    entity: entity - 1,
                    ..Mark::default()
                }
            };
            match is_part {
                true => later.push((mark, all)),
                false => new.add(&mark, all),
            }
        }
        for (mark, all) in later {
            new.add(&mark, all);
        }
        for e in &new.entities {
            // Such as 3D2/R, which people also write in the log.
            let of = |x: &Entity| x.number == e.number;
            let entity = new.entities.iter().position(of).unwrap_or(0);
            new.prefixes.entry(e.prefix.clone()).or_insert(Mark {
                entity,
                ..Mark::default()
            });
        }
        Ok(new)
    }

    fn add(&mut self, mark: &Mark, all: &str) {
        for word in all.trim_end_matches(';').split_whitespace() {
            let mut word = word.to_uppercase();
            if let Some(version) = word.strip_prefix("=VER")
                && version.len() == 8
                && version.bytes().all(|b| b.is_ascii_digit())
            {
                self.version = version.into();
                continue;
            }
            let mut mark = mark.clone();
            mark.cq = cut(&mut word, '(', ')').and_then(|t| t.parse().ok());
            mark.itu = cut(&mut word, '[', ']').and_then(|t| t.parse().ok());
            mark.continent = cut(&mut word, '{', '}');
            mark.place = cut(&mut word, '<', '>').and_then(|t| {
                let (north, west) = t.split_once('/')?;
                Some((north.parse().ok()?, 0.0 - west.parse::<f64>().ok()?))
            });
            cut(&mut word, '~', '~');
            match word.strip_prefix('=') {
                Some(call) => self.calls.insert(call.into(), mark),
                None => self.prefixes.insert(word, mark),
            };
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// All DXCC entities that exist today, by name.
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// What counts for itself only in some awards.
    pub fn parts(&self) -> &[Entity] {
        &self.parts
    }

    pub fn entity(&self, number: u16) -> Option<&Entity> {
        self.entities.iter().find(|e| e.number == number)
    }

    /// The entities that ARRL has taken from its list, by name.
    pub fn deleted(&self) -> &[Entity] {
        &self.deleted
    }

    /// An entity that exists today or did once.
    pub fn known(&self, number: u16) -> Option<&Entity> {
        let was = || self.deleted.iter().find(|e| e.number == number);
        self.entity(number).or_else(was)
    }

    /// The prefixes of each entity, by its number and in order.
    pub fn prefixes(&self) -> HashMap<u16, Vec<&str>> {
        let mut all: HashMap<u16, Vec<&str>> = HashMap::new();
        let now = self.prefixes.iter();
        let now = now.map(|(p, mark)| (p, self.entities[mark.entity].number));
        for (prefix, number) in now.chain(self.earlier.iter().map(|e| (&e.0, e.1))) {
            all.entry(number).or_default().push(prefix);
        }
        all.values_mut().for_each(|p| p.sort_unstable());
        all
    }

    /// What the person knows better than the file.
    pub fn own(&self) -> &[Exception] {
        &self.own
    }

    pub fn set_own(&mut self, own: Vec<Exception>) {
        self.own = own;
    }

    /// The own exception for a callsign that counts on a day such as 20261224.
    pub fn exception(&self, call: &str, day: u32) -> Option<&Exception> {
        let call = call.trim().to_uppercase();
        let of = |call: &str| {
            let same = |e: &&Exception| e.call == call && e.holds_on(day);
            self.own.iter().find(same)
        };
        of(&call).or_else(|| of(at_home(&call)))
    }

    /// The DXCC numbers that somebody typed for contacts, each with its callsign and day, for [`Countries::set_typed`].
    /// Only what differs from the country file is taken, because the app writes the number of the file into contacts by
    /// itself. The last contact with a callsign counts.
    pub fn typed_in<'a>(
        &self,
        contacts: impl IntoIterator<Item = (&'a str, u32, u16)>,
    ) -> HashMap<String, u16> {
        let mut typed = HashMap::new();
        for (call, day, number) in contacts {
            let call = call.trim().to_uppercase();
            let day = if day > 0 { day } else { today() };
            let found = self.look_on(&call, day).map(|p| p.entity.number);
            match found != Some(number) && self.entity(number).is_some() {
                true => typed.insert(at_home(&call).to_string(), number),
                false => typed.remove(at_home(&call)),
            };
        }
        typed
    }

    pub fn set_typed(&mut self, typed: HashMap<String, u16>) {
        self.typed = typed;
    }

    /// Finds the place of a callsign today, also of one such as DL/W1AW/P.
    pub fn find(&self, call: &str) -> Option<Place<'_>> {
        self.find_on(call, today())
    }

    /// Finds the place of a callsign on a day such as 19851224: first what the person knows better, then the country
    /// file, or the entity that had the prefix at that time.
    pub fn find_on(&self, call: &str, day: u32) -> Option<Place<'_>> {
        let call = call.trim().to_uppercase();
        if let Some(own) = self.exception(&call, day) {
            let mut place = self.put(own.dxcc, &call, day)?;
            place.cq = own.cq.unwrap_or(place.cq);
            place.itu = own.itu.unwrap_or(place.itu);
            return Some(place);
        }
        if let Some(number) = self.typed.get(at_home(&call))
            // Somebody at sea is in no country with the same callsign.
            && telling(&call).is_some()
        {
            return self.put(*number, &call, day);
        }
        self.look_on(&call, day)
    }

    /// A callsign in a country that somebody else has said.
    fn put(&self, number: u16, call: &str, day: u32) -> Option<Place<'_>> {
        let entity = self.known(number)?;
        // If the file says the same it knows more, such as the zone.
        let found = self.look_on(call, day);
        let found = found.filter(|p| p.entity.number == number);
        Some(found.unwrap_or(Self::whole(entity)))
    }

    /// Somewhere in an entity.
    fn whole(entity: &Entity) -> Place<'_> {
        Place {
            entity,
            part: None,
            continent: &entity.continent,
            cq: entity.cq,
            itu: entity.itu,
            latitude: entity.latitude,
            longitude: entity.longitude,
        }
    }

    fn look_on(&self, call: &str, day: u32) -> Option<Place<'_>> {
        let was_there =
            |e: &Entity| e.start.is_none_or(|s| s <= day) && e.end.is_some_and(|end| day <= end);
        let earlier = || {
            let telling = telling(call)?;
            let belonged = |e: &&(String, u16)| {
                telling.starts_with(&e.0) && self.known(e.1).is_some_and(was_there)
            };
            self.known(self.earlier.iter().find(belonged)?.1)
        };
        // All of them ended before 2017, so nothing is looked up for the spots of today.
        if day < 20_170_000
            && let Some(entity) = earlier()
        {
            return Some(Self::whole(entity));
        }
        self.look(call)
    }

    /// What the country file says about a callsign in capitals.
    fn look(&self, call: &str) -> Option<Place<'_>> {
        // The second kind is a place such as 3D2/R.
        let whole = || self.prefixes.get(call).filter(|_| call.contains('/'));
        if let Some(mark) = self.calls.get(call).or_else(whole) {
            return Some(self.place(mark));
        }
        let telling = telling(call)?;
        if let Some(mark) = self.calls.get(&telling) {
            return Some(self.place(mark));
        }
        // On Guantanamo they have two letters after KG4, everybody else with it is in the USA.
        let telling = match telling.strip_prefix("KG4") {
            Some(rest) if !matches!(rest.len(), 0 | 2) => format!("K4{rest}"),
            _ => telling,
        };
        let mark = (1..=telling.len())
            .rev()
            .filter_map(|end| telling.get(..end))
            .find_map(|start| self.prefixes.get(start))?;
        Some(self.place(mark))
    }

    fn place<'a>(&'a self, mark: &'a Mark) -> Place<'a> {
        let entity = &self.entities[mark.entity];
        let part = mark.part.map(|p| &self.parts[p]);
        let usual = part.unwrap_or(entity);
        let (latitude, longitude) = mark.place.unwrap_or((usual.latitude, usual.longitude));
        Place {
            entity,
            part,
            continent: mark.continent.as_deref().unwrap_or(&usual.continent),
            cq: mark.cq.unwrap_or(usual.cq),
            itu: mark.itu.unwrap_or(usual.itu),
            latitude,
            longitude,
        }
    }
}

/// The prefix as the WPX award of CQ counts it, such as DL0 of DL0XYZ or W4 of W1AW/4.
pub fn prefix(call: &str) -> Option<String> {
    let telling = telling(&call.trim().to_uppercase())?;
    if telling.is_empty() || !telling.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let digit = telling
        .rfind(|c: char| c.is_ascii_digit())
        .filter(|p| *p > 0);
    Some(match digit {
        Some(at) => telling[..=at].into(),
        // Such as RAEM, or DL of DL/W1AW.
        None => format!("{}0", &telling[..telling.len().min(2)]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_every_entity_once() {
        let all = Countries::default();
        assert_eq!(all.entities().len(), 340);
        assert_eq!(all.version(), "20261224");
        let mut numbers: Vec<u16> = all.entities().iter().map(|e| e.number).collect();
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), 340);
        assert_eq!(all.entity(230).unwrap().prefix, "DL");
        assert!(all.entity(999).is_none());
    }

    #[test]
    fn finds_the_country_of_a_callsign() {
        let all = Countries::default();
        for (call, number) in [
            ("DL0XYZ", 230),
            ("ta0abc", 390),
            ("SV0AA", 236),
            ("SV2ASP/A", 180),
            ("SV1XYZ/A", 180),
            ("SV9ABC", 40),
            ("W1AW", 291),
            ("KH6ABC", 110),
            ("W1AW/KH6", 110),
            ("KH6/W1AW/P", 110),
            ("DL/W1AW", 230),
            ("OE/DL1ABC/P", 206),
            ("KG4AB", 105),
            ("KG4ABC", 291),
            ("KG4A", 291),
            ("G4ABC/QRP", 223),
            ("VP2E/K1ABC", 12),
            ("RA9ABC", 15),
            ("3D2/R", 460),
            ("9A1AA", 497),
            ("IT9ABC", 248),
        ] {
            let found = all.find(call).map(|p| p.entity.number);
            assert_eq!(found, Some(number), "{call}");
        }
        for nothing in [
            "DL1ABC/MM",
            "DL1ABC/AM",
            "",
            "/",
            "Q1ABC",
            "\u{e9}\u{e9}",
            "1",
            "///P",
        ] {
            assert!(all.find(nothing).is_none(), "{nothing}");
        }
    }

    #[test]
    fn knows_zones_that_differ_inside_of_a_country() {
        let all = Countries::default();
        let zones = |call| all.find(call).map(|p| (p.cq, p.itu)).unwrap();
        assert_eq!(zones("DL1ABC"), (14, 28));
        assert_eq!(zones("W6ABC"), (3, 6));
        assert_eq!(zones("W1ABC/6"), (3, 6));
        assert_eq!(zones("VK6ABC"), (29, 58));
        let place = all.find("TA1ABC").unwrap();
        assert_eq!(
            (place.continent, place.entity.continent.as_str()),
            ("EU", "AS")
        );
        assert_eq!(place.part.unwrap().prefix, "TA1");
        // Longitude is east.
        assert!(all.find("JA1ABC").unwrap().longitude > 130.0);
    }

    #[test]
    fn remembers_entities_that_are_gone() {
        let all = Countries::default();
        assert_eq!(all.deleted().len(), 62);
        for e in all.deleted() {
            assert!(all.entity(e.number).is_none(), "{e:?}");
            assert!(e.end.is_some() && e.cq > 0 && e.itu > 0, "{e:?}");
        }
        assert_eq!(all.known(229).unwrap().name, "German Democratic Republic");
        assert_eq!(all.known(230).unwrap().start, Some(19730917));
        for (call, day, number) in [
            ("Y21AA", 19851224, Some(229)),
            ("DL0XYZ", 19851224, Some(230)),
            ("DL0XYZ", 19700101, Some(81)),
            ("OK1ABC", 19921231, Some(218)),
            ("OK1ABC", 19930101, Some(503)),
            ("OM3ABC/P", 19900101, Some(218)),
            ("PJ2/W1AW", 20101009, Some(85)),
            ("PJ2/W1AW", 20101010, Some(517)),
            ("KZ5AB", 19700101, Some(28)),
            ("5H1ABC", 19700101, Some(307)),
            ("DL0XYZ/MM", 19850101, None),
        ] {
            let found = all.find_on(call, day).map(|p| p.entity.number);
            assert_eq!(found, number, "{call} {day}");
        }
        let prefixes = all.prefixes();
        assert!(prefixes[&230].contains(&"DL") && prefixes[&229].contains(&"Y2"));
        assert_eq!(day_of(0), 19700101);
        assert_eq!(day_of(20_446), 20251224);
        assert_eq!(day_of(19_782), 20240229);
        assert!(today() > 20260101);
    }

    #[test]
    fn believes_the_person_more_than_the_file() {
        let mut all = Countries::default();
        let own = |call: &str, dxcc, from, to| Exception {
            call: call.into(),
            dxcc,
            from,
            to,
            active: true,
            ..Exception::default()
        };
        let mut zoned = own("W1ABC", 291, 0, 0);
        zoned.cq = Some(3);
        let mut off = own("G0ABC", 1, 0, 0);
        off.active = false;
        all.set_own(vec![
            own("DL0XYZ", 344, 20260101, 20260215),
            own("Q1ABC", 0, 0, 0),
            own("OK1ABC", 0, 0, 0),
            zoned,
            off,
        ]);
        let of = |all: &Countries, call, day| all.find_on(call, day).map(|p| p.entity.number);
        assert_eq!(of(&all, "DL0XYZ", 20251231), Some(230));
        assert_eq!(of(&all, "dl0xyz/p", 20260101), Some(344));
        assert_eq!(of(&all, "DL0XYZ", 20260216), Some(230));
        assert_eq!(of(&all, "OK1ABC", 20260216), None);
        assert_eq!(of(&all, "G0ABC", 20260216), Some(223));
        let place = all.find("W1ABC").unwrap();
        assert_eq!((place.cq, place.itu), (3, 8));

        // What was typed for a contact counts for the next one too.
        let typed = all.typed_in([
            ("DL1ABC", 20260101, 230),
            ("DL2ABC", 20260101, 6),
            ("DL3ABC", 20200101, 6),
            ("DL3ABC", 20260101, 230),
            ("DL4ABC", 20260101, 999),
            ("OK2ABC", 19900101, 218),
        ]);
        assert_eq!(typed.len(), 1);
        all.set_typed(typed);
        assert_eq!(all.find("DL1ABC").unwrap().entity.number, 230);
        assert_eq!(all.find("DL2ABC/P").unwrap().entity.number, 6);
        assert!(all.find("DL2ABC/MM").is_none());
        assert_eq!(all.find("DL3ABC").unwrap().entity.number, 230);
        assert_eq!(all.find("DL4ABC").unwrap().entity.number, 230);
        assert_eq!(all.find("OK2ABC").unwrap().entity.number, 503);
    }

    #[test]
    fn refuses_other_files() {
        assert!(Countries::read("").is_err());
        assert!(Countries::read("<html>sorry</html>").is_err());
        assert!(Countries::read("1A,Malta,246,EU,15,28,41.90,-12.43,-1.0,1A;").is_err());
    }

    #[test]
    fn counts_prefixes_like_wpx() {
        for (call, expected) in [
            ("N8ABC", "N8"),
            ("DL0XYZ", "DL0"),
            ("9A1A", "9A1"),
            ("HB9ABC/P", "HB9"),
            ("W1AW/4", "W4"),
            ("DL/W1AW", "DL0"),
            ("LY1000A", "LY1000"),
            ("RAEM", "RA0"),
        ] {
            assert_eq!(prefix(call).as_deref(), Some(expected), "{call}");
        }
        assert_eq!(prefix("DL1ABC/MM"), None);
        assert_eq!(prefix(""), None);
    }
}
