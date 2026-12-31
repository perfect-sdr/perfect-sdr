// SPDX-License-Identifier: MPL-2.0

//! Reads FT8 and FT4 in the sound of a channel, in a thread of its own. The slots follow the clock of the computer; in a
//! recording, whose time is another one, they are found by the signals.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use perfect_sdr_dsp::ft8::{Decode, Decoder, Protocol, RATE, START, TONES};
use perfect_sdr_dsp::wspr;
use perfect_sdr_dsp::{AUDIO_RATE, Complex32, DecimatingFir, Spectrum, Window, lowpass_taps};

use crate::{SpectrumFrame, lock};

/// Blocks of sound that may wait while a slot is read, more than ten seconds.
const WAITING: usize = 4096;
/// Slots kept for an interface that is slow to fetch them.
const KEPT: usize = 40;
/// Sound before the slot that is read too, in seconds, for stations whose clock is ahead.
const LEAD: f64 = 1.0;
/// The slot is read so long before its end that an answer can still go out in the next one.
const EARLY: f64 = 0.6;
/// A slot of which less was received is left out.
const LEAST: f64 = 0.6;
/// How far the search goes on in a recording if nothing was found, in seconds.
const STRIDE: f64 = 3.0;
/// How often a slot may be empty in a recording before the search begins again.
const EMPTY: u32 = 2;
/// If every block comes this late for [`WATCH`] seconds, sound is missing.
const LATE: f64 = 0.1;
const WATCH: f64 = 2.0;
/// If the time goes back by more than this many seconds, it is another time.
const JUMP: f64 = 0.3;
/// Without new sound for this long a recording is over.
const PAUSE: Duration = Duration::from_secs(1);
/// So long after the beginning of its two minutes WSPR is read: every signal is over by then, also a late one.
const WSPR_READ: f64 = 117.0;

/// Samples in a row of the waterfall. That is as long as a tone of FT8, so that every tone stands in one row.
const ROW: usize = 1920;
/// How long a row of the waterfall of a [`SlotChannel`] is.
pub const SLOT_ROW: Duration = Duration::from_millis(160);
/// Rows kept for an interface that is slow to fetch them.
const ROWS: usize = 400;

/// Reading goes on if the channel moves by no more than this, in Hz.
pub(crate) const SLOT_DRIFT: f64 = 20.0;

/// Where FT8 or FT4 is read.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotChannel {
    /// The frequency of the receiver in USB, in Hz. The tones lie up to 4 kHz above it.
    pub frequency: f64,
    pub protocol: Protocol,
    /// The own callsign, or nothing. Messages for it are read a little better.
    pub own: String,
    /// WSPR is read instead, in turns of two minutes. The protocol then says nothing.
    pub wspr: bool,
}

impl SlotChannel {
    /// Seconds from one turn to the next.
    pub fn slot(&self) -> f64 {
        match self.wspr {
            true => wspr::SLOT,
            false => self.protocol.slot(),
        }
    }

    /// Seconds that a signal takes, and how long after the beginning of the turn it begins.
    fn length(&self) -> (f64, f64) {
        match self.wspr {
            true => (wspr::length(), wspr::START),
            false => (self.protocol.length(), START),
        }
    }
}

/// What was read in one slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// Counts the slots of this radio.
    pub number: u64,
    /// When it began.
    pub start: SystemTime,
    pub protocol: Protocol,
    /// Of the channel in Hz.
    pub frequency: f64,
    pub decodes: Vec<Decode>,
    /// What was read of WSPR, if that is read.
    pub reports: Vec<wspr::Decode>,
}

fn filter() -> DecimatingFir<f32> {
    let taps = lowpass_taps(AUDIO_RATE as f32, 5_000.0, 1_500.0);
    DecimatingFir::new(taps, (AUDIO_RATE / RATE) as usize)
}

/// The spectrum of the sound, fine enough to see every signal.
pub(crate) struct Rows {
    filter: DecimatingFir<f32>,
    spectrum: Spectrum,
    slow: Vec<f32>,
    parts: Vec<Complex32>,
}

impl Rows {
    pub fn new() -> Self {
        let rate = 1.0 / SLOT_ROW.as_secs_f32();
        Self {
            filter: filter(),
            spectrum: Spectrum::new(RATE, ROW, rate, Window::Hann),
            slow: Vec::new(),
            parts: Vec::new(),
        }
    }

