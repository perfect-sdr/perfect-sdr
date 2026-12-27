// SPDX-License-Identifier: MPL-2.0

//! What the app knows about a spot. This crate knows no countries, no logbook and no members, so the app tells it.

use std::fmt;

/// Where a callsign belongs.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Place {
    /// The name of the country.
    pub country: String,
    /// The main prefix of the country, which stands for it in filters and alarms.
    pub prefix: String,
    /// Two letters, such as EU.
    pub continent: String,
    pub cq: u8,
    pub itu: u8,
}

/// What people collect.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Thing {
    Country,
    State,
    County,
    Continent,
    CqZone,
    ItuZone,
    Grid,
    Prefix,
    Reference,
}

impl Thing {
    pub const ALL: [Thing; 9] = [
        Thing::Country,
        Thing::State,
        Thing::County,
        Thing::Continent,
        Thing::CqZone,
        Thing::ItuZone,
        Thing::Grid,
        Thing::Prefix,
        Thing::Reference,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Thing::Country => "Country",
            Thing::State => "State",
            Thing::County => "County",
            Thing::Continent => "Continent",
            Thing::CqZone => "CQ zone",
            Thing::ItuZone => "ITU zone",
            Thing::Grid => "Grid",
            Thing::Prefix => "Prefix",
            Thing::Reference => "Reference",
        }
    }
}

/// How new something is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Level {
    /// It was never worked, which others call an all-time new one.
    Ever,
    Band,
    Mode,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Ever, Level::Band, Level::Mode];

    pub fn label(self) -> &'static str {
        match self {
            Level::Ever => "Ever",
            Level::Band => "On the band",
            Level::Mode => "In the mode",
        }
    }
}

/// A choice of things and how new they are. In a file it reads `Country: Ever, CQ zone: On the band`.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Wants(u32);

impl Wants {
    fn bit(thing: Thing, level: Level) -> u32 {
        1 << (thing as u32 * Level::ALL.len() as u32 + level as u32)
    }

    pub fn has(self, thing: Thing, level: Level) -> bool {
        self.0 & Self::bit(thing, level) != 0
    }

    pub fn set(&mut self, thing: Thing, level: Level, on: bool) {
        match on {
            true => self.0 |= Self::bit(thing, level),
            false => self.0 &= !Self::bit(thing, level),
        }
    }

    /// The same with this one too.
    pub fn with(mut self, thing: Thing, level: Level) -> Self {
        self.set(thing, level, true);
        self
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether both have something in common.
    pub fn meets(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub fn iter(self) -> impl Iterator<Item = (Thing, Level)> {
        Thing::ALL
            .into_iter()
            .flat_map(|t| Level::ALL.map(|l| (t, l)))
            .filter(move |(t, l)| self.has(*t, *l))
    }

    /// Reads the form for files, and names what it does not know.
    pub fn read(text: &str) -> (Self, Vec<String>) {
        let all = || {
            Thing::ALL
                .into_iter()
                .flat_map(|t| Level::ALL.map(|l| (t, l)))
        };
        let (found, unknown) = parts(text, |part| {
            let (thing, level) = part.split_once(':')?;
            all().find(|(t, l)| same(t.label(), thing) && same(l.label(), level))
        });
        let wants = found
            .into_iter()
            .fold(Self::default(), |w, (t, l)| w.with(t, l));
        (wants, unknown)
    }
}

impl fmt::Display for Wants {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let all: Vec<String> = self
            .iter()
            .map(|(t, l)| format!("{}: {}", t.label(), l.label()))
            .collect();
        f.write_str(&all.join(", "))
    }
}

impl fmt::Debug for Wants {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Wants({self})")
    }
}

/// Services and clubs that publish who belongs to them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Member {
    Lotw,
    Eqsl,
    ClubLog,
    Skcc,
    Fists,
}

impl Member {
    pub const ALL: [Member; 5] = [
        Member::Lotw,
        Member::Eqsl,
        Member::ClubLog,
        Member::Skcc,
        Member::Fists,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Member::Lotw => "LoTW",
            Member::Eqsl => "eQSL",
            Member::ClubLog => "Club Log",
            Member::Skcc => "SKCC",
            Member::Fists => "FISTS",
        }
    }
}

