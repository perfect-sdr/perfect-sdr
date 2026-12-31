// SPDX-License-Identifier: MPL-2.0

//! What an FT8 or FT4 signal says: 77 bits to text and back.

use std::collections::VecDeque;
use std::fmt;

use super::tables::{SECTIONS, STATES};

/// Length of a message in bits.
pub const BITS: u32 = 77;

const FREE: &str = " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ+-./?";
const CALL: &str = " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ/";
const LETTERS: &str = " ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const WORDS: &str = " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Numbers below this stand for CQ and the like instead of a callsign.
const TOKENS: u32 = 2_063_592;
/// So many numbers after them are for callsigns that are only sent as a hash.
const HASHES: u32 = 1 << 22;
const GRIDS: u32 = 18 * 18 * 10 * 10;
/// Longest callsign, with everything before and after a stroke.
const LONGEST: usize = 11;
/// Longest free text.
pub const LONGEST_TEXT: usize = 13;
/// Callsigns that are remembered for hashes.
const KNOWN: usize = 2_000;

/// The callsigns that were heard. Long ones are often sent only as a hash, which means nothing without them.
#[derive(Clone, Debug, Default)]
pub struct Callbook {
    /// The newest is last.
    known: VecDeque<(u32, String)>,
}

impl Callbook {
    pub fn add(&mut self, call: &str) {
        let Some(hash) = hash(call) else { return };
        self.known.retain(|(h, _)| *h != hash);
        if self.known.len() == KNOWN {
            self.known.pop_front();
        }
        self.known.push_back((hash, call.into()));
    }

    /// Whether this callsign was heard before.
    pub fn knows(&self, call: &str) -> bool {
        let hash = hash(call);
        hash.is_some() && self.known.iter().any(|(h, _)| Some(*h) == hash)
    }

    /// The callsign to the first `bits` of a hash.
    fn find(&self, value: u32, bits: u32) -> Call {
        let fits = |(h, _): &&(u32, String)| h >> (22 - bits) == value;
        match self.known.iter().rev().find(fits) {
            Some((_, call)) => Call::Hashed(call.clone()),
            None => Call::Unknown,
        }
    }
}

/// The hash with 22 bits of a callsign. Shorter ones are its beginning.
fn hash(call: &str) -> Option<u32> {
    if call.is_empty() || call.len() > LONGEST {
        return None;
    }
    let number = number(&format!("{call:<LONGEST$}"), CALL)? as u64;
    Some((number.wrapping_mul(47_055_833_459) >> (64 - 22)) as u32)
}

/// The text as a number whose digits are the places of its characters in `alphabet`.
fn number(text: &str, alphabet: &str) -> Option<u128> {
    text.chars().try_fold(0, |n, c| {
        let place = alphabet.find(c)? as u128;
        Some(n * alphabet.len() as u128 + place)
    })
}

/// The way back, with `length` characters.
fn letters(mut number: u128, alphabet: &str, length: usize) -> String {
    let mut text = vec![0; length];
    for place in text.iter_mut().rev() {
        *place = alphabet.as_bytes()[(number % alphabet.len() as u128) as usize];
        number /= alphabet.len() as u128;
    }
    String::from_utf8(text).expect("the alphabets are plain letters")
}

/// Who sends or who is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Full(String),
    /// Sent as a hash, and the callsign was heard before.
    Hashed(String),
    /// Sent as a hash of a callsign that was not heard before.
    Unknown,
}

impl Call {
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Full(call) | Self::Hashed(call) => Some(call),
            Self::Unknown => None,
        }
    }
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full(call) => f.write_str(call),
            Self::Hashed(call) => write!(f, "<{call}>"),
            Self::Unknown => f.write_str("<...>"),
        }
    }
}

/// Whom a message is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum To {
    /// Everybody. The word says who shall answer, such as "DX" or "POTA".
    Cq(Option<String>),
    /// Everybody, without asking for an answer.
    De,
    Qrz,
    Station(Call),
}

impl fmt::Display for To {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cq(None) => f.write_str("CQ"),
            Self::Cq(Some(word)) => write!(f, "CQ {word}"),
            Self::De => f.write_str("DE"),
            Self::Qrz => f.write_str("QRZ"),
            Self::Station(call) => call.fmt(f),
        }
    }
}

/// What a message says besides the callsigns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    Nothing,
    /// The place with four letters. `true` says that something was received, which is only used in contests.
    Grid(String, bool),
    /// How strong the other station is, in dB. `true` says that its own report was received.
    Report(i32, bool),
    /// Everything was received.
    Rrr,
    /// The same, and goodbye.
    Rr73,
    /// Goodbye.
    Bye,
}

