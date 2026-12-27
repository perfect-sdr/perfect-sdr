// SPDX-License-Identifier: MPL-2.0

//! What was worked and confirmed before, answered fast enough for hundreds of spots.

use std::collections::HashMap;

use crate::country::Countries;
use crate::qso::{Class, Kind, Proof, Qso};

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

type Key = (Kind, String, Option<&'static str>, Option<Class>);

/// The kinds that are asked for by themselves. The others only matter in their award.
const KINDS: [Kind; 11] = [
    Kind::Entity,
    Kind::Continent,
    Kind::CqZone,
    Kind::ItuZone,
    Kind::State,
    Kind::Grid,
    Kind::Iota,
    Kind::Pota,
    Kind::Sota,
    Kind::Wwff,
    Kind::Call,
];

/// An index of the logbook. It is made again when the logbook changes.
#[derive(Default)]
pub struct Worked(HashMap<Key, Status>);

impl Worked {
    /// A contact counts as confirmed with a card or through LoTW, as for DXCC.
    pub fn new<'a>(contacts: impl IntoIterator<Item = &'a Qso>) -> Self {
        let mut all = HashMap::new();
        for q in contacts {
            let proved = q.has(Proof::Card) || q.has(Proof::Lotw) || q.has_credit("DXCC");
            let status = if proved {
                Status::Confirmed
            } else {
                Status::Worked
            };
            // Somebody was worked through a repeater too, but it is worth nothing for a country.
            let kinds = KINDS.into_iter().filter(|k| !q.relayed || *k == Kind::Call);
            for (kind, key) in kinds.flat_map(|k| q.keys(k).into_iter().map(move |key| (k, key))) {
                let mut note = |band, class| {
                    let known = all.entry((kind, key.clone(), band, class)).or_default();
                    *known = status.max(*known);
                };
                note(None, None);
                if q.band.is_some() {
                    note(q.band, None);
                }
                if q.class.is_some() {
                    note(None, q.class);
                }
                if q.band.is_some() && q.class.is_some() {
                    note(q.band, q.class);
                }
            }
        }
        Self(all)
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
        let key = (kind, key.to_uppercase(), band, class);
        self.0.get(&key).copied().unwrap_or_default()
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
        let of = |kind, key: Option<String>, band, class| {
            key.map_or(Status::New, |key| self.status(kind, &key, band, class))
        };
        let country = |band, class| of(Kind::Entity, entity.map(|n| n.to_string()), band, class);
        let person = |band, class| of(Kind::Call, Some(call.trim().into()), band, class);
        Standing {
            entity,
            country: country(None, None),
            band: country(band, None),
            mode: country(None, class),
            slot: country(band, class),
            zone: of(Kind::CqZone, place.map(|p| p.cq.to_string()), None, None),
            call: person(None, None),
            call_slot: person(band, class),
        }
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
}
