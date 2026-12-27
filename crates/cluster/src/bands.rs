// SPDX-License-Identifier: MPL-2.0

//! The amateur bands, and what is usual where in them.

use std::sync::atomic::{AtomicU8, Ordering};

/// The three regions of the International Amateur Radio Union, each with a band plan of its own.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Region {
    /// Europe, Africa, the Middle East and northern Asia.
    #[default]
    One,
    /// The Americas.
    Two,
    /// The rest of Asia and Oceania.
    Three,
}

impl Region {
    pub const ALL: [Region; 3] = [Region::One, Region::Two, Region::Three];

    pub fn label(self) -> &'static str {
        match self {
            Region::One => "Region 1",
            Region::Two => "Region 2",
            Region::Three => "Region 3",
        }
    }
}

/// The position in [`Region::ALL`] of the region that this program is used in.
static REGION: AtomicU8 = AtomicU8::new(0);

/// Sets the region for [`guess_mode`] and [`Band::parts`] in the whole program.
pub fn set_region(region: Region) {
    REGION.store(region as u8, Ordering::Relaxed);
}

pub fn region() -> Region {
    let position = usize::from(REGION.load(Ordering::Relaxed));
    Region::ALL.get(position).copied().unwrap_or_default()
}

const CW: &str = "CW";
const DATA: &str = "Data";
const VOICE: &str = "Voice";
const FM: &str = "FM";
/// Nothing is usual there.
const ANY: &str = "All";

/// Where the band begins, and then where each of its parts ends. In kHz.
struct Plan(f64, &'static [(f64, &'static str)]);

pub struct Band {
    pub name: &'static str,
    /// The edges in Hz, wide enough for every region.
    pub low: f64,
    pub high: f64,
    /// For the regions 1, 2 and 3.
    plans: [&'static Plan; 3],
}

const fn band(name: &'static str, low: f64, high: f64, plans: [&'static Plan; 3]) -> Band {
    Band {
        name,
        low: low * 1e3,
        high: high * 1e3,
        plans,
    }
}

/// A band whose plans do not really differ.
const fn same(name: &'static str, plan: &'static Plan) -> Band {
    let high = plan.1[plan.1.len() - 1].0;
    band(name, plan.0, high, [plan; 3])
}

impl Band {
    /// The parts for Morse code, data and voices in the region of the user, for drawing them on a scale: from and to
    /// in Hz, and "CW", "Data", "Voice", "FM" or "All". They can end before the band does if it is shorter there.
    pub fn parts(&self) -> Vec<(f64, f64, &'static str)> {
        self.parts_in(region())
    }

    pub fn parts_in(&self, region: Region) -> Vec<(f64, f64, &'static str)> {
        let Plan(begin, parts) = self.plans[region as usize];
        let begins = std::iter::once(*begin).chain(parts.iter().map(|p| p.0));
        begins
            .zip(*parts)
            .map(|(from, (to, label))| (from * 1e3, to * 1e3, *label))
            .collect()
    }
}

