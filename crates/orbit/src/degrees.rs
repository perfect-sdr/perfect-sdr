// SPDX-License-Identifier: MPL-2.0

//! Latitudes and longitudes as people write them.

use crate::Location;

/// Reads "50.5", "-33,86", "33.86 S", "50° 26' 35\" N" or "N 50 26.5". `sides` are the letters for positive and negative.
fn angle(text: &str, sides: [char; 2], most: f64) -> Option<f64> {
    let text = text.trim().to_uppercase().replace(',', ".");
    // Germans and Turks write the east with other letters.
    let text = match sides[0] {
        'E' => text.replace(['O', 'D'], "E").replace('B', "W"),
        _ => text.replace('K', "N").replace('G', "S"),
    };
    let mut turned = false;
    let mut lettered = false;
    let mut digits = String::new();
    for c in text.chars() {
        match c {
            _ if sides.contains(&c) => {
                if std::mem::replace(&mut lettered, true) {
                    return None;
                }
                turned = c == sides[1];
                digits.push(' ');
            }
            '0'..='9' | '.' | '-' | '+' => digits.push(c),
            ' ' | '°' | '\'' | '"' | '\u{2032}' | '\u{2033}' | '\u{2019}' | '\u{201d}' | ':'
            | 'º' => digits.push(' '),
            '\u{2212}' => digits.push('-'),
            _ => return None,
        }
    }
    let parts: Option<Vec<f64>> = digits.split_whitespace().map(|p| p.parse().ok()).collect();
    let parts = parts.filter(|p| (1..=3).contains(&p.len()))?;
    let below = digits.trim_start().starts_with('-');
    if below && lettered || parts[1..].iter().any(|p| !(0.0..60.0).contains(p)) {
        return None;
    }
    let units = [1.0, 60.0, 3600.0];
    let sum: f64 = parts.iter().zip(units).map(|(p, u)| p.abs() / u).sum();
    let sum = if below || turned { -sum } else { sum };
    (sum.abs() <= most).then_some(sum)
}

impl Location {
    /// North is positive. Understands degrees with a fraction and degrees, minutes and seconds.
    pub fn read_latitude(text: &str) -> Option<f64> {
        angle(text, ['N', 'S'], 90.0)
    }

    /// East is positive.
    pub fn read_longitude(text: &str) -> Option<f64> {
        angle(text, ['E', 'W'], 180.0)
    }

    /// Latitude and longitude in one text, separated by a comma, a semicolon or a space: "50.45, 9.1".
    pub fn read(text: &str) -> Option<Self> {
        let place = |(latitude, longitude): (&str, &str)| {
            Some(Self {
                latitude: Self::read_latitude(latitude)?,
                longitude: Self::read_longitude(longitude)?,
                height: 0.0,
            })
        };
        let at = |c: char| {
            text.match_indices(c)
                .map(|(i, _)| (&text[..i], &text[i + 1..]))
        };
        at(';')
            .chain(
                text.match_indices(", ")
                    .map(|(i, _)| (&text[..i], &text[i + 2..])),
            )
            .chain(at(','))
            .chain(at(' ').filter(|_| text.split_whitespace().count() == 2))
            .find_map(place)
    }

    /// Eight characters of the grid locator, exact to some hundred metres.
    pub fn fine_grid(&self) -> String {
        let part = |angle: f64, per: f64| ((angle * per).rem_euclid(1.0) * 10.0).min(9.0) as u32;
        let east = part((self.longitude + 180.0).rem_euclid(360.0), 12.0);
        let north = part((self.latitude + 90.0).clamp(0.0, 179.999_999), 24.0);
        format!("{}{east}{north}", self.grid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_write() {
        for (text, wanted) in [
            ("50.5", Some(50.5)),
            ("-33,86", Some(-33.86)),
            ("33.86 S", Some(-33.86)),
            ("33.86 G", Some(-33.86)),
            ("50° 26' 35\" N", Some(50.443_055)),
            ("N 50 26.5", Some(50.441_666)),
            ("-0 30 0", Some(-0.5)),
            ("91", None),
            ("50 60 0", None),
            ("-5 S", None),
            ("N 5 S", None),
            ("", None),
            ("here", None),
            ("5 5 5 5", None),
        ] {
            let read = Location::read_latitude(text);
            let same = match (read, wanted) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-5,
                (a, b) => a == b,
            };
            assert!(same, "{text}: {read:?}");
        }
        assert_eq!(Location::read_longitude("8° 30' O"), Some(8.5));
        assert_eq!(Location::read_longitude("28.5 D"), Some(28.5));
        assert_eq!(Location::read_longitude("72.5 W"), Some(-72.5));
        assert_eq!(Location::read_longitude("181"), None);
    }

    #[test]
    fn reads_both_at_once() {
        for text in [
            "50.5, 9.25",
            "50.5 9.25",
            "50,5; 9,25",
            "50.5N,9.25E",
            "50 30 0 N, 9 15 0 E",
        ] {
            let place = Location::read(text).expect(text);
            assert_eq!((place.latitude, place.longitude), (50.5, 9.25), "{text}");
        }
        assert_eq!(Location::read("JO40"), None);
        let place = Location::from_grid("FN31PR21").unwrap();
        assert_eq!(place.fine_grid().to_uppercase(), "FN31PR21");
    }
}
