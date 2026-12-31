// SPDX-License-Identifier: MPL-2.0

//! What a WSPR message says, and its 50 bits.

/// The usual message: who sends, from where, and how strong.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Report {
    pub call: String,
    /// The place with four characters, such as `IO91`.
    pub grid: String,
    /// The power in dBm. Usual are values that end in 0, 3 or 7.
    pub dbm: u8,
}

/// So many callsigns fit into the 28 bits. Above that lie messages of other kinds.
const CALLS: u32 = 37 * 36 * 10 * 27 * 27 * 27;

/// The value of a character of a callsign.
fn value(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some(u32::from(c - b'0')),
        b'A'..=b'Z' => Some(u32::from(c - b'A') + 10),
        b' ' => Some(36),
        _ => None,
    }
}

fn character(value: u32) -> char {
    match value {
        0..=9 => char::from(b'0' + value as u8),
        10..=35 => char::from(b'A' + (value - 10) as u8),
        _ => ' ',
    }
}

impl Report {
    pub fn new(call: &str, grid: &str, dbm: u8) -> Self {
        Self {
            call: call.trim().to_uppercase(),
            grid: grid
                .trim()
                .chars()
                .take(4)
                .collect::<String>()
                .to_uppercase(),
            dbm,
        }
    }

    /// The power in watts.
    pub fn watts(&self) -> f64 {
        10f64.powf(f64::from(self.dbm) / 10.0) / 1000.0
    }

    /// The power that WSPR can say and that is closest to this one.
    pub fn dbm_of(watts: f64) -> u8 {
        let dbm = (10.0 * (watts.max(0.001) * 1000.0).log10()).clamp(0.0, 60.0);
        let near = |d: &u8| (f64::from(*d) - dbm).abs();
        let usual = (0..=60u8).filter(|d| [0, 3, 7].contains(&(d % 10)));
        usual
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .unwrap_or(0)
    }

    /// The 50 bits, or `None` for what this kind of message cannot say: a callsign with more than six characters, with
    /// a stroke, or without a digit at the second or third place.
    pub fn pack(&self) -> Option<u64> {
        let call = self.call.as_bytes();
        // The third character is the digit. A callsign like Q1ABC gets a space in front.
        let digit = |i: usize| call.get(i).is_some_and(u8::is_ascii_digit);
        let padded: Vec<u8> = match (digit(2), digit(1)) {
            (true, _) => call.to_vec(),
            (false, true) => [b" ", call].concat(),
            _ => return None,
        };
        if padded.len() > 6 || padded.len() < 3 {
            return None;
        }
        let at = |i: usize| value(padded.get(i).copied().unwrap_or(b' '));
        let last = |i: usize| at(i).filter(|v| *v >= 10).map(|v| v - 10);
        let mut n = at(0)?;
        n = n * 36 + at(1).filter(|v| *v < 36)?;
        n = n * 10 + at(2).filter(|v| *v < 10)?;
        for i in 3..6 {
            n = n * 27 + last(i)?;
        }
        let grid = self.grid.as_bytes();
        let [a, b, c, d] = grid else {
            return None;
        };
        let letter = |c: u8| (b'A'..=b'R').contains(&c).then(|| u32::from(c - b'A'));
        let number = |c: u8| c.is_ascii_digit().then(|| u32::from(c - b'0'));
        let m = (179 - 10 * letter(*a)? - number(*c)?) * 180 + 10 * letter(*b)? + number(*d)?;
        if self.dbm > 60 {
            return None;
        }
        let m = m * 128 + u32::from(self.dbm) + 64;
        Some(u64::from(n) << 22 | u64::from(m))
    }

    /// Reads 50 bits. `None` for messages of other kinds and for what no station would send.
    pub fn unpack(bits: u64) -> Option<Self> {
        let mut n = (bits >> 22) as u32;
        let m = (bits & 0x3f_ffff) as u32;
        if n >= CALLS {
            return None;
        }
        let dbm = (m & 127).checked_sub(64).filter(|d| *d <= 60)? as u8;
        if ![0, 3, 7].contains(&(dbm % 10)) {
            return None;
        }
        let place = m >> 7;
        let (rows, columns) = (place / 180, place % 180);
        let rows = 179u32.checked_sub(rows)?;
        let grid = [
            b'A' + (rows / 10) as u8,
            b'A' + (columns / 10) as u8,
            b'0' + (rows % 10) as u8,
            b'0' + (columns % 10) as u8,
        ];
        if grid[0] > b'R' || grid[1] > b'R' {
            return None;
        }
        let mut call = [' '; 6];
        for (i, base) in [(5, 27), (4, 27), (3, 27), (2, 10), (1, 36), (0, 37)] {
            let value = n % base;
            n /= base;
            call[i] = character(if i >= 3 { value + 10 } else { value });
        }
        let call: String = call.iter().collect();
        let call = call.trim();
        // A space inside, or no letter at all, is no callsign.
        if call.contains(' ') || !call.bytes().any(|c| c.is_ascii_alphabetic()) || call.len() < 3 {
            return None;
        }
        Some(Self {
            call: call.into(),
            grid: String::from_utf8_lossy(&grid).into(),
            dbm,
        })
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {} {}", self.call, self.grid, self.dbm)
    }
}
