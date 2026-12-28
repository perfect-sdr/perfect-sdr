// SPDX-License-Identifier: MPL-2.0

//! What visitors may hear. In many countries a radio may be shared with everybody only for what is meant for everybody,
//! so without a word from the owner these are the amateur bands. The rest has neither sound nor picture.

use perfect_sdr_engine::Mode;

/// In kHz.
type Range = (f64, f64);

/// Of the amateur service in region 1 of the ITU: Europe, Africa, the Middle East and the north of Asia.
const AMATEUR_1: [Range; 21] = [
    (135.7, 137.8),
    (472.0, 479.0),
    (1810.0, 2000.0),
    (3500.0, 3800.0),
    (5351.5, 5366.5),
    (7000.0, 7200.0),
    (10_100.0, 10_150.0),
    (14_000.0, 14_350.0),
    (18_068.0, 18_168.0),
    (21_000.0, 21_450.0),
    (24_890.0, 24_990.0),
    (28_000.0, 29_700.0),
    (50_000.0, 52_000.0),
    (70_000.0, 70_500.0),
    (144_000.0, 146_000.0),
    (430_000.0, 440_000.0),
    (1_240_000.0, 1_300_000.0),
    (2_300_000.0, 2_450_000.0),
    (5_650_000.0, 5_850_000.0),
    (10_000_000.0, 10_500_000.0),
    (24_000_000.0, 24_250_000.0),
];
/// Region 2: the Americas.
const AMATEUR_2: [Range; 22] = [
    (135.7, 137.8),
    (472.0, 479.0),
    (1800.0, 2000.0),
    (3500.0, 4000.0),
    (5330.5, 5406.4),
    (7000.0, 7300.0),
    (10_100.0, 10_150.0),
    (14_000.0, 14_350.0),
    (18_068.0, 18_168.0),
    (21_000.0, 21_450.0),
    (24_890.0, 24_990.0),
    (28_000.0, 29_700.0),
    (50_000.0, 54_000.0),
    (144_000.0, 148_000.0),
    (222_000.0, 225_000.0),
    (420_000.0, 450_000.0),
    (902_000.0, 928_000.0),
    (1_240_000.0, 1_300_000.0),
    (2_300_000.0, 2_450_000.0),
    (5_650_000.0, 5_850_000.0),
    (10_000_000.0, 10_500_000.0),
    (24_000_000.0, 24_250_000.0),
];
/// Region 3: the rest of Asia, and Oceania.
const AMATEUR_3: [Range; 20] = [
    (135.7, 137.8),
    (472.0, 479.0),
    (1800.0, 2000.0),
    (3500.0, 3900.0),
    (5351.5, 5366.5),
    (7000.0, 7200.0),
    (10_100.0, 10_150.0),
    (14_000.0, 14_350.0),
    (18_068.0, 18_168.0),
    (21_000.0, 21_450.0),
    (24_890.0, 24_990.0),
    (28_000.0, 29_700.0),
    (50_000.0, 54_000.0),
    (144_000.0, 148_000.0),
    (430_000.0, 440_000.0),
    (1_240_000.0, 1_300_000.0),
    (2_300_000.0, 2_450_000.0),
    (5_650_000.0, 5_850_000.0),
    (10_000_000.0, 10_500_000.0),
    (24_000_000.0, 24_250_000.0),
];
/// Radio stations for the public.
const BROADCAST: [Range; 17] = [
    (148.5, 283.5),
    (526.5, 1606.5),
    (2300.0, 2495.0),
    (3200.0, 3400.0),
    (3900.0, 4000.0),
    (4750.0, 5060.0),
    (5900.0, 6200.0),
    (7200.0, 7450.0),
    (9400.0, 9900.0),
    (11_600.0, 12_100.0),
    (13_570.0, 13_870.0),
    (15_100.0, 15_800.0),
    (17_480.0, 17_900.0),
    (18_900.0, 19_020.0),
    (21_450.0, 21_850.0),
    (25_670.0, 26_100.0),
    (87_500.0, 108_000.0),
];
const CITIZENS: [Range; 1] = [(26_960.0, 27_410.0)];

/// The words for the settings.
const NAMED: [(&str, &[Range]); 5] = [
    ("amateur", &AMATEUR_1),
    ("amateur americas", &AMATEUR_2),
    ("amateur asia-pacific", &AMATEUR_3),
    ("broadcast", &BROADCAST),
    ("cb", &CITIZENS),
];