impl fmt::Display for Say {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let received = |yes: bool| if yes { "R" } else { "" };
        match self {
            Self::Nothing => Ok(()),
            Self::Grid(grid, true) => write!(f, "R {grid}"),
            Self::Grid(grid, false) => f.write_str(grid),
            Self::Report(db, r) => write!(f, "{}{db:+03}", received(*r)),
            Self::Rrr => f.write_str("RRR"),
            Self::Rr73 => f.write_str("RR73"),
            Self::Bye => f.write_str("73"),
        }
    }
}

/// A message in the form it is sent in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// The usual one.
    Contact {
        to: To,
        from: Call,
        say: Say,
    },
    /// Goodbye to one station and a report for the next in one message, sent by expeditions.
    Two {
        done: Call,
        next: Call,
        from: Call,
        report: i32,
    },
    /// From a contest. The rest is what is exchanged there, as text.
    Contest {
        to: Call,
        from: Call,
        thanks: bool,
        rest: String,
    },
    Text(String),
    /// Bits without a common meaning, as hexadecimal digits.
    Data(String),
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Contact { to, from, say } => {
                write!(f, "{to} {from}")?;
                match say {
                    Say::Nothing => Ok(()),
                    say => write!(f, " {say}"),
                }
            }
            Self::Two {
                done,
                next,
                from,
                report,
            } => write!(f, "{done} RR73; {next} {from} {report:+03}"),
            Self::Contest {
                to,
                from,
                thanks,
                rest,
            } => {
                let thanks = if *thanks { "TU; " } else { "" };
                write!(f, "{thanks}{to} {from} {rest}")
            }
            Self::Text(text) | Self::Data(text) => f.write_str(text),
        }
    }
}

/// Takes the bits of a message from the front.
struct Reader(u128, u32);

impl Reader {
    fn take(&mut self, bits: u32) -> u64 {
        self.1 -= bits;
        (self.0 >> self.1) as u64 & (u64::MAX >> (64 - bits))
    }

    fn flag(&mut self) -> bool {
        self.take(1) == 1
    }

    /// A callsign or a word such as CQ.
    fn to(&mut self, stroke: Option<&str>, book: &Callbook) -> Option<To> {
        let n = self.take(28) as u32;
        let stroke = stroke.filter(|_| self.flag()).unwrap_or_default();
        Some(match n {
            0 => To::De,
            1 => To::Qrz,
            2 => To::Cq(None),
            3..=1_002 => To::Cq(Some(format!("{:03}", n - 3))),
            1_003..=532_443 => {
                let word = letters(u128::from(n - 1_003), LETTERS, 4);
                let word = word.trim_start();
                if word.is_empty() || word.contains(' ') {
                    return None;
                }
                To::Cq(Some(word.into()))
            }
            532_444..TOKENS => return None,
            _ => {
                let n = n - TOKENS;
                To::Station(match n.checked_sub(HASHES) {
                    None => book.find(n, 22),
                    Some(n) => Call::Full(common_call(n)? + stroke),
                })
            }
        })
    }

    fn call(&mut self, stroke: Option<&str>, book: &Callbook) -> Option<Call> {
        match self.to(stroke, book)? {
            To::Station(call) => Some(call),
            _ => None,
        }
    }

    fn say(&mut self) -> Option<Say> {
        let received = self.flag();
        let n = self.take(15) as u32;
        Some(match n.checked_sub(GRIDS) {
            None => Say::Grid(grid_of(n), received),
            Some(0) => return None,
            Some(1) => Say::Nothing,
            Some(2) => Say::Rrr,
            Some(3) => Say::Rr73,
            Some(4) => Say::Bye,
            // Later versions of the protocol know reports down to -50 and put the ones below -30 here.
            Some(n @ 5..=85) => Say::Report(n as i32 - 35, received),
            Some(n @ 86..=105) => Say::Report(n as i32 - 136, received),
            Some(_) => return None,
        })
    }
}

/// A callsign of the common form: one or two characters, a digit and up to three letters.
fn common_call(n: u32) -> Option<String> {
    let (rest, end) = (n / 27_u32.pow(3), n % 27_u32.pow(3));
    let (rest, digit) = (rest / 10, rest % 10);
    let (first, second) = (rest / 36, rest % 36);
    let first = *WORDS.as_bytes().get(first as usize)? as char;
    let second = WORDS.as_bytes()[second as usize + 1] as char;
    let text = format!(
        "{first}{second}{digit}{}",
        letters(u128::from(end), LETTERS, 3)
    );
    let text = text.trim();
    if text.contains(' ') || text.len() < 3 {
        return None;
    }
    // Two countries whose callsigns are longer borrow others that nobody has.
    Some(match text.as_bytes() {
        [b'3', b'D', b'0', _, ..] => format!("3DA0{}", &text[3..]),
        [b'Q', b'A'..=b'Z', ..] => format!("3X{}", &text[1..]),
        _ => text.into(),
    })
}

