// SPDX-License-Identifier: MPL-2.0

//! How the controls of a radio are arranged on its page: groups with controls and own buttons in the order of the person,
//! what is hidden, and up to six sets of sliders.
//!
//! Each model has its own. Only what somebody has changed is kept, as JSON under the name of the model, and the same JSON
//! is what a file has. A control that is not in it, because the radio learned it later, goes to where it usually is.

use std::collections::BTreeMap;

use perfect_sdr_rig::{Control, Kind};
use serde_json::{Map, Value, json};

/// Parts of the page that are no control of the radio. They stand in a group like one.
pub const BANDS: &str = "#bands";
pub const MODES: &str = "#modes";
pub const KEYS: &str = "#transmit";
pub const FOLLOW: &str = "#receiver";
pub const MACROS: &str = "#macros";
pub const MEMORIES: &str = "#memories";
pub const RECORDER: &str = "#recorder";
/// With the group each is in, and what it is called while the layout is changed.
const PARTS: [(&str, &str, &str); 7] = [
    (KEYS, "Transmit", "Transmit keys"),
    (MODES, "Modes", "All modes"),
    (BANDS, "Bands", "All bands"),
    (MEMORIES, "Saved frequencies", "List of the memories"),
    (MACROS, "Macros", "Buttons of the macros"),
    (FOLLOW, "Receiver of the app", "Follow the receiver"),
    (RECORDER, "Receiver of the app", "Recorder"),
];
/// Those at the top, which can only be hidden.
pub const METERS: &str = "#meters";
pub const BARS: &str = "#bars";
pub const SPECTRUM: &str = "#spectrum";
pub const CLOCK: &str = "#clock";
pub const TOP: [(&str, &str); 4] = [
    (METERS, "Meters"),
    (BARS, "Tuning bars"),
    (SPECTRUM, "Spectrum"),
    (CLOCK, "Clock"),
];

pub const MOST_SETS: usize = 6;
const MOST_GROUPS: usize = 40;
const MOST_ITEMS: usize = 1000;
/// Letters of a name.
const LONGEST: usize = 40;

/// Widths of the fine tuning bars in Hz.
pub const FINE: [f64; 8] = [2e3, 5e3, 10e3, 20e3, 50e3, 100e3, 200e3, 500e3];
/// Parts into which the band is spread.
pub const SPREADS: [usize; 4] = [1, 2, 4, 8];

/// How an own button looks.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Style {
    #[default]
    Plain,
    Outlined,
    Bright,
    Red,
    Green,
    Blue,
}

impl Style {
    pub const ALL: [Self; 6] = [
        Self::Plain,
        Self::Outlined,
        Self::Bright,
        Self::Red,
        Self::Green,
        Self::Blue,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Plain",
            Self::Outlined => "Outlined",
            Self::Bright => "Bright",
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
        }
    }
}

