// SPDX-License-Identifier: MPL-2.0

//! Finds all messages in the sound of a slot.
//!
//! The fixed patterns give the time and the frequency of each signal. The strongest are read first and taken out of the
//! sound, which uncovers weaker ones at the same place.

use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::Arc;

use num_complex::{Complex32, Complex64};
use rustfft::{Fft, FftPlanner};

use super::code::{self, Found, LENGTH, Word};
use super::message::{Callbook, Message};
use super::signal::{phases, word_tones};
use super::{Protocol, RATE, RUN, START, TONES};

/// Steps of the search per symbol, and lines of its spectrum per distance of two tones.
const STEPS: usize = 4;
const LINES: usize = 2;
/// Samples per symbol of a single signal that was shifted to zero.
const FINE: usize = 32;
/// How often signals are taken out and the rest is searched again.
const PASSES: usize = 3;
/// The most places that are tried in each pass.
const PLACES: usize = 300;
/// How far the patterns have to stand out, compared with the usual place in the band.
const LEAST: f32 = 1.35;
/// Late signals miss their end. More than this must not be missing, in seconds.
const MISSING: f64 = 1.5;
/// Symbols of the patterns that have to be right before a message is guessed, as part of all.
const RIGHT: f32 = 0.42;
/// The highest doubt with which a guessed message is believed, see [`Found`].
const DOUBT: f32 = 0.115;
/// A guessed message is shaky if more bits than this were received the other way round, or if it is so many seconds late or
/// early. What a strong signal leaves behind after it was taken out looks like that.
const WRONG: usize = 30;
const ODD: f64 = 1.2;
/// The reference width in Hz for the strength of a signal.
const REFERENCE: f64 = 2_500.0;
/// Bits of a message that are certain if somebody expected is called.
const START_BITS: usize = 29;
/// How certain they are, compared with the most certain ones received.
const CERTAIN: f32 = 1.2;

/// A message that was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Decode {
    pub message: Message,
    /// The message as it was sent.
    pub bits: u128,
    /// Strength against the noise in a width of 2500 Hz, in dB.
    pub snr: f32,
    /// How late it began, in seconds. Mostly this is the clock of one of the two computers.
    pub late: f32,
    /// The lowest tone in Hz.
    pub hz: f32,
}

/// Where a signal may be.
#[derive(Clone, Copy, Debug)]
struct Place {
    hz: f64,
    /// Start in seconds from the beginning of the sound.
    at: f64,
    score: f32,
}

/// Reads the slots of one receiver, one after the other.
pub struct Decoder {
    protocol: Protocol,
    book: Callbook,
    /// The first bits of messages that are likely, see [`Decoder::expect`].
    expected: Vec<u128>,
    /// For the search, for the whole slot, and back for a single signal.
    search: Arc<dyn Fft<f32>>,
    whole: Arc<dyn Fft<f32>>,
    single: Arc<dyn Fft<f32>>,
}

/// The sound around one signal, with its lowest tone at 0 Hz and [`FINE`] samples per symbol.
struct Channel(Vec<Complex32>);

impl Decoder {
    pub fn new(protocol: Protocol) -> Self {
        let mut planner = FftPlanner::new();
        let whole = whole_length(protocol);
        let mut decoder = Self {
            protocol,
            book: Callbook::default(),
            expected: Vec::new(),
            search: planner.plan_fft_forward(protocol.symbol() * LINES),
            whole: planner.plan_fft_forward(whole),
            single: planner.plan_fft_inverse(whole / (protocol.symbol() / FINE)),
        };
        decoder.expect("");
        decoder
    }

