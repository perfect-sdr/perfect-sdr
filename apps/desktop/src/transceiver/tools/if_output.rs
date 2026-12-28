// SPDX-License-Identifier: MPL-2.0

//! An SDR at the IF output of a radio. Its receiver stays at the middle of the IF while the radio tunes, so the picture
//! shows what is around the frequency of the radio. Tuning the receiver tunes the radio.

use super::super::*;

pub const SWITCH: &str = "Receiver at the IF output";
/// Higher frequencies are lower at the output.
pub const TURNED: &str = "The IF is turned round";
pub const MIDDLE: &str = "IF, MHz";
pub const OFFSETS: &str = "IF offsets, Hz";

/// What is known while it is on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Link {
    device: usize,
    /// Where the radio is, and where that comes out, in Hz.
    radio: f64,
    middle: f64,
    turned: bool,
}

#[derive(Default)]
pub struct IfOutput {
    link: Option<Link>,
    /// Where the radio was sent, until it says that it is there, and when that was in ticks.
    asked: Option<(f64, u64)>,
}

impl Link {
    /// A frequency at the output, as it is on the air.
    fn on_air(&self, hz: f64) -> f64 {
        match self.turned {
            true => self.radio - (hz - self.middle),
            false => self.radio + (hz - self.middle),
        }
    }

    fn at_output(&self, hz: f64) -> f64 {
        match self.turned {
            true => self.middle - (hz - self.radio),
            false => self.middle + (hz - self.radio),
        }
    }
}

/// The offset of a mode in a text such as `LSB 1500, CW -700`.
fn offset(text: &str, mode: Mode) -> f64 {
    let found = text.split([',', ';']).find_map(|part| {
        let (name, hz) = part.trim().split_once([' ', '='])?;
        let is_it = name.eq_ignore_ascii_case(mode.label())
            || mode == Mode::Nfm && name.eq_ignore_ascii_case("FM");
        let hz = hz.trim_matches([' ', '=']).replace('\u{2212}', "-");
        is_it.then(|| hz.parse::<f64>().ok()).flatten()
    });
    found.filter(|hz| hz.abs() <= 1e6).unwrap_or(0.0)
}

/// A voice on the other side of the signal is on the other side of the IF too.
fn mirrored(mode: Mode) -> Mode {
    match mode {
        Mode::Usb => Mode::Lsb,
        Mode::Lsb => Mode::Usb,
        mode => mode,
    }
}

impl Station {
    /// Whether the selected receiver belongs to the radio now, so that nothing else may follow.
    pub fn is_at_if(&self) -> bool {
        self.is_on(SWITCH)
    }

    fn link_of(&self, device: usize) -> Option<Link> {
        self.tools.if_output.link.filter(|l| l.device == device)
    }

    /// What is added to the frequencies of this radio when they are shown, and whether they run the other way.
    pub fn if_offset(&self, device: usize) -> Option<(f64, bool)> {
        let link = self.link_of(device)?;
        Some(match link.turned {
            true => (link.radio + link.middle, true),
            false => (link.radio - link.middle, false),
        })
    }

    /// Where the receiver at the output really is.
    pub fn if_on_air(&self, rx: &Receiver) -> Option<f64> {
        Some(self.link_of(rx.device)?.on_air(rx.frequency))
    }

    /// Where a frequency on the air comes out, if the selected receiver is at the output.
    pub fn at_if(&self, hz: f64) -> Option<f64> {
        let link = self.link_of(self.receiver()?.device)?;
        Some(link.at_output(hz))
    }

    fn if_middle(&self) -> Option<f64> {
        let text = self.text(MIDDLE).trim().replace(',', ".");
        let mhz = text.parse::<f64>().ok()?;
        (0.01..=6000.0).contains(&mhz).then_some(mhz * 1e6)
    }

    pub(super) fn follow_if_output(&mut self) {
        if !self.is_on(SWITCH) {
            self.tools.if_output = IfOutput::default();
            return;
        }
        let (Some(there), Some(middle)) = (self.transceiver.there(), self.if_middle()) else {
            self.tools.if_output = IfOutput::default();
            return;
        };
        let Some((device, frequency, now)) =
            self.receiver().map(|r| (r.device, r.frequency, r.mode))
        else {
            self.tools.if_output = IfOutput::default();
            return;
        };
        let turned = self.is_on(TURNED);
        let mode = there.mode.unwrap_or(now);
        let middle = (middle + offset(self.text(OFFSETS), mode)).round();
        // What it is asked for counts until it is there.
        let state = &mut self.tools.if_output;
        let settled = self.transceiver.status.settled;
        if let Some((hz, tick)) = state.asked
            && ((settled && self.ticks > tick + 2 && (hz - there.hz).abs() < 60.0)
                || self.ticks > tick + 80)
        {
            state.asked = None;
        }
        let radio = state.asked.map_or(there.hz, |a| a.0);
        let new = Link {
            device,
            radio,
            middle,
            turned,
        };
        let old = state.link.replace(new);
        let wanted = if turned { mirrored(mode) } else { mode };
        if now != wanted {
            self.set_mode(wanted);
        }
        if frequency == middle {
            return;
        }
        let known = old.filter(|o| o.device == device && frequency != o.middle);
        if let Some(old) = known {
            // Somebody has tuned the receiver. A frequency far away was typed as it is on the air.
            let near = self.radio(device).map_or(1e6, |r| r.span.max(200e3) * 2.0);
            let hz = match (frequency - old.middle).abs() <= near {
                true => old.on_air(frequency),
                false => frequency,
            };
            let done = self.set_transceiver(Some(hz), None);
            if done.is_ok() {
                let state = &mut self.tools.if_output;
                state.asked = Some((hz, self.ticks));
                if let Some(link) = &mut state.link {
                    link.radio = hz;
                }
            }
            self.or_say(done);
        }
        self.tune(middle);
    }

    pub fn if_words(&self) -> String {
        if !self.is_on(SWITCH) {
            return "Off".into();
        }
        if self.if_middle().is_none() {
            return "Type the IF of the radio in MHz".into();
        }
        match &self.tools.if_output.link {
            Some(link) => format!("The middle of the picture is {} MHz", mhz(link.radio)),
            None => "It needs the transceiver and a receiver".into(),
        }
    }

    pub(super) fn if_state(&self) -> Value {
        json!({
            "on": self.is_on(SWITCH),
            "status": self.if_words(),
            "frequency_hz": self.tools.if_output.link.map(|l| l.radio),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencies_come_back_as_they_went() {
        let mut link = Link {
            device: 0,
            radio: 14.2e6,
            middle: 73.095e6,
            turned: false,
        };
        assert_eq!(link.on_air(73.1e6), 14.205e6);
        assert_eq!(link.at_output(14.205e6), 73.1e6);
        link.turned = true;
        assert_eq!(link.on_air(73.1e6), 14.195e6);
        assert_eq!(link.at_output(14.195e6), 73.1e6);
    }

    #[test]
    fn every_mode_has_its_offset() {
        let text = "LSB 1500, USB=-1500; cw \u{2212}700, FM 0";
        assert_eq!(offset(text, Mode::Lsb), 1500.0);
        assert_eq!(offset(text, Mode::Usb), -1500.0);
        assert_eq!(offset(text, Mode::Cw), -700.0);
        assert_eq!(offset(text, Mode::Am), 0.0);
        assert_eq!(offset("LSB 5e9", Mode::Lsb), 0.0);
    }
}
