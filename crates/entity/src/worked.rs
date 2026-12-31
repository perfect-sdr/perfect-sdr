// SPDX-License-Identifier: MPL-2.0

//! What was worked and confirmed before, answered fast enough for hundreds of spots.

use std::collections::HashMap;

use crate::country::{Countries, prefix};
use crate::qso::{BANDS, Class, Kind, Proof, Proofs, Qso, SATELLITE};

/// How far one has come with something. The later is the better.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Status {
    #[default]
    New,
    Worked,
    Confirmed,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::New => "New",
            Status::Worked => "Worked",
            Status::Confirmed => "Confirmed",
        }
    }
}

/// What a contact with a callsign would be worth.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Standing {
    /// Number of the DXCC entity, unless the callsign has none.
    pub entity: Option<u16>,
    /// The entity on any band in any mode, on this band, in this kind of mode, and in both together.
    pub country: Status,
    pub band: Status,
    pub mode: Status,
    pub slot: Status,
    /// The CQ zone on any band.
    pub zone: Status,
    /// This callsign on any band, and on this band in this kind of mode.
    pub call: Status,
    pub call_slot: Status,
}

/// How it stands with one thing: on all bands, on this band, in this kind of mode, and in both together.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Marks {
    pub ever: Status,
    pub band: Status,
    pub mode: Status,
    pub slot: Status,
}

/// What is known about a station besides its callsign. What is empty is not known.
#[derive(Clone, Copy, Debug, Default)]
pub struct About<'a> {
    pub grid: &'a str,
    pub state: &'a str,
    /// As in ADIF, such as "MA,Middlesex".
    pub county: &'a str,
    /// Such as "US-0001" of [`Kind::Pota`].
    pub reference: Option<(Kind, &'a str)>,
}

/// What a contact with a station would be worth in every way that is told apart.
///
/// Something that is not known, such as the grid of somebody who did not say it, has empty marks. [`Standings::known`]
/// has only what is known.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Standings {
    pub entity: Option<u16>,
    pub continent: String,
    pub cq: Option<u8>,
    pub itu: Option<u8>,
    /// As WPX counts it.
    pub prefix: String,
    pub country: Marks,
    pub cq_zone: Marks,
    pub itu_zone: Marks,
    pub of_continent: Marks,
    pub of_prefix: Marks,
    pub grid: Marks,
    pub state: Marks,
    pub county: Marks,
    pub reference: Marks,
    pub call: Marks,
    /// A bit for each [`Thing`] that is known.
    things: u16,
}

/// What a station can be needed for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Thing {
    Country,
    CqZone,
    ItuZone,
    Continent,
    Prefix,
    Grid,
    State,
    County,
    Reference,
}

impl Thing {
    pub const ALL: [Thing; 9] = [
        Thing::Country,
        Thing::CqZone,
        Thing::ItuZone,
        Thing::Continent,
        Thing::Prefix,
        Thing::Grid,
        Thing::State,
        Thing::County,
        Thing::Reference,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Thing::Country => "Country",
            Thing::CqZone => "CQ zone",
            Thing::ItuZone => "ITU zone",
            Thing::Continent => "Continent",
            Thing::Prefix => "Prefix",
            Thing::Grid => "Grid",
            Thing::State => "State",
            Thing::County => "County",
            Thing::Reference => "Park or summit",
        }
    }
}

/// Where something has to be missing so that a station is needed for it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Step {
    Ever,
    Band,
    Mode,
}

impl Step {
    pub const ALL: [Step; 3] = [Step::Ever, Step::Band, Step::Mode];

    pub fn label(self) -> &'static str {
        match self {
            Step::Ever => "New at all",
            Step::Band => "New on the band",
            Step::Mode => "New in the mode",
        }
    }
}

impl Marks {
    pub fn on(self, step: Step) -> Status {
        match step {
            Step::Ever => self.ever,
            Step::Band => self.band,
            Step::Mode => self.mode,
        }
    }
}