    /// Messages for this callsign are found a little below the usual limit, like CQ.
    pub fn expect(&mut self, own: &str) {
        let start = |text: &str| Some(Message::parse(text)?.write()? >> (77 - START_BITS));
        self.expected = start("CQ Q1ABC JO62").into_iter().collect();
        if super::is_common(own) {
            self.expected.extend(start(&format!("{own} Q1ABC JO62")));
            self.book.add(own);
        } else if !own.is_empty() {
            self.book.add(own);
        }
    }

    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// Reads all messages in `sound` at [`RATE`], in the order of their frequency. The slot begins `lead` seconds after the
    /// sound.
    pub fn decode(&mut self, sound: &[f32], lead: f64) -> Vec<Decode> {
        let longest = whole_length(self.protocol);
        let mut sound = sound[..sound.len().min(longest)].to_vec();
        let mut found: HashMap<u128, Decode> = HashMap::new();
        for _ in 0..PASSES {
            let power = self.powers(&sound);
            let places = self.places(&power);
            let spectrum = self.spectrum(&sound);
            let mut news = 0;
            for place in places {
                let Some((read, place)) = self.read(&spectrum, place) else {
                    continue;
                };
                let bits = read.message ^ self.protocol.change();
                let Some(message) = Message::read(bits, &self.book) else {
                    continue;
                };
                let late = (place.at - lead - START).abs();
                let is_shaky = read.guessed && (read.wrong > WRONG || late > ODD);
                // What is made of noise names stations that nobody has heard.
                if is_shaky && !message.calls().any(|call| self.book.knows(call)) {
                    continue;
                }
                let strength = take_out(self.protocol, &mut sound, &read.word, place);
                message.calls().for_each(|call| self.book.add(call));
                if found.contains_key(&bits) {
                    continue;
                }
                news += 1;
                found.insert(
                    bits,
                    Decode {
                        message,
                        bits,
                        snr: strength as f32,
                        late: (place.at - lead - START) as f32,
                        hz: place.hz as f32,
                    },
                );
            }
            if news == 0 {
                break;
            }
        }
        let mut found: Vec<Decode> = found.into_values().collect();
        if found.is_empty() {
            return found;
        }
        // What is left without the signals is the noise.
        let rest = self.powers(&sound);
        for decode in &mut found {
            let place = Place {
                hz: f64::from(decode.hz),
                at: f64::from(decode.late) + lead + START,
                score: 0.0,
            };
            let ratio = f64::from(decode.snr) / noise_at(self.protocol, &rest, place);
            decode.snr = 10.0 * ratio.max(1e-9).log10() as f32;
            // A callsign that was heard after its hash is known now.
            if let Some(message) = Message::read(decode.bits, &self.book) {
                decode.message = message;
            }
        }
        found.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        found
    }

    /// The power in each line of the spectrum, for each step of the search.
    fn powers(&self, sound: &[f32]) -> Vec<Vec<f32>> {
        let symbol = self.protocol.symbol();
        let lines = lines(self.protocol);
        let mut buffer = vec![Complex32::default(); symbol * LINES];
        let count = (sound.len().saturating_sub(symbol)) / (symbol / STEPS) + 1;
        (0..count)
            .map(|step| {
                let from = (step * symbol / STEPS).min(sound.len());
                let part = &sound[from..sound.len().min(from + symbol)];
                buffer.fill(Complex32::default());
                for (to, x) in buffer.iter_mut().zip(part) {
                    to.re = *x;
                }
                self.search.process(&mut buffer);
                buffer[..lines].iter().map(|x| x.norm_sqr()).collect()
            })
            .collect()
    }

