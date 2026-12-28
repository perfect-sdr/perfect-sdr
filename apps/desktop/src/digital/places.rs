// SPDX-License-Identifier: MPL-2.0

//! Where the modes are usually sent, and the frequencies somebody keeps together with a mode.

use perfect_sdr_orbit::Location;

use super::{aprs_frequency, name_of};

/// Which third of the world has a band plan of its own. On 40 m they differ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Region {
    One,
    Two,
    Three,
}

impl Region {
    /// In broad strokes: the Americas, then Asia behind Iran and Oceania, and the rest.
    pub fn at(home: Option<Location>) -> Self {
        match home {
            Some(at) if (-170.0..-30.0).contains(&at.longitude) => Region::Two,
            Some(at) if at.longitude < -170.0 => Region::Three,
            Some(at) if at.longitude > 60.0 && at.latitude < 45.0 => Region::Three,
            Some(at) if at.longitude > 90.0 && at.latitude < 55.0 => Region::Three,
            _ => Region::One,
        }
    }
}

/// Name of the band, and the frequency of the dial in kHz.
type Places = &'static [(&'static str, f64)];

/// The QRP centres of activity in the band plan of IARU Region 1, where somebody can always be found.
const CW: Places = &[
    ("160 m", 1_836.0),
    ("80 m", 3_560.0),
    ("40 m", 7_030.0),
    ("30 m", 10_116.0),
    ("20 m", 14_060.0),
    ("17 m", 18_086.0),
    ("15 m", 21_060.0),
    ("12 m", 24_906.0),
    ("10 m", 28_060.0),
];

/// From the list in the article about PSK31 in Wikipedia.
const PSK: Places = &[
    ("160 m", 1_838.0),
    ("80 m", 3_580.0),
    ("40 m", 7_040.0),
    ("30 m", 10_142.0),
    ("20 m", 14_070.0),
    ("17 m", 18_097.0),
    ("15 m", 21_070.0),
    ("12 m", 24_920.0),
    ("10 m", 28_120.0),
    ("6 m", 50_290.0),
    ("2 m", 144_144.0),
    ("70 cm", 432_200.0),
];

/// The calling frequencies of the Olivia community, from the article about Olivia in Wikipedia. Contestia is a child of
/// it and is called there too.
const OLIVIA: Places = &[
    ("160 m", 1_837.5),
    ("80 m", 3_581.5),
    ("40 m", 7_038.5),
    ("30 m", 10_141.5),
    ("20 m", 14_071.5),
    ("17 m", 18_097.5),
    ("15 m", 21_071.5),
    ("12 m", 24_921.5),
    ("10 m", 28_121.5),
];

/// Where RTTY begins in the parts for narrow digital modes.
const RTTY: Places = &[
    ("80 m", 3_580.0),
    ("40 m", 7_040.0),
    ("30 m", 10_140.0),
    ("20 m", 14_080.0),
    ("17 m", 18_100.0),
    ("15 m", 21_080.0),
    ("12 m", 24_920.0),
    ("10 m", 28_080.0),
];

/// The list of the Feld Hell Club, and the nets on the site hellschreiber.com for 30 and 17 m.
const HELL: Places = &[
    ("80 m", 3_574.0),
    ("40 m", 7_077.0),
    ("30 m", 10_144.0),
    ("20 m", 14_063.0),
    ("17 m", 18_098.0),
    ("15 m", 21_063.0),
    ("10 m", 28_063.0),
];

/// FSQ has fixed channels, listed by the Signal Identification Wiki.
const FSQ: [Places; 3] = [
    &[("80 m", 3_588.0), ("40 m", 7_044.0), ("30 m", 10_144.0)],
    &[("80 m", 3_594.0), ("40 m", 7_104.0), ("30 m", 10_144.0)],
    &[("80 m", 3_580.0), ("40 m", 7_105.0), ("30 m", 10_149.0)],
];

/// Where the parts for narrow digital modes begin in the band plan of IARU Region 1. The other modes have no place of
/// their own.
const OTHERS: Places = &[
    ("160 m", 1_838.0),
    ("80 m", 3_570.0),
    ("40 m", 7_040.0),
    ("30 m", 10_130.0),
    ("20 m", 14_070.0),
    ("17 m", 18_095.0),
    ("15 m", 21_070.0),
    ("12 m", 24_915.0),
    ("10 m", 28_070.0),
];