    /// Takes sound of a channel at [`AUDIO_RATE`].
    pub fn push(&mut self, sound: &[f32], frequency: f64, rows: &Mutex<VecDeque<SpectrumFrame>>) {
        self.slow.clear();
        self.filter.process(sound, &mut self.slow);
        self.parts.clear();
        let parts = self.slow.iter().map(|x| Complex32::new(*x, 0.0));
        self.parts.extend(parts);
        let width = TONES.1;
        let count = (width * ROW as f64 / f64::from(RATE)).round() as usize;
        self.spectrum.process(&self.parts, |levels| {
            let mut rows = lock(rows);
            if rows.len() == ROWS {
                rows.pop_front();
            }
            rows.push_back(SpectrumFrame {
                center: frequency + width / 2.0,
                sample_rate: width as u32,
                // The lower half is the mirror of the upper one.
                levels: levels[ROW / 2..ROW / 2 + count].to_vec(),
            });
        });
    }
}

pub(crate) enum Order {
    /// Sound at [`AUDIO_RATE`] and when it came. `true` for a recording.
    Sound(Vec<f32>, SystemTime, bool),
    /// What follows is from this channel.
    Channel(SlotChannel),
}

/// Runs until dropped.
pub(crate) struct Slots {
    orders: SyncSender<Order>,
}

impl Slots {
    pub fn start(shared: Arc<Mutex<VecDeque<Slot>>>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("sdr-slots".into())
            .spawn(move || run(&inbox, &shared))
            .expect("thread");
        Self { orders }
    }

    pub fn give(&self, order: Order) {
        match order {
            // A gap in a slot is better than a gap in the sound.
            Order::Sound(..) => _ = self.orders.try_send(order),
            _ => _ = self.orders.send(order),
        }
    }
}

/// Reads the slots in sound that somebody else has received.
pub struct SlotReader {
    slots: Slots,
    found: Arc<Mutex<VecDeque<Slot>>>,
}

impl SlotReader {
    pub fn new(channel: SlotChannel) -> Self {
        let found = Arc::default();
        let slots = Slots::start(Arc::clone(&found));
        slots.give(Order::Channel(channel));
        Self { slots, found }
    }

    /// Takes sound of the channel at [`AUDIO_RATE`] that has just come. Some is left out if it comes faster than it can be read.
    pub fn push(&self, sound: Vec<f32>, now: SystemTime) {
        self.slots.give(Order::Sound(sound, now, false));
    }

    /// What was read since the last time.
    pub fn take(&self) -> Vec<Slot> {
        lock(&self.found).drain(..).collect()
    }
}

/// The right time, if the clock is so many millionths of a second slow.
pub(crate) fn corrected(time: SystemTime, slow: i64) -> SystemTime {
    let apart = Duration::from_micros(slow.unsigned_abs());
    let moved = match slow >= 0 {
        true => time.checked_add(apart),
        false => time.checked_sub(apart),
    };
    moved.unwrap_or(time)
}

fn seconds(time: SystemTime) -> f64 {
    let since = time.duration_since(UNIX_EPOCH);
    since.map_or(0.0, |d| d.as_secs_f64())
}

