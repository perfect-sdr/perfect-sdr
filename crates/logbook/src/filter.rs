// SPDX-License-Identifier: MPL-2.0

//! What is typed to find contacts, such as `ali band:20m,40m date>=2026-05 -mode:cw is:confirmed`.
//!
//! A plain word has to be somewhere in what the list shows. A word with a colon is about one field, which has a short name
//! or that of ADIF. All of it has to be true; a comma means one or the other, and a minus in front the opposite.

use crate::contact::{Online, dated};
use crate::fields::{self, Kind};
use crate::{Card, Contact};

/// Short names and the fields they stand for. Several count as one: it is enough if one fits.
const SHORT: [(&str, &[&str]); 24] = [
    ("call", &["CALL"]),
    ("name", &["NAME"]),
    ("grid", &["GRIDSQUARE"]),
    ("sat", &["SAT_NAME"]),
    ("satellite", &["SAT_NAME"]),
    ("comment", &["COMMENT"]),
    ("notes", &["NOTES"]),
    ("city", &["QTH"]),
    ("dok", &["DARC_DOK"]),
    ("cq", &["CQZ"]),
    ("itu", &["ITUZ"]),
    ("sota", &["SOTA_REF", "MY_SOTA_REF"]),
    ("pota", &["POTA_REF", "MY_POTA_REF"]),
    ("wwff", &["WWFF_REF", "MY_WWFF_REF"]),
    ("iota", &["IOTA", "MY_IOTA"]),
    ("contest", &["CONTEST_ID"]),
    ("own", &["STATION_CALLSIGN"]),
    ("power", &["TX_PWR"]),
    ("sent", &["RST_SENT"]),
    ("received", &["RST_RCVD"]),
    ("continent", &["CONT"]),
    ("via", &["QSL_VIA"]),
    ("radio", &["MY_RIG"]),
    ("antenna", &["MY_ANTENNA"]),
];

/// What can stand behind `is:`.
pub const STATES: [&str; 7] = [
    "confirmed",
    "card",
    "lotw",
    "eqsl",
    "satellite",
    "contest",
    "split",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Compare {
    Like,
    Less,
    AtMost,
    More,
    AtLeast,
}

#[derive(Clone, PartialEq, Debug)]
enum About {
    /// Somewhere in what the list shows.
    Words,
    Date,
    Time,
    Year,
    Band,
    Mode,
    /// In MHz.
    Frequency,
    State,
    Fields(Vec<String>),
}

#[derive(Clone, PartialEq, Debug)]
struct Term {
    not: bool,
    about: About,
    compare: Compare,
    /// In capital letters, one of them is enough.
    values: Vec<String>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Filter(Vec<Term>);

/// Words with quotes around what belongs together.
fn split(text: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted) = (Vec::new(), String::new(), false);
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => words.push(std::mem::take(&mut word)),
            c => word.push(c),
        }
    }
    words.push(word);
    words.retain(|w| !w.is_empty());
    words
}

