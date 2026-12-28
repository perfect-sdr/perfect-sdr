// SPDX-License-Identifier: MPL-2.0

//! What a command looks like, as written in the file of a radio, for example `FA{n:11};` or `05 {f:5}`.
//!
//! | Written     | Meaning |
//! |-------------|---------|
//! | `{n:11}`    | a number with this many digits, `{n}` with as many as it needs |
//! | `{s:5}`     | a number with its sign, this long in all |
//! | `{d:5}`     | the same with one digit behind a point |
//! | `{+n:5}`    | the same with the digit 0 for + and 1 for - in front |
//! | `{f:5}`     | a number in bytes of two decimal digits each, the last digits first; `{f}` takes 5 bytes, or 6 from 10 GHz |
//! | `{b:2}`     | the same with the first digits first |
//! | `{f+:3}`, `{b+:3}` | the same two with a byte behind them, 00 for + and 01 for -, this long in all |
//! | `{x:4}`     | a number as plain bytes, the first one first |
//! | `{low}`     | the lower half of a byte, as a number |
//! | `{c:1}`     | the code of a mode or a choice; several of them take its parts one after the other |
//! | `{bit:7}`   | one bit of a byte, as the code `0` or `1` |
//! | `{t:24}`    | text, filled up with blanks; `{t}` just the text |
//! | `{v}`       | the value of a menu item: text, or bytes for radios that speak in bytes |
//! | `{?:3}`     | this many characters that do not matter |
//! | `{*}`       | whatever follows |

/// A part of a code that is not sent, and fits everything that is received.
const ANY: &str = "-";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Digits {
    Text,
    Signed,
    /// The same with one digit behind a point.
    Tenths,
    /// Its sign is a digit in front of it.
    SignFirst,
    /// Two digits in every byte.
    LastFirst,
    FirstFirst,
    /// The same with a byte for the sign at the end.
    LastFirstSigned,
    FirstFirstSigned,
    Binary,
    LowHalf,
}

#[derive(Clone, PartialEq, Debug)]
enum Piece {
    Bytes(Vec<u8>),
    Number(Digits, Option<usize>),
    Code(usize),
    Bit(u8),
    Text(Option<usize>),
    Value,
    Skip(usize),
    Rest,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pattern {
    pieces: Vec<Piece>,
    /// Written in hexadecimal digits, and so are its codes.
    hex: bool,
}

/// What goes into a pattern, or was found in it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Content {
    pub number: Option<f64>,
    /// The parts of the code.
    pub code: Vec<String>,
    pub text: String,
}

impl Content {
    pub fn number(number: f64) -> Self {
        Self {
            number: Some(number),
            ..Default::default()
        }
    }

    pub fn code(code: &str) -> Self {
        Self {
            code: code.split(' ').map(str::to_string).collect(),
            ..Default::default()
        }
    }
}

/// Whether a code from the file of a radio is what was received.
pub fn same_code(written: &str, received: &[String]) -> bool {
    let mut parts = written.split(' ');
    received.iter().all(|r| {
        parts
            .next()
            .is_some_and(|p| p == ANY || p.eq_ignore_ascii_case(r))
    }) && parts.next().is_none()
}

fn hex(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    let (pairs, rest) = digits.as_chunks::<2>();
    rest.is_empty()
        .then(|| pairs.iter().map(|[a, b]| a * 16 + b).collect())
}

/// Two decimal digits in every byte, the last ones first.
pub fn to_digits(mut number: u64, length: usize) -> Vec<u8> {
    (0..length)
        .map(|_| {
            let two = (number % 100) as u8;
            number /= 100;
            two / 10 * 16 + two % 10
        })
        .collect()
}

pub fn from_digits(bytes: impl DoubleEndedIterator<Item = u8>) -> Option<u64> {
    bytes.rev().try_fold(0u64, |number, byte| {
        let (tens, ones) = (byte >> 4, byte & 15);
        (tens < 10 && ones < 10)
            .then(|| {
                number
                    .checked_mul(100)?
                    .checked_add(u64::from(tens * 10 + ones))
            })
            .flatten()
    })
}