/// Where a station is a member. In a file it reads `LoTW, eQSL`.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Members(u8);

impl Members {
    pub fn has(self, member: Member) -> bool {
        self.0 & (1 << member as u8) != 0
    }

    pub fn set(&mut self, member: Member, on: bool) {
        match on {
            true => self.0 |= 1 << member as u8,
            false => self.0 &= !(1 << member as u8),
        }
    }

    /// The same with this one too.
    pub fn with(mut self, member: Member) -> Self {
        self.set(member, true);
        self
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether both have something in common.
    pub fn meets(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub fn iter(self) -> impl Iterator<Item = Member> {
        Member::ALL.into_iter().filter(move |m| self.has(*m))
    }

    /// Reads the form for files, and names what it does not know.
    pub fn read(text: &str) -> (Self, Vec<String>) {
        let (found, unknown) = parts(text, |part| {
            Member::ALL.into_iter().find(|m| same(m.label(), part))
        });
        let members = found.into_iter().fold(Self::default(), Self::with);
        (members, unknown)
    }
}

impl fmt::Display for Members {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let all: Vec<&str> = self.iter().map(Member::label).collect();
        f.write_str(&all.join(", "))
    }
}

impl fmt::Debug for Members {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Members({self})")
    }
}

fn same(label: &str, text: &str) -> bool {
    label.eq_ignore_ascii_case(text.trim())
}

/// What is known and what is not in a list with commas.
fn parts<T>(text: &str, read: impl Fn(&str) -> Option<T>) -> (Vec<T>, Vec<String>) {
    let (mut found, mut unknown) = (Vec::new(), Vec::new());
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match read(part) {
            Some(thing) => found.push(thing),
            None => unknown.push(part.to_string()),
        }
    }
    (found, unknown)
}

/// What the app knows about a spot.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Facts {
    /// Where the station is, and whoever heard it.
    pub dx: Option<Place>,
    pub by: Option<Place>,
    /// The state, the county and the prefix of the station as they are collected, empty if they are not known. An
    /// alarm rings once for each of them.
    pub state: String,
    pub county: String,
    pub wpx: String,
    /// What a contact would bring to the logbook. What was never worked is also new on the band and in the mode.
    pub new: Wants,
    /// The same callsign is in the logbook on this band and in this kind of mode.
    pub worked_here: bool,
    /// The same callsign is in the logbook.
    pub worked: bool,
    pub members: Members,
    pub distance_km: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wants_hold_every_pair() {
        let mut wants = Wants::default();
        assert!(wants.is_empty());
        for thing in Thing::ALL {
            for level in Level::ALL {
                assert!(!wants.has(thing, level));
                wants.set(thing, level, true);
                assert!(wants.has(thing, level));
            }
        }
        assert_eq!(wants.iter().count(), 27);
        assert_eq!(Wants::read(&wants.to_string()), (wants, Vec::new()));
        for (thing, level) in wants.iter() {
            wants.set(thing, level, false);
        }
        assert!(wants.is_empty());
    }

    #[test]
    fn wants_meet() {
        let one = Wants::default().with(Thing::Country, Level::Ever);
        let two = one.with(Thing::Grid, Level::Band);
        assert!(one.meets(two) && two.meets(one));
        assert!(!one.meets(Wants::default().with(Thing::Country, Level::Band)));
        assert!(!one.meets(Wants::default()));
        assert_eq!(two.to_string(), "Country: Ever, Grid: On the band");
    }

    #[test]
    fn reads_what_it_knows() {
        let (wants, unknown) = Wants::read("country:ever, Moon: Ever, CQ zone, ,");
        assert_eq!(wants, Wants::default().with(Thing::Country, Level::Ever));
        assert_eq!(unknown, ["Moon: Ever", "CQ zone"]);
        let (members, unknown) = Members::read("lotw, Club Log, Chess club");
        assert_eq!(members.to_string(), "LoTW, Club Log");
        assert_eq!(unknown, ["Chess club"]);
        let all = Member::ALL
            .into_iter()
            .fold(Members::default(), Members::with);
        assert_eq!(Members::read(&all.to_string()), (all, Vec::new()));
        assert!(all.meets(members) && !Members::default().meets(all));
    }
}