impl Filter {
    pub fn read(text: &str) -> Self {
        Self(split(text).iter().map(|w| Term::read(w)).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether plain words are all there is, so that the fields need not be looked at.
    pub fn is_plain(&self) -> bool {
        self.0.iter().all(|t| t.about == About::Words)
    }

    /// Whether the plain words fit. `words` is what the list shows in capital letters.
    pub fn fits_words(&self, words: &str) -> bool {
        let mut plain = self.0.iter().filter(|t| t.about == About::Words);
        plain.all(|t| t.values.iter().any(|v| words.contains(v)) != t.not)
    }

    /// Whether all that is said about fields fits.
    pub fn fits_fields(&self, contact: &Contact) -> bool {
        let mut others = self.0.iter().filter(|t| t.about != About::Words);
        others.all(|t| t.fits(contact) != t.not)
    }

    /// What was typed for a field that does not exist.
    pub fn problem(&self) -> Option<String> {
        self.0.iter().find_map(|t| match &t.about {
            About::State => {
                let state = |v: &&String| !STATES.iter().any(|s| s.eq_ignore_ascii_case(v));
                let wrong = t.values.iter().find(state)?.to_lowercase();
                Some(format!("\"is:{wrong}\". Possible: {}", STATES.join(", ")))
            }
            _ => None,
        })
    }
}

impl Term {
    fn read(word: &str) -> Self {
        let (not, rest) = match word.strip_prefix('-') {
            Some(rest) if rest.len() > 1 => (true, rest),
            _ => (false, word),
        };
        let plain = || Self {
            not,
            about: About::Words,
            compare: Compare::Like,
            values: vec![rest.to_uppercase()],
        };
        let Some(at) = rest.find([':', '<', '>', '=']).filter(|at| *at > 0) else {
            return plain();
        };
        let (name, value) = rest.split_at(at);
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if !name.chars().all(is_name) {
            return plain();
        }
        let (compare, length) = match value.as_bytes() {
            [b'<', b'=', ..] => (Compare::AtMost, 2),
            [b'>', b'=', ..] => (Compare::AtLeast, 2),
            [b'<', ..] => (Compare::Less, 1),
            [b'>', ..] => (Compare::More, 1),
            _ => (Compare::Like, 1),
        };
        let about = match name.to_lowercase().as_str() {
            "date" => About::Date,
            "time" | "utc" => About::Time,
            "year" => About::Year,
            "band" => About::Band,
            "mode" => About::Mode,
            "freq" | "mhz" | "frequency" => About::Frequency,
            "is" => About::State,
            name => match SHORT.iter().find(|s| s.0 == name) {
                Some(short) => About::Fields(short.1.iter().map(|f| f.to_string()).collect()),
                None => About::Fields(vec![name.to_uppercase()]),
            },
        };
        let values = value[length..].split(',').map(|v| v.trim().to_uppercase());
        let mut values: Vec<_> = values.filter(|v| !v.is_empty()).collect();
        for value in &mut values {
            match about {
                About::Date => *value = value.replace('-', ""),
                About::Time => *value = value.replace(':', ""),
                About::Band => *value = value.replace(' ', ""),
                _ => {}
            }
        }
        Self {
            not,
            about,
            compare,
            values,
        }
    }

    fn fits(&self, contact: &Contact) -> bool {
        // A date begins like the shorter one that is typed: `2026-12` is the whole month.
        let begins = |text: &str| {
            let cut = |v: &String| {
                let part = text.get(..v.len()).unwrap_or(text);
                self.compares(part.cmp(v.as_str()))
            };
            !text.is_empty() && self.values.iter().any(cut) || self.is_blank(text)
        };
        let number = |text: &str| {
            let number: Option<f64> = text.parse().ok();
            let fits = |v: &String| {
                let value: Option<f64> = v.replace(',', ".").parse().ok();
                let order = number.zip(value).and_then(|(n, v)| n.partial_cmp(&v));
                order.is_some_and(|o| self.compares(o))
            };
            self.values.iter().any(fits) || self.is_blank(text)
        };
        match &self.about {
            About::Words => true,
            About::Date => begins(contact.get("QSO_DATE")),
            About::Time => begins(contact.get("TIME_ON")),
            About::Year => begins(contact.get("QSO_DATE").get(..4).unwrap_or_default()),
            About::Band => self.like(&contact.band().replace(' ', "").to_uppercase(), true),
            About::Mode => {
                // SSB is also upper and lower side band.
                self.like(contact.mode(), true) || self.like(contact.get("MODE"), true)
            }
            About::Frequency => {
                let mhz = |hz: f64| format!("{:.6}", hz / 1e6);
                number(&contact.frequency().map_or(String::new(), mhz))
            }
            About::State => self.values.iter().any(|v| is_so(contact, v)),
            // Nothing behind the colon: empty in all of them.
            About::Fields(names) if self.is_blank("") => {
                names.iter().all(|name| contact.get(name).is_empty())
            }
            About::Fields(names) => names.iter().any(|name| {
                let text = contact.get(name).to_uppercase();
                let kind = fields::field(name).map(|f| f.kind);
                match (self.compare, kind) {
                    (Compare::Like, Some(Kind::Number | Kind::Whole)) => {
                        number(&text) || self.like(&text, true)
                    }
                    (Compare::Like, Some(Kind::Date)) => {
                        let typed = |v: &String| dated(v).unwrap_or_else(|| v.replace('-', ""));
                        let begins = |v: &String| !text.is_empty() && text.starts_with(&typed(v));
                        self.values.iter().any(begins) || self.like(&text, true)
                    }
                    (Compare::Like, Some(Kind::One(_))) => self.like(&text, true),
                    (Compare::Like, _) => self.like(&text, false),
                    (_, Some(Kind::Date)) => {
                        let plain = |v: &String| text.cmp(&v.replace('-', ""));
                        !text.is_empty() && self.values.iter().any(|v| self.compares(plain(v)))
                    }
                    _ => number(&text),
                }
            }),
        }
    }

    fn compares(&self, order: std::cmp::Ordering) -> bool {
        match self.compare {
            Compare::Like => order.is_eq(),
            Compare::Less => order.is_lt(),
            Compare::AtMost => order.is_le(),
            Compare::More => order.is_gt(),
            Compare::AtLeast => order.is_ge(),
        }
    }

    /// Nothing behind the colon finds the contacts in which the field is empty.
    fn is_blank(&self, text: &str) -> bool {
        self.values.is_empty() && self.compare == Compare::Like && text.is_empty()
    }

    fn like(&self, text: &str, whole: bool) -> bool {
        let fits = |v: &String| match v.contains('*') {
            true => !text.is_empty() && has_form(text, v),
            false if whole => text == v,
            false => text.contains(v.as_str()),
        };
        self.values.iter().any(fits) || self.is_blank(text)
    }
}

/// Whether the text looks like this, with a star for anything.
fn has_form(text: &str, form: &str) -> bool {
    let mut parts = form.split('*');
    let Some(mut rest) = text.strip_prefix(parts.next().unwrap_or_default()) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let last = parts.pop().unwrap_or_default();
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

fn is_so(contact: &Contact, state: &str) -> bool {
    match state {
        "CONFIRMED" => contact.is_confirmed(),
        "CARD" => contact.card() == Card::Received,
        "LOTW" => contact.is_confirmed_by(Online::Lotw),
        "EQSL" => contact.is_confirmed_by(Online::Eqsl),
        "SATELLITE" => contact.is_satellite(),
        "CONTEST" => !contact.get("CONTEST_ID").is_empty(),
        "SPLIT" => contact
            .sent_frequency()
            .zip(contact.heard_frequency())
            .is_some_and(|(sent, heard)| sent != heard),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact() -> Contact {
        let mut c = Contact::default();
        for (name, text) in [
            ("CALL", "DL1ABC/P"),
            ("NAME", "Jörg"),
            ("QSO_DATE", "20261224"),
            ("TIME_ON", "214730"),
            ("CQZ", "14"),
            ("POTA_REF", "DE-0001"),
            ("LOTW_QSL_RCVD", "Y"),
            ("LOTW_QSLRDATE", "20261226"),
            ("CLUB", "North Star"),
            ("TX_PWR", "5"),
        ] {
            c.set(name, text);
        }
        c.set_mode("USB");
        c.set_frequency(14.21e6);
        c
    }

    fn finds(text: &str) -> bool {
        let c = contact();
        let filter = Filter::read(text);
        filter.fits_words("DL1ABC/P JÖRG GOOD SIGNAL") && filter.fits_fields(&c)
    }

    #[test]
    fn finds_what_is_meant() {
        for text in [
            "",
            "dl1",
            "jörg signal",
            "\"good signal\"",
            "-ta1",
            "band:20m",
            "band:40m,20M",
            "mode:ssb",
            "mode:usb",
            "-mode:cw",
            "date:2026",
            "date:2026-12",
            "date:2026-12-24",
            "date>=2026-12-24",
            "date>=2026-12 date<=2026-12",
            "date<2027",
            "date>2026-11-30",
            "time>=21:00 time<22:00",
            "year:2026",
            "freq>14.2 freq<14.3",
            "call:DL*",
            "call:*/P",
            "call:1abc",
            "call:DL",
            "cq:14",
            "cqz>13",
            "cqz:14.0",
            "pota:*",
            "pota:de-0001",
            "iota:",
            "-iota:*",
            "club:north",
            "club:\"north star\"",
            "is:confirmed",
            "is:card,lotw",
            "-is:satellite",
            "lotw_qslrdate:2026-12",
            "lotw_qslrdate>=2026-12-01",
            "power<=5",
        ] {
            assert!(finds(text), "{text}");
        }
        for text in [
            "ta1",
            "-dl1",
            "\"signal good\"",
            "band:2m",
            "band:",
            "mode:s",
            "date:2025",
            "date>2026-12-24",
            "date>2026",
            "time<21:47",
            "call:*X",
            "call:X*",
            "cq:1",
            "cqz<14",
            "iota:*",
            "pota:",
            "is:card",
            "is:split",
            "is:nonsense",
            "power>5",
            "club>1",
        ] {
            assert!(!finds(text), "{text}");
        }
    }

    #[test]
    fn takes_apart_and_explains() {
        assert!(Filter::read("a b -c").is_plain());
        assert!(!Filter::read("a band:2m").is_plain());
        for text in ["-", ":x", "a/b:c"] {
            assert!(Filter::read(text).is_plain(), "{text}");
        }
        assert!(Filter::read("  ").is_empty());
        let problem = Filter::read("is:lost").problem().unwrap();
        assert!(problem.contains("lost") && problem.contains("confirmed"));
        assert_eq!(Filter::read("is:Card x:y").problem(), None);
    }
}
