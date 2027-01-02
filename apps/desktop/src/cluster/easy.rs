// SPDX-License-Identifier: MPL-2.0

//! The DX spots screen for somebody who never saw one: what a person is looking for, how near to them a station was
//! heard, and a spot in plain words. How it looks is in `tablet/spot_easy.rs` and `phone/spot_easy.rs`.

use perfect_sdr_cluster::{Kind, Program, Spot};
use perfect_sdr_entity::way;
use perfect_sdr_orbit::Location;

use super::console::{SPOTS, VIEW};
use super::list::Row;
use super::{AROUND, POTA, REPORTER, SWITCH, WEB, WWFF, Worked, age};
use crate::screen::mhz;
use crate::station::*;
use crate::words::raw;

/// What somebody is looking for in the list.
pub const AIM: &str = "Spots to look for";
pub const BEST: &str = "Best chance";
pub const NEW: &str = "New for you";
pub const PARKS: &str = "Parks and summits";
pub const EVERYTHING: &str = "Everything";
/// Name, picture and what it means.
pub const AIMS: [(&str, &str, &str); 4] = [
    (BEST, "listen", "Heard near you"),
    (NEW, "star", "Not in your logbook yet"),
    (PARKS, "map", "POTA, WWFF, SOTA"),
    (EVERYTHING, "stack", "All stations"),
];

/// A station that was heard within so many km may be heard at home too.
const NEAR: f64 = 2500.0;
/// Up to these distances three and four of the four bars are lit.
const CLOSE: [f64; 2] = [500.0, 1500.0];
/// A frequency counts as tuned to if the receiver is this near, in Hz.
const TUNED: f64 = 1500.0;
/// A station that listens further away than this is said by its frequency, in Hz.
const SPLIT: f64 = 30e3;

/// What the sources are called for somebody who does not know them, and what they do.
pub const SOURCES: [(&str, &str, &str); 4] = [
    (
        WEB,
        "Spots from the web",
        "From all over the world. Nothing about you is sent.",
    ),
    (
        POTA,
        "Parks",
        "People on the air from parks, with a small radio. Nothing about you is sent.",
    ),
    (
        WWFF,
        "Nature reserves",
        "People on the air from nature reserves. Nothing about you is sent.",
    ),
    (
        SWITCH,
        "DX cluster",
        "The classic live network. It signs in with your callsign.",
    ),
];
/// Those that send nothing about the person. The button for a first look turns them on.
pub const HARMLESS: [&str; 3] = [WEB, POTA, WWFF];

pub const HELP: &[(&str, &str)] = &[
    (
        AIM,
        "Best chance shows stations that somebody near you heard, the nearest listener first; what is heard near you, you may hear too. New for you shows what your logbook does not have yet. Parks and summits are people outdoors with small radios. Everything is the whole list.",
    ),
    (
        "Heard near you",
        "The bars say how far from you the station was heard: four within 500 km, three within 1500 km, two within 2500 km. It needs your locator in the settings.",
    ),
];

/// What is known about a station, as a sentence with something smaller below it.
pub struct Known {
    pub picture: &'static str,
    pub words: String,
    pub more: String,
}