fn common_number(call: &str) -> Option<u32> {
    let is_digit = |i: usize| call.as_bytes().get(i).is_some_and(u8::is_ascii_digit);
    let shape = if let Some(rest) = call.strip_prefix("3DA0") {
        format!("3D0{rest}")
    } else if let Some(rest) = call.strip_prefix("3X").filter(|_| !is_digit(2)) {
        format!("Q{rest}")
    } else if call.starts_with('Q') && !is_digit(1) {
        return None;
    } else if is_digit(2) {
        call.into()
    } else if is_digit(1) {
        format!(" {call}")
    } else {
        return None;
    };
    if !(4..=6).contains(&shape.len()) || shape.trim_start().len() < 3 {
        return None;
    }
    let shape = format!("{shape:<6}");
    let part = |range: std::ops::Range<usize>, alphabet| number(&shape[range], alphabet);
    let digit = part(2..3, &WORDS[1..11])?;
    let start = part(0..1, WORDS)? * 36 + part(1..2, &WORDS[1..])?;
    let end = &shape[3..];
    if end.trim_end().contains(' ') {
        return None;
    }
    Some(((start * 10 + digit) * 27_u128.pow(3) + number(end, LETTERS)?) as u32)
}

/// Whether this callsign fits into every message. Others are sent as a hash in some of them.
pub fn is_common(call: &str) -> bool {
    let base = call.strip_suffix("/P").or(call.strip_suffix("/R"));
    common_number(base.unwrap_or(call)).is_some()
}

fn grid_of(n: u32) -> String {
    let letter = |n: u32| char::from(b'A' + (n % 18) as u8);
    format!("{}{}{:02}", letter(n / 1_800), letter(n / 100), n % 100)
}

fn grid_number(grid: &str) -> Option<u32> {
    let [a @ b'A'..=b'R', b @ b'A'..=b'R', c, d] = *grid.as_bytes() else {
        return None;
    };
    let digits = [c, d].map(|c| char::from(c).to_digit(10));
    Some((u32::from(a - b'A') * 18 + u32::from(b - b'A')) * 100 + digits[0]? * 10 + digits[1]?)
}

fn report_number(db: i32) -> u32 {
    let db = db.clamp(-50, 49);
    GRIDS + if db < -30 { db + 136 } else { db + 35 } as u32
}

