// SPDX-License-Identifier: MPL-2.0

//! The Kenwood TH-D7, TH-G71, TM-D700, TM-G707 and TM-V7, the oldest ones that are asked for one channel at a time.
//!
//! Their lines name a band first, and then whether the channel is meant or the frequency it sends on. The numbers of a
//! channel stand in another order than in the later ones, and the tones are counted from one, with a gap where 69.3 Hz
//! would be. A row is kept as in [`crate::kenwood`]: the numbers behind the number of the channel, a frequency to send
//! on that is far away behind a semicolon, and the name.

use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Speech};
use crate::kenwood::{self, APART, Lines, NAME, NO, ROW, Talk, WHAT, apart, row, text};
use crate::port::Port;

/// What differs between them.
pub(crate) struct Old {
    /// The number of the first channel.
    first: usize,
    /// How many channels a band has. Only the TM-V7 has two bands with channels of their own.
    each: usize,
    codes: Codes,
    /// Whether a line says FM or AM before its last number.
    has_mode: bool,
}

/// What stands in the places of a code.
#[derive(PartialEq)]
enum Codes {
    /// Nothing at all.
    Empty,
    /// Zeros. These have a call with digits there, which is left as it is.
    Zeros,
    /// A DCS code.
    Known,
}

const RECEIVE: usize = 0;
const STEP: usize = 1;
const WAY: usize = 2;
/// Three that say which tones count: one that is sent, one in both directions, a code.
const TONE_ON: usize = 4;
const BOTH_ON: usize = 5;
const CODE_ON: usize = 6;
const TONE: usize = 7;
const CODE: usize = 8;
const BOTH: usize = 9;
const OFFSET: usize = 10;
const ABOVE: &str = "1";
const BELOW: &str = "2";
/// The furthest that the one to send on can be away as a distance. Beyond it the frequency is said by itself.
const FURTHEST: u32 = 30_000_000;
/// Tones that these do not have. Their list counts the others, and has a place for 69.3 Hz that cannot be used.
const LEFT_OUT: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const UNUSED: u16 = 693;
/// 88.5 Hz, which a new channel has.
const USUAL: &str = "09";
const PATIENCE: Duration = Duration::from_secs(1);
/// The radio needs a moment between the numbers of a channel and its name.
const BETWEEN: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 500 });
const HALF: usize = 140;
const OWN_BAND: &str = "The channels 1 to 140 are those of the 2 m band. Those from 141 on are those of the 70 cm band";

const G71: Old = Old {
    first: 0,
    each: 200,
    codes: Codes::Empty,
    has_mode: false,
};

const D7: Old = Old {
    has_mode: true,
    ..G71
};

const D700: Old = Old {
    first: 1,
    codes: Codes::Known,
    ..D7
};

const G707: Old = Old {
    first: 1,
    each: 180,
    codes: Codes::Zeros,
    has_mode: false,
};

const V7: Old = Old { each: HALF, ..G707 };

const G71_LINES: Lines = kenwood::old("TH-G71", &G71, kenwood::CAPITALS);
const D7_LINES: Lines = kenwood::old("TH-D7", &D7, &[]);
const D700_LINES: Lines = kenwood::old("TM-D700", &D700, &[]);
const G707_LINES: Lines = kenwood::old("TM-G707", &G707, &[]);
const V7_LINES: Lines = kenwood::old("TM-V7", &V7, &[]);

pub(crate) const THG71: Facts = Facts {
    model: "TH-G71",
    numbers: 0..200,
    letters: 6,
    bands: &[
        (118_000_000, 174_000_000),
        (320_000_000, 470_000_000),
        (800_000_000, 949_000_000),
    ],
    size: 200 * ROW,
    read: &[0..200 * ROW],
    layout: &G71_LINES,
    speech: Speech::Lines(&G71_LINES),
    has_small_letters: false,
    ..kenwood::TMD710
};

pub(crate) const THD7: Facts = Facts {
    model: "TH-D7",
    also: &["TH-D7G"],
    letters: 8,
    bands: &[(118_000_000, 174_000_000), (400_000_000, 470_000_000)],
    layout: &D7_LINES,
    speech: Speech::Lines(&D7_LINES),
    has_small_letters: true,
    ..THG71
};

pub(crate) const TMD700: Facts = Facts {
    model: "TM-D700",
    numbers: 1..201,
    bands: &[(118_000_000, 524_000_000), (800_000_000, 1_300_000_000)],
    size: 200 * ROW,
    read: &[0..200 * ROW],
    layout: &D700_LINES,
    speech: Speech::Lines(&D700_LINES),
    ..THD7
};

