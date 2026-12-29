// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-4X, FT-4V, FT-65 and FT-25, which are programmed with the cable SCU-35.
//!
//! The cable has one wire for both directions, so everything that is said comes back before the answer. A channel is
//! spread over several lists: its row, its name, the frequency it sends on, and one bit each for whether it is there and
//! whether the radio stops at it when it scans. The whole memory is written, as its maker does it.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::settings::{SWITCH, setting};

const NUMBERS: Range<usize> = 1..201;
const ROWS: usize = 0x0010;
const ROW: usize = 16;
/// One bit for each channel: whether it is there, and whether the radio stops at it when it scans.
const USED: usize = 0x0e50;
const SCANNED: usize = 0x0e70;
const NAMES: usize = 0x1000;
const NAME: usize = 8;
/// The frequency to send on, which counts only where the row says so.
const SENDS: usize = 0x1700;
const SETTINGS: usize = 0x2000;
/// The first row is never written. Its last byte keeps which kind of radio answered.
const KIND: usize = 15;
/// Radios of this kind count the distance in the smaller steps.
const FINE: u8 = 3;

const POWER: usize = 0;
const RECEIVE: Range<usize> = 1..5;
const SEND_TONE: usize = 5;
const RECEIVE_TONE: usize = 6;
const SEND_CODE: usize = 7;
const RECEIVE_CODE: usize = 8;
const WAY: usize = 9;
const DISTANCE: Range<usize> = 10..12;
const WIDTH: usize = 12;
const SQUELCH: usize = 14;
const NARROW: u8 = 1;
const POWERS: [Power; 3] = [Power::Low, Power::Middle, Power::High];

/// How the frequency to send on is found.
const ABOVE: u8 = 0;
const BELOW: u8 = 2;
const SAME: u8 = 4;
const BY_ITSELF: u8 = 5;
const WRITTEN: u8 = 6;

/// Which tones count.
const NO_TONE: u8 = 0;
const HEARS_TONE: u8 = 1;
const SENDS_TONE: u8 = 2;
const BOTH_TONES: u8 = 3;
const CODES: u8 = 5;

/// A row as the radio makes it: 100 Hz and the code 023, both not used.
const FRESH: [u8; ROW] = [0, 0, 0, 0, 0, 13, 13, 1, 1, SAME, 0, 0, 0, 0, 0, 0];
/// So far away that it leads out of every band, which keeps a channel from sending.
const AWAY: u32 = 99_950_000;

const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz*+-/@";

const RADIO: (u32, u32) = (65_000_000, 108_000_000);
const VHF: (u32, u32) = (136_000_000, 174_000_000);
const UHF: (u32, u32) = (400_000_000, 480_000_000);

/// Where the repeaters are in America and in Europe, and whether they are sent to above.
const AMERICA: &[(Range<u32>, bool)] = &[
    (145_100_000..145_495_000, false),
    (146_000_000..146_395_000, true),
    (146_600_000..146_995_000, false),
    (147_000_000..147_395_000, true),
    (147_600_000..147_995_000, false),
];
const EUROPE: &[(Range<u32>, bool)] = &[
    (145_600_000..145_800_000, false),
    (438_200_000..439_425_000, false),
];

pub(crate) struct Rows {
    /// Hz in one step of the distance to the frequency it sends on.
    step: u32,
    repeaters: &'static [(Range<u32>, bool)],
    /// Where it sends.
    sends: &'static [(u32, u32)],
    /// Whether a channel is kept from sending by a distance that leads out of these.
    leaves: bool,
}

const fn rows(
    step: u32,
    repeaters: &'static [(Range<u32>, bool)],
    both: bool,
    leaves: bool,
) -> Rows {
    Rows {
        step,
        repeaters,
        sends: if both { &[VHF, UHF] } else { &[VHF] },
        leaves,
    }
}

