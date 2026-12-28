// SPDX-License-Identifier: MPL-2.0

use super::*;

const TEXT: &str = "CQ CQ de Q1ABC Q1ABC pse k 599 73";

/// The same noise every time, as strong in every sample as `level`.
pub(crate) fn noise(count: usize, level: f32, mut seed: u32) -> Vec<Complex32> {
    let mut next = || {
        let mut sum = 0.0;
        for _ in 0..8 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            sum += (seed >> 8) as f32 / (1 << 24) as f32 - 0.5;
        }
        sum * (12.0f32 / 8.0).sqrt() * level / 2.0f32.sqrt()
    };
    (0..count).map(|_| Complex32::new(next(), next())).collect()
}

/// A signal at a place of the band, with silence around it and noise. `snr` is measured in 2500 Hz, as usual among hams.
fn received(mode: Mode, text: &str, hz: f64, snr: f32) -> Vec<Complex32> {
    let signal = signal(mode, text);
    assert!(!signal.is_empty(), "{}", mode.label());
    let power = signal.iter().map(|x| x.norm_sqr()).sum::<f32>() / signal.len() as f32;
    let level = (power / 10f32.powf(snr / 10.0) * RATE as f32 / 2_500.0).sqrt();
    let before = RATE as usize / 3;
    let mut all = noise(signal.len() + 5 * before, level, 7);
    for (i, x) in signal.iter().enumerate() {
        let turn = (hz * i as f64 / f64::from(RATE)).fract() * std::f64::consts::TAU;
        all[before + i] += x * Complex32::from_polar(1.0, turn as f32);
    }
    all
}

fn read(mode: Mode, band: &[Complex32], hz: f64, is_reversed: bool) -> Reading {
    let mut receiver = Receiver::new(mode, hz, is_reversed);
    band.chunks(960).for_each(|block| receiver.process(block));
    receiver.reading().clone()
}

/// What of the text can arrive.
fn expected(mode: Mode) -> String {
    match mode.family() {
        "RTTY" | "Contestia" | "RTTYM" | "Throb" => TEXT.to_uppercase(),
        _ => TEXT.to_string(),
    }
}

/// So exactly the middle of a signal is found, in Hz: the places that are tried lie further apart for fast ones.
fn near(mode: Mode) -> f64 {
    let baud = match mode.kind() {
        Kind::Rtty { baud, .. } => baud,
        Kind::Olivia { tones, width }
        | Kind::Contestia { tones, width }
        | Kind::Rttym { tones, width } => width / tones as f64,
        // Which of the tones are the outer ones is not certain after a short text.
        Kind::Fsq { .. } => 10.0 * fsq::APART,
        _ => 0.0,
    };
    (0.3 * baud).max(12.0)
}

/// All modes of a family that are fast enough for a test.
fn reads(family: &str, slowest: f64) {
    let modes: Vec<Mode> = Mode::all().filter(|m| m.family() == family).collect();
    assert!(!modes.is_empty());
    for mode in modes {
        let band = received(mode, TEXT, 1_500.0, 12.0);
        if band.len() as f64 / f64::from(RATE) > slowest {
            continue;
        }
        // A little beside, as by hand.
        let reading = read(mode, &band, 1_507.0, false);
        assert!(
            reading.text.contains(&expected(mode)),
            "{}: {reading:?}",
            mode.label()
        );
        let found = reading.found.unwrap();
        let off = (found - 1_500.0).abs();
        assert!(off < near(mode), "{}: {found}", mode.label());
    }
}

#[test]
fn reads_rtty() {
    reads("RTTY", 60.0);
}

#[test]
fn reads_psk() {
    reads("PSK", 60.0);
}

#[test]
fn reads_olivia() {
    reads("Olivia", 40.0);
}

#[test]
fn reads_contestia() {
    reads("Contestia", 40.0);
}

#[test]
fn reads_rttym() {
    reads("RTTYM", 40.0);
}

#[test]
fn reads_fsq() {
    reads("FSQ", 60.0);
}

#[test]
fn reads_throb() {
    reads("Throb", 60.0);
}

#[test]
fn reads_mfsk() {
    reads("MFSK", 60.0);
}

#[test]
fn reads_dominoex() {
    reads("DominoEX", 60.0);
}

#[test]
fn reads_thor() {
    reads("THOR", 60.0);
}