pub(crate) const TMG707: Facts = Facts {
    model: "TM-G707",
    numbers: 1..181,
    letters: 7,
    bands: &[
        (118_000_000, 174_000_000),
        (300_000_000, 520_000_000),
        (800_000_000, 999_000_000),
    ],
    size: 180 * ROW,
    read: &[0..180 * ROW],
    layout: &G707_LINES,
    speech: Speech::Lines(&G707_LINES),
    ..THD7
};

pub(crate) const TMV7: Facts = Facts {
    model: "TM-V7",
    numbers: 1..2 * HALF + 1,
    bands: &[(144_000_000, 148_000_000), (420_000_000, 450_000_000)],
    size: 2 * HALF * ROW,
    read: &[0..2 * HALF * ROW],
    layout: &V7_LINES,
    speech: Speech::Lines(&V7_LINES),
    ..TMG707
};

fn tones() -> impl Iterator<Item = u16> {
    TONES.iter().copied().filter(|t| !LEFT_OUT.contains(t))
}

impl Old {
    fn count(&self) -> usize {
        12 + usize::from(self.has_mode)
    }

    pub(crate) fn first(&self) -> usize {
        self.first
    }

    /// The band of a row and the number of its channel there.
    fn said(&self, row: usize) -> (usize, usize) {
        (row / self.each, row % self.each + self.first)
    }

    /// The row that a band and a number there mean. `None` if the radio has none like it.
    pub(crate) fn meant(&self, band: usize, said: usize, count: usize) -> Option<usize> {
        let place = said.checked_sub(self.first).filter(|p| *p < self.each)?;
        Some(band * self.each + place).filter(|n| *n < count)
    }

    fn has_bands(&self) -> bool {
        self.each == HALF
    }

    fn fresh(&self) -> Vec<String> {
        let mut numbers = vec!["0".to_string(); self.count()];
        numbers[RECEIVE] = "0".repeat(11);
        numbers[TONE] = USUAL.into();
        numbers[BOTH] = USUAL.into();
        numbers[OFFSET] = "0".repeat(9);
        let (is_on, code) = match self.codes {
            Codes::Empty => ("", ""),
            Codes::Zeros => ("0", "000"),
            Codes::Known => ("0", "0010"),
        };
        numbers[CODE_ON] = is_on.into();
        numbers[CODE] = code.into();
        numbers
    }

    pub(crate) fn channel(&self, row: &[u8]) -> Option<Channel> {
        let (numbers, apart) = apart(text(&row[..NAME]));
        let numbers: Vec<&str> = numbers.split(',').collect();
        if numbers.len() < self.count() {
            return None;
        }
        let count = |at: usize| numbers[at].trim().parse::<u32>().ok();
        let receive = count(RECEIVE).filter(|f| *f > 0)?;
        let offset = count(OFFSET).unwrap_or(0);
        let far = apart.and_then(|a| a.parse().ok()).unwrap_or(0);
        let send = match (numbers[WAY], far) {
            (ABOVE, _) => receive.checked_add(offset)?,
            (BELOW, _) => receive.checked_sub(offset)?,
            (_, 0) => receive,
            (_, far) => far,
        };
        let tone = |at: usize| {
            let place = count(at).and_then(|t| t.checked_sub(1));
            let tone = place.and_then(|t| tones().nth(t as usize));
            tone.map_or(Tone::None, Tone::Ctcss)
        };
        let is_on = |at: usize| numbers[at] == "1";
        let (send_tone, receive_tone) = match () {
            () if is_on(CODE_ON) && self.codes == Codes::Known => {
                // The code counts from one and has a zero behind.
                let place = (count(CODE)? / 10).checked_sub(1)?;
                let code = Tone::at(2, u8::try_from(place).ok()?);
                (code, code)
            }
            () if is_on(BOTH_ON) => (tone(BOTH), tone(BOTH)),
            () if is_on(TONE_ON) => (tone(TONE), Tone::None),
            () => (Tone::None, Tone::None),
        };
        Some(Channel {
            name: text(&row[NAME..]).trim_end().into(),
            receive,
            send: Some(send),
            receive_tone,
            send_tone,
            power: Power::High,
            wide: true,
            scan: numbers.last() == Some(&"0"),
        })
    }

