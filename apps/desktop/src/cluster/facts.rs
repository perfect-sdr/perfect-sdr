// SPDX-License-Identifier: MPL-2.0

//! What the app knows about the station of a spot: where it is and what a contact would bring to the logbook. Filters and
//! alarms ask for it all the time, so it is kept until the logbook or the countries change.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use perfect_sdr_cluster::{Facts, Level, Place, Spot, Thing, Wants};
use perfect_sdr_entity::{Class, Countries, Kind, Status, band_name, prefix};

use crate::awards::Log;
use crate::station::*;

/// So many are kept. The list has no more spots.
const MOST: usize = 20_000;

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
    from: RefCell<Option<(Rc<Log>, Rc<Countries>)>>,
}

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

impl Station {
    /// What is known about the station of a spot.
    pub fn facts(&self, spot: &Spot) -> Rc<Facts> {
        let (log, countries) = (self.award_log(), self.countries());
        let known = &self.cluster.facts;
        let fresh = known
            .from
            .borrow()
            .as_ref()
            .is_some_and(|(l, c)| Rc::ptr_eq(l, &log) && Rc::ptr_eq(c, &countries));
        if !fresh || known.all.borrow().len() > MOST {
            known.all.borrow_mut().clear();
            *known.from.borrow_mut() = Some((log.clone(), countries.clone()));
        }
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
        let dx = place(countries, &spot.call);
        let wpx = prefix(&spot.call).unwrap_or_default();
        let entity = countries.find(&spot.call).map(|p| p.entity.number);
        let of = |thing| {
            let zone = |z: u8| z.to_string();
            let (kind, key) = match thing {
                Thing::Country => (Kind::Entity, entity.map(|n| n.to_string())),
                Thing::Continent => (Kind::Continent, dx.as_ref().map(|d| d.continent.clone())),
                Thing::CqZone => (Kind::CqZone, dx.as_ref().map(|d| zone(d.cq))),
                Thing::ItuZone => (Kind::ItuZone, dx.as_ref().map(|d| zone(d.itu))),
                Thing::Grid => (Kind::Grid, spot.grid.get(..4).map(str::to_uppercase)),
                Thing::Prefix => (Kind::Prefix, Some(wpx.clone())),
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
                // No spot says them.
                Thing::State | Thing::County => return None,
            };
            Some((kind, key.filter(|k| !k.is_empty())?))
        };
        let mut new = Wants::default();
        for thing in Thing::ALL {
            let Some((kind, key)) = of(thing) else {
                continue;
            };
            let is_new = |band, class| log.worked.status(kind, &key, band, class) == Status::New;
            new.set(thing, Level::Ever, is_new(None, None));
            new.set(thing, Level::Band, band.is_some() && is_new(band, None));
            new.set(thing, Level::Mode, class.is_some() && is_new(None, class));
        }
        let person = |band, class| log.worked.status(Kind::Call, &spot.call, band, class);
        Facts {
            by: place(countries, spot.spotter.trim_end_matches("-#")),
            dx,
            wpx,
            new,
            worked: person(None, None) != Status::New,
            worked_here: person(band, class) != Status::New,
            distance_km: None,
            ..Facts::default()
        }
    }
}
