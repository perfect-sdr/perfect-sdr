// SPDX-License-Identifier: MPL-2.0

//! What the owner announces, such as a net or a contest, and the places that are kept for those who come with a link of their own.

use perfect_sdr_engine::Mode;
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};
use toml::Table;

use super::hours::Hours;
use crate::config::{only, string};

/// So many seconds before it begins the places are kept, and those who listen hear of it.
const BEFORE: f64 = 600.0;
/// Letters of a code. A shorter one could be guessed.
const CODE: std::ops::RangeInclusive<usize> = 8..=64;
const MOST: usize = 50;

/// A net, a class or a contest, or the members of a club, who may come at any time.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub name: String,
    text: String,
    /// Members have none.
    times: Vec<Hours>,
    /// In Hz.
    pub spot: Option<(f64, Mode)>,
    /// How many places are kept.
    pub places: usize,
    /// What stands in the link.
    code: Option<String>,
}

impl Event {
    /// All of `[[public.event]]` and `[[public.members]]`.
    pub fn read_all(table: &Table, place: Option<Location>) -> Result<Vec<Self>, String> {
        let mut found: Vec<Self> = Vec::new();
        for (kind, has_times) in [("event", true), ("members", false)] {
            let all = match table.get(kind) {
                None => continue,
                Some(all) => all.as_array(),
            };
            let all = all.ok_or(format!("{kind} has to be written as [[public.{kind}]]"))?;
            for one in all {
                let one = one.as_table();
                let one = one.ok_or(format!("[[public.{kind}]] has to be a section"))?;
                let event = Self::read(one, place, has_times)
                    .map_err(|e| format!("in [[public.{kind}]]: {e}"))?;
                let twice = |e: &Self| e.code.is_some() && e.code == event.code;
                if found.iter().any(twice) {
                    return Err(format!("the code of \"{}\" is there twice", event.name));
                }
                found.push(event);
            }
        }
        match found.len() {
            ..=MOST => Ok(found),
            _ => Err(format!("[public] can have {MOST} events at most")),
        }
    }

    fn read(table: &Table, place: Option<Location>, has_times: bool) -> Result<Self, String> {
        let known = [
            "name",
            "text",
            "times",
            "frequency",
            "mode",
            "places",
            "code",
        ];
        only(table, &known)?;
        let word = |name| string(table, name, "").map(|t| t.trim().to_string());
        let name = word("name")?;
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        let times = times(table, place)?;
        if times.is_empty() == has_times {
            return Err(match has_times {
                true => format!("\"{name}\" needs times"),
                false => format!("\"{name}\" cannot have times, that would be an event"),
            });
        }
        let frequency = match table.get("frequency") {
            None => None,
            Some(v) => {
                let khz = v.as_float().or(v.as_integer().map(|i| i as f64));
                let khz = khz.filter(|k| k.is_finite() && *k > 0.0);
                Some(khz.ok_or("frequency has to be a number in kHz")? * 1e3)
            }
        };
        let mode = word("mode")?;
        let mode = match mode.as_str() {
            "" => None,
            _ => {
                let mut all = Mode::ALL.into_iter();
                let mode = all.find(|m| m.label().eq_ignore_ascii_case(&mode));
                Some(mode.ok_or("mode has to be LSB, USB, CW, AM, NFM or WFM")?)
            }
        };
        let places = match table.get("places") {
            None => 0,
            Some(n) => (n.as_integer().and_then(|n| usize::try_from(n).ok()))
                .ok_or("places has to be a number")?,
        };
        let code = Some(word("code")?).filter(|c| !c.is_empty());
        let is_fine = |c: &String| {
            CODE.contains(&c.len())
                && (c.chars()).all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        };
        if code.as_ref().is_some_and(|c| !is_fine(c)) {
            return Err("code has to be 8 to 64 letters, digits, - or _".into());
        }
        if (places > 0) != code.is_some() || !has_times && places == 0 {
            return Err(format!(
                "\"{name}\" needs both places and code to keep places"
            ));
        }
        Ok(Self {
            name,
            text: word("text")?,
            times,
            spot: frequency.map(|hz| {
                let usual = || super::signals::usual_mode(hz, 2700.0);
                (hz, mode.unwrap_or_else(usual))
            }),
            places,
            code,
        })
    }