impl Message {
    /// Reads the lowest [`BITS`] of `bits`. `None` if no program sends this.
    pub fn read(bits: u128, book: &Callbook) -> Option<Self> {
        let mut r = Reader(bits, BITS);
        let kind = bits & 7;
        let below = bits >> 3 & 7;
        Some(match (kind, below) {
            (0, 0) => {
                let text = letters(bits >> 6, FREE, LONGEST_TEXT);
                let text = text.trim();
                if text.is_empty() || bits >> 6 >= 42_u128.pow(LONGEST_TEXT as u32) {
                    return None;
                }
                Self::Text(text.into())
            }
            (0, 1) => {
                let done = r.call(None, book)?;
                let next = r.call(None, book)?;
                let from = book.find(r.take(10) as u32, 10);
                let report = 2 * r.take(5) as i32 - 30;
                Self::Two {
                    done,
                    next,
                    from,
                    report,
                }
            }
            (0, 3 | 4) => {
                let (to, from) = (r.call(None, book)?, r.call(None, book)?);
                let received = if r.flag() { "R " } else { "" };
                let count = r.take(4) + 1 + if below == 4 { 16 } else { 0 };
                let class = char::from(b'A' + r.take(3) as u8);
                let section = SECTIONS.get((r.take(7) as usize).checked_sub(1)?)?;
                Self::Contest {
                    to,
                    from,
                    thanks: false,
                    rest: format!("{received}{count}{class} {section}"),
                }
            }
            (0, 5) => Self::Data(format!("{:X}", bits >> 6)),
            (1 | 2, _) => {
                let stroke = Some(if kind == 1 { "/R" } else { "/P" });
                let to = r.to(stroke, book)?;
                let from = r.call(stroke, book)?;
                let say = r.say()?;
                Self::Contact { to, from, say }
            }
            (3, _) => {
                let thanks = r.flag();
                let (to, from) = (r.call(None, book)?, r.call(None, book)?);
                let received = if r.flag() { "R " } else { "" };
                let strength = r.take(3) + 2;
                let place = r.take(13) as usize;
                let place = match place.checked_sub(8_001) {
                    None if place < 8_000 => format!("{place:04}"),
                    None => return None,
                    Some(i) => (*STATES.get(i)?).into(),
                };
                Self::Contest {
                    to,
                    from,
                    thanks,
                    rest: format!("{received}5{strength}9 {place}"),
                }
            }
            (4, _) => {
                let hashed = book.find(r.take(12) as u32, 12);
                let n = r.take(58);
                if n >= 38_u64.pow(LONGEST as u32) {
                    return None;
                }
                let full = letters(u128::from(n), CALL, LONGEST);
                let full = full.trim();
                if full.len() < 3 || full.contains(' ') {
                    return None;
                }
                let full = Call::Full(full.into());
                let (to, from) = if r.flag() {
                    (full, hashed)
                } else {
                    (hashed, full)
                };
                let say = [Say::Nothing, Say::Rrr, Say::Rr73, Say::Bye][r.take(2) as usize].clone();
                let (to, say) = if r.flag() {
                    (To::Cq(None), Say::Nothing)
                } else {
                    (To::Station(to), say)
                };
                Self::Contact { to, from, say }
            }
            (5, _) => {
                let to = book.find(r.take(12) as u32, 12);
                let from = book.find(r.take(22) as u32, 22);
                let received = if r.flag() { "R " } else { "" };
                let strength = r.take(3) + 52;
                let serial = r.take(11);
                let grid = r.take(25) as u32;
                if grid >= GRIDS * 24 * 24 {
                    return None;
                }
                let small = |n: u32| char::from(b'A' + (n % 24) as u8);
                let place = grid_of(grid / 576);
                let rest = format!(
                    "{received}{strength}{serial:04} {place}{}{}",
                    small(grid / 24),
                    small(grid)
                );
                Self::Contest {
                    to,
                    from,
                    thanks: false,
                    rest,
                }
            }
            _ => return None,
        })
    }

    /// The bits of a usual message or a free text. `None` if it does not fit, or is of a kind that we only read.
    pub fn write(&self) -> Option<u128> {
        match self {
            Self::Text(text) => {
                if text.len() > LONGEST_TEXT || text.is_empty() {
                    return None;
                }
                Some(number(&format!("{text:>LONGEST_TEXT$}"), FREE)? << 6)
            }
            Self::Contact { to, from, say } => {
                common_message(to, from, say).or_else(|| long_message(to, from, say))
            }
            Self::Contest {
                to,
                from,
                thanks,
                rest,
            } => contest_message(to, from, *thanks, rest),
            _ => None,
        }
    }

    /// Reads what somebody typed. A text that is no message of the usual form becomes a free text.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_uppercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let contact = parse_contact(&words).filter(|m| m.write().is_some());
        let contest = || parse_contest(&words).filter(|m| m.write().is_some());
        contact.or_else(contest).or_else(|| {
            let text = Self::Text(words.join(" "));
            text.write().map(|_| text)
        })
    }

    /// Who sent it.
    pub fn from(&self) -> Option<&str> {
        match self {
            Self::Contact { from, .. } | Self::Two { from, .. } | Self::Contest { from, .. } => {
                from.name()
            }
            _ => None,
        }
    }

    /// Whether it is for this callsign.
    pub fn is_for(&self, own: &str) -> bool {
        let is = |call: &Call| call.name().is_some_and(|name| name == own);
        match self {
            Self::Contact { to, .. } => matches!(to, To::Station(call) if is(call)),
            Self::Two { done, next, .. } => is(done) || is(next),
            Self::Contest { to, .. } => is(to),
            _ => false,
        }
    }

    pub fn is_cq(&self) -> bool {
        matches!(self, Self::Contact { to: To::Cq(_), .. })
    }

    /// Where the sender is, if the message says so.
    pub fn grid(&self) -> Option<&str> {
        match self {
            Self::Contact {
                say: Say::Grid(grid, _),
                ..
            } => Some(grid),
            _ => None,
        }
    }

    /// All callsigns that were sent in full.
    pub fn calls(&self) -> impl Iterator<Item = &str> {
        let all = match self {
            Self::Contact { to, from, .. } => {
                let to = match to {
                    To::Station(call) => Some(call),
                    _ => None,
                };
                [to, Some(from), None]
            }
            Self::Two {
                done, next, from, ..
            } => [Some(done), Some(next), Some(from)],
            Self::Contest { to, from, .. } => [Some(to), Some(from), None],
            _ => [None; 3],
        };
        all.into_iter().flatten().filter_map(|call| match call {
            Call::Full(call) => Some(&**call),
            _ => None,
        })
    }
}

