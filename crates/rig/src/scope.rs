// SPDX-License-Identifier: MPL-2.0

//! The spectrum that newer radios draw on their own screen, as they send it.

use crate::pattern::from_digits;

/// One line of the spectrum.
#[derive(Clone, PartialEq, Debug)]
pub struct Sweep {
    /// Lowest and highest frequency in Hz.
    pub from: f64,
    pub to: f64,
    /// In dB below the strongest signal the radio can show, from the lowest frequency on.
    pub levels: Vec<f32>,
}

/// Puts together what an Icom sends in several parts, each behind the command 27 00.
#[derive(Default)]
pub struct Collector {
    range: Option<(f64, f64)>,
    next: u64,
    points: Vec<u8>,
}

impl Collector {
    /// Takes what follows 27 00. Returns the line once it is whole. `highest` is the value of the strongest signal and
    /// `range` how many dB are between that and 0.
    pub fn add(&mut self, part: &[u8], highest: f64, range: f64) -> Option<Sweep> {
        // Which receiver it is of is for the caller.
        let [_, number, count, rest @ ..] = part else {
            return None;
        };
        let number = from_digits([*number].into_iter())?;
        let count = from_digits([*count].into_iter())?;
        let points = if number == 1 {
            let (head, points) = rest.split_at_checked(12)?;
            let first = from_digits(head[1..6].iter().copied())? as f64;
            let second = from_digits(head[6..11].iter().copied())? as f64;
            self.range = Some(match head[0] {
                // The middle, and how far it goes to each side.
                0 => (first - second, first + second),
                _ => (first, second),
            });
            self.points.clear();
            self.next = 1;
            // Outside of what the radio can show nothing follows.
            if head[11] != 0 {
                self.range = None;
            }
            points
        } else {
            rest
        };
        if number != self.next {
            self.range = None;
            return None;
        }
        self.next += 1;
        self.points.extend(points);
        if number != count || self.points.is_empty() {
            return None;
        }
        let (from, to) = self.range.take()?;
        (to > from).then(|| Sweep {
            from,
            to,
            levels: self
                .points
                .iter()
                .map(|p| ((f64::from(*p) / highest).min(1.0) * range - range) as f32)
                .collect(),
        })
    }
}

/// The points in an answer of a Kenwood.
fn points(digits: &[u8], lowest: f64, range: f64) -> Option<Vec<f32>> {
    let (pairs, []) = digits.as_chunks::<2>() else {
        return None;
    };
    pairs
        .iter()
        .map(|two| {
            let value = u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok()?;
            Some((-(f64::from(value) / lowest).min(1.0) * range) as f32)
        })
        .collect()
}

/// Puts together what a Kenwood sends over a serial port, 20 points in each part.
#[derive(Default)]
pub struct Pieces {
    /// Which part comes next.
    next: u32,
    range: Option<(f64, f64)>,
    levels: Vec<f32>,
}

impl Pieces {
    /// Takes one part. DD4 brings its range along in a part of its own, DD2 is as wide as the screen of the radio
    /// around its frequency.
    pub fn add(
        &mut self,
        text: &[u8],
        center: f64,
        width: f64,
        lowest: f64,
        range: f64,
    ) -> Option<Sweep> {
        let text = text.strip_suffix(b";")?;
        let (first, rest) = match text.strip_prefix(b"DD4") {
            Some(rest) => (1, rest),
            None => (0, text.strip_prefix(b"DD2")?),
        };
        let (number, rest) = rest.split_at_checked(2)?;
        let number: u32 = std::str::from_utf8(number).ok()?.parse().ok()?;
        if first == 1 && number == 0 {
            let part = |from: usize, to: usize| -> Option<f64> {
                std::str::from_utf8(rest.get(from..to)?).ok()?.parse().ok()
            };
            let (one, two) = (part(1, 12)?, part(12, 23)?);
            self.range = match (rest.first(), rest.get(23)) {
                // Outside of what the radio can show.
                (_, Some(b'1')) => None,
                (Some(b'0'), _) => Some((two - one / 2.0, two + one / 2.0)),
                _ => Some((one, two)),
            };
            (self.next, self.levels) = (1, Vec::new());
            return None;
        }
        if number == first {
            self.levels.clear();
        } else if number != self.next {
            self.next = u32::MAX;
            return None;
        }
        self.next = number + 1;
        self.levels.extend(points(rest, lowest, range)?);
        if number != first + 31 {
            return None;
        }
        let (from, to) = match first {
            1 => self.range.take()?,
            _ => (center - width / 2.0, center + width / 2.0),
        };
        (to > from).then(|| Sweep {
            from,
            to,
            levels: std::mem::take(&mut self.levels),
        })
    }
}

