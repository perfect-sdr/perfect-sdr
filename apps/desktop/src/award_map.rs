// SPDX-License-Identifier: MPL-2.0

//! Awards on a map: where the countries, grids and states of an award are, and how far one is with each of them. Also
//! the buttons that show the place of a country or of a station on the map and in Google Earth.

use std::rc::Rc;

use gpui::{Context, Div, Stateful, TextAlign, div, px, rgb};
use perfect_sdr_entity::{Award, Kind, Stage, Status, grid_place};
use perfect_sdr_propagation::{Point, sun};

use crate::award_grid::{AMBER, GREEN, stage_words};
use crate::award_lists::{Thing, letter};
use crate::awards::MISSING;
use crate::chart::light_words;
use crate::kml::{self, Mark};
use crate::phone::log::joined;
use crate::station::{Station, clock_at, now};
use crate::theme::*;
use crate::words::prelude::*;

/// So many pixels has a degree when there is room for the letters.
const ROOM: f32 = 7.0;

/// The middle of each state of the USA and of each province of Canada, north and east.
const STATES: &[(&str, f64, f64)] = &[
    ("AK", 64.0, -152.0),
    ("AL", 32.8, -86.8),
    ("AR", 34.8, -92.4),
    ("AZ", 34.3, -111.7),
    ("CA", 37.2, -119.5),
    ("CO", 39.0, -105.5),
    ("CT", 41.6, -72.7),
    ("DE", 39.0, -75.5),
    ("FL", 28.6, -82.4),
    ("GA", 32.6, -83.4),
    ("HI", 20.3, -156.4),
    ("IA", 42.1, -93.5),
    ("ID", 44.4, -114.6),
    ("IL", 40.0, -89.2),
    ("IN", 39.9, -86.3),
    ("KS", 38.5, -98.4),
    ("KY", 37.5, -85.3),
    ("LA", 31.0, -92.0),
    ("MA", 42.3, -71.8),
    ("MD", 39.0, -76.8),
    ("ME", 45.4, -69.2),
    ("MI", 44.3, -85.4),
    ("MN", 46.3, -94.3),
    ("MO", 38.4, -92.5),
    ("MS", 32.7, -89.7),
    ("MT", 47.0, -109.6),
    ("NC", 35.6, -79.4),
    ("ND", 47.4, -100.5),
    ("NE", 41.5, -99.8),
    ("NH", 43.7, -71.6),
    ("NJ", 40.2, -74.7),
    ("NM", 34.4, -106.1),
    ("NV", 39.3, -116.6),
    ("NY", 42.9, -75.5),
    ("OH", 40.3, -82.8),
    ("OK", 35.6, -97.5),
    ("OR", 43.9, -120.6),
    ("PA", 40.9, -77.8),
    ("RI", 41.7, -71.6),
    ("SC", 33.9, -80.9),
    ("SD", 44.4, -100.2),
    ("TN", 35.9, -86.4),
    ("TX", 31.5, -99.3),
    ("UT", 39.3, -111.7),
    ("VA", 37.5, -78.9),
    ("VT", 44.1, -72.7),
    ("WA", 47.4, -120.4),
    ("WI", 44.6, -90.0),
    ("WV", 38.6, -80.6),
    ("WY", 43.0, -107.6),
    ("AB", 55.0, -115.0),
    ("BC", 54.0, -125.0),
    ("MB", 55.0, -97.0),
    ("NB", 46.6, -66.4),
    ("NL", 53.0, -60.0),
    ("NS", 45.1, -63.0),
    ("NT", 64.5, -119.0),
    ("NU", 66.0, -95.0),
    ("ON", 50.0, -86.0),
    ("PE", 46.4, -63.2),
    ("QC", 52.5, -71.8),
    ("SK", 54.0, -106.0),
    ("YT", 63.5, -135.5),
];

/// The USA with Alaska and Hawaii, and Canada, as DXCC numbers.
const WITH_STATES: [u16; 4] = [291, 6, 110, 1];

/// Something that an award counts, at its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub key: String,
    pub name: String,
    pub at: Point,
    /// Nothing for what is missing.
    pub stage: Option<Stage>,
    pub contacts: usize,
}

impl Placed {
    /// How far one is with it.
    pub fn state(&self) -> &'static str {
        self.stage.map_or(MISSING, stage_words)
    }
}

