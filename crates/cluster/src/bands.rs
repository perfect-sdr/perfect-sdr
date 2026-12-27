// SPDX-License-Identifier: MPL-2.0

//! The amateur bands, and what is usual where in them.

pub struct Band {
    pub name: &'static str,
    /// The edges in Hz, wide enough for every region.
    pub low: f64,
    pub high: f64,
    /// Below this is only Morse code, and from here on there are voices. Digital modes are between. In Hz.
    morse: f64,
    voice: f64,
}

const fn band(name: &'static str, [low, morse, voice, high]: [f64; 4]) -> Band {
    Band {
        name,
        low: low * 1e3,
        high: high * 1e3,
        morse: morse * 1e3,
        voice: voice * 1e3,
    }
}

/// Edges in kHz: the band begins, Morse code ends, voices begin, the band ends.
pub const BANDS: [Band; 17] = [
    band("160 m", [1800.0, 1838.0, 1843.0, 2000.0]),
    band("80 m", [3500.0, 3570.0, 3600.0, 4000.0]),
    band("60 m", [5250.0, 5354.0, 5358.0, 5450.0]),
    band("40 m", [7000.0, 7040.0, 7060.0, 7300.0]),
    band("30 m", [10_100.0, 10_130.0, 10_150.0, 10_150.0]),
    band("20 m", [14_000.0, 14_070.0, 14_101.0, 14_350.0]),
    band("17 m", [18_068.0, 18_095.0, 18_111.0, 18_168.0]),
    band("15 m", [21_000.0, 21_070.0, 21_151.0, 21_450.0]),
    band("12 m", [24_890.0, 24_915.0, 24_931.0, 24_990.0]),
    band("10 m", [28_000.0, 28_070.0, 28_225.0, 29_700.0]),
    band("6 m", [50_000.0, 50_100.0, 50_100.0, 54_000.0]),
    band("4 m", [70_000.0, 70_100.0, 70_100.0, 70_500.0]),
    band("2 m", [144_000.0, 144_110.0, 144_180.0, 148_000.0]),
    band("70 cm", [430_000.0, 432_100.0, 432_200.0, 440_000.0]),
    band(
        "23 cm",
        [1_240_000.0, 1_296_150.0, 1_296_200.0, 1_300_000.0],
    ),
    band(
        "13 cm",
        [2_300_000.0, 2_320_150.0, 2_320_200.0, 2_450_000.0],
    ),
    band(
        "3 cm",
        [10_000_000.0, 10_368_150.0, 10_368_200.0, 10_500_000.0],
    ),
];

/// Where the narrow digital modes meet, in kHz. Their signals are up to 3 kHz above it.
const FT8: [f64; 14] = [
    1840.0, 3573.0, 5357.0, 7074.0, 10_136.0, 14_074.0, 18_100.0, 21_074.0, 24_915.0, 28_074.0,
    50_313.0, 70_154.0, 144_174.0, 432_174.0,
];
const FT4: [f64; 9] = [
    3575.0, 7047.5, 10_140.0, 14_080.0, 18_104.0, 21_140.0, 24_919.0, 28_180.0, 50_318.0,
];

/// The position in [`BANDS`].
pub fn band_at(hz: f64) -> Option<usize> {
    BANDS.iter().position(|b| (b.low..=b.high).contains(&hz))
}

/// The mode that is most likely on a frequency, for a spot that does not say it.
pub fn guess_mode(hz: f64) -> &'static str {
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
    let Some(band) = band_at(hz).map(|i| &BANDS[i]) else {
        return "";
    };
    match hz {
        hz if hz < band.morse => "CW",
        hz if hz < band.voice => "DATA",
        // Repeaters and handhelds.
        hz if (29.5e6..30e6).contains(&hz) || (145e6..148e6).contains(&hz) => "FM",
        hz if (433e6..440e6).contains(&hz) => "FM",
        _ => "SSB",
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
        assert!(
            BANDS
                .iter()
                .all(|b| b.low < b.high && b.morse <= b.voice && b.voice <= b.high)
        );
        assert!(BANDS.windows(2).all(|b| b[0].high < b[1].low));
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
            (100_000.0, ""),
        ] {
            assert_eq!(guess_mode(khz * 1e3), mode, "{khz}");
        }
    }
}
