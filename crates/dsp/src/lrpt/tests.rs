// SPDX-License-Identifier: MPL-2.0

use super::code::CODE;
use super::make::{Plan, bits, earth, signal};
use super::*;

const PLAN: Plan = Plan {
    strips: 5,
    channels: [1, 2, 4],
    interleaved: false,
    quality: 80,
};

/// Noise that is the same every time, with a power of 1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> Complex32 {
        let mut one = || {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32 + 0.5) / (1u64 << 31) as f32
        };
        let (a, b) = (one(), one());
        Complex32::from_polar((-a.ln()).sqrt(), std::f32::consts::TAU * b)
    }
}

/// Receives this and gives back the picture. `db` is how far a symbol is above the noise.
fn receive(sent: impl Iterator<Item = Complex32>, symbols: f32, db: f32) -> Receiver {
    let mut noise = Noise(1);
    // The noise is spread over all samples.
    let loud = (10f32.powf(-db / 10.0) * RATE as f32 / symbols).sqrt();
    let mut receiver = Receiver::new();
    let mut all = sent.map(|x| (x + noise.next() * loud) * 0.1);
    loop {
        let block: Vec<Complex32> = all.by_ref().take(5_000).collect();
        if block.is_empty() {
            return receiver;
        }
        receiver.process(&block);
    }
}

fn mean_fault(picture: &Picture, channel: u8, late: usize) -> (f32, usize) {
    let (mut sum, mut count) = (0.0, 0);
    for (s, strip) in picture.strips().iter().enumerate() {
        let Some(pixels) = strip.pixels(Channel(channel)) else {
            continue;
        };
        for place in (0..14).filter(|p| strip.has(Channel(channel), *p)) {
            for x in place * 112..(place + 1) * 112 {
                let wanted = earth(channel, x, (s + late) * HIGH + 3);
                sum += f32::from(pixels[3 * WIDE + x].abs_diff(wanted));
                count += 1;
            }
        }
    }
    (sum / count.max(1) as f32, count)
}

#[test]
fn the_code_is_that_of_the_satellites() {
    // The mark of a frame behind zeros, as other receivers look for it.
    let mut register = 0u8;
    let mut word = 0u64;
    for i in (0..32).rev() {
        register = register << 1 | (frame::MARK >> i & 1) as u8;
        for code in CODE {
            word = word << 1 | u64::from((register & 0x7f & code).count_ones() % 2);
        }
    }
    assert_eq!(word, 0x035d_49c2_4ff2_686b);
    // The beginning of the noise in CCSDS 131.0-B.
    assert_eq!(
        frame::NOISE[..8],
        [0xff, 0x48, 0x0e, 0xc0, 0x9a, 0x0d, 0x70, 0xbc]
    );
}

#[test]
fn a_pass_becomes_a_picture() {
    let sent = bits(PLAN, earth);
    for (beside, db) in [(0.0, 20.0), (-3_300.0, 8.0), (9_000.0, 4.0)] {
        let receiver = receive(signal(&sent, false, RATE, beside), 72e3, db);
        let state = receiver.state();
        assert!(state.locked && state.symbols == 72_000);
        assert!(
            (state.offset - beside as f32).abs() < 20.0,
            "{}",
            state.offset
        );
        assert!(
            (state.quality - db).abs() < 3.0,
            "{} at {db}",
            state.quality
        );
        let picture = receiver.picture();
        assert_eq!(picture.channels(), [Channel(1), Channel(2), Channel(4)]);
        for channel in [1, 2, 4] {
            // The beginning may be missing.
            let late = 5 - picture.lines() / HIGH;
            let (fault, count) = mean_fault(picture, channel, late);
            assert!(fault < 4.0 && count > 3 * WIDE, "{fault} {count} {late}");
        }
    }
}

#[test]
fn nothing_is_made_of_noise() {
    let nothing = std::iter::repeat_n(Complex32::default(), 3 * RATE as usize);
    let receiver = receive(nothing, 72e3, 0.0);
    assert!(!receiver.state().locked && receiver.picture().is_empty());
}

#[test]
fn the_interleaver_and_a_fade_are_no_problem() {
    let plan = Plan {
        strips: 14,
        interleaved: true,
        ..PLAN
    };
    let sent = bits(plan, earth);
    let mut noise = Noise(7);
    let count = std::cell::Cell::new(0usize);
    // The signal moves as fast as it does at most, and is gone for 0.3 seconds.
    let sent = signal(&sent, true, RATE, 0.0).map(|x| {
        let n = count.replace(count.get() + 1);
        let time = n as f64 / f64::from(RATE);
        let turn = (1_500.0 * time - 13.5 * time * time).fract() * std::f64::consts::TAU;
        let is_gone = (9.0..9.3).contains(&time);
        let x = if is_gone { noise.next() * 0.5 } else { x };
        x * Complex32::from_polar(1.0, turn as f32)
    });
    let receiver = receive(sent, 80e3, 6.0);
    assert_eq!(receiver.state().symbols, 80_000);
    let picture = receiver.picture();
    let late = 14 - picture.lines() / HIGH;
    for channel in [1, 2, 4] {
        let (fault, count) = mean_fault(picture, channel, late);
        assert!(fault < 4.0 && count > 12 * WIDE, "{fault} {count} {late}");
    }
}

#[test]
fn a_weak_signal_is_enough() {
    let sent = bits(PLAN, earth);
    let receiver = receive(signal(&sent, false, RATE, 2_000.0), 72e3, 2.0);
    assert!(receiver.state().errors > 0.08);
    assert!(
        receiver.picture().part() > 0.7,
        "{}",
        receiver.picture().part()
    );
}

#[test]
fn a_picture_is_drawn_for_people() {
    let mut picture = Picture::default();
    for frame in make::plain_frames(Plan { strips: 40, ..PLAN }, earth) {
        picture.frame(&frame);
    }
    let color = picture.draw(View::Auto, 2.0, false).unwrap();
    // As wide as what the satellite sees, 2,800 km or a little less.
    assert!((1_250..1_400).contains(&color.width), "{}", color.width);
    assert_eq!(color.height, 163);
    assert_eq!(color.pixels.len(), color.width * color.height * 3);
    let turned = picture.draw(View::Auto, 2.0, true).unwrap();
    let last = color.pixels.len() - 3;
    assert_eq!(color.pixels[..3], turned.pixels[last..]);
    assert!(picture.has(View::Only(Channel(4))) && !picture.has(View::Only(Channel(3))));
    // Clouds are cold, and white all the same.
    let heat = picture.draw(View::Only(Channel(4)), 2.0, false).unwrap();
    let alike = (color.pixels.chunks(3).zip(heat.pixels.chunks(3)))
        .filter(|(a, b)| (a[2] > 140) == (b[2] > 140))
        .count();
    assert!(alike * 10 > heat.width * heat.height * 7, "{alike}");
    if let Ok(path) = std::env::var("LRPT_PICTURE") {
        let head = format!("P6 {} {} 255\n", color.width, color.height);
        std::fs::write(path, [head.as_bytes(), &color.pixels].concat()).unwrap();
    }
}
