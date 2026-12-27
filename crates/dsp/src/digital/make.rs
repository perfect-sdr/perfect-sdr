// SPDX-License-Identifier: MPL-2.0

//! Makes the signals of all modes from text.

use std::f64::consts::TAU;

use num_complex::Complex32;

use super::fec::{Coder, Interleaver};
use super::ifk::{FURTHER, TONES};
use super::mfsk::length;
use super::mt63::{CARRIERS, delay};
use super::psk::{TURNS, pulse};
use super::{Kind, Mode, RATE, block, hell, rtty, varicode};

/// Bits that push the last letter out of the receiver.
const FLUSH: usize = 60;

/// Whether the mode has a sign for this character.
pub fn can_send(mode: Mode, c: char) -> bool {
    if c == '\n' {
        return !mode.is_picture();
    }
    if c.is_control() {
        return false;
    }
    let upper = c.to_ascii_uppercase();
    match mode.kind() {
        Kind::Rtty { .. } => {
            upper.is_ascii()
                && [rtty::LETTERS, rtty::FIGURES]
                    .iter()
                    .any(|list| list.contains(&(upper as u8)))
        }
        Kind::Psk { .. } | Kind::Olivia { .. } | Kind::Mt63 { .. } => c.is_ascii(),
        Kind::Contestia { .. } | Kind::Hell { .. } => {
            (' '..='_').contains(&upper)
                && !(matches!(mode.kind(), Kind::Contestia { .. }) && "[\\]".contains(c))
        }
        Kind::Mfsk { .. } | Kind::Ifk { .. } => u32::from(c) < 256,
    }
}

/// The sound of a signal whose middle is a tone of `hz`, at [`RATE`]. Never louder than 1.
pub fn sound(mode: Mode, text: &str, hz: f64) -> Vec<f32> {
    let signal = signal(mode, text);
    let turn = |i: usize| {
        Complex32::from_polar(
            1.0,
            (TAU * (hz * i as f64 / f64::from(RATE)).fract()) as f32,
        )
    };
    let sound = signal.iter().enumerate().map(|(i, x)| (x * turn(i)).re);
    sound.collect()
}

/// The signal around zero at [`RATE`], with what a receiver needs before and after the text. What cannot be sent is left
/// out. Nothing is stronger than 1.
pub fn signal(mode: Mode, text: &str) -> Vec<Complex32> {
    let text: String = text.chars().filter(|c| can_send(mode, *c)).collect();
    if text.trim().is_empty() {
        return Vec::new();
    }
    // Lines end with a return and a new line in the old alphabets.
    let bytes = |lines: &str| -> Vec<u8> {
        text.replace('\n', lines)
            .chars()
            .map(|c| c as u32 as u8)
            .collect()
    };
    match mode.kind() {
        Kind::Rtty { baud, shift } => teletype(&bytes("\r\n"), baud, shift),
        Kind::Psk { baud, has_four } => turns(&bytes("\r\n"), baud, has_four),
        Kind::Mfsk { baud, tones } => {
            let bits = tones.ilog2() as usize;
            // The lowest tone first, to tune.
            let mut list = vec![0; 8];
            list.extend(coded(&bytes("\r\n"), bits).into_iter().map(|number| {
                // The way back from the Gray code.
                (1..bits).fold(number, |all, i| all ^ number >> i)
            }));
            tones_in_turn(&list, baud, baud, tones)
        }
        Kind::Ifk {
            baud,
            is_double,
            has_code,
        } => {
            let digits: Vec<usize> = match has_code {
                true => coded(&bytes("\r\n"), 4),
                false => {
                    let mut digits = vec![0, 0];
                    for letter in bytes("\r\n") {
                        let code = varicode::DOMINO[usize::from(letter)];
                        digits.extend(code.iter().map(|d| usize::from(*d)));
                    }
                    // A letter ends where the next one begins.
                    digits.extend([0, 0, 0]);
                    digits
                }
            };
            let mut tone = 0;
            let mut list = vec![tone];
            for digit in digits {
                tone = (tone + digit + FURTHER) % TONES;
                list.push(tone);
            }
            let apart = if is_double { 2.0 * baud } else { baud };
            tones_in_turn(&list, baud, apart, TONES)
        }
        Kind::Olivia { tones, width } => blocks(&bytes("\n"), tones, width, block::OLIVIA),
        Kind::Contestia { tones, width } => {
            let codes = bytes("\n")
                .into_iter()
                .map(block::contestia)
                .collect::<Vec<_>>();
            blocks(&codes, tones, width, block::CONTESTIA)
        }
        Kind::Mt63 { width, is_long } => carriers(&bytes("\r\n"), width, is_long),
        Kind::Hell { speed, way } => points(&text, speed, way),
    }
}

