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
//! | `{f-:3}`    | the same as `{f+:3}` with FF for - |
//! | `{fb:4}`    | the same as `{b:4}`, but the very first digit goes up to F, which is 15 |
//! | `{x:4}`     | a number as plain bytes, the first one first |
//! | `{sx:2}`    | the same with a sign, as computers count (FF FF is -1) |
//! | `{h:2}`     | a number in this many hexadecimal digits, as text |
//! | `{low}`     | the lower half of a byte, as a number |
//! | `{c:1}`     | the code of a mode or a choice; several of them take its parts one after the other |
//! | `{cx}`      | the same as one byte, written in the file as two hexadecimal digits, for radios with commands of text |
//! | `{bit:7}`   | one bit of a byte, as the code `0` or `1` |
//! | `{bits:1F}` | the same bits as a number |
//! | `{mask:E0}` | the bits of a byte that are set in this mask, as a code of two hexadecimal digits |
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
    /// The same with a byte at the end, which is this one below 0 and otherwise 0.
    LastFirstSigned(u8),
    FirstFirstSigned(u8),
    /// The first digits first, and the very first one may need more than nine.
    FirstFirstWide,
    Binary,
    /// Some bits of a byte.
    Bits(u8),
    BinarySigned,
    Hexadecimal,
    LowHalf,
}