    /// Where the patterns stand out, the clearest first.
    fn places(&self, power: &[Vec<f32>]) -> Vec<Place> {
        let protocol = self.protocol;
        let line = protocol.spacing() / LINES as f64;
        let step = protocol.symbol() as f64 / f64::from(RATE) / STEPS as f64;
        let first = (TONES.0 / line) as usize;
        let end = lines(protocol).saturating_sub((protocol.tones() - 1) * LINES);
        let missing = (MISSING / step) as usize;
        let last = (power.len() + missing).saturating_sub(protocol.symbols() * STEPS);
        // The sum of all tones, so that each is only added once.
        let all: Vec<Vec<f32>> = (power.iter())
            .map(|row| {
                let tones = |i: usize| (0..protocol.tones()).map(move |t| i + t * LINES);
                (0..end).map(|i| tones(i).map(|t| row[t]).sum()).collect()
            })
            .collect();
        let score = |i: usize, at: usize| {
            let part = |(start, pattern): (usize, &[u8])| {
                let (mut right, mut whole) = (0.0, 0.0);
                for (k, tone) in pattern.iter().enumerate() {
                    if let Some(row) = power.get(at + (start + k) * STEPS) {
                        right += row[i + usize::from(*tone) * LINES];
                        whole += all[at + (start + k) * STEPS][i];
                    }
                }
                (right, whole)
            };
            let ratio = |(right, whole): (f32, f32)| {
                let others = (whole - right) / (protocol.tones() - 1) as f32;
                right / others.max(f32::MIN_POSITIVE)
            };
            let parts: Vec<_> = protocol.patterns().map(part).collect();
            let sum = |parts: &[(f32, f32)]| {
                ratio(parts.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1)))
            };
            // The first pattern may be covered by a signal that ended late.
            sum(&parts).max(sum(&parts[1..]))
        };
        let mut best: Vec<(f32, usize)> = (first..end)
            .map(|i| {
                let scores = (0..last).map(|at| (score(i, at), at));
                scores.fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a })
            })
            .collect();
        let mut sorted: Vec<f32> = best.iter().map(|b| b.0).collect();
        sorted.sort_by(f32::total_cmp);
        let usual = sorted.get(sorted.len() * 2 / 5).copied().unwrap_or(1.0);
        best.iter_mut()
            .for_each(|b| b.0 /= usual.max(f32::MIN_POSITIVE));
        let mut places: Vec<Place> = (best.iter().enumerate())
            .filter(|(i, (score, at))| {
                // Beside a signal only its best place counts.
                let near = |k: usize| best.get(k).is_some_and(|b| b.0 > *score && b.1 == *at);
                *score > LEAST && !near(i + 1) && !(*i > 0 && near(i - 1))
            })
            .map(|(i, (score, at))| Place {
                hz: (first + i) as f64 * line,
                at: *at as f64 * step,
                score: *score,
            })
            .collect();
        places.sort_by(|a, b| b.score.total_cmp(&a.score));
        places.truncate(PLACES);
        places
    }

    fn spectrum(&self, sound: &[f32]) -> Vec<Complex32> {
        let mut spectrum = vec![Complex32::default(); whole_length(self.protocol)];
        for (to, x) in spectrum.iter_mut().zip(sound) {
            to.re = *x;
        }
        self.whole.process(&mut spectrum);
        spectrum
    }

    /// Cuts out the signal whose lowest tone is at `hz`. The frequency is met to half a line of the spectrum, which is given
    /// back.
    fn channel(&self, spectrum: &[Complex32], hz: f64) -> (Channel, f64) {
        let line = f64::from(RATE) / spectrum.len() as f64;
        let zero = (hz / line).round() as isize;
        let length = self.single.len();
        let spacing = self.protocol.spacing() / line;
        let edge = spacing as isize;
        let (from, to) = (
            (-1.5 * spacing) as isize,
            ((self.protocol.tones() as f64 + 0.5) * spacing) as isize,
        );
        let mut part = vec![Complex32::default(); length];
        for i in from..=to {
            let Some(x) = usize::try_from(zero + i).ok().and_then(|i| spectrum.get(i)) else {
                continue;
            };
            let near = (i - from).min(to - i).min(edge) as f32 / edge as f32;
            let weight = (1.0 - (std::f32::consts::PI * near).cos()) / 2.0;
            part[i.rem_euclid(length as isize) as usize] = x * weight / spectrum.len() as f32;
        }
        self.single.process(&mut part);
        (Channel(part), zero as f64 * line)
    }

    /// Reads the signal at a place, and says where it is exactly.
    fn read(&self, spectrum: &[Complex32], place: Place) -> Option<(Found, Place)> {
        let protocol = self.protocol;
        let (channel, zero) = self.channel(spectrum, place.hz);
        let fine = protocol.spacing() * FINE as f64;
        let start = (place.at * fine).round() as isize;
        let spacing = protocol.spacing();
        let off = place.hz - zero;
        let best = |starts: &[isize], offs: &[f64]| {
            let mut best = (0.0, start, off);
            for hz in offs {
                let turns = channel.turns(protocol, *hz);
                for at in starts {
                    let score = turns.score(protocol, &channel, *at);
                    if score > best.0 {
                        best = (score, *at, *hz);
                    }
                }
            }
            (best.1, best.2)
        };
        let around = |middle: f64, step: f64, count: i32| -> Vec<f64> {
            let steps = -count..=count;
            steps
                .map(|k| middle + f64::from(k) * step * spacing)
                .collect()
        };
        let starts: Vec<isize> = (-5..=5).map(|k| start + k * 2).collect();
        let (at, hz) = best(&starts, &around(off, 0.1, 4));
        let (at, hz) = best(&[at - 1, at, at + 1], &around(hz, 0.033, 3));
        let symbols = channel.symbols(protocol, at, hz);
        let right = right(protocol, &symbols);
        let exact = Place {
            hz: zero + hz,
            at: at as f64 / fine,
            score: place.score,
        };
        if right < RIGHT / 2.0 {
            return None;
        }
        let views = soft_bits(protocol, &symbols);
        let sure = views.iter().find_map(code::correct);
        let found = sure.or_else(|| {
            if right < RIGHT {
                return None;
            }
            let guessed = views.iter().filter_map(code::guess);
            let guessed = guessed.min_by(|a, b| a.doubt.total_cmp(&b.doubt));
            guessed
                .filter(|found| found.doubt < DOUBT)
                .or_else(|| self.expected(&views[0]))
        })?;
        Some((found, exact))
    }

    /// Tries whether it is one of the messages that are likely.
    fn expected(&self, bits: &[f32; LENGTH]) -> Option<Found> {
        let most = bits.iter().fold(0.0, |m: f32, b| m.max(b.abs())) * CERTAIN;
        let change = self.protocol.change();
        self.expected.iter().find_map(|start| {
            // The kind of the message is in its last bits, and a usual one is of the first kind.
            let known = (start << (77 - START_BITS) | 1) ^ change;
            let mut bits = *bits;
            for i in (0..START_BITS).chain(74..77) {
                let is_set = known >> (76 - i) & 1 == 1;
                bits[i] = if is_set { most } else { -most };
            }
            code::correct(&bits).filter(|found| found.doubt < DOUBT)
        })
    }
}

