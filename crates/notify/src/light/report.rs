// SPDX-License-Identifier: MPL-2.0

//! What the lights want to hear.
//!
//! The numbers of the devices and the layout of the reports were taken from the descriptions in the Python package
//! busylight-core 2.5.0 by JnyJny, <https://github.com/JnyJny/busylight-core>, which has the license Apache-2.0. The code
//! here was written anew. Every report begins with a 0, the number of the only report that these devices have.

use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// Embrava Blynclight without a loudspeaker.
    Blynclight,
    /// Embrava Blynclight Plus and Mini, which can play music.
    BlynclightPlus,
    /// Kuando Busylight Alpha and Omega, which can play music.
    Busylight,
}

/// Red, green and blue.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Blink {
    #[default]
    Steady,
    Slow,
    Fast,
}

/// Vendor, product, kind and name. The oldest Blynclights (vendor 1130) speak another language and are missing.
const KNOWN: [(u16, u16, Kind, &str); 15] = [
    (0x2c0d, 0x0001, Kind::Blynclight, "Blynclight"),
    (0x2c0d, 0x000c, Kind::Blynclight, "Blynclight"),
    (0x0e53, 0x2516, Kind::Blynclight, "Blynclight"),
    (0x2c0d, 0x0002, Kind::BlynclightPlus, "Blynclight Plus"),
    (0x2c0d, 0x0010, Kind::BlynclightPlus, "Blynclight Plus"),
    (0x2c0d, 0x0003, Kind::BlynclightPlus, "Blynclight Mini"),
    (0x2c0d, 0x000a, Kind::BlynclightPlus, "Blynclight Mini"),
    (0x0e53, 0x2517, Kind::BlynclightPlus, "Blynclight Mini"),
    (0x0e53, 0x2519, Kind::BlynclightPlus, "Blynclight Mini"),
    (0x04d8, 0xf848, Kind::Busylight, "Busylight Alpha"),
    (0x27bb, 0x3bca, Kind::Busylight, "Busylight Alpha"),
    (0x27bb, 0x3bcb, Kind::Busylight, "Busylight Alpha"),
    (0x27bb, 0x3bce, Kind::Busylight, "Busylight Alpha"),
    (0x27bb, 0x3bcd, Kind::Busylight, "Busylight Omega"),
    (0x27bb, 0x3bcf, Kind::Busylight, "Busylight Omega"),
];

pub fn known(vendor: u16, product: u16) -> Option<(Kind, &'static str)> {
    let mut all = KNOWN.iter();
    all.find(|k| (k.0, k.1) == (vendor, product))
        .map(|k| (k.2, k.3))
}

/// Vendor and product of every known light.
#[cfg(test)]
pub fn ids() -> impl Iterator<Item = (u16, u16)> {
    KNOWN.iter().map(|k| (k.0, k.1))
}

/// Embrava gives its music only numbers.
const BLYNCLIGHT_MUSIC: [&str; 7] = [
    "Music 1", "Music 2", "Music 3", "Music 4", "Music 5", "Music 6", "Music 7",
];

const BUSYLIGHT_MUSIC: [&str; 9] = [
    "Open Office",
    "Quiet",
    "Funky",
    "Fairy Tale",
    "Kuando Train",
    "Telephone Nordic",
    "Telephone Original",
    "Telephone Pick Me Up",
    "Buzz",
];
/// The numbers of the same in the device.
const BUSYLIGHT_TONES: [u8; 9] = [1, 2, 3, 4, 5, 6, 7, 8, 11];

/// The pieces of music that a kind of light has.
pub fn music(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Blynclight => &[],
        Kind::BlynclightPlus => &BLYNCLIGHT_MUSIC,
        Kind::Busylight => &BUSYLIGHT_MUSIC,
    }
}

/// What makes the light shine.
pub fn on(kind: Kind, color: Color, blink: Blink, music: Option<usize>) -> Vec<u8> {
    let music = music.filter(|m| *m < self::music(kind).len());
    match kind {
        Kind::Busylight => busylight_on(color, blink, music),
        _ => blynclight(Some((color, blink)), music),
    }
}

pub fn off(kind: Kind) -> Vec<u8> {
    match kind {
        Kind::Busylight => busylight_on(Color(0, 0, 0), Blink::Steady, None),
        _ => blynclight(None, None),
    }
}

/// What a light has to hear again and again to stay on, and how often.
pub fn keep_alive(kind: Kind) -> Option<(Vec<u8>, Duration)> {
    /// In seconds, longer than the pause.
    const STAY: u8 = 15;
    (kind == Kind::Busylight).then(|| {
        let step = [0x80 | STAY, 0, 0, 0, 0, 0, 0, 0];
        (busylight(step), Duration::from_secs(10))
    })
}

