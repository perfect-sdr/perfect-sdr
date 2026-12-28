// SPDX-License-Identifier: MPL-2.0

//! What a key or a knob can do beside the functions of the search: a digit of a frequency, a step, more or less of a
//! slider or of a value of the transceiver.
//!
//! What can be turned is a [`Turn`]. A key does it once, up or down, which is a [`Deed`].

use std::collections::HashMap;

use perfect_sdr_rig::Kind;

use crate::commands::SLIDERS;
use crate::search::RECEIVER_SLIDERS;
use crate::station::*;

/// The digits of a frequency: from 1 Hz to 1 GHz.
const PLACES: [&str; 10] = [
    "1 Hz", "10 Hz", "100 Hz", "1 kHz", "10 kHz", "100 kHz", "1 MHz", "10 MHz", "100 MHz", "1 GHz",
];
const STEP: &str = "step";
const VALUE: &str = "Transceiver value: ";
/// How much a key changes a slider, in percent.
const NOTCH: f64 = 5.0;
/// So long the transceiver may take to say where it is, in frames of 25 ms.
const PATIENCE: u64 = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whose {
    Receiver,
    Transceiver,
}

/// Something that goes up and down.
#[derive(Clone, Debug, PartialEq)]
pub enum Turn {
    /// By the step for the mouse wheel.
    Step(Whose),
    /// One digit of the frequency, by its place from the right.
    Digit(Whose, usize),
    Slider(&'static str, Slider),
    /// A value of the connected transceiver, by its name on the screen.
    Value(String),
}

impl Turn {
    pub fn name(&self) -> String {
        let whose = |w: &Whose| match w {
            Whose::Receiver => "Receiver",
            Whose::Transceiver => "Transceiver",
        };
        match self {
            Self::Step(w) => format!("{} {STEP}", whose(w)),
            Self::Digit(w, place) => format!("{} {}", whose(w), PLACES[(*place).min(9)]),
            Self::Slider(name, _) => (*name).into(),
            Self::Value(label) => format!("{VALUE}{label}"),
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        if let Some(label) = name.strip_prefix(VALUE) {
            return Some(Self::Value(label.into()));
        }
        Self::fixed().find(|t| t.name().eq_ignore_ascii_case(name))
    }

    /// Those that are there without a transceiver.
    fn fixed() -> impl Iterator<Item = Self> {
        let frequencies = [Whose::Receiver, Whose::Transceiver]
            .into_iter()
            .flat_map(|w| {
                std::iter::once(Self::Step(w))
                    .chain((0..PLACES.len()).map(move |p| Self::Digit(w, p)))
            });
        let sliders = RECEIVER_SLIDERS.into_iter().chain(SLIDERS);
        frequencies.chain(sliders.map(|(name, slider)| Self::Slider(name, slider)))
    }

    /// The words of a key that does it upwards and downwards.
    fn ways(&self) -> [&'static str; 2] {
        match self {
            Self::Step(_) | Self::Digit(..) => [" up", " down"],
            _ => [", more", ", less"],
        }
    }
}

/// One press of a key.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Turn(Turn, bool),
    /// By its name in [`PLAIN`].
    Plain(usize),
}

type Plain = (&'static str, fn(&mut Station));

/// What the usual keys do and the search has only on one of the screens, or not at all.
const PLAIN: [Plain; 4] = [
    ("Previous receiver", |s| {
        let count = s.receivers.len();
        if count > 0 {
            s.select((s.selected() + count - 1) % count);
        }
    }),
    ("Back 10 s", Station::jump_back),
    ("Ahead 10 s", Station::jump_ahead),
    ("Live", Station::go_live),
];

impl Deed {
    pub fn name(&self) -> String {
        match self {
            Self::Turn(turn, up) => format!("{}{}", turn.name(), turn.ways()[usize::from(!up)]),
            Self::Plain(i) => PLAIN[*i].0.into(),
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        if let Some(i) = PLAIN.iter().position(|p| p.0.eq_ignore_ascii_case(name)) {
            return Some(Self::Plain(i));
        }
        [" up", ", more", " down", ", less"]
            .into_iter()
            .enumerate()
            .find_map(|(i, end)| {
                let start = name.get(..name.len().checked_sub(end.len())?)?;
                let turn = Turn::named(start)?;
                let fits =
                    name[start.len()..].eq_ignore_ascii_case(end) && turn.ways()[i / 2] == end;
                fits.then_some(Self::Turn(turn, i < 2))
            })
    }
}

/// Whether holding the key does it again and again.
pub fn repeats(name: &str) -> bool {
    matches!(Deed::named(name), Some(Deed::Turn(..))) || ["Tune up", "Tune down"].contains(&name)
}

/// Where something was sent, until the transceiver says so itself.
#[derive(Default)]
pub struct Aims(HashMap<String, (f64, u64)>);

impl Aims {
    fn from(&self, name: &str, told: Option<f64>, ticks: u64) -> Option<f64> {
        let aim = self.0.get(name).filter(|a| ticks < a.1 + PATIENCE);
        aim.map(|a| a.0).or(told)
    }
}

impl Station {
    /// Everything that can be turned now.
    pub fn turns(&self) -> Vec<Turn> {
        let controls = &self.transceiver.status.portrait.controls;
        let value = |c: &&perfect_sdr_rig::Control| {
            c.settable && matches!(c.kind, Kind::Level { .. } | Kind::Choice(_))
        };
        let values = controls.iter().filter(value);
        Turn::fixed()
            .chain(values.map(|c| Turn::Value(c.label.clone())))
            .collect()
    }

    /// Everything that a key can do and the search does not know from elsewhere.
    pub fn deeds(&self) -> Vec<Deed> {
        let turns = self.turns().into_iter();
        let both = turns.flat_map(|t| [Deed::Turn(t.clone(), true), Deed::Turn(t, false)]);
        both.chain([Deed::Plain(0)]).collect()
    }

    pub fn do_key_deed(&mut self, deed: &Deed) -> Result<(), String> {
        match deed {
            Deed::Plain(i) => {
                PLAIN[*i].1(self);
                Ok(())
            }
            Deed::Turn(turn, up) => {
                let way = if *up { 1.0 } else { -1.0 };
                let notches = match turn {
                    Turn::Slider(..) => NOTCH,
                    // From one end to the other in about twenty presses.
                    Turn::Value(label) => match self.value_of(label)?.kind {
                        Kind::Level { .. } => NOTCH,
                        _ => 1.0,
                    },
                    _ => 1.0,
                };
                self.turn(turn, way * notches)
            }
        }
    }

    fn value_of(&self, label: &str) -> Result<perfect_sdr_rig::Control, String> {
        let status = &self.transceiver.status;
        if status.connection != perfect_sdr_rig::Connection::Connected {
            return Err("The transceiver is not connected".into());
        }
        let mut all = status.portrait.controls.iter();
        let found = all.find(|c| c.label.eq_ignore_ascii_case(label));
        found.cloned().ok_or(format!("This radio has no {label}"))
    }

    /// Turns something by so many steps. For a slider or a level a step is a hundredth of the way.
    pub fn turn(&mut self, turn: &Turn, steps: f64) -> Result<(), String> {
        match turn {
            Turn::Step(Whose::Receiver) => {
                self.nudge(steps);
                Ok(())
            }
            Turn::Digit(Whose::Receiver, place) => {
                let now = self.receiver().ok_or("There is no receiver")?.frequency;
                self.tune(now + steps * 10f64.powi(*place as i32));
                Ok(())
            }
            Turn::Step(Whose::Transceiver) => {
                let step = self.transceiver_step();
                self.move_transceiver(|hz| {
                    // To the next multiple of the step, like the receiver.
                    let now = hz / step;
                    let base = match steps > 0.0 {
                        true => (now + 1e-6).floor(),
                        false => (now - 1e-6).ceil(),
                    };
                    (base + steps) * step
                })
            }
            Turn::Digit(Whose::Transceiver, place) => {
                let by = steps * 10f64.powi(*place as i32);
                self.move_transceiver(|hz| hz + by)
            }
            Turn::Slider(_, slider) => {
                let now = f64::from(self.value(*slider));
                self.set_value(*slider, (now + steps).clamp(0.0, 100.0) as f32);
                Ok(())
            }
            Turn::Value(label) => {
                let control = self.value_of(label)?;
                let told = self.transceiver.status.values.get(&control.name).copied();
                let now = self.keys.wheel.aims.from(&control.name, told, self.ticks);
                let now = now.ok_or("The radio has not told this value yet")?;
                let to = match &control.kind {
                    Kind::Level {
                        low, high, step, ..
                    } => {
                        let step = step.max(1e-9);
                        let far = ((high - low) / 100.0 * steps.abs() / step).round().max(1.0);
                        (now + far * step * steps.signum()).clamp(*low, *high)
                    }
                    Kind::Choice(all) => (now + steps.signum()).rem_euclid(all.len().max(1) as f64),
                    _ => return Err(format!("{label} cannot be turned")),
                };
                self.remember_aim(&control.name, to);
                self.set_transceiver_control(&control.name, to)
            }
        }
    }

    /// Sets something that has two ends to this part of its way, from 0 to 1.
    pub fn turn_to(&mut self, turn: &Turn, part: f64) -> Result<(), String> {
        match turn {
            Turn::Slider(_, slider) => {
                self.set_value(*slider, (part * 100.0) as f32);
                Ok(())
            }
            Turn::Value(label) => {
                let control = self.value_of(label)?;
                let to = match &control.kind {
                    Kind::Level {
                        low, high, step, ..
                    } => {
                        let step = step.max(1e-9);
                        let steps = ((high - low) * part / step).round();
                        (low + steps * step).clamp(*low, *high)
                    }
                    Kind::Choice(all) => (part * (all.len().max(1) - 1) as f64).round(),
                    _ => return Err(format!("{label} cannot be turned")),
                };
                self.set_transceiver_control(&control.name, to)
            }
            _ => Ok(()),
        }
    }

    fn remember_aim(&mut self, name: &str, to: f64) {
        let ticks = self.ticks;
        self.keys.wheel.aims.0.insert(name.into(), (to, ticks));
    }

    /// The next turn comes before the transceiver has said where it is, so it counts from where it was sent.
    fn move_transceiver(&mut self, to: impl Fn(f64) -> f64) -> Result<(), String> {
        const HZ: &str = "frequency";
        let told = self.transceiver.status.frequency;
        let told = told.ok_or("The transceiver is not connected")?;
        let now = self.keys.wheel.aims.from(HZ, Some(told), self.ticks);
        let hz = to(now.unwrap_or(told)).round().max(1e3);
        self.remember_aim(HZ, hz);
        self.set_transceiver(Some(hz), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_deed_is_found_by_its_name() {
        let values = [Turn::Value("RF power".into())];
        for turn in Turn::fixed().chain(values) {
            assert_eq!(Turn::named(&turn.name()), Some(turn.clone()));
            for up in [true, false] {
                let deed = Deed::Turn(turn.clone(), up);
                assert_eq!(
                    Deed::named(&deed.name()),
                    Some(deed.clone()),
                    "{}",
                    deed.name()
                );
                assert!(repeats(&deed.name()));
            }
        }
        for name in [
            "Tune up",
            "Volume",
            " up",
            "",
            "Transceiver macro: up",
            "ü up",
        ] {
            assert_eq!(Deed::named(name), None, "{name}");
        }
        assert_eq!(Deed::named("live"), Some(Deed::Plain(3)));
        assert!(!repeats("Mute or unmute"));
    }
}