/// Samples of the transform of a whole slot. It has only small factors, and is a multiple of the samples that are left out.
fn whole_length(protocol: Protocol) -> usize {
    match protocol {
        Protocol::Ft8 => 192_000,
        Protocol::Ft4 => 103_680,
    }
}

fn lines(protocol: Protocol) -> usize {
    (TONES.1 / protocol.spacing() * LINES as f64) as usize + protocol.tones() * LINES
}

/// Power of the noise in [`REFERENCE`] around a signal, from what is left after all signals were taken out.
fn noise_at(protocol: Protocol, power: &[Vec<f32>], place: Place) -> f64 {
    let line = protocol.spacing() / LINES as f64;
    let beside = protocol.width() / 4.0;
    let from = ((place.hz - beside) / line).max(0.0) as usize;
    let to = ((place.hz + protocol.width() + beside) / line) as usize;
    let first = (place.at * protocol.spacing() * STEPS as f64).max(0.0) as usize;
    let during = power.iter().skip(first);
    let mut cells: Vec<f32> = (during.take(protocol.symbols() * STEPS))
        .flat_map(|row| &row[from.min(row.len())..to.min(row.len())])
        .copied()
        .collect();
    if cells.is_empty() {
        return 1.0;
    }
    // The middle one is not moved by a signal that was not read. How far it lies below the mean of noise is known.
    let place = cells.len() / 2;
    let middle = *cells.select_nth_unstable_by(place, f32::total_cmp).1;
    let variance = f64::from(middle) / std::f64::consts::LN_2 / protocol.symbol() as f64;
    (variance * REFERENCE / (f64::from(RATE) / 2.0)).max(1e-30)
}

/// What the patterns look like at an offset of the frequency, turned back so that it can be summed up.
struct Turns(Vec<Vec<Complex32>>);