/// A 0, then red, blue, green, switches for the light, switches for the music, the volume, and an end that never changes.
fn blynclight(shine: Option<(Color, Blink)>, music: Option<usize>) -> Vec<u8> {
    const OFF: u8 = 1;
    const FLASH: u8 = 1 << 2;
    const SLOW: u8 = 1 << 3;
    const FAST: u8 = 4 << 3;
    const PLAY: u8 = 1 << 4;
    /// Of 15.
    const VOLUME: u8 = 5;
    let (Color(red, green, blue), light) = match shine {
        None => (Color(0, 0, 0), OFF | SLOW),
        Some((color, Blink::Steady)) => (color, SLOW),
        Some((color, Blink::Slow)) => (color, FLASH | SLOW),
        Some((color, Blink::Fast)) => (color, FLASH | FAST),
    };
    let (music, volume) = match music {
        Some(music) => (PLAY | (music as u8 + 1), VOLUME),
        None => (0, 0),
    };
    vec![0, red, blue, green, light, music, volume, 0xff, 0x22]
}

fn busylight_on(Color(red, green, blue): Color, blink: Blink, music: Option<usize>) -> Vec<u8> {
    /// Jump to the first step, which is this one.
    const JUMP: u8 = 0x10;
    /// Without it the sound stays as it was.
    const SOUND: u8 = 0x80;
    /// Of 7.
    const VOLUME: u8 = 4;
    // Brightness goes up to 100.
    let [red, green, blue] = [red, green, blue].map(|c| (u16::from(c) * 100 / 255) as u8);
    // Times on and off in tenths of a second.
    let (repeat, time) = match blink {
        Blink::Steady => (0, 0),
        Blink::Slow => (1, 8),
        Blink::Fast => (1, 2),
    };
    let sound = match music {
        Some(music) => SOUND | BUSYLIGHT_TONES[music] << 3 | VOLUME,
        None => SOUND,
    };
    busylight([JUMP, repeat, red, green, blue, time, time, sound])
}

/// A 0, seven steps of which only the first is used, and an end with the sum of all bytes.
fn busylight(step: [u8; 8]) -> Vec<u8> {
    let mut report = vec![0; 65];
    report[1..9].copy_from_slice(&step);
    report[60..63].copy_from_slice(&[0, 0x0f, 0xff]);
    let sum: u16 = report.iter().map(|b| u16::from(*b)).sum();
    report[63..].copy_from_slice(&sum.to_be_bytes());
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOR: Color = Color(255, 128, 10);

    #[test]
    fn knows_the_lights() {
        assert_eq!(known(0x2c0d, 0x0010).unwrap().1, "Blynclight Plus");
        assert_eq!(known(0x27bb, 0x3bcd).unwrap().0, Kind::Busylight);
        assert!(known(0x2c0d, 0xffff).is_none());
    }

    #[test]
    fn writes_for_a_blynclight() {
        let on = |kind, blink, music| on(kind, COLOR, blink, music);
        let plus = Kind::BlynclightPlus;
        let steady = [0, 255, 10, 128, 0b1000, 0, 0, 0xff, 0x22];
        assert_eq!(on(plus, Blink::Steady, None), steady);
        assert_eq!(on(Kind::Blynclight, Blink::Steady, Some(0)), steady);
        assert_eq!(on(plus, Blink::Steady, Some(7)), steady);
        assert_eq!(on(plus, Blink::Slow, None)[4], 0b1100);
        let loud = [0, 255, 10, 128, 0b10_0100, 0b1_0011, 5, 0xff, 0x22];
        assert_eq!(on(plus, Blink::Fast, Some(2)), loud);
        assert_eq!(off(plus), [0, 0, 0, 0, 0b1001, 0, 0, 0xff, 0x22]);
    }

    #[test]
    fn writes_for_a_busylight() {
        let kind = Kind::Busylight;
        let report = on(kind, COLOR, Blink::Fast, Some(8));
        assert_eq!(report.len(), 65);
        assert_eq!(report[..9], [0, 0x10, 1, 100, 50, 3, 2, 2, 216 | 4]);
        assert!(report[9..60].iter().all(|b| *b == 0));
        assert_eq!(report[60..63], [0, 0x0f, 0xff]);
        let sum = 0x10 + 1 + 100 + 50 + 3 + 2 + 2 + 220 + 0x0f + 0xff;
        assert_eq!(report[63..], [(sum >> 8) as u8, sum as u8]);
        assert_eq!(off(kind)[1..9], [0x10, 0, 0, 0, 0, 0, 0, 0x80]);
        let (alive, pause) = keep_alive(kind).unwrap();
        assert_eq!(alive[1..9], [0x8f, 0, 0, 0, 0, 0, 0, 0]);
        assert!(pause < Duration::from_secs(15));
        assert!(keep_alive(Kind::BlynclightPlus).is_none());
        // The tones as the maker has them, together with the switch for a new sound.
        for (place, value) in [(0, 136), (4, 168), (8, 216)] {
            assert_eq!(on(kind, COLOR, Blink::Steady, Some(place))[8] & !7, value);
        }
    }
}
