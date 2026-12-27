// SPDX-License-Identifier: MPL-2.0

//! What the bytes of the devices mean.
//!
//! Where this comes from: the PowerMate as the first bytes of its report are described in the Linux kernel
//! (`drivers/input/misc/powermate.c`), the Shuttles as LinuxCNC documents them in `shuttle(1)`, the FlexControl from the
//! notes of M0LTE about its serial port, and MIDI from the MIDI 1.0 specification. Only the format was learned there.

use crate::What;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Griffin PowerMate: a knob that can be pressed.
    PowerMate,
    /// The same as the input device that Linux makes of it.
    PowerMateInput,
    /// Contour ShuttleXpress, with five buttons.
    ShuttleXpress,
    /// Contour ShuttlePro and ShuttlePro v2, with 13 and 15 buttons.
    ShuttlePro,
    /// FlexRadio FlexControl: a knob and three buttons, on a serial port.
    FlexControl,
    Midi,
}

/// A FlexControl never says anything longer than this.
const LONGEST: usize = 8;

/// Follows one device.
pub struct Reader {
    kind: Kind,
    buttons: u16,
    /// The jog wheel only has a counter, which goes round.
    jog: Option<u8>,
    ring: i8,
    text: String,
}

type Said = (String, What);

impl Reader {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            buttons: 0,
            jog: None,
            ring: 0,
            text: String::new(),
        }
    }

    /// One report, one MIDI message, or whatever has arrived on the serial port.
    pub fn read(&mut self, bytes: &[u8]) -> Vec<Said> {
        match self.kind {
            Kind::PowerMate => match bytes {
                [button, turned, ..] => {
                    let mut said = self.press(u16::from(button & 1), "Knob");
                    said.extend(turn("Dial", i32::from(*turned as i8)));
                    said
                }
                _ => Vec::new(),
            },
            Kind::PowerMateInput => self.input(bytes),
            Kind::ShuttleXpress | Kind::ShuttlePro => self.shuttle(bytes),
            Kind::FlexControl => self.flex(bytes),
            Kind::Midi => midi(bytes),
        }
    }

    /// Everything that is held is let go, because the device is gone.
    pub fn end(&mut self) -> Vec<Said> {
        let name = match self.kind {
            Kind::PowerMate | Kind::PowerMateInput => "Knob",
            _ => "",
        };
        let mut said = self.press(0, name);
        if std::mem::take(&mut self.ring) != 0 {
            said.push(("Ring".into(), What::Held(0)));
        }
        said
    }

    /// Compares the buttons with those before. Without a name they are numbered.
    fn press(&mut self, now: u16, name: &str) -> Vec<Said> {
        let changed = self.buttons ^ now;
        self.buttons = now;
        let changed = (0..16).filter(|i| changed >> i & 1 == 1);
        let said = changed.map(|i| {
            let name = match name {
                "" => format!("Button {}", i + 1),
                name => name.into(),
            };
            let down = now >> i & 1 == 1;
            (name, if down { What::Down } else { What::Up })
        });
        said.collect()
    }

    /// Ring, counter of the jog wheel, nothing, and 16 bits with the buttons, the low ones first.
    fn shuttle(&mut self, bytes: &[u8]) -> Vec<Said> {
        let [ring, jog, _, low, high, ..] = *bytes else {
            return Vec::new();
        };
        let buttons = u16::from_le_bytes([low, high]);
        let buttons = match self.kind {
            // Its five buttons are in the middle of those the large one has.
            Kind::ShuttleXpress => buttons >> 4 & 0x1f,
            _ => buttons & 0x7fff,
        };
        let mut said = self.press(buttons, "");
        let ring = (ring as i8).clamp(-7, 7);
        if std::mem::replace(&mut self.ring, ring) != ring {
            said.push(("Ring".into(), What::Held(ring)));
        }
        // Nobody knows where the counter was before the first report.
        if let Some(before) = self.jog.replace(jog) {
            said.extend(turn("Dial", i32::from(jog.wrapping_sub(before) as i8)));
        }
        said
    }

    /// Words that end with a semicolon: `U` and `D` with the number of steps, and one for each way to press a button.
    fn flex(&mut self, bytes: &[u8]) -> Vec<Said> {
        let mut said = Vec::new();
        for byte in bytes {
            match byte {
                b';' => {
                    let word = std::mem::take(&mut self.text);
                    let steps = |rest: &str| match rest {
                        "" => Some(1),
                        rest => rest.parse::<i32>().ok().filter(|n| (1..100).contains(n)),
                    };
                    let (way, rest) = word.split_at(word.len().min(1));
                    let tap = |name: &str| Some((name.to_string(), What::Tapped));
                    said.extend(match (way, rest) {
                        ("U", rest) => steps(rest).map(|n| ("Dial".into(), What::Turned(n))),
                        ("D", rest) => steps(rest).map(|n| ("Dial".into(), What::Turned(-n))),
                        ("X", rest) if rest.len() == 2 => match rest.split_at(1) {
                            (n @ ("1" | "2" | "3"), "S") => tap(&format!("Button {n}")),
                            (n @ ("1" | "2" | "3"), "C") => tap(&format!("Button {n} twice")),
                            (n @ ("1" | "2" | "3"), "L") => tap(&format!("Button {n} long")),
                            _ => None,
                        },
                        // The version, which it tells when it starts.
                        ("F", _) | ("", _) => None,
                        // Whatever else it has can still be learned.
                        _ => tap(&word),
                    });
                }
                b if b.is_ascii_alphanumeric() && self.text.len() < LONGEST => {
                    self.text.push(char::from(*b));
                }
                // Noise on the line.
                _ => self.text.clear(),
            }
        }
        said
    }

    /// Events of Linux: a time of two words, the type, the code and the value.
    fn input(&mut self, bytes: &[u8]) -> Vec<Said> {
        const TIME: usize = 2 * size_of::<usize>();
        const KEY: u16 = 1;
        const RELATIVE: u16 = 2;
        const DIAL: u16 = 7;
        let mut said = Vec::new();
        for event in bytes.chunks_exact(TIME + 8) {
            let (kind, code, value) = match event[TIME..] {
                [a, b, c, d, e, f, g, h] => (
                    u16::from_ne_bytes([a, b]),
                    u16::from_ne_bytes([c, d]),
                    i32::from_ne_bytes([e, f, g, h]),
                ),
                _ => continue,
            };
            match (kind, code) {
                (KEY, _) => said.extend(self.press(u16::from(value != 0), "Knob")),
                (RELATIVE, DIAL) => said.extend(turn("Dial", value)),
                _ => {}
            }
        }
        said
    }
}