impl Turns {
    fn score(&self, protocol: Protocol, channel: &Channel, at: isize) -> f32 {
        let parts = protocol.patterns().zip(&self.0);
        parts
            .map(|((start, _), turns)| {
                let from = at + (start * FINE) as isize;
                let sum: Complex32 = (turns.iter().zip(from..))
                    .map(|(turn, i)| channel.get(i) * turn)
                    .sum();
                sum.norm()
            })
            .sum()
    }
}

impl Channel {
    fn get(&self, i: isize) -> Complex32 {
        let x = usize::try_from(i).ok().and_then(|i| self.0.get(i));
        x.copied().unwrap_or_default()
    }

    fn turns(&self, protocol: Protocol, hz: f64) -> Turns {
        let step = hz / protocol.spacing() / FINE as f64;
        Turns(
            protocol
                .patterns()
                .map(|(_, pattern)| {
                    let symbols = pattern.iter().enumerate().flat_map(|(k, tone)| {
                        let step = f64::from(*tone) / FINE as f64 + step;
                        circle(-step * (k * FINE) as f64, -step)
                    });
                    symbols.collect()
                })
                .collect(),
        )
    }

    /// How much of each tone is in each symbol.
    fn symbols(&self, protocol: Protocol, at: isize, hz: f64) -> Vec<[Complex32; 8]> {
        let step = hz / protocol.spacing() / FINE as f64;
        let tones: Vec<Vec<Complex32>> = (0..protocol.tones())
            .map(|tone| {
                let step = tone as f64 / FINE as f64 + step;
                circle(0.0, -step).collect()
            })
            .collect();
        (0..protocol.symbols())
            .map(|k| {
                let from = at + (k * FINE) as isize;
                let part: [Complex32; FINE] = std::array::from_fn(|i| self.get(from + i as isize));
                // The offset turns the phase from one symbol to the next.
                let back = turn(-step * (k * FINE) as f64);
                let mut all = [Complex32::default(); 8];
                for (sum, tone) in all.iter_mut().zip(&tones) {
                    let whole: Complex32 = part.iter().zip(tone).map(|(x, t)| x * t).sum();
                    *sum = whole * back;
                }
                all
            })
            .collect()
    }
}

/// A turn of the phase, in full circles.
fn turn(circles: f64) -> Complex32 {
    let (sin, cos) = (circles * TAU).sin_cos();
    Complex32::new(cos as f32, sin as f32)
}

/// The turns of a symbol, from the first one with this step to the next.
fn circle(first: f64, step: f64) -> impl Iterator<Item = Complex32> {
    let step = turn(step);
    std::iter::successors(Some(turn(first)), move |turn| Some(turn * step)).take(FINE)
}

/// How many symbols of the patterns are the loudest ones where they should be, as part of all.
fn right(protocol: Protocol, symbols: &[[Complex32; 8]]) -> f32 {
    let (mut right, mut all) = (0, 0);
    for (start, pattern) in protocol.patterns() {
        for (symbol, tone) in symbols[start..].iter().zip(pattern) {
            let loudest = (0..protocol.tones())
                .max_by(|a, b| symbol[*a].norm_sqr().total_cmp(&symbol[*b].norm_sqr()));
            all += 1;
            right += i32::from(loudest == Some(usize::from(*tone)));
        }
    }
    right as f32 / all as f32
}

/// How likely each bit is set. Symbols are looked at alone and in groups, whose phases belong together. Groups see more, unless
/// the way of the signal changes quickly. The first view is the mean of all.
fn soft_bits(protocol: Protocol, symbols: &[[Complex32; 8]]) -> Vec<[f32; LENGTH]> {
    let groups: &[usize] = match protocol {
        Protocol::Ft8 => &[1, 2, 3],
        Protocol::Ft4 => &[1, 2, 4],
    };
    let mut views: Vec<[f32; LENGTH]> = groups
        .iter()
        .map(|size| {
            let mut bits = [0.0; LENGTH];
            for (run, start) in protocol.runs().enumerate() {
                let run_bits = run * RUN * protocol.bits();
                let mut from = 0;
                while from < RUN {
                    let size = (*size).min(RUN - from);
                    let group = &symbols[start + from..start + from + size];
                    let place = run_bits + from * protocol.bits();
                    let count = size * protocol.bits();
                    group_bits(protocol, group, &mut bits[place..place + count]);
                    from += size;
                }
            }
            even(&mut bits);
            bits
        })
        .collect();
    let mut mean = [0.0; LENGTH];
    for view in &views {
        mean.iter_mut().zip(view).for_each(|(m, v)| *m += v);
    }
    even(&mut mean);
    views.insert(0, mean);
    views
}

