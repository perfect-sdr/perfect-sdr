// SPDX-License-Identifier: MPL-2.0

//! Several rotators. One is chosen: its settings are the ones that are shown, and it is the one that turns. The others
//! keep theirs in a list, and stay connected if they were.

use std::collections::{BTreeMap, HashMap};

use super::*;

/// What each rotator has for itself.
const OWN: [&str; 27] = [
    SWITCH, NAME, TYPE, ADDRESS, SECOND, BAUD, DATA_BITS, PARITY, STOP_BITS, DTR_OFF, RTS_OFF,
    POLL, AXES, LEFT, RIGHT, LOWEST, HIGHEST, OFFSET, OFFSET_UP, MOTOR, SPEED, SPEED_UP, PARKING,
    WIDTH, BOTH_WAYS, BANDS, "id",
];
const MOST: usize = 12;

type Values = BTreeMap<String, String>;

/// The list as it is kept in the settings.
#[derive(Clone, Default)]
struct List {
    chosen: usize,
    all: Vec<Values>,
}

impl List {
    fn read(text: &str) -> Self {
        let (chosen, all) = serde_json::from_str::<(usize, Vec<Values>)>(text).unwrap_or_default();
        let chosen = chosen.min(all.len().saturating_sub(1));
        Self { chosen, all }
    }

    fn text(&self) -> String {
        match self.all.len() {
            // One alone has everything in the usual settings.
            0 | 1 => String::new(),
            _ => serde_json::to_string(&(self.chosen, &self.all)).unwrap_or_default(),
        }
    }

    fn id(values: &Values) -> &str {
        values.get("id").map_or("", String::as_str)
    }
}

#[derive(Default)]
pub struct Rotators {
    /// What the list was read from.
    from: String,
    list: List,
    /// Those that are not chosen, by their id.
    running: HashMap<String, Antenna>,
    /// The band for which a rotator was chosen last.
    band: Option<&'static str>,
}

impl Rotators {
    pub fn close(&mut self) {
        self.running.drain().for_each(|(_, mut a)| a.close());
    }
}

/// One of them as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub name: String,
    pub chosen: bool,
    pub on: bool,
    pub connected: bool,
    /// Where it points, such as "245°, 30° up".
    pub place: Option<String>,
    pub bands: String,
}

fn value(values: &Values, name: &str) -> String {
    let usual = || {
        let usual = OPTIONS.iter().find(|o| o.0 == name);
        usual.map_or(String::new(), |o| o.1.into())
    };
    values.get(name).cloned().unwrap_or_else(usual)
}

fn name_of(values: &Values, at: usize) -> String {
    match value(values, NAME).trim() {
        "" => format!("Rotator {}", at + 1),
        name => name.into(),
    }
}

/// Whether a list such as "20m, 15m 10 m" has the band.
fn has_band(list: &str, band: &str) -> bool {
    let list = list.to_lowercase().replace(" m", "m").replace(" cm", "cm");
    list.split([' ', ',', ';', '/']).any(|b| b == band)
}

impl Station {
    /// The settings of the chosen one as they are now.
    fn rotator_values(&self, id: &str) -> Values {
        let own = OWN.into_iter().filter(|n| *n != "id");
        let mut values: Values = own
            .map(|name| (name.to_string(), self.rotator_value(name)))
            .filter(|(name, v)| !v.is_empty() && v != "false" && *v != value(&Values::new(), name))
            .collect();
        values.insert("id".into(), id.into());
        values
    }

    /// The list with the chosen one as it is now.
    fn rotators_now(&self) -> List {
        let mut list = List::read(self.text(LIST));
        if list.all.is_empty() {
            list.all.push(Values::new());
        }
        let id = List::id(&list.all[list.chosen]).to_string();
        list.all[list.chosen] = self.rotator_values(&id);
        list
    }

    fn keep_rotators(&mut self, list: &List) {
        self.texts.insert(LIST, list.text());
        self.unsaved = true;
    }

