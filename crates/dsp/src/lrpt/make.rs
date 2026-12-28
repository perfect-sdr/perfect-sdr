// SPDX-License-Identifier: MPL-2.0

//! Makes the signal of a satellite, for tests and for the sample radio.

use num_complex::Complex32;

use super::code::{BETWEEN_MARKS, BRANCHES, CODE, DELAY, mark};
use super::frame::{CODED, DATA, MARK, NOISE, SHARES};
use super::jpeg::{self, SIDE};
use super::modem::{RATES, pulse};
use super::picture::{FIRST_KIND, HEAD, HIGH, PACKET_HEAD, PACKETS, Picture, ROUND, SQUARES};
use super::solomon::{self, WHOLE};

/// What the satellite sends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Strips of eight lines, each of which takes 1.2 seconds.
    pub strips: usize,
    /// The three channels that are sent, 1 to 6.
    pub channels: [u8; 3],
    /// With an interleaver, at the higher rate.
    pub interleaved: bool,
    pub quality: u8,
}

/// The bits of a part of a pass. `brightness` tells how bright the picture is for a channel, a column and a line.
pub fn bits(plan: Plan, brightness: impl Fn(u8, usize, usize) -> u8) -> Vec<bool> {
    let frames = frames(plan, brightness);
    let mut sent = Vec::new();
    // Each bit is sent as a change or as none.
    let (mut last, mut register) = (0u8, 0u8);
    let marked = |frame: &Vec<u8>| [&MARK.to_be_bytes()[..], frame].concat();
    for byte in frames.iter().flat_map(marked) {
        for i in (0..8).rev() {
            last ^= byte >> i & 1;
            register = register << 1 | last;
            sent.extend(CODE.map(|code| (register & 0x7f & code).count_ones() % 2 == 1));
        }
    }
    if plan.interleaved {
        interleaved(&sent)
    } else {
        sent
    }
}

/// The picture that a receiver would make of it without any fault.
pub fn picture(plan: Plan, brightness: impl Fn(u8, usize, usize) -> u8) -> Picture {
    let mut picture = Picture::default();
    for frame in plain_frames(plan, brightness) {
        picture.frame(&frame);
    }
    picture
}

/// Frames as they come out of the receiver.
pub(super) fn plain_frames(
    plan: Plan,
    brightness: impl Fn(u8, usize, usize) -> u8,
) -> Vec<Vec<u8>> {
    let mut frames = frames(plan, brightness);
    for frame in &mut frames {
        (frame.iter_mut().enumerate()).for_each(|(i, byte)| *byte ^= NOISE[i % WHOLE]);
        frame.truncate(DATA);
    }
    frames
}

fn frames(plan: Plan, brightness: impl Fn(u8, usize, usize) -> u8) -> Vec<Vec<u8>> {
    let mut stream = Vec::new();
    // Where packets begin.
    let mut begins = Vec::new();
    // Close to the end of the counter, so that it has to begin again.
    let mut number = 16_300usize;
    for strip in 0..plan.strips {
        for packet in 0..ROUND as usize {
            let (kind, squares, place) = match plan.channels.get(packet / PACKETS) {
                Some(channel) => {
                    let place = packet % PACKETS;
                    let square = |n: usize| {
                        std::array::from_fn(|i| {
                            let x = (place * SQUARES + n) * SIDE + i % SIDE;
                            brightness(*channel, x, strip * HIGH + i / SIDE)
                        })
                    };
                    let squares: Vec<_> = (0..SQUARES).map(square).collect();
                    let kind = FIRST_KIND + u16::from(*channel) - 1;
                    (kind, jpeg::pack(&squares, plan.quality), place)
                }
                None => (70, vec![0x55; 60], 0),
            };
            begins.push(stream.len());
            let length = (PACKET_HEAD - 7 + squares.len()) as u16;
            stream.extend((0x0800 | kind).to_be_bytes());
            stream.extend((0xc000 | (number % (1 << 14)) as u16).to_be_bytes());
            stream.extend(length.to_be_bytes());
            stream.extend([0; 8]);
            stream.extend([(place * SQUARES) as u8, 0, 0, 0xff, 0xf0, plan.quality]);
            stream.extend(squares);
            number += 1;
        }
    }
    let room = DATA - HEAD;
    let mut begins = begins.into_iter().peekable();
    let mut frames = Vec::new();
    for (n, part) in stream.chunks_exact(room).enumerate() {
        let first = match begins.peek() {
            Some(begin) if *begin < (n + 1) * room => begin - n * room,
            _ => 0x7ff,
        };
        while begins.next_if(|b| *b < (n + 1) * room).is_some() {}
        let count = (n as u32).to_be_bytes();
        let mut frame = vec![0x40, 0x05, count[1], count[2], count[3], 0, 0, 0];
        frame.extend((first as u16).to_be_bytes());
        frame.extend(part);
        frame.resize(CODED, 0);
        for share in 0..SHARES {
            let data: Vec<u8> = frame[..DATA]
                .iter()
                .skip(share)
                .step_by(SHARES)
                .copied()
                .collect();
            for (i, byte) in solomon::checks(&data).into_iter().enumerate() {
                frame[DATA + i * SHARES + share] = byte;
            }
        }
        (frame.iter_mut().enumerate()).for_each(|(i, byte)| *byte ^= NOISE[i % WHOLE]);
        frames.push(frame);
    }
    frames
}

