// SPDX-License-Identifier: MPL-2.0

//! The radio while a satellite passes: converters, corrections, tones, and which frequency goes where.
//!
//! What is said here holds for the receivers of the app, for a radio that the app sends with, and for a transceiver:
//! the satellite sends and hears on frequencies of its own, the Doppler shift moves them, and a converter between
//! antenna and radio moves them once more. [`Station::sat_links`] is the result of all that. What the transceiver is
//! told is in `transceiver/satellite.rs`.

use std::collections::BTreeMap;

use perfect_sdr_logbook::Contact as Entry;
use serde_json::{Value, json};

use super::{Part, View};
use crate::choice::At;
use crate::dialogs::Item;
use crate::orbit::{Channel, SATELLITES};
use crate::qo100;
use crate::station::*;
use crate::transceiver::beside::{SHOWN, UPLINK};
use crate::transceiver::{satellite as radio, second};

/// Where the frequency goes on which the satellite is heard. The other way is [`UPLINK`].
pub const DOWNLINK: &str = "Satellite receive frequency";
pub const RECEIVER: &str = "SDR receiver";

/// Switches.
pub const MODES: &str = "Set the modes for the satellite";
pub const TONES: &str = "Set the tone for the satellite";
pub const SATELLITE_MODE: &str = "Satellite mode of the radio";

pub const STEP: &str = "Satellite tuning step";
pub const EVERY: &str = "Satellite tuning every";
pub const WHILE_SENDING: &str = "Doppler while sending";
const AS_IT_CAN: &str = "As the radio can";
const GOES_ON: &str = "Goes on";
const STANDS: &str = "Stands still";

/// Kept as JSON: the converters, and the corrections by the number of the satellite.
pub const CONVERTERS: &str = "Satellite converters";
pub const CORRECTIONS: &str = "Satellite corrections";

/// What is typed and chosen for a new converter.
pub const FROM: &str = "Converter from, MHz";
pub const TO: &str = "Converter to, MHz";
pub const OFFSET: &str = "Converter offset, MHz";
pub const LINK: &str = "Converter for";
pub const SIDE: &str = "The radio behind it is";
pub const USED_BY: &str = "Converter used by";
const DOWN: &str = "Receive";
const UP: &str = "Send";
const LOWER: &str = "Lower";
const HIGHER: &str = "Higher";

/// A correction can be this large, in Hz.
const FARTHEST: f64 = 50e3;
/// So far beside a signal one still belongs to it, once one was there, in Hz.
const BESIDE: f64 = 50e3;