/// From the HF band plan of IARU Region 1 of October 2020, the band plan of Region 2 of September 2020, that of
/// Region 3 of November 2024, and the VHF handbook of Region 1.
#[rustfmt::skip]
pub const BANDS: [Band; 24] = [
    same("2190 m", &Plan(135.7, &[(136.0, CW), (137.8, DATA)])),
    same("630 m", &Plan(472.0, &[(475.0, CW), (479.0, DATA)])),
    band("160 m", 1800.0, 2000.0, [
        &Plan(1810.0, &[(1838.0, CW), (1843.0, DATA), (2000.0, VOICE)]),
        &Plan(1800.0, &[(1810.0, DATA), (1839.0, CW), (1840.0, DATA), (2000.0, VOICE)]),
        &Plan(1800.0, &[(1830.0, CW), (1840.0, DATA), (2000.0, VOICE)]),
    ]),
    band("80 m", 3500.0, 4000.0, [
        &Plan(3500.0, &[(3570.0, CW), (3600.0, DATA), (3800.0, VOICE)]),
        &Plan(3500.0, &[(3570.0, CW), (3600.0, DATA), (4000.0, VOICE)]),
        &Plan(3500.0, &[(3535.0, CW), (3900.0, VOICE)]),
    ]),
    // Some countries of Region 2 have channels for voices around the small band of the others.
    band("60 m", 5250.0, 5450.0, [
        &Plan(5351.5, &[(5354.0, CW), (5366.0, VOICE), (5366.5, DATA)]),
        &Plan(5330.5, &[(5351.5, VOICE), (5354.0, CW), (5366.0, VOICE), (5366.5, DATA), (5406.5, VOICE)]),
        &Plan(5351.5, &[(5354.0, CW), (5366.0, VOICE), (5366.5, DATA)]),
    ]),
    band("40 m", 7000.0, 7300.0, [
        &Plan(7000.0, &[(7040.0, CW), (7060.0, DATA), (7200.0, VOICE)]),
        &Plan(7000.0, &[(7040.0, CW), (7053.0, DATA), (7300.0, VOICE)]),
        &Plan(7000.0, &[(7030.0, CW), (7040.0, DATA), (7200.0, VOICE)]),
    ]),
    same("30 m", &Plan(10_100.0, &[(10_130.0, CW), (10_150.0, DATA)])),
    same("20 m", &Plan(14_000.0, &[(14_070.0, CW), (14_101.0, DATA), (14_350.0, VOICE)])),
    same("17 m", &Plan(18_068.0, &[(18_095.0, CW), (18_111.0, DATA), (18_168.0, VOICE)])),
    same("15 m", &Plan(21_000.0, &[(21_070.0, CW), (21_151.0, DATA), (21_450.0, VOICE)])),
    same("12 m", &Plan(24_890.0, &[(24_915.0, CW), (24_931.0, DATA), (24_990.0, VOICE)])),
    // Beacons are between data and voices. Repeaters and handhelds are at the end.
    same("10 m", &Plan(28_000.0, &[
        (28_070.0, CW), (28_190.0, DATA), (28_225.0, CW), (29_500.0, VOICE), (29_700.0, FM),
    ])),
    same("6 m", &Plan(50_000.0, &[(50_100.0, CW), (51_000.0, VOICE), (54_000.0, FM)])),
    same("4 m", &Plan(70_000.0, &[(70_100.0, CW), (70_500.0, VOICE)])),
    same("2 m", &Plan(144_000.0, &[(144_110.0, CW), (144_180.0, DATA), (145_000.0, VOICE), (148_000.0, FM)])),
    same("1.25 m", &Plan(220_000.0, &[(222_000.0, DATA), (222_070.0, CW), (222_250.0, VOICE), (225_000.0, FM)])),
    same("70 cm", &Plan(430_000.0, &[(432_000.0, FM), (432_100.0, CW), (433_000.0, VOICE), (440_000.0, FM)])),
    same("33 cm", &Plan(902_000.0, &[(902_125.0, VOICE), (903_000.0, FM), (903_400.0, VOICE), (928_000.0, FM)])),
    same("23 cm", &Plan(1_240_000.0, &[
        (1_296_000.0, FM), (1_296_150.0, CW), (1_297_000.0, VOICE), (1_300_000.0, FM),
    ])),
    same("13 cm", &Plan(2_300_000.0, &[
        (2_304_000.0, ANY), (2_305_000.0, VOICE), (2_320_000.0, ANY), (2_320_150.0, CW), (2_322_000.0, VOICE),
        (2_450_000.0, ANY),
    ])),
    same("9 cm", &Plan(3_300_000.0, &[(3_400_000.0, ANY), (3_402_000.0, VOICE), (3_500_000.0, ANY)])),
    same("6 cm", &Plan(5_650_000.0, &[(5_760_000.0, ANY), (5_762_000.0, VOICE), (5_925_000.0, ANY)])),
    // The satellite QO-100 is heard in the upper narrow part.
    same("3 cm", &Plan(10_000_000.0, &[
        (10_368_000.0, ANY), (10_368_150.0, CW), (10_370_000.0, VOICE), (10_489_500.0, ANY), (10_490_000.0, VOICE),
        (10_500_000.0, ANY),
    ])),
    same("1.25 cm", &Plan(24_000_000.0, &[(24_048_000.0, ANY), (24_050_000.0, VOICE), (24_250_000.0, ANY)])),
];

/// Where the narrow digital modes meet, in kHz. Their signals are up to 3 kHz above it.
const FT8: [f64; 14] = [
    1840.0, 3573.0, 5357.0, 7074.0, 10_136.0, 14_074.0, 18_100.0, 21_074.0, 24_915.0, 28_074.0,
    50_313.0, 70_154.0, 144_174.0, 432_174.0,
];
const FT4: [f64; 9] = [
    3575.0, 7047.5, 10_140.0, 14_080.0, 18_104.0, 21_140.0, 24_919.0, 28_180.0, 50_318.0,
];

/// Where pictures are sent, in kHz, up to 1 kHz beside it.
const SSTV: [f64; 8] = [
    3730.0, 3735.0, 7165.0, 14_230.0, 21_340.0, 28_680.0, 50_510.0, 144_500.0,
];
const SSTV_TWO: [f64; 2] = [3845.0, 7171.0];
const SSTV_THREE: [f64; 1] = [3845.0];