/// The line in an answer of a Kenwood, two hexadecimal digits for each point, 0 for the strongest signal.
pub fn kenwood(text: &[u8], center: f64, width: f64, lowest: f64, range: f64) -> Option<Sweep> {
    let digits = text.strip_prefix(b"##DD2")?.strip_suffix(b";")?;
    let levels = points(digits, lowest, range)?;
    (levels.len() > 1 && width > 0.0).then_some(Sweep {
        from: center - width / 2.0,
        to: center + width / 2.0,
        levels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::to_digits;

    fn head(kind: u8, first: u64, second: u64) -> Vec<u8> {
        [
            &[kind][..],
            &to_digits(first, 5),
            &to_digits(second, 5),
            &[0],
        ]
        .concat()
    }

    #[test]
    fn parts_become_a_line() {
        let mut collector = Collector::default();
        let first = [&[0, 1, 3][..], &head(0, 14_100_000, 50_000)].concat();
        assert_eq!(collector.add(&first, 160.0, 80.0), None);
        assert_eq!(collector.add(&[0, 2, 3, 0, 80], 160.0, 80.0), None);
        let sweep = collector.add(&[0, 3, 3, 160], 160.0, 80.0).unwrap();
        assert_eq!((sweep.from, sweep.to), (14_050_000.0, 14_150_000.0));
        assert_eq!(sweep.levels, [-80.0, -40.0, 0.0]);

        // Over the network everything comes at once, here between two fixed ends.
        let whole = [&[0, 1, 1][..], &head(1, 7_000_000, 7_200_000), &[0, 160]].concat();
        let sweep = collector.add(&whole, 160.0, 80.0).unwrap();
        assert_eq!((sweep.from, sweep.to), (7_000_000.0, 7_200_000.0));
    }

    #[test]
    fn a_line_with_a_hole_is_left_out() {
        let mut collector = Collector::default();
        let first = [&[0, 1, 3][..], &head(0, 14_100_000, 50_000)].concat();
        collector.add(&first, 160.0, 80.0);
        assert_eq!(collector.add(&[0, 3, 3, 160], 160.0, 80.0), None);
        assert_eq!(collector.add(&[0, 3], 160.0, 80.0), None);
        assert_eq!(collector.add(&[0, 1, 1, 0], 160.0, 80.0), None);
    }

    #[test]
    fn a_line_of_a_kenwood() {
        let sweep = kenwood(b"##DD2008C46;", 7e6, 100e3, 140.0, 100.0).unwrap();
        assert_eq!((sweep.from, sweep.to), (6.95e6, 7.05e6));
        assert_eq!(sweep.levels, [0.0, -100.0, -50.0]);
        assert_eq!(kenwood(b"##DD20X;", 7e6, 100e3, 140.0, 100.0), None);
    }

    #[test]
    fn a_line_of_a_kenwood_in_parts() {
        let mut pieces = Pieces::default();
        let mut add = |text: String| pieces.add(text.as_bytes(), 7e6, 100e3, 140.0, 100.0);
        let part = |kind: u8, number: u32| format!("DD{kind}{number:02}{};", "46".repeat(20));
        assert_eq!(add("DD400000000100000000071000000;".into()), None);
        for number in 1..32 {
            assert_eq!(add(part(4, number)), None, "{number}");
        }
        let sweep = add(part(4, 32)).unwrap();
        assert_eq!((sweep.from, sweep.to), (7.05e6, 7.15e6));
        assert_eq!(sweep.levels, [-50.0; 640]);
        // Between two ends, and with a part missing.
        add("DD400100007000000000072000000;".into());
        assert_eq!(add(part(4, 32)), None);
        // Without a range of its own.
        for number in 0..31 {
            assert_eq!(add(part(2, number)), None, "{number}");
        }
        let sweep = add(part(2, 31)).unwrap();
        assert_eq!((sweep.from, sweep.to), (6.95e6, 7.05e6));
        for broken in [
            "DD4;",
            "DD40;",
            "DD4XX00;",
            "DD2",
            "DD200;",
            "DD20",
            "DD400000;",
        ] {
            assert_eq!(add(broken.into()), None, "{broken}");
        }
    }
}