pub const PART: Part = Part {
    help: &[
        (
            "Radio and satellite",
            "What your transceiver does while a satellite passes: which frequency goes where, converters, corrections and tones. \
             After the pass everything is as it was before.",
        ),
        (
            DOWNLINK,
            "Where the frequency goes on which the satellite is heard, with the Doppler shift. With SDR receiver the app receives. \
             With the others your radio gets it while the satellite is above the horizon. Turn the main knob to move inside a \
             transponder: the send frequency goes along. Second frequency suits a radio that receives on both, and Sub band one \
             with a second receiver.",
        ),
        (
            "Suggest for this radio",
            "Chooses where both frequencies go from what the connected radio can do: satellite mode, a second frequency, or only one.",
        ),
        (
            MODES,
            "Sets the mode of the radio for both ways. Most transponders turn the band around, so you send LSB to be heard in USB. \
             Without this the modes stay as you have set them.",
        ),
        (
            TONES,
            "Many FM satellites only open with a CTCSS tone, such as 67.0 Hz. The radio gets that of the chosen signal for the pass.",
        ),
        (
            SATELLITE_MODE,
            "Radios such as the IC-9700 and TS-2000 have a satellite mode, in which they send and receive at once. It is switched on \
             for the pass and off afterwards. Not used if both ways are in one band, because the radios cannot do that.",
        ),
        (
            STEP,
            "The radio gets a new frequency when it is this far beside. As the radio can is 1 Hz or 10 Hz, depending on the radio. \
             For FM 100 Hz is plenty.",
        ),
        (
            EVERY,
            "The radio gets a new frequency at most this often. Some radios click or stop the scale for a moment each time.",
        ),
        (
            WHILE_SENDING,
            "Some radios, such as the FT-817 and FT-857, take no frequency while they send. As the radio can knows them. \
             Stands still never tunes while the radio sends. A radio that changes its main frequency for sending always stands still.",
        ),
        (
            "Send correction",
            "Moves only the frequency you send on, in Hz, until you hear yourself where you listen. It is kept for each satellite, \
             and also counts when the app sends with an SDR.",
        ),
        (
            "Receive correction",
            "Moves only the frequency on which the satellite is received, in Hz, because the clock of a radio is never exact. It is \
             kept for each satellite. QO-100 needs none in the app itself, because the beacon lock does it.",
        ),
        (
            CONVERTERS,
            "A transverter or a converter between antenna and radio. Give the band on the satellite's side and by how much the radio \
             is lower or higher. Two examples: sending on 2400 MHz with a radio on 432 MHz is from 2400 to 2450, offset 1968, \
             lower. Receiving 10489 MHz on 739 MHz is from 10400 to 10600, offset 9750, lower.",
        ),
        (
            FROM,
            "The lowest frequency the converter takes, on the satellite's side.",
        ),
        (
            TO,
            "The highest frequency the converter takes, on the satellite's side.",
        ),
        (
            OFFSET,
            "The difference between the satellite's side and the radio's side. For a transverter from 2400 to 432 MHz it is 1968.",
        ),
        (LINK, "Whether you receive or send through it."),
        (
            SIDE,
            "Lower: the radio works below the satellite's frequency, as with nearly all transverters. Higher: above it, as with a \
             converter for shortwave.",
        ),
        (
            USED_BY,
            "Both, or only the radios of the app itself or only the transceiver, if just one of them is connected to it.",
        ),
        (
            "Arm the satellite",
            "Some satellites, such as SO-50, sleep until they hear a tone for two seconds. The radio sends 74.4 Hz that long and \
             then goes back to the tone for talking. This transmits, so Allow transmitting has to be on.",
        ),
        (
            "Radio now",
            "What your radio is told at this moment. A is its main frequency, B the second one.",
        ),
        (
            "Move the receive frequency",
            "Goes a little up or down inside the transponder. The send frequency goes along.",
        ),
    ],
    options: &[
        (DOWNLINK, RECEIVER),
        (STEP, AS_IT_CAN),
        (EVERY, "0.5 s"),
        (WHILE_SENDING, AS_IT_CAN),
        (LINK, DOWN),
        (SIDE, LOWER),
        (USED_BY, "Both"),
    ],
    switches: &[(MODES, true), (TONES, true), (SATELLITE_MODE, true)],
    texts: &[
        (CONVERTERS, ""),
        (CORRECTIONS, ""),
        (FROM, ""),
        (TO, ""),
        (OFFSET, ""),
    ],
    typed: &[FROM, TO, OFFSET, LINK, SIDE, USED_BY],
    entries: |name| {
        Some(match name {
            DOWNLINK => vec![RECEIVER, radio::MAIN, radio::SECOND, radio::SUB],
            STEP => vec![AS_IT_CAN, "1 Hz", "10 Hz", "20 Hz", "50 Hz", "100 Hz"],
            EVERY => vec!["0.2 s", "0.5 s", "1 s", "2 s"],
            WHILE_SENDING => vec![AS_IT_CAN, GOES_ON, STANDS],
            LINK => vec![DOWN, UP],
            SIDE => vec![LOWER, HIGHER],
            USED_BY => Used::ALL.map(Used::label).to_vec(),
            _ => return None,
        })
    },
    settings: || {
        vec![
            ("Radio and satellite", Item::Heading),
            (
                "Radio now",
                Item::State(
                    |s| s.radio_words().unwrap_or("Nothing now".into()),
                    |_| Some(("Open", |s| s.show_sat(View::Radio))),
                ),
            ),
            (DOWNLINK, Item::Options),
            (SATELLITE_MODE, Item::Check),
            (MODES, Item::Check),
            (TONES, Item::Check),
            (STEP, Item::Options),
            (EVERY, Item::Options),
            (WHILE_SENDING, Item::Options),
        ]
    },
    functions: &[
        (
            "Suggest where the satellite's frequencies go",
            "Satellites",
            "Suggest for this radio",
            |s| s.suggest_ways(),
        ),
        (
            "Arm the satellite",
            "Satellites",
            "Arm the satellite",
            |s| {
                let done = s.arm_satellite();
                s.or_say(done);
            },
        ),
        ("Send 10 Hz higher", "Satellites", "Send correction", |s| {
            s.correct_link(true, 10.0)
        }),
        ("Send 10 Hz lower", "Satellites", "Send correction", |s| {
            s.correct_link(true, -10.0)
        }),
        (
            "Receive 10 Hz higher",
            "Satellites",
            "Receive correction",
            |s| s.correct_link(false, 10.0),
        ),
        (
            "Receive 10 Hz lower",
            "Satellites",
            "Receive correction",
            |s| s.correct_link(false, -10.0),
        ),
    ],
    follow: |_, _| (),
};

