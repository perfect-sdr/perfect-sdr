// SPDX-License-Identifier: MPL-2.0

//! Where the own signal lies: where one reads, or at a place of its own.

use super::options::LOCK;
use super::*;

/// How far the own tone moves with one press, in Hz.
pub const STEP: f64 = 10.0;

/// A place of the own signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Own {
    /// Of the receiver, and its mode.
    of: (u64, Mode),
    /// Hz from the dial.
    offset: f64,
}

/// The nearest tone that a transmitter lets through completely, on this side of the dial.
fn possible(offset: f64, side: Mode, width: f64) -> f64 {
    let half = (width / 2.0).min((SENT.1 - SENT.0) / 2.0);
    let hz = offset.abs().clamp(SENT.0 + half, SENT.1 - half);
    if side == Mode::Lsb { -hz } else { hz }
}

impl Station {
    /// How wide what is sent is, in Hz.
    fn width_to_send(&self) -> f64 {
        match self.digital_work() {
            DigitalWork::Text(mode) | DigitalWork::Band(mode) => mode.width(),
            _ => 100.0,
        }
    }

    /// Distance of the own signal from the dial. `None` while the whole band is read and no station was chosen.
    pub(super) fn send_offset(&self, rx: &Receiver) -> Option<f64> {
        let own = |own: &Option<Own>| own.filter(|o| o.of == (rx.id, rx.mode)).map(|o| o.offset);
        if self.is_on(LOCK)
            && let Some(offset) = own(&self.outgoing.tone)
        {
            return Some(offset);
        }
        match self.digital_work() {
            DigitalWork::Band(_) | DigitalWork::MorseBand => {
                let hz = self.outgoing.aim.filter(|a| a.0 == rx.id)?.1;
                Some(hz - rx.frequency)
            }
            _ => Some(self.digital_offset(rx)),
        }
    }

    /// Keeps the own tone where it is as long as [`LOCK`] is on. Runs with every tick.
    pub(super) fn follow_tone(&mut self) {
        if !self.is_on(LOCK) {
            self.outgoing.tone = None;
            return;
        }
        let Some(rx) = self.receivers.get(self.selected_on(self.digital_place())) else {
            return;
        };
        let of = (rx.id, rx.mode);
        if self.outgoing.tone.is_some_and(|t| t.of == of)
            || !matches!(rx.mode, Mode::Usb | Mode::Lsb)
        {
            return;
        }
        let offset = self.send_offset(rx).unwrap_or(1_500.0);
        self.outgoing.tone = Some(Own {
            of,
            offset: possible(offset, rx.mode, self.width_to_send()),
        });
    }

    /// The own tone in Hz above or below the dial, while it is locked.
    pub fn own_tone(&self) -> Option<f64> {
        let tone = self.outgoing.tone.filter(|_| self.is_on(LOCK))?;
        Some(tone.offset.abs())
    }

    /// Locks the own signal at this tone.
    pub fn set_own_tone(&mut self, hz: f64) -> Result<(), String> {
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        let rx = rx.ok_or("Connect a radio first")?;
        if !matches!(rx.mode, Mode::Usb | Mode::Lsb) {
            return Err("Choose USB or LSB to send text".into());
        }
        let of = (rx.id, rx.mode);
        let offset = possible(hz, rx.mode, self.width_to_send());
        self.outgoing.tone = Some(Own { of, offset });
        self.on.insert(LOCK);
        Ok(())
    }

    /// The same with a frequency, as it was clicked in the waterfall.
    pub fn lock_tone_at(&mut self, hz: f64) {
        let place = self.digital_place();
        let dial = self.receivers.get(self.selected_on(place));
        let Some(dial) = dial.map(|r| r.frequency) else {
            return;
        };
        let result = self.set_own_tone((hz - dial).abs());
        self.or_say(result);
    }

    pub(super) fn move_own_tone(&mut self, by: f64) {
        if let Some(hz) = self.own_tone() {
            let result = self.set_own_tone(hz + by);
            self.or_say(result);
        }
    }

    /// Sends to the station at this frequency from now on, while the whole band is still read. The dial moves only if
    /// the transmitter could not reach it.
    pub fn answer_at(&mut self, hz: f64) {
        let place = self.digital_place();
        let Some(rx) = self.receivers.get(self.selected_on(place)) else {
            return;
        };
        let (id, device, side) = (rx.id, rx.device, rx.mode);
        self.outgoing.aim = Some((id, hz));
        self.on.remove(LOCK);
        let offset = hz - rx.frequency;
        if side != Mode::Cw && (offset - possible(offset, side, self.width_to_send())).abs() > 0.5 {
            let dial = hz - possible(1_500.0, side, self.width_to_send());
            self.at(At::On(place), |s| s.tune_radio(device, dial));
        }
        self.outgoing.is_open = true;
    }

    /// The frequency of the station that is answered while the whole band is read.
    pub fn answered(&self) -> Option<f64> {
        let rx = self.receivers.get(self.selected_on(self.digital_place()))?;
        self.outgoing.aim.filter(|a| a.0 == rx.id).map(|a| a.1)
    }

    /// Where the own signal lies on this radio if that is not where one reads: its middle as the radio has it, and its
    /// width.
    pub fn own_mark(&self, device: usize) -> Option<(f64, f64)> {
        let rx = self.receivers.get(self.selected_on(self.digital_place()))?;
        let is_band = matches!(
            self.digital_work(),
            DigitalWork::Band(_) | DigitalWork::MorseBand
        );
        let is_apart = self.is_on(LOCK) || is_band;
        let is_beside = matches!(rx.mode, Mode::Usb | Mode::Lsb);
        if rx.device != device || !is_apart || !is_beside || !self.reads_digital() {
            return None;
        }
        Some((rx.received() + self.send_offset(rx)?, self.width_to_send()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_stays_where_a_transmitter_lets_it_through() {
        assert_eq!(possible(1_234.0, Mode::Usb, 60.0), 1_234.0);
        assert_eq!(possible(1_234.0, Mode::Lsb, 60.0), -1_234.0);
        assert_eq!(possible(-100.0, Mode::Usb, 60.0), 330.0);
        assert_eq!(possible(9_000.0, Mode::Lsb, 500.0), -2_450.0);
        // Wider than all there is.
        assert_eq!(possible(700.0, Mode::Usb, 9_000.0), 1_500.0);
    }
}
