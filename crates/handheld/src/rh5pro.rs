// SPDX-License-Identifier: MPL-2.0

//! The Baofeng 5RH Pro and the radios with the same program: the UV-5RH Pro, the UV-5RM Pro and the later UV-5RM Plus.
//!
//! The program chooses one byte and mixes everything with it that follows the first word. The radio is told at the start
//! whether it will be read or written, its memory goes in twelve large pieces, and all of them are written, as its maker
//! does it. A channel can only be chosen on the radio if it is in a zone.

use std::ops::Range;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::channel::{CODES, Channel, Power, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::settings::{GRADES, SWITCH, VOICE_LATER, bits, setting};

const NUMBERS: Range<usize> = 1..641;
const START: usize = 0x0080;
const ROW: usize = 48;
const NAME: Range<usize> = 32..48;
/// One bit for each channel: whether its place is empty, and whether the radio passes it when it scans.
const UNUSED: usize = 0x7a20;
const UNSCANNED: usize = 0x81a0;
/// How many zones have channels, and the zones themselves.
const ZONES_USED: usize = 0x7a80;
const ZONES: usize = 0x7a90;
const ZONE: usize = 152;
const ZONE_COUNT: usize = 10;
const IN_ZONE: usize = 64;
const ZONE_NAME: Range<usize> = 136..152;
const NOWHERE: [u8; 2] = [0xff; 2];
const SETTINGS: usize = 0x7980;

const FLAGS: usize = 16;
const SQUELCH: usize = 17;
const MODE: usize = 24;
const AM: u8 = 2;
const WIDE: u8 = 1 << 5;
const POWERS: [Power; 3] = [Power::Low, Power::Middle, Power::High];

pub(crate) const RH5_PRO: Facts = Facts {
    maker: "Baofeng",
    model: "5RH Pro",
    numbers: NUMBERS,
    letters: 16,
    bands: &[
        (108_000_000, 136_000_000),
        (136_000_000, 174_000_000),
        (220_000_000, 260_000_000),
        (350_000_000, 390_000_000),
        (400_000_000, 520_000_000),
    ],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: 0xc000,
    read: &[0x0000..0xc000],
    // Its maker writes everything back, also what the radio says about itself.
    own: &[],
    settings: &[
        setting("Radio squelch", SETTINGS + 13, GRADES),
        setting(
            "Battery saver",
            SETTINGS + 16,
            &["Off", "1:1", "1:2", "1:4"],
        ),
        bits("Sends when you speak", SETTINGS + 32, (7, 1), SWITCH),
        bits("Key beep", SETTINGS + 34, (7, 1), SWITCH),
        bits("Voice of the radio", SETTINGS + 32, (2, 2), VOICE_LATER),
    ],
    baud: 115_200,
    piece: 0x1000,
    block: 0x1000,
    layout: &Rows,
    speech: Speech::Seeded(19_200),
    has_middle: true,
    has_small_letters: true,
    also: &["UV-5RH Pro"],
    name: Named::Nowhere,
    is_fixed: false,
};

/// It listens at the other speed first.
pub(crate) const UV5RM_PRO: Facts = Facts {
    model: "UV-5RM Pro",
    baud: 19_200,
    speech: Speech::Seeded(115_200),
    also: &[],
    ..RH5_PRO
};

/// Airplanes speak in AM, and the radio only listens there.
fn is_air(frequency: u32) -> bool {
    (108_000_000..136_000_000).contains(&frequency)
}

/// A tone in tenths of a Hz or a DCS code, both with one digit in every four bits.
fn tone(bytes: &[u8]) -> Tone {
    let word = u16::from_be_bytes([bytes[0], bytes[1]]);
    let digits = |word: u16| {
        let digits = [12, 8, 4, 0].map(|bit| word >> bit & 15);
        digits
            .into_iter()
            .try_fold(0, |n, d| (d < 10).then_some(n * 10 + d))
    };
    match (word, word & 0x8000 != 0) {
        (0 | 0xffff, _) => Tone::None,
        (_, true) => match digits(word & 0x07ff) {
            Some(code) if CODES.contains(&code) => Tone::Dcs(code, word & 0x4000 != 0),
            _ => Tone::None,
        },
        (_, false) => match digits(word & 0x3fff) {
            Some(tone @ 600..=3000) => Tone::Ctcss(tone),
            _ => Tone::None,
        },
    }
}

fn tone_word(tone: Tone) -> [u8; 2] {
    let digits = |number: u16| {
        let digits = [
            number / 1000,
            number / 100 % 10,
            number / 10 % 10,
            number % 10,
        ];
        digits.into_iter().fold(0, |n, d| n << 4 | d)
    };
    let word = match tone {
        Tone::None => 0,
        Tone::Ctcss(tone) => digits(tone),
        Tone::Dcs(code, is_turned) => digits(code) | 0x8000 | if is_turned { 0x4000 } else { 0 },
    };
    word.to_be_bytes()
}

struct Rows;

impl Rows {
    fn row(number: usize) -> usize {
        START + (number - NUMBERS.start) * ROW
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

    /// The places of a zone for its channels.
    fn slots(zone: usize) -> impl Iterator<Item = usize> {
        (0..IN_ZONE).map(move |slot| ZONES + zone * ZONE + 2 + slot * 2)
    }

    /// Puts a channel into a zone or takes it out of all, and counts again. Zones that somebody has made stay as they are.
    fn zone(memory: &mut [u8], number: usize, is_used: bool) {
        let place = number - NUMBERS.start;
        let id = (place as u16).to_be_bytes();
        let all = || (0..ZONE_COUNT).flat_map(Self::slots);
        let is_in = all().any(|slot| memory[slot..slot + 2] == id);
        if !is_used {
            for slot in all() {
                if memory[slot..slot + 2] == id {
                    memory[slot..slot + 2].copy_from_slice(&NOWHERE);
                }
            }
        } else if !is_in {
            // Where its number belongs, or else where there is room.
            let own = place / IN_ZONE;
            let zones = [own].into_iter().chain(0..ZONE_COUNT);
            let free = zones
                .flat_map(Self::slots)
                .find(|slot| memory[*slot..*slot + 2] == NOWHERE);
            if let Some(slot) = free {
                memory[slot..slot + 2].copy_from_slice(&id);
            }
        }
        let mut used = 0;
        for zone in 0..ZONE_COUNT {
            let count = Self::slots(zone)
                .filter(|slot| memory[*slot..*slot + 2] != NOWHERE)
                .count();
            let record = &mut memory[ZONES + zone * ZONE..][..ZONE];
            let is_same = usize::from(record[0]) == count;
            record[0] = count as u8;
            if count == 0 {
                continue;
            }
            used += 1;
            if !is_same {
                record[1] = 0xff;
            }
            if matches!(record[ZONE_NAME.start], 0 | 0xff) {
                let name = format!("Zone {}", zone + 1);
                record[ZONE_NAME].fill(0);
                record[ZONE_NAME][..name.len()].copy_from_slice(name.as_bytes());
            }
        }
        memory[ZONES_USED] = used;
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Self::row(number);
        vec![row..row + ROW]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![Self::bit(UNUSED, number), Self::bit(UNSCANNED, number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if Self::is(memory, UNUSED, number) {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = read_frequency(&row[..4])?;
        let letters = row[NAME].iter().take_while(|b| (32..127).contains(*b));
        let name: String = letters.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(read_frequency(&row[4..8]).unwrap_or(receive)),
            receive_tone: tone(&row[8..10]),
            send_tone: tone(&row[10..12]),
            power: POWERS[usize::from(row[FLAGS] >> 6).min(2)],
            wide: row[FLAGS] & WIDE != 0,
            scan: !Self::is(memory, UNSCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let place = Self::row(number);
        Self::set(memory, UNUSED, number, channel.is_none());
        Self::zone(memory, number, channel.is_some());
        let Some(channel) = channel else {
            memory[place..place + ROW].fill(0xff);
            Self::set(memory, UNSCANNED, number, true);
            return;
        };
        Self::set(memory, UNSCANNED, number, !channel.scan);
        let row = &mut memory[place..][..ROW];
        let is_new = old.is_none();
        if is_new {
            row.fill(0);
        }
        let old = old.unwrap_or_default();
        let send = channel.send.unwrap_or(channel.receive);
        row[..4].copy_from_slice(&write_frequency(channel.receive));
        row[4..8].copy_from_slice(&write_frequency(send));
        // 1 if it sends above, 2 if below.
        let direction = match send.cmp(&channel.receive) {
            std::cmp::Ordering::Greater => 1,
            std::cmp::Ordering::Less => 2,
            std::cmp::Ordering::Equal => 0,
        };
        row[FLAGS] = row[FLAGS] & !0x0c | direction << 2;
        if is_new || channel.receive_tone != old.receive_tone {
            row[8..10].copy_from_slice(&tone_word(channel.receive_tone));
            // Without this the tone does not open the sound.
            let listens = u8::from(channel.receive_tone != Tone::None);
            row[SQUELCH] = row[SQUELCH] & 0xf0 | listens;
        }
        if is_new || channel.send_tone != old.send_tone {
            row[10..12].copy_from_slice(&tone_word(channel.send_tone));
        }
        if is_new || channel.receive != old.receive {
            row[MODE] = if is_air(channel.receive) { AM } else { 0 };
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power);
            row[FLAGS] = row[FLAGS] & 0x3f | (power.unwrap_or(0) as u8) << 6;
        }
        row[FLAGS] = row[FLAGS] & !WIDE | if channel.wide { WIDE } else { 0 };
        if is_new || channel.name != old.name {
            row[NAME].fill(0);
            for (to, letter) in row[NAME].iter_mut().zip(channel.name.bytes()) {
                *to = letter;
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        Self::is(memory, UNUSED, number)
    }
}

/// Said first, without the byte. The radio answers [`YES`] at the speed it wants.
pub(crate) const ANNOUNCE: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255];
pub(crate) const YES: u8 = b'A';
pub(crate) const SYNC: &[u8; 7] = b"PROGRAM";
pub(crate) const WHO: &[u8] = b"INFORMATION";
pub(crate) const END: &[u8; 4] = b"END\0";
pub(crate) const READS: u8 = b'R';
pub(crate) const WRITES: u8 = b'W';
/// So many bytes say what it is.
pub(crate) const IDENT: usize = 16;

const TRIES: usize = 4;
const PATIENCE: Duration = Duration::from_secs(1);
/// A piece takes two seconds at the lower speed.
const LONG_PATIENCE: Duration = Duration::from_secs(6);
const REST: Duration = Duration::from_millis(500);

pub(crate) fn mixed(bytes: &[u8], seed: u8) -> Vec<u8> {
    bytes.iter().map(|b| b ^ seed).collect()
}

pub(crate) struct Talk {
    /// The two speeds, the one that it is likely to have first.
    speeds: [u32; 2],
    seed: u8,
    /// Whether the first word goes as it is. Radios of the first kind want that.
    is_plain: bool,
    is_open: bool,
    /// Whether it was told to read or to write.
    does: Option<u8>,
}

impl Talk {
    pub(crate) fn new(first: u32, second: u32) -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH);
        let seed = time.map_or(0x5a, |t| (t.subsec_micros() % 254) as u8 + 1);
        Self {
            speeds: [first, second],
            seed,
            is_plain: false,
            is_open: false,
            does: None,
        }
    }

    fn say(&self, port: &mut Port, bytes: &[u8]) -> Result<(), String> {
        port.send(&mixed(bytes, self.seed))
    }

    /// Waits for its yes, and passes over what else it says before.
    fn agrees(&self, port: &mut Port, patience: Duration) -> Result<bool, String> {
        let end = Instant::now() + patience;
        for _ in 0..32 {
            let left = end.saturating_duration_since(Instant::now());
            match port.byte(left)? {
                Some(byte) if byte == YES ^ self.seed => return Ok(true),
                Some(_) => {}
                None => break,
            }
        }
        Ok(false)
    }

    /// Finds the speed at which it answers.
    fn announce(&mut self, port: &mut Port) -> Result<bool, String> {
        for place in 0..self.speeds.len() {
            port.speed(self.speeds[place])?;
            port.clear()?;
            port.send(&ANNOUNCE)?;
            if port.byte(PATIENCE)? == Some(YES) {
                self.speeds.swap(0, place);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `None` if it did not answer as it should, so that it is worth another try.
    fn begin(&mut self, port: &mut Port) -> Result<Option<Vec<u8>>, String> {
        if !self.announce(port)? {
            return Ok(None);
        }
        let word = match self.is_plain {
            true => SYNC.to_vec(),
            false => mixed(SYNC, self.seed),
        };
        port.send(&[&word[..], &[self.seed]].concat())?;
        if !self.agrees(port, PATIENCE)? {
            self.is_plain = !self.is_plain;
            return Ok(None);
        }
        // It has no password.
        self.say(port, &[0xff; 8])?;
        if !self.agrees(port, PATIENCE)? {
            return Err("The radio does not let its memory be read".into());
        }
        self.say(port, WHO)?;
        let name = port.bytes(IDENT, PATIENCE)?;
        Ok(name.map(|name| mixed(&name, self.seed)))
    }

    /// Makes it read or write. It has to be greeted again in between.
    fn turn(&mut self, port: &mut Port, to: u8) -> Result<(), String> {
        if self.does == Some(to) {
            return Ok(());
        }
        if self.does.is_some() || !self.is_open {
            self.greet(port)?;
        }
        self.say(port, &[to])?;
        if !self.agrees(port, PATIENCE)? {
            return Err(SILENT.into());
        }
        self.does = Some(to);
        Ok(())
    }

    fn close(&mut self, port: &mut Port) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            self.does = None;
            self.say(port, END)?;
            self.agrees(port, PATIENCE)?;
        }
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.close(port)?;
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(REST);
            }
            if let Some(name) = self.begin(port)? {
                self.is_open = true;
                return Ok(name);
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.turn(port, READS)?;
        let [high, low] = (address as u16).to_be_bytes();
        // Bytes get lost at the high speed, and asking again changes nothing in the radio.
        for attempt in 0..3 {
            if attempt > 0 {
                port.rest(REST);
                port.clear()?;
            }
            self.say(port, &[READS, high, low, 0])?;
            if let Some(answer) = port.bytes(4 + count, LONG_PATIENCE)? {
                return Ok(mixed(&answer[4..], self.seed));
            }
        }
        Err(format!("The radio went silent at {address:04X}"))
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        self.turn(port, WRITES)?;
        let [high, low] = (address as u16).to_be_bytes();
        self.say(port, &[&[WRITES, high, low, 0], row].concat())?;
        match port.byte(LONG_PATIENCE)? {
            Some(byte) if byte == YES ^ self.seed => Ok(()),
            Some(_) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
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
    fn tones_and_zones() {
        assert_eq!(tone(&[0x08, 0x85]), Tone::Ctcss(885));
        assert_eq!(tone(&[0x80, 0x23]), Tone::Dcs(23, false));
        assert_eq!(tone_word(Tone::Dcs(754, true)), [0xc7, 0x54]);
        assert_eq!(tone_word(Tone::Ctcss(1230)), [0x12, 0x30]);
        assert_eq!(tone(&tone_word(Tone::None)), Tone::None);

        let mut memory = vec![0xff; RH5_PRO.size];
        let channel = Channel {
            name: "Home".into(),
            receive: 145_500_000,
            send: Some(144_900_000),
            ..Default::default()
        };
        Rows.write(&mut memory, 70, Some(&channel));
        // The second zone begins with channel 65.
        let second = ZONES + ZONE;
        assert_eq!(memory[second..second + 4], [1, 0xff, 0, 69]);
        assert_eq!(&memory[second + 136..][..7], b"Zone 2\0");
        assert_eq!((memory[ZONES], memory[ZONES_USED]), (0, 1));
        let row = [0, 0, 0x55, 0x14, 0, 0, 0x49, 0x14];
        assert_eq!(memory[Rows::row(70)..][..8], row);
        assert_eq!(memory[Rows::row(70) + FLAGS] & 0x0c, 8, "it sends below");
        // Somebody has put it into the first zone as well. It stays where it is.
        memory[ZONES + 2 + 6..][..2].copy_from_slice(&[0, 69]);
        Rows.write(&mut memory, 70, Some(&channel));
        assert_eq!((memory[ZONES], memory[ZONES_USED]), (1, 2));
        Rows.write(&mut memory, 70, None);
        assert_eq!(
            (memory[ZONES], memory[second], memory[ZONES_USED]),
            (0, 0, 0)
        );
        assert!(Rows.is_free(&memory, 70));
    }
}