impl Standings {
    pub fn of(&self, thing: Thing) -> Marks {
        match thing {
            Thing::Country => self.country,
            Thing::CqZone => self.cq_zone,
            Thing::ItuZone => self.itu_zone,
            Thing::Continent => self.of_continent,
            Thing::Prefix => self.of_prefix,
            Thing::Grid => self.grid,
            Thing::State => self.state,
            Thing::County => self.county,
            Thing::Reference => self.reference,
        }
    }

    pub fn knows(&self, thing: Thing) -> bool {
        self.things & (1 << thing as u16) != 0
    }

    /// Everything that is known about the station, with how it stands.
    pub fn known(&self) -> impl Iterator<Item = (Thing, Marks)> + '_ {
        let known = Thing::ALL.into_iter().filter(|t| self.knows(*t));
        known.map(|t| (t, self.of(t)))
    }
}

/// What counts as needed: a choice of things, each at all, on the band or in the kind of mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Wanted {
    chosen: u32,
    /// Whether something that was worked but not confirmed is still needed.
    pub unconfirmed: bool,
}

impl Wanted {
    fn bit(thing: Thing, step: Step) -> u32 {
        1 << (thing as u32 * 3 + step as u32)
    }

    pub fn has(self, thing: Thing, step: Step) -> bool {
        self.chosen & Self::bit(thing, step) != 0
    }

    /// With this one switched on or off.
    pub fn with(self, thing: Thing, step: Step, on: bool) -> Self {
        let bit = Self::bit(thing, step);
        let chosen = match on {
            true => self.chosen | bit,
            false => self.chosen & !bit,
        };
        Self { chosen, ..self }
    }

    pub fn is_empty(self) -> bool {
        self.chosen == 0
    }

    /// Why a station is needed: what is new at all comes first, and countries before the rest.
    pub fn reason(self, standings: &Standings) -> Option<(Thing, Step)> {
        let needed = |s: Status| s == Status::New || self.unconfirmed && s == Status::Worked;
        let all = Step::ALL
            .into_iter()
            .flat_map(|s| Thing::ALL.map(|t| (t, s)));
        all.filter(|(thing, step)| self.has(*thing, *step) && standings.knows(*thing))
            .find(|(thing, step)| needed(standings.of(*thing).on(*step)))
    }

    /// For the settings, such as "Country 0, Grid 1". [`Wanted::read`] takes it back.
    pub fn write(self) -> String {
        let all = Thing::ALL
            .into_iter()
            .flat_map(|t| Step::ALL.map(|s| (t, s)));
        let chosen = all.filter(|(t, s)| self.has(*t, *s));
        let mut all: Vec<String> = chosen
            .map(|(t, s)| format!("{} {}", t.label(), s as u8))
            .collect();
        if self.unconfirmed {
            all.push("unconfirmed".into());
        }
        all.join(", ")
    }

    pub fn read(text: &str) -> Self {
        let mut new = Self::default();
        for part in text.split(',').map(str::trim) {
            if part == "unconfirmed" {
                new.unconfirmed = true;
            }
            for thing in Thing::ALL {
                for step in Step::ALL {
                    let same = part.strip_prefix(thing.label());
                    if same.is_some_and(|rest| rest.trim() == (step as u8).to_string()) {
                        new = new.with(thing, step, true);
                    }
                }
            }
        }
        new
    }
}

/// The kinds that are asked for by themselves. The others only matter in their award.
const KINDS: [Kind; 13] = [
    Kind::Entity,
    Kind::CqZone,
    Kind::ItuZone,
    Kind::Continent,
    Kind::Prefix,
    Kind::State,
    Kind::County,
    Kind::Grid,
    Kind::Iota,
    Kind::Pota,
    Kind::Sota,
    Kind::Wwff,
    Kind::Call,
];

/// All bands and the satellites, and one more place in front for "any".
const ROWS: usize = BANDS.len() + 2;
/// The kinds of modes, and "any".
const COLUMNS: usize = Class::ALL.len() + 1;