/// The position in [`BANDS`].
pub fn band_at(hz: f64) -> Option<usize> {
    BANDS.iter().position(|b| (b.low..=b.high).contains(&hz))
}

/// The mode that is most likely on a frequency, for a spot that does not say it. In the region of [`set_region`].
pub fn guess_mode(hz: f64) -> &'static str {
    guess_mode_in(hz, region())
}

/// Empty outside of the bands, and where nothing is usual.
pub fn guess_mode_in(hz: f64, region: Region) -> &'static str {
    let near = |all: &[f64]| {
        let above = |khz: &f64| (0.0..3000.0).contains(&(hz - khz * 1e3));
        all.iter().any(above)
    };
    // The places of FT4 are inside those of FT8 on some bands, where FT8 is far more common.
    if near(&FT8) {
        return "FT8";
    }
    if near(&FT4) {
        return "FT4";
    }
    let more: &[f64] = match region {
        Region::One => &[],
        Region::Two => &SSTV_TWO,
        Region::Three => &SSTV_THREE,
    };
    if SSTV
        .iter()
        .chain(more)
        .any(|khz| (hz - khz * 1e3).abs() <= 1000.0)
    {
        return "SSTV";
    }
    let Some(band) = band_at(hz) else {
        return "";
    };
    // Stations of other regions are heard outside of the band here. The part next to them is the best guess.
    let parts = BANDS[band].parts_in(region);
    let part = parts.iter().find(|p| hz < p.1).or(parts.last());
    match part.map(|p| p.2) {
        Some(CW) => "CW",
        Some(DATA) => "DATA",
        Some(VOICE) => "SSB",
        Some(FM) => "FM",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_bands() {
        let name = |hz| band_at(hz).map(|i| BANDS[i].name);
        assert_eq!(name(14.025e6), Some("20 m"));
        assert_eq!(name(145.8e6), Some("2 m"));
        assert_eq!(name(10.489e9), Some("3 cm"));
        assert_eq!(name(100e6), None);
        assert_eq!(name(136.5e3), Some("2190 m"));
        assert_eq!(name(5.76e9), Some("6 cm"));
        assert!(BANDS.iter().all(|b| b.low < b.high));
        assert!(BANDS.windows(2).all(|b| b[0].high < b[1].low));
    }

    #[test]
    fn parts_follow_each_other_inside_the_band() {
        for (band, region) in BANDS.iter().flat_map(|b| Region::ALL.map(|r| (b, r))) {
            let parts = band.parts_in(region);
            let (first, last) = (parts[0], parts[parts.len() - 1]);
            assert!(first.0 >= band.low && last.1 <= band.high, "{}", band.name);
            assert!(parts.iter().all(|p| p.0 < p.1), "{}", band.name);
            assert!(parts.windows(2).all(|p| p[0].1 == p[1].0), "{}", band.name);
        }
    }

    #[test]
    fn regions_differ() {
        let [one, two, three] = Region::ALL;
        for (khz, region, mode) in [
            (3550.0, one, "CW"),
            (3550.0, three, "SSB"),
            (3573.5, three, "FT8"),
            (3950.0, one, "SSB"),
            (7055.0, one, "DATA"),
            (7055.0, two, "SSB"),
            (7035.0, one, "CW"),
            (7035.0, three, "DATA"),
            (7171.0, one, "SSB"),
            (7171.0, two, "SSTV"),
            (7165.0, one, "SSTV"),
            (1805.0, one, "CW"),
            (1805.0, two, "DATA"),
            (1836.0, two, "CW"),
            (1836.0, three, "DATA"),
            (5332.0, two, "SSB"),
        ] {
            assert_eq!(
                guess_mode_in(khz * 1e3, region),
                mode,
                "{khz} {}",
                region.label()
            );
        }
        // Other tests may guess at the same time, but none of them in this place.
        assert_eq!(guess_mode(1805e3), "CW");
        set_region(two);
        assert_eq!((region(), guess_mode(1805e3)), (two, "DATA"));
        set_region(one);
    }

    #[test]
    fn guesses_what_is_usual() {
        for (khz, mode) in [
            (14_025.0, "CW"),
            (14_074.0, "FT8"),
            (14_075.9, "FT8"),
            (14_081.0, "FT4"),
            (14_090.0, "DATA"),
            (14_200.0, "SSB"),
            (10_110.0, "CW"),
            (145_500.0, "FM"),
            (144_300.0, "SSB"),
            (14_230.0, "SSTV"),
            (14_231.5, "SSB"),
            (28_200.0, "CW"),
            (29_600.0, "FM"),
            (902_100.0, "SSB"),
            (5_800_000.0, ""),
            (100_000.0, ""),
        ] {
            assert_eq!(guess_mode(khz * 1e3), mode, "{khz}");
        }
    }
}
