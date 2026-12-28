// SPDX-License-Identifier: MPL-2.0

//! What one connected program can do with the radio, in the same way for every protocol.

use std::sync::Arc;

use perfect_sdr_rig::{Control, Kind};

use crate::hub::{Hub, Radio, Wish};
use crate::modes::{Plain, named, plain};
use crate::server::Room;

/// The two frequencies of a radio.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Vfo {
    #[default]
    A,
    B,
}

/// Why something was not done. Each protocol has its own way to say so.
#[derive(Clone, PartialEq, Debug)]
pub enum No {
    /// No radio is connected.
    Connection,
    /// The radio does not have it.
    Missing,
    /// The value is not possible.
    Wrong,
    Refused(String),
}

impl No {
    pub fn words(&self) -> String {
        match self {
            No::Connection => "The radio is not connected".into(),
            No::Missing => "The radio does not have this".into(),
            No::Wrong => "This value is not possible".into(),
            No::Refused(reason) => reason.clone(),
        }
    }
}

pub type Done<T = ()> = Result<T, No>;

/// The place of one program at the radio. It gives back the key when it leaves.
pub struct Desk {
    pub(crate) hub: Arc<Hub>,
    pub(crate) room: Arc<Room>,
    pub(crate) number: u64,
    pub(crate) who: String,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.hub.let_go(self.number, &self.who);
        self.room.leaves(self.number);
    }
}

impl Desk {
    /// Notes what the program asks for, for the person to see.
    pub fn note(&self, request: &str) {
        self.room.note(&self.who, request);
    }

    pub fn radio(&self) -> Radio {
        self.hub.radio()
    }

    /// The radio, if it is there.
    pub fn connected(&self) -> Done<Radio> {
        let radio = self.radio();
        match radio.is_connected() {
            true => Ok(radio),
            false => Err(No::Connection),
        }
    }

    fn ask(&self, wish: Wish) -> Done<String> {
        self.hub
            .ask(self.number, &self.who, wish, || self.room.is_closed())
            .map_err(No::Refused)
    }

    pub fn frequency(&self, vfo: Vfo) -> Done<f64> {
        let radio = self.connected()?;
        match vfo {
            Vfo::A => radio.status.frequency,
            Vfo::B => radio.value("b"),
        }
        .ok_or(No::Missing)
    }

    pub fn tune(&self, vfo: Vfo, hz: f64) -> Done {
        let radio = self.connected()?;
        if !(1e3..=1e12).contains(&hz) {
            return Err(No::Wrong);
        }
        match vfo {
            Vfo::A => self.ask(Wish::Frequency(hz.round())),
            Vfo::B => {
                radio.settable("b")?;
                self.ask(Wish::Set("b".into(), hz.round()))
            }
        }
        .map(drop)
    }

    /// Chooses the mode of the radio that comes closest to this one.
    pub fn choose(&self, mode: Plain) -> Done {
        let radio = self.connected()?;
        let name = named(&radio.status.portrait.modes, mode).ok_or(No::Missing)?;
        self.choose_named(name)
    }

    /// Chooses a mode by the name it has at the radio.
    pub fn choose_named(&self, name: &str) -> Done {
        let radio = self.connected()?;
        let modes = &radio.status.portrait.modes;
        let mode = modes.iter().find(|m| m.eq_ignore_ascii_case(name));
        let mode = mode.ok_or(No::Missing)?;
        if radio.mode() == mode {
            return Ok(());
        }
        self.ask(Wish::Mode(mode.clone())).map(drop)
    }

    pub fn split(&self, on: bool) -> Done {
        let radio = self.connected()?;
        match radio.settable("split") {
            Ok(_) if radio.is_split() == on => Ok(()),
            Ok(_) => self.ask(Wish::Set("split".into(), on.into())).map(drop),
            // One without split is never in split.
            Err(_) if !on => Ok(()),
            Err(no) => Err(no),
        }
    }

    pub fn key(&self, on: bool, sound: bool) -> Done {
        let radio = self.connected()?;
        if on && !radio.status.portrait.keys {
            return Err(No::Missing);
        }
        // A program that has put the radio into a data mode has its sound come from the computer, even if it cannot say so.
        let sound = on && (sound || radio.is_data());
        self.ask(Wish::Key { on, sound }).map(drop)
    }

