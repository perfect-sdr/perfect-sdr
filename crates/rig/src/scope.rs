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
        let [receiver, number, count, rest @ ..] = part else {
            return None;
        };
        let number = from_digits([*number].into_iter())?;
        let count = from_digits([*count].into_iter())?;
        // Only of the main receiver.
        if *receiver != 0 {
            return None;
        }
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

/// The line in an answer of a Kenwood, two hexadecimal digits for each point, 0 for the strongest signal.
pub fn kenwood(text: &[u8], center: f64, width: f64, lowest: f64, range: f64) -> Option<Sweep> {
    let digits = text.strip_prefix(b"##DD2")?.strip_suffix(b";")?;
    let levels: Vec<f32> = digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|two| {
            let value = u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok()?;
            Some((-(f64::from(value) / lowest).min(1.0) * range) as f32)
        })
        .collect::<Option<_>>()?;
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
        assert_eq!(collector.add(&[1, 1, 1, 0], 160.0, 80.0), None);
    }

    #[test]
    fn a_line_of_a_kenwood() {
        let sweep = kenwood(b"##DD2008C46;", 7e6, 100e3, 140.0, 100.0).unwrap();
        assert_eq!((sweep.from, sweep.to), (6.95e6, 7.05e6));
        assert_eq!(sweep.levels, [0.0, -100.0, -50.0]);
        assert_eq!(kenwood(b"##DD20X;", 7e6, 100e3, 140.0, 100.0), None);
    }
}