/// A callsign, or its hash, with 28 bits, and what follows a stroke.
fn call_number(call: &Call) -> Option<(u32, Option<char>)> {
    let Call::Full(call) = call else {
        return Some((TOKENS + hash(call.name()?)?, None));
    };
    let (base, stroke) = match call.strip_suffix("/P") {
        Some(base) => (base, Some('P')),
        None => match call.strip_suffix("/R") {
            Some(base) => (base, Some('R')),
            None => (&**call, None),
        },
    };
    Some((TOKENS + HASHES + common_number(base)?, stroke))
}

fn common_message(to: &To, from: &Call, say: &Say) -> Option<u128> {
    let (first, one) = match to {
        To::De => (0, None),
        To::Qrz => (1, None),
        To::Cq(None) => (2, None),
        To::Cq(Some(word)) if word.len() == 3 && word.bytes().all(|b| b.is_ascii_digit()) => {
            (3 + word.parse::<u32>().ok()?, None)
        }
        To::Cq(Some(word)) => {
            let fits = (1..=4).contains(&word.len()) && !word.contains(' ');
            let n = number(word, LETTERS).filter(|_| fits)?;
            (1_003 + n as u32, None)
        }
        To::Station(call) => call_number(call)?,
    };
    let (second, two) = call_number(from)?;
    let kind = match (one, two) {
        (Some('P'), None | Some('P')) | (None, Some('P')) => 2,
        (Some('P'), _) | (_, Some('P')) => return None,
        _ => 1,
    };
    let (received, last) = match say {
        Say::Grid(grid, r) => (*r, grid_number(grid)?),
        Say::Nothing => (false, GRIDS + 1),
        Say::Rrr => (false, GRIDS + 2),
        Say::Rr73 => (false, GRIDS + 3),
        Say::Bye => (false, GRIDS + 4),
        Say::Report(db, r) => (*r, report_number(*db)),
    };
    let mut bits = 0;
    for (value, length) in [
        (first, 28),
        (one.is_some().into(), 1),
        (second, 28),
        (two.is_some().into(), 1),
        (received.into(), 1),
        (last, 15),
        (kind, 3),
    ] {
        bits = bits << length | u128::from(value);
    }
    Some(bits)
}

/// One callsign in full, whatever it looks like, and the other one as a hash.
fn long_message(to: &To, from: &Call, say: &Say) -> Option<u128> {
    let say = match say {
        // There is no room for the place.
        Say::Nothing | Say::Grid(_, false) => 0,
        Say::Rrr => 1,
        Say::Rr73 => 2,
        Say::Bye => 3,
        _ => return None,
    };
    let (hashed, full, is_turned, is_cq) = match (to, from) {
        (To::Cq(None), Call::Full(from)) => (0, from, false, true),
        (To::Station(to), Call::Full(from)) => (hash(to.name()?)? >> 10, from, false, false),
        (To::Station(Call::Full(to)), from) => (hash(from.name()?)? >> 10, to, true, false),
        _ => return None,
    };
    if !(3..=LONGEST).contains(&full.len()) {
        return None;
    }
    let full = number(&format!("{full:>LONGEST$}"), CALL)?;
    let bits = u128::from(hashed) << 58 | full;
    let bits = bits << 1 | u128::from(is_turned);
    let bits = bits << 2 | say;
    let bits = bits << 1 | u128::from(is_cq);
    Some(bits << 3 | 4)
}

