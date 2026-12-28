// SPDX-License-Identifier: MPL-2.0

//! What the app knows about the station of a spot: where it is and what a contact would bring to the logbook. Filters and
//! alarms ask for it all the time, so it is kept until the logbook or the countries change.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use perfect_sdr_cluster::{Facts, Level, Member, Place, Spot, Thing, Wants};
use perfect_sdr_entity::{
    Class, Countries, Kind, Roster, Status, Way, band_name, prefix, state_key, way,
};
use perfect_sdr_orbit::Location;

use crate::awards::Log;
use crate::station::*;

/// So many are kept. The list has no more spots.
const MOST: usize = 20_000;

/// The lists of members, as the filters call them.
pub(super) const ROSTERS: [(Member, Roster); 5] = [
    (Member::Lotw, Roster::Lotw),
    (Member::Eqsl, Roster::Eqsl),
    (Member::ClubLog, Roster::ClubLog),
    (Member::Skcc, Roster::Skcc),
    (Member::Fists, Roster::Fists),
];

#[derive(PartialEq, Eq, Hash)]
struct Key {
    call: String,
    by: String,
    grid: String,
    reference: String,
    band: &'static str,
    class: Option<Class>,
}

#[derive(Default)]
pub struct Known {
    all: RefCell<HashMap<Key, Rc<Facts>>>,
    /// What the facts were found with.
    from: RefCell<Option<From>>,
    /// Goes up whenever something was forgotten.
    renewed: Cell<u64>,
    /// The answers of the callbooks they were found with.
    answers: Cell<u64>,
}

/// The contacts, the countries, the own place, and how often the lists of members changed.
type From = (Rc<Log>, Rc<Countries>, Option<(f64, f64)>, u64);

fn place(countries: &Countries, call: &str) -> Option<Place> {
    let found = countries.find(call)?;
    Some(Place {
        country: found.entity.name.clone(),
        prefix: found.entity.prefix.clone(),
        continent: found.continent.into(),
        cq: found.cq,
        itu: found.itu,
    })
}

/// What a thing is called in the logbook, and which one of them the station of a spot is.
pub(super) fn counted_as(
    thing: Thing,
    spot: &Spot,
    facts: &Facts,
    countries: &Countries,
) -> Option<(Kind, String)> {
    let zone = |z: u8| z.to_string();
    let (kind, key) = match thing {
        Thing::Country => {
            let entity = countries.find(&spot.call).map(|p| p.entity.number);
            (Kind::Entity, entity.map(|n| n.to_string()))
        }
        Thing::Continent => (
            Kind::Continent,
            facts.dx.as_ref().map(|d| d.continent.clone()),
        ),
        Thing::CqZone => (Kind::CqZone, facts.dx.as_ref().map(|d| zone(d.cq))),
        Thing::ItuZone => (Kind::ItuZone, facts.dx.as_ref().map(|d| zone(d.itu))),
        Thing::Grid => (Kind::Grid, spot.grid.get(..4).map(str::to_uppercase)),
        Thing::Prefix => (Kind::Prefix, Some(facts.wpx.clone())),
        Thing::Reference => {
            let (program, name) = spot.reference.clone()?;
            let kind = match program {
                perfect_sdr_cluster::Program::Pota => Kind::Pota,
                perfect_sdr_cluster::Program::Sota => Kind::Sota,
                perfect_sdr_cluster::Program::Iota => Kind::Iota,
                perfect_sdr_cluster::Program::Wwff => Kind::Wwff,
            };
            (kind, Some(name))
        }
        // No spot says them, only the callbook does.
        Thing::State => {
            let state = Some(&facts.state).filter(|s| !s.is_empty())?;
            let entity = countries.find(&spot.call).map(|p| p.entity.number);
            (Kind::State, Some(state_key(entity, state)))
        }
        Thing::County => (Kind::County, Some(facts.county.clone())),
    };
    Some((kind, key.filter(|k| !k.is_empty())?))
}