    /// Makes the values of one the settings that are shown.
    fn take_rotator(&mut self, values: &Values) {
        for name in OWN.into_iter().filter(|n| *n != "id") {
            let value = value(values, name);
            if let Some(&option) = self.options.keys().find(|o| **o == name) {
                let known = Self::entries(name).into_iter().find(|e| *e == value);
                let usual = OPTIONS.iter().find(|o| o.0 == name).map(|o| o.1);
                if let Some(value) = known.or(usual) {
                    self.options.insert(option, value);
                }
            } else if self.texts.contains_key(name) {
                self.texts.insert(name, value);
            } else if value == "true" {
                self.on.insert(name);
            } else {
                self.on.remove(name);
            }
        }
    }

    pub fn rotators(&self) -> Vec<Shown> {
        let list = self.rotators_now();
        let all = list.all.iter().enumerate();
        all.map(|(i, values)| {
            let chosen = i == list.chosen;
            let antenna = match chosen {
                true => Some(&self.antenna),
                false => self.rotators.running.get(List::id(values)),
            };
            Shown {
                name: name_of(values, i),
                chosen,
                on: value(values, SWITCH) == "true",
                connected: antenna.is_some_and(|a| a.status.connection == Connection::Connected),
                place: antenna.and_then(Antenna::words),
                bands: value(values, BANDS),
            }
        })
        .collect()
    }

    pub fn has_several_rotators(&self) -> bool {
        !self.text(LIST).is_empty()
    }

    /// Chooses one of them. It does not turn by that, and the one before stays connected.
    pub fn choose_rotator(&mut self, at: usize) {
        let mut list = self.rotators_now();
        if at == list.chosen || at >= list.all.len() {
            return;
        }
        // It would follow with the other antenna from one moment to the next.
        self.take_antenna();
        let before = List::id(&list.all[list.chosen]).to_string();
        list.chosen = at;
        let values = list.all[at].clone();
        self.take_rotator(&values);
        let next = self.rotators.running.remove(List::id(&values));
        let before_it = std::mem::replace(&mut self.antenna, next.unwrap_or_default());
        self.rotators.running.insert(before, before_it);
        self.keep_rotators(&list);
    }

    pub fn choose_rotator_named(&mut self, name: &str) -> Result<(), String> {
        let all = self.rotators();
        let found = all
            .iter()
            .position(|r| r.name.eq_ignore_ascii_case(name.trim()));
        let at = found.ok_or_else(|| {
            let names: Vec<_> = all.iter().map(|r| r.name.as_str()).collect();
            format!(
                "There is no rotator \"{name}\". There are: {}",
                names.join(", ")
            )
        })?;
        self.choose_rotator(at);
        Ok(())
    }

    /// Adds one and chooses it. It is not connected before its address is there.
    pub fn add_rotator(&mut self, name: &str) -> Result<String, String> {
        let mut list = self.rotators_now();
        if list.all.len() >= MOST {
            return Err(format!("More than {MOST} rotators do not fit"));
        }
        let name = match name.trim() {
            "" => format!("Rotator {}", list.all.len() + 1),
            name => name.to_string(),
        };
        let taken = |(i, v): (usize, &Values)| name_of(v, i).eq_ignore_ascii_case(&name);
        if list.all.iter().enumerate().any(taken) {
            return Err(format!("There is a rotator with the name {name} already"));
        }
        let ids = list
            .all
            .iter()
            .filter_map(|v| List::id(v).parse::<u64>().ok());
        let id = ids.max().unwrap_or(0) + 1;
        let new = Values::from([
            ("id".to_string(), id.to_string()),
            (NAME.to_string(), name.clone()),
        ]);
        list.all.push(new);
        self.keep_rotators(&list);
        self.choose_rotator(list.all.len() - 1);
        Ok(format!("{name} is added. Enter where it is connected"))
    }