impl Station {
    pub fn spot_aim(&self) -> &'static str {
        let chosen = self.option(AIM);
        let known = AIMS.iter().find(|a| a.0 == chosen);
        known.map_or(BEST, |a| a.0)
    }

    /// Whether spots come from anywhere.
    pub fn has_spot_source(&self) -> bool {
        let on = [SWITCH, POTA, WEB, WWFF].iter().any(|s| self.is_on(s));
        on || self.option(REPORTER) == AROUND
    }

    /// Nothing was ever turned on, so the screen explains itself first. Whoever chose another view knows the screen.
    pub fn is_new_to_spots(&self) -> bool {
        let untouched = self.option(VIEW) == SPOTS;
        untouched && !self.has_spot_source() && self.cluster.spots.is_empty()
    }

    /// Turns on what sends nothing about the person.
    pub fn begin_spots(&mut self) {
        for name in HARMLESS {
            if !self.is_on(name) {
                self.toggle(name);
            }
        }
    }

    /// How many sources are on, in words.
    pub fn spot_sources_words(&self) -> String {
        let switches = [SWITCH, POTA, WEB, WWFF];
        let on = switches.iter().filter(|s| self.is_on(s)).count();
        match on + usize::from(self.option(REPORTER) != "Off") {
            0 => "Sources, none on".into(),
            1 => "1 source on".into(),
            n => format!("{n} sources on"),
        }
    }

    /// How far from home whoever heard a station is, in km.
    pub fn listener_km(&self, spot: &Spot) -> Option<f64> {
        let home = self.sky.home()?;
        let place = match Location::from_grid(&spot.spotter_grid) {
            Some(l) => (l.latitude, l.longitude),
            None => {
                let countries = self.countries();
                let found = countries.find(spot.spotter.trim_end_matches("-#"))?;
                (found.latitude, found.longitude)
            }
        };
        Some(way((home.latitude, home.longitude), place).km)
    }

    /// Whether a row is what somebody is looking for.
    pub(super) fn fits_aim(&self, aim: &str, row: &Row) -> bool {
        match aim {
            // Without a place of one's own nobody is near, so nobody is left out.
            BEST => self.sky.home().is_none() || row.near.is_some_and(|km| km <= NEAR),
            NEW => row.worked <= Worked::New,
            PARKS => row.spot.reference.is_some(),
            _ => true,
        }
    }

    /// Whether the list has the nearest listener first.
    pub fn nearest_first(&self) -> bool {
        self.spot_aim() != EVERYTHING && self.sky.home().is_some()
    }

    /// What stands beside the name of the list.
    pub fn aim_words(&self) -> &'static str {
        match (self.spot_aim(), self.sky.home().is_some()) {
            (EVERYTHING, _) => "",
            (_, true) => "Nearest listener first",
            (BEST, false) => "Set your locator in the settings to see who is heard near you",
            _ => "",
        }
    }

    /// Why the list is empty, for somebody who does not know what to do next.
    pub fn why_no_easy_spots(&self) -> &'static str {
        let hidden = !self.cluster.spots.is_empty() && self.has_spot_source();
        match self.spot_aim() {
            _ if self.shown_spots().is_empty() => self.why_no_spots(),
            BEST if hidden => "Nobody was heard near you in the last minutes. Look at Everything.",
            NEW if hidden => "Everybody who is on the air now is in your logbook already.",
            PARKS if hidden => "Nobody is in a park or on a summit at the moment.",
            _ => self.why_no_spots(),
        }
    }
}

/// How many of the four bars are lit for a station that was heard so far from home.
pub fn chance(near: Option<f64>) -> usize {
    match near {
        Some(km) if km <= CLOSE[0] => 4,
        Some(km) if km <= CLOSE[1] => 3,
        Some(km) if km <= NEAR => 2,
        Some(_) => 1,
        None => 0,
    }
}

/// The mode as people call it.
pub fn kind_words(spot: &Spot) -> String {
    match spot.kind() {
        Some(Kind::Morse) => "Morse code".into(),
        Some(Kind::Voice) => "Voice".into(),
        _ if spot.mode.is_empty() => "On the air".into(),
        _ => spot.mode.clone(),
    }
}

/// A choice of modes in the words somebody new knows. The choice itself keeps its short name.
pub fn mode_choice_words(mode: &'static str) -> &'static str {
    match mode {
        "All" => "All modes",
        "CW" => "Morse code",
        mode => mode,
    }
}

/// Mode and band, such as "Morse code on 20 m".
pub fn what_words(spot: &Spot) -> String {
    match spot.band_name() {
        "" => format!("{} on {} MHz", kind_words(spot), mhz(spot.frequency)),
        band => format!("{} on {band}", kind_words(spot)),
    }
}

fn number(value: f64) -> String {
    match (value - value.round()).abs() < 0.05 {
        true => format!("{value:.0}"),
        false => format!("{value:.1}"),
    }
}

/// Where a station listens if that is not where it sends.
pub fn listens_words(spot: &Spot) -> Option<String> {
    let away = spot.qsx? - spot.frequency;
    Some(match away {
        a if a.abs() < 50.0 => return None,
        a if a.abs() > SPLIT => format!("Listens on {} MHz", mhz(spot.frequency + a)),
        a if a > 0.0 => format!("Listens {} kHz higher", number(a / 1e3)),
        a => format!("Listens {} kHz lower", number(-a / 1e3)),
    })
}

/// Where somebody is who is not at home.
pub fn outdoors_words(spot: &Spot) -> Option<&'static str> {
    Some(match spot.reference.as_ref()?.0 {
        Program::Pota => "From a park",
        Program::Wwff => "From a nature reserve",
        Program::Sota => "From a summit",
        Program::Iota => "From an island",
    })
}