fn interleaved(bits: &[bool]) -> Vec<bool> {
    let whole = bits.len().next_multiple_of(BETWEEN_MARKS);
    let mut out = Vec::with_capacity(whole / BETWEEN_MARKS * 80);
    // Until the longest line has given everything back.
    for i in 0..whole + BRANCHES * BRANCHES * DELAY {
        if i % BETWEEN_MARKS == 0 {
            out.extend(mark());
        }
        let late = i % BRANCHES * DELAY * BRANCHES;
        let bit = i.checked_sub(late).and_then(|i| bits.get(i));
        // Something else was sent before and is sent afterwards.
        let other = || {
            let mut x = (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb) >> 63 == 1
        };
        out.push(bit.copied().unwrap_or_else(other));
    }
    out
}

/// The signal for these bits as samples of a radio, with an amount near 1. `beside` is how far it is from the middle, in Hz.
pub fn signal(
    bits: &[bool],
    interleaved: bool,
    rate: u32,
    beside: f64,
) -> impl Iterator<Item = Complex32> {
    let symbols = f64::from(RATES[usize::from(interleaved)]);
    let step = symbols / f64::from(rate);
    let count = (bits.len() as f64 / 2.0 / step) as usize;
    // The shape is the same for every symbol.
    const FINE: usize = 256;
    const FAR: usize = 6;
    let shape: Vec<f32> = (0..=2 * FAR * FINE)
        .map(|i| pulse(i as f32 / FINE as f32 - FAR as f32))
        .collect();
    let bits: Vec<f32> = bits.iter().map(|b| if *b { 1.0 } else { -1.0 }).collect();
    (0..count).map(move |n| {
        let time = n as f64 * step;
        let rail = |side: usize| -> f32 {
            let time = time - side as f64 / 2.0;
            let near = time.floor() as i64;
            let all = (near - FAR as i64 + 1..=near + FAR as i64).filter(|k| *k >= 0);
            all.filter_map(|k| {
                let place = (time - k as f64 + FAR as f64) * FINE as f64;
                let bit = bits.get(2 * k as usize + side)?;
                Some(bit * shape.get(place.round() as usize)?)
            })
            .sum()
        };
        let turn = (beside * n as f64 / f64::from(rate)).fract() * std::f64::consts::TAU;
        Complex32::new(rail(0), rail(1))
            * Complex32::from_polar(std::f32::consts::FRAC_1_SQRT_2, turn as f32)
    })
}

/// A made-up earth: land, sea and clouds.
pub fn earth(channel: u8, x: usize, y: usize) -> u8 {
    let (x, y) = (x as f32 / 130.0, y as f32 / 110.0);
    let land = (x * 0.7 + (y * 0.9).sin() * 1.4).sin() + (y * 0.6 - x * 0.25).cos() * 0.7;
    let swirl = (x * 1.9 + (y * 2.3 + (x * 1.1).sin() * 2.0).sin() * 1.6).sin()
        + ((y - x) * 3.7 + (x * 5.0).sin()).sin() * 0.45;
    let fine = ((x * 19.0).sin() * (y * 23.0).cos() + (x * 41.0 + y * 13.0).sin() * 0.5) * 5.0;
    let cloud = ((swirl - 0.35) * 1.3).clamp(0.0, 1.0);
    let ground = match (channel, land > 0.15) {
        (1, true) => 62.0,
        (1, false) => 34.0,
        (2, true) => 104.0,
        (2, false) => 20.0,
        (3, true) => 118.0,
        (3, false) => 14.0,
        (_, true) => 190.0,
        (_, false) => 165.0,
    };
    let above = if channel > 3 { 60.0 } else { 215.0 };
    (ground + (above - ground) * cloud + fine).clamp(0.0, 255.0) as u8
}