impl Pattern {
    pub fn read(text: &str, is_hex: bool) -> Result<Self, String> {
        let wrong = |what: &str| {
            format!(
                "\"{what}\" in \"{}\" is not understood",
                text.escape_debug()
            )
        };
        let mut pieces = Vec::new();
        let mut left = text;
        while !left.is_empty() {
            let at = left.find('{').unwrap_or(left.len());
            let (plain, rest) = left.split_at(at);
            let bytes = match is_hex {
                true => hex(plain).ok_or_else(|| wrong(plain))?,
                false => plain.as_bytes().to_vec(),
            };
            if !bytes.is_empty() {
                pieces.push(Piece::Bytes(bytes));
            }
            let Some(inner) = rest.strip_prefix('{') else {
                break;
            };
            let (inner, after) = inner.split_once('}').ok_or_else(|| wrong(rest))?;
            left = after;
            let (kind, width) = inner.split_once(':').unwrap_or((inner, ""));
            let width = match width {
                "" => None,
                w => Some(w.parse::<usize>().map_err(|_| wrong(inner))?),
            };
            let number = |digits| Piece::Number(digits, width);
            pieces.push(match kind {
                "n" => number(Digits::Text),
                "s" => number(Digits::Signed),
                "d" => number(Digits::Tenths),
                "+n" if width.is_some_and(|w| w > 1) => number(Digits::SignFirst),
                "f+" if width.is_some_and(|w| w > 1) => number(Digits::LastFirstSigned),
                "b+" if width.is_some_and(|w| w > 1) => number(Digits::FirstFirstSigned),
                "f" => number(Digits::LastFirst),
                "b" => number(Digits::FirstFirst),
                "x" if width.is_some_and(|w| w <= 8) => number(Digits::Binary),
                "low" => Piece::Number(Digits::LowHalf, Some(1)),
                "c" => Piece::Code(width.unwrap_or(1)),
                "bit" => Piece::Bit(width.filter(|w| *w < 8).ok_or_else(|| wrong(inner))? as u8),
                "t" => Piece::Text(width),
                "v" => Piece::Value,
                "?" => Piece::Skip(width.unwrap_or(1)),
                "*" => Piece::Rest,
                _ => return Err(wrong(inner)),
            });
        }
        Ok(Self {
            pieces,
            hex: is_hex,
        })
    }

    /// How long an answer is at least, and what it begins with.
    pub fn start(&self) -> (&[u8], usize) {
        let first = match self.pieces.first() {
            Some(Piece::Bytes(bytes)) => bytes.as_slice(),
            _ => &[],
        };
        (first, self.length())
    }

    pub fn length(&self) -> usize {
        self.pieces
            .iter()
            .map(|p| match p {
                Piece::Bytes(bytes) => bytes.len(),
                Piece::Number(_, width) => width.unwrap_or(1),
                Piece::Code(width) | Piece::Skip(width) => *width,
                Piece::Bit(_) => 1,
                Piece::Text(width) => width.unwrap_or(0),
                Piece::Value | Piece::Rest => 0,
            })
            .sum()
    }

