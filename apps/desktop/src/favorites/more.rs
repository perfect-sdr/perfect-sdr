// SPDX-License-Identifier: MPL-2.0

//! What a memory holds besides frequency and mode.
//!
//! It is a record of its own beside the memory, with "more " in front of the id. A version of the app that knows
//! nothing of it writes the whole memory again when it changes the name, and that must not take this away.

use std::collections::BTreeMap;

use perfect_sdr_logbook::Fields;
use serde_json::{Value, json};

/// In front of the id of the memory.
pub const BESIDE: &str = "more ";

/// All of it is optional.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct More {
    /// Width of the filter in kHz.
    pub width: Option<f64>,
    /// How far from here a repeater listens, in Hz.
    pub shift: Option<f64>,
    /// `88.5` is sent, `TSQL 88.5` also opens the squelch, and `DCS 023` is a digital one.
    pub tone: String,
    /// The second frequency, on which is sent, in Hz.
    pub second: Option<f64>,
    /// The mode by the name that the transceiver has for it.
    pub radio_mode: String,
    /// The power of the transceiver, as its control takes it, usually in percent.
    pub power: Option<f64>,
    pub note: String,
    /// Other controls of the transceiver by name, with their values as text.
    pub controls: BTreeMap<String, String>,
}

/// A tone as it is written everywhere here, or nothing if it is none.
pub fn tone(text: &str) -> Option<String> {
    let text = text.trim().replace(',', ".").to_uppercase();
    let number = |t: &str| t.trim().trim_end_matches("HZ").trim().parse::<f64>().ok();
    let audible = |hz: &f64| (50.0..=260.0).contains(hz);
    if let Some(rest) = ["DCS", "DTCS", "D"]
        .iter()
        .find_map(|w| text.strip_prefix(w))
    {
        let code = rest.trim();
        let good = code.len() == 3 && code.chars().all(|c| ('0'..='7').contains(&c));
        return good.then(|| format!("DCS {code}"));
    }
    if let Some(rest) = text.strip_prefix("TSQL") {
        return number(rest)
            .filter(audible)
            .map(|hz| format!("TSQL {hz:.1}"));
    }
    let rest = ["CTCSS", "TONE", "T"]
        .iter()
        .find_map(|w| text.strip_prefix(w));
    let hz = number(rest.unwrap_or(&text)).filter(audible)?;
    Some(format!("{hz:.1}"))
}

/// `nr on; att 10` as names and values.
pub fn read_controls(text: &str) -> BTreeMap<String, String> {
    let all = text.split([';', '\n']);
    all.filter_map(|one| {
        let one = one.trim();
        let (name, value) = one.split_once(['=', ' ']).unwrap_or((one, "on"));
        let name = name.trim().to_lowercase();
        (!name.is_empty()).then(|| (name, value.trim().to_string()))
    })
    .collect()
}

pub fn write_controls(all: &BTreeMap<String, String>) -> String {
    let all: Vec<String> = all.iter().map(|(n, v)| format!("{n}={v}")).collect();
    all.join("; ")
}

fn number(value: Option<f64>) -> String {
    value.map_or(String::new(), |v| v.to_string())
}

impl More {
    pub fn read(fields: &Fields) -> Self {
        let text = |name: &str| fields.get(name).map_or("", String::as_str).to_string();
        let number = |name: &str| text(name).parse::<f64>().ok().filter(|n| n.is_finite());
        let controls: Value = serde_json::from_str(&text("CONTROLS")).unwrap_or_default();
        let controls = controls.as_object().into_iter().flatten();
        Self {
            width: number("WIDTH_KHZ").filter(|w| *w > 0.0),
            shift: number("SHIFT_HZ").filter(|s| *s != 0.0),
            tone: tone(&text("TONE")).unwrap_or_default(),
            second: number("SECOND_HZ").filter(|hz| *hz > 0.0),
            radio_mode: text("RADIO_MODE"),
            power: number("POWER"),
            note: text("NOTE"),
            controls: controls
                .filter_map(|(n, v)| Some((n.clone(), v.as_str()?.to_string())))
                .collect(),
        }
    }

    /// All names, also of what is empty, so that it replaces what was there.
    pub fn fields(&self) -> Fields {
        let controls = match self.controls.is_empty() {
            true => String::new(),
            false => json!(self.controls).to_string(),
        };
        [
            ("WIDTH_KHZ", number(self.width)),
            ("SHIFT_HZ", number(self.shift)),
            ("TONE", self.tone.clone()),
            ("SECOND_HZ", number(self.second)),
            ("RADIO_MODE", self.radio_mode.clone()),
            ("POWER", number(self.power)),
            ("NOTE", self.note.clone()),
            ("CONTROLS", controls),
        ]
        .into_iter()
        .map(|(name, text)| (name.to_string(), text))
        .collect()
    }

    /// In a few words, for the second line of a list.
    pub fn words(&self) -> String {
        let mut all = Vec::new();
        if let Some(shift) = self.shift {
            let sign = if shift < 0.0 { '\u{2212}' } else { '+' };
            all.push(format!("{sign}{} MHz", (shift.abs() / 1e2).round() / 1e4));
        }
        if let Some(second) = self.second {
            all.push(format!("sends on {}", crate::screen::mhz(second)));
        }
        if !self.tone.is_empty() {
            all.push(self.tone.clone());
        }
        if !self.note.is_empty() {
            all.push(crate::words::raw(&self.note).to_string());
        }
        all.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_comes_back() {
        let more = More {
            width: Some(2.7),
            shift: Some(-600e3),
            tone: "88.5".into(),
            second: Some(145e6),
            radio_mode: "USB-D".into(),
            power: Some(50.0),
            note: "Mondays".into(),
            controls: read_controls("nr on; att=10"),
        };
        assert_eq!(More::read(&more.fields()), more);
        assert_eq!(more.controls["att"], "10");
        assert_eq!(
            read_controls(&write_controls(&more.controls)),
            more.controls
        );
        assert_eq!(More::read(&Fields::new()), More::default());
        let broken = Fields::from([
            ("CONTROLS".into(), "[1".into()),
            ("SHIFT_HZ".into(), "NaN".into()),
        ]);
        assert_eq!(More::read(&broken), More::default());
    }

    #[test]
    fn tones_are_understood() {
        let is =
            |text: &str, wanted: &str| assert_eq!(tone(text).as_deref(), Some(wanted), "{text}");
        is("88,5", "88.5");
        is("tone 100 Hz", "100.0");
        is("tsql 77", "TSQL 77.0");
        is("D023", "DCS 023");
        for wrong in ["", "5000", "DCS 999", "hello"] {
            assert_eq!(tone(wrong), None, "{wrong}");
        }
    }
}
