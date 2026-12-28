// SPDX-License-Identifier: MPL-2.0

//! One station that somebody heard.

use crate::{BANDS, Kind, band_at};

/// Where a spot comes from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Source {
    /// Typed by a person on a DX cluster.
    #[default]
    Cluster,
    /// Found by an automatic receiver of the Reverse Beacon Network, passed on by a cluster.
    Skimmer,
    /// The list of Parks on the Air.
    Pota,
    /// Heard around the user by a station that reports to PSK Reporter.
    Reporter,
    /// A DX cluster that is read over the web, for networks that let nothing else through.
    Web,
    /// The list of World Wide Flora and Fauna.
    Wwff,
    /// A contact in the logbook of the user.
    Own,
}

impl Source {
    pub const ALL: [Source; 7] = [
        Source::Cluster,
        Source::Skimmer,
        Source::Pota,
        Source::Reporter,
        Source::Web,
        Source::Wwff,
        Source::Own,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::Cluster => "Cluster",
            Source::Skimmer => "Skimmer",
            Source::Pota => "POTA",
            Source::Reporter => "PSK Reporter",
            Source::Web => "Web cluster",
            Source::Wwff => "WWFF",
            Source::Own => "My log",
        }
    }
}

/// What a station is on the air for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Program {
    Pota,
    Sota,
    Iota,
    Wwff,
}

impl Program {
    pub const ALL: [Program; 4] = [Program::Pota, Program::Sota, Program::Iota, Program::Wwff];

    pub fn label(self) -> &'static str {
        match self {
            Program::Pota => "POTA",
            Program::Sota => "SOTA",
            Program::Iota => "IOTA",
            Program::Wwff => "WWFF",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Spot {
    pub call: String,
    pub frequency: f64,
    /// In capitals as in ADIF, such as CW, SSB or FT8. Empty if it is not known.
    pub mode: String,
    /// Who heard it. Automatic receivers have -# at the end.
    pub spotter: String,
    pub comment: String,
    pub time: f64,
    pub source: Source,
    /// The park, summit or island, such as DE-0001.
    pub reference: Option<(Program, String)>,
    /// Name of the park or summit, if that is known.
    pub place: String,
    /// The locator of the station itself, never that of whoever heard it.
    pub grid: String,
    /// The locator of whoever heard it.
    pub spotter_grid: String,
    /// Where the station listens if that is somewhere else, in Hz.
    pub qsx: Option<f64>,
    /// The line as it came from a cluster.
    pub raw: String,
    /// Above the noise, in dB.
    pub level: Option<i32>,
    /// How many different stations heard it there in the last half hour. [`crate::Spots`] counts them.
    pub spotters: u16,
    /// Only skimmers heard it, and they may have misread the callsign. [`crate::Spots`] finds that out.
    pub doubtful: bool,
}

impl Spot {
    /// The position in [`BANDS`].
    pub fn band(&self) -> Option<usize> {
        band_at(self.frequency)
    }

    pub fn band_name(&self) -> &'static str {
        self.band().map_or("", |i| BANDS[i].name)
    }

    pub fn kind(&self) -> Option<Kind> {
        Kind::of(&self.mode)
    }
}

/// Whether this can be a callsign, also one such as DL/Q1ABC/P.
pub fn is_call(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric();
    let whole = (3..=15).contains(&text.len()) && text.chars().all(|c| plain(c) || c == '/');
    whole
        && text.split('/').all(|part| !part.is_empty())
        && text.split('/').any(|part| {
            part.len() >= 3
                && part.chars().any(|c| c.is_ascii_digit())
                && part.chars().any(|c| c.is_ascii_alphabetic())
        })
}

/// The number of a park, summit or island in a comment.
pub fn reference_in(text: &str) -> Option<(Program, String)> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '/'))
        .find_map(|word| {
            let word = word.to_ascii_uppercase();
            Some((program(&word)?, word))
        })
}

fn program(word: &str) -> Option<Program> {
    let (left, number) = word.rsplit_once('-')?;
    let digits = |many: std::ops::RangeInclusive<usize>| {
        many.contains(&number.len()) && number.chars().all(|c| c.is_ascii_digit())
    };
    let short = |part: &str| {
        (1..=4).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric())
    };
    // OE/TI-001
    if let Some((country, region)) = left.split_once('/') {
        let letters = region.len() == 2 && region.chars().all(|c| c.is_ascii_alphanumeric());
        return (short(country) && letters && digits(3..=3)).then_some(Program::Sota);
    }
    if ["AF", "AN", "AS", "EU", "NA", "OC", "SA"].contains(&left) && digits(3..=3) {
        return Some(Program::Iota);
    }
    // A country has at least one letter; 599-1234 is something else.
    if !short(left) || !left.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    if left.len() > 2 && left.ends_with("FF") && digits(4..=4) {
        return Some(Program::Wwff);
    }
    (left.len() <= 3 && digits(4..=5)).then_some(Program::Pota)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_callsigns() {
        for call in ["Q1ABC", "DL/Q1ABC/P", "TA0ABC", "Q1ABC/M", "2Q0XYZ"] {
            assert!(is_call(call), "{call}");
        }
        for word in ["", "CQ", "TEST", "599", "14025.0", "Q1ABC/", "/P", "Q1-ABC"] {
            assert!(!is_call(word), "{word}");
        }
    }

    #[test]
    fn finds_references() {
        let of = |text: &str| reference_in(text).map(|(p, r)| (p.label(), r));
        let found = |p, r: &str| Some((p, r.to_string()));
        assert_eq!(of("CQ from oe/ti-001, 599"), found("SOTA", "OE/TI-001"));
        assert_eq!(of("POTA DE-0001 loud"), found("POTA", "DE-0001"));
        assert_eq!(of("US-12345"), found("POTA", "US-12345"));
        assert_eq!(of("DLFF-0001"), found("WWFF", "DLFF-0001"));
        assert_eq!(of("IOTA EU-005"), found("IOTA", "EU-005"));
        assert_eq!(of("up 1-2, tnx 599-1234 q-so"), None);
        assert_eq!(of("-7 dB FT8 KN41"), None);
    }
}