    /// The command with this content, or nothing if it does not fit.
    pub fn write(&self, content: &Content) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        // A code with fewer parts than places repeats its last one.
        let mut codes = content
            .code
            .iter()
            .chain(content.code.last().into_iter().cycle());
        for piece in &self.pieces {
            match piece {
                Piece::Bytes(bytes) => out.extend(bytes),
                Piece::Number(digits, width) => {
                    let number = match digits {
                        Digits::Tenths => (content.number? * 10.0).round() / 10.0,
                        _ => content.number?.round(),
                    };
                    out.extend(write_number(number, *digits, *width)?);
                }
                Piece::Code(_) => {
                    let code = codes.next()?;
                    if code == ANY {
                        return None;
                    }
                    match self.hex {
                        true => out.extend(hex(code)?),
                        false => out.extend(code.bytes()),
                    }
                }
                Piece::Text(width) => {
                    let text = content.text.as_bytes();
                    if width.is_some_and(|w| w < text.len()) {
                        return None;
                    }
                    out.extend(text);
                    out.resize(out.len() + width.map_or(0, |w| w - text.len()), b' ');
                }
                Piece::Value => match self.hex {
                    true => out.extend(hex(&content.text)?),
                    false => out.extend(content.text.bytes()),
                },
                Piece::Bit(_) | Piece::Skip(_) | Piece::Rest => return None,
            }
        }
        Some(out)
    }

    /// What is in an answer, if it is one to this question.
    pub fn find(&self, mut bytes: &[u8]) -> Option<Content> {
        let mut found = Content::default();
        let mut pieces = self.pieces.iter().peekable();
        while let Some(piece) = pieces.next() {
            let here = bytes;
            let mut take = |count: usize| -> Option<&[u8]> {
                let (taken, rest) = bytes.split_at_checked(count)?;
                bytes = rest;
                Some(taken)
            };
            match piece {
                Piece::Bytes(expected) => {
                    if take(expected.len())? != expected {
                        return None;
                    }
                }
                Piece::Number(digits, width) => {
                    let width = width.unwrap_or_else(|| free(*digits, here));
                    found.number = Some(find_number(take(width)?, *digits)?);
                }
                Piece::Code(width) => {
                    let part = take(*width)?;
                    found.code.push(match self.hex {
                        true => part.iter().map(|b| format!("{b:02X}")).collect(),
                        false => String::from_utf8_lossy(part).into_owned(),
                    });
                }
                Piece::Bit(bit) => {
                    let byte = take(1)?[0];
                    found.code.push((byte >> bit & 1).to_string());
                }
                Piece::Text(width) => {
                    let end = match (width, pieces.peek()) {
                        (Some(width), _) => *width,
                        (None, Some(Piece::Bytes(next))) => {
                            here.iter().position(|b| Some(b) == next.first())?
                        }
                        _ => here.len(),
                    };
                    found.text = String::from_utf8_lossy(take(end)?).trim().to_string();
                }
                Piece::Value => {
                    // What ends the command does not belong to it.
                    let behind = match pieces.peek() {
                        Some(Piece::Bytes(next)) => next.len(),
                        _ => 0,
                    };
                    let value = take(here.len().checked_sub(behind)?)?;
                    found.text = match self.hex {
                        true => value
                            .iter()
                            .map(|b| format!("{b:02X}"))
                            .collect::<Vec<_>>()
                            .join(" "),
                        false => String::from_utf8_lossy(value).into_owned(),
                    };
                }
                Piece::Skip(count) => {
                    take(*count)?;
                }
                Piece::Rest => return Some(found),
            }
        }
        bytes.is_empty().then_some(found)
    }
}

/// How many characters a number without a fixed length takes.
fn free(digits: Digits, bytes: &[u8]) -> usize {
    match digits {
        Digits::Text | Digits::Signed | Digits::Tenths => bytes
            .iter()
            .take_while(|b| b.is_ascii_digit() || b"+-.".contains(b))
            .count(),
        _ => bytes.len(),
    }
}

fn write_number(number: f64, digits: Digits, width: Option<usize>) -> Option<Vec<u8>> {
    let plain = match digits {
        Digits::SignFirst => Some(Digits::Text),
        Digits::LastFirstSigned => Some(Digits::LastFirst),
        Digits::FirstFirstSigned => Some(Digits::FirstFirst),
        _ => None,
    };
    if let Some(plain) = plain {
        let mut bytes = write_number(number.abs(), plain, Some(width?.checked_sub(1)?))?;
        let minus = u8::from(number < 0.0);
        match digits {
            Digits::SignFirst => bytes.insert(0, b'0' + minus),
            _ => bytes.push(minus),
        }
        return Some(bytes);
    }
    if !number.is_finite()
        || (number < 0.0 && !matches!(digits, Digits::Signed | Digits::Tenths))
        || number.abs() > 1e15
    {
        return None;
    }
    let whole = number.abs() as u64;
    let bytes = |usual| {
        let width = width.unwrap_or(usual);
        // Two digits for every byte.
        let room = 100u64.checked_pow(width as u32).unwrap_or(u64::MAX);
        (whole < room).then(|| to_digits(whole, width))
    };
    Some(match digits {
        Digits::Text => format!("{whole:0width$}", width = width.unwrap_or(1)).into_bytes(),
        Digits::Signed => {
            let sign = if number < 0.0 { '-' } else { '+' };
            let width = width.unwrap_or(2).saturating_sub(1);
            format!("{sign}{whole:0width$}").into_bytes()
        }
        Digits::Tenths => {
            let width = width?;
            format!("{number:+0width$.1}").into_bytes()
        }
        Digits::LastFirst => bytes(if whole >= 10_000_000_000 { 6 } else { 5 })?,
        Digits::FirstFirst => {
            let mut bytes = bytes(2)?;
            bytes.reverse();
            bytes
        }
        Digits::Binary => {
            let width = width?;
            let all = whole.to_be_bytes();
            let (over, bytes) = all.split_at(8 - width);
            if over.iter().any(|b| *b != 0) {
                return None;
            }
            bytes.to_vec()
        }
        _ => return None,
    })
    .filter(|b| width.is_none_or(|w| b.len() == w))
}