fn run(inbox: &Receiver<Order>, shared: &Mutex<VecDeque<Slot>>) {
    let mut reader = None;
    let mut number = 0;
    loop {
        let found = match inbox.recv_timeout(PAUSE) {
            Ok(Order::Channel(channel)) => {
                reader = Some(Reader::new(channel));
                continue;
            }
            Ok(Order::Sound(sound, time, is_recording)) => match &mut reader {
                Some(reader) => reader.push(&sound, seconds(time), is_recording),
                None => continue,
            },
            Err(RecvTimeoutError::Timeout) => match &mut reader {
                Some(reader) => reader.rest(),
                None => continue,
            },
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let Some((reader, (start, decodes))) = reader.as_mut().zip(found) else {
            continue;
        };
        let reports = std::mem::take(&mut reader.reports);
        number += 1;
        let mut queue = lock(shared);
        if queue.len() == KEPT {
            queue.pop_front();
        }
        queue.push_back(Slot {
            number,
            start: UNIX_EPOCH + Duration::from_secs_f64(start.max(0.0)),
            protocol: reader.channel.protocol,
            frequency: reader.channel.frequency,
            decodes,
            reports,
        });
    }
}

/// When a slot began, in seconds, and what was said in it.
type Found = (f64, Vec<Decode>);

struct Reader {
    channel: SlotChannel,
    decoder: Decoder,
    filter: DecimatingFir<f32>,
    /// The newest sound at [`RATE`].
    sound: Vec<f32>,
    /// When it ends, in seconds.
    end: f64,
    /// The least that a block was late, and since when that is watched.
    late: (f64, f64),
    /// The beginning of the next slot.
    next: Option<f64>,
    is_recording: bool,
    /// In a recording: whether the slots are known, and how many were empty in a row.
    is_known: bool,
    empty: u32,
    /// What was read of WSPR in the turn that was given back last.
    reports: Vec<wspr::Decode>,
}

impl Reader {
    fn new(channel: SlotChannel) -> Self {
        let mut decoder = Decoder::new(channel.protocol);
        decoder.expect(&channel.own);
        Self {
            channel,
            decoder,
            filter: filter(),
            sound: Vec::new(),
            end: 0.0,
            late: (f64::INFINITY, 0.0),
            next: None,
            is_recording: false,
            is_known: false,
            empty: 0,
            reports: Vec::new(),
        }
    }

    /// Takes new sound, and gives back a slot that is complete.
    fn push(&mut self, sound: &[f32], now: f64, is_recording: bool) -> Option<Found> {
        if is_recording != self.is_recording {
            self.sound.clear();
            self.is_recording = is_recording;
            self.is_known = false;
        }
        // The clock was set back or corrected, so what was heard before has another time.
        if !is_recording && now < self.end - JUMP {
            self.sound.clear();
        }
        if self.sound.is_empty() {
            self.end = now - sound.len() as f64 / f64::from(AUDIO_RATE);
            self.late = (f64::INFINITY, now);
            self.next = None;
        }
        let before = self.sound.len();
        self.filter.process(sound, &mut self.sound);
        self.end += (self.sound.len() - before) as f64 / f64::from(RATE);
        if !is_recording {
            self.keep_time(now);
        }
        let slot = self.channel.slot();
        let begin = self.end - self.sound.len() as f64 / f64::from(RATE);
        let next = *self.next.get_or_insert_with(|| match is_recording {
            true => begin + LEAD,
            false => (begin / slot).floor() * slot,
        });
        let found = (self.end >= next + self.needed()).then(|| self.read(next));
        self.forget();
        found.flatten()
    }

    /// Seconds after the beginning of a slot until it is read.
    fn needed(&self) -> f64 {
        let slot = self.channel.slot();
        match self.is_recording && !self.is_known {
            // As much as is needed for the signals that begin before the next step of the search.
            true => {
                let (length, start) = self.channel.length();
                STRIDE + length - LEAD + start
            }
            false if self.channel.wspr => WSPR_READ,
            false => slot - EARLY,
        }
    }

    /// The end of a recording is read although the slot is not complete.
    fn rest(&mut self) -> Option<Found> {
        let next = self.next.filter(|_| self.is_recording)?;
        let found = (self.end - next >= self.channel.length().0).then(|| self.read(next));
        self.sound.clear();
        self.is_known = false;
        found.flatten()
    }

    /// Networks bring blocks late and then several at once. If all are late, there was a gap, or a clock is slow.
    fn keep_time(&mut self, now: f64) {
        let late = now - self.end;
        if late < 0.0 {
            self.end = now;
            self.late = (0.0, now);
            return;
        }
        self.late.0 = self.late.0.min(late);
        if now - self.late.1 < WATCH {
            return;
        }
        let missing = self.late.0;
        self.late = (f64::INFINITY, now);
        if missing > LATE {
            let longest = 2.0 * self.channel.slot();
            let gap = missing.min(longest) * f64::from(RATE);
            self.sound.resize(self.sound.len() + gap as usize, 0.0);
            self.end += missing;
            // After a long pause, as when the computer slept, it begins again.
            if missing > longest {
                self.sound.clear();
            }
        }
    }

    fn read(&mut self, start: f64) -> Option<Found> {
        let slot = self.channel.slot();
        let rate = f64::from(RATE);
        let begin = self.end - self.sound.len() as f64 / rate;
        let from = ((start - LEAD - begin) * rate).round();
        // What was not received yet at the beginning is silence.
        let silence = (-from).clamp(0.0, 2.0 * slot * rate) as usize;
        let from = (from.max(0.0) as usize).min(self.sound.len());
        let length = ((LEAD + self.needed()) * rate) as usize;
        let part = &self.sound[from..];
        let part = &part[..part.len().min(length.saturating_sub(silence))];
        let is_enough = part.len() as f64 >= LEAST * slot * rate;
        self.next = Some(start + slot);
        if !is_enough {
            return None;
        }
        let mut sound = vec![0.0; silence];
        sound.extend_from_slice(part);
        let (mut decodes, mut reports) = match self.channel.wspr {
            true => (Vec::new(), wspr::decode(&sound, LEAD)),
            false => (self.decoder.decode(&sound, LEAD), Vec::new()),
        };
        if !self.is_recording {
            self.reports = reports;
            return Some((start, decodes));
        }
        if decodes.is_empty() && reports.is_empty() {
            self.empty += 1;
            if self.empty > EMPTY {
                self.is_known = false;
            }
            if !self.is_known {
                self.next = Some(start + STRIDE);
            }
            return None;
        }
        self.empty = 0;
        // Most stations are on time, so the middle one tells where the slot begins.
        let mut late: Vec<f32> = decodes.iter().map(|d| d.late).collect();
        late.extend(reports.iter().map(|r| r.late));
        late.sort_by(f32::total_cmp);
        let late = late[late.len() / 2];
        if !self.is_known {
            decodes.iter_mut().for_each(|d| d.late -= late);
            reports.iter_mut().for_each(|r| r.late -= late);
            self.reports = reports;
            self.is_known = true;
            self.next = Some(start + f64::from(late) + slot);
            return Some((start + f64::from(late), decodes));
        }
        self.reports = reports;
        Some((start, decodes))
    }

    fn forget(&mut self) {
        let begin = self.next.unwrap_or(self.end) - 2.0 * LEAD;
        let keep = ((self.end - begin).max(LEAD) * f64::from(RATE)) as usize;
        if self.sound.len() > keep + RATE as usize {
            self.sound.drain(..self.sound.len() - keep);
        }
    }
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::ft8::{Message, sound};

    use super::*;

    const BLOCK: usize = 960;
    /// A minute begins here, in seconds.
    const MINUTE: f64 = 1_800_000_000.0;

    fn channel(protocol: Protocol) -> SlotChannel {
        SlotChannel {
            frequency: 14_074_000.0,
            protocol,
            own: "Q1ABC".into(),
            wspr: false,
        }
    }

    #[test]
    fn shows_every_tone_where_it_is() {
        let rows = Mutex::default();
        let tone =
            |i: usize| (i as f64 * 1_500.0 / f64::from(AUDIO_RATE) * std::f64::consts::TAU).sin();
        let sound: Vec<f32> = (0..AUDIO_RATE as usize).map(|i| tone(i) as f32).collect();
        let mut waterfall = Rows::new();
        for block in sound.chunks(BLOCK) {
            waterfall.push(block, 14_074_000.0, &rows);
        }
        let rows = lock(&rows);
        assert_eq!(rows.len(), 6);
        let row = &rows[3];
        let low = row.center - f64::from(row.sample_rate) / 2.0;
        assert_eq!(low, 14_074_000.0);
        let strongest =
            (0..row.levels.len()).max_by(|a, b| row.levels[*a].total_cmp(&row.levels[*b]));
        let bin = f64::from(row.sample_rate) / row.levels.len() as f64;
        assert_eq!(strongest.unwrap() as f64 * bin, 1_500.0);
    }

    #[test]
    fn reads_what_somebody_else_has_received() {
        let reader = SlotReader::new(channel(Protocol::Ft4));
        let sound = band(Protocol::Ft4, 9.0, &[(0, "CQ Q1ABC JO62")]);
        for (i, block) in sound.chunks(BLOCK).enumerate() {
            let time = MINUTE + ((i + 1) * BLOCK) as f64 / f64::from(AUDIO_RATE);
            let time = UNIX_EPOCH + Duration::from_secs_f64(time);
            reader.push(block.to_vec(), time);
        }
        let start = std::time::Instant::now();
        let slots = loop {
            let slots = reader.take();
            if !slots.is_empty() {
                break slots;
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "nothing was read"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(slots[0].decodes[0].message.to_string(), "CQ Q1ABC JO62");
        assert_eq!(seconds(slots[0].start), MINUTE);
    }

    /// The sound of a band from the beginning of a minute, with one message in each slot of the list.
    fn band(protocol: Protocol, seconds: f64, messages: &[(usize, &str)]) -> Vec<f32> {
        let rate = f64::from(AUDIO_RATE);
        let mut state = 1_u32;
        let mut band: Vec<f32> = (0..(seconds * rate) as usize)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / (1 << 24) as f32 * 0.02 - 0.01
            })
            .collect();
        for (slot, text) in messages {
            let message = Message::parse(text).unwrap();
            let start = ((*slot as f64 * protocol.slot() + START) * rate) as usize;
            let sound = sound(protocol, &message, 1_200.0, AUDIO_RATE).unwrap();
            for (to, x) in band[start..].iter_mut().zip(sound) {
                *to += x * 0.02;
            }
        }
        band
    }

    /// Gives it the sound from this moment of the minute on. Each block comes this much late.
    fn listen(
        reader: &mut Reader,
        band: &[f32],
        from: f64,
        late: impl Fn(usize) -> f64,
        is_recording: bool,
    ) -> Vec<(f64, Vec<String>)> {
        let first = (from * f64::from(AUDIO_RATE)) as usize;
        let mut slots = Vec::new();
        for (i, block) in band[first..].chunks(BLOCK).enumerate() {
            let end = from + ((i + 1) * BLOCK) as f64 / f64::from(AUDIO_RATE);
            let late = late(i);
            if late.is_finite() {
                slots.extend(reader.push(block, MINUTE + end + late, is_recording));
            }
        }
        if is_recording {
            slots.extend(reader.rest());
        }
        let texts = |found: Found| {
            let texts = found.1.iter().map(|d| d.message.to_string());
            (found.0 - MINUTE, texts.collect())
        };
        slots.into_iter().map(texts).collect()
    }

    fn slot(start: f64, text: &str) -> (f64, Vec<String>) {
        (start, vec![text.into()])
    }

    #[test]
    fn wspr_is_read_in_turns_of_two_minutes() {
        let rate = f64::from(AUDIO_RATE);
        let report = wspr::Report::new("Q1ABC", "IO91", 37);
        let mut state = 1_u32;
        let mut band: Vec<f32> = (0..(250.0 * rate) as usize)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / (1 << 24) as f32 * 0.02 - 0.01
            })
            .collect();
        // It is in the second turn only.
        let start = ((wspr::SLOT + wspr::START) * rate) as usize;
        let sound = wspr::sound(&report, 1_480.0, AUDIO_RATE).unwrap();
        for (to, x) in band[start..].iter_mut().zip(sound) {
            *to += x * 0.01;
        }
        let mut reader = Reader::new(SlotChannel {
            frequency: 14_095_600.0,
            protocol: Protocol::Ft8,
            own: String::new(),
            wspr: true,
        });
        let mut turns = Vec::new();
        for (i, block) in band.chunks(BLOCK).enumerate() {
            let end = ((i + 1) * BLOCK) as f64 / rate;
            if let Some((start, _)) = reader.push(block, MINUTE + end, false) {
                let reports: Vec<_> = reader
                    .reports
                    .iter()
                    .map(|r| r.report.to_string())
                    .collect();
                turns.push((start - MINUTE, reports));
            }
        }
        assert_eq!(
            turns,
            [(0.0, vec![]), (120.0, vec!["Q1ABC IO91 37".to_string()])]
        );
    }

    #[test]
    fn slots_follow_the_clock() {
        for protocol in Protocol::ALL {
            let length = protocol.slot();
            let messages = [(1, "CQ Q2XYZ JO62"), (3, "Q2XYZ Q1ABC -10")];
            let band = band(protocol, 4.0 * length, &messages);
            // Blocks come in bursts, as from a network.
            let late = |i: usize| 0.05 + (i % 10) as f64 * 0.03;
            let mut reader = Reader::new(channel(protocol));
            let slots = listen(&mut reader, &band, length * 0.8, late, false);
            let expected = [
                slot(length, messages[0].1),
                (2.0 * length, vec![]),
                slot(3.0 * length, messages[1].1),
            ];
            assert_eq!(slots, expected);
        }
    }

    /// The clock is 2.3 seconds slow, and says so.
    #[test]
    fn slots_follow_the_corrected_clock() {
        let length = Protocol::Ft8.slot();
        let band = band(Protocol::Ft8, 2.0 * length, &[(1, "CQ Q2XYZ JO62")]);
        let shift = |by: i64| {
            let time = UNIX_EPOCH + Duration::from_secs_f64(MINUTE);
            seconds(corrected(time, by)) - MINUTE
        };
        assert!((shift(2_300_000) - 2.3).abs() < 1e-3 && (shift(-500_000) + 0.5).abs() < 1e-3);
        let late = |by: i64| {
            let mut reader = Reader::new(channel(Protocol::Ft8));
            let late = |_| -2.3 + shift(by);
            let slots = listen(&mut reader, &band, 0.5 * length, late, false);
            slots.last().cloned()
        };
        assert_eq!(late(2_300_000), Some(slot(length, "CQ Q2XYZ JO62")));
        // Without the correction the slot is cut in the wrong place.
        assert_ne!(late(0), Some(slot(length, "CQ Q2XYZ JO62")));
    }

    /// It is corrected while slots are read, which must not read one twice or invent a gap.
    #[test]
    fn a_correction_begins_with_a_fresh_slot() {
        let length = Protocol::Ft4.slot();
        let band = band(Protocol::Ft4, 5.0 * length, &[(3, "CQ Q2XYZ JO62")]);
        let mut reader = Reader::new(channel(Protocol::Ft4));
        let late = |i: usize| if i < 700 { 1.4 } else { 0.0 };
        let slots = listen(&mut reader, &band, 0.0, late, false);
        let read: Vec<_> = slots.iter().filter(|s| !s.1.is_empty()).collect();
        assert_eq!(read, [&slot(3.0 * length, "CQ Q2XYZ JO62")]);
    }

    #[test]
    fn a_gap_does_not_move_the_slots() {
        let band = band(Protocol::Ft4, 30.0, &[(3, "CQ Q2XYZ JO62")]);
        let missing = |i: usize| {
            if (400..600).contains(&i) {
                f64::NAN
            } else {
                0.0
            }
        };
        let mut reader = Reader::new(channel(Protocol::Ft4));
        let slots = listen(&mut reader, &band, 0.0, missing, false);
        assert_eq!(slots.last(), Some(&slot(22.5, "CQ Q2XYZ JO62")));
    }

    #[test]
    fn finds_the_slots_of_a_recording() {
        for protocol in Protocol::ALL {
            let length = protocol.slot();
            let messages = [(1, "CQ Q2XYZ JO62"), (2, "Q2XYZ Q1ABC -10")];
            let band = band(protocol, 3.0 * length, &messages);
            let mut reader = Reader::new(channel(protocol));
            let slots = listen(&mut reader, &band, 4.0, |_| 1.0, true);
            assert_eq!(slots.len(), 2, "{slots:?}");
            for (found, (slot, text)) in slots.iter().zip(messages) {
                let start = slot as f64 * length + 1.0;
                assert!((found.0 - start).abs() < 0.1, "{slots:?}");
                assert_eq!(found.1, [text]);
            }
        }
    }

    #[test]
    fn the_thread_hands_the_slots_out() {
        let shared = Arc::default();
        let slots = Slots::start(Arc::clone(&shared));
        // Without a channel nothing is read.
        slots.give(Order::Sound(vec![0.0; BLOCK], SystemTime::now(), false));
        slots.give(Order::Channel(channel(Protocol::Ft4)));
        let band = band(Protocol::Ft4, 8.0, &[(0, "CQ Q2XYZ JO62")]);
        for (i, block) in band.chunks(BLOCK).enumerate() {
            let time = MINUTE + ((i + 1) * BLOCK) as f64 / f64::from(AUDIO_RATE);
            let time = UNIX_EPOCH + Duration::from_secs_f64(time);
            slots.give(Order::Sound(block.to_vec(), time, false));
        }
        let limit = std::time::Instant::now() + Duration::from_secs(60);
        while lock(&shared).is_empty() {
            assert!(std::time::Instant::now() < limit, "nothing was read");
            std::thread::sleep(Duration::from_millis(20));
        }
        let slot = lock(&shared)[0].clone();
        assert_eq!((slot.number, slot.frequency), (1, 14_074_000.0));
        assert_eq!(seconds(slot.start), MINUTE);
        assert_eq!(slot.decodes[0].message.to_string(), "CQ Q2XYZ JO62");
    }
}
