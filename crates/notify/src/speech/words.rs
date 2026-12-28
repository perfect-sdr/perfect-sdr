// SPDX-License-Identifier: MPL-2.0

//! Makes a text that a voice reads as a radio amateur would.

/// What follows a number and is no reason to spell it, such as `20m` or `3rd`.
const UNITS: [&str; 15] = [
    "m", "cm", "mm", "km", "hz", "khz", "mhz", "ghz", "db", "w", "kw", "st", "nd", "rd", "th",
];

const LETTERS: [&str; 26] = [
    "Alfa", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India", "Juliett",
    "Kilo", "Lima", "Mike", "November", "Oscar", "Papa", "Quebec", "Romeo", "Sierra", "Tango",
    "Uniform", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu",
];

const DIGITS: [&str; 10] = [
    "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
];

/// The text for a voice. With `spell`, callsigns and other words that have letters and digits are read sign by sign,
/// and the digits behind the point of a number too. `phonetics` spells with Alfa, Bravo, Charlie.
pub fn words_for(text: &str, spell: bool, phonetics: bool) -> String {
    let words: Vec<_> = text
        .split_whitespace()
        .map(|word| match spell {
            true => word_for(word, phonetics),
            false => word.into(),
        })
        .collect();
    words.join(" ")
}

fn word_for(word: &str, phonetics: bool) -> String {
    let sign = |c: char| !c.is_alphanumeric();
    let core = word.trim_matches(sign);
    let Some((before, after)) = word.split_once(core).filter(|_| !core.is_empty()) else {
        return word.into();
    };
    let digits = core.chars().take_while(|c| c.is_ascii_digit() || *c == '.');
    let (number, unit) = core.split_at(digits.count());
    let is_unit = unit.is_empty() || UNITS.contains(&unit.to_lowercase().as_str());
    let read = if !number.is_empty() && is_unit {
        let number = decimal(number);
        match unit {
            "" => number,
            _ if number.contains(' ') => format!("{number} {unit}"),
            _ => return word.into(),
        }
    } else if core.contains(|c: char| c.is_ascii_digit()) && core.contains(char::is_alphabetic) {
        spelled(core, phonetics)
    } else {
        return word.into();
    };
    format!("{before}{read}{after}")
}

/// `14.025` as `14 decimal 0 2 5`.
fn decimal(number: &str) -> String {
    let mut parts = number.split('.');
    let mut read = parts.next().unwrap_or_default().to_string();
    for part in parts {
        read.push_str(" decimal");
        for digit in part.chars() {
            read.extend([' ', digit]);
        }
    }
    read
}

fn spelled(word: &str, phonetics: bool) -> String {
    let signs: Vec<_> = word
        .chars()
        .map(|c| match c {
            '/' => "stroke".into(),
            '-' => "dash".into(),
            '.' => "point".into(),
            'a'..='z' | 'A'..='Z' if phonetics => {
                let place = c.to_ascii_lowercase() as usize - 'a' as usize;
                LETTERS[place].to_string()
            }
            '0'..='9' if phonetics => DIGITS[c as usize - '0' as usize].into(),
            _ => c.to_uppercase().to_string(),
        })
        .collect();
    signs.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_what_has_digits() {
        for (text, expected) in [
            ("Q1ABC", "Q 1 A B C"),
            ("New: q1abc/p, on 20m!", "New: Q 1 A B C stroke P, on 20m!"),
            ("14.025", "14 decimal 0 2 5"),
            ("(14.025MHz)", "(14 decimal 0 2 5 MHz)"),
            ("Q2XYZ on 7.0 MHz.", "Q 2 X Y Z on 7 decimal 0 MHz."),
            ("FT8 -12 dB, 599 at 12:34", "F T 8 -12 dB, 599 at 12:34"),
            ("park QQ-0001", "park Q Q dash 0 0 0 1"),
            ("SSB/CW  5th  - ...", "SSB/CW 5th - ..."),
            ("Zoë 1Ü2", "Zoë 1 Ü 2"),
            ("", ""),
        ] {
            assert_eq!(words_for(text, true, false), expected);
        }
    }

    #[test]
    fn spells_with_phonetics() {
        let read = words_for("Q1ABC/9 on 14.025 CW", true, true);
        let expected = "Quebec One Alfa Bravo Charlie stroke Nine on 14 decimal 0 2 5 CW";
        assert_eq!(read, expected);
    }

    #[test]
    fn leaves_the_rest_alone() {
        assert_eq!(words_for("Q1ABC on 14.025", false, true), "Q1ABC on 14.025");
    }
}
