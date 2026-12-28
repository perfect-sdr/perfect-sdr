// SPDX-License-Identifier: MPL-2.0

//! What the words of a received text are: callsigns, names, places, locators, reports and numbers.
//!
//! Noise makes words too, so a callsign only counts if its country is known and if it stands behind DE or CQ or comes a
//! second time.

use std::ops::Range;
use std::sync::LazyLock;

use perfect_sdr_entity::Countries;

/// The fields of a contact that a received word can fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Call,
    Name,
    Qth,
    Locator,
    Received,
    Serial,
    Exchange,
    State,
    Remark,
}

impl Field {
    pub const ALL: [Field; 9] = [
        Field::Call,
        Field::Name,
        Field::Qth,
        Field::Locator,
        Field::Received,
        Field::Serial,
        Field::Exchange,
        Field::State,
        Field::Remark,
    ];

    /// For a list to choose from.
    pub fn label(self) -> &'static str {
        match self {
            Field::Call => "Callsign",
            Field::Name => "Name",
            Field::Qth => "QTH",
            Field::Locator => "Locator",
            Field::Received => "Report received",
            Field::Serial => "Number received",
            Field::Exchange => "Exchange received",
            Field::State => "State",
            Field::Remark => "Remark",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        let mut all = Self::ALL.into_iter();
        all.find(|f| f.label().eq_ignore_ascii_case(name))
    }
}

/// The file that comes with the app is enough to tell whether a prefix exists.
static COUNTRIES: LazyLock<Countries> = LazyLock::new(Countries::default);

/// Words that may stand between CQ and the callsign.
const BETWEEN: [&str; 10] = [
    "CQ", "DX", "TEST", "CONTEST", "FD", "EU", "NA", "AS", "PSE", "QRP",
];

/// Short words of every contact that are no names.
const COMMON: [&str; 96] = [
    "CQ", "DE", "K", "KN", "SK", "BK", "BTU", "UR", "RST", "RSQ", "RSID", "NAME", "OP", "OM",
    "QTH", "LOC", "QRA", "GRID", "NR", "HW", "CPY", "COPY", "TNX", "THX", "TKS", "TU", "FER",
    "FOR", "QSO", "QSL", "QRZ", "QRP", "QRM", "QRN", "QSB", "QRT", "QSY", "QRV", "QRX", "ES",
    "AND", "THE", "IS", "MY", "PSE", "PLS", "PWR", "ANT", "RIG", "WX", "TEST", "DX", "AGN", "SRI",
    "RPT", "GM", "GA", "GE", "GN", "GD", "DR", "GL", "GB", "CUL", "CU", "HPE", "VIA", "BURO",
    "LOTW", "EQSL", "INFO", "IN", "AT", "ON", "TO", "OF", "YOU", "YOUR", "ALL", "BEST", "FB", "VY",
    "R", "RR", "RRR", "NIL", "NW", "HR", "HERE", "ME", "WATTS", "WATT", "DIPOLE", "VERTICAL",
    "TEMP", "AGE",
];

/// The words with their places. A stroke belongs to the word, every other sign ends it.
fn words(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut rest = 0;
    std::iter::from_fn(move || {
        let is_part = |c: char| c.is_alphanumeric() || c == '/';
        let from = rest + text[rest..].find(is_part)?;
        let length = text[from..].find(|c| !is_part(c));
        rest = length.map_or(text.len(), |l| from + l);
        Some(from..rest)
    })
}

/// The word at this place of the text, for somebody who clicks it. Here a hyphen and an apostrophe belong to it.
pub fn word_at(text: &str, place: usize) -> Option<Range<usize>> {
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '/' | '-' | '\'');
    let place = (0..=place.min(text.len()))
        .rev()
        .find(|p| text.is_char_boundary(*p))?;
    let before = text[..place].char_indices().rev();
    let from = before.take_while(|c| is_part(c.1)).last();
    let from = from.map_or(place, |c| c.0);
    let length = text[place..].find(|c| !is_part(c));
    let to = length.map_or(text.len(), |l| place + l);
    let word = text[from..to].trim_matches(['/', '-', '\'']);
    let from = from + text[from..to].find(word)?;
    (!word.is_empty()).then_some(from..from + word.len())
}