pub(crate) const FT4XR: Facts = Facts {
    maker: "Yaesu",
    model: "FT-4XR",
    numbers: NUMBERS,
    letters: 6,
    bands: &[RADIO, VHF, UHF],
    is_coarse: true,
    has_power: true,
    can_only_listen: false,
    counts_tones: true,
    size: 0x2150,
    read: &[0x0000..0x2150],
    own: &[0x0000..0x0010],
    settings: &[
        setting(
            "Battery saver",
            SETTINGS + 3,
            &["Off", "200 ms", "300 ms", "500 ms", "1 s", "2 s"],
        ),
        setting("Sends when you speak", SETTINGS + 0x23, SWITCH),
    ],
    baud: 9600,
    piece: ROW,
    block: ROW,
    layout: &rows(25_000, AMERICA, true, false),
    speech: Speech::Echoed(b"IFT-35R"),
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const FT4XE: Facts = Facts {
    model: "FT-4XE",
    layout: &rows(25_000, EUROPE, true, false),
    ..FT4XR
};

pub(crate) const FT4VR: Facts = Facts {
    model: "FT-4VR",
    bands: &[RADIO, VHF],
    layout: &rows(25_000, AMERICA, false, false),
    speech: Speech::Echoed(b"IFT-15R"),
    ..FT4XR
};

pub(crate) const FT65R: Facts = Facts {
    model: "FT-65R",
    letters: 8,
    can_only_listen: true,
    layout: &rows(50_000, AMERICA, true, true),
    speech: Speech::Echoed(b"IH-420"),
    ..FT4XR
};

pub(crate) const FT65E: Facts = Facts {
    model: "FT-65E",
    can_only_listen: false,
    layout: &rows(50_000, EUROPE, true, false),
    ..FT65R
};

pub(crate) const FT25R: Facts = Facts {
    model: "FT-25R",
    bands: &[RADIO, VHF],
    can_only_listen: false,
    layout: &rows(50_000, AMERICA, false, false),
    speech: Speech::Echoed(b"IFT-25R"),
    ..FT65R
};

/// Two digits in each byte, the first ones first, in steps of 10 Hz.
fn frequency(bytes: &[u8]) -> Option<u32> {
    read_frequency(&[bytes[3], bytes[2], bytes[1], bytes[0]])
}

fn frequency_bytes(frequency: u32) -> [u8; 4] {
    let mut bytes = write_frequency(frequency);
    bytes.reverse();
    bytes
}

/// How the radio counts a tone or a code. 0 is none.
fn count(tone: Tone) -> u8 {
    match tone {
        Tone::None | Tone::Dcs(_, true) => 0,
        _ => tone.place().map_or(0, |(_, place)| place + 1),
    }
}

fn tone(count: u8) -> Tone {
    count.checked_sub(1).map_or(Tone::None, |c| Tone::at(1, c))
}

fn code(count: u8) -> Tone {
    count.checked_sub(1).map_or(Tone::None, |c| Tone::at(2, c))
}

impl Rows {
    fn row(number: usize) -> usize {
        ROWS + (number - NUMBERS.start) * ROW
    }

    fn name(number: usize) -> Range<usize> {
        let start = NAMES + (number - NUMBERS.start) * NAME;
        start..start + NAME
    }

    fn send(number: usize) -> Range<usize> {
        let start = SENDS + (number - NUMBERS.start) * 4;
        start..start + 4
    }

    fn bit(start: usize, number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (start + place / 8, 1 << (place % 8))
    }

    fn is(memory: &[u8], start: usize, number: usize) -> bool {
        let (at, bit) = Self::bit(start, number);
        memory[at] & bit != 0
    }

    fn set(memory: &mut [u8], start: usize, number: usize, value: bool) {
        let (at, bit) = Self::bit(start, number);
        memory[at] = memory[at] & !bit | if value { bit } else { 0 };
    }

    fn step(&self, memory: &[u8]) -> u32 {
        match memory[KIND] {
            FINE => 25_000,
            _ => self.step,
        }
    }

    fn can_send(&self, frequency: u32) -> bool {
        self.sends
            .iter()
            .any(|band| (band.0..=band.1).contains(&frequency))
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Self::row(number);
        vec![row..row + ROW, Self::name(number), Self::send(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![Self::bit(USED, number), Self::bit(SCANNED, number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !Self::is(memory, USED, number) {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = frequency(&row[RECEIVE])?;
        let distance = u16::from_le_bytes([row[DISTANCE.start], row[DISTANCE.start + 1]]);
        let distance = u32::from(distance) * self.step(memory);
        let way = row[WAY] & 7;
        let is_above = match way {
            ABOVE => Some(true),
            BELOW => Some(false),
            BY_ITSELF => {
                let mut repeaters = self.repeaters.iter();
                repeaters.find(|r| r.0.contains(&receive)).map(|r| r.1)
            }
            _ => None,
        };
        let send = match (way, is_above) {
            (WRITTEN, _) => Some(frequency(&memory[Self::send(number)]).unwrap_or(receive)),
            (_, Some(true)) => receive.checked_add(distance),
            (_, Some(false)) => receive.checked_sub(distance),
            _ => Some(receive),
        };
        let (send_tone, receive_tone) = match row[SQUELCH] {
            HEARS_TONE => (Tone::None, tone(row[RECEIVE_TONE])),
            SENDS_TONE => (tone(row[SEND_TONE]), Tone::None),
            BOTH_TONES => (tone(row[SEND_TONE]), tone(row[RECEIVE_TONE])),
            CODES => (code(row[SEND_CODE]), code(row[RECEIVE_CODE])),
            _ => (Tone::None, Tone::None),
        };
        let letters = memory[Self::name(number)].iter().take_while(|b| **b != 0);
        // The radio fills a name that was made on it with this.
        let letters = letters.map(|b| if *b == 0x7f { b' ' } else { *b });
        let name: String = letters
            .filter(|b| (32..127).contains(b))
            .map(char::from)
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|s| !self.leaves || self.can_send(*s) || !self.can_send(receive)),
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[POWER]).min(2)],
            wide: row[WIDTH] & NARROW == 0,
            scan: Self::is(memory, SCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        Self::set(memory, USED, number, channel.is_some());
        let Some(channel) = channel else {
            Self::set(memory, SCANNED, number, false);
            return;
        };
        Self::set(memory, SCANNED, number, channel.scan);
        let step = self.step(memory);
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let place = Self::row(number);
        if is_new {
            memory[place..place + ROW].copy_from_slice(&FRESH);
        }
        memory[place..][RECEIVE].copy_from_slice(&frequency_bytes(channel.receive));
        if is_new || (channel.send, channel.receive) != (old.send, old.receive) {
            let mut written = channel.receive;
            let near = |way: u8, distance: u32| (way, Some((distance / step) as u16));
            let (way, distance) = match channel.send {
                None if !self.leaves => (SAME, None),
                None if channel.receive < UHF.0 => near(BELOW, AWAY),
                None => near(ABOVE, AWAY),
                Some(send) if send == channel.receive => (SAME, None),
                Some(send) => {
                    let distance = send.abs_diff(channel.receive);
                    let fits = distance.is_multiple_of(step) && distance / step <= 0xffff;
                    // One that leads out of the bands would keep it from sending.
                    match fits && (self.can_send(send) || !self.leaves) {
                        true if send > channel.receive => near(ABOVE, distance),
                        true => near(BELOW, distance),
                        false => {
                            written = send;
                            (WRITTEN, None)
                        }
                    }
                }
            };
            memory[place + WAY] = memory[place + WAY] & !7 | way;
            if let Some(distance) = distance {
                memory[place..][DISTANCE].copy_from_slice(&distance.to_le_bytes());
            }
            memory[Self::send(number)].copy_from_slice(&frequency_bytes(written));
        }
        let row = &mut memory[place..][..ROW];
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
            row[SQUELCH] = match tones {
                (Tone::None, Tone::None) => NO_TONE,
                (send, receive) if is_code(send) || is_code(receive) => {
                    row[SEND_CODE] = if is_code(send) { count(send) } else { 0 };
                    row[RECEIVE_CODE] = if is_code(receive) { count(receive) } else { 0 };
                    CODES
                }
                (send, Tone::None) => {
                    row[SEND_TONE] = count(send);
                    SENDS_TONE
                }
                (Tone::None, receive) => {
                    row[RECEIVE_TONE] = count(receive);
                    HEARS_TONE
                }
                (send, receive) => {
                    row[SEND_TONE] = count(send);
                    row[RECEIVE_TONE] = count(receive);
                    BOTH_TONES
                }
            };
        }
        let power = POWERS.iter().position(|p| *p == channel.power);
        row[POWER] = power.unwrap_or(2) as u8;
        row[WIDTH] = row[WIDTH] & !NARROW | if channel.wide { 0 } else { NARROW };
        if is_new || channel.name != old.name {
            let name = &mut memory[Self::name(number)];
            name.fill(b' ');
            for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
                *to = letter;
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        !Self::is(memory, USED, number)
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
        let is_tone = |tone: Tone| matches!(tone, Tone::Ctcss(_));
        let (send, receive) = (channel.send_tone, channel.receive_tone);
        match (is_code(send) && is_tone(receive)) || (is_tone(send) && is_code(receive)) {
            true => {
                Err("The radio cannot have a tone in one direction and a code in the other".into())
            }
            false => Ok(()),
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

pub(crate) const OPEN: &[u8; 7] = b"PROGRAM";
pub(crate) const OPENED: &[u8; 2] = b"QX";
pub(crate) const WHO: u8 = 2;
pub(crate) const END: &[u8; 3] = b"END";
pub(crate) const YES: u8 = 6;
pub(crate) const READS: u8 = b'R';
pub(crate) const WRITES: u8 = b'W';

const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_secs(1);
const REST: Duration = Duration::from_millis(300);
/// What it says about itself is not longer.
const LONGEST: usize = 64;
pub(crate) const NO_ECHO: &str =
    "Nothing comes back from the cable. Is it the one for this radio, and is it plugged in?";

pub(crate) fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, b| sum.wrapping_add(*b))
}

pub(crate) struct Talk {
    /// How what it says about itself must begin.
    name: &'static [u8],
    is_open: bool,
    /// Whether it was read or written since it was opened.
    does: Option<u8>,
    kind: u8,
}

impl Talk {
    pub(crate) fn new(name: &'static [u8]) -> Self {
        Self {
            name,
            is_open: false,
            does: None,
            kind: 0,
        }
    }

    /// Says something and takes what the cable gives back. `false` if the radio stays silent.
    fn say(port: &mut Port, words: &[u8]) -> Result<(), String> {
        port.send(words)?;
        match port.bytes(words.len(), PATIENCE)? {
            Some(echo) if echo == words => Ok(()),
            Some(_) => Err("The cable gives back something else than was sent. Push the plug in until it clicks".into()),
            None => Err(NO_ECHO.into()),
        }
    }

    /// The answer of so many bytes and its yes behind them. `None` if they do not come.
    fn ask(port: &mut Port, words: &[u8], count: usize) -> Result<Option<Vec<u8>>, String> {
        Self::say(port, words)?;
        let Some(mut answer) = port.bytes(count + 1, PATIENCE)? else {
            return Ok(None);
        };
        Ok((answer.pop() == Some(YES)).then_some(answer))
    }

    fn open(&mut self, port: &mut Port) -> Result<bool, String> {
        for round in 0..2 {
            for attempt in 0..TRIES {
                if round + attempt > 0 {
                    port.rest(REST);
                }
                port.clear()?;
                if Self::ask(port, OPEN, OPENED.len())?.as_deref() == Some(OPENED) {
                    return Ok(true);
                }
            }
            // It may still be open from the last time.
            port.clear()?;
            Self::ask(port, END, 0)?;
        }
        Ok(false)
    }

    fn close(&mut self, port: &mut Port) -> Result<(), String> {
        self.does = None;
        if std::mem::take(&mut self.is_open) {
            Self::ask(port, END, 0)?;
        }
        Ok(())
    }

    /// Reading and writing do not go together. It is closed and opened in between.
    fn turn(&mut self, port: &mut Port, to: u8) -> Result<(), String> {
        if self.does.is_some_and(|does| does != to) || !self.is_open {
            self.greet(port)?;
        }
        self.does = Some(to);
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.close(port)?;
        if !self.open(port)? {
            return Err(SILENT.into());
        }
        Self::say(port, &[WHO])?;
        let mut name = Vec::new();
        loop {
            match port.byte(PATIENCE)? {
                Some(YES) => break,
                Some(byte) if name.len() < LONGEST => name.push(byte),
                _ => return Err(SILENT.into()),
            }
        }
        let known = name.split(|b| *b == 0).next().unwrap_or_default();
        if known != self.name {
            Self::ask(port, END, 0)?;
            let known = String::from_utf8_lossy(known);
            return Err(format!(
                "This radio says that it is \"{}\". Choose its kind and read it again. Nothing was written",
                known.trim_start_matches('I')
            ));
        }
        self.kind = name.last().copied().unwrap_or_default();
        self.is_open = true;
        Ok(name)
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.turn(port, READS)?;
        let [high, low] = (address as u16).to_be_bytes();
        let ask = [READS, high, low, count as u8];
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(REST);
                port.clear()?;
            }
            // Its answer begins like the command to write the same.
            let Some(answer) = Self::ask(port, &ask, 4 + count + 1)? else {
                continue;
            };
            let (body, check) = answer.split_at(4 + count);
            if body[0] != WRITES || body[1..4] != ask[1..] || sum(&body[1..]) != check[0] {
                continue;
            }
            let mut piece = body[4..].to_vec();
            if address == 0 && self.kind == FINE && piece.len() > KIND {
                piece[KIND] = FINE;
            }
            return Ok(piece);
        }
        Err(format!("The radio went silent at {address:04X}"))
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        self.turn(port, WRITES)?;
        let [high, low] = (address as u16).to_be_bytes();
        let body = [&[high, low, row.len() as u8], row].concat();
        let words = [&[WRITES], &body[..], &[sum(&body), YES]].concat();
        match Self::ask(port, &words, 0)? {
            Some(_) => Ok(()),
            None => Err(format!(
                "The radio did not take what was written at {address:04X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.close(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_names_and_bits() {
        let layout = rows(50_000, AMERICA, true, true);
        let mut memory = vec![0xff; 0x2150];
        memory[USED..USED + 0x40].fill(0);
        let mut channel = Channel {
            name: "Relay 2".into(),
            receive: 146_940_000,
            send: Some(146_340_000),
            send_tone: Tone::Ctcss(1000),
            power: Power::Middle,
            wide: true,
            scan: true,
            ..Default::default()
        };
        layout.write(&mut memory, 10, Some(&channel));
        let row = [
            1, 0x14, 0x69, 0x40, 0, 13, 13, 1, 1, BELOW, 12, 0, 0, 0, 2, 0,
        ];
        assert_eq!(memory[Rows::row(10)..][..ROW], row);
        assert_eq!(&memory[Rows::name(10)], b"Relay 2 ");
        assert_eq!(memory[Rows::send(10)], [0x14, 0x69, 0x40, 0]);
        assert_eq!((memory[USED + 1], memory[SCANNED + 1]), (2, 2));
        assert_eq!(layout.channel(&memory, 10).as_ref(), Some(&channel));
        // Radios of the later kind count in the smaller steps.
        memory[KIND] = FINE;
        let sends = |memory: &[u8]| layout.channel(memory, 10).and_then(|c| c.send);
        assert_eq!(sends(&memory), Some(146_640_000));
        memory[KIND] = 0xff;
        // A distance that is no step is written as a frequency.
        channel.send = Some(146_327_500);
        channel.send_tone = Tone::Dcs(754, false);
        channel.receive_tone = Tone::Dcs(23, false);
        layout.write(&mut memory, 10, Some(&channel));
        assert_eq!(memory[Rows::row(10) + WAY], WRITTEN);
        assert_eq!(memory[Rows::send(10)], [0x14, 0x63, 0x27, 0x50]);
        assert_eq!(memory[Rows::row(10)..][5..9], [13, 13, 104, 1]);
        assert_eq!(layout.channel(&memory, 10).as_ref(), Some(&channel));
        // It is kept from sending by a distance that leads out of the bands.
        channel.send = None;
        layout.write(&mut memory, 10, Some(&channel));
        assert_eq!(memory[Rows::row(10)..][WAY..12], [BELOW, 0xcf, 7]);
        assert_eq!(layout.channel(&memory, 10).as_ref(), Some(&channel));
        // The radio finds the direction of a repeater by itself.
        memory[Rows::row(10) + WAY] = BY_ITSELF;
        memory[Rows::row(10)..][DISTANCE].copy_from_slice(&[12, 0]);
        assert_eq!(sends(&memory), Some(146_340_000));
        layout.write(&mut memory, 10, None);
        assert_eq!(layout.channel(&memory, 10), None);
        assert!(layout.is_free(&memory, 10));
    }
}