/// What is worth knowing about a spot beside mode and band, as short as it goes.
pub fn note_words(spot: &Spot) -> String {
    let known = listens_words(spot).or_else(|| outdoors_words(spot).map(String::from));
    known.unwrap_or_else(|| raw(&spot.comment).to_string())
}

impl Station {
    /// Who heard a station, and where.
    pub fn spot_heard_words(&self, row: &Row) -> String {
        match &row.facts.by {
            Some(by) => format!("Heard in {}", by.country),
            None if row.spot.spotter.is_empty() => String::new(),
            None => format!("Heard by {}", raw(&row.spot.spotter)),
        }
    }

    /// How far from home that was, and how long ago.
    pub fn near_words(&self, row: &Row, now: f64) -> String {
        let ago = age(now - row.spot.time);
        match row.near {
            Some(km) => format!("{} from you \u{b7} {ago}", crate::units::about(km)),
            None => ago,
        }
    }

    /// What a contact would bring, if the logbook has anything to compare with.
    pub fn mark_words(&self, row: &Row) -> Option<(&'static str, u32)> {
        if self.award_log().contacts.is_empty() {
            return None;
        }
        let words = match row.worked {
            Worked::Here => "In your logbook",
            other => other.label(),
        };
        Some((words, row.worked.color()))
    }

    /// Whether the receiver of the Listen screen is where a station was spotted.
    pub fn is_tuned_to(&self, spot: &Spot) -> bool {
        self.tuned_hz()
            .is_some_and(|hz| (hz - spot.frequency).abs() <= TUNED)
    }

    /// The name of the radio a spot is listened to with.
    pub fn listening_radio(&self) -> Option<(String, u32)> {
        self.seen_at(crate::choice::At::On(Screen::Receive), |s| {
            s.current().map(|r| (s.radio_title(r), r.color()))
        })
    }

