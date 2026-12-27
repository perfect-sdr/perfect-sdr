// SPDX-License-Identifier: MPL-2.0

//! Reads a slot that was recorded from a real receiver, see `ft8/README.md`.

use perfect_sdr_dsp::ft8::{Decoder, Protocol};

/// Before the samples of the file.
const HEADER: usize = 44;

/// What another program for FT8 read in it.
const KNOWN: [&str; 15] = [
    "IZ1ANK PC2J R+10",
    "CQ OR18RSX",
    "JA2GQT SP7XIF JO91",
    "CQ EA3UV JN01",
    "CQ JR5MJS PM74",
    "DG0OFT W4FGA EM83",
    "RK6AUV SV1GN RR73",
    "SP8NFO PA3EPP +04",
    "CQ PB5DX JO22",
    "JH1AJT SP8BJU -04",
    "JH1AJT RK6AH 73",
    "JL1TZQ R3BV R-12",
    "LA2GCA F5MXH JN07",
    "CQ DX IK0YVV JN62",
    "CQ M0NPT IO92",
];

#[test]
fn reads_a_recorded_slot() {
    let bytes = include_bytes!("ft8/recorded.wav");
    let samples = bytes[HEADER..].as_chunks::<2>().0.iter();
    let sound: Vec<f32> = samples
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0)
        .collect();
    let found = Decoder::new(Protocol::Ft8).decode(&sound, 0.0);
    let texts: Vec<String> = found.iter().map(|d| d.message.to_string()).collect();
    let missing: Vec<_> = (KNOWN.iter())
        .filter(|known| !texts.iter().any(|text| text == *known))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {texts:#?}");
    // The clocks of radio amateurs are mostly right.
    let on_time = found.iter().filter(|d| d.late.abs() < 1.0).count();
    assert!(on_time * 10 > found.len() * 7, "{found:#?}");
}