/// Which radio a converter belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Used {
    Both,
    /// Those that the app receives and sends with itself.
    App,
    Transceiver,
}

impl Used {
    const ALL: [Used; 3] = [Used::Both, Used::App, Used::Transceiver];

    pub fn label(self) -> &'static str {
        match self {
            Used::Both => "Both",
            Used::App => "SDR",
            Used::Transceiver => "Transceiver",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let same = |u: &Used| u.label().eq_ignore_ascii_case(name);
        Self::ALL.into_iter().find(same)
    }
}

/// Something between antenna and radio that moves the frequency. All in MHz, the band on the side of the satellite.
#[derive(Clone, PartialEq, Debug)]
pub struct Converter {
    pub up: bool,
    pub from: f64,
    pub to: f64,
    pub offset: f64,
    /// The radio works above the frequency of the satellite.
    pub higher: bool,
    pub used: Used,
}

impl Converter {
    pub fn json(&self) -> Value {
        json!({
            "link": if self.up { "up" } else { "down" },
            "from_mhz": self.from,
            "to_mhz": self.to,
            "offset_mhz": self.offset,
            "radio_is": if self.higher { "higher" } else { "lower" },
            "used_by": self.used.label(),
        })
    }

    fn read(value: &Value) -> Option<Self> {
        let number = |key: &str| value[key].as_f64();
        let found = Self {
            up: value["link"] == "up",
            from: number("from_mhz")?,
            to: number("to_mhz")?,
            offset: number("offset_mhz")?,
            higher: value["radio_is"] == "higher",
            used: Used::named(value["used_by"].as_str().unwrap_or("Both"))?,
        };
        found.check().ok()?;
        Some(found)
    }

    /// Whether it makes sense.
    fn check(&self) -> Result<(), String> {
        let possible = |mhz: f64| mhz.is_finite() && (0.1..=300e3).contains(&mhz);
        if !possible(self.from) || !possible(self.to) || self.from >= self.to {
            return Err(
                "Give the band of the converter from its lower to its upper end, in MHz".into(),
            );
        }
        if !possible(self.offset) {
            return Err("The offset is no number in MHz".into());
        }
        if self.from * 1e6 - self.taken() < 100e3 {
            return Err(
                "The radio would be below 0.1 MHz. Is it higher than the satellite?".into(),
            );
        }
        Ok(())
    }

    /// What is taken off the frequency of the satellite, in Hz.
    fn taken(&self) -> f64 {
        match self.higher {
            true => -self.offset * 1e6,
            false => self.offset * 1e6,
        }
    }

    fn holds(&self, hz: f64) -> bool {
        (self.from..=self.to).contains(&(hz / 1e6))
    }

    pub fn words(&self) -> (String, String) {
        let (low, high) = [self.from, self.to]
            .map(|mhz| mhz - self.taken() / 1e6)
            .into();
        let short = |mhz: f64| {
            format!("{mhz:.3}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        };
        let way = if self.up { UP } else { DOWN };
        let name = format!("{way}, {} to {} MHz", short(self.from), short(self.to));
        let radio = format!("Radio on {} to {} MHz", short(low), short(high));
        let used = match self.used {
            Used::Both => String::new(),
            Used::App => ", only SDR".into(),
            Used::Transceiver => ", only transceiver".into(),
        };
        (name, format!("{radio}{used}"))
    }
}

/// Where one listens and sends without a receiver of the app.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    satellite: usize,
    /// At the satellite, in Hz.
    hz: f64,
    mode: Mode,
}

/// The frequencies and modes of the satellite one works with, in Hz, all of now.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Links {
    /// On the air here, with the Doppler shift: where the satellite arrives, and where to send to be heard.
    pub down_hz: Option<f64>,
    pub up_hz: Option<f64>,
    /// What the radio has to be tuned to for it, behind converters and with the corrections.
    pub radio_down_hz: Option<f64>,
    pub radio_up_hz: Option<f64>,
    /// Such as USB, or nothing.
    pub down_mode: &'static str,
    pub up_mode: &'static str,
    /// CTCSS in Hz.
    pub tone: Option<f64>,
}

