// SPDX-License-Identifier: MPL-2.0

//! Where to turn the antenna: a direction, a locator, a callsign, a country, or a direction that was kept.

use perfect_sdr_entity::{Entity, Way, way};
use perfect_sdr_orbit::Location;

use super::*;
use crate::propagation::kilometres;

/// More would not be favorites any more.
const MOST_HEADINGS: usize = 40;

/// What was typed.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    Direction(f64, Option<f64>),
    Place { name: String, at: Location },
}

/// The direction from one place to another in degrees.
pub fn bearing(from: &Location, to: &Location) -> f64 {
    let (a, b) = (from.latitude.to_radians(), to.latitude.to_radians());
    let turn = (to.longitude - from.longitude).to_radians();
    let east = turn.sin() * b.cos();
    let north = a.cos() * b.sin() - a.sin() * b.cos() * turn.cos();
    east.atan2(north).to_degrees().rem_euclid(360.0)
}

fn middle(entity: &Entity) -> Location {
    Location {
        latitude: entity.latitude,
        longitude: entity.longitude,
        height: 0.0,
    }
}

/// A direction kept under a name. `place` is what one would type for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub name: String,
    pub place: String,
}

impl Station {
    /// Whether the antenna is to take the long way around the earth.
    pub fn takes_long_path(&self) -> bool {
        self.option(PATH) == LONG
    }

    fn own_place(&self) -> Result<Location, String> {
        let home = self.sky.home();
        home.ok_or("Enter the grid locator of your station first".into())
    }

    /// Turns the antenna to a place on the earth, on the path that is chosen.
    pub fn turn_antenna_to(&mut self, place: &Location) -> Result<(), String> {
        self.turn_antenna_on(place, self.takes_long_path())
    }

    fn turn_antenna_on(&mut self, place: &Location, long: bool) -> Result<(), String> {
        let turn = if long { 180.0 } else { 0.0 };
        let direction = bearing(&self.own_place()?, place) + turn;
        self.turn_antenna(direction.rem_euclid(360.0), None)
    }

    /// Turns it to a station, as well as its place is known: by its locator, or by the country of its callsign.
    /// `long` is the way around the back of the earth.
    pub fn turn_antenna_to_station(
        &mut self,
        call: &str,
        grid: &str,
        long: bool,
    ) -> Result<(), String> {
        let place = self.place_of_station(call, grid)?;
        self.turn_antenna_on(&place, long)
    }

    /// Where a station is, as well as that is known.
    pub fn place_of_station(&self, call: &str, grid: &str) -> Result<Location, String> {
        if let Some(place) = Location::from_grid(grid.trim()) {
            return Ok(place);
        }
        let call = call.trim().to_uppercase();
        // From an earlier contact, which is what the other station said itself.
        let earlier = self.contacts.iter().filter(|c| c.call == call);
        let mut earlier = earlier.filter_map(|c| Location::from_grid(c.grid.trim()));
        if let Some(place) = earlier.next().or_else(|| self.place_in_callbook(&call)) {
            return Ok(place);
        }
        let countries = self.countries();
        let country = countries.find(&call).map(|p| Location {
            latitude: p.latitude,
            longitude: p.longitude,
            height: 0.0,
        });
        country.ok_or(format!("Nobody knows where {call} is"))
    }

    /// Finds a country by its name, its prefix or the beginning of its name.
    fn antenna_country(&self, text: &str) -> Option<Goal> {
        let (countries, wanted) = (self.countries(), text.trim().to_lowercase());
        if wanted.is_empty() {
            return None;
        }
        let all = || countries.entities().iter();
        let found = all()
            .find(|e| e.name.to_lowercase() == wanted || e.prefix.to_lowercase() == wanted)
            // One or two letters mean a prefix.
            .or_else(|| {
                all().find(|e| wanted.len() > 2 && e.name.to_lowercase().starts_with(&wanted))
            })?;
        Some(Goal::Place {
            name: found.name.clone(),
            at: middle(found),
        })
    }

    /// Understands a direction, a locator, a kept name, a callsign or a country.
    pub fn read_goal(&self, text: &str) -> Result<Goal, String> {
        let text = text.trim();
        let kept = self.headings();
        let kept = kept.iter().find(|h| h.name.eq_ignore_ascii_case(text));
        self.goal_of(kept.map_or(text, |h| &h.place))
    }

    fn goal_of(&self, text: &str) -> Result<Goal, String> {
        if let Some((azimuth, elevation)) = degrees(text) {
            return Ok(Goal::Direction(azimuth, elevation));
        }
        if let Some(at) = Location::from_grid(text) {
            let name = text.to_string();
            return Ok(Goal::Place { name, at });
        }
        if let Some(country) = self.antenna_country(text) {
            return Ok(country);
        }
        if !crate::lookup::is_call(text) {
            return Err(
                "Type a direction such as 245 or 245 30, a grid locator, a callsign or a country"
                    .into(),
            );
        }
        Ok(Goal::Place {
            at: self.place_of_station(text, "")?,
            name: text.to_uppercase(),
        })
    }

    /// Turns it to what was typed.
    pub fn turn_antenna_as(&mut self, text: &str) -> Result<(), String> {
        match self.read_goal(text)? {
            Goal::Direction(azimuth, elevation) => self.turn_antenna(azimuth, elevation),
            Goal::Place { at, .. } => self.turn_antenna_to(&at),
        }
    }