/// The usual frequencies of a family of modes, as name of the band and frequency of the dial in Hz.
pub fn usual(family: &str, home: Option<Location>) -> Vec<(&'static str, f64)> {
    let region = Region::at(home);
    let own = |changed: f64, all: Places| {
        all.iter()
            .map(|(band, khz)| match *band {
                "40 m" if region != Region::One => (*band, changed),
                _ => (*band, *khz),
            })
            .collect()
    };
    let list: Vec<(&str, f64)> = match family {
        super::CW => CW.to_vec(),
        "Packet" => vec![("2 m", aprs_frequency(home) / 1e3)],
        "PSK" | "QPSK" | "BPSK" => match region {
            Region::Three => own(7_035.0, PSK),
            _ => own(7_070.0, PSK),
        },
        "Olivia" | "Contestia" | "RTTYM" => match region {
            Region::Two => own(7_071.5, OLIVIA),
            _ => OLIVIA.to_vec(),
        },
        "RTTY" => match region {
            Region::Two => own(7_080.0, RTTY),
            _ => RTTY.to_vec(),
        },
        "Hell" => match region {
            Region::Two => HELL.to_vec(),
            // Outside of America that is a band for voice.
            _ => {
                let khz = |p: &(&'static str, f64)| if p.0 == "40 m" { 7_045.0 } else { p.1 };
                HELL.iter().map(|p| (p.0, khz(p))).collect()
            }
        },
        "FSQ" => FSQ[region as usize].to_vec(),
        _ => OTHERS.to_vec(),
    };
    list.into_iter()
        .map(|(band, khz)| (band, khz * 1e3))
        .collect()
}

/// A frequency with everything that is needed to read there again.
#[derive(Clone, Debug, PartialEq)]
pub struct Favorite {
    /// Of the dial, in Hz.
    pub hz: f64,
    /// Name of the mode, and whether it is upside down.
    pub mode: String,
    pub reversed: bool,
}

impl Favorite {
    pub fn label(&self) -> String {
        format!(
            "{:.4} {}",
            self.hz / 1e6,
            name_of(&self.mode, self.reversed)
        )
    }
}

/// The favorites as they are kept in the settings: `14070000 PSK31; 7040000 -RTTY 45`.
pub fn read(text: &str) -> Vec<Favorite> {
    let one = |part: &str| {
        let (hz, mode) = part.trim().split_once(' ')?;
        let (reversed, mode) = match mode.strip_prefix('-') {
            Some(mode) => (true, mode),
            None => (false, mode),
        };
        let hz: f64 = hz.parse().ok()?;
        let is_known = super::modes().contains(&mode);
        (hz > 0.0 && hz.is_finite() && is_known).then(|| Favorite {
            hz,
            mode: mode.into(),
            reversed,
        })
    };
    text.split(';').filter_map(one).collect()
}

pub fn write(all: &[Favorite]) -> String {
    let one = |f: &Favorite| {
        let side = if f.reversed { "-" } else { "" };
        format!("{:.0} {side}{}", f.hz, f.mode)
    };
    all.iter().map(one).collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(latitude: f64, longitude: f64) -> Option<Location> {
        Some(Location {
            latitude,
            longitude,
            height: 0.0,
        })
    }

    #[test]
    fn knows_the_usual_places_of_every_family() {
        for mode in super::super::modes() {
            let all = usual(super::super::family_of(mode), None);
            assert!(!all.is_empty(), "{mode}");
            assert!(all.is_sorted_by(|a, b| a.1 < b.1), "{mode}");
        }
        let on = |family: &str, home| {
            let all = usual(family, home);
            all.into_iter().find(|p| p.0 == "40 m").unwrap().1
        };
        let (berlin, boston, tokyo) = (at(52.5, 13.4), at(42.4, -71.1), at(35.7, 139.7));
        assert_eq!(on("PSK", berlin), 7_040e3);
        assert_eq!(on("PSK", boston), 7_070e3);
        assert_eq!(on("PSK", tokyo), 7_035e3);
        assert_eq!(on("FSQ", tokyo), 7_105e3);
        assert_eq!(usual("Packet", boston), [("2 m", 144.39e6)]);
    }

    #[test]
    fn favorites_come_back() {
        let one = Favorite {
            hz: 7.04e6,
            mode: "RTTY 45".into(),
            reversed: true,
        };
        let two = Favorite {
            hz: 144.8e6,
            mode: super::super::APRS.into(),
            reversed: false,
        };
        let all = [one, two];
        assert_eq!(read(&write(&all)), all);
        assert_eq!(all[0].label(), "7.0400 RTTY 45 reversed");
        assert!(read("x PSK31; 14070000 nonsense; ; -5 PSK31").is_empty());
    }
}