/// The same before it is put together, for the parts of the app that need more of it.
#[derive(Clone, Copy)]
pub struct Link {
    /// Where one listens, at the satellite and without the Doppler shift, and in which mode.
    pub sky: f64,
    pub down_mode: Mode,
    pub channel: Option<&'static Channel>,
    /// On the air here.
    pub down: f64,
    pub up: Option<f64>,
    /// Where one sends, at the satellite and without the Doppler shift.
    pub up_sky: Option<f64>,
}

impl Link {
    pub fn up_mode(&self) -> Mode {
        match self.channel {
            Some(channel) => channel.mode_to_send(self.down_mode),
            None => self.down_mode,
        }
    }

    pub fn tone(&self) -> Option<f64> {
        let channel = self.channel.filter(|_| self.up.is_some())?;
        Some(channel.tone).filter(|t| *t > 0.0)
    }
}

impl Channel {
    /// The mode in which one sends to be heard in this one.
    pub fn mode_to_send(&self, heard: Mode) -> Mode {
        let own = match self.send_mode.trim().to_uppercase().as_str() {
            "FM" | "NFM" => Some(Mode::Nfm),
            name => Mode::ALL.into_iter().find(|m| m.label() == name),
        };
        // Most transponders turn the band around.
        let turned = self.width > 0.0 && !self.straight;
        own.unwrap_or(match heard {
            Mode::Usb if turned => Mode::Lsb,
            Mode::Lsb if turned => Mode::Usb,
            mode => mode,
        })
    }
}

#[derive(Default)]
pub struct Tuning {
    pub second: second::Second,
    spot: Option<Spot>,
}

/// A number as people type it.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// How far a frequency in Hz is from what this satellite sends.
fn beside(satellite: usize, hz: f64) -> Option<f64> {
    let far = |c: &Channel| ((c.down * 1e6 - hz).abs() - c.width * 500.0).max(0.0);
    let all = SATELLITES[satellite].channels.iter().map(far);
    all.min_by(f64::total_cmp)
}

impl Station {
    // Converters

    pub fn converters(&self) -> Vec<Converter> {
        let text = self.text(CONVERTERS);
        if text.is_empty() {
            return Vec::new();
        }
        let all: Vec<Value> = serde_json::from_str(text).unwrap_or_default();
        all.iter().filter_map(Converter::read).collect()
    }

    fn keep_converters(&mut self, all: &[Converter]) {
        let all: Vec<Value> = all.iter().map(Converter::json).collect();
        let text = if all.is_empty() {
            String::new()
        } else {
            json!(all).to_string()
        };
        self.texts.insert(CONVERTERS, text);
        self.unsaved = true;
    }

    /// Adds a converter. One for the same band, way and radio is replaced.
    pub fn add_converter(&mut self, new: Converter) -> Result<(), String> {
        new.check()?;
        let mut all = self.converters();
        all.retain(|c| (c.up, c.from, c.to, c.used) != (new.up, new.from, new.to, new.used));
        all.push(new);
        self.keep_converters(&all);
        Ok(())
    }

    pub fn remove_converter(&mut self, index: usize) -> Result<(), String> {
        let mut all = self.converters();
        if index >= all.len() {
            return Err("There is no such converter".into());
        }
        all.remove(index);
        self.keep_converters(&all);
        Ok(())
    }

    /// Adds the one in the fields.
    pub fn add_typed_converter(&mut self) {
        let typed = |name| number(self.text(name)).unwrap_or(f64::NAN);
        let new = Converter {
            up: self.option(LINK) == UP,
            from: typed(FROM),
            to: typed(TO),
            offset: typed(OFFSET),
            higher: self.option(SIDE) == HIGHER,
            used: Used::named(self.option(USED_BY)).unwrap_or(Used::Both),
        };
        match self.add_converter(new) {
            Ok(()) => [FROM, TO, OFFSET].into_iter().for_each(|name| {
                self.texts.insert(name, String::new());
            }),
            Err(e) => self.say(e),
        }
    }