/// What an own button does.
#[derive(Clone, PartialEq, Debug)]
pub enum Deed {
    Mode(String),
    /// Sets a control to a value, as its number.
    Set(String, f64),
    Macro(String),
    Command(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Own {
    pub text: String,
    pub style: Style,
    pub deed: Deed,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Item {
    /// The name of a control, or one of the parts above.
    Control(String),
    Own(Own),
}

#[cfg(test)]
impl Item {
    fn is(&self, name: &str) -> bool {
        matches!(self, Self::Control(n) if n == name)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub name: String,
    pub items: Vec<Item>,
}

/// Some of the sliders, for example those for Morse code.
#[derive(Clone, PartialEq, Debug)]
pub struct Set {
    pub name: String,
    pub sliders: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub groups: Vec<Group>,
    /// Controls and parts that are not shown.
    pub hidden: Vec<String>,
    pub sets: Vec<Set>,
    /// The one that is chosen. Without one all sliders are shown.
    pub set: Option<usize>,
    /// Widths of the two fine tuning bars, as places in [`FINE`], and whether the second one is there.
    pub fine: [usize; 2],
    pub second: bool,
    /// Into how many parts the present band is spread, one of [`SPREADS`].
    pub spread: usize,
}

/// Those that stand beside the frequency and are in no group.
fn is_above(name: &str) -> bool {
    matches!(
        name,
        "a" | "b" | "mode" | "b_mode" | "swap" | "equal" | "split"
    )
}

pub fn is_placed(control: &Control) -> bool {
    // What is shown here is on already.
    control.name != "power_on"
        && !is_above(&control.name)
        && !matches!(control.kind, Kind::Meter { .. } | Kind::Frequency)
        && (control.settable || !matches!(control.kind, Kind::Action))
}

/// The group a control is in as long as nobody has moved it. Names that only one radio has are sorted by their parts.
fn home(name: &str) -> &'static str {
    let part = |all: &[&str]| name.split('_').any(|p| all.contains(&p));
    match name {
        "af" | "rf" | "squelch" | "agc" | "preamp" | "att" => "Sound",
        "power" | "mic" | "compression" | "compressor" | "vox" | "monitor" | "monitor_level"
        | "tuner" | "tune" | "antenna" => "Transmit",
        "filter" | "width" | "shift" | "pbt_inner" | "pbt_outer" => "Filter",
        "nb" | "nb_level" | "nr" | "nr_level" | "notch" => "Noise",
        "break_in" | "speed" | "pitch" => "Morse code",
        "rit" | "xit" | "rit_offset" | "rit_clear" | "vfo" | "lock" | "band" | "band_up"
        | "band_down" => "Tuning",
        "busy" | "beat_cancel" | "balance" | "voice_squelch" | "ip_plus" | "digisel"
        | "digisel_shift" | "diversity" | "rx_antenna" | "mute" | "phones" | "strength"
        | "line_gain" | "dig_gain" | "rx_tone" => "Sound",
        "twin_peak" | "second_filter" | "narrow" | "rtty_filter" | "essb" => "Filter",
        "voice_memory" | "position_sent" | "tune_power" | "carrier" | "drive" | "power_on"
        | "power_off" => "Transmit",
        "zero_beat" | "weight" | "spot" | "spot_level" | "break_in_delay" | "cw_memory" => {
            "Morse code"
        }
        "satellite" | "sync" | "clarifier" | "fast_step" | "quick_split" | "tf_set" | "afc"
        | "dual_watch" => "Tuning",
        "full_duplex" | "b_mode" => "Tuning",
        "digital_squelch" | "digital_squelch_code" => "Repeater",
        "quick_store" | "quick_recall" | "vfo_memory" => "Memories",
        _ if part(&["scope"]) => "Spectrum",
        _ if part(&["notch", "nb", "nr", "dnr", "dnf", "anf", "beat", "bc"]) => "Noise",
        _ if part(&["cw", "key", "keyer", "break", "sidetone", "apf"]) => "Morse code",
        _ if part(&["memory", "mem", "scan", "channel"]) => "Memories",
        _ if part(&["tone", "ctcss", "dcs", "repeater", "duplex", "tsql", "dtcs"]) => "Repeater",
        _ if part(&[
            "filter", "cut", "width", "contour", "roofing", "pbt", "shift",
        ]) =>
        {
            "Filter"
        }
        _ if part(&["vox", "mic", "tx", "comp", "tuner", "antenna", "data"]) => "Transmit",
        _ if part(&[
            "agc", "gain", "att", "preamp", "af", "rf", "squelch", "volume",
        ]) =>
        {
            "Sound"
        }
        _ if part(&["rit", "xit", "vfo", "sub", "dual", "step", "fine", "sat"]) => "Tuning",
        _ => "More",
    }
}

/// The usual order of the groups.
const GROUPS: [&str; 15] = [
    "Transmit",
    "Modes",
    "Bands",
    "Macros",
    "Saved frequencies",
    "Sound",
    "Filter",
    "Noise",
    "Morse code",
    "Tuning",
    "Repeater",
    "Memories",
    "Spectrum",
    "More",
    "Receiver of the app",
];

/// Buttons first, then lists, then sliders.
fn rank(kind: &Kind) -> u8 {
    match kind {
        Kind::Switch | Kind::Action => 0,
        Kind::Choice(_) => 1,
        _ => 2,
    }
}

impl Layout {
    /// The order that suits most people.
    pub fn usual(controls: &[Control]) -> Self {
        let mut placed: Vec<&Control> = controls.iter().filter(|c| is_placed(c)).collect();
        placed.sort_by_key(|c| rank(&c.kind));
        let groups = GROUPS.iter().map(|group| {
            let parts = PARTS.iter().filter(|p| p.1 == *group).map(|p| p.0);
            let own = placed.iter().filter(|c| home(&c.name) == *group);
            let names = parts.chain(own.map(|c| c.name.as_str()));
            Group {
                name: (*group).into(),
                items: names.map(|n| Item::Control(n.into())).collect(),
            }
        });
        let groups = groups.filter(|g| !g.items.is_empty()).collect();
        let has = |name: &&str| {
            let is = |c: &Control| c.name == **name && matches!(c.kind, Kind::Level { .. });
            controls.iter().any(is)
        };
        let set = |name: &str, sliders: &[&str]| Set {
            name: name.into(),
            sliders: sliders
                .iter()
                .filter(|s| has(s))
                .map(|s| s.to_string())
                .collect(),
        };
        let sets = [
            set(
                "SSB",
                &[
                    "af",
                    "rf",
                    "mic",
                    "power",
                    "compression",
                    "width",
                    "pbt_inner",
                    "pbt_outer",
                    "nr_level",
                ],
            ),
            set(
                "CW",
                &["af", "rf", "power", "speed", "pitch", "width", "nr_level"],
            ),
            set("Data", &["af", "rf", "power", "width"]),
            set("FM", &["af", "squelch", "mic", "power"]),
        ];
        Self {
            groups,
            hidden: Vec::new(),
            sets: sets.into_iter().filter(|s| !s.sliders.is_empty()).collect(),
            set: None,
            fine: [2, 5],
            second: true,
            spread: 1,
        }
    }

    /// Puts what the radio can do and this layout does not know to where it usually is.
    pub fn complete(&mut self, controls: &[Control]) {
        for group in Self::usual(controls).groups {
            for item in group.items {
                if self.groups.iter().any(|g| g.items.contains(&item)) {
                    continue;
                }
                match self.groups.iter_mut().find(|g| g.name == group.name) {
                    Some(there) => there.items.push(item),
                    None => self.groups.push(Group {
                        name: group.name.clone(),
                        items: vec![item],
                    }),
                }
            }
        }
    }

    pub fn is_hidden(&self, name: &str) -> bool {
        self.hidden.iter().any(|h| h == name)
    }

    pub fn hide(&mut self, name: &str, hidden: bool) {
        self.hidden.retain(|h| h != name);
        if hidden {
            self.hidden.push(name.into());
        }
    }

    /// Whether the chosen set of sliders has this one.
    pub fn has_slider(&self, name: &str) -> bool {
        match self.set.and_then(|s| self.sets.get(s)) {
            Some(set) => set.sliders.iter().any(|s| s == name),
            None => true,
        }
    }

    /// Moves something one place on. At the end of its group it goes to the next one.
    pub fn move_item(&mut self, group: usize, item: usize, down: bool) {
        let count = self.groups.len();
        let Some(items) = self.groups.get_mut(group).map(|g| &mut g.items) else {
            return;
        };
        if item >= items.len() {
            return;
        }
        match down {
            true if item + 1 < items.len() => items.swap(item, item + 1),
            false if item > 0 => items.swap(item, item - 1),
            true if group + 1 < count => {
                let moved = items.remove(item);
                self.groups[group + 1].items.insert(0, moved);
            }
            false if group > 0 => {
                let moved = items.remove(item);
                self.groups[group - 1].items.push(moved);
            }
            _ => {}
        }
    }

    pub fn move_to(&mut self, group: usize, item: usize, to: usize) {
        if to == group || to >= self.groups.len() {
            return;
        }
        if let Some(items) = self.groups.get_mut(group).map(|g| &mut g.items)
            && item < items.len()
        {
            let moved = items.remove(item);
            self.groups[to].items.push(moved);
        }
    }

    pub fn move_group(&mut self, group: usize, down: bool) {
        let to = if down {
            group + 1
        } else {
            group.wrapping_sub(1)
        };
        if group < self.groups.len() && to < self.groups.len() {
            self.groups.swap(group, to);
        }
    }

    pub fn add_group(&mut self, name: &str) -> Result<(), String> {
        let name = named(name)?;
        if self
            .groups
            .iter()
            .any(|g| g.name.eq_ignore_ascii_case(&name))
        {
            return Err("There is a group with this name already".into());
        }
        if self.groups.len() >= MOST_GROUPS {
            return Err(format!("There can be {MOST_GROUPS} groups"));
        }
        let items = Vec::new();
        self.groups.push(Group { name, items });
        Ok(())
    }

    pub fn add_set(&mut self, name: &str) -> Result<(), String> {
        let name = named(name)?;
        if self.sets.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
            return Err("There is a set with this name already".into());
        }
        if self.sets.len() >= MOST_SETS {
            return Err(format!("There can be {MOST_SETS} sets"));
        }
        self.set = Some(self.sets.len());
        let sliders = Vec::new();
        self.sets.push(Set { name, sliders });
        Ok(())
    }

    pub fn json(&self) -> Value {
        let item = |item: &Item| match item {
            Item::Control(name) => json!(name),
            Item::Own(own) => {
                let mut all = json!({"text": own.text, "style": own.style.label()});
                match &own.deed {
                    Deed::Mode(name) => all["mode"] = json!(name),
                    Deed::Set(name, value) => {
                        all["control"] = json!(name);
                        all["value"] = json!(value);
                    }
                    Deed::Macro(name) => all["macro"] = json!(name),
                    Deed::Command(text) => all["command"] = json!(text),
                }
                all
            }
        };
        let groups = self.groups.iter().map(|g| {
            let items: Vec<_> = g.items.iter().map(item).collect();
            json!({"name": g.name, "items": items})
        });
        let sets = self.sets.iter();
        let sets = sets.map(|s| json!({"name": s.name, "sliders": s.sliders}));
        json!({
            "groups": groups.collect::<Vec<_>>(),
            "hidden": self.hidden,
            "slider_sets": sets.collect::<Vec<_>>(),
            "slider_set": self.set.and_then(|s| self.sets.get(s)).map(|s| &s.name),
            "fine_bars_hz": self.fine.map(|f| FINE[f.min(FINE.len() - 1)]),
            "second_fine_bar": self.second,
            "band_spread": self.spread,
        })
    }

    /// Reads what [`Layout::json`] writes. It may come from somebody else.
    pub fn read(value: &Value) -> Result<Self, String> {
        let whole = value.as_object().ok_or("This is no layout")?;
        let groups = list(whole, "groups")?.ok_or("The layout has no groups")?;
        if groups.len() > MOST_GROUPS {
            return Err(format!("There can be {MOST_GROUPS} groups"));
        }
        let mut left = MOST_ITEMS;
        let groups = groups.iter().map(|g| read_group(g, &mut left));
        let groups = groups.collect::<Result<Vec<_>, _>>()?;
        let sets = list(whole, "slider_sets")?.unwrap_or_default();
        if sets.len() > MOST_SETS {
            return Err(format!("There can be {MOST_SETS} sets"));
        }
        let sets = sets.iter().map(|s| {
            let all = s.as_object().ok_or("A set of sliders is not understood")?;
            Ok(Set {
                name: named(text(all, "name").unwrap_or_default())?,
                sliders: names(all, "sliders")?,
            })
        });
        let sets = sets.collect::<Result<Vec<_>, String>>()?;
        let chosen = text(whole, "slider_set");
        let nearest = |hz: f64| {
            let away = |f: &f64| (f - hz).abs();
            let best = FINE.iter().enumerate();
            let best = best.min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
            best.map_or(0, |(i, _)| i)
        };
        let fine = list(whole, "fine_bars_hz")?.unwrap_or_default();
        let fine =
            |i: usize, usual: usize| fine.get(i).and_then(Value::as_f64).map_or(usual, nearest);
        let spread = whole.get("band_spread").and_then(Value::as_u64);
        let spread = spread.map_or(1, |s| s as usize);
        Ok(Self {
            set: chosen.and_then(|name| sets.iter().position(|s| s.name == name)),
            groups,
            hidden: names(whole, "hidden")?,
            sets,
            fine: [fine(0, 2), fine(1, 5)],
            second: whole
                .get("second_fine_bar")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            spread: if SPREADS.contains(&spread) { spread } else { 1 },
        })
    }
}

fn text<'a>(all: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    all.get(key).and_then(Value::as_str)
}

fn list(all: &Map<String, Value>, key: &str) -> Result<Option<Vec<Value>>, String> {
    match all.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(list)) => Ok(Some(list.clone())),
        Some(_) => Err(format!("\"{key}\" must be a list")),
    }
}