#[derive(Clone, PartialEq, Debug)]
enum Piece {
    Bytes(Vec<u8>),
    Number(Digits, Option<usize>),
    Code(usize),
    ByteCode,
    Bit(u8),
    Mask(u8),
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
            // A bit is only one digit, also where everything else has two.
            .is_some_and(|p| {
                p == ANY || p.eq_ignore_ascii_case(r) || p.strip_prefix('0') == Some(r)
            })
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
            let mask = u8::from_str_radix(width, 16);
            let width = match width {
                "" => None,
                _ if matches!(kind, "mask" | "bits") => None,
                w => Some(w.parse::<usize>().map_err(|_| wrong(inner))?),
            };
            let number = |digits| Piece::Number(digits, width);
            pieces.push(match kind {
                "n" => number(Digits::Text),
                "s" => number(Digits::Signed),
                "d" => number(Digits::Tenths),
                "+n" if width.is_some_and(|w| w > 1) => number(Digits::SignFirst),
                "f+" if width.is_some_and(|w| w > 1) => number(Digits::LastFirstSigned(1)),
                "b+" if width.is_some_and(|w| w > 1) => number(Digits::FirstFirstSigned(1)),
                "f" => number(Digits::LastFirst),
                "b" => number(Digits::FirstFirst),
                "f-" if width.is_some_and(|w| w > 1) => number(Digits::LastFirstSigned(0xff)),
                "sx" if width.is_some_and(|w| (1..=6).contains(&w)) => number(Digits::BinarySigned),
                "h" if width.is_some_and(|w| w <= 8) => number(Digits::Hexadecimal),
                "fb" if width.is_some_and(|w| (1..=6).contains(&w)) => {
                    number(Digits::FirstFirstWide)
                }
                "x" if width.is_some_and(|w| w <= 8) => number(Digits::Binary),
                "low" => Piece::Number(Digits::LowHalf, Some(1)),
                "c" => Piece::Code(width.unwrap_or(1)),
                "cx" => Piece::ByteCode,
                "bit" => Piece::Bit(width.filter(|w| *w < 8).ok_or_else(|| wrong(inner))? as u8),
                "bits" => match mask {
                    Ok(mask @ 1..) => Piece::Number(Digits::Bits(mask), Some(1)),
                    _ => return Err(wrong(inner)),
                },
                "mask" => Piece::Mask(mask.map_err(|_| wrong(inner))?),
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
                Piece::ByteCode | Piece::Bit(_) | Piece::Mask(_) => 1,
                Piece::Text(width) => width.unwrap_or(0),
                Piece::Value | Piece::Rest => 0,
            })
            .sum()
    }

    /// Whether it has a place for the code of a mode or a choice.
    pub fn has_code(&self) -> bool {
        self.pieces
            .iter()
            .any(|p| matches!(p, Piece::Code(_) | Piece::ByteCode))
    }

    /// Whether more may follow behind what it describes.
    pub fn is_open(&self) -> bool {
        self.pieces.last() == Some(&Piece::Rest)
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
                Piece::ByteCode => out.extend(hex(codes.next()?)?),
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
                Piece::Bit(_) | Piece::Mask(_) | Piece::Skip(_) | Piece::Rest => return None,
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
                Piece::ByteCode => found.code.push(format!("{:02X}", take(1)?[0])),
                Piece::Bit(bit) => {
                    let byte = take(1)?[0];
                    found.code.push((byte >> bit & 1).to_string());
                }
                Piece::Mask(mask) => {
                    let byte = take(1)?[0];
                    found.code.push(format!("{:02X}", byte & mask));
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
        Digits::LastFirstSigned(_) => Some(Digits::LastFirst),
        Digits::FirstFirstSigned(_) => Some(Digits::FirstFirst),
        _ => None,
    };
    if let Some(plain) = plain {
        let mut bytes = write_number(number.abs(), plain, Some(width?.checked_sub(1)?))?;
        match digits {
            Digits::LastFirstSigned(minus) | Digits::FirstFirstSigned(minus) => {
                bytes.push(if number < 0.0 { minus } else { 0 })
            }
            _ => bytes.insert(0, b'0' + u8::from(number < 0.0)),
        }
        return Some(bytes);
    }
    let signed = matches!(
        digits,
        Digits::Signed | Digits::Tenths | Digits::BinarySigned
    );
    if !number.is_finite() || (number < 0.0 && !signed) || number.abs() > 1e15 {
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
        Digits::BinarySigned => {
            let width = width?;
            let half = 1i64 << (8 * width - 1);
            let number = number as i64;
            (-half..half)
                .contains(&number)
                .then(|| number.to_be_bytes()[8 - width..].to_vec())?
        }
        Digits::FirstFirstWide => {
            let width = width?;
            let unit = 10u64.pow(2 * width as u32 - 1);
            let first = u8::try_from(whole / unit).ok().filter(|f| *f < 16)?;
            let mut bytes = to_digits(whole % unit, width);
            bytes.reverse();
            bytes[0] |= first << 4;
            bytes
        }
        Digits::Hexadecimal => format!("{whole:0width$X}", width = width?).into_bytes(),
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
        Digits::LastFirstSigned(_) | Digits::FirstFirstSigned(_) => {
            let (sign, rest) = bytes.split_last()?;
            let plain = match digits {
                Digits::LastFirstSigned(_) => Digits::LastFirst,
                _ => Digits::FirstFirst,
            };
            let number = find_number(rest, plain)?;
            Some(if *sign == 0 { number } else { -number })
        }
        Digits::LastFirst => from_digits(bytes.iter().copied()).map(|n| n as f64),
        Digits::FirstFirst => from_digits(bytes.iter().rev().copied()).map(|n| n as f64),
        Digits::BinarySigned => {
            let all = bytes.iter().fold(0i64, |n, b| n << 8 | i64::from(*b));
            let half = 1i64 << (8 * bytes.len()).checked_sub(1)?;
            Some((if all >= half { all - 2 * half } else { all }) as f64)
        }
        Digits::Hexadecimal => u32::from_str_radix(std::str::from_utf8(bytes).ok()?, 16)
            .ok()
            .map(f64::from),
        Digits::Binary => Some(bytes.iter().fold(0.0, |n, b| n * 256.0 + f64::from(*b))),
        Digits::Bits(mask) => bytes
            .first()
            .map(|b| f64::from((b & mask) >> mask.trailing_zeros())),
        Digits::FirstFirstWide => {
            let (first, rest) = bytes.split_first()?;
            let low = std::iter::once(first & 15).chain(rest.iter().copied());
            let number = from_digits(low.rev())? as f64;
            let unit = 10f64.powi(2 * bytes.len() as i32 - 1);
            Some(number + f64::from(first >> 4) * unit)
        }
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
            (bytes("{f-:3} 01 09"), -1230.0, vec![0x30, 0x12, 0xff, 1, 9]),
            (bytes("{f+:3} 01 09"), -50.0, vec![0x50, 0, 1, 1, 9]),
            (bytes("{f-:3} 01 09"), 350.0, vec![0x50, 3, 0, 1, 9]),
            (bytes("{fb:4} 01"), 129_500_000.0, vec![0xc9, 0x50, 0, 0, 1]),
            (bytes("{fb:4} 01"), 14_500_000.0, vec![0x14, 0x50, 0, 0, 1]),
            (bytes("{sx:2}"), -999.0, vec![0xfc, 0x19]),
            (bytes("{sx:2}"), 999.0, vec![3, 0xe7]),
            (text("J40{h:2}\r\n"), 175.0, b"J40AF\r\n".to_vec()),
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
            (bytes("{f-:3}"), 10_000.0),
            (bytes("{f:2}"), -1.0),
            (bytes("{sx:1}"), 128.0),
            (bytes("{fb:4}"), 160_000_000.0),
            (text("{h:2}"), 256.0),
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
        let masked = bytes("{?}{mask:07}{?}").find(&[1, 0xfa, 2]).unwrap();
        assert!(same_code("02", &masked.code));
        assert_eq!(bytes("{bits:38}").find(&[0x2f]).unwrap().number, Some(5.0));
        assert_eq!(bytes("{low}").find(&[0x2a]).unwrap().number, Some(10.0));
        // A part that is left out sends nothing at all.
        assert_eq!(text("DA{c:1};").write(&Content::code("-")), None);
    }

    #[test]
    fn a_code_can_be_one_byte_of_a_text() {
        // The byte 2D is the character "-", which is not the part that fits everything.
        for (code, byte) in [("2D", b'-'), ("0D", b'\r'), ("20", b' ')] {
            let agc = text("*C1G{cx}\r");
            let sent = [b"*C1G".as_slice(), &[byte], b"\r"].concat();
            assert_eq!(agc.write(&Content::code(code)).unwrap(), sent);
            assert!(same_code(code, &agc.find(&sent).unwrap().code), "{code}");
        }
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
            ("{mask:G}", true),
            ("{bits:0}", true),
            ("{f+:1}", true),
        ] {
            assert!(Pattern::read(pattern, hex).is_err(), "{pattern}");
        }
    }
}
