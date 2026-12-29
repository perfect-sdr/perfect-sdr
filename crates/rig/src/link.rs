// SPDX-License-Identifier: MPL-2.0

//! What every way to a radio can do for it.

use std::time::Duration;

use crate::definition::{Control, When};
use crate::menu::MenuItem;
use crate::scope::Sweep;
use crate::wire::Line;
use crate::{Error, RadioMode, Result};

/// What does not change while the radio is connected.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Portrait {
    /// What the radio calls itself, or its model.
    pub name: Option<String>,
    pub controls: Vec<Control>,
    /// The names of its modes.
    pub modes: Vec<String>,
    /// Whether it can be keyed, send Morse code by itself, give its spectrum, and take commands as they are.
    pub keys: bool,
    /// It can be keyed for the microphone and for data.
    pub has_two_keys: bool,
    pub morse: bool,
    pub spectrum: bool,
    pub raw: bool,
    /// It has to be keyed again and again.
    pub hold: bool,
    /// Its second receiver has a spectrum of its own.
    pub sub_spectrum: bool,
    /// The settings of its menu can be read and changed by their number.
    pub menu: bool,
    /// Those that are known. The others are in its manual.
    pub menu_items: Vec<MenuItem>,
    /// The smallest step of its frequency in Hz, or 0 if that is not known.
    pub step: f64,
}

/// A connection to a radio. Dropping it says goodbye.
pub trait Link {
    fn portrait(&self) -> Portrait;
    /// In Hz. Nothing for a radio that cannot tell.
    fn frequency(&mut self) -> Result<Option<f64>>;
    fn mode(&mut self) -> Result<Option<RadioMode>>;
    /// Whether it transmits, if it can tell.
    fn sending(&mut self) -> Result<Option<bool>>;
    /// When it makes sense to ask for this value.
    fn when(&self, _name: &str) -> When {
        When::Always
    }
    /// The value of one of its controls.
    fn value(&mut self, name: &str) -> Result<Option<f64>>;

    fn set_frequency(&mut self, hz: f64) -> Result<()>;
    /// Takes the names of the portrait, and the plain ones such as USB.
    fn set_mode(&mut self, name: &str) -> Result<()>;
    /// Changes one of its controls, or does what it stands for.
    fn set(&mut self, name: &str, value: f64) -> Result<()>;
    /// Whether changing it, or switching it on, can make the radio transmit.
    fn sends(&self, name: &str) -> bool;
    /// Keys the radio. With `sound` it takes the sound of the computer instead of its microphone, if it knows the
    /// difference.
    fn key(&mut self, on: bool, sound: bool) -> Result<()>;

    /// Switches a wire of its serial port.
    fn line(&mut self, _line: Line, _on: bool) -> Result<()> {
        Err(Error::Rejected)
    }

    /// Hands over the beginning of a text and returns how many bytes of it, which is 0 while there is no room.
    fn morse(&mut self, _text: &str) -> Result<usize> {
        Err(Error::Rejected)
    }
    /// Whether the radio itself says when there is room for more.
    fn morse_is_counted(&self) -> bool {
        false
    }
    fn stop_morse(&mut self) -> Result<()> {
        Ok(())
    }

    /// Sends a command as it is and returns the answer.
    fn raw(&mut self, _text: &str) -> Result<String> {
        Err(Error::Rejected)
    }
    /// Whether that command makes the radio transmit, or might.
    fn raw_sends(&self, _text: &str) -> bool {
        true
    }

    fn spectrum(&mut self, _on: bool) -> Result<()> {
        Err(Error::Rejected)
    }
    fn sweep(&mut self) -> Option<Sweep> {
        None
    }

    /// The same of the second receiver.
    fn sub_sweep(&mut self) -> Option<Sweep> {
        None
    }

    /// A setting of its menu, as text, or as bytes for a radio that speaks in bytes.
    fn menu(&mut self, _number: u32) -> Result<String> {
        Err(Error::Rejected)
    }
    fn set_menu(&mut self, _number: u32, _value: &str) -> Result<()> {
        Err(Error::Rejected)
    }

    /// Whether the key now belongs to sound that goes through the same cable.
    fn has_sound_to_send(&self) -> bool {
        false
    }
    /// It should not be asked more often than this.
    fn calm(&self) -> Duration {
        Duration::ZERO
    }

    /// Called often while there is nothing to do.
    fn idle(&mut self) -> Result<()> {
        Ok(())
    }
}
