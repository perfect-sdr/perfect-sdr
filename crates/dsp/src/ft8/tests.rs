// SPDX-License-Identifier: MPL-2.0

//! Whole slots, made up and recorded.

use super::*;

/// The same numbers in every run, spread like noise with a strength of 1.
pub struct Noise(u64);

impl Noise {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn even(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    pub fn next(&mut self) -> f32 {
        let radius = (-2.0 * self.even().max(1e-300).ln()).sqrt();
        (radius * (std::f64::consts::TAU * self.even()).cos()) as f32
    }
}

/// Seconds of sound before a slot.
const LEAD: f64 = 1.0;

/// A slot with these signals: the text, the lowest tone in Hz, the strength in dB and how late it is in seconds.
fn slot(protocol: Protocol, signals: &[(&str, f64, f64, f64)], noise: u64) -> Vec<f32> {
    let mut noise = Noise::new(noise);
    let rate = f64::from(RATE);
    let length = ((protocol.slot() + LEAD - 0.5) * rate) as usize;
    let mut slot: Vec<f32> = (0..length).map(|_| noise.next()).collect();
    for (text, hz, snr, late) in signals {
        let message = Message::parse(text).unwrap();
        // The noise has a power of 1 in 6000 Hz.
        let power = 10_f64.powf(snr / 10.0) * 2_500.0 / 6_000.0;
        let level = (2.0 * power).sqrt() as f32;
        let start = ((LEAD + START + late) * rate) as usize;
        for (i, x) in sound(protocol, &message, *hz, RATE)
            .unwrap()
            .iter()
            .enumerate()
        {
            if let Some(to) = slot.get_mut(start + i) {
                *to += x * level;
            }
        }
    }
    slot
}

fn texts(found: &[Decode]) -> Vec<String> {
    found.iter().map(|d| d.message.to_string()).collect()
}

#[test]
fn reads_a_signal_and_says_where_it_is() {
    for protocol in Protocol::ALL {
        for (hz, snr, late) in [
            (1_234.5, 0.0, 0.0),
            (321.0, -10.0, 0.83),
            (2_803.2, 10.0, -0.9),
        ] {
            let sound = slot(protocol, &[("CQ Q1ABC JO62", hz, snr, late)], 1);
            let found = Decoder::new(protocol).decode(&sound, LEAD);
            assert_eq!(texts(&found), ["CQ Q1ABC JO62"], "{protocol:?}");
            let one = &found[0];
            assert!(
                (f64::from(one.hz) - hz).abs() < protocol.spacing() / 8.0,
                "{one:?}"
            );
            assert!((f64::from(one.late) - late).abs() < 0.02, "{one:?}");
            assert!((f64::from(one.snr) - snr).abs() < 1.5, "{one:?}");
        }
    }
}

/// Signals of different strength beside and on top of each other.
#[test]
fn reads_many_at_once() {
    let signals = [
        ("CQ Q1ABC JO62", 500.0, 12.0, 0.1),
        ("Q1ABC Q2ABC FN42", 520.0, -8.0, 0.2),
        ("Q3ABC Q4ABC -12", 800.0, 3.0, -0.2),
        ("Q5ABC Q6ABC R-05", 810.0, -2.0, 0.4),
        ("CQ DX Q7ABC AA00", 1_500.0, -14.0, 0.0),
        ("Q8ABC Q9ABC RR73", 1_504.0, 6.0, 0.3),
        ("CQ Q0/Q1ABC", 2_000.0, -10.0, 0.0),
        ("TNX BOB 73 GL", 2_500.0, -12.0, 0.7),
    ];
    let sound = slot(Protocol::Ft8, &signals, 2);
    let found = Decoder::new(Protocol::Ft8).decode(&sound, LEAD);
    assert_eq!(texts(&found), signals.map(|s| s.0));
    // Strong neighbors do not change how strong a signal seems.
    for (one, (_, _, snr, _)) in found.iter().zip(&signals) {
        assert!((f64::from(one.snr) - snr).abs() < 2.0, "{one:?}");
    }
    let signals = signals.map(|(text, hz, snr, late)| (text, hz * 1.4, snr + 4.0, late));
    let sound = slot(Protocol::Ft4, &signals, 3);
    let found = Decoder::new(Protocol::Ft4).decode(&sound, LEAD);
    let expected: Vec<_> = signals.iter().map(|s| s.0).collect();
    assert!(texts(&found).len() >= 7, "{:?}", texts(&found));
    assert!(texts(&found).iter().all(|t| expected.contains(&&**t)));
}

/// Strong signals leave something behind when they are taken out. In these slots it was once read as stations that do not
/// exist.
#[test]
fn makes_no_stations_of_what_is_left() {
    let signals = [
        ("CQ Q1ABC JO62", 700.0),
        ("Q0OWN Q2DEF -07", 1_100.0),
        ("Q5TUV Q3GHI KP20", 1_500.0),
        ("CQ DX Q4JKL PM95", 1_900.0),
        ("Q3GHI Q5TUV RR73", 2_300.0),
    ];
    for seed in [9_173, 9_329] {
        let mut noise = Noise::new(seed);
        for _ in 0..5 {
            noise.even();
        }
        let mut slot: Vec<f32> = (0..94_800).map(|_| noise.next()).collect();
        for (text, hz) in signals {
            let message = Message::parse(text).unwrap();
            let sound = sound(Protocol::Ft4, &message, hz, RATE).unwrap();
            let start = ((LEAD + START) * f64::from(RATE)) as usize;
            slot[start..]
                .iter_mut()
                .zip(sound)
                .for_each(|(to, x)| *to += 3.0 * x);
        }
        let found = Decoder::new(Protocol::Ft4).decode(&slot, LEAD);
        assert_eq!(texts(&found), signals.map(|s| s.0), "{seed}");
    }
}

/// The limits that the authors of the protocol name are -21 dB for FT8 and -17.5 dB for FT4, where half of all is read.
#[test]
fn reads_weak_signals() {
    for (protocol, snr) in [(Protocol::Ft8, -19.5), (Protocol::Ft4, -16.0)] {
        let mut read = 0;
        for i in 0..20 {
            let hz = 700.3 + f64::from(i) * 60.7;
            let sound = slot(
                protocol,
                &[("Q1ABC Q2XYZ -15", hz, snr, 0.2)],
                100 + i as u64,
            );
            let found = texts(&Decoder::new(protocol).decode(&sound, LEAD));
            assert!(found.iter().all(|t| t == "Q1ABC Q2XYZ -15"), "{found:?}");
            read += found.len();
        }
        assert!(read >= 14, "{protocol:?}: {read}");
    }
}

/// CQ and messages for oneself are expected, so less of them has to be heard.
#[test]
fn reads_what_is_expected_when_it_is_weaker() {
    let mut counts = [0; 2];
    for i in 0..20 {
        let sound = slot(
            Protocol::Ft8,
            &[("Q1ABC Q2XYZ -15", 1_000.0, -21.5, 0.2)],
            200 + i,
        );
        for (count, own) in counts.iter_mut().zip(["", "Q1ABC"]) {
            let mut decoder = Decoder::new(Protocol::Ft8);
            decoder.expect(own);
            *count += decoder.decode(&sound, LEAD).len();
        }
    }
    assert!(counts[1] > counts[0], "{counts:?}");
}

#[test]
fn hears_nothing_in_noise() {
    for protocol in Protocol::ALL {
        let mut decoder = Decoder::new(protocol);
        decoder.expect("Q1ABC");
        let found: usize = (0..20)
            .map(|i| decoder.decode(&slot(protocol, &[], 300 + i), LEAD).len())
            .sum();
        assert!(found <= 1, "{protocol:?}: {found}");
        assert!(decoder.decode(&[], LEAD).is_empty());
        assert!(decoder.decode(&[0.0; 100_000], LEAD).is_empty());
        assert!(decoder.decode(&[1.0; 300_000], LEAD).is_empty());
    }
}

/// A callsign that was heard once is known when only its hash is sent.
#[test]
fn remembers_long_callsigns() {
    let mut decoder = Decoder::new(Protocol::Ft8);
    let hashed = slot(Protocol::Ft8, &[("Q2XYZ Q0/Q1ABC -15", 900.0, 0.0, 0.0)], 5);
    assert_eq!(texts(&decoder.decode(&hashed, LEAD)), ["Q2XYZ <...> -15"]);
    let full = slot(Protocol::Ft8, &[("CQ Q0/Q1ABC", 900.0, 0.0, 0.0)], 6);
    decoder.decode(&full, LEAD);
    let known = ["Q2XYZ <Q0/Q1ABC> -15"];
    assert_eq!(texts(&decoder.decode(&hashed, LEAD)), known);
}