fn names(all: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    let list = list(all, key)?.unwrap_or_default();
    let list = list.iter().take(MOST_ITEMS);
    let read = |v: &Value| v.as_str().map(String::from);
    let list: Option<Vec<String>> = list.map(read).collect();
    list.ok_or(format!("\"{key}\" must be a list of names"))
}

/// A name that fits onto a button.
pub fn named(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Type a name first".into());
    }
    Ok(text
        .chars()
        .filter(|c| !c.is_control())
        .take(LONGEST)
        .collect())
}

fn read_group(value: &Value, left: &mut usize) -> Result<Group, String> {
    let all = value.as_object().ok_or("A group is not understood")?;
    let items = list(all, "items")?.unwrap_or_default();
    *left = left
        .checked_sub(items.len())
        .ok_or("There are too many controls in the layout")?;
    let items = items.iter().map(|item| match item {
        Value::String(name) => Ok(Item::Control(name.clone())),
        Value::Object(own) => read_own(own).map(Item::Own),
        _ => Err("Something in a group is not understood".to_string()),
    });
    Ok(Group {
        name: named(text(all, "name").unwrap_or_default())?,
        items: items.collect::<Result<_, _>>()?,
    })
}

fn read_own(all: &Map<String, Value>) -> Result<Own, String> {
    let name = |key| text(all, key).map(String::from);
    let value = all.get("value").and_then(Value::as_f64);
    let deed = match (
        name("mode"),
        name("control"),
        name("macro"),
        name("command"),
    ) {
        (Some(mode), None, None, None) => Deed::Mode(mode),
        (None, Some(control), None, None) => Deed::Set(
            control,
            value.ok_or("A button for a control needs a value")?,
        ),
        (None, None, Some(name), None) => Deed::Macro(name),
        (None, None, None, Some(command)) => Deed::Command(command),
        _ => return Err("A button needs a mode, a control, a macro or a command".into()),
    };
    let style = text(all, "style").unwrap_or_default();
    let style = Style::ALL
        .into_iter()
        .find(|s| s.label().eq_ignore_ascii_case(style));
    Ok(Own {
        text: named(text(all, "text").unwrap_or_default())?,
        style: style.unwrap_or_default(),
        deed,
    })
}