/// Compares the loudest sequence of tones with each bit set to the loudest with it not set.
fn group_bits(protocol: Protocol, group: &[[Complex32; 8]], bits: &mut [f32]) {
    let mut best = [[0_f32; 2]; 9];
    for value in 0..1 << bits.len() {
        let mut sum = Complex32::default();
        for (k, symbol) in group.iter().enumerate() {
            let part = value >> ((group.len() - 1 - k) * protocol.bits());
            sum += symbol[usize::from(protocol.gray()[part & (protocol.tones() - 1)])];
        }
        let loud = sum.norm();
        for (i, best) in best[..bits.len()].iter_mut().enumerate() {
            let best = &mut best[value >> (bits.len() - 1 - i) & 1];
            *best = best.max(loud);
        }
    }
    for (bit, best) in bits.iter_mut().zip(best) {
        *bit = best[1] - best[0];
    }
}

/// Gives the bits a size with which the code works best.
fn even(bits: &mut [f32; LENGTH]) {
    let mean = bits.iter().map(|b| b * b).sum::<f32>() / LENGTH as f32;
    let factor = 2.8 / mean.sqrt().max(f32::MIN_POSITIVE);
    bits.iter_mut().for_each(|b| *b *= factor);
}

/// Takes a signal out of the sound, and gives back its power.
fn take_out(protocol: Protocol, sound: &mut [f32], word: &Word, place: Place) -> f64 {
    let tones = word_tones(protocol, word);
    let waves: Vec<Complex64> = (phases(protocol, &tones, place.hz, RATE).into_iter())
        .map(|phase| Complex64::from_polar(1.0, phase))
        .collect();
    let start = (place.at * f64::from(RATE)).round() as isize;
    let end = sound.len();
    let inside = |i: usize| {
        let i = usize::try_from(start + i as isize).ok();
        i.filter(|i| *i < end)
    };
    // How loud it is and with which phase, at each moment.
    let mut level: Vec<Complex64> = (waves.iter().enumerate())
        .map(|(i, wave)| {
            let x = inside(i).map_or(0.0, |i| f64::from(sound[i]));
            wave.conj() * x
        })
        .collect();
    let there: Vec<bool> = (0..waves.len()).map(|i| inside(i).is_some()).collect();
    for _ in 0..2 {
        level = smooth(&level, &there, protocol.symbol() * 3 / 4);
    }
    for (i, (wave, level)) in waves.iter().zip(&level).enumerate() {
        if let Some(i) = inside(i) {
            sound[i] -= 2.0 * (level * wave).re as f32;
        }
    }
    let power: f64 = level.iter().map(|level| 2.0 * level.norm_sqr()).sum();
    power / waves.len() as f64
}

/// The mean over `half` samples to both sides, of those that are there.
fn smooth(x: &[Complex64], there: &[bool], half: usize) -> Vec<Complex64> {
    let mut sums = Vec::with_capacity(x.len() + 1);
    let mut sum = (Complex64::default(), 0.0);
    sums.push(sum);
    for (x, there) in x.iter().zip(there) {
        if *there {
            sum = (sum.0 + x, sum.1 + 1.0);
        }
        sums.push(sum);
    }
    (0..x.len())
        .map(|i| {
            let (a, b) = (
                sums[i.saturating_sub(half)],
                sums[(i + half + 1).min(x.len())],
            );
            (b.0 - a.0) / f64::max(b.1 - a.1, 1.0)
        })
        .collect()
}
