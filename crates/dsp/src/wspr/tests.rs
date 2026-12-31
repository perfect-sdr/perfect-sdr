// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }

    /// With a bell curve around zero.
    fn noise(&mut self) -> f32 {
        ((-2.0 * self.next().ln()).sqrt() * (std::f64::consts::TAU * self.next()).cos()) as f32
    }
}

/// Two minutes of sound with noise of strength 1 and these signals: report, lowest tone, seconds late, dB in 2500 Hz.
fn band(signals: &[(Report, f64, f64, f64)], lead: f64) -> Vec<f32> {
    let mut dice = Dice(7);
    let mut sound: Vec<f32> = (0..RATE as usize * 119).map(|_| dice.noise()).collect();
    for (report, hz, late, db) in signals {
        // Noise of strength 1 has its power spread over half the sample rate.
        let noise = 2_500.0 / (f64::from(RATE) / 2.0);
        let size = (2.0 * noise * 10f64.powf(db / 10.0)).sqrt() as f32;
        let begin = ((lead + START + late) * f64::from(RATE)) as usize;
        for (i, s) in sound::sound(report, *hz, RATE)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            if let Some(sample) = sound.get_mut(begin + i) {
                *sample += s * size;
            }
        }
    }
    sound
}

mod sound {
    pub use super::super::sound;
}

#[test]
fn a_message_fits_into_fifty_bits_and_comes_back() {
    for (call, grid, dbm) in [
        ("Q1ABC", "IO91", 37),
        ("QD4JNT", "KN41", 0),
        ("Q1A", "AA00", 60),
        ("3Q0XYZ", "RR99", 23),
    ] {
        let report = Report::new(call, grid, dbm);
        let bits = report.pack().unwrap();
        assert!(bits < 1 << 50, "{report}");
        assert_eq!(Report::unpack(bits), Some(report));
    }
    // What does not fit is not sent as something else.
    for call in ["Q1ABCDE", "QQQ1AB", "Q1ABC/P", "QABC", "Q11A1"] {
        assert_eq!(Report::new(call, "IO91", 37).pack(), None, "{call}");
    }
    assert_eq!(Report::new("Q1ABC", "IO9", 37).pack(), None);
    assert_eq!(Report::new("Q1ABC", "SS00", 37).pack(), None);
    assert_eq!(
        (
            Report::dbm_of(5.0),
            Report::dbm_of(0.2),
            Report::dbm_of(100.0)
        ),
        (37, 23, 50)
    );
}

/// The tones that an encoder written by somebody else gives for this message: the test of the crate `wspr` 0.1.0, which
/// is under the MIT license.
#[test]
fn the_tones_are_those_of_another_encoder() {
    const TONES: &str = "330022001200111020300301133000020210032120200030130231230203301220013210323210032212110001103232223022001221201312330011232203132202030320112200222132323120031222";
    let report = Report::new("K1A", "FN34", 33);
    let tones: String = symbols(report.pack().unwrap())
        .iter()
        .map(|t| t.to_string())
        .collect();
    assert_eq!(tones, TONES);
}

#[test]
fn the_code_finds_the_bits_again_with_many_wrong_ones() {
    let bits = Report::new("Q1ABC", "IO91", 37).pack().unwrap();
    let sent = code::sent(bits);
    let mut dice = Dice(3);
    // Every bit with noise of 0.55 times its own size.
    let likely: [f32; SYMBOLS] = std::array::from_fn(|i| {
        let clean = if sent[i] == 1 { 1.0 } else { -1.0 };
        2.0 / 0.3025 * (clean + 0.55 * dice.noise())
    });
    let wrong = likely
        .iter()
        .zip(sent)
        .filter(|(l, s)| (**l > 0.0) != (*s == 1))
        .count();
    assert!(wrong >= 3, "{wrong}");
    assert_eq!(code::decode(&likely), Some(bits));
    // Noise alone is no message.
    let noise: [f32; SYMBOLS] = std::array::from_fn(|_| 3.0 * dice.noise());
    assert_eq!(code::decode(&noise), None);
}

#[test]
fn reads_several_signals_far_below_the_noise() {
    let signals = [
        (Report::new("Q1ABC", "IO91", 37), 1_450.0, 0.0, -18.0),
        (Report::new("Q5XYZ", "PM95", 23), 1_532.5, 1.2, -24.0),
        (Report::new("QD4JNT", "KN41", 30), 1_588.0, -0.8, -12.0),
    ];
    let sound = band(&signals, 1.0);
    let mut read = decode(&sound, 1.0);
    read.sort_by(|a, b| a.hz.total_cmp(&b.hz));
    let reports: Vec<_> = read.iter().map(|d| d.report.to_string()).collect();
    assert_eq!(
        reports,
        ["Q1ABC IO91 37", "Q5XYZ PM95 23", "QD4JNT KN41 30"]
    );
    for (decode, (_, hz, late, db)) in read.iter().zip(&signals) {
        assert!((decode.hz - hz).abs() < 0.8, "{decode:?}");
        assert!((f64::from(decode.late) - late).abs() < 0.2, "{decode:?}");
        assert!((f64::from(decode.snr) - db).abs() < 3.0, "{decode:?}");
    }
}

#[test]
fn noise_alone_holds_no_message() {
    assert_eq!(decode(&band(&[], 1.0), 1.0), Vec::new());
    assert_eq!(decode(&[0.0; 1000], 0.0), Vec::new());
}