    /// Changes one of the controls. A level goes to the nearest possible value.
    pub fn set(&self, name: &str, value: f64) -> Done {
        // This is the key, whatever it is called.
        if name == "ptt" {
            return self.key(value > 0.0, false);
        }
        let radio = self.connected()?;
        let control = radio.settable(name)?;
        let value = match &control.kind {
            Kind::Level {
                low, high, step, ..
            } if value.is_finite() => {
                let step = step.max(1e-9);
                (low + ((value - low) / step).round() * step).clamp(*low, *high)
            }
            Kind::Switch if value.is_finite() => f64::from(value != 0.0),
            Kind::Choice(all)
                if value.fract() == 0.0 && (0.0..all.len() as f64).contains(&value) =>
            {
                value
            }
            Kind::Frequency if (1e3..=1e12).contains(&value) => value.round(),
            Kind::Action => 1.0,
            _ => return Err(No::Wrong),
        };
        self.ask(Wish::Set(control.name.clone(), value)).map(drop)
    }

    pub fn morse(&self, text: &str) -> Done {
        let radio = self.connected()?;
        if !radio.status.portrait.morse {
            return Err(No::Missing);
        }
        if !radio.allowed {
            return Err(No::Refused("Switch on Allow transmitting first".into()));
        }
        self.ask(Wish::Morse(text.into())).map(drop)
    }

    pub fn stop_morse(&self) -> Done {
        self.connected()?;
        self.ask(Wish::StopMorse).map(drop)
    }

    /// Sends a command of the radio itself.
    pub fn raw(&self, command: &str) -> Done<String> {
        let radio = self.connected()?;
        if !radio.status.portrait.raw {
            return Err(No::Missing);
        }
        self.ask(Wish::Raw(command.into()))
    }
}

impl Radio {
    pub fn value(&self, name: &str) -> Option<f64> {
        self.status.values.get(name).copied()
    }

    pub fn control(&self, name: &str) -> Option<&Control> {
        self.status
            .portrait
            .controls
            .iter()
            .find(|c| c.name == name)
    }

    fn settable(&self, name: &str) -> Done<&Control> {
        self.control(name).filter(|c| c.settable).ok_or(No::Missing)
    }

    pub fn name(&self) -> &str {
        self.status.name.as_deref().unwrap_or("Radio")
    }

    /// As the radio calls it.
    pub fn mode(&self) -> &str {
        self.status.mode.as_ref().map_or("", |m| m.name.as_str())
    }

    pub(crate) fn plain(&self) -> Option<Plain> {
        plain(self.mode())
    }

    pub(crate) fn is_data(&self) -> bool {
        use Plain::*;
        matches!(self.plain(), Some(DataLsb | DataUsb | DataFm | DataAm))
    }

    pub fn is_split(&self) -> bool {
        self.value("split").is_some_and(|s| s > 0.0)
    }

    pub fn is_on(&self, name: &str) -> bool {
        self.value(name).is_some_and(|s| s > 0.0)
    }

    /// A level as a part of what is possible, from 0 to 1.
    pub fn part(&self, name: &str) -> Option<f64> {
        let (Kind::Level { low, high, .. } | Kind::Meter { low, high, .. }) =
            &self.control(name)?.kind
        else {
            return None;
        };
        let highest = high.max(low + 1e-9);
        Some((self.value(name)? / highest).clamp(0.0, 1.0))
    }

    /// The value of a level that is this part of what is possible.
    pub fn of(&self, name: &str, part: f64) -> Done<f64> {
        match &self.settable(name)?.kind {
            Kind::Level { high, .. } if part.is_finite() => Ok(high * part.clamp(0.0, 1.0)),
            _ => Err(No::Wrong),
        }
    }

    /// The names of a choice, which are known before the radio has told which one it is.
    pub fn names(&self, name: &str) -> Option<&[String]> {
        match &self.control(name)?.kind {
            Kind::Choice(all) => Some(all),
            _ => None,
        }
    }

    /// The names of a choice and the one that is chosen.
    pub fn choices(&self, name: &str) -> Option<(&[String], usize)> {
        Some((self.names(name)?, self.value(name)? as usize))
    }
}