    pub(crate) fn write(&self, old: &mut [u8], channel: &Channel) {
        let (kept, _) = apart(text(&old[..NAME]));
        let mut numbers: Vec<String> = kept.split(',').map(str::to_owned).collect();
        if numbers.len() < self.count() {
            numbers = self.fresh();
        }
        numbers[RECEIVE] = format!("{:011}", channel.receive);
        let steps = [(5000, "0"), (6250, "1")];
        let step = steps
            .iter()
            .find(|(s, _)| channel.receive.is_multiple_of(*s));
        if let Some((_, step)) = step {
            numbers[STEP] = (*step).into();
        }
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let (way, offset, written) = match far {
            0 => ("0", 0, 0),
            _ if far < FURTHEST && send > channel.receive => (ABOVE, far, 0),
            _ if far < FURTHEST => (BELOW, far, 0),
            _ => ("0", 0, send),
        };
        numbers[WAY] = way.into();
        numbers[OFFSET] = format!("{offset:09}");
        let counts = match (channel.send_tone, channel.receive_tone) {
            (Tone::None, _) => [false; 3],
            (Tone::Dcs(..), _) => [false, false, true],
            (_, Tone::None) => [true, false, false],
            _ => [false, true, false],
        };
        numbers[TONE_ON] = u8::from(counts[0]).to_string();
        numbers[BOTH_ON] = u8::from(counts[1]).to_string();
        if self.codes == Codes::Known {
            numbers[CODE_ON] = u8::from(counts[2]).to_string();
        }
        match channel.send_tone {
            Tone::Ctcss(tone) => {
                let place = tones().position(|t| t == tone).unwrap_or(8) + 1;
                let at = if counts[1] { BOTH } else { TONE };
                numbers[at] = format!("{place:02}");
            }
            tone => {
                if let (Ok((2, place)), Codes::Known) = (tone.place(), &self.codes) {
                    numbers[CODE] = format!("{:03}0", u16::from(place) + 1);
                }
            }
        }
        if let Some(last) = numbers.last_mut() {
            *last = u8::from(!channel.scan).to_string();
        }
        let name: String = channel.name.chars().filter(|l| *l != ',').collect();
        let mut numbers = numbers.join(",");
        if written > 0 {
            numbers = format!("{numbers}{APART}{written:011}");
        }
        old.copy_from_slice(&row(&numbers, name.trim_end()));
    }

