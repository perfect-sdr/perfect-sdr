// SPDX-License-Identifier: MPL-2.0

//! How a MIDI control tells what was done with it.
//!
//! A control sends a number from 0 to 127, and nothing says whether that is the place of a slider, a button or the steps
//! of a knob without ends. For steps there are four usual ways to write them.

/// What the values of a control mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Way {
    /// A slider or a knob with two ends.
    #[default]
    Place,
    /// Down from 64 on, up below.
    Button,
    /// Steps: 1 is one to the right, 127 one to the left.
    Twos,
    /// Steps: 65 is one to the right, 63 one to the left.
    Offset,
    /// Steps: 1 is one to the right, 65 one to the left.
    Sign,
    /// Steps: 65 is one to the right, 1 one to the left.
    SignTurned,
}

impl Way {
    pub const ALL: [Self; 6] = [
        Self::Place,
        Self::Button,
        Self::Twos,
        Self::Offset,
        Self::Sign,
        Self::SignTurned,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Place => "Slider",
            Self::Button => "Button",
            Self::Twos => "Steps 1/127",
            Self::Offset => "Steps 65/63",
            Self::Sign => "Steps 1/65",
            Self::SignTurned => "Steps 65/1",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == name)
    }

    /// The steps that were turned, to the right if positive. `None` if it is not a knob without ends.
    pub fn steps(self, value: u8) -> Option<i32> {
        let value = i32::from(value.min(127));
        let size = value & 0x3f;
        let sign = value >= 64;
        Some(match self {
            Self::Place | Self::Button => return None,
            Self::Twos if sign => value - 128,
            Self::Twos => value,
            Self::Offset => value - 64,
            Self::Sign if sign => -size,
            Self::Sign => size,
            Self::SignTurned if sign => size,
            Self::SignTurned => -size,
        })
    }

    /// What it probably is, from the values it sent while it was pressed once, or turned a little to the right and back.
    pub fn guess(values: &[u8]) -> Self {
        let ends = values.iter().all(|v| [0, 127].contains(v));
        let repeats = values.windows(2).any(|v| v[0] == v[1]);
        // A button that is still held has only said one thing.
        if ends && !repeats && values.first() == Some(&127) && values.len() < 3 {
            return Self::Button;
        }
        // The place of a slider changes with every message, and only a little.
        let jumps = values.windows(2).any(|v| v[0].abs_diff(v[1]) > 40);
        if !repeats && !jumps {
            return Self::Place;
        }
        let is = |low: u8, high: u8| values.iter().any(|v| (low..=high).contains(v));
        match values.first() {
            Some(1..=31) if is(64, 95) => Self::Sign,
            Some(65..=95) if is(1, 31) => Self::SignTurned,
            Some(32..=95) => Self::Offset,
            _ => Self::Twos,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_in_every_way() {
        // One and five steps to the right, then to the left.
        for (way, values) in [
            (Way::Twos, [1, 5, 127, 123]),
            (Way::Offset, [65, 69, 63, 59]),
            (Way::Sign, [1, 5, 65, 69]),
            (Way::SignTurned, [65, 69, 1, 5]),
        ] {
            let steps = values.map(|v| way.steps(v).unwrap());
            assert_eq!(steps, [1, 5, -1, -5], "{way:?}");
            assert_eq!(Way::named(way.name()), Some(way));
            // It is recognized when it is turned both ways.
            let [one, more, back, fast] = values;
            assert_eq!(Way::guess(&[one, one, more, back, back, fast]), way);
        }
        assert_eq!(Way::Place.steps(3), None);
    }

    #[test]
    fn sliders_and_buttons_are_told_apart() {
        assert_eq!(Way::guess(&[127]), Way::Button);
        assert_eq!(Way::guess(&[127, 0]), Way::Button);
        assert_eq!(Way::guess(&[60, 61, 63, 66, 70]), Way::Place);
        assert_eq!(Way::guess(&[1, 2, 3]), Way::Place);
        // Only to one side so far.
        assert_eq!(Way::guess(&[1, 1, 1]), Way::Twos);
        assert_eq!(Way::guess(&[127, 127, 127]), Way::Twos);
        assert_eq!(Way::guess(&[65, 65]), Way::Offset);
        assert_eq!(Way::guess(&[]), Way::Place);
    }
}