    /// What the converter takes off this frequency of the satellite before it reaches the radio, in Hz.
    pub fn converted(&self, up: bool, used: Used, hz: f64) -> f64 {
        let lnb = !up && qo100::is_it(self.tracked) && (10_400e6..=10_600e6).contains(&hz);
        if lnb && used == Used::App {
            return self.lnb();
        }
        let all = self.converters();
        let fits =
            |c: &&Converter| c.up == up && [Used::Both, used].contains(&c.used) && c.holds(hz);
        // One that is only for this radio goes before one for all.
        let found = all.iter().filter(fits).max_by_key(|c| c.used == used);
        match found {
            Some(converter) => converter.taken(),
            None if lnb => self.lnb(),
            None => 0.0,
        }
    }

    /// The same for a receiver of the app that is tuned to this frequency, if it hears the followed satellite there.
    pub fn converted_back(&self, hz: f64) -> f64 {
        self.converted_from(self.tracked, hz)
    }

    fn converted_from(&self, satellite: usize, hz: f64) -> f64 {
        let all = self.converters();
        let direct = beside(satellite, hz).is_some_and(|far| far <= BESIDE);
        if all.is_empty() || direct {
            return 0.0;
        }
        let channels = SATELLITES[satellite].channels;
        let mut all = all.iter().filter(|c| {
            !c.up
                && c.used != Used::Transceiver
                && c.holds(hz + c.taken())
                && channels.iter().any(|channel| c.holds(channel.down * 1e6))
        });
        all.next().map_or(0.0, Converter::taken)
    }

    /// Whether a receiver listens to a satellite, also through a converter.
    pub fn is_at_satellite(&self, satellite: usize, rx: &Receiver) -> bool {
        let sky = rx.frequency + self.converted_from(satellite, rx.frequency);
        SATELLITES[satellite].channel_at(sky / 1e6).is_some()
    }

    /// What a receiver of the app is tuned to for a frequency of any satellite, in Hz.
    pub fn tunes_to(&self, satellite: usize, mhz: f64) -> f64 {
        let hz = mhz * 1e6;
        match qo100::is_it(satellite) && !qo100::is_it(self.tracked) {
            true => hz.round(),
            false => self.at_receiver(mhz),
        }
    }

    /// Where a frequency of the followed satellite arrives at a receiver of the app, in Hz.
    pub fn at_receiver(&self, mhz: f64) -> f64 {
        let hz = mhz * 1e6;
        (hz - self.converted(false, Used::App, hz)).round()
    }

    /// The same for any frequency on the air in Hz, which only moves if the followed satellite sends there.
    pub fn behind_converter(&self, hz: f64) -> f64 {
        let near = !self.text(CONVERTERS).is_empty()
            && beside(self.tracked, hz).is_some_and(|far| far <= BESIDE);
        match near {
            true => hz - self.converted(false, Used::App, hz),
            false => hz,
        }
    }

    // Corrections

    /// What is added to the frequencies of the followed satellite: for sending, or for receiving, in Hz.
    pub fn link_correction(&self, up: bool) -> f64 {
        let text = self.text(CORRECTIONS);
        if text.is_empty() {
            return 0.0;
        }
        let all: Value = serde_json::from_str(text).unwrap_or_default();
        let own = &all[SATELLITES[self.tracked].number.to_string()];
        own[usize::from(up)].as_f64().unwrap_or(0.0)
    }

    pub fn set_link_correction(&mut self, up: bool, hz: f64) {
        let mut all: BTreeMap<String, [f64; 2]> =
            serde_json::from_str::<Value>(self.text(CORRECTIONS))
                .ok()
                .and_then(|v| {
                    let all = v.as_object()?.iter().filter_map(|(number, both)| {
                        Some((number.clone(), [both[0].as_f64()?, both[1].as_f64()?]))
                    });
                    Some(all.collect())
                })
                .unwrap_or_default();
        let own = all
            .entry(SATELLITES[self.tracked].number.to_string())
            .or_default();
        own[usize::from(up)] = hz.round().clamp(-FARTHEST, FARTHEST);
        all.retain(|_, both| *both != [0.0; 2]);
        let text = if all.is_empty() {
            String::new()
        } else {
            json!(all).to_string()
        };
        self.texts.insert(CORRECTIONS, text);
        self.unsaved = true;
    }

    pub fn correct_link(&mut self, up: bool, by: f64) {
        let to = self.link_correction(up) + by;
        self.set_link_correction(up, to);
    }

    // The links

    /// Whether a transceiver receives the satellite, and not the app.
    pub fn radio_receives(&self) -> bool {
        self.option(DOWNLINK) != RECEIVER && self.is_on(crate::transceiver::SWITCH)
    }

