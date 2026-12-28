// SPDX-License-Identifier: MPL-2.0

//! What somebody may want different from what the file of a radio says.

use std::time::Duration;

/// How a radio is connected and asked. Whatever is left at its default is as the radio needs it.
#[derive(Clone, PartialEq, Debug)]
pub struct Tuning {
    /// Time between two rounds of looking at the radio, from 100 ms to 1 s.
    pub poll: Duration,
    /// How long an answer may take, from 50 ms to 5 s.
    pub answer: Option<Duration>,
    /// How long the radio is left alone after a command, up to 1 s.
    pub pause: Option<Duration>,
    /// Hardware flow control of the serial port.
    pub flow: Option<bool>,
    /// Whether the two wires of the serial port are on. A radio can be set up so that one of them keys it.
    pub rts: Option<bool>,
    pub dtr: Option<bool>,
    /// The signal strength is multiplied by this, and then the offset in dB is added.
    pub signal_scale: f64,
    pub signal_offset: f64,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(200),
            answer: None,
            pause: None,
            flow: None,
            rts: None,
            dtr: None,
            signal_scale: 1.0,
            signal_offset: 0.0,
        }
    }
}

impl Tuning {
    /// The same with everything within its limits.
    pub(crate) fn sane(mut self) -> Self {
        let ms = Duration::from_millis;
        self.poll = self.poll.clamp(ms(100), ms(1000));
        self.answer = self.answer.map(|t| t.clamp(ms(50), ms(5000)));
        self.pause = self.pause.map(|t| t.min(ms(1000)));
        if !(self.signal_scale.is_finite() && self.signal_offset.is_finite()) {
            (self.signal_scale, self.signal_offset) = (1.0, 0.0);
        }
        self
    }

    pub(crate) fn signal(&self, db: f64) -> f64 {
        db * self.signal_scale + self.signal_offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits() {
        let wild = Tuning {
            poll: Duration::ZERO,
            answer: Some(Duration::from_secs(60)),
            signal_scale: f64::NAN,
            signal_offset: 3.0,
            ..Default::default()
        };
        let sane = wild.sane();
        assert_eq!(sane.poll, Duration::from_millis(100));
        assert_eq!(sane.answer, Some(Duration::from_secs(5)));
        assert_eq!(sane.signal(-6.0), -6.0);
        let own = Tuning {
            signal_scale: 0.5,
            signal_offset: 2.0,
            ..Default::default()
        };
        assert_eq!(own.sane().signal(-6.0), -1.0);
    }
}
