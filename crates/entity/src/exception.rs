// SPDX-License-Identifier: MPL-2.0

//! What a person knows better than the country file: callsigns that are somewhere else than their letters say, for a time or
//! for good. They are kept in the file `calls.toml`.

use toml::{Table, Value};

/// A callsign with the country it is in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exception {
    pub call: String,
    /// The number of the DXCC entity, or 0 for somebody who is in none.
    pub dxcc: u16,
    /// The first and the last day, such as 20261224. 0 is open.
    pub from: u32,
    pub to: u32,
    pub cq: Option<u8>,
    pub itu: Option<u8>,
    pub iota: String,
    /// Who sends the cards.
    pub manager: String,
    pub active: bool,
}

/// A day such as 2026-12-24 or 20261224, as a number. 0 for an empty text.
pub fn day_in(text: &str) -> Option<u32> {
    let digits = text.trim().replace('-', "");
    if digits.is_empty() {
        return Some(0);
    }
    let day: u32 = digits.parse().ok().filter(|_| digits.len() == 8)?;
    let (year, month, date) = (day / 10_000, day / 100 % 100, day % 100);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let longest = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    ((1900..2200).contains(&year) && (1..=longest).contains(&date)).then_some(day)
}

/// 20261224 as 2026-12-24, and nothing for 0.
pub fn day_words(day: u32) -> String {
    match day {
        0 => String::new(),
        _ => format!("{}-{:02}-{:02}", day / 10_000, day / 100 % 100, day % 100),
    }
}

impl Exception {
    pub fn holds_on(&self, day: u32) -> bool {
        self.active && self.from <= day && (self.to == 0 || day <= self.to)
    }

    /// Says what is wrong with it. Whether the country exists is the caller's question.
    pub fn check(&self) -> Result<(), String> {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'/';
        if self.call.len() < 3 || self.call.len() > 20 || !self.call.bytes().all(allowed) {
            return Err(format!("\"{}\" is no callsign", self.call));
        }
        if self.to > 0 && self.from > self.to {
            return Err("The last day is before the first one".into());
        }
        if self.cq.is_some_and(|z| !(1..=40).contains(&z)) {
            return Err("The CQ zones go from 1 to 40".into());
        }
        if self.itu.is_some_and(|z| !(1..=90).contains(&z)) {
            return Err("The ITU zones go from 1 to 90".into());
        }
        Ok(())
    }

    /// Reads the file. A mistake names the callsign it is at.
    pub fn read_all(text: &str) -> Result<Vec<Self>, String> {
        let file: Table = text
            .parse()
            .map_err(|e: toml::de::Error| e.message().to_string())?;
        let all = match file.get("call") {
            None => return Ok(Vec::new()),
            Some(all) => all.as_array().ok_or("\"call\" is no list")?,
        };
        all.iter().map(Self::read).collect()
    }

    fn read(from: &Value) -> Result<Self, String> {
        let text = |name: &str| match from.get(name) {
            Some(Value::String(t)) => t.trim().to_string(),
            Some(Value::Boolean(_)) | None => String::new(),
            // A date without quotation marks is one of its own kind there.
            Some(other) => other.to_string(),
        };
        let call = text("callsign").to_uppercase();
        let wrong = |what: &str| format!("{call}: there is something wrong with \"{what}\"");
        let day = |name: &str| day_in(&text(name)).ok_or(wrong(name));
        let zone = |name: &str| match text(name) {
            t if t.is_empty() => Ok(None),
            t => t.parse().map(Some).map_err(|_| wrong(name)),
        };
        let new = Self {
            dxcc: text("dxcc").parse().map_err(|_| wrong("dxcc"))?,
            from: day("from")?,
            to: day("to")?,
            cq: zone("cq")?,
            itu: zone("itu")?,
            iota: text("iota").to_uppercase(),
            manager: text("manager"),
            active: from.get("active").and_then(Value::as_bool).unwrap_or(true),
            call: call.clone(),
        };
        new.check().map_err(|e| format!("{call}: {e}"))?;
        Ok(new)
    }

    pub fn write_all(all: &[Self]) -> String {
        let one = |e: &Self| {
            let mut one = Table::new();
            one.insert("callsign".into(), e.call.clone().into());
            one.insert("dxcc".into(), i64::from(e.dxcc).into());
            let zone = |z: Option<u8>| z.map_or(String::new(), |z| z.to_string());
            for (name, text) in [
                ("from", day_words(e.from)),
                ("to", day_words(e.to)),
                ("cq", zone(e.cq)),
                ("itu", zone(e.itu)),
                ("iota", e.iota.clone()),
                ("manager", e.manager.clone()),
            ] {
                if !text.is_empty() {
                    one.insert(name.into(), text.into());
                }
            }
            one.insert("active".into(), e.active.into());
            Value::Table(one)
        };
        let mut file = Table::new();
        file.insert("call".into(), Value::Array(all.iter().map(one).collect()));
        file.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_a_person_knows() {
        let all = [
            Exception {
                call: "Q1ABC".into(),
                dxcc: 344,
                from: 20260101,
                to: 20260215,
                cq: Some(25),
                iota: "AS-001".into(),
                manager: "Q2ABC".into(),
                active: true,
                ..Exception::default()
            },
            Exception {
                call: "DL0XYZ/P".into(),
                ..Exception::default()
            },
        ];
        assert_eq!(
            Exception::read_all(&Exception::write_all(&all)).unwrap(),
            all
        );
        assert_eq!(Exception::read_all("").unwrap(), []);
        let by_hand = "[[call]]\ncallsign = \"q1abc\"\ndxcc = 1\nfrom = 2026-01-01\ncq = 5\n";
        let read = Exception::read_all(by_hand).unwrap();
        assert_eq!(
            (read[0].call.as_str(), read[0].from, read[0].cq),
            ("Q1ABC", 20260101, Some(5))
        );
        assert!(read[0].holds_on(20260101) && !read[0].holds_on(20251231));
        assert!(all[0].holds_on(20260215) && !all[0].holds_on(20260216));
        assert!(!all[1].holds_on(20260216));
    }

    #[test]
    fn says_what_is_wrong() {
        for wrong in [
            "nonsense",
            "call = 1",
            "[[call]]\ncallsign = \"Q1ABC\"",
            "[[call]]\ncallsign = \"Q\"\ndxcc = 1",
            "[[call]]\ncallsign = \"Q1ABC\"\ndxcc = 1\nfrom = \"2026-02-30\"",
            "[[call]]\ncallsign = \"Q1ABC\"\ndxcc = 1\nfrom = \"2026-02-03\"\nto = \"2026-02-02\"",
            "[[call]]\ncallsign = \"Q1ABC\"\ndxcc = 1\ncq = 41",
            "[[call]]\ncallsign = \"Q1ABC\"\ndxcc = 1\nitu = 400",
        ] {
            assert!(Exception::read_all(wrong).is_err(), "{wrong}");
        }
        assert_eq!(day_in(" "), Some(0));
        assert_eq!(day_in("2024-02-29"), Some(20240229));
        assert_eq!(day_in("2026-02-29"), None);
        assert_eq!(day_words(20240229), "2024-02-29");
    }
}