/// The layouts of all models that were changed.
pub fn read_all(text: &str) -> BTreeMap<String, Layout> {
    let all: BTreeMap<String, Value> = serde_json::from_str(text).unwrap_or_default();
    let read = |(model, value): (String, Value)| Some((model, Layout::read(&value).ok()?));
    all.into_iter().filter_map(read).collect()
}

pub fn write_all(all: &BTreeMap<String, Layout>) -> String {
    let all: BTreeMap<_, _> = all.iter().map(|(model, l)| (model, l.json())).collect();
    json!(all).to_string()
}

/// What a part of the page is called while the layout is changed.
pub fn part_label(name: &str) -> Option<&'static str> {
    PARTS.iter().find(|p| p.0 == name).map(|p| p.2)
}

/// Whether a group or a set got its name from the app.
pub fn is_ours(name: &str) -> bool {
    GROUPS.contains(&name) || ["My buttons", "SSB", "CW", "Data", "FM"].contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(id: &str) -> Vec<Control> {
        let all = perfect_sdr_rig::definitions();
        all.iter().find(|d| d.id == id).unwrap().controls()
    }

    fn all_names(layout: &Layout) -> Vec<String> {
        let items = layout.groups.iter().flat_map(|g| &g.items);
        let name = |i: &Item| match i {
            Item::Control(name) => Some(name.clone()),
            Item::Own(_) => None,
        };
        items.filter_map(name).collect()
    }

    #[test]
    fn every_control_of_every_radio_has_one_place() {
        for radio in perfect_sdr_rig::definitions() {
            let controls = radio.controls();
            let mut there = all_names(&Layout::usual(&controls));
            let wanted = controls.iter().filter(|c| is_placed(c)).count() + PARTS.len();
            assert_eq!(there.len(), wanted, "{}", radio.id);
            there.sort();
            there.dedup();
            assert_eq!(there.len(), wanted, "{}", radio.id);
        }
    }

    #[test]
    fn a_layout_survives_a_file() {
        let controls = controls("icom-ic-7300");
        let mut layout = Layout::usual(&controls);
        layout.hide("af", true);
        layout.hide(BARS, true);
        layout.add_set("Contest").unwrap();
        layout.add_group("Mine").unwrap();
        layout.spread = 4;
        layout.fine = [1, 6];
        for deed in [
            Deed::Mode("LSB".into()),
            Deed::Set("agc".into(), 2.0),
            Deed::Macro("Low power".into()),
            Deed::Command("14 0A 00 00".into()),
        ] {
            let (text, style) = ("Mine".into(), Style::Green);
            let own = Own { text, style, deed };
            layout.groups[0].items.push(Item::Own(own));
        }
        let text = layout.json().to_string();
        let again = Layout::read(&serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(again, layout);
    }

    #[test]
    fn a_wrong_file_changes_nothing() {
        for wrong in [
            json!(null),
            json!([]),
            json!({}),
            json!({"groups": 5}),
            json!({"groups": [{"name": ""}]}),
            json!({"groups": [{"name": "A", "items": [5]}]}),
            json!({"groups": [{"name": "A", "items": [{"text": "B"}]}]}),
            json!({"groups": [{"name": "A", "items": [{"text": "B", "control": "agc"}]}]}),
            json!({"groups": vec![json!({"name": "A"}); 41]}),
            json!({"groups": [], "slider_sets": vec![json!({"name": "A"}); 7]}),
        ] {
            assert!(Layout::read(&wrong).is_err(), "{wrong}");
        }
        assert!(read_all("nonsense").is_empty());
    }

    #[test]
    fn what_is_new_goes_where_it_belongs() {
        let controls = controls("icom-ic-7300");
        let mut layout = Layout::usual(&controls);
        let whole = layout.clone();
        for group in &mut layout.groups {
            group.items.retain(|i| !i.is("af") && !i.is("speed"));
        }
        layout.groups.retain(|g| g.name != "Morse code");
        layout.complete(&controls);
        let sorted = |l: &Layout| {
            let mut names = all_names(l);
            names.sort();
            names
        };
        assert_eq!(sorted(&layout), sorted(&whole));
        let sound = layout.groups.iter().find(|g| g.name == "Sound").unwrap();
        assert!(sound.items.iter().any(|i| i.is("af")));
    }

    #[test]
    fn things_move_through_all_groups() {
        let mut layout = Layout::usual(&controls("icom-ic-7300"));
        let count = all_names(&layout).len();
        for _ in 0..200 {
            let place = |l: &Layout| {
                let mut groups = l.groups.iter().enumerate();
                groups
                    .find_map(|(g, group)| Some((g, group.items.iter().position(|i| i.is(KEYS))?)))
                    .unwrap()
            };
            let (group, item) = place(&layout);
            layout.move_item(group, item, true);
        }
        let last = layout.groups.last().unwrap().items.last().unwrap();
        assert!(last.is(KEYS));
        assert_eq!(all_names(&layout).len(), count);
        layout.move_item(99, 0, true);
        layout.move_to(0, 99, 1);
        layout.move_group(0, false);
        assert_eq!(all_names(&layout).len(), count);
        // Not more sets than there is room for.
        for i in layout.sets.len()..MOST_SETS {
            layout.add_set(&format!("Set {i}")).unwrap();
        }
        assert!(layout.add_set("One more").is_err());
        assert!(layout.add_set(" ").is_err());
    }
}