/// How a callsign without additions looks: a prefix with a letter, one digit or more, and letters at the end.
/// Gives the number of digits in the middle.
fn digits_of(call: &str) -> Option<usize> {
    let bytes = call.as_bytes();
    if !(3..=9).contains(&bytes.len()) || !bytes.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    let last = bytes.iter().rposition(u8::is_ascii_digit)?;
    let suffix = bytes.len() - 1 - last;
    let first = bytes[..last].iter().rposition(|b| !b.is_ascii_digit())? + 1;
    let prefix = &bytes[..first];
    // Such as 3DA0RU; no other prefix has three signs.
    let is_long = prefix.len() == 3 && prefix[0] == b'3' && prefix[1] == b'D';
    let fits = match prefix {
        [a] => a.is_ascii_alphabetic(),
        [_, b] => b.is_ascii_alphabetic(),
        _ => is_long,
    };
    (fits && (1..=4).contains(&suffix)).then_some(last + 1 - first)
}

/// What may stand behind or in front of a stroke.
fn is_addition(part: &str) -> bool {
    let known = [
        "P", "M", "MM", "AM", "A", "QRP", "QRPP", "LH", "LGT", "LS", "R", "T", "J", "BCN",
    ];
    known.contains(&part)
        || part.len() == 1 && part.as_bytes()[0].is_ascii_digit()
        || (1..=4).contains(&part.len())
            && part.contains(|c: char| c.is_ascii_alphabetic())
            && COUNTRIES.find(part).is_some()
}

/// The part of a callsign that is the same everywhere, such as Q1ABC of KH6/Q1ABC/P.
pub fn main_part(call: &str) -> Option<&str> {
    let mut found = None;
    for part in call.split('/') {
        match digits_of(part) {
            // KH6/K1A: the longer one is the station.
            Some(_) if found.is_none_or(|f: &str| part.len() >= f.len()) => found = Some(part),
            Some(_) => {}
            None if is_addition(part) => {}
            None => return None,
        }
    }
    found.filter(|_| call.split('/').count() <= 3)
}

/// The invented callsigns of examples and made-up radios begin with Q, which no country has.
fn is_example(call: &str) -> bool {
    matches!(call.as_bytes(), [b'Q', d, rest @ ..] if d.is_ascii_digit() && rest.len() == 3)
}

/// Whether this is the callsign of a station that can exist, in capital letters.
fn is_call(call: &str) -> bool {
    main_part(call).is_some_and(|main| is_example(main) || COUNTRIES.find(main).is_some())
}

/// Whether this has the form of a locator, such as JO62 or JO62qm.
pub fn is_locator(word: &str) -> bool {
    let word = word.to_ascii_uppercase();
    let bytes = word.as_bytes();
    let fits = |(i, b): (usize, &u8)| match i / 2 {
        0 => (b'A'..=b'R').contains(b),
        1 | 3 => b.is_ascii_digit(),
        _ => (b'A'..=b'X').contains(b),
    };
    matches!(bytes.len(), 4 | 6 | 8) && bytes.iter().enumerate().all(fits)
}

/// A callsign in a text.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub place: Range<usize>,
    /// In capital letters.
    pub call: String,
    /// It stands behind DE or CQ, so this station sends.
    pub is_sender: bool,
    /// Somebody else calls it: DE follows.
    pub is_called: bool,
    /// How often it is in the text.
    pub count: usize,
}