/// Frequencies that are open to visitors, in Hz, lowest first and without overlaps.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranges(Vec<Range>);

impl Default for Ranges {
    fn default() -> Self {
        Self::read(["amateur"]).expect("a known word")
    }
}

impl Ranges {
    /// Each is a word of [`NAMED`] or two frequencies in kHz, such as `7000-7200`.
    pub fn read<'a>(words: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
        let mut all = Vec::new();
        for word in words {
            if let Some((_, ranges)) = NAMED.iter().find(|(name, _)| *name == word.trim()) {
                all.extend_from_slice(ranges);
                continue;
            }
            let ends = word.split_once('-').and_then(|(low, high)| {
                let number = |t: &str| t.trim().parse::<f64>().ok().filter(|v| v.is_finite());
                Some((number(low)?, number(high)?))
            });
            match ends {
                Some((low, high)) if low >= 0.0 && low < high => all.push((low, high)),
                _ => {
                    let names: Vec<String> = NAMED
                        .iter()
                        .map(|(name, _)| format!("\"{name}\""))
                        .collect();
                    return Err(format!(
                        "open has \"{word}\", but has to have {} or a range in kHz such as \"7000-7200\"",
                        names.join(", ")
                    ));
                }
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut joined: Vec<Range> = Vec::new();
        for (low, high) in all {
            let (low, high) = (low * 1e3, high * 1e3);
            match joined.last_mut() {
                Some(last) if low <= last.1 => last.1 = last.1.max(high),
                _ => joined.push((low, high)),
            }
        }
        Ok(Self(joined))
    }

    /// Whether everything that this filter lets through is open.
    pub fn allow(&self, hz: f64, mode: Mode, width: Option<f64>) -> bool {
        let width = width.unwrap_or(usual_width(mode));
        let (low, high) = match mode {
            Mode::Usb => (hz, hz + width),
            Mode::Lsb => (hz - width, hz),
            _ => (hz - width / 2.0, hz + width / 2.0),
        };
        self.0.iter().any(|r| r.0 <= low && high <= r.1)
    }

    /// The open parts of what lies between these.
    pub fn within(&self, low: f64, high: f64) -> Vec<Range> {
        let parts = self.0.iter().map(|r| (r.0.max(low), r.1.min(high)));
        parts.filter(|(low, high)| low < high).collect()
    }
}

/// What the filter lets through if nobody has chosen, in Hz.
pub fn usual_width(mode: Mode) -> f64 {
    match mode {
        Mode::Wfm => 180_000.0,
        Mode::Nfm => 15_000.0,
        Mode::Am => 10_000.0,
        Mode::Usb | Mode::Lsb => 2700.0,
        Mode::Cw => 500.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_of_the_signal_has_to_be_open() {
        let open = Ranges::default();
        assert!(open.allow(7.0e6, Mode::Usb, None));
        assert!(!open.allow(7.0e6, Mode::Lsb, None), "it lies below");
        assert!(open.allow(7.2e6, Mode::Lsb, None));
        assert!(!open.allow(7.199e6, Mode::Usb, None));
        assert!(!open.allow(145.995e6, Mode::Nfm, None));
        assert!(open.allow(145.9925e6, Mode::Nfm, None));
        assert!(!open.allow(99.7e6, Mode::Wfm, None));
        assert!(!open.allow(f64::NAN, Mode::Cw, None));
    }

    #[test]
    fn reads_words_and_ranges() {
        let open = Ranges::read(["broadcast", "7000-7200", " 7400 - 7500.5 "]).unwrap();
        assert_eq!(open.within(6.5e6, 8e6), [(7.0e6, 7_500_500.0)]);
        assert_eq!(open.within(7.1e6, 7.15e6), [(7.1e6, 7.15e6)]);
        assert!(open.within(8e6, 9e6).is_empty());
        for wrong in ["", "everything", "7200-7000", "7000-", "1-inf"] {
            let error = Ranges::read([wrong]).unwrap_err();
            assert!(error.contains("7000-7200"), "{error}");
        }
    }

    #[test]
    fn the_tables_are_in_order() {
        for (name, ranges) in NAMED {
            assert!(ranges.iter().all(|r| r.0 < r.1), "{name}");
            assert!(ranges.windows(2).all(|r| r[0].1 < r[1].0), "{name}");
        }
    }
}