    /// Whether the radio can go where a station is.
    fn reach_words(&self, spot: &Spot) -> &'static str {
        let arrives = self.at_radio(spot.frequency);
        match self.receiver() {
            None => "No radio is connected",
            Some(_) if self.reaches(arrives) => "Your radio reaches this band",
            Some(_) => "This radio does not reach it",
        }
    }

    /// Everything that is known about the chosen station, one sentence for each.
    pub fn known_about(&self, row: &Row, now: f64) -> Vec<Known> {
        let spot = &row.spot;
        let mut all = vec![Known {
            picture: "spec",
            words: format!("{}, {} MHz", what_words(spot), mhz(spot.frequency)),
            more: self.reach_words(spot).into(),
        }];
        let heard = self.spot_heard_words(row);
        if !heard.is_empty() {
            let near = row.near.map(crate::units::about);
            let near = near.map_or(String::new(), |km| format!(", {km} from you"));
            let others = match row.spot.spotters {
                0 | 1 => String::new(),
                n => format!(". {n} stations heard it in the last half hour"),
            };
            all.push(Known {
                picture: "listen",
                words: format!("{heard}{near}, {}", age(now - spot.time)),
                more: format!("Heard by {}{others}", raw(&spot.spotter)),
            });
        }
        if let Some(listens) = listens_words(spot) {
            all.push(Known {
                picture: "chat",
                words: listens,
                more: match spot.comment.is_empty() {
                    true => String::new(),
                    false => format!("From the note of the spot: {}", raw(&spot.comment)),
                },
            });
        } else if !spot.comment.is_empty() {
            all.push(Known {
                picture: "chat",
                words: raw(&spot.comment).to_string(),
                more: "The note of whoever heard it".into(),
            });
        }
        if let Some(outdoors) = outdoors_words(spot) {
            let name = spot.reference.as_ref().map_or("", |r| &r.1);
            let place = [name, spot.place.as_str()];
            let place: Vec<_> = place.into_iter().filter(|p| !p.is_empty()).collect();
            all.push(Known {
                picture: "map",
                words: outdoors.into(),
                more: raw(place.join(", ")).to_string(),
            });
        }
        if !self.award_log().contacts.is_empty() {
            let country = self.spot_country(spot);
            let words = match row.worked {
                Worked::Country => format!("{country} would be a new country in your logbook"),
                Worked::Band => format!("{country} would be new on this band"),
                Worked::Mode => format!("{country} would be new in this kind of mode"),
                Worked::New => "This station is not in your logbook yet".into(),
                Worked::Elsewhere => {
                    "You had this station on another band or in another mode".into()
                }
                Worked::Here => "This station is in your logbook already".into(),
            };
            all.push(Known {
                picture: "star",
                words,
                more: String::new(),
            });
        }
        all
    }

    /// Country, distance and direction of a station, for the line below its callsign.
    pub fn where_words(&self, row: &Row) -> String {
        let country = self.spot_country(&row.spot);
        let far = row.way.map(|w| crate::units::about(w.km));
        let parts = [Some(country), far].into_iter().flatten();
        let parts: Vec<_> = parts.filter(|p| !p.is_empty()).collect();
        parts.join(", ")
    }

    /// The row of the chosen spot, if it is in the list.
    pub fn chosen_row(&self) -> Option<Row> {
        let spot = self.chosen_spot()?;
        Some(self.row_of(spot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(hz: f64, mode: &str) -> Spot {
        Spot {
            call: "Q1ABC".into(),
            frequency: hz,
            mode: mode.into(),
            ..Spot::default()
        }
    }

    #[test]
    fn says_mode_and_band_in_plain_words() {
        assert_eq!(what_words(&spot(14.025e6, "CW")), "Morse code on 20 m");
        assert_eq!(what_words(&spot(7.15e6, "SSB")), "Voice on 40 m");
        assert_eq!(what_words(&spot(50.313e6, "FT8")), "FT8 on 6 m");
        // Between the bands only the frequency is known.
        assert_eq!(what_words(&spot(9.0e6, "")), "On the air on 9.0000 MHz");
    }

    #[test]
    fn says_where_a_station_listens() {
        let mut one = spot(14.025e6, "CW");
        assert_eq!(listens_words(&one), None);
        one.qsx = Some(14.027e6);
        assert_eq!(listens_words(&one).unwrap(), "Listens 2 kHz higher");
        one.qsx = Some(14.0235e6);
        assert_eq!(listens_words(&one).unwrap(), "Listens 1.5 kHz lower");
        one.qsx = Some(14.255e6);
        assert_eq!(listens_words(&one).unwrap(), "Listens on 14.2550 MHz");
        one.qsx = Some(14.025e6);
        assert_eq!(listens_words(&one), None);
    }

    #[test]
    fn a_park_is_named_before_the_comment() {
        let mut one = spot(14.285e6, "SSB");
        one.comment = "59 in DL".into();
        assert!(note_words(&one).contains("59 in DL"));
        one.reference = Some((Program::Pota, "US-0010".into()));
        assert_eq!(note_words(&one), "From a park");
        one.qsx = Some(14.290e6);
        assert_eq!(note_words(&one), "Listens 5 kHz higher");
    }

    #[test]
    fn near_listeners_light_more_bars() {
        assert_eq!(chance(None), 0);
        assert_eq!(chance(Some(120.0)), 4);
        assert_eq!(chance(Some(900.0)), 3);
        assert_eq!(chance(Some(2400.0)), 2);
        assert_eq!(chance(Some(9000.0)), 1);
    }
}