    /// Whether a transceiver was given one of the frequencies.
    pub fn radio_has_links(&self) -> bool {
        self.option(DOWNLINK) != RECEIVER
            || self.option(UPLINK) != SHOWN
            || self.is_on(second::SWITCH)
    }

    /// Where one listens at the satellite, in Hz, and in which mode: with the receiver of the Satellites screen, or
    /// without one with the radio beside the computer.
    fn listens_at(&self) -> Option<(f64, Mode)> {
        if let Some(rx) = self.receiver() {
            let sky = rx.frequency + self.converter();
            let near = if self.is_radio_with_satellite() {
                BESIDE
            } else {
                3e3
            };
            let there = beside(self.tracked, sky).is_some_and(|far| far <= near);
            return there.then_some((sky, rx.mode));
        }
        if let Some(spot) = self.sat.tuning.spot.filter(|s| s.satellite == self.tracked) {
            return Some((spot.hz, spot.mode));
        }
        let channels = SATELLITES[self.tracked].channels;
        let usual = channels.iter().find(|c| c.purpose().talks());
        let usual = usual
            .or(channels.first())
            .filter(|_| self.radio_has_links())?;
        Some((usual.down * 1e6, usual.receive_mode()))
    }

    /// What the satellite sends and hears on where one listens. Works for the screen that is meant, see [`At`].
    pub fn sat_link(&self) -> Option<Link> {
        let (sky, down_mode) = self.listens_at()?;
        Some(self.link_at(sky, down_mode))
    }

    fn link_at(&self, sky: f64, down_mode: Mode) -> Link {
        let satellite = &SATELLITES[self.tracked];
        let view = self.sky.view(self.tracked, now());
        // Further below, the shift says nothing.
        let shift = |hz: f64| {
            view.filter(|v| v.elevation > -5.0)
                .map_or(0.0, |v| v.doppler(hz))
        };
        let up_sky = satellite.send_for(sky / 1e6).map(|mhz| mhz * 1e6);
        Link {
            sky,
            down_mode,
            channel: satellite
                .channel_at(sky / 1e6)
                .map(|i| &satellite.channels[i]),
            down: sky + shift(sky),
            // The movement counts the other way around than for receiving.
            up: up_sky.map(|hz| hz - shift(hz)),
            up_sky,
        }
    }

    /// What a transceiver has to be tuned to, for receiving and for sending.
    pub fn at_transceiver(&self, link: &Link) -> (f64, Option<f64>) {
        let took = self.converted(false, Used::Transceiver, link.sky);
        // The drift of the converter at the dish is known if the app listens to it too.
        let drift = match self.receiver() {
            Some(rx) if qo100::is_it(self.tracked) && took == self.lnb() => rx.shift,
            _ => 0.0,
        };
        let down = link.down - took + drift + self.link_correction(false);
        let up = link.up.zip(link.up_sky).map(|(hz, sky)| {
            hz - self.converted(true, Used::Transceiver, sky) + self.link_correction(true)
        });
        (down, up)
    }

    /// The frequencies one works with now, for other programs.
    pub fn sat_links(&self) -> Links {
        self.seen_at(At::On(Screen::Satellites), |s| {
            let here = s.sat_link();
            // Without a radio on it, those of its first channel.
            let first = SATELLITES[s.tracked].channels.first();
            let first = first.map(|c| s.link_at(c.down * 1e6, c.receive_mode()));
            let Some(link) = here.or(first) else {
                return Links::default();
            };
            let (down, up) = s.at_transceiver(&link);
            let own = s.receiver();
            let own = own.filter(|_| here.is_some() && !s.radio_receives());
            Links {
                down_hz: Some(link.down),
                up_hz: link.up,
                radio_down_hz: Some(own.map_or(down, |rx| rx.received())),
                radio_up_hz: up,
                down_mode: link.down_mode.label(),
                up_mode: link.up.map_or("", |_| link.up_mode().label()),
                tone: link.tone(),
            }
        })
    }

    /// Goes to a signal of the followed satellite: with the receiver of the app, or without one with the transceiver.
    pub fn go_to_channel(&mut self, index: usize) {
        let satellite = self.tracked;
        let Some(channel) = SATELLITES[satellite].channels.get(index) else {
            return;
        };
        if self.receiver().is_some() {
            let hz = self.at_receiver(channel.down);
            return self.jump_with(hz, channel.receive_mode());
        }
        self.sat.tuning.spot = Some(Spot {
            satellite,
            hz: channel.down * 1e6,
            mode: channel.receive_mode(),
        });
    }