/// All callsigns in a text, as often as they stand there.
pub fn found(text: &str) -> Vec<Found> {
    let places: Vec<Range<usize>> = words(text).collect();
    let capitals: Vec<String> = places
        .iter()
        .map(|p| text[p.clone()].to_ascii_uppercase())
        .collect();
    let candidates: Vec<usize> = (0..places.len())
        .filter(|i| {
            // Most words have no digit, and only few need a longer look.
            capitals[*i].contains(|c: char| c.is_ascii_digit()) && is_call(&capitals[*i])
        })
        .collect();
    let of = |i: usize| &capitals[i];
    let is_behind = |i: usize| {
        let mut before = (0..i).rev().map(of).skip_while(|w| *w == of(i));
        let mut near = before.by_ref().take(4);
        match near.next().map(String::as_str) {
            Some("DE" | "CQ") => true,
            Some(word) if BETWEEN.contains(&word) => near
                .take_while(|w| BETWEEN.contains(&w.as_str()))
                .any(|w| w == "CQ"),
            _ => false,
        }
    };
    let is_called = |i: usize| {
        let mut behind = (i + 1..places.len()).map(of).skip_while(|w| *w == of(i));
        behind.next().is_some_and(|w| w == "DE")
    };
    let mut all = Vec::new();
    for i in &candidates {
        let call = of(*i);
        let count = candidates.iter().filter(|k| of(**k) == call).count();
        let is_sender = is_behind(*i);
        let main = main_part(call).unwrap_or(call);
        // Names of radios such as TS590SG, short words such as H2O, and locators look the same.
        let is_doubtful =
            main.len() < 4 || digits_of(main).is_some_and(|d| d > 2) || is_locator(main);
        let is_known = |k: &&usize| of(**k) == call && is_behind(**k);
        let is_sure = is_sender || candidates.iter().any(|k| is_known(&k));
        if is_sure || count > 1 && !is_doubtful {
            all.push(Found {
                place: places[*i].clone(),
                call: call.clone(),
                is_sender,
                is_called: is_called(*i),
                count,
            });
        }
    }
    all
}

/// Where the callsigns in a text are.
pub fn calls(text: &str) -> Vec<Range<usize>> {
    found(text).into_iter().map(|f| f.place).collect()
}

/// Morse code has short forms of some digits: N for 9 and T for 0.
pub fn digits(word: &str) -> String {
    let whole = word.to_ascii_uppercase();
    let is_number = whole.contains(|c: char| c.is_ascii_digit())
        && whole
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, 'N' | 'T' | 'O'));
    match is_number {
        true => whole.replace('N', "9").replace(['T', 'O'], "0"),
        false => word.into(),
    }
}

fn is_report(number: &str) -> bool {
    match number.as_bytes() {
        [r, s] => (b'1'..=b'5').contains(r) && (b'1'..=b'9').contains(s),
        [r, s, t] => {
            (b'1'..=b'5').contains(r)
                && (b'1'..=b'9').contains(s)
                && (b'1'..=b'9').contains(t)
                // 123 is a number, and nobody gives such a bad report.
                && *r >= b'3'
        }
        _ => false,
    }
}

/// What a word most likely is.
pub fn guess(word: &str) -> Option<Field> {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let whole = word.to_uppercase();
    if whole.is_empty() || COMMON.contains(&whole.as_str()) {
        return None;
    }
    let number = digits(word);
    if number.bytes().all(|b| b.is_ascii_digit()) {
        return match number.as_str() {
            // Best regards, and greetings of other kinds.
            "73" | "88" | "72" | "55" => None,
            n if is_report(n) => Some(Field::Received),
            n if n.len() <= 5 => Some(Field::Serial),
            _ => None,
        };
    }
    if is_locator(&whole) {
        return Some(Field::Locator);
    }
    if is_call(&whole) {
        return Some(Field::Call);
    }
    let is_name = whole.chars().count() >= 2 && whole.chars().all(char::is_alphabetic);
    is_name.then_some(Field::Name)
}

