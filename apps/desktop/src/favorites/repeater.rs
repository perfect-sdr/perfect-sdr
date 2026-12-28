// SPDX-License-Identifier: MPL-2.0

//! The tone and the shift of a memory in the controls of a transceiver. Some have switches of their own for each kind of
//! tone, others one list with all of them.

use std::collections::BTreeMap;

use perfect_sdr_rig::{Control, Kind};

/// In one list, the first word that is there counts.
const SENDS: &[&str] = &["Encode", "Tone"];
const OPENS: &[&str] = &["Encode and decode", "Tone squelch"];
const DIGITAL: &[&str] = &["Digital code"];

/// What has to be set, one after the other.
pub type Wishes = Vec<(String, String)>;

fn find<'a>(controls: &'a [Control], name: &str) -> Option<&'a Control> {
    controls.iter().find(|c| c.name == name && c.settable)
}

fn number(text: &str) -> Option<f64> {
    text.trim().trim_end_matches("Hz").trim().parse().ok()
}

/// How the control writes a number, if it has it.
fn written(control: &Control, wanted: f64) -> Option<String> {
    let near = |c: &&String| number(c).is_some_and(|n| (n - wanted).abs() < 0.05);
    match &control.kind {
        Kind::Choice(all) => all.iter().find(near).cloned(),
        Kind::Level { low, high, .. } => {
            (*low..=*high).contains(&wanted).then(|| wanted.to_string())
        }
        _ => None,
    }
}

/// The word of a list, or that of a switch.
fn word(control: &Control, words: &[&str]) -> Option<String> {
    match &control.kind {
        Kind::Switch => Some("on".into()),
        Kind::Choice(all) => {
            let mut words = words.iter().chain(&["On"]);
            words.find_map(|w| all.iter().find(|c| c == w).cloned())
        }
        _ => None,
    }
}

/// For a tone as `more.rs` writes it, and for none.
pub fn tone_wishes(controls: &[Control], tone: &str) -> Option<Wishes> {
    let mut wishes = Wishes::new();
    if tone.is_empty() {
        for name in ["tone", "tone_squelch", "dcs"] {
            if find(controls, name).is_some() {
                wishes.push((name.into(), "Off".into()));
            }
        }
        return Some(wishes);
    }
    let (kind, value) = tone.split_once(' ').unwrap_or(("", tone));
    let (switch, values, words): (_, &[&str], _) = match kind {
        "DCS" => ("dcs", &["dcs_code"], DIGITAL),
        "TSQL" => ("tone_squelch", &["tone_squelch_hz", "tone_hz"], OPENS),
        _ => ("tone", &["tone_hz"], SENDS),
    };
    let value = number(value)?;
    let holds = values.iter().find_map(|name| find(controls, name))?;
    wishes.push((holds.name.clone(), written(holds, value)?));
    let turns_on = [switch, "tone"].into_iter().find_map(|name| {
        let control = find(controls, name)?;
        // A switch only for sending a tone does not open the squelch.
        let fits = name == switch || matches!(control.kind, Kind::Choice(_));
        fits.then(|| word(control, words))
            .flatten()
            .map(|w| (name.into(), w))
    });
    wishes.push(turns_on?);
    Some(wishes)
}

/// The distance to where a repeater listens, in Hz. Only for a radio that takes the distance too, others keep their own.
pub fn shift_wishes(controls: &[Control], shift: f64) -> Option<Wishes> {
    let direction = find(controls, "repeater_shift")?;
    let word = |w: &str| match &direction.kind {
        Kind::Choice(all) => all.iter().find(|c| *c == w).cloned(),
        _ => None,
    };
    let set = |w: String| (direction.name.clone(), w);
    if shift == 0.0 {
        return Some(vec![set(word("Simplex")?)]);
    }
    let distance = find(controls, "repeater_offset")?;
    let far = written(distance, shift.abs())?;
    let word = word(if shift < 0.0 { "-" } else { "+" })?;
    Some(vec![(distance.name.clone(), far), set(word)])
}

/// What the transceiver says about a control, in words.
fn said(controls: &[Control], values: &BTreeMap<String, f64>, name: &str) -> Option<String> {
    let control = controls.iter().find(|c| c.name == name)?;
    let value = *values.get(name)?;
    match &control.kind {
        Kind::Choice(all) => all.get(value as usize).cloned(),
        Kind::Switch => Some(if value > 0.0 { "On" } else { "Off" }.into()),
        _ => Some(value.to_string()),
    }
}

/// The tone that is set now, as `more.rs` writes it.
pub fn tone_now(controls: &[Control], values: &BTreeMap<String, f64>) -> String {
    let said = |name: &str| said(controls, values, name);
    let list = said("tone").unwrap_or_default();
    let on = |name: &str, words: &[&str]| {
        words.contains(&list.as_str()) || said(name).is_some_and(|w| w == "On")
    };
    let text = if on("dcs", DIGITAL) {
        said("dcs_code").map(|code| format!("DCS {code}"))
    } else if on("tone_squelch", OPENS) {
        said("tone_squelch_hz")
            .or(said("tone_hz"))
            .map(|hz| format!("TSQL {hz}"))
    } else if on("tone", SENDS) {
        said("tone_hz")
    } else {
        None
    };
    text.and_then(|t| super::more::tone(&t)).unwrap_or_default()
}