    /// Moves where one listens at the satellite.
    pub fn move_downlink(&mut self, by: f64) {
        if let Some(hz) = self.receiver().map(|r| r.frequency) {
            return self.tune(hz + by);
        }
        if let Some((hz, mode)) = self.listens_at() {
            self.sat.tuning.spot = Some(Spot {
                satellite: self.tracked,
                hz: hz + by,
                mode,
            });
        }
    }

    /// Listens in another mode there.
    pub fn set_downlink_mode(&mut self, mode: Mode) {
        if self.receiver().is_some() {
            return self.set_mode(mode);
        }
        if let Some((hz, _)) = self.listens_at() {
            self.sat.tuning.spot = Some(Spot {
                satellite: self.tracked,
                hz,
                mode,
            });
        }
    }

    // How the radio is tuned

    /// The smallest change in Hz that is worth a word to the radio, and the time between two of them in seconds.
    pub fn tuning_pace(&self, finest: f64) -> (f64, f64) {
        let first = |name| {
            self.option(name)
                .split(' ')
                .next()
                .and_then(|n| n.parse().ok())
        };
        (first(STEP).unwrap_or(finest), first(EVERY).unwrap_or(0.5))
    }

    /// Whether the frequency stands still while a radio sends that can be tuned then, or not.
    pub fn stands_still(&self, can: bool) -> bool {
        match self.option(WHILE_SENDING) {
            GOES_ON => false,
            STANDS => true,
            _ => !can,
        }
    }

    // The logbook

    /// Where the transceiver hears this satellite, for a contact without a receiver of the app.
    pub fn heard_by_radio(&self, satellite: &str) -> Option<(f64, &'static str)> {
        let there = self.radio_receives() && SATELLITES[self.tracked].name == satellite;
        let link = self.seen_at(At::On(Screen::Satellites), Self::sat_link);
        link.filter(|_| there)
            .map(|link| (link.sky, link.down_mode.label()))
    }