#[test]
fn reads_mt63() {
    reads("MT63", 20.0);
}

#[test]
fn writes_nothing_in_noise() {
    let band = noise(60 * RATE as usize, 0.1, 99);
    for mode in Mode::all().filter(|m| !m.is_picture()) {
        let reading = read(mode, &band, 1_500.0, false);
        assert!(
            reading.text.len() < 4,
            "{}: {:?}",
            mode.label(),
            reading.text
        );
    }
}

#[test]
fn reads_the_other_sideband() {
    for label in [
        "RTTY 45",
        "QPSK63",
        "Olivia 8/500",
        "MFSK32",
        "MT63-1000 short",
    ] {
        let mode = Mode::from_label(label).unwrap();
        let mut band = received(mode, TEXT, 1_500.0, 15.0);
        band.iter_mut().for_each(|x| *x = x.conj());
        let reading = read(mode, &band, -1_500.0, true);
        assert!(
            reading.text.contains(&expected(mode)),
            "{label}: {reading:?}"
        );
        let found = reading.found.unwrap();
        assert!((found + 1_500.0).abs() < 12.0, "{label}: {found}");
        let wrong = read(mode, &band, -1_500.0, false);
        assert!(!wrong.text.contains(&expected(mode)), "{label}");
    }
}

/// So weak that the signal is hard to hear, in dB against the noise in 2500 Hz.
#[test]
fn reads_weak_signals() {
    for (label, snr) in [
        ("RTTY 45", -4.0),
        ("PSK31", -8.0),
        ("QPSK31", -8.0),
        ("Olivia 8/250", -11.0),
        ("Olivia 32/1000", -9.0),
        ("Contestia 8/250", -9.0),
        ("RTTYM 8/250", -8.0),
        ("FSQ-2", -11.0),
        ("FSQ-6", -6.0),
        ("Throb 1", -13.0),
        ("ThrobX 2", -10.0),
        ("Throb 4", -7.0),
        ("MFSK16", -10.0),
        ("MFSK128", -2.0),
        ("DominoEX 11", -7.0),
        ("THOR 16", -8.0),
        ("MT63-1000 long", -4.0),
    ] {
        let mode = Mode::from_label(label).unwrap();
        let text = format!("{TEXT} {TEXT}");
        let reading = read(mode, &received(mode, &text, 1_500.0, snr), 1_500.0, false);
        assert!(reading.text.contains("ABC"), "{label}: {reading:?}");
        let wanted: String = expected(mode);
        let right = wanted
            .split(' ')
            .filter(|w| reading.text.contains(w))
            .count();
        assert!(right > 6, "{label}: {reading:?}");
    }
}

#[test]
fn reads_all_signals_of_a_band() {
    for (label, places) in [
        ("PSK31", vec![-9_000.0, 300.0, 420.0, 1_500.0, 14_000.0]),
        ("RTTY 45", vec![-12_000.0, -300.0, 300.0, 9_500.0]),
        ("Olivia 8/500", vec![-5_000.0, 5_000.0]),
    ] {
        let mode = Mode::from_label(label).unwrap();
        let texts: Vec<String> = (0..places.len())
            .map(|i| format!("{TEXT} NR {}{i}{i}", i + 1))
            .collect();
        let mut band: Vec<Complex32> = Vec::new();
        for (text, hz) in texts.iter().zip(&places) {
            let one = received(mode, text, *hz, 18.0);
            band.resize(band.len().max(one.len()), Complex32::default());
            band.iter_mut().zip(&one).for_each(|(a, b)| *a += b);
        }
        let mut reader = Band::new(mode, false);
        band.chunks(960).for_each(|block| reader.process(block));
        let stations = reader.stations();
        assert_eq!(stations.len(), places.len(), "{label}: {stations:#?}");
        for ((station, hz), text) in stations.iter().zip(&places).zip(&texts) {
            // Wide signals are looked for in larger steps.
            let near = (mode.width() / 8.0).max(12.0);
            assert!((station.hz - hz).abs() < near, "{label}: {station:?}");
            let end = &text[text.len() - 12..];
            assert!(station.text.contains(end), "{label}: {station:?}");
        }
    }
}