/// The places of a list, as long as the list is the same.
pub struct Kept {
    list: Rc<Vec<Thing>>,
    places: Rc<Vec<Placed>>,
    nowhere: usize,
}

fn color(stage: Option<Stage>) -> gpui::Rgba {
    rgb(match stage {
        None => hue().text_dim,
        Some(Stage::Worked) => AMBER,
        Some(Stage::Submitted) => hue().selected,
        Some(_) => GREEN,
    })
}

/// A dot for each stage: missing and confirmed are rings, so that nobody has to tell the colors apart.
fn is_ring(stage: Option<Stage>) -> bool {
    matches!(stage, None | Some(Stage::NotSubmitted))
}

/// The middle of a large square too, which has only two letters.
fn square(key: &str) -> Option<Point> {
    match key.len() {
        2 => grid_place(&format!("{key}55")).map(|(lat, lon)| (lat - 0.5, lon - 1.0)),
        _ => grid_place(key),
    }
}

impl Station {
    /// Where something is that an award counts: its own place, or else that of the latest contact with it.
    pub fn place_of_thing(&self, award: &Award, thing: &Thing) -> Option<Point> {
        let countries = self.countries();
        let of = |e: &perfect_sdr_entity::Entity| (e.latitude, e.longitude);
        let own = match award.counts {
            Kind::Entity => {
                let country = thing.key.parse().ok().and_then(|n| countries.known(n));
                country.map(of)
            }
            Kind::European | Kind::CqCountry => {
                let country = countries.entities().iter().find(|e| e.prefix == thing.key);
                country.map(of)
            }
            Kind::Grid => square(&thing.key),
            Kind::State if award.within.iter().any(|n| WITH_STATES.contains(n)) => {
                let state = STATES.iter().find(|s| s.0 == thing.key);
                state.map(|s| (s.1, s.2))
            }
            _ => None,
        };
        own.or_else(|| {
            let log = self.award_log();
            let contact = log.contact(thing.contacts.last()?)?;
            let country = || contact.entity.and_then(|n| countries.known(n)).map(of);
            grid_place(contact.contact.get("GRIDSQUARE")).or_else(country)
        })
    }

    /// What the list of the open award shows, each once at its place, and how many of them nobody can place.
    pub fn award_places(&self, award: &Award) -> (Rc<Vec<Placed>>, usize) {
        let list = self.award_things(award, &self.award_view());
        let kept = &self.awards.look.map_kept;
        if let Some(kept) = kept
            .borrow()
            .as_ref()
            .filter(|k| Rc::ptr_eq(&k.list, &list))
        {
            return (kept.places.clone(), kept.nowhere);
        }
        let mut places: Vec<Placed> = Vec::new();
        let mut nowhere = std::collections::HashSet::new();
        let mut known = std::collections::HashMap::new();
        for thing in list.iter() {
            let stage = (thing.status != Status::New).then_some(thing.stage);
            // An award that counts each band has the same place several times, and the best one is shown.
            if let Some(&i) = known.get(&thing.key) {
                let one: &mut Placed = &mut places[i];
                one.stage = one.stage.max(stage);
                one.contacts += thing.contacts.len();
                continue;
            }
            let Some(at) = self.place_of_thing(award, thing) else {
                nowhere.insert(&thing.key);
                continue;
            };
            known.insert(&thing.key, places.len());
            places.push(Placed {
                key: thing.key.clone(),
                name: match (thing.name.is_empty(), thing.key.parse::<u32>().is_ok()) {
                    (true, _) => thing.key.clone(),
                    (_, true) => thing.name.clone(),
                    _ => format!("{} {}", thing.key, thing.name),
                },
                at,
                stage,
                contacts: thing.contacts.len(),
            });
        }
        // What one has lies over what is missing.
        places.sort_by_key(|p| p.stage);
        nowhere.retain(|key| !known.contains_key(*key));
        let (places, nowhere) = (Rc::new(places), nowhere.len());
        *kept.borrow_mut() = Some(Kept {
            list: list.clone(),
            places: places.clone(),
            nowhere,
        });
        (places, nowhere)
    }

