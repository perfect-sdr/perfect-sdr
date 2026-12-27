// SPDX-License-Identifier: MPL-2.0

//! Conditions on any field of a contact, which an award file writes as a sentence: `TX_PWR at most 5`.

use std::fmt::{Display, Formatter};

use crate::qso::Qso;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Test {
    Is,
    IsNot,
    AtMost,
    AtLeast,
    Begins,
    Ends,
}

impl Test {
    /// The longer ones first, because "is" is the beginning of "is not".
    const ALL: [(&'static str, Test); 10] = [
        ("is not", Test::IsNot),
        ("is", Test::Is),
        ("at most", Test::AtMost),
        ("at least", Test::AtLeast),
        ("begins with", Test::Begins),
        ("ends with", Test::Ends),
        ("!=", Test::IsNot),
        ("<=", Test::AtMost),
        (">=", Test::AtLeast),
        ("=", Test::Is),
    ];

    fn words(self) -> &'static str {
        let own = Self::ALL.iter().find(|t| t.1 == self);
        own.map_or("is", |t| t.0)
    }
}

/// What a contact must have to count.
#[derive(Clone, PartialEq, Debug)]
pub struct Condition {
    /// As ADIF calls it.
    pub field: String,
    test: Test,
    /// One of these is enough. In capitals.
    values: Vec<String>,
    number: f64,
}

/// "5 W", "0,5" and "5.0" are numbers too.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-');
    text[..end.unwrap_or(text.len())].parse().ok()
}

impl Condition {
    pub fn read(text: &str) -> Result<Self, String> {
        let wrong = || {
            format!(
                "\"{text}\" is no condition. Write it as \"TX_PWR at most 5\" or \"PROP_MODE is EME\""
            )
        };
        let text_ = text.trim();
        let end = text_.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        let (field, rest) = text_.split_at(end.ok_or_else(wrong)?);
        let rest = rest.trim();
        let lower = rest.to_ascii_lowercase();
        let found = Test::ALL.into_iter().find(|(words, _)| {
            let behind = lower.strip_prefix(words);
            // "island" does not begin with "is".
            behind.is_some_and(|b| {
                !words.ends_with(char::is_alphabetic) || b.is_empty() || b.starts_with(' ')
            })
        });
        let (words, test) = found.filter(|_| !field.is_empty()).ok_or_else(wrong)?;
        let said = rest[words.len()..].trim().to_uppercase();
        let values: Vec<String> = said.split(" OR ").map(|v| v.trim().to_string()).collect();
        let of = number(&said);
        match test {
            Test::AtMost | Test::AtLeast if of.is_none() => return Err(wrong()),
            Test::Begins | Test::Ends if said.is_empty() => return Err(wrong()),
            _ => {}
        }
        Ok(Self {
            field: field.to_ascii_uppercase(),
            test,
            values,
            number: of.unwrap_or(0.0),
        })
    }

    /// An empty field is at most and at least nothing: who does not write down the power may have had more.
    pub fn fits(&self, q: &Qso) -> bool {
        let value = q.value(&self.field);
        let value = value.trim();
        let same = |v: &String| {
            v.eq_ignore_ascii_case(value)
                || matches!((v.parse::<f64>(), value.parse::<f64>()), (Ok(a), Ok(b)) if a == b)
        };
        let upper = || value.to_uppercase();
        match self.test {
            Test::Is => self.values.iter().any(same),
            Test::IsNot => !self.values.iter().any(same),
            Test::AtMost => number(value).is_some_and(|n| n <= self.number),
            Test::AtLeast => number(value).is_some_and(|n| n >= self.number),
            Test::Begins => self.values.iter().any(|v| upper().starts_with(v.as_str())),
            Test::Ends => self.values.iter().any(|v| upper().ends_with(v.as_str())),
        }
    }
}

impl Display for Condition {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.field, self.test.words())?;
        match self.values.join(" or ") {
            v if v.is_empty() => Ok(()),
            v => write!(f, " {v}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qso::test::qso;

    #[test]
    fn asks_any_field() {
        let q = qso(
            "CALL=IT9ABC BAND=20m MODE=MFSK SUBMODE=FT4 TX_PWR=5.0 PROP_MODE=eme OPERATOR=DL0XYZ/M",
        );
        for (text, fits) in [
            ("TX_PWR at most 5", true),
            ("TX_PWR <= 4,9", false),
            ("tx_pwr at least 5 W", true),
            ("TX_PWR is 5", true),
            ("RX_PWR at most 5", false),
            ("RX_PWR at least 0", false),
            ("PROP_MODE is MS or EME", true),
            ("PROP_MODE is not EME", false),
            ("RX_PWR is not 5", true),
            ("RX_PWR is", true),
            ("TX_PWR is", false),
            ("TX_PWR is not", true),
            ("OPERATOR begins with DL or DM", true),
            ("OPERATOR ends with /P", false),
            ("OPERATOR ends with /M", true),
            ("CONT = EU", true),
            ("DXCC is 248", true),
            ("BAND is 20 M", true),
            ("MODE is FT4", true),
        ] {
            let condition = Condition::read(text).unwrap();
            assert_eq!(condition.fits(&q), fits, "{text}");
            assert_eq!(
                Condition::read(&condition.to_string()),
                Ok(condition),
                "{text}"
            );
        }
        for text in [
            "",
            "TX_PWR",
            "TX_PWR at most much",
            "TX_PWR island 5",
            "is 5",
            "X ends with",
        ] {
            assert!(Condition::read(text).is_err(), "{text}");
        }
        assert_eq!(
            Condition::read("tx_pwr<=5").unwrap().to_string(),
            "TX_PWR at most 5"
        );
    }
}