    /// The satellite one talks through with the transceiver alone, while its screen is open.
    pub fn talks_by_radio(&self) -> Option<&'static str> {
        let there = self.screen == Screen::Satellites
            && self.radio_receives()
            && self.sky.is_up(self.tracked, now());
        let link = self.seen_at(At::On(Screen::Satellites), Self::sat_link);
        let link = link.filter(|_| there)?;
        link.up.map(|_| SATELLITES[self.tracked].name)
    }

    /// Adds to a new contact through a satellite what the app knows: both frequencies, and where the antenna looked.
    /// What is there already stays.
    pub fn note_satellite(&self, entry: &mut Entry) {
        let name = entry.get("SAT_NAME").to_string();
        let Ok(then) = crate::schedule::moment(&entry.date(), &entry.time()) else {
            return;
        };
        // The time of a contact may have no seconds.
        let ago = (now() - then).max(0.0);
        let named = |s: &(usize, &crate::orbit::Satellite)| s.1.name.eq_ignore_ascii_case(&name);
        let Some((index, _)) = SATELLITES.iter().enumerate().find(named) else {
            return;
        };
        if index == self.tracked && ago < 900.0 && then < now() + 60.0 {
            self.note_links(entry);
        }
        if !entry.get("ANT_AZ").is_empty() || !entry.get("ANT_EL").is_empty() {
            return;
        }
        let turned = self.antenna.status.position;
        let turned = turned.filter(|_| ago < 180.0 && index == self.tracked);
        let looked = turned.map(|aim| (aim.looks(), aim.elevation.is_some()));
        let at = if ago < 60.0 { now() } else { then };
        let seen = || {
            let view = self.sky.view(index, at).map(|v| (v.azimuth, v.elevation));
            let still = || {
                let home = self.sky.home().filter(|_| qo100::is_it(index))?;
                let dish = qo100::dish(&home);
                Some((dish.azimuth, dish.elevation))
            };
            view.or_else(still).filter(|v| v.1 > -1.0)
        };
        let calculated = seen();
        let direction = match looked {
            // A rotator that only turns around says nothing about the height.
            Some(((azimuth, _), false)) => Some((azimuth, calculated.map(|c| c.1))),
            Some(((azimuth, elevation), true)) => Some((azimuth, Some(elevation))),
            None => calculated.map(|(azimuth, elevation)| (azimuth, Some(elevation))),
        };
        if let Some((azimuth, elevation)) = direction {
            entry.set("ANT_AZ", &format!("{:.1}", azimuth.rem_euclid(360.0)));
            if let Some(elevation) = elevation {
                entry.set("ANT_EL", &format!("{elevation:.1}"));
            }
        }
    }

    fn note_links(&self, entry: &mut Entry) {
        let Some(link) = self.seen_at(At::On(Screen::Satellites), Self::sat_link) else {
            return;
        };
        let heard = entry.heard_frequency();
        if heard.is_some_and(|hz| (hz - link.sky).abs() > 2.0 * BESIDE) {
            return;
        }
        if entry.mode().is_empty() {
            entry.set_mode(link.down_mode.label());
        }
        if heard.is_none() && entry.sent_frequency().is_none() {
            entry.set_frequency(link.sky);
        }
        if entry.sent_frequency().is_none() && link.up_sky.is_some() {
            entry.set_sent_frequency(link.up_sky);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converter(up: bool, from: f64, to: f64, offset: f64) -> Converter {
        Converter {
            up,
            from,
            to,
            offset,
            higher: false,
            used: Used::Both,
        }
    }

    #[test]
    fn converters_come_back_from_the_disk() {
        let mut one = converter(true, 2400.0, 2450.0, 1968.0);
        assert_eq!(one.taken(), 1968e6);
        assert!(one.holds(2400e6) && !one.holds(2399e6));
        assert_eq!(Converter::read(&one.json()), Some(one.clone()));
        assert_eq!(one.words().1, "Radio on 432 to 482 MHz");
        one.used = Used::Transceiver;
        assert!(one.words().1.ends_with(", only transceiver"));
        assert_eq!(Converter::read(&one.json()), Some(one));
        let shortwave = Converter {
            higher: true,
            ..converter(false, 1.0, 30.0, 125.0)
        };
        assert_eq!(shortwave.taken(), -125e6);
        assert_eq!(Converter::read(&shortwave.json()), Some(shortwave));
        assert_eq!(Converter::read(&json!({"from_mhz": 1})), None);
    }

    #[test]
    fn converters_have_to_make_sense() {
        assert!(converter(false, 10400.0, 10600.0, 9750.0).check().is_ok());
        for (from, to, offset) in [
            (440.0, 430.0, 400.0),
            (430.0, 440.0, 435.0),
            (430.0, 440.0, f64::NAN),
            (f64::NAN, 440.0, 400.0),
            (430.0, f64::INFINITY, 400.0),
            (430.0, 440.0, 0.0),
        ] {
            assert!(
                converter(false, from, to, offset).check().is_err(),
                "{from} {to} {offset}"
            );
        }
    }

    #[test]
    fn one_sends_in_the_other_sideband() {
        let named = |name: &str| SATELLITES.iter().find(|s| s.name == name).unwrap();
        let first = |name: &str| &named(name).channels[0];
        let turned = first("RS-44");
        assert_eq!(turned.mode_to_send(Mode::Usb), Mode::Lsb);
        assert_eq!(turned.mode_to_send(Mode::Lsb), Mode::Usb);
        assert_eq!(turned.mode_to_send(Mode::Cw), Mode::Cw);
        assert_eq!(first("QO-100").mode_to_send(Mode::Usb), Mode::Usb);
        assert_eq!(first("SO-50").mode_to_send(Mode::Nfm), Mode::Nfm);
        let own = |send_mode| Channel {
            send_mode,
            ..*turned
        };
        assert_eq!(own("FM").mode_to_send(Mode::Usb), Mode::Nfm);
        assert_eq!(own("usb").mode_to_send(Mode::Usb), Mode::Usb);
    }

    #[test]
    fn numbers_are_read_as_people_type_them() {
        assert_eq!(number(" 2450,5 "), Some(2450.5));
        assert_eq!(number("\u{2212}3"), Some(-3.0));
        assert_eq!((number(""), number("inf")), (None, None));
    }

    #[test]
    fn a_transponder_has_no_distance_inside() {
        let rs44 = SATELLITES.iter().position(|s| s.name == "RS-44").unwrap();
        assert_eq!(beside(rs44, 435.65e6), Some(0.0));
        assert_eq!(beside(rs44, 435.68e6), Some(10e3));
    }
}