fn turn(name: &str, steps: i32) -> Option<Said> {
    (steps != 0).then(|| (name.into(), What::Turned(steps)))
}

fn midi(bytes: &[u8]) -> Vec<Said> {
    let mut said = Vec::new();
    let mut rest = bytes;
    while let [status, after @ ..] = rest {
        let channel = match status & 0xf {
            0 => String::new(),
            n => format!(", channel {}", n + 1),
        };
        let data = |n: usize| after.get(..n).filter(|d| d.iter().all(|b| *b < 0x80));
        let length = match status >> 4 {
            0x8 | 0x9 | 0xa | 0xb | 0xe => 2,
            0xc | 0xd => 1,
            _ => {
                // The clock, or a message of the maker. Go on with what follows.
                rest = after;
                continue;
            }
        };
        let Some(data) = data(length) else {
            rest = after;
            continue;
        };
        rest = &after[length..];
        said.extend(match (status >> 4, data) {
            // Many controllers let a key go with a loudness of 0.
            (0x9, [note, loud]) if *loud > 0 => Some((format!("Note {note}{channel}"), What::Down)),
            (0x8 | 0x9, [note, _]) => Some((format!("Note {note}{channel}"), What::Up)),
            (0xb, [control, value]) => {
                Some((format!("Control {control}{channel}"), What::Value(*value)))
            }
            (0xc, [number]) => Some((format!("Program {number}{channel}"), What::Tapped)),
            (0xe, [low, high]) => {
                let place = u16::from(*high) << 7 | u16::from(*low);
                Some((
                    format!("Pitch{channel}"),
                    What::Place(f32::from(place) / 16_383.0),
                ))
            }
            _ => None,
        });
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use What::*;

    fn all(kind: Kind, reports: &[&[u8]]) -> Vec<(String, What)> {
        let mut reader = Reader::new(kind);
        reports.iter().flat_map(|r| reader.read(r)).collect()
    }

    fn said(all: &[(&str, What)]) -> Vec<(String, What)> {
        all.iter().map(|(n, w)| (n.to_string(), *w)).collect()
    }

    #[test]
    fn a_powermate_turns_and_is_pressed() {
        // Six bytes from the newer ones, three from the older ones.
        let reports: [&[u8]; 5] = [
            &[0, 1, 0, 0x4f, 0x10, 0],
            &[0, 0xfd, 0, 0x4f, 0x10, 0],
            &[1, 0, 0],
            &[1, 2, 0],
            &[0, 0, 0],
        ];
        let expected = [
            ("Dial", Turned(1)),
            ("Dial", Turned(-3)),
            ("Knob", Down),
            ("Dial", Turned(2)),
            ("Knob", Up),
        ];
        assert_eq!(all(Kind::PowerMate, &reports), said(&expected));
        assert!(all(Kind::PowerMate, &[&[], &[1]]).is_empty());
    }

    #[test]
    fn a_powermate_as_linux_shows_it() {
        let event = |kind: u16, code: u16, value: i32| {
            let mut bytes = vec![7; 2 * size_of::<usize>()];
            bytes.extend(kind.to_ne_bytes());
            bytes.extend(code.to_ne_bytes());
            bytes.extend(value.to_ne_bytes());
            bytes
        };
        let bytes = [
            event(2, 7, -2),
            event(0, 0, 0),
            event(1, 0x100, 1),
            event(1, 0x100, 0),
        ];
        let expected = [("Dial", Turned(-2)), ("Knob", Down), ("Knob", Up)];
        assert_eq!(
            all(Kind::PowerMateInput, &[&bytes.concat()]),
            said(&expected)
        );
    }

    #[test]
    fn a_shuttle_has_a_ring_a_wheel_and_buttons() {
        let reports: [&[u8]; 8] = [
            // The first one only tells where the wheel is.
            &[0, 254, 0, 0, 0],
            &[0, 255, 0, 0, 0],
            &[0, 1, 0, 0, 0],
            &[0, 0, 0, 0, 0],
            &[3, 0, 0, 0, 0],
            &[0xf9, 0, 0, 0x10, 0],
            &[0, 0, 0, 0, 1],
            &[0, 0, 0, 0, 0],
        ];
        let expected = [
            ("Dial", Turned(1)),
            ("Dial", Turned(2)),
            ("Dial", Turned(-1)),
            ("Ring", Held(3)),
            ("Button 1", Down),
            ("Ring", Held(-7)),
            ("Button 1", Up),
            ("Button 5", Down),
            ("Ring", Held(0)),
            ("Button 5", Up),
        ];
        assert_eq!(all(Kind::ShuttleXpress, &reports), said(&expected));
        let reports: [&[u8]; 2] = [&[0, 9, 0, 1, 0x40], &[0, 9, 0, 0, 0]];
        let expected = [
            ("Button 1", Down),
            ("Button 15", Down),
            ("Button 1", Up),
            ("Button 15", Up),
        ];
        assert_eq!(all(Kind::ShuttlePro, &reports), said(&expected));
    }

    #[test]
    fn what_is_held_is_let_go_when_it_is_unplugged() {
        let mut reader = Reader::new(Kind::ShuttleXpress);
        reader.read(&[2, 0, 0, 0x20, 0]);
        assert_eq!(reader.end(), said(&[("Button 2", Up), ("Ring", Held(0))]));
        assert!(reader.end().is_empty());
    }

    #[test]
    fn a_flexcontrol_speaks_in_words() {
        // The example of its description, in pieces as a serial port brings them.
        let pieces: [&[u8]; 5] = [
            b"F0304;D;D;U;U0",
            b"2;U06;D03;",
            b"X1S;X2C;X3L;",
            b"\x00?;",
            b"S;",
        ];
        let expected = [
            ("Dial", Turned(-1)),
            ("Dial", Turned(-1)),
            ("Dial", Turned(1)),
            ("Dial", Turned(2)),
            ("Dial", Turned(6)),
            ("Dial", Turned(-3)),
            ("Button 1", Tapped),
            ("Button 2 twice", Tapped),
            ("Button 3 long", Tapped),
            ("S", Tapped),
        ];
        assert_eq!(all(Kind::FlexControl, &pieces), said(&expected));
    }

    #[test]
    fn midi_messages() {
        let messages: [&[u8]; 8] = [
            &[0x90, 60, 100],
            &[0x90, 60, 0],
            &[0x91, 36, 1, 0x81, 36, 64],
            &[0xb0, 16, 127],
            &[0xe0, 0, 0x40],
            &[0xc2, 5],
            // The clock, a message of the maker, and one that is cut off.
            &[0xf8, 0xf0, 1, 2, 0xf7],
            &[0xb0, 16],
        ];
        let expected = [
            ("Note 60", Down),
            ("Note 60", Up),
            ("Note 36, channel 2", Down),
            ("Note 36, channel 2", Up),
            ("Control 16", Value(127)),
            ("Pitch", Place(8192.0 / 16_383.0)),
            ("Program 5, channel 3", Tapped),
        ];
        assert_eq!(all(Kind::Midi, &messages), said(&expected));
    }
}