/// The exchange of Field Day, such as `1D EMA`, or of the RTTY Roundup, such as `579 MA` or `559 0012`. Before it
/// stands an `R` if that of the other station was received.
fn contest_message(to: &Call, from: &Call, thanks: bool, rest: &str) -> Option<u128> {
    let ((to, one), (from, two)) = (call_number(to)?, call_number(from)?);
    if one.is_some() || two.is_some() {
        return None;
    }
    let words: Vec<&str> = rest.split(' ').collect();
    let (received, words) = match words.as_slice() {
        ["R", words @ ..] => (true, words),
        words => (false, words),
    };
    let [first, place] = words else { return None };
    let join = |fields: &[(u32, u32)]| {
        let bits = fields.iter().fold(0, |bits, (value, length)| {
            bits << length | u128::from(*value)
        });
        Some(bits)
    };
    let digits = first.bytes().all(|b| b.is_ascii_digit());
    if let (true, [b'5', strength, b'9']) = (digits, first.as_bytes()) {
        let strength = u32::from(strength - b'0').checked_sub(2)?;
        let place = match STATES.iter().position(|s| s == place) {
            Some(i) => 8_001 + i as u32,
            None => {
                let serial = place.parse().ok().filter(|_| place.len() == 4)?;
                (1..8_000).contains(&serial).then_some(serial)?
            }
        };
        return join(&[
            (thanks.into(), 1),
            (to, 28),
            (from, 28),
            (received.into(), 1),
            (strength, 3),
            (place, 13),
            (3, 3),
        ]);
    }
    if thanks || !first.is_ascii() {
        return None;
    }
    let (count, class) = first.split_at(first.len().checked_sub(1)?);
    let count: u32 = count.parse().ok().filter(|n| (1..=32).contains(n))?;
    let class = class.bytes().next().filter(|c| (b'A'..=b'F').contains(c))?;
    let section = SECTIONS.iter().position(|s| s == place)? as u32 + 1;
    let below = if count > 16 { 4 } else { 3 };
    join(&[
        (to, 28),
        (from, 28),
        (received.into(), 1),
        ((count - 1) % 16, 4),
        (u32::from(class - b'A'), 3),
        (section, 7),
        (below, 3),
        (0, 3),
    ])
}

/// A message of a contest as it is shown: `Q1ABC Q2XYZ R 1D EMA`, or `TU; Q1ABC Q2XYZ 579 MA`.
fn parse_contest(words: &[&str]) -> Option<Message> {
    let (thanks, words) = match words {
        ["TU;", words @ ..] => (true, words),
        words => (false, words),
    };
    let [to, from, rest @ ..] = words else {
        return None;
    };
    Some(Message::Contest {
        to: parse_call(to)?,
        from: parse_call(from)?,
        thanks,
        rest: rest.join(" "),
    })
}

fn parse_call(word: &str) -> Option<Call> {
    let hashed = word.strip_prefix('<').and_then(|w| w.strip_suffix('>'));
    let call = hashed.unwrap_or(word);
    // Every callsign has a digit and a letter.
    let has = |test: fn(&u8) -> bool| call.bytes().any(|b| test(&b));
    let fits = (3..=LONGEST).contains(&call.len())
        && call.chars().all(|c| CALL[1..].contains(c))
        && has(u8::is_ascii_digit)
        && has(u8::is_ascii_uppercase);
    fits.then(|| match hashed {
        Some(call) => Call::Hashed(call.into()),
        None => Call::Full(call.into()),
    })
}

fn parse_contact(words: &[&str]) -> Option<Message> {
    let (to, rest) = match words {
        ["CQ", word, rest @ ..] if !rest.is_empty() && parse_call(word).is_none() => {
            (To::Cq(Some((*word).into())), rest)
        }
        ["CQ", rest @ ..] => (To::Cq(None), rest),
        ["DE", rest @ ..] => (To::De, rest),
        ["QRZ", rest @ ..] => (To::Qrz, rest),
        [call, rest @ ..] => (To::Station(parse_call(call)?), rest),
        [] => return None,
    };
    let (from, rest) = rest.split_first()?;
    let from = parse_call(from)?;
    let report = |text: &str| {
        let is_signed = text.starts_with(['+', '-']);
        text.parse().ok().filter(|_| is_signed)
    };
    let say = match rest {
        [] => Say::Nothing,
        ["RRR"] => Say::Rrr,
        ["RR73"] => Say::Rr73,
        ["73"] => Say::Bye,
        ["R", grid] if grid_number(grid).is_some() => Say::Grid((*grid).into(), true),
        [word] => match (report(word), word.strip_prefix('R').and_then(report)) {
            (Some(db), _) => Say::Report(db, false),
            (_, Some(db)) => Say::Report(db, true),
            _ if grid_number(word).is_some() => Say::Grid((*word).into(), false),
            _ => return None,
        },
        _ => return None,
    };
    Some(Message::contact(to, from, say))
}