/// The phase after each sample of a tone whose frequency changes.
fn follow(count: usize, hz: impl Fn(f64) -> f64) -> Vec<Complex32> {
    let mut phase = 0.0;
    (0..count)
        .map(|i| {
            phase = (phase + hz(i as f64 / f64::from(RATE)) / f64::from(RATE)).fract();
            Complex32::from_polar(1.0, (TAU * phase) as f32)
        })
        .collect()
}

fn samples(seconds: f64) -> usize {
    (seconds * f64::from(RATE)).round() as usize
}

fn tones_in_turn(list: &[usize], baud: f64, apart: f64, tones: usize) -> Vec<Complex32> {
    let lowest = -((tones - 1) as f64) / 2.0;
    follow(samples(list.len() as f64 / baud), |time| {
        let place = ((time * baud) as usize).min(list.len() - 1);
        (list[place] as f64 + lowest) * apart
    })
}

fn teletype(text: &[u8], baud: f64, shift: f64) -> Vec<Complex32> {
    let mut codes = vec![rtty::TO_LETTERS; 4];
    let mut is_figures = false;
    for letter in text {
        let letter = letter.to_ascii_uppercase();
        let place = |list: &[u8]| list.iter().position(|l| *l == letter);
        let (own, other) = match is_figures {
            true => (rtty::FIGURES, rtty::LETTERS),
            false => (rtty::LETTERS, rtty::FIGURES),
        };
        if let Some(code) = place(own) {
            codes.push(code as u8);
        } else if let Some(code) = place(other) {
            is_figures = !is_figures;
            codes.push(if is_figures {
                rtty::TO_FIGURES
            } else {
                rtty::TO_LETTERS
            });
            codes.push(code as u8);
        }
        if letter == b' ' {
            // Receivers fall back to letters after a space.
            is_figures = false;
        }
    }
    codes.extend([rtty::TO_LETTERS; 2]);
    // Halves of a bit, because the rest between two letters lasts one and a half.
    let mut halves = vec![true; 16];
    for code in codes {
        halves.extend([false; 2]);
        halves.extend((0..10).map(|i| code >> (i / 2) & 1 == 1));
        halves.extend([true; 3]);
    }
    halves.extend([true; 8]);
    follow(samples(halves.len() as f64 / 2.0 / baud), |time| {
        let place = ((time * 2.0 * baud) as usize).min(halves.len() - 1);
        if halves[place] {
            shift / 2.0
        } else {
            -shift / 2.0
        }
    })
}

fn turns(text: &[u8], baud: f64, has_four: bool) -> Vec<Complex32> {
    let mut bits = vec![false; 32];
    for letter in text {
        let code = varicode::PSK[usize::from(*letter) & 127];
        let length = 16 - code.leading_zeros();
        bits.extend((0..length).rev().map(|i| code >> i & 1 == 1));
        bits.extend([false; 2]);
    }
    if has_four {
        // The code gives the last bits back only after a while.
        bits.extend([false; 40]);
    }
    bits.extend([true; 32]);
    let mut last = 0usize;
    let mut phase = 0u32;
    let mut points: Vec<Complex32> = vec![Complex32::new(1.0, 0.0)];
    for bit in bits {
        last = (last << 1 | usize::from(bit)) & 31;
        phase += match has_four {
            true => u32::from(TURNS[last]),
            false => 2 * u32::from(!bit),
        };
        points.push(Complex32::i().powu(phase % 4));
    }
    (0..samples((points.len() + 1) as f64 / baud))
        .map(|i| {
            let place = i as f64 / f64::from(RATE) * baud - 1.0;
            let before = place.floor();
            let part = |k: f64| {
                let point = usize::try_from(k as i64).ok().and_then(|k| points.get(k));
                point.map_or(Complex32::default(), |p| p * pulse((place - k) as f32))
            };
            part(before) + part(before + 1.0)
        })
        .collect()
}

/// The numbers of the symbols with `bits` bits, for a text in the MFSK varicode with everything that repairs errors.
fn coded(text: &[u8], bits: usize) -> Vec<usize> {
    let mut stream = Vec::new();
    let mut push = |code: u16| {
        let length = 16 - code.leading_zeros();
        stream.extend((0..length).rev().map(|i| code >> i & 1 == 1));
    };
    // Zero has no meaning. Until its last time the receiver has found the beginning of the symbols.
    for letter in [0; 8].iter().chain(text) {
        push(varicode::MFSK[usize::from(*letter)]);
    }
    // The first bit of a letter ends the one before.
    push(varicode::MFSK[0]);
    stream.extend(vec![false; FLUSH + length(bits) * bits * bits]);
    let mut coder = Coder::default();
    let mut pairs: Vec<bool> = stream.into_iter().flat_map(|b| coder.push(b)).collect();
    pairs.resize(pairs.len().next_multiple_of(bits), false);
    let mut interleaver = Interleaver::spread(bits, length(bits));
    pairs
        .chunks_exact_mut(bits)
        .map(|symbol| {
            interleaver.push(symbol);
            symbol
                .iter()
                .fold(0, |all, bit| all << 1 | usize::from(*bit))
        })
        .collect()
}

