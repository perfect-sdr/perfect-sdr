// SPDX-License-Identifier: MPL-2.0

//! What a public radio is good for: which ones suit the QO-100 satellite, FT8, SSTV and so on, which are the best of
//! them, and where to begin.
//!
//! All of it comes from what the lists say about the radios, the time of day where they stand, and the orbits of the
//! weather satellites. No radio is asked.

use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use perfect_sdr_engine::WEATHER_WIDTH;
use perfect_sdr_orbit::{Location, next_passes};

use super::Shared;
use crate::choice::At;
use crate::digital::{BAND, CW};
use crate::logbook::distance;
use crate::orbit::SATELLITES;
use crate::qo100;
use crate::station::*;

/// What somebody wants to hear with a public radio.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Aim {
    #[default]
    All,
    Qo100,
    Spots,
    Ft8,
    Sstv,
    Weather,
    Digital,
}

/// Where a radio begins, on the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub hz: f64,
    pub mode: Mode,
    /// What is sent there.
    pub what: &'static str,
}

impl Start {
    pub fn words(&self) -> String {
        format!("{}, {:.3} MHz", self.what, self.hz / 1e6)
    }
}

/// A weather satellite that comes by a radio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flyby {
    pub name: &'static str,
    pub rise: f64,
    pub set: f64,
    pub highest: f64,
}

impl Flyby {
    pub fn words(&self, now: f64) -> String {
        let when = match (self.rise - now) / 60.0 {
            soon if soon <= 0.0 => "now".into(),
            soon if soon < 90.0 => format!("in {:.0} min", soon.ceil()),
            later => format!("in {:.0} h", later / 60.0),
        };
        format!("{when}, {:.0}° high, {}", self.highest, self.name)
    }
}

/// The beacon in Morse code at the lower end of the transponder of QO-100, in Hz. It is always there.
const MORSE_BEACON: f64 = 10_489.5e6;
/// The mode of the German weather service, that sends text day and night from near Hamburg.
const WEATHER_TEXT: &str = "RTTY 50/450";
/// Where it sends, in Hz, the middle between the two tones: by day, at night, and at night not far away.
const WEATHER_PLACES: [f64; 3] = [10_100.8e3, 7_646e3, 4_583e3];
/// So close, in km, the lowest one is the best at night.
const CLOSE: f64 = 1_200.0;
const WEATHER_TEXT_FROM: Location = Location {
    latitude: 53.67,
    longitude: 9.81,
    height: 0.0,
};
/// So far, in km, they are heard well, and not closer: the waves of these bands jump over what is near.
const REACH: std::ops::Range<f64> = 150.0..2_800.0;
/// Lower passes of a weather satellite give hardly a picture, in degrees.
const HIGH: f64 = 25.0;
/// So many seconds of a pass have to be left.
const LEFT: f64 = 240.0;
const DAY: f64 = 86_400.0;
/// The next passes are worked out again after this time.
const FRESH: Duration = Duration::from_secs(120);

/// Whether the sun is up there.
pub fn is_day(at: Location, now: f64) -> bool {
    perfect_sdr_propagation::sun::height((at.latitude, at.longitude), now) > 0.0
}

/// What a converter in front of a radio for QO-100 takes off, in Hz, from words such as "Eshail-2, 10057.5MHz LO".
pub fn converter(text: &str) -> Option<f64> {
    let text = text.to_lowercase();
    let known = ["qo-100", "qo100", "eshail", "es'hail", "es-hail"];
    if !known.iter().any(|name| text.contains(name)) {
        return None;
    }
    text.split(|c: char| !c.is_ascii_digit() && c != '.')
        .find_map(|number| qo100::lnb(number).filter(|hz| *hz > 7e9))
}