    /// The map of the open award.
    pub fn award_globe(&mut self, award: &Award, cx: &mut Context<Self>) -> Stateful<Div> {
        if self.awards.look.map_of != award.id {
            self.awards.look.map_of = award.id.clone();
            self.awards.look.on_map = None;
            self.center_globe();
        }
        self.lay_globe();
        let scene = self.scene();
        let face = scene.face;
        let (places, _) = self.award_places(award);
        let chosen = self.awards.look.on_map.clone();
        let spots: Vec<_> = places.iter().map(|p| face.at(p.at)).collect();
        let marks: Vec<_> = spots.iter().copied().enumerate().collect();
        let usual = around(&spots, self.window.0 < self.window.1);
        let paint = move |b: &mut crate::draw::Brush| {
            scene.ground(b);
            scene.sky(b);
            let pixel = 1.0 / b.scale;
            let roomy = b.scale >= ROOM;
            for (place, spot) in places.iter().zip(&spots) {
                let paint = color(place.stage);
                let line = is_ring(place.stage).then_some(2.0);
                match place.stage {
                    Some(stage) if roomy => {
                        b.circle(*spot, 8.0 * pixel, None, paint);
                        let at = (spot.0, spot.1 + 4.0 * pixel);
                        let ink = match stage {
                            Stage::Submitted => hue().selected_text,
                            Stage::Worked => 0x000000,
                            _ => 0xffffff,
                        };
                        b.text(letter(stage), at, 11.0, TextAlign::Center, ink, None);
                    }
                    None => b.circle(*spot, 3.0 * pixel, Some(1.5), paint),
                    _ => b.circle(*spot, 4.5 * pixel, line, paint),
                }
                if chosen.as_ref() == Some(&place.key) {
                    b.circle(*spot, 12.0 * pixel, Some(2.0), rgb(hue().text_strong));
                }
            }
        };
        let choose = |s: &mut Self, i: usize| {
            let Some(award) = s.open_award() else { return };
            let key = s.award_places(&award).0.get(i).map(|p| p.key.clone());
            s.awards.look.on_map = key;
        };
        self.globe_view(usual, marks, choose, paint, cx)
    }

    /// What was chosen on the map, or what one can do there.
    pub fn award_map_words(&self, award: &Award) -> (String, String) {
        let (places, nowhere) = self.award_places(award);
        let chosen = self.awards.look.on_map.as_ref();
        match chosen.and_then(|key| places.iter().find(|p| p.key == *key)) {
            Some(place) => {
                let contacts = match place.contacts {
                    0 => String::new(),
                    1 => "1 contact".into(),
                    n => format!("{n} contacts"),
                };
                (place.name.clone(), joined([place.state().into(), contacts]))
            }
            None if places.is_empty() => {
                ("Nothing here has a place on the map".into(), String::new())
            }
            None => (
                "Choose a place on the map".into(),
                match nowhere {
                    0 => String::new(),
                    n => format!("Without a place on the map: {n}"),
                },
            ),
        }
    }

    /// Whether something with contacts is chosen on the map.
    pub fn chosen_on_award_map(&self, award: &Award) -> Option<String> {
        let key = self.awards.look.on_map.as_ref()?;
        let places = self.award_places(award).0;
        let place = places.iter().find(|p| p.key == *key)?;
        (place.contacts > 0).then(|| key.clone())
    }

    /// Everything on the map of the award that is not missing, for Google Earth.
    pub fn award_in_earth(&mut self) {
        let Some(award) = self.open_award() else {
            return self.say("Choose an award.");
        };
        let places = self.award_places(&award).0;
        let marks = places.iter().filter(|p| p.stage.is_some()).map(|p| Mark {
            name: p.name.clone(),
            about: vec![p.state().into(), format!("{} contacts", p.contacts)],
            at: p.at,
            ..Mark::default()
        });
        let marks: Vec<_> = marks.collect();
        self.open_marks(&award.short, &marks);
    }

    fn open_marks(&mut self, title: &str, marks: &[Mark]) {
        if marks.is_empty() {
            return self.say("Nothing here has a place on the map");
        }
        match kml::write(title, marks) {
            Ok(path) => self.propagation.map_file = Some(path),
            Err(e) => self.say(e),
        }
    }

    /// Shows a place on the map of the world, with the way to it and the light there.
    pub fn show_place(&mut self, place: Point) {
        self.pick_place(Some(place));
        self.show_the_map();
    }

    /// The country that is open in the table, or the station on the card.
    pub fn country_in_earth(&mut self, number: u16) {
        let countries = self.countries();
        let Some(country) = countries.known(number) else {
            return;
        };
        let mark = Mark {
            name: country.name.clone(),
            about: vec![format!("DXCC {number}, {}", country.prefix)],
            at: (country.latitude, country.longitude),
            ..Mark::default()
        };
        self.open_marks(&mark.name.clone(), &[mark]);
    }