fn blocks(text: &[u8], tones: usize, width: f64, rules: block::Rules) -> Vec<Complex32> {
    let bits = tones.ilog2() as usize;
    let mut list = Vec::new();
    for part in text.chunks(bits) {
        for symbol in 0..rules.length {
            let mut number = 0;
            for character in 0..bits {
                let code = part.get(character).copied().unwrap_or(0);
                let point = block::point(code, symbol, rules.length);
                if (point > 0.0) != rules.turns(character, symbol) {
                    number |= 1 << rules.bit(character, symbol, bits);
                }
            }
            list.push(number ^ number >> 1);
        }
    }
    let baud = width / tones as f64;
    let lowest = -((tones - 1) as f64) / 2.0;
    let count = samples((list.len() + 1) as f64 / baud);
    let mut signal = vec![Complex32::default(); count];
    let long = samples(2.0 / baud);
    for (i, tone) in list.iter().enumerate() {
        let start = samples(i as f64 / baud);
        let hz = (*tone as f64 + lowest) * baud;
        // A turn by a quarter to either side, so that a repeated tone is not a steady carrier.
        let side = if (i * 7 + i / 3) % 2 == 0 {
            0.25
        } else {
            -0.25
        };
        for (k, to) in signal.iter_mut().skip(start).take(long).enumerate() {
            let place = (k as f32 + 0.5) / long as f32;
            let level = 0.5 - 0.5 * (std::f32::consts::TAU * place).cos();
            let time = k as f64 / f64::from(RATE) - 1.0 / baud;
            let turn = TAU * (hz * time + side * i as f64).fract();
            *to += Complex32::from_polar(level, turn as f32);
        }
    }
    normal(signal)
}

fn carriers(text: &[u8], width: f64, is_long: bool) -> Vec<Complex32> {
    let length = if is_long { 64 } else { 32 };
    let mut codes = vec![0u8; length / 2];
    codes.extend(text.iter().map(|c| c & 127));
    // Until the last letter is out completely.
    codes.extend(vec![0; length + 4]);
    let apart = width / CARRIERS as f64;
    let baud = apart * 0.64;
    let long = samples(2.0 / baud);
    let mut signal = vec![Complex32::default(); samples((codes.len() + 3) as f64 / baud)];
    for carrier in 0..CARRIERS {
        let hz = (carrier as f64 - CARRIERS as f64 / 2.0) * apart;
        let late = delay(carrier, is_long);
        // Different phases keep the peaks low.
        let mut phase = (carrier * carrier) as f64 / CARRIERS as f64 / 2.0;
        let half = if carrier % 2 == 1 { 0.5 } else { 0.0 };
        for symbol in 0..codes.len() {
            let code = symbol.checked_sub(late).map_or(0, |i| codes[i]);
            if block::point(code, carrier, CARRIERS) < 0.0 {
                phase += 0.5;
            }
            let start = samples((symbol as f64 + half) / baud);
            for (k, to) in signal.iter_mut().skip(start).take(long).enumerate() {
                let place = (k as f32 + 0.5) / long as f32;
                let level = 0.5 - 0.5 * (std::f32::consts::TAU * place).cos();
                let turn = hz * (start + k) as f64 / f64::from(RATE) + phase;
                *to += Complex32::from_polar(level, (TAU * turn.fract()) as f32);
            }
        }
    }
    normal(signal)
}

/// The strongest place becomes 1.
fn normal(mut signal: Vec<Complex32>) -> Vec<Complex32> {
    let most = signal
        .iter()
        .map(|x| x.norm_sqr())
        .fold(1e-12, f32::max)
        .sqrt();
    signal.iter_mut().for_each(|x| *x /= most);
    signal
}

fn points(text: &str, speed: f64, way: hell::Way) -> Vec<Complex32> {
    let points = hell::points(&format!(" {text}  "));
    let rate = speed * hell::HEIGHT as f64;
    let count = samples(points.len() as f64 / rate);
    // How black it is, with soft edges.
    let level = |time: f64| {
        let place = time * rate;
        let at = |i: f64| {
            let point = usize::try_from(i as i64).ok().and_then(|i| points.get(i));
            if point == Some(&true) && i >= 0.0 {
                1.0
            } else {
                0.0
            }
        };
        let (now, part) = (place.floor(), place.fract());
        let before = at(now - 1.0);
        let turn = 0.5 - 0.5 * (std::f64::consts::PI * (part / 0.3).min(1.0)).cos();
        before + (at(now) - before) * turn
    };
    match way {
        hell::Way::Carrier => (0..count)
            .map(|i| Complex32::new(level(i as f64 / f64::from(RATE)) as f32, 0.0))
            .collect(),
        hell::Way::Shift(shift) => follow(count, |time| shift * (0.5 - level(time))),
    }
}