    pub fn turn_antenna_as_typed(&mut self) {
        let text = self.text(TURN).to_string();
        let done = self.turn_antenna_as(&text);
        if done.is_ok() {
            self.texts.insert(TURN, String::new());
        }
        self.or_say(done);
    }

    pub fn way_to_place(&self, at: &Location) -> Option<Way> {
        let home = self.sky.home()?;
        let ends = |p: &Location| (p.latitude, p.longitude);
        Some(way(ends(&home), ends(at)))
    }

    /// Direction and distance of a place on both paths, the chosen one first.
    pub(super) fn ways_words(&self, name: &str, at: &Location) -> Option<String> {
        let short = self.way_to_place(at)?;
        let long = short.long();
        let say = |w: &Way| format!("{:.0}°, {}", w.bearing.round() % 360.0, kilometres(w.km));
        Some(match self.takes_long_path() {
            false => format!("{name}: {}. Long path: {}", say(&short), say(&long)),
            true => format!("{name}: {}. Short path: {}", say(&long), say(&short)),
        })
    }

    /// Turns it to the station of the contact that is typed or chosen.
    pub fn turn_antenna_to_contact(&mut self) -> Result<(), String> {
        let typed = self.typed_station();
        let typed = typed.or_else(|| Some((String::new(), self.typed_grid()?)));
        let chosen = || {
            let contact = self.contacts.get(self.contact)?;
            Some((contact.call.clone(), contact.grid.clone()))
        };
        let (call, grid) = typed
            .or_else(chosen)
            .ok_or("Type a contact or choose one in the logbook")?;
        self.turn_antenna_to_station(&call, &grid, self.takes_long_path())
    }

    /// All countries whose name or prefix has the letters that are looked for, with their way.
    pub fn antenna_countries(&self) -> Vec<(Entity, Option<Way>)> {
        let wanted = self.text(FOUND).trim().to_lowercase();
        let countries = self.countries();
        let mut all: Vec<_> = countries
            .entities()
            .iter()
            .filter(|e| {
                wanted.is_empty()
                    || e.name.to_lowercase().contains(&wanted)
                    || e.prefix.to_lowercase().starts_with(&wanted)
            })
            .map(|e| (e.clone(), self.way_to_place(&middle(e))))
            .collect();
        all.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        all
    }

    pub fn turn_antenna_to_country(&mut self, entity: &Entity) {
        let done = self.turn_antenna_to(&middle(entity));
        match done {
            Ok(()) => self.say(format!("The antenna turns to {}", entity.name)),
            Err(e) => self.say(e),
        }
    }

    // Kept directions

    pub fn headings(&self) -> Vec<Heading> {
        let kept = serde_json::from_str::<Vec<(String, String)>>(self.text(HEADINGS));
        let kept = kept.unwrap_or_default().into_iter();
        kept.map(|(name, place)| Heading { name, place }).collect()
    }

    fn keep_headings(&mut self, all: &[Heading]) {
        let all: Vec<_> = all.iter().map(|h| (&h.name, &h.place)).collect();
        let text = match all.is_empty() {
            true => String::new(),
            false => serde_json::to_string(&all).unwrap_or_default(),
        };
        self.texts.insert(HEADINGS, text);
        self.unsaved = true;
    }

    /// Keeps a direction or a place under a name. One with the same name is replaced.
    pub fn add_heading(&mut self, name: &str, place: &str) -> Result<String, String> {
        let place = match place.trim() {
            "" => {
                let now = self.antenna.place();
                let now = now.ok_or("Type a direction first")?;
                let (azimuth, elevation) = now.looks();
                match now.elevation {
                    Some(_) => format!("{azimuth:.0} {elevation:.0}"),
                    None => format!("{azimuth:.0}"),
                }
            }
            place => place.to_string(),
        };
        // So that nothing is kept that does not work.
        self.read_goal(&place)?;
        let name = match name.trim() {
            "" => place.clone(),
            name => name.to_string(),
        };
        let mut all = self.headings();
        let many = all.len() >= MOST_HEADINGS;
        match all.iter_mut().find(|h| h.name.eq_ignore_ascii_case(&name)) {
            Some(old) => old.place = place,
            None if many => return Err("There are too many. Delete one first".into()),
            None => all.push(Heading {
                name: name.clone(),
                place,
            }),
        }
        self.keep_headings(&all);
        Ok(format!("{name} is kept"))
    }

    pub fn add_typed_heading(&mut self) {
        let (name, place) = (self.text(HEADING).to_string(), self.text(TURN).to_string());
        let result = self.add_heading(&name, &place);
        if self.tell(result) {
            self.texts.insert(HEADING, String::new());
        }
    }

    pub fn remove_heading(&mut self, name: &str) -> Result<String, String> {
        let mut all = self.headings();
        let place = all
            .iter()
            .position(|h| h.name.eq_ignore_ascii_case(name.trim()));
        let gone = all.remove(place.ok_or(format!("No direction is called \"{name}\""))?);
        self.keep_headings(&all);
        Ok(format!("{} is deleted", gone.name))
    }
}