    pub fn looked_up_in_earth(&mut self) {
        let call = self.lookup.shown.clone().unwrap_or_default();
        let facts = self.facts_of(&call);
        let Some(at) = facts.place else {
            return self.say(format!("Nobody knows where {call} is"));
        };
        let name = facts.person.as_ref().map_or("", |p| &p.name).to_string();
        let about = match facts.exact {
            true => String::new(),
            false => "The middle of the country".into(),
        };
        let lines = [name, facts.country.clone(), about];
        let mark = Mark {
            name: call.clone(),
            about: lines.into_iter().filter(|l| !l.is_empty()).collect(),
            at,
            from: self.home_point(),
            time: None,
        };
        self.open_marks(&call, &[mark]);
    }

    /// The buttons that show where a country is.
    pub fn place_buttons(&self, number: u16, cx: &mut Context<Self>) -> Div {
        let country = self.countries().known(number).cloned();
        let place = country.map(|c| (c.latitude, c.longitude));
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(8.0))
            .children(place.map(|place| {
                button("map of country", "Map", false)
                    .on_click(Self::act(cx, move |s| s.show_place(place)))
            }))
            .child(
                button("earth of country", "Google Earth", false)
                    .on_click(Self::act(cx, move |s| s.country_in_earth(number))),
            )
    }

    /// What the sun does at a place now.
    pub fn sun_there(&self, place: Point) -> Vec<(&'static str, String)> {
        let time = now();
        let hour = |t: f64| clock_at(t)[..5].to_string();
        // Clocks follow borders, the sun does not. Nothing here knows the time zones.
        let there = hour(time + place.1 / 15.0 * 3600.0);
        let light = sun::light(place, time).label();
        let mut all = vec![
            ("Sun", light_words(place, time)),
            ("There now", format!("{light}, about {there} by the sun")),
        ];
        let home = self.home_point();
        if let Some((from, to)) = home.and_then(|h| sun::both_grey(h, place, time)) {
            let words = format!("{} to {} UTC", hour(from), hour(to));
            all.push(("Grey line at both ends", words));
        }
        all
    }
}

/// The middle of some places, and how many degrees the shorter side of the map needs for them.
fn around(spots: &[(f32, f32)], upright: bool) -> ((f32, f32), f32) {
    let Some(first) = spots.first() else {
        return ((190.0, 60.0), 180.0);
    };
    let edges = spots.iter().fold((*first, *first), |(a, b), s| {
        ((a.0.min(s.0), a.1.min(s.1)), (b.0.max(s.0), b.1.max(s.1)))
    });
    let ((left, top), (right, bottom)) = edges;
    // A map that is not upright is about twice as wide as it is high.
    let wide = if upright { 1.0 } else { 0.5 };
    let need = ((right - left) * wide).max(bottom - top) * 1.15;
    (
        ((left + right) / 2.0, (top + bottom) / 2.0),
        need.clamp(24.0, 180.0),
    )
}

/// The meaning of the dots.
pub fn map_legend() -> impl Iterator<Item = Div> {
    let all = Stage::ALL.into_iter().rev().map(Some).chain([None]);
    all.map(|stage| {
        let color = color(stage);
        let dot = div().flex_none().size(px(10.0)).rounded_full();
        let dot = match is_ring(stage) {
            true => dot.border_2().border_color(color),
            false => dot.bg(color),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .whitespace_nowrap()
            .text_size(px(small()))
            .child(dot)
            .child(stage.map_or(MISSING, stage_words))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_middle_of_squares_of_both_sizes() {
        let near = |a: Point, b: Point| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(square("JO").unwrap(), (55.0, 10.0)));
        assert!(near(square("JO40").unwrap(), (50.5, 9.0)));
        assert_eq!(square("4"), None);
    }

    #[test]
    fn every_state_and_province_has_a_place() {
        for id in ["was", "canadaward"] {
            let award = perfect_sdr_entity::built_in();
            let award = award.into_iter().find(|a| a.id == id).unwrap();
            for (key, name) in &award.items {
                assert!(STATES.iter().any(|s| s.0 == key), "{name}");
            }
        }
        assert_eq!(STATES.len(), 63);
    }
}