impl Aim {
    pub const ALL: [Aim; 7] = [
        Aim::All,
        Aim::Qo100,
        Aim::Spots,
        Aim::Ft8,
        Aim::Sstv,
        Aim::Weather,
        Aim::Digital,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Aim::All => "All",
            Aim::Qo100 => "QO-100",
            Aim::Spots => "DX spots",
            Aim::Ft8 => "FT8",
            Aim::Sstv => "SSTV",
            Aim::Weather => "Weather",
            Aim::Digital => "Digital",
        }
    }

    /// What there is to hear, and what Connect does.
    pub fn about(self) -> &'static str {
        match self {
            Aim::All => {
                "Choose above what you want to try. Only the radios that suit it are shown then, the best ones first, and Connect goes to the right screen and frequency."
            }
            Aim::Qo100 => {
                "Talks through the satellite QO-100, received with somebody else's dish. Connect opens the page of the satellite on its Morse beacon, which is always there, and sets the converter (LNB) to that of the dish. Such a radio sends only a small part at a time: go up to 10489.650 to 10489.850 MHz for voices."
            }
            Aim::Spots => {
                "The spots themselves come over the internet: switch on a source on the DX spots screen. With one of these radios you hear the station when you click its spot. A radio near you hears about what you would hear."
            }
            Aim::Ft8 => {
                "There are stations day and night. Connect goes to 14.074 MHz while it is day at the radio and to 7.074 MHz at night, and reads by itself. The first ones appear after about half a minute."
            }
            Aim::Sstv => {
                "Amateurs send pictures on 14.230 MHz, mostly by day and at weekends, not all the time. Connect waits there, and a picture appears by itself. Radios where it is day come first."
            }
            Aim::Weather => {
                "The Meteor satellites are heard only while they fly over the radio, for about ten minutes. The radios with the next good pass come first. Connect goes to 137.900 MHz, and the picture appears by itself."
            }
            Aim::Digital => {
                "The German weather service sends text in RTTY day and night. Connect goes there with radios in its reach, and to Morse code between amateurs with the others."
            }
        }
    }

    /// What is said if no radio is there for it.
    pub fn nothing(self) -> &'static str {
        match self {
            Aim::Qo100 => {
                "Nobody shares a radio for QO-100 with programs at the moment. The one of AMSAT-DL and BATC at eshail.batc.org.uk/nb works in a browser only."
            }
            _ => "No radio in the lists suits this at the moment.",
        }
    }

    fn screen(self) -> Screen {
        match self {
            Aim::All => Screen::Receive,
            Aim::Qo100 => Screen::Satellites,
            Aim::Spots => Screen::Spots,
            Aim::Ft8 => Screen::Ft8,
            Aim::Sstv => Screen::Sstv,
            Aim::Weather => Screen::Weather,
            Aim::Digital => Screen::Digital,
        }
    }

    /// Where a radio begins. Nothing if it can be used for anything.
    pub fn start(self, radio: &Shared, now: f64) -> Option<Start> {
        let by_day = radio.place.is_none_or(|at| is_day(at, now));
        let at = |day: f64, night: f64| if by_day { day } else { night };
        let (hz, mode, what) = match self {
            Aim::All => return None,
            Aim::Qo100 => (MORSE_BEACON, Mode::Cw, "Morse beacon"),
            Aim::Spots => (at(14.025e6, 7.025e6), Mode::Cw, "Morse code"),
            Aim::Ft8 => (at(14.074e6, 7.074e6), Mode::Usb, "FT8"),
            Aim::Sstv => (14.23e6, Mode::Usb, "Pictures"),
            Aim::Weather => (137.9e6, Mode::Nfm, "Meteor satellites"),
            Aim::Digital => {
                let km = radio
                    .place
                    .and_then(|at| distance(&at.grid(), WEATHER_TEXT_FROM));
                match km.filter(|km| REACH.contains(km)) {
                    Some(km) => {
                        let [day, far, close] = WEATHER_PLACES;
                        let night = if km < CLOSE { close } else { far };
                        (at(day, night), Mode::Usb, "Weather service")
                    }
                    // Somebody is always there, other than on the places of PSK31.
                    None => (at(14.02e6, 7.02e6), Mode::Cw, "Morse code"),
                }
            }
        };
        Some(Start { hz, mode, what })
    }

    /// Whether a radio can be used for this at all.
    pub fn suits(self, radio: &Shared) -> bool {
        let reaches = |low: f64, high: f64| radio.range.0 <= low && radio.range.1 >= high;
        match self {
            Aim::All => true,
            _ if !radio.is_open || !radio.can_tune => false,
            Aim::Qo100 => radio
                .converter
                .is_some_and(|lnb| reaches(MORSE_BEACON - lnb, qo100::BEACON - lnb)),
            Aim::Weather => reaches(137.05e6, 137.95e6) && radio.width >= WEATHER_WIDTH * 1.25,
            _ => reaches(7e6, 14.35e6),
        }
    }

    /// How well it suits. Only the order counts.
    pub fn worth(self, radio: &Shared, km: Option<f64>, flyby: Option<&Flyby>, now: f64) -> i64 {
        let antenna = format!("{} {}", radio.antenna, radio.name).to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| antenna.contains(w));
        let is_high = has(&[
            "discone",
            "vhf",
            "uhf",
            "2m",
            "144",
            "d130",
            "turnstile",
            "qfh",
            "v-dipole",
            "airband",
        ]);
        let is_low = has(&[
            "loop", "wire", "mla", "ala1", "youloop", "yourloop", "beverage", "whip", "dipole",
            "vertical", "windom", "g5rv", "efhw",
        ]);
        match self {
            Aim::Qo100 => radio.free() as i64,
            Aim::Weather => {
                let Some(flyby) = flyby else {
                    return -100_000;
                };
                let minutes = ((flyby.rise - now) / 60.0).max(0.0);
                // An antenna for shortwave hears nothing of it, so half a day of waiting is better.
                let antenna = match (is_high, is_low && !antenna.contains("dipole")) {
                    (true, _) => 60.0,
                    (_, true) => -720.0,
                    _ => 0.0,
                };
                (antenna - minutes) as i64
            }
            _ => {
                // Those that do not measure are somewhere in the middle, if the antenna is right.
                let guess = match (is_low, is_high) {
                    (true, _) => 18.0,
                    (_, true) => 0.0,
                    _ => 8.0,
                };
                let quality = radio.quality.unwrap_or(guess).min(35.0);
                let far = km.unwrap_or(5_000.0).min(15_000.0) / 1_000.0;
                let light = match (self, radio.place) {
                    (Aim::Sstv, Some(at)) if is_day(at, now) => 15.0,
                    (Aim::Digital, _) => match self.start(radio, now) {
                        Some(start) if start.what == "Weather service" => 30.0,
                        _ => 0.0,
                    },
                    _ => 0.0,
                };
                // Rather one where a few others can still get in.
                let room = radio.free().min(3) as f64;
                (10.0 * (quality + light + room - far)) as i64
            }
        }
    }
}