    /// Takes one out of the list.
    pub fn remove_rotator(&mut self, at: usize) -> Result<String, String> {
        let list = self.rotators_now();
        if list.all.len() < 2 {
            return Err("This is your only rotator. Change it instead".into());
        }
        if at >= list.all.len() {
            return Err("There is no such rotator".into());
        }
        if at == list.chosen {
            self.choose_rotator(if at == 0 { 1 } else { 0 });
        }
        let mut list = self.rotators_now();
        let gone = list.all.remove(at);
        if at < list.chosen {
            list.chosen -= 1;
        }
        if let Some(mut antenna) = self.rotators.running.remove(List::id(&gone)) {
            antenna.close();
        }
        self.keep_rotators(&list);
        Ok(format!("{} is out of the list", name_of(&gone, at)))
    }

    /// Moves one up or down in the list.
    pub fn move_rotator(&mut self, at: usize, up: bool) {
        let mut list = self.rotators_now();
        let to = if up { at.checked_sub(1) } else { Some(at + 1) };
        let Some(to) = to.filter(|t| *t < list.all.len() && at < list.all.len()) else {
            return;
        };
        list.all.swap(at, to);
        list.chosen = match list.chosen {
            c if c == at => to,
            c if c == to => at,
            c => c,
        };
        self.keep_rotators(&list);
    }

    /// Stops all of them, whichever is chosen.
    pub fn stop_all_rotators(&mut self) -> Result<(), String> {
        let others = self.rotators.running.values();
        let others = others.filter_map(|a| a.rotor().ok()?.stop().err()).last();
        let own = match self.is_on(SWITCH) {
            true => self.stop_antenna(),
            false => Ok(()),
        };
        own.and(others.map_or(Ok(()), Err))
    }

    /// Keeps the others connected as they were set up.
    pub(super) fn follow_other_rotators(&mut self) {
        if self.rotators.from != self.text(LIST) {
            self.rotators.from = self.text(LIST).into();
            self.rotators.list = List::read(&self.rotators.from);
        }
        let list = &self.rotators.list;
        let others = list
            .all
            .iter()
            .enumerate()
            .filter(|(i, v)| *i != list.chosen && v.get(SWITCH).is_some_and(|on| on == "true"));
        let mut old = std::mem::take(&mut self.rotators.running);
        let mut told = Vec::new();
        for (i, values) in others {
            let id = List::id(values).to_string();
            let mut antenna = old.remove(&id).unwrap_or_default();
            let setup = match value(values, TYPE).as_str() {
                FAR => self.far_setup(),
                _ => setup_of(&|name| value(values, name)),
            };
            self.carry_to_station(&antenna);
            let speed = Self::motor_speed(&value(values, TYPE), &value(values, MOTOR));
            let (rejected, fault) = antenna.tend(setup, speed);
            let fault = fault.map(|f| format!("The rotator says that {f}"));
            told.extend(rejected.or(fault).map(|t| (name_of(values, i), t)));
            self.rotators.running.insert(id, antenna);
        }
        old.into_values().for_each(|mut a| a.close());
        for (name, text) in told {
            self.say(format!("{name}: {text}"));
        }
    }

    /// Chooses the rotator that is for the band of the receiver, when that band is a new one.
    pub(super) fn choose_rotator_by_band(&mut self) {
        if !self.ticks.is_multiple_of(LOOK) || !self.is_on(BY_BAND) || !self.has_several_rotators()
        {
            return;
        }
        let band = self.tuned_hz().and_then(perfect_sdr_logbook::band_of);
        if band == self.rotators.band {
            return;
        }
        self.rotators.band = band;
        // Not while it follows a satellite.
        let Some(band) = band.filter(|_| !self.is_on(FOLLOW)) else {
            return;
        };
        let all = self.rotators();
        if all.iter().any(|r| r.chosen && has_band(&r.bands, band)) {
            return;
        }
        if let Some(at) = all.iter().position(|r| has_band(&r.bands, band)) {
            self.choose_rotator(at);
            self.say(format!("{} is chosen for {band}", all[at].name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_band_in_a_list() {
        for list in ["20m 15m 10m", "20m,15m", "20 m / 15 m", "15M"] {
            assert!(has_band(list, "15m"), "{list}");
            assert!(!has_band(list, "5m"), "{list}");
        }
        assert!(has_band("2 m, 70 cm", "70cm"));
        assert!(!has_band("", "20m"));
    }
}