/// A signal of these modes makes no sense for those without the addition, and the other way round.
#[test]
fn modes_for_the_other_sideband_are_upside_down() {
    for label in ["RTTY 45 reversed", "QPSK63 LSB"] {
        let mode = Mode::from_label(label).unwrap();
        let plain = Mode::from_label(label.rsplit_once(' ').unwrap().0).unwrap();
        let band = received(mode, TEXT, 1_500.0, 15.0);
        let wrong = read(plain, &band, 1_500.0, false);
        assert!(!wrong.text.contains(&expected(mode)), "{label}");
        let turned = read(plain, &band, 1_500.0, true);
        assert!(turned.text.contains(&expected(mode)), "{label}: {turned:?}");
    }
}

#[test]
fn draws_letters() {
    for label in [
        "Feld Hell",
        "Hell X5",
        "Hell X9",
        "FSK Hell 245",
        "FSK Hell 105",
        "Hell 80",
    ] {
        let mode = Mode::from_label(label).unwrap();
        let reading = read(mode, &received(mode, "TEST", 1_500.0, 20.0), 1_500.0, false);
        let Kind::Hell { speed, .. } = mode.kind() else {
            panic!("{label}");
        };
        // Before and after the text there is only noise.
        let columns = &reading.columns[(speed / 3.0) as usize + 5..][..32];
        // The beam of the T is a bar of five columns, in every row that belongs to the same line.
        let longest = (0..ROWS)
            .map(|row| {
                let line = columns.iter().map(|c| c[row] > 128);
                line.fold((0, 0), |(most, now), black| {
                    let now = if black { now + 1 } else { 0 };
                    (now.max(most), now)
                })
                .0
            })
            .max();
        assert!((5..9).contains(&longest.unwrap()), "{label}: {longest:?}");
        assert!(reading.total >= 45, "{label}");
    }
}

#[test]
fn sends_only_what_a_mode_has() {
    let of = |label| Mode::from_label(label).unwrap();
    assert!(can_send(of("RTTY 45"), 'a') && !can_send(of("RTTY 45"), '@'));
    assert!(can_send(of("MFSK16"), '\u{fc}') && !can_send(of("PSK31"), '\u{fc}'));
    assert!(signal(of("RTTY 45"), "@@").is_empty() && signal(of("PSK31"), " \n").is_empty());
    let sound = sound(of("PSK31"), "test", 1_000.0);
    assert!(sound.iter().all(|x| x.abs() <= 1.001) && sound.len() > 48_000);
    let labels: std::collections::HashSet<_> = Mode::all().map(|m| m.label()).collect();
    assert_eq!(labels.len(), Mode::all().count());
    assert_eq!(Mode::default().label(), "PSK31");
}

/// Somebody types slowly: the pause is filled, and nothing of it is written on the other side.
#[test]
fn a_pause_while_typing_does_not_show() {
    for label in [
        "RTTY 45",
        "PSK63",
        "QPSK63",
        "Olivia 8/500",
        "Contestia 8/500",
        "RTTYM 8/500",
        "FSQ-6",
        "Throb 4",
        "ThrobX 4",
        "MFSK32",
        "DominoEX 22",
        "THOR 22",
        "MT63-1000 short",
    ] {
        let mode = Mode::from_label(label).unwrap();
        let mut sender = Sender::new(mode, 1_500.0, false);
        assert!(sender.push("CQ DE Q1ABC") && sender.waiting() == 11);
        let mut sound = Vec::new();
        while sender.waiting() > 0 {
            sound.extend(sender.take(4_800));
        }
        sound.extend(sender.take(5 * RATE as usize));
        assert!(sender.push(" Q1ABC PSE K"));
        sender.finish();
        let last = sender.take(usize::MAX);
        assert!(sender.take(10).is_empty());
        sound.extend(last);
        sound.extend(vec![0.0; RATE as usize]);
        assert!(sound.iter().all(|x| x.abs() <= 1.001), "{label}");
        // The upper sideband puts the tones above the dial.
        let mut band = noise(sound.len(), 0.01, 5);
        band.iter_mut().zip(&sound).for_each(|(x, s)| x.re += s);
        let reading = read(mode, &band, 1_500.0, false);
        let is_whole = reading.text.contains("CQ DE Q1ABC Q1ABC PSE K");
        assert!(is_whole, "{label}: {reading:?}");
    }
}