/// The shift that is set now, in Hz.
pub fn shift_now(controls: &[Control], values: &BTreeMap<String, f64>) -> Option<f64> {
    let sign = match said(controls, values, "repeater_shift")?.as_str() {
        "-" => -1.0,
        "+" => 1.0,
        _ => return None,
    };
    let far = values.get("repeater_offset").filter(|hz| **hz > 0.0)?;
    Some(sign * far)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(name: &str, kind: Kind) -> Control {
        Control {
            name: name.into(),
            label: name.into(),
            kind,
            settable: true,
        }
    }

    fn choice(name: &str, all: &[&str]) -> Control {
        control(
            name,
            Kind::Choice(all.iter().map(|c| c.to_string()).collect()),
        )
    }

    fn wishes(all: &[(&str, &str)]) -> Option<Wishes> {
        Some(
            all.iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
        )
    }

    #[test]
    fn with_switches_and_with_one_list() {
        let icom = [
            control("tone", Kind::Switch),
            choice("tone_hz", &["67.0 Hz", "88.5 Hz"]),
            control("tone_squelch", Kind::Switch),
            choice("tone_squelch_hz", &["67.0 Hz", "88.5 Hz"]),
            control("dcs", Kind::Switch),
            choice("dcs_code", &["023", "025"]),
        ];
        assert_eq!(
            tone_wishes(&icom, "88.5"),
            wishes(&[("tone_hz", "88.5 Hz"), ("tone", "on")])
        );
        let both = wishes(&[("tone_squelch_hz", "88.5 Hz"), ("tone_squelch", "on")]);
        assert_eq!(tone_wishes(&icom, "TSQL 88.5"), both);
        assert_eq!(
            tone_wishes(&icom, "DCS 025"),
            wishes(&[("dcs_code", "025"), ("dcs", "on")])
        );
        assert_eq!(tone_wishes(&icom, "99.9"), None);
        assert_eq!(tone_wishes(&icom, "").unwrap().len(), 3);

        let yaesu = [
            choice(
                "tone",
                &["Off", "Encode and decode", "Encode", "Digital code"],
            ),
            choice("tone_hz", &["67.0 Hz", "88.5 Hz"]),
            choice("dcs_code", &["023", "025"]),
        ];
        let set = |tone: &str| tone_wishes(&yaesu, tone).unwrap();
        assert_eq!(set("67.0")[1], ("tone".into(), "Encode".into()));
        assert_eq!(
            set("TSQL 67.0")[1],
            ("tone".into(), "Encode and decode".into())
        );
        assert_eq!(set("DCS 023")[1], ("tone".into(), "Digital code".into()));

        // Only sends one.
        let plain = &icom[..2];
        assert_eq!(tone_wishes(plain, "TSQL 88.5"), None);
        assert_eq!(tone_wishes(&[], "88.5"), None);

        for (controls, on, tone) in [
            (&icom[..], vec![("tone", 1.0), ("tone_hz", 1.0)], "88.5"),
            (
                &icom[..],
                vec![("tone_squelch", 1.0), ("tone_squelch_hz", 0.0)],
                "TSQL 67.0",
            ),
            (&icom[..], vec![("tone", 0.0), ("tone_hz", 1.0)], ""),
            (
                &yaesu[..],
                vec![("tone", 1.0), ("tone_hz", 1.0)],
                "TSQL 88.5",
            ),
            (
                &yaesu[..],
                vec![("tone", 3.0), ("dcs_code", 1.0)],
                "DCS 025",
            ),
        ] {
            let values = on.iter().map(|(n, v)| (n.to_string(), *v)).collect();
            assert_eq!(tone_now(controls, &values), tone, "{on:?}");
        }
    }

    #[test]
    fn the_shift_goes_both_ways() {
        let far = Kind::Level {
            low: 0.0,
            high: 99e6,
            step: 1e3,
            unit: "Hz".into(),
        };
        let radio = [
            choice("repeater_shift", &["Simplex", "-", "+"]),
            control("repeater_offset", far),
        ];
        let set = shift_wishes(&radio, -6e5);
        assert_eq!(
            set,
            wishes(&[("repeater_offset", "600000"), ("repeater_shift", "-")])
        );
        assert_eq!(
            shift_wishes(&radio, 0.0),
            wishes(&[("repeater_shift", "Simplex")])
        );
        assert_eq!(shift_wishes(&radio[..1], 6e5), None);
        let values = |shift: f64| {
            BTreeMap::from([
                ("repeater_shift".into(), shift),
                ("repeater_offset".into(), 6e5),
            ])
        };
        assert_eq!(shift_now(&radio, &values(1.0)), Some(-6e5));
        assert_eq!(shift_now(&radio, &values(2.0)), Some(6e5));
        assert_eq!(shift_now(&radio, &values(0.0)), None);
    }
}