/// The same with the words in front of it, which mostly say what follows, such as `name` or `qth`.
pub fn guess_at(text: &str, place: Range<usize>) -> Option<Field> {
    let word = text.get(place.clone())?;
    let guessed = guess(word);
    let mut before: Vec<String> = words(&text[..place.start])
        .map(|p| text[p].to_uppercase())
        .collect();
    let is_same = |w: &String| w.eq_ignore_ascii_case(word) || w == "IS" || w == "UR";
    while before.last().is_some_and(is_same) {
        before.pop();
    }
    let is_word = word.chars().any(char::is_alphabetic) && guessed != Some(Field::Call);
    match before.last().map_or("", String::as_str) {
        "NAME" | "OP" | "OPERATOR" if is_word => Some(Field::Name),
        "QTH" | "CITY" if is_word => Some(Field::Qth),
        "LOC" | "LOCATOR" | "GRID" | "QRA" if is_locator(word) => Some(Field::Locator),
        "RST" | "RSQ" | "RSV" | "RPRT" | "REPORT" if guessed == Some(Field::Serial) => {
            Some(Field::Received)
        }
        "NR" | "SERIAL" if digits(word).bytes().all(|b| b.is_ascii_digit()) => Some(Field::Serial),
        "STATE" if is_word => Some(Field::State),
        // Behind DE stands a station, also one whose callsign looks like a locator.
        "DE" | "CQ" if is_call(&word.to_uppercase()) => Some(Field::Call),
        _ => guessed,
    }
}