impl Message {
    /// A usual message. A callsign that does not fit into it is sent as a hash.
    pub fn contact(to: To, from: Call, say: Say) -> Self {
        let is_long = |call: &Call| matches!(call, Call::Full(call) if !is_common(call));
        let hashed = |call: Call| match call {
            Call::Full(call) => Call::Hashed(call),
            call => call,
        };
        let has_report = matches!(say, Say::Report(..) | Say::Grid(_, true));
        let to_is_long = matches!(&to, To::Station(call) if is_long(call));
        let (to, from) = match to {
            // Only one of them can be sent in full.
            To::Station(to) if has_report => (
                To::Station(if to_is_long { hashed(to) } else { to }),
                if is_long(&from) { hashed(from) } else { from },
            ),
            To::Station(to) if is_long(&from) => (To::Station(hashed(to)), from),
            To::Station(to) if to_is_long => (To::Station(to), hashed(from)),
            to => (to, from),
        };
        // With a long callsign there is no room for the place.
        let say = match say {
            Say::Grid(_, false) if to_is_long || is_long(&from) => Say::Nothing,
            say => say,
        };
        Self::Contact { to, from, say }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is read after it was sent, by somebody who has heard these callsigns.
    fn sent(text: &str, heard: &[&str]) -> String {
        let mut book = Callbook::default();
        heard.iter().for_each(|call| book.add(call));
        let bits = Message::parse(text).expect(text).write().unwrap();
        assert!(bits < 1 << BITS);
        Message::read(bits, &book).expect(text).to_string()
    }

    #[test]
    fn usual_messages_come_back() {
        for text in [
            "CQ Q1ABC JO62",
            "CQ DX Q1ABC JO62",
            "CQ POTA Q1ABC JO62",
            "CQ 145 Q1ABC JO62",
            "CQ 007 Q1ABC JO62",
            "CQ Q1ABC",
            "QRZ Q1ABC",
            "DE Q1ABC RR99",
            "Q1ABC Q22XYZ FN42",
            "Q1ABC Q22XYZ R FN42",
            "Q1ABC Q22XYZ -07",
            "Q1ABC Q22XYZ +00",
            "Q1ABC Q22XYZ +49",
            "Q1ABC Q22XYZ R-30",
            "Q1ABC Q22XYZ R-31",
            "Q1ABC Q22XYZ -50",
            "Q1ABC Q22XYZ RRR",
            "Q1ABC Q22XYZ RR73",
            "Q1ABC Q22XYZ 73",
            "Q1ABC/P Q22XYZ JO62",
            "Q1ABC Q22XYZ/P JO62",
            "Q1ABC/R Q22XYZ/R JO62",
            "CQ 3DA0XY KG53",
            "CQ 3XA1B IJ39",
            "TNX BOB 73 GL",
            "HELLO?",
        ] {
            assert_eq!(sent(text, &[]), text);
        }
        assert_eq!(sent(" cq  q1abc jo62", &[]), "CQ Q1ABC JO62");
    }

    #[test]
    fn long_callsigns_are_sent_once_and_then_as_a_hash() {
        let heard = ["Q0/Q1ABC", "Q22XYZ"];
        for (text, read) in [
            ("CQ Q0/Q1ABC", "CQ Q0/Q1ABC"),
            ("CQ Q0/Q1ABC JO62", "CQ Q0/Q1ABC"),
            ("Q0/Q1ABC Q22XYZ JO62", "Q0/Q1ABC <Q22XYZ>"),
            ("Q22XYZ Q0/Q1ABC -10", "Q22XYZ <Q0/Q1ABC> -10"),
            ("Q0/Q1ABC Q22XYZ R-10", "<Q0/Q1ABC> Q22XYZ R-10"),
            ("Q22XYZ Q0/Q1ABC RR73", "<Q22XYZ> Q0/Q1ABC RR73"),
            ("Q0/Q1ABC Q22XYZ 73", "Q0/Q1ABC <Q22XYZ> 73"),
        ] {
            assert_eq!(sent(text, &heard), read);
        }
        assert_eq!(sent("Q22XYZ Q0/Q1ABC -10", &[]), "Q22XYZ <...> -10");
    }

    /// The bits of messages that other programs send, from the description of the protocol and its test programs.
    #[test]
    fn numbers_are_those_of_the_protocol() {
        assert_eq!(
            common_number("K1ABC").map(|n| n + TOKENS + HASHES),
            Some(10_214_965)
        );
        assert_eq!(grid_number("AA00"), Some(0));
        assert_eq!(grid_number("RR99"), Some(GRIDS - 1));
        // "CQ" is 2, and "CQ DX" is the text as a number.
        assert_eq!(1_003 + number("DX", LETTERS).unwrap(), 1_135);
    }

    /// Puts fields together, first the value and then its length.
    fn join(fields: &[(u32, u32)]) -> u128 {
        let bits = (fields.iter()).fold(0, |bits, (value, n)| bits << n | u128::from(*value));
        assert_eq!(fields.iter().map(|f| f.1).sum::<u32>(), BITS);
        bits
    }

    #[test]
    fn messages_of_contests_and_expeditions_are_read() {
        let call = |call: &str| (TOKENS + HASHES + common_number(call).unwrap(), 28);
        let (a, b) = (call("Q1ABC"), call("Q22XYZ"));
        let mut book = Callbook::default();
        for call in ["Q9/Q7X", "Q1ABC", "Q22XYZ/P"] {
            book.add(call);
        }
        let part = |call: &str, bits: u32| (hash(call).unwrap() >> (22 - bits), bits);
        let read = |fields: &[(u32, u32)]| {
            Message::read(join(fields), &book).map(|message| message.to_string())
        };
        let two = [a, b, part("Q9/Q7X", 10), (11, 5), (1, 3), (0, 3)];
        assert_eq!(read(&two).unwrap(), "Q1ABC RR73; Q22XYZ <Q9/Q7X> -08");
        let field = [a, b, (1, 1), (5, 4), (0, 3), (76, 7), (3, 3), (0, 3)];
        assert_eq!(read(&field).unwrap(), "Q1ABC Q22XYZ R 6A WI");
        let large = [a, b, (0, 1), (1, 4), (1, 3), (84, 7), (4, 3), (0, 3)];
        assert_eq!(read(&large).unwrap(), "Q1ABC Q22XYZ 18B DX");
        let state = [(1, 1), a, b, (1, 1), (5, 3), (8_021, 13), (3, 3)];
        assert_eq!(read(&state).unwrap(), "TU; Q1ABC Q22XYZ R 579 MA");
        let serial = [(0, 1), a, b, (0, 1), (7, 3), (13, 13), (3, 3)];
        assert_eq!(read(&serial).unwrap(), "Q1ABC Q22XYZ 599 0013");
        let place = grid_number("IO91").unwrap() * 576 + 13 * 24 + 15;
        let (to, from) = (part("Q1ABC", 12), part("Q22XYZ/P", 22));
        let vhf = [to, from, (1, 1), (7, 3), (3, 11), (place, 25), (5, 3)];
        assert_eq!(read(&vhf).unwrap(), "<Q1ABC> <Q22XYZ/P> R 590003 IO91NP");
        let data = [(0x12, 31), (0x3456, 20), (0x789a, 20), (5, 3), (0, 3)];
        assert_eq!(read(&data).unwrap(), "1203456 0789A".replace(' ', ""));
    }

    #[test]
    fn nonsense_is_not_a_message() {
        let book = Callbook::default();
        for bits in [0, 7, 6, 1 << 76 | 6, 0b010 << 3, u128::MAX >> 51] {
            assert_eq!(Message::read(bits, &book), None, "{bits:x}");
        }
        for text in ["", "THIS IS TOO LONG", "Q1ABC Q2XYZ HELLO", "ÄÖÜ"] {
            assert_eq!(Message::parse(text), None, "{text}");
        }
    }

    /// Whatever noise makes of the bits, reading them does not fail.
    #[test]
    fn any_bits_can_be_read() {
        let book = Callbook::default();
        let mut state = 1_u128;
        for _ in 0..200_000 {
            state = state.wrapping_mul(0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645) + 1;
            let bits = state >> 51;
            if let Some(message) = Message::read(bits, &book) {
                assert!(!message.to_string().is_empty());
                _ = message.write();
            }
        }
    }

    #[test]
    fn says_whom_it_is_for_and_who_sent_it() {
        let cq = Message::parse("CQ DX Q1ABC JO62").unwrap();
        assert!(cq.is_cq() && !cq.is_for("Q1ABC"));
        assert_eq!((cq.from(), cq.grid()), (Some("Q1ABC"), Some("JO62")));
        let answer = Message::parse("Q1ABC Q22XYZ -07").unwrap();
        assert!(!answer.is_cq() && answer.is_for("Q1ABC"));
        assert_eq!(answer.calls().collect::<Vec<_>>(), ["Q1ABC", "Q22XYZ"]);
        let text = Message::parse("HELLO").unwrap();
        assert_eq!((text.from(), text.grid()), (None, None));
    }

    #[test]
    fn the_callbook_forgets_the_oldest() {
        let mut book = Callbook::default();
        for i in 0..KNOWN + 1 {
            book.add(&format!("Q0/{i}"));
        }
        assert_eq!(book.known.len(), KNOWN);
        assert_eq!(book.find(hash("Q0/0").unwrap(), 22), Call::Unknown);
        let known = Call::Hashed("Q0/1".into());
        assert_eq!(book.find(hash("Q0/1").unwrap(), 22), known);
    }
}