/// The lower sideband turns everything upside down, so it is made upside down before.
#[test]
fn a_mirrored_signal_is_right_in_the_lower_sideband() {
    let mode = Mode::from_label("RTTY 45").unwrap();
    let mut sender = Sender::new(mode, 2_210.0, true);
    sender.push(TEXT);
    sender.finish();
    let mut band = noise(sender.take(usize::MAX).len() + 9_600, 0.01, 5);
    let mut sender = Sender::new(mode, 2_210.0, true);
    sender.push(TEXT);
    sender.finish();
    for (x, s) in band.iter_mut().zip(sender.take(usize::MAX)) {
        x.re += s;
    }
    // What a receiver for the lower sideband sees below its dial.
    band.iter_mut().for_each(|x| *x = x.conj());
    let reading = read(mode, &band, -2_210.0, false);
    assert!(reading.text.contains(&expected(mode)), "{reading:?}");
}

/// A picture with a bright bar, a dark line and different colours, so that every mistake shows.
fn drawing(is_color: bool) -> Picture {
    let points: Vec<[u8; 3]> = (0..24 * 40)
        .map(|i| match (i % 40, i / 40) {
            (10..14, _) => [240, 240, 240],
            (_, 12) => [0, 0, 0],
            (x, y) => [60 + 4 * x as u8, 40 + 5 * y as u8, 200],
        })
        .collect();
    Picture::new(40, &points, is_color).unwrap()
}

/// How far the points of two pictures are from each other on the average, from 0 to 255.
fn difference(one: &Picture, other: &Picture) -> f32 {
    let (one, other) = (one.rows.iter().flatten(), other.rows.iter().flatten());
    let far = one.zip(other).map(|(a, b)| {
        let far = (0..3).map(|c| f32::from(a[c].abs_diff(b[c])));
        far.sum::<f32>() / 3.0
    });
    let all: Vec<f32> = far.collect();
    all.iter().sum::<f32>() / all.len() as f32
}

#[test]
fn sends_and_draws_pictures_between_text() {
    for (label, is_color, snr, most) in [
        ("MFSK16", true, 30.0, 14.0),
        ("MFSK32", true, 30.0, 8.0),
        ("MFSK32", false, 30.0, 8.0),
        ("MFSK64", true, 30.0, 8.0),
        ("MFSK32", true, 12.0, 25.0),
    ] {
        let mode = Mode::from_label(label).unwrap();
        assert!(can_send_picture(mode));
        let mut sent = drawing(is_color);
        let mut sender = Sender::new(mode, 1_500.0, false);
        assert!(sender.push("CQ DE Q1ABC "));
        assert!(sender.push_picture(sent.clone()) && !sender.push_picture(sent.clone()));
        sender.push(" DE Q1ABC PSE K");
        assert_eq!(sender.waiting(), 27);
        sender.finish();
        let mut sound = Vec::new();
        let mut parts = Vec::new();
        while let part @ [_, ..] = &sender.take(4_800)[..] {
            sound.extend_from_slice(part);
            parts.extend(sender.drawn());
        }
        assert!(parts.is_sorted() && parts.len() > 5, "{label}: {parts:?}");
        let level = (0.5 / 10f32.powf(snr / 10.0) * RATE as f32 / 2_500.0).sqrt();
        let mut band = noise(sound.len() + 2 * RATE as usize, level, 11);
        band.iter_mut().zip(&sound).for_each(|(x, s)| x.re += s);
        let reading = read(mode, &band, 1_500.0, false);
        let picture = reading.picture.unwrap();
        assert!(picture.is_whole() && picture.is_color == is_color);
        if !is_color {
            let grey: Vec<[u8; 3]> = (0..sent.height)
                .flat_map(|row| sent.line(row).into_iter().map(|g| [g; 3]))
                .collect();
            sent = Picture::new(sent.width, &grey, false).unwrap();
        }
        let far = difference(&picture, &sent);
        assert!(far < most, "{label}: {far}");
        assert!(
            reading.text.contains("CQ DE Q1ABC Pic:40x24"),
            "{label}: {}",
            reading.text
        );
        assert!(
            reading.text.contains("ABC PSE K"),
            "{label}: {}",
            reading.text
        );
    }
    let other = Mode::from_label("PSK31").unwrap();
    assert!(picture(other, drawing(true), 1_000.0).is_empty());
}
