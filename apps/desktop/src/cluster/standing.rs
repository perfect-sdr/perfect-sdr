// SPDX-License-Identifier: MPL-2.0

//! How the logbook stands with the station of a spot, for the columns of the list. Everything the list knows about
//! worked and confirmed comes from here.

use perfect_sdr_cluster::{Facts, Level, Member, Spot, Thing};
use perfect_sdr_entity::{BANDS, Class, Kind, Status, band_name};

use crate::station::*;

/// What a column with marks can be about, in the order of the list.
pub const MARKED: [Thing; 6] = [
    Thing::Country,
    Thing::Continent,
    Thing::CqZone,
    Thing::ItuZone,
    Thing::Prefix,
    Thing::Grid,
];

/// What a filter can ask for. Nobody tells the state or the county of a station yet.
pub const ASKED: [Thing; 7] = [
    Thing::Country,
    Thing::Continent,
    Thing::CqZone,
    Thing::ItuZone,
    Thing::Prefix,
    Thing::Grid,
    Thing::Reference,
];

/// Whether the lists of members are known. Until then nobody can choose them.
pub const MEMBERS: bool = false;

impl Station {
    /// How it stands with one thing: at all, on the band of the spot and in its kind of mode. `None` for what is not
    /// known of the station.
    pub fn worked_marks(&self, spot: &Spot, facts: &Facts, thing: Thing) -> Option<[Status; 3]> {
        let countries = self.countries();
        let (kind, key) = super::facts::counted_as(thing, spot, &facts.dx, &facts.wpx, &countries)?;
        let log = self.award_log();
        let (band, class) = (band_name(spot.band_name()), Class::of(&spot.mode));
        let of = |band, class| log.worked.status(kind, &key, band, class);
        Some(Level::ALL.map(|level| match level {
            Level::Ever => of(None, None),
            // Without a band or a mode nothing is known about them.
            Level::Band => band.map_or(Status::New, |b| of(Some(b), None)),
            Level::Mode => class.map_or(Status::New, |c| of(None, Some(c))),
        }))
    }

    fn country_number(&self, spot: &Spot) -> Option<String> {
        let countries = self.countries();
        Some(countries.find(&spot.call)?.entity.number.to_string())
    }

    /// The bands on which the country of a station was worked.
    pub fn bands_worked(&self, spot: &Spot) -> Vec<&'static str> {
        let (log, country) = (self.award_log(), self.country_number(spot));
        let worked = |band: &&'static str| {
            country.as_ref().is_some_and(|c| {
                log.worked.status(Kind::Entity, c, Some(band), None) != Status::New
            })
        };
        BANDS.into_iter().filter(worked).collect()
    }

    /// The kinds of modes in which it was worked on the band of the spot.
    pub fn modes_worked(&self, spot: &Spot) -> Vec<&'static str> {
        let (log, country) = (self.award_log(), self.country_number(spot));
        let Some(band) = band_name(spot.band_name()) else {
            return Vec::new();
        };
        let worked = |class: &Class| {
            country.as_ref().is_some_and(|c| {
                log.worked.status(Kind::Entity, c, Some(band), Some(*class)) != Status::New
            })
        };
        let all = Class::ALL.into_iter().filter(worked);
        all.map(Class::label).collect()
    }

    /// Whether a station is a member, or `None` while the lists are not known.
    pub fn is_member(&self, facts: &Facts, member: Member) -> Option<bool> {
        MEMBERS.then(|| facts.members.has(member))
    }
}