    pub(crate) fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tone != UNUSED && tones().any(|t| t == tone),
            Tone::Dcs(_, is_turned) => self.codes == Codes::Known && !is_turned,
            Tone::None => true,
        }
    }

    pub(crate) fn takes(&self, number: usize, channel: &Channel) -> Result<(), String> {
        match !self.has_bands()
            || self.said(number.saturating_sub(self.first)).0 * self.each
                == self.behind(channel.receive)
        {
            true => Ok(()),
            false => Err(OWN_BAND.into()),
        }
    }

    pub(crate) fn behind(&self, receive: u32) -> usize {
        match self.has_bands() && receive >= 300_000_000 {
            true => self.each,
            false => 0,
        }
    }

    /// What stands behind the word and the numbers that an answer begins with. `None` if it does not begin so.
    fn rest<'a>(answer: &'a str, word: &str, begins: &[usize]) -> Option<&'a str> {
        let mut rest = answer.strip_prefix(word)?.trim_start();
        for (place, number) in begins.iter().enumerate() {
            let (said, behind) = match rest.split_once(',') {
                Some(parts) => parts,
                // The last number may be all there is.
                None if place + 1 == begins.len() => (rest, ""),
                None => return None,
            };
            if said.trim().parse() != Ok(*number) {
                return None;
            }
            rest = behind;
        }
        Some(rest)
    }

    /// What the radio has in a row.
    pub(crate) fn piece(&self, port: &mut Port, row_at: usize) -> Result<Vec<u8>, String> {
        let (band, said) = self.said(row_at);
        let number = row_at + self.first;
        let silent = || format!("The radio went silent at channel {number}");
        let mut ask = |words: String| Talk::ask(port, &words, PATIENCE)?.ok_or_else(silent);
        let answer = ask(format!("MR {band},0,{said:03}"))?;
        let Some(numbers) = Self::rest(&answer, "MR", &[band, 0, said]) else {
            return Ok(vec![0; ROW]);
        };
        let numbers = numbers.to_owned();
        let name = ask(format!("MNA {band},{said:03}"))?;
        let name = Self::rest(&name, "MNA", &[band, said]).unwrap_or_default();
        let way = numbers.split(',').nth(WAY).unwrap_or_default();
        if way == ABOVE || way == BELOW {
            return Ok(row(&numbers, name).to_vec());
        }
        // The one to send on, if it is far away.
        let far = ask(format!("MR {band},1,{said:03}"))?;
        let far = Self::rest(&far, "MR", &[band, 1, said]).and_then(|f| f.split(',').next());
        let numbers = match far.and_then(|f| f.trim().parse::<u32>().ok()) {
            Some(far) if far > 0 => format!("{numbers}{APART}{far:011}"),
            _ => numbers,
        };
        Ok(row(&numbers, name).to_vec())
    }

    pub(crate) fn send(&self, port: &mut Port, row_at: usize, new: &[u8]) -> Result<(), String> {
        let (band, said) = self.said(row_at);
        let number = row_at + self.first;
        let refused = || format!("The radio did not take channel {number}");
        let tell = |port: &mut Port, words: String| match Talk::ask(port, &words, PATIENCE)? {
            Some(answer) if answer != NO && answer != WHAT => Ok(()),
            _ => Err(refused()),
        };
        let (numbers, far) = apart(text(&new[..NAME]));
        if numbers.is_empty() {
            return tell(port, format!("MW {band},0,{said:03}"));
        }
        tell(port, format!("MW {band},0,{said:03},{numbers}"))?;
        port.rest(BETWEEN);
        let name = text(&new[NAME..]);
        tell(port, format!("MNA {band},{said:03},{name}"))?;
        match far {
            Some(far) => tell(port, format!("MW {band},1,{said:03},{far},0")),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::family::Layout;

    #[test]
    fn lines_of_the_oldest() {
        let mut memory = vec![0; THG71.size];
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: false,
            ..Default::default()
        };
        G71_LINES.write(&mut memory, 5, Some(&channel));
        assert_eq!(
            text(&memory[5 * ROW..][..NAME]),
            "00145612500,1,2,0,1,0,,09,,09,000600000,1"
        );
        assert_eq!(G71_LINES.channel(&memory, 5).as_ref(), Some(&channel));
        // A tone in both directions has its own place, and the list has a gap at its second place.
        channel.send_tone = Tone::Ctcss(719);
        channel.receive_tone = Tone::Ctcss(719);
        channel.send = Some(439_000_000);
        channel.scan = true;
        let mut memory = vec![0; TMD700.size];
        D700_LINES.write(&mut memory, 7, Some(&channel));
        assert_eq!(
            text(&memory[6 * ROW..][..NAME]),
            "00145612500,1,0,0,0,1,0,09,0010,03,000000000,0,0;00439000000"
        );
        assert_eq!(D700_LINES.channel(&memory, 7).as_ref(), Some(&channel));
        channel.send_tone = Tone::Dcs(25, false);
        channel.receive_tone = Tone::Dcs(25, false);
        D700_LINES.write(&mut memory, 7, Some(&channel));
        assert!(text(&memory[6 * ROW..][..NAME]).contains(",0,0,1,09,0020,03,"));
        assert_eq!(D700_LINES.channel(&memory, 7).as_ref(), Some(&channel));
        assert!(!G71_LINES.knows(Tone::Dcs(25, false)));
        assert!(!G71_LINES.knows(Tone::Ctcss(693)));
        assert!(!G71_LINES.knows(Tone::Ctcss(2065)));
        assert!(G71_LINES.knows(Tone::Ctcss(2503)));
        channel.wide = false;
        assert!(G71_LINES.fits(&channel).is_err());
        // What the radio said in the places of a call is kept.
        let said = "00433500000,0,0,0,0,0,0,09,123,09,000000000,0";
        let mut memory = vec![0; TMV7.size];
        memory[140 * ROW..][..ROW].copy_from_slice(&row(said, "Old"));
        let mut channel = V7_LINES.channel(&memory, 141).unwrap();
        assert_eq!(
            (channel.receive, channel.send),
            (433_500_000, Some(433_500_000))
        );
        channel.send = Some(425_900_000);
        channel.name = "New".into();
        V7_LINES.write(&mut memory, 141, Some(&channel));
        assert_eq!(
            text(&memory[140 * ROW..][..NAME]),
            "00433500000,0,2,0,0,0,0,09,123,09,007600000,0"
        );
        assert!(V7_LINES.takes(141, &channel).is_ok());
        assert!(V7_LINES.takes(140, &channel).is_err());
        assert_eq!(V7_LINES.behind(145_000_000), 0);
        assert_eq!(V7_LINES.behind(433_000_000), HALF);
        assert_eq!(V7.said(140), (1, 1));
        assert_eq!(V7.said(139), (0, 140));
        assert_eq!(V7.meant(1, 140, 280), Some(279));
        assert_eq!(V7.meant(1, 141, 280), None);
        assert_eq!(V7.meant(1, 0, 280), None);
        assert_eq!(G71.said(199), (0, 199));
        assert_eq!(
            Old::rest("MR 0,0,005,0014,1", "MR", &[0, 0, 5]),
            Some("0014,1")
        );
        assert_eq!(Old::rest("MNA 0,005", "MNA", &[0, 5]), Some(""));
        assert_eq!(Old::rest("N", "MR", &[0, 0, 5]), None);
        V7_LINES.write(&mut memory, 141, None);
        assert!(V7_LINES.is_free(&memory, 141));
    }
}