impl Station {
    /// Forgets all facts if the logbook, the countries or the own place are others now. The number is another one then.
    pub(super) fn renew_facts(&self) -> (u64, Rc<Log>, Rc<Countries>) {
        let (log, countries) = (self.award_log(), self.countries());
        let home = self.sky.home().map(|h| (h.latitude, h.longitude));
        let members = self.members.changes;
        let known = &self.cluster.facts;
        let fresh = known.from.borrow().as_ref().is_some_and(|(l, c, h, m)| {
            Rc::ptr_eq(l, &log) && Rc::ptr_eq(c, &countries) && *h == home && *m == members
        });
        if !fresh {
            known.renewed.set(known.renewed.get() + 1);
        }
        if !fresh || known.all.borrow().len() > MOST {
            known.all.borrow_mut().clear();
            *known.from.borrow_mut() = Some((log.clone(), countries.clone(), home, members));
        }
        // An answer of a callbook changes only what is known of those that were asked for.
        let answers = self.lookup.version();
        if known.answers.replace(answers) != answers {
            let mut all = known.all.borrow_mut();
            all.retain(|key, _| !self.was_looked_up(&key.call));
            known.renewed.set(known.renewed.get() + 1);
        }
        (known.renewed.get(), log, countries)
    }

    /// Where the station of a spot is, as latitude and longitude, and whether that is more than the middle of its
    /// country.
    pub fn spot_place(&self, spot: &Spot) -> Option<((f64, f64), bool)> {
        // Never the locator of whoever heard it, which can be on another continent.
        if let Some(l) = Location::from_grid(&spot.grid) {
            return Some(((l.latitude, l.longitude), true));
        }
        let countries = self.countries();
        let found = countries.find(&spot.call)?;
        Some(((found.latitude, found.longitude), false))
    }

    /// Distance and direction to the station of a spot.
    pub fn way_to_spot(&self, spot: &Spot) -> Option<Way> {
        let home = self.sky.home()?;
        let (place, _) = self.spot_place(spot)?;
        Some(way((home.latitude, home.longitude), place))
    }

    /// What is known about the station of a spot.
    pub fn facts(&self, spot: &Spot) -> Rc<Facts> {
        let (_, log, countries) = self.renew_facts();
        let known = &self.cluster.facts;
        let key = Key {
            call: spot.call.clone(),
            by: spot.spotter.clone(),
            grid: spot.grid.clone(),
            reference: spot
                .reference
                .as_ref()
                .map(|r| r.1.clone())
                .unwrap_or_default(),
            band: spot.band_name(),
            class: Class::of(&spot.mode),
        };
        if let Some(facts) = known.all.borrow().get(&key) {
            return facts.clone();
        }
        let facts = Rc::new(self.find_facts(spot, &log, &countries));
        known.all.borrow_mut().insert(key, facts.clone());
        facts
    }

    /// The same for an alarm. With an empty logbook everything would be new, so nothing is.
    pub fn facts_for_alarm(&self, spot: &Spot) -> Facts {
        let mut facts = (*self.facts(spot)).clone();
        if self.award_log().contacts.is_empty() {
            facts.new = Wants::default();
        }
        facts
    }

    fn find_facts(&self, spot: &Spot, log: &Log, countries: &Countries) -> Facts {
        let (band, class) = (band_name(spot.band_name()), Class::of(&spot.mode));
        let person = |band, class| log.worked.status(Kind::Call, &spot.call, band, class);
        let (state, county) = self.state_and_county(&spot.call);
        let mut facts = Facts {
            by: place(countries, spot.spotter.trim_end_matches("-#")),
            dx: place(countries, &spot.call),
            wpx: prefix(&spot.call).unwrap_or_default(),
            state,
            county,
            worked: person(None, None) != Status::New,
            worked_here: person(band, class) != Status::New,
            distance_km: self.way_to_spot(spot).map(|w| w.km),
            members: self.lists_of(&spot.call),
            ..Facts::default()
        };
        let mut new = Wants::default();
        for thing in Thing::ALL {
            let Some((kind, key)) = counted_as(thing, spot, &facts, countries) else {
                continue;
            };
            let is_new = |band, class| log.worked.status(kind, &key, band, class) == Status::New;
            new.set(thing, Level::Ever, is_new(None, None));
            new.set(thing, Level::Band, band.is_some() && is_new(band, None));
            new.set(thing, Level::Mode, class.is_some() && is_new(None, class));
        }
        facts.new = new;
        facts
    }

    /// Which lists the station is in.
    fn lists_of(&self, call: &str) -> perfect_sdr_cluster::Members {
        let found = self.member_of(call);
        let mut all = perfect_sdr_cluster::Members::default();
        for (member, roster) in ROSTERS {
            all.set(member, found.is_in(roster));
        }
        all
    }
}