/// How it stands with one thing on every band and in every kind of mode.
type Slots = [Status; ROWS * COLUMNS];

fn row(band: Option<&str>) -> Option<usize> {
    let Some(band) = band else { return Some(0) };
    let all = BANDS.into_iter().chain([SATELLITE]);
    all.zip(1..).find(|b| b.0 == band).map(|b| b.1)
}

fn slot(row: usize, class: Option<Class>) -> usize {
    row * COLUMNS + class.map_or(0, |c| 1 + c as usize)
}

/// A state with its country, because WA is in the USA and in Australia.
pub fn state_key(entity: Option<u16>, state: &str) -> String {
    format!("{}:{}", entity.unwrap_or(0), state.to_uppercase())
}

/// An index of the logbook. It is made again when the logbook changes.
#[derive(Default)]
pub struct Worked(HashMap<Kind, HashMap<String, Box<Slots>>>);

impl Worked {
    /// What usually confirms a contact: a card or LoTW, as for DXCC.
    pub fn usual() -> Proofs {
        Proofs::of(&[Proof::Card, Proof::Lotw])
    }

    pub fn new<'a>(contacts: impl IntoIterator<Item = &'a Qso>) -> Self {
        Self::with(contacts, Self::usual())
    }

    /// A contact counts as confirmed in one of these ways.
    pub fn with<'a>(contacts: impl IntoIterator<Item = &'a Qso>, proofs: Proofs) -> Self {
        let mut all: HashMap<Kind, HashMap<String, Box<Slots>>> = HashMap::new();
        // ARRL grants its credits for these two.
        let credits = proofs.has(Proof::Card) || proofs.has(Proof::Lotw);
        for q in contacts {
            let proved = q.has_any(proofs) || credits && q.has_credit("DXCC");
            let status = if proved {
                Status::Confirmed
            } else {
                Status::Worked
            };
            let on = row(q.band).filter(|r| *r > 0);
            // Somebody was worked through a repeater too, but it is worth nothing for a country.
            let kinds = KINDS.into_iter().filter(|k| !q.relayed || *k == Kind::Call);
            for kind in kinds {
                let of_kind = all.entry(kind).or_default();
                let mut keys = q.keys(kind);
                if kind == Kind::State {
                    let with_country = |s: &String| state_key(q.entity, s);
                    keys.extend(keys.iter().map(with_country).collect::<Vec<_>>());
                }
                for key in keys {
                    let slots = of_kind
                        .entry(key)
                        .or_insert_with(|| Box::new([Status::New; ROWS * COLUMNS]));
                    for row in [Some(0), on].into_iter().flatten() {
                        for class in [Some(None), q.class.map(Some)].into_iter().flatten() {
                            let known = &mut slots[slot(row, class)];
                            *known = status.max(*known);
                        }
                    }
                }
            }
        }
        Self(all)
    }

    fn slots(&self, kind: Kind, key: &str) -> Option<&Slots> {
        let of_kind = self.0.get(&kind)?;
        let slots = match key.bytes().any(|b| b.is_ascii_lowercase()) || !key.is_ascii() {
            true => of_kind.get(&key.to_uppercase()),
            false => of_kind.get(key),
        };
        slots.map(|s| &**s)
    }

    /// How it stands with one thing, for example with "US-0001" of [`Kind::Pota`], on a band and in a kind of mode or on
    /// all of them. The key of an entity is its number.
    pub fn status(
        &self,
        kind: Kind,
        key: &str,
        band: Option<&'static str>,
        class: Option<Class>,
    ) -> Status {
        let slots = self.slots(kind, key);
        let at = row(band).map(|r| slot(r, class));
        slots.zip(at).map_or(Status::New, |(s, at)| s[at])
    }

    /// How it stands with one thing in all four ways.
    pub fn marks(
        &self,
        kind: Kind,
        key: &str,
        band: Option<&'static str>,
        class: Option<Class>,
    ) -> Marks {
        let Some(slots) = self.slots(kind, key) else {
            return Marks::default();
        };
        let on = |r: Option<usize>, class| r.map_or(Status::New, |r| slots[slot(r, class)]);
        Marks {
            ever: slots[0],
            band: on(row(band), None),
            mode: slots[slot(0, class)],
            slot: on(row(band), class),
        }
    }

    /// Everything of one kind that is in the logbook, with how it stands on any band in any mode.
    pub fn all(&self, kind: Kind) -> impl Iterator<Item = (&str, Status)> {
        let of_kind = self.0.get(&kind).into_iter().flatten();
        of_kind.map(|(key, slots)| (key.as_str(), slots[0]))
    }

    /// On which bands and in which kinds of modes something was worked, from long to short waves.
    pub fn places(&self, kind: Kind, key: &str) -> Vec<(&'static str, Class, Status)> {
        let Some(slots) = self.slots(kind, key) else {
            return Vec::new();
        };
        let bands = BANDS.into_iter().chain([SATELLITE]).zip(1..);
        bands
            .flat_map(|(band, row)| Class::ALL.map(|c| (band, c, slots[slot(row, Some(c))])))
            .filter(|p| p.2 != Status::New)
            .collect()
    }

    /// How it stands with everything about a callsign. `band` is a name such as "20 m", see [`crate::band_name`].
    pub fn standing(
        &self,
        countries: &Countries,
        call: &str,
        band: Option<&'static str>,
        class: Option<Class>,
    ) -> Standing {
        let place = countries.find(call);
        let entity = place.map(|p| p.entity.number);
        let of = |kind, key: Option<String>| {
            key.map_or(Marks::default(), |key| self.marks(kind, &key, band, class))
        };
        let country = of(Kind::Entity, entity.map(|n| n.to_string()));
        let person = of(Kind::Call, Some(call.trim().into()));
        Standing {
            entity,
            country: country.ever,
            band: country.band,
            mode: country.mode,
            slot: country.slot,
            zone: of(Kind::CqZone, place.map(|p| p.cq.to_string())).ever,
            call: person.ever,
            call_slot: person.slot,
        }
    }

    /// The same for everything that a contact can be needed for.
    pub fn standings(
        &self,
        countries: &Countries,
        call: &str,
        about: &About,
        band: Option<&'static str>,
        class: Option<Class>,
    ) -> Standings {
        let place = countries.find(call);
        let mut new = Standings {
            entity: place.map(|p| p.entity.number),
            continent: place.map_or(String::new(), |p| p.continent.to_uppercase()),
            cq: place.map(|p| p.cq),
            itu: place.map(|p| p.itu),
            prefix: prefix(call).unwrap_or_default(),
            call: self.marks(Kind::Call, call.trim(), band, class),
            ..Standings::default()
        };
        let mut things = 0;
        let mut of = |thing: Thing, kind, key: &str| {
            if key.is_empty() {
                return Marks::default();
            }
            things |= 1 << thing as u16;
            self.marks(kind, key, band, class)
        };
        let number = |n: Option<u16>| n.map_or(String::new(), |n| n.to_string());
        let zone = |n: Option<u8>| number(n.map(u16::from));
        new.country = of(Thing::Country, Kind::Entity, &number(new.entity));
        new.cq_zone = of(Thing::CqZone, Kind::CqZone, &zone(new.cq));
        new.itu_zone = of(Thing::ItuZone, Kind::ItuZone, &zone(new.itu));
        new.of_continent = of(Thing::Continent, Kind::Continent, &new.continent);
        new.of_prefix = of(Thing::Prefix, Kind::Prefix, &new.prefix);
        // Squares have four places here, as in the awards.
        let square = about.grid.trim().get(..4).unwrap_or_default();
        new.grid = of(Thing::Grid, Kind::Grid, square);
        let state = match about.state.trim() {
            "" => String::new(),
            state => state_key(new.entity, state),
        };
        new.state = of(Thing::State, Kind::State, &state);
        new.county = of(Thing::County, Kind::County, about.county.trim());
        if let Some((kind, key)) = about.reference {
            let key = key.split('@').next().unwrap_or_default().trim();
            new.reference = of(Thing::Reference, kind, key);
        }
        new.things = things;
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qso::test::qso;

    #[test]
    fn tells_what_is_new() {
        let countries = Countries::default();
        let log = [
            qso("CALL=DL1ABC BAND=20m MODE=SSB LOTW_QSL_RCVD=Y"),
            qso("CALL=DL2ABC BAND=40m MODE=CW EQSL_QSL_RCVD=Y"),
            qso("CALL=OE1ABC BAND=2m MODE=FM PROP_MODE=RPT"),
        ];
        let worked = Worked::new(&log);
        let ask = |call, band, class| worked.standing(&countries, call, Some(band), Some(class));
        let s = ask("dl2abc", "20 m", Class::Cw);
        assert_eq!(s.entity, Some(230));
        assert_eq!(
            (s.country, s.band, s.mode),
            (Status::Confirmed, Status::Confirmed, Status::Worked)
        );
        assert_eq!((s.slot, s.zone), (Status::New, Status::Confirmed));
        assert_eq!((s.call, s.call_slot), (Status::Worked, Status::New));
        let s = ask("OE1ABC", "2 m", Class::Phone);
        assert_eq!((s.country, s.call), (Status::New, Status::Worked));
        assert_eq!(ask("DL1ABC/MM", "20 m", Class::Phone).entity, None);
        assert_eq!(
            Worked::default()
                .standing(&countries, "DL1ABC", None, None)
                .country,
            Status::New
        );
    }

    #[test]
    fn tells_everything_apart() {
        let countries = Countries::default();
        let log = [
            qso(
                "CALL=W1ABC BAND=20m MODE=SSB STATE=WA GRIDSQUARE=CN87ab CNTY=WA,King POTA_REF=US-0001",
            ),
            qso("CALL=VK6ABC BAND=40m MODE=CW EQSL_QSL_RCVD=Y"),
            qso("CALL=G4ABC BAND=70cm MODE=FM PROP_MODE=RPT GRIDSQUARE=IO91"),
        ];
        let worked = Worked::new(&log);
        let about = About {
            grid: "cn87",
            state: "wa",
            county: "wa,king",
            reference: Some((Kind::Pota, "us-0001@US-WA")),
        };
        let ask = |call, about: &About, band, class| {
            worked.standings(&countries, call, about, Some(band), Some(class))
        };
        let s = ask("W1XYZ", &about, "20 m", Class::Cw);
        assert_eq!((s.entity, s.cq, s.itu), (Some(291), Some(5), Some(8)));
        assert_eq!((s.continent.as_str(), s.prefix.as_str()), ("NA", "W1"));
        let half = Marks {
            ever: Status::Worked,
            band: Status::Worked,
            ..Marks::default()
        };
        for thing in Thing::ALL {
            assert!(s.knows(thing));
            assert_eq!(s.of(thing), half, "{thing:?}");
        }
        assert_eq!(s.call, Marks::default());
        assert_eq!(s.known().count(), 9);
        // The other WA, and nobody said a grid.
        let state = About {
            state: "WA",
            ..About::default()
        };
        let s = ask("VK6XYZ", &state, "40 m", Class::Cw);
        assert_eq!(
            (s.country.slot, s.state),
            (Status::Worked, Marks::default())
        );
        assert!(s.knows(Thing::State) && !s.knows(Thing::Grid));
        // A repeater is worth nothing.
        assert_eq!(
            ask("G4ABC", &about, "70 cm", Class::Phone).country.ever,
            Status::New
        );
        // At sea there is only the callsign.
        let s = ask("DL1ABC/MM", &About::default(), "20 m", Class::Cw);
        assert_eq!(s.known().count(), 0);
    }

    #[test]
    fn lists_every_grid_of_the_logbook() {
        let log = [
            qso("CALL=W1ABC BAND=20m MODE=SSB GRIDSQUARE=CN87ab"),
            qso("CALL=G4ABC BAND=40m MODE=CW GRIDSQUARE=IO91 LOTW_QSL_RCVD=Y"),
            qso("CALL=VK6ABC BAND=40m MODE=CW"),
        ];
        let worked = Worked::new(&log);
        let mut grids: Vec<_> = worked.all(Kind::Grid).collect();
        grids.sort();
        assert_eq!(grids.len(), 2);
        assert_eq!(grids[0].1, Status::Worked);
        assert_eq!(grids[1].1, Status::Confirmed);
        assert!(grids[0].0.eq_ignore_ascii_case("cn87"));
    }

    #[test]
    fn the_person_chooses_what_confirms() {
        let countries = Countries::default();
        let log = [
            qso("CALL=VK6ABC BAND=40m MODE=CW EQSL_QSL_RCVD=Y"),
            qso("CALL=JA1ABC BAND=40m MODE=CW CREDIT_GRANTED=DXCC:card"),
        ];
        let of = |proofs, call| {
            let worked = Worked::with(&log, Proofs::of(proofs));
            worked.standing(&countries, call, None, None).country
        };
        assert_eq!(of(&[Proof::Card], "VK6ABC"), Status::Worked);
        assert_eq!(of(&[Proof::Eqsl], "VK6ABC"), Status::Confirmed);
        assert_eq!(of(&[Proof::Card], "JA1ABC"), Status::Confirmed);
        assert_eq!(of(&[Proof::Eqsl], "JA1ABC"), Status::Worked);
    }

    #[test]
    fn knows_the_bands_of_a_country() {
        let log = [
            qso("CALL=DL1ABC BAND=2m MODE=FM QSL_RCVD=Y"),
            qso("CALL=DL2ABC BAND=40m MODE=CW"),
            qso("CALL=DL2ABC BAND=70cm MODE=FM SAT_NAME=SO-50"),
        ];
        assert_eq!(
            Worked::new(&log).places(Kind::Entity, "230"),
            [
                ("40 m", Class::Cw, Status::Worked),
                ("2 m", Class::Phone, Status::Confirmed),
                (SATELLITE, Class::Phone, Status::Worked),
            ]
        );
        assert!(Worked::new(&log).places(Kind::Entity, "1").is_empty());
    }

    #[test]
    fn says_why_somebody_is_needed() {
        let countries = Countries::default();
        let worked = Worked::new(&[qso("CALL=DL1ABC BAND=20m MODE=CW GRIDSQUARE=JO62")]);
        let grid = |grid| About {
            grid,
            ..About::default()
        };
        let ask = |band, grid_of| {
            worked.standings(
                &countries,
                "DL1XYZ",
                &grid(grid_of),
                Some(band),
                Some(Class::Cw),
            )
        };
        let wanted = Wanted::default()
            .with(Thing::Country, Step::Band, true)
            .with(Thing::Grid, Step::Ever, true);
        assert_eq!(wanted.reason(&ask("20 m", "JO62")), None);
        assert_eq!(wanted.reason(&ask("20 m", "")), None);
        assert_eq!(
            wanted.reason(&ask("20 m", "JO40")),
            Some((Thing::Grid, Step::Ever))
        );
        assert_eq!(
            wanted.reason(&ask("40 m", "")),
            Some((Thing::Country, Step::Band))
        );
        let strict = Wanted {
            unconfirmed: true,
            ..wanted
        };
        assert!(strict.reason(&ask("20 m", "JO62")).is_some());
        assert_eq!(Wanted::read(&strict.write()), strict);
        assert_eq!(Wanted::read("nonsense, Country 7"), Wanted::default());
        assert!(!wanted.with(Thing::Grid, Step::Ever, false).is_empty());
    }
}