    /// The time that runs or comes next.
    pub fn next(&self, now: f64) -> Option<(f64, f64)> {
        let all = self.times.iter().filter_map(|t| t.next(now));
        all.min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Whether its places are kept now.
    pub fn is_kept(&self, now: f64) -> bool {
        self.places > 0
            && (self.times.is_empty() || self.next(now).is_some_and(|t| t.0 - BEFORE <= now))
    }

    pub fn is_for(&self, code: &str) -> bool {
        self.code.as_deref() == Some(code)
    }

    /// For everybody, so without the code. `None` for members and for what is over.
    pub fn json(&self, now: f64) -> Option<Value> {
        let (from, to) = self.next(now)?;
        Some(json!({
            "name": self.name,
            "text": self.text,
            "from": from,
            "to": to,
            "frequency": self.spot.map(|s| s.0),
            "mode": self.spot.map(|s| s.1.label()),
        }))
    }
}

/// One time or a list of them.
pub fn times(table: &Table, place: Option<Location>) -> Result<Vec<Hours>, String> {
    let words = match table.get("times") {
        None => return Ok(Vec::new()),
        Some(toml::Value::String(one)) => vec![one.as_str()],
        Some(all) => {
            let all = all.as_array().into_iter().flatten();
            let all: Option<Vec<&str>> = all.map(toml::Value::as_str).collect();
            all.ok_or("times has to be a list of times in quotes")?
        }
    };
    words.into_iter().map(|w| Hours::read(w, place)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Vec<Event>, String> {
        Event::read_all(&text.parse().unwrap(), None)
    }

    #[test]
    fn keeps_places_at_its_time() {
        let all = read(
            "[[event]]\nname = \"Net\"\ntimes = \"Sun 09:00-10:30 UTC\"\nfrequency = 7090\nplaces = 5\ncode = \"sunday-net\"\n\
             [[members]]\nname = \"Members\"\nplaces = 2\ncode = \"0123456789\"",
        )
        .unwrap();
        // 2027-01-03, a Sunday.
        let nine = 1_798_966_800.0;
        assert!(!all[0].is_kept(nine - 700.0) && all[0].is_kept(nine - 500.0));
        assert!(all[0].is_kept(nine + 5399.0) && !all[0].is_kept(nine + 5400.0));
        assert!(all[1].is_kept(nine) && all[1].is_kept(0.0));
        assert!(all[0].is_for("sunday-net") && !all[0].is_for(""));
        let told = all[0].json(nine).unwrap();
        assert_eq!(
            (&told["from"], &told["mode"]),
            (&json!(nine), &json!("LSB"))
        );
        assert!(!told.to_string().contains("sunday-net"));
        assert_eq!(all[1].json(nine), None);
    }

    #[test]
    fn says_what_is_wrong() {
        let event = "[[event]]\nname = \"Net\"\n";
        for (text, word) in [
            ("[[event]]\n".into(), "name"),
            (event.into(), "times"),
            (format!("{event}times = \"at nine\""), "no time"),
            (format!("{event}times = \"9:00-10:00\"\nplaces = 3"), "code"),
            (
                format!("{event}times = \"9:00-10:00\"\nplaces = 3\ncode = \"abc\""),
                "code",
            ),
            ("[[members]]\nname = \"We\"".into(), "places"),
            ("event = 5".into(), "[[public.event]]"),
        ] {
            let error = read(&text).unwrap_err();
            assert!(error.contains(word), "{text}: {error}");
        }
    }
}