/// The next good pass of each satellite over each place, the first of them.
fn next_flybys(
    orbits: &[(&'static str, std::sync::Arc<perfect_sdr_orbit::Orbit>)],
    places: Vec<(String, Location)>,
    now: f64,
) -> HashMap<String, Flyby> {
    let next = |place: &Location| {
        let of = |(name, orbit): &(&'static str, std::sync::Arc<perfect_sdr_orbit::Orbit>)| {
            next_passes(orbit, place, now, now + DAY, HIGH, 2)
                .into_iter()
                .find(|p| p.set > now + LEFT)
                .map(|p| Flyby {
                    name,
                    rise: p.rise,
                    set: p.set,
                    highest: p.highest,
                })
        };
        orbits
            .iter()
            .filter_map(of)
            .min_by(|a, b| a.rise.total_cmp(&b.rise))
    };
    places
        .into_iter()
        .filter_map(|(address, place)| Some((address, next(&place)?)))
        .collect()
}

impl Station {
    /// Works out in the background when weather satellites pass over the radios, while somebody wants to know it.
    pub(super) fn follow_flybys(&mut self) {
        if let Some(flying) = &self.directory.flying {
            match flying.try_recv() {
                Ok(flybys) => self.directory.flybys = flybys,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => {}
            }
            self.directory.flying = None;
        }
        let is_heard = !self.directory.stands.is_empty() && self.place() == Screen::Weather;
        if !is_heard && self.directory.aim != Aim::Weather {
            return;
        }
        let orbits: Vec<_> = (0..SATELLITES.len())
            .filter(|i| SATELLITES[*i].weather())
            .filter_map(|i| Some((SATELLITES[i].name, self.sky.shared_orbit(i)?)))
            .collect();
        let mut places: Vec<(String, Location)> = self
            .directory
            .all
            .iter()
            .filter(|r| Aim::Weather.suits(r))
            .filter_map(|r| Some((r.address.clone(), r.place?)))
            .collect();
        let stands = self.directory.stands.iter();
        places.extend(stands.map(|(address, place)| (address.clone(), *place)));
        let known = (places.len(), orbits.len());
        let is_fresh = self
            .directory
            .flown
            .is_some_and(|f| f.0.elapsed() < FRESH && (f.1, f.2) == known);
        if is_fresh || orbits.is_empty() || places.is_empty() {
            return;
        }
        self.directory.flown = Some((Instant::now(), known.0, known.1));
        let (sender, flying) = channel();
        std::thread::spawn(move || _ = sender.send(next_flybys(&orbits, places, now())));
        self.directory.flying = Some(flying);
    }

    /// The radio that was just connected goes to what it was chosen for. Returns whether it was chosen for something.
    pub fn follow_aim(&mut self, device: usize) -> bool {
        let address = self.address(device).to_string();
        let Some((_, aim)) = self
            .directory
            .then
            .take_if(|t| crate::config::is_same(&t.0, &address))
        else {
            return false;
        };
        let radio = self.directory.all.iter().find(|r| r.address == address);
        let Some((radio, start)) = radio.and_then(|r| Some((r, aim.start(r, now())?))) else {
            return false;
        };
        let converter = radio.converter;
        self.show(aim.screen());
        self.at(At::On(aim.screen()), |s| {
            // What the screen works with from now on is a receiver of this radio.
            match s.receivers.iter().position(|r| r.device == device) {
                Some(index) => s.choose_receiver(index),
                None => {
                    if let Some(center) = s.radio(device).map(|r| r.center) {
                        s.add_receiver(device, center);
                    }
                }
            }
            if s.receiver().is_none_or(|r| r.device != device) {
                return s.say(format!("There can be {MAX_RECEIVERS} receivers at most"));
            }
            match aim {
                Aim::Qo100 => s.hear_beacon(converter, start),
                Aim::Ft8 => s.read_ft8_at(start.hz),
                Aim::Weather => s.receive_weather_at(start.hz),
                Aim::Digital if start.mode == Mode::Cw => {
                    s.choose_digital(CW, false);
                    if !s.is_on(BAND) {
                        s.toggle(BAND);
                    }
                    s.go_to_usual(start.hz);
                }
                Aim::Digital => {
                    // The next refresh would notice it, but the place of the signal is chosen now.
                    s.digital.on_own_screen = true;
                    s.choose_digital(WEATHER_TEXT, false);
                    s.jump_with(start.hz - 1.5e3, start.mode);
                    s.go_to_signal(start.hz);
                }
                _ => s.jump_with(start.hz, start.mode),
            }
        });
        self.say(format!("Connected for {}: {}", aim.label(), start.words()));
        true
    }

    fn hear_beacon(&mut self, converter: Option<f64>, start: Start) {
        let Some(satellite) = (0..SATELLITES.len()).find(|i| qo100::is_it(*i)) else {
            return;
        };
        self.track(satellite);
        if let Some(hz) = converter {
            self.texts.insert(qo100::LNB, format!("{}", hz / 1e6));
            self.unsaved = true;
        }
        let hz = self.at_radio(start.hz);
        self.jump_with(hz, start.mode);
        self.open_signal(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noon and midnight in Berlin at the end of December 2026, in UTC.
    const NOON: f64 = 1_798_455_600.0;
    const MIDNIGHT: f64 = NOON - 43_200.0;

    fn radio(place: (f64, f64)) -> Shared {
        let list = super::super::kiwis::read(super::super::KIWIS).unwrap();
        Shared {
            place: Some(Location {
                latitude: place.0,
                longitude: place.1,
                height: 0.0,
            }),
            ..list[0].clone()
        }
    }

    #[test]
    fn finds_the_converter_of_a_dish() {
        let hz = converter("Eshail-2 RX 70cm IF 10057.5MHz LO Airspy Mini 1.2M offset dish");
        assert_eq!(hz, Some(10_057.5e6));
        assert_eq!(converter("QO-100, LNB 9750"), Some(9_750e6));
        assert_eq!(converter("QO-100 with a dish of 1.2 m"), None);
        assert_eq!(converter("Discone 9750"), None);
    }

    #[test]
    fn begins_where_something_is_sent() {
        let berlin = radio((52.5, 13.4));
        let hz = |aim: Aim, radio: &Shared, now| aim.start(radio, now).unwrap().hz;
        assert_eq!(hz(Aim::Ft8, &berlin, NOON), 14.074e6);
        assert_eq!(hz(Aim::Ft8, &berlin, MIDNIGHT), 7.074e6);
        assert_eq!(hz(Aim::Digital, &berlin, MIDNIGHT), 4_583e3);
        assert_eq!(hz(Aim::Digital, &radio((41.0, 29.0)), MIDNIGHT), 7_646e3);
        // The weather service is heard in Berlin, but not in New Zealand, where it is day meanwhile.
        assert_eq!(hz(Aim::Digital, &berlin, NOON), 10_100.8e3);
        assert_eq!(hz(Aim::Digital, &radio((-38.0, 176.0)), MIDNIGHT), 14.02e6);
        assert_eq!(Aim::All.start(&berlin, NOON), None);
    }

    #[test]
    fn suits_what_it_can_receive() {
        let kiwi = radio((52.5, 13.4));
        let suits = |radio: &Shared| Aim::ALL.map(|aim| aim.suits(radio));
        assert_eq!(suits(&kiwi), [true, false, true, true, true, false, true]);
        let wide = Shared {
            range: (24e6, 1.7e9),
            width: 2e6,
            ..kiwi.clone()
        };
        assert_eq!(
            suits(&wide),
            [true, false, false, false, false, true, false]
        );
        let dish = Shared {
            range: (431.95e6, 432.55e6),
            width: 9_375.0,
            converter: Some(10_057.5e6),
            ..kiwi.clone()
        };
        assert_eq!(
            suits(&dish),
            [true, true, false, false, false, false, false]
        );
        let shut = Shared {
            is_open: false,
            ..kiwi
        };
        assert_eq!(
            suits(&shut),
            [true, false, false, false, false, false, false]
        );
    }

    #[test]
    fn the_better_one_comes_first() {
        let near = radio((52.5, 13.4));
        let weak = Shared {
            quality: Some(9.0),
            ..near.clone()
        };
        let worth = |aim: Aim, radio: &Shared, km| aim.worth(radio, Some(km), None, NOON);
        assert!(worth(Aim::Ft8, &near, 500.0) > worth(Aim::Ft8, &weak, 500.0));
        assert!(worth(Aim::Ft8, &near, 500.0) > worth(Aim::Ft8, &near, 9_000.0));
        let dark = radio((-38.0, 176.0));
        assert!(worth(Aim::Sstv, &near, 500.0) > worth(Aim::Sstv, &dark, 500.0));

        let soon = Flyby {
            name: "METEOR-M2 4",
            rise: NOON + 600.0,
            set: NOON + 1_300.0,
            highest: 61.7,
        };
        let later = Flyby {
            rise: NOON + 9_000.0,
            ..soon
        };
        let worth = |radio: &Shared, flyby| Aim::Weather.worth(radio, None, flyby, NOON);
        let roof = |antenna: &str| Shared {
            antenna: antenna.into(),
            ..near.clone()
        };
        assert!(worth(&roof(""), Some(&soon)) > worth(&roof(""), Some(&later)));
        assert!(worth(&roof("Discone"), Some(&later)) > worth(&roof("Long wire"), Some(&soon)));
        assert!(worth(&roof("Long wire"), Some(&soon)) > worth(&roof("Discone"), None));
        assert_eq!(soon.words(NOON), "in 10 min, 62° high, METEOR-M2 4");
        assert_eq!(soon.words(NOON + 700.0), "now, 62° high, METEOR-M2 4");
        assert_eq!(later.words(NOON), "in 2 h, 62° high, METEOR-M2 4");
    }
}
