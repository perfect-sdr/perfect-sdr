// SPDX-License-Identifier: MPL-2.0

//! Finds the country of a callsign in the country file of AD1C, see `data/README.md`.

use std::collections::HashMap;

const FILE: &str = include_str!("../data/cty.csv");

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

pub struct Countries {
    /// Sorted by name.
    entities: Vec<Entity>,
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

impl Default for Countries {
    fn default() -> Self {
        Self::read(FILE).expect("the country file that comes with the app is complete")
    }
}

impl Countries {
    /// Reads a country file in the CSV form.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut new = Self {
            entities: Vec::new(),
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
            let entity = Entity {
                number: number.parse().map_err(|_| wrong())?,
                name: name.into(),
                prefix: prefix.trim_start_matches('*').to_uppercase(),
                continent: continent.into(),
                cq: cq.parse().map_err(|_| wrong())?,
                itu: itu.parse().map_err(|_| wrong())?,
                latitude: north.parse().map_err(|_| wrong())?,
                // West is positive there.
                longitude: 0.0 - west.parse::<f64>().map_err(|_| wrong())?,
            };
            let is_part = prefix.starts_with('*');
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

    /// Finds the place of a callsign, also of one such as DL/W1AW/P.
    pub fn find(&self, call: &str) -> Option<Place<'_>> {
        let call = call.trim().to_uppercase();
        // The second kind is a place such as 3D2/R.
        let whole = || self.prefixes.get(&call).filter(|_| call.contains('/'));
        if let Some(mark) = self.calls.get(&call).or_else(whole) {
            return Some(self.place(mark));
        }
        let telling = telling(&call)?;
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