/// A word as it is written into the field.
pub fn tidy(field: Field, word: &str) -> String {
    let word = word
        .trim()
        .trim_matches(['.', ',', ';', ':', '?', '!', '=']);
    match field {
        Field::Call | Field::Exchange | Field::State => word.to_uppercase(),
        Field::Received | Field::Serial => digits(word),
        Field::Locator => {
            let whole = word.to_ascii_uppercase();
            match whole.get(4..) {
                Some(end) if is_locator(&whole) => format!("{}{}", &whole[..4], end.to_lowercase()),
                _ => whole,
            }
        }
        // Many send everything in capital letters or none.
        Field::Name | Field::Qth => {
            let has = |f: fn(char) -> bool| word.chars().skip(1).any(f);
            if has(char::is_uppercase) && has(char::is_lowercase) {
                return word.into();
            }
            let mut done = String::new();
            let mut is_first = true;
            for c in word.chars() {
                match is_first {
                    true => done.extend(c.to_uppercase()),
                    false => done.extend(c.to_lowercase()),
                }
                is_first = !c.is_alphanumeric();
            }
            done
        }
        Field::Remark => word.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<String> {
        found(text).into_iter().map(|f| f.call).collect()
    }

    #[test]
    fn finds_callsigns_behind_de_and_cq() {
        for (text, wanted) in [
            ("cq cq de q1abc k", vec!["Q1ABC"]),
            ("CQ TEST Q1ABC", vec!["Q1ABC"]),
            ("CQ DX Q1ABC/P", vec!["Q1ABC/P"]),
            ("DE KH6/Q1ABC/QRP PSE", vec!["KH6/Q1ABC/QRP"]),
            ("CQ DE Q1ABC Q1ABC", vec!["Q1ABC", "Q1ABC"]),
            ("=de Q1ABC/MM+", vec!["Q1ABC/MM"]),
            ("ü de Q1ABC ü", vec!["Q1ABC"]),
        ] {
            assert_eq!(all(text), wanted, "{text}");
        }
        assert_eq!(calls("ü de Q1ABC"), [6..11]);
    }

    #[test]
    fn other_callsigns_have_to_come_twice() {
        assert!(all("ur sig is good Q1ABC").is_empty());
        assert_eq!(all("Q1ABC e t Q1ABC"), ["Q1ABC", "Q1ABC"]);
        let both = found("Q2XYZ Q2XYZ de Q3AAA Q3AAA");
        assert_eq!(both.len(), 4);
        assert!(both[0].is_called && both[1].is_called && !both[0].is_sender);
        assert!(both[2].is_sender && both[3].is_sender && !both[3].is_called);
        assert_eq!(both[3].count, 2);
    }

    #[test]
    fn noise_and_radios_are_no_callsigns() {
        for text in [
            "e t5e ii a9 eeT 4 n0 t e5t tE 3a3 ~}x1 de e de tt de 5",
            "RST 599 599 5NN 5NN 73 73 100W 100W JO62 JO62",
            "rig TS590SG TS590SG IC7300 IC7300 FT991A FT991A",
            "loc JO62QM JO62QM ant 3el 3el H2O H2O",
            "de Q99 de QRZ de 12345 de 1A2B3C4D5E",
            "",
        ] {
            assert!(all(text).is_empty(), "{text}: {:?}", all(text));
        }
        // No country has these letters.
        assert!(all("de Q1AB de 0X1ABC").is_empty());
    }

    /// Letters as they come from noise have to give almost no callsign.
    #[test]
    fn little_is_found_in_long_noise() {
        let letters: Vec<char> = "etaoinshrdlucmfwypvbgkjqxz0123456789     /"
            .chars()
            .collect();
        let mut seed = 1u32;
        let noise: String = (0..200_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                letters[(seed >> 16) as usize % letters.len()]
            })
            .collect();
        let count = all(&noise).len();
        assert!(count < 12, "{count}");
    }

    #[test]
    fn guesses_what_a_word_is() {
        for (word, field) in [
            ("q1abc", Some(Field::Call)),
            ("Q1ABC/P,", Some(Field::Call)),
            ("JO62", Some(Field::Locator)),
            ("kn41ab", Some(Field::Locator)),
            ("599", Some(Field::Received)),
            ("5NN", Some(Field::Received)),
            ("57", Some(Field::Received)),
            ("023", Some(Field::Serial)),
            ("T12", Some(Field::Serial)),
            ("Maria", Some(Field::Name)),
            ("73", None),
            ("tnx", None),
            ("=", None),
            ("", None),
        ] {
            assert_eq!(guess(word), field, "{word}");
        }
    }

    #[test]
    fn the_words_before_say_what_it_is() {
        let text = "ur rst 599 name is MARIA maria qth BAD ORB loc JO40 nr 599 de JO62QM";
        let of = |word: &str, nth: usize| {
            let place = text.match_indices(word).nth(nth).unwrap().0;
            guess_at(text, place..place + word.len())
        };
        assert_eq!(of("599", 0), Some(Field::Received));
        assert_eq!(of("599", 1), Some(Field::Serial));
        assert_eq!(of("MARIA", 0), Some(Field::Name));
        assert_eq!(of("maria", 0), Some(Field::Name));
        assert_eq!(of("BAD", 0), Some(Field::Qth));
        assert_eq!(of("JO40", 0), Some(Field::Locator));
        assert_eq!(of("JO62QM", 0), Some(Field::Call));
    }

    #[test]
    fn a_click_takes_a_whole_word() {
        let text = "de Q1ABC/P, Jean-Luc ü";
        let at = |place| word_at(text, place).map(|r| &text[r]);
        assert_eq!(at(5), Some("Q1ABC/P"));
        assert_eq!(at(3), Some("Q1ABC/P"));
        assert_eq!(at(15), Some("Jean-Luc"));
        assert_eq!(at(999), Some("ü"));
        assert_eq!(word_at("  ", 1), None);
    }

    #[test]
    fn words_are_written_tidily() {
        for (field, word, wanted) in [
            (Field::Call, "q1abc,", "Q1ABC"),
            (Field::Name, "MARIA", "Maria"),
            (Field::Name, "jean-luc", "Jean-Luc"),
            (Field::Qth, "McAllen", "McAllen"),
            (Field::Locator, "jo62QM", "JO62qm"),
            (Field::Locator, "jo62", "JO62"),
            (Field::Received, "5nn", "599"),
            (Field::Serial, "TT7", "007"),
            (Field::Remark, "Dipole", "Dipole"),
        ] {
            assert_eq!(tidy(field, word), wanted);
        }
        let named = |f: Field| Field::named(f.label()) == Some(f);
        assert!(Field::ALL.into_iter().all(named));
    }
}
