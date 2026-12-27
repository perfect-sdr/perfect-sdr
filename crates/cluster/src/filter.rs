// SPDX-License-Identifier: MPL-2.0

//! Picks out the spots that somebody wants to see, or to be told about.

use crate::{Program, Source, Spot};

/// Modes that are received in the same way.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Morse,
    Voice,
    /// FT8 and FT4, which most spots are.
    Ft,
    /// All others that need a computer.
    Data,
}

impl Kind {
    pub fn of(mode: &str) -> Option<Self> {
        Some(match mode {
            "" => return None,
            "CW" => Kind::Morse,
            "SSB" | "USB" | "LSB" | "FM" | "AM" | "DV" => Kind::Voice,
            "FT8" | "FT4" => Kind::Ft,
            _ => Kind::Data,
        })
    }
}

/// Everything that is not `None` or empty has to fit.
#[derive(Clone, Default, Debug)]
pub struct Filter {
    /// The position in [`crate::BANDS`].
    pub band: Option<usize>,
    pub kind: Option<Kind>,
    pub source: Option<Source>,
    pub program: Option<Program>,
    /// In seconds.
    pub age: Option<f64>,
    /// A part of anything in the spot.
    pub text: String,
}

impl Filter {
    pub fn fits(&self, spot: &Spot, now: f64) -> bool {
        let text = self.text.trim().to_uppercase();
        let reference = spot.reference.as_ref();
        self.band.is_none_or(|b| spot.band() == Some(b))
            && self.kind.is_none_or(|k| spot.kind() == Some(k))
            && self.source.is_none_or(|s| spot.source == s)
            && self
                .program
                .is_none_or(|p| reference.is_some_and(|r| r.0 == p))
            && self.age.is_none_or(|a| now - spot.time <= a)
            && (text.is_empty()
                || [&spot.call, &spot.spotter]
                    .into_iter()
                    .chain(reference.map(|r| &r.1))
                    .any(|t| t.contains(&text))
                || spot.comment.to_uppercase().contains(&text)
                || spot.place.to_uppercase().contains(&text)
                || spot.grid.to_uppercase().contains(&text))
    }
}

/// Callsigns and references somebody waits for: `Q1ABC, 3Y*, DE-0001`. A star stands for anything.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Alarm(Vec<String>);

impl Alarm {
    pub fn read(text: &str) -> Self {
        let words = text.split(|c: char| c == ',' || c == ';' || c.is_whitespace());
        // A star alone would ring for every spot.
        let useful = words.filter(|w| w.chars().any(char::is_alphanumeric));
        Self(useful.map(str::to_uppercase).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What was waited for, if the spot is that.
    pub fn rings(&self, spot: &Spot) -> Option<&str> {
        let reference = spot.reference.iter().map(|r| r.1.as_str());
        // Somebody who waits for Q1ABC also wants DL/Q1ABC/P.
        let names: Vec<&str> = std::iter::once(spot.call.as_str())
            .chain(spot.call.split('/'))
            .chain(reference)
            .collect();
        let rings = |p: &&String| names.iter().any(|n| matches(p.as_bytes(), n.as_bytes()));
        self.0.iter().find(rings).map(String::as_str)
    }
}

/// Whether a text is like a pattern in which stars stand for any letters.
fn matches(pattern: &[u8], text: &[u8]) -> bool {
    // The last star, and how much of the text it covers so far.
    let mut star: Option<(usize, usize)> = None;
    let (mut p, mut t) = (0, 0);
    while t < text.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(c) if *c == text[t] => (p, t) = (p + 1, t + 1),
            _ => {
                let Some((at, covered)) = star else {
                    return false;
                };
                star = Some((at, covered + 1));
                (p, t) = (at + 1, covered + 1);
            }
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_line;

    const NOW: f64 = 1_798_342_500.0;

    fn spot(rest: &str) -> Spot {
        read_line(&format!("DX de Q2XYZ: {rest} 0335Z"), NOW).unwrap()
    }

    #[test]
    fn everything_has_to_fit() {
        let spot = spot("14025.0 Q1ABC cw oe/ti-001");
        let fits = |filter: Filter| filter.fits(&spot, NOW + 600.0);
        assert!(fits(Filter::default()));
        let all = Filter {
            band: spot.band(),
            kind: Some(Kind::Morse),
            source: Some(Source::Cluster),
            program: Some(Program::Sota),
            age: Some(600.0),
            text: " ti-00".into(),
        };
        assert!(fits(all.clone()));
        for wrong in [
            Filter {
                band: Some(0),
                ..all.clone()
            },
            Filter {
                kind: Some(Kind::Voice),
                ..all.clone()
            },
            Filter {
                source: Some(Source::Pota),
                ..all.clone()
            },
            Filter {
                program: Some(Program::Pota),
                ..all.clone()
            },
            Filter {
                age: Some(599.0),
                ..all.clone()
            },
            Filter {
                text: "Q3".into(),
                ..all.clone()
            },
        ] {
            assert!(!fits(wrong.clone()), "{wrong:?}");
        }
    }

    #[test]
    fn rings_for_what_was_waited_for() {
        let alarm = Alarm::read("q1abc, 3y* DE-0001; *,");
        let rings = |rest: &str| alarm.rings(&spot(rest)).map(str::to_string);
        assert_eq!(rings("14025.0 Q1ABC"), Some("Q1ABC".into()));
        assert_eq!(rings("14025.0 DL/Q1ABC/P"), Some("Q1ABC".into()));
        assert_eq!(rings("14025.0 3Y0Q"), Some("3Y*".into()));
        assert_eq!(rings("14025.0 Q3ABC pota de-0001"), Some("DE-0001".into()));
        assert_eq!(rings("14025.0 Q1ABCD"), None);
        assert!(Alarm::read(" * ,").is_empty());
    }

    #[test]
    fn stars_stand_for_anything() {
        for (pattern, text, fits) in [
            ("A*C", "ABBC", true),
            ("A*C", "AC", true),
            ("*B*", "ABA", true),
            ("*AB", "AAAB", true),
            ("A*C", "ABCB", false),
            ("AB", "ABC", false),
            ("", "", true),
        ] {
            assert_eq!(
                matches(pattern.as_bytes(), text.as_bytes()),
                fits,
                "{pattern}"
            );
        }
    }
}