fn find_number(bytes: &[u8], digits: Digits) -> Option<f64> {
    match digits {
        Digits::Text | Digits::Signed | Digits::Tenths => std::str::from_utf8(bytes)
            .ok()?
            // Some radios fill up with blanks.
            .replace(' ', "")
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite()),
        Digits::SignFirst => {
            let (sign, rest) = bytes.split_first()?;
            let number = find_number(rest, Digits::Text)?;
            Some(if *sign == b'1' { -number } else { number })
        }
        Digits::LastFirstSigned | Digits::FirstFirstSigned => {
            let (sign, rest) = bytes.split_last()?;
            let plain = match digits {
                Digits::LastFirstSigned => Digits::LastFirst,
                _ => Digits::FirstFirst,
            };
            let number = find_number(rest, plain)?;
            Some(if *sign == 1 { -number } else { number })
        }
        Digits::LastFirst => from_digits(bytes.iter().copied()).map(|n| n as f64),
        Digits::FirstFirst => from_digits(bytes.iter().rev().copied()).map(|n| n as f64),
        Digits::Binary => Some(bytes.iter().fold(0.0, |n, b| n * 256.0 + f64::from(*b))),
        Digits::LowHalf => bytes.first().map(|b| f64::from(b & 15)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(pattern: &str) -> Pattern {
        Pattern::read(pattern, false).unwrap()
    }

    fn bytes(pattern: &str) -> Pattern {
        Pattern::read(pattern, true).unwrap()
    }

    #[test]
    fn numbers_come_back_as_they_went() {
        let level = text("SS04{d:5};");
        for (number, sent) in [
            (-10.5, "SS04-10.5;"),
            (0.0, "SS04+00.0;"),
            (30.0, "SS04+30.0;"),
        ] {
            let bytes = level.write(&Content::number(number)).unwrap();
            assert_eq!(String::from_utf8_lossy(&bytes), sent);
            assert_eq!(level.find(&bytes).unwrap().number, Some(number));
        }
        for (pattern, number, written) in [
            (text("FA{n:11};"), 14_074_000.0, b"FA00014074000;".to_vec()),
            (text("*AF{n}\r"), 7_100_000.0, b"*AF7100000\r".to_vec()),
            (text("RO{s:5};"), -120.0, b"RO-0120;".to_vec()),
            (text("RO{s:5};"), 40.0, b"RO+0040;".to_vec()),
            (text("RF{+n:5};"), -120.0, b"RF10120;".to_vec()),
            (text("RF{+n:5};"), 9999.0, b"RF09999;".to_vec()),
            (bytes("21 00 {f+:3}"), -120.0, vec![0x21, 0, 0x20, 1, 1]),
            (bytes("21 00 {f+:3}"), 9999.0, vec![0x21, 0, 0x99, 0x99, 0]),
            (bytes("{b+:3}"), -1050.0, vec![0x10, 0x50, 1]),
            (
                bytes("05 {f:5}"),
                14_074_000.0,
                vec![5, 0, 0x40, 7, 0x14, 0],
            ),
            (
                bytes("05 {f}"),
                10_368_100_000.0,
                vec![5, 0, 0, 0x10, 0x68, 3, 1],
            ),
            (bytes("14 0A {b:2}"), 128.0, vec![0x14, 0x0a, 1, 0x28]),
            (bytes("{b:4} 01"), 14_200_000.0, vec![0x14, 0x20, 0, 0, 1]),
            (
                text("*A{x:4}\r"),
                14_250_000.0,
                vec![b'*', b'A', 0, 0xd9, 0x70, 0x10, 13],
            ),
        ] {
            assert_eq!(
                pattern.write(&Content::number(number)).unwrap(),
                written,
                "{pattern:?}"
            );
            assert_eq!(pattern.find(&written).unwrap().number, Some(number));
            assert!(pattern.length() <= written.len());
        }
    }

    #[test]
    fn what_does_not_fit_is_not_sent() {
        for (pattern, number) in [
            (text("PC{n:3};"), 1000.0),
            (text("PC{n:3};"), -1.0),
            (text("PC{n:3};"), f64::NAN),
            (text("*A{x:2}"), 70_000.0),
            (bytes("{b:1}"), 100.0),
        ] {
            assert_eq!(pattern.write(&Content::number(number)), None, "{number}");
        }
        let too_long = Content {
            text: "CQ CQ".into(),
            ..Default::default()
        };
        assert_eq!(text("KY {t:4};").write(&too_long), None);
        assert_eq!(text("KY {t:6};").write(&too_long).unwrap(), b"KY CQ CQ ;");
        assert_eq!(text("KY {t};").write(&too_long).unwrap(), b"KY CQ CQ;");
    }

    #[test]
    fn codes_have_parts() {
        let mode = bytes("26 00 {c:1} {c:1}");
        assert_eq!(
            mode.write(&Content::code("01 01")).unwrap(),
            [0x26, 0, 1, 1]
        );
        let found = bytes("26 00 {c:1} {c:1} {*}")
            .find(&[0x26, 0, 1, 1, 2])
            .unwrap();
        assert!(same_code("01 01", &found.code));
        assert!(same_code("01 -", &found.code));
        assert!(!same_code("01 00", &found.code) && !same_code("01", &found.code));
        let bit = bytes("{bit:7}");
        assert_eq!(bit.find(&[0x80]).unwrap().code, ["1"]);
        assert_eq!(bytes("{low}").find(&[0x2a]).unwrap().number, Some(10.0));
        // A part that is left out sends nothing at all.
        assert_eq!(text("DA{c:1};").write(&Content::code("-")), None);
    }

    #[test]
    fn answers_to_something_else_are_not_taken() {
        let pattern = text("FA{n:11};");
        for wrong in [
            "FB00014074000;",
            "FA0001407400;",
            "FA000140740000;",
            "FA0001407x000;",
            "?;",
        ] {
            assert_eq!(pattern.find(wrong.as_bytes()), None, "{wrong}");
        }
        let long = text("IF{n:11}{?:15}{c:1}{*}");
        let found = long.find(b"IF00014195000     +0000000001 30000080;");
        assert_eq!(found.unwrap().number, Some(14_195_000.0));
        // A memory without content.
        assert_eq!(bytes("03 {f}").find(&[3, 0xff]), None);
    }

    #[test]
    fn the_value_of_a_menu_item() {
        let content = |number: f64, value: &str| Content {
            number: Some(number),
            text: value.into(),
            ..Default::default()
        };
        let menu = text("EX{n:3}0000{v};");
        assert_eq!(
            menu.write(&content(5.0, "12")).unwrap(),
            b"EX005000012;".to_vec()
        );
        assert_eq!(menu.find(b"EX0050000 5;").unwrap(), content(5.0, " 5"));
        let menu = bytes("1A 05 {b:2} {v}");
        assert_eq!(
            menu.write(&content(189.0, "02 55")).unwrap(),
            [0x1a, 5, 1, 0x89, 2, 0x55]
        );
        assert_eq!(
            menu.find(&[0x1a, 5, 1, 0x89, 9]).unwrap(),
            content(189.0, "09")
        );
        assert_eq!(menu.write(&content(1.0, "0")), None);
    }

    #[test]
    fn mistakes_in_a_file_are_found() {
        for (pattern, hex) in [
            ("FA{n:x};", false),
            ("{q}", false),
            ("FA{n", false),
            ("0G", true),
            ("012", true),
            ("{bit:9}", true),
            ("{+n}", false),
            ("{f+:1}", true),
        ] {
            assert!(Pattern::read(pattern, hex).is_err(), "{pattern}");
        }
    }
}
